---
name: gplay-data-safety
description: "Use when the user wants to declare (or update) the app's Data safety labels through the API."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Submit the Data safety form

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.

## Steps

1. Build the labels: `applications_dataSafety` with packageName=<package> and `_body` = SafetyLabelsUpdateRequest { safetyLabels: dataSafety: [ { containsEclData? ..., dataShared: [...], dataCollected: [...], securityPractices: {...} } ] }. The exact enum values (DataCategory, DataTypes, SharingPurpose...) are in `get_tool_details`; the current declaration can only be read in Play Console > App content > Data safety.
2. The write is immediate - there is no edit, no validate and no commit. A 400 lists the invalid labels in details[].fieldViolations.

## Pitfalls

- The request replaces the whole declaration: send every section, not just the one you change.
- Mismatched labels vs the app's behaviour cause policy rejections on the next review; declare analytics/ads SDKs too.
