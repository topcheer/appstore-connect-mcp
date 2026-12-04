---
name: gplay-custom-app
description: "Use when the user wants to create a custom (private) app in managed Google Play for an enterprise. Chains accounts_customApps_create."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Create a custom app (managed Google Play)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `account` (required): Custom app account id from Play Console > Custom apps.
- `title` (required): App title.
- `logo` (optional): Path of the 512x512 PNG logo.

## Steps

1. `accounts_customApps_create` with parent=accounts/<account> and `_body` { appName: <title>, languageCode: 'en', organizations: [ { organizationName: 'Acme', adminEmail: 'admin@acme.com' } ], logoImageType: 'PNG' }. When a `_file` is given it is uploaded as the logo (multipart).
2. The response `customApp.id` is the package name (`com.android.example<id>`); the app is private to the enterprise.

## Pitfalls

- Custom apps need a custom app account (Play Console > Settings > Custom apps) and a paid developer account; this API is for managed Google Play only.
- The organization's admin must accept the private app before it appears in their managed store.
