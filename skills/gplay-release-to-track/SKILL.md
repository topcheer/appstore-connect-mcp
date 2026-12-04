---
name: gplay-release-to-track
description: "Use when the user wants to release, upload, publish or roll out an AAB/APK to Google Play (release to production, beta, alpha, internal testing, promote a build, new version). Chains edits_insert -> bundles upload -> tracks update -> validate -> commit."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Upload a build and release it to a track

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name (applicationId), e.g. com.example.app.
- `track` (optional): internal | alpha | beta | production or a custom closed-testing track name (default production).
- `file` (required): Absolute path of the .aab (preferred) or .apk under GPLAY_UPLOAD_ROOTS.
- `release_name` (optional): Release name shown in the console (default: the version code).
- `notes` (optional): Release notes text for the default language (<= 500 chars).

## Steps

1. Open an edit: `edits_insert` with packageName=<package> (no body needed). The response `session` block confirms the edit is registered for <package>; the next edits_* calls for this package may omit editId. Nothing is live until commit.
2. Check the highest version code already released anywhere: `edits_tracks_list` with packageName=<package> (every track's releases[].versionCodes). A version code that was released before cannot be reused - bump versionCode in the Gradle build, not here.
3. Upload the artifact: `edits_bundles_upload` with packageName=<package>, `_file`=<file> (use `edits_apks_upload` for a standalone APK). The response carries `versionCode`, `sha1` and `sha256`; record `versionCode`. For a device-tier build pass the `deviceTierConfigId` of a config from `applications_deviceTierConfigs_list`.
4. Attach it to the track: `edits_tracks_update` with packageName=<package>, track=<track> and `_body` { track: <track>, releases: [ { name: <release_name>, versionCodes: [ <versionCode> ], status: 'completed', releaseNotes: [ { language: 'en-US', text: <notes> } ] } ] }. status 'completed' publishes to everyone on the track; 'draft' only saves it in the console.
5. Validate: `edits_validate` with packageName=<package>. It returns warnings (ignored) and 400 errors (fix the body); do not commit while it fails.
6. Commit: `edits_commit` with packageName=<package>. Read the result: `warnings[]` next to the body when changesNotSentForReview was set or a release is still 'draft'. The edit is now closed; the next change needs a new edit (call any edits_* op again - it opens one).
7. Confirm with `edits_tracks_get` on a fresh edit, or `applications_tracks_releases_list` with packageName=<package> for the release history of all tracks.

## Pitfalls

- Only one edit may be open per package at a time; the server keeps the newest edit per package for 2 h, and a 404 'Invalid edit id' drops it - call the operation again instead of re-creating an edit by hand.
- A version code can be released once, ever, across all tracks; promoting an existing build to another track means `edits_tracks_update` with that versionCode, not a re-upload.
- APK-only changes (no manifest/permission change) usually go live within minutes; changes to permissions, country availability or the listing can sit in review for days.
- `edits_commit` with `changesNotSentForReview=true` saves the edit but sends nothing to review - the console then shows the change as ready to send.
- Uploading a bundle requires Play App Signing (enrolled in the console); apps still using the legacy signing flow must upload APKs.
- `edits_validate` reports errors as HTTP 400 with details[].fieldViolations naming the wrong field; `edits_commit` reports them as 412 FAILED_PRECONDITION - re-open an edit and fix the body instead of retrying.
