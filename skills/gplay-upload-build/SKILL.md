---
name: gplay-upload-build
description: "Use when the user wants a installable link for testers without a track release: internal app sharing for AABs/APKs, and generated APKs (splits/universal) for an uploaded version. Chains uploadbundle/uploadapk -> generatedapks_list -> generatedapks_download."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Share a build via internal app sharing (no release)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `file` (required): Path of the .aab or .apk to upload.
- `version_code` (optional): Version code of an uploaded build, when you want generated APKs instead of an internal sharing link.

## Steps

1. Upload for internal app sharing: `internalappsharingartifacts_uploadbundle` with packageName=<package>, `_file`=<file> (or `internalappsharingartifacts_uploadapk`). The response `bundleUrl` / `apkUrl` is the install link - anyone with the link can install it; it never touches a track.
2. For an already released build: `generatedapks_list` with packageName=<package>, versionCode=<version_code>. It lists `generatedSplitApks`, `generatedUniversalApks`, `generatedStandaloneApks` and `generatedAssetPackSlices` with their `downloadId`.
3. Download one: `generatedapks_download` with packageName=<package>, versionCode=<version_code>, downloadId and `_saveTo`=<file name>. The file is written under the download directory and the result carries `savedTo`, `bytes` and `sha256`.

## Pitfalls

- Internal app sharing artifacts are immutable: a rebuilt binary means a new upload and a new URL.
- Generated APKs exist only for apps enrolled in Play App Signing (the AAB is the source of truth).
- `generatedapks_download` writes a file - it does not return bytes in the response; pass a relative `_saveTo` name.
