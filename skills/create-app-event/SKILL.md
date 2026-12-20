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
3. Assets: `appEventScreenshots_createInstance` / `appEventVideoClips_createInstance` with attributes { fileName, fileSize, appEventAssetType: EVENT_CARD | EVENT_DETAILS_PAGE } (appEventAssetType is REQUIRED for BOTH asset types - spec and live; video clips also take previewFrameTimeCode) and relationships.appEventLocalization. One asset per component (409 APP_EVENT_ASSET_COMPONENT_ALREADY_EXISTS). Asset delivery per placement: `appEventLocalizations_placements_getToManyRelated` (4.6.1) - state ASSET_PROCESSING | FAILED | PARENT_*.
4. Upload bytes to the returned uploadOperations, then commit with `appEventScreenshots_updateInstance` / `appEventVideoClips_updateInstance` attributes { uploaded: true } - appEventScreenshots has NO sourceFileChecksum attribute (409 ATTRIBUTE.UNKNOWN if sent).
5. Schedule / publish: `appEvents_updateInstance` has NO state attribute (eventState is read-only) - set attributes.territorySchedules (territory + event start/end) once the localization (name, shortDescription, longDescription) and assets are complete; Apple's in-app-event workflow then moves the event through READY_FOR_REVIEW -> WAITING_FOR_REVIEW -> ... -> PUBLISHED on its own (documented workflow, not live-tested). Poll attributes.eventState with `appEvents_getInstance`; list with `apps_appEvents_getToManyRelated`. Writable attributes: referenceName, badge, deepLink, purchaseRequirement, primaryLocale, priority, purpose, territorySchedules.

## Pitfalls

- URL fields (deepLink) must be valid RFC 3986 URIs (409 ATTRIBUTE.TYPE otherwise).
- Priority/purpose enums are validated server-side; use exactly the values from get_tool_details.
- Edit a localization after create: `appEventLocalizations_updateInstance` patches name, shortDescription and longDescription (locale is immutable); list them first with `appEvents_localizations_getToManyRelated` (spec).
- Clean up drafts: `appEvents_deleteInstance`, `appEventLocalizations_deleteInstance`, `appEventScreenshots_deleteInstance`, `appEventVideoClips_deleteInstance` remove a draft event, a wrong localization or a stray asset before submission (spec).
- App Asset Library placements (4.6.1): `appEventLocalizations_createInstance` accepts relationships.placements (appAssetLibraryPlacements ids) so shared-library assets can be attached at creation; the update request has no placements relationship, so they cannot be changed afterwards - read them with `appEventLocalizations_placements_getToManyRelated` (filter[placementType]) (spec).
- Video clips: attributes.previewFrameTimeCode can also be set on `appEventVideoClips_updateInstance`; after committing, poll `appEventVideoClips_getInstance` attributes.videoDeliveryState (AWAITING_UPLOAD, UPLOAD_COMPLETE, PROCESSING, COMPLETE, FAILED) and treat the clip as ready only on COMPLETE (spec).
- Listing: `apps_appEvents_getToManyRelated` supports filter[eventState] and filter[id] (spec) - poll only the states that matter (for example WAITING_FOR_REVIEW to PUBLISHED); there is no top-level GET /v1/appEvents collection - POST is the only method on /v1/appEvents (spec).
