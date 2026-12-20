# What the App Store Connect API cannot create, delete or change

Established 2026-12-14 from two sources that were checked against each other: the operation
catalog (`src/tools.json`, generated from Apple's OpenAPI spec - `apiVersion` 4.6.1, 1,342
operations, 238 resource schemas) and Apple's own documentation (App Store Connect API reference,
App Store Connect Help, Account Help). The user-facing result is the `portal-only-setup` recipe
(MCP prompt + Agent Skill, first in the recipe list) and the "No API for these" section of the
server instructions.

## 1. How "cannot" was decided

| Check | Meaning |
|---|---|
| Resource in the catalog with no `*_createInstance` | cannot be created through the API (objective) |
| Zero operations whose name or path contains the term | not in Apple's spec, so no official API (objective) |
| Apple's API reference has no page for it | confirms the catalog is not missing anything (checked for `POST /v1/apps` and App Privacy) |
| Web location and required role | taken from Apple's Help pages (section 6) |

No request body in the catalog contains `taxCategory`, `sharedSecret`, `apiKey`,
`apns`, `appGroup`, `iCloudContainer`, `associatedDomains`, `servicesId` or `websitePush`. (`retention`
left this list with API 4.6.1 - see section 5.)

## 2. No API at all - App Store Connect web or the developer portal

| Resource / action | Where (role) | What the API can do afterwards |
|---|---|---|
| Create, delete or transfer an App record; add a platform | App Store Connect → Apps → + → New App (Account Holder, App Manager, Admin); App Information → Additional Information → Transfer App (Account Holder) | `apps_getCollection` (`filter[bundleId]`, `filter[name]`, `filter[sku]`), `apps_getInstance`, `apps_updateInstance` |
| App Groups | Certificates, Identifiers & Profiles → Identifiers → + → App Groups (Account Holder, Admin) | switch the `APP_GROUPS` capability on |
| iCloud Containers | Identifiers → + → iCloud Containers | switch the `ICLOUD` capability on |
| Services IDs (Sign in with Apple for web, Maps, WeatherKit, Media) | Identifiers → + → Services IDs | nothing |
| Website Push IDs | Identifiers (portal UI; not in Apple's help index) | nothing |
| Lists on an App ID's App Services tab: Associated Domains, App Groups, iCloud Containers, Merchant IDs, Pass Type IDs, Sign in with Apple grouping | Identifiers → App ID → App Services tab | capability on; `merchantIds` and `passTypeIds` themselves CAN be created |
| App Store Connect API key (Team / Individual), In-App Purchase key (App Store Server API), shared secret | Users and Access → Integrations | nothing - and an Individual key cannot call the Provisioning endpoints, sales and finance, or notaryTool |
| APNs keys (.p8), DeviceCheck / App Attest keys, Sign in with Apple keys, Maps / Media / ClassKit keys | developer portal → Keys → + | nothing |
| Agreements (Paid Apps Agreement), banking information, tax forms, the app's tax category | App Store Connect → Business → Agreements / Banking / Tax (Account Holder) | nothing |
| App Privacy | Apps → app → App Privacy (Account Holder, Admin, App Manager) | nothing (Apple's API reference has no App Privacy page) |
| App Review messages: reply, resolve, appeal | Apps → app → App Review → Resolve (Account Holder, Admin, App Manager) | `reviewSubmissions_*` and `appStoreReviewDetails_*` only - no review messages |
| Sandbox Apple Account creation | Users and Access → Sandbox → Testers | `sandboxTestersV2_getCollection`, `sandboxTestersV2_updateInstance`, clear purchase history - no create |
| Developer ID Installer, cloud-managed (Xcode), WatchKit / VoIP services and MDM vendor signing certificates | developer portal → Certificates | only the 18 `certificateType` values of section 4 |
| Developer ID and DriverKit provisioning profiles | developer portal → Profiles | only the 14 `profileType` values of section 4 |
| Xcode Cloud product (`ciProduct`), connected repositories (`scmProviders`, `scmRepositories`) | Xcode Cloud enabled in Xcode, or App Store Connect → Xcode Cloud | list / delete the product, create workflows and build runs, read repositories |

Two facts behind the first row: the catalog has no `apps_createInstance` and no
`apps_deleteInstance`, and Apple's "Apps" reference page lists only "Getting and modifying app
information" (the page `post-v1-apps` does not exist). Every chain that needs a new app starts in
App Store Connect.

## 3. In the catalog but not creatable - Apple creates them

`builds`, `preReleaseVersions`, `appInfos`, `ageRatingDeclarations`, `betaAppReviewDetail`,
`betaLicenseAgreement`, `buildBetaDetail`, `appClips`, `customerReviews`, beta crash and feedback
submissions, analytics reports, alternative distribution package versions / variants / deltas,
background asset releases, `gameCenterEnabledVersions`, `appTags`,
`territoryAvailabilities`, `subscriptionGracePeriod` (update only), `users` (invitations create
them), `actors` and the Xcode Cloud artifacts / issues / test results. They appear when the build
or the app arrives; the API reads or updates them (beta feedback submissions can also be
deleted). `gameCenterDetails`, `backgroundAssets` and `backgroundAssetVersions` DO have create
operations - they are not in this list.

Enumerations such as territories, categories, price points, languages and the Xcode / macOS
versions are listed, never created.

## 4. Type limits

`certificates_createInstance` accepts exactly these `certificateType` values: IOS_DEVELOPMENT,
IOS_DISTRIBUTION, MAC_APP_DISTRIBUTION, MAC_INSTALLER_DISTRIBUTION, MAC_APP_DEVELOPMENT,
DEVELOPMENT, DISTRIBUTION, DEVELOPER_ID_APPLICATION, DEVELOPER_ID_APPLICATION_G2,
DEVELOPER_ID_KEXT, DEVELOPER_ID_KEXT_G2, PASS_TYPE_ID, PASS_TYPE_ID_WITH_NFC, APPLE_PAY,
APPLE_PAY_MERCHANT_IDENTITY, APPLE_PAY_PSP_IDENTITY, APPLE_PAY_RSA, IDENTITY_ACCESS.

`profiles_createInstance` accepts exactly these `profileType` values: IOS_APP_DEVELOPMENT,
IOS_APP_STORE, IOS_APP_ADHOC, IOS_APP_INHOUSE, MAC_APP_DEVELOPMENT, MAC_APP_STORE, MAC_APP_DIRECT,
TVOS_APP_DEVELOPMENT, TVOS_APP_STORE, TVOS_APP_ADHOC, TVOS_APP_INHOUSE,
MAC_CATALYST_APP_DEVELOPMENT, MAC_CATALYST_APP_STORE, MAC_CATALYST_APP_DIRECT.

## 5. Can be created - do not send users to the portal

`routingAppCoverages`, `nominations`, `alternativeDistributionKeys` / `Packages`,
`appCustomProductPages` (with search keywords), `endUserLicenseAgreements`, `merchantIds`,
`passTypeIds`, `bundleIds`, `bundleIdCapabilities`, `certificates`, `devices`, `profiles`,
`userInvitations`, `webhooks`, `marketplaceSearchDetails`, `appEvents`, `appStoreReviewAttachments`,
`inAppPurchasesV2`, `subscriptions`, `winBackOffers`, offer and promotional codes, app and
subscription prices, availability, pre-orders, phased releases, App Store versions and localizations,
review submissions, and since API 4.6.1: App Asset Library images / videos / placements, retention
messages (`retentionMessages` → `retentionMessageVersions` → `retentionMessageLocalizations`,
attached with `subscriptions_retentionMessage_updateToOneRelationship`, submitted as a
`reviewSubmissionItems` entry with `retentionMessageVersion`) and retention offers, product
metadata versions (`subscriptionVersions` / `inAppPurchaseVersions` / `subscriptionGroupVersions`
with the V2 localization and image families), subscription price tiers / equalizations / change
previews.

## 6. Sources

- App Store Connect API reference (data JSON under `developer.apple.com/tutorials/data/documentation/appstoreconnectapi/`):
  index; `apps` (no create topic); `post-v1-apps` (does not exist); `app-privacy-details` (does not exist);
  `sandbox-testers` ("Lookup and Modification: List; Modify; Clear purchase history");
  `users` ("List; Read; Modify; Remove" - no create); `creating-api-keys-for-app-store-connect-api`
  (article: keys are downloaded from App Store Connect; Individual keys cannot use Provisioning,
  sales and finance, notaryTool); `revoking-api-keys`.
- App Store Connect Help (`developer.apple.com/help/app-store-connect/`): `create-an-app-record/add-a-new-app`,
  `create-an-app-record/add-platforms`, `transfer-an-app/initiate-an-app-transfer`,
  `manage-app-information/manage-app-privacy`, `manage-app-information/set-a-tax-category`,
  `manage-agreements/sign-and-update-agreements`, `manage-banking-information/enter-banking-information`,
  `manage-tax-information/provide-tax-information`, `test-in-app-purchases/create-a-sandbox-apple-account`,
  `configure-in-app-purchase-settings/generate-a-shared-secret-to-verify-receipts`,
  `configure-in-app-purchase-settings/generate-keys-for-in-app-purchases`,
  `manage-subscriptions/configure-retention-messages`,
  `manage-submissions-to-app-review/reply-to-app-review-messages`.
- Account Help (`developer.apple.com/help/account/`): `identifiers/register-an-app-group`,
  `identifiers/create-an-icloud-container`, `identifiers/register-a-services-id`,
  `identifiers/enable-app-services`, `keys/create-a-private-key`,
  `capabilities/communicate-with-apns-using-authentication-tokens`,
  `capabilities/create-a-devicecheck-private-key`, `capabilities/create-a-sign-in-with-apple-private-key`,
  `certificates/cloud-managed-certificates`, `certificates/create-developer-id-certificates`,
  `provisioning-profiles/create-a-driverkit-development-provisioning-profile`.

## 7. Not verified

- Website Push IDs: the location is the portal's Identifiers section, but Apple's help index has no
  page for it.
- Deleting an App record: the API side is certain (no delete operation); Apple's help index has no
  dedicated page, so no click path is given in the recipe.
- Whether a missing Paid Apps Agreement produces a specific API error for paid products - the
  recipe only says where the agreement is fixed.
- Anything Apple adds after API version 4.6.1 (2026-11-19) has no catalog entry yet.

## 8. Re-running the audit

Three read-only checks over `src/tools.json`, no API call needed:

1. For every key of `resourceSchemas` (PascalCase) build the camelCase plural and test whether
   `<plural>_createInstance` exists; list the ones without.
2. Count operations whose name or path contains the term (`privacy`, `apns`, `appgroup`, `tax`,
   `sharedsecret`, `apikey`, `servicesid`, `websitepush`, `transfer`). `retention` left this list with
   API 4.6.1 (34 operations) - a term only belongs here while it has zero hits.
3. Search `bodySchemas` for the attribute names you intend to send.

If a resource fails all three, it is web-only: say so and name the place from the table above
instead of trying request variants.
