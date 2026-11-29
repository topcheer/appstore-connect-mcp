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
- Apple's API occasionally returns an undici `ConnectTimeoutError`; verify state, then retry.

## Current state (2026-11-28)

- Server: v1.3.0 published (npm, tag `v1.3.0`, crates, Docker); CI green on `c5e11bb`.
- ASC Hub 1.0 (build 1): **WAITING_FOR_REVIEW** (reviewSubmission `5e181089-...`,
  version `d375b62a-...`, appInfo `f5e3758a-...`, build `3d5ded3e-...`, $1.99). After approval
  it auto-releases; nothing to do unless Apple rejects -> fix, bump build, re-run the procedure.
