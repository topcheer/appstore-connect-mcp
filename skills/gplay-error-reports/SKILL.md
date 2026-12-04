---
name: gplay-error-reports
description: "Use when the user wants the top crash or ANR clusters, their stack traces and affected users, with links to the Play Console. Chains vitals_errors_issues_search -> vitals_errors_reports_search."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Find error issues and error reports (crash / ANR clusters)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `days` (optional): Window in days (default 7).
- `issue_id` (optional): Issue id to pull reports for (from the issue list).

## Steps

1. List issues: `playdeveloperreporting_vitals_errors_issues_search` with parent=apps/<package>, `interval.startTime`/`interval.endTime` (RFC 3339, the last <days> days), `filter`='type=CRASH' (or ANR) and `pageSize`=100. Each issue has `issueId`, `cause`, `type`, `location`, `annotations`, `activePeriod`, `numReports` and `distinctUsers`.
2. Pull reports for one: `playdeveloperreporting_vitals_errors_reports_search` with parent=apps/<package>, the same interval and `filter`='issueId=~"<issue_id>"' - each report carries `reportHeads[]` with the full stack trace, device model, OS and the `video` field when a system trace exists.
3. Counts over time: `playdeveloperreporting_vitals_errors_counts_query` with parent=apps/<package>/errorCountMetricSet and `_body` { timelineSpec: { aggregationPeriod: 'DAILY', ... }, filter: 'type=CRASH' }.
4. Console deep link per issue: https://play.google.com/console/u/0/developers/<developerId>/app/<package>/vitals/crashes?anchor=<issue_id> (anr for ANR issues).

## Pitfalls

- Reports are sampled for high-volume issues; `numReports` and `distinctUsers` on the issue are the real counts.
- The interval must be inside the retention window (reports ~ 30 days, counts ~ 1 year).
- The error metrics come from Play services (user reports, ANRs) - not from Firebase Crashlytics.
