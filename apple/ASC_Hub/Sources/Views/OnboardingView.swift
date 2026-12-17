import SwiftUI

/// First-launch welcome of the iOS Hubs: three pages, one point each, then the
/// getting-started actions of this Hub (demo mode, adding a key, or just closing).
struct OnboardingView: View {
    @EnvironmentObject var model: AppModel
    @State private var page = 0
    @State private var showGoogleKey = false
    @State private var showMicrosoftKey = false

    private var isPlay: Bool { model.store == .googlePlay }
    private var isMicrosoft: Bool { model.store == .microsoftStore }

    private var pages: [WelcomePage] {
        WelcomeContent.iOS(facts: HubTour.facts(model.store), device: DeviceInfo.noun)
    }

    var body: some View {
        WelcomeTourView(pages: pages, page: $page, onSkip: { model.finishOnboarding() }) {
            VStack(spacing: 12) {
                Button {
                    model.setDemo(true)
                    model.finishOnboarding()
                } label: { Text("Try the demo").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6) }
                    .buttonStyle(.borderedProminent)
                    .tint(HubTourStyle.accent)
                if isPlay {
                    Button { showGoogleKey = true } label: {
                        Label("Add a Google Play service-account key", systemImage: "key.fill")
                            .font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(HubTourStyle.accent2)
                } else if isMicrosoft {
                    Button { showMicrosoftKey = true } label: {
                        Label("Add your Microsoft Store app credentials", systemImage: "key.fill")
                            .font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(HubTourStyle.accent2)
                } else {
                    Button { model.finishOnboarding() } label: {
                        Text("Get started").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                    }
                    .buttonStyle(.bordered)
                }
                Text("iOS will ask for Local Network access — it's only used to talk to clients you pair.")
                    .font(.caption2).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    .padding(.horizontal, 8)
            }
        }
        .sheet(isPresented: $showGoogleKey) {
            GoogleKeySheet()
                .onDisappear { if model.credentials.present { model.finishOnboarding() } }
        }
        .sheet(isPresented: $showMicrosoftKey) {
            MicrosoftKeySheet()
                .onDisappear { if model.credentials.present { model.finishOnboarding() } }
        }
    }
}
