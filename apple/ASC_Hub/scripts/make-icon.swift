// make-icon.swift — renders the hub app icon (1024×1024, opaque) with CoreGraphics.
// Usage: swift make-icon.swift <output.png> [size]
//   ICON_ACCENT / ICON_VIOLET / ICON_MID ("r,g,b" in 0...1) recolor the same hub
//   design for the other stores; the defaults are the ASC Hub colors.
//     ICON_ACCENT=0.00,0.47,0.83 ICON_VIOLET=0.00,0.74,0.83 ICON_MID=0.05,0.22,0.50  # MS Store Hub
import Foundation
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers

let size = CommandLine.arguments.count > 2 ? Int(CommandLine.arguments[2])! : 1024
let out = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "AppIcon.png")
let s = CGFloat(size)
let rect = CGRect(x: 0, y: 0, width: s, height: s)

let cs = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: cs,
                    bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
let rgba = CGImageAlphaInfo.premultipliedLast.rawValue

func rgba(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> CGColor {
    CGColor(red: r, green: g, blue: b, alpha: a)
}
func envColor(_ name: String, _ fallback: (CGFloat, CGFloat, CGFloat)) -> CGColor {
    guard let raw = ProcessInfo.processInfo.environment[name] else {
        return rgba(fallback.0, fallback.1, fallback.2)
    }
    let parts = raw.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
    guard parts.count == 3 else { return rgba(fallback.0, fallback.1, fallback.2) }
    return rgba(CGFloat(parts[0]), CGFloat(parts[1]), CGFloat(parts[2]))
}
let accent = envColor("ICON_ACCENT", (0.36, 0.49, 1.0))
let violet = envColor("ICON_VIOLET", (0.54, 0.36, 1.0))
let mid = envColor("ICON_MID", (0.27, 0.22, 0.60))
let white = rgba(1, 1, 1)

// Background: deep navy → indigo → brand blue diagonal (iOS applies the mask).
let bg = CGGradient(colorsSpace: cs, colors: [rgba(0.10, 0.12, 0.21), mid, accent] as CFArray,
                    locations: [0, 0.55, 1])!
ctx.drawLinearGradient(bg, start: CGPoint(x: 0, y: s), end: CGPoint(x: s, y: 0), options: [])

// Geometry.
let c = CGPoint(x: s / 2, y: s / 2)
let nodeR = s * 0.055
let orbit = s * 0.27
let nodes: [(CGFloat, CGColor)] = [(90, accent), (210, violet), (330, white)]
let points = nodes.map { deg, _ in
    let a = deg * .pi / 180
    return CGPoint(x: c.x + orbit * CGFloat(cos(a)), y: c.y + orbit * CGFloat(sin(a)))
}

// Glows are drawn into an alpha bitmap and composited, so they fade to nothing
// instead of to a visible disc on the gradient.
let glow = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: cs, bitmapInfo: rgba)!
func radial(_ layer: CGContext, _ center: CGPoint, _ radius: CGFloat, _ color: CGColor, _ alpha: CGFloat) {
    let comps = color.components!
    let g = CGGradient(colorsSpace: cs, colors: [
        rgba(comps[0], comps[1], comps[2], alpha),
        rgba(comps[0], comps[1], comps[2], 0),
    ] as CFArray, locations: [0, 1])!
    layer.drawRadialGradient(g, startCenter: center, startRadius: 0, endCenter: center, endRadius: radius, options: [])
}
radial(glow, c, s * 0.40, accent, 0.55)
for (p, (_, color)) in zip(points, nodes) {
    radial(glow, p, nodeR * 2.4, color, 0.75)
}
ctx.draw(glow.makeImage()!, in: rect)

// Links from the hub to each node.
ctx.setStrokeColor(rgba(1, 1, 1, 0.6))
ctx.setLineWidth(s * 0.018)
ctx.setLineCap(.round)
for p in points {
    ctx.move(to: c)
    ctx.addLine(to: p)
    ctx.strokePath()
}
// Node discs.
for (p, (_, color)) in zip(points, nodes) {
    ctx.setFillColor(color)
    ctx.fillEllipse(in: CGRect(x: p.x - nodeR, y: p.y - nodeR, width: nodeR * 2, height: nodeR * 2))
}

// The hub core: white disc with a power glyph in brand blue.
let coreR = s * 0.155
let coreGlow = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: cs, bitmapInfo: rgba)!
radial(coreGlow, c, coreR * 1.9, white, 0.35)
ctx.draw(coreGlow.makeImage()!, in: rect)
ctx.setFillColor(white)
ctx.fillEllipse(in: CGRect(x: c.x - coreR, y: c.y - coreR, width: coreR * 2, height: coreR * 2))

ctx.setStrokeColor(accent)
ctx.setLineWidth(s * 0.028)
ctx.setLineCap(.round)
let r = coreR * 0.52
let ringCenter = CGPoint(x: c.x, y: c.y - coreR * 0.08)
ctx.addArc(center: ringCenter, radius: r, startAngle: 300 * .pi / 180, endAngle: 240 * .pi / 180, clockwise: false)
ctx.strokePath()
ctx.move(to: CGPoint(x: c.x, y: c.y + coreR * 0.72))
ctx.addLine(to: CGPoint(x: c.x, y: c.y + coreR * 0.02))
ctx.strokePath()

let img = ctx.makeImage()!
let dest = CGImageDestinationCreateWithURL(out as CFURL, UTType.png.identifier as CFString, 1, nil)!
CGImageDestinationAddImage(dest, img, nil)
CGImageDestinationFinalize(dest)
print("wrote \(out.path) (\(size)×\(size))")
