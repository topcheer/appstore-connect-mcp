import Foundation

/// The store a hub build serves. Decided once at launch from the `HubStore`
/// key in Info.plist (absent = App Store Connect), so every part of the app can
/// branch on it without threading a parameter through every call.
enum Store: Equatable {
    case appStoreConnect
    case googlePlay
    case microsoftStore

    static let current: Store = {
        let raw = (Bundle.main.object(forInfoDictionaryKey: "HubStore") as? String) ?? ""
        switch raw {
        case "google-play": return .googlePlay
        case "microsoft-store": return .microsoftStore
        default: return .appStoreConnect
        }
    }()

    /// `provider` of the core's server config (rust/src/ffi.rs `provider_of`).
    var providerID: String {
        switch self {
        case .googlePlay: return "google-play"
        case .microsoftStore: return "microsoft-store"
        case .appStoreConnect: return "appstore-connect"
        }
    }
    var displayName: String {
        switch self {
        case .googlePlay: return "Play Console Hub"
        case .microsoftStore: return "MS Store Hub"
        case .appStoreConnect: return "ASC Hub"
        }
    }
    var keyLabel: String {
        switch self {
        case .googlePlay: return "Google Play service account"
        case .microsoftStore: return "Microsoft Store app credentials"
        case .appStoreConnect: return "App Store Connect key"
        }
    }
    /// The API the catalog serves, for copy that names it.
    var apiName: String {
        switch self {
        case .googlePlay: return "Google Play Developer API"
        case .microsoftStore: return "Microsoft Store submission API"
        case .appStoreConnect: return "App Store Connect API"
        }
    }
    /// The key as a sentence names it ("your .p8 key" / "your service-account key").
    var keyPhrase: String {
        switch self {
        case .googlePlay: return "service-account key"
        case .microsoftStore: return "app credentials"
        case .appStoreConnect: return ".p8 key"
        }
    }
    /// The core binary the Mac app embeds and the Settings "Core" row shows.
    var coreBinaryName: String {
        switch self {
        case .googlePlay: return "play-mcp"
        case .microsoftStore: return "msstore-mcp"
        case .appStoreConnect: return "appstore-connect-mcp"
        }
    }
    var affiliationNote: String {
        switch self {
        case .googlePlay:
            return "Play Console Hub is not affiliated with Google. Google Play is a trademark of Google LLC."
        case .microsoftStore:
            return "MS Store Hub is not affiliated with Microsoft. Microsoft Store and Partner Center are trademarks of Microsoft Corporation."
        case .appStoreConnect:
            return "ASC Hub is not affiliated with Apple. App Store Connect is a trademark of Apple Inc."
        }
    }
    /// Separate Keychain service and state directory per store: the hubs can be
    /// installed side by side and never read each other's key.
    var keychainService: String {
        switch self {
        case .googlePlay: return "gg.ai.playconsolehub.credentials"
        case .microsoftStore: return "gg.ai.msstorehub.credentials"
        case .appStoreConnect: return SecureStore.defaultService
        }
    }
    var stateDirectoryName: String {
        switch self {
        case .googlePlay: return "Play Console Hub"
        case .microsoftStore: return "MS Store Hub"
        case .appStoreConnect: return "ASC Hub"
        }
    }
    /// Whether onboarding takes this store's credentials in the hub (App Store
    /// Connect keys arrive by pairing with a Mac that already holds them).
    var hasInAppOnboarding: Bool { self != .appStoreConnect }
    /// UserDefaults key of the app the user picked.
    var selectedAppKey: String {
        switch self {
        case .googlePlay: return GoogleOnboarding.defaultPackageKey
        case .microsoftStore: return MicrosoftOnboarding.selectedAppKey
        case .appStoreConnect: return "asc-hub.selected-app"
        }
    }
    /// Whose API demo fixtures stand in for.
    var vendorName: String {
        switch self {
        case .googlePlay: return "Google"
        case .microsoftStore: return "Microsoft"
        case .appStoreConnect: return "Apple"
        }
    }
}

/// What the service-account JSON must contain; checked on the phone before the
/// key reaches the core so a wrong file fails fast with a precise message
/// (R-IOS-1). Mirrors HubKit's GoogleOnboarding for the Mac hub.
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
            return "That JSON is not a service-account key. Download the key of a service account (type \"service_account\")."
        case .missingField(let field):
            return "The service-account key has no \"\(field)\". Re-download the JSON key; if you pasted it, paste the whole file."
        }
    }
}

/// Onboarding for the Play Console Hub (R-IOS-2): the prerequisites checklist,
/// the local key validation, and the packages the verified key can see.
enum GoogleOnboarding {
    struct Prerequisite: Identifiable {
        let id: String
        let title: String
        let detail: String
        let url: URL
    }

    /// The three console steps Google requires before a service account can
    /// call the Play API; each row opens the matching console page.
    static let prerequisites: [Prerequisite] = [
        Prerequisite(id: "project", title: "Link a Google Cloud project",
                     detail: "Play Console > Users and permissions > Linked Google Cloud project.",
                     url: URL(string: "https://play.google.com/console/")!),
        Prerequisite(id: "api", title: "Enable the Google Play Android Developer API",
                     detail: "In that Cloud project, switch the API on.",
                     url: URL(string: "https://console.cloud.google.com/apis/library/androidpublisher.googleapis.com")!),
        Prerequisite(id: "invite", title: "Invite the service account",
                     detail: "Play Console > Users and permissions > Invite new users, with app permissions.",
                     url: URL(string: "https://play.google.com/console/")!),
    ]

    /// The warnings the core attaches to a verified key (for example the Reporting
    /// API not being usable), passed through so the key screen can show them.
    static func warnings(in check: [String: Any]) -> [String] {
        (check["warnings"] as? [Any] ?? []).compactMap { $0 as? String }
    }
    /// Why a verified key may still list nothing, and how to change that - the same
    /// sentence the Mac hub shows.
    static let noAppHint = "The service account can see no app: add its email under Play Console > Users and permissions with access to the app, then verify again. An app appears only after its first release."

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

    /// `appsList` of the core's credentials check: entries with
    /// `packageName`/`title` (or the Reporting API's `name: "apps/<package>"`).
    /// Entries without a package name are skipped, whatever their shape.
    static func apps(in check: [String: Any]) -> [AppSummary] {
        let rawList: [Any] = (check["appsList"] as? [Any]) ?? []
        return rawList.compactMap { raw -> AppSummary? in
            guard let entry = raw as? [String: Any] else { return nil }
            guard let name = package(of: entry), !name.isEmpty else { return nil }
            let title = (entry["title"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? name
            return AppSummary(id: name, name: title, bundleId: name)
        }
    }

    static func package(of entry: [String: Any]) -> String? {
        if let name = entry["packageName"] as? String { return name }
        if let name = entry["name"] as? String {
            return name.replacingOccurrences(of: "^apps/", with: "", options: .regularExpression)
        }
        return entry["id"] as? String
    }

    /// The default package the user picked (per store, in UserDefaults).
    static let defaultPackageKey = "play-console-hub.default-package"
    static let packagesKey = "play-console-hub.packages"

    /// Keeps the chosen package when it is still in the list; otherwise the
    /// first package. nil when no package is known (stale picks are not reused).
    static func pickDefaultPackage(_ apps: [AppSummary], defaults: UserDefaults) -> String? {
        if let current = defaults.string(forKey: defaultPackageKey),
           apps.contains(where: { $0.id == current }) {
            return current
        }
        let first = apps.first?.id
        defaults.set(first, forKey: defaultPackageKey)
        return first
    }

    static func storedPackages(defaults: UserDefaults) -> [AppSummary] {
        guard let data = defaults.data(forKey: packagesKey),
              let apps = try? JSONDecoder().decode([AppSummary].self, from: data) else { return [] }
        return apps
    }

    static func storePackages(_ apps: [AppSummary], defaults: UserDefaults) {
        if let data = try? JSONEncoder().encode(apps) {
            defaults.set(data, forKey: packagesKey)
        }
        _ = pickDefaultPackage(apps, defaults: defaults)
    }
}

/// The remembered service-account key (Keychain, Secure-Enclave sealed), for
/// the Play Console Hub only.
struct GoogleCredentialsHandoff: Codable, Equatable {
    var serviceAccountJson: String
    var remember: Bool
}
