import AppKit
import Combine
import SwiftUI

@main
struct MSStoreHubMacApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        // The status item + popover are managed by the AppDelegate (NSStatusItem +
        // NSPopover); this scene only provides the standard Settings window.
        Settings { SettingsRootView(model: delegate.model) }
    }
}

struct SettingsRootView: View {
    @ObservedObject var model: HubModel
    var body: some View {
        PopoverView(model: model)
            .frame(width: 372)
            .padding(8)
    }
}

/// Owns the model, the menu bar status item + popover, and the one-time setup
/// window. Runs without a Dock icon (LSUIElement).
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let model = HubModel(server: .microsoftStore)
    private var statusItem: NSStatusItem!
    private var popover: NSPopover!
    private var host: NSHostingController<PopoverView>!
    private var setupWindow: NSWindow?
    private var welcomeWindow: NSWindow?
    private var cancellables = Set<AnyCancellable>()

    func applicationDidFinishLaunching(_ notification: Notification) {
        installStatusItem()
        model.objectWillChange
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.updateStatusIcon() }
            .store(in: &cancellables)
        NSApp.activate(ignoringOtherApps: true)
        if !model.didSetup {
            // First launch: the welcome (what the Hub does), then the setup window.
            if model.defaults.bool(forKey: "didWelcome") { showSetup() } else { showWelcome() }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    // MARK: status item + popover

    private func installStatusItem() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        guard let button = statusItem.button else { return }
        button.target = self
        button.action = #selector(togglePopover(_:))
        button.sendAction(on: [.leftMouseUp])
        button.toolTip = model.displayName
        updateStatusIcon()

        let host = NSHostingController(rootView: PopoverView(model: model))
        host.view.layoutSubtreeIfNeeded()
        self.host = host
        popover = NSPopover()
        popover.contentViewController = host
        popover.behavior = .transient
        popover.animates = true
        popover.contentSize = NSSize(width: 372, height: max(host.view.fittingSize.height, 200))
    }

    private func updateStatusIcon() {
        guard let button = statusItem?.button else { return }
        let ready = model.ready
        let symbol = ready ? "waveform" : "waveform.badge.exclamationmark"
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: ready ? model.displayName : "\(model.displayName) – set up")
        button.contentTintColor = .labelColor
    }

    @objc private func togglePopover(_ sender: NSStatusBarButton) {
        if popover.isShown {
            popover.performClose(sender)
            return
        }
        popover.show(relativeTo: sender.bounds, of: sender, preferredEdge: .minY)
        popover.contentViewController?.view.window?.becomeKey()
        model.refresh()
        // The content view was laid out while hidden; NSView-backed switches do
        // not pick up a changed `isOn` until the view is rebuilt, so the first
        // open after launch showed every toggle off. Rebuild once after refresh.
        host.rootView = PopoverView(model: model)
        host.view.layoutSubtreeIfNeeded()
        popover.contentSize = NSSize(width: 372, height: max(host.view.fittingSize.height, 200))
    }

    // MARK: welcome (first launch only)

    func showWelcome() {
        let facts = WelcomeFacts.forProvider(model.server.rawValue, appName: model.displayName)
        let view = MacWelcomeView(facts: facts) { [weak self] in
            self?.welcomeWindow?.close()
        }
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: host.fittingSize),
                              styleMask: [.titled, .closable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.title = model.displayName
        window.titlebarAppearsTransparent = true
        window.contentView = host
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        welcomeWindow = window
    }

    /// Closing the welcome (button or red button) leads straight into setup.
    func windowWillClose(_ notification: Notification) {
        guard (notification.object as? NSWindow) === welcomeWindow else { return }
        model.defaults.set(true, forKey: "didWelcome")
        welcomeWindow = nil
        if !model.didSetup { showSetup() }
    }

    // MARK: setup window

    func showSetup() {
        let view = SetupView(model: model) { [weak self] in self?.setupWindow?.close() }
        let host = NSHostingView(rootView: view.padding(8))
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: host.fittingSize),
                              styleMask: [.titled, .closable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.title = model.displayName
        window.contentView = host
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        setupWindow = window
    }
}
