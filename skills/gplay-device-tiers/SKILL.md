---
name: gplay-device-tiers
description: "Use when the user wants different APKs/AABs for device groups (low-end vs high-end). Chains deviceTierConfigs_list -> deviceTierConfigs_create -> bundles_upload with deviceTierConfigId -> tracks_update."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Create a device tier config and serve tier-specific builds

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `group_name` (required): Name of the new device group, e.g. low-end.
- `file` (optional): Path of the build for the group.
- `track` (optional): Track (default production).

## Steps

1. List configs: `applications_deviceTierConfigs_list` with packageName=<package>; each has `deviceTierConfigId`, `deviceGroups[]` (name, selectors) and the default level.
2. Create one: `applications_deviceTierConfigs_create` with packageName=<package>, `allowUnknownDevices`=true and `_body` { deviceGroups: [ { name: <group_name>, selectors: [ {deviceRam: {minBytes: 2147483648}, includedDeviceIds: [...]} } ] ], defaultLevel: 1 }. `applications_deviceTierConfigs_get` reads it back.
3. Upload the build for that group: `edits_bundles_upload` with `deviceTierConfigId`=<id from step 2>; upload the default build without the parameter.
4. `edits_tracks_update` with the returned versionCodes (same track), then `edits_validate` and `edits_commit`.

## Pitfalls

- Device groups are evaluated by Play at install time; selectors may require `allowUnknownDevices=true` for newly launched devices.
- A track with tier configs needs a build for every tier - the lowest level is the fallback for unknown devices.
