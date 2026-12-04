---
name: gplay-external-transactions
description: "Use when the user needs to report an external transaction to Google (alternative billing, user choice billing, external offers) and refund it. Chains externaltransactions_create -> get -> refund (dangerous)."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Report external transactions (alternative / user-choice billing)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `transaction_id` (required): Your unique external transaction id.
- `price_micros` (required): Pre-tax amount in micros.
- `currency_code` (required): ISO 4217 code, e.g. USD.
- `region_code` (required): User's region (ISO 3166-1 alpha-2).

## Steps

1. Create: `externaltransactions_createexternaltransaction` with parent=packages/<package>/externalTransactions, `externalTransactionId`=<transaction_id> and `_body` { originalPreTaxAmount: { priceMicros: <price_micros>, currencyCode: <currency_code> }, originalTaxAmount: { priceMicros: 0, currencyCode: <currency_code> }, currentPreTaxAmount: {...}, currentTaxAmount: {...}, regionCode: <region_code>, userTaxRegion: <region_code>, externalTransactionId: <transaction_id>, transactionTime: '<RFC 3339>', purchaseTransactionId?: ..., providerId?: ... }. Call `get_tool_details` for the full ExternalTransaction schema.
2. Read it back: `externaltransactions_getexternaltransaction` with parent and externalTransactionId.
3. Refund: `externaltransactions_refundexternaltransaction` (dangerous, confirm: true) with `_body` { refundPreTaxAmount: { priceMicros, currencyCode }, refundTaxAmount: { priceMicros, currencyCode }, refundTime: '<RFC 3339>', refundType: 'FULL' }.

## Pitfalls

- Only for enrolled apps (alternative billing / user choice billing / external offers program); the user must have a Play billing agreement - otherwise 403.
- Amounts are pre-tax and tax separately; `priceMicros` are integer micros.
- Transactions must be reported within 24 h of the purchase; late reports are rejected.
