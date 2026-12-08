import Foundation

/// Errors from editing a client's MCP configuration.
enum ConfigEditorError: LocalizedError {
    /// The file exists but we could not parse it. We never rewrite such a file.
    case invalidFile(String)
    case io(String)
    /// The entry we wrote did not read back as expected (backup restored).
    case verifyFailed(String)

    var errorDescription: String? {
        switch self {
        case .invalidFile(let detail):
            return "Config file is not valid — fix it or restore the backup. (\(detail))"
        case .io(let detail):
            return "Could not update the config file. (\(detail))"
        case .verifyFailed(let detail):
            return "The config file did not accept the change and was restored. (\(detail))"
        }
    }
}

/// What a client's config currently says about our server entry.
struct Registration: Equatable {
    enum State: Equatable { case none, ours, foreign }
    var state: State
    /// The command string the entry currently holds (nil when absent).
    var command: String?
    /// Our entry exists but points to another copy of the app (ASC Hub was moved).
    var needsRepair: Bool = false
    /// Our entry carries the `ASCHUB_CLIENT` marker that labels calls in Activity
    /// (false for entries written before the marker existed — they still work).
    var tagged: Bool = true

    static let absent = Registration(state: .none, command: nil)
}

/// Environment variable ASC Hub writes into every client's entry so the helper
/// knows which client is calling (there is no client identity in MCP stdio).
let clientMarkerKey = "ASCHUB_CLIENT"

/// What the helper reads to answer from fixtures while the user has not entered a key
/// (its "Demo Mode works without it"). The same entry makes real calls once a key is
/// saved, so it never has to be rewritten.
let keylessDemoKey = "ASCHUB_DEMO_WITHOUT_KEY"

struct Backup: Identifiable, Comparable {
    let url: URL
    let date: Date
    var id: String { url.path }
    static func < (lhs: Backup, rhs: Backup) -> Bool { lhs.date < rhs.date }
}

/// Format-specific, backup-first, merge-only editors for every client config.
/// Every function takes the (real) home directory so tests can point it at a
/// temporary folder; the app passes the folder the user granted.
enum ConfigEditor {
    static let backupSuffix = ".asc-hub-backup-"
    static let keptBackups = 3
    static let dateFormatter: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(identifier: "UTC")
        f.dateFormat = "yyyyMMdd-HHmmss"
        return f
    }()

    // MARK: - Paths

    static func fileURL(_ tool: Tool, home: URL) -> URL {
        home.appendingPathComponent(tool.configPath)
    }

    static func backups(_ tool: Tool, home: URL) -> [Backup] {
        let file = fileURL(tool, home: home)
        let dir = file.deletingLastPathComponent()
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: dir.path) else { return [] }
        return names
            .filter { $0.hasPrefix(file.lastPathComponent + backupSuffix) }
            .compactMap { name -> Backup? in
                let url = dir.appendingPathComponent(name)
                // <file>.asc-hub-backup-<yyyyMMdd-HHmmss>[-n]  (-n = same-second collision)
                let stamp = String(name.dropFirst(file.lastPathComponent.count + backupSuffix.count)).prefix(15)
                guard let d = dateFormatter.date(from: String(stamp)) else { return nil }
                return Backup(url: url, date: d)
            }
            .sorted()
    }

    /// Most recent backup for a tool, if any.
    static func latestBackup(_ tool: Tool, home: URL) -> Backup? {
        backups(tool, home: home).last
    }

    /// Put the most recent backup back in place (keeping the current file as a backup).
    static func restoreLatestBackup(_ tool: Tool, home: URL) throws {
        guard let backup = latestBackup(tool, home: home) else {
            throw ConfigEditorError.io("no backup to restore")
        }
        let file = fileURL(tool, home: home)
        if FileManager.default.fileExists(atPath: file.path) {
            try backupFile(file)
            try FileManager.default.removeItem(at: file)
        }
        try FileManager.default.copyItem(at: backup.url, to: file)
        _ = try inspect(tool, home: home, helperPath: "") // must still parse
    }

    // MARK: - Inspect

    static func inspect(_ tool: Tool, home: URL, helperPath: String, server: McpServer = .appStoreConnect) throws -> Registration {
        let url = fileURL(tool, home: home)
        guard FileManager.default.fileExists(atPath: url.path) else { return .absent }
        switch tool.format {
        case .jsonMcpServers, .jsonServers, .jsonMcp:
            let obj = try readJSON(url)
            let container = (obj[ToolRegistry.containerKey(tool.format)] as? [String: Any]) ?? [:]
            guard let entry = container[server.serverID] as? [String: Any] else { return .absent }
            let cmd = entryCommand(entry)
            let envKey = tool.format == .jsonMcp ? "environment" : "env"
            let tagged = (entry[envKey] as? [String: Any])?[clientMarkerKey] != nil
            return registration(forCommand: cmd, helperPath: helperPath, tagged: tagged, server: server)
        case .tomlMcpServers:
            let lines = try readLines(url)
            guard let (range, _) = tomlBlock(in: lines, server: server) else { return .absent }
            let block = Array(lines[range])
            return registration(forCommand: tomlCommand(block), helperPath: helperPath,
                                tagged: block.contains { $0.contains(clientMarkerKey) }, server: server)
        case .yamlListEntries:
            let lines = try readLines(url)
            guard let range = yamlBlock(in: lines, server: server) else { return .absent }
            let block = Array(lines[range])
            return registration(forCommand: yamlCommand(block), helperPath: helperPath,
                                tagged: block.contains { $0.contains(clientMarkerKey) }, server: server)
        }
    }

    private static func registration(forCommand cmd: String?, helperPath: String, tagged: Bool = true, server: McpServer = .appStoreConnect) -> Registration {
        guard let cmd, !cmd.isEmpty else { return Registration(state: .foreign, command: cmd) }
        if isHelperCommand(cmd, server: server) {
            return Registration(state: .ours, command: cmd,
                               needsRepair: !helperPath.isEmpty && cmd != helperPath,
                               tagged: tagged)
        }
        return Registration(state: .foreign, command: cmd)
    }

    /// True when a command string points at a copy of our helper (either store's).
    static func isHelperCommand(_ cmd: String, server: McpServer = .appStoreConnect) -> Bool {
        let n = server.helperName
        return cmd == n || cmd.hasSuffix("/Contents/MacOS/\(n)") || cmd.hasSuffix("/Contents/Resources/\(n)") || cmd.hasSuffix("/\(n)")
    }

    private static func entryCommand(_ entry: [String: Any]) -> String? {
        if let s = entry["command"] as? String { return s }
        if let a = entry["command"] as? [String] { return a.last }
        return nil
    }

    // MARK: - Register / unregister

    /// Create or replace our entry. Returns the backup made (nil when the file
    /// did not exist yet or nothing changed).
    /// - Parameter demoWithoutKey: the user has not entered a key yet. The entry then carries
    ///   `ASCHUB_DEMO_WITHOUT_KEY=1`, so the helper answers from fixtures instead of exiting with
    ///   "Missing APP_STORE_CONNECT_ISSUER_ID"; it makes real calls again once a key is saved.
    @discardableResult
    static func register(
        _ tool: Tool,
        home: URL,
        helperPath: String,
        server: McpServer = .appStoreConnect,
        demoWithoutKey: Bool = false
    ) throws -> Backup? {
        let url = fileURL(tool, home: home)
        let existing = FileManager.default.fileExists(atPath: url.path)
        let before = try inspect(tool, home: home, helperPath: helperPath, server: server)
        if before.state == .ours && !before.needsRepair && before.tagged { return nil }

        var backup: Backup?
        if existing {
            backup = try backupFile(url)
        } else {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        }
        let permissions = existing ? try permissionsOf(url) : 0o600

        switch tool.format {
        case .jsonMcpServers, .jsonServers, .jsonMcp:
            var obj = existing ? try readJSON(url) : [:]
            let key = ToolRegistry.containerKey(tool.format)
            var container = (obj[key] as? [String: Any]) ?? [:]
            container[server.serverID] = jsonEntry(format: tool.format, helperPath: helperPath, clientId: tool.id, demoWithoutKey: demoWithoutKey)
            obj[key] = container
            try writeJSON(obj, to: url, permissions: permissions)
        case .tomlMcpServers:
            var lines = existing ? try readLines(url) : []
            let block = tomlEntryLines(helperPath: helperPath, clientId: tool.id, server: server, demoWithoutKey: demoWithoutKey)
            if let (range, _) = tomlBlock(in: lines, server: server) {
                lines.replaceSubrange(range, with: block)
            } else {
                if !lines.isEmpty, let last = lines.last, !last.isEmpty { lines.append("") }
                lines.append(contentsOf: block)
            }
            try writeLines(lines, to: url, permissions: permissions)
        case .yamlListEntries:
            var lines = existing ? try readLines(url) : []
            let entry = yamlEntryLines(helperPath: helperPath, clientId: tool.id, server: server, demoWithoutKey: demoWithoutKey)
            if let range = yamlBlock(in: lines, server: server) {
                lines.replaceSubrange(range, with: entry)
            } else {
                if !lines.isEmpty, let last = lines.last, !last.isEmpty { lines.append("") }
                lines.append(contentsOf: entry)
            }
            try writeLines(lines, to: url, permissions: permissions)
        }

        let after = try inspect(tool, home: home, helperPath: helperPath, server: server)
        guard after.state == .ours, !after.needsRepair, after.tagged else {
            if let backup {
                try? FileManager.default.removeItem(at: url)
                try? FileManager.default.copyItem(at: backup.url, to: url)
            }
            throw ConfigEditorError.verifyFailed("entry did not read back")
        }
        pruneBackups(tool, home: home)
        return backup
    }

    /// Remove exactly our entry. Returns the backup made.
    @discardableResult
    static func unregister(_ tool: Tool, home: URL, helperPath: String, server: McpServer = .appStoreConnect) throws -> Backup? {
        let url = fileURL(tool, home: home)
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        let before = try inspect(tool, home: home, helperPath: helperPath, server: server)
        guard before.state == .ours else { return nil }
        let backup = try backupFile(url)
        let permissions = try permissionsOf(url)

        switch tool.format {
        case .jsonMcpServers, .jsonServers, .jsonMcp:
            var obj = try readJSON(url)
            let key = ToolRegistry.containerKey(tool.format)
            var container = (obj[key] as? [String: Any]) ?? [:]
            container.removeValue(forKey: server.serverID)
            obj[key] = container
            try writeJSON(obj, to: url, permissions: permissions)
        case .tomlMcpServers:
            var lines = try readLines(url)
            if let (range, _) = tomlBlock(in: lines, server: server) {
                var end = range.upperBound
                // Also drop a blank line that preceded our block.
                if range.lowerBound > 0, lines[range.lowerBound - 1].isEmpty, end < lines.count, lines[end].isEmpty {
                    end += 1
                }
                lines.removeSubrange(range.lowerBound..<end)
            }
            try writeLines(lines, to: url, permissions: permissions)
        case .yamlListEntries:
            var lines = try readLines(url)
            if let range = yamlBlock(in: lines, server: server) {
                lines.removeSubrange(range)
            }
            try writeLines(lines, to: url, permissions: permissions)
        }
        pruneBackups(tool, home: home)
        return backup
    }

    // MARK: - Entry shapes (golden; covered by tests)

    static func jsonEntry(
        format: ConfigFormat,
        helperPath: String,
        clientId: String,
        demoWithoutKey: Bool = false
    ) -> [String: Any] {
        var env = [clientMarkerKey: clientId]
        if demoWithoutKey { env[keylessDemoKey] = "1" }
        switch format {
        case .jsonMcp:
            return ["type": "local", "command": [helperPath], "enabled": true, "environment": env]
        default:
            return ["type": "stdio", "command": helperPath, "args": [String](), "env": env]
        }
    }

    static func tomlEntryLines(
        helperPath: String,
        clientId: String,
        server: McpServer = .appStoreConnect,
        demoWithoutKey: Bool = false
    ) -> [String] {
        let extra = demoWithoutKey ? ", \(keylessDemoKey) = \"1\"" : ""
        return ["[mcp_servers.\(server.serverID)]", "command = \"\(tomlEscape(helperPath))\"", "args = []",
                "env = { \(clientMarkerKey) = \"\(clientId)\"\(extra) }"]
    }

    static func yamlEntryLines(
        helperPath: String,
        clientId: String,
        server: McpServer = .appStoreConnect,
        demoWithoutKey: Bool = false
    ) -> [String] {
        var lines = ["- name: \(server.serverID)", "  type: stdio", "  command: \(helperPath)", "  args: []",
                     "  env:", "    \(clientMarkerKey): \(clientId)"]
        if demoWithoutKey { lines.append("    \(keylessDemoKey): \"1\"") }
        return lines
    }

    /// Copy-paste snippet for "Copy config" (what we would have written).
    static func snippet(
        _ tool: Tool,
        helperPath: String,
        server: McpServer = .appStoreConnect,
        demoWithoutKey: Bool = false
    ) -> String {
        switch tool.format {
        case .jsonMcpServers, .jsonServers:
            let entry = jsonEntry(format: tool.format, helperPath: helperPath, clientId: tool.id, demoWithoutKey: demoWithoutKey)
            let data = try! JSONSerialization.data(withJSONObject: ["\(server.serverID)": entry], options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
            return String(decoding: data, as: UTF8.self)
        case .jsonMcp:
            let entry = jsonEntry(format: tool.format, helperPath: helperPath, clientId: tool.id, demoWithoutKey: demoWithoutKey)
            let data = try! JSONSerialization.data(withJSONObject: entry, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
            return "\"\(server.serverID)\": " + String(decoding: data, as: UTF8.self)
        case .tomlMcpServers:
            return tomlEntryLines(helperPath: helperPath, clientId: tool.id, server: server, demoWithoutKey: demoWithoutKey).joined(separator: "\n")
        case .yamlListEntries:
            return yamlEntryLines(helperPath: helperPath, clientId: tool.id, server: server, demoWithoutKey: demoWithoutKey).joined(separator: "\n")
        }
    }

    // MARK: - JSON

    private static func readJSON(_ url: URL) throws -> [String: Any] {
        let data: Data
        do { data = try Data(contentsOf: url) } catch { throw ConfigEditorError.io(error.localizedDescription) }
        let text = String(decoding: data, as: UTF8.self)
        if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return [:] }
        guard let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw ConfigEditorError.invalidFile(url.lastPathComponent)
        }
        return obj
    }

    private static func writeJSON(_ obj: [String: Any], to url: URL, permissions: Int) throws {
        let data = try JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        try write(data + Data("\n".utf8), to: url, permissions: permissions)
    }

    // MARK: - Lines

    private static func readLines(_ url: URL) throws -> [String] {
        let text: String
        do { text = try String(contentsOf: url, encoding: .utf8) } catch { throw ConfigEditorError.io(error.localizedDescription) }
        guard !text.contains("\0") else { throw ConfigEditorError.invalidFile(url.lastPathComponent) }
        var lines = text.components(separatedBy: "\n")
        if lines.last == "" { lines.removeLast() }
        return lines
    }

    private static func writeLines(_ lines: [String], to url: URL, permissions: Int) throws {
        let text = lines.joined(separator: "\n") + "\n"
        try write(Data(text.utf8), to: url, permissions: permissions)
    }

    private static func write(_ data: Data, to url: URL, permissions: Int) throws {
        do {
            try data.write(to: url, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: permissions], ofItemAtPath: url.path)
        } catch { throw ConfigEditorError.io(error.localizedDescription) }
    }

    // MARK: - TOML blocks

    /// Range (incl.) of `[mcp_servers.appstore-connect]` through the line before the next table.
    private static func tomlBlock(in lines: [String], server: McpServer) -> (Range<Int>, [String])? {
        let header = "[mcp_servers.\(server.serverID)]"
        for (i, raw) in lines.enumerated() {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line == header || line == "[mcp_servers.\"\(server.serverID)\"]" {
                var end = i + 1
                while end < lines.count, !lines[end].trimmingCharacters(in: .whitespaces).hasPrefix("[") { end += 1 }
                return (i..<end, Array(lines[i..<end]))
            }
        }
        return nil
    }

    private static func tomlCommand(_ block: [String]) -> String? {
        for raw in block.dropFirst() {
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard line.hasPrefix("command") else { continue }
            guard let eq = line.firstIndex(of: "=") else { return nil }
            var v = line[line.index(after: eq)...].trimmingCharacters(in: .whitespaces)
            if let hash = v.firstIndex(of: "#") { v = v[..<hash].trimmingCharacters(in: .whitespaces) }
            if v.hasPrefix("\""), v.hasSuffix("\""), v.count >= 2 { return String(v.dropFirst().dropLast()) }
            if v.hasPrefix("["), v.hasSuffix("]") {
                return String(v.dropFirst().dropLast()).split(separator: ",").first.map {
                    $0.trimmingCharacters(in: CharacterSet.whitespaces.union(CharacterSet(charactersIn: "\"'")))
                }
            }
            return v
        }
        return nil
    }

    private static func tomlEscape(_ s: String) -> String {
        s.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
    }

    // MARK: - YAML list blocks (ggcode)

    /// Range of the top-level list item whose `name:` is ours.
    private static func yamlBlock(in lines: [String], server: McpServer) -> Range<Int>? {
        let starts = lines.indices.filter { lines[$0].hasPrefix("- ") }
        for (n, s) in starts.enumerated() {
            let e = n + 1 < starts.count ? starts[n + 1] : lines.count
            guard lines[s..<e].contains(where: { isYAMLNameLine($0, server: server) }) else { continue }
            var end = e
            // Keep trailing blank lines with the previous block.
            while end > s + 1, lines[end - 1].isEmpty { end -= 1 }
            return s..<end
        }
        return nil
    }

    private static func isYAMLNameLine(_ raw: String, server: McpServer) -> Bool {
        let line = raw.trimmingCharacters(in: .whitespaces)
        for prefix in ["name:", "- name:"] {
            if line.hasPrefix(prefix) {
                var v = line.dropFirst(prefix.count).trimmingCharacters(in: .whitespaces)
                if (v.hasPrefix("\"") && v.hasSuffix("\"")) || (v.hasPrefix("'") && v.hasSuffix("'")) { v = String(v.dropFirst().dropLast()) }
                return v == server.serverID
            }
        }
        return false
    }

    private static func yamlCommand(_ block: [String]) -> String? {
        for raw in block {
            let line = raw.trimmingCharacters(in: .whitespaces)
            let l = line.hasPrefix("- ") ? String(line.dropFirst(2)) : line
            guard l.hasPrefix("command:") else { continue }
            var v = l.dropFirst("command:".count).trimmingCharacters(in: .whitespaces)
            if v.hasPrefix("[") { // flow sequence: command: ["/path/asc-mcp"]
                let inner = String(v.dropFirst().dropLast())
                return inner.split(separator: ",").last.map {
                    $0.trimmingCharacters(in: CharacterSet.whitespaces.union(CharacterSet(charactersIn: "\"'")))
                }
            }
            if (v.hasPrefix("\"") && v.hasSuffix("\"")) || (v.hasPrefix("'") && v.hasSuffix("'")) { v = String(v.dropFirst().dropLast()) }
            return v
        }
        return nil
    }

    // MARK: - Backups

    @discardableResult
    private static func backupFile(_ url: URL) throws -> Backup {
        let stamp = dateFormatter.string(from: Date())
        let dir = url.deletingLastPathComponent()
        var target = dir.appendingPathComponent(url.lastPathComponent + backupSuffix + stamp)
        var n = 1
        while FileManager.default.fileExists(atPath: target.path) {
            target = dir.appendingPathComponent(url.lastPathComponent + backupSuffix + stamp + "-\(n)")
            n += 1
        }
        do { try FileManager.default.copyItem(at: url, to: target) } catch { throw ConfigEditorError.io(error.localizedDescription) }
        return Backup(url: target, date: Date())
    }

    private static func pruneBackups(_ tool: Tool, home: URL) {
        let all = backups(tool, home: home)
        guard all.count > keptBackups else { return }
        for old in all.prefix(all.count - keptBackups) {
            try? FileManager.default.removeItem(at: old.url)
        }
    }

    private static func permissionsOf(_ url: URL) throws -> Int {
        let attrs = try FileManager.default.attributesOfItem(atPath: url.path)
        return (attrs[.posixPermissions] as? Int) ?? 0o644
    }
}
