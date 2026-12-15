# Play Console Hub - App Store submission sheet

Companion of `listing-play.json` (the copy App Store Connect takes verbatim).
Everything here is what the submission form asks for beyond the listing.

## Identity

| Field | Value |
|---|---|
| Name | Play Console Hub |
| Subtitle (<= 30) | Google Play Dev API + MCP |
| Primary category | Developer Tools |
| Secondary category | Productivity |
| Bundle ID | `gg.ai.playconsolehub` (iOS/iPadOS/macOS, UNIVERSAL - one id, universal purchase; ASC resource `SGN3M3Z778`) |
| Price | USD 1.99 (tier 2), no IAP |
| Content rights | Does not contain third-party content |
| Age rating | 4+ (no unrestricted web access: outbound calls are to `*.googleapis.com` only) |
| Copyright | 2026 ggcode |

Name note: "Play Console Hub" avoids "Google" in the app name (brand guidelines);
"Google Play" appears in the description and keywords only.

## Review notes (paste into App Store Connect)

- The app is a local MCP (Model Context Protocol) server for developer tooling: it
  lets an AI coding agent on the same Wi-Fi call the Google Play Developer API on
  the user's behalf. There is no login and no account system of ours.
- Demo mode (Settings > Demo) works without a Google service account and shows
  fixtures from a fictional studio (`fixtures/google-play.json`). The demo covers
  the full UI: Today, Skills (the 27 task recipes as Markdown skill documents), Reference (206 operations), Code, Activity.
- To exercise live calls a Google Cloud service account with Play Console
  permissions is required; the reviewer does not need one.
- Local Network permission is used only to advertise the server via Bonjour and
  to talk to clients you pair on the same Wi-Fi. The pairing key exchange is
  end-to-end encrypted (P-256 ECDH, AES-256-GCM).
- No analytics, no tracking, no third-party SDKs. See `PrivacyInfo.xcprivacy`.

## Screenshots

| Set | Size | Files |
|---|---|---|
| iPhone 6.9" | 1320 x 2868 | `../screenshots-play/01-today-69.png` ... `04-activity-69.png` |
| iPad 13" | 2064 x 2752 | `../screenshots-play/01-today-ipad13.png` ... `03-reference-ipad13.png` |
| macOS | 1280 x 800 | `../screenshots-play/01-menubar-mac.png` ... `03-activity-mac.png` |

Order (iPhone): 1 Today (next steps for an app), 2 Recipes (27 workflows),
3 Reference (operation card with pitfalls), 4 Activity (live calls with error
detail). iPad: Today, Reference, Code. Mac: menu-bar switches, Today popover,
Activity.

Built from `../shots-play/src/*.html` with the `browser` tool at the exact
pixel sizes (no device frames, per the 6.9" guidance).

## Keywords (100 chars, 91 used)

`google play,play console,androidpublisher,play store,mcp,ai agent,claude,cursor,devops,aab`

Co-Authored-By: ggcode <noreply@ggcode.dev>
