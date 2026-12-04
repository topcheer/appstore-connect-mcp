---
name: gplay-orders-refund
description: "Use when the user wants to refund a Play order (refund order, reimburse, revoke purchase). Chains orders_get / orders_batchget -> orders_reviewrefund -> orders_refund (dangerous)."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Look up and refund an order

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `order_id` (required): Order id (GPA.xxxx-xxxx-xxxx-xxxxx).
- `revoke` (optional): true to also revoke the entitlement (default false).

## Steps

1. Read the order: `orders_get` with packageName=<package>, orderId=<order_id> (or `orders_batchget` with several ids). Check `state` (COMPLETED / CANCELLED...), `totalValue`, the line items and whether a refund already exists.
2. Preview without moving money: `orders_reviewrefund` with the same path params returns what a full refund would do (amount, revoked entitlements).
3. Refund: `orders_refund` with packageName=<package>, orderId=<order_id>, `revoke`=<revoke> and `confirm: true` - it is a dangerous operation; the server refuses it without the flag.

## Pitfalls

- A refund cannot be undone; `revoke=true` also removes the user's access (entitlement) - prefer `revoke=false` for goodwill refunds.
- Orders are per package; the orderId contains no package, so make sure the id belongs to {{package}}.
- Subscriptions are refunded through orders too (the latest order of the token) - cancelling the subscription separately is `purchases_subscriptionsv2_cancel`.
