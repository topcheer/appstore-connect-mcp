---
name: msstore-gradual-rollout
description: "Use when the user wants to release a package to a percentage of users (gradual rollout, staged rollout) or to halt/complete it. Chains applications_submissions_create -> applications_submissions_update (packageDeliveryOptions.packageRollout) -> applications_submissions_commit -> applications_submissions_status."
license: "MIT"
compatibility: "Requires the msstore-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Set up or change gradual package rollout

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).

## Inputs

- `application_id` (required): Store ID of the app (12 characters).
- `percentage` (required): Percentage of users who receive the packages, e.g. 20 (0-100).

## Steps

1. `applications_submissions_create` with applicationId=<application_id> -> copy with `id` and `fileUploadUrl` (or reuse the pending draft shown by `applications_get`).
2. Upload the new packages with `applications_submissions_uploadarchive` (sasUrl=<fileUploadUrl>, filePath=the ZIP) and list them in `applicationPackages` with fileStatus PendingUpload (see msstore-submit-app).
3. `applications_submissions_update` (PUT) the whole object with `packageDeliveryOptions.packageRollout` = `{ "isPackageRollout": true, "packageRolloutPercentage": <percentage>, "packageRolloutStatus": "PackageRolloutNotStarted", "fallbackSubmissionId": "0" }`.
4. `applications_submissions_commit`; `applications_submissions_status` reports packageRolloutStatus (PackageRolloutInProgress -> PackageRolloutComplete). To change the percentage later, create a new submission with the same packages and a new packageRolloutPercentage; `fallbackSubmissionId` names the submission served to the rest of the users.

## Pitfalls

- The rollout percentage is a JSON number (20.0, not "20").
- Rollout needs the published submission as fallback: an app without a published submission cannot roll out gradually.
