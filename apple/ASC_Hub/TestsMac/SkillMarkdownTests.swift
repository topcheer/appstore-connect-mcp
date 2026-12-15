import XCTest
@testable import ASC_Hub_Mac

/// The skill document the Hub app renders and shares must be the file
/// `scripts/build-skills.mjs` exports; these tests pin that shape and the
/// block parser the Markdown view is built on.
final class SkillMarkdownTests: XCTestCase {
    func testParsesHeadingsParagraphsListsCodeAndRules() {
        let md = [
            "# Title",
            "Intro line one",
            "continues here.",
            "",
            "## Inputs",
            "",
            "- `app_id` (required): the app",
            "- `platform` (optional): IOS | MAC_OS",
            "",
            "## Steps",
            "",
            "1. First step with `code`.",
            "2. Second step",
            "   continued on a new line.",
            "",
            "```json",
            "{ \"a\": 1 }",
            "```",
            "",
            "---",
            "",
            "Done.",
        ].joined(separator: "\n")
        XCTAssertEqual(MarkdownParser.parse(md), [
            .heading(level: 1, text: "Title"),
            .paragraph("Intro line one continues here."),
            .heading(level: 2, text: "Inputs"),
            .bullets(["`app_id` (required): the app", "`platform` (optional): IOS | MAC_OS"]),
            .heading(level: 2, text: "Steps"),
            .ordered(["First step with `code`.", "Second step continued on a new line."]),
            .code("{ \"a\": 1 }"),
            .rule,
            .paragraph("Done."),
        ])
    }

    func testListSwitchAndUnclosedFence() {
        XCTAssertEqual(MarkdownParser.parse("- a\n- b\n1. c\n2) d\n```\nraw <tag>\nmore"), [
            .bullets(["a", "b"]),
            .ordered(["c", "d"]),
            .code("raw <tag>\nmore"),
        ])
        // Not lists: a bare dash, a number glued to its dot, a hash without a space.
        XCTAssertEqual(MarkdownParser.parse("-\n1.x\n#tag"), [.paragraph("- 1.x #tag")])
    }

    func testPlaceholdersBecomeAngleBrackets() {
        XCTAssertEqual(SkillDocument.placeholder("id = {{bundle_id}} and {{x}}"), "id = <bundle_id> and <x>")
    }

    func testDocumentMatchesTheExportedSkillFile() {
        let file = SkillDocument.document(
            id: "submit-for-review",
            title: "Submit an app version for App Review",
            description: "Use when the user wants to submit / send a \"version\".",
            args: [.init(name: "app_id", description: "the app", required: true)],
            steps: ["1. Read {{app_id}}.", "2. Submit."],
            pitfalls: ["Only one open submission for {{app_id}}."],
            catalog: SkillDocument.appStoreCatalog)
        let expected = """
        ---
        name: submit-for-review
        description: "Use when the user wants to submit / send a \\"version\\"."
        license: "MIT"
        compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
        metadata:
          source: "appstore-connect-mcp"
        ---
        # Submit an app version for App Review

        \(SkillDocument.appStoreCatalog.intro)

        ## Inputs

        - `app_id` (required): the app

        ## Steps

        1. Read <app_id>.
        2. Submit.

        ## Pitfalls

        - Only one open submission for {{app_id}}.

        """
        XCTAssertEqual(file, expected)
        // The body the app renders is the file without its frontmatter.
        let body = SkillDocument.body(title: "Submit an app version for App Review", args: [.init(name: "app_id", description: "the app", required: true)], steps: ["1. Read {{app_id}}.", "2. Submit."], pitfalls: ["Only one open submission for {{app_id}}."], intro: SkillDocument.appStoreCatalog.intro)
        XCTAssertTrue(file.hasSuffix("\n" + body))
        XCTAssertEqual(MarkdownParser.parse(body), [
            .heading(level: 1, text: "Submit an app version for App Review"),
            .paragraph(SkillDocument.appStoreCatalog.intro),
            .heading(level: 2, text: "Inputs"),
            .bullets(["`app_id` (required): the app"]),
            .heading(level: 2, text: "Steps"),
            .ordered(["Read <app_id>.", "Submit."]),
            .heading(level: 2, text: "Pitfalls"),
            .bullets(["Only one open submission for {{app_id}}."]),
        ])
    }

    func testCatalogsCarryTheirOwnServerNames() {
        XCTAssertEqual(SkillDocument.googlePlayCatalog.server, "play-mcp")
        XCTAssertEqual(SkillDocument.googlePlayCatalog.source, "google-play-mcp")
        XCTAssertEqual(SkillDocument.microsoftStoreCatalog.server, "msstore-mcp")
        XCTAssertEqual(SkillDocument.microsoftStoreCatalog.source, "appstore-connect-mcp")
        XCTAssertEqual(SkillDocument.fileName(id: "enable-app-capability"), "enable-app-capability-SKILL.md")
    }
}
