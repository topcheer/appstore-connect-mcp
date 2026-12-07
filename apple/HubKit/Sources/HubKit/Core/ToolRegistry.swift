import Foundation

/// Identifier of the MCP server entry ASC Hub writes into every client.
/// Same name as the npm package's server so a user never ends up with two.
let ascServerID = "appstore-connect"

/// The MCP servers the hub family registers in client configs: ASC Hub writes the
/// App Store Connect one, Play Console Hub the Google Play one, MS Store Hub the
/// Microsoft Store one (R-MAC-1: one entry per enabled store, in the same config file).
enum McpServer: String, CaseIterable {
    case appStoreConnect = "appstore-connect"
    case googlePlay = "google-play"
    case microsoftStore = "microsoft-store"

    /// Key of the entry in the client's `mcpServers` table (same as the npm package).
    var serverID: String { rawValue }

    /// Bundled helper binary (`asc-mcp` / `play-mcp` / `msstore-mcp`).
    var helperName: String {
        switch self {
        case .googlePlay: return "play-mcp"
        case .microsoftStore: return "msstore-mcp"
        case .appStoreConnect: return "asc-mcp"
        }
    }

    var displayName: String {
        switch self {
        case .googlePlay: return "Google Play"
        case .microsoftStore: return "Microsoft Store"
        case .appStoreConnect: return "App Store Connect"
        }
    }

    /// The Mac app that registers this server.
    var hubName: String {
        switch self {
        case .googlePlay: return "Play Console Hub"
        case .microsoftStore: return "MS Store Hub"
        case .appStoreConnect: return "ASC Hub"
        }
    }

    /// What the key editor asks for.
    var credentialsLabel: String {
        switch self {
        case .googlePlay: return "Google Play service account"
        case .microsoftStore: return "Microsoft Store app credentials"
        case .appStoreConnect: return "App Store Connect key"
        }
    }
}

enum ToolKind {
    case cli
    case app
}

enum ConfigFormat {
    /// `{"mcpServers": {"<id>": {"type":"stdio","command":"…","args":[]}}}` — Claude Code,
    /// Claude Desktop, Cursor, Windsurf, Kiro, Gemini CLI, Copilot CLI.
    case jsonMcpServers
    /// VS Code user `mcp.json`: `{"servers": {"<id>": {…}}}`.
    case jsonServers
    /// OpenCode `opencode.json`: `{"mcp": {"<id>": {"type":"local","command":["…"],"enabled":true}}}`.
    case jsonMcp
    /// Codex `config.toml`: `[mcp_servers.<id>]` + `command = "…"`.
    case tomlMcpServers
    /// ggcode `mcp_servers.yaml`: a top-level list of `{name, type, command, args}`.
    case yamlListEntries
}

struct Tool: Identifiable, Hashable {
    let id: String
    let name: String
    let monogram: String
    let kind: ToolKind
    /// App bundles (relative to `/` or `~`) whose presence means "installed".
    let appBundles: [String]
    /// Executable names looked up on PATH.
    let cliNames: [String]
    /// Paths (relative to `~`) whose existence means "installed".
    let markers: [String]
    /// Config file, relative to `~`.
    let configPath: String
    let format: ConfigFormat
}

enum ToolRegistry {
    /// Verified against a real developer Mac on 2026-12-02 (see docs/macos-design.md §6).
    static let all: [Tool] = [
        Tool(id: "claude-code", name: "Claude Code", monogram: "CL", kind: .cli,
             appBundles: [], cliNames: ["claude"],
             markers: [".claude.json"],
             configPath: ".claude.json", format: .jsonMcpServers),
        Tool(id: "claude-desktop", name: "Claude Desktop", monogram: "CD", kind: .app,
             appBundles: ["Claude.app"], cliNames: [],
             markers: ["Library/Application Support/Claude"],
             configPath: "Library/Application Support/Claude/claude_desktop_config.json", format: .jsonMcpServers),
        Tool(id: "codex", name: "Codex CLI", monogram: "Cx", kind: .cli,
             appBundles: [], cliNames: ["codex"],
             markers: [".codex"],
             configPath: ".codex/config.toml", format: .tomlMcpServers),
        Tool(id: "cursor", name: "Cursor", monogram: "Cu", kind: .app,
             appBundles: ["Cursor.app"], cliNames: ["cursor-agent"],
             markers: [".cursor"],
             configPath: ".cursor/mcp.json", format: .jsonMcpServers),
        Tool(id: "vscode", name: "VS Code · Copilot", monogram: "VS", kind: .app,
             appBundles: ["Visual Studio Code.app"], cliNames: ["code"],
             markers: [".vscode"],
             configPath: "Library/Application Support/Code/User/mcp.json", format: .jsonServers),
        Tool(id: "windsurf", name: "Windsurf", monogram: "Wi", kind: .app,
             appBundles: ["Windsurf.app"], cliNames: [],
             markers: [".codeium/windsurf"],
             configPath: ".codeium/windsurf/mcp_config.json", format: .jsonMcpServers),
        Tool(id: "kiro", name: "Kiro", monogram: "Ki", kind: .cli,
             appBundles: ["Kiro.app"], cliNames: ["kiro-cli"],
             markers: [".kiro"],
             configPath: ".kiro/settings/mcp.json", format: .jsonMcpServers),
        Tool(id: "gemini", name: "Gemini CLI", monogram: "Ge", kind: .cli,
             appBundles: [], cliNames: ["gemini"],
             markers: [".gemini"],
             configPath: ".gemini/settings.json", format: .jsonMcpServers),
        Tool(id: "opencode", name: "OpenCode", monogram: "OC", kind: .cli,
             appBundles: [], cliNames: ["opencode"],
             markers: [".config/opencode"],
             configPath: ".config/opencode/opencode.json", format: .jsonMcp),
        Tool(id: "copilot-cli", name: "GitHub Copilot CLI", monogram: "Co", kind: .cli,
             appBundles: [], cliNames: ["copilot"],
             markers: [".config/github-copilot"],
             configPath: ".config/github-copilot/mcp-config.json", format: .jsonMcpServers),
        Tool(id: "ggcode", name: "ggcode", monogram: "gg", kind: .cli,
             appBundles: [], cliNames: ["ggcode"],
             markers: [".ggcode"],
             configPath: ".ggcode/mcp_servers.yaml", format: .yamlListEntries),
    ]

    static func tool(id: String) -> Tool? {
        all.first { $0.id == id }
    }

    static func containerKey(_ format: ConfigFormat) -> String {
        switch format {
        case .jsonMcpServers: return "mcpServers"
        case .jsonServers: return "servers"
        case .jsonMcp: return "mcp"
        case .tomlMcpServers, .yamlListEntries: return ""
        }
    }
}
