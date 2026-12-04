---
name: gplay-reports-download
description: "Use when the user wants the monthly Console reports (installs, ratings, crashes, earnings, reviews) from the Cloud Storage bucket that Play exports for the developer account. Uses the same service account with the devstorage.read_only scope; the bucket is not part of the catalog."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Download Play Console reports (stats, earnings, reviews)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name (stats/instances/<package>/...).
- `month` (optional): Report month YYYY/MM (default: last month).

## Steps

1. Find the developer account id (Play Console > Settings > Developer account, or the number in the Play Console URL); the bucket is pubsite_prod_rev_<developer account id>. Enable read access with `GOOGLE_PLAY_SCOPES` including https://www.googleapis.com/auth/devstorage.read_only (the server requests it for the same service account).
2. List the report objects with the Cloud Storage JSON API using a token from the same service account: GET https://storage.googleapis.com/storage/v1/b/<bucket>/o?prefix=stats/instances/<package>/<month>/
3. Download a report: GET https://storage.googleapis.com/storage/v1/b/<bucket>/o/<object>?alt=media (or `gsutil cp gs://<bucket>/stats/instances/<package>/<month>/*.csv .`). Earnings reports live under earnings/, reviews under reviews/, financial under financial-stats/.
4. Stats reports are CSVs named installs_<package>_YYYYMM_overview.csv, ratings_, crashes_, ANRs_, and are regenerated daily for the running month; the monthly 'overview' files are final.

## Pitfalls

- Reports are exported once per day (Pacific time) and the bucket is only populated for accounts with reports enabled.
- The Cloud Storage bucket is outside the 206 catalogued operations: use gsutil / the Storage JSON API directly, with the same key and the devstorage.read_only scope.
- The bucket name contains the numeric developer account id, not the package name.
