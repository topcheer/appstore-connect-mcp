---
name: set-up-webhooks
description: "Use when the user wants to create, test, or list App Store Connect server notifications / webhooks and their deliveries."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Set up App Store Connect webhooks (notifications)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id (required: a webhook belongs to exactly one app - relationships.app is required and there is no global webhook list).

## Steps

1. List: `apps_webhooks_getToManyRelated` with path id=<app_id> (use `webhooks_getInstance` only when you already have a webhook id).
2. Create: `webhooks_createInstance` with `_body` = { data: { type: 'webhooks', attributes: { name, url: 'https://...', enabled: true, eventTypes: ['APP_STORE_VERSION_APP_VERSION_STATE_UPDATED', 'BUILD_BETA_DETAIL_EXTERNAL_BUILD_STATE_UPDATED', ...], secret: '<random string>' }, relationships: { app: { data: { type: 'apps', id: '<app_id>' } } } } }. Live-verified (2026-12-20): `secret` is REQUIRED (409 ENTITY_ERROR.ATTRIBUTE.REQUIRED without it); eventTypes is validated against the 12-value WebhookEventType enum - 'APP_STORE_REVIEW_REQUESTED' and 'TESTFLIGHT_BETA_TESTER_CONFIRMATION' (older recipe text) answer 409 ENTITY_ERROR.ATTRIBUTE.TYPE; review / version state changes are APP_STORE_VERSION_APP_VERSION_STATE_UPDATED, TestFlight external state changes are BUILD_BETA_DETAIL_EXTERNAL_BUILD_STATE_UPDATED; APP_STORE_VERSION_APP_VERSION_STATE_UPDATED + secret -> 201 (deleted again). Full enum: get_tool_details(webhooks_createInstance).
3. Test: `webhookPings_createInstance` with relationships.webhook, then `webhooks_deliveries_getToManyRelated` (path id=webhookId) to inspect deliveryState SUCCEEDED | FAILED | PENDING and response (filter[deliveryState], include=event). Redeliver a FAILED delivery with `webhookDeliveries_createInstance`, relationships.template = { data: { type: 'webhookDeliveries', id: <failedDeliveryId> } } (a new row with redelivery=true).
4. Rotate secret: `webhooks_updateInstance` attributes.secret; your endpoint verifies the x-apple-signature header = hmacsha256=<hex HMAC-SHA256 of the raw body with secret>.

## Pitfalls

- Endpoint must be HTTPS with a valid certificate and respond within 20 seconds (Apple's webhook guidance - not in the spec).
- A webhook can be attached to one app; create one per app for app-scoped events.
- Live-verified: eventTypes is validated against a server-side allow list - the three ALTERNATIVE_DISTRIBUTION_* types are in the spec enum but answer 409 ENTITY_ERROR.ATTRIBUTE.INVALID '... event types cannot be added to the webhook' on an app webhook (they are marketplace events - marketplaceWebhooks_createInstance, which takes endpointUrl + secret and no app relationship). Start with ['APP_STORE_VERSION_APP_VERSION_STATE_UPDATED'] and add types one at a time. marketplaceWebhooks are limited to ONE per provider (409 TOO_MANY_WEBHOOKS).
