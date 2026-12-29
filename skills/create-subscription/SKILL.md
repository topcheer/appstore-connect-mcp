---
name: create-subscription
description: "Use when the user wants to create, add, set up, localize (multi-language), price, or submit an auto-renewable subscription or subscription group."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create an auto-renewable subscription with multi-language metadata up to READY_TO_SUBMIT

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `locales` (optional): Comma-separated locale codes for descriptions, e.g. en-US,zh-Hans,ja.

## Steps

1. Group: `apps_subscriptionGroups_getToManyRelated` (path id=<app_id>); create if missing with `subscriptionGroups_createInstance` (attributes { referenceName }, relationships.app). Then one `subscriptionGroupLocalizations_createInstance` per locale (attributes { locale, name, customAppName? }, relationships.subscriptionGroup) - live-verified for en-US/zh-Hans/ja.
2. Subscription: `subscriptions_createInstance` with attributes { name, productId, subscriptionPeriod: 'ONE_MONTH' | ..., familySharable: false, groupLevel: 1, reviewNote }, relationships.group. productId is immutable. state starts MISSING_METADATA.
3. Descriptions: one `subscriptionLocalizations_createInstance` per locale (attributes { locale, name, description }, relationships.subscription) - live-verified for en-US/zh-Hans/ja, each becomes PREPARE_FOR_SUBMISSION.
4. Availability (REQUIRED before pricing - not optional): `subscriptionAvailabilities_createInstance` with attributes { availableInNewTerritories: true } and relationships { subscription, availableTerritories: <every territory id from `territories_getCollection` - 175 live; both relationships required by the schema> }. Live (2026-12-16): a subscription with NO availability record is available NOWHERE - every price create answers 409 ENTITY_ERROR.RELATIONSHIP.UNSUPPORTED_TERRITORY until this record exists (the older claim 'no availability record behaves as everywhere' is outdated). Apple then auto-creates a subscriptionPlanAvailabilities (planType UPFRONT) and prices default to planType UPFRONT; a MONTHLY plan availability is refused (409 STATE_ERROR). Live (2026-12-29, ONE_MONTH subscription with a USA price): still refused with 409 STATE_ERROR "You cannot create MONTHLY planType subscriptionPlanAvailabilities for given subscription" even after emptying the UPFRONT plan's territories, and the UPFRONT price cannot be deleted (409 "Cannot delete Subscription Price") - so planType UPFRONT on a ONE_MONTH/ONE_WEEK subscription is NOT a mistake: that price IS the per-period (e.g. per-month) price. MONTHLY looks like the pay-monthly plan of a longer-period subscription derived from an upfront price point (pricePoints has filter[upfrontPricePointId]) - semantics unverified; do not try to "fix" UPFRONT on short-period subscriptions. The availableTerritories relationship cannot be replaced later (REPLACE -> 403) and there is no update operation - decide the territory list up front.
5. Price point (only after the availability record exists): `subscriptions_pricePoints_getToManyRelated` (path id=subscriptionId, `filter[territory]`=<territory>). ids are opaque base64. A 409 UNSUPPORTED_TERRITORY here means the availability record is missing or the territory is not in it - it is state-based, not transient: fix step 4 instead of waiting and retrying. (preserveCurrentPrice / startDate are attributes of `subscriptionPrices_createInstance`, not parameters of this GET.)
6. Price: `subscriptionPrices_createInstance` with relationships { subscription, territory, subscriptionPricePoint } - do NOT rely on preserveCurrentPrice/startDate. With availableInNewTerritories=true Apple requires a price for EVERY territory before READY_TO_SUBMIT (409 MISSING_PRICING_DATA lists the missing ones): read `subscriptionPricePoints_equalizations_getToManyRelated` with include=territory (the territory relationship is only present with include) and create one subscriptionPrices per equalized point - live: 175 calls (one per territory), ~2 min.
7. Review screenshot (REQUIRED): `subscriptionAppStoreReviewScreenshots_createInstance` (attributes { fileName, fileSize }, relationships.subscription) -> PUT the bytes to uploadOperations -> `subscriptionAppStoreReviewScreenshots_updateInstance` with { uploaded: true, sourceFileChecksum: MD5 }. Live: the asset must be 640x920 px - 1x1 and 1024x1024 both end in assetDeliveryState FAILED with IMAGE_INCORRECT_DIMENSIONS, polling getInstance shows the error after ~30 s.
8. Read `subscriptions_getInstance` until attributes.state is READY_TO_SUBMIT (a few seconds after the screenshot reaches COMPLETE).
9. Submit: `subscriptionSubmissions_createInstance` (relationships.subscription) then `subscriptionGroupSubmissions_createInstance` (relationships.subscriptionGroup). Live: the FIRST subscription of an app cannot be submitted standalone - 409 FIRST_SUBSCRIPTION_MUST_BE_SUBMITTED_ON_VERSION; it is submitted together with the app version (reviewSubmissions), so READY_TO_SUBMIT is the terminal state for a first subscription. A group can only be submitted once one of its subscriptions was accepted.

## Pitfalls

- Checklist Apple enforces before READY_TO_SUBMIT (each missing item is reported in meta.associatedErrors of the submission attempt): >=1 localization, a price for every available territory, a 640x920 review screenshot.
- The subscription price territory must be in BOTH the subscription's availability (step 4) and the app's availability; a freshly created app has NO appAvailabilityV2 record (apps/{id}/appAvailabilityV2 -> 404 live) which behaves as 'available everywhere' on the app side - but the subscription side never does.
- Collection GET on /v1/subscriptions is forbidden (403) although in the spec - list via subscriptionGroups_subscriptions_getToManyRelated.
- Needs an active Paid Apps Agreement (Account Holder, App Store Connect -> Business -> Agreements), plus banking and tax for the first paid app; none of that exists in the API (see portal-only-setup). Retention (win-back) messages ARE in the API since 4.6.1 - see retention-messaging.
- Spec 4.6.1 adds a version model for already-approved products (subscriptionVersions / subscriptionGroupVersions with the /v2 localization and image families - see update-product-metadata); the v1 paths used in this recipe still exist and are not deprecated. `subscriptionAvailabilities_createInstance` is flagged deprecated in the spec but is the live-verified path (the plan-availability endpoints that replace it refused a MONTHLY plan on 2026-12-16) - use it until the plan model is live-tested.
