---
name: gplay-store-listing
description: "Use when the user wants to edit the Play Store listing: app title, short and full description, promotional video, contact details, per language. Chains listings_list -> listings_patch per locale -> commit."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Update the store listing (title, descriptions, contact details)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `language` (required): BCP-47 locale of the listing to edit, e.g. en-US, de-DE.
- `title` (optional): New title (<= 30 characters).
- `short_description` (optional): Short description (<= 80 characters).
- `full_description` (optional): Full description (<= 4000 characters).

## Steps

1. List what exists: `edits_listings_list` with packageName=<package> returns every locale with title, shortDescription, fullDescription, video and contact fields; `edits_listings_get` with language=<language> for one.
2. Patch the locale: `edits_listings_patch` with packageName=<package>, language=<language> and `_body` { title: <title>, shortDescription: <short_description>, fullDescription: <full_description>, video: 'https://www.youtube.com/watch?v=...' } - only the fields you pass change (PATCH semantics).
3. Defaults and contact details live on the app details: `edits_details_patch` with packageName=<package> and `_body` { defaultLanguage: 'en-US', contactEmail: 'support@example.com', contactWebsite: 'https://example.com' }.
4. `edits_validate`, then `edits_commit`. Listing changes go through review and show 'In review' in the console until approved.
5. Country availability is read with `edits_countryavailability_get` (track) but can only be changed in Play Console > Production > Countries/regions - there is no API call for it.

## Pitfalls

- Character limits are enforced server-side: title 30, shortDescription 80, fullDescription 4000 - a 400 INVALID_ARGUMENT lists the offending field in details[].fieldViolations.
- Removing a locale is `edits_listings_delete` (needs an explicit editId flow); never delete the default language.
- An all-caps title or keyword stuffing is a policy violation (Metadata) - Google can reject the whole update.
