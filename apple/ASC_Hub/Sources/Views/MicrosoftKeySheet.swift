import SwiftUI

/// MS Store Hub onboarding sheet (R-IOS-1/R-IOS-2): the prerequisites checklist,
/// the Azure AD triple (tenant, client, secret), "verify & save". The values are
/// checked locally before they reach the core, then verified against the Store API.
struct MicrosoftKeySheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var tenantId = ""
    @State private var clientId = ""
    @State private var clientSecret = ""
    @State private var remember = true
    @State private var working = false
    @State private var error: String?
    @State private var showPrerequisites = true

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    DisclosureGroup("Before you start (3 console steps)", isExpanded: $showPrerequisites) {
                        ForEach(MicrosoftOnboarding.prerequisites) { p in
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
                    TextField("Directory (tenant) ID", text: $tenantId)
                        .font(Theme.mono).autocorrectionDisabled().textInputAutocapitalization(.never)
                    TextField("Application (client) ID", text: $clientId)
                        .font(Theme.mono).autocorrectionDisabled().textInputAutocapitalization(.never)
                    SecureField("Client secret value", text: $clientSecret)
                        .font(Theme.mono).autocorrectionDisabled().textInputAutocapitalization(.never)
                    Toggle("Remember on this \(DeviceInfo.noun)", isOn: $remember)
                } header: {
                    Text("Azure AD app credentials")
                } footer: {
                    Text("Microsoft Entra admin center > App registrations > your app > Certificates & secrets. What you save is sealed into the Secure Enclave; the secret only goes from this \(DeviceInfo.noun) to Microsoft's sign-in service, to mint access tokens.")
                }
                if working { ProgressView("Verifying with the Microsoft Store...") }
                if let error { Text(error).foregroundStyle(Theme.failure).font(.caption) }
            }
            .navigationTitle("Microsoft Store credentials")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Verify & save") { Task { await save() } }
                        .disabled(tenantId.isEmpty || clientId.isEmpty || clientSecret.isEmpty || working)
                }
            }
        }
    }

    private func save() async {
        do {
            _ = try MicrosoftOnboarding.validate(tenantId: tenantId, clientId: clientId, clientSecret: clientSecret)
        } catch {
            self.error = error.localizedDescription
            return
        }
        working = true
        defer { working = false }
        do {
            try await model.installMicrosoft(tenantId: tenantId, clientId: clientId,
                                             clientSecret: clientSecret, remember: remember)
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}
