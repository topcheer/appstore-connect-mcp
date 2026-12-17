import SwiftUI

struct ActivityView: View {
    @EnvironmentObject var model: AppModel
    @State private var filter = 0
    @State private var showProtocol = false
    @State private var selected: CallEvent?
    @State private var confirmClear = false

    private var filtered: [CallEvent] {
        model.events.filter { e in
            if !showProtocol && e.protocol { return false }
            switch filter {
            case 1: return e.isSuccess
            case 2: return !e.isSuccess
            default: return true
            }
        }
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Picker("Filter", selection: $filter) {
                    Text("All").tag(0)
                    Text("Success").tag(1)
                    Text("Errors").tag(2)
                }
                .pickerStyle(.segmented)
                .coachAnchor("activity.filter")
                .padding(.horizontal).padding(.vertical, 8)

                if filtered.isEmpty {
                    // Custom empty state (ContentUnavailableView is iOS 17+; we support iOS 16).
                    VStack(spacing: 10) {
                        Image(systemName: "waveform.path.ecg")
                            .font(.system(size: 40))
                            .foregroundStyle(Theme.accent.opacity(0.7))
                        Text("No calls yet")
                            .font(.headline)
                        Text("Start the server and pair your Mac — every tool call shows up here live.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, 32)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    // ScrollView+LazyVStack rather than List: fills the screen on iPad
                    // and keeps the dark theme (List brings its own background).
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(filtered) { event in
                                EventRow(event: event)
                                    .padding(.horizontal, 16).padding(.vertical, 8)
                                    .contentShape(Rectangle())
                                    .onTapGesture { selected = event }
                                Divider().overlay(Theme.card)
                            }
                        }
                    }
                    .animation(.spring(response: 0.3, dampingFraction: 0.85), value: model.events.first?.id)
                }
            }
            .background(Theme.background.ignoresSafeArea())
            .navigationTitle("Activity")
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Menu {
                        Toggle("Show protocol events", isOn: $showProtocol)
                        Button("Copy preview of last event") {
                            if let e = model.events.first { copyToClipboard(e.preview) ; model.showToast("Copied") }
                        }
                        Button("Clear log", role: .destructive) { confirmClear = true }
                    } label: { Image(systemName: "ellipsis.circle") }
                }
            }
            .sheet(item: $selected) { EventDetailView(event: $0) }
            .sheet(isPresented: $confirmClear) {
                ConfirmSheet(title: "Clear the activity log?", message: "Removes \(model.events.count) events from this iPhone.", destructive: "Clear") {
                    model.clearActivity()
                }
            }
        }
    }
}

struct EventRow: View {
    let event: CallEvent
    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            StatusDot(ok: event.isSuccess)
                .frame(width: 12)
            VStack(alignment: .leading, spacing: 3) {
                Text(event.title)
                    .font(Theme.mono).font(.callout)
                    .lineLimit(1)
                    .truncationMode(.middle)
                HStack(spacing: 6) {
                    if !event.source.isSystem { Text(event.source.label) }
                    if event.response.demo { Text("demo") }
                    Text(formatClock(event.date))
                }
                .font(.caption2)
                .foregroundStyle(.secondary)
                if let msg = event.response.message, !event.isSuccess {
                    Text(msg).font(.caption).foregroundStyle(Theme.failure).lineLimit(2)
                }
            }
            Spacer(minLength: 6)
            VStack(alignment: .trailing, spacing: 3) {
                if let code = event.response.httpStatus {
                    Text("\(code)")
                        .font(.subheadline.weight(.semibold)).font(.system(.subheadline, design: .monospaced))
                        .foregroundStyle(code < 400 ? Theme.success : Theme.failure)
                } else if let tool = event.tool, tool != "call_api" {
                    Text(tool).font(.caption2).foregroundStyle(.secondary)
                }
                if event.response.durationMs > 0 && !event.protocol {
                    Text(formatDuration(event.response.durationMs)).font(.caption2).foregroundStyle(.secondary)
                }
            }
        }
    }
}

struct EventDetailView: View {
    let event: CallEvent
    @Environment(\.dismiss) var dismiss
    @EnvironmentObject var model: AppModel

    var body: some View {
        NavigationStack {
            List {
                Section("Summary") {
                    row("Client", event.source.label + (event.source.ip.map { " · \($0)" } ?? ""))
                    row("Time", event.date.formatted(date: .abbreviated, time: .standard))
                    row("Result", event.isSuccess ? "Success" : "Error", color: Theme.status(event.isSuccess))
                    if let code = event.response.httpStatus { row("HTTP", "\(code)") }
                    if event.response.durationMs > 0 { row("Duration", formatDuration(event.response.durationMs)) }
                    if event.response.bytes > 0 { row("Size", formatBytes(event.response.bytes)) }
                    if event.response.demo { row("Source", "Demo fixtures") }
                }
                if let op = event.request.operationId {
                    Section("\(model.store.apiName) request") {
                        row("Operation", op)
                        row("Endpoint", "\(event.request.http ?? "") \(event.request.path ?? "")")
                        if let q = event.request.query, !q.isEmpty {
                            Text(q.pretty).font(Theme.mono).font(.caption).textSelection(.enabled)
                        }
                    }
                }
                if let code = event.response.appleErrorCode {
                    Section("Apple error") {
                        row("Code", code)
                        if let d = event.response.appleErrorDetail { Text(d).font(.callout) }
                    }
                }
                if !event.preview.isEmpty {
                    Section(event.isSuccess ? "Response" : "Message") {
                        Text(prettyJSON(event.preview))
                            .font(Theme.mono).font(.caption)
                            .textSelection(.enabled)
                        if event.response.truncated { Text("Preview truncated to 2 KB").font(.caption2).foregroundStyle(.secondary) }
                    }
                }
            }
            .navigationTitle(event.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button { copyToClipboard(event.preview); model.showToast("Copied") } label: { Image(systemName: "doc.on.doc") }
                    ShareLink(item: shareText)
                    Button("Done") { dismiss() }
                }
            }
        }
    }
    private var shareText: String {
        "\(event.request.http ?? "") \(event.request.path ?? "") → \(event.response.httpStatus.map(String.init) ?? event.response.status)\n\n\(event.preview)"
    }
    private func row(_ title: String, _ value: String, color: Color = .primary) -> some View {
        HStack { Text(title).foregroundStyle(.secondary); Spacer(); Text(value).foregroundStyle(color) }
    }
}
