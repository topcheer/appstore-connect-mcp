import Foundation
import Combine
import LocalAuthentication
import UserNotifications
#if canImport(UIKit)
import UIKit
#endif

/// Drives the Rust core: server lifecycle, pairing approvals, telemetry,
/// credentials persistence. All UI state lives here; blocking core calls run
/// on a private queue.
@MainActor
final class AppModel: ObservableObject {
    @Published var running = false
    @Published var port = 47470
    @Published var address = ""
    @Published private(set) var events: [CallEvent] = []   // newest first
    @Published var approvals: [PendingApproval] = []
    @Published var clients: [TrustedClient] = []
    @Published var credentials = CredentialsInfo()
    @Published var demo: Bool
    @Published var pairingMode: String
    @Published var stats = TelemetryStats(total: 0, ok: 0, error: 0, apiCalls: 0, avgMs: 0,
                                          buckets: Array(repeating: 0, count: 24), bucketMs: 3_600_000, sinceMs: 0)
    @Published var busy = false
    @Published var lastError: String?
    @Published var toast: String?
    private var toastTask: Task<Void, Never>?

    /// Show a transient toast (auto-dismisses after 2.5 s).
    func showToast(_ text: String) {
        toast = text
        toastTask?.cancel()
        toastTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.5))
            if !Task.isCancelled { self?.toast = nil }
        }
    }
    @Published var coreVersion = ""
    let hardwareBacked = SecureStore.isHardwareBacked
    @Published var needsOnboarding: Bool
    @Published var bonjourActive = false
    /// Saved key that could not be verified at launch (network not ready);
    /// the UI offers a retry.
    @Published var pendingRestore: CredentialsHandoff?
    /// Saved Google service account that could not be verified at launch.
    @Published var pendingGoogleRestore: GoogleCredentialsHandoff?
    /// Saved Azure AD app credentials that could not be verified at launch.
    @Published var pendingMicrosoftRestore: MicrosoftCredentialsHandoff?
    /// The store this build serves (App Store Connect, Google Play in the Play Console Hub,
    /// Microsoft Store in the MS Store Hub).
    let store: Store
    /// The account's apps (for pickers and "insert my ids"); packages for Google Play.
    @Published var apps: [AppSummary] = []
    @Published var selectedApp: AppSummary? {
        didSet {
            if let id = selectedApp?.id {
                UserDefaults.standard.set(id, forKey: store.selectedAppKey)
            }
        }
    }
    @Published var suggestions: [Suggestion] = []
    @Published var suggestionsFor: AppStateInfo?
    @Published var suggestionsLoading = false

    static let defaultPort = 47470
    private let advertiser = BonjourAdvertiser()
    private let bg = DispatchQueue(label: "gg.ai.aschub.core", qos: .userInitiated)
    private var timer: Timer?
    private var polling = false
    private var tick = 0

    private enum Keys {
        static let demo = "asc-hub.demo"
        static let pairing = "asc-hub.pairing-mode"
        static let onboarded = "asc-hub.onboarded"
        static let autoStart = "asc-hub.auto-start"
    }

    init(store: Store = .current) {
        self.store = store
        let d = UserDefaults.standard
        demo = d.bool(forKey: Keys.demo)
        pairingMode = d.string(forKey: Keys.pairing) ?? "ask"
        needsOnboarding = !d.bool(forKey: Keys.onboarded)
        if ProcessInfo.processInfo.environment["ASCHUB_AUTO_APPROVE"] != nil {
            // Simulator/CI hook: approve pairing without Face ID.
            autoApprove = true
        }
    }

    private var autoApprove = false

    // MARK: - bootstrap

    func bootstrap() {
        if demo {
            _ = try? Rust.checked(Rust.setDemo(true))
            // No key needed in demo: apps/suggestions come from fixtures.
            Task { await Task.yield(); loadApps() }
        }
        switch store {
        case .googlePlay:
            if let saved = SecureStore.load(GoogleCredentialsHandoff.self, service: store.keychainService) {
                Task { await restoreGoogle(saved) }
            }
        case .microsoftStore:
            if let saved = SecureStore.load(MicrosoftCredentialsHandoff.self, service: store.keychainService) {
                Task { await restoreMicrosoft(saved) }
            }
        case .appStoreConnect:
            if let saved = SecureStore.load(CredentialsHandoff.self) {
                Task { await restore(saved) }
            }
        }
        if UserDefaults.standard.object(forKey: Keys.autoStart) == nil {
            UserDefaults.standard.set(true, forKey: Keys.autoStart)
        }
        if UserDefaults.standard.bool(forKey: Keys.autoStart) {
            startServer()
        } else {
            refreshState()
        }
        let v = Rust.version()
        coreVersion = (v["version"] as? String) ?? ""
    }

    // MARK: - apps + suggestions

    func loadApps() {
        Task {
            if store == .googlePlay {
                // Live: the Play API has no "list my packages"; the packages come from the
                // credentials check (R-IOS-2) and the user's pick is remembered. Demo: the
                // fixtures' packages (R-DEMO-1).
                var list = GoogleOnboarding.storedPackages(defaults: UserDefaults.standard)
                if list.isEmpty, demo {
                    let r = await Task.detached(priority: .userInitiated) { Rust.listApps() }.value
                    list = Rust.decodeArray(AppSummary.self, from: r["apps"])
                }
                apps = list
                let saved = UserDefaults.standard.string(forKey: GoogleOnboarding.defaultPackageKey)
                if selectedApp == nil {
                    selectedApp = list.first { $0.id == saved } ?? list.first
                }
                if let app = selectedApp { await loadSuggestions(for: app) }
                return
            }
            let r = await Task.detached(priority: .userInitiated) { Rust.listApps() }.value
            var list = Rust.decodeArray(AppSummary.self, from: r["apps"])
            if store == .microsoftStore, (r["ok"] as? Bool) != false {
                // Live and demo: the account's apps straight from `applications_list`. A
                // network failure keeps the list the credentials check stored.
                if list.isEmpty {
                    list = MicrosoftOnboarding.storedApps(defaults: UserDefaults.standard)
                } else {
                    MicrosoftOnboarding.storeApps(list, defaults: UserDefaults.standard)
                }
            }
            apps = list
            let saved = UserDefaults.standard.string(forKey: store.selectedAppKey)
            if selectedApp == nil {
                selectedApp = list.first { $0.id == saved } ?? list.first
            }
            if let app = selectedApp { await loadSuggestions(for: app) }
        }
    }

    func loadSuggestions(for app: AppSummary) async {
        suggestionsLoading = true
        let store = self.store
        if store == .microsoftStore {
            // The Store has no next-steps engine yet: the six recipes are the suggestions,
            // newest-release work first, so Today still has something to act on.
            let r = await Task.detached(priority: .userInitiated) { Rust.recipes() }.value
            suggestions = Rust.decodeArray(RecipeSummary.self, from: r["recipes"]).enumerated().map { index, recipe in
                Suggestion(recipeId: recipe.id, title: recipe.title, reason: recipe.description,
                           priority: index < 2 ? 1 : 2, destructive: false)
            }
            suggestionsFor = nil
            suggestionsLoading = false
            return
        }
        let r = await Task.detached(priority: .userInitiated) {
            store == .googlePlay ? Rust.gplayNextSteps(package: app.id) : Rust.suggest(appId: app.id)
        }.value
        if (r["ok"] as? Bool) != false {
            suggestions = Rust.decodeArray(Suggestion.self, from: r["suggestions"])
            suggestionsFor = Rust.decode(AppStateInfo.self, from: r["state"] ?? [:])
        } else {
            suggestions = []
            suggestionsFor = nil
        }
        suggestionsLoading = false
    }

    func selectApp(_ app: AppSummary) {
        selectedApp = app
        Task { await loadSuggestions(for: app) }
    }

    // MARK: - core plumbing

    private func run<T>(_ work: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { cont in
            bg.async {
                do { cont.resume(returning: try work()) }
                catch { cont.resume(throwing: error) }
            }
        }
    }

    // MARK: - server lifecycle

    var canStart: Bool { !running && !busy }

    func startServer() {
        guard !running, !busy else { return }
        busy = true
        Task {
            do {
                let stateDir = DeviceInfo.stateDirectory
                let config: Rust.JSON = [
                    "host": "0.0.0.0",
                    "port": port,
                    "deviceName": DeviceInfo.name,
                    "deviceId": DeviceInfo.deviceId,
                    "pairingMode": pairingMode,
                    "provider": store.providerID,
                    "portRange": 10,
                    "sessionIdleMs": 30 * 60_000,
                    "statePath": stateDir.appendingPathComponent("trusted.json").path,
                ]
                let r = try Rust.checked(try await run { Rust.serverStart(config) })
                port = (r["port"] as? Int) ?? port
                running = true
                lastError = nil
                advertise()
                setIdleTimerDisabled(true)
                startPolling()
                refreshState()
            } catch {
                lastError = (error as? Rust.Failure)?.message ?? error.localizedDescription
            }
            busy = false
        }
    }

    func stopServer() {
        guard running, !busy else { return }
        busy = true
        Task {
            do {
                _ = try Rust.checked(try await run { Rust.serverStop() })
                running = false
                advertiser.stop()
                bonjourActive = false
                setIdleTimerDisabled(false)
                refreshState()
            } catch {
                lastError = (error as? Rust.Failure)?.message ?? error.localizedDescription
            }
            busy = false
        }
    }

    func toggleServer() { running ? stopServer() : startServer() }

    private func advertise() {
        let txt = [
            "vendor": "asc-hub",
            "deviceId": DeviceInfo.deviceId,
            "version": DeviceInfo.appVersion,
            "protocol": "streamable-http",
            "path": "/mcp",
            "pairing": pairingMode == "off" ? "off" : "p256-aesgcm",
            "name": DeviceInfo.name,
        ]
        do {
            try advertiser.start(name: DeviceInfo.name, port: UInt16(clamping: port), txt: txt)
            bonjourActive = true
            advertiser.onResult = { [weak self] code in
                Task { @MainActor in
                    guard let self else { return }
                    if code != 0 { self.bonjourActive = false }
                }
            }
        } catch {
            bonjourActive = false
            lastError = "Bonjour unavailable — clients can still connect via \(address)"
        }
        refreshAddress()
    }

    private func refreshAddress() {
        let host = DeviceInfo.localIPv4 ?? "<this-iPhone>"
        address = "http://\(host):\(port)/mcp"
    }

    private func setIdleTimerDisabled(_ disabled: Bool) {
        #if canImport(UIKit)
        DispatchQueue.main.async { UIApplication.shared.isIdleTimerDisabled = disabled }
        #endif
    }

    // MARK: - state / polling

    func refreshState() {
        Task {
            guard let r = try? await run({ Rust.serverState() }) else { return }
            guard let state = Rust.decode(ServerState.self, from: r) else { return }
            port = state.port ?? port
            clients = state.clients
            credentials = state.credentials
            pairingMode = state.config.pairingMode
            demo = state.demo
            if running { refreshAddress() }
        }
    }

    private func startPolling() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor in await self?.pollOnce() }
        }
    }

    private func pollOnce() async {
        guard !polling else { return }
        polling = true
        defer { polling = false }
        tick += 1
        guard let (ev, ap, snap) = try? await run({ (Rust.takeEvents(), Rust.pendingApprovals(), Rust.telemetrySnapshot()) }) else { return }
        let newEvents = Rust.decodeArray(CallEvent.self, from: ev["events"])
        let newApprovals = Rust.decodeArray(PendingApproval.self, from: ap["approvals"])
        if !newEvents.isEmpty || !newApprovals.isEmpty || tick % 4 == 0 {
            events.insert(contentsOf: newEvents.reversed(), at: 0)
            if events.count > 1000 { events.removeLast(events.count - 1000) }
            approvals = newApprovals
            if let s = Rust.decode(TelemetryStats.self, from: snap["stats"] ?? [:]) { stats = s }
        }
        if tick % 8 == 0 { refreshClients() }
        if autoApprove, let first = approvals.first {
            await decide(first, approve: true, skipAuth: true)
        }
    }

    private func refreshClients() {
        let r = Rust.serverState()
        guard let state = Rust.decode(ServerState.self, from: r) else { return }
        clients = state.clients
        credentials = state.credentials
    }

    // MARK: - pairing

    func decide(_ approval: PendingApproval, approve: Bool, skipAuth: Bool = false) {
        Task {
            if approve && !skipAuth {
                let ctx = LAContext()
                var err: NSError?
                guard ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) else {
                    // No passcode on device: allow, the user is holding the phone.
                    await resolve(approval, true)
                    return
                }
                do {
                    let ok = try await ctx.evaluatePolicy(.deviceOwnerAuthentication,
                                                          localizedReason: "Allow \(approval.clientName) to use your \(store.keyLabel)")
                    await resolve(approval, ok)
                } catch {
                    lastError = error.localizedDescription
                    await resolve(approval, false)
                }
            } else {
                await resolve(approval, approve)
            }
        }
    }

    private func resolve(_ approval: PendingApproval, _ approve: Bool) async {
        approvals.removeAll { $0.id == approval.id }
        _ = try? Rust.checked(try await run { Rust.resolveApproval(approval.id, approve) })
        if approve { await awaitHandoff() }
    }

    /// After approval the client sends the encrypted key; grab it when it lands.
    private func awaitHandoff() async {
        for _ in 0..<40 {
            guard let r = try? await run({ Rust.takeCredentials() }) else { break }
            if let c = (r["credentials"] as? [String: Any]),
               let handoff = Rust.decode(CredentialsHandoff.self, from: c) {
                do {
                    try SecureStore.save(handoff)
                    showToast("\(handoff.keyId) saved to Keychain")
                } catch {
                    lastError = "Keychain save failed: \(error.localizedDescription)"
                }
                refreshState()
                return
            }
            try? await Task.sleep(for: .milliseconds(500))
        }
    }

    // MARK: - credentials

    func install(_ handoff: CredentialsHandoff) async throws {
        let r = try await run {
            Rust.setCredentials(["issuerId": handoff.issuerId, "keyId": handoff.keyId,
                                 "p8": handoff.p8, "remember": handoff.remember])
        }
        _ = try Rust.checked(r)
        refreshState()
        loadApps()
    }

    /// Restore a saved key with a few retries: right after launch the network
    /// stack (and Apple) may not answer yet, and a silent failure here would
    /// look like "no key on this iPhone" even though it is stored.
    func restore(_ saved: CredentialsHandoff) async {
        for attempt in 0..<4 {
            do {
                try await install(saved)
                pendingRestore = nil
                return
            } catch {
                if attempt == 3 {
                    pendingRestore = saved
                    lastError = "Saved key could not be verified yet: \(error.localizedDescription)"
                    return
                }
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    func retryRestore() {
        guard let saved = pendingRestore else { return }
        Task { await restore(saved) }
    }

    func forgetCredentials() {
        SecureStore.delete(service: store.keychainService)
        _ = Rust.clearCredentials()
        credentials = CredentialsInfo()
        if store == .googlePlay { GoogleOnboarding.storePackages([], defaults: UserDefaults.standard) }
        if store == .microsoftStore { MicrosoftOnboarding.storeApps([], defaults: UserDefaults.standard) }
        switch store {
        case .googlePlay: showToast("Service account forgotten")
        case .microsoftStore: showToast("App credentials forgotten")
        case .appStoreConnect: showToast("Key forgotten")
        }
    }

    /// Play Console Hub onboarding (R-IOS-2): validate the service-account JSON
    /// locally, verify it through the core, remember the packages it can see and
    /// pick the default package. Returns how many apps the key can see and the core's
    /// warnings, so the key screen can explain a verified key that sees none.
    @discardableResult
    func installGoogle(serviceAccountJson: String, remember: Bool) async throws -> (apps: Int, warnings: [String]) {
        // `validate` only checks the file and returns a summary; the trimmed JSON is
        // what the core receives and what the Keychain remembers.
        _ = try GoogleOnboarding.validate(serviceAccountJson)
        let text = serviceAccountJson.trimmingCharacters(in: .whitespacesAndNewlines)
        let r = try await run { Rust.installGoogleCredentials(serviceAccountJson: text, remember: remember) }
        let checked = try Rust.checked(r)
        let packages = GoogleOnboarding.apps(in: checked)
        let warnings = GoogleOnboarding.warnings(in: checked)
        GoogleOnboarding.storePackages(packages, defaults: UserDefaults.standard)
        if remember {
            try SecureStore.save(GoogleCredentialsHandoff(serviceAccountJson: text, remember: remember), service: store.keychainService)
        }
        refreshState()
        loadApps()
        return (packages.count, warnings)
    }

    func restoreGoogle(_ saved: GoogleCredentialsHandoff) async {
        for attempt in 0..<4 {
            do {
                try await installGoogle(serviceAccountJson: saved.serviceAccountJson, remember: saved.remember)
                pendingGoogleRestore = nil
                return
            } catch {
                if attempt == 3 {
                    pendingGoogleRestore = saved
                    lastError = "Saved Google key could not be verified yet: \(error.localizedDescription)"
                    return
                }
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    /// The saved Google handoff (if remembered), for the Settings row.
    var googleCredentials: GoogleCredentialsHandoff? {
        SecureStore.load(GoogleCredentialsHandoff.self, service: store.keychainService)
    }

    func googleKeySummary(_ saved: GoogleCredentialsHandoff) -> GoogleKeySummary? {
        try? GoogleOnboarding.validate(saved.serviceAccountJson)
    }

    func retryGoogleRestore() {
        guard let saved = pendingGoogleRestore else { return }
        Task { await restoreGoogle(saved) }
    }

    /// MS Store Hub onboarding: validate the Azure AD triple locally, verify it
    /// through the core, remember the apps it can see.
    func installMicrosoft(tenantId: String, clientId: String, clientSecret: String, remember: Bool) async throws {
        // `validate` returns the trimmed ids; the trimmed secret is what the core
        // receives and what the Keychain remembers.
        let summary = try MicrosoftOnboarding.validate(tenantId: tenantId, clientId: clientId, clientSecret: clientSecret)
        let secret = clientSecret.trimmingCharacters(in: .whitespacesAndNewlines)
        let r = try await run {
            Rust.installMicrosoftCredentials(tenantId: summary.tenantId, clientId: summary.clientId,
                                            clientSecret: secret, remember: remember)
        }
        let checked = try Rust.checked(r)
        MicrosoftOnboarding.storeApps(MicrosoftOnboarding.apps(in: checked), defaults: UserDefaults.standard)
        if remember {
            try SecureStore.save(MicrosoftCredentialsHandoff(tenantId: summary.tenantId, clientId: summary.clientId,
                                                            clientSecret: secret, remember: remember),
                                 service: store.keychainService)
        }
        refreshState()
        loadApps()
    }

    func restoreMicrosoft(_ saved: MicrosoftCredentialsHandoff) async {
        for attempt in 0..<4 {
            do {
                try await installMicrosoft(tenantId: saved.tenantId, clientId: saved.clientId,
                                          clientSecret: saved.clientSecret, remember: saved.remember)
                pendingMicrosoftRestore = nil
                return
            } catch {
                if attempt == 3 {
                    pendingMicrosoftRestore = saved
                    lastError = "Saved app credentials could not be verified yet: \(error.localizedDescription)"
                    return
                }
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    /// The saved Azure AD credentials (if remembered), for the Settings row.
    var microsoftCredentials: MicrosoftCredentialsHandoff? {
        SecureStore.load(MicrosoftCredentialsHandoff.self, service: store.keychainService)
    }

    func retryMicrosoftRestore() {
        guard let saved = pendingMicrosoftRestore else { return }
        Task { await restoreMicrosoft(saved) }
    }

    func addCredentials(issuerId: String, keyId: String, p8: String, remember: Bool) async throws {
        let r = try await run { Rust.setCredentials(["issuerId": issuerId, "keyId": keyId, "p8": p8, "remember": remember]) }
        let checked = try Rust.checked(r)
        let apps = (checked["apps"] as? Int) ?? 0
        let handoff = CredentialsHandoff(issuerId: issuerId.trimmingCharacters(in: .whitespaces),
                                         keyId: keyId.trimmingCharacters(in: .whitespaces),
                                         p8: p8, remember: remember, apps: apps)
        if remember { try SecureStore.save(handoff) }
        refreshState()
    }

    func revoke(_ client: TrustedClient) {
        Task {
            _ = try? Rust.checked(try await run { Rust.revokeClient(client.id) })
            refreshState()
        }
    }

    // MARK: - settings

    func setDemo(_ on: Bool) {
        demo = on
        UserDefaults.standard.set(on, forKey: Keys.demo)
        Task {
            _ = try? Rust.checked(try await run { Rust.setDemo(on) })
            if on { loadApps() }
        }
    }

    func setPairingMode(_ mode: String) {
        pairingMode = mode
        UserDefaults.standard.set(mode, forKey: Keys.pairing)
        Task {
            _ = try? Rust.checked(try await run { Rust.setPairingMode(mode) })
            if running { advertise() }
        }
    }

    func clearActivity() {
        events = []
        stats = TelemetryStats(total: 0, ok: 0, error: 0, apiCalls: 0, avgMs: 0,
                               buckets: Array(repeating: 0, count: 24), bucketMs: 3_600_000, sinceMs: 0)
        _ = Rust.clearEvents()
    }

    func finishOnboarding() {
        needsOnboarding = false
        UserDefaults.standard.set(true, forKey: Keys.onboarded)
    }

    // MARK: - lifecycle

    func appDidEnterBackground() {
        guard running else { return }
        #if canImport(UIKit)
        // Ask for notification permission only when it becomes useful: the
        // first time the user leaves the app while the server is running.
        let center = UNUserNotificationCenter.current()
        center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
            guard granted else { return }
            let content = UNMutableNotificationContent()
            content.title = "\(self.store.displayName) is paused"
            content.body = "iOS pauses the server while the app is in the background. Return to keep serving your agents."
            let trigger = UNTimeIntervalNotificationTrigger(timeInterval: 1, repeats: false)
            center.add(UNNotificationRequest(identifier: "asc-hub-paused", content: content, trigger: trigger))
        }
        #endif
    }

    func appWillEnterForeground() {
        if running { refreshAddress(); refreshState() }
    }

    // MARK: - derived

    var connectedClients: [TrustedClient] { clients.filter { $0.connected == true } }
    var credentialSummary: String? {
        guard credentials.present else { return nil }
        var s = "Key \(credentials.keyId ?? "")"
        if let apps = credentials.apps { s += " · \(apps) apps" }
        return s
    }
}
