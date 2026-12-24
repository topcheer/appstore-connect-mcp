---
name: nominate-for-featuring
description: "Use when the user wants to submit an App Store featuring nomination (app launch, app enhancement, or new content), check or edit an existing nomination, or asks how to get featured on the App Store."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Nominate an app for App Store featuring

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id to nominate (goes into relationships.relatedApps).
- `type` (required): APP_LAUNCH | APP_ENHANCEMENTS | NEW_CONTENT - what is being nominated.
- `name` (required): One-line headline the editorial team scans (the nomination NAME field).
- `description` (required): The pitch to the editorial team, under 250 words: what it is, what is new, why now, who it is for, Apple technologies used.
- `publish_start` (required): Planned publish/feature start date, ISO 8601 (at least three weeks before the release date per the form guidance).

## Steps

1. Find the app: `apps_getCollection` with filter[bundleId] (or filter[name]) and record the id (live-verified pattern).
2. Check what is already open: `nominations_getCollection` with filter[state] - REQUIRED: the live API answers 400 PARAMETER_ERROR.REQUIRED without it even though the spec marks it optional - plus filter[relatedApps] with the app id. States are DRAFT | SUBMITTED | ARCHIVED. There is no /v1/apps/{id}/nominations path; the collection is the only entry point (spec, live-verified).
3. Create: `nominations_createInstance` with attributes { name, type: 'APP_LAUNCH' | 'APP_ENHANCEMENTS' | 'NEW_CONTENT', description, submitted: true to submit now or false to save as DRAFT, publishStartDate, publishEndDate?, deviceFamilies?: any of IPHONE | IPAD | APPLE_TV | APPLE_WATCH | MAC | VISION, locales?, supplementalMaterialsUris?: up to 5 URLs that let editors understand the app without installing it, notes? (Helpful Details: accessibility, privacy, who it is for), hasInAppEvents?, launchInSelectMarketsFirst?, preOrderEnabled? } and relationships { relatedApps (required): [{ type: 'apps', id }], inAppEvents?: [{ type: 'appEvents', id }], supportedTerritories (REQUIRED in practice - see pitfalls): [{ type: 'territories', id }] for EVERY storefront the nomination should cover (GET /v1/territories?limit=200 paged = 175) }. Required attributes: submitted, publishStartDate, name, description, type (spec). The whole form content - text and URLs - rides in this request; nominations have no asset uploads (spec; live-verified: a real DRAFT nomination carries the complete pitch text). Record nominationId.
4. Verify: `nominations_getInstance` with fields[nominations]=name,state,type or include=relatedApps - attributes.submittedDate fills in on submit; state is DRAFT | SUBMITTED | ARCHIVED (spec, live-verified).
5. Edit when plans change: `nominations_updateInstance` (PATCH /v1/nominations/{id}) takes the same attributes plus archived (true moves the nomination to ARCHIVED) and the same three relationships - fix publishStartDate if the release slips; an expired date is worse than a tentative one (Apple doc, form guidance). Delete a draft with `nominations_deleteInstance` (DELETE /v1/nominations/{id}) (spec).
6. After submitting: Apple does not reply to nominations and there is no review-status resource - appNominationUpdateRequests does not exist in API 4.6.1. Measure the outcome in App Analytics under Sources -> App Store Browse in the portal (Apple doc).

## Pitfalls

- nominations_getCollection without filter[state] answers 400 PARAMETER_ERROR.REQUIRED - the parameter is listed as optional in the spec and tools.json, so do not trust the catalog alone (live-verified).
- There is no per-app nominations sub-resource: use filter[relatedApps] on the collection (spec; live-verified: it returns only that app's nominations).
- A nomination targets the app and a publish window, not a version: there is no nominatedVersionString or nominatedPlatform attribute and no relationship to an appStoreVersions resource - the version story belongs in the description text (spec).
- Submit at least three weeks before the release date; dates can be edited afterwards with `nominations_updateInstance`, but never leave an expired date on a submitted nomination (Apple doc, nomination form guidance).
- Whether only one open nomination per app is allowed is not documented in the spec or Apple's help - list existing nominations first instead of assuming (unverified).
- type NEW_CONTENT pairs with hasInAppEvents and relationships.inAppEvents - create the in-app event first (see create-app-event); APP_ENHANCEMENTS is the right type for a major update or a new platform.
- supportedTerritories is required in practice: a nomination created without it (live 2026-12-19: MegaMini launch 35393257, 0 storefronts) sits in SUBMITTED but never enters Apple's nomination review - the web form treats Storefronts as mandatory. Always pass the full list (page GET /v1/territories with limit=200 - the default page of 10 yields only AFG-AUT, which is how an earlier nomination ended up with ten obscure storefronts).
- Reading storefronts back: include=supportedTerritories returns only the FIRST 10 territories unless you add limit[supportedTerritories]=200 - trust relationships.supportedTerritories.meta.paging.total, not the included array length (live 2026-12-24: a nomination that looked like 10 storefronts had total 175).
- PATCH /v1/nominations/{id} needs attributes.submitted or attributes.archived in the body (400 PARAMETER_ERROR.REQUIRED otherwise) even when only relationships change; keep submitted at the current value (true for SUBMITTED, false for DRAFT). ARCHIVED is terminal - PATCH answers 422 ENTITY_UNPROCESSABLE.DRAFT_AND_SUBMITTED_ALLOWED, so an archived nomination with missing storefronts can only be replaced by a new one with the same attributes (live 2026-12-24: MegaMini launch recreated as 908a1c64 with 175 storefronts).
