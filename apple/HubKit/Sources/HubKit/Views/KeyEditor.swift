import AppKit
import SwiftUI

/// Drop a .p8 or choose it, type Key ID + Issuer ID, verify through the helper.
struct KeyEditorForm: View {
    @ObservedObject var model: HubModel
    var compact = true
    @State private var issuer = ""
    @State private var keyId = ""
    @State private var p8 = ""
    @State private var fileName: String?
    @State private var dropTargeted = false

    var body: some View {
        switch model.server {
        case .googlePlay:
            GoogleKeyEditorBody(model: model, compact: compact)
        case .microsoftStore:
            MicrosoftKeyEditorBody(model: model)
        case .appStoreConnect:
            appleBody
        }
    }

    private var appleBody: some View {
        VStack(alignment: .leading, spacing: 10) {
            dropZone
            HStack(spacing: 8) {
                TextField("Key ID (10 characters)", text: $keyId)
                    .textFieldStyle(.roundedBorder)
                TextField("Issuer ID", text: $issuer)
                    .textFieldStyle(.roundedBorder)
            }
            if let error = model.keyError {
                Text(error).font(.caption).foregroundStyle(Color.red).lineLimit(3)
            }
            HStack {
                if model.keyInfo != nil {
                    Button("Remove key") { model.removeKey() }.buttonStyle(.link)
                }
                Spacer()
                Button(model.busy ? "Checking…" : "Check key") {
                    Task { await model.saveKey(issuer: issuer, keyId: keyId, p8: p8) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(model.busy || keyId.isEmpty || issuer.isEmpty || p8.isEmpty)
            }
            Group {
                switch model.server {
                case .googlePlay:
                    Text("The service-account key stays on this Mac (app container, readable only by your account). Play Console Hub only sends it to googleapis.com.")
                case .microsoftStore:
                    Text("The app credentials stay on this Mac (app container, readable only by your account). MS Store Hub only sends the secret to login.microsoftonline.com.")
                case .appStoreConnect:
                    Text("The key stays on this Mac (app container, readable only by your account). ASC Hub only sends it to api.appstoreconnect.apple.com.")
                }
            }
            .font(.caption2).foregroundStyle(Color.secondary)
        }
    }

    private var dropZone: some View {
        HStack(spacing: 10) {
            Image(systemName: "doc.badge.plus")
                .font(.system(size: 22))
                .foregroundStyle(Color.accentColor)
            VStack(alignment: .leading, spacing: 2) {
                Text(fileName ?? "Drop the .p8 file here")
                    .font(.callout)
                Text("App Store Connect → Users and Access → Integrations → App Store Connect API")
                    .font(.caption2).foregroundStyle(Color.secondary)
                    .lineLimit(2)
            }
            Spacer()
            Button("Choose…") { chooseFile() }
        }
        .padding(10)
        .background(dropTargeted ? Color.accentColor.opacity(0.12) : Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(dropTargeted ? Color.accentColor : Color.gray.opacity(0.25), style: StrokeStyle(lineWidth: 1, dash: [4])))
        .onDrop(of: [.fileURL], isTargeted: $dropTargeted) { providers in
            guard let provider = providers.first else { return false }
            provider.loadDataRepresentation(forTypeIdentifier: "public.file-url") { data, _ in
                guard let data, let url = URL(dataRepresentation: data, relativeTo: nil) else { return }
                DispatchQueue.main.async { load(url) }
            }
            return true
        }
    }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.init(filenameExtension: "p8") ?? .data, .init(filenameExtension: "pem") ?? .data]
        panel.directoryURL = FileManager.default.homeDirectoryForCurrentUser
        if panel.runModal() == .OK, let url = panel.url { load(url) }
    }

    private func load(_ url: URL) {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return }
        p8 = text
        fileName = url.lastPathComponent
    }
}

/// Key editor shown from the popover (the popover itself is too small for the form).
@MainActor
enum KeyEditorWindow {
    static var window: NSWindow?

    static func show(_ model: HubModel) {
        if let window { window.makeKeyAndOrderFront(nil); return }
        let host = NSHostingView(rootView: VStack(alignment: .leading, spacing: 6) {
            Text(model.server.credentialsLabel).font(.headline)
            KeyEditorForm(model: model)
        }.padding(20).frame(width: 460))
        let w = NSWindow(contentRect: NSRect(origin: .zero, size: host.fittingSize), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        w.title = model.server.hubName
        w.contentView = host
        w.isReleasedWhenClosed = false
        w.center()
        w.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        window = w
    }
}

/// Play Console Hub: choose or paste the service-account JSON; it is validated
/// locally, then verified through the helper (same onboarding as iOS).
struct GoogleKeyEditorBody: View {
    @ObservedObject var model: HubModel
    var compact = true
    @State private var json = ""
    @State private var summary: GoogleKeySummary?
    @State private var fileName: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(fileName ?? "service-account.json").font(.caption).foregroundStyle(Color.secondary).lineLimit(1)
                Spacer()
                Button("Choose JSON…") { chooseFile() }
            }
            TextEditor(text: $json)
                .font(.system(.caption, design: .monospaced))
                .frame(height: compact ? 90 : 160)
                .border(Color.secondary.opacity(0.3))
                .onChange(of: json) { _ in validateLocally() }
            Text("The key's Cloud project needs the Google Play Android Developer API enabled, and the service account must be added in Play Console > Users and permissions with access to the app. The app list and vitals also need the Play Developer Reporting API.")
                .font(.caption2)
                .foregroundStyle(Color.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if let summary {
                Text("\(summary.clientEmail) · \(summary.projectId)")
                    .font(.caption).foregroundStyle(Color.secondary).lineLimit(2)
            }
            if let error = model.keyError {
                Text(error).font(.caption).foregroundStyle(Color.red).lineLimit(4)
            }
            HStack {
                if model.keyInfo != nil {
                    Button("Remove key") { model.removeKey() }.buttonStyle(.link)
                }
                Spacer()
                Button("Verify") { Task { await model.saveServiceAccount(json) } }
                    .disabled(summary == nil || model.busy)
            }
        }
    }

    private func validateLocally() {
        summary = try? GoogleOnboarding.validate(json)
    }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            model.keyError = "Could not read \(url.lastPathComponent)."
            return
        }
        fileName = url.lastPathComponent
        json = text
        validateLocally()
    }
}

/// MS Store Hub: type the Azure AD triple (tenant, client, secret); it is
/// validated locally, then verified through the helper (same onboarding as iOS).
struct MicrosoftKeyEditorBody: View {
    @ObservedObject var model: HubModel
    @State private var tenantId = ""
    @State private var clientId = ""
    @State private var clientSecret = ""
    @State private var summary: MicrosoftKeySummary?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField("Directory (tenant) ID", text: $tenantId)
                .font(.system(.caption, design: .monospaced))
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
            TextField("Application (client) ID", text: $clientId)
                .font(.system(.caption, design: .monospaced))
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
            SecureField("Client secret value", text: $clientSecret)
                .font(.system(.caption, design: .monospaced))
                .textFieldStyle(.roundedBorder)
            Text("Microsoft Entra admin center > App registrations > your app > Certificates & secrets. Then Partner Center > Account settings > User management > Add Azure AD application.")
                .font(.caption2).foregroundStyle(Color.secondary)
            if let summary {
                Text("\(summary.tenantId) · \(summary.clientId)")
                    .font(.caption).foregroundStyle(Color.secondary).lineLimit(2)
                    .textSelection(.enabled)
            }
            if let error = model.keyError {
                Text(error).font(.caption).foregroundStyle(Color.red).lineLimit(4)
            }
            HStack {
                if model.keyInfo != nil {
                    Button("Remove key") { model.removeKey() }.buttonStyle(.link)
                }
                Spacer()
                Button("Verify") {
                    Task { await model.saveAppCredentials(tenantId: tenantId, clientId: clientId, clientSecret: clientSecret) }
                }
                .disabled(summary == nil || model.busy)
            }
        }
        .onChange(of: tenantId) { _ in validateLocally() }
        .onChange(of: clientId) { _ in validateLocally() }
        .onChange(of: clientSecret) { _ in validateLocally() }
    }

    private func validateLocally() {
        summary = try? MicrosoftOnboarding.validate(tenantId: tenantId, clientId: clientId, clientSecret: clientSecret)
    }
}
