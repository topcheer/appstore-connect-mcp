# Privacy Policy — ASC Hub, Play Console Hub and MS Store Hub

*Effective date: December 7, 2026 (MS Store Hub added; the ASC Hub and Play Console Hub policies are unchanged since December 2, 2026)*

ASC Hub ("the App") is a developer tool published by Junjun Zhang (the "Developer"). The App turns your iPhone or iPad into a local App Store Connect API server for AI agents on your own network. The App has no accounts, no analytics, no advertising and no servers operated by the Developer.

**Play Console Hub** is the sibling app for Google Play (`gg.ai.playconsolehub`, iPhone, iPad and Mac). It is the same local MCP server with the same architecture; the only differences are where API requests go and which credential it stores. They are listed in the section [Play Console Hub](#play-console-hub) below and nothing else changes.

**MS Store Hub** is the third sibling, for the Microsoft Store (`gg.ai.msstorehub`, iPhone, iPad and Mac). Its differences are listed in the section [MS Store Hub](#ms-store-hub) below.

## What stays on your device

- **Your App Store Connect API key (.p8).** You enter it once (or approve its delivery from a paired computer). It is sealed with a key generated inside the device's Secure Enclave (or, where no Secure Enclave is available, protected by the Keychain) and never leaves the device unencrypted. Every API request is signed on the device. You can remove the key at any time with **Forget key** in the App.
- **Paired computers.** The App keeps a random token for each computer you approved so that computer can keep using the server without re-pairing. You can revoke any computer in **Settings → Trusted clients**.
- **Activity log.** The App keeps a rolling in-memory log of recent API calls (operation, HTTP status, latency, error code) so you can see what your agents did. It is cleared when the App stops and is never sent anywhere.

## What the App sends, and where

- API requests go directly from your device to `api.appstoreconnect.apple.com` over HTTPS. They are the same requests you would otherwise send from your computer; Apple's own [App Store Connect API](https://developer.apple.com/app-store-connect/api/) terms apply.
- Pairing traffic (discovering the phone via Bonjour, the encrypted handshake, and relaying MCP messages) travels only between your device and computers on the same local network that you explicitly approve. Handshake and relay payloads are encrypted with keys that exist only on the two devices.
- The App does **not** collect, store or transmit personal data, device identifiers, usage data or crash reports to the Developer or any third party. **Data collection: none.**

## Permissions

- **Local Network** — to advertise the server (Bonjour) and to talk to the computers you pair.
- **Face ID / Local Authentication** — to confirm approvals and destructive-call confirmations. Biometric data is handled by iOS and never accessible to the App.
- **Keychain** — to seal the API key.

## Demo mode

Demo mode answers API calls from built-in fixtures (a fictional app "Rocket Notes") without contacting Apple and without a key.

## Play Console Hub

Play Console Hub ships for iOS and macOS under one bundle identifier (`gg.ai.playconsolehub`, universal purchase). Everything above applies with these substitutions:

- **Your Google Play service account JSON.** You import it once (or approve its delivery from a paired computer). It is sealed with a key generated in the Secure Enclave (or the Keychain where no Secure Enclave is available) and never leaves the device unencrypted. Every Google Play Developer API request is authorized on the device with a short-lived OAuth 2.0 access token minted from that key. **Forget key** removes it. On macOS the key lives in the app's sandboxed container, protected by the same Keychain-backed sealing.
- **API requests** go directly from your device to `androidpublisher.googleapis.com` (Google Play Developer API — publishing, tracks, in-app products, subscriptions), `playdeveloperreporting.googleapis.com` (vitals and crash rates), `playintegrity.googleapis.com`, `playcustomapp.googleapis.com`, `gamesconfiguration.googleapis.com`, `gamesmanagement.googleapis.com`, and `www.googleapis.com` / `oauth2.googleapis.com` (API Discovery and the token endpoint). These are the same endpoints your computer would otherwise call; Google's [API Terms of Service](https://developers.google.com/terms) and the [Google Play Developer API terms](https://developers.google.com/android-publisher/terms) apply. The Google APIs are reached only while a Google key is configured or a Google tool is invoked; the Apple endpoints are never contacted by Play Console Hub.
- **Local network usage** is identical to ASC Hub (Bonjour advertisement of the MCP server, encrypted pairing and relay, only with computers you approve).

Demo mode answers Google Play calls from fixtures (the same fictional studio) without contacting Google and without a key.

## MS Store Hub

MS Store Hub ships for iOS and macOS under one bundle identifier (`gg.ai.msstorehub`, universal purchase). Everything above applies with these substitutions:

- **Your Microsoft Store app credentials.** You enter the Azure AD application of your own Partner Center account once (directory/tenant ID, application/client ID, client secret). The secret is sealed with a key generated in the Secure Enclave (or the Keychain where no Secure Enclave is available) and never leaves the device unencrypted. Every Microsoft Store submission API request is authorized on the device with a short-lived access token minted from that secret. **Forget credentials** removes it. On macOS the credentials live only in the app's sandboxed container, in a file readable by your user account alone.
- **API requests** go directly from your device to `login.microsoftonline.com` (the token endpoint; it receives the client secret over HTTPS and returns the access token) and `manage.devcenter.microsoft.com` (Microsoft Store submission API — apps, submissions, package flights, add-ons). When an agent uploads a submission package, the ZIP goes to the Azure Blob Storage address the Store API returned for that submission. These are the same endpoints your computer would otherwise call; Microsoft's [API Terms of Use](https://learn.microsoft.com/en-us/legal/microsoft-apis/terms-of-use) apply.
- **Local network usage** is identical to ASC Hub (Bonjour advertisement of the MCP server, encrypted pairing and relay, only with computers you approve).

Demo mode answers Microsoft Store calls from fixtures (a fictional publisher, "Contoso") without contacting Microsoft and without credentials.

MS Store Hub is not affiliated with Microsoft.

## Changes

If this policy changes, the updated version will be published at this URL with a new effective date.

## Contact

Questions: open an issue at <https://github.com/topcheer/appstore-connect-mcp/issues> or email the Developer via the GitHub profile.

---

*This file is the canonical Privacy Policy for the ASC Hub app on the App Store (`gg.ai.aschub`), for Play Console Hub on the App Store and Mac App Store (`gg.ai.playconsolehub`), and for MS Store Hub on the App Store and Mac App Store (`gg.ai.msstorehub`).*

*Co-Authored-By: ggcode <noreply@ggcode.dev>*
