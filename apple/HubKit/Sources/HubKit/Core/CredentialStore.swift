import Foundation

/// The bundled MCP server (Rust, stdio) that every client spawns.
enum Helper {
    /// Sealed resource (see scripts/embed-helper.sh): Contents/MacOS would make Xcode's
    /// export re-sign the bare tool with the app's provisioning profile.
    static func url(_ server: McpServer) -> URL {
        Bundle.main.bundleURL.appendingPathComponent("Contents/Resources/\(server.helperName)")
    }
    /// The App Store Connect helper (what ASC Hub bundles).
    static var url: URL { url(.appStoreConnect) }
    static var exists: Bool { Detector.isExecutable(url.path) }
    static func exists(_ server: McpServer) -> Bool { Detector.isExecutable(url(server).path) }
}

/// What the user entered. `p8` is PEM or raw .p8 content.
struct APIKey: Codable, Equatable {
    var issuerId: String
    var keyId: String
    var p8: String
}

/// What the UI shows; never contains the key itself.
struct KeyInfo: Codable, Equatable {
    var keyId: String
    var apps: Int
    var verifiedAt: Date
}

enum CredentialStoreError: LocalizedError {
    case helperMissing
    case badOutput(String)
    var errorDescription: String? {
        switch self {
        case .helperMissing: return "The bundled MCP server is missing from the app bundle."
        case .badOutput(let s): return "Unexpected reply from the key check. (\(s))"
        }
    }
}

/// Credentials live in the app container (Application Support/ASC Hub), 0600, and
/// are read by the helper through `APP_STORE_CONNECT_CREDENTIALS_FILE`.
enum CredentialStore {
    static var directory: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appendingPathComponent("ASC Hub", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static var credentialsURL: URL { directory.appendingPathComponent("credentials.json") }
    static var infoURL: URL { directory.appendingPathComponent("key-info.json") }

    static func loadKey() -> APIKey? {
        guard let data = try? Data(contentsOf: credentialsURL) else { return nil }
        return try? JSONDecoder().decode(APIKey.self, from: data)
    }

    static func save(_ key: APIKey) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(key)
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

    /// Verify against Apple through the bundled helper: `asc-mcp --check` prints
    /// `{"ok":true,"apps":N}` and exits 0, or `{"ok":false,"error":…}` and exits 1.
    static func check(_ key: APIKey) async throws -> KeyInfo {
        guard Helper.exists else { throw CredentialStoreError.helperMissing }
        try save(key)
        let out = try await runHelper(arguments: ["--check"], env: ["APP_STORE_CONNECT_CREDENTIALS_FILE": credentialsURL.path])
        let line = out.split(separator: "\n").first.map(String.init) ?? ""
        guard let data = line.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CredentialStoreError.badOutput(out.prefix(200).description)
        }
        if let ok = obj["ok"] as? Bool, ok, let apps = obj["apps"] as? Int {
            return KeyInfo(keyId: key.keyId, apps: apps, verifiedAt: Date())
        }
        let message = (obj["error"] as? String) ?? "Apple rejected the key."
        throw CredentialStoreError.badOutput(message)
    }

    static func runHelper(arguments: [String], env: [String: String],
                          executable: URL = Helper.url) async throws -> String {
        try await withCheckedThrowingContinuation { continuation in
            let process = Process()
            process.executableURL = executable
            process.arguments = arguments
            var environment = ProcessInfo.processInfo.environment
            for (k, v) in env { environment[k] = v }
            process.environment = environment
            let stdout = Pipe()
            process.standardOutput = stdout
            process.standardError = Pipe()
            process.terminationHandler = { _ in
                let data = stdout.fileHandleForReading.readDataToEndOfFile()
                continuation.resume(returning: String(decoding: data, as: UTF8.self))
            }
            do {
                try process.run()
            } catch {
                continuation.resume(throwing: error)
            }
        }
    }
}
