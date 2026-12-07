import SwiftUI

/// Code tabs (Swift / TypeScript / cURL / Python) with Copy and AirDrop-ready
/// Share. Snippets come from the Rust codegen; the client helper is included
/// on Share so the receiver has a runnable project.
struct CodePanel: View {
    /// Operation id or recipe id.
    let targetId: String
    var args: [String: String] = [:]
    /// Suggested file stem, e.g. the operation name.
    var fileStem: String = "asc"
    @AppStorage("asc-hub.code-lang") private var langRaw = "swift"
    @AppStorage("asc-hub.insert-ids") private var insertIds = false
    @EnvironmentObject var model: AppModel
    @State private var code: String?
    @State private var helper: String?
    @State private var loading = false
    @State private var task: Task<Void, Never>?

    private var lang: CodeLang { CodeLang(rawValue: langRaw) ?? .swift }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Picker("Language", selection: $langRaw) {
                    ForEach(CodeLang.allCases) { l in Text(l.rawValue).tag(l.rawValue) }
                }
                .pickerStyle(.segmented)
                Menu {
                    Toggle("Insert my app ids", isOn: $insertIds)
                    Button { copy(includeHelper: false) } label: { Label("Copy snippet", systemImage: "doc.on.doc") }
                    Button { copy(includeHelper: true) } label: { Label("Copy with client helper", systemImage: "doc.on.doc.fill") }
                } label: { Image(systemName: "ellipsis.circle") }
            }
            if insertIds, let app = model.selectedApp {
                Text("Placeholders use \(app.name) (\(app.id))")
                    .font(.caption2).foregroundStyle(.secondary)
            }
            if let code {
                // Wrapped, not horizontally scrolled: a phone screen is narrow and
                // every line should be readable at a glance.
                Text(code)
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 10))
                HStack {
                    Button { copy(includeHelper: false) } label: { Label("Copy", systemImage: "doc.on.doc") }
                        .buttonStyle(.borderedProminent).controlSize(.small)
                    ShareLink(item: shareURL ?? URL(fileURLWithPath: "/"), preview: SharePreview("\(fileStem).\(lang.ext)")) {
                        Label("Share", systemImage: "square.and.arrow.up")
                    }
                    .buttonStyle(.bordered).controlSize(.small)
                    Spacer()
                    Text(helper == nil ? "snippet" : "snippet + \(helperName)").font(.caption2).foregroundStyle(.secondary)
                }
            } else {
                HStack { ProgressView(); Text("Generating…").font(.caption).foregroundStyle(.secondary) }
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 12)
            }
        }
        .task(id: "\(langRaw)|\(targetId)|\(insertIds)|\(model.selectedApp?.id ?? "")") { await load() }
    }

    /// Mirrors the core's `helper_for` table (rust/src/codegen.rs) so the label is
    /// right for the store this build serves; the core returns the same name.
    private var helperName: String {
        switch (model.store, lang) {
        case (.googlePlay, .swift): return "GoogleJWT.swift"
        case (.googlePlay, .typescript): return "gplay.ts"
        case (.googlePlay, .curl): return "gplay-token.sh"
        case (.googlePlay, .python): return "gplay.py"
        case (.microsoftStore, .swift): return "MSStoreAuth.swift"
        case (.microsoftStore, .typescript): return "msstore.ts"
        case (.microsoftStore, .curl): return "msstore-token.sh"
        case (.microsoftStore, .python): return "msstore.py"
        case (_, .swift): return "ASCClient.swift"
        case (_, .typescript): return "asc.ts"
        case (_, .curl): return "asc-jwt.sh"
        case (_, .python): return "asc.py"
        }
    }

    private func ids() -> [String: String] {
        guard insertIds, let app = model.selectedApp else { return [:] }
        // Google Play recipes name the argument `package`; Apple's pickers use `id`/`app_id`;
        // the Store's paths take `applicationId`.
        var m: [String: String] = ["id": app.id, "app_id": app.id, "appId": app.id, "applicationId": app.id, "package": app.id, "packageName": app.id]
        // Only ids the user has picked; version/build ids stay as placeholders.
        _ = m.removeValue(forKey: "version_id")
        return m
    }

    private func load() async {
        loading = true
        let l = lang, id = targetId, a = args, m = ids()
        let r = await Task.detached(priority: .userInitiated) {
            Rust.codegen(lang: l.apiName, id: id, args: a, ids: m, helper: true)
        }.value
        if let c = r["code"] as? String {
            code = c
            helper = r["helper"] as? String
        } else {
            code = (r["error"] as? String) ?? "Failed to generate code"
            helper = nil
        }
        loading = false
    }

    private func copy(includeHelper: Bool) {
        guard let code else { return }
        copyToClipboard(includeHelper ? ((helper ?? "") + "\n\n" + code) : code)
        model.showToast(includeHelper ? "Copied snippet + helper" : "Copied")
    }

    /// Share as a real file so AirDrop to a Mac lands as `name.ext`.
    private var shareURL: URL? {
        guard let code else { return nil }
        let text = (helper ?? "") + "\n\n" + code
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(fileStem)-with-helper.\(lang.ext)")
        do {
            try Data(text.utf8).write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }
}
