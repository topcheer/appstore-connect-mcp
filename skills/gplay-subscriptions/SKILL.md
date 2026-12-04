---
name: gplay-subscriptions
description: "Use when the user wants to sell subscriptions: create a subscription, add base plans (monthly/yearly, prepaid), set regional prices, activate base plans and offers, migrate prices. Chains subscriptions_create -> basePlans_activate -> offers_create -> offers_activate -> migratePrices."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Create and activate a subscription with base plans and offers

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `product_id` (required): Subscription product id.
- `title` (required): Subscription title.
- `base_plan_id` (required): Base plan id, e.g. premium-monthly.
- `billing_period` (optional): ISO 8601 duration: P1W, P1M, P3M, P6M, P1Y.
- `price_micros` (optional): Price in micros for the region.
- `region_code` (optional): Region for the price (default US).

## Steps

1. Existing subscriptions: `monetization_subscriptions_list` / `monetization_subscriptions_get` (productId=<product_id>), `monetization_subscriptions_batchGet` for several.
2. Create: `monetization_subscriptions_create` with packageName=<package>, `productId`=<product_id>, `regionsVersion.version`='2022/02' and `_body` { listingTitles: [ { languageCode: 'en-US', title: <title> } ], basePlans: [ { basePlanId: <base_plan_id>, autoRenewingBasePlanType: { billingPeriodDuration: <billing_period> }, regionalConfigs: [ { regionCode: <region_code>, legacyPricing: { priceMicros: <price_micros>, currencyCode: 'USD' } } ] } ] }. Get the exact schema (prepaid plans, service terms, taxation) from `get_tool_details`.
3. Activate the base plan: `monetization_subscriptions_basePlans_activate` with packageName=<package>, productId=<product_id>, basePlanId=<base_plan_id> (no body).
4. Add an offer: `monetization_subscriptions_basePlans_offers_create` with packageName=<package>, productId=<product_id>, basePlanId=<base_plan_id>, `offerId`=intro-50 and `_body` with the offer phases (free trial or intro pricing); then `monetization_subscriptions_basePlans_offers_activate` with the same ids.
5. Other regions: `monetization_convertRegionPrices` (price in micros + currencyCode) and write the converted `convertedRegionPrices` into `regionalConfigs` via `monetization_subscriptions_patch`.
6. Existing subscribers when prices change: `monetization_subscriptions_basePlans_migratePrices` (dangerous: confirm: true) with the new regionalConfigs.
7. Retire it: `monetization_subscriptions_archive` (base plans must be deactivated first with `monetization_subscriptions_basePlans_deactivate`).

## Pitfalls

- A base plan in state DRAFT is not sellable; 'Activate base plan' is the step agents forget most - the console shows 'Not active'.
- `regionsVersion.version` must be the latest version ('2022/02') - an older version fails with INVALID_ARGUMENT.
- Subscription state changes (activate/deactivate/offers) are not part of an edit: they take effect immediately, without `edits_commit`.
- Never delete a subscription that has active subscribers (`monetization_subscriptions_delete` is dangerous); archive it instead.
