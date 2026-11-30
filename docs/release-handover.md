# ASC Hub + appstore-connect-mcp: release runbook (handover)

Owner of future releases: **ggops** (`ggops_homeops` on LAN chat). This repo ships two
independent release tracks. Both are already automated end to end; this file is the
operational checklist and the list of things that can only be done by the account owner.

| Track | Artifact | Trigger | Automation |
|---|---|---|---|
| A. MCP server | npm `@ggaiteam/appstore-connect-mcp`, crates, Docker/ghcr | `git tag vX.Y.Z && git push origin vX.Y.Z` | `npm-publish.yml`, `crates-publish.yml`, `docker.yml`, `release.yml` (OIDC, no tokens) |
| B. ASC Hub iOS app | App Store app **6840640117** (SKU `ASCHub`, bundle `gg.ai.aschub`, team `EGZFS7M525`) | manual, this runbook | `apple/ASC_Hub/archive-appstore.sh` + `apple/ASC_Hub/store/aschub-metadata.mjs` |

## Track A: MCP server release

Follow `GGCODE.md` > "Release & npm publish" (tag-driven). Verified rules that live there:
`--provenance=false`, version comes from the tag, verify on the registry (not `npm view`),
and stage the complete tree when committing a release. Rust: `cargo test` + `clippy` must be
green; codegen snippets are compile-verified in tests (swiftc / tsc / py_compile), so a new
snippet that does not compile fails CI by design.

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
asc-hub-metadata text                   # localization + subtitle + privacy URL + copyright
asc-hub-metadata category               # DEVELOPER_TOOLS + PRODUCTIVITY, age rating 4+
asc-hub-metadata review                 # reviewDetail (contact + notes) + attach latest build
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

## Current state (2026-11-30)

- Server: v1.3.0 published (npm, tag `v1.3.0`, crates, Docker); CI green on `54f2b6f`.
- ASC Hub 1.0, **build 2** (iOS 16.0 deployment target): **WAITING_FOR_REVIEW** after the
  Guideline 2.1 rejection of build 1. reviewSubmission `5e181089-...` (the same submission the
  version stayed attached to), version `d375b62a-...`, appInfo `f5e3758a-...`, build
  `50eded7e-...`, $1.99, `AFTER_APPROVAL`. App Review notes (3,167 chars) cover Apple's six
  requested items and an 84 s screen recording from a physical iPhone X (iOS 16.7.16) is attached
  as `appStoreReviewAttachments`. After approval it auto-releases; if Apple rejects again:
  fix -> bump build (`archive-appstore.sh 1.0.0 3`) -> upload -> `beta` -> `review` -> `submit`.
- Leftover: an empty `READY_FOR_REVIEW` reviewSubmission (`a38ed7ca-...`) created while working
  out the re-submission path. Harmless (it holds no items) and cannot be deleted.
