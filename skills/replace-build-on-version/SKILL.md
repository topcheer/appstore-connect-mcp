---
name: replace-build-on-version
description: "Use when the user wants to swap, replace, attach, or change the build of an app store version (e.g. after rejection, or to attach a newer build before submission)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Replace the build attached to a version

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `version_id` (required): appStoreVersion resource id.
- `build_id` (optional): Processed build id (optional; if omitted, list the latest valid builds so the user can choose).

## Steps

1. Resolve the version's app id, version string and state: `appStoreVersions_getInstance` with path id=<version_id>, include=build and `fields[appStoreVersions]=versionString,appStoreState,build`. appId = data.relationships.app.data.id; versionString = data.attributes.versionString. Proceed only in PREPARE_FOR_SUBMISSION, READY_FOR_REVIEW, DEVELOPER_REJECTED, REJECTED or INVALID_BINARY (a WAITING_FOR_REVIEW / IN_REVIEW version must be withdrawn first - see the pitfalls).
2. Find candidate builds: `builds_getCollection` with query `filter[app]`=appId, `filter[preReleaseVersion.version]`=versionString, `filter[processingState]`=VALID, `filter[expired]`=false, `sort`=-uploadedDate, `limit`=10, `fields[builds]=version,uploadedDate,expired,processingState`. Pick `buildId`.
3. Attach: `appStoreVersions_updateInstance` with path id=<version_id> and `_body` = { data: { type: 'appStoreVersions', id: '<version_id>', relationships: { build: { data: { type: 'builds', id: buildId } } } } }.
4. Verify with `builds_appStoreVersion_getToOneRelated` (path id=buildId) or `appStoreVersions_getInstance` with include=build.

## Pitfalls

- Only allowed while the version is in PREPARE_FOR_SUBMISSION (the normal case), READY_FOR_REVIEW, DEVELOPER_REJECTED, REJECTED or INVALID_BINARY; also triggered automatically when a build expires. (Earlier recipe versions listed PREORDER_READY_FOR_REVIEW and REPLACED_WITH_NEW_DEVELOPER_REJECTED_VERSION - neither exists in Apple's spec; pre-order uses PREORDER_READY_FOR_SALE, which is post-approval and not submittable.)
- The build's preReleaseVersion.version must match the versionString; a build uploaded with a different CFBundleShortVersionString is invisible to this filter.
- If the version is WAITING_FOR_REVIEW or IN_REVIEW it cannot be changed - withdraw the submission first (`reviewSubmissions_updateInstance` with attributes { canceled: true } on the submission holding it), attach the build, then create a new submission (see submit-for-review).
