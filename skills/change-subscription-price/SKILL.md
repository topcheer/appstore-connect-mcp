---
name: change-subscription-price
description: "Use when the user wants to change or re-tier the price of an EXISTING subscription across territories: price tiers, equalized price points per territory, a preservability preview for current subscribers, then the per-territory price update."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Change or re-tier a subscription price across territories (tiers, equalizations, preservability preview)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `subscription_id` (required): Subscription resource id.

## Steps

1. Current state: `subscriptions_prices_getToManyRelated` (path id=subscriptionId) with include=territory,subscriptionPricePoint - one subscriptionPrices record per territory (see create-subscription step 5 for the initial loop).
2. Tiers: `subscriptionPriceTiers_getCollection` (GET /v1/subscriptionPriceTiers) with `filter[subscription]`=<subscriptionId> (required) and optional `filter[territory]`, include=subscriptionPricePoint, fields[subscriptionPriceTiers]=minQuantity,subscriptionPricePoint - verified: each tier is a quantity break (attributes.minQuantity) bound to one subscriptionPricePoint (customerPrice, proceeds, proceedsYear2, territory).
3. Equalize a base point: `subscriptionPriceTierEqualizations_createInstance` (POST /v1/subscriptionPriceTierEqualizations) with attributes { additionalPriceTiers: [{ minQuantity, subscriptionPricePointId }] } and relationships { subscription, basePricePoint } (both required) -> attributes.equalizedPrices[] = [{ territoryId, basePricePointId, additionalPriceTiers: [{ minQuantity, subscriptionPricePointId }] }] plus relationships.priceTierPricePoints (include=priceTierPricePoints - the include value is plural here, fields[subscriptionPricePoints]=customerPrice,proceeds,proceedsYear2,territory). It computes only - verified: the spec has a POST for this resource and no GET/DELETE.
4. Preservability before committing: `subscriptionPriceChangePreviews_createInstance` (POST /v1/subscriptionPriceChangePreviews) with attributes { proposedChanges: [{ territoryId, startDate, basePricePointId, additionalPriceTiers: [{ minQuantity, subscriptionPricePointId }] }] } and relationships { subscription } -> attributes.changeResults[] = [{ territoryId, changeType: 'INCREASE_PRESERVABLE' | 'DECREASE_NOT_PRESERVABLE' | 'MIXED_NOT_PRESERVABLE' | 'NO_CHANGE' }]. Run it for every territory you intend to change; that INCREASE_PRESERVABLE means existing subscribers keep the old price is (unverified - only the enum names are verified).
5. Apply: one `subscriptionPrices_createInstance` per territory with relationships { subscription, territory, subscriptionPricePoint } using the per-territory ids from step 3 (the equalized id, not the base one) - the live-verified territory loop and its 409 MISSING_PRICING_DATA behaviour are in create-subscription step 5.
6. Read back: `subscriptionPrices_additionalPriceTiers_getToManyRelated` (GET /v1/subscriptionPrices/{id}/additionalPriceTiers, filter[subscription], filter[territory], include) and `subscriptionPricePoints_adjustedEqualizations_getToManyRelated` (GET /v1/subscriptionPricePoints/{id}/adjustedEqualizations, filter[planType] required, optional filter[territory], filter[subscription], filter[upfrontPricePointId], include).

## Pitfalls

- Both new endpoints are compute-only: subscriptionPriceTierEqualizations and subscriptionPriceChangePreviews have a POST and no GET or DELETE in the spec (verified), so a preview cannot be read back - keep the response.
- filter[subscription] is required on `subscriptionPriceTiers_getCollection` and filter[planType] is required on `subscriptionPricePoints_adjustedEqualizations_getToManyRelated` (verified) - omitting them is rejected (unverified status code).
- Every additionalPriceTiers item needs BOTH minQuantity and subscriptionPricePointId (verified required): minQuantity is the quantity break of tiered pricing, not a price.
- A change preview needs one proposedChanges entry per territory, each with its own startDate (format date) - there is no bulk all-territories shortcut (verified from the request schema).
- Nothing in this recipe has been live-tested (unverified); the only live-verified pricing facts are the ones in create-subscription step 5. Verify the two compute endpoints with a read-only subscription before relying on them.
