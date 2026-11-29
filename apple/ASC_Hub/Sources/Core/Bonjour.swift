import Foundation

/// Advertises `_mcp._tcp` on the local link with the ASC Hub TXT record.
/// Uses dns_sd directly because the TCP socket belongs to the Rust core
/// (NWListener.Service would need its own listener).
final class BonjourAdvertiser {
    private var ref: DNSServiceRef?
    private let queue = DispatchQueue(label: "gg.ai.aschub.bonjour")

    var isActive: Bool { ref != nil }

    /// 0 on success, a dns_sd error code otherwise (kDNSServiceErr_NameConflict
    /// = -65554 when another device already advertises this name).
    var onResult: ((Int) -> Void)?

    func start(name: String, port: UInt16, txt: [String: String]) throws {
        stop()
        var record = TXTRecordRef()
        TXTRecordCreate(&record, 255, nil)
        for (key, value) in txt {
            var value = value
            value.withUTF8 { buf in
                _ = TXTRecordSetValue(&record, key, UInt8(buf.count), buf.baseAddress)
            }
        }
        let len = TXTRecordGetLength(&record)
        let bytes = TXTRecordGetBytesPtr(&record)
        let networkPort = UInt16(bigEndian: port)

        var newRef: DNSServiceRef?
        let context = Unmanaged.passUnretained(self).toOpaque()
        let callback: DNSServiceRegisterReply = { _, _, errorCode, _, _, _, context in
            guard let context else { return }
            let me = Unmanaged<BonjourAdvertiser>.fromOpaque(context).takeUnretainedValue()
            let code = Int(errorCode)
            me.queue.async { me.onResult?(code) }
        }
        let err: DNSServiceErrorType = name.withCString { nameC in
            DNSServiceRegister(&newRef, kDNSServiceFlagsNoAutoRename, UInt32(kDNSServiceInterfaceIndexAny),
                               nameC, "_mcp._tcp.", "local.", nil, networkPort, len, bytes,
                               callback, context)
        }
        guard err == kDNSServiceErr_NoError, let newRef else {
            throw NSError(domain: "asc-hub.bonjour", code: Int(err),
                          userInfo: [NSLocalizedDescriptionKey: "Bonjour registration failed (\(err))"])
        }
        ref = newRef
        DNSServiceSetDispatchQueue(newRef, queue)
    }

    func stop() {
        if let ref {
            DNSServiceRefDeallocate(ref)
        }
        ref = nil
    }
}
