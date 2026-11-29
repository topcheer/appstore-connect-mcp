import SwiftUI

@main
struct ASC_HubApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase
    @AppStorage("asc-hub.appearance") private var appearance = "system"

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .preferredColorScheme(appearance == "dark" ? .dark : appearance == "light" ? .light : nil)
                .tint(Theme.accent)
                .onAppear { model.bootstrap() }
                .onChange(of: scenePhase) { phase in
                    switch phase {
                    case .background: model.appDidEnterBackground()
                    case .active: model.appWillEnterForeground()
                    default: break
                    }
                }
        }
    }
}

struct RootView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        TabView {
            TodayView()
                .tabItem { Label("Today", systemImage: "wave.3.right") }
            ActivityView()
                .tabItem { Label("Activity", systemImage: "waveform.path.ecg") }
                .badge(model.events.filter { !$0.isSuccess && !$0.protocol }.count)
            ReferenceView()
                .tabItem { Label("Reference", systemImage: "books.vertical") }
            SettingsView()
                .tabItem { Label("Settings", systemImage: "gearshape") }
        }
        .fullScreenCover(isPresented: $model.needsOnboarding) {
            OnboardingView()
                .environmentObject(model)
        }
        .fullScreenCover(isPresented: approvalPresented) {
            if let approval = model.approvals.first {
                PairingApprovalView(approval: approval)
                    .environmentObject(model)
            }
        }
        .overlay(alignment: .top) {
            if let toast = model.toast {
                ToastView(text: toast)
                    .padding(.top, 8)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.spring(response: 0.35, dampingFraction: 0.8), value: model.toast)
    }

    private var approvalPresented: Binding<Bool> {
        Binding(get: { !model.approvals.isEmpty && !model.needsOnboarding },
                set: { if !$0 { model.approvals.removeAll() } })
    }
}
