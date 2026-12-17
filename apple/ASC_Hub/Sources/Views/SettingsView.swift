import SwiftUI

struct SettingsView: View {
    @EnvironmentObject var model: AppModel
    @AppStorage("asc-hub.appearance") private var appearance = "system"
    @State private var showAddKey = false
    @State private var showGoogleKey = false
    @State private var showMicrosoftKey = false
    @State private var confirmForget = false
    @State private var revokeTarget: TrustedClient?

    var body: some View {
        NavigationStack {
            Form {
                Section("Server") {
                    HStack { Text("Status"); Spacer(); Text(model.running ? "Running · port \(model.port)" : "Stopped").foregroundStyle(.secondary) }
                    HStack { Text("Address"); Spacer(); Text(model.address).font(Theme.mono).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle) }
                    Picker("Pairing requests", selection: Binding(get: { model.pairingMode }, set: { model.setPairingMode($0) })) {
                        Text("Ask (Face ID)").tag("ask")
                        Text("Off").tag("off")
                    }
                    Toggle("Demo mode", isOn: Binding(get: { model.demo }, set: { model.setDemo($0) }))
                }
                Section(model.store.keyLabel) {
                    if model.store == .googlePlay, let saved = model.pendingGoogleRestore ?? model.googleCredentials {
                        HStack { Text("Service account"); Spacer(); Text(model.googleKeySummary(saved)?.clientEmail ?? "").font(Theme.mono).font(.caption).lineLimit(1).truncationMode(.middle) }
                    }
                    if model.store == .microsoftStore, let saved = model.pendingMicrosoftRestore ?? model.microsoftCredentials {
                        HStack { Text("App credentials"); Spacer(); Text(saved.clientId).font(Theme.mono).font(.caption).lineLimit(1).truncationMode(.middle) }
                    }
                    if model.pendingGoogleRestore != nil || model.pendingMicrosoftRestore != nil {
                        Button("Retry the saved key") { model.retryGoogleRestore(); model.retryMicrosoftRestore() }
                    }
                    if model.credentials.present {
                        HStack { Text(model.store == .microsoftStore ? "Client ID" : "Key ID"); Spacer(); Text(model.credentials.keyId ?? "").font(Theme.mono) }
                        HStack { Text("Issuer"); Spacer(); Text(model.credentials.issuerId ?? "").font(Theme.mono).font(.caption).lineLimit(1).truncationMode(.middle) }
                        if let apps = model.credentials.apps { HStack { Text("Verified"); Spacer(); Text("\(apps) apps").foregroundStyle(.secondary) } }
                        HStack { Text("Storage"); Spacer(); Text(model.hardwareBacked ? "Secure Enclave + Keychain" : "Keychain").foregroundStyle(.secondary) }
                        Button("Forget key", role: .destructive) { confirmForget = true }
                    } else {
                        switch model.store {
                        case .googlePlay:
                            Text("No service account on this \(DeviceInfo.noun).").foregroundStyle(.secondary)
                        case .microsoftStore:
                            Text("No app credentials on this \(DeviceInfo.noun).").foregroundStyle(.secondary)
                        case .appStoreConnect:
                            Text("No key on this \(DeviceInfo.noun).").foregroundStyle(.secondary)
                        }
                    }
                    Button {
                        switch model.store {
                        case .googlePlay: showGoogleKey = true
                        case .microsoftStore: showMicrosoftKey = true
                        case .appStoreConnect: showAddKey = true
                        }
                    } label: {
                        switch model.store {
                        case .googlePlay: Label("Add service-account key", systemImage: "plus")
                        case .microsoftStore: Label("Add app credentials", systemImage: "plus")
                        case .appStoreConnect: Label("Add key manually", systemImage: "plus")
                        }
                    }
                    .coachAnchor("settings.key")
                }
                Section("Guide") {
                    Button {
                        UserDefaults.standard.set(false, forKey: HubTour.doneKey)
                        model.needsOnboarding = true
                    } label: {
                        Label("Replay the intro tour", systemImage: "rectangle.on.rectangle.angled")
                    }
                }
                Section("Trusted clients") {
                    if model.clients.isEmpty {
                        Text("No paired clients yet.").foregroundStyle(.secondary)
                    }
                    ForEach(model.clients) { c in
                        VStack(alignment: .leading, spacing: 2) {
                            HStack { Text(c.name).font(.subheadline.weight(.medium)); Spacer(); if c.connected == true { Pill(text: "connected") } }
                            Text([c.platform, c.ip, c.clientVersion].compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary)
                            if let d = c.lastUsed { Text("last used " + relativeTime(d)).font(.caption2).foregroundStyle(.tertiary) }
                        }
                        .swipeActions { Button("Revoke", role: .destructive) { revokeTarget = c } }
                    }
                    if !model.clients.isEmpty {
                        Text("Revoking a client makes its device token invalid; it must pair again.").font(.caption).foregroundStyle(.secondary)
                    }
                }
                Section("Appearance") {
                    Picker("Appearance", selection: $appearance) {
                        Text("System").tag("system")
                        Text("Dark").tag("dark")
                        Text("Light").tag("light")
                    }
                }
                Section("About") {
                    HStack { Text("Version"); Spacer(); Text(DeviceInfo.appVersion).foregroundStyle(.secondary) }
                    HStack { Text("Core"); Spacer(); Text("\(model.store.coreBinaryName) \(model.coreVersion)").font(Theme.mono).font(.caption).foregroundStyle(.secondary) }
                    Link("Open-source MCP server", destination: URL(string: "https://github.com/topcheer/appstore-connect-mcp")!)
                    Text(model.store.affiliationNote).font(.caption).foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Settings")
            .sheet(isPresented: $showAddKey) { AddKeySheet() }
            .sheet(isPresented: $showGoogleKey) { GoogleKeySheet() }
            .sheet(isPresented: $showMicrosoftKey) { MicrosoftKeySheet() }
            .sheet(isPresented: $confirmForget) {
                ConfirmSheet(title: "Forget the \(model.store.keyLabel)?",
                             message: "The key is removed from this \(DeviceInfo.noun) immediately. Paired clients will fail until a new key is paired.",
                             destructive: "Forget key") { model.forgetCredentials() }
            }
            .sheet(item: $revokeTarget) { c in
                ConfirmSheet(title: "Revoke \(c.name)?", message: "Its device token stops working right away.", destructive: "Revoke") { model.revoke(c) }
            }
        }
    }
}

struct AddKeySheet: View {
    @Environment(\.dismiss) var dismiss
    @EnvironmentObject var model: AppModel
    @State private var keyId = ""
    @State private var issuerId = ""
    @State private var p8 = ""
    @State private var remember = true
    @State private var working = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                Section("Team key from App Store Connect → Users and Access → Integrations") {
                    TextField("Key ID (10 chars)", text: $keyId).font(Theme.mono).autocorrectionDisabled()
                    TextField("Issuer ID", text: $issuerId).font(Theme.mono).autocorrectionDisabled()
                    TextEditor(text: $p8)
                        .font(Theme.mono).font(.caption).frame(minHeight: 120)
                        .autocorrectionDisabled()
                    Toggle("Remember on this \(DeviceInfo.noun)", isOn: $remember)
                }
                if let error { Text(error).foregroundStyle(Theme.failure).font(.caption) }
                Button {
                    working = true
                    Task {
                        do { try await model.addCredentials(issuerId: issuerId, keyId: keyId, p8: p8, remember: remember); dismiss() }
                        catch { self.error = error.localizedDescription }
                        working = false
                    }
                } label: { if working { ProgressView() } else { Text("Verify & save") } }
                .disabled(working || keyId.isEmpty || issuerId.isEmpty || p8.isEmpty)
            }
            .navigationTitle("Add key")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}
