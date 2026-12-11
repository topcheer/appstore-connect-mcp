import XCTest
@testable import ASC_Hub_Mac

/// R-MAC-1: one entry per enabled store, in the same client config; the two
/// hubs never touch each other's entry. Plus the Google onboarding checks.
final class TwoStoresTests: XCTestCase {
    static let asc = "/Applications/ASC Hub.app/Contents/Resources/asc-mcp"
    static let play = "/Applications/Play Console Hub.app/Contents/Resources/play-mcp"
    var home: URL!
    let fm = FileManager.default

    override func setUpWithError() throws {
        home = fm.temporaryDirectory.appendingPathComponent("two-stores-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: home, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let home { try? fm.removeItem(at: home) }
    }

    private func write(_ path: String, _ text: String) throws {
        let url = home.appendingPathComponent(path)
        try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func read(_ path: String) throws -> String {
        try String(contentsOf: home.appendingPathComponent(path), encoding: .utf8)
    }

    // MARK: JSON (Claude Code / Cursor / ...)

    func testBothStoresLiveInTheSameJSONConfigAndUnregisterTouchesOnlyItsOwn() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "claude-code"))
        try ConfigEditor.register(t, home: home, helperPath: Self.asc, server: .appStoreConnect)
        try ConfigEditor.register(t, home: home, helperPath: Self.play, server: .googlePlay)

        let obj = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let servers = try XCTUnwrap(obj?["mcpServers"] as? [String: Any])
        XCTAssertEqual(Set(servers.keys), ["appstore-connect", "google-play"])
        XCTAssertEqual((servers["google-play"] as? [String: Any])?["command"] as? String, Self.play)
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.asc).state, .ours)
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.play, server: .googlePlay).state, .ours)

        try ConfigEditor.unregister(t, home: home, helperPath: Self.play, server: .googlePlay)
        let after = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let remaining = try XCTUnwrap((after?["mcpServers"] as? [String: Any])?.keys)
        XCTAssertEqual(Set(remaining), ["appstore-connect"], "the App Store entry survives")
    }

    func testEachStoreSeesARepairOnlyForItsOwnEntry() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "cursor"))
        try write(t.configPath, """
        {"mcpServers": {
          "appstore-connect": {"command": "/old/asc-mcp", "args": [], "env": {"ASCHUB_CLIENT": "cursor"}},
          "google-play": {"command": "\(Self.play)", "args": [], "env": {"ASCHUB_CLIENT": "cursor"}}
        }}
        """)
        let asc = try ConfigEditor.inspect(t, home: home, helperPath: Self.asc)
        XCTAssertEqual(asc.state, .ours)
        XCTAssertTrue(asc.needsRepair, "ASC Hub offers to repair its stale entry")
        let play = try ConfigEditor.inspect(t, home: home, helperPath: Self.play, server: .googlePlay)
        XCTAssertEqual(play.state, .ours)
        XCTAssertFalse(play.needsRepair, "Play Console Hub sees nothing to fix")
    }

    // MARK: TOML (Codex)

    func testTOMLConfigHoldsBothTables() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "codex"))
        try ConfigEditor.register(t, home: home, helperPath: Self.asc)
        try ConfigEditor.register(t, home: home, helperPath: Self.play, server: .googlePlay)
        let text = try read(t.configPath)
        XCTAssertTrue(text.contains("[mcp_servers.appstore-connect]"))
        XCTAssertTrue(text.contains("[mcp_servers.google-play]"))
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.play, server: .googlePlay).state, .ours)
        try ConfigEditor.unregister(t, home: home, helperPath: Self.asc)
        let after = try read(t.configPath)
        XCTAssertFalse(after.contains("appstore-connect"))
        XCTAssertTrue(after.contains("[mcp_servers.google-play]"))
    }

    // MARK: YAML (ggcode)

    func testYAMLConfigHoldsBothListItems() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "ggcode"))
        try ConfigEditor.register(t, home: home, helperPath: Self.asc)
        try ConfigEditor.register(t, home: home, helperPath: Self.play, server: .googlePlay)
        let text = try read(t.configPath)
        XCTAssertTrue(text.contains("- name: appstore-connect"))
        XCTAssertTrue(text.contains("- name: google-play"))
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.play, server: .googlePlay).state, .ours)
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.asc).state, .ours)
    }

    func testSnippetsNameTheirOwnServer() throws {
        let t = try XCTUnwrap(ToolRegistry.tool(id: "claude-code"))
        XCTAssertTrue(ConfigEditor.snippet(t, helperPath: Self.asc).contains("\"appstore-connect\""))
        XCTAssertTrue(ConfigEditor.snippet(t, helperPath: Self.play, server: .googlePlay).contains("\"google-play\""))
        XCTAssertFalse(ConfigEditor.snippet(t, helperPath: Self.play, server: .googlePlay).contains("appstore"))
    }

    // MARK: helper recognition

    func testHelperCommandsAreRecognizedPerStore() {
        XCTAssertTrue(ConfigEditor.isHelperCommand("play-mcp", server: .googlePlay))
        XCTAssertTrue(ConfigEditor.isHelperCommand("/x/Play Console Hub.app/Contents/Resources/play-mcp", server: .googlePlay))
        XCTAssertFalse(ConfigEditor.isHelperCommand("/x/asc-mcp", server: .googlePlay), "the other store's helper is a foreign entry")
        XCTAssertTrue(ConfigEditor.isHelperCommand("/x/ASC Hub.app/Contents/MacOS/asc-mcp"), "old bundle layout still counts")
    }

    // MARK: Google onboarding (R-IOS-1 local checks)

    private let goodKey = """
    {"type":"service_account","project_id":"shop-prod","private_key_id":"1",
     "private_key":"-----BEGIN PRIVATE KEY-----\\nabc\\n-----END PRIVATE KEY-----\\n",
     "client_email":"ci@shop-prod.iam.gserviceaccount.com"}
    """

    func testServiceAccountValidationAcceptsARealKey() throws {
        let summary = try GoogleOnboarding.validate(goodKey)
        XCTAssertEqual(summary, GoogleKeySummary(clientEmail: "ci@shop-prod.iam.gserviceaccount.com", projectId: "shop-prod"))
    }

    func testServiceAccountValidationRejectsBadFiles() {
        XCTAssertThrowsError(try GoogleOnboarding.validate("not json at all")) { XCTAssertEqual($0 as? GoogleOnboardingError, .notJson) }
        XCTAssertThrowsError(try GoogleOnboarding.validate("{\"type\":\"authorized_user\"}")) {
            XCTAssertEqual($0 as? GoogleOnboardingError, .notAServiceAccount)
        }
        var missing = goodKey
        missing = missing.replacingOccurrences(of: "\"client_email\":\"ci@shop-prod.iam.gserviceaccount.com\"", with: "\"client_email\":\"\"")
        XCTAssertThrowsError(try GoogleOnboarding.validate(missing)) { XCTAssertEqual($0 as? GoogleOnboardingError, .missingField("client_email")) }
    }

    func testCheckReportAppsAndDefaultPackage() {
        let apps = GoogleOnboarding.apps(in: ["apps": [["packageName": "com.x", "title": "X"], ["title": "no name"], "junk"]])
        XCTAssertEqual(apps.map(\.packageName), ["com.x"])
        let defaults = UserDefaults(suiteName: "two-stores-\(UUID().uuidString)")!
        XCTAssertEqual(GoogleOnboarding.pickDefaultPackage(apps, defaults: defaults), "com.x")
        XCTAssertEqual(GoogleOnboarding.pickDefaultPackage([], defaults: defaults), nil, "stale default is not reused")
        defaults.removePersistentDomain(forName: "two-stores-\(UUID().uuidString)")
    }

    func testCheckReportKeepsTheHelpersWarnings() {
        let report: [String: Any] = ["ok": true, "apps": [], "warnings": ["Play Developer Reporting API is not usable with these credentials (project x): enable it in Google Cloud Console.", ["not": "a string"]]]
        XCTAssertEqual(GoogleOnboarding.warnings(in: report).count, 1)
        XCTAssertTrue(GoogleOnboarding.warnings(in: report)[0].hasPrefix("Play Developer Reporting API"))
        XCTAssertEqual(GoogleOnboarding.warnings(in: ["ok": true]), [])
    }

    func testProductionStatusLines() {
        XCTAssertEqual(ProductionStatus(versionCodes: ["12"], releaseName: nil, status: "none", rolloutPercent: 0, inProgress: false).line, "No production release yet")
        let rolling = ProductionStatus(versionCodes: ["12", "11"], releaseName: "1.2", status: "inProgress", rolloutPercent: 20, inProgress: true)
        XCTAssertEqual(rolling.line, "Rolling out 11 · 20%")
        XCTAssertEqual(ProductionStatus(versionCodes: ["12"], releaseName: nil, status: "completed", rolloutPercent: 100, inProgress: false).line, "Live 12 · all users")
    }
}
