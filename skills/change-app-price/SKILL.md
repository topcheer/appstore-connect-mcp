---
name: change-app-price
description: "Use when the user wants to change, set, schedule, or inspect the app's price (tier, price point, base territory, manual/automatic prices)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Change the app price or price schedule

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.

## Steps

1. Current schedule: `apps_appPriceSchedule_getToOneRelated` with path id=<app_id> and include=manualPrices,baseTerritory.
2. Choose base territory (e.g. USA) via `territories_getCollection`; territory ids are ISO codes.
3. Choose the price point: `apps_appPricePoints_getToManyRelated` with path id=<app_id> and `filter[territory]`=USA; pick customerPrice, record `pricePointId`.
4. Create a new schedule (price changes are new schedules) - a compound create: `appPriceSchedules_createInstance` with `_body` = { data: { type: 'appPriceSchedules', relationships: { app: { data: { type: 'apps', id: '<app_id>' } }, baseTerritory: { data: { type: 'territories', id: 'USA' } }, manualPrices: { data: [{ type: 'appPrices', id: '${p1}' }] } } }, included: [{ type: 'appPrices', id: '${p1}', attributes: { startDate?: 'YYYY-MM-DD', endDate?: 'YYYY-MM-DD' }, relationships: { appPricePoint: { data: { type: 'appPricePoints', id: pricePointId } } } }] }. `${p1}` is a client-chosen local id (literal ${name} format, 409 INCLUDED.INVALID_ID otherwise) linking manualPrices to the included appPrices entry, which carries the appPricePoint; startDate / endDate live on the included price, not on the schedule (omitted = effective immediately). Other territories become automaticPrices from the base territory. Live: without `included` Apple answers 409 RELATIONSHIP.REQUIRED 'appPricePoint', and relationships inside manualPrices.data are rejected with 422 - both match the spec; the compound shape with included appPrices is the live-verified create (2026-12-16). appPriceSchedule id == app id.
5. Verify: `appPriceSchedules_manualPrices_getToManyRelated` and `appPriceSchedules_automaticPrices_getToManyRelated` with include=appPricePoint,territory to see each price's customerPrice (other territories follow automatically).

## Pitfalls

- There is no PATCH for a schedule or for manual prices - every change is a new `appPriceSchedules_createInstance`; confirm the current one with `apps_appPriceSchedule_getToOneRelated` (include=manualPrices,baseTerritory).
- Availability for a brand-new app: GET /v1/apps/{id}/appAvailabilityV2 returns null until it is created. POST /v2/appAvailabilities is a compound create: relationships.territoryAvailabilities (NOT availableTerritories - that is the v1 name, 409 ENTITY_ERROR.RELATIONSHIP.UNKNOWN) lists one { type: 'territoryAvailabilities', id: '${tN}' } per territory and `included` carries the matching entries with attributes { available: true } and relationships.territory; ISO codes as local ids are rejected (409 INCLUDED.INVALID_ID). 175 territories -> 201; verify with GET /v2/appAvailabilities/{id}/territoryAvailabilities?limit=200. A new app also has no price schedule until POST /v1/appPriceSchedules (Free = the USA price point with customerPrice 0).
