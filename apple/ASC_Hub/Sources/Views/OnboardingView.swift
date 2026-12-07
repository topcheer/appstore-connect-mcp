import SwiftUI

struct OnboardingView: View {
    @EnvironmentObject var model: AppModel
    @State private var page = 0
    @State private var showGoogleKey = false
    @State private var showMicrosoftKey = false

    private var isPlay: Bool { model.store == .googlePlay }
    private var isMicrosoft: Bool { model.store == .microsoftStore }

    private let ascPages: [(symbol: String, title: LocalizedStringKey, text: LocalizedStringKey)] = [
        ("iphone.radiowaves.left.and.right", "Your App Store Connect,\nnow on your LAN",
         "ASC Hub turns this \(DeviceInfo.noun) into a secure MCP server for the AI agents on your Mac — ggcode, Claude Desktop, Cursor, VS Code."),
        ("lock.shield", "Pair in seconds.\nKeys never travel in plain text.",
         "Approve a pairing with Face ID and your .p8 key is sealed into the Secure Enclave. Revoke any client at any time."),
        ("waveform.path.ecg", "See every call.\nCopy real code.",
         "Watch each tool call succeed or fail live, with Apple's error explained — and copy production-ready Swift, TypeScript, cURL or Python for any API."),
    ]

    private let playPages: [(symbol: String, title: LocalizedStringKey, text: LocalizedStringKey)] = [
        ("iphone.radiowaves.left.and.right", "Your Google Play Console,\nnow on your LAN",
         "Play Console Hub turns this \(DeviceInfo.noun) into a secure MCP server for the AI agents on your Mac — ggcode, Claude Desktop, Cursor, VS Code."),
        ("lock.shield", "Pair in seconds.\nKeys never travel in plain text.",
         "Approve a pairing with Face ID and your service-account key is sealed into the Secure Enclave. Revoke any client at any time."),
        ("waveform.path.ecg", "See every call.\nCopy real code.",
         "Watch each tool call succeed or fail live, with Google's error explained — and copy production-ready Kotlin, TypeScript, cURL or Python for any API."),
    ]

    private let msPages: [(symbol: String, title: LocalizedStringKey, text: LocalizedStringKey)] = [
        ("iphone.radiowaves.left.and.right", "Your Microsoft Store,\nnow on your LAN",
         "MS Store Hub turns this \(DeviceInfo.noun) into a secure MCP server for the AI agents on your Mac — ggcode, Claude Desktop, Cursor, VS Code."),
        ("lock.shield", "Pair in seconds.\nSecrets never travel in plain text.",
         "Approve a pairing with Face ID and your app credentials are sealed into the Secure Enclave. Revoke any client at any time."),
        ("waveform.path.ecg", "See every call.\nCopy real code.",
         "Watch each tool call succeed or fail live, with the Store's error explained — and copy production-ready Swift, TypeScript, cURL or Python for any API."),
    ]

    private var pages: [(symbol: String, title: LocalizedStringKey, text: LocalizedStringKey)] {
        switch model.store {
        case .googlePlay: return playPages
        case .microsoftStore: return msPages
        case .appStoreConnect: return ascPages
        }
    }

    var body: some View {
        ZStack {
            Theme.background.ignoresSafeArea()
            VStack {
                TabView(selection: $page) {
                    ForEach(pages.indices, id: \.self) { i in
                        VStack(spacing: 24) {
                            Image(systemName: pages[i].symbol)
                                .font(.system(size: 72, weight: .regular))
                                .foregroundStyle(Theme.gradient)
                                .padding(.top, 60)
                            Text(pages[i].title)
                                .font(.title.weight(.bold)).multilineTextAlignment(.center)
                            Text(pages[i].text)
                                .font(.body).foregroundStyle(.secondary).multilineTextAlignment(.center)
                                .padding(.horizontal, 32)
                        }
                        .tag(i)
                    }
                }
                .tabViewStyle(.page)
                .indexViewStyle(.page(backgroundDisplayMode: .always))

                VStack(spacing: 12) {
                    Button {
                        model.setDemo(true)
                        model.finishOnboarding()
                    } label: { Text("Try the demo").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6) }
                        .buttonStyle(.borderedProminent)
                    if isPlay {
                        Button { showGoogleKey = true } label: {
                            Label("Add a Google Play service-account key", systemImage: "key.fill")
                                .font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(Theme.accent)
                    } else if isMicrosoft {
                        Button { showMicrosoftKey = true } label: {
                            Label("Add your Microsoft Store app credentials", systemImage: "key.fill")
                                .font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(Theme.accent)
                    } else {
                        Button {
                            model.finishOnboarding()
                        } label: { Text("Get started").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6) }
                        .buttonStyle(.bordered)
                    }
                    Text("iOS will ask for Local Network access — it's only used to talk to clients you pair.")
                        .font(.caption2).foregroundStyle(.secondary).multilineTextAlignment(.center)
                        .padding(.horizontal, 24)
                }
                .padding(.horizontal, 32)
                .padding(.bottom, 24)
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
