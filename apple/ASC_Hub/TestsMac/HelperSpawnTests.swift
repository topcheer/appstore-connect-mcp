import XCTest
@testable import ASC_Hub_Mac

/// The app must be able to launch its bundled helper from inside its own sandbox
/// (key verification, the Play production status). The sandboxed original cannot
/// be started that way: the child inherits the app's sandbox and the helper's own
/// profile is refused, so it dies before `main`. The app therefore launches the
/// `inherit` copy that scripts/embed-helper.sh seals next to it.
final class HelperSpawnTests: XCTestCase {
    private func makeExecutable(_ url: URL) throws {
        try "#!/bin/sh\nexit 0\n".write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
    }

    func testInAppCallUsesTheInheritCopyWhenPresent() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("helper-inapp-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let plain = dir.appendingPathComponent("asc-mcp")
        let copy = dir.appendingPathComponent("asc-mcp.check")

        // A bundle built before the copy existed hands back the original unchanged.
        XCTAssertEqual(Helper.inApp(plain), plain)
        try makeExecutable(plain)
        XCTAssertEqual(Helper.inApp(plain), plain)

        try makeExecutable(copy)
        XCTAssertEqual(Helper.inApp(plain), copy)
    }

    /// Runs inside the sandboxed Debug ASC Hub app: the in-app helper copy must
    /// start there and answer, not be killed by a signal during sandbox init.
    func testSandboxedHostCanLaunchTheBundledHelper() throws {
        let inApp = Helper.inApp(Helper.url(.appStoreConnect))
        XCTAssertEqual(inApp.lastPathComponent, "asc-mcp.check",
                       "the bundle must carry the inherit copy (scripts/embed-helper.sh)")

        let process = Process()
        process.executableURL = inApp
        process.arguments = ["--help"]
        let stdout = Pipe()
        let stderr = Pipe()
        process.standardOutput = stdout
        process.standardError = stderr
        let done = XCTestExpectation(description: "helper exits")
        process.terminationHandler = { _ in done.fulfill() }
        try process.run()
        wait(for: [done], timeout: 30)

        let out = String(decoding: stdout.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        XCTAssertEqual(process.terminationReason, .exit,
                       "the helper must run inside the app's sandbox, not die on a signal")
        XCTAssertEqual(process.terminationStatus, 0)
        XCTAssertFalse(out.isEmpty, "--help is printed on stdout")
        try assertInAppEntitlements(of: inApp)
    }

    // MARK: key check report

    /// `asc-mcp --check` pretty-prints its report, so its first line is only `{`.
    /// Reading that line alone made every valid key fail ("Unexpected reply from
    /// the key check") in each build packaged since 2026-12-04.
    func testKeyCheckReadsThePrettyPrintedAndTheOneLineReport() throws {
        XCTAssertEqual(try CredentialStore.checkReport("{\n  \"apps\": 33,\n  \"ok\": true\n}\n"), 33)
        XCTAssertEqual(try CredentialStore.checkReport("{\"ok\":true,\"apps\":4}"), 4)
    }

    func testKeyCheckReportsTheHelperErrorAndUnreadableOutput() {
        XCTAssertThrowsError(try CredentialStore.checkReport(
            "{\n  \"error\": \"Missing APP_STORE_CONNECT_ISSUER_ID. Set it via env or CLI flag.\",\n  \"ok\": false\n}\n"
        )) { error in
            XCTAssertEqual(
                (error as? CredentialStoreError)?.errorDescription,
                "Unexpected reply from the key check. (Missing APP_STORE_CONNECT_ISSUER_ID. Set it via env or CLI flag.)")
        }
        for junk in ["", "{", "not json\n"] {
            XCTAssertThrowsError(try CredentialStore.checkReport(junk)) { error in
                XCTAssertEqual(
                    (error as? CredentialStoreError)?.errorDescription,
                    "Unexpected reply from the key check. (\(junk))", junk)
            }
        }
    }

    /// The report the bundled helper actually prints must be the report the app
    /// reads. `MCP_DEMO=1` answers from fixtures, so the run needs no key and no
    /// network; the app count is read the way `saveKey` reads it.
    func testTheBundledHelpersKeyCheckReportIsUnderstood() async throws {
        let out = try await CredentialStore.runHelper(
            arguments: ["--check"],
            env: ["MCP_DEMO": "1"],
            executable: Helper.url(.appStoreConnect))
        XCTAssertGreaterThan(try CredentialStore.checkReport(out), 0)
    }

    /// App Store validation wants `app-sandbox` on every executable, and only the
    /// `inherit` pair lets the sandboxed app start it: the copy needs both.
    private func assertInAppEntitlements(of helper: URL) throws {
        let codesign = Process()
        codesign.executableURL = URL(fileURLWithPath: "/usr/bin/codesign")
        codesign.arguments = ["-d", "--entitlements", "-", helper.path]
        let output = Pipe()
        codesign.standardOutput = output
        codesign.standardError = output
        try codesign.run()
        let text = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        XCTAssertTrue(text.contains("com.apple.security.app-sandbox"), text)
        XCTAssertTrue(text.contains("com.apple.security.inherit"), text)
    }
}
