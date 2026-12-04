---
name: gplay-one-time-products
description: "Use when the user wants to sell consumables or permanent items: create one-time products (or legacy in-app products), set prices, activate purchase options and offers. Chains batchUpdate -> purchaseOptions_batchUpdateStates -> offers_activate."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Create and activate one-time products (in-app products)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `product_id` (required): Product id (lowercase letters, digits, underscore, period).
- `title` (required): Product title shown on the store.
- `price_micros` (optional): Price in micros of the currency, e.g. 9900000 for 9.99 USD.
- `region_code` (optional): Region for the price (default US).

## Steps

1. See what exists: `monetization_onetimeproducts_list` / `monetization_onetimeproducts_get` (productId=<product_id>), or `inappproducts_list` for the legacy catalog.
2. Create the product with `monetization_onetimeproducts_batchUpdate` and `_body` { requests: [ { oneTimeProduct: { productId: <product_id>, listingTitles: [ { languageCode: 'en-US', title: <title> } ], regionalTaxAndComplianceSettings: { regionCode: <region_code>, taxRateInfo: { tz: 'US' } }, purchaseOptions: [ { purchaseOptionId: 'coins_small_default' } ] }, updateMask: 'listingTitles,regionalTaxAndComplianceSettings,purchaseOptions' } ] }. Call `get_tool_details` for the full body schema - prices live in purchaseOptions.offers.regionalConfigs.
3. Activate the purchase option: `monetization_onetimeproducts_purchaseOptions_batchUpdateStates` with `_body` { requests: [ { activate: { productId: <product_id>, purchaseOptionId: 'coins_small_default' } } ] }.
4. Activate its offer: list it with `monetization_onetimeproducts_purchaseOptions_offers_list` (productId, purchaseOptionId) and run `monetization_onetimeproducts_purchaseOptions_offers_activate` with the offerId returned.
5. Legacy apps: `inappproducts_insert` with packageName=<package>, `_body` { sku: <product_id>, status: 'active', purchaseType: 'inapp', listings: [ { language: 'en-US', title: <title>, description: '...' } ], prices: { <region_code>: { priceMicros: <price_micros>, currencyCode: 'USD' } } }; change it later with `inappproducts_patch` or `inappproducts_update`.
6. Price conversions for other regions: `monetization_convertRegionPrices` with `_body` { price: { priceMicros: <price_micros>, currencyCode: 'USD' } }.

## Pitfalls

- Product ids are immutable and cannot be reused after deletion (`monetization_onetimeproducts_delete`, `inappproducts_delete` are dangerous).
- A one-time product is not sellable until a purchase option AND an offer are active; the console shows it as 'Inactive' otherwise.
- Prices are integer micros (1/1,000,000 of the currency unit); taxes are managed in the console's tax settings, not per product.
- Legacy `inappproducts_*` and the new one-time-product API do not mix on one product - pick one model.
