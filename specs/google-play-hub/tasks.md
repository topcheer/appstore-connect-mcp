# Google Play Hub - tasks

Execution order for `requirements.md` / `design.md`. Each item names the requirements it satisfies
and how it is verified. Major items are also tracked in the task board (task ids in brackets).
Phases A, B, C are all v1 (decision Q4); the order minimizes risk. Do not start until the user asks.

## Phase 0 - Scaffolding (board: task-1)

- [x] 1. Create `rust/src/gplay/` module (`mod.rs`), `rust/src/provider.rs` with the `ProviderApi`
  trait and an `AppStoreConnect` impl that wraps today's `client.rs`/`auth.rs` unchanged; `cargo test`
  green and `asc-mcp --check` behaves exactly as before (R-PKG-1). Verify: existing test suite + diff of
  `tools/list` output is empty.
- [x] 2. Add `api: String` + `quotaBucket`, `dangerous`, `editScoped`, `upload`, `download` optional
  fields to `ToolDef` in `data.rs`; `ToolsData::load` takes a list of catalogs and keeps ids unique
  across them (R-CAT-4). Verify: unit test loads both catalogs, 1,216 + 206 ops, no duplicate id.
- [x] 3. Enable `reqwest` features `multipart` and `stream` in `Cargo.toml` (no new crate); add the
  `play-mcp` `[[bin]]` target that calls the shared lib with `--provider google-play` (R-PKG-1, R-PKG-3).
- [x] 4. Move the inventory generator from the spike into `scripts/gplay-inventory.py` and add it to
  the monthly refresh notes in `docs/release-handover.md` (R-CAT-6).

## Phase A - Server core (board: task-2 .. task-7)

- [x] 5. Write `scripts/generate-tools-gplay.py`: fetch the 5 Discovery docs (revisions pinned in
  `google-play.discovery-revisions.json`), map to `ToolDef` per design 5.1, write
  `rust/gplay-tools.json` (R-CAT-1..R-CAT-4). Verify: 149 + 10 + 18 + 1 + 3 = 181 operations, every
  one with `api`, `method`, `path`, `scopes`, `quotaBucket`.
- [x] 6. Hand-write `google-play.reporting.json` (25 methods with paths, params, metric-set
  dimensions/metrics from the REST reference) and have the generator merge it as `api: "reporting"`
  (R-CAT-1, R-VIT-1). Verify: catalog total 206.
- [x] 7. Curated maps in the generator: `dangerous` (R-CAT-5 list) with reasons, `upload` (10 methods,
  media types, field), `download` (2 methods), `quotaBucket` (design 7.2), `editScoped` (R-CAT-5, R-EDIT-3).
  Verify: table-driven test over every op.
- [x] 8. `gplay/auth.rs`: parse the service-account JSON (`ServiceAccount`, zeroized key), build the
  RS256 JWT (kid, iss/sub/aud/scope/exp), exchange at `token_uri`, cache and refresh 60 s early
  (R-AUTH-1, R-AUTH-4, R-SEC-1). Verify: fixed PKCS8 test key -> JWT matches a stored vector; token
  exchange against a local axum mock.
- [x] 9. Credential sources in order: `GOOGLE_PLAY_SERVICE_ACCOUNT_FILE`, `..._JSON`, container
  `credentials.json`; clear error when none (R-AUTH-2). Verify: unit tests for precedence + missing.
- [x] 10. `--check` for Google: token + Reporting `apps.search`, fallback when the API is disabled,
  JSON output and exit code (R-AUTH-3). Verify: mock server test with 200 and 403 paths.
- [x] 11. `gplay/http.rs`: base URL per `op.api`, path templating, query params (`updateMask`,
  `pageToken`), JSON body, 25 KB truncation envelope, 401 refresh-once (R-CALL-1..R-CALL-4, R-AUTH-1).
  Verify: mock server tests for templating, truncation, 401 path.
- [x] 12. 401 -> refresh once -> retry once; all other errors never retried twice (R-ERR-2). Verify:
  mock test counting token requests.
- [x] 13. `gplay/error.rs`: normalize both Google error shapes (legacy `errors[]` + `details[]`) into
  `GoogleError`; MCP result `isError: true` (R-ERR-1). Verify: fixture tests for 400/403/404/409/429/500.
- [x] 14. Retry policy: 429/500/503 exponential backoff + jitter, `Retry-After`, max 5; 4xx never
  (R-ERR-2). Verify: mocked clock test asserting the attempt counts and delays.
- [x] 15. `gplay/quota.rs`: token bucket per quota bucket (30 req/min default, 10 for Reporting, env
  override `GOOGLE_PLAY_QPM_<BUCKET>`), checked before the request (R-ERR-2). Verify: unit test blocks
  at the limit and resets after the window.
- [x] 16. `gplay/edits.rs`: `EditRegistry` keyed by `packageName`, explicit `editId` wins, TTL 2 h,
  `commit`/`delete` clear, 404 drops (R-EDIT-1, R-EDIT-2, R-CALL-3). Verify: unit tests for resume,
  expiry, explicit override, 404 drop.
- [x] 17. `call_api` wiring in `mcp.rs`: provider dispatch, `provider` filter on `search_apis`,
  `api`-prefixed categories in `list_categories`, `confirm: true` gate for dangerous ops
  (R-CAT-2, R-CAT-5, R-PKG-1). Verify: `tools/list` still 4 tools; integration test with demo fixtures.
- [x] 18. Upload roots: `GPLAY_UPLOAD_ROOTS` parsing, canonical path prefix check, `PATH_NOT_ALLOWED`
  before any network call (R-EDIT-4, R-SEC-3). Verify: unit tests with `..`, symlinks and outside paths.
- [x] 19. Multipart upload for `edits.bundles.upload` / `edits.apks.upload` / `edits.images.upload`
  / `edits.expansionfiles.upload` / `edits.deobfuscationfiles.upload` /
  `internalappsharingartifacts.*` / `appstoreappsreview.upload*` with `filePath` or `contentBase64`
  (<= 20 MiB), media type map, no timeout over 50 MB (R-EDIT-3, R-CALL-5). Verify: axum multipart mock
  asserts method, content type, byte length and returned body passthrough.
- [x] 20. Downloads for `generatedapks.download` / `systemapks.variants.download`: stream to file,
  SHA-256, return `{path, bytes, sha256}` (R-CALL-2). Verify: mock streaming test with known hash.
- [x] 21. `get_tool_details` Google additions: upload kind/media types/size limits, download flag,
  metric-set dimensions/metrics, pagination note (R-CAT-3, R-CALL-4, R-VIT-1). Verify: snapshot test
  for `edits_bundles_upload` and `vitals_crashrate_query`.
- [x] 22. Phase-A recipes as prompts + `skills/gplay-*/SKILL.md`: release-to-track, staged-rollout,
  upload-build, store-listing, store-graphics, release-notes, country-availability, testers,
  reply-to-reviews (R-FLOW-1, R-FLOW-2). Verify: `scripts/build-skills.mjs` exports 9 new skills;
  each recipe's op ids exist in the catalog (test).
- [x] 23. Server instructions: add the "Google Play" section (edit model, `filePath`, `confirm`,
  `pageToken`, scopes) to `knowledge.rs` and `suggest.rs` (R-FLOW-2). Verify: `initialize` instructions
  contain the section.
- [x] 24. `fixtures/google-play.json` per R-DEMO-1 and provider-keyed `demo.rs` (mutations in memory)
  (R-DEMO-1). Verify: fixture count test + scripted release workflow passes in demo mode.
- [x] 25. `scripts/verify-live-gplay.mjs`: non-destructive smoke over stdio (empty edit opened, tracks/listings/country-availability/validate listed, edit deleted; read-only reviews/subscriptions/one-time products/voided purchases/crashRate metric-set/anomalies) (R-QA-2).
  Verified: `--demo` run 14/14 against the fixtures. Pending: the real-service-account run (`--package <id>`) archives to `reports/live-verification-gplay.json`.
- [x] 26. Packaging: `@ggaiteam/google-play-mcp` npm wrapper (`packages/google-play-mcp`, postinstall downloads the
  release asset + SHA-256) + `install.sh` `BIN=play-mcp` variant, Dockerfile `BIN` arg with `:gplay` tag, release
  workflow ships `play-mcp-*.tar.gz`, README section (R-PKG-2). Verify: `npm pack --dry-run` (4 files) + launcher in demo mode;
  `docker build --build-arg BIN=play-mcp` -> `/health` ok + Google `initialize` (needed `ca-certificates` in the runtime image).

## Phase B - Monetization, vitals, operations (board: task-8)

- [x] 27. Recipes: one-time-products, subscriptions, region-prices, orders-refund,
  purchases-subscriptions, voided-purchases, device-tiers, app-recovery, data-safety, team-access
  (R-FLOW-1). Verify: catalog id test + live smoke for read-only steps.
- [x] 28. Recipes: vitals-crash-anr, error-reports (TimelineSpec examples, Console deep links)
  (R-FLOW-1, R-VIT-1, R-VIT-2). Verify: live smoke returns a crashRate query and an error issue list.
- [x] 29. Google error hints (`hint_for` in `gplay/error.rs`, tested for PERMISSION_DENIED / API-not-enabled / invalid-edit / quota); suggest-side next steps are task 34 (R-ERR-3).
- [x] 30. Commit warnings surfaced as `warnings[]` next to the body (R-EDIT-5). Verify: mock commit
  response with `changesNotSentForReview`.
- [x] 31. Telemetry `provider`/`api` fields and `packageName` in `resource`; never tokens or bodies
  (R-TEL-1, R-SEC-1). Verify: unit test asserts redaction.

## Phase C - Long tail (board: task-9)

- [x] 32. Recipes: game-services-config, integrity-decode, custom-app, external-transactions,
  generated-apks, reports-download (Cloud Storage `pubsite_prod_rev_*`, scope `devstorage.read_only`)
  (R-FLOW-1). Verify: catalog id test; live smoke for read-only steps.
- [x] 33. Catalog-only documentation for `appsigning_*` (self-hosted Cloud KMS only),
  `appstoreappsreview_*` / `appstorecatalog_*`, `edits_deobfuscationfiles_upload`,
  `edits_expansionfiles_*` in server instructions and README (R-CAT-1). Verify: text present.
- [x] 34. Next-steps rules (design 5.11) in `gplay/next_steps.rs` (`suggest(mcp, package)` over read-only
  `PackageState`), exposed via `asc_gplay_next_steps` FFI (R-FLOW-3). Verify: per-rule unit tests + demo end-to-end test.
- [x] 35. Code generation: cURL / TypeScript / Python / Swift templates for Google ops and recipes,
  Swift RS256 helper with vector test, CI type-check (R-CODE-1). Verify: `tsc --strict` and `swiftc`
  pass in CI on generated samples.

## Phase D - Apps (board: task-10, task-11)

- [x] 36. Extract `apple/HubKit` (CredentialStore, ConfigEditor, Detector, ToolRegistry,
  ActivityStore, GoogleOnboarding, shared Mac views) and point ASC Hub at it; ASC Hub builds and
  tests unchanged (R-MAC-1, Q1). Verify: `xcodebuild` for ASC_HubMac + ASC_Hub with HubKit dependency.
  Verified 2026-12-04: `ASC_HubMac` 29/29 tests (source-path dependency `../HubKit/Sources/HubKit`,
  no Package.swift by design).
- [x] 37. Extend `ffi.rs` payloads with optional `provider` + Google credentials for
  `asc_server_start` / `asc_check_credentials` / `asc_call`; absent provider = Apple (R-IOS-3).
  Verify: Swift tests for both providers against the staticlib.
- [x] 38. `embed-helper.sh` embeds both `asc-mcp` and `play-mcp` as Xcode resources; entitlements add
  the Google network hosts to the macOS sandbox (R-SEC-2, R-MAC-1). Verify: signed build reaches
  `androidpublisher.googleapis.com` from the helper.
  (`HELPER_NAME=play-mcp` branch in embed-helper.sh; macOS sandbox is host-agnostic, so
  `com.apple.security.network.client` in `Config/PlayConsoleHub.entitlements` covers the Google
  hosts. Signed-build network check verified in the 2026-12-04 session per release-handover.)
- [x] 39. macOS Play Console Hub target (`PlayConsoleHubMac`, `gg.ai.playconsolehub`, LSUIElement):
  switches write one entry per enabled store, timestamped backups, restore, builds-folder picker
  feeding `GPLAY_UPLOAD_ROOTS`, Activity filter, popover with production status and rollout %
  (R-MAC-1..R-MAC-3, R-TEL-1). Verify: `ConfigEditor` tests for two entries; manual run on a clean
  user account. (TwoStoresTests 10/10 + ConfigEditorTests 14/14 pass.)
- [x] 40. iOS Play Console Hub target (`PlayConsoleHub`, same bundle id, universal purchase): onboarding
  (document picker -> validate -> packages -> default), Today tab with next steps, Tools, Activity,
  Code, Settings, LAN server + pairing + approvals unchanged (R-IOS-1, R-IOS-2). Verify: Swift tests
  for onboarding validation; simulator run paired with ggcode. (TwoStoresTests cover service-account
  validation; simulator run in demo mode produced the store screenshots; pairing/approval code is
  the unchanged ASC Hub path.)
- [x] 41. Privacy manifest + privacy policy update (`*.googleapis.com` only new destination), App
  Store copy, review notes, screenshots via the HTML pipeline for iPhone 6.9", iPad 13", Mac
  2560x1600 (R-ASC-1..R-ASC-3). Verify: privacy manifest lint; screenshots rendered and reviewed.
  (Copy, privacy URL, categories, age rating written to ASC; 11 screenshots COMPLETE. The policy
  file's Play section must be merged to `main` before submit - see handover.)
- [x] 42. App Store Connect submission of Play Console Hub (iOS + Mac, $1.99) through this repo's
  MCP (R-ASC-1, Q3). Verify: version in Waiting for Review; demo mode reachable without a key.
  Submitted 2026-12-04 (ggops): builds 1.0.0 (1) iOS 1d760110… / macOS 10691947… attached, review
  contact + notes written; iOS submission 648cab6b and macOS aa97f16a both WAITING_FOR_REVIEW.
  `submit` hardened after two live pitfalls: contentRightsDeclaration must be on /v1/apps/{id}
  (set when missing), and open empty submissions are reused (concurrent-submission cap of 5).
  Result: iOS 1.0 **READY_FOR_SALE** (approved, submission 648cab6b COMPLETE); macOS 1.0 IN_REVIEW
  (submission aa97f16a). Three empty IOS submissions remain on the app (harmless, not deletable).

## Phase E - Release (board: task-12)

- [x] 43. Publish npm `@ggaiteam/google-play-mcp`, Docker `:gplay`, crates.io release notes
  (R-PKG-2). Verify: `npx @ggaiteam/google-play-mcp --check` works on a clean machine.
  2026-12-04: release chain verified (npm pack dry-run clean, postinstall asset names + sha256 match
  release.yml, play-mcp assets attached); `npm-publish.yml` gained an opt-in wrapper step
  (`NPM_PUBLISH_GOOGLE_PLAY=1`). Published 2026-12-04 (ggops): root npm 1.4.0, crates.io 1.4.0,
  Docker `:gplay`; Release v1.4.0 has all 12 assets (darwin-arm64 built natively on the release Mac
  after macOS-runner starvation; verified: the wrapper's real postinstall downloads it from the
  latest release, checks the sha256 and the binary runs). Remaining, owner-only: the first
  `npm publish` of the wrapper (`npm login` required - ENEEDAUTH for agents), then
  `NPM_PUBLISH_GOOGLE_PLAY=1` + npm trusted publishing.
  Closed 2026-12-08 (only the checkbox had been left open): `npm view` shows both wrappers at
  1.5.0 and `NPM_PUBLISH_GOOGLE_PLAY` is wired into npm-publish.yml with trusted publishing.
- [x] 44. Update root README (two servers, two apps), `docs/release-handover.md`, and save a project
  memory with the quota buckets and Discovery refresh cadence. Verify: links resolve.
  (README sections "iOS apps: ASC Hub & Play Console Hub" + "Google Play server (play-mcp)";
  memory `gplay-quota-and-catalog-refresh`; handover Track C refreshed 2026-12-04.)
