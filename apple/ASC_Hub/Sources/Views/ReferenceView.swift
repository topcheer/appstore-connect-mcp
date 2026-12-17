import SwiftUI

struct ReferenceView: View {
    @EnvironmentObject var model: AppModel
    @State private var query = ""
    @State private var results = SearchResults(total: 0, results: [], recipes: [])
    @State private var recipes: [RecipeSummary] = []
    @State private var searching = false
    @State private var task: Task<Void, Never>?
    @State private var stats: Rust.JSON = [:]

    /// Live catalog sizes from the core: the copy never hard-codes a count that
    /// the monthly Google Play catalog refresh would make stale.
    private var operationCount: Int { stats["operations"] as? Int ?? 0 }
    private var recipeCount: Int { stats["recipes"] as? Int ?? 0 }

    var body: some View {
        NavigationStack {
            List {
                if !query.isEmpty {
                    if !results.recipes.isEmpty {
                        Section("Skills") {
                            ForEach(results.recipes) { r in
                                NavigationLink(value: r.id) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(r.title).font(.subheadline.weight(.semibold))
                                        Text(r.description).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                                    }
                                }
                            }
                        }
                    }
                    Section("\(results.total) operations") {
                        ForEach(results.results) { op in
                            NavigationLink(value: op.name) {
                                VStack(alignment: .leading, spacing: 3) {
                                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                                        MethodBadge(method: op.method)
                                        // Operation ids are long (`inAppPurchaseLocalizations_createInstance`);
                                        // shrink to fit on one line so distinct ids stay distinguishable.
                                        Text(op.name)
                                            .font(Theme.mono).font(.callout)
                                            .lineLimit(1).minimumScaleFactor(0.6).allowsTightening(true)
                                    }
                                    Text(op.summary).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                                    Text(op.path).font(.caption2).foregroundStyle(.tertiary).lineLimit(1).truncationMode(.middle)
                                }
                            }
                        }
                    }
                    if results.total == 0 && results.recipes.isEmpty && !searching {
                        Text("No match. Try fewer keywords (1–3 words) or an operation id.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                } else {
                    Section {
                        ForEach(recipes) { r in
                            NavigationLink(value: r.id) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(r.title).font(.subheadline.weight(.semibold))
                                    Text(r.description).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                                    Text("\(r.stepCount) steps").font(.caption2).foregroundStyle(.tertiary)
                                }
                            }
                        }
                    } header: {
                        Text("Skills").coachAnchor("reference.skills")
                    } footer: {
                        Text("The server’s task recipes as Agent Skill documents: steps and pitfalls verified against the live API. Open one to read it rendered, or switch to Markdown to copy the file.")
                    }
                    Section {
                        Text("\(operationCount.formatted()) \(model.store.apiName) operations · \(recipeCount) live-tested skills. Search by task (\(model.store == .googlePlay ? "“upload build”, “staged rollout”" : model.store == .microsoftStore ? "“submit app”, “gradual rollout”" : "“upload build”, “create iap”")) or by operation id.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle("Reference")
            .navigationBarTitleDisplayMode(.inline)
            .task {
                stats = await Task.detached(priority: .userInitiated) { Rust.catalogStats() }.value
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: operationCount > 0 ? "Search \(operationCount.formatted()) operations by task or id" : "Search operations by task or id")
            // Single-parameter form: the two-parameter closure is iOS 17+.
            .onChange(of: query) { q in
                task?.cancel()
                let trimmed = q.trimmingCharacters(in: .whitespaces)
                guard !trimmed.isEmpty else { results = SearchResults(total: 0, results: [], recipes: []); return }
                task = Task {
                    try? await Task.sleep(for: .milliseconds(120))
                    guard !Task.isCancelled else { return }
                    searching = true
                    let raw = await Task.detached(priority: .userInitiated) { Rust.search(trimmed, limit: 40) }.value
                    let parsed = Rust.decode(SearchResults.self, from: raw)
                    if !Task.isCancelled, let parsed {
                        withAnimation(.easeOut(duration: 0.15)) { results = parsed }
                    }
                    searching = false
                }
            }
            .navigationDestination(for: String.self) { id in
                if recipes.contains(where: { $0.id == id }) || results.recipes.contains(where: { $0.id == id }) {
                    RecipeDetailView(id: id)
                } else {
                    OperationDetailView(id: id)
                }
            }
            .task {
                let r = await Task.detached(priority: .userInitiated) { Rust.recipes() }.value
                recipes = Rust.decodeArray(RecipeSummary.self, from: r["recipes"])
            }
        }
    }
}

struct MethodBadge: View {
    let method: String
    var color: Color {
        switch method {
        case "GET": return Theme.success
        case "POST": return Theme.accent
        case "PATCH": return Theme.warning
        case "DELETE": return Theme.failure
        default: return .secondary
        }
    }
    var body: some View {
        Text(method)
            .font(.caption2.weight(.bold)).font(.system(.caption2, design: .monospaced))
            .foregroundStyle(color)
            .frame(width: 48)
    }
}

struct OperationDetailView: View {
    let id: String
    @EnvironmentObject var model: AppModel
    @State private var info: [String: Any]?
    @State private var tryIt = false
    @State private var showParams = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if let info {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 8) {
                            MethodBadge(method: info["method"] as? String ?? "")
                            Text(id).font(Theme.mono).font(.headline)
                        }
                        Text(info["summary"] as? String ?? "").font(.subheadline).foregroundStyle(.secondary)
                        Text(info["path"] as? String ?? "").font(Theme.mono).font(.footnote).foregroundStyle(.secondary)
                    }
                    // Code first: that is what people come for. Parameters and
                    // examples follow in a disclosure group.
                    CodePanel(targetId: id, fileStem: id)
                    Button { tryIt = true } label: { Label("Try it against your account", systemImage: "play.fill").frame(maxWidth: .infinity) }
                        .buttonStyle(.borderedProminent)
                    if let recipes = info["recipes"] as? [[String: Any]], !recipes.isEmpty {
                        Text("Used by recipes").font(.subheadline.weight(.semibold))
                        ForEach(Array(recipes.enumerated()), id: \.offset) { _, r in
                            NavigationLink(r["title"] as? String ?? "") {
                                RecipeDetailView(id: r["id"] as? String ?? "")
                            }.font(.subheadline)
                        }
                    }
                    DisclosureGroup(isExpanded: $showParams) {
                        VStack(alignment: .leading, spacing: 14) {
                            paramSection("Path parameters", info["pathParams"])
                            paramSection("Query parameters", info["queryParams"])
                            if let body = info["bodySchema"], !(body is NSNull) {
                                Text("Request body").font(.subheadline.weight(.semibold))
                                Text(jsonString(body)).font(Theme.mono).font(.caption).textSelection(.enabled)
                            }
                            if let example = info["example"] {
                                Text("Example arguments").font(.subheadline.weight(.semibold))
                                Text(jsonString(example)).font(Theme.mono).font(.caption).textSelection(.enabled)
                            }
                        }
                        .padding(.top, 6)
                    } label: {
                        Text("Parameters & example").font(.subheadline.weight(.semibold))
                    }
                } else {
                    ProgressView().padding(.top, 40)
                }
            }
            .padding()
        }
        .background(Theme.background.ignoresSafeArea())
        .navigationTitle(id)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            let r = await Task.detached(priority: .userInitiated) { Rust.operation(id) }.value
            info = r
        }
        .sheet(isPresented: $tryIt) { TryItSheet(operationId: id, example: info?["example"]) }
    }

    @ViewBuilder
    private func paramSection(_ title: String, _ params: Any?) -> some View {
        if let list = params as? [[String: Any]], !list.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text(title).font(.subheadline.weight(.semibold))
                ForEach(Array(list.enumerated()), id: \.offset) { _, p in
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            Text(p["name"] as? String ?? "").font(Theme.mono).font(.caption)
                            if p["required"] as? Bool == true { Pill(text: "required", color: Theme.warning) }
                            if let t = p["type"] as? String { Text(t).font(.caption2).foregroundStyle(.secondary) }
                        }
                        Text(p["description"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
    }
}

struct RecipeDetailView: View {
    let id: String
    var initialArgs: [String: String] = [:]
    @EnvironmentObject var model: AppModel
    @State private var data: [String: Any]?
    @State private var args: [String: String]
    /// false = rendered document, true = the Markdown source itself.
    @State private var skillSource = false
    @State private var skillFile: URL?

    init(id: String, initialArgs: [String: String] = [:]) {
        self.id = id
        self.initialArgs = initialArgs
        _args = State(initialValue: initialArgs)
    }

    private var recipe: [String: Any]? { data?["recipe"] as? [String: Any] }
    private var steps: [String] { data?["steps"] as? [String] ?? [] }
    private var pitfalls: [String] { data?["pitfalls"] as? [String] ?? [] }
    private var skillArgs: [SkillDocument.Arg] {
        (recipe?["args"] as? [[String: Any]] ?? []).map {
            SkillDocument.Arg(name: $0["name"] as? String ?? "", description: $0["description"] as? String ?? "", required: $0["required"] as? Bool == true)
        }
    }

    private var catalog: SkillDocument.Catalog { SkillDocument.catalog(for: model.store) }

    /// The skill body - what `skills/<id>/SKILL.md` contains after its frontmatter.
    private var skillMarkdown: String {
        SkillDocument.body(title: recipe?["title"] as? String ?? id, args: skillArgs, steps: steps, pitfalls: pitfalls, intro: catalog.intro)
    }

    /// The complete SKILL.md (frontmatter included) for copying and sharing.
    private var skillFileText: String {
        SkillDocument.document(
            id: id,
            title: recipe?["title"] as? String ?? id,
            description: recipe?["description"] as? String ?? "",
            args: skillArgs, steps: steps, pitfalls: pitfalls, catalog: catalog)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if data != nil {
                    Text(recipe?["title"] as? String ?? id).font(.title3.weight(.bold))
                    Text(recipe?["description"] as? String ?? "").font(.subheadline).foregroundStyle(.secondary)

                    // The skill document comes first: this screen is the knowledge base.
                    // Code and arguments follow for people who want to run the task.
                    HStack {
                        Text("Skill").font(.subheadline.weight(.semibold))
                        Spacer()
                        Picker("Skill view", selection: $skillSource) {
                            Text("Rendered").tag(false)
                            Text("Markdown").tag(true)
                        }
                        .pickerStyle(.segmented).frame(width: 190)
                    }
                    if skillSource {
                        Text(skillMarkdown)
                            .font(.system(.caption, design: .monospaced))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(10)
                            .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 10))
                    } else {
                        MarkdownText(skillMarkdown, hidingHeading: recipe?["title"] as? String ?? id)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(12)
                            .background(Theme.card, in: RoundedRectangle(cornerRadius: 12))
                    }
                    HStack(spacing: 8) {
                        Menu {
                            Button { copyToClipboard(skillFileText); model.showToast("Copied SKILL.md") } label: {
                                Label("Copy SKILL.md", systemImage: "doc.on.doc")
                            }
                            if let rendered = data?["rendered"] as? String {
                                Button { copyToClipboard(rendered); model.showToast("Copied prompt") } label: {
                                    Label("Copy prompt with your arguments", systemImage: "doc.plaintext")
                                }
                            }
                        } label: { Image(systemName: "ellipsis.circle") }
                        .disabled(skillMarkdown.isEmpty)
                        ShareLink(item: skillFile ?? URL(fileURLWithPath: "/"), preview: SharePreview(SkillDocument.fileName(id: id))) {
                            Label("Share", systemImage: "square.and.arrow.up")
                        }
                        Spacer()
                        Text("\(steps.count) steps · \(pitfalls.count) pitfalls").font(.caption2).foregroundStyle(.secondary)
                    }

                    if let recipeArgs = recipe?["args"] as? [[String: Any]], !recipeArgs.isEmpty {
                        Text("Arguments").font(.subheadline.weight(.semibold)).padding(.top, 4)
                        ForEach(Array(recipeArgs.enumerated()), id: \.offset) { _, a in
                            let name = a["name"] as? String ?? ""
                            VStack(alignment: .leading, spacing: 2) {
                                Text(name + ((a["required"] as? Bool == true) ? " · required" : "")).font(Theme.mono).font(.caption)
                                TextField(a["description"] as? String ?? "", text: Binding(get: { args[name] ?? "" }, set: { args[name] = $0 }))
                                    .textFieldStyle(.roundedBorder).font(Theme.mono).font(.caption)
                            }
                        }
                    }
                    Text("Code").font(.subheadline.weight(.semibold)).padding(.top, 4)
                    CodePanel(targetId: id, args: args, fileStem: id)
                } else { ProgressView().padding(.top, 40) }
            }
            .padding()
        }
        .background(Theme.background.ignoresSafeArea())
        .navigationTitle(recipe?["title"] as? String ?? id)
        .navigationBarTitleDisplayMode(.inline)
        .task(id: "\(id)|\(args.hashValue)") {
            let r = await Task.detached(priority: .userInitiated) { Rust.recipe(id, args: args) }.value
            data = r
            let markdown = skillFileText, name = SkillDocument.fileName(id: id)
            skillFile = await Task.detached(priority: .utility) { Self.write(markdown, fileName: name) }.value
        }
    }

    /// Share as a real file so AirDrop to a Mac lands as `<id>-SKILL.md`.
    private static func write(_ markdown: String, fileName: String) -> URL? {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(fileName)
        do {
            try Data(markdown.utf8).write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }
}

extension SkillDocument {
    /// The catalog this build serves (scripts/build-skills.mjs writes one SKILL.md
    /// format for all three).
    static func catalog(for store: Store) -> Catalog {
        switch store {
        case .appStoreConnect: return appStoreCatalog
        case .googlePlay: return googlePlayCatalog
        case .microsoftStore: return microsoftStoreCatalog
        }
    }
}

struct TryItSheet: View {
    let operationId: String
    let example: Any?
    @Environment(\.dismiss) var dismiss
    @EnvironmentObject var model: AppModel
    @State private var text = ""
    @State private var running = false
    @State private var result: String?
    @State private var isError = false

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                Text(operationId).font(Theme.mono).font(.headline)
                Text("Arguments (JSON)").font(.caption).foregroundStyle(.secondary)
                TextEditor(text: $text)
                    .font(Theme.mono).font(.caption)
                    .frame(minHeight: 140)
                    .scrollContentBackground(.hidden)
                    .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 10))
                Button {
                    running = true
                    let args = parseArguments(text)
                    Task {
                        let r = await Task.detached(priority: .userInitiated) { Rust.callOperation(operationId, arguments: args) }.value
                        isError = (r["isError"] as? Bool) ?? false
                        result = (r["text"] as? String) ?? jsonString(r)
                        running = false
                    }
                } label: {
                    if running { ProgressView().frame(maxWidth: .infinity) } else { Label("Run", systemImage: "play.fill").frame(maxWidth: .infinity) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(running)
                if let result {
                    ScrollView {
                        Text(prettyJSON(result))
                            .font(Theme.mono).font(.caption)
                            .foregroundStyle(isError ? Theme.failure : .primary)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                if !model.credentials.present && !model.demo {
                    Text("No key on this iPhone — add one in Settings or enable Demo mode to run calls.")
                        .font(.caption).foregroundStyle(Theme.warning)
                }
            }
            .padding()
            .navigationTitle("Try it")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            .onAppear { text = jsonString(example ?? [String: Any]()) }
        }
    }
}
