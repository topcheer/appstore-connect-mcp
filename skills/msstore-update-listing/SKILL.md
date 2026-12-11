---
name: msstore-update-listing
description: "Use when the user wants to change an app's store listing (title, description, release notes, keywords, screenshots), price tier, visibility or publish mode without a new package. Chains applications_submissions_create -> applications_submissions_pricetiers -> applications_submissions_update -> applications_submissions_commit."
license: "MIT"
compatibility: "Requires the msstore-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Update the store listing, pricing or availability of an app

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first PUT/POST; PUT takes the whole submission resource returned by create/get, `applications_submissions_uploadarchive` takes `sasUrl` + `filePath`/`contentBase64`, lists page with `@nextLink`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (id, flightId, inAppProductId...).

## Inputs

- `application_id` (required): Store ID of the app (12 characters).
- `description` (optional): New description text for the en-us baseListing (optional).
- `price_id` (optional): Price tier id such as Free, Tier2, Tier3 (optional; look up ids with applications_submissions_pricetiers).
- `visibility` (optional): Public | Private | Hidden (optional).

## Steps

1. `applications_get` with applicationId=<application_id> - a pendingApplicationSubmission means a draft exists: reuse its id or delete it (`applications_submissions_delete`, confirm: true).
2. `applications_submissions_create` with applicationId=<application_id> -> the editable copy (`_body` for the update) with its `id`.
3. Price tiers: `applications_submissions_pricetiers` with applicationId=<application_id>, submissionId=<id> lists the valid `priceId` values (Free, Tier2..Tier96 or Tier1012..Tier1424 with the advanced model). As measured on 2026-12-11 the route is not enabled in production (HTTP 404 ResourceNotFound for every submission): then skip this step and use those documented ids.
4. `applications_submissions_update` (PUT) with the whole object from step 2: set `pricing.priceId`=<price_id>, `visibility`=<visibility>, `listings["en-us"].baseListing.description`=<description> (only the fields the user asked for; keep applicationPackages untouched so the published packages stay). New screenshots: add them to `listings["en-us"].baseListing.images` with fileStatus PendingUpload and upload them with `applications_submissions_uploadarchive` first.
5. `applications_submissions_commit`, then poll `applications_submissions_status` until Published.

## Pitfalls

- Pricing Version 2 products (a 'Review price per market' button in Partner Center) return an unknown tier for pricing through the API; change prices in Partner Center.
- Listing language keys must match the package languages; the baseListing must be complete (title, description, privacyPolicy, supportContact) or commit validation fails.
- Mandatory-update apps and Store-managed consumables answer 409 by design - use Partner Center.
