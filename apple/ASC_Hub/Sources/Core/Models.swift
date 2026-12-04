import Foundation

/// Typed views over the core's JSON (keys are camelCase on both sides).

struct CallEvent: Codable, Identifiable, Equatable {
    let seq: Int
    let id: String
    /// epoch milliseconds
    let ts: Int
    let source: EventSource
    let rpcId: Int?
    let method: String
    let tool: String?
    let request: EventRequest
    let response: EventResponse
    let preview: String
    let `protocol`: Bool

    var date: Date { Date(timeIntervalSince1970: Double(ts) / 1000) }
    /// Row label: operation id, else tool name, else JSON-RPC method.
    var title: String {
        if let op = request.operationId { return op }
        if let tool { return tool }
        return method
    }
    var isSuccess: Bool { response.status == "success" }
}

struct EventSource: Codable, Equatable {
    let kind: String
    let client: String?
    let clientVersion: String?
    let ip: String?
    let session: String?

    var label: String {
        switch kind {
        case "client": return client ?? "client"
        case "you": return "You"
        default: return "System"
        }
    }
    var isSystem: Bool { kind == "system" }
}

struct EventRequest: Codable, Equatable {
    let operationId: String?
    let http: String?
    let path: String?
    let query: JSONValue?
    let hasBody: Bool
}

struct EventResponse: Codable, Equatable {
    let status: String
    let httpStatus: Int?
    let durationMs: Int
    let bytes: Int
    let appleErrorCode: String?
    let appleErrorDetail: String?
    let truncated: Bool
    let demo: Bool
    let message: String?
}

/// Minimal JSON value so `query` can be rendered without a schema.
indirect enum JSONValue: Codable, Equatable {
    case string(String), number(Double), bool(Bool), null, array([JSONValue]), object([String: JSONValue])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSONValue].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .string(let s): try c.encode(s)
        case .number(let n): try c.encode(n)
        case .bool(let b): try c.encode(b)
        case .null: try c.encodeNil()
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }

    var any: Any {
        switch self {
        case .string(let s): return s
        case .number(let n): return n
        case .bool(let b): return b
        case .null: return NSNull()
        case .array(let a): return a.map(\.any)
        case .object(let o): return o.mapValues { $0.any }
        }
    }

    var pretty: String { jsonString(any) }

    var isEmpty: Bool {
        if case .object(let o) = self { return o.isEmpty }
        if case .null = self { return true }
        return false
    }
}

struct TelemetryStats: Codable, Equatable {
    let total: Int
    let ok: Int
    let error: Int
    let apiCalls: Int
    let avgMs: Int
    let buckets: [Int]
    let bucketMs: Int
    let sinceMs: Int

    var successRate: Double { total == 0 ? 1 : Double(ok) / Double(total) }
}

struct PendingApproval: Codable, Identifiable, Equatable {
    let id: String
    let clientName: String
    let clientVersion: String
    let platform: String
    let ip: String
    let createdMs: Int
    let expiresMs: Int

    var expires: Date { Date(timeIntervalSince1970: Double(expiresMs) / 1000) }
}

struct TrustedClient: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let clientVersion: String?
    let platform: String?
    let ip: String?
    let firstPairedMs: Int
    let lastUsedMs: Int
    var connected: Bool?

    var lastUsed: Date? { lastUsedMs > 0 ? Date(timeIntervalSince1970: Double(lastUsedMs) / 1000) : nil }
}

struct CredentialsInfo: Codable, Equatable {
    var present: Bool = false
    var keyId: String?
    var issuerId: String?
    var apps: Int?
    var verifiedMs: Int?
    var remember: Bool = true

    private enum CodingKeys: String, CodingKey { case present, keyId, issuerId, apps, verifiedMs, remember }

    init() {}
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        present = try c.decodeIfPresent(Bool.self, forKey: .present) ?? false
        keyId = try c.decodeIfPresent(String.self, forKey: .keyId)
        issuerId = try c.decodeIfPresent(String.self, forKey: .issuerId)
        apps = try c.decodeIfPresent(Int.self, forKey: .apps)
        verifiedMs = try c.decodeIfPresent(Int.self, forKey: .verifiedMs)
        remember = try c.decodeIfPresent(Bool.self, forKey: .remember) ?? true
    }
}

struct ServerConfigInfo: Codable, Equatable {
    let deviceName: String
    let deviceId: String
    var pairingMode: String
    let sessionIdleMs: Int
}

struct ServerState: Codable, Equatable {
    let running: Bool
    let port: Int?
    /// `appstore-connect` (ASC Hub) or `google-play` (Play Console Hub); nil on older cores.
    let provider: String?
    let config: ServerConfigInfo
    var clients: [TrustedClient]
    let sessions: Int
    let credentials: CredentialsInfo
    let demo: Bool
    let startedMs: Int
    let coreVersion: String?
}

/// Credentials handed over once after pairing (or entered manually).
struct CredentialsHandoff: Codable, Equatable {
    let issuerId: String
    let keyId: String
    let p8: String
    let remember: Bool
    let apps: Int?
}

struct RecipeArgInfo: Codable, Equatable {
    let name: String
    let description: String
    let required: Bool
}

struct RecipeSummary: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let description: String
    let args: [RecipeArgInfo]
    let stepCount: Int
}

struct OpSummary: Codable, Identifiable, Equatable {
    var id: String { name }
    let name: String
    let summary: String
    let method: String
    let path: String
    let category: String
    let hasBody: Bool
    let requiredQuery: [String]?
}

struct RecipeBrief: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let description: String
}

struct SearchResults: Codable {
    let total: Int
    let results: [OpSummary]
    let recipes: [RecipeBrief]
}

struct Suggestion: Codable, Identifiable, Equatable {
    var id: String { recipeId + title }
    let recipeId: String
    let title: String
    let reason: String
    let priority: Int
    let destructive: Bool
}

struct AppStateInfo: Codable, Equatable {
    let appId: String
    let appName: String
    let latestBuild: BuildInfo?
    let draftVersion: VersionInfo?
    let latestValidBuild: String?
    let iapsMissingMetadata: [String]
    let privacyPolicyMissing: Bool
    let betaGroups: Int
}

struct BuildInfo: Codable, Equatable {
    let version: String
    let processingState: String
}

struct VersionInfo: Codable, Equatable {
    let id: String
    let versionString: String
    let appVersionState: String
    let hasBuild: Bool
}

struct AppSummary: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let bundleId: String

    private enum CodingKeys: String, CodingKey { case id, name = "name", bundleId = "bundleId" }

    /// Tolerate null/missing name or bundleId so one odd app does not hide the list.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = (try? c.decodeIfPresent(String.self, forKey: .name)) ?? "(unnamed app)"
        bundleId = (try? c.decodeIfPresent(String.self, forKey: .bundleId)) ?? ""
    }

    /// Explicit memberwise init (the Decodable one above suppresses it); used
    /// by the Play Console onboarding to wrap `appsList` entries.
    init(id: String, name: String, bundleId: String) {
        self.id = id
        self.name = name
        self.bundleId = bundleId
    }
}

enum CodeLang: String, CaseIterable, Identifiable {
    case swift, typescript = "TypeScript", curl = "cURL", python = "Python"
    var id: String { rawValue }
    var apiName: String {
        switch self {
        case .swift: return "swift"
        case .typescript: return "typescript"
        case .curl: return "curl"
        case .python: return "python"
        }
    }
    var ext: String {
        switch self {
        case .swift: return "swift"
        case .typescript: return "ts"
        case .curl: return "sh"
        case .python: return "py"
        }
    }
}

// MARK: - formatting helpers

/// Pretty-print raw JSON text (MCP tool results are JSON strings).
func prettyJSON(_ text: String) -> String {
    guard let data = text.data(using: .utf8),
          let obj = try? JSONSerialization.jsonObject(with: data),
          let out = try? JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys]) else {
        return text
    }
    return String(decoding: out, as: UTF8.self)
}

func jsonString(_ any: Any) -> String {
    guard JSONSerialization.isValidJSONObject(any),
          let data = try? JSONSerialization.data(withJSONObject: any, options: [.prettyPrinted, .sortedKeys]) else {
        return "\(any)"
    }
    return String(decoding: data, as: UTF8.self)
}

func jsonObject(_ text: String) -> Any? {
    guard let data = text.data(using: .utf8) else { return nil }
    return try? JSONSerialization.jsonObject(with: data)
}

/// Tool arguments for Try-it; falls back to `{}`.
func parseArguments(_ text: String) -> Any {
    jsonObject(text) ?? [String: Any]()
}

func formatBytes(_ n: Int) -> String {
    ByteCountFormatter.string(fromByteCount: Int64(n), countStyle: .file)
}

func formatDuration(_ ms: Int) -> String {
    ms < 1000 ? "\(ms) ms" : String(format: "%.2f s", Double(ms) / 1000)
}

func relativeTime(_ date: Date) -> String {
    let f = RelativeDateTimeFormatter()
    f.unitsStyle = .short
    return f.localizedString(for: date, relativeTo: Date())
}

func formatClock(_ date: Date) -> String {
    let f = DateFormatter()
    f.dateFormat = "HH:mm:ss"
    return f.string(from: date)
}

#if canImport(UIKit)
import UIKit
func copyToClipboard(_ text: String) {
    UIPasteboard.general.string = text
}
#else
func copyToClipboard(_ text: String) {}
#endif

extension Data {
    var base64URLEncoded: String {
        base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    static func base64URLDecoded(_ s: String) -> Data? {
        var b = s.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while b.count % 4 != 0 { b.append("=") }
        return Data(base64Encoded: b)
    }
}
