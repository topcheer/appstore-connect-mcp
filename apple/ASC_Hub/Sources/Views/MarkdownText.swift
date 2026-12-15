import SwiftUI

/// Markdown rendered with native SwiftUI text: headings, paragraphs, bullet and
/// numbered lists, fenced code. Inline `code` uses the mono font on a tinted
/// background, **bold** / *italic* and links come from Foundation's Markdown
/// parser; links open in Safari. No web view, so it works offline and in the
/// same style as the rest of the app. Tables are not supported (skills have none).
struct MarkdownText: View {
    private let blocks: [MarkdownBlock]

    /// `hidingHeading`: the screen already shows the document's title, so the
    /// renderer drops a leading H1 with that text (the file itself keeps it).
    init(_ markdown: String, hidingHeading: String? = nil) {
        var parsed = MarkdownParser.parse(markdown)
        if let hidingHeading, let first = parsed.first,
           case MarkdownBlock.heading(level: 1, text: hidingHeading) = first {
            parsed.removeFirst()
        }
        blocks = parsed
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                MarkdownBlockView(block: block)
            }
        }
    }
}

private struct MarkdownBlockView: View {
    let block: MarkdownBlock

    var body: some View {
        switch block {
        case .heading(let level, let text):
            Text(MarkdownText.inline(text))
                .font(level <= 1 ? .title3.weight(.bold) : level == 2 ? .headline : .subheadline.weight(.semibold))
                .padding(.top, 4)
                .textSelection(.enabled)
        case .paragraph(let text):
            Text(MarkdownText.inline(text))
                .font(.subheadline)
                .textSelection(.enabled)
        case .bullets(let items):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("•").font(.subheadline.weight(.bold)).foregroundStyle(Theme.accent)
                        Text(MarkdownText.inline(item)).font(.subheadline).textSelection(.enabled)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
        case .ordered(let items):
            VStack(alignment: .leading, spacing: 8) {
                ForEach(Array(items.enumerated()), id: \.offset) { i, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("\(i + 1).")
                            .font(.subheadline.weight(.bold)).monospacedDigit()
                            .foregroundStyle(Theme.accent)
                        Text(MarkdownText.inline(item)).font(.subheadline).textSelection(.enabled)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
        case .code(let code):
            // Same look as CodePanel's snippet box; long lines scroll sideways.
            ScrollView(.horizontal, showsIndicators: false) {
                Text(code)
                    .font(Theme.mono).font(.caption)
                    .textSelection(.enabled)
                    .padding(10)
            }
            .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 10))
        case .rule:
            Divider()
        }
    }
}

extension MarkdownText {
    /// Inline Markdown -> AttributedString for `Text`. `code` runs get the mono font
    /// on a tinted background; `<` and `>` are escaped first so placeholders such as
    /// `<bundle id>` are not mistaken for HTML tags by the Markdown parser.
    static func inline(_ text: String) -> AttributedString {
        let escaped = text
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        var attr = (try? AttributedString(markdown: escaped, options: options)) ?? AttributedString(text)
        let codeRanges = attr.runs
            .filter { $0.inlinePresentationIntent?.contains(.code) == true }
            .map(\.range)
        for range in codeRanges {
            attr[range].font = Font.system(.subheadline, design: .monospaced)
            attr[range].backgroundColor = Theme.accent.opacity(0.14)
        }
        return attr
    }
}
