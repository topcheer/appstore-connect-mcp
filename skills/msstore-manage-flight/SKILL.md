---
name: msstore-manage-flight
description: "Use when the user wants to distribute a package to a tester group before the public release (package flight, beta ring, insider build). Chains flights_create -> flights_submissions_create -> applications_submissions_uploadarchive -> flights_submissions_update -> flights_submissions_commit -> flights_submissions_status."
license: "MIT"
compatibility: "Requires the msstore-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create a package flight and push a build to its testers

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).

## Inputs

- `application_id` (required): Store ID of the app (12 characters).
- `friendly_name` (required): Name of the flight shown in Partner Center (e.g. Beta testers).
- `group_ids` (required): IDs of the flight groups (known customer groups) that receive the build, e.g. ["0"] or a group id.
- `file` (required): Absolute path of the ZIP with the flight packages, under MSSTORE_UPLOAD_ROOTS.
- `package_file` (required): Package file name inside the ZIP.

## Steps

1. Existing flights: `applications_listflights` with applicationId=<application_id>. Reuse a flight's `flightId` when <friendly_name> already exists; flight groups are created in Partner Center.
2. `flights_create` (POST) with applicationId=<application_id> and `_body` { "friendlyName": "<friendly_name>", "groupIds": [<group_ids>], "rankHigherThan": "Non-flighted submission" } -> `flightId`. rankHigherThan names the flight ranked right below (omit for the highest rank).
3. `flights_submissions_create` with applicationId=<application_id>, flightId=<flightId> -> copy with `id` and `fileUploadUrl`.
4. `applications_submissions_uploadarchive` with applicationId=<application_id>, submissionId=<id>, sasUrl=<fileUploadUrl>, filePath=<file> (the same archive upload serves flight submissions).
5. `flights_submissions_update` (PUT) the whole object with `flightPackages` = `[{ "fileName": "<package_file>", "fileStatus": "PendingUpload", "minimumDirectXVersion": "None", "minimumSystemRam": "None" }]`.
6. `flights_submissions_commit`, then poll `flights_submissions_status` until Published. `flights_update` changes name/groups/ranking; `flights_delete` (confirm: true) removes the flight.

## Pitfalls

- Every flight must be ranked: when rankHigherThan is given, the named flight moves down; a new flight without it gets the highest rank.
- Flight packages must target the same app identity (package family name) as the app; a package already published in another flight or the non-flighted submission is rejected.
- flights_submissions_create returns 409 InvalidState while a pending flight submission exists.
