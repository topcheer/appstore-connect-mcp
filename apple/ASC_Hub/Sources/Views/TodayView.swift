import SwiftUI

struct TodayView: View {
    @EnvironmentObject var model: AppModel
    @State private var showPairHelp = false
    @State private var confirmForget = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    header
                    serverCard
                    if model.credentials.present || model.demo { suggestionsCard }
                    credentialsCard
                    statsCard
                    if !model.clients.isEmpty { clientsCard }
                }
                .padding()
            }
            .background(Theme.background.ignoresSafeArea())
            .navigationTitle("Today")
            .sheet(isPresented: $showPairHelp) { PairHelpSheet() }
            .sheet(isPresented: $confirmForget) {
                ConfirmSheet(title: "Forget the \(model.store.keyLabel)?",
                             message: model.store.hasInAppOnboarding
                                 ? "Paired clients keep working until you restart; new calls will fail until \(model.store.keyPhrase) is added again. It is removed from this \(DeviceInfo.noun)."
                                 : "Paired clients keep working until you restart; new calls will fail until a key is paired again. The key is removed from this \(DeviceInfo.noun).",
                             destructive: model.store == .microsoftStore ? "Forget credentials" : "Forget key") { model.forgetCredentials() }
            }
        }
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 2) {
                Text(Date.now, format: .dateTime.weekday(.wide).day().month(.wide))
                    .font(.subheadline).foregroundStyle(.secondary)
                Text(model.connectedClients.isEmpty
                     ? (model.running ? "Server is live — pair your Mac" : "Server is stopped")
                     : "\(model.connectedClients.count) agent\(model.connectedClients.count == 1 ? "" : "s") connected")
                    .font(.title2.weight(.bold))
            }
            Spacer()
            Pill(text: model.running ? "Live" : "Offline", color: model.running ? Theme.success : .secondary)
        }
    }

    private var serverCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 16) {
                    PowerButton(running: model.running, busy: model.busy) { model.toggleServer() }
                        .coachAnchor("power")
                    VStack(alignment: .leading, spacing: 4) {
                        Text(model.running ? "Server running" : "Server stopped")
                            .font(.headline)
                        Text(model.address.isEmpty ? "port \(model.port)" : model.address)
                            .font(Theme.mono).font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .onTapGesture { if !model.address.isEmpty { copyToClipboard(model.address); model.showToast("Address copied") } }
                        HStack(spacing: 6) {
                            Image(systemName: model.bonjourActive ? "bonjour" : "antenna.radiowaves.left.and.right.slash")
                                .font(.caption2)
                            Text(model.bonjourActive ? "Discoverable on your Wi‑Fi" : "Use the address above")
                                .font(.caption2)
                        }
                        .foregroundStyle(.secondary)
                    }
                }
                if let err = model.lastError {
                    Text(err).font(.caption).foregroundStyle(Theme.failure)
                }
                Divider()
                HStack {
                    Text("Pairing").font(.subheadline)
                    Spacer()
                    Picker("Pairing", selection: Binding(get: { model.pairingMode }, set: { model.setPairingMode($0) })) {
                        Text("Ask").tag("ask")
                        Text("Off").tag("off")
                    }
                    .pickerStyle(.segmented).frame(width: 140)
                }
                Button { showPairHelp = true } label: {
                    HStack {
                        Image(systemName: "laptopcomputer.and.iphone")
                        Text("Pair your Mac — 1 line of config")
                        Spacer()
                        Image(systemName: "chevron.right").font(.caption)
                    }
                    .font(.subheadline.weight(.medium))
                }
                .buttonStyle(.plain)
                .foregroundStyle(Theme.accent)
                .coachAnchor("pair")
            }
        }
    }

    private var suggestionsCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Image(systemName: "sparkles").foregroundStyle(Theme.accent)
                    Text("Next steps").font(.headline)
                    Spacer()
                    if !model.apps.isEmpty {
                        Menu {
                            ForEach(model.apps) { app in
                                Button(app.name) { model.selectApp(app) }
                            }
                        } label: {
                            HStack(spacing: 4) {
                                Text(model.selectedApp?.name ?? "Choose app").lineLimit(1)
                                Image(systemName: "chevron.up.chevron.down").font(.caption2)
                            }
                            .font(.subheadline.weight(.medium))
                        }
                    }
                }
                if let state = model.suggestionsFor, let b = state.latestBuild {
                    HStack(spacing: 6) {
                        Image(systemName: "shippingbox").font(.caption2)
                        Text("Latest build \(b.version) · \(b.processingState.lowercased())").font(.caption)
                        if let v = state.draftVersion { Text("· v\(v.versionString) \(v.appVersionState.replacingOccurrences(of: "_", with: " ").lowercased())").font(.caption) }
                    }
                    .foregroundStyle(.secondary)
                }
                if model.suggestionsLoading && model.suggestions.isEmpty {
                    HStack { ProgressView(); Text("Checking your app…").font(.caption).foregroundStyle(.secondary) }
                } else if model.suggestions.isEmpty {
                    Text("Nothing to do — everything looks ready.").font(.subheadline).foregroundStyle(.secondary)
                } else {
                    ForEach(model.suggestions.prefix(4)) { s in
                        NavigationLink {
                            RecipeDetailView(id: s.recipeId, initialArgs: recipeArgs(for: s))
                        } label: {
                            HStack(alignment: .top, spacing: 10) {
                                Image(systemName: icon(for: s.recipeId)).frame(width: 20).foregroundStyle(Theme.accent)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(s.title).font(.subheadline.weight(.medium)).foregroundStyle(.primary)
                                    Text(s.reason).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                                }
                                Spacer()
                                Image(systemName: "chevron.right").font(.caption2).foregroundStyle(.tertiary)
                            }
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    /// Prefill recipe arguments from the inspected app state where we know them.
    private func recipeArgs(for s: Suggestion) -> [String: String] {
        guard let state = model.suggestionsFor else { return [:] }
        var args: [String: String] = ["app_id": state.appId]
        if let v = state.draftVersion {
            args["version_id"] = v.id
            args["platform"] = "IOS"
        }
        return args
    }

    private func icon(for recipe: String) -> String {
        switch recipe {
        case "find-latest-build": return "clock.arrow.circlepath"
        case "replace-build-on-version": return "arrow.triangle.2.circlepath"
        case "submit-for-review": return "paperplane"
        case "update-store-listing": return "doc.text"
        case "create-iap", "create-subscription": return "cart"
        case "testflight-distribute": return "airplane"
        default: return "sparkles"
        }
    }

    private var credentialsCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Image(systemName: "key.fill").foregroundStyle(Theme.accent)
                    Text(model.store.keyLabel).font(.headline)
                    Spacer()
                    if model.credentials.present {
                        if model.hardwareBacked { Pill(text: "Secure Enclave") } else { Pill(text: "Keychain", color: .secondary) }
                    } else if model.demo { Pill(text: "Demo", color: Theme.warning) }
                }
                if model.demo && !model.credentials.present {
                    Text("Demo \(model.store.keyPhrase) · \(model.store == .microsoftStore ? "Contoso sample apps" : "Orbit Labs") — calls are answered from fixtures, nothing reaches \(model.store.vendorName).")
                        .font(.subheadline).foregroundStyle(.secondary)
                    Text("Switch off Demo mode in Settings to use your own \(model.store == .microsoftStore ? "app credentials" : "key").").font(.caption).foregroundStyle(.secondary)
                } else if model.credentials.present {
                    Text(model.credentialSummary ?? "").font(Theme.mono).font(.callout)
                    if model.credentials.remember { Text("Saved on this \(DeviceInfo.noun) · opened only by this app to answer requests. Paired clients never receive it.").font(.caption).foregroundStyle(.secondary) }
                    else { Text("Session only · forgotten when the server stops").font(.caption).foregroundStyle(.secondary) }
                    Button(model.store == .microsoftStore ? "Forget credentials" : "Forget key", role: .destructive) { confirmForget = true }.font(.subheadline)
                } else if model.pendingRestore != nil || model.pendingGoogleRestore != nil || model.pendingMicrosoftRestore != nil {
                    HStack {
                        Image(systemName: "arrow.clockwise.circle").foregroundStyle(Theme.warning)
                        Text("Saved \(model.store.keyPhrase) not verified yet (network was not ready at launch).").font(.subheadline)
                        Spacer()
                        Button("Retry") { model.retryRestore(); model.retryGoogleRestore(); model.retryMicrosoftRestore() }.buttonStyle(.bordered)
                    }
                } else if model.store == .microsoftStore {
                    Text("No app credentials on this \(DeviceInfo.noun) yet. Add your Azure AD app in Settings — every paired agent can then work on your Store apps.")
                        .font(.subheadline).foregroundStyle(.secondary)
                } else {
                    Text("No key on this \(DeviceInfo.noun) yet. Pair your Mac and its key is sent here over an encrypted handshake — or add one manually in Settings.")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
            }
        }
    }

    private var statsCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    SectionTitle(text: "Calls")
                    Spacer()
                    Text("last 24 h").font(.caption2).foregroundStyle(.secondary)
                }
                HStack(spacing: 24) {
                    Stat(value: "\(model.stats.total)", label: "Calls", color: .primary)
                    Stat(value: model.stats.total == 0 ? "—" : "\(Int(model.stats.successRate * 100))%", label: "Success", color: Theme.success)
                    Stat(value: "\(model.stats.error)", label: "Failed", color: model.stats.error > 0 ? Theme.failure : .secondary)
                    Stat(value: model.stats.total == 0 ? "—" : formatDuration(model.stats.avgMs), label: "Avg", color: .primary)
                }
                MiniBars(values: model.stats.buckets)
                    .frame(height: 44)
            }
        }
    }

    private var clientsCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 10) {
                SectionTitle(text: "Paired clients")
                ForEach(model.clients) { c in
                    HStack {
                        StatusDot(ok: c.connected == true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(c.name).font(.subheadline.weight(.medium))
                            Text([c.ip, c.platform].compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Text(c.connected == true ? "connected" : "idle").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
    }
}

struct Stat: View {
    let value: String
    let label: String
    let color: Color
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(value).font(.title3.weight(.bold)).foregroundStyle(color).contentTransition(.numericText())
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
    }
}

struct PowerButton: View {
    let running: Bool
    let busy: Bool
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            ZStack {
                Circle()
                    .fill(running ? AnyShapeStyle(Theme.gradient) : AnyShapeStyle(Color.primary.opacity(0.08)))
                    .frame(width: 72, height: 72)
                if running {
                    Circle().stroke(Theme.accent.opacity(0.35), lineWidth: 2).frame(width: 84, height: 84)
                        .scaleEffect(busy ? 0.9 : 1)
                }
                Image(systemName: "power")
                    .font(.system(size: 28, weight: .semibold))
                    .foregroundStyle(running ? .white : .primary)
            }
        }
        .buttonStyle(.plain)
        .disabled(busy)
        .animation(.spring(response: 0.35, dampingFraction: 0.7), value: running)
    }
}

struct PairHelpSheet: View {
    @Environment(\.dismiss) var dismiss
    @EnvironmentObject var model: AppModel
    private var snippet: String {
        switch model.store {
        case .googlePlay:
            """
            "google-play": {
              "command": "npx",
              "args": ["-y", "@ggaiteam/google-play-mcp@latest", "--mobile"]
            }
            """
        case .microsoftStore:
            """
            "microsoft-store": {
              "command": "npx",
              "args": ["-y", "@ggaiteam/microsoft-store-mcp@latest", "--mobile"]
            }
            """
        case .appStoreConnect:
            """
            "appstore-connect": {
              "command": "npx",
              "args": ["-y", "@ggaiteam/appstore-connect-mcp@latest", "--mobile"]
            }
            """
        }
    }
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    step(1, "Same Wi‑Fi", "Your Mac and this \(DeviceInfo.noun) must be on the same network.")
                    step(2, "Add one config block", "In ggcode, Claude Desktop, Cursor or VS Code, point the \(model.store.providerID) server at the bridge. It discovers this \(DeviceInfo.noun) automatically.")
                    Text(snippet)
                        .font(Theme.mono).font(.caption)
                        .padding(12)
                        .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 10))
                        .textSelection(.enabled)
                    Button { copyToClipboard(snippet); model.showToast("Copied") } label: {
                        Label("Copy config", systemImage: "doc.on.doc")
                    }
                    .buttonStyle(.borderedProminent)
                    step(3, "Approve once", "The first connection shows a pairing request here. Approve with Face ID — your \(model.store.keyPhrase) is sent encrypted and stays on this \(DeviceInfo.noun).")
                    Text("Direct HTTP clients can also connect to \(model.address) with the device token issued at pairing.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                .padding()
            }
            .navigationTitle("Pair your Mac")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
    private func step(_ n: Int, _ title: LocalizedStringKey, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Text("\(n)").font(.subheadline.weight(.bold)).foregroundStyle(.white)
                .frame(width: 26, height: 26).background(Theme.gradient, in: Circle())
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.subheadline.weight(.semibold))
                Text(text).font(.subheadline).foregroundStyle(.secondary)
            }
        }
    }
}

struct ConfirmSheet: View {
    @Environment(\.dismiss) var dismiss
    let title: String
    let message: String
    let destructive: String
    let action: () -> Void
    var body: some View {
        VStack(spacing: 18) {
            Image(systemName: "exclamationmark.triangle.fill").font(.largeTitle).foregroundStyle(Theme.warning)
            Text(title).font(.title3.weight(.semibold)).multilineTextAlignment(.center)
            Text(message).font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
            Button(role: .destructive) { action(); dismiss() } label: { Text(destructive).frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent)
            Button("Cancel") { dismiss() }
        }
        .padding(28)
        .presentationDetents([.height(300)])
    }
}
