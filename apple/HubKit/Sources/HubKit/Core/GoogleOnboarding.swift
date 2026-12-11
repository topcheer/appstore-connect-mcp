import Foundation

/// One app the service account can see (from the `--check` report's `apps`).
struct GoogleApp: Codable, Equatable, Identifiable {
    var packageName: String
    var title: String?
    var id: String { packageName }

    enum CodingKeys: String, CodingKey { case packageName, title }
}

/// What the service-account JSON must contain; checked locally before any
/// network call so a wrong file fails fast with a precise message.
struct GoogleKeySummary: Equatable {
    var clientEmail: String
    var projectId: String
}

enum GoogleOnboardingError: LocalizedError, Equatable {
    case notJson
    case notAServiceAccount
    case missingField(String)

    var errorDescription: String? {
        switch self {
        case .notJson:
            return "That file is not JSON. Choose the service-account key you downloaded from Google Cloud Console (IAM & Admin > Service Accounts > Keys)."
        case .notAServiceAccount:
            return "That JSON is not a service-account key. Download the key for a service account (type \"service_account\")."
        case .missingField(let field):
            return "The service-account key has no \"\(field)\". Re-download the JSON key; if you pasted it, paste the whole file."
        }
    }
}

/// Onboarding step shared by both hubs: document picker -> validate -> packages
/// -> default package (R-IOS-1). Pure JSON checks; no network here.
enum GoogleOnboarding {
    static func validate(_ json: String) throws -> GoogleKeySummary {
        let trimmed = json.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let data = trimmed.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw GoogleOnboardingError.notJson
        }
        if let type = obj["type"] as? String, type != "service_account" {
            throw GoogleOnboardingError.notAServiceAccount
        }
        guard let email = obj["client_email"] as? String, !email.isEmpty else {
            throw GoogleOnboardingError.missingField("client_email")
        }
        guard let project = obj["project_id"] as? String, !project.isEmpty else {
            throw GoogleOnboardingError.missingField("project_id")
        }
        guard let key = obj["private_key"] as? String, key.contains("BEGIN") else {
            throw GoogleOnboardingError.missingField("private_key")
        }
        return GoogleKeySummary(clientEmail: email, projectId: project)
    }

    /// `apps` of the `--check` report: objects with `packageName`/`title`
    /// (or the Reporting API's `name: "apps/<package>"`). Entries without a
    /// package name are skipped, whatever their shape.
    static func apps(in report: [String: Any]) -> [GoogleApp] {
        (report["apps"] as? [Any] ?? []).compactMap { raw in
            guard let entry = raw as? [String: Any] else { return nil }
            guard let name = package(of: entry), !name.isEmpty else { return nil }
            return GoogleApp(packageName: name, title: entry["title"] as? String)
        }
    }

    /// Shown when the key verifies but no app is visible: a check that passes
    /// with `apps: []` is a dead end otherwise.
    static let noAppHint = "The service account can see no app: add its email under Play Console > Users and permissions with access to the app, and enable the Play Developer Reporting API in its Cloud project."

    /// The helper's `warnings` (for example the Reporting API not being usable
    /// with these credentials): why a verified key may still list no app.
    static func warnings(in report: [String: Any]) -> [String] {
        (report["warnings"] as? [Any] ?? []).compactMap { $0 as? String }
    }

    /// `packageName`, or the id after `apps/` in `name`.
    static func package(of entry: [String: Any]) -> String? {
        if let name = entry["packageName"] as? String { return name }
        if let name = entry["name"] as? String { return name.replacingOccurrences(of: "^apps/", with: "", options: .regularExpression) }
        return entry["id"] as? String
    }

    /// Default package persisted for `--status` (first app when the user did not pick).
    static let defaultPackageKey = "googlePlay.defaultPackage"

    static func pickDefaultPackage(_ apps: [GoogleApp], defaults: UserDefaults) -> String? {
        if let current = defaults.string(forKey: defaultPackageKey),
           apps.contains(where: { $0.packageName == current }) {
            return current
        }
        let first = apps.first?.packageName
        if let first { defaults.set(first, forKey: defaultPackageKey) }
        return first
    }
}

/// What the popover shows for the production track (`play-mcp --status`, R-MAC-2).
struct ProductionStatus: Equatable {
    var versionCodes: [String]
    var releaseName: String?
    var status: String
    var rolloutPercent: Int
    var inProgress: Bool

    var line: String {
        let version = versionCodes.last.map { " \($0)" } ?? ""
        switch status {
        case "none":
            return "No production release yet"
        case "inProgress":
            return "Rolling out\(version) · \(rolloutPercent)%"
        case "draft":
            return "Draft release\(version) · not sent for review"
        case "halted":
            return "Rollout halted\(version) · \(rolloutPercent)%"
        default:
            return "Live\(version) · all users"
        }
    }
}

/// Play Console Hub credentials: the service-account JSON in the app container
/// (0600), read by `play-mcp` through `GOOGLE_PLAY_SERVICE_ACCOUNT_FILE` (the
/// same path the binary falls back to by itself, see rust/src/cli.rs).
enum GoogleCredentialStore {
    static var directory: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appendingPathComponent("Play Console Hub", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static var serviceAccountURL: URL { directory.appendingPathComponent("service-account.json") }
    static var infoURL: URL { directory.appendingPathComponent("key-info.json") }

    static func save(_ json: String) throws {
        let url = serviceAccountURL
        if FileManager.default.fileExists(atPath: url.path) {
            try FileManager.default.removeItem(at: url)
        }
        try Data(json.utf8).write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    static func load() -> String? {
        guard let data = try? Data(contentsOf: serviceAccountURL) else { return nil }
        return String(decoding: data, as: UTF8.self)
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
        try? FileManager.default.removeItem(at: serviceAccountURL)
        try? FileManager.default.removeItem(at: infoURL)
    }

    /// Verify through the bundled helper: `play-mcp --check` prints the
    /// `CredentialsCheck` JSON (pretty-printed, so parse the whole output) and
    /// exits 1 with `ok: false` on failure.
    static func check(_ json: String) async throws -> (info: KeyInfo, apps: [GoogleApp], warnings: [String]) {
        let summary = try GoogleOnboarding.validate(json)
        guard Helper.exists(.googlePlay) else { throw CredentialStoreError.helperMissing }
        try save(json)
        let out = try await CredentialStore.runHelper(
            arguments: ["--check"],
            env: ["GOOGLE_PLAY_SERVICE_ACCOUNT_FILE": serviceAccountURL.path],
            executable: Helper.url(.googlePlay))
        guard let data = out.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CredentialStoreError.badOutput(out.prefix(200).description)
        }
        guard obj["ok"] as? Bool == true else {
            throw CredentialStoreError.badOutput((obj["error"] as? String) ?? "Google rejected the service account.")
        }
        let apps = GoogleOnboarding.apps(in: obj)
        return (KeyInfo(keyId: summary.clientEmail, apps: apps.count, verifiedAt: Date()), apps, GoogleOnboarding.warnings(in: obj))
    }

    /// `play-mcp --status <package>`; nil when no package is known.
    static func productionStatus(package: String) async -> ProductionStatus? {
        guard Helper.exists(.googlePlay), !package.isEmpty else { return nil }
        let out = (try? await CredentialStore.runHelper(
            arguments: ["--status", package],
            env: ["GOOGLE_PLAY_SERVICE_ACCOUNT_FILE": serviceAccountURL.path],
            executable: Helper.url(.googlePlay))) ?? ""
        guard let data = out.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              obj["ok"] as? Bool == true else { return nil }
        let codes = (obj["versionCodes"] as? [String]) ?? []
        return ProductionStatus(
            versionCodes: codes,
            releaseName: obj["releaseName"] as? String,
            status: (obj["status"] as? String) ?? "unknown",
            rolloutPercent: (obj["rolloutPercent"] as? Int) ?? 0,
            inProgress: obj["inProgress"] as? Bool ?? false)
    }
}
