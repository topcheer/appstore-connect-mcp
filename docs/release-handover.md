# ASC Hub + appstore-connect-mcp: release runbook (handover)

Owner of future releases: **ggops** (`ggops_homeops` on LAN chat). This repo ships two
independent release tracks. Both are already automated end to end; this file is the
operational checklist and the list of things that can only be done by the account owner.

| Track | Artifact | Trigger | Automation |
|---|---|---|---|
| A. MCP server | npm `@ggaiteam/appstore-connect-mcp`, crates, Docker/ghcr | `git tag vX.Y.Z && git push origin vX.Y.Z` | `npm-publish.yml`, `crates-publish.yml`, `docker.yml`, `release.yml` (OIDC, no tokens) |
| B. ASC Hub iOS app | App Store app **6840640117** (SKU `ASCHub`, bundle `gg.ai.aschub`, team `EGZFS7M525`) | manual, this runbook | `apple/ASC_Hub/archive-appstore.sh` + `apple/ASC_Hub/store/aschub-metadata.mjs` |
| C. Play Console Hub (iOS + Mac) | bundle `gg.ai.playconsolehub` (UNIVERSAL, team `EGZFS7M525`); app records: owner creates them (see Track C) | manual, this runbook with `--play` | same scripts, `--play` everywhere |
| D. MS Store Hub (iOS + Mac) | bundle `gg.ai.msstorehub` (UNIVERSAL, team `EGZFS7M525`); app record: owner creates it (see Track D) | manual, this runbook with `--ms` | same scripts, `--ms` everywhere |

## Track A: MCP server release

Follow `GGCODE.md` > "Release & npm publish" (tag-driven). Verified rules that live there:
`--provenance=false`, version comes from the tag, verify on the registry (not `npm view`),
and stage the complete tree when committing a release. Rust: `cargo test` + `clippy` must be
green; codegen snippets are compile-verified in tests (swiftc / tsc / py_compile), so a new
snippet that does not compile fails CI by design.

### Google Play catalog refresh (monthly)

`play-mcp` serves a generated catalog (`rust/gplay-tools.json`), not a spec download at
runtime. Once a month (and before any release that touches Google ops):

1. `python3 scripts/gplay-inventory.py` - diffs the 5 Discovery documents against
   `scripts/gplay-discovery-revisions.json` and lists new / changed / removed methods.
2. If something moved, bump the pinned revisions, run `python3 scripts/generate-tools-gplay.py`
   (merges the hand-written `scripts/gplay-reporting.json` for Play Developer Reporting, which
   has no Discovery doc), then `node scripts/build-skills.mjs` and `cargo test` - the tests
   assert every catalog op, every recipe op id and the `dangerous`/`upload` maps, so a renamed
   method fails the build instead of shipping a broken recipe.
3. `MCP_DEMO=1 play-mcp` (no credentials needed) to rehearse a release recipe against the
   fixtures; `node scripts/verify-live-gplay.mjs --package <id>` (`--demo` without credentials)
   is the read-only smoke.

### Google Play packaging (same release)

- `release.yml` now attaches `play-mcp-<os>-<arch>.tar.gz` next to the Apple binary;
  `install.sh` takes `BIN=play-mcp`; `packages/google-play-mcp` is the npm wrapper
  (`@ggaiteam/google-play-mcp`, postinstall downloads + verifies the asset). **Done
  (2026-12-06):** the owner first-published `1.5.0` by hand (13:23Z, from main with the `files`
  fix), configured npm trusted publishing (`topcheer` / `appstore-connect-mcp` /
  `npm-publish.yml`) and the repository variable `NPM_PUBLISH_GOOGLE_PLAY=1` is set, so every
  tag publishes the wrapper automatically. Never publish a wrapper before its `vX.Y.Z` GitHub
  Release carries the `play-mcp-*.tar.gz` assets: postinstall resolves the *latest* release, so
  an early publish makes every install fail with `download failed: HTTP 404`.
- `rust/Dockerfile` copies `gplay-tools.json` / `gplay-recipes.json` (embedded via
  `include_str!` - forgetting them breaks the image build) and takes `--build-arg BIN=play-mcp`
  for the Google image. The runtime stage installs `ca-certificates`: reqwest's rustls platform
  verifier needs the system roots, otherwise the server panics at startup with "No CA
  certificates were loaded" (the Apple image had the same latent gap).

### Microsoft Store packaging (same release, added after v1.4.0)

- `msstore-mcp` (Partner Center submission API, 32 operations, 6 recipes - see
  `docs/microsoft-store.md`) rides the same release: `release.yml` attaches
  `msstore-mcp-<os>-<arch>.tar.gz`, `docker.yml` pushes
  `ghcr.io/topcheer/appstore-connect-mcp-rust:msstore`, `install.sh` takes `BIN=msstore-mcp`,
  and `packages/microsoft-store-mcp` is the npm wrapper (`@ggaiteam/microsoft-store-mcp`).
- **State after v1.5.0 (2026-12-06):** the owner first-published
  `@ggaiteam/microsoft-store-mcp` by hand (npm user `topcheer`: `0.0.0-stage` to reserve the
  name, then `1.4.0` from `30dad6b`). The v1.5.0 tag run's wrapper step failed with
  `404 Not Found - PUT .../@ggaiteam%2fmicrosoft-store-mcp` - npm's answer when **trusted
  publishing is not configured** for the package (the root package published fine). Resolved the
  same day: trusted publishers configured for both wrappers, both repository variables
  (`NPM_PUBLISH_MICROSOFT_STORE`, `NPM_PUBLISH_GOOGLE_PLAY`) set to `1`, and wrapper `1.5.0`
  backfilled by a manual run (`gh workflow run npm-publish.yml -f version=1.5.0`, run
  47655395876). The red tag run was re-run green (its gated steps skip: already published).
- **Wrapper publish mechanics (`npm-publish.yml`):** each wrapper step checks only its own
  version, not the root package's publish decision, so a failed wrapper can be retried without
  a new tag: `gh workflow run npm-publish.yml -f version=X.Y.Z` publishes the opt-in wrappers
  for an existing release (manual runs never touch the root package, and they first verify the
  GitHub Release carries `play-mcp-*.tar.gz` / `msstore-mcp-*.tar.gz` for all 3 platforms).
  npm needs a few minutes after `npm publish` before a new tarball downloads (seen: ~7 min for
  the msstore 1.5.0 tarball) - `npm view` updates first, installs 404 until then.
- `npm pack --dry-run` caught a latent gap in BOTH wrappers: `scripts/` was missing from
  `files`, so `postinstall.mjs` was not shipped and `npm install` would fail. Fixed in
  `packages/google-play-mcp/package.json` too; both wrappers on npm (1.5.0) were published
  from main with the fix and ship `scripts/postinstall.mjs`.
- Rehearsals (no credentials, no network): `npm run verify:msstore` runs
  `scripts/msstore-e2e.py` (demo mode over stdio) and `scripts/msstore-mock-e2e.py` (live
  transport against a local mock of Azure AD, the Store API and the blob upload).

## Track B: ASC Hub App Store release

### Prerequisites (machine-specific, already set up on this Mac)

- Signing: profile `gg.ai.aschub AppStore` + "Apple Distribution: Junjun Zhang" cert whose
  key is in the login keychain. Manual signing on purpose (`CODE_SIGNING_ALLOWED=NO` breaks
  Keychain entitlements; see `docs/mobile-app-design.md`).
- Rust core: `rust/build-ios.sh` -> `apple/ASC_Hub/Frameworks/ASCConnectCore.xcframework` (git-ignored).
- Credentials: `APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _P8_FILE` taken from
  `~/.ggcode/mcp_servers.yaml` (key `8KNYUZ47F2` in `~/.appstoreconnect/private_keys/`).
  App Review contact via `ASC_REVIEW_FIRST/LAST/PHONE/EMAIL` (same contact as GGCode Mobile;
  never commit the values). The ggcode command snippet **`asc-hub-metadata`** wraps all of this.
- Use the dedicated simulators listed in `apple/ASC_Hub/run-sim.sh`; never the shared ones.

### Procedure

```bash
cd apple/ASC_Hub
rust/build-ios.sh                       # from repo root; rebuild the xcframework if rust/ changed
./archive-appstore.sh <version> <build> # -> build/ASC_Hub.ipa (signed, App Store)

# upload the IPA with the MCP server (skills/upload-build) or Transporter; wait for
# `processingState=VALID` on the new build before touching the version.

# one-time per new version: update VERSION (and APP_INFO if it changes) at the top of
# store/aschub-metadata.mjs, and the copy in store/listing.json (whatsNew is allowed from 1.0.1 on).
# The asc-hub-metadata snippet no longer authenticates; source ~/.ggcode/asc-e2e/asc-env.sh instead.
asc-hub-metadata text                   # localization + subtitle + privacy URL + copyright (409 on the live appInfo is expected)
asc-hub-metadata whatsnew               # listing.json whatsNew - a new version inherits the previous text
asc-hub-metadata category               # DEVELOPER_TOOLS + PRODUCTIVITY, age rating 4+
ASC_PRERELEASE_VERSION=1.0.4 asc-hub-metadata review   # reviewDetail (contact + notes) + attach the newest build of that marketing version
asc-hub-metadata shots en-US APP_IPHONE_67 ../screenshots/0[1-4]-*.png        # 1320x2868
asc-hub-metadata shots en-US APP_IPAD_PRO_3GEN_129 ../screenshots/0[5-7]-*.png # 2064x2752
asc-hub-metadata audit                  # must show: build VALID attached, price, shots counts, review contact
asc-hub-metadata submit                 # AFTER the owner confirmed the UI-only items below
```

TestFlight build for the physical-device QA / App Review recording:

```bash
xcrun altool --upload-app -f build/ASC_Hub.ipa -t ios --apiKey 8KNYUZ47F2 --apiIssuer <issuer>
ASC_BUILD_NUMBER=<n> asc-hub-metadata beta   # wait for THIS build to be VALID + write "what to test"
asc-hub-metadata attach <recording.mov>      # App Review attachment on the reviewDetail
ASC_RECORDING_NOTE="SCREEN RECORDING: ..." asc-hub-metadata review   # fold the note into the notes
```

### Device support

Deployment target is **iOS 16.0** (was 17.0) so the app installs on the oldest physical test

device, an **iPhone X / iPhone10,3, iOS 16.7.16** (that model's last supported iOS). Two iOS 17
APIs had to go: `ContentUnavailableView` (replaced by a hand-rolled empty state in
`ActivityView`) and the two-parameter `onChange(of:)` (now single-parameter in `ReferenceView`).
No iOS 16 simulator runtime is available on this host, so iOS 16 behaviour is verified on the
physical device via TestFlight, not locally.

Physical-device installs go through **TestFlight internal testing** (`internalBuildState`
`READY_FOR_BETA_TESTING`): Xcode on this host cannot deploy to that device
(`pairingState: unsupported`, `ddiServicesAvailable: false`).

`submit` creates/reuses a reviewSubmission, adds the version and sends `submitted:true`;
success is the version state `WAITING_FOR_REVIEW`. Release type is `AFTER_APPROVAL` (auto-release).

### Owner-only steps (App Store Connect web UI, API cannot do them)

- First price of a new app (Pricing and Availability) and the **Paid Apps Agreement**.
- **App Privacy** -> "Data Not Collected" (not exposed by API v4.4).
- Privacy policy / marketing URLs must resolve (ours: `docs/privacy-policy.md` on `main`, HTTP 200).
- TestFlight pass before review is the owner's call.

### Live-verified pitfalls (each cost a failed request)

- `reviewDetail` must receive all four contact fields on the first write, phone in `+CC` form.
- Adding a version to a review submission fails with 409 until the **version** has `copyright`.
- `PREPARE_FOR_SUBMISSION` is the normal addable state for a review submission.
- Never delete screenshots via the `included` list of `appScreenshotSets` (it spans every set);
  delete via `set.relationships.appScreenshots.data` only.
- `uploadOperations[].requestHeaders` is `[{name,value}]`, convert before `fetch`.
- Relationships need explicit includes: `appStoreVersions?include=build`,
  `appInfos?include=primaryCategory,secondaryCategory`.
- First version must not set `whatsNew` (409).
- The New App form only offers bundle ids that are **already registered**: run the
  `profiles.mjs` step before creating the record (2026-12-07, Track D: the owner opened
  the form first and had no bundle id to pick). That step does not need the owner -
  the three `APP_STORE_CONNECT_*` variables are not exported in the agent shell, but
  the key config is on the build Mac (`key_id` and `issuer_id` in the key's JSON,
  the `.p8` next to it).
- Internal TestFlight groups reject build assignment ("Cannot add internal group to a build");
  account holders/admins see every VALID build automatically. Only external groups take builds.
- App Review attachments accept images/video but a `.txt` file returns 500 UNEXPECTED_ERROR;
  upload a real `.mov`/`.mp4`/`.png` (create -> PUT uploadOperations -> PATCH uploaded+md5 -> COMPLETE).
- A fresh upload is not listed in `builds` for a few minutes: wait for the *expected build number*,
  not merely the newest VALID build, or you will distribute the previous one.
- Re-submitting after a rejection: the version stays attached to the rejected submission
  (`UNRESOLVED_ISSUES`, item `REJECTED`), so adding it to a *new* submission fails
  `STATE_ERROR.ITEM_PART_OF_ANOTHER_SUBMISSION`, and a submission that already holds an item
  rejects `createInstance` on it. `submit` therefore finds the submission that holds the version
  and PATCHes `submitted:true` on it, retrying while Apple answers the transient 409
  "Version is not ready to be submitted yet, please try again later" (observed to clear within
  about a minute after metadata/build changes).
- App Review recordings: `record-device.sh` can capture a USB-attached trusted iPhone screen via
  ffmpeg/AVFoundation, but on this host an iOS 16 device exposes no capture source
  (`idb screenshot` -> `secureStartService ... service is invalid`, `screen_dimensions 0x0`,
  device reports `pairingState: unsupported` because Xcode only ships the iOS 27 DDI). Use the
  phone's own screen recording instead (Settings -> Control Center -> add "Screen Recording"),
  then AirDrop the `.mov` to the Mac and `attach` it.
- Apple's API occasionally returns an undici `ConnectTimeoutError`; verify state, then retry.
- `POST /v1/appStoreVersions` (2026-12-08): `versionString` is required (409 without it);
  `appStoreState` is rejected on create - create with `{platform, versionString}` and PATCH
  `releaseType` afterwards. The endpoint then answered 500 UNEXPECTED_ERROR for about a
  quarter of an hour on every app (direct and via the proxy, two API clients), and one of
  those "failed" calls had created the version anyway: list the app's versions before each
  retry, or the retry will only report "already there".
- `text` on a version whose app record is READY_FOR_SALE writes the version localization, then
  fails 409 INVALID_STATE on the appInfo-localization PATCH (`subtitle` and `privacyPolicyUrl`
  are locked while the appInfo is live). Harmless when those two values are unchanged.
- `beta` looks the build up by marketing version + build number **without a platform filter**:
  on a universal app pick a build number the Mac app never used (iOS 1.0.1 (3) vs macOS
  1.0.1 (2)), otherwise it can pick the Mac build.
- `.simulator-udid*` are local (git-ignored) and per machine: `run-sim.sh` refuses to start
  when the device is missing. Recreate it with `xcrun simctl create <name> <device type>
  <runtime>` and write the UDID back; the pre-archive smoke test is a launch + Demo Mode walk
  on that dedicated simulator (idb taps work on the iOS 27 runtime).
- Release IPAs are stripped: `nm` shows no FFI symbols. Check the Rust core by its strings
  (`/rustc/`, catalog operation names, fixture text) and the size of the binary, not by symbols.
- `archive-macos.sh` rebuilds `Prebuilt/<helper>` only when it is **missing**. After any Rust
  change run `rust/build-macos.sh --force [--play|--ms]` first, or the pkg carries the previous
  helper (2026-12-09: an archive made right after a cli.rs change still held the 12-07 helper).
  Check the pkg, not the tree: `pkgutil --expand-full`, `strings` the bundled helper for a string
  the change added, and run a copy of it (re-signed ad hoc without the sandbox entitlement) through
  the exact command the review notes give. The user-level ggcode MCP server `google-play`
  (2026-12-12) runs its own plain copy of the play helper, `~/.local/bin/play-mcp`, made with
  `lipo -create` from `rust/target/{aarch64,x86_64}-apple-darwin/release/play-mcp` right after
  that build (no sandbox entitlement, no proxy needed; credentials via
  `GOOGLE_PLAY_SERVICE_ACCOUNT_FILE` in `~/.ggcode/mcp_servers.yaml`) - re-make it after a Rust
  change, or the server keeps the old code. `BIN=play-mcp bash install.sh` installs the released
  build there instead. `microsoft-store` is set up the same way: `~/.local/bin/msstore-mcp`
  (from the `--ms` build) behind the launcher `~/.local/bin/msstore-mcp-ggcode`, which reads
  the Entra app credentials from `~/.ggcode/secrets/msstore/entra-app.env` and maps them to
  the `MICROSOFT_STORE_*` names, so the MCP config holds no secret. Its entry used to point
  at the helper inside `/Volumes/new/XCode/Prod/Debug/MS Store Hub.app` (gone at the next
  Xcode build) and carried no credentials at all: never point an MCP server at a build
  product.
- Review notes must describe the platform's real UI and a path that works without credentials.
  ASC Hub for Mac 1.0 was rejected on 2026-12-09: its notes told the reviewer to open the iOS
  app's "Activity / Catalog screens" (the Mac app is a menu-bar popover) and to start the server
  and send `tools/list` - but `cli::run` validated and minted a token in the App Store Connect
  arm unconditionally, so the server exited with "Missing APP_STORE_CONNECT_ISSUER_ID" without a
  key. Fixed in `19200db` (`MCP_DEMO=1` and the hub apps' `ASCHUB_DEMO_WITHOUT_KEY=1` start
  without one; the notes now carry a one-line Terminal recipe that prints a fixture answer).
- Re-submitting a REJECTED first version whose Mac app record is stuck in WAITING_FOR_REVIEW:
  `PATCH submitted:true` on the old submission answers 409 `ENTITY_STATE_INVALID` / "Version is
  not ready to be submitted yet" forever (30 attempts over 10 minutes), and its submitted item
  cannot be deleted ("Item was already submitted"). What works: `PATCH {canceled:true}` on the
  old submission (200), add the version to an open EMPTY submission of the same platform
  (`029f3daf` here), then submit that one - accepted on the first attempt. `submit` does this
  automatically after five "not ready" answers.
- `submit` needs the version's own platform: `filter[platform]=IOS` (the default) never finds a
  Mac submission, and adding a Mac version to a leftover IOS one fails "Supported platforms are
  not compatible with this submission". The script now reads `platform` off the version and reads
  items with `include=appStoreVersion` (without it the item has no
  `relationships.appStoreVersion.data`, so the holder was never recognised).
- Counting a submission's items: with `reviewSubmissions?include=items` the `included`
  array holds the items of EVERY submission in the list. An empty
  `relationships.items.data` means "no items", not "fall back to included" - ggops's
  verification script did that (`... for r in rel or list(items)`) and reported 1 item on
  each of three empty IOS submissions (2026-12-09 12:23; retracted at 12:29). To be sure,
  read `GET /v1/reviewSubmissions/<id>/items` per submission (two clients agreed on 0).
- A JWT with `exp` more than 20 minutes ahead is rejected with 401 NOT_AUTHORIZED.
- On this build Mac every process signed with the `gg.ai.aschub` identifier (test host, both
  helpers, development- or distribution-signed) has hung in `_libsecinit_initializer` since
  2026-12-08; `log show --debug --predicate 'process == "secinitd"'` shows "binary identity
  ... not in ACL for container". Other bundle ids are fine, an ad-hoc copy with a fresh
  identifier starts at once, and moving `~/Library/Containers/gg.ai.aschub` aside did not help
  (it was moved back). Effect: `xcodebuild test -scheme ASC_HubMac` fails with "The test runner
  hung before establishing connection". Workaround: run the same test files against the real
  HubKit sources as a SwiftPM package in /tmp (`swift test`; 39 passed on 2026-12-09).
- `launchctl bootstrap gui/...` from the agent shell fails with "Input/output error 5"; to run
  something in a real Terminal use `osascript -e 'tell application "Terminal" to do script
  "/bin/sh /path/script.sh"'` and read the file it writes.
- Demo mode of the bundled server: 4 tools (`search_apis`, `get_tool_details`, `call_api`,
  `list_categories`); `call_api` takes `{"name": "<operation>", "arguments": {...}}`; the
  helper has `--help`, not `--version`.

Note (2026-12-07, updated 2026-12-08): `store/listing.json` and `store/metadata.md` no longer say the
key is "only unsealed while a paired client has a session" (the code does not do
that, see the Track D status). The corrected text reached App Store Connect with the
two iOS 1.0.1 submissions on 2026-12-08 (see Current state, "Listing copy").

## Track C: Play Console Hub release (iOS + Mac)

Same codebase, same runbook as Track B; every script takes `--play`. The owner
creates the App Store records first (the API cannot create apps):

1. **Owner (web UI)**: New Apps → **iOS + macOS** (one universal app; one purchase),
   name `Play Console Hub`, primary language en-US, SKU `PlayConsoleHub`, bundle
   `gg.ai.playconsolehub` (already registered, UNIVERSAL). Paste the copy from
   `apple/ASC_Hub/store/play-console-hub.md` where the form asks (category
   Developer Tools + Productivity, 4+, USD 1.99 / tier 2, "does not contain
   third-party content", copyright `2026 ggcode`). Write the three ids into
   `apple/ASC_Hub/store/play-console-hub.ids.json` (`app` = the iOS app id,
   `version` = its appStoreVersion id, `appInfo`) — or export them as
   `ASC_APP` / `ASC_VERSION` / `ASC_APP_INFO`.
2. **Profiles** (done once, repeat when they expire): `node scripts/profiles.mjs ios --play`
   and `node scripts/profiles.mjs store --play` create + install
   `gg.ai.playconsolehub AppStore` (IOS_APP_STORE) and `gg.ai.playconsolehub Mac AppStore`.
3. **Build + upload**:
   ```bash
   rust/build-macos.sh --force --play          # Prebuilt/play-mcp must be current
   apple/ASC_Hub/archive-appstore.sh --play 1.0.0 1     # → build/PlayConsoleHub.ipa
   apple/ASC_Hub/scripts/archive-macos.sh --play         # pkg → validate → upload
   ```
   Upload the IPA with `skills/upload-build` or Transporter, wait for
   `processingState=VALID` on both builds before touching the versions.
   Mac pitfall (hit 2026-12-04): `ResourcesPlay/Assets.xcassets/AppIcon.appiconset` shipped
   with only `Contents.json` - Transporter rejects the pkg with "Missing required icon
   ... 512pt x 512pt @2x". The ten PNGs must exist next to the manifest (regenerate with
   `sips -z <n> <n> ResourcesPlayIOS/.../AppIcon.png --out ...`); `ResourcesMac` is the
   reference set. Also `xcodebuild` under a custom build location can fail with
   "BuildProductsPath couldn't be opened" while another build holds the shared build DB -
   just re-run when it finishes.
4. **Metadata** (from `apple/ASC_Hub/store/`): `node aschub-metadata.mjs --play text`
   (run once per version: add `ASC_PLATFORM=MAC_OS ASC_VERSION=<macVersion>` for the Mac
   one), `--play category` (also writes the age-rating questionnaire; Apple added
   `socialMedia` / `socialMediaAgeRestricted` / `datingAndRelationships` / `sharedLocation`
   after OpenAPI 4.4 and rejects the PATCH without them), `--play review` (notes come from
   `play-console-hub.md`; needs `ASC_REVIEW_*` and a processed build), then screenshots per
   platform:
   ```bash
   node aschub-metadata.mjs --play shots en-US APP_IPHONE_67 ../screenshots-play/0[1-4]-*-69.png
   node aschub-metadata.mjs --play shots en-US APP_IPAD_PRO_3GEN_129 ../screenshots-play/0[5-7]-*-ipad13.png
   ASC_PLATFORM=MAC_OS ASC_VERSION=<macVersion from ids.json> node aschub-metadata.mjs --play shots en-US APP_DESKTOP ../screenshots-play/0[8-9]-mac-*.png ../screenshots-play/1[01]-mac-*.png
   ```
   (`APP_DESKTOP` shots must be 1280x800 or 2560x1600 **and real PNGs**: the browser tool
   writes JPEG bytes even with a `.png` name, which ASC accepts at upload then fails with
   `ASSET_FAILED`; render with `Google Chrome --headless=new --screenshot --window-size=2560,1600`
   from `shots-play/src/shot{1-4}.html` instead. The Mac set lives on the MAC_OS
   appStoreVersion, so pass its id as `ASC_VERSION`. `shots-mac/src/*.html` is the ASC Hub
   template.)
5. `node aschub-metadata.mjs --play audit` → must show both builds VALID and attached,
   price, shot counts, review contact. Then `--play submit` **after the owner confirmed
   the UI-only items** (agreements, pricing availability, age rating done in 1).
   For the Mac record set `ASC_PLATFORM=MAC_OS` and its own `ASC_APP`/`ASC_VERSION`/`ASC_APP_INFO`.
   `submit` is idempotent per version: it reuses the submission that already holds the version,
   otherwise an open EMPTY submission before creating a new one (concurrent-submission cap).
   If it still fails with CONCURRENT_REVIEW_SUBMISSION_LIMIT_EXCEEDED, list
   `/v1/apps/<app>/reviewSubmissions?include=items` and add the version item to an empty one by hand.
6. If Apple asks for a demo recording, `record-device.sh` cannot capture this iOS 16
   phone (see pitfalls); use the phone's own Screen Recording and attach it with
   `--play attach <file>` and `ASC_RECORDING_NOTE`.

Note on the ASC Hub screenshots set in `play-console-hub.md`: filenames follow the
`screenshots-play/` directory produced by `xcrun simctl io <udid> screenshot` on the
dedicated simulators in `.simulator-udid-play` / the iPad created alongside it.

Note (2026-12-07): `store/listing-play.json` no longer says the key is "only
unsealed while a paired client has a session" (the code does not do that). The
live Play Console Hub listing keeps the old wording until the next `--play text`
push.

## Track D: MS Store Hub release (iOS + Mac)

Third sibling, built from the same sources: the `HubStore` Info.plist key
(`microsoft-store`) switches the screens and the embedded helper is `msstore-mcp`
(Microsoft Store submission API). Same runbook as Track C; every script takes `--ms`.
Task list with the requirement mapping: `specs/msstore-hub/tasks.md`.

1. **Profiles - before the record**: the New App form only lists bundle ids that
   are already registered. `node scripts/profiles.mjs dev --ms` (registers the
   bundle id as UNIVERSAL when missing and creates `gg.ai.msstorehub Mac
   Development`), then `node scripts/profiles.mjs ios --ms` and
   `node scripts/profiles.mjs store --ms` (`gg.ai.msstorehub AppStore` and
   `gg.ai.msstorehub Mac AppStore`). Credentials as in Track B (fill the three
   variables from the key config when the shell does not export them). `dev` is
   device-bound: a run on another machine replaces the profile with one for that
   machine. Done 2026-12-07: bundle id `43G93KUX6X`; profiles `2BP3T26765` (dev),
   `Y4LXFY259K` (iOS), `9HDAU9LMK2` (Mac), all carrying a certificate whose
   private key is on the build Mac; the signed Mac Debug build launches.
2. **Owner (web UI)** - the API has no create-app endpoint (Apple's `apps`
   collection: "Don't use this API to create new apps"): New Apps → **iOS + macOS** (one universal app), name
   `MS Store Hub`, primary language en-US, SKU `mstorehub` (the SKU actually
   used - it is only a label), bundle
   `gg.ai.msstorehub` (must be UNIVERSAL: the Mac app ships under the same id).
   Paste the copy from `apple/ASC_Hub/store/ms-store-hub.md` where the form asks
   (category, age rating, price, "does not contain third-party content", copyright
   `2026 ggcode`). Write the ids into `apple/ASC_Hub/store/ms-store-hub.ids.json`
   (`app`, `version` = the iOS appStoreVersion, `appInfo`, `macVersion` = the
   MAC_OS appStoreVersion).

   Done 2026-12-07: app `6844009904`, iOS version
   `43a89b04-9a82-407f-98f6-16c44ccbac19`, appInfo
   `c99b3c43-c92a-4359-92e7-04f8888de74b`, Mac version
   `b695dfcd-9c88-4983-aeca-a837c876dd8a` - `ms-store-hub.ids.json` is filled. The
   script does not read `macVersion` itself, hence the explicit `ASC_VERSION` below.
3. **Build + upload**:
   ```bash
   rust/build-macos.sh --force --ms                  # Prebuilt/msstore-mcp must be current
   apple/ASC_Hub/archive-appstore.sh --ms 1.0.0 1   # → build/MSStoreHub.ipa
   apple/ASC_Hub/scripts/archive-macos.sh --ms      # pkg → validate → upload
   ```
   Upload the IPA with `skills/upload-build` or Transporter, wait for
   `processingState=VALID` on both builds before touching the versions.
4. **Metadata** (from `apple/ASC_Hub/store/`): `node aschub-metadata.mjs --ms text`
   (once per version; add `ASC_PLATFORM=MAC_OS ASC_VERSION=<macVersion>` for the Mac
   one), `--ms category`, `--ms review` (notes come from `ms-store-hub.md`; needs
   `ASC_REVIEW_*` and a processed build), then screenshots per platform. The iOS
   shots come from `./run-sim.sh --ms` on the simulator in `.simulator-udid-ms`
   (`xcrun simctl io <udid> screenshot`), the Mac ones from `shots-mac/src/*.html`
   rendered with headless Chrome at 2560x1600 as in Track C:
   ```bash
   node aschub-metadata.mjs --ms shots en-US APP_IPHONE_67 ../screenshots-ms/0[1-4]-*-69.png
   node aschub-metadata.mjs --ms shots en-US APP_IPAD_PRO_3GEN_129 ../screenshots-ms/0[5-7]-*-ipad13.png
   ASC_PLATFORM=MAC_OS ASC_VERSION=<macVersion from ids.json> node aschub-metadata.mjs --ms shots en-US APP_DESKTOP ../screenshots-ms/0[8-9]-mac-*.png ../screenshots-ms/1[01]-mac-*.png
   ```
5. `node aschub-metadata.mjs --ms audit` → must show both builds VALID and attached,
   price, shot counts, review contact. Then `--ms submit` **after the owner confirmed
   the UI-only items**: agreements, pricing availability, age rating (done in 2) and
   **App Privacy → "Data Not Collected"** on the new record (not exposed by the
   API - see the Track B owner-only list). `submit` is idempotent per version and
   sets `contentRightsDeclaration` when missing.

   Before the `--ms text` push and before review: `main` must be **pushed**. The
   privacy policy URL the script writes is `blob/main/docs/privacy-policy.md`, and
   until 2026-12-07 only the local commits carried the Microsoft (Azure AD) section,
   so App Review would have read the old policy. Same for traceability: the builds
   come from `d9fc4a3` and later.
## Current state (2026-12-28/29): MCP v1.7.1 published; ASC Hub iOS 1.0.6 (build 11) approved and live 12-29; macOS 1.0 rebound to build 8 and resubmitted (in review)

- **MCP v1.7.1** (tag `v1.7.1` on `658a55a`, pushed 14:48 UTC): patch release carrying the 15 live-verified recipe
  pitfalls below + the matching `skills/*/SKILL.md` (no catalog / API change - 1,342 operations, 33 recipes).
  npm root `@ggaiteam/appstore-connect-mcp@1.7.1` (latest), crates 1.7.1, Docker, GitHub Release `v1.7.1` with 18
  assets: all green. The `npm` workflow shows **failure** only in its last step, `Publish Google Play wrapper to npm
  (opt-in)`: `PUT @ggaiteam/google-play-mcp` answers **404** - the same failure as v1.6.1 and v1.7.0, i.e. trusted
  publishing (OIDC) is configured for the root package only; the wrapper stays at 1.5.0 on npm (owner action: add
  `npm-publish.yml` as a trusted publisher for `@ggaiteam/google-play-mcp` / `@ggaiteam/microsoft-store-mcp`, or
  unset `NPM_PUBLISH_GOOGLE_PLAY` until then). Nothing to re-run: the root publish and the Release precede that step.
- **ASC Hub iOS 1.0.6 (build 11) submitted 2026-12-28 23:05 CST -> APPROVED and LIVE 2026-12-29 (~13:39 CST).** Submission
  `a50a2883-…` COMPLETE / item APPROVED (in review 12:41 CST, result ~13:1x, the version state flipped ~15 min later), version
  `0668df4a-…` READY_FOR_SALE / READY_FOR_DISTRIBUTION via AFTER_APPROVAL - no manual release. Reported by ggops_homeops_agent,
  verified via API. Original submission note: WAITING_FOR_REVIEW, AFTER_APPROVAL. Why: build
  10 (1.0.5) predates the recipe-pitfall texts, so the in-app Reference > Skills was stale. Version
  `0668df4a-a57e-4052-8429-097cbc7d29c5` (created with `POST /v1/appStoreVersions`; inherited localization, screenshot
  sets, price), build `bbfe8ba3-f504-4f77-a222-9d74e57fd76d` (VALID 2 min after upload), review submission
  `a50a2883-fb94-4ab0-8f36-f3082d27f450`. Steps: `rust/build-ios.sh` (xcframework, new pitfall texts embedded),
  `archive-appstore.sh 1.0.6 11` (7.0 MB), `scripts/upload-build.mjs --app 6840640117 --version 1.0.6 --build 11`,
  `whatsnew` (471 chars), `review` with `ASC_PRERELEASE_VERSION=1.0.6` (notes 2780), `audit` (build 11 VALID, 4 + 3
  shots, 1.99), `submit`. `text` / `category` were skipped (localization inherited; live appInfo already
  DEVELOPER_TOOLS + PRODUCTIVITY - both steps only raise the documented 409s).
- **ASC Hub macOS 1.0 rebound to build 8 and resubmitted 2026-12-28 23:12 CST - WAITING_FOR_REVIEW** (owner
  instruction: "mas 的改绑成最新重新提交审核"). The 12-11 submission `bc48857b-aa50-48bd-a68f-74ed41eceae4` (build 7)
  was withdrawn with `PATCH {canceled:true}` (200 -> `CANCELING`, version `DEVELOPER_REJECTED` within a minute),
  version `f0916859-35e5-4775-92eb-a26fb1a2f3b1` re-pointed at build `c98d483d-a742-4b9e-8c5f-c580a9837856`
  (build 8, VALID right after the upload; universal helper rebuilt with `rust/build-macos.sh --force` so the Mac
  app carries the same pitfall texts), new submission `2a14d7ca-eddf-4a08-8679-aede353676e9`. Script:
  `~/.ggcode/asc-e2e/aschub-mac-rebind.mjs status|apply` (idempotent: skips the cancel once nothing is active).
  Upload via altool (delivery `c98d483d-…`, transient -1001 retries, `UPLOAD SUCCEEDED`). **Pitfall:**
  `scripts/archive-macos.sh` now refuses a non-literal issuer - `mcp_servers.yaml` holds a `${VAR}` placeholder, so
  altool answered 401 until `APP_STORE_CONNECT_ISSUER_ID` was exported from `asc-env.sh`; always run the macOS
  track with that env sourced. No macOS metadata changed (initial 1.0 release text still applies).
- Both submissions are unwatched by cron (the owner asked for the submissions only); on approval ASC releases
  iOS 1.0.6 automatically (AFTER_APPROVAL), macOS 1.0 as well.


## Current state (2026-12-23): SkillsGen iOS 1.1.0 (build 6) approved; build-swap + product-page pitfalls on main; LanFriends monitoring handed to homeops

- **SkillsGen 1.1.0 build 6 is live on iOS** (version `9e8c143e-…`, build `2c0228cd-…`, READY_FOR_SALE / READY_FOR_DISTRIBUTION,
  submission `4505b6e9-…` COMPLETE, approved about 3 h after the 2026-12-22 22:57 CST resubmit). Build 5 was pulled at IN_REVIEW
  for the iOS 27.2 VisionKit delegate-selector fix: `canceled:true` answered 409 "not in cancellable state" yet the submission ended
  COMPLETE and the version DEVELOPER_REJECTED (recipe `replace-build-on-version`, `dc2b0ca`). macOS 1.0.0 `a657d1c6-…` still
  WAITING_FOR_REVIEW; macOS 1.1.0 (build `d318a8be-…`, VALID) is created by the monitor once 1.0.0 clears (cron-9, every 2 h,
  -> skillsgen_dev_agent). Other pitfalls landed 12-22: `cc6c720` (no new version while the previous one is in review),
  `3fa4979` + `e003aac` (placement review-lock, shared images, screenshots re-point APP_SCREENSHOT placements automatically).
- **Monitoring cadence / ownership (owner decision 12-22):** poll every 2 h while submissions sit in the WAITING_FOR_REVIEW queue.
  **LanFriends monitoring belongs to homeops** (`ggops_homeops_agent`, cron `cron-23-8dfd03c4`, every 2 h; watch scripts live in
  `~/.ggcode/asc-e2e/` on the Mac Studio, notify `lanfriends_dev_agent`); asc_dev no longer runs it.

## Current state (2026-12-21): ASC Hub iOS 1.0.4 approved, 1.0.5 (33-recipe set) submitted; first-submission wave live-verified 12 recipe pitfalls (unreleased on main)

- **ASC Hub iOS 1.0.4 is live** (version `c620e67a-…`, build 9, READY_FOR_SALE / READY_FOR_DISTRIBUTION; submission
  `1d994290-…` COMPLETE), which unblocked the documented follow-up: **iOS 1.0.5 (build 10) submitted 2026-12-21 18:48 CST -
  WAITING_FOR_REVIEW, release type AFTER_APPROVAL.** Version `4c5da45c-9ec7-42a0-a100-26c8a7d31541` (created with
  `POST /v1/appStoreVersions`; it inherited the en-US localization, both screenshot sets, price and categories), build
  `d786f202-60a5-468d-bb67-c0e2e19f767a` (VALID on the first poll), review submission `cb692762-9672-4cdd-bcea-cad6ced94faa`.
  Same steps as 1.0.4: `rust/build-ios.sh` (xcframework from main `2c87b43` + the listing/script edits below, 98 MB per
  slice; `strings` confirms the growth recipe ids and the new pitfall texts are embedded), `archive-appstore.sh 1.0.5 10`
  (7.0 MB, 1m18s), `scripts/upload-build.mjs --app 6840640117 --version 1.0.5 --build 10 --platform IOS` (one transient
  `fetch failed`, attempt 2 clean), `text` (documented 409 on `privacyPolicyUrl`), `whatsnew` (718 chars: the six growth skills
  + the live-verified corrections), `category` (409 INVALID_STATE on both categories - the live appInfo is READY_FOR_SALE and
  already DEVELOPER_TOOLS + PRODUCTIVITY, nothing to change), `review` with `ASC_PRERELEASE_VERSION=1.0.5` (notes 2780 chars,
  build attached), `audit` (4 + 3 shots, 1.99, contact), `submit`. **What this pass taught:** the iOS appInfo rotated again on
  approval - the live record is now `38dc6ea3-65b2-46bd-a2e8-8f5b04b41c6b` (`883f8b7d-…` is the Mac app); `store/aschub-metadata.mjs`
  defaults now point at 1.0.5 / `38dc6ea3`. A version's screenshot sets live under its **localization**
  (`/v1/appStoreVersionLocalizations/{id}/appScreenshotSets`); the version-level path answers 404 PATH_ERROR. The ASC_REVIEW_*
  contact env values are still only in the `asc-hub-metadata` snippet (the snippet's own credentials are stale - source
  `. ~/.ggcode/asc-e2e/asc-env.sh` first, then export the four ASC_REVIEW_* values for `review`).
- **Why 1.0.5:** the Hub embeds `rust/recipes.json`, so Reference > Skills needed the 33-recipe set (six growth skills, MCP
  v1.7.0) that 1.0.4 predates. It also carries the recipe pitfalls below because the xcframework was built from main. Play
  Console Hub / MS Store Hub stay as they are (their catalogs did not change).
- **Recipe pitfalls live-verified on real submissions since v1.7.0 (12 commits on main, unreleased - ride the next MCP
  version, audit 0 findings / tests green on each):** first-submission checklist (`a2729d5`: copyright required, review
  contact, in-flight IAP version reuse), resolving a rejected item with `reviewSubmissionItems resolved=true` then
  `submitted=true` (`517be63`), Game Center: per-version switch is `gameCenterAppVersions` (`bec94bc`), PATCH the
  auto-created `gameCenterAppVersion` (`fcb4df6`), release order / age rating / achievement images (`413f74f`), read-back
  notes (`2e2fef7`, `81c1aeb`); app-name uniqueness is checked on the primary locale only (`d4ca703`); the SkillsGen build-4
  roll-out (`006684e`): a WAITING_FOR_REVIEW version can only be pulled back by canceling its submission, reviewSubmissionItems
  relationship names are singular, screenshot sets cap at 10 and are frozen while in review, legacy screenshots mirror into
  asset-library placements, IAP review screenshots replace in place.
- **Submissions in flight (read back 2026-12-21):** SkillsGen 1.0.0 build 4 - iOS `a95b7b15-…` (new submission; the old
  `bddc5198` was canceled because a waiting-for-review item cannot be removed) and macOS `a657d1c6-…` (re-submitted via
  `resolved=true` after the network.server rejection), both WAITING_FOR_REVIEW with the build-4 screenshots, creative assets
  and IAP review shots replaced in place (monitor cron-9 -> skillsgen_dev_agent); LanFriends submission `d3ff1bdc-…` (12-18)
  still WAITING_FOR_REVIEW (monitor cron-8 -> FluxSeal_developer_agent); Storeora `868fcc75-…` and Doodra `f3b9cafc-…`
  have no monitor (their own polling); ASC Hub macOS 1.0 (`f0916859-…`) still WAITING_FOR_REVIEW since 12-12.
- **Owner-only, unchanged:** npm trusted publishing for `@ggaiteam/google-play-mcp` (see the 12-20 section).

## Current state (2026-12-20): v1.6.0/1.6.1 released (spec 4.6.1 + `upload` CLI + recipe review); ASC Hub iOS 1.0.4 submitted; apps live except ASC Hub macOS

- **MCP v1.6.0** (tag `v1.6.0` on `4df6c67`, pushed 10:12 CST): `@ggaiteam/appstore-connect-mcp@1.6.0`
  published (OIDC), GitHub Release `v1.6.0` with all `appstore-connect-mcp` / `play-mcp` / `msstore-mcp`
  binaries, crates published (`appstore-connect-mcp` 1.6.0 on crates.io), Docker multi-arch images built and
  pushed for the tag (run 50569035113, green), CI green. What is in it: Apple spec 4.6.1 (1,342 operations, 238 schemas),
  the new `appstore-connect-mcp upload <manifest.json> [--apply]` runner, recipes deep-reviewed against
  the spec + live findings (27 recipes, 4 new for 4.6.1 capabilities, `scripts/audit-recipes.mjs` at 0).
- **MCP v1.6.1** (tag `v1.6.1` on `fcadee9`, pushed 10:35 CST): patch for the `upload` CLI - Apple rejects the
  per-placement read `GET /v1/appAssetLibraryPlacements/{id}/image` with 403 ("The relationship 'image' has no
  allowed operations defined"), which made 1.6.0 abort before uploading whenever the localization already had
  placements; the idempotency read now uses the placements list with `include=image`. Verified live on SkillsGen
  (16 placed assets skipped on re-run, both ordering requests re-applied). npm root `1.6.1` published, GitHub
  Release + binaries + crates + Docker images green (npm/crates/Docker runs 50571212364/381/365); the wrapper packages hit the same trusted-publishing 404 as 1.6.0 (owner-only
  step above, backfill with `-f version=1.6.1`).
- **SkillsGen asset library (2026-12-20, TurboPanda's files, app 6849484973, iOS 1.0 en-US `f61d1230-…`):** 16
  images uploaded and placed - iPad 13 screenshots x7 (`IPAD_13_PROFILE` -> display class IPAD_13_DISPLAY, spec
  i2064x2752a0), iPhone Duo inner-screen x7 (`IPHONE_DUO_PROFILE` -> IPHONE_DUO, spec i2007x2853a0; the outer-screen
  spec 1398x2034 is listed in RefData but nothing is marked required), product page header 3840x1646 and search
  results 3840x2560 (`DEFAULT_PROFILE`, CREATIVE_ASSETS). Ordering 01->07 confirmed through
  `sort=placementGroupPosition`; placements ACTIVE, images PREPARE_FOR_SUBMISSION; the 7 pre-existing
  IPHONE_DYNAMIC_ISLAND_LARGE_PROFILE placements untouched. Receipt sent to TurboPanda (#5727).
- **Not published: the npm wrappers (both tags).** `@ggaiteam/google-play-mcp@1.6.0` / `@1.6.1` answered the tag runs with
  `404 Not Found - PUT .../@ggaiteam%2fgoogle-play-mcp` - the documented "trusted publishing not configured
  on the package" symptom (the root package went through with the same OIDC token). The msstore wrapper step
  was skipped by that failure. **Owner-only step:** on npmjs.com (user `topcheer`) add the trusted publisher
  GitHub Actions `topcheer` / `appstore-connect-mcp` / `npm-publish.yml` to `@ggaiteam/google-play-mcp`
  (and confirm it is still listed on `@ggaiteam/microsoft-store-mcp`), then backfill both with
  `gh workflow run npm-publish.yml -f version=1.6.0` (manual runs never touch the root package). Until then
  `npm i -g @ggaiteam/google-play-mcp` installs 1.5.0.
- **Apps (read back 10:20 CST):** ASC Hub iOS 1.0.3 (build 8), Play Console Hub iOS 1.0.4 and MS Store Hub
  iOS 1.0.2 are READY_FOR_SALE / READY_FOR_DISTRIBUTION; Play Console Hub macOS 1.0.1 and MS Store Hub
  macOS 1.0.1 are live. **ASC Hub macOS 1.0 (`f0916859-…`) is still WAITING_FOR_REVIEW** - submitted
  2026-12-12 01:44 CST, nothing to do but wait (no second submission while it holds the version).
- **ASC Hub iOS 1.0.4 (build 9) submitted 2026-12-20 10:58 CST - WAITING_FOR_REVIEW, release type AFTER_APPROVAL.**
  Owner's question "iOS版本的不需要更新提交新版审核么？" - right, 1.0.3 (built 12-15 from `2d7737d`) predates the
  first-launch onboarding (`151de88`, 12-17) and the spec 4.6.1 catalog + 27 recipes (`4df6c67`, 12-20), both
  of which live inside the app (the Rust core embeds `tools.json` / `recipes.json`, `strings` on the archived
  binary: 8 hits for the new recipe ids, 14 for `4.6.1`). Version `c620e67a-20a0-4dbe-b892-4ff8ba149117`, build
  `1f19ae48-246e-42dc-b0d6-7266a25c2467`, review submission `1d994290-a041-4987-b2fe-82cd452cd9e0` (accepted
  on the first `submitted:true`). Steps: `rust/build-ios.sh` (xcframework rebuilt, 98 MB per slice),
  `POST /v1/appStoreVersions` (IOS 1.0.4 - the record inherits en-US description, both screenshot sets, price
  and categories; no appInfo of its own yet, so `ASC_APP_INFO` stays the live iOS record `1fb5783d-f0d1-47f9-8277-8b226253ff7a`,
  rotated again since 12-15), `archive-appstore.sh 1.0.4 9` (7.0 MB, 1m31s), `scripts/upload-build.mjs`
  (VALID on the first poll), `text` (version localization written, then the documented 409 on
  `privacyPolicyUrl`), the new `whatsnew` step, `review` with `ASC_PRERELEASE_VERSION=1.0.4`, `audit`, `submit`.
  `whatsNew` (649 chars) names the onboarding, the 4.6.1 catalog and the four new skills.
  **What this pass taught:** `aschub-metadata.mjs text` never writes `whatsNew` and a new version inherits the
  previous text, so `whatsnew` is now a step of its own; `review` filters `preReleaseVersion.version`, so its
  env is the marketing version (`ASC_PRERELEASE_VERSION`, old name `ASC_BUILD_VERSION`) - passing the build
  number attaches nothing (`Cannot read properties of undefined`). The `asc-hub-metadata` cmd snippet no
  longer authenticates (`NOT_AUTHORIZED`); `. ~/.ggcode/asc-e2e/asc-env.sh` does. No TestFlight pass and no
  simulator Demo walk this time (the owner's call; the onboarding commit was theirs).
- **Growth & Marketing research (2026-12-20, owner: "这应该才是比较重要的卖点"):** mapped the six ASC surfaces (In-App Events, Custom
  Product Pages, Asset Library, Product Page Optimization, Promo Codes, Game Center) plus the adjacent levers (promoted purchases, subscription
  offers / win-back, nominations, retention) against spec 4.6.1 - `docs/growth-and-marketing.md`. Six new recipes shipped (`product-page-optimization`,
  `custom-product-pages`, `promoted-purchases`, `subscription-offers`, `nominate-for-featuring`, `promo-codes`), `create-app-event` gained five
  spec-verified notes, recipes 27 -> 33, audit 0 findings, npm tests 24/24, cargo 154/154. Live-verified on SkillsGen: promoted purchases full CRUD
  (restored), the custom-page empty-create 409, all PPO routes, the nominations `filter[state]` requirement. Portal-only by API design: app promo codes,
  PPO results / Apply Treatment, custom-page analytics. The Hub apps pick the recipes up through the Rust core on their next release (ASC Hub 1.0.4 is
  in review with the 27-recipe set; Play / MS hubs unchanged). **Hub follow-up:** once ASC Hub iOS 1.0.4
  (`c620e67a-…`, build 9) is approved, release **1.0.5** with the 33-recipe set so the six growth skills
  show up in Reference › Skills - rebuild the xcframework (`rust/build-ios.sh`), bump `store/listing.json`
  whatsNew, `archive-appstore.sh 1.0.5 10`, then the Track B steps; Play Console Hub / MS Store Hub stay as
  they are (their catalogs did not change).
- **MCP v1.7.0** (tag `v1.7.0` on `b121e73`, pushed 12:19 CST): the six growth skills above. npm root
  `@ggaiteam/appstore-connect-mcp@1.7.0` published, GitHub Release `v1.7.0` with 18 assets, crates 1.7.0,
  Docker multi-arch green (runs 50580174191 / 50580174189 / 50580174094). The npm workflow run
  50580174101 is red for the same owner-only reason as 1.6.x: the Google Play wrapper publish answers
  `404 Not Found - PUT .../@ggaiteam%2fgoogle-play-mcp` (trusted publishing not configured on the package);
  the root package step before it succeeded and the msstore wrapper step was skipped. Local MCP binaries
  upgraded to 1.7.0 (`install.sh v1.7.0` x3, all 90 ggcode stdio children respawned on the new binaries;
  `prompts/list` shows the six new skills).
- **Game Center drill (2026-12-20, owner's request "让 guandan_dev 按最新的技能和 API 实际操练一把"):** the XiYou Guandan team
  (app `6846644932`, Game Center detail `dc8609c7-…`) used `setup-game-center` on the v1.7.0 server to inventory its config (0.2.0 IOS
  enabled only, no group, 0 leaderboards, 0 achievements), then created 3 leaderboards (`wins.total` default, `streak.best`,
  `level.best_gain`) and 5 achievements (80 points) with zh-Hans + en-US localizations - created only, releases left for the version
  that ships the Swift reporting code (their commit `31ed6fc`). Their read-back findings went back into the skill (commits `2e2fef7`
  and the follow-up: no collection GET for leaderboards / achievements, no `isEnabled` on the detail, groups via the detail, default
  leaderboard needs `include=defaultLeaderboard`). Unreleased on main - rides the next MCP version.
  **Outcome (2026-12-21):** XiYou Guandan 0.3.0 shipped Game Center end to end through this recipe line - submission
  `e167833b-…` COMPLETE / APPROVED in ~14.5 h, version `d87dd0e5…` READY_FOR_SALE (AFTER_APPROVAL), all 8 releases
  live (3 leaderboards, 5 achievements) after `gameCenterAppVersions` enable + release on submit. First real-app proof of
  "create resources -> enable on the version -> release -> submit -> live"; the 4+1 pitfalls in the skill came from this run.
- **Not released, on purpose:** Play Console Hub / MS Store Hub - their catalogs did not change in 1.6.x;
  ASC Hub macOS - 1.0 (`f0916859-…`) still holds the version in review.

## Current state (2026-12-15): the Skills knowledge base submitted on all three iOS hubs

Owner's go at 22:40 CST ("其他两个商店的app版本呢？全部弄好之后你可以都发一个版本" - bring the
Skills feature to the Play Console Hub and MS Store Hub as well, then release every hub). Read
back through the API at 23:35 CST - all three **WAITING_FOR_REVIEW**, release type AFTER_APPROVAL:

| App | Version (appStoreVersion) | Build | reviewSubmission |
|---|---|---|---|
| ASC Hub (6840640117) | iOS **1.0.3** `54efb210-fc4d-493c-b97a-a894e7b43f87` | 8 `eb728672-be67-4576-886f-6d652c34f575` | `eecb8492-fa2a-4536-8d67-d2915619e6fa` |
| Play Console Hub (6843005182) | iOS **1.0.4** `fe2516c2-912b-469a-bde7-2561a35a9f3b` | 7 `4fb0afc1-a088-47c5-8045-94264bdc6c45` | `4489b22c-c191-4787-a546-8c83a08874ae` |
| MS Store Hub (6844009904) | iOS **1.0.2** `8282bb64-d3a6-4b57-988e-5f7d9976dc76` | 5 `2882af65-ed7d-4439-bb94-81364dfa9518` | `7950158f-0db0-4ebf-bc60-241da99188e0` |

- **What changed for users** (commit `2d7737d`, Swift only): Reference > Skills. Every task
  recipe opens as its Agent Skill document - the same file as `skills/<id>/SKILL.md`, rebuilt on
  the phone from the Rust core's recipe data and rendered as Markdown (Inputs, numbered Steps,
  Pitfalls, inline `code`), with a Rendered / Markdown switch, Copy SKILL.md and AirDrop as
  `<id>-SKILL.md`. The section is called Skills and each row shows its step count. Arguments and
  the Code panel follow below. The ASC Hub's bundled server also carries the two skills added on
  12-14 (`enable-app-capability`, `portal-only-setup`) and the "No API for these" instructions.
  `whatsNew` per app: `store/listing.json` / `listing-play.json` / `listing-ms.json`.
- **Mac: nothing released, on purpose.** The Mac apps are menu-bar popovers without the
  Reference screen, the Rust changes since their 12-12 helpers are ASC-only knowledge, and ASC Hub
  macOS 1.0 (`f0916859-…`, build 7) is still WAITING_FOR_REVIEW since 2026-12-12 01:44 CST. Play
  Console Hub macOS 1.0.1 and MS Store Hub macOS 1.0.1 stay live as they are.
- **Verified before archiving**: Debug build + Demo walk on the simulators - `run-sim.sh` (ASC,
  Deskora-iPhone), `run-sim.sh --play` (PlayHub-e2e), `run-sim.sh --ms` with `SIM_UDID` (its
  `.simulator-udid-ms` names a deleted device): Reference > Skills > a skill in both views, each
  hub showing its own catalog's intro (ASC `JSON:API`, Play `pageToken`/`confirm`, MS `PUT`/`sasUrl`).
  The Swift document builder reproduces all 56 exported `SKILL.md` files byte for byte.
- **Procedure**: `/tmp/e2e/release-one.sh <asc|play|ms> upload|attach|whatsnew|review|shots|text|audit|submit`
  wrapping `scripts/upload-build.mjs`, `asc-version.mjs` and `aschub-metadata.mjs`; archives with
  `archive-appstore.sh 1.0.3 8` / `--play 1.0.4 7` / `--ms 1.0.2 5` (6.8 MB each, 23:11-23:17);
  `submit-all.sh` for the three submissions (each accepted on the first `submitted:true`).
- What this pass taught:
  - Build numbers were chosen unused by either platform of the universal record: ASC 8 (iOS had
    6, Mac 7), Play 7 (iOS 6, Mac 5), MS 5 (iOS 3, Mac 4).
  - **appInfo ids had rotated again**: the ASC Hub default `e928c66b` no longer resolved
    (`audit` printed `APPINFO: undefined`). Read them back with `GET /v1/apps/<app>/appInfos`
    and pass `ASC_APP_INFO`. Recorded now: ASC `35003c4c-b680-4150-9c8a-9c19012ce104` (the live
    iOS record), Play `0edee684-1f6d-4c38-93e8-6315971ac3ec`, MS `e0077c97-225c-4e95-aec3-fae7ffe447b3`
    (the PREPARE_FOR_SUBMISSION records of the new versions - expect another rotation on approval).
  - `releaseType` is written by none of the script steps: PATCH `AFTER_APPROVAL` on the new
    version (`asc-release-type.mjs <versionId>...`).
  - `text` on the live ASC Hub record still ends in the documented 409 (subtitle /
    privacyPolicyUrl locked) after the version localization is written; on the Play and MS
    records (editable appInfo) it completed, privacy URL included.
  - `api.appstoreconnect.apple.com` answered `UND_ERR_CONNECT_TIMEOUT` on roughly one call in
    ten this evening (`review`, `audit`, the MS upload, one Play screenshot set). Every step is
    idempotent - re-run only the failed one; the failed MS upload had consumed nothing (build 5
    was accepted on the retry).
  - From `store/`, `../screenshots*/0[1-4]-*-69.png` matches all three hubs' folders: pass the
    hub's own directory.
- Temp dir: `/tmp/e2e/release-one.sh`, `archive-all.sh`, `submit-all.sh`, `asc-env.sh`
  (credentials read from `~/.ggcode/mcp_servers.yaml`, never printed), `asc-release-type.mjs`,
  `asc-appinfo.mjs`.

## Current state (2026-12-13): Play Console Hub iOS 1.0.3 and MS Store Hub 1.0.1 submitted

Owner's go at 03:20 CST (ship the Play Console Hub iOS fix as 1.0.3, and the MS Store Hub
updates on both platforms with it). Read back through the API at 03:57 CST - all three
**WAITING_FOR_REVIEW**, release type AFTER_APPROVAL:

| App | Version | Build | appStoreVersion | reviewSubmission |
|---|---|---|---|---|
| Play Console Hub (6843005182) | iOS 1.0.3 | 6 `e61f0c62-0068-4842-b074-a2c5649b85a7` | `3ff0315e-fb2e-4c5f-8a9f-cfd68671c49e` | `3570e60d-efe1-48a0-85e3-602ed0129659` |
| MS Store Hub (6844009904) | iOS 1.0.1 | 3 `a3151bf6-9eb3-4542-b81c-d17df30a664e` | `6f39b5fb-b9a4-4ecb-91c2-6925781c04ca` | `dca5d920-0bad-42af-aed1-f14e0cbbe47f` |
| MS Store Hub (6844009904) | macOS 1.0.1 | 4 `ed433e91-0962-4069-a3c0-647c0f7ea908` | `d996a85e-174f-498c-bb5c-cd3133762b14` | `a6e27697-4de8-4168-9271-9ec4d9d844aa` |

**Approved since** (ggops, read at 14:27 CST): MS Store Hub
iOS 1.0.1 - reviewSubmission `dca5d920-0bad-42af-aed1-f14e0cbbe47f` COMPLETE, item APPROVED,
version `6f39b5fb-b9a4-4ecb-91c2-6925781c04ca` READY_FOR_SALE on build 3, released
automatically. Play Console Hub iOS 1.0.3 - reviewSubmission `3570e60d-efe1-48a0-85e3-602ed0129659`
COMPLETE, item APPROVED (ggops, read at 15:27 CST); version `3ff0315e-fb2e-4c5f-8a9f-cfd68671c49e`
READY_FOR_SALE on build 6 (read back through the API at 15:17 CST). MS Store Hub macOS 1.0.1 -
reviewSubmission `a6e27697-4de8-4168-9271-9ec4d9d844aa` COMPLETE, item APPROVED (ggops, read at
01:23 CST on 2026-12-14); version `d996a85e-174f-498c-bb5c-cd3133762b14` READY_FOR_SALE on
build 4, released automatically. All three submissions of this pass are live. Still in review,
one: ASC Hub macOS 1.0 (`bc48857b-...`, WAITING_FOR_REVIEW since 01:44 CST on 2026-12-12).

- Play Console Hub iOS 1.0.3 is the fix the 1.0.2 note described: `AppModel.installGoogle`
  now returns the app count and the warnings the core attaches, and the key screen stays open
  with a warning (or, when there is none, the sentence the Mac hub shows about granting the
  service account access) instead of closing when a verified key lists nothing. The Games
  Services scope and the refused-call hint ride along (core).
- MS Store Hub 1.0.1 (iOS and macOS) ships the two server fixes made after the 1.0 builds: in
  demo mode a submission that failed preprocessing can be deleted (it was stuck), and
  `priceTiers` says the route does not exist in production and where prices are read. Same
  `whatsNew` on both platforms; review notes and contact were inherited from 1.0, screenshots
  were delivered again for the new versions.
- `3570e60d` is no longer the empty leftover: `submit` reused it for Play Console Hub iOS 1.0.3.

**Server artifacts are behind the apps (checked 2026-12-13 15:20 CST).** GitHub Release
binaries, crates.io, the three npm packages and the pinned Docker tags are all at v1.5.0
(`75a6613`, 2026-12-06). The hubs bundle newer code, so app users have it; users of the
standalone server do not. Not in v1.5.0: the server starts without a key (demo mode) on every
provider (`19200db`) and its fixes (`e8e2ce2`); the Play games scope and the enable-the-API
hints (`7f163c4`); the MS `priceTiers` hint and its skill text (`d94140b`); the `--check` exit,
stdin and timeout behaviour (`846eb93`); the `install.sh` fix (`41f7440` - the script is read
from `main`, so that one is already live for curl installs). Only Docker `latest` / `main`
carry all of it. Shipping it elsewhere needs a new tag (owner's call). No feature is waiting
there: the two `feat` commits since v1.5.0 are the hub apps.

What this pass taught (each cost a retry):

- **A Mac marketing version is pinned in `project.yml`, not passed to the script.**
  `archive-macos.sh` overrides only `CURRENT_PROJECT_VERSION`; a target without a
  `MARKETING_VERSION` archives on the default. The MS Store Hub Mac target had none, so
  `BUILD_NUMBER=4` produced `MSStoreHub-1.0.0-4.pkg` (validation failed, nothing was uploaded).
  `MARKETING_VERSION` 1.0.1 is now pinned under `MSStoreHubMac`. After editing `project.yml`
  run `xcodegen generate`: `archive-macos.sh` does not regenerate the project
  (`archive-appstore.sh` does).
- **`attach` takes the expected build number as a fifth argument** -
  `asc-version.mjs attach <appId> <versionId> <preReleaseVersion> <platform> <buildNumber>`.
  Without it the script lists the candidates and exits 4. It read the wrong `argv` slot until
  2026-12-13 and therefore never attached; fixed.
- **No credential entry on the simulator from automation:** idb cannot type into the SwiftUI
  `TextEditor` of the key sheet (`ui text` and hardware `ui key` produce nothing there, and the
  paste menu comes up with three items that carry no label). So *verify & save* with a real
  key was **not** run on the simulator for 1.0.3. What was run: the Debug build on a fresh
  dedicated simulator (onboarding, key sheet with the three prerequisites), the `warnings`
  parser extracted from the source against the real `--check` report, and the Release archive.
  The zero-app branch has no fixture (the test account sees 18 apps): its first real report
  will come from a user.
- The dedicated Play simulator was missing (`run-sim.sh --play` refuses to start then): created
  a new one (iPhone 17 Pro, iOS 27.2) and wrote its UDID to `.simulator-udid-play`.
- `asc-version.mjs` prints `uploadedDate` in US Pacific time without a zone suffix and
  `submitted=` in UTC: copy neither into a record as CST.
- `pkgutil --expand` does not list the `.app` (it stays inside `Payload`); use
  `--expand-full`.

### App ID capabilities (2026-12-14): no recipe existed, the rules were established live

- Owner's question: is there a recipe for configuring App ID capabilities such as Sign in with
  Apple? No - none of the 21 recipes covered `bundleIdCapabilities`. Now `enable-app-capability`
  (prompt + skill) does, plus a `bundleIdCapabilities` line in the server instructions. The
  verified rules and the method: `docs/app-id-capabilities.md`.
- The rule that matters: `settings` is mandatory for three capability types. `ICLOUD` and
  `APPLE_ID_AUTH` fail with 409 without it; `DATA_PROTECTION` answers 201 and stores nothing.
- Found on the way: `scripts/build-skills.mjs` had stopped mirroring `src/recipes.json` to
  `rust/recipes.json` on 2026-12-04 (the write line was dropped together with the Google Play
  server), so the Rust crate would have embedded stale recipes. Restored; nothing was lost
  because the source had not changed in between.
- Follow-up from the owner (same day): list ALL resources the API cannot create, not only the
  capability-related ones. Done as `portal-only-setup` (prompt + skill, first recipe in the list),
  a "No API for these" section in the server instructions (Rust + TS), cross-references from
  submit-for-review / signing-cert-device-profile / create-iap / create-subscription /
  enable-app-capability, and `docs/portal-only-resources.md` with the audit (catalog 4.4 checked
  against Apple's API reference and Help pages).
- Finding worth knowing: `apps` has no create and no delete operation - a new App record always
  starts in App Store Connect - and keys, agreements, App Privacy and App Review messages have
  no API at all. Do not promise these through `call_api`.
- Search lesson: a phrase such as "create app" is too greedy (it also matches "create in app
  purchase" and re-pinned that query to `apps_getCollection`, caught by an existing Rust test);
  pin specific phrases only ("create app record").

## Current state (2026-12-12): the key-check fix submitted on all four versions

Owner's go at 01:00 CST ("ship now; Mac: rebind a new build"). Read back through the API at
01:48 CST - all four **WAITING_FOR_REVIEW**, release type AFTER_APPROVAL:

| App | Version | Build | reviewSubmission | What changed |
|---|---|---|---|---|
| ASC Hub iOS | **1.0.2** (`61ec1201-42e2-4579-97a3-3f8cb893b6b9`) | 6 | `f4ba6423-…` (the open empty IOS one) | live by 12:57 CST - no user-visible change (see the correction) |
| ASC Hub macOS | 1.0 (`f0916859-…`) | **7** (was 5) | `bc48857b-…` (new; `029f3daf-…` canceled) | same, build replaced before the review started |
| Play Console Hub iOS | **1.0.2** (`18f507e2-93ce-4dcc-9717-8d84229e47d9`) | 4 | `36afd666-…` (the open empty IOS one) | live by 12:57 CST - only the core changes are real (see the correction) |
| Play Console Hub macOS | 1.0.1 (`9b6ac2d2-…`) | **5** (was 2) | `15d37c2a-…` (new; `e087a17c-…` canceled) | same, plus the corrected description sentence (run `text` in place - no 1.0.2 needed) |

**Closed 2026-12-12 (ggops patrol 21:24 CST; same result as the 12:57 CST read-back):**

- ASC Hub iOS 1.0.2: `f4ba6423-837b-41f1-b654-86825987882a` COMPLETE, item APPROVED; version
  `61ec1201-42e2-4579-97a3-3f8cb893b6b9` READY_FOR_SALE on build 6.
- Play Console Hub iOS 1.0.2: `36afd666-32e3-4c87-825b-7408cd43e22e` COMPLETE, item APPROVED;
  version `18f507e2-93ce-4dcc-9717-8d84229e47d9` READY_FOR_SALE on build 4.

Nobody polls these two any more.

**Closed 2026-12-13 (ggops patrol 01:22 CST):** Play Console Hub macOS 1.0.1 -
`15d37c2a-1487-414c-89cd-0d19879add35` COMPLETE, item APPROVED; version
`9b6ac2d2-bb1e-4b3f-8cc2-7e2894e48c95` READY_FOR_SALE on build 5 (AFTER_APPROVAL). The
corrected description sentence is live with it; no macOS 1.0.2 follow-up. Nobody polls it.

**Still open:** ASC Hub macOS `bc48857b-aa50-48bd-a68f-74ed41eceae4` (WAITING_FOR_REVIEW) - the
key-check fix for the Mac app; ggops reports its approval / rejection only. Of the submissions
of 2026-12-13 (section above) MS Store Hub iOS 1.0.1 and Play Console Hub iOS 1.0.3 were
approved the same day and MS Store Hub macOS 1.0.1 on 2026-12-14; nothing else is open.

Build numbers are shared by both platforms of a universal app: ASC Hub has used 1-7,
Play Console Hub 1-5. Store pointers updated: `aschub-metadata.mjs` (VERSION, APP_INFO),
`play-console-hub.ids.json` (version, appInfo, macAppInfo), `listing.json` / `listing-play.json`
(`whatsNew`). At 01:48 the live versions were untouched (ASC Hub iOS 1.0.1 (3), Play Console Hub
iOS 1.0.1 (3) and macOS 1.0 (1)); by 12:57 CST both iOS 1.0.2 had replaced them.

**Correction (12:57 CST, same day).** The two iOS submissions rest on a wrong analysis and
their What's New overstates them. The iOS targets (`ASC_Hub`, `PlayConsoleHub`, `MSStoreHub`)
compile `Sources/` plus the Rust core only - no HubKit: the key check runs in process
(`Rust.setCredentials` / `installGoogleCredentials` -> `asc_set_credentials`, JSON built in
Rust), so iOS never had the "Unexpected reply from the key check" defect, and its Google key
sheet (`Views/GoogleKeySheet.swift`) has always carried the three-step prerequisites checklist.
What builds 6 and 4 really carry is the refreshed core (the `games` scope and the error hints
for Google Play; nothing visible for ASC Hub). The published notes say more: ASC Hub iOS 1.0.2
claims a key-check fix, Play Console Hub iOS 1.0.2 claims the key screen now explains why a
verified key lists no app - iOS does not show that reason yet (`installGoogle` discards the
`warnings` the core returns). `whatsNew` cannot be edited once a version is in review or live
(409 STATE_ERROR), so the notes stand until the next version; a Play Console Hub iOS 1.0.3
that shows the warning would make the sentence true (done: submitted as 1.0.3 on
2026-12-13). Lesson: before calling a shipped defect
"affected" on a platform, name the code path there - the iOS and Mac hubs share no UI code.

Known small items / pending decisions (as of 12:57 CST):

- **Pending, owner's call:** the inaccurate What's New of ASC Hub iOS 1.0.2 - only a new
  version can replace it; recommendation: leave it, the note names a failure iOS users never
  had. (The other item, a Play Console Hub iOS 1.0.3 that shows why a verified key lists no
  app, was submitted on 2026-12-13.)
- **To improve:** the Play Games Services operations (`achievementConfigurations_*`,
  `leaderboardConfigurations_*`, `applications_listHidden`, the resets) take a numeric Play
  Games `applicationId`; a package name answers 400 "Invalid applicationId", and neither the
  parameter description nor the hint says so.
- **Outside our control:** Google has closed the legacy `inappproducts_get` /
  `inappproducts_list` for the account (the hint names the `monetization_onetimeproducts_*` /
  `monetization_subscriptions_*` replacements); Microsoft's
  `applications_submissions_pricetiers` has no route in production.
- **Not verified on purpose:** the 133 Play write operations were never run against the live
  account (read-only rule).
- **Leftover record:** none - `3570e60d` was reused for the Play Console Hub iOS 1.0.3
  submission of 2026-12-13.
- **Temp dir:** `/tmp/e2e` (67 MB: helper copies, the verification scripts `asc-version.mjs` /
  `asc-state.mjs`, logs; no key material) stays until the ASC Hub macOS review ends - every other
  submission of the 2026-12-12 / 2026-12-13 passes is approved (the last, MS Store Hub macOS
  1.0.1, on 2026-12-14) - a rejection needs `asc-version.mjs` (cancel, whatsNew, attach) to fix
  metadata - then delete it.

New pitfalls from this pass (each cost a failed request or a retry):

- **appInfo ids rotate.** The iOS appInfo recorded on 2026-12-8 (`f5e3758a` ASC Hub,
  `74d356f1` Play) answers 404 today. Read `GET /v1/apps/<app>/appInfos` and tell the platforms
  apart by state: the one in READY_FOR_SALE is iOS (it has a live version), the one in
  review is macOS. Now: ASC Hub iOS `e928c66b-9ef3-4087-9650-3195c28a7068`, Play iOS
  `e2f0ee55-9b0a-4a12-bbc7-e0f84e9b1b78` (it was recorded as the *Mac* one), Play macOS
  `00242dfe-3a83-4748-9789-da41e8239e42`.
- `category` on a live appInfo answers 409 `RELATIONSHIP.INVALID_STATE` (categories and the
  age rating are inherited by the new version) - nothing to do for an update.
- Removing a version from review: `PATCH {submitted:false}` is rejected ("submitted must be set
  to true"); `PATCH {canceled:true}` works (submission CANCELING -> COMPLETE, version
  DEVELOPER_REJECTED = editable again), then `review` binds the new build and `submit` files a
  new submission. That is the way to replace the build of a version that is waiting or in
  review; it costs the queue position.
- `text` does not write `whatsNew` (the field in `listing*.json` is only a record); set it with
  a PATCH on the en-US `appStoreVersionLocalizations` (done by a one-off helper this time).
- Transporter and Node both hit intermittent TLS failures against Apple around 01:15 CST
  (`kCFErrorDomainCFNetwork -1001` / `-1200`, undici `ConnectTimeoutError`, "socket
  disconnected before secure TLS connection was established") while curl to the same host
  answered in 1.2 s. They cleared by themselves: retry every 20 s, and never run two uploads
  at once. `NODE_OPTIONS=--dns-result-order=ipv4first` and the LAN proxy made no difference.
- `uploadedDate` of a build is Pacific time with a `Z` suffix: build 6 shows
  `2026-12-11T09:11` for an upload at 01:11 CST on 12-12.
- `profiles.mjs store [--play]` recreated both Mac AppStore profiles (the installed ones were
  `.provisionprofile`, which a `*.mobileprovision` scan misses).
- Play with the ggops service account: the owner enabled the Reporting API and both Play Games
  Services APIs on 2026-12-12, so only the two legacy `inappproducts_*` reads stay closed. The
  Play Games APIs take a numeric `applicationId`, not the package name (400 otherwise).

No empty reviewSubmission is left any more (2026-12-13: `3570e60d` was reused for iOS 1.0.3).
05:27 CST read-back: Play Console Hub macOS `15d37c2a-…` **IN_REVIEW**, the other three still
WAITING_FOR_REVIEW. Since then both iOS 1.0.2 (2026-12-12) and Play Console Hub macOS 1.0.1
(2026-12-13) went live (see "Closed" above); ggops now reports on ASC Hub macOS only.

## Current state (2026-12-09)

- MS Store Hub (Track D), 2026-12-07: **code complete, verified locally, not yet
  uploaded.** Rust `cargo test --lib` 144/144; `ASC_HubMac` tests 37/37 (8 new
  `MicrosoftStoreTests`); `MSStoreHubMac` builds with `msstore-mcp` embedded and
  signed `gg.ai.msstorehub` (sandbox + network.client); iOS `MSStoreHub` builds,
  installs and runs in demo mode on its simulator (Today lists the six Store
  recipes, Settings and the Azure AD sheet render). Artifacts rebuilt from the
  final source (`Prebuilt/msstore-mcp`, `play-mcp`, `asc-mcp`, iOS xcframework).
  Store copy ready in `apple/ASC_Hub/store/` (`listing-ms.json` 2819 chars,
  keywords 95/100; `ms-store-hub.md`). **D3 done (2026-12-07):** ggops ran
  `profiles.mjs dev|ios|store --ms` - bundle id `43G93KUX6X` (UNIVERSAL), profiles
  `2BP3T26765` (Mac Development), `Y4LXFY259K` (AppStore, iOS) and `9HDAU9LMK2`
  (Mac AppStore), all ACTIVE with certificates whose private key is on the build
  Mac; the signed Mac Debug build (`MSStoreHubMac`) launches with the dev profile.
  D3 had been recorded as owner-blocked because the `APP_STORE_CONNECT_*` variables
  are not exported in the agent shell; the key config is on the build Mac, so that
  was wrong. **Remaining:** D4 the App Store record + `ms-store-hub.ids.json` - the
  owner's first attempt found no bundle id in the New App form, because the record
  step was listed before the profiles step (order fixed above); unblocked once the
  id was registered, the owner creates the record in the web UI. D5 archive +
  upload + metadata + screenshots (`screenshots-ms/`) + submit. Handed to ggops
  over LAN chat at 17:27 the same day (D3 + D5; the owner creates the D4 record);
  ggops reports the profile, build and submission ids back. ggops' 40-minute poll
  for the record timed out at 18:21 and the record was still missing at 19:29.
  **D4 done (19:40):** the owner created the record in the web UI - app
  `6844009904` "MS Store Hub" (SKU `mstorehub`), version 1.0 for iOS and for
  macOS, age rating and App Privacy done; `ms-store-hub.ids.json` is filled and
  ggops has the ids. **Remaining:** D5 archive + upload + metadata + screenshots
  (`screenshots-ms/`) + submit (ggops). One gate stood before review: `main` had
  to be pushed - `origin/main` (f0bdde4) lacked `d9fc4a3`, which carries the
  Microsoft section of the privacy policy the listing links to. Cleared the same
  evening on the owner's request: `f0bdde4..70d6001` pushed, the live policy
  returns HTTP 200 with the Microsoft section, ggops continues with the text push.
  Copy decision (2026-12-07): the sentence "only unsealed while a paired client
  has a session" was wrong - `AppModel.bootstrap()` restores saved credentials at
  launch and `stop_server` does not clear them, so they stay installed in the
  core whatever the pairing state. Replaced in the shared Today card and in the
  repo copies of all three listings with what the code does (sealed on device,
  opened only by the app's server; paired clients never receive the key).
  Fixed 2026-12-11: `--check` in demo mode answers from fixtures on all three servers
  (see "Verification pass 2026-12-11" at the end).
  **Mac in-app key check - fixed (2026-12-07 22:00).** "Verify" in the native
  Mac app answered "Unexpected reply from the key check. ()" with a good Azure
  AD key (the same helper and key pass from a terminal), which is why the first
  macOS upload was never submitted. Two defects in code shared by all three Mac
  hubs: (1) a sandboxed app cannot start a helper that carries its own App
  Sandbox profile - the child inherits the app's sandbox, the second profile is
  refused and the helper dies on `SIGTRAP` before `main`; (2) `--check` printed
  its report but only exited when the check failed - on success it minted a
  second token and served stdio until stdin closed, and the app waits for that
  exit. Fixes (`846eb93`, `355cff8`): `scripts/embed-helper.sh` also seals a
  copy (`Contents/Resources/<helper>.check`) that the app launches for its own
  calls (clients keep the sandboxed original); `cli::run` exits right after the
  report; `CredentialStore.runHelper` hands the helper a closed stdin, gives up
  after 120 s and reports how a silent helper ended instead of "()". Verified
  from inside the sandboxed MS Store Hub app with the real key: `ok`, 5 apps,
  5.7 s; `MSStoreHubMacTests` 3/3, `ASC_HubMac` tests 39/39, `cargo test --lib`
  144/144. All three `Prebuilt/*-mcp` helpers are rebuilt.
  **The copy needs two entitlements.** It was first sealed with `inherit` only:
  it archives and runs fine, and Transporter then rejects the package ("App
  sandbox not enabled. The following executables must include the
  com.apple.security.app-sandbox entitlement"). It is now sealed with
  `app-sandbox` + `inherit` - the first satisfies validation, the second lets the
  sandboxed app start it. MS Store Hub 1.0.0 (2) archived that way passes
  `altool --validate-app` with no errors (nothing uploaded at that point). Any
  other hub's Mac build needs the same pair, so rebuild from `355cff8` or later.
  **CI:** `origin/main` is red at `34137a7` (`rust-ci` Tests: on Linux
  `URLSession` is in `FoundationNetworking`) until the fix commits are pushed;
  `846eb93` carries the import and was verified in a Linux container.
  **Carried over to the other hubs:** every Mac hub build made before this
  point has both defects, including Play Console Hub macOS 1.0 - which is
  **live** (version `b96d1249-…` READY_FOR_SALE, submission `aa97f16a`
  COMPLETE; read through the API on 2026-12-07 22:40). A new customer entering
  a Google key in the native Mac app cannot verify it: reproduced with
  `play-mcp` too (see the Play Console Hub track below). The client-side
  helpers are unaffected. Fixed by Play Console Hub macOS 1.0.1, submitted
  2026-12-07. Details in `specs/msstore-hub/tasks.md` ("In-app key
  verification", "Transporter validation", "Play Console Hub"). ASC Hub for Mac 1.0
  (in review since 2026-12-03) was built before the fix as well - see the state
  list at the end.
  **Submitted (2026-12-07):** iOS 1.0.0 (1), reviewSubmission `9180ba51-…`, and
  macOS 1.0.0 (2), build `6b2ae396-…` on version `b695dfcd-…`, reviewSubmission
  `79f94f64-…` - both WAITING_FOR_REVIEW, AFTER_APPROVAL; exactly two submissions
  on the app, read back through the API. ggops uploaded the validated pkg (the
  first `altool --upload-app` hit -1001 on its list-apps call; the retry went
  through the LAN proxy). Build 1 (`c8fc53b7-…`) stays uploaded, unattached.
  **Approved and live (2026-12-08):** iOS 1.0.0 (1) - submission `9180ba51-…`
  COMPLETE, item APPROVED, version `43a89b04-…` READY_FOR_SALE (read through
  the API at 05:26). macOS 1.0.0 (2) - submission `79f94f64-…` COMPLETE, item
  APPROVED, version `b695dfcd-…` READY_FOR_SALE on build `6b2ae396-…` (read at
  08:29). Both after ggops' reports, each read back. **Track D is complete:**
  MS Store Hub 1.0 is on the App Store on both platforms; ggops no longer polls
  the app.
  **Remaining for the owner:** rotate the Microsoft test keys that were pasted
  in chat, and OK the deletion of the credential backup at
  `~/Library/Application Support/ms-hub-container-reset-20261207/`.

- Play Console Hub (Track C): code complete and verified — `ASC_HubMac` tests 29/29,
  `PlayConsoleHubMac` + both iOS Simulator targets build, embedded `play-mcp` signed
  `gg.ai.playconsolehub` (sandbox + network.client). Bundle id `gg.ai.playconsolehub`
  (UNIVERSAL) registered; profiles `gg.ai.playconsolehub Mac Development` (74FF75342N) and
   `gg.ai.playconsolehub AppStore` (A6W36GGDH8) created and installed. App Store record
   **created** (app 6843005182, universal: iOS version 55db71e4…, macOS version b96d1249…;
   `store/play-console-hub.ids.json` is filled). Done through the API: copyright, en-US
   listing copy on both versions, privacy-policy URL + subtitle, categories + age rating,
   price tier ($1.99, set by the owner), and **all 11 screenshots COMPLETE**
   (`screenshots-play/`: iPhone 6.9" 4 + iPad 13" 3 on the iOS version, Mac 4 on the macOS
   version). **Builds uploaded and attached (2026-12-04):** iOS 1.0.0 (1)
   `1d760110-9c28-4438-8743-b81a76c320d2` on the iOS version, macOS 1.0.0 (1)
   `10691947-015b-4bec-946c-12444fdc6c73` on the macOS version, both VALID; review contact +
   notes written on both; `--play audit` is clean for both. Code verified: `ASC_HubMac` tests
   29/29 (two-stores ConfigEditor included), iOS `PlayConsoleHub` builds. The macOS App Store
   profile `gg.ai.playconsolehub Mac AppStore` (VZW29Q5MP5) was created for this.
   **Submitted 2026-12-04 (ggops):** iOS submission `648cab6b`, macOS `aa97f16a`, both
   WAITING_FOR_REVIEW. Two live pitfalls, now handled by the script: (a) the version item needs
   `contentRightsDeclaration` on **/v1/apps/{id}** (409 otherwise; not on appInfos or
   appStoreVersions) - `submit` sets DOES_NOT_USE_THIRD_PARTY_CONTENT when missing; (b) Apple
   caps concurrent submissions per app (CONCURRENT_REVIEW_SUBMISSION_LIMIT_EXCEEDED, 5) and an
   empty submission can be neither cancelled nor deleted, so each failed `submit` that created
   one burned a slot (three leaked IOS ones: 4c28a6b6, 36afd666, 3570e60d - since reused:
   4c28a6b6 for iOS 1.0.1, 36afd666 and f4ba6423 for the iOS 1.0.2 releases of 2026-12-12;
   3570e60d for the iOS 1.0.3 release of 2026-12-13 - none is left) - `submit` now
   reuses an open empty submission before creating a new one.
   **Outcome (2026-12-05):** iOS 1.0 READY_FOR_SALE (on the App Store, submission 648cab6b
   COMPLETE); macOS 1.0 still IN_REVIEW (submission aa97f16a).
   **2026-12-07 22:40:** macOS 1.0 is READY_FOR_SALE too - and it carries the
   in-app key check defect: started by the sandboxed app, its `play-mcp` dies on
   `SIGTRAP` before `main` (reproduced from a sandboxed host with the bundle's
   own helper: signal 5, 0 bytes on stdout), so a Google key entered in the Mac
   and answers (exit 0).
   **Submitted (2026-12-07 23:28, on the owner's go):** macOS 1.0.1, version
   `9b6ac2d2-…`, build `119cac9a-…` (1.0.1 (2), VALID), reviewSubmission
   `e087a17c-…` - WAITING_FOR_REVIEW, AFTER_APPROVAL; read back through the API;
   IN_REVIEW by 2026-12-08 05:26.
   macOS 1.0 stays READY_FOR_SALE until it is approved; iOS 1.0 untouched.
   The 1.0.1 listing inherited 1.0's description, so it still carries the old
   "only unsealed while a paired client has a session" sentence (see the state
   list: listing copy not pushed).
   `main` was pushed on the owner's go (`34137a7..7aa1ddc`, CI run 47849874235
   green). The release lessons - CFBundleVersion, proxy, `--apple-id`, the stale
   `appInfo` id in `store/play-console-hub.ids.json` - are in
   `specs/msstore-hub/tasks.md` ("Play Console Hub").
   **Remaining (ggops):** Track A publish is complete. Both wrappers are on npm at 1.5.0
   (`@ggaiteam/google-play-mcp` first-published by hand on 2026-12-06,
   `@ggaiteam/microsoft-store-mcp` backfilled by CI the same day; both install from a clean
   cache against the v1.5.0 release) and publish automatically from every tag now that trusted
   publishing and the `NPM_PUBLISH_*` variables are in place (see "Microsoft Store packaging").
   Build tip: another Xcode build on this Mac holds `/Volumes/new/XCode/.../build.db`
   (Xcode uses a custom build location); add `OBJROOT=/tmp/<dir>/Intermediates.noindex
   SYMROOT=/tmp/<dir>/Products` to `xcodebuild` when that happens (`-derivedDataPath`
   alone does not unlock it). Release owner: ggops.

- Server: v1.5.0 tagged 2026-12-06 (Microsoft Store server; version pins: root package,
   both npm wrappers, crate). v1.4.0 published (npm, crates, Docker, 12 release assets);
   CI green on `30dad6b`.
- ASC Hub iOS 1.0, **build 2** (iOS 16.0 deployment target): **READY_FOR_SALE** (read
  through the API on 2026-12-08; submission `5e181089-...` COMPLETE). It was
  resubmitted after the Guideline 2.1 rejection of build 1: reviewSubmission
  `5e181089-...` (the same submission the
  version stayed attached to), version `d375b62a-...`, appInfo `f5e3758a-...`, build
  `50eded7e-...`, $1.99, `AFTER_APPROVAL`. App Review notes (3,167 chars) cover Apple's six
  requested items and an 84 s screen recording from a physical iPhone X (iOS 16.7.16) is attached
  as `appStoreReviewAttachments`.
  **Submitted (2026-12-08 23:20, on the owner's instruction to update every live version
  that is not in review):** iOS 1.0.1, version `4e8ed162-...`, build `68c185e6-...`
  (1.0.1 (3), VALID), reviewSubmission `963e1b7e-...`): **APPROVED** between
  11:23 and 12:23 CST on 2026-12-09 - submission COMPLETE, item APPROVED, version
  READY_FOR_SALE (found by ggops, read back through the API). Built from `d7134f4` (Rust core rebuilt;
  `project.yml` pins the iOS target to 1.0.1 (3)); smoke-tested on a dedicated simulator
  (launch, Demo Mode, Today) before archiving. Listing: corrected description, `whatsNew`
  written, screenshots / review contact / notes inherited. The review notes are
  byte-identical to the notes that got 1.0 approved (3,167 chars) and the same 84 s
  recording is attached again (`869e23f9-...`, COMPLETE).
- ASC Hub **for Mac** 1.0 (version `f0916859-...`): **REJECTED** by App Review between
  01:23 and 03:23 CST on 2026-12-09 (submission `1190b939-...`, found by ggops; build 2 from
  `a3ec10bf-...`). The Resolution Center text is not exposed by the API and no App Store
  Connect login was available on the build Mac, so the reason was reconstructed from the
  build: see the pitfalls (the server could not start without a key and the notes described
  the iOS app). **Re-submitted 2026-12-09 04:33 CST** with build `401a371a-...` (1.0.0 (5),
  VALID, from `19200db`: demo mode without a key on every provider + the hub writes
  `ASCHUB_DEMO_WITHOUT_KEY=1` while there is no key), rebuilt universal helper, notes
  rewritten for the Mac app (3,933 chars: menu-bar popover, one-line Terminal recipe that
  prints a fixture answer, how to review through a registered AI tool). Review submission
  `029f3daf-...` - **WAITING_FOR_REVIEW**, AFTER_APPROVAL; the rejected `1190b939-...` was
  cancelled to release the version (see the pitfalls). Build 4 (`1.0.0 (4)`) was uploaded
  before the helper rebuild was noticed and is unused. Owner follow-up: read the Resolution
  Center message in App Store Connect to confirm nothing else was asked for.
- Play Console Hub **iOS 1.0.1** (version `31fc32fc-...`, build `42044d03-...` (1.0.1 (3),
  VALID), reviewSubmission `4c28a6b6-...` - a leftover empty IOS submission, reused):
  submitted 2026-12-08 23:20, AFTER_APPROVAL; **APPROVED** between 11:23 and 12:23 CST
  on 2026-12-09 - submission COMPLETE, item APPROVED, version READY_FOR_SALE (found by
  ggops, read back through the API). Same procedure as ASC Hub iOS 1.0.1
  (`archive-appstore.sh --play 1.0.1 3`):
  corrected description + `whatsNew`, review notes unchanged (865 chars), screenshots
  inherited. Build number 3 because
  the Mac app already used 1 and 2 (see the `beta` pitfall).
- MS Store Hub (both platforms on 1.0): no update needed - the shipped builds are the
  current code and the listing already has the corrected copy (checked 2026-12-08).
  Superseded on 2026-12-13: the two server fixes made after those builds went out as 1.0.1 on
  both platforms (see the 2026-12-13 state).
- **Listing copy.** `d9fc4a3` removed, from all three listings and the Today card, the claim
  that the key is "only unsealed while a paired client has a session" - it stays installed
  regardless of pairing. Pushed on 2026-12-08 with the two iOS 1.0.1 submissions (ASC Hub,
  Play Console Hub): their descriptions carry the corrected sentence and their builds the
  corrected Today card. Both went live on 2026-12-09, so the corrected sentence is
  what iOS users see now. Still on the old wording: **Play Console Hub macOS** - 1.0 (live)
  and 1.0.1 (in review, inherited it), which cannot
  be edited while in review: ship a macOS 1.0.2, and before archiving it rebuild the helper
  (`rust/build-macos.sh --force --play`, see the pitfall above - the owner cleared ggops's
  denial rule for that script on 2026-12-09), then run `text` before submitting it.
  ASC Hub for Mac 1.0 and MS Store Hub 1.0 never had the sentence. Follow-up for ggops.
  **Done on 2026-12-12, without a 1.0.2:** the in-review macOS 1.0.1 was withdrawn
  (`PATCH {canceled:true}` on `e087a17c-…`), which makes the version editable again; `text`
  corrected its description in place, it was rebound to build 5 and resubmitted
  (`15d37c2a-…`). Approved on 2026-12-13: 1.0.1 is live on build 5 and carries the corrected
  sentence, so macOS users see it after the update; no 1.0.2 was needed.
- Leftover (updated 2026-12-13): none. `3570e60d-efe1-48a0-85e3-602ed0129659` was reused
  for Play Console Hub iOS 1.0.3. The others were consumed:
  `4c28a6b6-...` for iOS 1.0.1, `36afd666-32e3-4c87-825b-7408cd43e22e` for Play Console Hub
  iOS 1.0.2 and `f4ba6423-837b-41f1-b654-86825987882a` for ASC Hub iOS 1.0.2 (both COMPLETE on
  2026-12-12, nothing to poll); ASC Hub's Mac counterpart `029f3daf-...` was reused for the
  1.0 re-submission and then canceled on 2026-12-12. An empty submission is harmless (no
  items) and cannot be deleted through the API; `submit` reuses it when it needs one.

## Verification pass 2026-12-11: Play and MS Store servers, and a shipped key-check defect

Question asked: were `play-mcp` and `msstore-mcp` tested end to end with the credentials
ggops/homeops keep, over every action that can be performed - and are they perfect? Answer:
no. Measured below with the real signed helper binaries (rebuilt from the fixed sources) and
homeops's credentials, **read-only against the live accounts**.

### What was run

| Layer | Play | MS Store | ASC |
|---|---|---|---|
| Keyless start | exits 1 with a hint; `MCP_DEMO=1` and `ASCHUB_DEMO_WITHOUT_KEY=1` serve in ~25 ms | same | same |
| `--check` in demo mode, network blocked | ok, 2 fixture apps, 16 ms | ok, 2 fixture apps, 39 ms | ok, 2 fixture apps, 0.6 s |
| Demo sweep over the whole catalog | 57 of 206 ok; 149 `Not available in demo mode`; 0 failures | 32 of 32 ok (78 calls) | not part of this pass |
| Real credentials, read-only | starts in 1.1 s; 13 operations against the live API; edits: open -> read -> validate -> **discard** | starts in 1.7 s; 29 of 30 read-only calls ok | `--check`: 33 apps |
| Credential path the hub apps use | `GOOGLE_PLAY_SERVICE_ACCOUNT_FILE` | `MICROSOFT_STORE_CREDENTIALS_FILE` (`--check` ok, 5 apps) | `APP_STORE_CONNECT_CREDENTIALS_FILE` (`--check` ok, 33 apps) |
| Hub key-check path, real HubKit code + real helper | not affected | not affected | demo: "Key verified · 2 apps"; real: "Key verified · 33 apps" |

No write operation was sent to a live account (Play: 133 non-GET operations, MS Store: 18;
none exercised for real). One side effect to know: the first real-mode run opened an edit on
`org.tailcoop.vpn` that was never committed (it expires by itself).

### Shipped defect: the ASC hubs reject every valid key (fixed in source, needs new builds)

Since `f23a7de` (2026-12-04) `asc-mcp --check` pretty-prints its report, so its first line is
only `{`. `CredentialStore.check` read that first line only, so `HubModel.saveKey` answered
"Unexpected reply from the key check. ({...)" for every valid key: the key file was written,
but `keyInfo` never was, so onboarding never completed. Reproduced with the helper embedded in
the shipped builds (`apple/ASC_Hub/Prebuilt/asc-mcp` of 2026-12-09) and the HubKit parser
verbatim. Not caught because the owner's devices were verified before 2026-12-04 and App
Review uses the keyless demo mode. Affected: **ASC Hub for Mac 1.0 build 5 only**. (Corrected 2026-12-12: this sentence first
named ASC Hub iOS 1.0 and 1.0.1 as affected - wrong. The iOS targets do not compile HubKit;
they verify in process through `asc_set_credentials`, which returns JSON built in Rust, so iOS
never showed this error.) Play Console Hub and MS Store Hub (Mac) parse the whole output and
are not affected. Fix: `checkReport(_:)` reads the whole
report and still accepts a one-line one; tests in `HelperSpawnTests` (pretty and one-line
report, helper error, unreadable output, and the bundled helper's own demo report).
**Owner decision:** iOS needs 1.0.2; for macOS either let build 5 through and follow with a
fix release, or replace the build before the review starts (costs the queue position).
**Submitted on the owner's go (2026-12-12 01:32-01:47 CST):** iOS 1.0.2 (6) and macOS 1.0
on build 7 - see "Current state (2026-12-12)" at the top of this chapter. Only the Mac app
needs it: iOS 1.0.2 (6) went live the same day with no user-visible change (see the
correction there).

### Fixed in the same change (demo mode and `--check`)

- `msstore-mcp` demo: a submission that failed preprocessing kept advancing to Published on
  the next polls. A failure is final now, and a failed submission can be deleted (the only
  committed one that can). Before, the product was stuck for good: create refused while the
  failed one was pending, delete refused because it was committed.
- `play-mcp` demo: `inappproducts_get` always answered 404 (the legacy operation passes
  `sku`, the handler read `productId`).
- `--check` in demo mode: `play-mcp` sent the placeholder token to Google and failed after
  2.9 s; `asc-mcp` refused without a key. All three answer from fixtures now, network blocked.

### Found, not fixed (decisions or work outside this pass)

- **Play with the ggops service account - what is still blocked.** The app list comes from the
  Play Developer Reporting API; the owner enabled it in `ggops-516409` on 2026-12-12, so
  `play-mcp --check` now passes with 18 apps and no warning and the Hub has an app to pick.
  Measured again against the live account: of the 53 non-edit GET operations 22 answer, 24 more
  are reachable (placeholder ids get 400/404), 7 were blocked. Play Console admin rights cover
  none of the causes - each Google API is enabled separately in the service account's project:
  4 Play Games Services reads need the **Google Play Games Services Publishing API**
  (`gamesconfiguration.googleapis.com`), `applications_listHidden` needs the **Google Play
  Games Services Management API** (`gamesmanagement.googleapis.com`) - it first answered
  "insufficient authentication scopes" because the default scopes did not request `games`
  although the catalog declares it for all 18 Game Management operations (fixed: the defaults
  include it now) - and the two legacy `inappproducts_*` reads are closed by Google ("migrate
  to the new publishing API") so they can never succeed for real; their hint names the
  `monetization_*` replacements. Enabling those two APIs in the project is all that is left.
- **MS Store `applications_submissions_pricetiers` has no route in production.** The catalog path
  is the documented one (`GET .../submissions/{submissionId}/priceTiers`, docs updated 2026-11-26)
  and the request is right, but the API answers 404 on all five submissions of the account (four
  published, one pending) - and without a token it answers 404 where every existing route answers
  401 and only made-up routes answer 404. The endpoint is documented but not deployed for this
  account (or not yet at all). Until Microsoft enables it the operation cannot succeed: its
  description, the skill `msstore-update-listing` and its 404 hint say so and name the documented
  ids to use instead. The demo still rehearses the documented response.
- **No upload operation for flight or add-on submissions** in `msstore-mcp` (only
  `applications_submissions_uploadarchive`). In the demo a flight submission with
  `PendingUpload` packages therefore fails preprocessing, as it would for real.
- **Credential variable names.** homeops's file uses `MSSTORE_TENANT_ID` / `MSSTORE_CLIENT_ID`
  / `MSSTORE_CLIENT_SECRET`; `msstore-mcp` reads `MICROSOFT_STORE_*` (the names must be
  mapped) or `MICROSOFT_STORE_CREDENTIALS_FILE`, which is what the hub app writes.
- Play demo rehearses 57 of 206 operations; the 149 others need real credentials. The README
  says so now.
- The 13 clippy findings under `cargo clippy --all-targets` are all in test code of files
  this change did not touch; CI runs `cargo clippy -- -D warnings` (clean).

### Running the Mac tests on this build Mac

`xcodebuild test -scheme ASC_HubMac` still hangs (see the pitfalls). What works: symlink
`apple/HubKit/Sources/HubKit/*/*.swift` into a SwiftPM package named `ASC_Hub_Mac` plus the
files of `apple/ASC_Hub/TestsMac` as the test target, then `swift test --skip` the two tests
that need the bundled helper (42 run). For those two, compile HubKit with
`swiftc -emit-library -enable-testing` and call `CredentialStore.runHelper` +
`checkReport` against `apple/ASC_Hub/Prebuilt/asc-mcp` from a small program.

Verification of this change: `cargo test` 149 passed, `cargo fmt --check` clean,
`cargo clippy -- -D warnings` clean, Swift 42 tests passed, the three helpers rebuilt
(`rust/build-macos.sh --force`, `--force --play`, `--force --ms`), sweeps as above.
