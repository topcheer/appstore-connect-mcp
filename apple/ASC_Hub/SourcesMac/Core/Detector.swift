import Foundation

/// Pure metadata queries: which clients are installed on this Mac.
/// Only `fileExists` / `isExecutableFile` are used, which App Sandbox allows
/// without a grant; reading the config files themselves needs the home grant.
enum Detector {
    /// Directories scanned for CLI binaries, in addition to the process `$PATH`.
    /// Entries starting with `/` are absolute; others are relative to the home folder.
    static let binDirs = [
        "/opt/homebrew/bin", "/usr/local/bin", "/opt/homebrew/opt/node/bin",
        ".local/bin", ".npm-global/bin", ".bun/bin", ".cargo/bin", ".volta/bin",
    ]

    static func pathDirectories(home: URL, path: String? = nil) -> [URL] {
        var dirs = binDirs.map { $0.hasPrefix("/") ? URL(fileURLWithPath: $0) : home.appendingPathComponent($0) }
        dirs += (path ?? ProcessInfo.processInfo.environment["PATH"] ?? "")
            .split(separator: ":").map { URL(fileURLWithPath: String($0)) }
        var seen = Set<String>()
        return dirs.filter { seen.insert($0.standardizedFileURL.path).inserted }
    }

    static func isInstalled(_ tool: Tool, home: URL, searchPath: [URL]? = nil) -> Bool {
        let fm = FileManager.default
        for marker in tool.markers where fm.fileExists(atPath: home.appendingPathComponent(marker).path) {
            return true
        }
        for bundle in tool.appBundles {
            if bundle.hasPrefix("/") {
                if fm.fileExists(atPath: bundle) { return true }
            } else {
                if fm.fileExists(atPath: "/Applications/\(bundle)") { return true }
                if fm.fileExists(atPath: home.appendingPathComponent("Applications/\(bundle)").path) { return true }
            }
        }
        let dirs = searchPath ?? pathDirectories(home: home)
        for name in tool.cliNames where dirs.contains(where: { isExecutable($0.appendingPathComponent(name).path) }) {
            return true
        }
        return false
    }

    /// Executable check that works under App Sandbox: `FileManager.isExecutableFile`
    /// uses access(2) with X_OK, which the sandbox denies for paths outside the
    /// container. The POSIX mode bits are plain metadata and always readable.
    static func isExecutable(_ path: String) -> Bool {
        let fm = FileManager.default
        var isDir: ObjCBool = false
        guard fm.fileExists(atPath: path, isDirectory: &isDir), !isDir.boolValue else { return false }
        let attrs = try? fm.attributesOfItem(atPath: path)
        let mode = (attrs?[.posixPermissions] as? Int) ?? 0
        return mode & 0o111 != 0
    }
}
