import XCTest
@testable import ASC_Hub_Mac

/// MS Store Hub: a third entry in the same client configs, its own helper, and
/// the Azure AD onboarding checks (same local checks as the iOS hub).
final class MicrosoftStoreTests: XCTestCase {
    static let asc = "/Applications/ASC Hub.app/Contents/Resources/asc-mcp"
    static let play = "/Applications/Play Console Hub.app/Contents/Resources/play-mcp"
    static let ms = "/Applications/MS Store Hub.app/Contents/Resources/msstore-mcp"
    var home: URL!
    let fm = FileManager.default

    override func setUpWithError() throws {
        home = fm.temporaryDirectory.appendingPathComponent("ms-store-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: home, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let home { try? fm.removeItem(at: home) }
    }

    private func read(_ path: String) throws -> String {
        try String(contentsOf: home.appendingPathComponent(path), encoding: .utf8)
    }

    // MARK: registry

    func testRegistryNamesTheThirdStore() {
        XCTAssertEqual(McpServer.allCases.map(\.serverID), ["appstore-connect", "google-play", "microsoft-store"])
        XCTAssertEqual(McpServer.microsoftStore.helperName, "msstore-mcp")
        XCTAssertEqual(McpServer.microsoftStore.hubName, "MS Store Hub")
        XCTAssertEqual(McpServer.microsoftStore.displayName, "Microsoft Store")
        XCTAssertEqual(McpServer.allCases.map(\.helperName), ["asc-mcp", "play-mcp", "msstore-mcp"])
    }

    // MARK: client configs

    func testThreeStoresLiveInTheSameJSONConfigAndUnregisterTouchesOnlyItsOwn() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "claude-code"))
        try ConfigEditor.register(t, home: home, helperPath: Self.asc, server: .appStoreConnect)
        try ConfigEditor.register(t, home: home, helperPath: Self.play, server: .googlePlay)
        try ConfigEditor.register(t, home: home, helperPath: Self.ms, server: .microsoftStore)

        let obj = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let servers = try XCTUnwrap(obj?["mcpServers"] as? [String: Any])
        XCTAssertEqual(Set(servers.keys), ["appstore-connect", "google-play", "microsoft-store"])
        XCTAssertEqual((servers["microsoft-store"] as? [String: Any])?["command"] as? String, Self.ms)
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.ms, server: .microsoftStore).state, .ours)

        try ConfigEditor.unregister(t, home: home, helperPath: Self.ms, server: .microsoftStore)
        let after = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let remaining = try XCTUnwrap((after?["mcpServers"] as? [String: Any])?.keys)
        XCTAssertEqual(Set(remaining), ["appstore-connect", "google-play"], "the other stores' entries survive")
    }

    func testTOMLAndYAMLHoldTheStoreEntry() throws {
        let codex = try XCTUnwrap(ToolRegistry.tool(id: "codex"))
        try ConfigEditor.register(codex, home: home, helperPath: Self.asc)
        try ConfigEditor.register(codex, home: home, helperPath: Self.ms, server: .microsoftStore)
        let toml = try read(codex.configPath)
        XCTAssertTrue(toml.contains("[mcp_servers.microsoft-store]"))
        XCTAssertTrue(toml.contains("[mcp_servers.appstore-connect]"))
        try ConfigEditor.unregister(codex, home: home, helperPath: Self.ms, server: .microsoftStore)
        let tomlAfter = try read(codex.configPath)
        XCTAssertFalse(tomlAfter.contains("microsoft-store"))
        XCTAssertTrue(tomlAfter.contains("appstore-connect"))

        let ggcode = try XCTUnwrap(ToolRegistry.tool(id: "ggcode"))
        try ConfigEditor.register(ggcode, home: home, helperPath: Self.play, server: .googlePlay)
        try ConfigEditor.register(ggcode, home: home, helperPath: Self.ms, server: .microsoftStore)
        let yaml = try read(ggcode.configPath)
        XCTAssertTrue(yaml.contains("- name: google-play"))
        XCTAssertTrue(yaml.contains("- name: microsoft-store"))
        XCTAssertEqual(try ConfigEditor.inspect(ggcode, home: home, helperPath: Self.ms, server: .microsoftStore).state, .ours)
        XCTAssertEqual(try ConfigEditor.inspect(ggcode, home: home, helperPath: Self.play, server: .googlePlay).state, .ours)
    }

    func testSnippetsAndHelperRecognitionAreStoreSpecific() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "claude-code"))
        let snippet = ConfigEditor.snippet(t, helperPath: Self.ms, server: .microsoftStore)
        XCTAssertTrue(snippet.contains("\"microsoft-store\""))
        XCTAssertFalse(snippet.contains("appstore"))
        XCTAssertFalse(snippet.contains("google-play"))
        XCTAssertTrue(ConfigEditor.isHelperCommand("msstore-mcp", server: .microsoftStore))
        XCTAssertTrue(ConfigEditor.isHelperCommand("/x/MS Store Hub.app/Contents/Resources/msstore-mcp", server: .microsoftStore))
        XCTAssertFalse(ConfigEditor.isHelperCommand("/x/asc-mcp", server: .microsoftStore), "the other store's helper is a foreign entry")
        XCTAssertFalse(ConfigEditor.isHelperCommand("/x/play-mcp", server: .microsoftStore))
        XCTAssertFalse(ConfigEditor.isHelperCommand("/x/msstore-mcp", server: .appStoreConnect))
    }

    func testActivityLogLivesInTheStoreContainer() {
        XCTAssertTrue(ActivityStore.url(.microsoftStore).path.hasSuffix("MS Store Hub/activity.jsonl"))
        XCTAssertTrue(ActivityStore.url(.googlePlay).path.hasSuffix("Play Console Hub/activity.jsonl"))
        XCTAssertTrue(ActivityStore.url(.appStoreConnect).path.hasSuffix("ASC Hub/activity.jsonl"))
    }

    // MARK: Azure AD onboarding (R-IOS-1 local checks)

    func testAzureADValidationAcceptsARealTripleAndNormalizesIt() throws {
        let summary = try MicrosoftOnboarding.validate(
            tenantId: " {0C1A2B3C-4D5E-4F60-7A81-9234ABCDEFF0} ",
            clientId: "11111111-2222-3333-4444-555555555555",
            clientSecret: " abc \n")
        XCTAssertEqual(summary, MicrosoftKeySummary(tenantId: "0c1a2b3c-4d5e-4f60-7a81-9234abcdeff0",
                                                   clientId: "11111111-2222-3333-4444-555555555555"))
    }

    func testAzureADValidationRejectsBadTriples() {
        XCTAssertThrowsError(try MicrosoftOnboarding.validate(tenantId: "", clientId: "11111111-2222-3333-4444-555555555555", clientSecret: "s")) {
            XCTAssertEqual($0 as? MicrosoftOnboardingError, .missingField("tenant ID"))
        }
        XCTAssertThrowsError(try MicrosoftOnboarding.validate(tenantId: "11111111-2222-3333-4444-555555555555", clientId: "11111111-2222-3333-4444-555555555555", clientSecret: "  ")) {
            XCTAssertEqual($0 as? MicrosoftOnboardingError, .missingField("client secret"))
        }
        XCTAssertThrowsError(try MicrosoftOnboarding.validate(tenantId: "11111111-2222-3333-4444-555555555555", clientId: "my-app", clientSecret: "s")) {
            XCTAssertEqual($0 as? MicrosoftOnboardingError, .notAGuid("The client ID"))
        }
        XCTAssertThrowsError(try MicrosoftOnboarding.validate(tenantId: "contoso.onmicrosoft.com", clientId: "11111111-2222-3333-4444-555555555555", clientSecret: "s")) {
            XCTAssertEqual($0 as? MicrosoftOnboardingError, .notAGuid("The tenant ID"))
        }
    }

    func testCheckReportAppsAndDefaultApp() {
        let apps = MicrosoftOnboarding.apps(in: ["apps": [["id": "9NBLGGH4R315", "primaryName": "Contoso sample app"],
                                                         ["primaryName": "no id"], "junk"]])
        XCTAssertEqual(apps, [MicrosoftApp(id: "9NBLGGH4R315", primaryName: "Contoso sample app")])
        let suite = "ms-store-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        XCTAssertEqual(MicrosoftOnboarding.pickDefaultApp(apps, defaults: defaults), "9NBLGGH4R315")
        XCTAssertEqual(MicrosoftOnboarding.pickDefaultApp([], defaults: defaults), nil, "stale default is not reused")
        defaults.removePersistentDomain(forName: suite)
    }
}
