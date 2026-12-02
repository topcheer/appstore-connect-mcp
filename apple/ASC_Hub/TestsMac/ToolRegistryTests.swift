import XCTest
@testable import ASC_Hub_Mac

final class ToolRegistryTests: XCTestCase {
    func testIdsAreUniqueAndDescriptorsComplete() {
        let ids = ToolRegistry.all.map(\.id)
        XCTAssertEqual(Set(ids).count, ids.count)
        for tool in ToolRegistry.all {
            XCTAssertFalse(tool.name.isEmpty)
            XCTAssertFalse(tool.monogram.isEmpty)
            XCTAssertFalse(tool.configPath.isEmpty)
            XCTAssertTrue(tool.configPath.hasPrefix(".") || tool.configPath.hasPrefix("Library/"), "\(tool.id): \(tool.configPath)")
            XCTAssertFalse(tool.markers.isEmpty && tool.appBundles.isEmpty && tool.cliNames.isEmpty, "\(tool.id) has no detection signal")
            XCTAssertNotEqual(tool.monogram.count, 0)
        }
        XCTAssertEqual(Set(ToolRegistry.all.map(\.monogram)).count, ToolRegistry.all.count, "monograms are unique")
    }

    func testGoldenEntryShapes() throws {
        let helper = "/Applications/ASC Hub.app/Contents/MacOS/asc-mcp"
        let claude = ConfigEditor.snippet(tool(id: "claude-code"), helperPath: helper)
        let obj = try JSONSerialization.jsonObject(with: Data(claude.utf8)) as? [String: Any]
        let expected: [String: Any] = ["type": "stdio", "command": helper, "args": [String](), "env": ["ASCHUB_CLIENT": "claude-code"]]
        XCTAssertEqual(obj?["appstore-connect"] as? NSDictionary, expected as NSDictionary)
        XCTAssertFalse(claude.contains("\\/"), "paths must not be escaped")

        let codex = ConfigEditor.snippet(tool(id: "codex"), helperPath: helper)
        XCTAssertEqual(codex, "[mcp_servers.appstore-connect]\ncommand = \"/Applications/ASC Hub.app/Contents/MacOS/asc-mcp\"\nargs = []\nenv = { ASCHUB_CLIENT = \"codex\" }")

        let gg = ConfigEditor.snippet(tool(id: "ggcode"), helperPath: helper)
        XCTAssertEqual(gg, "- name: appstore-connect\n  type: stdio\n  command: /Applications/ASC Hub.app/Contents/MacOS/asc-mcp\n  args: []\n  env:\n    ASCHUB_CLIENT: ggcode")

        let oc = ConfigEditor.snippet(tool(id: "opencode"), helperPath: helper)
        XCTAssertTrue(oc.contains("\"command\" : ["), oc)
        XCTAssertTrue(oc.contains("\"type\" : \"local\""), oc)
    }

    func testHelperCommandDetection() {
        XCTAssertTrue(ConfigEditor.isHelperCommand("/Applications/ASC Hub.app/Contents/MacOS/asc-mcp"))
        XCTAssertTrue(ConfigEditor.isHelperCommand("/Users/x/Applications/ASC Hub.app/Contents/MacOS/asc-mcp"))
        XCTAssertFalse(ConfigEditor.isHelperCommand("npx"))
        XCTAssertFalse(ConfigEditor.isHelperCommand("/usr/local/bin/appstore-connect-mcp"))
    }

    private func tool(id: String) -> Tool { ToolRegistry.tool(id: id)! }
}

final class DetectorTests: XCTestCase {
    func testInstalledThroughMarkerAppAndPath() throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent("asc-det-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }

        let claude = ToolRegistry.tool(id: "claude-code")!
        XCTAssertFalse(Detector.isInstalled(claude, home: home, searchPath: []))
        try "{\"mcpServers\":{}}".write(to: home.appendingPathComponent(".claude.json"), atomically: true, encoding: .utf8)
        XCTAssertTrue(Detector.isInstalled(claude, home: home, searchPath: []))

        let gemini = ToolRegistry.tool(id: "gemini")!
        XCTAssertFalse(Detector.isInstalled(gemini, home: home, searchPath: []))
        let bin = home.appendingPathComponent("bin")
        try FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
        let exe = bin.appendingPathComponent("gemini")
        try FileManager.default.createFile(atPath: exe.path, contents: Data("#!/bin/sh\n".utf8), attributes: [.posixPermissions: 0o755])
        XCTAssertTrue(Detector.isInstalled(gemini, home: home, searchPath: [bin]))

        let vscode = ToolRegistry.tool(id: "vscode")!
        if FileManager.default.fileExists(atPath: "/Applications/Visual Studio Code.app") {
            XCTAssertTrue(Detector.isInstalled(vscode, home: home, searchPath: []))
        } else {
            try FileManager.default.createDirectory(at: home.appendingPathComponent(".vscode"), withIntermediateDirectories: true)
            XCTAssertTrue(Detector.isInstalled(vscode, home: home, searchPath: []))
        }
    }

    func testPathDirectoriesAreDeduplicatedAndIncludeHomeRelative() {
        let home = URL(fileURLWithPath: "/Users/example")
        let dirs = Detector.pathDirectories(home: home, path: "/opt/homebrew/bin:/opt/homebrew/bin:/usr/bin")
        XCTAssertEqual(dirs.count, Detector.binDirs.count + 1)
        XCTAssertTrue(dirs.contains { $0.path.hasPrefix("/Users/example/.local/bin") })
    }
}
