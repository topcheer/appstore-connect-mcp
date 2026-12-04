---
name: gplay-generated-apks
description: "Use when the user wants the APKs Play generated from an AAB (splits, universal, standalone) or OEM system APK variants. Chains generatedapks_list -> generatedapks_download; systemapks_variants_create -> systemapks_variants_download."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# List and download generated APKs (and system APK variants)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `version_code` (required): Version code of an uploaded build.
- `variant_id` (optional): System APK variant id (OEM only).

## Steps

1. `generatedapks_list` with packageName=<package>, versionCode=<version_code> - lists `generatedSplitApks[]` (per ABI/screen density with `downloadId`), `generatedUniversalApks`, `generatedStandaloneApks`, `generatedAssetPackSlices[]` and `generatedRecoveryApks`.
2. Download: `generatedapks_download` with packageName=<package>, versionCode=<version_code>, downloadId and `_saveTo`=<name.apk>; the result carries `savedTo`, `bytes`, `sha256`.
3. OEM system images: `systemapks_variants_create` (confirm: true) with packageName=<package>, versionCode and `_body` { certificateSha256Hash: '<sha256 of the signing cert>', apkDescription: { targetedApiLevel: 34, ... } } creates a variant; `systemapks_variants_list` / `systemapks_variants_get` describe it and `systemapks_variants_download` (variantId=<variant_id>) writes the module ZIPs under `_saveTo`.

## Pitfalls

- Generated APKs are only available for apps using Play App Signing with AABs.
- System APK variants (device Atlas / OEM images) require the `apkDescription` and the signing certificate hash of the OEM; the download is a ZIP of split modules, not a single APK.
- Downloads land under the server's download directory (`GOOGLE_PLAY_DOWNLOAD_DIR`), not in the working directory.
