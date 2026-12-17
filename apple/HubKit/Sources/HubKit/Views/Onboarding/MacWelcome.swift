import SwiftUI

#if os(macOS)
/// The macOS menu-bar Hubs' welcome, shown once before the setup window.
public struct MacWelcomeView: View {
    let facts: WelcomeFacts
    let onContinue: () -> Void
    @State private var page = 0

    public init(facts: WelcomeFacts, onContinue: @escaping () -> Void) {
        self.facts = facts
        self.onContinue = onContinue
    }

    public var body: some View {
        WelcomeTourView(pages: WelcomeContent.menuBar(facts: facts), page: $page, onSkip: onContinue) {
            Button {
                onContinue()
            } label: {
                Text("Set up \(facts.appName)").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
            }
            .buttonStyle(HubCapsuleButtonStyle())
        }
        .frame(width: 520, height: 600)
    }

    public static var windowSize: NSSize { NSSize(width: 520, height: 600) }
}

/// Guided tour inside the menu-bar popover, after setup: four stops.
enum PopoverTour {
    /// Key in the hub's defaults; set when the tour ends by any means.
    static let doneKey = "tour.done"

    static var isSuppressed: Bool {
        ProcessInfo.processInfo.arguments.contains("-skip-tour")
    }

    static func steps(server: McpServer) -> [CoachMark] {
        let keyPhrase: String
        switch server {
        case .googlePlay: keyPhrase = "the service-account key"
        case .microsoftStore: keyPhrase = "the app credentials"
        case .appStoreConnect: keyPhrase = "the .p8 key"
        }
        return [
            CoachMark(id: 0, anchor: "tour.status",
                      title: "Live status at a glance",
                      text: "Whether the server is running, who is connected and what the last calls did — right in the menu bar."),
            CoachMark(id: 1, anchor: "tour.tools",
                      title: "Your AI tools",
                      text: "Switch a tool on to register the MCP server in its config. Every file \(server.hubName) touches is backed up first."),
            CoachMark(id: 2, anchor: "tour.key",
                      title: "Add \(keyPhrase)",
                      text: "Demo Mode works without it; real calls need \(keyPhrase). Add it here — it is sealed in the Keychain."),
            CoachMark(id: 3, anchor: "tour.launch",
                      title: "Start at login",
                      text: "Keep the Hub in the menu bar whenever you are on this Mac. Quit any time from here."),
        ]
    }
}
#endif
