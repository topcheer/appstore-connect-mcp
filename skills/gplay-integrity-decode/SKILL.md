---
name: gplay-integrity-decode
description: "Use when the user wants to verify a device/app verdict server-side: decode a Play Integrity (or PC) token and read requestDetails, appIntegrity, deviceIntegrity."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Decode a Play Integrity token

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name (the requestPackageName to compare against).
- `token` (required): Integrity token from the client.
- `nonce` (optional): Nonce you passed to the client (must match).

## Steps

1. Decode: `v1_decodeIntegrityToken` with packageName=<package> and `_body` { integrityToken: <token> }. The response `tokenPayloadExternalData` is a JSON string: parse it to read `requestDetails` (requestPackageName, nonce, timestampMillis), `appIntegrity` (appDigest, certificateSha256), `deviceIntegrity.deviceRecognitionVerdict` (MEETS_DEVICE_INTEGRITY, MEETS_STRONG_INTEGRITY, MEETS_VIRTUAL_INTEGRITY), `accountActivity` and `environmentDetails.appAccessRiskVerdicts`.
2. PC tokens: `v1_decodePcIntegrityToken` with the same body returns `tokenPayloadExternalData` for Play Games on PC.
3. Verify: requestPackageName == <package>, nonce == <nonce>, timestampMillis fresh (minutes, not hours), certificateSha256 matches your signing cert, and the verdict you require is present.
4. Device recall (new verdicts): `deviceRecall_write` with packageName=<package> and `_body` { epoch: '<base64>' } stores the recall bits that the device Integrity API echoes back.

## Pitfalls

- Never trust the client's verdict - always decode server-side, and always set a nonce to prevent replay.
- A missing MEETS_DEVICE_INTEGRITY means the device is unrecognized (emulator, root, tampered) - decide per feature, not globally.
- The standard integrity API has a per-project daily quota (default 10k requests); the classic API has none but only returns MEETS_DEVICE_INTEGRITY.
