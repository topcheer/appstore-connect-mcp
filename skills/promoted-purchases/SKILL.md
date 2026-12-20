---
name: promoted-purchases
description: "Use when the user wants to feature, promote, or highlight an in-app purchase or subscription on the App Store product page (and search / Today, Games, Apps tabs), set the display order of promoted purchases, toggle their visibility, or remove a promotion."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Promote an in-app purchase or subscription on the App Store product page (create, order, toggle, delete)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `product_id` (required): inAppPurchases (v2) or subscriptions resource id to promote.
- `kind` (optional): subscription | iap - which product relationship to use.

## Steps

1. Current state: `apps_promotedPurchases_getToManyRelated` (GET /v1/apps/{id}/promotedPurchases, path id=<app_id>) - this GET declares no filter parameter, only limit / include / fields (verified); include=inAppPurchaseV2,subscription returns the promoted products inline. Read the current display ORDER with `apps_promotedPurchases_getToManyRelationship` (GET /v1/apps/{id}/relationships/promotedPurchases) - the array order is the product-page order (live-verified 2026-12-20: meta.paging.total counts them).
2. Create: `promotedPurchases_createInstance` (POST /v1/promotedPurchases) with attributes { visibleForAllUsers (required, boolean), enabled (optional, nullable) } and relationships { app (required), inAppPurchaseV2: { data: { type: 'inAppPurchases', id: '<product_id>' } } OR subscription: { data: { type: 'subscriptions', id: '<product_id>' } } } - exactly one product relationship (spec). Live-verified 2026-12-20 on a SkillsGen consumable IAP: 201, id is a UUID, attributes { visibleForAllUsers, enabled: false, state: 'PREPARE_FOR_SUBMISSION' } - enabled defaults to false.
3. Review: attributes.state is the enum APPROVED | IN_REVIEW | PREPARE_FOR_SUBMISSION | REJECTED (spec) and starts PREPARE_FOR_SUBMISSION (live-verified 2026-12-20); there is no promotedPurchases submission endpoint and reviewSubmissionItems has no promotedPurchase relationship (spec), so the promotion rides the app version's review - the state transitions themselves are (unverified). Apple doc: up to 20 Apple In-App Purchases can be promoted at a time; promoted purchases show on the product page, in search results (never consumables), and may be featured on the Today, Games, Apps tabs.
4. Order: `apps_promotedPurchases_replaceToManyRelationship` (PATCH /v1/apps/{id}/relationships/promotedPurchases) with _body data: [{ type: 'promotedPurchases', id }] in the desired order - it REPLACES the whole list, so include every promoted purchase id, not just the new one (live-verified 2026-12-20: 204; the linkage GET then shows the ordered array).
5. Toggle: `promotedPurchases_updateInstance` (PATCH /v1/promotedPurchases/{id}) with attributes.enabled true or false - the instant storefront override (live-verified 2026-12-20: PATCH enabled=true -> 200, state unchanged) - and/or attributes.visibleForAllUsers: true shows the promoted purchase to everyone, false only to users who have not purchased it yet (Apple doc semantics, unverified live).
6. Read and remove: `promotedPurchases_getInstance` (include=inAppPurchaseV2,subscription) for one; from the product side `subscriptions_promotedPurchase_getToOneRelated` (path id=subscriptionId) or `inAppPurchasesV2_promotedPurchase_getToOneRelated` (path /v2/inAppPurchases/{id}/promotedPurchase) - a to-one relationship answers 200 with data null when nothing is promoted (live-verified 2026-12-20). Remove with `promotedPurchases_deleteInstance` (live-verified 2026-12-20: 204, subsequent GET 404, and the app's order linkage drops the id automatically).
7. Promotional image (Apple doc: each promoted purchase needs a unique 1024x1024 PNG/JPEG image): for an IAP `inAppPurchaseImages_createInstance` with attributes { fileName, fileSize } and relationships.inAppPurchase (not V2 - see create-iap step 6); for a subscription `subscriptionImages_createInstance` with attributes { fileName, fileSize } and relationships.subscription, or the versioned `subscriptionImagesV2_createInstance` with relationships.version - reserve, PUT bytes, commit, like review screenshots (spec).
8. Do not confuse with `appStoreVersionPromotions_createInstance` (POST /v1/appStoreVersionPromotions, relationships appStoreVersion + appStoreVersionExperimentTreatment, POST-only, no read): that is a feature badge highlighting an app VERSION as new or updated (Apple doc), not a product promotion. Per-device show/hide of promoted purchases is SKProductStorePromotionController in the app (Apple doc) - outside this API.

## Pitfalls

- No collection GET on /v1/promotedPurchases (spec: the collection path only has POST) - list via apps_promotedPurchases_getToManyRelated; a to-one promotedPurchase GET answers 200 with data null, not 404, when nothing is promoted (live-verified 2026-12-20).
- enabled defaults to false on create (live-verified 2026-12-20); visibleForAllUsers is the only required create attribute (spec). visibleForAllUsers=false means the promoted purchase is only shown to users who have not purchased it (Apple doc semantics, unverified live).
- The order linkage is a REPLACE, not an append: send the complete ordered list every time (live-verified 2026-12-20: PATCH returns 204 and re-reads show exactly what you sent; deleting a promoted purchase removes it from the linkage automatically).
- A promoted purchase sits in PREPARE_FOR_SUBMISSION until it rides an app version review - there is no standalone submission op in the spec (verified); nothing here submits an app version by itself.
- Apple doc limits: 20 promoted purchases at a time; consumable IAPs never appear in search results; every promoted purchase needs its own 1024x1024 promotional image (inAppPurchaseImages for IAPs, subscriptionImages for subscriptions) or it renders poorly on the page and tabs.
- This recipe's write path is fully live-verified (2026-12-20, create/patch/order/delete restored to a clean state). The subscription side of the same endpoints is (spec)-verified only - the test app had no subscriptions.
