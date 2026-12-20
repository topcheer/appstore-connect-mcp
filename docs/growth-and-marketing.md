# Growth & Marketing: what the API can do, what the skills cover, what stays in the portal

App Store Connect's sidebar groups six growth surfaces under **Growth & Marketing**: In-App Events,
Custom Product Pages, Asset Library, Product Page Optimization, Promo Codes and Game Center. This page
maps each one (plus the adjacent levers Apple files elsewhere: promoted purchases, subscription offers,
win-back offers, featuring nominations, retention messages) against App Store Connect API **spec 4.6.1**
and against the Agent Skill recipes this server ships. Verified 2026-12-20 against the spec and against the
live API (reads on every app, writes only on the SkillsGen test app `6849484973`, cleaned up afterwards).

## The matrix

| Growth surface | API 4.6.1 | Portal-only | Skill(s) in this server |
|---|---|---|---|
| **In-App Events** | 26 ops, full CRUD: event, localizations, screenshots, video clips, asset-library placements (4.6.1) | Event analytics (App Analytics) | `create-app-event` (12-20: edit/delete/placement/video-delivery notes added) |
| **Custom Product Pages** | 27 ops, full CRUD. Create needs the version AND a localization inline (409 otherwise, live). Screenshots, previews, keywords (AppKeyword links), deepLink, show/hide, new version for approved pages, own review item | Per-page analytics (impressions / downloads / conversion, after 5 downloads), Apple Ads placements; PPO tests cannot run on a custom page | `custom-product-pages` (new) |
| **Asset Library** | 41 ops: images, videos, placements, ordering requests, RefData | Nothing significant | `app-asset-library` + the `appstore-connect-mcp upload` CLI (`docs/upload-manifest.md`) |
| **Product Page Optimization** | 33 ops: create test (`POST /v2/appStoreVersionExperiments`), up to 3 treatments, per-locale localizations, icons (from the live build), screenshots / previews / asset-library placements, own review item, start / stop | Results (impressions, conversion, confidence - App Analytics), "Apply Treatment", duration calculator | `product-page-optimization` (new) |
| **Promo Codes** | App promo codes (free copies): **no API at all**. Offer codes for subscriptions and IAPs: full API | Generating app promo codes (100 per version per platform, 28-day validity) | `promo-codes` (new, portal steps labelled) + `create-offer-codes` |
| **Game Center** | 349 ops: achievements, leaderboards, sets, activities, challenges, matchmaking, releases | Player-facing configuration | `setup-game-center` |
| Promoted purchases (IAP / subscription on the product page) | Full CRUD live-verified: create, order (replace list), toggle `enabled`, delete; promotional images | Per-device visibility (`SKProductStorePromotionController`, in-app) | `promoted-purchases` (new) |
| Subscription offers: introductory, promotional, win-back | Full CRUD except introductory offers (no instance GET, PATCH is endDate-only). Promotional offers are a compound create with inline prices | Offer signing and eligibility (StoreKit 2 / your server) | `subscription-offers` (new) + `create-offer-codes` (codes, win-back create) |
| Featuring nomination | 5 ops carrying the complete form (type, description, publish window, device families, locales, supplemental URLs, notes, related apps / events / territories) | Apple's reply (there is none), outcome measurement | `nominate-for-featuring` (new) |
| Retention messages | `retentionMessages` family | Nothing significant | `retention-messaging` |
| Version feature badge (`appStoreVersionPromotions`) | POST only, tied to an experiment treatment | Everything else | mentioned in `promoted-purchases` pitfalls |

## What the research corrected (all spec- or live-checked)

- Product Page Optimization lives under `/v2/appStoreVersionExperiments` (V2); the state enum has no
  paused value, `state` is read-only and the PATCH takes only `name`, `trafficProportion`, `started`. There
  is **no** `appIconAssetTemplates` operation in 4.6.1 - alternate icons must already be compiled into the
  live build. No experiment-metrics operation exists; results are App Analytics only.
- `promotedPurchaseUpdateRequests` does not exist; promoted purchases are updated in place and ride the
  app version's review (`PREPARE_FOR_SUBMISSION` until then).
- No standalone create for `subscriptionPromotionalOfferPrices`: promotional offers are one POST with the
  prices inline in `included`. Introductory offers use `numberOfPeriods` + `duration` (no `numberOfTimeUnits`).
- A custom product page cannot be created empty: `409 ENTITY_ERROR.RELATIONSHIP.REQUIRED` unless the
  version and at least one localization are inline. Its URL attribute is `url`. Up to 70 pages per app
  (Apple doc; older docs said 35). `filter[platform]` is not a filter on the app's custom pages (400, live).
- `nominations_getCollection` requires `filter[state]` (400 without it, live) although the spec marks it
  optional; `appNominationUpdateRequests` does not exist in 4.6.1.
- App promo codes have no API in 4.6.1 (scan of all 1,342 operations). Everything promo-sounding is a
  different family (promoted purchases, promotional offers, version promotions).

## Verification status of the new skills

| Skill | Live-verified 2026-12-20 | Spec / Apple doc only |
|---|---|---|
| `promoted-purchases` | create -> PATCH -> order linkage -> delete on a SkillsGen IAP, state restored | the subscription side, `visibleForAllUsers` semantics |
| `custom-product-pages` | list (200), the empty-create 409, the `filter[platform]` 400 | the inline create body itself (not POSTed), review item flow |
| `product-page-optimization` | all V2 list / linkage routes (200 empty), V1 / V2 instance 404s, `409 PPO_CREATE_ONLY_ALLOWED_WITH_APP_STORE_DISTRIBUTION` on the undistributed test app | create / treatment / localization bodies, `started` semantics |
| `subscription-offers` | price-point lookups shared with `change-subscription-price` | every offer body (SkillsGen has no subscriptions) |
| `nominate-for-featuring` | the collection with `filter[state]` + `filter[relatedApps]`, a DRAFT round-trip | create / update bodies |
| `promo-codes` | - (portal-only by definition) | the limits quoted from Apple's help page |

Every operation name, filter, include and enum quoted in the six skills was checked by
`scripts/audit-recipes.mjs` against the spec (0 findings) and the recipes were validated by
`scripts/build-skills.mjs` before being mirrored into the Rust core and `skills/`.

## Not covered, on purpose

- PPO results, applying a treatment, custom-page analytics, Apple Ads: no API exists - the skills say so
  and stop, instead of guessing.
- Game Center beyond set-up (matchmaking queues / rules / teams, 349 ops): no recipe yet; the catalog and
  `search_apis` cover it.
- Live verification of the subscription-offer bodies needs an app with a subscription group and a
  deletable promotional offer; LanFriends is in review and must not be touched.
