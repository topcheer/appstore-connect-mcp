---
name: submit-for-review
description: "Use when the user wants to submit, send, or hand off a version to Apple App Review (submit for review, send to review, add to review, ready for review). Chains app -> appStoreVersion -> reviewSubmission -> reviewSubmissionItem -> submitted."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Submit an app version for App Review

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `app_id` (required): App resource id (numeric). Find via apps_getCollection filter[bundleId] if unknown.
- `platform` (optional): IOS | MAC_OS | TV_OS | VISION_OS (default IOS).

## Steps

1. Pick the version to submit: `apps_appStoreVersions_getToManyRelated` with path id=<app_id>, query `filter[platform]`=<platform>, `filter[appStoreState]`=PREPARE_FOR_SUBMISSION,READY_FOR_REVIEW,DEVELOPER_REJECTED,REJECTED and `fields[appStoreVersions]=versionString,appStoreState,build`. PREPARE_FOR_SUBMISSION is the normal submittable state (a new version, or one whose build was replaced after a rejection); a DEVELOPER_REJECTED / REJECTED version is still attached to its rejected submission - use the resubmission pitfall instead of a new submission. Record `versionId` = data[0].id.
2. Reuse an open submission only if it is EMPTY: `reviewSubmissions_getCollection` with `filter[platform]`=<platform>, `filter[app]`=<app_id> and include=items. Only a submission in READY_FOR_REVIEW with no items can take the version item; an UNRESOLVED_ISSUES submission is handled by the resubmission pitfall, never by adding items. Otherwise create a new one in step 3.
3. Create the submission (if needed): `reviewSubmissions_createInstance` with `_body` = { data: { type: 'reviewSubmissions', attributes: { platform: <platform> }, relationships: { app: { data: { type: 'apps', id: '<app_id>' } } } } }. Record `submissionId` = data.id.
4. Attach the version: `reviewSubmissionItems_createInstance` with `_body` = { data: { type: 'reviewSubmissionItems', relationships: { reviewSubmission: { data: { type: 'reviewSubmissions', id: submissionId } }, appStoreVersion: { data: { type: 'appStoreVersions', id: versionId } } } } }. Preconditions the live API enforces here (409 otherwise): a build attached; `copyright` on the version (PATCH `appStoreVersions_updateInstance` attributes.copyright - a first version has none: 409 ENTITY_ERROR.ATTRIBUTE.REQUIRED); an `appStoreReviewDetail` with contact and demo account (`appStoreReviewDetails_createInstance`, see testflight-distribute); privacyPolicyUrl on every appInfoLocalization; age rating and territory age ratings. Verify with `appStoreVersions_getInstance` include=build,appStoreReviewDetail before retrying.
5. Submit: `reviewSubmissions_updateInstance` with path id=submissionId and `_body` = { data: { type: 'reviewSubmissions', id: submissionId, attributes: { submitted: true } } }. Confirm data.attributes.state becomes WAITING_FOR_REVIEW.
6. Report: version string, submission state, and any items with state UNRESOLVED_ISSUES (these block submission until fixed).

## Pitfalls

- Only one review submission per platform can be open at a time; always check step 2 before creating. Live-verified nuance: multiple EMPTY submissions in READY_FOR_REVIEW can coexist (they are created freely), but once submitted the app has one active review - and an empty READY_FOR_REVIEW submission can neither be canceled (canceled=true -> 409 ENTITY_STATE_INVALID) nor deleted, so never create one speculatively.
- Items can only be added while the submission is READY_FOR_REVIEW or UNRESOLVED_ISSUES. Live-verified: adding a version that lacks metadata/build fails with 409 STATE_ERROR.ENTITY_STATE_INVALID 'This resource cannot be reviewed, please check associated errors' - read appStoreVersions_getInstance + appStoreReviewDetail, fix the listed items, then retry the item.
- The version must have a build attached and all required metadata, and App Privacy must already be answered in App Store Connect (web-only - see portal-only-setup); if appStoreState is not submittable, fix metadata first (see update-store-listing) or attach a build (see replace-build-on-version).
- Platform attribute must match the version's platform; MAC_OS vs IOS mismatch is rejected.
- Rejected version (items in UNRESOLVED_ISSUES): do NOT create a new submission - the version item answers 409 ITEM_PART_OF_ANOTHER_SUBMISSION because the rejected submission still holds it. Fix the listed errors, find the submission holding the version (`reviewSubmissions_getCollection` include=items), then `reviewSubmissions_updateInstance` { submitted: true } on that same submission; a 409 'Version is not ready to be submitted yet' right after the fix is transient - retry after 30-60 s. To start from a clean submission instead, cancel the old one with attributes { canceled: true } (not submitted:false), create a new one and re-attach every item (version + IAPs + subscriptions).
- First-time versions: a missing `copyright` blocks step 4 with 409 STATE_ERROR.ENTITY_STATE_INVALID plus associatedErrors ENTITY_ERROR.ATTRIBUTE.REQUIRED "You must provide a value for the attribute 'copyright'" - PATCH the version's copyright first (live-verified 2026-12-20 on app 6849484973). The App Review contact fields (contactFirstName / LastName / Phone / Email) were empty there too; fill them with `appStoreReviewDetails_updateInstance` before submitting.
- Attaching IAPs to a first submission: the item relationship is inAppPurchaseVersion, not inAppPurchase - create it with `inAppPurchaseVersions_createInstance` (relationships.inAppPurchase). If the IAP already has an in-flight version the create answers 409 STATE_ERROR.ALREADY_EXISTS and names it ("There is already an inflight version with id '...' for inAppPurchase ...") - reuse that id (live-verified 2026-12-20: all three SkillsGen consumables already had one).
- Resubmitting a rejected (UNRESOLVED_ISSUES) submission: the rejected item is in state REJECTED and `reviewSubmissions_updateInstance` with submitted=true answers 409 'Version is not ready to be submitted yet, please try again later' until the developer marks the item resolved - `reviewSubmissionItems_updateInstance` with attributes.resolved=true moves it REJECTED -> READY_FOR_REVIEW, after which the same submission submits normally (live-verified 2026-12-21 on Doodra app 6752807478: one PATCH on the version item, then submitted=true; the 7 sibling IAP/subscription items stayed READY_FOR_REVIEW and went along). The same PATCH also accepts attributes.removed=true to take an item out; DELETE on the item answers 'Item was already submitted', and a fresh submission for the still-held version answers ITEM_PART_OF_ANOTHER_SUBMISSION.
