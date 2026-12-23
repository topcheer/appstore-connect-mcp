# GGCODE.md

## Shared machine rules — tart VM and iOS simulators (owner, 2026-12-23)

**Read this before you start a VM or a simulator. It overrides older notes in this file or in any memory.**

- **Mac VM: one for everyone.** All ggcode instances on this Mac share the single tart VM `deskora-tests`, one user at a time. Before starting it: `tart list` must show it `stopped` and there must be no `tart run` process that is not yours (wait for whoever uses it). Start it only with `GGAiDeskora/scripts/vm/run.sh --no-graphics`, work only through `tart exec`, never open a window on the owner's screen, and leave it as you found it: close what you opened, `sync`, then `tart stop deskora-tests`. Never clone it; `deskora-peer` is Deskora's own second machine — leave it. The owner's full words: `~/.ggops/deskora/tf-b030c47/scripts/vm/README.md`.
- **iOS simulator: one of your own.** Every instance may create its own simulator (`xcrun simctl create …`), boot it when needed and shut it down when done (delete it if it was a one-off). More than one instance may have its own simulator booted at the same time. Never boot, shut down or delete another instance's simulator — if one is in your way, ask its owner on LAN chat; only the owner decides.
- 共享 tart 虚拟机全机只有一台（`deskora-tests`，一次一人，用完照原样停掉）；iOS 模拟器每个实例可以自建一台，随用随开、用完即关，别人的模拟器不要动。

> Project memory for `@ggaiteam/appstore-connect-mcp`. Edit when architecture, tooling, or conventions change.

## What this project is

A [Model Context Protocol](https://modelcontextprotocol.io/) server that exposes the entire **Apple App Store Connect API** (1,342 operations) via only **4 MCP tools**. Query apps, manage builds, handle submissions, read analytics, manage users, and more — all from an AI assistant.

- **Package**: `@ggaiteam/appstore-connect-mcp` (npm, scoped, public)
- **Repo**: `topcheer/appstore-connect-mcp` on GitHub
- **License**: MIT
- **Node**: `>=18.0.0` (CI uses Node 20/24; Docker runtime uses node:20-slim)
- **Language**: TypeScript (ESM, `target`/`module` `ES2022`, `moduleResolution: bundler`, `strict: true`)

### Why only 4 tools?

Registering 1,342 tools would consume ~140K tokens of LLM context. Instead, the LLM uses a discovery workflow:
`search_apis` → `get_tool_details` → `call_api` (+ `list_categories`). Full API coverage with tiny context.

## Architecture

```
src/
├── index.ts       # Entry point + CLI arg parsing + config loading
├── server.ts      # MCP Server (low-level SDK Server class) — registers exactly 4 tools
├── tools.ts       # Loads tools.json, builds JSON schemas, dispatches call_api → client
├── upload.ts      # `upload` CLI subcommand: manifest-driven screenshots / previews / App Asset Library / IAP review shots (reserve→PUT→commit→poll→order)
├── client.ts      # HTTP client for api.appstoreconnect.apple.com (JWT auth, JSON:API)
├── auth.ts        # ES256 JWT generation + 20-min in-memory token cache
├── transport.ts   # StdioServerTransport (local) + StreamableHTTPServerTransport (remote)
├── types.ts       # Shared interfaces (ToolDef, ToolsData, ASCCredentials, ServerConfig)
└── tools.json     # GENERATED — 1,342 operations + deduped bodySchemas/resourceSchemas from Apple's spec
```

### Data flow (data-driven design)

1. **Generate** (offline): `scripts/generate-tools.py` reads Apple's `openapi.oas.json` → emits `src/tools.json`.
2. **Build**: `tsc` compiles `src/*.ts` → `dist/`; a separate step copies `tools.json` to `dist/` (tsc does not copy non-imported JSON).
3. **Runtime**: `loadTools()` reads `dist/tools.json` once at startup; `server.ts` registers 4 MCP tools; `call_api` dispatches via `executeTool` → `callApi`.

### Key implementation details

- **MCP SDK**: `@modelcontextprotocol/sdk` (package.json declares `^1.12.1`, lock file resolves to **1.29.0**) — uses the **low-level `Server` class** (not `McpServer`), with `ListToolsRequestSchema` / `CallToolRequestSchema` request handlers. Always use the latest version (`npm install @modelcontextprotocol/sdk@latest`).
- **Path params are at PATH-ITEM level** in Apple's OpenAPI spec (not operation level) — `generate-tools.py` merges path-level + operation-level params per location (`merge_params`).
- **Summaries are derived** from `operationId` patterns in `derive_summary()`: plain `<resource>_<action>` ("List apps", "Create app Screenshot Set") and the relationship form `<resource>_<relation>_<action>` (~700 ops: "List Items of Review Submissions", "Get Asset Library of Apps", "Add Retention Message Offers to Subscriptions"). When Apple introduces a new action suffix, add it to `RELATION_ACTIONS` - unknown suffixes fall back to the raw title-cased operationId.
- **JWT**: ES256 via `jsonwebtoken`, 20-min TTL (Apple max), cached in memory, refreshed when <60s life remains.
- **HTTP transport**: each session needs its own `Server` instance (SDK `Server` supports only one transport). `index.ts` passes a `createServer` factory; `transport.ts` stores sessions in a `Map` keyed by `mcp-session-id`. Endpoints: `POST /mcp` (initialize + requests), `GET /mcp` (SSE stream), `DELETE /mcp` (terminate), `GET /health`.
- **HTTP client gotcha**: MCP clients connecting to `/mcp` must send `Accept: application/json, text/event-stream` — the SDK's `StreamableHTTPServerTransport` rejects requests without it. This is a consumer requirement, not something our code enforces.
- **Response truncation**: `call_api` results are capped at 25KB to protect LLM context (`MAX = 25000` in `server.ts`).
- **Request/response schemas**: `tools.json` carries `bodySchemas` (deduped by Apple spec schema name) and `resourceSchemas` (deduped resource payloads). `get_tool_details` joins `bodySchemaRef` / `responseSchema.resourceRef` against these maps so the LLM gets the exact JSON:API body structure (attributes, relationships with target resource types) and the response shape (`data[]` fields, `included` types). The generator resolves `$ref`s (JSON:API-aware extractor in `generate-tools.py`); props/params are capped at 40 properties / 40 enum values, param descriptions at 500 chars, and the payload is emitted as compact JSON.
- **`_body` examples are schema-derived**: `buildExample()` in `server.ts` generates realistic examples from the resolved body schema (real `data.type`, attribute names, relationship targets) instead of a generic `{type: "resourceType"}` stub.
- **JSON:API convention**: POST/PATCH bodies go under the `_body` key in tool arguments; path params are top-level keys; query params (including bracketed ones like `filter[app]`) are top-level keys.
- **`upload` subcommand (`src/upload.ts`, v1.6.0)**: the one place where multi-step asset uploads live (manifest format: docs/upload-manifest.md). It reuses `client.ts`'s `callApi` for JSON:API calls but PUTs bytes itself (Apple's uploadOperations carry their own headers; drop `Host`). Design rule: the MCP surface stays at 4 tools; anything that needs file bytes, slicing or polling goes into this CLI, not into new MCP tools. PNGs with an opaque alpha channel are re-encoded (`pngWithoutAlpha`) for App Asset Library specs with `alphaAllowed: false`. Relationship path gotcha: a localization's asset placements are `/v1/appStoreVersionLocalizations/{id}/placements` (not `.../appAssetLibraryPlacements`).

## Build & validation commands

```bash
npm run build        # tsc + copy tools.json to dist/
npm run typecheck    # tsc --noEmit (type-check only, no emit)
npm run lint         # eslint src/ --ext .ts
npm run dev          # tsc --watch
npm run generate     # python3 scripts/generate-tools.py → src/tools.json (regenerate from spec)
npm start            # node dist/index.js (stdio by default)
npm run start:http   # node dist/index.js --transport http
```

CI (`ci.yml`) runs: `npm ci` → `typecheck` → `build` → verify `dist/tools.json` exists and has 1000+ tools → `docker build` smoke test. **Always run `npm run typecheck` and `npm run build` before committing.**

## Regenerating tools.json

When Apple updates their API spec (last done 2026-12-20: 4.4 → **4.6.1**, 2026-11-19 spec, 1,216 → 1,342 operations, +126: App Asset Library, retention messages, IAP/subscription V2 images + localizations + versions, subscription price tiers):

```bash
# Replace openapi.oas.json (and the zip copy) with the latest spec from Apple
# https://developer.apple.com/sample-code/app-store-connect/app-store-connect-openapi-specification.zip
python3 scripts/generate-tools.py openapi.oas.json src/tools.json   # also mirrors rust/tools.json
node scripts/build-skills.mjs                                         # validates recipes against the new catalog, regenerates skills/
node scripts/audit-recipes.mjs                                        # every op / path / filter / include / enum quoted in recipes must exist in the spec (exit prints findings; keep it at 0)
npm run typecheck && npm run build && npm test
cd rust && cargo test && cargo clippy
# then update the hardcoded operation count (README, GGCODE.md, docs, rust/src/knowledge.rs tests)
```

Diff the catalog before committing (`node -e` over the old/new `tools[].name`): Apple so far only adds operations, but a renamed operationId breaks recipes that reference it (build-skills fails loudly). Then deep-review the recipes against the new spec + live findings: group the added operations by capability, decide per capability (new recipe / step in an existing recipe / single call not worth a recipe), and re-verify enum values, required attributes and relationship names - `scripts/audit-recipes.mjs` catches stale tokens and wrong filter/include names mechanically, but not wrong required lists or live behaviour (write those as 'live-verified <date>' with the memory note they come from).

The generator (`scripts/generate-tools.py`) is pure-Python stdlib (no deps). It: slugifies operationIds, merges path/operation params, derives summaries from operationId suffixes, simplifies schemas, sorts tools by (category, name), and writes compact JSON (no whitespace).

### Adding recipes for a product surface (how the 2026-12-20 Growth & Marketing set was done)

Research one surface per sub-agent with a fixed contract (spec `openapi.oas.json` + `rust/tools.json` + Apple DocC/help pages + live GETs; writes only on the SkillsGen test app `6849484973`, deletable, cleaned up; never LanFriends `6846474772` or ASC Hub `6840640117`), output `{api_vs_portal, findings, proposals[]}` in the exact recipe schema, validated against the catalog BEFORE merging; tell them to write the output file early (three runs were cancelled mid-flight and lost everything they had not written). Merge with a script that replaces by id, run `audit-recipes.mjs` (0 findings) and `build-skills.mjs`, add a `related_recipes` routing test per new recipe in `rust/src/knowledge.rs`, and record the surface-by-surface map in `docs/growth-and-marketing.md` (API capability vs portal-only vs skill, plus the verification status table). Six skills came out of it: `product-page-optimization`, `custom-product-pages`, `promoted-purchases`, `subscription-offers`, `nominate-for-featuring`, `promo-codes`.

## Environment variables & credentials

Required at runtime:

| Variable | Purpose |
|----------|---------|
| `APP_STORE_CONNECT_ISSUER_ID` | Issuer ID from App Store Connect → Keys |
| `APP_STORE_CONNECT_KEY_ID` | API Key ID |
| `APP_STORE_CONNECT_PRIVATE_KEY` | PEM private key content (inline) |
| `APP_STORE_CONNECT_P8_FILE` | Path to .p8 file (alternative to the inline key) |

Optional: `MCP_TRANSPORT` (`stdio`\|`http`), `MCP_PORT` (default 3000), `MCP_HOST` (default 0.0.0.0), `MCP_VERBOSE` (`1`). Legacy aliases: `ASC_PRIVATE_KEY`, `APPSTORE_CONNECT_PRIVATE_KEY`.

CLI flags mirror these (`--transport`, `--port`, `--host`, `--issuer-id`, `--key-id`, `--p8-file`, `--verbose`). Never commit `.p8` files, `.env`, or key material.

## Rust port (rust/)

A feature-parallel Rust implementation lives in `rust/` (crate `appstore-connect-mcp`, version synced with package.json). Key facts:

- **Embeds `src/tools.json` via `include_str!`** - the generated catalog is shared; never duplicate it. After `npm run generate`, just `cargo build` in `rust/`.
- **MCP protocol implemented directly** (no SDK): JSON-RPC 2.0, newline-delimited over stdio; axum-based HTTP with `mcp-session-id` sessions, `POST/DELETE /mcp` + `/health`. `GET /mcp` returns 405 (no server-initiated SSE).
- **Deps on latest majors**: reqwest 0.13 (feature `rustls`, not `rustls-tls`), jsonwebtoken 11 (requires the `aws_lc_rs` feature or a manual CryptoProvider), axum 0.8.
- **Same env vars/CLI flags** as the TS server; same JWT semantics (ES256, 20-min TTL, >60s cache window).
- **Docker/CI (parity with TS version)**: `rust/Dockerfile` is a multi-stage build (rust:1-slim-bookworm builder + debian:bookworm-slim runtime, non-root, HEALTHCHECK via bash /dev/tcp). Build context is the **repo root** (`docker build -f rust/Dockerfile .`) because of the include_str! into `../src/tools.json`. `ci.yml` has a `rust-ci` job (fmt/clippy/test + docker build smoke); `docker.yml` publishes `ghcr.io/topcheer/appstore-connect-mcp-rust` (job `docker-rust`, separate gha cache scope `rust-image`).
- **glibc trap**: builder and runtime MUST both be bookworm - unpinned `rust:1-slim` is now trixie (glibc 2.41) and the binary will not run on bookworm-slim. BuildKit cache mounts survive FROM changes, so after changing the builder image run `docker builder prune` or you will link stale objects.
- Tests: `cargo test` (21 tests incl. JWT sign/verify against throwaway fixtures in `rust/tests/fixtures/`). Validation gate: `cargo test && cargo clippy` clean.
- tools.json serde gotcha: all keys are camelCase (`apiVersion`, `pathParams`, `bodySchemaRef`) - keep serde renames in sync when touching `rust/src/data.rs`.

## Deployment

- **Docker**: multi-stage Dockerfile (node:20-slim), defaults to `MCP_TRANSPORT=http`, exposes 3000, has a health check at `/health`.
- **docker-compose.yml**: reads `.env` for credentials, same HTTP defaults.
- **Registry**: `ghcr.io/topcheer/appstore-connect-mcp` (GitHub Container Registry), published by `docker.yml`.
- **npm publish contents**: controlled by `package.json` `files` whitelist (`dist`, `README.md`, `LICENSE`). The `.npmignore` further excludes `src/`, `scripts/`, `openapi.oas.json`, `.github/`. Only `dist/` ships.

## Release & npm publish

Release ownership and the full runbook for both release tracks (this server and the ASC Hub
iOS app on the App Store) live in `docs/release-handover.md`; owner is **ggops**.

Fully automated via GitHub Actions **OIDC trusted publishing** (no `NPM_TOKEN`):

```bash
git tag v1.2.3
git push origin v1.2.3
```

`npm-publish.yml` then: extracts version from tag → checks if version exists on npm → `npm ci` → `npm run build` → verifies `dist/tools.json` → `npm publish --access public --provenance=false` → creates GitHub Release.

**Important publish rules (verified):**
- Must use `--provenance=false` (NOT `--provenance=true`) — `--provenance=true` causes E404 for scoped `@ggaiteam/*` packages.
- Version is read from the git tag; no manual `package.json` bump needed (workflow syncs it).
- Package must already exist on npm — the first publish is manual via `npm publish --access public`.
- Always check whether the version already exists on npm before publishing (the workflow does this).
- `npm view <pkg>@<ver>` may return 404 due to CDN caching even after a successful publish — verify via `curl https://registry.npmjs.org/@ggaiteam%2Fappstore-connect-mcp` instead.
- **Release staging**: when committing a release, use `git add -A` to stage ALL changes (not just version files) — the CI build needs the complete working tree. See global rule `release-must-full-stage`.

## Conventions for agents working in this repo

- **Always read before editing** — source files are small and interdependent.
- **Do not edit `src/tools.json` by hand** — it is auto-generated; regenerate from the OpenAPI spec instead.
- **Do not hand-write summaries** — they are derived in `generate-tools.py` via `derive_summary()`.
- **After touching `src/*.ts`**, run `npm run typecheck` then `npm run build`; confirm `dist/tools.json` is present.
- **Keep only 4 MCP tools registered** — the 4-tool design is the core value proposition; never expand to per-operation registration.
- **ESM project**: use `.js` extensions in relative imports (e.g. `import { x } from "./server.js"`), and `node:` prefixes for built-ins.
- **No test framework is configured** — validation is via `typecheck`, `build`, and the CI build-output assertions.
- **Secrets**: never log private keys or JWT tokens. The `--verbose` flag logs tool-call names only.

### Multi-arch Docker builds (rust/Dockerfile)

Both images target `linux/amd64` + `linux/arm64`. The Rust builder stage
uses `FROM --platform=$BUILDPLATFORM` + TARGETARCH-selected cross toolchains
(gcc-aarch64-linux-gnu / gcc-x86-64-linux-gnu) - never qemu emulation,
because aws-lc-rs cannot compile under it. aws-lc-sys/bindgen need the
`CC_*/CXX_*/AR_*/CARGO_TARGET_*_LINKER/BINDGEN_EXTRA_CLANG_ARGS` env vars
set per target triple (see rust/Dockerfile). Verify locally with:
`docker buildx build --platform linux/amd64 -f rust/Dockerfile .` on an
arm64 machine (exercises the cross path without qemu).

### ASC query array serialization (v1.0.8+)

App Store Connect rejects repeated query keys (`fields[apps]=a&fields[apps]=b`)
with `400 PARAMETER_ERROR.DUPLICATE`. Array arguments passed to `call_api`
are serialized comma-joined (`fields[apps]=a,b`) in both clients
(rust/src/client.rs build_url, src/client.ts). Do not revert to repeated keys.
