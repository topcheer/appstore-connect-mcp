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
    /// Initial tab for screenshots / UI tests: `-asc-hub.start-tab reference|activity|settings`.
    @AppStorage("asc-hub.start-tab") private var startTab = "today"
    /// The guided tour runs once after the welcome; Settings can replay it.
    @AppStorage(HubTour.doneKey) private var tourDone = false
    @State private var tab: Tab = .today
    @StateObject private var tour = CoachMarksController(steps: HubTour.steps(for: .current))

    enum Tab: Hashable { case today, activity, reference, settings }

    var body: some View {
        TabView(selection: $tab) {
            TodayView()
                .tag(Tab.today)
                .tabItem { Label("Today", systemImage: "wave.3.right") }
            ActivityView()
                .tag(Tab.activity)
                .tabItem { Label("Activity", systemImage: "waveform.path.ecg") }
                .badge(model.events.filter { !$0.isSuccess && !$0.protocol }.count)
            ReferenceView()
                .tag(Tab.reference)
                .tabItem { Label("Reference", systemImage: "books.vertical") }
            SettingsView()
                .tag(Tab.settings)
                .tabItem { Label("Settings", systemImage: "gearshape") }
        }
        .onAppear {
            switch startTab {
            case "activity": tab = .activity
            case "reference": tab = .reference
            case "settings": tab = .settings
            default: break
            }
            if !model.needsOnboarding { startTourIfNeeded() }
        }
        .onChange(of: model.needsOnboarding) { needsOnboarding in
            if !needsOnboarding { startTourIfNeeded() }
        }
        // Each stop names the tab it lives on; switch first, the anchor appears after layout.
        .onChange(of: tour.index) { i in
            if let i, let t = tour.steps[i].tab {
                withAnimation(.easeInOut(duration: 0.25)) {
                    tab = [.today, .activity, .reference, .settings][t]
                }
            }
        }
        .coachMarks(tour) {
            tourDone = true
            model.showToast("Tour finished — replay it any time in Settings")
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

    /// Starts the tour once the welcome is out of the way (and never in screenshot sessions).
    private func startTourIfNeeded() {
        guard !tourDone, !tour.isActive, !HubTour.isSuppressed else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { tour.start() }
    }
}
