---
name: gplay-vitals-crash-anr
description: "Use when the user wants crash rate, ANR rate, slow starts, LMK or wake-up metrics for an app from Play vitals (Play Developer Reporting). Chains metric-set get -> query with TimelineSpec."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Query crash, ANR and other vitals metrics

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `metric_set` (optional): crashRate | anrRate | excessiveWakeupRate | slowStartRate | slowRenderingRate | lmkRate | stuckBackgroundWakelockRate | anrRssAndSwapMemoryUsage | bitmapMemoryUsage.
- `days` (optional): Window in days back from today (default 7; DAILY aggregation).

## Steps

1. Describe the metric set: `playdeveloperreporting_vitals_crashrate_get` with name=apps/<package>/crashRateMetricSet returns every dimension and metric with its units (the catalog embeds the same list in get_tool_details). Use `playdeveloperreporting_vitals_anrrate_get` / `playdeveloperreporting_vitals_slowstartrate_get` / `playdeveloperreporting_vitals_lmkrate_get` for the other sets.
2. Query it: `playdeveloperreporting_vitals_crashrate_query` with name=apps/<package>/crashRateMetricSet and `_body` { timelineSpec: { aggregationPeriod: 'DAILY', startTime: '<date <days> days ago>', endTime: '<today>' }, dimensions: [ { eventCount: {} } ], metrics: [ { crashRate: {} }, { crashRate7dUserWeighted: {} } ], filter: 'versionCode==101 AND isUserPerceived', pageSize: 100 }. The Reporting API has no Discovery document: `get_tool_details` lists the dimensions/metrics from the embedded reference.
3. Read `rows[]` (dimensionValues, metricValues, startTime/endTime) and follow `nextPageToken` with pageToken.
4. Anomalies: `playdeveloperreporting_anomalies_list` with parent=apps/<package> returns crash/ANR/LMK anomalies (`anomalies[].deadnessAnomaly`, `metricAnomaly`) with the Console deep link in each `name`.
5. For release filters: `playdeveloperreporting_apps_fetchReleaseFilterOptions` with parent=apps/<package> lists the version codes and tracks you can filter on.

## Pitfalls

- The Reporting API must be enabled in the Google Cloud project of the service account (403 PERMISSION_DENIED 'has not been used in project' otherwise) and the account needs the playdeveloperreporting scope.
- Data lags 24-48 h and DAILY points are only final after a few days; the Reporting quota is 10 requests/minute by default.
- `userCohort` was deprecated in the metric sets - filter on versions and `isUserPerceived` instead.
- Console page for a metric: https://play.google.com/console/u/0/developers/<developerId>/app/{{package}}/vitals/crashes (anr for ANRs).
