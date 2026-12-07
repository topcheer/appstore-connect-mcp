# MS Store Hub - task list

Source of truth for the third hub app (iOS + Mac, bundle `gg.ai.msstorehub`):
the same SwiftUI sources as ASC Hub / Play Console Hub. iOS switches on the
`HubStore` Info.plist key (`microsoft-store`), Mac on its per-target entry point
(`SourcesMS`: `HubModel(server: .microsoftStore)`); both embed `msstore-mcp`.
Requirements are the hub ones (R-IOS-1..3, R-MAC-1..3, R-SEC-2, R-ASC-1..3 in
`specs/google-play-hub/design.md`) restated for the Microsoft Store.

## Phase A - Core (what the app needs from the Rust side)

- [x] A1. `msstore-mcp` reads the Azure AD triple from `MICROSOFT_STORE_CREDENTIALS_FILE`
  or the hub container (`~/Library/Application Support/MS Store Hub/azure-ad.json`, or
  the sandboxed container of `gg.ai.msstorehub`), so the client configs the Mac app
  writes never carry the client secret; the activity log lands in the same container
  (R-SEC-2, R-MAC-1). Verify: `cargo test` (cli unit tests) + signed Mac build calls
  `--check` through the file.
- [x] A1b. `MCP_DEMO=1 msstore-mcp --check` answers from the fixture world (`via:
  "demo"`), no network (R-DEMO-1). Verify: `microsoft_check_in_demo_mode_answers_from_
  the_fixtures` (cli.rs) and the helper embedded in the built Mac bundle.
- [x] A2. `asc_list_apps` lists the account's apps for the Microsoft provider in live and
  demo mode (`applications_list`, id / primaryName / packageFamilyName) (R-IOS-2).
  Verify: `microsoft_provider_serves_its_catalog_and_apps` (ffi.rs).
- [x] A3. Code generation for the 32 Store operations and the 6 recipes: absolute URLs,
  Azure AD client-credential helpers (`MSStoreAuth.swift`, `msstore.ts`,
  `msstore-token.sh`, `msstore.py`), and the archive upload as a PUT of the ZIP to
  the SAS URL. Verify: `microsoft_snippets_use_the_store_host_and_bearer_helpers`,
  `microsoft_helpers_and_snippets_compile_when_toolchains_exist` (codegen.rs:
  `swiftc -typecheck`, `tsc --strict`, `py_compile`).
- [x] A4. `rust/build-macos.sh --ms` builds the universal `Prebuilt/msstore-mcp` with its
  embedded `Config/msstore-mcp-Info.plist`; `embed-helper.sh` knows the helper.

## Phase B - HubKit (Mac menu-bar app)

- [x] B1. `McpServer.microsoftStore`: entry `microsoft-store`, helper `msstore-mcp`,
  copy per store; `ConfigEditor` writes/unregisters/inspects the third entry in every
  client format (R-MAC-1). Verify: `MicrosoftStoreTests` (JSON, TOML, YAML, snippets,
  helper recognition).
- [x] B2. `MicrosoftCredentialStore` + `MicrosoftOnboarding`: Azure AD triple validated
  locally (GUID tenant and client ids), verified through `msstore-mcp --check`, kept as
  a 0600 file in the app container; key editor form, popover and setup copy (R-MAC-2).
  Verify: `MicrosoftStoreTests` (validation, check report, default app).
- [x] B3. `MSStoreHubMac` target (`gg.ai.msstorehub`, LSUIElement, `Config/MSStoreHub.entitlements`,
  `ResourcesMS` with its own icon and privacy manifest, `HELPER_NAME=msstore-mcp`).
  Verify: `xcodebuild` builds the target and the signed bundle holds the helper.

## Phase C - iOS app

- [x] C1. `Store.microsoftStore` + `MicrosoftOnboarding` + `MicrosoftKeySheet`: onboarding
  (prerequisites -> tenant / client / secret -> verify -> apps), restore from the
  Keychain, Settings rows, Today card, pairing help and code panel per store (R-IOS-1,
  R-IOS-2, R-IOS-3). Verify: simulator run in demo mode; `MicrosoftOnboarding` checks.
- [x] C2. `MSStoreHub` target (`gg.ai.msstorehub`, `ResourcesMSIOS`, `HubStore =
  microsoft-store`, local-network usage text, privacy manifest).

## Phase D - Release (runbook: `docs/release-handover.md`, Track D)

- [x] D1. Scripts take `--ms`: `profiles.mjs`, `archive-appstore.sh`,
  `scripts/archive-macos.sh`, `run-sim.sh`; store copy `store/listing-ms.json`,
  `store/ms-store-hub.md`, `store/ms-store-hub.ids.json`; `aschub-metadata.mjs --ms`.
- [x] D2. Privacy policy (`docs/privacy-policy.md`) and README updated.
- [x] D3. Bundle id + profiles (`node scripts/profiles.mjs dev|ios|store --ms`).
  `gg.ai.msstorehub` is registered as UNIVERSAL (`43G93KUX6X`, "MS Store Hub");
  ACTIVE profiles: `gg.ai.msstorehub Mac Development` (`2BP3T26765`, installed on
  the build Mac), `gg.ai.msstorehub AppStore` (iOS, `Y4LXFY259K`) and
  `gg.ai.msstorehub Mac AppStore` (`9HDAU9LMK2`) - all three carry a certificate
  whose private key is on the build Mac. Not owner-blocked after all: the
  `APP_STORE_CONNECT_*` variables are not exported in the agent shell, but the key
  config is on the build Mac (Track B prerequisites of the runbook).
- [x] D4. App Store record, created by the owner in the web UI on 2026-12-07 (seen
  through the API at 19:40): app `6844009904` "MS Store Hub", SKU `mstorehub`
  (lowercase, as typed), version 1.0 for IOS (`43a89b04-9a82-407f-98f6-16c44ccbac19`)
  and MAC_OS (`b695dfcd-9c88-4983-aeca-a837c876dd8a`), appInfo
  `c99b3c43-c92a-4359-92e7-04f8888de74b` with the age rating set; the owner also
  published App Privacy. The API could not have done it: Apple's `apps` collection
  has no create endpoint ("Don't use this API to create new apps"), and the form
  only lists registered bundle ids, so D3 had to come first (the owner's first
  attempt found none). Ids are in `store/ms-store-hub.ids.json`; the metadata
  script does not read `macVersion` itself, so the Mac listing needs
  `ASC_PLATFORM=MAC_OS ASC_VERSION=<macVersion>`.
- [ ] D5. **In progress (ggops), unblocked by D4.** Archive + upload both platforms,
  metadata, screenshots, submit (R-ASC-1..3). ggops has the ids and is producing
  `screenshots-ms/` and the archives. The last gate before review is cleared: on
  the owner's request `main` was pushed at 19:5x (`f0bdde4..70d6001`), and the
  privacy policy URL (`blob/main/docs/privacy-policy.md`) returns HTTP 200 with
  the Microsoft section (5 mentions), so `--ms text` and submit are no longer
  held. ggops reports the build and submission ids back.
  **State at 22:00:** iOS 1.0.0 (1) submitted (reviewSubmission `9180ba51-…`,
  WAITING_FOR_REVIEW - ggops, 20:45). The macOS build 1 (`c8fc53b7-…`) is uploaded
  but deliberately **not submitted**: its in-app key check was broken (see "In-app
  key verification" in the verification log). The fix is on `main` and
  `Prebuilt/msstore-mcp` carries it, so macOS needs one more archive as
  **build 2** (1.0.0 (2)) before ggops attaches and submits it.
## Not in this release

- Credential relay over pairing (the Mac bridge sending the Azure AD triple): the
  credentials are entered in the app; `mobile.rs` has no Microsoft handoff yet.
- A production-status line in the Mac popover (`msstore-mcp --status`): not implemented.
- A next-steps engine for the Store: Today lists the recipes instead.

## Verification log (2026-12-07)

Everything below ran against the final source, after one rebuild of the iOS
xcframework and the three macOS helpers (`./rust/build-ios.sh`,
`rust/build-macos.sh --force --ms|--play|<none>`).

| Check | Result |
|---|---|
| `cargo test --lib` (full Rust suite, incl. the Microsoft codegen + snippet compile tests) | 144 passed, 0 failed |
| `MCP_DEMO=1 msstore-mcp --check` (binary embedded in the built Mac bundle) | `ok: true`, `via: "demo"`, the two Contoso apps, no network |
| `xcodebuild test -scheme ASC_HubMac` (Mac hub + HubKit, incl. `MicrosoftStoreTests`) | 37 passed, 0 failed (29 existing + 8 new) |
| `MSStoreHubMac` target build (Xcode signing off, helper signed by the embed script with the local development identity) | builds; `Contents/Resources/msstore-mcp` signed `gg.ai.msstorehub`, sandbox + network.client, bound Info.plist, `codesign --verify --deep --strict` OK |
| `xcodebuild -scheme MSStoreHubMac -configuration Debug build` with the real `gg.ai.msstorehub Mac Development` profile (added once D3 existed) | BUILD SUCCEEDED; `MS Store Hub.app` is `gg.ai.msstorehub` / `EGZFS7M525`, app-sandbox + network.client, the embedded profile carries this Mac, `codesign --verify --deep --strict` OK, the helper verifies, the app launches and quits cleanly |
| Static pre-flight of the `--ms` archive scripts (no archive run here: D5 belongs to ggops and Transporter needs the app record) | both scripts name the registered scheme, bundle id and profiles (`gg.ai.msstorehub AppStore` / `gg.ai.msstorehub Mac AppStore`, both installed where Xcode looks); after name normalisation the `MSStoreHub` and `MSStoreHubMac` targets equal the released `PlayConsoleHub` siblings (only the local-network usage text differs); installer identity valid; `Prebuilt/msstore-mcp` and the iOS xcframework are newer than every Rust source (true when checked; the format-only commit that followed touched no logic, so the embedded helper was not rebuilt) |
| `./run-sim.sh --ms` (iOS, Debug, simulator `MSHub-Test`) | builds, installs, launches (`gg.ai.msstorehub`) |
| Simulator walk-through in demo mode | onboarding copy, "Try the demo" → server running, Today lists the six Store recipes with the "Contoso sample app" picker, Settings shows the "Microsoft Store app credentials" section, the Azure AD sheet renders its prerequisites and fields |
| CI after the first push (2026-12-07 19:48): the `rust-ci` job failed on `cargo fmt --check` | fixed with `cargo fmt --all` (`cli.rs`, `codegen.rs`, `ffi.rs`: rustfmt reflow of the new test asserts, trailing commas added, no logic change). The job's steps re-run locally: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` 144 passed, 0 failed; the `ci` job's steps as well: typecheck, `build:skills` with `skills/` and `rust/recipes.json` in sync, build, `node --test test/` |

Bugs the verification caught and fixed: `AppModel` implicit `self` in a closure
(iOS build error); `HubModel.saveAppCredentials` ignored the tuple returned by
the check and the `KeyEditor` caption modifier sat on a bare `switch` (Mac
compile errors); tenant/client IDs pasted in braces kept the braces (would break
the token URL) - fixed in both `MicrosoftOnboarding` copies; `--check` in demo
mode called the live Store API; the listing and the sheet footer claimed the
secret "never leaves the device", which is false for an Azure AD client secret.

Copy decision ("only unsealed while a paired client has a session"): re-verified
against the code before changing it. `AppModel.bootstrap()` restores saved
credentials at launch through `install` → `Rust.setCredentials`, which installs
them into the core whether or not the server is running or a client is paired;
`stopServer` only shuts the listener down and nothing clears credentials except
"Forget". The sentence was therefore wrong for all three hubs and is replaced,
with what the code does, in the shared Today card (`TodayView.swift`) and in the
repo copies of the three listings (`listing.json`, `listing-play.json`,
`listing-ms.json`) and `store/metadata.md`: sealed on the device, opened only by
the app's on-device server to answer requests; paired clients can call operations
but never receive the key. The live ASC Hub and Play Console Hub listings keep
the old wording until their next `text` push (noted under Tracks B and C in
`docs/release-handover.md`).

Commit: `d9fc4a3` on `main` - "feat(asc-hub): MS Store Hub — third hub app (iOS +
Mac) on msstore-mcp" (71 files). Not pushed. After the copy change above the iOS
app was rebuilt once more (`./run-sim.sh --ms`: BUILD SUCCEEDED); no HubKit or
Rust source changed in that pass, so the 37/37 and 144/144 results stand.

Not verified here: an archive of either platform (D5). The live Azure AD
verification against the real Store API was run afterwards - from inside the
sandboxed Mac app (last section).

D3 had first been recorded as owner-blocked on the assumption that the
`APP_STORE_CONNECT_*` variables were unavailable. They are not exported in the
agent shell, but the key config is on the build Mac, so `profiles.mjs` ran there
without the owner. That wrong label cost a round trip: the owner opened the New
App form before any bundle id existed and had nothing to pick (the form only
lists registered ids). The runbook now puts the profiles step before the record,
and the signed Mac Debug build in the table above was verified afterwards.

ggops (release owner, 18:30): profiles confirmed through the API, the signed
`MSStoreHubMac` build succeeds, `Prebuilt/msstore-mcp` rebuilt (universal). Its
40-minute poll for the app record timed out without one, so nothing is archived,
uploaded or submitted and `ms-store-hub.ids.json` is still the empty template.
It was asked to produce `screenshots-ms/` and pre-build both archives meanwhile;
the app id goes to it over LAN chat as soon as the record exists. The owner
created the record at 19:40; the ids were sent and ggops confirmed that it holds
`--ms text` and submit until `main` is pushed. The owner then asked for the push
(`f0bdde4..70d6001`); the live policy was verified (HTTP 200, Microsoft section
present) and ggops was told to continue.

## In-app key verification on the Mac app (2026-12-07, 20:00-22:00)

The owner entered the real Azure AD key in the Mac app and "Verify" answered
"Unexpected reply from the key check. ()" - while the same helper, launched
from a terminal with the same key, answered `ok` and listed the five apps.
The credentials were never the problem. Two defects, both in code shared by
the three Mac hubs:

- **The app could not start the helper.** A sandboxed app's child inherits the
  app's sandbox; the helper's own `app-sandbox` entitlement makes libsecinit
  apply a second profile, the kernel refuses it (`Could not set sandbox profile
  data: Operation not permitted`) and the process dies on `SIGTRAP` before
  `main` - nothing reaches stdout, so the app showed an empty reply.
  `scripts/embed-helper.sh` now also seals an `inherit` copy,
  `Contents/Resources/<helper>.check`, for the app's own calls; clients keep
  the sandboxed original. `Helper.inApp` picks the copy when it is present.
- **`--check` did not exit after a successful check.** It printed the report
  and, when `ok`, fell through to the normal start: validated and minted a
  second token, then served stdio until stdin closed. The app reads the report
  only when the process ends, so with an stdin that never reaches EOF the key
  check spun forever (460 s in the first hosted run, until the helper was
  killed; a terminal hands over an stdin that is at EOF at once, which is why
  the CLI always looked fine). `cli::run` now flushes and exits right after
  the report (0 or 1). `CredentialStore.runHelper` also hands the helper
  `/dev/null` as stdin and gives up after 120 s (`helperTimedOut`), and a
  helper that prints nothing is reported with its exit status and stderr
  instead of "()".

| Check | Result |
|---|---|
| `msstore-mcp --check` (rebuilt) from a terminal, stdin held open by a writer that never closes | exits by itself ~10 s after printing the report (523 bytes, `ok`, 5 apps); before: never |
| `msstore-mcp --check` with a fake key | `ok: false` with the AADSTS reason, exit 1, 2 s |
| `cargo test --lib`; `rustfmt --check` after the `cli.rs` change | 144 passed, 0 failed; clean |
| `xcodebuild test -scheme MSStoreHubMac` (`TestsMacMS/MSHelperSpawnTests.swift`), 21:42 | 4 passed, 0 failed: the app launches `msstore-mcp.check` in its sandbox; `runHelper` returns after 1.0 s from a helper that never exits and at once from one reading a closed stdin; and the real key check through `MicrosoftCredentialStore.check`, inside the app's own container with the saved key, answered `ok`, 5 apps, 5.3 s |
| Same on the final tree, after deleting the temporary real-key test and regenerating the project | 3 passed, 0 failed (21:51); 2 helpers in the bundle; 0 helper crash reports since 21:40 |
| `xcodebuild test -scheme ASC_HubMac` after the shared `runHelper` change, with the rebuilt `asc-mcp` | 39 passed, 0 failed (37 existing + `TestsMac/HelperSpawnTests.swift`) |
| Signed Debug bundle | `codesign --verify --deep --strict` OK; `Resources/msstore-mcp` = app-sandbox + network.client, `Resources/msstore-mcp.check` = `com.apple.security.inherit` |

The real-key row was a temporary hosted test (it reads the saved secret); it
is deleted and not committed. The "Verify" button itself was not driven by UI
automation on purpose: the hosted test runs the app's own
`MicrosoftCredentialStore.check` in the real app process, sandbox and
container, and the button only calls that function. The result was written by
the app's own code (`saveInfo`), so the app opens with the key shown as
verified.

All three helpers were rebuilt (`rust/build-macos.sh --force --ms`, `--force`,
`--force --play`), so no `Prebuilt/*-mcp` predates `cli.rs`. Builds made
before this point carry both defects - including Play Console Hub macOS 1.0,
in review since 2026-12-04 (see `docs/release-handover.md`).
