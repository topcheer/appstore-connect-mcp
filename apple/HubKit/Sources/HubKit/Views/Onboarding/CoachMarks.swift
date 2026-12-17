import SwiftUI

/// One step of a guided tour: a spotlight on an anchored view plus a short tip.
public struct CoachMark: Identifiable {
    /// Position in the tour (0-based); doubles as the "n of m" counter.
    public let id: Int
    /// Anchor name registered with `.coachAnchor(_:)`.
    public let anchor: String
    public let title: String
    public let text: String
    /// App-specific hint for the host (iOS: the tab to switch to before showing the tip).
    public var tab: Int?

    public init(id: Int, anchor: String, title: String, text: String, tab: Int? = nil) {
        self.id = id
        self.anchor = anchor
        self.title = title
        self.text = text
        self.tab = tab
    }
}

/// Drives a tour: `index` is nil when inactive. Hosts observe `index` to switch
/// tabs etc.; the overlay calls `next()` and `finish()`.
public final class CoachMarksController: ObservableObject {
    public let steps: [CoachMark]
    @Published public private(set) var index: Int?

    public init(steps: [CoachMark]) { self.steps = steps }

    public var current: CoachMark? {
        guard let i = index, steps.indices.contains(i) else { return nil }
        return steps[i]
    }

    public var isActive: Bool { index != nil }

    public func start() { index = steps.first?.id }
    public func next() {
        guard let i = index else { return }
        index = i + 1 < steps.count ? i + 1 : nil
    }
    public func finish() { index = nil }
}

// MARK: - anchors

/// Anchor frames in the host's coordinate space, published by `.coachAnchor(_:)`.
/// Plain `CGRect` values on purpose: `Anchor` + `overlayPreferenceValue` made the
/// generic metadata of the overlay overflow the stack on current iOS runtimes.
struct CoachFrameKey: PreferenceKey {
    static var defaultValue: [String: CGRect] = [:]
    static func reduce(value: inout [String: CGRect], nextValue: () -> [String: CGRect]) {
        value.merge(nextValue(), uniquingKeysWith: { _, new in new })
    }
}

public extension View {
    /// Marks this view as a tour stop. The host (`coachMarks(_:)`) spotlights its frame.
    func coachAnchor(_ id: String) -> some View {
        background(GeometryReader { g in
            Color.clear.preference(key: CoachFrameKey.self, value: [id: g.frame(in: .named(CoachMarks.spaceName))])
        })
    }

    /// Hosts the tour over this view: collects anchor frames and draws the dimmed
    /// scene. `onFinish` fires once when the tour ends by any means.
    func coachMarks(_ controller: CoachMarksController, accent: Color = HubTourStyle.accent,
                    onFinish: @escaping () -> Void = {}) -> some View {
        CoachMarksHost(content: self, controller: controller, accent: accent, onFinish: onFinish)
    }
}

// MARK: - host

enum CoachMarks {
    /// Name of the coordinate space anchors report their frames in.
    static let spaceName = "coach.marks"
}

struct CoachMarksHost<Content: View>: View {
    let content: Content
    @ObservedObject var controller: CoachMarksController
    let accent: Color
    let onFinish: () -> Void

    @State private var frames: [String: CGRect] = [:]
    @State private var wasActive = false

    var body: some View {
        content
            .coordinateSpace(name: CoachMarks.spaceName)
            .onPreferenceChange(CoachFrameKey.self) { frames = $0 }
            .overlay {
                CoachMarksScene(controller: controller,
                                rect: controller.current.flatMap { frames[$0.anchor] },
                                accent: accent)
            }
            .animation(.easeInOut(duration: 0.25), value: controller.index)
            .onChange(of: controller.index) { i in
                if i == nil, wasActive { onFinish() }
                wasActive = i != nil
            }
    }
}

/// The dimmed scene of the current step (nothing while the tour is inactive).
private struct CoachMarksScene: View {
    @ObservedObject var controller: CoachMarksController
    let rect: CGRect?
    let accent: Color

    var body: some View {
        GeometryReader { geo in
            if let step = controller.current {
                ZStack {
                    TourDimming(highlight: rect, size: geo.size) { controller.next() }
                    if let r = rect {
                        TourSpotlight(rect: r, accent: accent)
                        TourTipPositioner(card: TourTipCard(step: step, count: controller.steps.count, accent: accent) {
                            controller.next()
                        }, anchor: r.insetBy(dx: -8, dy: -8), size: geo.size)
                    } else {
                        // Anchor not laid out yet (tab still switching): center the tip.
                        TourTipCard(step: step, count: controller.steps.count, accent: accent) { controller.next() }
                            .frame(width: min(max(260, geo.size.width - 64), 420))
                            .frame(width: geo.size.width, height: geo.size.height)
                    }
                    TourSkipButton { controller.finish() }
                }
            }
        }
        .ignoresSafeArea()
    }
}

/// Everything but the anchor, dimmed (even-odd fill makes the hole).
private struct TourDimming: View {
    let highlight: CGRect?
    let size: CGSize
    let onTap: () -> Void

    var body: some View {
        Path { p in
            p.addRect(CGRect(origin: .zero, size: size))
            if let r = highlight {
                p.addRoundedRect(in: r.insetBy(dx: -8, dy: -8), cornerSize: CGSize(width: 16, height: 16), style: .continuous)
            }
        }
        .fill(Color.black.opacity(0.55), style: FillStyle(eoFill: true))
        .contentShape(Rectangle())
        .onTapGesture(perform: onTap)
    }
}

/// The bright rounded frame around the spotlighted anchor.
private struct TourSpotlight: View {
    let rect: CGRect
    let accent: Color

    var body: some View {
        RoundedRectangle(cornerRadius: 16, style: .continuous)
            .strokeBorder(accent.opacity(0.9), lineWidth: 2)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Color.white.opacity(0.06)))
            .frame(width: rect.width + 16, height: rect.height + 16)
            .position(x: rect.midX, y: rect.midY)
            .shadow(color: accent.opacity(0.5), radius: 12)
            .allowsHitTesting(false)
    }
}

/// Places the tip below the anchor when there is room, otherwise above. The card's
/// height is unknown, so it sits in a full-size container aligned to one edge.
private struct TourTipPositioner<Card: View>: View {
    let card: Card
    let anchor: CGRect
    let size: CGSize

    var body: some View {
        let below = (size.height - anchor.maxY) > size.height * 0.35
        let width = min(max(260, size.width - 64), 420)
        let centerX = min(max(anchor.midX, width / 2 + 16), size.width - width / 2 - 16)
        card
            .frame(width: width)
            .frame(width: size.width, height: size.height, alignment: below ? .top : .bottom)
            .padding(.top, below ? anchor.maxY + 14 : 0)
            .padding(.bottom, below ? 0 : max(0, size.height - anchor.minY + 14))
            .offset(x: centerX - size.width / 2)
    }
}

/// The tip itself: counter, title, text, Next/Done.
private struct TourTipCard: View {
    let step: CoachMark
    let count: Int
    let accent: Color
    let onNext: () -> Void

    private var isLast: Bool { step.id + 1 >= count }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("\(step.id + 1) of \(count)")
                .font(.caption.weight(.semibold))
                .foregroundStyle(accent)
            Text(step.title).font(.headline)
            Text(step.text)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button(isLast ? "Done" : "Next", action: onNext)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .tint(accent)
            }
        }
        .padding(16)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .shadow(color: .black.opacity(0.25), radius: 18, y: 8)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(step.title). \(step.text)")
        .accessibilityHint(isLast ? "Ends the tour" : "Shows the next tip")
    }
}

private struct TourSkipButton: View {
    let action: () -> Void

    var body: some View {
        VStack {
            HStack {
                Spacer()
                Button("Skip", action: action)
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.white.opacity(0.85))
                    .padding(.trailing, 20)
                    .padding(.top, 12)
                    .accessibilityLabel("Skip tour")
            }
            Spacer()
        }
    }
}
