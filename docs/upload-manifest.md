# `appstore-connect-mcp upload` — one-shot asset uploads from a manifest

`call_api` sends one request per call. Uploading a screenshot, an app preview, an App Asset Library image or an
IAP review screenshot is never one request: Apple's flow is **reserve → PUT bytes → commit → wait → place/order**,
and the PUT goes to Apple's upload servers with per-slice headers, not to `api.appstoreconnect.apple.com`.
Doing that through `call_api` means dozens of round trips per file and a model that has to carry every id.

The `upload` subcommand runs that whole flow from one JSON manifest, with the same credentials as the server:

```bash
appstore-connect-mcp upload manifest.json           # dry run: validates files, prints the plan
appstore-connect-mcp upload manifest.json --apply   # uploads, polls Apple's processing, orders placements
```

It is idempotent: files already delivered (`COMPLETE` / `PROCESSING`) are skipped by file name / reference
name, stale `AWAITING_UPLOAD` reservations are deleted and re-created, `FAILED` previews and IAP review
screenshots are replaced, and the display order is re-applied from the manifest order. Re-run it after a
network failure and it finishes what is missing.

## Manifest

Every section is optional. Paths are absolute (or relative to the current directory).

```jsonc
{
  // Classic screenshot sets (appScreenshotSets / appScreenshots)
  "screenshots": {
    "localizations": [{
      "locale": "en-US",                              // label only
      "appStoreVersionLocalizationId": "f61d1230-…",
      "devices": [{
        "screenshotDisplayType": "APP_IPHONE_67",     // APP_IPHONE_67 takes 1320x2868 and 1290x2796; APP_IPAD_PRO_3GEN_129 takes 2064x2752 / 2732x2048; APP_DESKTOP 1280x800
        "shots": [{ "path": "/abs/01-hub.png" }, { "path": "/abs/02-detail.png" }]   // display order
      }]
    }]
  },

  // App preview videos (appPreviewSets / appPreviews)
  "previews": {
    "localizations": [{
      "locale": "en-US",
      "appStoreVersionLocalizationId": "0c1ba90c-…",
      "sets": [{ "previewType": "IPHONE_67", "files": [{ "path": "/abs/preview.mp4" }] }]
    }]
  },

  // App Asset Library (API 4.6+): new device classes (iPhone Duo, iPad 13) and creative assets
  "assetLibrary": {
    "appId": "6849484973",                           // the library id is the app id
    "localizations": [{
      "appStoreVersionLocalizationId": "f61d1230-…",
      "assets": [{
        "placementType": "APP_SCREENSHOT",           // or PRODUCT_PAGE_HEADER_ASSET, APP_STORE_SEARCH_RESULTS_ASSET
        "placementGroup": "IPAD_13_PROFILE",         // APP_SCREENSHOT groups = display profiles (IPHONE_DUO_PROFILE, IPHONE_DYNAMIC_ISLAND_LARGE_PROFILE, MAC_PROFILE, …); creative assets use DEFAULT_PROFILE
        "category": "APP_SCREENSHOTS_AND_PREVIEWS",  // or CREATIVE_ASSETS
        "files": [{ "path": "/abs/ipad-01.png", "referenceName": "skillsgen-ipad-01" }]   // display order; referenceName keeps re-runs idempotent
      }]
    }]
  },

  // In-app purchase review screenshots (640x920 px, one per IAP)
  "iapReviewScreenshots": [{ "inAppPurchaseId": "6849494514", "path": "/abs/review.png" }]
}
```

## What the command checks before touching Apple

- every file exists; screenshots under 500 MB
- **App Asset Library files are validated against `GET /v1/appAssetLibraryRefData`** (the official specs): exact
  pixel dimensions per placement group / placement type, file extension, maximum size, and `alphaAllowed`.
  Simulator captures are often RGBA even when fully opaque; for specs with `alphaAllowed: false` the alpha
  channel is stripped by re-encoding the PNG (pixel data verified identical) before upload.
- IAP review screenshots must be exactly 640x920 px.

## Specs the manifest author has to know

| Asset | Accepted |
|---|---|
| Screenshots `APP_IPHONE_67` | 1320x2868, 1290x2796 (also 1260x2736, 1242x2688 …) |
| Screenshots `APP_IPAD_PRO_3GEN_129` | 2064x2752, 2732x2048 (and the older 2048x2732 / 2732x2048) |
| Screenshots `APP_DESKTOP` | 1280x800, 1440x900, 2560x1600, 2880x1800 |
| Previews `IPHONE_67` slot | **886x1920** portrait / 1920x886 landscape (preview sizes do not follow device resolution) |
| Previews `IPAD_PRO_3GEN_129` slot | **1200x1600** portrait / 1600x1200 landscape |
| Previews `DESKTOP` | 1920x1080 landscape |
| Any preview | H.264 High Profile ≤ Level 4.0, 30 fps max, 15–30 s, audio track expected (silent AAC is fine), else `SPEC_MISMATCH` |
| Asset library `IPHONE_DUO_PROFILE` | 2007x2853 / 1398x2034 portrait (and the landscape forms) |
| Asset library `IPAD_13_PROFILE` | 2064x2752 / 2752x2064, 2048x2732 / 2732x2048 |
| Asset library `PRODUCT_PAGE_HEADER_ASSET` | 3840x1646 PNG, no alpha |
| Asset library `APP_STORE_SEARCH_RESULTS_ASSET` | 3:2, 1920x1280 … 3840x2560, JPG/PNG, no alpha |
| IAP review screenshot | 640x920 PNG |

Re-runs recognise already placed files through the placements list (`include=image`); Apple rejects the
per-placement relationship read `GET /v1/appAssetLibraryPlacements/{id}/image` with 403 (live 2026-12-20).

Processing takes minutes (screenshots) to ~10 minutes (previews); the command polls `assetDeliveryState`
until it leaves the processing states or its budget (10 minutes per asset) ends, then prints the state of
every asset. The MCP server itself is unchanged: still 4 tools.
