import AppKit
import Combine
import SwiftUI

/// The full Activity list (the popover shows the last few calls).
enum ActivityWindow {
    private static var window: NSWindow?

    @MainActor
    static func show(_ model: HubModel) {
        if let window {
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let host = NSHostingView(rootView: ActivityListView(model: model).padding(16))
        let w = NSWindow(contentRect: NSRect(origin: .zero, size: host.fittingSize),
                         styleMask: [.titled, .closable, .resizable, .fullSizeContentView],
                         backing: .buffered, defer: false)
        w.title = "Activity — \(model.displayName)"
        w.titlebarAppearsTransparent = false
        w.contentView = host
        w.isReleasedWhenClosed = false
        w.center()
        w.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        window = w
    }
}

struct ActivityListView: View {
    @ObservedObject var model: HubModel
    private let clock = Timer.publish(every: 2, on: .main, in: .common).autoconnect()
    @State private var showProtocol = false

    private static let time: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm:ss"
        return f
    }()

    private var events: [ActivityEvent] {
        showProtocol ? model.activity : model.calls
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Text("Activity").font(.title3.bold())
                Text("\(model.calls.count) call\(model.calls.count == 1 ? "" : "s") · \(model.registeredCount) tools connected")
                    .font(.caption).foregroundStyle(Color.secondary)
                Spacer()
                Toggle("Protocol events", isOn: $showProtocol)
                    .toggleStyle(.checkbox).font(.caption)
            }
            Divider()
            if events.isEmpty {
                VStack(spacing: 6) {
                    Image(systemName: "waveform")
                        .font(.system(size: 28)).foregroundStyle(Color.secondary)
                    Text("No calls yet").font(.headline)
                    Text("Ask any connected agent: “List my apps on App Store Connect.”")
                        .font(.callout).foregroundStyle(Color.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List(events) { ev in
                    ActivityListRow(event: ev, formatter: Self.time)
                        .help(ev.preview ?? "")
                }
                .listStyle(.inset)
                .scrollContentBackground(.hidden)
                .background(Color(nsColor: .controlBackgroundColor))
            }
        }
        .frame(minWidth: 620, minHeight: 440)
        .onReceive(clock) { _ in model.refreshActivity() }
        .onAppear { model.refreshActivity() }
    }
}

struct ActivityListRow: View {
    let event: ActivityEvent
    let formatter: DateFormatter

    var body: some View {
        HStack(spacing: 10) {
            Text(formatter.string(from: event.date))
                .font(.system(size: 11).monospaced())
                .foregroundStyle(Color.secondary).frame(width: 62, alignment: .leading)
            Monogram(text: event.monogram, dimmed: event.clientId == nil)
            VStack(alignment: .leading, spacing: 1) {
                Text(event.title).font(.callout.weight(.medium)).lineLimit(1).truncationMode(.middle)
                Text("\(event.clientName) · \(event.subtitle)")
                    .font(.caption).foregroundStyle(Color.secondary).lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 8)
            Image(systemName: event.ok ? "checkmark.circle.fill" : "xmark.circle.fill")
                .foregroundStyle(event.ok ? Color.green : Color.red)
                .imageScale(.large)
        }
        .padding(.vertical, 2)
    }
}
