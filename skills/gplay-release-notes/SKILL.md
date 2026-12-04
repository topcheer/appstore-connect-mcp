---
name: gplay-release-notes
description: "Use when the user wants to write or fix release notes ('What's new') for a track release in one or more languages. Chains tracks_get -> tracks_update with releaseNotes -> commit."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Change the release notes of a release

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `track` (optional): Track (default production).
- `notes` (required): Release notes text (<= 500 characters).
- `language` (optional): BCP-47 language of the notes (default en-US).

## Steps

1. Read the release: `edits_tracks_get` with packageName=<package>, track=<track>. Take releases[0].versionCodes and releases[0].name - the update must repeat the same codes, status and name to change only the notes.
2. Write them: `edits_tracks_update` with `_body` { track: <track>, releases: [ { name: <same name>, versionCodes: <same codes>, status: <same status>, releaseNotes: [ { language: <language>, text: <notes> } ] } ] }. Add one entry per language.
3. `edits_validate`, then `edits_commit`.

## Pitfalls

- Release notes attach to a release, not to a track: a new build needs its own notes.
- Updating a completed release's notes is allowed and does not bump the rollout, but it is still reviewed as a listing change.
- Text over 500 characters is rejected; HTML and emoji markup are stripped.
