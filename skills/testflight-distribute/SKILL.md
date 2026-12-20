---
name: testflight-distribute
description: "Use when the user wants to distribute, push, or share a build with testers, create or manage beta groups, enable public link, set up export compliance, or submit a build for external TestFlight beta review."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Distribute a build to testers via TestFlight

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id.
- `build_id` (required): Processed (VALID) build id, from find-latest-build or upload-build.
- `external` (optional): true for external testers (requires export compliance + beta review); false/omitted for internal group (App Store Connect users only, up to 100).

## Steps

1. Read the build's TestFlight state first: `builds_buildBetaDetail_getToOneRelated` (path id=<build_id>) -> attributes.internalBuildState / externalBuildState. Values seen live: MISSING_EXPORT_COMPLIANCE -> READY_FOR_BETA_TESTING (internal) / READY_FOR_BETA_SUBMISSION (external) once compliance is set.
2. Group: `betaGroups_getCollection` with filter[app]=<app_id>. If missing, `betaGroups_createInstance` with attributes { name, isInternalGroup: !external, hasAccessToAllBuilds, feedbackEnabled: true } and relationships.app. Live-verified: an internal group with hasAccessToAllBuilds=true gets every build automatically - explicitly adding a build answers 422 'Builds cannot be assigned to this internal group'; set hasAccessToAllBuilds=false if you want to add builds one by one.
3. External only - export compliance: `builds_appEncryptionDeclaration_getToOneRelated` to check. If none, list reusable ones with `appEncryptionDeclarations_getCollection` (filter[app], filter[platform]) or `appEncryptionDeclarations_createInstance` with attributes { containsProprietaryCryptography: true, containsThirdPartyCryptography: false, availableOnFrenchStore: true, appDescription } and relationships.app (live rule: proprietary=true OR thirdParty+ frenchStore=true, else 409). Then link it. Spec-4.6.1 note: the build-side `builds_appEncryptionDeclaration_updateToOneRelationship` (PATCH /v1/builds/{id}/relationships/appEncryptionDeclaration, { data: { type: 'appEncryptionDeclarations', id } }) is the non-deprecated op - try it first. Live-verified fallback: it returns 204 but may NOT change buildBetaDetail; the declaration-side `appEncryptionDeclarations_builds_createToManyRelationship` (path id=<declaration id>, _body { data: [{ type: 'builds', id: '<build_id>' }] }; marked deprecated in the spec but still live) flips both internal/external states within seconds. Use it when the build-side PATCH leaves the states unchanged.
4. External only - beta metadata: `apps_betaAppLocalizations_getToManyRelated` (an en-US localization usually exists with null fields) -> `betaAppLocalizations_updateInstance`; if the collection is EMPTY (new app), `betaAppLocalizations_createInstance` with attributes { locale: 'en-US', description, feedbackEmail } and relationships.app, then PATCH as above with attributes.description (feedbackEmail, marketingUrl, privacyPolicyUrl optional); `builds_betaBuildLocalizations_getToManyRelated` -> `betaBuildLocalizations_updateInstance` with attributes.whatsNew. Live rule: without the beta app description the review submission answers 422 MISSING_BETA_APP_DESCRIPTION.
5. External only - attach and submit: `betaGroups_builds_createToManyRelationship` (path id=groupId, _body { data: [{ type: 'builds', id: '<build_id>' }] }) works only once externalBuildState is READY_FOR_BETA_SUBMISSION (before compliance: 422 'Build is not in an externally assignable state'). Then `betaAppReviewSubmissions_createInstance` with relationships.build. Poll `builds_betaAppReviewSubmission_getToOneRelated` -> attributes.betaReviewState.
6. Add testers (see manage-beta-testers), verify with `betaGroups_builds_getToManyRelated`.

## Pitfalls

- External beta review needs a RELEASE (non-beta) Xcode/SDK build: live answer 422 BUILD_SDK_NOT_ALLOWED_FOR_EXTERNAL_TESTING 'Unsupported SDK or Xcode version' for a beta SDK build, while internal testing is fine. Internal groups: testers must already be App Store Connect users with access to the app - other emails answer 409 'Tester(s) cannot be assigned'.
- The declaration->builds direction has no read op in the spec (only the link POST), and live GET /v1/appEncryptionDeclarations/{id}/builds answers 403 - read the link from the build side (`builds_appEncryptionDeclaration_getToOneRelated`) and trust buildBetaDetail as the source of truth.
- Read `builds_buildBetaDetail_getToOneRelated` after every step; it is the authoritative state machine for TestFlight.
