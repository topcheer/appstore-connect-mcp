---
name: msstore-submission-status
description: "Use when the user wants to know whether a submission passed certification, is published, or failed, or which drafts are pending. Chains applications_list -> applications_get -> applications_submissions_status."
license: "MIT"
compatibility: "Requires the msstore-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Check the status of app, flight and add-on submissions

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).

## Inputs

- `application_id` (optional): Store ID of the app (optional; omit to list every app with its pending/last-published submission).

## Steps

1. Without an app id: `applications_list` (page with top/skip via `@nextLink`) - each app shows `pendingApplicationSubmission` and `lastPublishedApplicationSubmission`.
2. With an app id: `applications_get` with applicationId=<application_id> gives the pending (`id`) and last published submission ids; `applications_listflights` and `applications_listinappproducts` the flights and add-ons.
3. `applications_submissions_status` with applicationId and submissionId -> `status` (PendingCommit, CommitStarted, PreProcessing, Certification, Publishing, Published, *Failed) and `statusDetails` (errors, warnings, certificationReports). Same for `flights_submissions_status` (flightId) and `inappproducts_submissions_status` (inAppProductId).
4. For a failed submission print `statusDetails.errors` (code + details); a PreProcessingFailed/CertificationFailed submission is replaced by a new one from the published state (`*_submissions_create`).

## Pitfalls

- Polling a submission that was never committed returns 409 InvalidOperation.
- `*_submissions_get` returns the whole editable resource; `*_submissions_status` is the cheap call for polling.
