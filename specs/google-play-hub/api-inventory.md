# Google Play API inventory (machine-generated)

Generated 2026-12-02 from the official Discovery documents and the REST reference. Do not edit by hand -
regenerate with `scripts/gplay-inventory.py` (see tasks.md). Method names are the Discovery `flatName`s;
MCP operation ids use the same `resource_path_method` convention with dots turned into underscores
(`edits.tracks.update` -> `edits_tracks_update`), mirroring the App Store Connect catalog.

## androidpublisher v3 - Google Play Developer API (149 methods, revision `20261203`)

Endpoint `https://androidpublisher.googleapis.com/`  -  scope `androidpublisher` (the same scope also authorizes
gamesConfiguration and playcustomapp). This is the core of the product: publishing, monetization, orders,
purchases, reviews, permissions, recovery, app signing, hosted-app-store.

| Resource group | Methods |
|---|---|
| `applications` | 5 |
| `apprecovery` | 5 |
| `appsigning` | 2 |
| `appstoreappsreview` | 6 |
| `appstorecatalog` | 2 |
| `edits` | 37 |
| `externaltransactions` | 3 |
| `generatedapks` | 2 |
| `grants` | 3 |
| `inappproducts` | 9 |
| `internalappsharingartifacts` | 2 |
| `monetization` | 42 |
| `orders` | 4 |
| `purchases` | 16 |
| `reviews` | 3 |
| `systemapks` | 4 |
| `users` | 4 |

<details><summary>Full method list</summary>

| Resource | Method | HTTP | Path |
|---|---|---|---|
| `applications` | `dataSafety` | POST | `androidpublisher/v3/applications/{packageName}/dataSafety` |
| `applications.deviceTierConfigs` | `create` | POST | `androidpublisher/v3/applications/{packageName}/deviceTierConfigs` |
| `applications.deviceTierConfigs` | `get` | GET | `androidpublisher/v3/applications/{packageName}/deviceTierConfigs/{deviceTierConfigId}` |
| `applications.deviceTierConfigs` | `list` | GET | `androidpublisher/v3/applications/{packageName}/deviceTierConfigs` |
| `applications.tracks.releases` | `list` | GET | `androidpublisher/v3/{+parent}/releases` |
| `apprecovery` | `addTargeting` | POST | `androidpublisher/v3/applications/{packageName}/appRecoveries/{appRecoveryId}:addTargeting` |
| `apprecovery` | `cancel` | POST | `androidpublisher/v3/applications/{packageName}/appRecoveries/{appRecoveryId}:cancel` |
| `apprecovery` | `create` | POST | `androidpublisher/v3/applications/{packageName}/appRecoveries` |
| `apprecovery` | `deploy` | POST | `androidpublisher/v3/applications/{packageName}/appRecoveries/{appRecoveryId}:deploy` |
| `apprecovery` | `list` | GET | `androidpublisher/v3/applications/{packageName}/appRecoveries` |
| `appsigning` | `enrollApp` | POST | `androidpublisher/v3/applications/{name}/appSigning:enrollApp` |
| `appsigning` | `rotateAppSigningKey` | POST | `androidpublisher/v3/applications/{name}/appSigning:rotateAppSigningKey` |
| `appstoreappsreview` | `createappstorehostedapp` | POST | `androidpublisher/v3/appstore/{appStorePackageName}/apps:create` |
| `appstoreappsreview` | `updateappstorehostedapp` | POST | `androidpublisher/v3/appstore/{appStorePackageName}/apps:update` |
| `appstoreappsreview` | `updateappstorehostedapppublishstatus` | POST | `androidpublisher/v3/appstore/{appStorePackageName}/apps/{packageName}:updateAppStoreHostedAppPublishStatus` |
| `appstoreappsreview` | `uploadapk` | POST | `androidpublisher/v3/appstore/{appStorePackageName}/apps/{packageName}/apks:upload` |
| `appstoreappsreview` | `uploadappstoreapppolicydeclarationfile` | POST | `androidpublisher/v3/appstore/{appStorePackageName}/apps/{packageName}/policyDeclarationFiles:upload` |
| `appstoreappsreview` | `uploadimage` | POST | `androidpublisher/v3/appstore/{appStorePackageName}/apps/{packageName}/images:upload` |
| `appstorecatalog.recentappviews` | `get` | GET | `androidpublisher/v3/appstorecatalog/{appStorePackageName}/recentAppViews/{playAppPackageName}` |
| `appstorecatalog.recentupdateevents` | `list` | GET | `androidpublisher/v3/appstorecatalog/{appStorePackageName}/recentUpdateEvents` |
| `edits` | `commit` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}:commit` |
| `edits` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/edits/{editId}` |
| `edits` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}` |
| `edits` | `insert` | POST | `androidpublisher/v3/applications/{packageName}/edits` |
| `edits` | `validate` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}:validate` |
| `edits.apks` | `addexternallyhosted` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks/externallyHosted` |
| `edits.apks` | `list` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks` |
| `edits.apks` | `upload` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks` |
| `edits.bundles` | `list` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/bundles` |
| `edits.bundles` | `upload` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/bundles` |
| `edits.countryavailability` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/countryAvailability/{track}` |
| `edits.deobfuscationfiles` | `upload` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks/{apkVersionCode}/deobfuscationFiles/{deobfuscationFileType}` |
| `edits.details` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/details` |
| `edits.details` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/edits/{editId}/details` |
| `edits.details` | `update` | PUT | `androidpublisher/v3/applications/{packageName}/edits/{editId}/details` |
| `edits.expansionfiles` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks/{apkVersionCode}/expansionFiles/{expansionFileType}` |
| `edits.expansionfiles` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks/{apkVersionCode}/expansionFiles/{expansionFileType}` |
| `edits.expansionfiles` | `update` | PUT | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks/{apkVersionCode}/expansionFiles/{expansionFileType}` |
| `edits.expansionfiles` | `upload` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/apks/{apkVersionCode}/expansionFiles/{expansionFileType}` |
| `edits.images` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}/{imageType}/{imageId}` |
| `edits.images` | `deleteall` | DELETE | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}/{imageType}` |
| `edits.images` | `list` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}/{imageType}` |
| `edits.images` | `upload` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}/{imageType}` |
| `edits.listings` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}` |
| `edits.listings` | `deleteall` | DELETE | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings` |
| `edits.listings` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}` |
| `edits.listings` | `list` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings` |
| `edits.listings` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}` |
| `edits.listings` | `update` | PUT | `androidpublisher/v3/applications/{packageName}/edits/{editId}/listings/{language}` |
| `edits.testers` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/testers/{track}` |
| `edits.testers` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/edits/{editId}/testers/{track}` |
| `edits.testers` | `update` | PUT | `androidpublisher/v3/applications/{packageName}/edits/{editId}/testers/{track}` |
| `edits.tracks` | `create` | POST | `androidpublisher/v3/applications/{packageName}/edits/{editId}/tracks` |
| `edits.tracks` | `get` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/tracks/{track}` |
| `edits.tracks` | `list` | GET | `androidpublisher/v3/applications/{packageName}/edits/{editId}/tracks` |
| `edits.tracks` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/edits/{editId}/tracks/{track}` |
| `edits.tracks` | `update` | PUT | `androidpublisher/v3/applications/{packageName}/edits/{editId}/tracks/{track}` |
| `externaltransactions` | `createexternaltransaction` | POST | `androidpublisher/v3/{+parent}/externalTransactions` |
| `externaltransactions` | `getexternaltransaction` | GET | `androidpublisher/v3/{+name}` |
| `externaltransactions` | `refundexternaltransaction` | POST | `androidpublisher/v3/{+name}:refund` |
| `generatedapks` | `download` | GET | `androidpublisher/v3/applications/{packageName}/generatedApks/{versionCode}/downloads/{downloadId}:download` |
| `generatedapks` | `list` | GET | `androidpublisher/v3/applications/{packageName}/generatedApks/{versionCode}` |
| `grants` | `create` | POST | `androidpublisher/v3/{+parent}/grants` |
| `grants` | `delete` | DELETE | `androidpublisher/v3/{+name}` |
| `grants` | `patch` | PATCH | `androidpublisher/v3/{+name}` |
| `inappproducts` | `batchDelete` | POST | `androidpublisher/v3/applications/{packageName}/inappproducts:batchDelete` |
| `inappproducts` | `batchGet` | GET | `androidpublisher/v3/applications/{packageName}/inappproducts:batchGet` |
| `inappproducts` | `batchUpdate` | POST | `androidpublisher/v3/applications/{packageName}/inappproducts:batchUpdate` |
| `inappproducts` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/inappproducts/{sku}` |
| `inappproducts` | `get` | GET | `androidpublisher/v3/applications/{packageName}/inappproducts/{sku}` |
| `inappproducts` | `insert` | POST | `androidpublisher/v3/applications/{packageName}/inappproducts` |
| `inappproducts` | `list` | GET | `androidpublisher/v3/applications/{packageName}/inappproducts` |
| `inappproducts` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/inappproducts/{sku}` |
| `inappproducts` | `update` | PUT | `androidpublisher/v3/applications/{packageName}/inappproducts/{sku}` |
| `internalappsharingartifacts` | `uploadapk` | POST | `androidpublisher/v3/applications/internalappsharing/{packageName}/artifacts/apk` |
| `internalappsharingartifacts` | `uploadbundle` | POST | `androidpublisher/v3/applications/internalappsharing/{packageName}/artifacts/bundle` |
| `monetization` | `convertRegionPrices` | POST | `androidpublisher/v3/applications/{packageName}/pricing:convertRegionPrices` |
| `monetization.onetimeproducts` | `batchDelete` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts:batchDelete` |
| `monetization.onetimeproducts` | `batchGet` | GET | `androidpublisher/v3/applications/{packageName}/oneTimeProducts:batchGet` |
| `monetization.onetimeproducts` | `batchUpdate` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts:batchUpdate` |
| `monetization.onetimeproducts` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}` |
| `monetization.onetimeproducts` | `get` | GET | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}` |
| `monetization.onetimeproducts` | `list` | GET | `androidpublisher/v3/applications/{packageName}/oneTimeProducts` |
| `monetization.onetimeproducts` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/onetimeproducts/{productId}` |
| `monetization.onetimeproducts.purchaseOptions` | `batchDelete` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions:batchDelete` |
| `monetization.onetimeproducts.purchaseOptions` | `batchUpdateStates` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions:batchUpdateStates` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `activate` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers/{offerId}:activate` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `batchDelete` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers:batchDelete` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `batchGet` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers:batchGet` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `batchUpdate` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers:batchUpdate` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `batchUpdateStates` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers:batchUpdateStates` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `cancel` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers/{offerId}:cancel` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `deactivate` | POST | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers/{offerId}:deactivate` |
| `monetization.onetimeproducts.purchaseOptions.offers` | `list` | GET | `androidpublisher/v3/applications/{packageName}/oneTimeProducts/{productId}/purchaseOptions/{purchaseOptionId}/offers` |
| `monetization.subscriptions` | `archive` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}:archive` |
| `monetization.subscriptions` | `batchGet` | GET | `androidpublisher/v3/applications/{packageName}/subscriptions:batchGet` |
| `monetization.subscriptions` | `batchUpdate` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions:batchUpdate` |
| `monetization.subscriptions` | `create` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions` |
| `monetization.subscriptions` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}` |
| `monetization.subscriptions` | `get` | GET | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}` |
| `monetization.subscriptions` | `list` | GET | `androidpublisher/v3/applications/{packageName}/subscriptions` |
| `monetization.subscriptions` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}` |
| `monetization.subscriptions.basePlans` | `activate` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}:activate` |
| `monetization.subscriptions.basePlans` | `batchMigratePrices` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans:batchMigratePrices` |
| `monetization.subscriptions.basePlans` | `batchUpdateStates` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans:batchUpdateStates` |
| `monetization.subscriptions.basePlans` | `deactivate` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}:deactivate` |
| `monetization.subscriptions.basePlans` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}` |
| `monetization.subscriptions.basePlans` | `migratePrices` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}:migratePrices` |
| `monetization.subscriptions.basePlans.offers` | `activate` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers/{offerId}:activate` |
| `monetization.subscriptions.basePlans.offers` | `batchGet` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers:batchGet` |
| `monetization.subscriptions.basePlans.offers` | `batchUpdate` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers:batchUpdate` |
| `monetization.subscriptions.basePlans.offers` | `batchUpdateStates` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers:batchUpdateStates` |
| `monetization.subscriptions.basePlans.offers` | `create` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers` |
| `monetization.subscriptions.basePlans.offers` | `deactivate` | POST | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers/{offerId}:deactivate` |
| `monetization.subscriptions.basePlans.offers` | `delete` | DELETE | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers/{offerId}` |
| `monetization.subscriptions.basePlans.offers` | `get` | GET | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers/{offerId}` |
| `monetization.subscriptions.basePlans.offers` | `list` | GET | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers` |
| `monetization.subscriptions.basePlans.offers` | `patch` | PATCH | `androidpublisher/v3/applications/{packageName}/subscriptions/{productId}/basePlans/{basePlanId}/offers/{offerId}` |
| `orders` | `batchget` | GET | `androidpublisher/v3/applications/{packageName}/orders:batchGet` |
| `orders` | `get` | GET | `androidpublisher/v3/applications/{packageName}/orders/{orderId}` |
| `orders` | `refund` | POST | `androidpublisher/v3/applications/{packageName}/orders/{orderId}:refund` |
| `orders` | `reviewrefund` | POST | `androidpublisher/v3/applications/{packageName}/orders/{orderId}:reviewrefund` |
| `purchases.products` | `acknowledge` | POST | `androidpublisher/v3/applications/{packageName}/purchases/products/{productId}/tokens/{token}:acknowledge` |
| `purchases.products` | `consume` | POST | `androidpublisher/v3/applications/{packageName}/purchases/products/{productId}/tokens/{token}:consume` |
| `purchases.products` | `get` | GET | `androidpublisher/v3/applications/{packageName}/purchases/products/{productId}/tokens/{token}` |
| `purchases.productsv2` | `getproductpurchasev2` | GET | `androidpublisher/v3/applications/{packageName}/purchases/productsv2/tokens/{token}` |
| `purchases.subscriptions` | `acknowledge` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptions/{subscriptionId}/tokens/{token}:acknowledge` |
| `purchases.subscriptions` | `cancel` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptions/{subscriptionId}/tokens/{token}:cancel` |
| `purchases.subscriptions` | `defer` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptions/{subscriptionId}/tokens/{token}:defer` |
| `purchases.subscriptionsv2` | `activateoffertargeting` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{purchaseToken}:activateOfferTargeting` |
| `purchases.subscriptionsv2` | `cancel` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{token}:cancel` |
| `purchases.subscriptionsv2` | `cancelplantransition` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{token}:cancelPlanTransition` |
| `purchases.subscriptionsv2` | `deactivateoffertargeting` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{purchaseToken}:deactivateOfferTargeting` |
| `purchases.subscriptionsv2` | `defer` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{token}:defer` |
| `purchases.subscriptionsv2` | `get` | GET | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{token}` |
| `purchases.subscriptionsv2` | `revoke` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{token}:revoke` |
| `purchases.subscriptionsv2` | `scheduleplantransition` | POST | `androidpublisher/v3/applications/{packageName}/purchases/subscriptionsv2/tokens/{token}:schedulePlanTransition` |
| `purchases.voidedpurchases` | `list` | GET | `androidpublisher/v3/applications/{packageName}/purchases/voidedpurchases` |
| `reviews` | `get` | GET | `androidpublisher/v3/applications/{packageName}/reviews/{reviewId}` |
| `reviews` | `list` | GET | `androidpublisher/v3/applications/{packageName}/reviews` |
| `reviews` | `reply` | POST | `androidpublisher/v3/applications/{packageName}/reviews/{reviewId}:reply` |
| `systemapks.variants` | `create` | POST | `androidpublisher/v3/applications/{packageName}/systemApks/{versionCode}/variants` |
| `systemapks.variants` | `download` | GET | `androidpublisher/v3/applications/{packageName}/systemApks/{versionCode}/variants/{variantId}:download` |
| `systemapks.variants` | `get` | GET | `androidpublisher/v3/applications/{packageName}/systemApks/{versionCode}/variants/{variantId}` |
| `systemapks.variants` | `list` | GET | `androidpublisher/v3/applications/{packageName}/systemApks/{versionCode}/variants` |
| `users` | `create` | POST | `androidpublisher/v3/{+parent}/users` |
| `users` | `delete` | DELETE | `androidpublisher/v3/{+name}` |
| `users` | `list` | GET | `androidpublisher/v3/{+parent}/users` |
| `users` | `patch` | PATCH | `androidpublisher/v3/{+name}` |
</details>

## playdeveloperreporting v1beta1 - Play Developer Reporting API (25 methods)

Endpoint `https://playdeveloperreporting.googleapis.com/`  -  scope `playdeveloperreporting`. Google does not serve a
Discovery document for this API; the list below is the official REST reference
(`/play/developer/reporting/reference/rest`). v1alpha1 mirrors v1beta1 and is not catalogued.

| Resource | Method | HTTP | Path |
|---|---|---|---|
| `anomalies` | `list` | GET | `/v1beta1/{parent=apps/*}/anomalies` |
| `apps` | `fetchReleaseFilterOptions` | GET | `/v1beta1/{name=apps/*}:fetchReleaseFilterOptions` |
| `apps` | `search` | GET | `/v1beta1/apps:search` |
| `vitals.anonrssandswapmemoryusage` | `get` | GET | `/v1beta1/{name=apps/*/anonRssAndSwapMemoryUsageMetricSet}` |
| `vitals.anonrssandswapmemoryusage` | `query` | POST | `/v1beta1/{name=apps/*/anonRssAndSwapMemoryUsageMetricSet}:query` |
| `vitals.anrrate` | `get` | GET | `/v1beta1/{name=apps/*/anrRateMetricSet}` |
| `vitals.anrrate` | `query` | POST | `/v1beta1/{name=apps/*/anrRateMetricSet}:query` |
| `vitals.bitmapmemoryusage` | `get` | GET | `/v1beta1/{name=apps/*/bitmapMemoryUsageMetricSet}` |
| `vitals.bitmapmemoryusage` | `query` | POST | `/v1beta1/{name=apps/*/bitmapMemoryUsageMetricSet}:query` |
| `vitals.crashrate` | `get` | GET | `/v1beta1/{name=apps/*/crashRateMetricSet}` |
| `vitals.crashrate` | `query` | POST | `/v1beta1/{name=apps/*/crashRateMetricSet}:query` |
| `vitals.errors.counts` | `get` | GET | `/v1beta1/{name=apps/*/errorCountMetricSet}` |
| `vitals.errors.counts` | `query` | POST | `/v1beta1/{name=apps/*/errorCountMetricSet}:query` |
| `vitals.errors.issues` | `search` | GET | `/v1beta1/{parent=apps/*}/errorIssues:search` |
| `vitals.errors.reports` | `search` | GET | `/v1beta1/{parent=apps/*}/errorReports:search` |
| `vitals.excessivewakeuprate` | `get` | GET | `/v1beta1/{name=apps/*/excessiveWakeupRateMetricSet}` |
| `vitals.excessivewakeuprate` | `query` | POST | `/v1beta1/{name=apps/*/excessiveWakeupRateMetricSet}:query` |
| `vitals.lmkrate` | `get` | GET | `/v1beta1/{name=apps/*/lmkRateMetricSet}` |
| `vitals.lmkrate` | `query` | POST | `/v1beta1/{name=apps/*/lmkRateMetricSet}:query` |
| `vitals.slowrenderingrate` | `get` | GET | `/v1beta1/{name=apps/*/slowRenderingRateMetricSet}` |
| `vitals.slowrenderingrate` | `query` | POST | `/v1beta1/{name=apps/*/slowRenderingRateMetricSet}:query` |
| `vitals.slowstartrate` | `get` | GET | `/v1beta1/{name=apps/*/slowStartRateMetricSet}` |
| `vitals.slowstartrate` | `query` | POST | `/v1beta1/{name=apps/*/slowStartRateMetricSet}:query` |
| `vitals.stuckbackgroundwakelockrate` | `get` | GET | `/v1beta1/{name=apps/*/stuckBackgroundWakelockRateMetricSet}` |
| `vitals.stuckbackgroundwakelockrate` | `query` | POST | `/v1beta1/{name=apps/*/stuckBackgroundWakelockRateMetricSet}:query` |

## gamesConfiguration v1configuration - Play Games Services Configuration (10 methods)

Endpoint `https://gamesconfiguration.googleapis.com/`  -  scope `androidpublisher`  -  status in this project: **Phase C**

| Resource | Method | HTTP | Path |
|---|---|---|---|
| `achievementConfigurations` | `delete` | DELETE | `games/v1configuration/achievements/{achievementId}` |
| `achievementConfigurations` | `get` | GET | `games/v1configuration/achievements/{achievementId}` |
| `achievementConfigurations` | `insert` | POST | `games/v1configuration/applications/{applicationId}/achievements` |
| `achievementConfigurations` | `list` | GET | `games/v1configuration/applications/{applicationId}/achievements` |
| `achievementConfigurations` | `update` | PUT | `games/v1configuration/achievements/{achievementId}` |
| `leaderboardConfigurations` | `delete` | DELETE | `games/v1configuration/leaderboards/{leaderboardId}` |
| `leaderboardConfigurations` | `get` | GET | `games/v1configuration/leaderboards/{leaderboardId}` |
| `leaderboardConfigurations` | `insert` | POST | `games/v1configuration/applications/{applicationId}/leaderboards` |
| `leaderboardConfigurations` | `list` | GET | `games/v1configuration/applications/{applicationId}/leaderboards` |
| `leaderboardConfigurations` | `update` | PUT | `games/v1configuration/leaderboards/{leaderboardId}` |

## gamesManagement v1management - Play Games Services Management (18 methods)

Endpoint `https://gamesmanagement.googleapis.com/`  -  scope `games`  -  status in this project: **Phase C**

| Resource | Method | HTTP | Path |
|---|---|---|---|
| `achievements` | `reset` | POST | `games/v1management/achievements/{achievementId}/reset` |
| `achievements` | `resetAll` | POST | `games/v1management/achievements/reset` |
| `achievements` | `resetAllForAllPlayers` | POST | `games/v1management/achievements/resetAllForAllPlayers` |
| `achievements` | `resetForAllPlayers` | POST | `games/v1management/achievements/{achievementId}/resetForAllPlayers` |
| `achievements` | `resetMultipleForAllPlayers` | POST | `games/v1management/achievements/resetMultipleForAllPlayers` |
| `applications` | `listHidden` | GET | `games/v1management/applications/{applicationId}/players/hidden` |
| `events` | `reset` | POST | `games/v1management/events/{eventId}/reset` |
| `events` | `resetAll` | POST | `games/v1management/events/reset` |
| `events` | `resetAllForAllPlayers` | POST | `games/v1management/events/resetAllForAllPlayers` |
| `events` | `resetForAllPlayers` | POST | `games/v1management/events/{eventId}/resetForAllPlayers` |
| `events` | `resetMultipleForAllPlayers` | POST | `games/v1management/events/resetMultipleForAllPlayers` |
| `players` | `hide` | POST | `games/v1management/applications/{applicationId}/players/hidden/{playerId}` |
| `players` | `unhide` | DELETE | `games/v1management/applications/{applicationId}/players/hidden/{playerId}` |
| `scores` | `reset` | POST | `games/v1management/leaderboards/{leaderboardId}/scores/reset` |
| `scores` | `resetAll` | POST | `games/v1management/scores/reset` |
| `scores` | `resetAllForAllPlayers` | POST | `games/v1management/scores/resetAllForAllPlayers` |
| `scores` | `resetForAllPlayers` | POST | `games/v1management/leaderboards/{leaderboardId}/scores/resetForAllPlayers` |
| `scores` | `resetMultipleForAllPlayers` | POST | `games/v1management/scores/resetMultipleForAllPlayers` |

## playcustomapp v1 - Custom App Publishing (managed Google Play) (1 methods)

Endpoint `https://playcustomapp.googleapis.com/`  -  scope `androidpublisher`  -  status in this project: **Phase C, catalog-only**

| Resource | Method | HTTP | Path |
|---|---|---|---|
| `accounts.customApps` | `create` | POST | `playcustomapp/v1/accounts/{account}/customApps` |

## playintegrity v1 - Play Integrity (3 methods)

Endpoint `https://playintegrity.googleapis.com/`  -  scope `playintegrity`  -  status in this project: **Phase C**

| Resource | Method | HTTP | Path |
|---|---|---|---|
| `deviceRecall` | `write` | POST | `v1/{+packageName}/deviceRecall:write` |
| `v1` | `decodeIntegrityToken` | POST | `v1/{+packageName}:decodeIntegrityToken` |
| `v1` | `decodePcIntegrityToken` | POST | `v1/{+packageName}:decodePcIntegrityToken` |

## androidenterprise v1 - Google Play EMM API (77 methods) - OUT OF SCOPE

Scope `androidenterprise`. Only usable by an EMM vendor inside a managed-Google-Play enterprise (enterprise
signup, DPC tokens, device policies). Different customer, different auth model; excluded. Listed for completeness:

Resource groups: `devices` (6), `enrollmentTokens` (1), `enterprises` (15), `entitlements` (4), `grouplicenses` (2), `grouplicenseusers` (1), `installs` (4), `managedconfigurationsfordevice` (4), `managedconfigurationsforuser` (4), `managedconfigurationssettings` (1), `permissions` (1), `products` (7), `serviceaccountkeys` (3), `storelayoutclusters` (5), `storelayoutpages` (5), `users` (9), `webapps` (5)

## Totals

- Methods in scope for this project (androidpublisher + Reporting + gamesConfiguration + gamesManagement + playcustomapp + playintegrity): **206**
- Excluded: androidenterprise (77 methods).

## Console-only capabilities (no public API) - surfaced by the app as deep links, never as tools

| Capability | Where it lives |
|---|---|
| Create an app (new package) | Play Console -> All apps -> Create app |
| Content rating questionnaire (IARC), target audience & content, ads, news, health/AI/financial declarations | Play Console -> App content |
| Privacy policy URL, app access instructions | Play Console -> App content |
| Standard Play App Signing enrolment and key rotation (the API covers self-hosted Cloud KMS keys only) | Play Console -> Integrity -> App signing |
| Store listing experiments (A/B tests) | Play Console -> Store listing -> experiments |
| App pre-registration | Play Console -> Production |
| Managed publishing on/off | Play Console -> Publishing overview |
| Review status of a release in the pipeline | Play Console -> Publishing overview |
| Statistics and earnings reports (downloaded from the `pubsite_prod_rev_*` Cloud Storage bucket, not a Developer API method) | Cloud Storage - phase-2 recipe |
