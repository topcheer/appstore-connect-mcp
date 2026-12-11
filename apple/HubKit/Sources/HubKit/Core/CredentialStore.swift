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

    /// What the app itself launches. A sandboxed app cannot start a helper that carries
    /// its own App Sandbox profile: the child inherits the app's sandbox and the second
    /// profile is refused, so the helper dies before `main`. `scripts/embed-helper.sh`
    /// also seals a copy signed with `app-sandbox` + `inherit` (`<helper>.check`) for
    /// in-app calls (`--check`, `--status`); clients keep the sandboxed original. Falls
    /// back to the original when the copy is absent.
    static func inApp(_ helper: URL) -> URL {
        let copy = helper.appendingPathExtension("check")
        return Detector.isExecutable(copy.path) ? copy : helper
    }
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
    /// The helper terminated before printing anything (launch failure, crash, or an
    /// error that only went to stderr). `status` is how it ended, `detail` its stderr.
    case helperDidNotAnswer(name: String, status: String, detail: String)
    /// The helper was still running `seconds` after launch and was killed: the key
    /// check is a few network round trips, nothing that should take minutes.
    case helperTimedOut(name: String, seconds: Int)
    var errorDescription: String? {
        switch self {
        case .helperMissing: return "The bundled MCP server is missing from the app bundle."
        case .badOutput(let s): return "Unexpected reply from the key check. (\(s))"
        case .helperDidNotAnswer(let name, let status, let detail):
            let firstLine = detail.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
            let hint = firstLine.isEmpty ? "" : " \(firstLine.prefix(300))"
            return "The bundled \(name) did not answer (ended with \(status)).\(hint)"
        case .helperTimedOut(let name, let seconds):
            return "The bundled \(name) did not answer within \(seconds) s. Check the network connection and try again."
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
    /// its report (pretty-printed) and exits 0, or `{"ok":false,"error":…}` and exits 1.
    static func check(_ key: APIKey) async throws -> KeyInfo {
        guard Helper.exists else { throw CredentialStoreError.helperMissing }
        try save(key)
        let out = try await runHelper(arguments: ["--check"], env: ["APP_STORE_CONNECT_CREDENTIALS_FILE": credentialsURL.path])
        return KeyInfo(keyId: key.keyId, apps: try checkReport(out), verifiedAt: Date())
    }

    /// The app count reported by `asc-mcp --check`. The helper pretty-prints the
    /// report (its first line is only `{`), so the whole output is parsed; a
    /// one-line report is still accepted. Reading only the first line made every
    /// valid key fail with "Unexpected reply from the key check" in each build
    /// packaged after the helper stopped printing on one line (2026-12-04).
    static func checkReport(_ out: String) throws -> Int {
        let trimmed = out.trimmingCharacters(in: .whitespacesAndNewlines)
        var report: [String: Any]?
        for candidate in [trimmed, trimmed.split(separator: "\n").first.map(String.init) ?? ""] {
            if let data = candidate.data(using: .utf8),
               let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
                report = obj
                break
            }
        }
        guard let obj = report else {
            throw CredentialStoreError.badOutput(out.prefix(200).description)
        }
        if let ok = obj["ok"] as? Bool, ok, let apps = obj["apps"] as? Int {
            return apps
        }
        let message = (obj["error"] as? String) ?? "Apple rejected the key."
        throw CredentialStoreError.badOutput(message)
    }

    /// Runs a bundled helper and returns its stdout. The app always launches the
    /// `inherit` copy (`Helper.inApp`): see there for why the sandboxed original
    /// cannot be started from inside the sandbox.
    ///
    /// stdin is `/dev/null` and the call gives up after `timeout` seconds: the
    /// helper's stdio server only ends once its stdin closes, so an inherited
    /// stdin that never reaches EOF (the app's own terminal) kept the key check
    /// spinning forever.
    static func runHelper(arguments: [String], env: [String: String],
                          executable: URL = Helper.url,
                          timeout: TimeInterval = 120) async throws -> String {
        try await withCheckedThrowingContinuation { continuation in
            let process = Process()
            process.executableURL = Helper.inApp(executable)
            process.arguments = arguments
            var environment = ProcessInfo.processInfo.environment
            for (k, v) in env { environment[k] = v }
            process.environment = environment
            let stdout = Pipe()
            let stderr = Pipe()
            process.standardInput = FileHandle.nullDevice
            process.standardOutput = stdout
            process.standardError = stderr
            let finish = ResumeOnce()
            process.terminationHandler = { process in
                let out = String(decoding: stdout.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                let err = String(decoding: stderr.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                finish.run {
                    // The helper answers on stdout. Nothing there means it never got that far:
                    // report how it ended and what it said on stderr instead of an empty reply.
                    guard !out.isEmpty else {
                        let status = process.terminationReason == .exit
                            ? "exit status \(process.terminationStatus)"
                            : "signal \(process.terminationStatus)"
                        continuation.resume(throwing: CredentialStoreError.helperDidNotAnswer(
                            name: process.executableURL?.lastPathComponent ?? "helper",
                            status: status,
                            detail: err.trimmingCharacters(in: .whitespacesAndNewlines)))
                        return
                    }
                    continuation.resume(returning: out)
                }
            }
            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout) {
                // The process ending and the deadline are the same finish, whichever is first.
                guard process.isRunning else { return }
                finish.run {
                    continuation.resume(throwing: CredentialStoreError.helperTimedOut(
                        name: process.executableURL?.lastPathComponent ?? "helper",
                        seconds: Int(timeout)))
                    // Never pid 0: `kill(0, …)` would signal the caller's whole process group.
                    let pid = process.processIdentifier
                    if pid > 0 { kill(pid, SIGKILL) }
                }
            }
            do {
                try process.run()
            } catch {
                finish.run { continuation.resume(throwing: error) }
            }
        }
    }
}

/// Runs its body on the first call only, whatever thread the calls come from.
private final class ResumeOnce: @unchecked Sendable {
    private let lock = NSLock()
    private var done = false

    func run(_ body: () -> Void) {
        lock.lock()
        defer { lock.unlock() }
        guard !done else { return }
        done = true
        body()
    }
}
