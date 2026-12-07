import Foundation
import ASCConnectCore

/// Thin wrapper over the Rust core's C ABI. Every call returns the core's
/// JSON as a dictionary; `ok == false` means `error` is set. Blocking calls
/// (network, start/stop) must be made off the main thread.
enum Rust {
    struct Failure: Error, LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    typealias JSON = [String: Any]

    private static func decode(_ p: UnsafeMutablePointer<CChar>?) -> JSON {
        guard let p else { return ["ok": false, "error": "core returned NULL"] }
        defer { asc_free(p) }
        let s = String(cString: p)
        guard let data = s.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? JSON else {
            return ["ok": false, "error": "core returned invalid JSON"]
        }
        return obj
    }

    private static func withInput<T>(_ json: Any?, _ body: (UnsafePointer<CChar>?) -> T) -> T {
        guard let json else { return body(nil) }
        let data = (try? JSONSerialization.data(withJSONObject: json)) ?? Data("null".utf8)
        let s = String(decoding: data, as: UTF8.self)
        return s.withCString { body($0) }
    }

    /// Throw unless the core reported ok.
    static func checked(_ r: JSON) throws -> JSON {
        if let ok = r["ok"] as? Bool, ok { return r }
        throw Failure(message: (r["error"] as? String) ?? "unknown core error")
    }

    // MARK: metadata
    static func version() -> JSON { decode(asc_version()) }

    // MARK: server lifecycle
    static func serverStart(_ config: JSON) -> JSON { withInput(config) { decode(asc_server_start($0)) } }
    static func serverStop() -> JSON { decode(asc_server_stop()) }
    static func serverState() -> JSON { decode(asc_server_state()) }

    // MARK: credentials
    static func setCredentials(_ c: JSON) -> JSON { withInput(c) { decode(asc_set_credentials($0)) } }
    /// Play Console Hub: a service-account key instead of the App Store Connect .p8.
    static func installGoogleCredentials(serviceAccountJson: String, remember: Bool) -> JSON {
        withInput(["provider": "google-play", "serviceAccountJson": serviceAccountJson, "remember": remember]) {
            decode(asc_set_credentials($0))
        }
    }
    /// MS Store Hub: the Azure AD app triple (tenant, client, secret).
    static func installMicrosoftCredentials(tenantId: String, clientId: String, clientSecret: String, remember: Bool) -> JSON {
        withInput(["provider": "microsoft-store", "tenantId": tenantId, "clientId": clientId,
                   "clientSecret": clientSecret, "remember": remember]) {
            decode(asc_set_credentials($0))
        }
    }
    static func clearCredentials() -> JSON { decode(asc_clear_credentials()) }
    static func takeCredentials() -> JSON { decode(asc_take_credentials()) }

    // MARK: telemetry
    static func takeEvents() -> JSON { decode(asc_take_events()) }
    static func telemetrySnapshot(bucketMs: Int = 3_600_000, bucketCount: Int = 24) -> JSON {
        withInput(["bucketMs": bucketMs, "bucketCount": bucketCount]) { decode(asc_telemetry_snapshot($0)) }
    }
    static func clearEvents() -> JSON { decode(asc_clear_events()) }

    // MARK: approvals / clients
    static func pendingApprovals() -> JSON { decode(asc_pending_approvals()) }
    static func resolveApproval(_ id: String, _ approve: Bool) -> JSON {
        withInput(["id": id, "approve": approve]) { decode(asc_resolve_approval($0)) }
    }
    static func revokeClient(_ id: String) -> JSON { withInput(["id": id]) { decode(asc_revoke_client($0)) } }
    static func setPairingMode(_ mode: String) -> JSON { withInput(["mode": mode]) { decode(asc_set_pairing_mode($0)) } }
    static func setDemo(_ on: Bool) -> JSON { withInput(["enabled": on]) { decode(asc_set_demo($0)) } }

    // MARK: reference
    static func search(_ q: String, limit: Int = 30) -> JSON { withInput(["query": q, "limit": limit]) { decode(asc_search($0)) } }
    static func operation(_ id: String) -> JSON { withInput(["id": id]) { decode(asc_get_operation($0)) } }
    static func recipes() -> JSON { decode(asc_list_recipes()) }
    static func catalogStats() -> JSON { decode(asc_catalog_stats()) }
    static func recipe(_ id: String, args: [String: String] = [:]) -> JSON {
        withInput(["id": id, "args": args]) { decode(asc_get_recipe($0)) }
    }
    static func callOperation(_ id: String, arguments: Any) -> JSON {
        withInput(["id": id, "arguments": arguments]) { decode(asc_call_operation($0)) }
    }

    // MARK: code generation / suggestions / apps
    static func codegen(lang: String, id: String, args: [String: String] = [:], ids: [String: String] = [:], helper: Bool = false) -> JSON {
        withInput(["lang": lang, "id": id, "args": args, "ids": ids, "helper": helper]) { decode(asc_codegen($0)) }
    }
    static func suggest(appId: String) -> JSON { withInput(["id": appId]) { decode(asc_suggest($0)) } }
    /// Play Console Hub: next steps for one package (same shape as `suggest`).
    static func gplayNextSteps(package: String) -> JSON { withInput(["id": package]) { decode(asc_gplay_next_steps($0)) } }
    static func listApps() -> JSON { decode(asc_list_apps()) }

    // MARK: decoding helpers
    static func decode<T: Decodable>(_ type: T.Type, from json: Any) -> T? {
        guard let data = try? JSONSerialization.data(withJSONObject: json) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }
    static func decodeArray<T: Decodable>(_ type: T.Type, from json: Any?) -> [T] {
        guard let json, let data = try? JSONSerialization.data(withJSONObject: json) else { return [] }
        return (try? JSONDecoder().decode([T].self, from: data)) ?? []
    }
}
