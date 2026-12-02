import AppKit
import Combine
import ServiceManagement

/// Everything the popover and the setup window show. All edits go through
/// `ConfigEditor` under the home grant; all mutations happen on the main actor.
@MainActor
final class HubModel: ObservableObject {
    enum Registration: Equatable {
        case none
        case ours
        /// Our entry exists but points at an old copy of the app.
        case needsRepair
        /// Our entry works but predates the `ASCHUB_CLIENT` marker (no Activity attribution).
        case needsUpdate
        /// An `appstore-connect` entry exists that we did not write.
        case foreign
    }

    struct ToolState: Identifiable, Equatable {
        let tool: Tool
        var installed: Bool
        var registration: Registration = .none
        var id: String { tool.id }
        var isOn: Bool {
            registration == .ours || registration == .needsRepair || registration == .needsUpdate
        }
        static func == (lhs: ToolState, rhs: ToolState) -> Bool {
            lhs.id == rhs.id && lhs.installed == rhs.installed && lhs.registration == rhs.registration
        }
    }

    @Published var tools: [ToolState] = []
    @Published var keyInfo: KeyInfo?
    @Published var showAll = false
    @Published var launchAtLogin: Bool
    @Published var busy = false
    /// One-line toast shown under the header for a few seconds.
    @Published var notice: String?
    @Published var keyError: String?
    /// Newest first; what the helper logged to the container (Activity).
    @Published var activity: [ActivityEvent] = []

    let access: SandboxAccess
    let defaults: UserDefaults
    private var noticeTimer: Timer?
    private var activityTimer: Timer?
    private let activityLimit = 200

    static let accessMessage = "ASC Hub needs access to your home folder to add itself to Claude Code, Cursor, Codex and the other tools you switch on. It only edits their MCP configuration files and keeps a backup of each."

    init(access: SandboxAccess? = nil, defaults: UserDefaults = .standard) {
        // Resolve the @MainActor-isolated default here, not in the signature.
        self.access = access ?? SandboxAccess()
        self.defaults = defaults
        launchAtLogin = SMAppService.mainApp.status == .enabled
        refresh()
    }

    // MARK: derived

    var helperPath: String { Helper.url.path }
    var helperAvailable: Bool { Helper.exists }
    var homeGranted: Bool { access.granted }
    var registeredCount: Int { tools.filter(\.isOn).count }
    var ready: Bool { keyInfo != nil && registeredCount > 0 }
    var detected: [ToolState] { tools.filter(\.installed) }
    var needsRepairCount: Int { tools.filter { $0.registration == .needsRepair }.count }
    var needsUpdateCount: Int { tools.filter { $0.registration == .needsUpdate }.count }
    /// Tool calls only (initialize / tools/list / ping are hidden).
    var calls: [ActivityEvent] { activity.filter { !$0.isProtocol } }

    var repairButtonTitle: String {
        let n = needsRepairCount + needsUpdateCount
        if needsRepairCount > 0 {
            return "Repair \(n) moved entr\(n == 1 ? "y" : "ies")"
        }
        return "Enable Activity in \(n) tool\(n == 1 ? "" : "s")"
    }

    var statusTitle: String {
        if keyInfo == nil { return registeredCount > 0 ? "Needs key" : "Set up" }
        return registeredCount > 0 ? "Ready" : "Not registered"
    }

    var statusLine: String {
        if keyInfo == nil { return "Add your App Store Connect key" }
        return "Registered in \(registeredCount) tool\(registeredCount == 1 ? "" : "s")"
    }

    // MARK: refresh

    func refresh() {
        let home = SandboxAccess.realHome
        let helper = helperPath
        tools = ToolRegistry.all.map { tool in
            let installed = Detector.isInstalled(tool, home: home)
            var registration: Registration = .none
            if access.granted,
               let result = try? access.withHomeAccess({ home in try ConfigEditor.inspect(tool, home: home, helperPath: helper) }) {
                switch result.state {
                case .none: registration = .none
                case .ours:
                    registration = result.needsRepair ? .needsRepair : (result.tagged ? .ours : .needsUpdate)
                case .foreign: registration = .foreign
                }
            }
            return ToolState(tool: tool, installed: installed, registration: registration)
        }
        keyInfo = CredentialStore.loadInfo()
        refreshActivity()
    }

    // MARK: activity

    func refreshActivity() {
        activity = ActivityStore.recent(limit: activityLimit)
    }

    /// Re-read the activity log every 2 s while the popover or the Activity window is open.
    func startActivityPolling() {
        activityTimer?.invalidate()
        refreshActivity()
        activityTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.refreshActivity() }
        }
    }

    func stopActivityPolling() {
        activityTimer?.invalidate()
        activityTimer = nil
    }

    // MARK: consent

    /// True when we can edit files under the home folder (asks once if needed).
    @discardableResult
    func ensureAccess() -> Bool {
        if access.granted { return true }
        do {
            try access.requestAccess(message: Self.accessMessage)
            refresh()
            return true
        } catch let error as SandboxError {
            if case .wrongFolder = error { show(error.errorDescription ?? "") }
            return false
        } catch {
            return false
        }
    }

    // MARK: tools

    func setOn(_ on: Bool, _ state: ToolState) {
        guard !busy else { return }
        guard ensureAccess() else {
            show("Home folder access is needed to edit MCP config files.")
            return
        }
        busy = true
        defer { busy = false }
        let helper = helperPath
        do {
            try access.withHomeAccess { home in
                if on {
                    try ConfigEditor.register(state.tool, home: home, helperPath: helper)
                } else {
                    try ConfigEditor.unregister(state.tool, home: home, helperPath: helper)
                }
            }
            show(on ? "Restart \(state.tool.name) to load the server." : "Removed from \(state.tool.name).")
        } catch {
            show((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)
        }
        refresh()
    }

    func repair(_ state: ToolState) {
        setOn(true, state)
    }

    func restoreBackup(_ state: ToolState) {
        guard ensureAccess() else { return }
        do {
            try access.withHomeAccess { home in try ConfigEditor.restoreLatestBackup(state.tool, home: home) }
            show("Restored the previous \(state.tool.name) config.")
        } catch {
            show((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)
        }
        refresh()
    }

    func configURL(_ state: ToolState) -> URL {
        SandboxAccess.realHome.appendingPathComponent(state.tool.configPath)
    }

    func snippet(_ state: ToolState) -> String {
        ConfigEditor.snippet(state.tool, helperPath: helperPath)
    }

    func copySnippet(_ state: ToolState) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(snippet(state), forType: .string)
        show("Config copied — paste it into \(state.tool.name).")
    }

    func revealConfig(_ state: ToolState) {
        let url = configURL(state)
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    // MARK: key

    func saveKey(issuer: String, keyId: String, p8: String) async -> Bool {
        let key = APIKey(issuerId: issuer.trimmingCharacters(in: .whitespacesAndNewlines),
                         keyId: keyId.trimmingCharacters(in: .whitespacesAndNewlines),
                         p8: p8)
        busy = true
        defer { busy = false }
        do {
            let info = try await CredentialStore.check(key)
            CredentialStore.saveInfo(info)
            keyInfo = info
            keyError = nil
            show("Key verified · \(info.apps) apps")
            return true
        } catch {
            keyError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            return false
        }
    }

    func removeKey() {
        CredentialStore.delete()
        keyInfo = nil
        show("Key removed.")
    }

    // MARK: app

    func setLaunchAtLogin(_ on: Bool) {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            launchAtLogin = on
        } catch {
            show(error.localizedDescription)
        }
    }

    var didSetup: Bool {
        get { defaults.bool(forKey: "didSetup") }
        set { defaults.set(newValue, forKey: "didSetup") }
    }

    func repairAll() {
        for state in tools where state.registration == .needsRepair || state.registration == .needsUpdate { repair(state) }
    }

    // MARK: notice

    func show(_ text: String) {
        notice = text
        noticeTimer?.invalidate()
        noticeTimer = Timer.scheduledTimer(withTimeInterval: 6, repeats: false) { [weak self] _ in
            Task { @MainActor in self?.notice = nil }
        }
    }
}
