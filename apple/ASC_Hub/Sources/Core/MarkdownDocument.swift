import Foundation

/// One block of a Markdown document - the subset skill documents use: ATX headings,
/// paragraphs, bullet and numbered lists, fenced code blocks, horizontal rules.
/// Tables, block quotes and nested lists do not occur in skills/<id>/SKILL.md and fall
/// back to plain paragraphs. Inline formatting (bold, `code`, links) is left to
/// Foundation's `AttributedString(markdown:)` in the view layer.
enum MarkdownBlock: Equatable {
    case heading(level: Int, text: String)
    case paragraph(String)
    case bullets([String])
    case ordered([String])
    case code(String)
    case rule
}

/// Line-based block parser (Foundation only, no UIKit, so it unit-tests on macOS).
enum MarkdownParser {
    static func parse(_ markdown: String) -> [MarkdownBlock] {
        var blocks: [MarkdownBlock] = []
        var paragraph: [String] = []
        var bullets: [String] = []
        var ordered: [String] = []
        var fence: [String]?

        func flush() {
            if !paragraph.isEmpty { blocks.append(.paragraph(paragraph.joined(separator: " "))); paragraph = [] }
            if !bullets.isEmpty { blocks.append(.bullets(bullets)); bullets = [] }
            if !ordered.isEmpty { blocks.append(.ordered(ordered)); ordered = [] }
        }

        for raw in markdown.components(separatedBy: "\n") {
            let line = raw.hasSuffix("\r") ? String(raw.dropLast()) : raw
            let t = line.trimmingCharacters(in: .whitespaces)
            if fence != nil {
                if t.hasPrefix("```") { blocks.append(.code(fence!.joined(separator: "\n"))); fence = nil } else { fence!.append(line) }
                continue
            }
            if t.hasPrefix("```") { flush(); fence = []; continue }
            if t.isEmpty { flush(); continue }
            if t == "---" || t == "***" || t == "___" { flush(); blocks.append(.rule); continue }
            if let h = heading(t) { flush(); blocks.append(.heading(level: h.level, text: h.text)); continue }
            if let item = unprefixed(t, markers: ["- ", "* ", "+ "]) {
                if !paragraph.isEmpty || !ordered.isEmpty { flush() }
                bullets.append(item)
                continue
            }
            if let item = orderedItem(t) {
                if !paragraph.isEmpty || !bullets.isEmpty { flush() }
                ordered.append(item)
                continue
            }
            // A line under a list item continues that item; otherwise it is paragraph text.
            if !bullets.isEmpty { bullets[bullets.count - 1] += " " + t; continue }
            if !ordered.isEmpty { ordered[ordered.count - 1] += " " + t; continue }
            paragraph.append(t)
        }
        flush()
        if let open = fence { blocks.append(.code(open.joined(separator: "\n"))) }
        return blocks
    }

    private static func heading(_ line: String) -> (level: Int, text: String)? {
        var level = 0
        var rest = Substring(line)
        while rest.hasPrefix("#") { level += 1; rest = rest.dropFirst() }
        guard level >= 1, level <= 6, rest.hasPrefix(" ") else { return nil }
        let text = rest.trimmingCharacters(in: .whitespaces)
        return text.isEmpty ? nil : (level, text)
    }

    private static func unprefixed(_ line: String, markers: [String]) -> String? {
        for m in markers where line.hasPrefix(m) {
            let item = String(line.dropFirst(m.count)).trimmingCharacters(in: .whitespaces)
            return item.isEmpty ? nil : item
        }
        return nil
    }

    /// `12. text` or `3) text` -> text (the view numbers items itself, in order).
    private static func orderedItem(_ line: String) -> String? {
        var digits = ""
        var rest = Substring(line)
        while let f = rest.first, f.isNumber { digits.append(f); rest = rest.dropFirst() }
        guard !digits.isEmpty, digits.count <= 3, let mark = rest.first, mark == "." || mark == ")" else { return nil }
        rest = rest.dropFirst()
        guard rest.hasPrefix(" ") else { return nil }
        let item = rest.trimmingCharacters(in: .whitespaces)
        return item.isEmpty ? nil : item
    }
}

/// The skill document behind a recipe: exactly what `scripts/build-skills.mjs` exports
/// to `skills/<id>/SKILL.md` (frontmatter + title, intro, Inputs, Steps, Pitfalls), so the
/// app shows - and shares - the same file other agents load from disk.
enum SkillDocument {
    struct Arg: Equatable {
        let name: String
        let description: String
        let required: Bool
    }

    /// Per-catalog copy, verbatim from scripts/build-skills.mjs.
    struct Catalog: Equatable {
        let intro: String
        let server: String
        let source: String
    }

    static let appStoreCatalog = Catalog(
        intro: "Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.",
        server: "appstore-connect-mcp", source: "appstore-connect-mcp")
    static let googlePlayCatalog = Catalog(
        intro: "Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).",
        server: "play-mcp", source: "google-play-mcp")
    static let microsoftStoreCatalog = Catalog(
        intro: "Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).",
        server: "msstore-mcp", source: "appstore-connect-mcp")

    /// The complete SKILL.md file, loadable by any Agent Skill loader.
    static func document(id: String, title: String, description: String, args: [Arg], steps: [String], pitfalls: [String], catalog: Catalog) -> String {
        let frontMatter = [
            "---",
            "name: \(id)",
            "description: \(jsonString(description))",
            "license: \"MIT\"",
            "compatibility: \"Requires the \(catalog.server) MCP server (search_apis, get_tool_details, call_api).\"",
            "metadata:",
            "  source: \"\(catalog.source)\"",
            "---",
        ]
        return frontMatter.joined(separator: "\n") + "\n" + body(title: title, args: args, steps: steps, pitfalls: pitfalls, intro: catalog.intro)
    }

    /// The document without frontmatter - what the app renders.
    static func body(title: String, args: [Arg], steps: [String], pitfalls: [String], intro: String) -> String {
        var out = ["# \(title)", "", intro, ""]
        if !args.isEmpty {
            out += ["## Inputs", ""]
            out += args.map { "- `\($0.name)` (\($0.required ? "required" : "optional")): \($0.description)" }
            out += [""]
        }
        out += ["## Steps", ""]
        out += steps.map(placeholder)
        out += [""]
        if !pitfalls.isEmpty {
            out += ["## Pitfalls", ""]
            // The build script substitutes placeholders in steps only; pitfalls keep `{{arg}}`.
            out += pitfalls.map { "- " + $0 }
            out += [""]
        }
        return out.joined(separator: "\n")
    }

    /// `{{arg}}` -> `<arg>`, the way the build script writes SKILL.md (the prompt
    /// renderer substitutes real values instead).
    static func placeholder(_ text: String) -> String {
        text.replacingOccurrences(of: "\\{\\{(\\w+)\\}\\}", with: "<$1>", options: .regularExpression)
    }

    /// `JSON.stringify` semantics (no `/` escaping), as the build script uses it.
    private static func jsonString(_ text: String) -> String {
        if let data = try? JSONSerialization.data(withJSONObject: text, options: [.fragmentsAllowed, .withoutEscapingSlashes]),
           let s = String(data: data, encoding: .utf8) {
            return s
        }
        return "\"" + text.replacingOccurrences(of: "\"", with: "\\\"") + "\""
    }

    /// Name of the file offered on Share: AirDrop to a Mac lands under this name.
    static func fileName(id: String) -> String { "\(id)-SKILL.md" }
}
