import Foundation

/// One line of the helper's `activity.jsonl` (see rust/src/telemetry.rs `Event`).
/// Only the fields the UI shows are decoded; previews are capped by the helper
/// and never contain authorization headers.
struct ActivityEvent: Codable, Identifiable, Equatable {
    struct Source: Codable, Equatable {
        var kind: String
        var client: String?
        var clientVersion: String?
    }
    struct Request: Codable, Equatable {
        var operationId: String?
        var http: String?
        var path: String?
    }
    struct Response: Codable, Equatable {
        var status: String
        var httpStatus: Int?
        var durationMs: Int
        var appleErrorCode: String?
        var message: String?
    }

    var seq: Int
    var id: String
    /// Unix time in milliseconds.
    var ts: Double
    var source: Source
    var method: String
    var tool: String?
    var request: Request
    var response: Response
    var preview: String?
    /// Protocol chatter (initialize / tools/list / ping): hidden by default.
    var isProtocol: Bool

    enum CodingKeys: String, CodingKey {
        case seq, id, ts, source, method, tool, request, response, preview
        case isProtocol = "protocol"
    }

    var date: Date { Date(timeIntervalSince1970: ts / 1000) }
    var ok: Bool { response.status == "success" }

    /// The App Store Connect operation, else the MCP tool, else the method.
    var title: String { request.operationId ?? tool ?? method }

    /// Id of the client ASC Hub registered us in (`ASCHUB_CLIENT`), if known.
    var clientId: String? {
        guard source.kind == "client", let c = source.client, c != "unknown" else { return nil }
        return c
    }

    /// Display name: the registered tool's name, or the raw marker.
    var clientName: String {
        if source.kind == "you" { return "You" }
        guard let c = clientId else { return "Unknown client" }
        return ToolRegistry.tool(id: c)?.name ?? c
    }

    var monogram: String {
        if source.kind == "you" { return "ME" }
        guard let c = clientId else { return "?" }
        return ToolRegistry.tool(id: c)?.monogram ?? String(c.prefix(2).uppercased())
    }

    var subtitle: String {
        var parts: [String] = []
        if let http = request.http { parts.append(http) }
        if let status = response.httpStatus { parts.append(String(status)) }
        if let code = response.appleErrorCode { parts.append(code) }
        else if let message = response.message, !ok { parts.append(message) }
        parts.append("\(response.durationMs) ms")
        return parts.joined(separator: " · ")
    }
}

/// Reads the activity log the bundled helper appends to in the app container.
enum ActivityStore {
    /// `activity.jsonl` in the hub container of the given store's helper
    /// (rust/src/cli.rs `activity_file_for`).
    static func url(_ server: McpServer) -> URL {
        let dir: URL
        switch server {
        case .googlePlay: dir = GoogleCredentialStore.directory
        case .microsoftStore: dir = MicrosoftCredentialStore.directory
        case .appStoreConnect: dir = CredentialStore.directory
        }
        return dir.appendingPathComponent("activity.jsonl")
    }
    static var url: URL { url(.appStoreConnect) }

    /// The newest `limit` events, newest first. Unreadable or foreign lines are skipped.
    static func recent(limit: Int = 200, server: McpServer = .appStoreConnect) -> [ActivityEvent] {
        guard let data = try? Data(contentsOf: url), !data.isEmpty else { return [] }
        let decoder = JSONDecoder()
        var out: [ActivityEvent] = []
        var lines = data.split(separator: 0x0A, omittingEmptySubsequences: true)
        if lines.count > limit { lines = Array(lines.suffix(limit)) }
        for line in lines.reversed() {
            if let ev = try? decoder.decode(ActivityEvent.self, from: line) { out.append(ev) }
        }
        return out
    }

    static func parse(_ json: String) -> ActivityEvent? {
        try? JSONDecoder().decode(ActivityEvent.self, from: Data(json.utf8))
    }
}
