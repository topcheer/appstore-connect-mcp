import SwiftUI

/// Facts about one Hub that the welcome copy is built from.
public struct WelcomeFacts {
    /// "ASC Hub", "Play Console Hub", "MS Store Hub"
    public let appName: String
    /// "App Store Connect", "Google Play Console", "Microsoft Store"
    public let consoleName: String
    /// "App Store Connect API", "Google Play Developer API", ...
    public let apiName: String
    /// Who the error messages belong to: "Apple's", "Google's", "the Store's"
    public let errorOwner: String
    /// "your .p8 key", "your service-account key", "your app credentials"
    public let keyPhrase: String
    /// "App Store Connect key", "Google Play service account", ...
    public let keyLabel: String
    /// Languages offered by the code panel, in order.
    public let languages: [String]

    public init(appName: String, consoleName: String, apiName: String, errorOwner: String, keyPhrase: String,
                keyLabel: String, languages: [String]) {
        self.appName = appName
        self.consoleName = consoleName
        self.apiName = apiName
        self.errorOwner = errorOwner
        self.keyPhrase = keyPhrase
        self.keyLabel = keyLabel
        self.languages = languages
    }

    /// Facts for the core's provider id ("appstore-connect", "google-play", "microsoft-store").
    public static func forProvider(_ provider: String, appName: String) -> WelcomeFacts {
        switch provider {
        case "google-play":
            return WelcomeFacts(appName: appName, consoleName: "Google Play Console", apiName: "Google Play Developer API", errorOwner: "Google's",
                                keyPhrase: "your service-account key", keyLabel: "Google Play service account",
                                languages: ["Kotlin", "TypeScript", "cURL", "Python"])
        case "microsoft-store":
            return WelcomeFacts(appName: appName, consoleName: "Microsoft Store", apiName: "Microsoft Store submission API", errorOwner: "the Store's",
                                keyPhrase: "your app credentials", keyLabel: "Microsoft Store app credentials",
                                languages: ["Swift", "TypeScript", "cURL", "Python"])
        default:
            return WelcomeFacts(appName: appName, consoleName: "App Store Connect", apiName: "App Store Connect API", errorOwner: "Apple's",
                                keyPhrase: "your .p8 key", keyLabel: "App Store Connect key",
                                languages: ["Swift", "TypeScript", "cURL", "Python"])
        }
    }

    var languageList: String { languages.joined(separator: ", ") }
}

/// The welcome copy of every Hub, per platform. Each page carries one point.
public enum WelcomeContent {
    /// iPhone / iPad app: the device itself becomes the MCP server.
    public static func iOS(facts f: WelcomeFacts, device: String) -> [WelcomePage] {
        [
            WelcomePage(id: 0,
                        symbol: "iphone.radiowaves.left.and.right",
                        satellites: ["laptopcomputer", "sparkles"],
                        title: "Your \(f.consoleName),",
                        highlight: "now on your LAN.",
                        text: "\(f.appName) turns this \(device) into a secure MCP server for the AI agents on your Mac — ggcode, Claude Desktop, Cursor, VS Code.",
                        badge: "No setup on the Mac"),
            WelcomePage(id: 1,
                        symbol: "lock.shield",
                        satellites: ["faceid"],
                        title: "Pair in seconds.",
                        highlight: "Keys never travel in plain text.",
                        text: "Approve a pairing with Face ID and \(f.keyPhrase) is sealed into the Secure Enclave. Revoke any client at any time.",
                        badge: "Secure Enclave"),
            WelcomePage(id: 2,
                        symbol: "waveform.path.ecg",
                        satellites: ["doc.on.doc"],
                        title: "See every call.",
                        highlight: "Copy real code.",
                        text: "Watch each tool call succeed or fail live, with \(f.errorOwner) error explained — and copy production-ready \(f.languageList) for any API.",
                        badge: "Live activity"),
        ]
    }

    /// macOS menu-bar app: it registers the server in the desktop AI tools.
    public static func menuBar(facts f: WelcomeFacts) -> [WelcomePage] {
        [
            WelcomePage(id: 0,
                        symbol: "menubar.dock.rectangle",
                        satellites: ["laptopcomputer", "sparkles"],
                        title: "Your \(f.apiName),",
                        highlight: "in the menu bar.",
                        text: "\(f.appName) lives in the menu bar and brings the \(f.apiName) to the AI agents on this Mac — Claude Code, Cursor, Codex and more.",
                        badge: "Always one click away"),
            WelcomePage(id: 1,
                        symbol: "switch.2",
                        satellites: ["doc.badge.gearshape"],
                        title: "Pick your tools.",
                        highlight: "Every config backed up.",
                        text: "Turn on the tools you use. \(f.appName) adds one entry to each tool's MCP config and keeps a backup of every file it touches.",
                        badge: "One entry per tool"),
            WelcomePage(id: 2,
                        symbol: "key.fill",
                        satellites: ["waveform.path.ecg"],
                        title: "Try it right away.",
                        highlight: "\(f.keyLabel) when you're ready.",
                        text: "Demo Mode works without a key. Add \(f.keyPhrase) at any time from the popover — and watch every call land there live.",
                        badge: "Keychain sealed"),
        ]
    }
}
