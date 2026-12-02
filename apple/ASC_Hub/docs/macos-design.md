# ASC Hub for Mac — design

Status: v1 design, 2026-12-02. Companion to `docs/mobile-app-design.md` (iOS).
Goal: a Mac App Store version of ASC Hub that **detects the agentic CLIs and IDEs
installed on this Mac and registers itself as their MCP server with one click**,
shares the iOS app's Bundle ID (universal purchase, $1.99 once for both), and is
as close to zero-UI as the sandbox allows.

---

## 1. Product statement

> ASC Hub puts your App Store Connect key and the full App Store Connect API
> (1,216 operations, recipes, code generation) into every AI agent on your Mac.
> Open it once, flip the switches, done. It lives in the menu bar.

Three user-facing promises, in priority order:

1. **Detected, not configured.** Launch the app and it already knows which of
   Claude Code, Claude Desktop, Codex, Cursor, VS Code / Copilot, Windsurf, Kiro,
   Gemini CLI, OpenCode, Copilot CLI and ggcode are installed here.
2. **One consent, then switches.** A single system dialog grants access to the
   home folder; every tool is then a toggle. Toggling on writes that tool's MCP
   config (merge, never overwrite, timestamped backup first). Toggling off
   removes exactly our entry.
3. **Nothing else to learn.** No server to run, no port, no token to paste into
   five apps, no Node requirement: the MCP server is bundled in the app.

## 2. Why a Mac app at all

The npm package already works with every client, so the Mac app must remove the
remaining friction, which is all onboarding: finding the config file of each
tool, getting the JSON/TOML syntax right, repeating it for every tool, keeping
the `.p8` somewhere sane, and redoing it on a new machine. The iOS app proved
the "hub that owns the key" model (pairing, demo mode, reference, activity). The
Mac app is the same hub applied to the machine where the agents actually run.

## 3. Non-goals (v1)

- No HTTP/LAN transport on Mac (the iOS app owns the "pair your phone" story).
  Every client talks to the bundled stdio server directly. HTTP can be added
  later as a per-tool "Remote" option without changing the UI.
- No editor UI for tools we do not know (undetected tools can still be registered
  from "Show all tools"; unknown tools get "Copy config" only).
- No automatic launch of the client apps after registration; we tell the user to
  restart them.
- No syncing credentials with the iPhone (iCloud Keychain) in v1; the key is
  entered once on the Mac.
- No Linux/Windows, no Homebrew cask, no Developer ID build. MAS only.

## 4. UX

### 4.1 Shape

- `LSUIElement = YES`: no Dock icon, no main window. A **menu bar extra**
  (`NSStatusItem` + `NSPopover`, AppKit-driven — see §5.1) is the whole UI.
- Registered as a login item on first run (`SMAppService.mainApp`), toggle in the
  popover footer.
- Icon states: `waveform` in accent colour when ready; `waveform.badge.exclamationmark`
  (orange) when no key; grey when nothing is registered.

### 4.2 First launch (one window, one scroll)

```
┌───────────────────────────────────────────────┐
│ ◉ ASC Hub                                     │
│ App Store Connect, inside every AI agent on   │
│ this Mac. Detected on your Mac:                │
│                                               │
│  AI tools                                     │
│  [CL] Claude Code            Installed     ●──│
│  [Cd] Claude Desktop         Installed     ●──│
│  [Cx] Codex CLI              Installed     ●──│
│  [VS] VS Code · Copilot      Installed     ──○│
│  [K ] Kiro                   Installed     ●──│
│  [G ] Gemini CLI             Not found         │
│                                               │
│  ● = will be registered. ASC Hub adds one     │
│  entry to each tool's MCP config and keeps a  │
│  backup of every file it touches.             │
│                                               │
│              [ Turn on in these tools ]       │
│  Already have a key on this Mac? Skip to key  │
└───────────────────────────────────────────────┘
```

Clicking the button:

1. If no home-folder access yet → **one** `NSOpenPanel` pre-pointed at `~`,
   message: *"ASC Hub needs access to your home folder to add itself to Claude
   Code, Cursor, Codex and the other tools above. It only edits their MCP
   configuration files and keeps a backup of each."* → **Allow**.
2. Register every switched-on tool (parallel, each independent; failures are
   per-row and do not block the others).
3. Replace the window with the **key step**:

```
┌───────────────────────────────────────────────┐
│ ◉ ASC Hub            ✓ Registered in 4 tools │
│                                               │
│  App Store Connect key                        │
│  Drop the .p8 file here, or [Choose file…]    │
│  Key ID        [ 8KNYUZ47F2           ]       │
│  Issuer ID     [ …                        ]    │
│  [ Check key ]   →  ✓ 12 apps · Guang Zhang  │
│                                               │
│  The key stays on this Mac (app container,    │
│  readable only by your account). ASC Hub      │
│  only ever sends it to api.appstoreconnect.   │
│  apple.com.                                   │
│                                               │
│  [ Done ]          I'll add the key later     │
└───────────────────────────────────────────────┘
```

4. **Done** closes the window and shows the popover once with a toast:
   *"Restart Claude Code, Codex, Kiro and Claude Desktop to load the server."*

Nothing else is required. The key step can be skipped; the MCP server then
answers every call with a short "no key configured — open ASC Hub in the menu
bar" error, so the user is never stuck.

### 4.3 Menu bar popover (≈ 360 × 520)

```
┌───────────────────────────────────────────────┐
│ ◉ ASC Hub                        Ready   ⌄    │
│ Server bundled · registered in 4 tools        │
├───────────────────────────────────────────────┤
│ AI TOOLS                              Show all│
│ [CL] Claude Code        Registered        ●──│
│ [Cd] Claude Desktop     Registered        ●──│
│ [Cx] Codex CLI          Registered        ●──│
│ [VS] VS Code · Copilot  Not registered    ──○│
│ [K ] Kiro               Registered        ●──│
│ [Cu] Cursor             Not found             │
├───────────────────────────────────────────────┤
│ APP STORE CONNECT                             │
│ Key 8KNYUZ47F2 · 12 apps · Team …       Change│
├───────────────────────────────────────────────┤
│ Start at login  ●        Copy config…   Quit  │
└───────────────────────────────────────────────┘
```

- Rows are the unit of interaction: toggle = register / unregister. Right-click
  or "…" → **Copy config**, **Show config file** (Finder), **Restore backup**.
- Status text under a row when something needs attention:
  - `Config is not valid JSON — fix it or restore the backup` (red)
  - `ASC Hub moved — repair` (the entry still points to the old path)
  - `Restart Claude Code to load` (shown until the tool is restarted; cleared
    on next launch)
- "Show all" reveals undetected tools dimmed so a user can pre-register a tool
  they plan to install (we create the directory and file).
- Keyboard: Space toggles the focused row; `⌘,` opens the key sheet; `⌘Q` quits.
- VoiceOver: every row is one element, label = "<tool>, registered / not
  registered", hint = "Toggles registration".

**Recent activity** (added 2026-12-03) sits between the header and the tool list:
the last three tool calls as `<operation> / <client> · GET · 200 · 310 ms · ✓ · 2m ago`,
plus **Show all** → an Activity window (time, client, operation, status; a
"Protocol events" toggle reveals initialize / tools/list). Protocol chatter is
hidden by default. Attribution comes from the `ASCHUB_CLIENT` marker (§7) and the
helper's `activity.jsonl` sink (§5.2). The popover re-reads the log every 2 s while
open; nothing is recorded when the marker is absent (rows show "Unknown client").

### 4.4 Minimalism rules

- No tabs, no navigation stack, no settings screen. Everything is in one
  popover and one sheet.
- No text field unless the user must type something Apple requires (Key ID,
  Issuer ID). Everything else is a file drop or a switch.
- No alerts that only say "OK". Errors are inline under the row and always come
  with the action that fixes them.
- The only system dialogs are the home-folder grant and the `.p8` chooser.

## 5. Architecture

```
ASC Hub.app                                   (bundle gg.ai.aschub, sandboxed)
├── Contents/MacOS/ASC Hub       SwiftUI menu-bar app, pure Swift, no Rust linked
├── Contents/Resources/asc-mcp   Rust MCP server (universal arm64+x86_64), stdio,
│                                sandboxed, same code-signing identifier as the app
│                                (sealed resource — see §8 for why not Contents/MacOS)
├── Contents/Resources/          Assets, PrivacyInfo.xcprivacy
└── Contents/Info.plist          LSUIElement, LSApplicationCategoryType, no document types

Client processes (Claude Code, Cursor, Codex, …) spawn asc-mcp per MCP config:
   { "appstore-connect": { "type": "stdio",
       "command": "/Applications/ASC Hub.app/Contents/Resources/asc-mcp" } }

asc-mcp reads credentials from
   ~/Library/Containers/gg.ai.aschub/Data/Library/Application Support/ASC Hub/credentials.json
   (0600; written by the app). Inside the sandbox $HOME is that container, so the
   default path is tried as $HOME/Library/Application Support/ASC Hub/… first and
   $HOME/Library/Containers/gg.ai.aschub/Data/Library/Application Support/ASC Hub/…
   second (works from a terminal too). Explicit overrides: CLI flags, env
   (APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _PRIVATE_KEY / _P8_FILE) or
   APP_STORE_CONNECT_CREDENTIALS_FILE.
```

Why the UI app does not link the Rust core: everything the UI needs from the
core is "verify this key against Apple" and that is exposed by the helper as
`asc-mcp --check` (prints `{"ok":true,"apps":N,"apps":[…]}` / exits 1). Keeping
the UI app pure Swift removes the xcframework macOS slice, one link step and a
class of symbol problems; the helper is the single binary that talks to Apple.

Why stdio and not a URL: stdio works when the UI app is not running, needs no
port, and is supported by every client. (Clients that prefer remote servers can
still be pointed at the helper through a wrapper in a later version.)

### 5.1 Components (Swift, `SourcesMac/`)

| Component | Responsibility |
|---|---|
| `ASC_HubMacApp` | `@main`; `AppDelegate` owns the `NSStatusItem` + `NSPopover` (the SwiftUI `MenuBarExtra(.window)` scene never showed a popover on macOS 27, so the popover is AppKit-driven), `Settings` scene, first-run window, `SMAppService` login item |
| `HubModel` (`@MainActor`, `ObservableObject`) | detected tools, registration state per tool, key state, grant state, repair; all edits go through `ConfigEditor` under the home grant |
| `ToolRegistry` | static `Tool` descriptors: id, display name, monogram, kind, detection signals, config file, config format |
| `Detector` | pure functions over `FileManager` metadata: app bundles, executables on PATH (POSIX mode bits — `isExecutableFile` is denied under the sandbox), config presence |
| `SandboxAccess` | Powerbox (`NSOpenPanel`) for `~`, security-scoped bookmark persistence, `withHomeAccess { }` |
| `ConfigEditor` | format-specific merge/remove with backup and verification: `jsonMcpServers`, `jsonServers`, `jsonMcp`, `tomlMcpServers`, `yamlListEntries`; restore; snippets |
| `CredentialStore` + `Helper` | write/read `credentials.json` (0600) in the container; `check()` spawns `asc-mcp --check` |
| `PopoverView`, `SetupView`, `KeyEditorForm`, `ToolRow` | the UI of §4 |

### 5.2 Rust changes (`rust/`)

- `main.rs`: credentials resolution order becomes
  1. CLI flags → 2. env (`ISSUER_ID`/`KEY_ID`/`PRIVATE_KEY`/`P8_FILE`) →
  3. `APP_STORE_CONNECT_CREDENTIALS_FILE` → 4. default hub file under the
  hub container (see §5). New `--check` prints verification JSON and exits.
- `build-macos.sh`: `cargo build --release --bin appstore-connect-mcp` for
  `aarch64-apple-darwin` + `x86_64-apple-darwin` through rustup (same reason as
  `build-ios.sh`), `lipo -create` → `apple/ASC_Hub/Prebuilt/asc-mcp` (git-ignored).
  The link step embeds `Config/asc-mcp-Info.plist` as `__TEXT,__info_plist`
  (`-Wl,-sectcreate`): a bare sandboxed executable needs it so libsystem_secinit
  can derive its container (without it the process aborts at sandbox init).
- No change to the iOS FFI or to the library crate.
- **Activity log** (2026-12-03): `Telemetry::with_sink(path)` (rust/src/telemetry.rs)
  appends every event as one JSON line to `activity.jsonl` next to the hub's
  credentials file (first candidate directory holding `credentials.json`, else the
  first existing one; override with `ASCHUB_ACTIVITY_FILE`). The file compacts to the
  last 300 lines past 1 MB. `main.rs` wires it for stdio only and calls
  `mcp::run_stdio_as(mcp, client_source)` so each event carries
  `source.client = $ASCHUB_CLIENT` (or `unknown`). Previews are capped at 2 KB and never
  contain authorization headers. Swift reads it with `ActivityStore.recent(limit:)`
  (`SourcesMac/Core/ActivityStore.swift`).

### 5.3 Xcode project (`project.yml`)

- Target `ASC_HubMac` (**macOS app**): sources `SourcesMac/**`, resources
  `ResourcesMac/**`. A post-build script (`scripts/embed-helper.sh`) copies the
  prebuilt universal helper into `Contents/Resources/`, signs it
  (`asc-mcp.entitlements`: sandbox + network client, **no** application-identifier,
  identifier `gg.ai.aschub`), signs Xcode 27's `*.debug.dylib`, re-seals the app
  and verifies. Entitlements `ASC_HubMac.entitlements` (sandbox, network client,
  user-selected read-write). `LSUIElement`, `LSApplicationCategoryType`,
  `ITSAppUsesNonExemptEncryption=false`, deployment target 13.0,
  `ENABLE_HARDENED_RUNTIME=YES`, no `com.apple.security.cs.*` relaxations.
- Signing: manual, with profiles created through the API by `scripts/profiles.mjs`
  (`dev` = `MAC_APP_DEVELOPMENT` for this Mac, `store` = `MAC_APP_STORE`), so no
  Xcode account is needed on the build machine. Profiles are installed to
  `~/Library/Developer/Xcode/UserData/Provisioning Profiles/`.
- Target `ASC_HubMacTests` (**unit test bundle**, hosted by the app): `ConfigEditor`,
  `ToolRegistry`, `Detector` with a fake home directory.
- Scheme `ASC_HubMac` (build + test), shared for CI; the iOS target is untouched.

## 6. Detection

A tool is *installed* when any of its signals is true. All signals are
`FileManager` metadata queries (`fileExists`, `isExecutableFile`), which the
sandbox allows without a grant; the home-folder grant is only needed to **write**.

| id | Display | Signals | Config file (under `~`) | Format / key |
|---|---|---|---|---|
| `claude-code` | Claude Code | `~/.claude.json`, executable `claude` | `.claude.json` | JSON · `mcpServers` |
| `claude-desktop` | Claude Desktop | `/Applications/Claude.app`, `~/Applications/Claude.app` | `Library/Application Support/Claude/claude_desktop_config.json` | JSON · `mcpServers` |
| `codex` | Codex CLI | `~/.codex/`, executable `codex` | `.codex/config.toml` | TOML · `[mcp_servers.appstore-connect]` |
| `cursor` | Cursor | `/Applications/Cursor.app`, `~/.cursor/`, executable `cursor-agent` | `.cursor/mcp.json` | JSON · `mcpServers` |
| `vscode` | VS Code · Copilot | `/Applications/Visual Studio Code.app`, `~/.vscode/` | `Library/Application Support/Code/User/mcp.json` | JSON · `servers` |
| `windsurf` | Windsurf | `/Applications/Windsurf.app`, `~/.codeium/windsurf/` | `.codeium/windsurf/mcp_config.json` | JSON · `mcpServers` |
| `kiro` | Kiro | `/Applications/Kiro.app`, `~/.kiro/`, executable `kiro-cli` | `.kiro/settings/mcp.json` | JSON · `mcpServers` |
| `gemini` | Gemini CLI | `~/.gemini/`, executable `gemini` | `.gemini/settings.json` | JSON · `mcpServers` |
| `opencode` | OpenCode | `~/.config/opencode/`, executable `opencode` | `.config/opencode/opencode.json` | JSON · `mcp` (`type: local`, `command: [..]`) |
| `copilot-cli` | GitHub Copilot CLI | `~/.config/github-copilot/`, executable `copilot` | `.config/github-copilot/mcp-config.json` | JSON · `mcpServers` |
| `ggcode` | ggcode | `~/.ggcode/`, executable `ggcode` | `.ggcode/mcp_servers.yaml` | YAML (line-based) · `mcp_servers:` |

PATH probes scan `/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`,
`~/.npm-global/bin`, `~/.bun/bin`, `~/.cargo/bin`, `~/.volta/bin`, `/opt/homebrew/opt/node/bin`
and the app's own `$PATH`. Verified against this machine on 2026-12-02:
Claude Code, Claude Desktop, Codex, Cursor, Kiro, Gemini CLI, OpenCode, Copilot
CLI, ggcode all present with the listed config files (VS Code installed, no
`mcp.json` yet; Windsurf not installed).

Goose (`~/.config/goose/config.yaml`) is deliberately left out of v1: it is a
full YAML tree under `extensions:`, not worth a hand-rolled writer. It appears
under "Show all" with **Copy config** only.

## 7. Registration semantics

Entry written (JSON tools):

```json
"appstore-connect": {
  "type": "stdio",
  "command": "/Applications/ASC Hub.app/Contents/Resources/asc-mcp",
  "args": [],
  "env": { "ASCHUB_CLIENT": "claude-code" }
}
```

- `env.ASCHUB_CLIENT` is the **tool id** that owns this config file. MCP stdio
  carries no client identity, so this marker is how the Activity view knows who
  called (`source.client` in every telemetry event). Same key in every format:
  Codex `env = { ASCHUB_CLIENT = "codex" }`, ggcode `env:` → `ASCHUB_CLIENT: ggcode`,
  OpenCode `environment`. Entries written before the marker existed are reported
  as `.needsUpdate` (still work, shown as **Registered — enable Activity**); the next
  register / "Enable Activity in N tools" rewrites them in place (backup first).
- `command` is the **current** bundle path (`Bundle.main.bundleURL`), so a moved
  app is detected on next launch (drift → "repair" rewrites it).
- Codex TOML block: `[mcp_servers.appstore-connect]` + `command = "…"` +
  `args = []` + the inline `env` table (line-based: replace our block if present, else append).
- OpenCode: `"appstore-connect": {"type":"local","command":["/…/asc-mcp"],"enabled":true}`.
- ggcode YAML: one entry appended under `mcp_servers:` using the same shape as
  the user's existing entries (read from a template constant, not from disk).
- Kiro/Cursor/Gemini/Copilot accept the stdio shape; unknown keys are never
  touched.

Rules every editor follows:

1. **Parse or stop.** If the file exists and does not parse, the row shows the
   error; we never rewrite a file we could not read.
2. **Backup first.** `<file>.asc-hub-backup-<yyyyMMdd-HHmmss>` next to the file
   (keep the last 3 per file).
3. **Merge.** Only our key/table is created or replaced; every other byte/key
   is preserved. JSON is re-serialised with sorted keys; TOML and YAML are edited
   line-wise so the rest of the file is untouched.
4. **Verify after write.** Re-read and parse; the entry must equal what we wrote.
   On mismatch, restore the backup and report.
5. **Remove = exact inverse.** Unregister deletes our key/table and leaves
   `mcpServers: {}` in place (never remove the user's container key).
6. **Create parents.** Missing directories/files are created with the minimal
   document (`{}` / empty file).

Drift: `HubModel.refresh()` compares each registered entry's `command` with the
current path; a mismatch marks the row "ASC Hub moved — repair" and **Repair**
runs the editor again.

## 8. Sandbox, signing and App Review

- **Powerbox once for `~`.** `com.apple.security.files.user-selected.read-write`
  + an `NSOpenPanel` that starts at the home folder. The bookmark is stored in
  `UserDefaults` (`homeBookmark`) and resolved on every launch; access is started
  for the duration of an edit (`withHomeAccess`). The app never asks for
  Documents/Desktop/Downloads.
- **The helper is sandboxed too** (MAS requires every executable to be). Verified
  empirically (E2E-3): a bare sandboxed executable gets its container from its
  **code-signing identifier**, so the helper is signed with identifier `gg.ai.aschub`
  (same as the app) and **without** `com.apple.application-identifier` (with it, AMFI
  demands a provisioning profile for the tool). Its signature must bind an
  Info.plist (`__TEXT,__info_plist` with `CFBundleIdentifier = gg.ai.aschub`),
  otherwise libsystem_secinit aborts the process. With that, the helper reads
  `credentials.json` from the app's container when spawned by any client.
- **Why the helper lives in `Contents/Resources/`**: `xcodebuild -exportArchive`
  re-signs every Mach-O in the bundle with the app's profile and rejects a bare tool
  ("asc-mcp does not support provisioning profiles"); the identifier cannot differ
  (see above). `productbuild` + Transporter accept the archive as is (verified:
  `altool --validate-app` reports nothing about the helper).
- **Network** only from the helper (`network.client`) to
  `api.appstoreconnect.apple.com`; the UI app has `network.client` too because it
  spawns `--check` (children inherit the parent's sandbox profile and use their
  own entitlements).
- **Privacy manifest**: `PrivacyInfo.xcprivacy` with
  `NSPrivacyAccessedAPITypes: [UserDefaults → CA92.1]`, no tracking, no collection.
- **Review notes** (English, attached to the macOS version):
  - what the app does, how to test (demo mode exists on iOS; on Mac, with no key
    the MCP server returns a clear "no key" error — reviewers can still see
    `tools/list` and the 1,216 operations);
  - why it needs home-folder access (lists the exact files it edits), that it
    writes backups, and that each tool is switched on explicitly by the user;
  - that the helper is sandboxed and only talks to Apple;
  - a 60 s screen recording: first launch → grant → switches → key → restart
    Claude Code → `tools/list` in Claude Code.
- **Guideline 2.4.5 / "modifying other apps' settings"**: the config files
  edited are the *user's own* MCP configuration for their AI tools, which is
  the feature the user asked for; each edit is user-initiated and reversible
  from the app ("Restore backup").

## 9. Universal purchase and listing

- Bundle ID `gg.ai.aschub` is already `UNIVERSAL` on the portal; the macOS
  platform is already added to the ASC Hub record (version `1.0`,
  `PREPARE_FOR_SUBMISSION`).
- One paid app, $1.99: buying on iPhone unlocks the Mac app and vice versa.
  No IAP, no subscription.
- macOS listing: name "ASC Hub", subtitle "App Store Connect in your AI tools",
  category Developer Tools (primary) + Productivity (secondary), 4+, screenshots
  2880×1800 (popover + first-run window + Claude Code showing the tools),
  description adapted from the iOS listing with the Mac story first.
- Build: `scripts/archive-macos.sh` → `xcodebuild archive -destination
  'generic/platform=macOS'` (Release, universal) with manual signing, then
  `productbuild --component … --sign <installer identity SHA-1>` → `.pkg`
  → `altool --validate-app` / `--upload-app -t macos` (API key; Xcode 27 ships no
  iTMSTransporter). Profiles via `scripts/profiles.mjs store` (`MAC_APP_STORE`,
  built around the distribution certificate whose private key is on this Mac).
  `xcodebuild -exportArchive` is not used (§8). The installer certificate is
  managed by `scripts/installer-cert.mjs` (see its header for the p12/keychain
  findings); its SHA-1 is recorded in `~/.appstoreconnect/private_keys/MacInstaller.sha1`
  and the CI p12 in `MacInstaller.p12`.

## 10. Test plan

Unit (`ASC_HubMacTests`, runs in CI with `xcodebuild test -destination 'platform=macOS'`):

- `ConfigEditorTests`: JSON merge preserves unknown keys and nested values;
  idempotent (second register is a no-op byte-for-byte); unregister leaves other
  servers; backup created and restorable; invalid JSON refuses and leaves the
  file untouched; missing file → minimal document; TOML block insert / replace /
  remove with unrelated tables intact; YAML-lite append / remove.
- `ToolRegistryTests`: every tool has a format-matching editor, unique id and
  monogram, non-empty display name, config path under `~`; entry shapes per format
  match the client's documented schema (golden strings); helper-command detection.
- `DetectorTests`: marker / app bundle / PATH signals map to installed; PATH
  directory list is de-duplicated and includes the home-relative bins.

End-to-end on a real Mac (run before each submission; all passed on 2026-12-02):

- E2E-1 first launch → grant → switches → files on disk changed as expected
  (10 tools detected on the dev Mac; 8 registered, other servers intact, backups
  next to every file).
- E2E-2 `claude mcp list` shows `appstore-connect … ✔ Connected`; a real
  `tools/call` through Claude Code answers (`OPS=50 apps_getCollection`).
- E2E-3 signed helper spawned from Terminal with no env reads the container
  credentials file (`{"apps":27,"ok":true}`) and answers `initialize` +
  `tools/list`.
- E2E-4 app moved → `needsRepair` shown per tool, one click rewrites (unit
  tested; simulated on Cursor in the running app).
- E2E-5 toggle off → entries gone, backups kept, other servers intact (unit
  tested for every format).
- E2E-6 Release archive: universal helper, identifier `gg.ai.aschub`, Info.plist
  bound, app entitlements without `get-task-allow`; `altool --validate-app` only
  reports the installer signature until the pkg is signed.

## 11. Risks

| Risk | Mitigation |
|---|---|
| Reviewer uneasy about editing other apps' config files | Explicit per-tool consent, backups, restore button, notes + recording; the app never touches anything outside the listed MCP files |
| Helper cannot read the app container | Verified in E2E-3 (shared identifier + embedded Info.plist); fallback would be an App Group with a nested helper app (its own bundle id + profile) |
| `xcodebuild -exportArchive` rejects the bare helper | pkg built with `productbuild` from the archive instead (§8) |
| Team's installer certificate private key on another Mac | Recreate via `scripts/installer-cert.mjs` (revokes nothing automatically) or import the .p12 |
| Clients change config formats | Formats are data in `ToolRegistry`; "Copy config" always available; schema versions recorded in the golden tests |
| App moved → broken command paths | Drift check on launch + one-click repair |
| Home-folder grant feels broad | Explain exactly which files are touched; ask once; offer manual copy for users who decline |
| Two platforms on one record, iOS in review | Platforms are reviewed separately; macOS version has its own submission |

## 12. Milestones

1. ✅ Rust: `--check`, credentials file, `build-macos.sh`, universal binary, embedded Info.plist.
2. ✅ Project: app + tests targets, entitlements, helper signing, API-created profiles.
3. ✅ Swift: registry, editors, sandbox access (16 unit tests green).
4. ✅ Swift: status item + popover, first-run window, key editor; login item; repair.
5. ✅ E2E 1–6 on the dev Mac; installer certificate (new `024CC627…`, CI secrets
   updated); `altool --validate-app` → 0 errors; build 1.0.0 (1) uploaded.
   ⏳ macOS listing (description, screenshots) → attach build → submit.
6. Featuring nomination ("App Enhancements"): text drafted in `store/nomination-app-enhancements.txt`.
