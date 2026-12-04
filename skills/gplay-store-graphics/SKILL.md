---
name: gplay-store-graphics
description: "Use when the user wants to upload or replace Play Store images: app icon, feature graphic, phone/tablet/TV/Wear screenshots, promo graphics. Chains images_upload per type -> images_list -> commit."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Upload store graphics (icon, feature graphic, screenshots)

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `language` (optional): Listing locale the images belong to (default en-US).
- `image_type` (required): icon | featureGraphic | phoneScreenshots | sevenInchScreenshots | tenInchScreenshots | tvScreenshots | tvBanner | wearScreenshots.
- `files` (required): Absolute paths of the PNG/JPEG files (comma separated).

## Steps

1. Check the current set: `edits_images_list` with packageName=<package>, language=<language>, imageType=<image_type> - the response images[].id/url and sha1 tell you what is already there.
2. Upload each file: `edits_images_upload` with packageName=<package>, language=<language>, imageType=<image_type>, `_file`=<path>. The response `image.id`, `url`, `dimensions` and `sha1` describe the stored asset. JPEG/PNG only, 24-bit (no alpha) except wear.
3. Order matters for screenshots: Play shows them in upload order; delete all with `edits_images_deleteall` (dangerous, confirm: true) and re-upload in the wanted order.
4. Single removal: `edits_images_delete` with the image id.
5. `edits_validate`, then `edits_commit`. Graphics changes are reviewed with the listing update.

## Pitfalls

- Sizes: icon 512x512, featureGraphic 1024x500, phoneScreenshots 16:9 or 9:16 between 320 and 3840 px, tvBanner 1280x720, at least 2 and at most 8 phone screenshots.
- `edits_images_upload` goes to the open edit; images only appear on the store after `edits_commit`.
- Set the `aiGeneratedState` query parameter when an image was generated or edited with AI (console policy since 2024).
