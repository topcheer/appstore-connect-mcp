---
name: msstore-create-addon
description: "Use when the user wants to create an in-app product / add-on (durable or consumable) for an app and publish its listing and price. Chains inappproducts_create -> inappproducts_submissions_create -> inappproducts_submissions_update -> inappproducts_submissions_commit -> inappproducts_submissions_status."
license: "MIT"
compatibility: "Requires the msstore-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create an add-on (in-app product) with its first submission

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).

## Inputs

- `application_id` (required): Store ID of the parent app (12 characters).
- `product_id` (required): Developer-defined product id used in code (e.g. ProUpgrade); immutable once published.
- `product_type` (required): Durable | Consumable (Store-managed consumables are not supported by the API).
- `title` (required): Listing title of the add-on (en-us).
- `price_id` (required): Price tier id (Tier2, Tier3...; Free is not valid for add-ons).

## Steps

1. `inappproducts_create` (POST) with `_body` { "applicationIds": ["<application_id>"], "productId": "<product_id>", "productType": "<product_type>" } -> the Store `id` of the add-on (inAppProductId).
2. `inappproducts_submissions_create` with inAppProductId=<id> -> the first submission (template) with `id`.
3. `inappproducts_submissions_update` (PUT) the whole object: `pricing.priceId`=<price_id>, `listings["en-us"].baseListing.title`="<title>" plus a description, `keywords` (up to 10), `lifetime` (durable only, e.g. Forever), `visibility` Public, `storeLogos`/listing logo with fileStatus PendingUpload after uploading them with `applications_submissions_uploadarchive` (applicationId=<application_id>, submissionId=<id>, sasUrl=fileUploadUrl).
4. `inappproducts_submissions_commit`, then poll `inappproducts_submissions_status` until Published. Existing add-ons: `inappproducts_list`, `inappproducts_get`, `applications_listinappproducts`.

## Pitfalls

- productId is the IAP id the app code uses; it cannot be changed after the add-on is published.
- Store-managed consumable add-ons and mandatory-update apps answer 409 by design - create them in Partner Center.
- Add-on submissions need pricing, a title and a logo (storeLogos) before commit validation passes.
