---
name: gplay-region-prices
description: "Use when the user wants local prices for products or subscriptions from one base price. Chains convertRegionPrices -> patch regionalConfigs."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Convert a price to every region

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `price_micros` (required): Price in micros, e.g. 4990000 for 4.99.
- `currency_code` (optional): ISO 4217 currency of the input price (default USD).

## Steps

1. `monetization_convertRegionPrices` with packageName=<package> and `_body` { price: { priceMicros: <price_micros>, currencyCode: <currency_code> } }.
2. The response `convertedRegionPrices` maps every region to `convertedPriceMicros`, `convertedCurrencyCode` and the tax amount (`taxAmount`); `convertedRegionPrices` may be missing for regions with price changes pending.
3. Write the values into the product: `monetization_subscriptions_patch` or `monetization_onetimeproducts_batchUpdate` with `regionalConfigs[]` per regionCode (see gplay-subscriptions / gplay-one-time-products).

## Pitfalls

- Google's conversion is a recommendation - you can round it, but a region's price must not exceed the local maximum.
- Prices are in micros; 4.99 USD = 4990000.
- Changing prices for existing subscribers needs `monetization_subscriptions_basePlans_migratePrices` (dangerous), not just a patch.
