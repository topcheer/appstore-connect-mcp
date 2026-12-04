---
name: gplay-testers
description: "Use when the user wants to add or remove testers for internal, closed or open testing. Chains testers_get -> testers_update with googleGroups."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Manage testers for a track (Google Groups)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `track` (required): Track name: internal, alpha, or a custom closed track.
- `groups` (optional): Google Groups email addresses, comma separated (e.g. testers@example.com).

## Steps

1. Read the current testers: `edits_testers_get` with packageName=<package>, track=<track> - `googleGroups[]` and the deprecated `googlePlusCommunities[]`.
2. Replace the list: `edits_testers_update` with `_body` { googleGroups: [ <groups> ] }. This is a PUT: groups you leave out are removed.
3. `edits_validate`, then `edits_commit`.
4. Email lists (CSV uploads) are console-only: Play Console > Testing > the track > Testers. The API only supports Google Groups.

## Pitfalls

- Custom closed tracks must exist in the console before `edits_testers_update`; `edits_tracks_get` with an unknown name returns 404.
- Internal testing is limited to 100 testers; open testing has no list (anyone with the opt-in URL).
