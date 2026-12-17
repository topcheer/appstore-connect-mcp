import SwiftUI

/// The whole UI of the running app: one menu bar popover.
struct PopoverView: View {
    @ObservedObject var model: HubModel
    /// Guided tour inside the popover, once after setup.
    @StateObject private var tour: CoachMarksController
    @State private var tourDone = false

    init(model: HubModel) {
        self.model = model
        _tour = StateObject(wrappedValue: CoachMarksController(steps: PopoverTour.steps(server: model.server)))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
                .coachAnchor("tour.status")
            Divider()
            activitySection
            Divider()
            toolsSection
                .coachAnchor("tour.tools")
            Divider()
            keySection
                .coachAnchor("tour.key")
            Divider()
            footer
                .coachAnchor("tour.launch")
        }
        .frame(width: 372)
        .background(Color(nsColor: .windowBackgroundColor))
        .coachMarks(tour) {
            tourDone = true
            model.defaults.set(true, forKey: PopoverTour.doneKey)
        }
        .onAppear {
            model.refresh()
            model.startActivityPolling()
            tourDone = model.defaults.bool(forKey: PopoverTour.doneKey)
            if model.didSetup, !tourDone, !PopoverTour.isSuppressed {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { tour.start() }
            }
        }
        .onDisappear { model.stopActivityPolling() }
    }

    // MARK: activity

    /// The last few tool calls: which client called which operation, how it went.
    private var activitySection: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text("RECENT ACTIVITY").font(.caption2).foregroundStyle(Color.secondary)
                Spacer()
                Button("Show all") { ActivityWindow.show(model) }
                    .buttonStyle(.link)
                    .font(.caption)
            }
            .padding(.horizontal, 14)
            .padding(.top, 10)

            let recent = Array(model.calls.prefix(3))
            if recent.isEmpty {
                Text("No calls yet — ask any connected agent to list your apps.")
                    .font(.caption).foregroundStyle(Color.secondary)
                    .padding(.horizontal, 14).padding(.vertical, 6)
            }
            ForEach(recent) { ev in
                ActivityRow(event: ev)
                    .help(ev.preview ?? "")
            }
            Color.clear.frame(height: 6)
        }
    }

    // MARK: header

    private var header: some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: "waveform.circle.fill")
                .font(.system(size: 26))
                .foregroundStyle(Color.accentColor)
            VStack(alignment: .leading, spacing: 2) {
                Text(model.displayName).font(.headline)
                Text(model.notice ?? model.statusLine)
                    .font(.caption)
                    .foregroundStyle(model.notice == nil ? Color.secondary : Color.primary)
                    .lineLimit(2)
            }
            Spacer()
            StatusPill(title: model.statusTitle, ready: model.ready)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
    }

    // MARK: tools

    private var toolsSection: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("AI TOOLS").font(.caption2).foregroundStyle(Color.secondary)
                Spacer()
                Button(model.showAll ? "Detected only" : "Show all") {
                    model.showAll.toggle()
                }
                .buttonStyle(.link)
                .font(.caption)
            }
            .padding(.horizontal, 14)
            .padding(.top, 10)

            let rows = model.showAll ? model.tools : model.detected
            if rows.isEmpty {
                Text("No supported AI tools found on this Mac yet.")
                    .font(.callout).foregroundStyle(Color.secondary)
                    .padding(.horizontal, 14).padding(.vertical, 8)
            }
            ForEach(rows) { state in
                ToolRow(state: state, model: model)
            }

            if model.needsRepairCount > 0 || model.needsUpdateCount > 0 {
                Button(model.repairButtonTitle) {
                    model.repairAll()
                }
                .buttonStyle(.link)
                .font(.caption)
                .padding(.horizontal, 14).padding(.bottom, 6)
            } else {
                Color.clear.frame(height: 6)
            }
        }
    }

    // MARK: key

    private var keySection: some View {
        HStack(spacing: 10) {
            Image(systemName: model.keyInfo == nil ? "key.slash" : "key.fill")
                .font(.system(size: 18))
                .foregroundStyle(model.keyInfo == nil ? Color.orange : Color.secondary)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: 2) {
                Text(model.server.credentialsLabel).font(.subheadline)
                if model.server == .googlePlay, let status = model.productionStatus {
                    Text(status.line)
                        .font(.caption).foregroundStyle(status.inProgress ? Color.orange : Color.secondary)
                }
                if let info = model.keyInfo {
                    Text("\(info.keyId) · \(info.apps) apps")
                        .font(.caption).foregroundStyle(Color.secondary)
                } else {
                    Text("Needed for real calls · Demo Mode works without it")
                        .font(.caption).foregroundStyle(Color.secondary)
                }
            }
            Spacer()
            if model.keyInfo == nil {
                Button("Add…") { KeyEditorWindow.show(model) }
            } else {
                Button("Change") { KeyEditorWindow.show(model) }
                    .buttonStyle(.link)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .task(id: model.keyInfo?.verifiedAt) { await model.refreshProductionStatus() }
    }

    // MARK: footer

    private var footer: some View {
        HStack {
            Toggle(isOn: Binding(get: { model.launchAtLogin }, set: { model.setLaunchAtLogin($0) })) {
                Text("Start at login").font(.caption)
            }
            .toggleStyle(.checkbox)
            Spacer()
            Button("Quit") { NSApp.terminate(nil) }
                .buttonStyle(.link)
                .font(.caption)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Color(nsColor: .controlBackgroundColor))
    }
}

struct StatusPill: View {
    let title: String
    let ready: Bool
    var body: some View {
        Text(title)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 8).padding(.vertical, 4)
            .background((ready ? Color.accentColor : Color.orange).opacity(0.18), in: Capsule())
            .foregroundStyle(ready ? Color.accentColor : Color.orange)
    }
}

/// One line of the Recent Activity list: client · operation · time · status.
struct ActivityRow: View {
    let event: ActivityEvent

    private static let relative: RelativeDateTimeFormatter = {
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .abbreviated
        return f
    }()

    var body: some View {
        HStack(spacing: 10) {
            Monogram(text: event.monogram, dimmed: event.clientId == nil)
            VStack(alignment: .leading, spacing: 1) {
                Text(event.title)
                    .font(.caption)
                    .lineLimit(1).truncationMode(.middle)
                Text("\(event.clientName) · \(event.subtitle)")
                    .font(.caption2).foregroundStyle(Color.secondary)
                    .lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 6)
            Image(systemName: event.ok ? "checkmark.circle.fill" : "xmark.circle.fill")
                .imageScale(.small)
                .foregroundStyle(event.ok ? Color.green : Color.red)
            Text(Self.relative.localizedString(for: event.date, relativeTo: Date()))
                .font(.caption2).foregroundStyle(Color.secondary)
                .frame(width: 44, alignment: .trailing)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 4)
    }
}
