---
name: gplay-country-availability
description: "Use when the user wants to know in which countries a track is available and which are missing. Reads countryavailability_get; explains that changing it is console-only."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Read country availability for a track

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `track` (optional): Track (default production).

## Steps

1. `edits_countryavailability_get` with packageName=<package>, track=<track>. The response lists `availabilities[]` with `countryCode` and `availability` (AVAILABLE / NOT_AVAILABLE); the REST reference notes that the API reads the master country list of the app.
2. To distribute to more countries use Play Console > Production > Countries/regions (or the app's Pricing and distribution page); no Developer API method changes availability - the `restrictedPaymentCountries` field on products only limits where a product is sold.
3. Re-run the read after the console change (propagation can take up to 24 h).

## Pitfalls

- Country changes made in the console can be in review for up to a few days and are not visible through the edit model.
- A track with no countries has no testers: internal testing needs at least one country.
