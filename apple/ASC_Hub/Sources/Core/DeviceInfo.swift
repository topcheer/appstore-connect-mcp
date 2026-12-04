import Foundation
#if canImport(UIKit)
import UIKit
#endif

enum DeviceInfo {
    /// Stable per-install identifier (stored in UserDefaults).
    static var deviceId: String {
        let key = Store.current.displayName + ".device-id"
        if let existing = UserDefaults.standard.string(forKey: key) { return existing }
        let id = UUID().uuidString
        UserDefaults.standard.set(id, forKey: key)
        return id
    }

    /// "iPhone" or "iPad" — the device this app runs on, for user-facing copy.
    static var noun: String {
        UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
    }

    static var name: String {
        #if canImport(UIKit)
        let n = UIDevice.current.name
        return n.isEmpty ? Store.current.displayName : n
        #else
        return Host.current().localizedName ?? Store.current.displayName
        #endif
    }

    /// Best-effort Wi‑Fi IPv4 address (en0), for showing the server URL.
    static var localIPv4: String? {
        var ifaddr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifaddr) == 0, let first = ifaddr else { return nil }
        defer { freeifaddrs(ifaddr) }
        var candidates: [(String, String)] = []
        for ptr in sequence(first: first, next: { $0.pointee.ifa_next }) {
            let iface = ptr.pointee
            guard let addr = iface.ifa_addr, addr.pointee.sa_family == UInt8(AF_INET) else { continue }
            let flags = Int32(iface.ifa_flags)
            guard flags & IFF_UP != 0, flags & IFF_LOOPBACK == 0 else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            if getnameinfo(addr, socklen_t(addr.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 {
                let ip = String(cString: host)
                guard !ip.hasPrefix("169.254.") else { continue }
                let name = String(cString: iface.ifa_name)
                candidates.append((name, ip))
            }
        }
        return (candidates.first { $0.0 == "en0" } ?? candidates.first)?.1
    }

    /// Application Support/<hub name> - trusted clients file lives here.
    static var stateDirectory: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = base.appendingPathComponent(Store.current.stateDirectoryName, isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static var appVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0"
    }
}
