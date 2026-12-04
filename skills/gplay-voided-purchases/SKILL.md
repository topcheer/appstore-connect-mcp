---
name: gplay-voided-purchases
description: "Use when the user wants to see refunded, charged-back or rejected purchases (voided purchases) to revoke entitlements on your backend."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# List voided purchases

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `start_time` (optional): Unix milliseconds of the oldest voided purchase to return (default: 30 days ago).
- `type` (optional): 0 = in-app products only, 1 = subscriptions only (both when omitted).

## Steps

1. `purchases_voidedpurchases_list` with packageName=<package>, `startTime`=<start_time>, `type`=<type>, `pageSize`=1000. Each entry has `orderId`, `voidedTime`, `voidedPurchaseTime`, `purchaseToken` (present only when the purchase is a test purchase or the API user has permission) and `voidedSource`.
2. Follow `nextPageToken` with `token` to page; the server never auto-paginates.
3. Revoke the entitlement in your backend for every new orderId; `purchases_subscriptionsv2_revoke` handles a Play-side revocation when it is not already voided.

## Pitfalls

- Only the last 365 days are available; keep your own ledger for older data.
- `purchaseToken` is missing for most real purchases (privacy) - match on `orderId`.
- Voided entries can appear days after the refund; poll regularly rather than once.
