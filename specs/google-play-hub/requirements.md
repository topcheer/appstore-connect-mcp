# Google Play Console Hub - requirements

Status: draft v1, 2026-12-02. Scope: a **Google Play MCP server** (Rust crate + npm + crates.io +
Docker) and an **iOS + macOS app** (working name "Play Console Hub") sold on the App Store, following the
pattern proven by ASC Hub (`docs/mobile-app-design.md`, `apple/ASC_Hub/docs/macos-design.md`).
Companion documents: `design.md` (architecture) and `api-inventory.md` (machine-generated list of
every method in scope).

Terminology: **the server** = the MCP server; **the app** = Play Console Hub; **Developer API** =
`androidpublisher` v3; **Reporting API** = `playdeveloperreporting` v1beta1; **edit** = a Google
Play app edit transaction (`edits.insert` ... `edits.commit`).

## 1. Catalog and discovery

- **R-CAT-1** The server SHALL expose every in-scope method of `api-inventory.md` (206 methods:
  androidpublisher 149, Reporting 25, gamesConfiguration 10, gamesManagement 18, playcustomapp 1,
  playintegrity 3) through the same four MCP tools as the Apple server (`search_apis`,
  `get_tool_details`, `call_api`, `list_categories`). It SHALL NOT register individual MCP tools per
  operation (total tool count SHALL stay <= 10).
- **R-CAT-2** WHEN `search_apis` is called with a natural-language query THEN it SHALL return ranked
  operations, each with `{name, api, method, path, summary, category, scopes, dangerous}`; in a
  combined (Apple + Google) server it SHALL return both providers ranked together with the `api`
  field as the discriminator and an optional `provider` filter.
- **R-CAT-3** `get_tool_details` SHALL return path/query params with schemas, the request body
  schema resolved from Discovery schemas (nested `$ref` inlined up to depth 6, enums expanded,
  descriptions truncated at 500 chars as `tools.rs` does), the response schema, and an example
  body. For upload methods it SHALL also state the upload kind, accepted media types and size
  limits; for download methods it SHALL say a file is written.
- **R-CAT-4** Operation ids SHALL be derived from the Discovery `flatName`
  (`edits.tracks.update` -> `edits_tracks_update`) and SHALL be stable across regenerations;
  `tools.json` SHALL record the API version and Discovery revision it was generated from.
- **R-CAT-5** Dangerous operations (curated list in the generator: `appsigning.*`,
  `apprecovery.deploy`, `systemapks.variants.create`, `purchases.subscriptionsv2.revoke`,
  `purchases.subscriptions.cancel`, `purchases.subscriptionsv2.cancel`, `orders.refund`,
  `externaltransactions.refundexternaltransaction`, `monetization.subscriptions.basePlans.migratePrices`
  / `batchMigratePrices`, `edits.*.deleteall`, `inappproducts.delete` / `batchDelete`,
  `monetization.onetimeproducts.delete` / `batchDelete`, `monetization.onetimeproducts.purchaseOptions.batchDelete`
  / `purchaseOptions.offers.batchDelete`, `grants.delete`, `users.delete`,
  `monetization.subscriptions.delete`, `monetization.subscriptions.basePlans.delete`,
  `monetization.subscriptions.basePlans.offers.delete`; 24 operations) SHALL be flagged
  `dangerous: true` with a reason, and `call_api` SHALL refuse to run them unless called with `confirm: true`.
- **R-CAT-6** The catalog SHALL be regenerated from Discovery documents by
  `scripts/generate-tools-gplay.py`; a unit test SHALL assert the in-scope method count (206), that
  every operation has a verb and a path, and that ids match `^[a-z][A-Za-z0-9_]*$`.

## 2. Authentication

- **R-AUTH-1** The server SHALL authenticate with a Google Cloud **service-account JSON key**:
  RS256 JWT assertion `{iss: client_email, sub: client_email, aud: token_uri, scope: <union of
  enabled scopes>, iat, exp <= iat + 3600}` exchanged at `token_uri` (default
  `https://oauth2.googleapis.com/token`, grant type `jwt-bearer`). Access tokens SHALL be cached in
  memory and refreshed 60 s before expiry; a 401 SHALL trigger exactly one refresh + retry.
- **R-AUTH-2** Credentials SHALL be accepted, in this order, from env
  `GOOGLE_PLAY_SERVICE_ACCOUNT_FILE` (path to the JSON), env `GOOGLE_PLAY_SERVICE_ACCOUNT_JSON`
  (inline), or the hub container file `credentials.json` written by the app. The server SHALL NOT
  implement user OAuth flows (no Google Sign-In) in v1.
- **R-AUTH-3** `--check` SHALL verify the key without side effects: fetch a token and call Reporting
  `apps.search` (lists the packages the key can reach); if the Reporting API is not enabled for the
  project it SHALL fall back to a token-only check and say so. Output JSON
  `{ok, projectId, clientEmail, reportingEnabled, apps: [{packageName, appName}]}` and exit 0/1.
- **R-AUTH-4** Requested scopes SHALL be the minimal union for the enabled APIs
  (`androidpublisher`, `playdeveloperreporting`, `games`, `playintegrity`), configurable by env,
  default all four, so one token works across the whole catalog.
- **R-AUTH-5** The app SHALL store the private key in the iOS/macOS Keychain (never in UserDefaults,
  never in iCloud plaintext backups) and SHALL write the helper's `credentials.json` only inside the
  app sandbox container, as the Apple hub does today.

## 3. Calling the APIs

- **R-CALL-1** `call_api` SHALL route each operation to its API base URL (`androidpublisher`,
  `playdeveloperreporting`, `gamesconfiguration`, `gamesmanagement`, `playcustomapp`,
  `playintegrity`), fill path templates, pass query params verbatim (including `updateMask`), and
  send `_body` as JSON.
- **R-CALL-2** Responses SHALL be returned as `{api, httpStatus, status?, body, truncated}` with the
  body truncated at 25 KB (same budget as Apple) plus a hint to narrow with `updateMask`/fields;
  download endpoints (`generatedapks.download`, `systemapks.variants.download`) SHALL stream to a
  file under the allowed roots and return `{path, bytes, sha256}`.
- **R-CALL-3** For `edits.*` operations, WHEN `editId` is omitted but `packageName` is given THEN
  the server SHALL resume the newest edit session for that package (R-EDIT-2); an explicit `editId`
  always wins.
- **R-CALL-4** Collection methods SHALL accept `pageToken` and SHALL return `nextPageToken`
  verbatim; the server SHALL NOT auto-paginate (the agent decides); `get_tool_details` SHALL say so.
- **R-CALL-5** Timeouts: 30 s per call by default; no client timeout for uploads over 50 MB and for
  `edits.commit` (Google recommends raising the upload timeout to >= 2 min).

## 4. Edits and binary uploads

- **R-EDIT-1** Every `edits.*` method SHALL be callable individually so agents can chain
  `insert -> mutate -> validate -> commit` themselves.
- **R-EDIT-2** The server SHALL keep an in-memory edit-session registry per `packageName`
  `{editId, createdAt, lastUsedAt, operationCount}`. `edits_insert` creates a session; any
  `edits_*` call with `packageName` and no `editId` resumes the newest session younger than 2 h;
  `commit`/`delete` clear it; a 404 or "invalid edit" response SHALL drop the session and return
  the Google error unchanged (no silent re-creation, which could duplicate a release).
- **R-EDIT-3** Upload methods (`edits.bundles.upload`, `edits.apks.upload`, `edits.images.upload`,
  `edits.expansionfiles.upload`, `edits.deobfuscationfiles.upload`,
  `internalappsharingartifacts.uploadapk/uploadbundle`, `appstoreappsreview.upload*`) SHALL accept
  `filePath` (absolute path inside the allowed roots) or `contentBase64` (<= 20 MiB), SHALL stream
  the file as `multipart/form-data` with the right media type, and SHALL return Google's response
  verbatim (`versionCode`, `sha1`, `sha256` for bundles/apks; `image` id/url for images).
- **R-EDIT-4** Allowed upload roots SHALL come from env `GPLAY_UPLOAD_ROOTS` (colon-separated),
  which the app fills from security-scoped bookmarks; a path outside the roots SHALL be rejected
  before any network call.
- **R-EDIT-5** Server-side workflows that create an edit SHALL call `edits.validate` before
  `edits.commit` and `edits.delete` on failure (never leave orphan edits); commit warnings SHALL be
  surfaced in the result.

## 5. Recipes, prompts, skills

- **R-FLOW-1** Google Play recipes SHALL ship as MCP prompts (`list_prompts`) and as
  `skills/gplay-*/SKILL.md` in the same format as the Apple skills. Minimum set: `release-to-track`,
  `staged-rollout` (halt/complete), `upload-build` (internal app sharing link),
  `store-listing`, `store-graphics`, `release-notes`, `country-availability`, `testers`,
  `device-tiers`, `one-time-products`, `subscriptions`, `region-prices`, `orders-refund`,
  `purchases-subscriptions`, `voided-purchases`, `reply-to-reviews`, `team-access`, `app-recovery`,
  `data-safety`, `vitals-crash-anr`, `error-reports`, `game-services-config`, `integrity-decode`,
  `custom-app`.
- **R-FLOW-2** Each recipe SHALL list inputs, exact operations in order, and "Pitfalls" verified by
  `scripts/verify-live-gplay.mjs` against a real service account where possible; recipes SHALL be
  compiled into server instructions the same way the Apple ones are (`knowledge.rs`, `suggest.rs`).
- **R-FLOW-3** The app SHALL derive "Next steps" for a package from API data only (staged rollout
  in progress, newer build on a test track than in production, listings missing fields, too few
  graphics, draft base plans/offers, products without an active offer, reviews unanswered for 7
  days, crash/ANR anomalies, recent error issues) and link each to the recipe that fixes it.

## 6. Reporting

- **R-VIT-1** Metric sets SHALL be queryable through `call_api` with `TimelineSpec`, `aggregation`,
  `userCohort`, `versionsFilter`, `dimensions`, `metrics`; `get_tool_details` SHALL describe the
  metric set's dimensions and metrics (this API has no Discovery document, so the generator SHALL
  embed a hand-maintained `reporting.json`).
- **R-VIT-2** Anomalies and error issue/report results SHALL carry deep links to the matching Play
  Console pages for the human.

## 7. Errors, quotas, retries

- **R-ERR-1** Google errors SHALL be normalized to
  `{provider: "google-play", api, operation, httpStatus, status, reasons[], message, details[]}`
  (status = `google.rpc` code; reasons from legacy `errors[].reason`; typed `details` kept
  verbatim) and returned as `isError: true` MCP results.
- **R-ERR-2** Client-side rate limiting SHALL apply per quota bucket (Subscriptions, Subscription
  Updates, One-time Purchases, Orders, Voided Purchases, ExternalTransactions, Publishing /
  Monetization / Permissions / Reviews) with a conservative default and env override; 429/500/503
  SHALL be retried with exponential backoff + jitter, honoring `Retry-After`, max 5 attempts;
  400/401/403/404/409 SHALL NOT be retried (401 handled once by R-AUTH-1).
- **R-ERR-3** Frequent failures SHALL map to actionable text in the app: `PERMISSION_DENIED` ->
  grant the service account in Play Console > Users and permissions; app not found -> link the
  Cloud project in Play Console > API access; `INVALID_ARGUMENT` on commit -> run
  `edits.validate`; quota exceeded -> bucket name + Cloud Console quotas link.

## 8. Security and privacy

- **R-SEC-1** Private keys and access tokens SHALL never appear in logs, telemetry, code samples or
  error messages; key material SHALL be zeroized on drop (`zeroize`).
- **R-SEC-2** All traffic SHALL go directly to `*.googleapis.com` (the six API hosts, `oauth2`,
  `storage` for report downloads); no analytics, no third-party servers (same statement as ASC Hub).
- **R-SEC-3** `call_api` SHALL NOT read files except for upload operations inside R-EDIT-4 roots.

## 9. Demo mode

- **R-DEMO-1** The app SHALL offer a demo mode with fixtures for a fictional studio (2 packages,
  4 tracks with releases including a 20 % staged rollout, 3 listing locales, graphics, 2 one-time
  products, 1 subscription with 2 base plans and 1 offer, 12 reviews (3 unanswered), orders, 1 voided
  purchase, 1 crash anomaly, 1 error issue); `call_api` SHALL serve and mutate these fixtures in
  memory exactly like the Apple demo (`demo.rs`).

## 10. Code generation

- **R-CODE-1** Every operation and recipe SHALL render cURL, TypeScript, Swift and Python samples
  against a tiny Google helper (service-account JWT + bearer token); samples SHALL be type-checked
  in CI (`tsc --strict`, `swiftc`) like the Apple ones; Swift RS256 signing SHALL use
  Security.framework (`SecKeyCreateWithData` / `SecKeyCreateSignature`) with a fixed test vector.

## 11. Telemetry

- **R-TEL-1** The activity log SHALL record per call: time, client (env `PLAYHUB_CLIENT`, mirrors
  `ASCHUB_CLIENT`), api, operation, `packageName`, httpStatus, google status, latencyMs, bytes
  up/down (never tokens, never request bodies); the Activity screen SHALL show it live on both
  platforms (reuse `telemetry.rs` / `ActivityStore.swift`).

## 12. Packaging

- **R-PKG-1** The Rust crate SHALL build a second binary `play-mcp` (Google Play only) from the
  shared library; the Apple binary and npm package SHALL keep their behavior unchanged.
- **R-PKG-2** npm: new package `@ggaiteam/google-play-mcp` with the same `install.sh` / Docker /
  tag-driven publish pipeline; crates.io: both binaries from the existing crate (naming is Q5).
- **R-PKG-3** Both binaries SHALL embed their catalogs (`include_str!`) so they stay self-contained.

## 13. iOS app

- **R-IOS-1** Play Console Hub for iOS SHALL reuse ASC Hub's architecture: Keychain-held key, LAN MCP
  server over Streamable HTTP with on-phone approval, `p256-aesgcm` pairing, bearer device tokens,
  idle reaping, Activity, catalog/recipes/code screens.
- **R-IOS-2** Credential onboarding SHALL be: pick the service-account JSON (document picker) ->
  validate (`--check` equivalent) -> list packages -> choose the default package; the app SHALL
  explain the Play Console prerequisites (link the Cloud project, enable the Google Play Android
  Developer API, invite the service account with the right permissions) with deep links.
- **R-IOS-3** The Rust staticlib C ABI (`ffi.rs`) SHALL be extended with a `provider` field in the
  start/check/call payloads; both providers SHALL coexist in one process if Q1 resolves to a merged
  app, otherwise the Play Console Hub target links only the Google catalog.

## 14. macOS app

- **R-MAC-1** Play Console Hub for Mac SHALL be an `LSUIElement` menu-bar app (macOS 13+) that detects
  installed AI CLIs/IDEs and registers the MCP server with per-tool switches, timestamped backups
  and "Restore backup", by sharing ASC Hub's `SourcesMac` through a Swift package (`HubKit`) used by
  both Mac apps.
- **R-MAC-2** Registering SHALL write one server entry per enabled store (e.g. `appstore-connect`
  and `google-play`), each pointing at the bundled helper with its env; toggling off SHALL remove
  exactly our entry.
- **R-MAC-3** Upload roots: the user picks a folder (e.g. where CI drops AABs); the app stores a
  security-scoped bookmark and passes the path in `GPLAY_UPLOAD_ROOTS`; the helper SHALL verify the
  resolved path stays inside the root (symlink-safe).

## 15. App Store readiness

- **R-ASC-1** The app SHALL pass Guideline 2.1 with a demo mode reachable without any key, review
  notes listing accepted file types, no login screens, and no Google Play icon/badge as app icon
  (Google brand guidelines: the words "Google Play" may describe the feature, not the product identity).
- **R-ASC-2** The privacy manifest SHALL declare only what is used; the privacy policy SHALL list
  `*.googleapis.com` as the only added network destination.
- **R-ASC-3** Screenshots (iPhone 6.9", iPad 13", Mac desktop 2560x1600) SHALL be produced with the
  HTML-layout pipeline used for ASC Hub (`shots-mac/src/*.html`).

## 16. Quality

- **R-QA-1** `cargo test` SHALL cover: RS256 JWT against a fixed test key + local token-server mock;
  edit-session resume/expiry/drop; multipart upload to a local axum mock; error normalization; quota
  bucket classification; catalog count and id stability; demo fixtures.
- **R-QA-2** `scripts/verify-live-gplay.mjs` SHALL run a non-destructive smoke against a real
  service account (`edits.insert` + `edits.delete`, `tracks.list`, `listings.list`, `reviews.list`,
  `subscriptions.list`, a metric-set `get`) before each release.
- **R-QA-3** Swift tests SHALL cover `HubKit` ConfigEditor with two server entries and the credential
  import validation.

## Decisions (confirmed 2026-12-02)

- **Q1** Separate app: **Play Console Hub**, bundle `gg.ai.playconsolehub`, sold alongside ASC Hub; both
  Mac apps share the `HubKit` Swift package. (Chosen over a merged "Store Hub" to avoid re-reviewing
  ASC Hub and to isolate risk; a later merge stays cheap because of HubKit.)
- **Q2** Product name: **Play Console Hub**. No Google Play icon/badge in the app icon.
- **Q3** Price: **$1.99 universal purchase** (iOS + Mac), same as ASC Hub.
- **Q4** v1 scope: **all phases A + B + C** (publishing, monetization, orders, purchases, reviews,
  vitals, Play Games Services, Play Integrity, external transactions, generated/system APKs, Cloud
  Storage report download). The catalog is complete from day one; recipes ship with their phase.
- **Q5** npm `@ggaiteam/google-play-mcp`; crates.io keeps one crate (`appstore-connect-mcp`) that
  installs both binaries; a thin alias crate can follow.
- **Q6** Play EMM API (`androidenterprise`) stays excluded.
