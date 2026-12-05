---
name: msstore-submit-app
description: "Use when the user wants to submit, upload, publish or release a new version (appx/msix/bundle) of a Windows app to the Microsoft Store. Chains applications_get -> applications_submissions_create -> applications_submissions_uploadarchive -> applications_submissions_update -> applications_submissions_commit -> applications_submissions_status."
license: "MIT"
compatibility: "Requires the msstore-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Submit a new package of an app to the Microsoft Store

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).

## Inputs

- `application_id` (required): Store ID of the app (12 characters, e.g. 9NBLGGH4R315).
- `file` (required): Absolute path of the ZIP with the new packages (or of a single .appx/.msix/.appxbundle), under MSSTORE_UPLOAD_ROOTS.
- `package_file` (required): File name of the package exactly as it appears in the ZIP (e.g. Contoso_1.1.0.0_x64.msixbundle).
- `notes` (optional): Optional release notes text for the en-us listing (replaces releaseNotes).

## Steps

1. Read the app: `applications_get` with applicationId=<application_id>. If `pendingApplicationSubmission` is set, a draft already exists - continue from it (its id) or delete it with `applications_submissions_delete` (confirm: true) first. The app must have one completed submission with age ratings; apps cannot be created through this API.
2. Create the submission: `applications_submissions_create` with applicationId=<application_id> (no body). The response is a copy of the last published submission with status PendingCommit, a new `id` and a `fileUploadUrl`. Keep both.
3. Upload the packages: `applications_submissions_uploadarchive` with applicationId=<application_id>, submissionId=<id>, sasUrl=<fileUploadUrl> and filePath=<file>. The server PUTs the archive to the SAS URL and returns the file names it found (`files`); <package_file> must be among them.
4. Update the submission: `applications_submissions_update` (PUT) with applicationId=<application_id>, submissionId=<id> and `_body` = the object from step 2 with `applicationPackages` replaced by `[{ "fileName": "<package_file>", "fileStatus": "PendingUpload", "minimumDirectXVersion": "None", "minimumSystemRam": "None" }]` (keep the other fields; releaseNotes in listings.en-us.baseListing when <notes> is given). Read-only fields (id, status, fileUploadUrl, versions) are ignored by the API.
5. Commit: `applications_submissions_commit` with applicationId=<application_id>, submissionId=<id>. Ask the user before committing: the submission goes to certification and can no longer be edited.
6. Poll `applications_submissions_status` (same ids): CommitStarted -> PreProcessing -> Certification -> Publishing -> Published (minutes to days). Stop at Published or at a *Failed state and print `statusDetails.errors`.

## Pitfalls

- `applications_submissions_create` returns 409 InvalidState while a pending submission exists - one draft per app/flight/add-on.
- Never edit an API-created submission in Partner Center (or the other way round): the submission becomes unmanageable through the API (409) and must be deleted and recreated.
- Commit fails validation with MissingFiles when a package listed with fileStatus PendingUpload is not in the uploaded ZIP; the file names must match exactly (case-sensitive).
- A committed submission cannot be updated or deleted; wait for Published or a Failed state (then create a new one).
