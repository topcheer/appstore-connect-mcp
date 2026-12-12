import SwiftUI
import UniformTypeIdentifiers

/// Play Console Hub onboarding sheet (R-IOS-1/R-IOS-2): the prerequisites
/// checklist, a JSON file picker or pasted key, "verify & save". The key is
/// checked locally before it reaches the core, then verified against Google.
struct GoogleKeySheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var showImporter = false
    @State private var remember = true
    @State private var working = false
    @State private var error: String?
    @State private var showPrerequisites = true
    @State private var notice: String?
    @State private var savedWithNoApp = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    DisclosureGroup("Before you start (3 console steps)", isExpanded: $showPrerequisites) {
                        ForEach(GoogleOnboarding.prerequisites) { p in
                            Button { UIApplication.shared.open(p.url) } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(p.title).font(.subheadline.weight(.medium))
                                    Text(p.detail).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                Section {
                    TextEditor(text: $text)
                        .font(Theme.mono).font(.caption).frame(minHeight: 120)
                        .autocorrectionDisabled()
                    Button { showImporter = true } label: { Label("Choose the JSON file", systemImage: "folder") }
                    Toggle("Remember on this iPhone", isOn: $remember)
                } header: {
                    Text("Service-account key")
                } footer: {
                    Text("Google Cloud > IAM & Admin > Service accounts > Keys > Add key > JSON. The file is sealed into the Secure Enclave and never leaves this iPhone.")
                }
                if working { ProgressView("Verifying with Google...") }
                if let error { Text(error).foregroundStyle(Theme.failure).font(.caption) }
                if let notice {
                    Label(notice, systemImage: "exclamationmark.triangle.fill").font(.caption).foregroundStyle(Theme.warning)
                }
            }
            .navigationTitle("Google Play key")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(savedWithNoApp ? "Close" : "Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Verify & save") { Task { await save() } }
                        .disabled(text.isEmpty || working)
                }
            }
            .fileImporter(isPresented: $showImporter, allowedContentTypes: [.json], allowsMultipleSelection: false) { result in
                guard case .success(let urls) = result, let url = urls.first else { return }
                let access = url.startAccessingSecurityScopedResource()
                defer { if access { url.stopAccessingSecurityScopedResource() } }
                if let contents = try? String(contentsOf: url, encoding: .utf8) {
                    text = contents
                    error = nil
                } else {
                    error = "That file could not be read."
                }
            }
        }
    }

    private func save() async {
        do {
            _ = try GoogleOnboarding.validate(text)
        } catch {
            self.error = error.localizedDescription
            return
        }
        working = true
        defer { working = false }
        do {
            let result = try await model.installGoogle(serviceAccountJson: text, remember: remember)
            if result.apps == 0 {
                // Verified and saved, but nothing to list: say why and how to grant access
                // instead of closing silently (the same hint the Mac hub shows).
                savedWithNoApp = true
                notice = result.warnings.first ?? GoogleOnboarding.noAppHint
                return
            }
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}
