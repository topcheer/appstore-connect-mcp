import SwiftUI

struct ToolRow: View {
    let state: HubModel.ToolState
    @ObservedObject var model: HubModel

    var body: some View {
        HStack(spacing: 10) {
            Monogram(text: state.tool.monogram, dimmed: !state.installed)
            VStack(alignment: .leading, spacing: 1) {
                Text(state.tool.name)
                    .font(.subheadline)
                    .foregroundStyle(state.installed ? Color.primary : Color.secondary)
                statusText
            }
            Spacer(minLength: 6)
            Toggle("", isOn: Binding(get: { state.isOn }, set: { model.setOn($0, state) }))
                .toggleStyle(.switch)
                .labelsHidden()
                .disabled(model.busy)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .contextMenu {
            Button("Copy config") { model.copySnippet(state) }
            Button("Show config file in Finder") { model.revealConfig(state) }
            if (try? model.access.withHomeAccess({ home in try !ConfigEditor.backups(state.tool, home: home).isEmpty })) == true {
                Button("Restore latest backup") { model.restoreBackup(state) }
            }
        }
    }

    @ViewBuilder
    private var statusText: some View {
        switch state.registration {
        case .ours:
            Text("Registered").font(.caption).foregroundStyle(Color.secondary)
        case .needsRepair:
            Button("\(model.displayName) moved — Repair") { model.repair(state) }
                .buttonStyle(.link).font(.caption).foregroundStyle(Color.orange)
        case .needsUpdate:
            Button("Registered — enable Activity") { model.repair(state) }
                .buttonStyle(.link).font(.caption).foregroundStyle(Color.secondary)
        case .foreign:
            Text("An existing “\(ascServerID)” entry will be replaced")
                .font(.caption).foregroundStyle(Color.secondary)
        case .none:
            Text(state.installed ? "Not registered" : "Not found — register anyway")
                .font(.caption).foregroundStyle(Color.secondary)
        }
    }
}

struct Monogram: View {
    let text: String
    var dimmed = false
    var body: some View {
        Text(text)
            .font(.system(size: 11, weight: .bold, design: .rounded))
            .frame(width: 28, height: 28)
            .background(Color.accentColor.opacity(dimmed ? 0.08 : 0.18), in: RoundedRectangle(cornerRadius: 7))
            .foregroundStyle(dimmed ? Color.secondary : Color.accentColor)
    }
}
