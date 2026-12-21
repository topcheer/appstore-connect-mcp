---
name: age-rating-and-categories
description: "Use when the user wants to set or change the age rating declaration, age rating override, primary/secondary categories, or app info localizations (name, subtitle, privacy policy URL)."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Set age rating, app categories, and app info

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.

## Steps

1. App info: `apps_appInfos_getToManyRelated` with path id=<app_id>; record `appInfoId` and its appInfoLocalizations.
2. Age rating: `appInfos_ageRatingDeclaration_getToOneRelated` with path id=appInfoId - take the declaration id from its data.id (there is no GET-by-id for declarations; live GET /v1/ageRatingDeclarations/{id} answers 403) - then `ageRatingDeclarations_updateInstance` with ALL questionnaire attributes in one PATCH. Live-verified: Apple reports the next missing attribute one at a time (409 ATTRIBUTE.REQUIRED 'gunsOrOtherWeapons', 'ageAssurance', ...), so send the complete set: advertising, ageAssurance, alcoholTobaccoOrDrugUseOrReferences, contests, datingAndRelationships, gambling, gamblingSimulated, gunsOrOtherWeapons, healthOrWellnessTopics, kidsAgeBand, lootBox, medicalOrTreatmentInformation, messagingAndChat, parentalControls, profanityOrCrudeHumor, sexualContentGraphicAndNudity, sexualContentOrNudity, sharedLocation, socialMedia, socialMediaAgeRestricted, horrorOrFearThemes, matureOrSuggestiveThemes, unrestrictedWebAccess, userGeneratedContent, violenceCartoonOrFantasy, violenceRealistic, violenceRealisticProlongedGraphicOrSadistic, ONE of ageRatingOverride | ageRatingOverrideV2, koreaAgeRatingOverride. Booleans take true/false; the string questions take NONE | INFREQUENT_OR_MILD | FREQUENT_OR_INTENSE (some also INFREQUENT | FREQUENT); kidsAgeBand FIVE_AND_UNDER | SIX_TO_EIGHT | NINE_TO_ELEVEN. Override: send EITHER ageRatingOverride (v1: NONE|NINE_PLUS|THIRTEEN_PLUS|SIXTEEN_PLUS|SEVENTEEN_PLUS|UNRATED) OR ageRatingOverrideV2 (NONE|NINE_PLUS|THIRTEEN_PLUS|SIXTEEN_PLUS|EIGHTEEN_PLUS|UNRATED) - never both in one PATCH (live 409 AGE_RATING_OVERRIDE_V1_AND_V2_NOT_ALLOWED); prefer V2. koreaAgeRatingOverride (NONE|ALL|TWELVE_PLUS|FIFTEEN_PLUS|NINETEEN_PLUS) is a separate field.
3. Categories: `appCategories_getCollection` with exists[parent]=false (leaves only) and filter[platforms]=IOS (or MAC_OS | TV_OS | VISION_OS) to find ids, then `appInfos_updateInstance` with path id=appInfoId and relationships { primaryCategory, primarySubcategoryOne, primarySubcategoryTwo, secondaryCategory, secondarySubcategoryOne, secondarySubcategoryTwo } each as { data: { type: 'appCategories', id } } (the type `categories` is rejected).
4. Name / subtitle / privacy policy URL per locale: `appInfoLocalizations_createInstance` (attributes: locale and name are REQUIRED; optional subtitle <=30 chars, privacyPolicyUrl, privacyChoicesUrl, privacyPolicyText; relationships.appInfo) or `appInfoLocalizations_updateInstance` (same attributes minus locale - never send locale on a PATCH).

## Pitfalls

- Categories must be leaf categories (no children) - use exists[parent]=false so the lookup cannot return a parent; data.type is 'appCategories'.
- Age rating answers are required before the first submission of any version; a fresh app may also have no appInfo territoryAgeRatings yet (relationship on appInfo), which the submission check flags.
- Renaming the app (`appInfoLocalizations_updateInstance` attributes.name): only the primary locale (en-US) is checked for name uniqueness and answers 409 ENTITY_ERROR.ATTRIBUTE.INVALID.DUPLICATE.DIFFERENT_ACCOUNT - the other 15 locales accept the same name. So an en-US 409 during a bulk rename is a real duplicate (name taken by another account), not a race between concurrent PATCHes: do not retry it (live-verified 2026-12-21 on Modelora, 16 locales).
