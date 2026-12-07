import AppKit
import SwiftUI

/// First-launch window: tools → key → done. Closes itself; never shown again.
struct SetupView: View {
    @ObservedObject var model: HubModel
    let onFinish: () -> Void
    @State private var step = 0
    @State private var selected: Set<String> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "waveform.circle.fill")
                    .font(.system(size: 34)).foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 2) {
                    Text(model.displayName).font(.title2.bold())
                    Text(subtitle)
                        .font(.callout).foregroundStyle(Color.secondary)
                }
            }
            .padding(.bottom, 18)

            if step == 0 { toolsStep } else { keyStep }
        }
        .padding(24)
        .frame(width: 520)
        .onAppear {
            selected = Set(model.detected.map(\.id))
            model.refresh()
        }
    }

    private var subtitle: String {
        switch model.server {
        case .googlePlay: return "Google Play, inside every AI agent on this Mac."
        case .microsoftStore: return "Microsoft Store, inside every AI agent on this Mac."
        case .appStoreConnect: return "App Store Connect, inside every AI agent on this Mac."
        }
    }

    private var toolsStep: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("AI TOOLS").font(.caption2).foregroundStyle(Color.secondary)
            ForEach(model.detected) { state in
                HStack(spacing: 10) {
                    Monogram(text: state.tool.monogram)
                    Text(state.tool.name).font(.subheadline)
                    Spacer()
                    Toggle("", isOn: Binding(
                        get: { selected.contains(state.id) },
                        set: { if $0 { selected.insert(state.id) } else { selected.remove(state.id) } }))
                        .toggleStyle(.switch).labelsHidden()
                }
            }
            if model.detected.isEmpty {
                Text("None of the supported tools were found. You can still register them later from the menu bar.")
                    .font(.callout).foregroundStyle(Color.secondary)
            }
            Text("\(model.displayName) adds one entry to each tool's MCP config and keeps a backup of every file it touches.")
                .font(.caption).foregroundStyle(Color.secondary)
                .padding(.top, 4)

            HStack {
                Spacer()
                Button("I'll add the key later") { step = 1 }
                    .buttonStyle(.link)
                Button(selected.isEmpty ? "Continue" : "Turn on in \(selected.count) tool\(selected.count == 1 ? "" : "s")") {
                    registerSelected()
                }
                .buttonStyle(.borderedProminent)
                .disabled(model.busy)
            }
            .padding(.top, 10)

            if let notice = model.notice {
                Text(notice).font(.caption).foregroundStyle(Color.primary)
            }
        }
    }

    private var keyStep: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("APP STORE CONNECT KEY").font(.caption2).foregroundStyle(Color.secondary)
                Spacer()
                if model.registeredCount > 0 {
                    Label("Registered in \(model.registeredCount)", systemImage: "checkmark.circle.fill")
                        .font(.caption).foregroundStyle(Color.green)
                }
            }
            KeyEditorForm(model: model, compact: false)
            HStack {
                Button("Open menu bar") { finish() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                Spacer()
            }
            .padding(.top, 6)
        }
    }

    private func registerSelected() {
        guard !selected.isEmpty else { step = 1; return }
        guard model.ensureAccess() else { return }
        for state in model.tools where selected.contains(state.id) {
            model.setOn(true, state)
        }
        step = 1
    }

    private func finish() {
        model.didSetup = true
        onFinish()
    }
}
