---
name: promo-codes
description: "Use when the user wants promo codes that give people a free copy of a paid app, or wonders why the API has no operation for promo codes; covers the portal-only generation flow, the exact limits, and the API boundary."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# App promo codes (free app copies): portal-only; offer codes are the API path

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id (to confirm the app and its versions through the API before the portal steps).
- `quantity` (optional): Number of codes to request - up to 100 per version of each platform (Apple doc).

## Steps

1. (API, read-only prep) Confirm the app and version: `apps_getCollection` with filter[bundleId], then `apps_appStoreVersions_getToManyRelated` with fields[appStoreVersions]=versionString,platform - promo codes are requested per version of each platform (Apple doc).
2. (portal-only) Generate: App Store Connect -> Apps -> select the app -> Promo Codes in the sidebar -> Generate tab -> under App Promo Codes enter the number of version promo codes -> Generate Code -> read and agree to the contract terms for Apple to distribute free versions of the app -> OK. Role needed: Account Holder, Admin, App Manager, or Marketing (Apple doc).
3. (portal-only) Collect the codes: Promo Codes -> History tab -> View Codes -> copy them or download the .txt file. Each code is valid for four weeks (28 days) from the generation date shown in History and can be redeemed only once, on any storefront where the app is available (Apple doc).
4. (portal-only rules) A redeemed code behaves like a purchase (the customer can update to new versions) but the customer cannot rate or review the app; unreleased versions can be redeemed; tvOS and multi-platform codes must be redeemed on an iOS device; codes cannot be generated for apps available only on Apple Business or Apple School Manager or removed from sale on all storefronts; purchases made with the codes are indicated in Sales and Trends reports (Apple doc).
5. (API boundary) There is no promoCodes resource in App Store Connect API 4.6.1 - a scan of all 1342 operations, paths and schemas finds no match; the only promo-sounding families are appStoreVersionPromotions (feature badge), promotedPurchases (product page placement) and subscriptionPromotionalOffers (subscription offers), all unrelated. Free app copies are portal-only (spec, path scan).
6. (API alternative) Codes for content inside the app DO have an API: subscription and in-app purchase offer codes via `subscriptionOfferCodeOneTimeUseCodes_createInstance` / `subscriptionOfferCodeCustomCodes_createInstance` (see the create-offer-codes recipe) - but those discount or unlock a purchase, they are not free app copies. Download the Sales and Trends reports that show promo-code purchases with the download-reports recipe.

## Pitfalls

- Three code families, do not mix them: app promo codes (this recipe; portal-only; free app copies; four-week single-use validity; up to 100 per version of each platform), offer codes (API; subscription/IAP discounts - create-offer-codes recipe) and promotional offers (subscriptionPromotionalOffers plus win-back offers; API; retain offers).
- search_apis finding nothing for promo codes is the answer, not a failure: the resource does not exist in 4.6.1 (spec scan).
- Generate codes right before handing them out: the four-week clock starts at the generation date, not at redemption (Apple doc).
- Press and reviewer copies redeemed through promo codes cannot leave an App Store rating or review (Apple doc).
- The 100-code allowance is per version of each platform, so a new app version resets it (Apple doc).
