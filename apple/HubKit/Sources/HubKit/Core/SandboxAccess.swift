import AppKit

enum SandboxError: LocalizedError {
    case notGranted
    case wrongFolder
    var errorDescription: String? {
        switch self {
        case .notGranted: return "Home folder access was not granted."
        case .wrongFolder: return "Please choose your home folder so ASC Hub can edit the tools' MCP config files."
        }
    }
}

/// One Powerbox grant for the real home folder, kept as a security-scoped bookmark.
/// `FileManager.homeDirectoryForCurrentUser` returns the app's *container* under
/// App Sandbox, so the real home comes from the password database.
@MainActor
final class SandboxAccess: ObservableObject {
    @Published private(set) var granted: Bool
    private let defaults: UserDefaults
    private let key = "homeBookmark"

    static let realHome: URL = {
        guard let pw = getpwuid(getuid()), let dir = pw.pointee.pw_dir else {
            return URL(fileURLWithPath: NSHomeDirectory())
        }
        return URL(fileURLWithPath: String(cString: dir))
    }()

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        granted = defaults.data(forKey: key) != nil
    }

    var bookmarkData: Data? { defaults.data(forKey: key) }

    /// Show the Open Panel pre-pointed at the home folder. One click on "Allow".
    func requestAccess(message: String) throws {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.canCreateDirectories = false
        panel.directoryURL = Self.realHome
        panel.prompt = "Allow"
        panel.message = message
        guard panel.runModal() == .OK, let url = panel.url else { throw SandboxError.notGranted }
        guard url.standardizedFileURL.path == Self.realHome.standardizedFileURL.path else { throw SandboxError.wrongFolder }
        do {
            let data = try url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)
            defaults.set(data, forKey: key)
            granted = true
        } catch {
            throw SandboxError.notGranted
        }
    }

    func revoke() {
        defaults.removeObject(forKey: key)
        granted = false
    }

    /// Resolve the bookmark, start access, run `body`, stop access.
    func withHomeAccess<T>(_ body: (URL) throws -> T) throws -> T {
        guard let data = bookmarkData else { throw SandboxError.notGranted }
        var stale = false
        let url = try URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale)
        if stale, let fresh = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
            defaults.set(fresh, forKey: key)
        }
        let ok = url.startAccessingSecurityScopedResource()
        defer { if ok { url.stopAccessingSecurityScopedResource() } }
        return try body(url)
    }
}
