---
name: update-product-metadata
description: "Use when the user wants to change the metadata (name, description, promotional image) of an ALREADY APPROVED subscription, subscription group or in-app purchase: create a new version and attach V2 localizations and a V2 image to it, then submit the version."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Change the metadata of an approved subscription, group or IAP with a new version (V2 localizations + image)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `product_id` (required): subscription | subscriptionGroup | inAppPurchase resource id (v2 IAP id).
- `product_kind` (required): subscription | group | iap.
- `locales` (optional): Comma-separated locale codes for the new localizations, e.g. en-US,zh-Hans.

## Steps

1. New version: `subscriptionVersions_createInstance` (POST /v1/subscriptionVersions, relationships.subscription), `inAppPurchaseVersions_createInstance` (POST /v1/inAppPurchaseVersions, relationships.inAppPurchase) or `subscriptionGroupVersions_createInstance` (POST /v1/subscriptionGroupVersions, relationships.subscriptionGroup) - verified: the create request carries ONLY that relationship, no attributes. The response has attributes { version, state } with state in PREPARE_FOR_SUBMISSION | READY_FOR_REVIEW | WAITING_FOR_REVIEW | IN_REVIEW | ACCEPTED | APPROVED | REPLACED_WITH_NEW_VERSION | REJECTED | DEVELOPER_REJECTED (verified enum); that the previously approved version becomes REPLACED_WITH_NEW_VERSION is (unverified).
2. Metadata per locale (V2 = per version): `subscriptionLocalizationsV2_createInstance` (POST /v2/subscriptionLocalizations) with attributes { name, locale, description } (name and locale required) and relationships { version: { data: { type: 'subscriptionVersions', id } } } - the relationship is version pointing at a subscriptionVersions id, NOT subscription pointing at the product (that is the v1 endpoint used in create-subscription step 3). Same shape for `inAppPurchaseLocalizationsV2_createInstance` (version -> inAppPurchaseVersions) and `subscriptionGroupLocalizationsV2_createInstance` (attributes name, locale, customAppName; version -> subscriptionGroupVersions). Edit afterwards with the matching `subscriptionLocalizationsV2_updateInstance` / `inAppPurchaseLocalizationsV2_updateInstance` / `subscriptionGroupLocalizationsV2_updateInstance` - verified: their update attributes are name (+ description, + customAppName for groups) and locale is NOT patchable.
3. Image (V2): `subscriptionImagesV2_createInstance` (POST /v2/subscriptionImages) with attributes { fileName, fileSize } (both required) and relationships { version: { data: { type: 'subscriptionVersions', id } } } -> the response carries attributes.uploadOperations[] (method, url, length, offset, requestHeaders) -> PUT the slices -> `subscriptionImagesV2_updateInstance` (PATCH /v2/subscriptionImages/{id}) with { uploaded: true } - verified: the V2 image update accepts ONLY uploaded (no sourceFileChecksum). Poll `subscriptionImagesV2_getInstance` until attributes.assetDeliveryState.state is COMPLETE (AWAITING_UPLOAD | UPLOAD_COMPLETE | COMPLETE | FAILED, with errors[] and warnings[]). Identical for `inAppPurchaseImagesV2_createInstance` / `inAppPurchaseImagesV2_updateInstance` / `inAppPurchaseImagesV2_getInstance` with version -> inAppPurchaseVersions.
4. Verify: `subscriptionVersions_getInstance` / `inAppPurchaseVersions_getInstance` with include=image,images,localizations and `subscriptionGroupVersions_getInstance` with include=localizations (group versions have no images); list the versions of a product with `subscriptions_versions_getToManyRelated` (filter[state]) / `inAppPurchasesV2_versions_getToManyRelated` (filter[state]) / `subscriptionGroups_versions_getToManyRelated`.
5. Submit the version, not the product: `reviewSubmissionItems_createInstance` with relationships { reviewSubmission, subscriptionVersion | inAppPurchaseVersion | subscriptionGroupVersion: { data: { type: ..., id: versionId } } } then `reviewSubmissions_updateInstance` { submitted: true } - verified: those three version types are accepted relationships on ReviewSubmissionItemCreateRequest (see submit-for-review and create-iap step 9).

## Pitfalls

- Two parallel metadata families exist and they are not interchangeable: v1 `subscriptionLocalizations_createInstance` / `subscriptionImages_createInstance` (relationships.subscription / inAppPurchase) and V2 `*V2_createInstance` (relationships.version). The tell is the type inside relationship data - subscriptionVersions vs subscriptions (verified in both request schemas); passing a product id where a version id is expected answers a relationship error (unverified exact message).
- V2 localization updates cannot change locale and V2 image updates accept only uploaded (verified against all four update request schemas).
- Version create takes no attributes - the version number and the state are assigned by the server (verified).
- Creating a version publishes nothing: it sits in PREPARE_FOR_SUBMISSION until it is attached to a review submission (state enum verified); the live metadata keeps coming from the approved version.
- This is the only API path to change the metadata of an already-approved product - the v1 endpoints used in create-subscription / create-iap write the current metadata (unverified), so use the V2 family whenever a version already exists.
- Everything in this recipe is schema-verified only; the V2 image upload has not been live-tested (unverified). The live-verified slice/checksum flow to copy from is manage-screenshots step 3-4, minus the checksum.
