import Foundation
import CryptoKit

/// Minimal App Store Connect API client.
///
/// - Signs the ES256 JWT with your .p8 key (App Store Connect → Users and
///   Access → Integrations → App Store Connect API) and caches it for ~19 min.
/// - Speaks JSON:API: responses come back as plain JSON (`Any`), Apple's
///   `errors[]` becomes `ASCError`, `getAll` follows `links.next`.
/// - No dependencies beyond Foundation + CryptoKit.
///
/// Configure via environment (APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _P8) or
/// construct your own instance and replace `ASC.shared` in the snippets.
public enum ASC {
    public static let shared: ASCClient = {
        let env = ProcessInfo.processInfo.environment
        return try! ASCClient(
            issuerId: env["APP_STORE_CONNECT_ISSUER_ID"] ?? "<ISSUER_ID>",
            keyId: env["APP_STORE_CONNECT_KEY_ID"] ?? "<KEY_ID>",
            p8: env["APP_STORE_CONNECT_P8"]
                ?? "-----BEGIN PRIVATE KEY-----\n<PASTE YOUR .p8 KEY BODY HERE>\n-----END PRIVATE KEY-----"
        )
    }()
}

public final class ASCClient: @unchecked Sendable {
    public struct ASCError: Error, CustomStringConvertible {
        public let status: Int
        public let code: String
        public let detail: String
        public var description: String { "ASC \(status) \(code): \(detail)" }
    }

    public let base = URL(string: "https://api.appstoreconnect.apple.com")!
    private let issuerId: String
    private let keyId: String
    private let key: P256.Signing.PrivateKey
    private let session: URLSession
    private var cachedToken: (value: String, expiresAt: Date)?
    private let lock = NSLock()

    public init(issuerId: String, keyId: String, p8: String, session: URLSession = .shared) throws {
        self.issuerId = issuerId
        self.keyId = keyId
        // Accepts the .p8 file content as-is (PKCS#8 PEM) or a raw base64 body.
        let pem = p8.contains("BEGIN") ? p8 : "-----BEGIN PRIVATE KEY-----\n\(p8)\n-----END PRIVATE KEY-----"
        self.key = try P256.Signing.PrivateKey(pemRepresentation: pem)
        self.session = session
    }

    /// ES256 JWT (`kid` header, `iss`/`iat`/`exp`/`aud` claims), cached.
    public func token(now: Date = Date()) throws -> String {
        lock.lock()
        defer { lock.unlock() }
        if let c = cachedToken, c.expiresAt > now.addingTimeInterval(60) {
            return c.value
        }
        let iat = Int(now.timeIntervalSince1970)
        let exp = iat + 20 * 60
        let header = #"{"alg":"ES256","kid":"\#(keyId)","typ":"JWT"}"#
        let payload = #"{"iss":"\#(issuerId)","iat":\#(iat),"exp":\#(exp),"aud":"appstoreconnect-v1"}"#
        let input = Self.b64url(Data(header.utf8)) + "." + Self.b64url(Data(payload.utf8))
        let signature = try key.signature(for: Data(input.utf8)).rawRepresentation // P1363 r||s = ES256
        let jwt = input + "." + Self.b64url(signature)
        cachedToken = (jwt, Date(timeIntervalSince1970: Double(exp)))
        return jwt
    }

    /// One request. `path` may be a full `links.next` URL.
    public func send(_ method: String, _ path: String, query: [String: String] = [:], body: Any? = nil) async throws -> (status: Int, json: Any?) {
        var pathPart = path
        if path.hasPrefix(base.absoluteString) {
            pathPart = String(path.dropFirst(base.absoluteString.count))
        }
        var components = URLComponents(url: base.appendingPathComponent(pathPart), resolvingAgainstBaseURL: false)!
        if !query.isEmpty {
            components.queryItems = query
                .sorted { $0.key < $1.key }
                .map { URLQueryItem(name: $0.key, value: $0.value) }
        }
        var request = URLRequest(url: components.url!)
        request.httpMethod = method
        request.setValue("Bearer " + (try token()), forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let body {
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, response) = try await session.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json: Any? = data.isEmpty ? nil : try? JSONSerialization.jsonObject(with: data)
        if !(200..<300).contains(status) {
            if let errors = (json as? [String: Any])?["errors"] as? [[String: Any]], let first = errors.first {
                throw ASCError(status: status, code: first["code"] as? String ?? "", detail: first["detail"] as? String ?? "")
            }
            throw ASCError(status: status, code: "HTTP_ERROR", detail: String(data: data, encoding: .utf8) ?? "")
        }
        return (status, json)
    }

    public func get(_ path: String, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("GET", path, query: query)
    }

    public func post(_ path: String, body: Any, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("POST", path, query: query, body: body)
    }

    public func patch(_ path: String, body: Any) async throws -> (status: Int, json: Any?) {
        try await send("PATCH", path, body: body)
    }

    @discardableResult
    public func delete(_ path: String) async throws -> (status: Int, json: Any?) {
        try await send("DELETE", path)
    }

    /// Follow JSON:API `links.next`. `pluck` maps each page's `data` array to
    /// the values you want, e.g. `{ $0.compactMap { ($0 as? [String: Any])?["id"] as? String } }`.
    public func getAll<T>(_ path: String, query: [String: String] = [:], pluck: @escaping ([Any]) -> [T]) async throws -> [T] {
        var result: [T] = []
        var next: String? = path
        var pageQuery = query
        while let current = next {
            let (_, json) = try await send("GET", current, query: pageQuery)
            pageQuery = [:]
            guard let object = json as? [String: Any] else { break }
            result += pluck(object["data"] as? [Any] ?? [])
            next = (object["links"] as? [String: Any])?["next"] as? String
        }
        return result
    }

    private static func b64url(_ data: Data) -> String {
        data.base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}
