import Foundation
import Security

/// Minimal Google Play Developer API client.
///
/// - Mints an OAuth2 access token from a service-account key: RS256 JWT
///   (PKCS#1 v1.5 + SHA-256, Security.framework) exchanged at the token endpoint,
///   cached for ~55 minutes.
/// - Responses come back as plain JSON (`Any`); Google's `error` object
///   becomes `GPLAYError`.
/// - No dependencies beyond Foundation + Security. Requires macOS 12 / iOS 15.
///
/// Snippets pass absolute URLs because Google spreads the Play APIs over
/// several hosts (androidpublisher, playdeveloperreporting, playgameservices,
/// playintegrity, playcustomapp).
public enum GPLAY {
    public static let shared: GPLAYClient = {
        let env = ProcessInfo.processInfo.environment
        if let path = env["GOOGLE_PLAY_SERVICE_ACCOUNT_FILE"],
           let key = GPLAYClient.loadKeyFile(path),
           let client = try? GPLAYClient(key: key, scopes: GPLAY.defaultScopes) {
            return client
        }
        return GPLAYClient(
            clientEmail: env["GOOGLE_PLAY_CLIENT_EMAIL"] ?? "<CLIENT_EMAIL>",
            privateKeyPem: env["GOOGLE_PLAY_PRIVATE_KEY"]
                ?? "-----BEGIN PRIVATE KEY-----\n<PASTE THE SERVICE-ACCOUNT KEY BODY HERE>\n-----END PRIVATE KEY-----",
            scopes: GPLAY.defaultScopes
        )
    }()

    public static var defaultScopes: [String] {
        (ProcessInfo.processInfo.environment["GOOGLE_PLAY_SCOPES"]
            ?? "https://www.googleapis.com/auth/androidpublisher https://www.googleapis.com/auth/playdeveloperreporting")
            .split(separator: " ").map(String.init)
    }
}

public final class GPLAYClient: @unchecked Sendable {
    public struct GPLAYError: Error, CustomStringConvertible {
        public let status: Int
        public let message: String
        public let reason: String
        public var description: String { "HTTP \(status) \(reason): \(message)" }
    }

    public let clientEmail: String
    public let privateKeyPem: String
    public let scopes: [String]
    public var tokenUri = "https://oauth2.googleapis.com/token"
    public var session: URLSession = .shared

    private let lock = NSLock()
    private var cached: (token: String, expiresAt: Date)?

    public init(clientEmail: String, privateKeyPem: String, scopes: [String]) {
        self.clientEmail = clientEmail
        self.privateKeyPem = privateKeyPem
        self.scopes = scopes
    }

    /// Build from a service-account JSON file (the `key` object of the download).
    public convenience init(key: [String: Any], scopes: [String]) throws {
        guard let email = key["client_email"] as? String,
              let pem = key["private_key"] as? String else {
            throw GPLAYError(status: 0, message: "service-account JSON lacks client_email / private_key", reason: "INVALID_KEY")
        }
        self.init(clientEmail: email, privateKeyPem: pem, scopes: scopes)
        if let uri = key["token_uri"] as? String { tokenUri = uri }
    }

    static func loadKeyFile(_ path: String) -> [String: Any]? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)),
              let key = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return key
    }

    // MARK: - Token

    /// A valid access token (minted once per ~55 minutes).
    public func token(now: Date = Date()) async throws -> String {
        if let cached = cachedToken(now: now) { return cached }
        let assertion = try jwt(now: now)
        var req = URLRequest(url: URL(string: tokenUri)!)
        req.httpMethod = "POST"
        req.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        let form = [
            "grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer",
            "assertion=" + Self.percentEncode(assertion),
        ].joined(separator: "&")
        req.httpBody = Data(form.utf8)
        let (data, response) = try await session.data(for: req)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        guard (200..<300).contains(status), let token = json?["access_token"] as? String else {
            let err = json?["error_description"] as? String ?? String(data: data, encoding: .utf8) ?? ""
            throw GPLAYError(status: status, message: err, reason: json?["error"] as? String ?? "TOKEN")
        }
        storeToken(token, now: now)
        return token
    }

    // Locking stays in synchronous helpers: NSLock is unavailable from async contexts in Swift 6.
    private func cachedToken(now: Date) -> String? {
        lock.lock()
        defer { lock.unlock() }
        if let c = cached, c.expiresAt > now.addingTimeInterval(60) { return c.token }
        return nil
    }

    private func storeToken(_ token: String, now: Date) {
        lock.lock()
        defer { lock.unlock() }
        cached = (token, now.addingTimeInterval(55 * 60))
    }

    /// The service-account assertion: RS256 JWT with `iss`/`scope`/`aud`/`iat`/`exp`.
    public func jwt(now: Date = Date()) throws -> String {
        let iat = Int(now.timeIntervalSince1970)
        let header = Self.b64url(Data(#"{"alg":"RS256","typ":"JWT"}"#.utf8))
        let scope = scopes.joined(separator: " ")
        let payload = Self.b64url(Data(
            "{\"iss\":\(Self.jsonString(clientEmail)),\"scope\":\(Self.jsonString(scope)),\"aud\":\(Self.jsonString(tokenUri)),\"iat\":\(iat),\"exp\":\(iat + 3600)}".utf8
        ))
        let input = header + "." + payload
        let signature = try Self.rs256Sign(input: input, privateKeyPem: privateKeyPem)
        return input + "." + signature
    }

    /// RS256 = PKCS#1 v1.5 with SHA-256 over the DER-encoded PKCS#8 key.
    public static func rs256Sign(input: String, privateKeyPem: String) throws -> String {
        let der = try pkcs8Der(fromPem: privateKeyPem)
        let signature = try rs256Sign(input: input, pkcs8Der: der)
        return signature
    }

    /// Deterministic (PKCS#1 v1.5), so callers can pin a vector for tests.
    public static func rs256Sign(input: String, pkcs8Der: Data) throws -> String {
        let attributes: [CFString: Any] = [
            kSecAttrKeyType: kSecAttrKeyTypeRSA,
            kSecAttrKeyClass: kSecAttrKeyClassPrivate,
        ]
        var error: Unmanaged<CFError>?
        guard let key = SecKeyCreateWithData(rsaPrivateKeyDer(fromPkcs8: pkcs8Der) as CFData, attributes as CFDictionary, &error) else {
            throw error?.takeRetainedValue() as Error? ?? GPLAYError(status: 0, message: "invalid PKCS#8 RSA key", reason: "KEY")
        }
        guard let signature = SecKeyCreateSignature(key, .rsaSignatureMessagePKCS1v15SHA256, Data(input.utf8) as CFData, &error) else {
            throw error?.takeRetainedValue() as Error? ?? GPLAYError(status: 0, message: "RS256 signing failed", reason: "SIGN")
        }
        return b64url(signature as Data)
    }

    /// Security.framework imports RSA keys as PKCS#1 (`RSAPrivateKey`); Google
    /// service-account keys are PKCS#8, so the OCTET STRING inside
    /// `SEQUENCE { version, AlgorithmIdentifier, privateKey }` is unwrapped.
    static func rsaPrivateKeyDer(fromPkcs8 der: Data) -> Data {
        let bytes = [UInt8](der)
        guard bytes.count > 4, bytes[0] == 0x30 else { return der }
        func length(_ i: inout Int) -> Int {
            let first = bytes[i]
            i += 1
            guard first & 0x80 != 0 else { return Int(first) }
            var value = 0
            for _ in 0..<(Int(first) & 0x7f) { value = value << 8 | Int(bytes[i]); i += 1 }
            return value
        }
        var i = 1
        let outer = length(&i)
        guard i + outer == bytes.count, bytes[i] == 0x02 else { return der } // version INTEGER: PKCS#8 shape
        i += 1
        i += length(&i)
        guard bytes[i] == 0x30 else { return der } // AlgorithmIdentifier
        i += 1
        i += length(&i)
        guard bytes[i] == 0x04 else { return der } // privateKey OCTET STRING
        i += 1
        let inner = length(&i)
        return der.subdata(in: i..<(i + inner))
    }

    static func pkcs8Der(fromPem pem: String) throws -> Data {
        let body = pem
            .components(separatedBy: .newlines)
            .filter { !$0.hasPrefix("-----") }
            .joined()
        guard let der = Data(base64Encoded: body, options: .ignoreUnknownCharacters), !der.isEmpty else {
            throw GPLAYError(status: 0, message: "private key is not PEM/base64", reason: "KEY")
        }
        return der
    }

    // MARK: - Requests

    public func send(
        _ method: String,
        _ url: String,
        query: [String: String] = [:],
        body: Any? = nil
    ) async throws -> (status: Int, json: Any?) {
        guard var components = URLComponents(string: url) else {
            throw GPLAYError(status: 0, message: "invalid URL: \(url)", reason: "URL")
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
            let err = (json as? [String: Any])?["error"] as? [String: Any]
            throw GPLAYError(
                status: status,
                message: err?["message"] as? String ?? String(String(data: data, encoding: .utf8)?.prefix(200) ?? ""),
                reason: err?["status"] as? String ?? ""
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

    public func patch(_ url: String, body: Any, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("PATCH", url, query: query, body: body)
    }

    public func delete(_ url: String, query: [String: String] = [:]) async throws -> (status: Int, json: Any?) {
        try await send("DELETE", url, query: query)
    }

    // MARK: - Helpers

    static func b64url(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    static func jsonString(_ s: String) -> String {
        let data = (try? JSONSerialization.data(withJSONObject: [s])) ?? Data("[\"\"]".utf8)
        let text = String(data: data, encoding: .utf8) ?? "\"\""
        return String(text.dropFirst().dropLast())
    }

    static func percentEncode(_ s: String) -> String {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        return s.addingPercentEncoding(withAllowedCharacters: allowed) ?? s
    }
}
