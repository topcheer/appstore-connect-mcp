import Foundation
import CryptoKit
import Security

/// Stores the hub credentials (App Store Connect .p8 handoff, or the Google
/// Play service-account key for the Play Console Hub).
///
/// On devices with a Secure Enclave the key material is sealed with an
/// AES-GCM key derived from an ECDH secret with a P-256 key that lives inside
/// the Secure Enclave (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`,
/// biometry/current-device only). The simulator has no Secure Enclave, so a
/// plain Keychain item with the same accessibility class is used instead.
enum SecureStore {
    static let defaultService = "gg.ai.aschub.credentials"
    private static let account = "asc-key"
    private static let seAccount = "se-wrapping-key"

    enum StoreError: Error, LocalizedError {
        case secureEnclaveUnavailable, keychain(OSStatus), crypto(String)
        var errorDescription: String? {
            switch self {
            case .secureEnclaveUnavailable: return "Secure Enclave unavailable"
            case .keychain(let s): return "Keychain error \(s)"
            case .crypto(let m): return m
            }
        }
    }

    // MARK: public API

    static func save<T: Encodable>(_ value: T, service: String = defaultService) throws {
        let payload = try JSONEncoder().encode(value)
        var blob: Data
        if SecureEnclave.isAvailable, let sealed = try? sealWithSecureEnclave(payload, service: service) {
            blob = Data("$SE$".utf8) + sealed
            log("sealed with Secure Enclave (\(blob.count) bytes)")
        } else {
            // No Secure Enclave (simulator) or sealing unavailable: Keychain protection only.
            blob = Data([0x01]) + payload
            log("stored with Keychain protection only (\(blob.count) bytes)")
        }
        try setKeychain(blob, service: service)
        log("keychain write ok")
    }

    static func load<T: Decodable>(_ type: T.Type, service: String = defaultService) -> T? {
        guard let stored = getKeychain(service: service), !stored.isEmpty else {
            log("load: nothing in keychain")
            return nil
        }
        let plain: Data
        if stored.starts(with: Data("$SE$".utf8)) {
            do {
                plain = try openWithSecureEnclave(Data(stored.dropFirst(4)), service: service)
            } catch {
                log("load: SE open failed: \(error)")
                plain = Data()
            }
            log("load: SE blob, opened=\(!plain.isEmpty)")
        } else if stored.first == 0x01 {
            plain = Data(stored.dropFirst())
            log("load: plain blob, \(plain.count) bytes")
        } else {
            log("load: unknown blob format")
            return nil
        }
        do {
            let value = try JSONDecoder().decode(T.self, from: plain)
            log("load: decoded \(T.self), \(plain.count) bytes")
            return value
        } catch {
            log("load: decode failed \(error)")
            return nil
        }
    }

    static func delete(service: String = defaultService) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
        let seQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: seAccount,
        ]
        SecItemDelete(seQuery as CFDictionary)
    }

    static var isHardwareBacked: Bool { SecureEnclave.isAvailable }

    private static func log(_ message: String) {
        FileHandle.standardError.write(Data("[ASC Hub:store] \(message)\n".utf8))
    }

    // MARK: Secure Envelope sealing

    private static func secureEnclaveKey(create: Bool, service: String) throws -> SecureEnclave.P256.KeyAgreement.PrivateKey {
        if let data = getKeychain(account: seAccount, service: service) {
            do {
                return try SecureEnclave.P256.KeyAgreement.PrivateKey(dataRepresentation: data)
            } catch {
                log("SE key restore failed: \(error)")
                throw StoreError.crypto("Secure Enclave key could not be restored: \(error.localizedDescription)")
            }
        }
        log("SE wrapping key not in keychain (create=\(create))")
        guard create else { throw StoreError.secureEnclaveUnavailable }
        let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, [.privateKeyUsage], nil)!
        let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(accessControl: access)
        try setKeychain(key.dataRepresentation, account: seAccount, service: service)
        return key
    }

    private static func sealWithSecureEnclave(_ plaintext: Data, service: String) throws -> Data {
        let seKey = try secureEnclaveKey(create: true, service: service)
        let ephemeral = P256.KeyAgreement.PrivateKey()
        let shared = try ephemeral.sharedSecretFromKeyAgreement(with: seKey.publicKey)
        let key = shared.hkdfDerivedSymmetricKey(using: SHA256.self, salt: Data("asc-hub".utf8),
                                                 sharedInfo: ephemeral.publicKey.x963Representation, outputByteCount: 32)
        let sealed = try AES.GCM.seal(plaintext, using: key, authenticating: Data("creds".utf8))
        guard let combined = sealed.combined else { throw StoreError.crypto("sealing failed") }
        // X9.63 uncompressed point: exactly 65 bytes on every platform.
        let eph = ephemeral.publicKey.x963Representation
        log("seal: eph=\(eph.count) combined=\(combined.count)")
        return eph + combined
    }

    private static func openWithSecureEnclave(_ blob: Data, service: String) throws -> Data {
        let ephCount = 65
        guard blob.count > ephCount + 28 else { throw StoreError.crypto("blob too short") }
        let ephRaw = blob.prefix(ephCount)
        let combined = blob.dropFirst(ephCount)
        let seKey = try secureEnclaveKey(create: false, service: service)
        let eph = try P256.KeyAgreement.PublicKey(x963Representation: ephRaw)
        let shared = try seKey.sharedSecretFromKeyAgreement(with: eph)
        let key = shared.hkdfDerivedSymmetricKey(using: SHA256.self, salt: Data("asc-hub".utf8),
                                                 sharedInfo: Data(ephRaw), outputByteCount: 32)
        let box = try AES.GCM.SealedBox(combined: Data(combined))
        return try AES.GCM.open(box, using: key, authenticating: Data("creds".utf8))
    }

    // MARK: Keychain

    private static func baseQuery(account: String, service: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    private static func setKeychain(_ data: Data, account: String = account, service: String) throws {
        var query = baseQuery(account: account, service: service)
        SecItemDelete(query as CFDictionary)
        query[kSecValueData as String] = data
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else {
            log("keychain write failed: \(status)")
            throw StoreError.keychain(status)
        }
        log("keychain write ok")
    }

    private static func getKeychain(account: String = account, service: String) -> Data? {
        var query = baseQuery(account: account, service: service)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &out)
        guard status == errSecSuccess else { return nil }
        return out as? Data
    }
}
