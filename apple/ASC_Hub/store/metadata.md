ASC Hub — App Store Connect, on your phone
================================================

Name:            ASC Hub
Subtitle:        App Store Connect MCP server
Primary category: Developer Tools
Secondary:       Productivity
Content rating:   4+ (no user-generated content, no ads, no IAP)
Price:           Free

Promotional text (170 chars):
Your App Store Connect key, sealed in the Secure Enclave, serving your AI agents over the LAN.

Description (App Store, ~4000 char limit):

Turn your iPhone into a secure App Store Connect server for the AI agents on your Mac — ggcode, Claude Desktop, Cursor, VS Code, or anything that speaks MCP.

Your .p8 key never leaves the phone. It is sealed with a key that lives in the Secure Enclave and is opened only by the app's on-device server to answer requests; paired clients can call operations but never receive the key itself. Every request is signed on the device; the key itself is never transmitted.

PAIR IN ONE LINE
Run the bridge on your Mac. It finds the phone over Bonjour, does an encrypted handshake (P-256 ECDH → AES-256-GCM), and you approve on the iPhone with Face ID. The key is sent once, encrypted, and stays on the phone.

KNOW WHAT YOUR AGENTS ARE DOING
Every tool call shows up live on the Activity screen — who called, which Apple endpoint, HTTP status, latency, and Apple's error code and detail when something fails. Destructive calls (delete, replace, submit) can require explicit approval on the phone, with Face ID.

1,216 APP STORE CONNECT OPERATIONS
The full catalog is on the device: searchable by task, with every parameter, the JSON:API body shape and verified pitfalls from live testing. Works offline for browsing and for generating code.

NEXT STEPS FOR YOUR APP
ASC Hub reads the state of your app (latest build, draft version, IAPs, privacy policy, TestFlight) and tells you what to do next — "build 1240 is still processing", "attach build 1230 to v1.3", "1 IAP missing metadata" — with the exact recipe to run.

REAL CODE YOU CAN COPY
Every operation and workflow renders as working Swift, TypeScript, cURL or Python against a tiny client helper that signs the ES256 JWT with your .p8. Copy, or AirDrop the snippet and helper to your Mac. The generated code is type-checked in CI (swiftc, tsc --strict).

WORKFLOWS, NOT JUST ENDPOINTS
20 task recipes chain the calls App Review actually requires: submit for review, replace a build, upload an IPA through the API, TestFlight distribution, subscriptions and IAPs up to READY_TO_SUBMIT, offer codes, reviews, reports, certificates and profiles, webhooks, Game Center.

TRY THE DEMO
No key needed: explore with fixtures from a fictional studio.

Privacy: the key stays in the Secure Enclave / Keychain. Calls go straight from the phone to api.appstoreconnect.apple.com. No analytics, no accounts, no servers of ours.

Keywords (100 chars):
appstoreconnect,app store connect,testflight,mcp,ai agent,claude,cursor,ios,devops,ci

What's New (1.0):
First release.

Review notes:
- App is a local MCP server for developer tooling. No login.
- Demo mode (Settings → Demo) works without an App Store Connect key and shows fixtures.
- To exercise live calls, a Team Agent or Admin App Store Connect API key is required; the demo covers the full UI without one.
- Local Network permission is used only to advertise the server via Bonjour and to talk to clients you pair on the same Wi‑Fi.

Screenshots (6.9" iPhone, 13" iPad) in ../screenshots/.

Co-Authored-By: ggcode <noreply@ggcode.dev>
