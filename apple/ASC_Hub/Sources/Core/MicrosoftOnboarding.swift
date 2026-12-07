import Foundation

/// What the Azure AD app credentials must contain; checked on the phone before
/// the triple reaches the core so a typo fails fast with a precise message
/// (R-IOS-1). Mirrors HubKit's MicrosoftOnboarding for the Mac hub.
struct MicrosoftKeySummary: Equatable {
    var tenantId: String
    var clientId: String
}

enum MicrosoftOnboardingError: LocalizedError, Equatable {
    case missingField(String)
    case notAGuid(String)

    var errorDescription: String? {
        switch self {
        case .missingField(let field):
            return "The app credentials have no \(field). Copy it from the app registration in Microsoft Entra ID."
        case .notAGuid(let field):
            return "\(field) is not a GUID (8-4-4-4-12 hex digits, like 00000000-0000-0000-0000-000000000000)."
        }
    }
}

/// Onboarding for the MS Store Hub: the prerequisites checklist, the local
/// validation of the Azure AD triple, and the apps the verified app can see.
enum MicrosoftOnboarding {
    struct Prerequisite: Identifiable {
        let id: String
        let title: String
        let detail: String
        let url: URL
    }

    /// The console steps Microsoft requires before an Azure AD app can call the
    /// submission API; each row opens the matching page.
    static let prerequisites: [Prerequisite] = [
        Prerequisite(id: "tenant", title: "Register an app in Microsoft Entra ID",
                     detail: "Entra admin center > App registrations > New registration. Note the Directory (tenant) ID and the Application (client) ID.",
                     url: URL(string: "https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade")!),
        Prerequisite(id: "secret", title: "Create a client secret",
                     detail: "App registration > Certificates & secrets > New client secret. Copy the secret Value, not its ID.",
                     url: URL(string: "https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade")!),
        Prerequisite(id: "link", title: "Associate the app with Partner Center",
                     detail: "Partner Center > Account settings > User management > Add Azure AD application, with the permissions it needs.",
                     url: URL(string: "https://partner.microsoft.com/dashboard")!),
    ]

    /// The portal shows GUIDs in braces and upper case: trim the braces before
    /// lowercasing (braces would break the token URL).
    static func validate(tenantId: String, clientId: String, clientSecret: String) throws -> MicrosoftKeySummary {
        let tenant = normalizeGuid(tenantId)
        let client = normalizeGuid(clientId)
        let secret = clientSecret.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !tenant.isEmpty else { throw MicrosoftOnboardingError.missingField("tenant ID") }
        guard !client.isEmpty else { throw MicrosoftOnboardingError.missingField("client ID") }
        guard !secret.isEmpty else { throw MicrosoftOnboardingError.missingField("client secret") }
        guard isGuid(tenant) else { throw MicrosoftOnboardingError.notAGuid("The tenant ID") }
        guard isGuid(client) else { throw MicrosoftOnboardingError.notAGuid("The client ID") }
        return MicrosoftKeySummary(tenantId: tenant, clientId: client)
    }

    static func normalizeGuid(_ s: String) -> String {
        s.trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "{}"))
            .lowercased()
    }

    /// Directory and application ids are GUIDs; braces and upper case are tolerated.
    static func isGuid(_ s: String) -> Bool {
        let trimmed = s.trimmingCharacters(in: CharacterSet(charactersIn: "{}"))
        let parts = trimmed.split(separator: "-", omittingEmptySubsequences: false).map(String.init)
        guard parts.count == 5, [8, 4, 4, 4, 12] == parts.map(\.count) else { return false }
        return parts.allSatisfy { $0.allSatisfy { $0.isHexDigit } }
    }

    /// `appsList` of the core's credentials check: Partner Center app objects
    /// with `id` and `primaryName`. Entries without an id are skipped.
    static func apps(in check: [String: Any]) -> [AppSummary] {
        let rawList: [Any] = (check["appsList"] as? [Any]) ?? []
        return rawList.compactMap { raw -> AppSummary? in
            guard let entry = raw as? [String: Any],
                  let id = (entry["id"] as? String).flatMap({ $0.isEmpty ? nil : $0 }) else { return nil }
            let name = (entry["primaryName"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? id
            return AppSummary(id: id, name: name, bundleId: (entry["packageFamilyName"] as? String) ?? id)
        }
    }

    /// The apps the last verified credentials could see, and the Store ID the
    /// user picked (per store, in UserDefaults).
    static let selectedAppKey = "ms-store-hub.selected-app"
    static let appsKey = "ms-store-hub.apps"

    static func storedApps(defaults: UserDefaults) -> [AppSummary] {
        guard let data = defaults.data(forKey: appsKey),
              let apps = try? JSONDecoder().decode([AppSummary].self, from: data) else { return [] }
        return apps
    }

    static func storeApps(_ apps: [AppSummary], defaults: UserDefaults) {
        if let data = try? JSONEncoder().encode(apps) {
            defaults.set(data, forKey: appsKey)
        }
    }
}

/// The remembered Azure AD app credentials (Keychain, Secure-Enclave sealed),
/// for the MS Store Hub only.
struct MicrosoftCredentialsHandoff: Codable, Equatable {
    var tenantId: String
    var clientId: String
    var clientSecret: String
    var remember: Bool
}
