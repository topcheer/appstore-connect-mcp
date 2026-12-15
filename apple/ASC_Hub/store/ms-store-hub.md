# MS Store Hub - App Store submission sheet

Companion of `listing-ms.json` (the copy App Store Connect takes verbatim).
Everything here is what the submission form asks for beyond the listing.

## Identity

| Field | Value |
|---|---|
| Name | MS Store Hub |
| Subtitle (<= 30) | Microsoft Store Dev API + MCP |
| Primary category | Developer Tools |
| Secondary category | Productivity |
| Bundle ID | `gg.ai.msstorehub` (iOS/iPadOS/macOS, UNIVERSAL - one id, universal purchase) |
| Price | USD 1.99 (tier 2), no IAP |
| Content rights | Does not contain third-party content |
| Age rating | 4+ (no unrestricted web access: outbound calls are to `login.microsoftonline.com` and `manage.devcenter.microsoft.com` only) |
| Copyright | 2026 ggcode |

Name note: "MS Store Hub" keeps the Microsoft brand out of the app name; the
settings screen states that the app is not affiliated with Microsoft.

## Review notes

- The app is a local MCP (Model Context Protocol) server for developer tooling: it
  lets an AI coding agent on the same Wi-Fi call the Microsoft Store submission API
  (Partner Center) on the user's behalf. There is no login and no account system
  of ours; the user enters the Azure AD application of their own Partner Center
  account.
- Demo mode (Settings > Demo) works without any credentials and shows fixtures
  from a fictional publisher (Contoso). The demo covers the full UI: Today,
  Skills (the 6 task recipes as Markdown skill documents), Reference (32 operations), Code, Activity.
- To exercise live calls an Azure AD application associated with a Partner Center
  developer account is required; the reviewer does not need one.
- Local Network permission is used only to advertise the server via Bonjour and
  to talk to clients you pair on the same Wi-Fi. The pairing key exchange is
  end-to-end encrypted (P-256 ECDH, AES-256-GCM).
- No analytics, no tracking, no third-party SDKs. See `PrivacyInfo.xcprivacy`.

## Screenshots

| Set | Size | Files |
|---|---|---|
| iPhone 6.9" | 1320 x 2868 | `../screenshots-ms/01-today-69.png` ... `04-activity-69.png` |
| iPad 13" | 2064 x 2752 | `../screenshots-ms/01-today-ipad13.png` ... `03-reference-ipad13.png` |
| macOS | 2560 x 1600 | `../screenshots-ms/08-mac-agents.png` ... `11-mac-sandbox.png` |

## Keywords (100 chars)

`microsoft store,partner center,msix,windows app,submission,store api,mcp,ai agent,claude,cursor` (95 of 100 characters)

## Owner steps the API cannot do

Done 2026-12-07: the record exists and `ms-store-hub.ids.json` is filled.

Create the App Store records in the web UI first: New Apps → **iOS + macOS** (one
universal app; one purchase), name `MS Store Hub`, primary language en-US, SKU
`mstorehub` (the SKU actually used; it is only a label), bundle
`gg.ai.msstorehub` (UNIVERSAL). Paste the copy from
`listing-ms.json` where the form asks. Then write the ids into
`ms-store-hub.ids.json` (`app`, `version` = iOS appStoreVersion, `appInfo`,
`macVersion` - the metadata script does not read this one: pass
`ASC_PLATFORM=MAC_OS ASC_VERSION=<macVersion>` for the Mac listing) and run the
steps with `--ms` exactly as in the MS Store Hub
runbook (`docs/release-handover.md`, Track D).

Copy note: unlike Google's service-account key (which only signs a JWT on the
device), the Azure AD client secret is sent to `login.microsoftonline.com` to
mint each access token. `listing-ms.json` says so; keep it that way if the copy
is edited.
