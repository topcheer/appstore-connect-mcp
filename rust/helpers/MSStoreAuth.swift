import Foundation
// Linux keeps the URL loading system in its own module; Apple platforms do not have it.
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Minimal Microsoft Store submission API client.
///
/// - Mints an Azure AD access token with the client-credential flow
///   (`POST https://login.microsoftonline.com/{tenant}/oauth2/token`) and caches
///   it until 5 minutes before it expires.
/// - Responses come back as plain JSON (`Any`); a non-2xx answer becomes
///   `MSSTOREError`.
/// - No dependencies beyond Foundation. Requires macOS 12 / iOS 15.
///
/// The Azure AD application must be associated with the Partner Center account
/// (Account settings > User management > Add Azure AD application).
///
/// Snippets pass absolute URLs: the submission API lives under
/// `https://manage.devcenter.microsoft.com/v1.0/my`.
public struct MSSTOREError: Error {
    public let status: Int
    /// `code` of the Store's error object, empty when the body is not JSON.
    public let code: String
    public let message: String
}

public final class MSSTOREClient {
    private let tenantId: String
    private let clientId: String
    private let clientSecret: String
    /// `https://login.microsoftonline.com`, or a sovereign cloud's authority.
    private let authority: String
    private let session: URLSession
    private let lock = NSLock()
    private var cachedToken: String?
    private var tokenExpiresAt = Date.distantPast

    public init(
        tenantId: String,
        clientId: String,
        clientSecret: String,
        authority: String = "https://login.microsoftonline.com"
    ) {
        self.tenantId = tenantId
        self.clientId = clientId
        self.clientSecret = clientSecret
        self.authority = authority.hasSuffix("/") ? String(authority.dropLast()) : authority
        session = URLSession(configuration: .ephemeral)
    }

    /// A valid access token (minted again 5 minutes before it expires).
    public func token() async throws -> String {
        lock.lock()
        let cached = cachedToken
        let expiresAt = tokenExpiresAt
        lock.unlock()
        if let cached, Date() < expiresAt { return cached }

        var req = URLRequest(url: URL(string: "\(authority)/\(tenantId)/oauth2/token")!)
        req.httpMethod = "POST"
        req.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let form = [
            "grant_type": "client_credentials",
            "client_id": clientId,
            "client_secret": clientSecret,
            "resource": "https://manage.devcenter.microsoft.com",
        ]
        req.httpBody = form
            .map { "\($0.key)=\(MSSTOREClient.formEncode($0.value))" }
            .joined(separator: "&")
            .data(using: .utf8)
        let (data, response) = try await session.data(for: req)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        guard (200..<300).contains(status), let token = json?["access_token"] as? String, !token.isEmpty else {
            throw MSSTOREError(
                status: status,
                code: json?["error"] as? String ?? "AUTH",
                message: json?["error_description"] as? String
                    ?? String(String(data: data, encoding: .utf8)?.prefix(200) ?? "")
            )
        }
        let lifetime = (json?["expires_in"] as? Double) ?? 3600
        lock.lock()
        cachedToken = token
        tokenExpiresAt = Date().addingTimeInterval(max(60, lifetime - 300))
        lock.unlock()
        return token
    }

    /// One request. `query` is appended to the URL, `body` is sent as JSON.
    public func send(
        _ method: String,
        _ url: String,
        query: [String: String] = [:],
        body: Any? = nil
    ) async throws -> (status: Int, json: Any?) {
        guard var components = URLComponents(string: url) else {
            throw MSSTOREError(status: 0, code: "URL", message: "invalid URL: \(url)")
        }
        if !query.isEmpty {
            components.queryItems = query.sorted { $0.key < $1.key }.map { URLQueryItem(name: $0.key, value: $0.value) }
        }
        var req = URLRequest(url: components.url ?? URL(string: url)!)
        req.httpMethod = method
        req.setValue("Bearer \(try await token())", forHTTPHeaderField: "Authorization")
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = try JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])
        }
        let (data, response) = try await session.data(for: req)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = (try? JSONSerialization.jsonObject(with: data)) as Any?
        if !(200..<300).contains(status) {
            let object = json as? [String: Any]
            let first = (object?["errors"] as? [[String: Any]])?.first
            throw MSSTOREError(
                status: status,
                code: (object?["code"] as? String) ?? (first?["code"] as? String) ?? "",
                message: (object?["message"] as? String)
                    ?? (first?["message"] as? String)
                    ?? String(String(data: data, encoding: .utf8)?.prefix(200) ?? "")
            )
        }
        return (status, json)
    }

    public func get(_ url: String, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("GET", url, query: query)
    }

    public func post(_ url: String, body: Any? = nil, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("POST", url, query: query, body: body)
    }

    public func delete(_ url: String, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("DELETE", url, query: query)
    }

    /// PUT raw bytes to an Azure Blob SAS URL: the submission ZIP to the
    /// `fileUploadUrl` of a submission (create/get it first). No Store token on that call.
    public func upload(_ url: String, data zipData: Data) async throws -> (status: Int, json: Any?) {
        var req = URLRequest(url: URL(string: url)!)
        req.httpMethod = "PUT"
        req.setValue("BlockBlob", forHTTPHeaderField: "x-ms-blob-type")
        req.setValue("application/zip", forHTTPHeaderField: "Content-Type")
        req.httpBody = zipData
        let (body, response) = try await session.data(for: req)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = (try? JSONSerialization.jsonObject(with: body)) as Any?
        if !(200..<300).contains(status) {
            throw MSSTOREError(
                status: status,
                code: "UPLOAD",
                message: String(String(data: body, encoding: .utf8)?.prefix(200) ?? "")
            )
        }
        return (status, json)
    }

    // MARK: - Helpers

    /// `application/x-www-form-urlencoded` value encoding.
    static func formEncode(_ s: String) -> String {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        return s.addingPercentEncoding(withAllowedCharacters: allowed) ?? s
    }
}

/// The client the snippets call: configured from the same environment as
/// `msstore-mcp` (`MICROSOFT_STORE_TENANT_ID`, `MICROSOFT_STORE_CLIENT_ID`,
/// `MICROSOFT_STORE_CLIENT_SECRET`, optional `MSSTORE_AUTH_BASE`).
public enum MSSTORE {
    public static let shared: MSSTOREClient = {
        let env = ProcessInfo.processInfo.environment
        return MSSTOREClient(
            tenantId: env["MICROSOFT_STORE_TENANT_ID"] ?? "<TENANT_ID>",
            clientId: env["MICROSOFT_STORE_CLIENT_ID"] ?? "<CLIENT_ID>",
            clientSecret: env["MICROSOFT_STORE_CLIENT_SECRET"] ?? "<CLIENT_SECRET>",
            authority: env["MSSTORE_AUTH_BASE"] ?? "https://login.microsoftonline.com"
        )
    }()
}
