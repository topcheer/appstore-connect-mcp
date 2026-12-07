import XCTest
@testable import MSStoreHub_Mac

/// Runs inside the sandboxed MS Store Hub app. The key check launches the bundled
/// helper through the copy sealed with `app-sandbox` + `inherit` (scripts/embed-helper.sh):
/// the sandboxed original cannot be started from inside the app's own sandbox.
final class MSHelperSpawnTests: XCTestCase {
    func testSandboxedHostCanLaunchTheInAppHelper() throws {
        let inApp = Helper.inApp(Helper.url(.microsoftStore))
        XCTAssertEqual(inApp.lastPathComponent, "msstore-mcp.check",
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

    /// App Store validation wants `app-sandbox` on every executable, and only the
    /// `inherit` pair lets the sandboxed app start it: the copy needs both. An
    /// inherit-only copy archives and runs fine and fails only at Transporter.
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

    /// `runHelper` has to come back even when the helper never exits on its own.
    func testRunHelperGivesUpWhenTheHelperNeverExits() async throws {
        let started = Date()
        do {
            _ = try await CredentialStore.runHelper(
                arguments: ["30"], env: [:],
                executable: URL(fileURLWithPath: "/bin/sleep"), timeout: 1)
            XCTFail("a helper that never exits must not pass as answered")
        } catch let error as CredentialStoreError {
            guard case .helperTimedOut(let name, let seconds) = error else {
                return XCTFail("expected helperTimedOut, got \(error)")
            }
            XCTAssertEqual(name, "sleep")
            XCTAssertEqual(seconds, 1)
        }
        XCTAssertLessThan(Date().timeIntervalSince(started), 20)
    }

    /// The helper gets `/dev/null` as stdin, never the app's own: one that reads
    /// stdin must see EOF at once instead of waiting on a terminal nobody closes.
    func testRunHelperHandsTheHelperAClosedStdin() async throws {
        let started = Date()
        do {
            _ = try await CredentialStore.runHelper(
                arguments: [], env: [:], executable: URL(fileURLWithPath: "/bin/cat"), timeout: 20)
            XCTFail("`cat` prints nothing, which is not an answer")
        } catch CredentialStoreError.helperDidNotAnswer(let name, let status, _) {
            XCTAssertEqual(name, "cat")
            XCTAssertEqual(status, "exit status 0")
        }
        XCTAssertLessThan(Date().timeIntervalSince(started), 15)
    }
}
