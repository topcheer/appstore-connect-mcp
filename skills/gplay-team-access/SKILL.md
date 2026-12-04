---
name: gplay-team-access
description: "Use when the user wants to add users to the developer account and grant them permissions on apps. Chains users_list -> users_create -> grants_create."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Invite team members and grant app permissions

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `email` (required): Email of the invitee.
- `access_state` (optional): GRANTED | INVITED (default INVITED).
- `package` (optional): Package to grant access to (optional).
- `permissions` (optional): App-level permissions, comma separated: CAN_SEE, CAN_VIEW_NON_FINANCIAL_DATA, CAN_VIEW_FINANCIAL_DATA, CAN_MANAGE_PERMISSIONS, CAN_REPLY_TO_REVIEWS, CAN_MANAGE_PUBLIC_APKS, CAN_MANAGE_TRACK_APKS, CAN_MANAGE_TRACKS, CAN_MANAGE_TESTERS, CAN_MANAGE_PRODUCT_CONFIG AND_AND_PROMOTIONS... (see get_tool_details).

## Steps

1. Find the developer account: `users_list` (parent = developer/<id>, printed by `users_list` as the account name) - the `name` of each user is developer/<id>/users/<email>.
2. Invite / add: `users_create` with parent=developer/<id> and `_body` { email: <email>, accessState: <access_state>, grantedPermissions: [ 'CAN_SEE' ] } (account-level permissions are separate from app grants). `users_patch` changes it later.
3. Grant per-app rights: `grants_create` with parent=developer/<id>/users/<email> and `_body` { packageName: <package>, appLevelPermissions: [ 'CAN_MANAGE_TRACKS', 'CAN_REPLY_TO_REVIEWS' ] }; `grants_patch` changes, `grants_delete` revokes (dangerous).

## Pitfalls

- The parent path is `developer/<id>` (singular) for users and `developer/<id>/users/<email>` for grants - use the exact names returned by the API.
- Account-level permissions (release to production, financial data, manage users) are set on the user; app-level permissions on the grant.
- Removing a user (`users_delete`, dangerous) also removes every grant of that user.
