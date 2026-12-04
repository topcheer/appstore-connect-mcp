---
name: gplay-staged-rollout
description: "Use when the user wants a staged (percent) rollout on production: start at a user fraction, halt it, or promote it to 100%. Chains tracks_get -> tracks_update (inProgress / halted / completed)."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Run, halt or complete a staged rollout

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `track` (optional): Track name (default production).
- `fraction` (optional): Target user fraction, e.g. 0.2 for 20 %; 1.0 completes the rollout.

## Steps

1. Read the track: `edits_tracks_get` with packageName=<package>, track=<track>. Note the in-progress release: releases[].status 'inProgress' and its `userFraction`, plus `versionCodes` - a staged rollout only moves the release that is currently in progress.
2. Start or change the fraction: `edits_tracks_update` with `_body` { track: <track>, releases: [ { versionCodes: [ <the in-progress codes> ], status: 'inProgress', userFraction: <fraction> } ] }. The same versionCodes must be kept; release notes can be updated in the same call.
3. Halt: the same call with status 'halted' (no userFraction). Users who already got the release keep it; nobody new receives it.
4. Complete: status 'completed' (omit userFraction). Once completed the release cannot go back to inProgress - a new staged rollout needs a new version code.
5. `edits_validate`, then `edits_commit`. The server shows the commit result; rollout percentage changes apply within minutes.
6. History: `applications_tracks_releases_list` with packageName=<package>, track=<track> shows every release with its status and fraction over time.

## Pitfalls

- Only one release per track can be inProgress; sending a different versionCode with status inProgress replaces the running rollout for new users - confirm the codes first.
- userFraction must be 0 < f < 1 for inProgress; 'completed' and 'halted' reject it.
- You cannot halt and complete in the same edit; halt first, then complete in a later edit.
- A halted release that is completed resumes for everyone; if the build is bad, halt and then release a higher versionCode as completed instead.
