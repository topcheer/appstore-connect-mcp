---
name: gplay-app-recovery
description: "Use when the user wants to fix a broken release remotely: app recovery actions (remote in-app update, downloadable archive). Chains apprecovery_create -> apprecovery_addTargeting -> apprecovery_deploy (dangerous) / apprecovery_cancel."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Create and deploy an app recovery action

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): package name.
- `version_codes` (required): Version codes the action targets, comma separated.

## Steps

1. List existing actions: `apprecovery_list` with packageName=<package>.
2. Create a draft: `apprecovery_create` with packageName=<package> and `_body` { targeting: { androidDevices: { devices: [] } }, remoteInAppUpdate: { remoteInAppUpdatePriority: 'HIGH', appRecoveryIdActions: [...] } } - call `get_tool_details` for AppRecoveryCreate; targeting by version code is done in step 3.
3. Target: `apprecovery_addTargeting` with packageName=<package>, appRecoveryId and `_body` { targeting: { versionList: { versionCodes: [ <version_codes> ] } } }.
4. Deploy: `apprecovery_deploy` with packageName=<package>, appRecoveryId and `confirm: true` - every affected device gets the action; `apprecovery_cancel` stops a deployed action.

## Pitfalls

- Deploying reaches all users on the targeted versions immediately - test the recovery on an internal track first.
- A recovery action is per appRecoveryId; the status goes DRAFT -> IN_PROGRESS / DEPLOYED / CANCELLED.
