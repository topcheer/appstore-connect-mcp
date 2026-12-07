import Foundation

/// One app the Azure AD application can see (from the `--check` report's `apps`).
struct MicrosoftApp: Codable, Equatable, Identifiable {
    var id: String
    var primaryName: String?
}

/// What the Azure AD app credentials must contain; checked locally before any
/// network call so a typo fails fast with a precise message.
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

/// Onboarding step of the MS Store Hub (same checks as the iOS hub): validate the
/// Azure AD triple locally, remember the apps the verified app can see.
enum MicrosoftOnboarding {
    /// Directory and application ids are GUIDs; braces and upper case are tolerated.
    static func isGuid(_ s: String) -> Bool {
        let trimmed = s.trimmingCharacters(in: CharacterSet(charactersIn: "{}"))
        let parts = trimmed.split(separator: "-", omittingEmptySubsequences: false).map(String.init)
        guard parts.count == 5, [8, 4, 4, 4, 12] == parts.map(\.count) else { return false }
        return parts.allSatisfy { $0.allSatisfy { $0.isHexDigit } }
    }

    /// `apps` of the `--check` report: `{ id, primaryName }` objects. Entries
    /// without an id are skipped.
    static func apps(in report: [String: Any]) -> [MicrosoftApp] {
        (report["apps"] as? [Any] ?? []).compactMap { raw in
            guard let entry = raw as? [String: Any],
                  let id = (entry["id"] as? String).flatMap({ $0.isEmpty ? nil : $0 }) else { return nil }
            return MicrosoftApp(id: id, primaryName: entry["primaryName"] as? String)
        }
    }

    /// The form of a GUID the API and the token URL take: the portal shows it
    /// in braces and upper case, so trim the braces before lowercasing.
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

    /// Default app persisted for pickers (first app when the user did not pick).
    static let defaultAppKey = "microsoftStore.defaultApp"

    static func pickDefaultApp(_ apps: [MicrosoftApp], defaults: UserDefaults) -> String? {
        if let current = defaults.string(forKey: defaultAppKey),
           apps.contains(where: { $0.id == current }) {
            return current
        }
        let first = apps.first?.id
        if let first { defaults.set(first, forKey: defaultAppKey) }
        return first
    }
}

/// MS Store Hub credentials: the Azure AD app triple as JSON in the app container
/// (0600), read by `msstore-mcp` through `MICROSOFT_STORE_CREDENTIALS_FILE` (the
/// same path the binary falls back to by itself, see rust/src/cli.rs).
enum MicrosoftCredentialStore {
    static var directory: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appendingPathComponent("MS Store Hub", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static var credentialsURL: URL { directory.appendingPathComponent("azure-ad.json") }
    static var infoURL: URL { directory.appendingPathComponent("key-info.json") }

    /// The file `msstore-mcp` reads (`tenantId` / `clientId` / `clientSecret`).
    static func save(tenantId: String, clientId: String, clientSecret: String) throws {
        let object: [String: String] = ["tenantId": tenantId, "clientId": clientId, "clientSecret": clientSecret]
        let data = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys])
        let url = credentialsURL
        if FileManager.default.fileExists(atPath: url.path) {
            try FileManager.default.removeItem(at: url)
        }
        try data.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    static func loadInfo() -> KeyInfo? {
        guard let data = try? Data(contentsOf: infoURL) else { return nil }
        return try? JSONDecoder().decode(KeyInfo.self, from: data)
    }

    static func saveInfo(_ info: KeyInfo) {
        if let data = try? JSONEncoder().encode(info) {
            try? data.write(to: infoURL, options: .atomic)
        }
    }

    static func delete() {
        try? FileManager.default.removeItem(at: credentialsURL)
        try? FileManager.default.removeItem(at: infoURL)
    }

    /// Verify through the bundled helper: `msstore-mcp --check` prints the
    /// `CheckReport` JSON (pretty-printed, so parse the whole output) and
    /// exits 1 with `ok: false` on failure.
    static func check(tenantId: String, clientId: String, clientSecret: String) async throws -> (info: KeyInfo, apps: [MicrosoftApp]) {
        let summary = try MicrosoftOnboarding.validate(tenantId: tenantId, clientId: clientId, clientSecret: clientSecret)
        let secret = clientSecret.trimmingCharacters(in: .whitespacesAndNewlines)
        guard Helper.exists(.microsoftStore) else { throw CredentialStoreError.helperMissing }
        try save(tenantId: summary.tenantId, clientId: summary.clientId, clientSecret: secret)
        let out = try await CredentialStore.runHelper(
            arguments: ["--check"],
            env: ["MICROSOFT_STORE_CREDENTIALS_FILE": credentialsURL.path],
            executable: Helper.url(.microsoftStore))
        guard let data = out.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CredentialStoreError.badOutput(out.prefix(200).description)
        }
        guard obj["ok"] as? Bool == true else {
            throw CredentialStoreError.badOutput((obj["error"] as? String) ?? "Microsoft rejected the app credentials.")
        }
        let apps = MicrosoftOnboarding.apps(in: obj)
        return (KeyInfo(keyId: summary.clientId, apps: apps.count, verifiedAt: Date()), apps)
    }
}
