/**
 * recipes.ts - Task knowledge: curated multi-step workflows over the API.
 *
 * The App Store Connect OpenAPI spec ships with zero descriptions, so the
 * operation catalog alone cannot tell a model WHICH calls make up a task
 * like "submit for review" (4 calls, in a fixed order). Recipes fill that
 * gap. They are exposed to clients as MCP prompts (prompts/list,
 * prompts/get) and summarized in the server instructions.
 *
 * Single source of truth: src/recipes.json (mirrored to rust/recipes.json
 * and exported to skills/<id>/SKILL.md by scripts/build-skills.mjs).
 */

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

export interface RecipeArg {
  name: string;
  description: string;
  required: boolean;
}

export interface Recipe {
  id: string;
  title: string;
  /** When to use - shown in prompts/list so the client can pick the right one. */
  description: string;
  args: RecipeArg[];
  steps: string[];
  pitfalls: string[];
}

export interface Knowledge {
  "$comment"?: string;
  synonyms: Record<string, string[]>;
  /** Intent phrases -> operations pinned to the top of search results. */
  phrases?: Record<string, string[]>;
  recipes: Recipe[];
}

const __dirname = dirname(fileURLToPath(import.meta.url));

export function loadKnowledge(): Knowledge {
  const raw = readFileSync(join(__dirname, "recipes.json"), "utf-8");
  return JSON.parse(raw) as Knowledge;
}

/** Substitute {{arg}} placeholders with caller-supplied values. */
export function renderRecipe(recipe: Recipe, args: Record<string, string>): string {
  const values: Record<string, string> = {};
  for (const a of recipe.args) {
    values[a.name] = (args[a.name] ?? `<${a.name}>`).toString();
  }
  const sub = (text: string) => text.replace(/\{\{(\w+)\}\}/g, (_, k) => values[k] ?? `<${k}>`);

  const lines: string[] = [];
  lines.push(`# ${recipe.title}`);
  lines.push("");
  lines.push(
    "Every operation below is called through `call_api` with `name` = the operation name. " +
      "Call `get_tool_details(name)` before the first POST/PATCH of each operation to get the exact " +
      "body schema and attribute enums. Responses are JSON:API: ids come from `data.id` / `data[].id`. " +
      "Operation names and body fields are verified against the API catalog; the step order follows Apple's " +
      "documented workflows - if a step fails with 403/409, re-read the error and adjust rather than retrying blindly."
  );
  lines.push("");
  for (const step of recipe.steps) lines.push(sub(step));
  if (recipe.pitfalls.length) {
    lines.push("");
    lines.push("## Pitfalls");
    for (const p of recipe.pitfalls) lines.push(`- ${sub(p)}`);
  }
  return lines.join("\n");
}

/**
 * Server instructions: injected into the model's context at initialize.
 * Keep it short - it is paid on every conversation - and point at the
 * recipes so the model reaches for the right operation chain.
 */
export function buildInstructions(knowledge: Knowledge, totalOps: number): string {
  const index = knowledge.recipes.map((r) => `- ${r.id}: ${r.description.replace(/^Use when the user wants to /, "")}`).join("\n");
  return [
    "App Store Connect API with " + totalOps + " operations exposed through 4 tools (search_apis, get_tool_details, call_api, list_categories).",
    "",
    "## How to find the right operation",
    "- search_apis is tokenized and ranked; use 1-4 keywords (e.g. 'review submit', 'beta tester', 'price'). Common terms are mapped to API vocabulary (testflight->beta, pricing->pricePoint, promo->offerCode, listing->appStoreVersionLocalization).",
    "- Names follow <resource>_<action>: getCollection / getInstance / createInstance / updateInstance / deleteInstance / <related>_getToManyRelated / <related>_createToManyRelationship. Filtering is done with query params like filter[app], filter[platform], sort=-createdDate, limit, fields[<type>].",
    "- Always call get_tool_details(name) before call_api for POST/PATCH: it returns the exact JSON:API body (data.type, attributes, relationships) and an example body. GETs only need the path params shown in the path.",
    "- Live-verified quirks (run against a real test app): getInstance / getToOneRelated / getToOneRelationship reject `limit` (ILLEGAL); metrics endpoints (*_getMetrics) only accept `limit` together with `groupBy` or `filter`; collections that REQUIRE a filter the spec marks optional - reviewSubmissions (filter[app]), actors (filter[id]), betaAppReviewDetails (filter[app]), betaAppReviewSubmissions/buildBetaDetails (filter[build]), nominations (filter[state]), searchKeywords (filter[locale]), customerReviewSummarizations (filter[platform]); `GET /v1/apps/{id}/appEncryptionDeclarations` and `/v1/bundleIds/{id}/app` do not exist (use appEncryptionDeclarations_getCollection with filter[app]). GET collection on /v1/subscriptions and /v2/inAppPurchases is forbidden live (403) although in the spec - list them via subscriptionGroups_subscriptions_getToManyRelated / apps_inAppPurchasesV2_getToManyRelated. Devices cannot be deleted via the API at all (403: resource 'devices' does not allow DELETE - remove them in developer.apple.com or Xcode); profile, bundleId and certificate deletes work (verified 204 with an Admin key). A 403 'does not allow DELETE' is operation-level (no such endpoint), not a key-role problem. Report endpoints (salesReports, financeReports) return gzip files: pass `_accept` in call_api arguments ('application/a-gzip'; result is {_binary:{base64}} or a file path); perfPowerMetrics needs `_accept`='*/*'.",
    "- Results are JSON:API. Chain ids: data[0].id, data.id, included[]. For collections follow links.next - it carries a `cursor` query param - and read meta.paging.total for the count.",
    "- Apps cannot be created through this API (create the app in App Store Connect first); everything else - IAPs, subscriptions, versions, testers, prices, screenshots - is supported.",
    "",
    "## Task recipes (multi-call workflows)",
    "For these tasks, fetch the recipe first with prompts/get (name = recipe id, pass its arguments) instead of discovering the chain by searching:",
    index,
    "",
    "Destructive calls (deleteInstance, replace/delete relationships, submitted=true) require explicit user confirmation of the target id.",
    "",
    "## Live-verified business rules (409s you will otherwise hit)",
    "- One localization per locale per parent (appStoreVersionLocalizations, appInfoLocalizations, subscriptionGroupLocalizations, betaAppLocalizations): 'already exists. Try updating.' -> PATCH.",
    "- ageRatingDeclarations_updateInstance must send the WHOLE questionnaire (incl. ageAssurance) - Apple reports one missing attribute at a time.",
    "- certificates: CSR must be RSA 2048; APPLE_PAY types need merchantId ('merchant.' prefix), pass types passTypeId ('pass.').",
    "- bundleIdCapabilities (live-verified on IOS / MAC_OS / UNIVERSAL bundle ids): ICLOUD needs settings [{ key: 'ICLOUD_VERSION', options: [{ key: 'XCODE_6' }] }] (or XCODE_5) and APPLE_ID_AUTH (Sign in with Apple) needs [{ key: 'APPLE_ID_AUTH_APP_CONSENT', options: [{ key: 'PRIMARY_APP_CONSENT' }] }] - without them 409. DATA_PROTECTION without settings answers 201 but is NOT stored - always send [{ key: 'DATA_PROTECTION_PERMISSION_LEVEL', options: [{ key: 'COMPLETE_PROTECTION' }] }] (or PROTECTED_UNTIL_FIRST_USER_AUTH / PROTECTED_UNLESS_OPEN) and re-read. settings = [{ key, options: [{ key }] }]; 'enabled' belongs to the option (on the setting it is an unknown property). A single capability cannot be read (GET is 403): use bundleIds_bundleIdCapabilities_getToManyRelated (no limit) or bundleIds_getCollection with include=bundleIdCapabilities. The capability id is <bundleId id>_<TYPE>. IN_APP_PURCHASE and GAME_CENTER cannot be deleted (403). Bundle id names may not contain an underscore. See the enable-app-capability recipe.",
    "- subscriptions: price territories must be inside the app's availability (UNSUPPORTED_TERRITORY); submission needs pricing + review image (MISSING_PRICING_DATA); group submission needs a pending group version. IAP submission needs a pending version (localization + price).",
    "- reviewSubmissions: multiple EMPTY READY_FOR_REVIEW submissions can coexist; once submitted the app has one active review. An empty READY_FOR_REVIEW submission can neither be canceled (canceled=true -> 409 ENTITY_STATE_INVALID) nor deleted - never create one speculatively. Adding an incomplete version -> 409 'cannot be reviewed, check associated errors'. Release request only when PENDING_DEVELOPER_RELEASE; one phased release per version.",
    "- Media (screenshots, previews, images): commit with uploaded:true (+ sourceFileChecksum MD5 except appEventScreenshots) only after every uploadOperation returned 2xx; appEventScreenshots also needs appEventAssetType.",
    "- buildUploadFiles uti must be com.apple.ipa or com.apple.pkg; sourceFileChecksums is an OBJECT {file:{algorithm,hash}}, not an array. buildUploads.attributes.state is an object {state,errors,warnings,infos} - FAILED lists ITMS codes there (arm64 needs UIRequiredDeviceCapabilities; DTSDKName must match the real SDK; icons via actool + CFBundleIconName; UILaunchScreen + orientations for iPad). builds have no buildNumber field - the number is attributes.version. Game Center creates need gameCenterDetail or gameCenterGroup relationships - the 409 message names the accepted alternatives. New apps cannot create experiments/PPO (need READY_FOR_DISTRIBUTION) or a second version. appPriceSchedules create shape is inconsistent on the live API (see change-app-price).",
    "- TestFlight state machine: read builds_buildBetaDetail_getToOneRelated (internalBuildState/externalBuildState) after every step. Export compliance must be linked FROM the declaration (appEncryptionDeclarations_builds_createToManyRelationship) - the build-side link returns 204 but has no effect. Internal groups with hasAccessToAllBuilds=true reject explicit build assignment (422). External review needs beta app description (betaAppLocalizations.description) and a non-beta SDK build (BUILD_SDK_NOT_ALLOWED_FOR_EXTERNAL_TESTING).",
    "- IAP & subscriptions (live-verified): first product of each type cannot be submitted standalone (FIRST_*_MUST_BE_SUBMITTED_ON_VERSION) - READY_TO_SUBMIT is the terminal state; required before that: localizations, price for every available territory, a 640x920 review screenshot (inAppPurchaseAppStoreReviewScreenshots / subscriptionAppStoreReviewScreenshots), and for IAP the app privacyPolicyUrl. IAP price schedule is a compound create (included + ${local-id} ids); subscription equalizations need include=territory to map territories; availability relationships cannot be replaced. On 409 always print meta.associatedErrors - it names the exact field to fix.",
    "- Collections that reject GET although in the spec: subscriptions, inAppPurchases (list via groups). appEncryptionDeclarations/{id}/builds is CREATE-only. Device/profile/certificate deletes need a Developer+ key role.",
    "",
    "## No API for these - use App Store Connect or the developer portal, then come back",
    "- apps is list / read / update only: no creating, deleting or transferring an App record (no POST /v1/apps). No resource at all for App Groups, iCloud containers, Associated Domains, Services IDs, any key (App Store Connect API key, In-App Purchase key, APNs, DeviceCheck / App Attest, Sign in with Apple), agreements / banking / tax / tax category, App Privacy, shared secrets, App Review messages, subscription retention messages. Readable but not creatable: sandboxTestersV2, ciProducts, scmProviders, scmRepositories. Type limits: certificates_createInstance takes only the certificateType enum (no Developer ID Installer, no cloud-managed certificates), profiles_createInstance only IOS / MAC / TVOS / MAC_CATALYST x DEVELOPMENT / APP_STORE / ADHOC / DIRECT / INHOUSE (no Developer ID, no DriverKit). If search_apis finds no create operation for a resource, say it is web-only and name the place - the portal-only-setup prompt has the locations. Do not send users to the portal for things that DO exist (routing app coverage, nominations, alternative distribution keys, custom product pages, merchant IDs, pass type IDs, user invitations).",
  ].join("\n");
}
