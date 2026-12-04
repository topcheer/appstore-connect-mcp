import SwiftUI

/// Full-screen pairing request, like a watch pairing prompt.
struct PairingApprovalView: View {
    let approval: PendingApproval
    @EnvironmentObject var model: AppModel
    @State private var secondsLeft = 90

    private var platformIcon: String {
        switch approval.platform.lowercased() {
        case let p where p.contains("mac"): return "laptopcomputer"
        case let p where p.contains("win"): return "pc"
        case let p where p.contains("linux"): return "terminal"
        default: return "desktopcomputer"
        }
    }

    var body: some View {
        ZStack {
            Theme.background.ignoresSafeArea()
            RadialGradient(colors: [Theme.accent.opacity(0.35), .clear], center: .center, startRadius: 20, endRadius: 420)
                .ignoresSafeArea()
            VStack(spacing: 28) {
                Spacer()
                ZStack {
                    Circle().fill(.ultraThinMaterial).frame(width: 140, height: 140)
                    Image(systemName: platformIcon).font(.system(size: 56)).foregroundStyle(Theme.accent)
                    CountdownRing(until: approval.expires)
                        .frame(width: 164, height: 164)
                }
                VStack(spacing: 8) {
                    Text("\(approval.clientName) wants to pair")
                        .font(.title2.weight(.bold)).multilineTextAlignment(.center)
                    Text("from \(approval.ip)")
                        .font(.subheadline).foregroundStyle(.secondary)
                    Text(approval.clientVersion.isEmpty ? approval.platform : "\(approval.platform) · \(approval.clientVersion)")
                        .font(.caption).foregroundStyle(.tertiary)
                }
                Card {
                    VStack(alignment: .leading, spacing: 8) {
                        Label("Your \(Store.current.keyLabel) is sent to this iPhone, encrypted end‑to‑end.", systemImage: "lock.shield")
                        Label("It never leaves this iPhone in plain text. You can revoke \(approval.clientName) any time.", systemImage: "key")
                    }
                    .font(.footnote).foregroundStyle(.secondary)
                }
                .padding(.horizontal)
                Spacer()
                VStack(spacing: 12) {
                    Button { model.decide(approval, approve: true) } label: {
                        Label("Allow", systemImage: "checkmark").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(Theme.accent)
                    Button("Deny", role: .cancel) { model.decide(approval, approve: false) }
                        .buttonStyle(.bordered)
                }
                .padding(.horizontal, 40)
                .padding(.bottom, 24)
            }
        }
        .task {
            while secondsLeft > 0 && model.approvals.contains(where: { $0.id == approval.id }) {
                try? await Task.sleep(for: .seconds(1))
                secondsLeft = max(0, Int(approval.expires.timeIntervalSinceNow))
            }
        }
    }
}

struct CountdownRing: View {
    let until: Date
    var body: some View {
        TimelineView(.animation) { ctx in
            let remaining = max(0, until.timeIntervalSince(ctx.date))
            let progress = min(1, remaining / 90)
            Circle()
                .trim(from: 0, to: progress)
                .stroke(Theme.accent.opacity(0.8), style: StrokeStyle(lineWidth: 4, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .foregroundStyle(progress < 0.2 ? Theme.warning : Theme.accent)
        }
    }
}
