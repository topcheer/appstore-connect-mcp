---
name: upload-build
description: "Use when the user wants to upload an IPA/pkg build via the API instead of Xcode/Transporter, create a build upload, or reserve upload files."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Upload a build through the API (buildUploads flow)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `version` (required): CFBundleShortVersionString, e.g. 1.0.1.
- `build_number` (required): CFBundleVersion, e.g. 42.

## Steps

1. `buildUploads_createInstance` with `_body` = { data: { type: 'buildUploads', attributes: { cfBundleShortVersionString: '<version>', cfBundleVersion: '<build_number>', platform: 'IOS' }, relationships: { app: { data: { type: 'apps', id: '<app_id>' } } } } }. Record `uploadId`.
2. `buildUploadFiles_createInstance` with attributes { assetType: 'ASSET', fileName: 'app.ipa', fileSize: <bytes>, uti: 'com.apple.ipa' } and relationships.buildUpload. Live-verified: uti must be com.apple.ipa or com.apple.pkg - the other enum values in the spec (e.g. com.apple.binary-property-list) are rejected with 409.
3. The response carries attributes.uploadOperations [{method,url,length,offset,requestHeaders}] - PUT the file bytes to those URLs (client side, no auth header beyond requestHeaders).
4. `buildUploadFiles_updateInstance` with path id=<file id> and attributes { uploaded: true, sourceFileChecksums: [...] } - the upload operations must all have returned 2xx first, otherwise Apple answers 409 'must be completed before it is marked as uploaded'.
5. The build then appears under `builds_getCollection` (filter[app], sort=-uploadedDate) once processing finishes; track processingState until VALID, then continue with testflight-distribute / replace-build-on-version.

## Pitfalls

- Steps 3-4 are the live-verified failure points: any missing chunk or premature uploaded=true blocks the commit.
- buildUploads can be removed with `buildUploads_deleteInstance` while uncommitted.
- Xcode Cloud (ciProducts/ciBuildRuns) is a separate system: it needs a configured repository and cannot be bootstrapped from this API alone.
