import XCTest
@testable import ASC_Hub_Mac

/// Every editor works against a fake home directory so nothing here touches the
/// developer's real config files.
final class ConfigEditorTests: XCTestCase {
    static let helper = "/Applications/ASC Hub.app/Contents/MacOS/asc-mcp"
    var home: URL!
    let fm = FileManager.default

    override func setUpWithError() throws {
        home = fm.temporaryDirectory.appendingPathComponent("asc-home-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: home, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let home { try? fm.removeItem(at: home) }
    }

    private func tool(_ id: String) throws -> Tool { try XCTUnwrap(ToolRegistry.tool(id: id)) }

    private func write(_ path: String, _ text: String) throws {
        let url = home.appendingPathComponent(path)
        try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func read(_ path: String) throws -> String {
        try String(contentsOf: home.appendingPathComponent(path), encoding: .utf8)
    }

    // MARK: JSON

    func testJSONRegisterCreatesMinimalDocumentWhenFileIsMissing() throws {
        let t = try tool("claude-code")
        let backup = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        XCTAssertNil(backup, "no backup when nothing existed")
        let obj = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let servers = try XCTUnwrap(obj?["mcpServers"] as? [String: Any])
        XCTAssertEqual(Set(servers.keys), [ascServerID])
        let entry = try XCTUnwrap(servers[ascServerID] as? [String: Any])
        XCTAssertEqual(entry["command"] as? String, Self.helper)
        XCTAssertEqual(entry["type"] as? String, "stdio")
        XCTAssertEqual(entry["args"] as? [String], [])
        let reg = try ConfigEditor.inspect(t, home: home, helperPath: Self.helper)
        XCTAssertEqual(reg.state, .ours)
        XCTAssertFalse(reg.needsRepair)
    }

    func testJSONRegisterPreservesOtherKeysAndBacksUp() throws {
        let t = try tool("cursor")
        let original = """
        {
          "other": { "a": 1, "b": [true, null] },
          "mcpServers": { "aws-mcp": { "command": "npx", "args": ["-y", "aws"] } }
        }
        """
        try write(t.configPath, original)
        let backup = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        XCTAssertNotNil(backup)
        XCTAssertEqual(try String(contentsOf: backup!.url, encoding: .utf8), original)

        let obj = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let servers = try XCTUnwrap(obj?["mcpServers"] as? [String: Any])
        XCTAssertEqual(Set(servers.keys), ["aws-mcp", ascServerID])
        XCTAssertEqual(((servers["aws-mcp"] as? [String: Any])?["args"] as? [String]), ["-y", "aws"])
        let other = try XCTUnwrap(obj?["other"] as? [String: Any])
        XCTAssertEqual(other["a"] as? Int, 1)
        let b = try XCTUnwrap(other["b"] as? [Any])
        XCTAssertEqual(b.count, 2)
        XCTAssertEqual(b[0] as? Bool, true)
        XCTAssertTrue(b[1] is NSNull)
    }

    func testRegisterIsIdempotent() throws {
        let t = try tool("kiro")
        try write(t.configPath, "{\n  \"mcpServers\": {}\n}\n")
        _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        let afterFirst = try read(t.configPath)
        let second = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        XCTAssertNil(second, "second register is a no-op")
        XCTAssertEqual(try read(t.configPath), afterFirst)
        XCTAssertEqual(ConfigEditor.backups(t, home: home).count, 1)
    }

    func testUnregisterRemovesOnlyOurs() throws {
        let t = try tool("gemini")
        try write(t.configPath, "{\"mcpServers\": {\"pencil\": {\"command\": \"x\"}, \"\(ascServerID)\": {\"type\": \"stdio\", \"command\": \"\(Self.helper)\"}}, \"theme\": \"dark\"}")
        let backup = try ConfigEditor.unregister(t, home: home, helperPath: Self.helper)
        XCTAssertNotNil(backup)
        let obj = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let servers = try XCTUnwrap(obj?["mcpServers"] as? [String: Any])
        XCTAssertEqual(Set(servers.keys), ["pencil"])
        XCTAssertEqual(obj?["theme"] as? String, "dark")
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.helper).state, .none)
    }

    func testForeignEntryIsReportedNotOverwrittenUntilRegister() throws {
        let t = try tool("claude-code")
        try write(t.configPath, "{\"mcpServers\": {\"\(ascServerID)\": {\"command\": \"npx\", \"args\": [\"-y\", \"@ggaiteam/appstore-connect-mcp\"]}}}")
        let reg = try ConfigEditor.inspect(t, home: home, helperPath: Self.helper)
        XCTAssertEqual(reg.state, .foreign)
        XCTAssertEqual(reg.command, "npx")
        XCTAssertEqual(try ConfigEditor.unregister(t, home: home, helperPath: Self.helper), nil, "never remove a foreign entry")
        _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.helper).state, .ours)
    }

    func testMovedAppIsDetectedAndRepaired() throws {
        let t = try tool("claude-code")
        let old = "/Users/me/Applications/ASC Hub.app/Contents/MacOS/asc-mcp"
        try write(t.configPath, "{\"mcpServers\": {\"\(ascServerID)\": {\"command\": \"\(old)\"}}}")
        let reg = try ConfigEditor.inspect(t, home: home, helperPath: Self.helper)
        XCTAssertEqual(reg.state, .ours)
        XCTAssertTrue(reg.needsRepair)
        XCTAssertFalse(reg.tagged, "an entry without the client marker is reported as untagged")
        _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        let fixed = try ConfigEditor.inspect(t, home: home, helperPath: Self.helper)
        XCTAssertEqual(fixed.command, Self.helper)
        XCTAssertFalse(fixed.needsRepair)
        XCTAssertTrue(fixed.tagged)
    }

    // MARK: client marker (Activity attribution)

    func testUntaggedEntryIsUpgradedInPlaceAndBackedUp() throws {
        let t = try tool("claude-code")
        try write(t.configPath, "{\"mcpServers\": {\"\(ascServerID)\": {\"type\": \"stdio\", \"command\": \"\(Self.helper)\", \"args\": []}, \"x\": {\"command\": \"y\"}}}")
        let before = try ConfigEditor.inspect(t, home: home, helperPath: Self.helper)
        XCTAssertEqual(before.state, .ours)
        XCTAssertFalse(before.needsRepair, "it still works — only Activity attribution is missing")
        XCTAssertFalse(before.tagged)

        let backup = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        XCTAssertNotNil(backup, "an untagged entry is rewritten (and backed up) even though the path is right")
        let obj = try JSONSerialization.jsonObject(with: Data(try read(t.configPath).utf8)) as? [String: Any]
        let entry = try XCTUnwrap((obj?["mcpServers"] as? [String: Any])?[ascServerID] as? [String: Any])
        XCTAssertEqual((entry["env"] as? [String: String])?[clientMarkerKey], "claude-code")
        XCTAssertTrue(try ConfigEditor.inspect(t, home: home, helperPath: Self.helper).tagged)
        XCTAssertNotNil((obj?["mcpServers"] as? [String: Any])?["x"], "other entries untouched")

        // Now tagged: a further register is a no-op again.
        XCTAssertNil(try ConfigEditor.register(t, home: home, helperPath: Self.helper))
    }

    func testOpenCodeAndCodexAndYAMLMarkersAreDetected() throws {
        let oc = try tool("opencode")
        try write(oc.configPath, "{\"mcp\": {\"\(ascServerID)\": {\"type\": \"local\", \"command\": [\"\(Self.helper)\"], \"enabled\": true}}}")
        XCTAssertFalse(try ConfigEditor.inspect(oc, home: home, helperPath: Self.helper).tagged)
        _ = try ConfigEditor.register(oc, home: home, helperPath: Self.helper)
        let obj = try JSONSerialization.jsonObject(with: Data(try read(oc.configPath).utf8)) as? [String: Any]
        let entry = try XCTUnwrap((obj?["mcp"] as? [String: Any])?[ascServerID] as? [String: Any])
        XCTAssertEqual((entry["environment"] as? [String: String])?[clientMarkerKey], "opencode")
        XCTAssertTrue(try ConfigEditor.inspect(oc, home: home, helperPath: Self.helper).tagged)

        let cx = try tool("codex")
        try write(cx.configPath, "[mcp_servers.\(ascServerID)]\ncommand = \"\(Self.helper)\"\nargs = []\nenv = { ASCHUB_CLIENT = \"codex\" }\n")
        XCTAssertTrue(try ConfigEditor.inspect(cx, home: home, helperPath: Self.helper).tagged)
        // The inline env table must not split our block: unregister removes it too.
        _ = try ConfigEditor.unregister(cx, home: home, helperPath: Self.helper)
        XCTAssertFalse(try read(cx.configPath).contains(ascServerID))

        let gg = try tool("ggcode")
        try write(gg.configPath, "- name: \(ascServerID)\n  type: stdio\n  command: \(Self.helper)\n  args: []\n  env:\n    ASCHUB_CLIENT: ggcode\n")
        XCTAssertTrue(try ConfigEditor.inspect(gg, home: home, helperPath: Self.helper).tagged)
    }

    func testActivityEventDecodesFromHelperLine() throws {
        let line = """
        {"seq":12,"id":"0000000c","ts":1764674000123,"source":{"kind":"client","client":"claude-code"},"rpcId":7,"method":"tools/call","tool":"call_api","request":{"operationId":"apps_getCollection","http":"GET","path":"/v1/apps","query":{"limit":"10"},"hasBody":false},"response":{"status":"success","httpStatus":200,"durationMs":812,"bytes":4096,"truncated":false,"demo":false},"preview":"{}","protocol":false}
        """
        let ev = try XCTUnwrap(ActivityStore.parse(line))
        XCTAssertEqual(ev.title, "apps_getCollection")
        XCTAssertEqual(ev.clientId, "claude-code")
        XCTAssertEqual(ev.clientName, "Claude Code")
        XCTAssertEqual(ev.monogram, "CL")
        XCTAssertTrue(ev.ok)
        XCTAssertEqual(ev.subtitle, "GET · 200 · 812 ms")
        XCTAssertEqual(ev.date.timeIntervalSince1970, 1764674000.123, accuracy: 0.001)
        XCTAssertFalse(ev.isProtocol)

        let unknown = try XCTUnwrap(ActivityStore.parse(
            "{\"seq\":1,\"id\":\"1\",\"ts\":0,\"source\":{\"kind\":\"client\",\"client\":\"unknown\"},\"method\":\"initialize\",\"request\":{\"hasBody\":false},\"response\":{\"status\":\"success\",\"durationMs\":1,\"bytes\":0,\"truncated\":false,\"demo\":false},\"preview\":\"\",\"protocol\":true}"))
        XCTAssertNil(unknown.clientId)
        XCTAssertEqual(unknown.clientName, "Unknown client")
        XCTAssertTrue(unknown.isProtocol)
    }

    func testInvalidJSONRefusesAndLeavesFileUntouched() throws {
        let t = try tool("claude-code")
        try write(t.configPath, "{ this is not json")
        XCTAssertThrowsError(try ConfigEditor.register(t, home: home, helperPath: Self.helper)) { error in
            guard case ConfigEditorError.invalidFile = error else { return XCTFail("wrong error \(error)") }
        }
        XCTAssertEqual(try read(t.configPath), "{ this is not json")
        XCTAssertTrue(ConfigEditor.backups(t, home: home).isEmpty)
    }

    func testOpenCodeEntryShapeAndServersKey() throws {
        let oc = try tool("opencode")
        try write(oc.configPath, "{\"mcp\": {\"pencil\": {\"type\": \"remote\", \"url\": \"https://x\"}}}")
        _ = try ConfigEditor.register(oc, home: home, helperPath: Self.helper)
        let obj = try JSONSerialization.jsonObject(with: Data(try read(oc.configPath).utf8)) as? [String: Any]
        let mcp = try XCTUnwrap(obj?["mcp"] as? [String: Any])
        let entry = try XCTUnwrap(mcp[ascServerID] as? [String: Any])
        XCTAssertEqual(entry["type"] as? String, "local")
        XCTAssertEqual(entry["command"] as? [String], [Self.helper])
        XCTAssertEqual(entry["enabled"] as? Bool, true)
        XCTAssertEqual((mcp["pencil"] as? [String: Any])?["url"] as? String, "https://x")

        let vs = try tool("vscode")
        _ = try ConfigEditor.register(vs, home: home, helperPath: Self.helper)
        let vobj = try JSONSerialization.jsonObject(with: Data(try read(vs.configPath).utf8)) as? [String: Any]
        XCTAssertNotNil((vobj?["servers"] as? [String: Any])?[ascServerID])
        XCTAssertNil(vobj?["mcpServers"])
    }

    // MARK: TOML

    func testTOMLInsertReplaceRemove() throws {
        let t = try tool("codex")
        let original = """
        model = "gpt-5"
        approval_policy = "on-request"

        [mcp_servers.pencil]
        command = "npx"
        args = ["-y", "pencil"]

        [profiles.fast]
        model = "x"
        """
        try write(t.configPath, original)
        _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        var text = try read(t.configPath)
        XCTAssertTrue(text.hasSuffix("[mcp_servers.\(ascServerID)]\ncommand = \"\(Self.helper)\"\nargs = []\nenv = { ASCHUB_CLIENT = \"codex\" }\n"))
        XCTAssertTrue(text.contains("[mcp_servers.pencil]\ncommand = \"npx\"\nargs = [\"-y\", \"pencil\"]"))
        XCTAssertTrue(text.contains("model = \"gpt-5\""))
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.helper).state, .ours)

        // Replace in place, keep the rest byte-for-byte.
        let other = "/Volumes/X/ASC Hub.app/Contents/MacOS/asc-mcp"
        _ = try ConfigEditor.register(t, home: home, helperPath: other)
        text = try read(t.configPath)
        XCTAssertTrue(text.contains("command = \"\(other)\""))
        XCTAssertFalse(text.contains(Self.helper))
        XCTAssertTrue(text.contains("[profiles.fast]\nmodel = \"x\""))

        // Remove exactly our block.
        _ = try ConfigEditor.unregister(t, home: home, helperPath: other)
        text = try read(t.configPath)
        XCTAssertFalse(text.contains(ascServerID))
        XCTAssertTrue(text.contains("[mcp_servers.pencil]"))
        XCTAssertTrue(text.contains("[profiles.fast]"))
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.helper).state, .none)
    }

    // MARK: YAML list

    func testYAMLListAppendReplaceRemove() throws {
        let t = try tool("ggcode")
        let original = """
        - name: cf
          type: http
          url: https://mcp.cf
        - command: /usr/local/bin/other-mcp
          name: other
          args:
            - -y
        """
        try write(t.configPath, original)
        _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
        var text = try read(t.configPath)
        XCTAssertTrue(text.hasPrefix(original))
        XCTAssertTrue(text.hasSuffix("- name: \(ascServerID)\n  type: stdio\n  command: \(Self.helper)\n  args: []\n  env:\n    ASCHUB_CLIENT: ggcode\n"))
        XCTAssertEqual(try ConfigEditor.inspect(t, home: home, helperPath: Self.helper).state, .ours)

        let moved = "/Volumes/X/ASC Hub.app/Contents/MacOS/asc-mcp"
        _ = try ConfigEditor.register(t, home: home, helperPath: moved)
        text = try read(t.configPath)
        XCTAssertTrue(text.contains("  command: \(moved)"))
        XCTAssertEqual(text.components(separatedBy: "- name: \(ascServerID)").count - 1, 1, "one entry, replaced not duplicated")

        _ = try ConfigEditor.unregister(t, home: home, helperPath: moved)
        text = try read(t.configPath)
        XCTAssertFalse(text.contains(ascServerID))
        XCTAssertTrue(text.contains("- name: cf"))
        XCTAssertTrue(text.contains("name: other"))
        XCTAssertTrue(text.contains("    - -y"))
    }

    // MARK: no key yet (demo mode)

    func testRegisterWithoutAKeyAsksTheHelperForFixturesInEveryFormat() throws {
        // One tool per config format: JSON, TOML, the opencode JSON shape, YAML.
        let cases: [(id: String, expected: String)] = [
            ("claude-code", "\"ASCHUB_DEMO_WITHOUT_KEY\" : \"1\""),
            ("codex", "env = { ASCHUB_CLIENT = \"codex\", ASCHUB_DEMO_WITHOUT_KEY = \"1\" }"),
            ("opencode", "\"ASCHUB_DEMO_WITHOUT_KEY\" : \"1\""),
            ("ggcode", "\n  env:\n    ASCHUB_CLIENT: ggcode\n    ASCHUB_DEMO_WITHOUT_KEY: \"1\""),
        ]
        for c in cases {
            let t = try tool(c.id)
            _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper, demoWithoutKey: true)
            XCTAssertTrue(try read(t.configPath).contains(c.expected), "\(c.id)")
            let reg = try ConfigEditor.inspect(t, home: home, helperPath: Self.helper)
            XCTAssertEqual(reg.state, .ours, "\(c.id)")
            XCTAssertFalse(reg.needsRepair, "\(c.id)")
            XCTAssertTrue(reg.tagged, "\(c.id)")
            // "Copy config" shows the same entry.
            let snippet = ConfigEditor.snippet(t, helperPath: Self.helper, demoWithoutKey: true)
            XCTAssertTrue(snippet.contains(c.expected), "\(c.id)")
        }
    }

    func testRegisterWithAKeyWritesNoDemoSwitch() throws {
        for id in ["claude-code", "codex", "opencode", "ggcode"] {
            let t = try tool(id)
            _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
            XCTAssertFalse(try read(t.configPath).contains("ASCHUB_DEMO_WITHOUT_KEY"), "\(id)")
            XCTAssertFalse(ConfigEditor.snippet(t, helperPath: Self.helper).contains("ASCHUB_DEMO_WITHOUT_KEY"), "\(id)")
        }
    }

    // MARK: backups

    func testBackupsAreKeptToThreeAndRestoreWorks() throws {
        let t = try tool("cursor")
        for i in 0..<5 {
            try write(t.configPath, "{\"mcpServers\": {\"v\(i)\": {\"command\": \"x\"}}}")
            _ = try ConfigEditor.register(t, home: home, helperPath: Self.helper)
            // Force a change so the next register backs up again.
            try write(t.configPath, "{\"mcpServers\": {\"v\(i)\": {\"command\": \"x\"}}}")
        }
        XCTAssertEqual(ConfigEditor.backups(t, home: home).count, ConfigEditor.keptBackups)
        let latest = try XCTUnwrap(ConfigEditor.latestBackup(t, home: home))
        let latestText = try String(contentsOf: latest.url, encoding: .utf8)
        try ConfigEditor.restoreLatestBackup(t, home: home)
        XCTAssertEqual(try read(t.configPath), latestText)
    }
}
