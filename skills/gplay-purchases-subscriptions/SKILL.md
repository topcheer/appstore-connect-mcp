---
name: gplay-purchases-subscriptions
description: "Use when the user wants to look up, cancel, revoke, defer or acknowledge a subscription or a one-time purchase by its purchase token. Chains purchases_subscriptionsv2_get -> cancel / revoke / defer / acknowledge."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Inspect and change a user's subscription or one-time purchase

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `token` (required): Purchase token from the client (subscriptions: purchaseToken).

## Steps

1. Read the subscription: `purchases_subscriptionsv2_get` with packageName=<package>, token=<token>. The response gives `subscriptionState`, `lineItems[].expiryTime`, `autoRenewingPlanId`, `linkedPurchaseToken` (upgrades) and the latest order id.
2. Cancel at period end: `purchases_subscriptionsv2_cancel` (dangerous, confirm: true) with packageName=<package>, token=<token>.
3. Revoke immediately with or without refund: `purchases_subscriptionsv2_revoke` (dangerous) with `_body` { cancellationType: 'DEVELOPER_INITIATED', proratedRefund: { refundMode: 'PRORATED_BY_PRICE' } } when the user should get money back.
4. Extend (defer): `purchases_subscriptionsv2_defer` with `_body` { deferralInfo: { desiredExpireTime: '<RFC 3339>', expectedExpireTime: '<RFC 3339>' } }.
5. Schedule a plan change: `purchases_subscriptionsv2_scheduleplantransition` with the new base plan; `purchases_subscriptionsv2_cancelplantransition` undoes a pending transition.
6. Legacy apps: `purchases_subscriptions_get` / `purchases_subscriptions_cancel` / `purchases_subscriptions_defer` (v1 tokens).
7. One-time purchases: `purchases_products_get` with `productId` and token, then `purchases_products_acknowledge` (3 days to acknowledge, or it is refunded) or `purchases_products_consume` (so it can be bought again).

## Pitfalls

- The token is `purchaseToken` from the Play Billing client (subscriptions) or `orderId` based `purchaseToken` for in-app products - not the order id.
- Unacknowledged one-time purchases are refunded automatically after 3 days.
- cancel/revoke are dangerous operations: the server requires confirm: true and the API counts against the Subscription Updates quota.
- `purchases_subscriptionsv2_revoke` with a prorated refund moves money - verify the token with `purchases_subscriptionsv2_get` first.
