import SwiftUI

/// Visual language: dark-first professional tool.
enum Theme {
    static let accent = Color(red: 0.36, green: 0.49, blue: 1.0)        // #5B7CFF
    static let accent2 = Color(red: 0.54, green: 0.36, blue: 1.0)       // #8A5CFF
    static let background = Color(UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(red: 0.043, green: 0.051, blue: 0.071, alpha: 1)
                                       : UIColor(red: 0.961, green: 0.965, blue: 0.980, alpha: 1)
    })
    static let card = Color(UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(red: 0.078, green: 0.094, blue: 0.129, alpha: 1)
                                       : .white
    })
    static let success = Color(red: 0.30, green: 0.85, blue: 0.55)
    static let warning = Color(red: 1.0, green: 0.72, blue: 0.25)
    static let failure = Color(red: 1.0, green: 0.36, blue: 0.36)
    static let mono = Font.system(.callout, design: .monospaced)

    static var gradient: LinearGradient {
        LinearGradient(colors: [accent, accent2], startPoint: .topLeading, endPoint: .bottomTrailing)
    }

    static func status(_ ok: Bool) -> Color { ok ? success : failure }
}

struct Card<Content: View>: View {
    var padding: CGFloat = 16
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(padding)
            .background(Theme.card, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(Color.primary.opacity(0.06), lineWidth: 1)
            )
    }
}

struct Pill: View {
    let text: String
    var color: Color = Theme.success
    var body: some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 8).padding(.vertical, 4)
            .background(color.opacity(0.15), in: Capsule())
            .foregroundStyle(color)
    }
}

struct StatusDot: View {
    let ok: Bool
    var body: some View {
        Circle().fill(Theme.status(ok)).frame(width: 8, height: 8)
    }
}

struct SectionTitle: View {
    let text: String
    var body: some View {
        Text(text.uppercased())
            .font(.caption.weight(.bold))
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct ToastView: View {
    let text: String
    var body: some View {
        Text(text)
            .font(.footnote.weight(.medium))
            .padding(.horizontal, 14).padding(.vertical, 10)
            .background(.ultraThinMaterial, in: Capsule())
            .shadow(color: .black.opacity(0.15), radius: 8, y: 4)
    }
}

/// Mini bar chart for the Today stats (Canvas, no dependencies).
struct MiniBars: View {
    let values: [Int]
    var color: Color = Theme.accent

    var body: some View {
        Canvas { ctx, size in
            let maxV = max(1, values.max() ?? 1)
            let count = max(1, values.count)
            let gap: CGFloat = 2
            let w = max(1, (size.width - gap * CGFloat(count - 1)) / CGFloat(count))
            for (i, v) in values.enumerated() {
                let h = max(2, size.height * CGFloat(v) / CGFloat(maxV))
                let x = CGFloat(i) * (w + gap)
                let rect = CGRect(x: x, y: size.height - h, width: w, height: h)
                ctx.fill(Path(roundedRect: rect, cornerRadius: 1.5), with: .color(color.opacity(0.25 + 0.75 * CGFloat(v) / CGFloat(maxV))))
            }
        }
    }
}

extension View {
    func cardStyle() -> some View { Card { self } }
}
