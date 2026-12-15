---
name: create-iap
description: "Use when the user wants to create, add, set up, localize (multi-language), price, or submit an in-app purchase / consumable / non-consumable / non-renewing subscription (IAP v2)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create an in-app purchase (IAP v2) with multi-language metadata up to READY_TO_SUBMIT

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `iap_type` (optional): CONSUMABLE | NON_CONSUMABLE | NON_RENEWING_SUBSCRIPTION.
- `locales` (optional): Comma-separated locale codes for descriptions, e.g. en-US,zh-Hans,ja.

## Steps

1. Create: `inAppPurchasesV2_createInstance` (POST /v2/inAppPurchases) with attributes { name, productId, inAppPurchaseType, familySharable: false, reviewNote }, relationships.app. Record iapId = data.id. productId and type are immutable. List existing ones with `apps_inAppPurchasesV2_getToManyRelated` (path /v1/apps/{id}/inAppPurchasesV2 - singular V2; apps/{id}/inAppPurchaseV2s does not exist live).
2. Descriptions: one `inAppPurchaseLocalizations_createInstance` per locale (attributes { locale, name, description }, relationships.inAppPurchaseV2) - live-verified for en-US/zh-Hans/ja.
3. Price point: `inAppPurchasesV2_pricePoints_getToManyRelated` (path id=iapId, `filter[territory]`).
4. Price schedule - live-verified shape is a JSON:API COMPOUND create: `inAppPurchasePriceSchedules_createInstance` with relationships { inAppPurchase (not inAppPurchaseV2), baseTerritory, manualPrices: { data: [{ type: 'inAppPurchasePrices', id: '${p1}' }] } } PLUS a top-level `included`: [{ type: 'inAppPurchasePrices', id: '${p1}', relationships: { inAppPurchasePricePoint: { data: { type: 'inAppPurchasePricePoints', id: pricePointId } } } }]. Local ids MUST use the literal ${name} format (409 INCLUDED.INVALID_ID otherwise); relationships inside manualPrices items are rejected (422); the plain price-point id is rejected (409 RELATIONSHIP.REQUIRED inAppPurchasePricePoint).
5. Availability: `inAppPurchaseAvailabilities_createInstance` (attributes { availableInNewTerritories }, relationships { inAppPurchase, availableTerritories }).
6. Review screenshot (REQUIRED, distinct from the promotional image): `inAppPurchaseAppStoreReviewScreenshots_createInstance` (attributes { fileName, fileSize }, relationships.inAppPurchaseV2) -> upload -> `inAppPurchaseAppStoreReviewScreenshots_updateInstance` { uploaded: true, sourceFileChecksum: MD5 }. Live: 640x920 px required (1x1 -> IMAGE_INCORRECT_DIMENSIONS). Promotional image is `inAppPurchaseImages_createInstance` with relationship inAppPurchase (not V2).
7. The app needs a privacy policy URL: `appInfoLocalizations_updateInstance` attributes.privacyPolicyUrl for every appInfoLocalization - live: IAP submission fails with associatedErrors on appInfoLocalizations ('Privacy Policy URL is missing') otherwise.
8. Read `inAppPurchasesV2_getInstance` until attributes.state is READY_TO_SUBMIT.
9. Submit: `inAppPurchaseSubmissions_createInstance` (relationships.inAppPurchaseV2). Live: the FIRST IAP of each type (consumable, non-consumable, ...) cannot be submitted standalone - 409 FIRST_CONSUMABLE_MUST_BE_SUBMITTED_ON_VERSION / FIRST_NON_CONSUMABLE_MUST_BE_SUBMITTED_ON_VERSION; it goes with the app version submission, so READY_TO_SUBMIT is the terminal state for first-of-type products. inAppPurchaseSubmissions has no collection GET (403).

## Pitfalls

- Checklist before READY_TO_SUBMIT: >=1 localization, a price schedule, availability, a 640x920 review screenshot with delivery COMPLETE, app privacyPolicyUrl set.
- meta.associatedErrors in a 409 names the exact resources and fields to fix - always print it.
- Offer codes / win-back offers attach to an existing subscription or IAP; see create-offer-codes.
- Needs an active Paid Apps Agreement (Account Holder, App Store Connect -> Business -> Agreements), plus banking and tax for the first paid app - none of that exists in the API (see portal-only-setup).
