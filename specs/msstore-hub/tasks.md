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
- [x] D5. **Done (ggops, 2026-12-07 22:38).** Archive + upload both platforms,
  metadata, screenshots, submit (R-ASC-1..3). ggops had the ids and produced
  `screenshots-ms/` and the archives. The last gate before review was cleared: on
  the owner's request `main` was pushed at 19:5x (`f0bdde4..70d6001`), and the
  privacy policy URL (`blob/main/docs/privacy-policy.md`) returns HTTP 200 with
  the Microsoft section (5 mentions).
  **Submitted:** iOS 1.0.0 (1), build `b3a72649-…`, reviewSubmission
  `9180ba51-7b81-46e3-9191-b42335bf2d55`, WAITING_FOR_REVIEW since 20:37.
  macOS 1.0.0 (2), build `6b2ae396-d176-4cc8-84ef-b1cdd12aaf3a` (VALID),
  attached to version `b695dfcd-…` in place of build 1, reviewSubmission
  `79f94f64-b635-44f2-a0b1-4d3bb985687d`, WAITING_FOR_REVIEW since 22:38; the
  app has exactly these two submissions. Build 1 (`c8fc53b7-…`) stays uploaded
  and unattached: its in-app key check was broken (see "In-app key
  verification"); build 2 carries the fixes (`846eb93`, `355cff8`) and passed
  `altool --validate-app` before the upload. Both states were read back through
  the API after ggops' report, not only taken from it. `main` was pushed on the
  owner's go the same night (`origin/main` at `9bc978e`, CI green).
  **iOS approved and on sale (read 2026-12-08 05:26, after ggops' report):**
  submission `9180ba51-…` COMPLETE, its item APPROVED, version `43a89b04-…`
  READY_FOR_SALE on build `b3a72649-…` (1, VALID), AFTER_APPROVAL - so iOS 1.0
  is live.
  **macOS approved and on sale (read 2026-12-08 08:29, after ggops' report):**
  submission `79f94f64-…` COMPLETE, its item APPROVED, version `b695dfcd-…`
  READY_FOR_SALE on build `6b2ae396-…` (2, VALID), AFTER_APPROVAL. Both
  platforms of 1.0 are on the App Store, so D5 is closed; ggops stopped polling
  the app. Build 1 (`c8fc53b7-…`) stays uploaded, unattached.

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
  `scripts/embed-helper.sh` now also seals a copy,
  `Contents/Resources/<helper>.check`, for the app's own calls; clients keep
  the sandboxed original. `Helper.inApp` picks the copy when it is present.
  (Its entitlements changed once more - see "Transporter validation" below.)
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
| Signed Debug bundle | `codesign --verify --deep --strict` OK; `Resources/msstore-mcp` = app-sandbox + network.client, `Resources/msstore-mcp.check` = `com.apple.security.inherit` (inherit-only at the time; see the next section) |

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
which is live (see "Play Console Hub" at the end and
`docs/release-handover.md`).

## Transporter validation of the in-app copy (2026-12-07, 21:50-22:35)

ggops archived the inherit-only copy as 1.0.0 (2) at 21:58. Every bundle check
passed - both helpers present, seal OK, `msstore-mcp.check` = `inherit` only,
and the copy ran the demo check and exited by itself - and Transporter then
rejected the package: **"App sandbox not enabled. The following executables must
include the com.apple.security.app-sandbox entitlement"**, naming
`msstore-mcp.check`. Nothing was uploaded and build number 2 stayed free.

So validation wants `app-sandbox` on every executable, and the runtime wants
`inherit`. `embed-helper.sh` now seals the copy with **both**, the pair Xcode
gives an XPC service that inherits its host's sandbox (`355cff8`). With both,
the sandboxed app starts the copy: the full profile is not applied in a child
that already inherited the app's sandbox - it is the plain `app-sandbox`
profile without `inherit` that dies on `SIGTRAP`.

| Check | Result |
|---|---|
| `xcodebuild test -scheme MSStoreHubMac`, copy = app-sandbox + inherit (22:08, temporary real-key test included) | 4 passed, 0 failed; real key check `ok`, 5 apps, 5.7 s; no helper crash report |
| Same on the final tree, and `xcodebuild test -scheme ASC_HubMac` (22:28) | `MSStoreHubMacTests` 3 passed, `ASC_HubMac` tests 39 passed; both spawn tests now assert the copy carries both entitlements, so a bundle that would fail validation is caught by a test |
| Debug bundles | `msstore-mcp.check` = app-sandbox + inherit in both; `codesign --verify --deep --strict` OK in both |
| `BUILD_NUMBER=2 scripts/archive-macos.sh archive --ms` (archive + pkg + validate, **no upload**) | ARCHIVE SUCCEEDED; archived app seal OK; `msstore-mcp` = app-sandbox + network.client, `msstore-mcp.check` = app-sandbox + inherit; `altool --validate-app`: **VERIFY SUCCEEDED with no errors** |

The validated package is `apple/ASC_Hub/build/export-macos/MSStoreHub-1.0.0-2.pkg`;
ggops's rejected inherit-only package is kept at
`/tmp/asc/msstore-build2-inherit-only/`. A fallback - doing the Microsoft check
in-process in Swift, with no extra Mach-O - was scoped (about a hundred lines:
token, one listing call) but not needed.

The copy can only be started by the app. Launched from a shell (an unsandboxed
parent) it dies on `SIGTRAP` in `_libsecinit_appsandbox`, because `inherit`
has no sandbox to join - a crash report at 22:33 shows exactly that, from a
copy of the archived app under `/private/tmp` with `bash` as the parent. That is
expected and is not a regression; functional CLI checks belong to the original
sandboxed helper, which carries the same binary.

Not fixed, noted: the embed script prints "warning: <helper> signature has no
bound Info.plist" during the archive although the same log shows
`Info.plist entries=6`. `grep -q` closes the pipe early, `codesign` gets SIGPIPE
and `pipefail` turns that into the warning. Cosmetic; do not rebuild a helper
because of it.

## CI on `origin/main` (2026-12-07, 22:00)

`rust-ci` is red at `34137a7`, step Tests:
`codegen::tests::microsoft_helpers_and_snippets_compile_when_toolchains_exist`
fails on Ubuntu - `URLSession`, `URLRequest` and `HTTPURLResponse` live in
`FoundationNetworking` on Linux, and `rust/helpers/MSStoreAuth.swift` did not
import it (on macOS they are in `Foundation`, which is why the job's steps
looked clean when re-run on the build Mac). Fixed in `846eb93`: the helper
imports the module behind `#if canImport(FoundationNetworking)`.

Reproduced in a Linux container (`swift:6.0-jammy`, Swift 6.0.3) with the exact
`Main.swift` the test type-checks (captured through a `swiftc` wrapper on
`PATH`, since the test deletes its temp dir): without the import block 34
errors, starting with `URLSession is unavailable: This type has moved to the
FoundationNetworking module`; with it 0 errors. The job's own steps on the fix
commit, run locally: `cargo fmt --check`, `cargo clippy -- -D warnings` and
`cargo test` (144 passed) all exit 0. The `ci` job (typecheck, skills, build,
`node --test`) was green on `34137a7` and is not touched by these commits, so
pushing them should turn the run green.

A first comparison against a stale `Main.swift` from an earlier local run
showed a `cannot find 'body' in scope` error that looked like a second
generator bug. It was not: the current generator already special-cases the
SAS upload step, and the real file type-checks clean. Checked before touching
the generator.

## Play Console Hub: the same defect, reproduced (2026-12-07, 22:42)

Play Console Hub macOS 1.0 (version `b96d1249-…`, build `10691947-…`) is
live - READY_FOR_SALE, submission `aa97f16a` COMPLETE (API, 22:40) - and it
was built with the helper structure this page replaced. Reproduced from a real
sandboxed app (a temporary probe in the `MSStoreHubMacTests` host, since
removed and not committed), after building the Play Console Hub Debug app with
the current embed script:

| Helper in `Play Console Hub.app/Contents/Resources` | Entitlements | Started by the sandboxed app |
|---|---|---|
| `play-mcp` - what 1.0 ships, and what clients launch | app-sandbox + network.client | **dies on signal 5 (`SIGTRAP`), 0 bytes on stdout** |
| `play-mcp.check` - from a build with `355cff8` | app-sandbox + inherit | exit 0, `--help` printed (640 bytes) |

So a Google key entered in the native Mac Play Console Hub 1.0 cannot be
verified. The client-side `play-mcp` is unaffected.

**Shipped as macOS 1.0.1 (2026-12-07 23:28, on the owner's go).** Version
`9b6ac2d2-…` (MAC_OS, AFTER_APPROVAL), build `119cac9a-…` (1.0.1 (2), VALID),
reviewSubmission `e087a17c-…` - WAITING_FOR_REVIEW, read back through the API.
macOS 1.0 stays READY_FOR_SALE until 1.0.1 is approved; iOS 1.0 was untouched by
that release (iOS 1.0.1 shipped 2026-12-08, see below).
`PlayConsoleHubMac` now carries its own `MARKETING_VERSION` (1.0.1) and
`CURRENT_PROJECT_VERSION` (2) in `project.yml`; the iOS target carries its own
as well since the iOS 1.0.1 release (1.0.1 (3), see below).

What the release run taught, in order:

- macOS `CFBundleVersion` must be higher than the last *uploaded* build of the
  app, whatever the marketing version: Transporter rejected 1.0.1 (1) for tying
  1.0 (1). The App had only ever uploaded builds `1`, so 1.0.1 went out as (2).
- `scripts/archive-macos.sh` validates and uploads directly. From this network
  the `buildUploads` calls time out (`kCFErrorDomainCFNetwork -1001`) more
  often than not; through the LAN HTTP proxy ggops had used (a `HTTPS_PROXY`
  CONNECT tunnel, so the upload itself stays TLS to Apple; the address is left
  out of this public repo) validation passed on the first try and the upload
  on the first retry.
- With the proxy, `altool --upload-app` timed out on its `list-apps` lookup;
  `--apple-id 6843005182` skips that lookup.
- The script exits on a failed validation before uploading (`pipefail`) but
  keeps no raw altool output: the reason is only in
  `~/Library/Logs/ContentDelivery/com.apple.itunes.altool/`. altool also failed
  twice within seconds with `The file "Defaults.properties" couldn't be
  opened`; a retry went through.
- `store/play-console-hub.ids.json` held an `appInfo` id that no longer resolves
  (404), which is why `audit --play` printed `APPINFO: undefined` - on a
  submission that was otherwise ready. The app has one appInfo per platform;
  the file now carries the iOS one (`appInfo`) and the macOS one
  (`macAppInfo`). Checked the macOS appInfo by hand before trusting the
  all-clear: FOUR_PLUS, DEVELOPER_TOOLS + PRODUCTIVITY, privacy URL and
  subtitle present.
- A version created through the API inherits the previous version's
  localization and screenshot set (4 APP_DESKTOP shots, COMPLETE), but not
  `whatsNew`; that was written by hand, one sentence about the fix.

**ASC Hub for Mac 1.0 is in the same position** (read 2026-12-08): version
`f0916859-…`, build `a3ec10bf-…` (2), reviewSubmission `1190b939-…`, IN_REVIEW
since 2026-12-03 01:03. That build was made before `846eb93`/`355cff8`, so it
carries the in-app key check defect; once approved it needs a 1.0.1 from
`355cff8` or later.

**Listing copy:** `d9fc4a3` also removed, from all three listings and the iOS
Today card, the claim that the key is "only unsealed while a paired client has
a session" (it stays installed regardless of pairing). It reached App Store
Connect on 2026-12-08 with the two iOS 1.0.1 submissions below. Read back
through the API afterwards: the two 1.0.1 descriptions carry the corrected
sentence; the live ASC Hub iOS 1.0 and Play Console Hub iOS 1.0 keep the old one
until 1.0.1 is approved, and so does **Play Console Hub macOS** (1.0 live, 1.0.1
in review - it inherited 1.0's description and cannot be edited in review): the
Mac needs a 1.0.2 with `text` run first. ASC Hub for Mac 1.0 and MS Store Hub 1.0
never had the sentence.

**Shipped as iOS 1.0.1 for ASC Hub and Play Console Hub (2026-12-08 23:20).** On
the owner's instruction to update every live version that is not in review (the
376	two Mac versions in review were left alone; MS Store Hub is current). ASC Hub:
377	version `4e8ed162-…`, build `68c185e6-…` (1.0.1 (3)), reviewSubmission
378	`963e1b7e-…`. Play Console Hub: version `31fc32fc-…`, build `42044d03-…` (1.0.1
379	(3)), reviewSubmission `4c28a6b6-…` (a reused leftover). Both WAITING_FOR_REVIEW,
380	AFTER_APPROVAL, read back through the API. Built from `d7134f4` with the Rust
381	core rebuilt; `ASC_Hub` and `PlayConsoleHub` carry their own `MARKETING_VERSION`
382	(1.0.1) and `CURRENT_PROJECT_VERSION` (3) in `project.yml`.

384	What that run taught:

386	- Build number 3: `beta` finds the build by marketing version + build number
387	  with no platform filter, and Play Console Hub macOS already had 1.0.1 (2).
388	- `POST appStoreVersions`: `versionString` is required, `appStoreState` is
389	  rejected on create; then about a quarter of an hour of 500 UNEXPECTED_ERROR on
390	  every app, during which one "failed" call had created the ASC Hub version
391	  anyway. Re-list the versions before each retry; `releaseType` is set by a
392	  PATCH afterwards.
393	- `text` ends in 409 INVALID_STATE on `subtitle` / `privacyPolicyUrl` (the
394	  appInfo is READY_FOR_SALE) after writing the version localization - harmless,
395	  the two values were unchanged.
396	- The new version inherits the review detail, but `review` rewrites the notes
397	  from the script, which dropped the recording note that got 1.0 approved
398	  (3,167 -> 2,880 chars). Diffed against the approved 1.0 notes and restored the
399	  exact text; the 84 s recording was attached again (the phone recording in
400	  `~/Downloads`, `RPReplay_Final1796028075.MP4`).
401	- The dedicated simulators behind `.simulator-udid*` did not exist on this
402	  machine; recreated both and smoke-tested (launch -> Try the demo -> Today)
403	  before archiving.
404	- `altool --upload-app` for both IPAs went through the proxy on the first try
405	  with `--apple-id`; the builds were listed as VALID about ten minutes later.

Also confirmed on the tree that would be pushed, locally: the `ci` job's steps
(`npm run typecheck`, `build:skills` with `skills/` and `rust/recipes.json` in
sync, `build`, `node --test test/` - 22 passed, 0 failed).
