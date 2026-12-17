import SwiftUI

/// First-launch welcome, shared by every Hub app (iOS and the macOS menu-bar apps).
///
/// Design: one key point per page — a hero symbol on the brand gradient, a bold
/// statement, the highlighted phrase in the gradient, one sentence of context and
/// a single badge that names the point. Whitespace does the rest.
public struct WelcomePage: Identifiable {
    public let id: Int
    /// Main SF Symbol, drawn white on the gradient tile.
    public let symbol: String
    /// Up to two small symbols floating around the tile (secondary ideas).
    public var satellites: [String]
    /// First line, plain.
    public let title: String
    /// Second line, the emphasized phrase (gradient).
    public let highlight: String
    /// One sentence of context.
    public let text: String
    /// The key point, in one or two words.
    public let badge: String

    public init(id: Int, symbol: String, satellites: [String] = [], title: String,
                highlight: String, text: String, badge: String) {
        self.id = id
        self.symbol = symbol
        self.satellites = satellites
        self.title = title
        self.highlight = highlight
        self.text = text
        self.badge = badge
    }
}

/// Tour palette: the same dark-first professional language as the apps' `Theme`.
public enum HubTourStyle {
    public static let accent = Color(red: 0.36, green: 0.49, blue: 1.0)   // #5B7CFF
    public static let accent2 = Color(red: 0.54, green: 0.36, blue: 1.0)  // #8A5CFF

    public static var gradient: LinearGradient {
        LinearGradient(colors: [accent, accent2], startPoint: .topLeading, endPoint: .bottomTrailing)
    }

    public static func background(_ scheme: ColorScheme) -> Color {
        scheme == .dark
            ? Color(red: 0.043, green: 0.051, blue: 0.071)
            : Color(red: 0.961, green: 0.965, blue: 0.980)
    }
}

/// The welcome pager. `actions` is shown on the last page (the app decides what
/// "getting started" means: demo mode, adding a key, or just closing).
public struct WelcomeTourView<Actions: View>: View {
    public let pages: [WelcomePage]
    @Binding var page: Int
    var onSkip: () -> Void
    @ViewBuilder let actions: () -> Actions

    @Environment(\.colorScheme) private var scheme

    public init(pages: [WelcomePage], page: Binding<Int>, onSkip: @escaping () -> Void,
                @ViewBuilder actions: @escaping () -> Actions) {
        self.pages = pages
        _page = page
        self.onSkip = onSkip
        self.actions = actions
    }

    private var isLast: Bool { page >= pages.count - 1 }

    public var body: some View {
        ZStack {
            HubTourStyle.background(scheme).ignoresSafeArea()
            glow
            VStack(spacing: 0) {
                HStack {
                    Spacer()
                    Button("Skip", action: onSkip)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.secondary)
                        .padding(.trailing, 24)
                        .padding(.top, 12)
                        .accessibilityLabel("Skip intro")
                }
                pager
                VStack(spacing: 20) {
                    dots
                    if isLast {
                        actions()
                    } else {
                        Button {
                            withAnimation(.spring(response: 0.45, dampingFraction: 0.85)) { page += 1 }
                        } label: {
                            Text("Continue").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                        }
                        .buttonStyle(HubCapsuleButtonStyle())
                    }
                }
                .padding(.horizontal, 32)
                .padding(.top, 8)
                .padding(.bottom, 24)
            }
        }
    }

    // MARK: pieces

    /// Two soft brand-colored glows behind the hero: enough to feel designed, not decorated.
    private var glow: some View {
        ZStack {
            Circle().fill(HubTourStyle.accent.opacity(0.22)).frame(width: 320, height: 320)
                .blur(radius: 90).offset(x: -90, y: -250)
            Circle().fill(HubTourStyle.accent2.opacity(0.16)).frame(width: 300, height: 300)
                .blur(radius: 100).offset(x: 120, y: -190)
        }
        .allowsHitTesting(false)
    }

    @ViewBuilder
    private var pager: some View {
        #if os(iOS)
        TabView(selection: $page) {
            ForEach(pages) { p in pageView(p).tag(p.id) }
        }
        .tabViewStyle(.page(indexDisplayMode: .never))
        #else
        ZStack {
            pageView(pages[min(max(page, 0), pages.count - 1)])
                .id(page)
                .transition(.asymmetric(
                    insertion: .move(edge: .trailing).combined(with: .opacity),
                    removal: .move(edge: .leading).combined(with: .opacity)))
        }
        .animation(.spring(response: 0.45, dampingFraction: 0.85), value: page)
        #endif
    }

    private func pageView(_ p: WelcomePage) -> some View {
        VStack(spacing: 28) {
            hero(p)
            VStack(spacing: 6) {
                Text(p.title)
                    .font(.system(size: 30, weight: .bold))
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .multilineTextAlignment(.center)
                Text(p.highlight)
                    .font(.system(size: 30, weight: .bold, design: .rounded))
                    .foregroundStyle(HubTourStyle.gradient)
                    .lineLimit(2)
                    .minimumScaleFactor(0.7)
                    .multilineTextAlignment(.center)
            }
            Text(p.text)
                .font(.body)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 340)
            badge(p.badge)
        }
        .padding(.horizontal, 24)
    }

    private func hero(_ p: WelcomePage) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: 36, style: .continuous)
                .fill(HubTourStyle.gradient)
                .frame(width: 136, height: 136)
                .shadow(color: HubTourStyle.accent.opacity(0.35), radius: 26, y: 14)
            Image(systemName: p.symbol)
                .font(.system(size: 58, weight: .regular))
                .foregroundStyle(.white)
            ForEach(Array(p.satellites.prefix(2).enumerated()), id: \.offset) { i, symbol in
                ZStack {
                    Circle().fill(.ultraThinMaterial).frame(width: 50, height: 50)
                    Circle().strokeBorder(Color.primary.opacity(0.08), lineWidth: 1).frame(width: 50, height: 50)
                    Image(systemName: symbol)
                        .font(.system(size: 20, weight: .semibold))
                        .foregroundStyle(HubTourStyle.gradient)
                }
                .shadow(color: .black.opacity(0.12), radius: 10, y: 6)
                .offset(x: i == 0 ? -92 : 92, y: i == 0 ? 44 : -60)
            }
        }
        .padding(.vertical, 28)
        .padding(.horizontal, 60)
        .accessibilityHidden(true)
    }

    private func badge(_ text: String) -> some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .padding(.horizontal, 12).padding(.vertical, 6)
            .background(HubTourStyle.accent.opacity(0.12), in: Capsule())
            .foregroundStyle(HubTourStyle.accent)
    }

    private var dots: some View {
        HStack(spacing: 8) {
            ForEach(pages.indices, id: \.self) { i in
                Capsule()
                    .fill(i == page ? AnyShapeStyle(HubTourStyle.gradient) : AnyShapeStyle(Color.secondary.opacity(0.3)))
                    .frame(width: i == page ? 22 : 8, height: 8)
                    .animation(.spring(response: 0.3, dampingFraction: 0.8), value: page)
            }
        }
        .accessibilityLabel("Page \(page + 1) of \(pages.count)")
    }
}

/// Brand capsule button: gradient fill, white label, dims slightly while pressed.
/// Same look on iOS and macOS (system prominent buttons differ per platform and
/// turn grey when the window is not key).
struct HubCapsuleButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .foregroundStyle(.white)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity)
            .background(HubTourStyle.gradient, in: Capsule())
            .opacity(configuration.isPressed ? 0.75 : 1)
            .scaleEffect(configuration.isPressed ? 0.98 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}
