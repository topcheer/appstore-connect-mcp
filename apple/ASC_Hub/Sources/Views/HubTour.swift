import SwiftUI

/// The guided tour of the iOS Hubs: five stops, one per key surface, shown once
/// right after the welcome (and replayable from Settings).
enum HubTour {
    /// "asc-hub.tour.done" — set when the tour ends by any means.
    static let doneKey = "asc-hub.tour.done"

    /// Screenshot / UI-test sessions select a start tab and must not be toured.
    static var isSuppressed: Bool {
        ProcessInfo.processInfo.arguments.contains("-asc-hub.skip-tour")
            || UserDefaults.standard.string(forKey: "asc-hub.start-tab") != nil
    }

    static func facts(_ store: Store) -> WelcomeFacts {
        WelcomeFacts.forProvider(store.providerID, appName: store.displayName)
    }

    static func steps(for store: Store) -> [CoachMark] {
        let f = facts(store)
        let examples = store == .googlePlay ? "“upload build”, “staged rollout”"
            : store == .microsoftStore ? "“submit app”, “gradual rollout”"
            : "“upload build”, “create iap”"
        return [
            CoachMark(id: 0, anchor: "power",
                      title: "Start the server",
                      text: "One tap starts the MCP server on this \(DeviceInfo.noun). Pairing requests are approved with Face ID.",
                      tab: 0),
            CoachMark(id: 1, anchor: "pair",
                      title: "Pair your Mac in one line",
                      text: "Copy the config line into your AI tool. It discovers the Hub over Bonjour — no addresses to type.",
                      tab: 0),
            CoachMark(id: 2, anchor: "activity.filter",
                      title: "Watch every call",
                      text: "Each tool call shows up live. When something fails, \(f.errorOwner) error is explained and you can copy the details.",
                      tab: 1),
            CoachMark(id: 3, anchor: "reference.skills",
                      title: "Search the whole API",
                      text: "Every \(f.apiName) operation plus live-tested skills. Search by task — \(examples) — or by operation id.",
                      tab: 2),
            CoachMark(id: 4, anchor: "settings.key",
                      title: "Keys, clients and more",
                      text: "Add or replace \(f.keyPhrase), revoke paired clients and switch appearance. Replay this tour any time from Settings.",
                      tab: 3),
        ]
    }
}
