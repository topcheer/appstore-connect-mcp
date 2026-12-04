# Google Play Console Hub - design

Status: v1 design, 2026-12-02. Implements `requirements.md`; the method list is
`api-inventory.md`. Follows the conventions proven by ASC Hub (`docs/mobile-app-design.md`,
`apple/ASC_Hub/docs/macos-design.md`) and the Rust crate in `rust/`.

## 1. Product statement

> Play Console Hub puts your Google Play service-account key and every operable Google Play API (206
> operations: publishing, monetization, orders, purchases, reviews, vitals, Play Games, Integrity)
> into the AI agents you already use, from your iPhone or from the Mac menu bar. Open it once, flip
> the switches, done.

Three promises, same as ASC Hub: **detected, not configured** (Mac), **one consent, then
switches**, **nothing else to learn** (the MCP server is bundled; the key never leaves the device).

## 2. What "every operable Google Play API" means

Google splits "Google Play" across several REST APIs with different hosts and scopes. Everything a
developer account can do programmatically is in scope; EMM-only APIs are not.

| API | Host | Scope | Methods | Role in v1 |
|---|---|---|---|---|
| androidpublisher v3 (Developer API) | `androidpublisher.googleapis.com` | `androidpublisher` | 149 | core; all catalogued, recipes by phase |
| playdeveloperreporting v1beta1 (Reporting) | `playdeveloperreporting.googleapis.com` | `playdeveloperreporting` | 25 | vitals / anomalies / error reports; recipes phase B |
| gamesConfiguration v1configuration | `gamesconfiguration.googleapis.com` | `androidpublisher` | 10 | catalogued; recipe phase C |
| gamesManagement v1management | `gamesmanagement.googleapis.com` | `games` | 18 | catalogued; recipe phase C |
| playcustomapp v1 | `playcustomapp.googleapis.com` | `androidpublisher` | 1 | catalogued (managed Google Play) |
| playintegrity v1 | `playintegrity.googleapis.com` | `playintegrity` | 3 | catalogued; recipe phase C |
| androidenterprise v1 (Play EMM) | `androidenterprise.googleapis.com` | `androidenterprise` | 77 | **excluded** (EMM vendors only) |

Inside androidpublisher the 149 methods split into 17 resource groups: `edits` 37, `monetization`
42, `purchases` 16, `inappproducts` 9, `appstoreappsreview` 6, `applications` 5, `apprecovery` 5,
`orders` 4, `systemapks` 4, `users` 4, `externaltransactions` 3, `grants` 3, `reviews` 3,
`appsigning` 2, `appstorecatalog` 2, `generatedapks` 2, `internalappsharingartifacts` 2.

**Console-only gaps** (end of `api-inventory.md`): app creation, content rating, target audience,
ads/health/AI declarations, privacy policy URL, standard App Signing enrolment, store-listing
experiments, pre-registration, managed publishing, release review status. The app shows these as
deep links in "Next steps", never as tools.

## 3. Non-goals (v1)

- No Google Sign-In / user OAuth (restricted-scope verification on Google's side, Apple 4.8 on
  ours). Service-account JSON only.
- No Play EMM (`androidenterprise`) support.
- No auto-pagination, no background report sync; statistics/earnings report download from Cloud
  Storage is a phase-C recipe (`storage.googleapis.com`, extra scope `devstorage.read_only`).
- No server-side state beyond the edit-session registry; only the activity log is persisted.
- No Linux/Windows desktop app; npm / crates.io / Docker cover those.

## 4. Architecture overview

```
            Discovery docs (5 APIs) + reporting.json     skills/gplay-*/SKILL.md   recipes (prompts)
                   |                                            |                         |
     scripts/generate-tools-gplay.py ---------+                 v                         v
                   |                           |        knowledge.rs / suggest.rs (shared)
                   v                           |                 |
     rust/tools.json  (Apple, 1,216)          |                 v
     rust/gplay-tools.json (Google, 206) -----+---> data.rs: ToolsData { tools[..] }  (api field per op)
                                                         |
   +--------------------- rust crate: appstore-connect-mcp (lib) ---------------------------+
   |  provider.rs   trait ProviderApi { base_url, authorize, prepare, normalize_error, ... } |
   |  auth.rs (Apple ES256)          gplay/auth.rs (RS256 JWT assertion, token cache)        |
   |  client.rs (Apple JSON:API)     gplay/http.rs (multipart, streaming, retries)            |
   |  gplay/edits.rs (edit sessions) gplay/error.rs  gplay/quota.rs                           |
   |  mcp.rs (search_apis, get_tool_details, call_api, list_categories, prompts)              |
   |  tools.rs / codegen.rs (provider-aware examples)   telemetry.rs   demo.rs   ffi.rs       |
   +------------------------------------------------------------------------------------------+
          | bin: asc-mcp (Apple)         | bin: play-mcp (Google)       | staticlib (FFI)
          v                              v                              v
   npm @ggaiteam/appstore-connect-mcp    npm @ggaiteam/google-play-mcp   Swift: HubKit (shared)
   crates.io / Docker (both binaries)                                   -> ASC Hub (iOS, Mac) + Play Console Hub (iOS, Mac)
```

Design rule: **one library, two thin binaries**. Apple code paths stay untouched (same catalog,
same behavior); Google support is additive behind a `ProviderApi` trait so the existing tests prove
no regression.

## 5. Key components

### 5.1 Catalog generation - `scripts/generate-tools-gplay.py`

Input: Discovery documents for the five Discoverable APIs (fetched with revisions pinned in
`google-play.discovery-revisions.json` so regeneration is reproducible) plus a hand-maintained
`google-play.reporting.json` (25 methods with metric-set dimensions/metrics) because Google serves
no Discovery document for the Reporting API.

Output: `rust/gplay-tools.json`, same `ToolDef` shape as `tools.json` plus:

```json
{
  "name": "edits_bundles_upload",
  "api": "androidpublisher",
  "method": "POST",
  "path": "/v3/applications/{packageName}/edits/{editId}/bundles",
  "summary": "Uploads a new Android App Bundle to this edit.",
  "category": "androidpublisher.edits.bundles",
  "scopes": ["https://www.googleapis.com/auth/androidpublisher"],
  "pathParams": ["...", "..."], "queryParams": [], "bodySchema": {}, "responseSchema": {},
  "upload": { "kind": "multipart", "mediaTypes": ["application/octet-stream"], "field": "bundle" },
  "quotaBucket": "publishing",
  "dangerous": false,
  "editScoped": true
}
```

Mapping rules:

- `name` = Discovery `flatName` with `.` -> `_`; `category` = `<api>.<resource path>`.
- Params: `location: path` -> pathParams, `location: query` -> queryParams; `required` from the
  Discovery `parameters`. `updateMask` stays an ordinary query param (Google semantics differ from
  JSON:API `data.attributes`; examples must show it).
- Body: `request.body.$ref` resolved recursively (depth <= 6, cycles cut by leaving the `$ref`
  string), enums expanded, HTML stripped, descriptions truncated at 500 chars. Response schema =
  `response.$ref` resolved the same way. `exampleBody` synthesized like `generate-tools.py` does.
- `upload` / `download` from a curated map (10 upload methods, 2 download methods).
- `quotaBucket` from the quota page table (section 5.8); `dangerous` from the curated list in
  R-CAT-5 with a reason string; `editScoped` = name starts with `edits_`.
- `get_tool_details` for metric sets appends `metrics` / `dimensions` from `reporting.json`.

Unit test in `data.rs`: Google ops == 206, no duplicate names across providers, every op has
`api`, `method`, `path`. Refresh cadence: monthly (Google updates Discovery continuously; breaking
changes are announced in release notes); diffs reviewed in PRs.

### 5.2 Provider abstraction - `rust/src/provider.rs`

```rust
pub trait ProviderApi: Send + Sync {
    fn id(&self) -> &'static str;                    // "appstore-connect" | "google-play"
    fn base_url(&self, op: &ToolDef) -> String;      // per op.api
    fn authorize(&self, req: RequestBuilder) -> Result<RequestBuilder>;
    fn prepare(&self, op: &ToolDef, args: &Value) -> Result<PreparedCall>; // path/query/body, uploads, edit session
    fn normalize_error(&self, op: &ToolDef, status: u16, body: &[u8]) -> ToolError;
    fn is_dangerous(&self, op: &ToolDef) -> Option<&'static str>;
    fn quota_bucket(&self, op: &ToolDef) -> &'static str;
}
```

`Mcp` holds `providers: Vec<Box<dyn ProviderApi>>` and dispatches on `op.api`. `search_apis`
searches every loaded catalog (the Apple-only binary loads one). `data.rs` gains
`ToolsData::load(&["tools.json", "gplay-tools.json"])` with the Google file embedded via
`include_str!` (R-PKG-3) and the Apple-only binary ignoring it.

### 5.3 Google authentication - `rust/src/gplay/auth.rs`

- Credentials = the raw Google service-account file (`type: "service_account"`), no transformation:
  `client_email`, `private_key` (PKCS8 PEM), `private_key_id`, `token_uri`, `project_id`.
- JWT: header `{alg: RS256, typ: JWT, kid: private_key_id}`; claims `{iss, sub, aud: token_uri,
  iat, exp: iat + 3600, scope: <union>}`; signed with `jsonwebtoken` (already a dependency; RS256
  through `aws_lc_rs`, `EncodingKey::from_rsa_pem`). **No new crate.**
- Token: `POST token_uri` with `grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`; cached
  `{token, expiresAt}`; refreshed 60 s early; 401 -> refresh once -> retry once.
- Scopes (R-AUTH-4): `https://www.googleapis.com/auth/{androidpublisher, playdeveloperreporting,
  games, playintegrity}`; env `GOOGLE_PLAY_SCOPES` overrides (add `devstorage.read_only` for
  report downloads).
- `--check` (R-AUTH-3): token, then `GET playdeveloperreporting/v1beta1/apps:search`; on 403
  "API not enabled" set `reportingEnabled: false` and skip the listing.
- `zeroize` the key bytes on drop; custom `Debug` masks secrets.

### 5.4 HTTP - `rust/src/gplay/http.rs`

- `reqwest` gains features `multipart` and `stream` (existing dependency, feature flags only).
- Uploads: `filePath` -> `tokio::fs::File` wrapped in a streaming body with known length (so
  `Content-Length` is sent), media type from the curated map (AAB/APK `application/octet-stream`,
  images `image/png|jpeg`, deobfuscation `application/octet-stream`); `contentBase64` decoded in
  memory (<= 20 MiB). Per-request timeout: none for bodies > 50 MB, otherwise 120 s (Google
  recommends >= 2 min for bundle uploads).
- Downloads (`generatedapks.download`, `systemapks.variants.download`): stream to
  `<downloadRoot>/<fileName>` (root from `GPLAY_UPLOAD_ROOTS`), SHA-256 while writing, return
  `{path, bytes, sha256}`.
- Retries (R-ERR-2): 429/500/503 -> backoff 0.5 s * 2^n + jitter, cap 8 s, max 5 attempts, honor
  `Retry-After`; never retry 400/401/403/404/409; uploads retried only when the server closed the
  connection before any response (the edit still exists, so a re-upload is safe).
- JSON bodies pass through; 25 KB truncation with `truncated: true` as today.

### 5.5 Edit sessions - `rust/src/gplay/edits.rs`

Google publishing is transactional: `edits.insert` returns an `editId`; uploads, tracks, listings,
images and testers all mutate that edit; nothing is live until `edits.commit`. MCP calls are
stateless, so the server keeps a small registry so an agent does not have to thread `editId` by hand.

```
           edits_insert (packageName)
 [none] -------------------------> [open] --tracks/listings/images/upload--> [open]
    ^                               |   ^                                     |
    |     commit / delete /         |   | 404 "invalid editId"               | validate
    |     idle > 2h                 v   |                                     v
    +----------------------------- [none] <--- (session dropped, error passed) [open]
```

Rules (R-EDIT-2): key = `packageName`; an explicit `editId` always wins; `commit` and `delete`
clear; TTL 2 h from `lastUsedAt`; a 404 drops the session and returns Google's error (no silent
re-creation, which could duplicate a release). `edits_insert` returns
`{id, expiryHint: "<RFC3339>", resumed: false}`. Workflows create, validate and commit internally
and `edits.delete` on failure. Commit warnings (e.g. `changesNotSentForReview`) are returned as
`warnings[]` next to the body.

### 5.6 Upload roots and binary parameters

- `GPLAY_UPLOAD_ROOTS=/Users/me/builds:/private/var/folders/.../Uploads` (colon-separated).
- `filePath` must be absolute; the server canonicalizes it (symlinks resolved) and requires the
  result to start with one of the roots; otherwise `ToolError { code: "PATH_NOT_ALLOWED" }` before
  any network call (R-SEC-3, R-EDIT-4).
- The Mac app adds a security-scoped bookmark root when the user picks a folder (R-MAC-3); the iOS
  app passes its `tmp/Inbox` (document-picker imports) as the only root.

### 5.7 Error model - `rust/src/gplay/error.rs`

Google REST errors come in two shapes, often both at once:

```json
{ "error": { "code": 400, "message": "Invalid request.",
             "errors": [ { "message": "...", "domain": "androidpublisher", "reason": "invalidRequest" } ],
             "status": "INVALID_ARGUMENT",
             "details": [ { "@type": "type.googleapis.com/google.rpc.BadRequest", "fieldViolations": [...] } ] } }
```

Normalization (R-ERR-1): `{provider: "google-play", api, operation, httpStatus: error.code,
status: error.status, reasons: [errors[].reason], message, details}`. `details` are kept verbatim
because workflows key off `@type` (`BadRequest.fieldViolations` names the wrong field of a
subscription). Frequent mappings for the UI (R-ERR-3) live in `knowledge.rs` next to the Apple
error hints.

### 5.8 Quotas - `rust/src/gplay/quota.rs`

Published quotas (developers.google.com/android-publisher/quotas): **3,000 queries/minute per
bucket**, buckets independent: Subscriptions (excluding updates), Subscription Updates
(cancel/defer/revoke), One-time Purchases, Orders, Voided Purchases, ExternalTransactions, and
Publishing / Monetization / Permissions / Reply-to-reviews. The Reporting API has its own project
quota in Cloud Console.

Implementation: a token bucket per bucket name in the server process (default 30 req/min per
bucket, 10 req/min for Reporting; env `GOOGLE_PLAY_QPM_<BUCKET>` overrides), checked before the
request; the generator tags every op with its bucket (5.1). 429 can still arrive from other
clients in the same project -> retry path in 5.4.

### 5.9 MCP surface (`mcp.rs` changes)

- Same four tools. `search_apis` gets an optional `provider` filter (\"appstore-connect\" |
  \"google-play\"); `get_tool_details` / `call_api` take the op `name` (ids are unique across
  catalogs).
- `list_categories` returns `<api>.<resource>` categories (e.g. `androidpublisher.edits.tracks`,
  `reporting.vitals.crashrate`, `gamesmanagement.achievements`).
- `list_prompts` returns the recipes of 5.10; server instructions (compiled from `knowledge.rs`)
  get a \"Google Play\" section: edit transaction model, uploads via `filePath`, `confirm: true`
  for dangerous ops, `pageToken` pagination, scope requirements.
- `call_api` argument validation for uploads: exactly one of `filePath` / `contentBase64`.

### 5.10 Recipes and skills (phase = when the recipe ships; the operations exist from day one)

| Skill id | Operations (in order) | Phase |
|---|---|---|
| `gplay-release-to-track` | `edits_insert` -> `edits_bundles_upload` (or `edits_apks_list`) -> `edits_tracks_update` (versionCodes, status completed, releaseNotes) -> `edits_validate` -> `edits_commit` | A |
| `gplay-staged-rollout` | `edits_tracks_get` -> `edits_tracks_update` (`status: inProgress`, `userFraction` / `halted` / `completed`); `applications_tracks_releases_list` for history | A |
| `gplay-upload-build` | `internalappsharingartifacts_uploadbundle` / `uploadapk` -> share URL; `generatedapks_list` + `download` | A |
| `gplay-store-listing` | `edits_listings_list` / `get` -> `edits_listings_patch` per language (title, short/long description, video, contact) -> `edits_commit` | A |
| `gplay-store-graphics` | `edits_images_upload` per `imageType` (`icon`, `featureGraphic`, `phoneScreenshots`, `sevenInchScreenshots`, `tenInchScreenshots`, `tvScreenshots`, `wearScreenshots`, `tvBanner`) -> `edits_images_list` / `deleteall` | A |
| `gplay-release-notes` | `edits_tracks_get` -> `edits_tracks_update` with `releaseNotes[{language, text}]` -> `edits_commit` | A |
| `gplay-country-availability` | `edits_countryavailability_get` (+ `restrictedPaymentCountries` on products) | A |
| `gplay-testers` | `edits_testers_get` -> `edits_testers_update` (googleGroups; the API does not support email lists) | A |
| `gplay-reply-to-reviews` | `reviews_list` (pageToken, `translation`) -> `reviews_reply` | A |
| `gplay-one-time-products` | `monetization_onetimeproducts_list`/`get`/`batchGet` -> `batchUpdate` -> `purchaseOptions_batchUpdateStates` -> `purchaseOptions_offers_activate` (pre-order offer included); legacy `inappproducts_*` | B |
| `gplay-subscriptions` | `monetization_subscriptions_create`/`patch` -> `basePlans_activate` / `basePlans_batchUpdateStates` -> `basePlans_offers_create` -> `offers_activate` -> `basePlans_migratePrices` -> `subscriptions_archive` | B |
| `gplay-region-prices` | `monetization_convertRegionPrices` -> write `regionalConfigs` | B |
| `gplay-orders-refund` | `orders_get` / `orders_batchget` -> `orders_reviewrefund` / `orders_refund` (dangerous) | B |
| `gplay-purchases-subscriptions` | `purchases_subscriptionsv2_get` -> `revoke` / `cancel` / `defer` / `scheduleplantransition` / `activateoffertargeting`; legacy `purchases_subscriptions_*`; `purchases_products_get/acknowledge/consume` | B |
| `gplay-voided-purchases` | `purchases_voidedpurchases_list` | B |
| `gplay-device-tiers` | `applications_deviceTierConfigs_list` / `create` -> `edits_tracks_update` (`deviceTierConfigId`) | B |
| `gplay-app-recovery` | `apprecovery_create` -> `apprecovery_addTargeting` -> `apprecovery_deploy` / `cancel` / `list` | B |
| `gplay-data-safety` | `applications_dataSafety` (Safety Labels declaration) | B |
| `gplay-team-access` | `users_create` / `list` / `patch` (account) + `grants_create` / `patch` (per app) | B |
| `gplay-vitals-crash-anr` | metric-set `get` (describe) -> `query` (crashRate, anrRate, slowStartRate, lmkRate, ...) with TimelineSpec | B |
| `gplay-error-reports` | `vitals_errors_issues_search` -> `vitals_errors_reports_search`; `anomalies_list`; `apps_fetchReleaseFilterOptions` | B |
| `gplay-game-services-config` | `achievementConfigurations_*`, `leaderboardConfigurations_*`; `gamesManagement` resets / `players_hide` | C |
| `gplay-integrity-decode` | `v1_decodeIntegrityToken` / `decodePcIntegrityToken` / `deviceRecall_write` | C |
| `gplay-custom-app` | `accounts_customApps_create` (managed Google Play) | C |
| `gplay-external-transactions` | `externaltransactions_createexternaltransaction` / `get` / `refund` | C |
| `gplay-generated-apks` | `generatedapks_list` -> `download`; `systemapks_variants_*` (OEM images) | C |
| `gplay-reports-download` | Cloud Storage JSON API `pubsite_prod_rev_*` `stats/` + `earnings/` (scope `devstorage.read_only`) | C |
| catalog-only | `appsigning_enrollApp` / `rotateAppSigningKey` (self-hosted Cloud KMS only), `appstoreappsreview_*` + `appstorecatalog_*` (Google Play hosted app store, experimental), `edits_deobfuscationfiles_upload`, `edits_expansionfiles_*` | - |

SKILL.md format = the Apple one: frontmatter (`name`, `description`, `license`, `compatibility`,
`metadata.source: \"google-play-mcp\"`), \"Every operation below is called through `call_api`...\",
`## Inputs`, `## Steps`, `## Pitfalls`. `scripts/build-skills.mjs` exports them.

### 5.11 "Next steps" derivation (app, R-FLOW-3)

| Observed (from API data) | Next step -> recipe |
|---|---|
| production release `status: inProgress`, `userFraction < 1` | "Staged rollout at N%" -> `gplay-staged-rollout` |
| a test track has a higher `versionCode` than production | "Promote build N" -> `gplay-release-to-track` |
| any listing locale missing `title` or `fullDescription` | "Complete store listing (locales)" -> `gplay-store-listing` |
| default locale has < 2 `phoneScreenshots` | "Add phone screenshots" -> `gplay-store-graphics` |
| subscription base plan `state: DRAFT` or offer `state: DRAFT` | "Activate base plan / offer" -> `gplay-subscriptions` |
| one-time product with no active purchase-option offer | "Activate offer" -> `gplay-one-time-products` |
| review with no `reply.text` created in the last 7 days | "N unanswered reviews" -> `gplay-reply-to-reviews` |
| `anomalies_list` returns crash / ANR / LMK anomalies | "Vitals anomaly" -> `gplay-vitals-crash-anr` |
| `errorIssues` with an `activePeriod.recent` window | "Top error issue" -> `gplay-error-reports` |
| gaps that have no API (console-only table) | "Done in Play Console" + deep link |

### 5.12 Code generation (`codegen.rs`)

Provider-aware templates. cURL: `curl -H "Authorization: Bearer $(gplay_token)" ...`. Helpers:

- TypeScript: `google-auth-library` (`GoogleAuth` from the service-account JSON) + `client.request`.
- Python: `google.oauth2.service_account.Credentials.from_service_account_file` + `requests`.
- Swift: tiny `GoogleJWT.swift` (Security.framework RS256) + `URLSession`; type-checked in CI with a
  fixed PKCS8 test key and a known-good JWT vector (PKCS1 v1.5 signatures are deterministic, so a
  vector test is possible).

### 5.13 Demo fixtures (`demo.rs`)

`demo.rs` becomes provider-keyed: `fixtures/appstore.json` (existing) and `fixtures/google-play.json`
built to R-DEMO-1: packages `dev.fixture.app` / `dev.fixture.clock`; tracks `internal`, `alpha`,
`beta`, `production` with releases (production 20 % staged); listings `en-US` / `de-DE` / `ja-JP`;
images; one-time products `coins_small` / `coins_big`; subscription `premium_monthly` with base plans
`premium-monthly` / `premium-yearly` and offer `intro-50`; reviews with 3 unanswered; orders; one
voided purchase; one crash anomaly; one error issue; metric-set `get`/`query` fixtures for 7 days.
Mutations (`edits_*`, `reviews_reply`, `subscriptions_*`) update the in-memory state exactly like the
Apple demo, so the full release workflow can be rehearsed with no key.

### 5.14 Telemetry

`telemetry.rs` `Event` gains `provider` and `api` fields (`packageName` goes in the existing
`resource` field). `ActivityStore.swift` groups by provider; the Mac Activity window gets a
"Google Play / App Store" segmented filter. Bodies and tokens are never logged (R-TEL-1).

## 6. Data models

```rust
// gplay/auth.rs
pub struct ServiceAccount {            // raw Google JSON, parsed leniently
    pub project_id: String,            // "project_id"
    pub client_email: String,          // "iss"/"sub"
    pub private_key: Zeroizing<String>,// PKCS8 PEM
    pub private_key_id: Option<String>,// "kid"
    pub token_uri: String,             // default https://oauth2.googleapis.com/token
}
pub struct TokenCache { inner: Mutex<Option<(String, Instant)>> }

// gplay/edits.rs
pub struct EditSession { edit_id: String, package: String, created_at: Instant, last_used: Instant, ops: u32 }
pub struct EditRegistry { sessions: Mutex<HashMap<String /*package*/, EditSession>> }

// gplay/error.rs
pub struct GoogleError { api: String, operation: String, http_status: u16, status: Option<String>,
                         reasons: Vec<String>, message: String, details: Vec<Value> }

// provider.rs
pub enum PreparedBody { Json(Value), Upload { path: PathBuf, media_type: &'static str, field: &'static str }, None }
pub struct PreparedCall { url: String, method: Method, query: Vec<(String, String)>, body: PreparedBody,
                          op: ToolDef, is_download: bool }
```

`credentials.json` written by the app (helper side, mirrors the Apple file):

```json
{ "provider": "google", "serviceAccount": { "type": "service_account", "project_id": "...",
  "client_email": "...@...iam.gserviceaccount.com", "private_key": "<PKCS8 PEM text>",
  "private_key_id": "...", "token_uri": "https://oauth2.googleapis.com/token" },
  "scopes": ["https://www.googleapis.com/auth/androidpublisher"] }
```

`gplay-tools.json` top level mirrors `tools.json`: `{ "$comment", "provider": "google-play",
"apiVersions": { "androidpublisher": "v3#20261203", ... }, "stats": {...}, "categories": [...],
"tools": [...] }`.

FFI payload (`ffi.rs`, backward compatible): `asc_server_start`, `asc_check_credentials`,
`asc_call` accept an extra optional `"provider": "google-play"` plus `credentials` object; absent ->
Apple, exactly as today.

MCP registration written by the Mac app (`ConfigEditor`, R-MAC-2):

```json
"google-play": { "command": "/Applications/Play Console Hub.app/Contents/Resources/play-mcp",
  "args": [], "env": { "GOOGLE_PLAY_SERVICE_ACCOUNT_FILE": "<container>/credentials.json",
                       "GPLAY_UPLOAD_ROOTS": "<bookmarked folder>", "PLAYHUB_CLIENT": "cursor" } }
```

## 7. Error handling

### 7.1 Normalization and transport

| Case | Handling |
|---|---|
| 400 `INVALID_ARGUMENT` | not retried; `details[].fieldViolations` surfaced in `message` |
| 401 | refresh token once, retry once, then `AUTH_FAILED` with `--check` hint |
| 403 `PERMISSION_DENIED` | not retried; hint: grant the service account in Play Console > Users and permissions |
| 403 API not enabled | hint: enable the API in Cloud Console + link the project in Play Console > API access |
| 404 app not found | hint: package name or project link |
| 404 invalid editId | drop the edit session, return the error (R-EDIT-2) |
| 409 | not retried (state conflict; re-read the resource) |
| 429 | retry with backoff (5.4); then `QUOTA_EXCEEDED` with bucket name |
| 5xx | retry with backoff; then `GOOGLE_SERVER_ERROR` |
| upload: connection closed before response | retry once (safe inside an open edit) |
| local: path outside roots | `PATH_NOT_ALLOWED` before any network call |
| local: `filePath` and `contentBase64` both set, or file > 20 MiB base64 | `INVALID_ARGUMENT` (local) |
| timeout | `TIMEOUT` after 120 s (uploads > 50 MB: no client timeout, 10 min hard cap) |

### 7.2 Quota buckets (from the published table)

| Bucket | Operations |
|---|---|
| `subscriptions` | `purchases_subscriptions_*`, `purchases_subscriptionsv2_get` |
| `subscription_updates` | `cancel`, `defer`, `revoke` (v1 and v2) |
| `one_time_purchases` | `purchases_products_*`, `purchases_productsv2_*` |
| `orders` | `orders_*` |
| `voided_purchases` | `purchases_voidedpurchases_list` |
| `external_transactions` | `externaltransactions_*` |
| `publishing` | everything else in androidpublisher (edits, listings, images, tracks, monetization products, reviews, users, grants, ...) |
| `reporting` | all Reporting methods |

### 7.3 User-facing text

`knowledge.rs` gains a `GOOGLE_ERROR_HINTS` table keyed by `(status, reason)` used by `suggest.rs`
to append "what to do next" to a failed `call_api`, and by the iOS app to render the hint.

## 8. Security

- Key bytes and tokens in `Zeroizing` buffers; no `Debug` dump of credentials; logs redact
  `Authorization` headers (already true for Apple).
- Network destinations added to the macOS/iOS sandbox: `androidpublisher`, `playdeveloperreporting`,
  `gamesconfiguration`, `gamesmanagement`, `playcustomapp`, `playintegrity`, `oauth2`,
  `storage.googleapis.com`. The helper keeps its single `com.apple.security.network.client`
  entitlement; the Mac app keeps the "only the helper talks to the network" model.
- Upload roots are enforced by canonical path prefix; `..` segments rejected; symlinks resolved
  before the check.
- No Google branding in the icon; "Google Play" appears only as a feature description (R-ASC-1).

## 9. Apps

### 9.1 HubKit - shared Swift package

Extract from `apple/ASC_Hub/Sources` (iOS) and `SourcesMac` (Mac) the code that is store-agnostic:

```
apple/HubKit/Sources/HubKit/
  Core/CredentialStore.swift      (Keychain, provider-keyed items)
  Core/ConfigEditor.swift         (JSON / TOML / YAML writers, backups; N server entries)
  Core/Detector.swift             (installed AI CLIs / IDEs)
  Core/ToolRegistry.swift         (catalog search via FFI)
  Core/ActivityStore.swift        (telemetry events, provider filter)
  Core/GoogleOnboarding.swift      (service-account JSON validation, Play Console deep links)
  Mac/ActivityWindow.swift  Mac/SetupView.swift  Mac/ToolRow.swift  Mac/KeyEditor.swift  Mac/PopoverView.swift
apple/HubKit/Package.swift  (local package, referenced from project.yml `packages:`)
```

ASC Hub keeps its bundle id and target; Play Console Hub is a second pair of targets on the same package.
XcodeGen `project.yml` gains `packages: HubKit: path: apple/HubKit`.

### 9.2 iOS Play Console Hub (`gg.ai.playconsolehub`, Q1)

Same five tabs as ASC Hub: Today (next steps for the chosen package), Tools (206 operations +
recipes), Activity, Code, Settings. Onboarding: document picker -> validate -> packages -> pick
default. LAN server, pairing and approvals are inherited unchanged (`mobile.rs`), with the
provider field in the FFI payloads.

### 9.3 macOS Play Console Hub

Same menu-bar app, same switches. Differences: the tool list writes one entry per enabled store
(R-MAC-2); a "Builds folder" picker feeds `GPLAY_UPLOAD_ROOTS`; the popover shows the chosen
package's production status and staged rollout %.

### 9.4 Sandbox, entitlements, manifests

- `Play_HubMac.entitlements`: App Sandbox (user-selected read-only for the builds folder, network
  client), hardened runtime, same helper-embedding script (`embed-helper.sh` becomes provider-aware,
  embedding `play-mcp`).
- `PrivacyInfo.xcprivacy`: UserDefaults (CA92.1) only.
- Privacy policy (`docs/privacy-policy.md`): add `*.googleapis.com` as the only new destination.

### 9.5 App Store review notes

Explain in the notes: what the app does; how to review without a key (demo mode + catalog + `tools/list`
against the bundled server); why the service-account JSON is requested (file types accepted:
`application/json` from Google Cloud); that no Google account login is used. Attach 4 screenshots
per form factor produced from the HTML pipeline (`shots-mac/src/*.html` reused with Play Console Hub copy).

## 10. Packaging and release

| Artifact | Name | Notes |
|---|---|---|
| Rust binaries | `asc-mcp` (Apple, unchanged) + `play-mcp` (Google) | same crate `appstore-connect-mcp`; `cargo install` installs both |
| npm | `@ggaiteam/google-play-mcp` (new wrapper) | same `install.sh` pattern, optional platform binaries |
| crates.io | keep `appstore-connect-mcp`; publish a thin `google-play-mcp` crate later if discoverability needs it (Q5) | the lib is already `rlib` |
| Docker | `ghcr.io/topcheer/appstore-connect-mcp` (unchanged) + `...:gplay` tag | same Dockerfile with `BIN=play-mcp` |
| Skills | `skills/gplay-*/` exported into both npm packages | `build-skills.mjs` |
| Mobile | Play Console Hub iOS + Mac, universal purchase | tag `playhub-v1.0.0` |

Release order: server (npm + crates + Docker) -> skills -> Mac app -> iOS app, each gated by
`verify-live-gplay.mjs`.

## 11. Testing strategy

| Layer | Tests |
|---|---|
| Catalog | count == 206, unique ids, every op has api/method/path, dangerous flags present, quota bucket present |
| Auth | RS256 JWT vector (fixed test key), token exchange against a local axum token server, 401 refresh-once, `--check` with Reporting disabled |
| Edits | resume newest, explicit editId wins, TTL expiry, 404 drops session, commit clears |
| Uploads | multipart to a local axum mock (bundle + image), path outside roots rejected, base64 limit, media types |
| Errors | normalization of both Google error shapes, retry policy matrix (429/500/503 vs 4xx) |
| Quota | bucket classification for every op (table-driven), token bucket blocks at limit |
| Demo | fixture count per R-DEMO-1, mutation applies, release workflow rehearsed end to end |
| Swift | HubKit ConfigEditor with two server entries; GoogleOnboarding validates/mocks the Google JSON |
| Live | `verify-live-gplay.mjs`: edits.insert + delete, tracks.list, listings.list, reviews.list, subscriptions.list, crashRate metric-set get |

## 12. Phased delivery (all phases are v1; the order minimizes risk)

- **Phase A - server core (2 weeks):** generator + 206 ops catalogued; RS256 auth; `call_api` for
  Google; errors; quotas; edit sessions; bundle/apk/image uploads; downloads; phase-A recipes;
  demo; tests; npm / crates / Docker / skills.
- **Phase B - monetization + vitals + operations (1 week):** phase-B recipes, Next-steps rules,
  Reporting metric-set descriptions, error hints, Mac/iOS provider filter in Activity.
- **Phase C - long tail (1 week):** Play Games, Integrity, custom app, external transactions,
  generated/system APKs, Cloud Storage reports download; catalog-only ops documented.
- **Phase D - apps (2 weeks):** HubKit extraction, macOS Play Console Hub, iOS Play Console Hub, screenshots,
  App Store submission.

## 13. Decisions (confirmed 2026-12-02)

| # | Question | Decision |
|---|---|---|
| Q1 | Separate app or merged into ASC Hub? | Separate **Play Console Hub** (`gg.ai.playconsolehub`); ASC Hub untouched; `HubKit` shared by both Mac apps. |
| Q2 | Name / icon under Google brand rules | Name **Play Console Hub**; icon must not mimic the Play triangle; "Google Play" only as a feature description. |
| Q3 | Price | $1.99 universal purchase, same as ASC Hub. |
| Q4 | Reporting / Games / Integrity recipes in v1? | **Yes, all in v1**: phases A, B and C are delivery order, not scope cuts. |
| Q5 | npm / crates naming | npm `@ggaiteam/google-play-mcp`; crates.io keeps one crate installing both binaries; thin alias crate later if needed. |
| Q6 | EMM excluded? | Yes; the catalog landing text links to the EMM API docs. |

## Appendix A - operation naming examples

| Discovery | Operation id | Category |
|---|---|---|
| `edits.tracks.update` | `edits_tracks_update` | `androidpublisher.edits.tracks` |
| `edits.bundles.upload` | `edits_bundles_upload` | `androidpublisher.edits.bundles` |
| `monetization.subscriptions.basePlans.offers.activate` | `monetization_subscriptions_basePlans_offers_activate` | `androidpublisher.monetization.subscriptions.basePlans.offers` |
| `applications.dataSafety` | `applications_dataSafety` | `androidpublisher.applications` |
| `vitals.crashrate.query` (Reporting) | `vitals_crashrate_query` | `reporting.vitals.crashrate` |
| `achievementConfigurations.insert` (gamesConfiguration) | `achievementConfigurations_insert` | `gamesconfiguration.achievementConfigurations` |
| `achievements.resetAllForAllPlayers` (gamesManagement) | `achievements_resetAllForAllPlayers` | `gamesmanagement.achievements` |

## Appendix B - references

- Discovery documents: `https://<api>.googleapis.com/$discovery/rest?version=<v>` for androidpublisher
  v3, gamesConfiguration v1configuration, gamesManagement v1management, playcustomapp v1,
  playintegrity v1 (revisions pinned in `google-play.discovery-revisions.json`).
- Reporting REST reference: `developers.google.com/play/developer/reporting/reference/rest`
  (v1beta1; no Discovery document).
- Authorization (service account + OAuth 2.0 web server flow): `developers.google.com/android-publisher/authorization`.
- Quotas: `developers.google.com/android-publisher/quotas` (3,000 qpm per bucket).
- Tracks / releases: `developers.google.com/android-publisher/tracks`.
