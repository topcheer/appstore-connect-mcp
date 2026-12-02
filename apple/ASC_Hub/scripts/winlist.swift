// Lists CoreGraphics windows of a given owner (prints id, layer, bounds, onscreen).
// Used by the screenshot pipeline: NSPopover windows are not "capturable" for
// the screenshot tool but screencapture -l <id> works and keeps the alpha channel.
import Foundation
import CoreGraphics

let owner = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "ASC Hub"
let list = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
for w in list where (w[kCGWindowOwnerName as String] as? String) == owner {
    let id = w[kCGWindowNumber as String] as? Int ?? 0
    let layer = w[kCGWindowLayer as String] as? Int ?? -1
    let onscreen = w[kCGWindowIsOnscreen as String] as? Bool ?? false
    let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let name = w[kCGWindowName as String] as? String ?? ""
    print("\(id)\tlayer=\(layer)\tonscreen=\(onscreen)\tbounds=\(b["X"] ?? 0),\(b["Y"] ?? 0) \(b["Width"] ?? 0)x\(b["Height"] ?? 0)\t\(name)")
}
