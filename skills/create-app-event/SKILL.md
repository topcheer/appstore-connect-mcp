---
name: create-app-event
description: "Use when the user wants to create, update, or localize an App Store in-app event (event card, premiere, challenge, live event)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create an in-app event (App Store promotion card)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `reference_name` (required): Internal reference name.

## Steps

1. `appEvents_createInstance` with attributes { referenceName, badge: 'LIVE_EVENT' | 'PREMIERE' | 'CHALLENGE' | 'COMPETITION' | 'NEW_SEASON' | 'MAJOR_UPDATE' | 'SPECIAL_EVENT', primaryLocale: 'en-US', priority: 'HIGH' | 'NORMAL', purpose: 'APPROPRIATE_FOR_ALL_USERS' | 'ATTRACT_NEW_USERS' | ..., deepLink? } and relationships.app. Live-verified OK. Record `eventId`.
2. `appEventLocalizations_createInstance` with attributes { name, locale } and relationships.appEvent (type appEvents). Live-verified OK.
3. Assets: `appEventScreenshots_createInstance` / `appEventVideoClips_createInstance` with attributes { fileName, fileSize } and relationships.appEventLocalization. Live-verified: screenshots additionally REQUIRE attribute appEventAssetType; one asset per component (409 APP_EVENT_ASSET_COMPONENT_ALREADY_EXISTS).
4. Upload bytes to the returned uploadOperations, then commit with `appEventScreenshots_updateInstance` / `appEventVideoClips_updateInstance` attributes { uploaded: true } - appEventScreenshots has NO sourceFileChecksum attribute (409 ATTRIBUTE.UNKNOWN if sent).
5. Publish/set state with `appEvents_updateInstance`; read back with `appEvents_getInstance` and `apps_appEvents_getToManyRelated`.

## Pitfalls

- URL fields (deepLink) must be valid RFC 3986 URIs (409 ATTRIBUTE.TYPE otherwise).
- Priority/purpose enums are validated server-side; use exactly the values from get_tool_details.
