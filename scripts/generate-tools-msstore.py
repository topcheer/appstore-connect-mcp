#!/usr/bin/env python3
"""generate-tools-msstore.py - build rust/msstore-tools.json for the `msstore-mcp` binary.

Microsoft publishes no OpenAPI/Discovery document for the Microsoft Store
submission API, so the catalog is curated here from the official reference
(learn.microsoft.com/windows/uwp/monetize/*, retrieved 2026-12-05) and emitted
in the same wire format as gplay-tools.json: the Rust crate deserializes it with
the same `ToolsData` struct and the 4 MCP tools serve it unchanged.

Wire format (camelCase keys, see rust/src/data.rs):
  apiVersion, baseUrl, stats{total, by_method, by_api}, categories,
  bodySchemas{name: JSON schema}, resourceSchemas{name: JSON schema}, tools[]
  tool: name, summary, description, method, path, category, pathParams[],
        queryParams[], hasBody, bodySchemaRef?, responseSchema?, api,
        dangerous?, upload?

Operation names follow <resource>_<action> (applications_list,
applications_submissions_create, flights_submissions_commit, ...). `path` is
relative to baseUrl `https://manage.devcenter.microsoft.com/v1.0/my`.

Run:  python3 scripts/generate-tools-msstore.py  (rewrites rust/msstore-tools.json)
"""

from __future__ import annotations

import json
import os
import sys
from collections import OrderedDict

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "rust", "msstore-tools.json")

API = "submission"
BASE = "https://manage.devcenter.microsoft.com/v1.0/my"
DOCS = "https://learn.microsoft.com/en-us/windows/uwp/monetize/"

# ── helpers ────────────────────────────────────────────────────────────────


def s(desc: str, **kw) -> dict:
    d = {"type": "string", "description": desc}
    d.update(kw)
    return d


def b(desc: str) -> dict:
    return {"type": "boolean", "description": desc}


def i(desc: str, **kw) -> dict:
    d = {"type": "integer", "description": desc}
    d.update(kw)
    return d


def arr(items: dict, desc: str) -> dict:
    return {"type": "array", "items": items, "description": desc}


def obj(properties: dict, desc: str, required=None) -> dict:
    d = OrderedDict([("type", "object"), ("description", desc), ("properties", properties)])
    if required:
        d["required"] = required
    return d


def ref(name: str, desc: str | None = None) -> dict:
    d = OrderedDict([("$ref", name)])
    if desc:
        d["description"] = desc
    return d


def param(name: str, desc: str, required: bool = True, type: str = "string", **kw) -> dict:
    schema = {"type": type}
    schema.update(kw)
    return {"name": name, "required": required, "description": desc, "schema": schema}


def response(ref_name: str, type_name: str) -> dict:
    return {"kind": "json", "data": {"resourceRef": ref_name, "resourceType": type_name}}


P_APP = param("applicationId", "Store ID of the app (12 characters, e.g. 9NBLGGH4R315; see 'App identity' in Partner Center).")
P_SUB = param("submissionId", "ID of the submission (the `id` returned by create/get, or pendingApplicationSubmission.id on the app).")
P_FLIGHT = param("flightId", "ID of the package flight (a GUID returned by flights_create / listflights).")
P_ADDON = param("inAppProductId", "Store ID of the add-on (e.g. 9NBLGGH4TNMP).")
Q_TOP = param("top", "Number of items to return in this page (default 10). Follow `@nextLink` for the next page.", required=False, type="integer")
Q_SKIP = param("skip", "Number of items to bypass before returning the rest (page with top=10, skip=0/10/20...).", required=False, type="integer")

# ── shared schema fragments ─────────────────────────────────────────────────

SUBMISSION_RESOURCE = "submission resource"
PRICING = obj(
    OrderedDict(
        [
            ("trialPeriod", s("NoFreeTrial | OneDay | TrialNeverExpires | SevenDays | FifteenDays | ThirtyDays.", enum=["NoFreeTrial", "OneDay", "TrialNeverExpires", "SevenDays", "FifteenDays", "ThirtyDays"])),
            ("marketSpecificPricings", obj({}, "Market-specific price tiers keyed by two-letter ISO 3166-1 country code (value = price tier id such as `Tier3`, `Free`, `Base`, `NotAvailable`); overrides priceId per market.")),
            ("sales", arr(s("Sale resource (deprecated, read-only)."), "Deprecated: sale data can no longer be read or modified through this API.")),
            ("priceId", s("Base price tier id (e.g. `Tier2`, `Free`). Look up supported ids with applications_submissions_pricetiers.")),
            ("isAdvancedPricingModel", b("Read-only: true when the account has the extended tiers (Tier1012-Tier1424), false for Tier2-Tier96.")),
        ]
    ),
    "Pricing resource.",
)

PACKAGE_ROLLOUT = obj(
    OrderedDict(
        [
            ("isPackageRollout", b("Enables gradual package rollout for this submission.")),
            ("packageRolloutPercentage", {"type": "number", "description": "Percentage of users who receive the packages (0.0-100.0)."}),
            ("packageRolloutStatus", s("Read-only: PackageRolloutNotStarted | PackageRolloutInProgress | PackageRolloutComplete | PackageRolloutStopped.")),
            ("fallbackSubmissionId", s("Read-only: submission served to users outside the rollout.")),
        ]
    ),
    "Package rollout resource (gradual rollout).",
)

DELIVERY_OPTIONS = obj(
    OrderedDict(
        [
            ("packageRollout", ref("ms:PackageRollout", "Gradual rollout settings.")),
            ("isMandatoryUpdate", b("Treat the packages as a mandatory update for self-installing apps.")),
            ("mandatoryUpdateEffectiveDate", s("ISO 8601 UTC date when the update becomes mandatory (e.g. 2026-01-01T00:00:00.0000000Z).")),
        ]
    ),
    "Package delivery options resource.",
)

STATUS_DETAILS = obj(
    OrderedDict(
        [
            ("errors", arr(ref("ms:StatusDetail", "Error."), "Errors that block the submission (empty when none).")),
            ("warnings", arr(ref("ms:StatusDetail", "Warning."), "Warnings (do not block publishing).")),
            ("certificationReports", arr(obj(OrderedDict([("date", s("When the report was generated, ISO 8601.")), ("reportUrl", s("URL of the certification report."))]), "Certification report resource."), "Certification reports (populated after certification).")),
        ]
    ),
    "Status details resource: errors, warnings and certification reports of a submission.",
)

STATUS_DETAIL = obj(
    OrderedDict(
        [
            ("code", s("Submission status code: None | InvalidArchive | MissingFiles | PackageValidationFailed | InvalidParameterValue | InvalidOperation | InvalidState | ResourceNotFound | ServiceError | ListingOptOutWarning | ListingOptInWarning | UpdateOnlyWarning | PackageValidationWarning | Other.")),
            ("details", s("Message with more detail about the issue.")),
        ]
    ),
    "Status detail resource (one error or warning).",
)

APPLICATION_PACKAGE = obj(
    OrderedDict(
        [
            ("fileName", s("Name of the package exactly as it appears in the uploaded ZIP (.appx, .appxbundle, .msix, .msixbundle, .appxupload, .msixupload).")),
            ("fileStatus", s("None | PendingUpload (set for new packages) | Uploaded | PendingDelete.", enum=["None", "PendingUpload", "Uploaded", "PendingDelete"])),
            ("id", s("Package id assigned by Partner Center (read-only).")),
            ("version", s("Package version, e.g. 1.0.0.0 (read-only, parsed from the package).")),
            ("architecture", s("Architecture (e.g. x64, ARM, neutral) - read-only.")),
            ("languages", arr(s("BCP-47 language tag."), "Languages declared by the package - read-only.")),
            ("capabilities", arr(s("Capability name."), "Capabilities declared by the package - read-only.")),
            ("minimumDirectXVersion", s("None | DirectX93 | DirectX100 (Windows 8.x apps only).")),
            ("minimumSystemRam", s("None | Memory2GB (Windows 8.x apps only).")),
            ("targetDeviceFamilies", arr(s("Device family string."), "Target device families - read-only.")),
        ]
    ),
    "Application package resource. On update only fileName, fileStatus, minimumDirectXVersion and minimumSystemRam are required.",
)

LISTING_IMAGE = obj(
    OrderedDict(
        [
            ("fileName", s("Image file name inside the uploaded ZIP (for new images) or as stored.")),
            ("fileStatus", s("None | PendingUpload (new image) | Uploaded | PendingDelete.", enum=["None", "PendingUpload", "Uploaded", "PendingDelete"])),
            ("id", s("Image id assigned by Partner Center (read-only).")),
            ("imageType", s("Screenshot | StoreLogo9x16 | StoreLogoSquare | PromotionImage_358x173 | PromotionImage_414x180 | PromotionImage_584x800 | PromotionImage_1920x1080 | PromotionImage_768x1152 | PromotionImage_2400x1200 | Icon | PackageLogo | ..." )),
            ("caption", s("Optional caption (screenshots only).")),
        ]
    ),
    "Listing image resource.",
)

BASE_LISTING = obj(
    OrderedDict(
        [
            ("title", s("App title (<= 200 chars; must include the app's name when used for Windows 8.x/8.1 listings).")),
            ("shortTitle", s("Short title (<= 50 chars, optional).")),
            ("subtitle", s("Subtitle (<= 55 chars, optional).")),
            ("description", s("Full description (<= 10000 chars).")),
            ("shortDescription", s("Short description (<= 1000 chars, Windows 10+ only).")),
            ("copyrightAndTrademarkInfo", s("Copyright/trademark line (<= 200 chars).")),
            ("keywords", arr(s("Keyword (<= 30 chars)."), "Search keywords, up to 7 (each <= 30 chars).")),
            ("licenseTerms", s("Custom license terms (optional; omit for the Standard Application License Terms).")),
            ("privacyPolicy", s("Privacy policy URL (required for most apps).")),
            ("supportContact", s("Support contact email or URL (required for most apps).")),
            ("websiteUrl", s("Website URL (optional).")),
            ("releaseNotes", s("Release notes / what's new (optional).")),
            ("features", arr(s("Feature bullet (<= 200 chars)."), "Up to 20 feature bullets.")),
            ("images", arr(ref("ms:ListingImage", "Listing image."), "Screenshots, logos and promotional images of this listing.")),
            ("recommendedHardware", arr(s("Hardware recommendation (<= 100 chars)."), "Up to 11 hardware recommendations (Windows 8.x only).")),
            ("gameEngine", s("Game engine name (optional).")),
            ("trailers", arr(ref("ms:Trailer", "Trailer."), "Video trailers attached to this listing (optional).")),
        ]
    ),
    "Base listing resource (one language key, e.g. `en-us`).",
)

TRAILER = obj(
    OrderedDict(
        [
            ("fileName", s("Trailer video file name inside the uploaded ZIP (.mp4/.m4v, or trailer's .youtube file for external video ids).")),
            ("fileStatus", s("None | PendingUpload | Uploaded | PendingDelete.", enum=["None", "PendingUpload", "Uploaded", "PendingDelete"])),
            ("id", s("Trailer id assigned by Partner Center (read-only).")),
            ("title", s("Trailer title (<= 255 chars).")),
            ("imageList", arr(ref("ms:TrailerImage", "Trailer still image."), "Still images with their resolution.")),
        ]
    ),
    "Trailer resource (up to 15 per submission).",
)

TRAILER_IMAGE = obj(
    OrderedDict(
        [
            ("fileName", s("Still image file name inside the uploaded ZIP (PNG/JPG).")),
            ("fileStatus", s("None | PendingUpload | Uploaded | PendingDelete.", enum=["None", "PendingUpload", "Uploaded", "PendingDelete"])),
            ("id", s("Image id assigned by Partner Center (read-only).")),
            ("imageType", s("Still image type, e.g. `Screenshot` (trailer stills).")),
        ]
    ),
    "Trailer still image resource.",
)

APP_SUBMISSION = obj(
    OrderedDict(
        [
            ("id", s("Submission id (read-only).")),
            ("friendlyName", s("Submission name shown in Partner Center (read-only).")),
            ("applicationCategory", s("Category and subcategory joined by `_`, e.g. BooksAndReference_EReader.")),
            ("pricing", ref("ms:Pricing", "Pricing resource.")),
            ("visibility", s("Public | Private | Hidden | NotSet.", enum=["Public", "Private", "Hidden", "NotSet"])),
            ("targetPublishMode", s("Immediate | Manual | SpecificDate.", enum=["Immediate", "Manual", "SpecificDate"])),
            ("targetPublishDate", s("Publish date in ISO 8601 when targetPublishMode is SpecificDate; otherwise 1601-01-01T00:00:00Z.")),
            ("listings", obj({}, "Dictionary keyed by language (e.g. `en-us`, `de-de`); each value is a listing resource {baseListing, platformOverrides}. Listing language keys must match the package languages.")),
            ("hardwarePreferences", arr(s("Hardware preference.", enum=["Touch", "Keyboard", "Mouse", "Camera", "NfcHce", "Nfc", "BluetoothLE", "Telephony"]), "Hardware preferences (Windows 8.x only).")),
            ("automaticBackupEnabled", b("Allow Windows to include the app's data in OneDrive automatic backups.")),
            ("canInstallOnRemovableMedia", b("Allow installation on removable storage (Windows 8.x only).")),
            ("isGameDvrEnabled", b("Enable Game DVR for the app.")),
            ("gamingOptions", arr(obj(OrderedDict([("genres", arr(s("Genre id (e.g. Games_InstantAction)."), "Genres.")), ("isLocalMultiplayer", b("Local multiplayer.")), ("isLocalCooperative", b("Local co-op.")), ("isOnlineMultiplayer", b("Online multiplayer.")), ("isOnlineCooperative", b("Online co-op.")), ("isBroadcastingPrivilegeGranted", b("Broadcasting enabled.")), ("isCrossPlayEnabled", b("Cross-play with Xbox.")), ("kinectDataForExternal", s("None | NotRequested | Required | Optional.")), ("isFullTrust", b("Full-trust Win32 app (allows win32 app listings).")), ("targetDeviceFamilies", arr(s("Device family with min version, e.g. `Windows.Desktop min version 10.0.10240.0`."), "Target device families."))]), "Gaming options resource."), "Up to one gaming options resource (games only).")),
            ("hasExternalInAppProducts", b("App lets users make purchases outside the Microsoft Store commerce system (Windows 8.x only).")),
            ("meetAccessibilityGuidelines", b("App has been tested against accessibility guidelines (recommended).")),
            ("notesForCertification", s("Notes for the certification testers (<= 1500 chars, e.g. test account credentials).")),
            ("status", s("Read-only: None | Canceled | PendingCommit | CommitStarted | CommitFailed | PendingPublication | Publishing | Published | PublishFailed | PreProcessing | PreProcessingFailed | Certification | CertificationFailed | Release | ReleaseFailed.")),
            ("statusDetails", ref("ms:StatusDetails", "Errors, warnings and certification reports.")),
            ("fileUploadUrl", s("Read-only: Azure Blob SAS URI returned by create; PUT the ZIP with packages/images/trailers here (see applications_submissions_uploadarchive).")),
            ("applicationPackages", arr(ref("ms:ApplicationPackage", "Application package."), "Packages in this submission; new packages use fileStatus PendingUpload.")),
            ("packageDeliveryOptions", ref("ms:PackageDeliveryOptions", "Gradual rollout / mandatory update settings.")),
            ("enterpriseLicensing", s("None | Online | Offline | OnlineAndOffline (Online = Store-managed licensing, Offline = disconnected licensing).", enum=["None", "Online", "Offline", "OnlineAndOffline"])),
            ("allowMicrosoftDecideAppAvailabilityToFutureDeviceFamilies", b("Let Microsoft make the app available to future device families (Windows 8.x only).")),
            ("allowTargetFutureDeviceFamilies", obj({}, "Dictionary keyed by device family (Desktop, Mobile, Holographic, Xbox, Team) -> boolean (Windows 10+ only).")),
            ("trailers", arr(ref("ms:Trailer", "Trailer."), "Up to 15 video trailers.")),
        ]
    ),
    "App submission resource. The app must already have one completed submission with age ratings filled in. Update = PUT the object returned by create/get with your changes; create returns a copy of the last published submission plus a fresh fileUploadUrl.",
)

APP_RESOURCE = obj(
    OrderedDict(
        [
            ("id", s("Store ID of the app.")),
            ("primaryName", s("Primary name of the app.")),
            ("packageFamilyName", s("Package family name (PFN).")),
            ("packageIdentityName", s("Package identity name.")),
            ("publisherName", s("Publisher display name.")),
            ("firstPublishedDate", s("First publish date, ISO 8601 (1601-01-01 when never published).")),
            ("pendingApplicationSubmission", ref("ms:SubmissionRef", "Pending submission, if any.")),
            ("lastPublishedApplicationSubmission", ref("ms:SubmissionRef", "Last published submission, if any.")),
            ("hasAdvancedListingPermission", b("Account has advanced listing permission (game trailers etc.).")),
        ]
    ),
    "Application resource.",
)

SUBMISSION_REF = obj(
    OrderedDict([("id", s("Submission id.")), ("resourceLocation", s("Relative path under the base URL of the submission resource."))]),
    "Reference to a submission.",
)

APPS_LIST_RESPONSE = obj(
    OrderedDict(
        [
            ("value", arr(ref("ms:Application", "Application."), "Apps of this page.")),
            ("@nextLink", s("Relative path of the next page (append to the base URL); absent on the last page.")),
            ("totalCount", i("Total number of apps in the account.")),
        ]
    ),
    "Paged list of apps.",
)

STATUS_RESPONSE = obj(
    OrderedDict(
        [
            ("status", s("Current status (see the submission resource `status` enum).")),
            ("statusDetails", ref("ms:StatusDetails", "Errors, warnings, certification reports.")),
        ]
    ),
    "Submission status response. Poll until Published or a *Failed state.",
)

PRICE_TIERS_RESPONSE = obj(
    OrderedDict(
        [
            ("value", arr(obj(OrderedDict([("priceId", s("Price tier id, e.g. Tier2 or Free.")), ("price", s("Retail price of the default market, e.g. `$2.49`.")), ("isAdvancedPricingModel", b("Belongs to the extended tier set.")), ("marketSpecificPrices", obj({}, "Market -> retail price string (keyed by country code)."))]), "Price tier."), "Supported price tiers.")),
        ]
    ),
    "Price tiers available to this submission's account (legacy tiers + market-specific retail prices).",
)

FLIGHT_RESOURCE = obj(
    OrderedDict(
        [
            ("flightId", s("Flight id (read-only).")),
            ("friendlyName", s("Name of the package flight as shown in Partner Center.")),
            ("groupIds", arr(s("Flight group id (`0` = a known customer group; otherwise the group's id)."), "Flight groups associated with this flight.")),
            ("rankHigherThan", s("Friendly name of the flight ranked immediately below; `Non-flighted submission` when this flight outranks the non-flighted submission.")),
            ("pendingFlightSubmission", ref("ms:SubmissionRef", "Pending flight submission, if any.")),
            ("lastPublishedFlightSubmission", ref("ms:SubmissionRef", "Last published flight submission, if any.")),
        ]
    ),
    "Package flight resource. Create/update body: friendlyName, groupIds, rankHigherThan.",
)

FLIGHTS_LIST_RESPONSE = obj(
    OrderedDict(
        [
            ("value", arr(ref("ms:Flight", "Package flight."), "Flights of this page.")),
            ("@nextLink", s("Relative path of the next page; absent on the last page.")),
            ("totalCount", i("Total number of flights for the app.")),
        ]
    ),
    "Paged list of package flights.",
)

FLIGHT_PACKAGE = obj(
    OrderedDict(
        [
            ("fileName", s("Package file name exactly as it appears in the uploaded ZIP (.appx/.appxbundle/.msixbundle...).")),
            ("fileStatus", s("None | PendingUpload (new package) | Uploaded | PendingDelete.", enum=["None", "PendingUpload", "Uploaded", "PendingDelete"])),
            ("id", s("Package id assigned by Partner Center (read-only).")),
            ("version", s("Version (read-only).")),
            ("architecture", s("Architecture (read-only).")),
            ("languages", arr(s("Language tag."), "Languages (read-only).")),
            ("capabilities", arr(s("Capability."), "Capabilities (read-only).")),
            ("minimumDirectXVersion", s("None | DirectX93 | DirectX100.")),
            ("minimumSystemRam", s("None | Memory2GB.")),
        ]
    ),
    "Flight package resource. On update only fileName, fileStatus, minimumDirectXVersion and minimumSystemRam are required.",
)

FLIGHT_SUBMISSION = obj(
    OrderedDict(
        [
            ("id", s("Submission id (read-only).")),
            ("friendlyName", s("Submission name (read-only).")),
            ("fileUploadUrl", s("Read-only: SAS URI for the ZIP with the flight packages (see applications_submissions_uploadarchive).")),
            ("flightPackages", arr(ref("ms:FlightPackage", "Flight package."), "Packages of this flight submission; new packages use fileStatus PendingUpload.")),
            ("packageDeliveryOptions", ref("ms:PackageDeliveryOptions", "Gradual rollout / mandatory update settings.")),
            ("status", s("Read-only status (same enum as app submissions).")),
            ("statusDetails", ref("ms:StatusDetails", "Errors, warnings, certification reports.")),
        ]
    ),
    "Package flight submission resource. Create returns a copy of the last published flight submission plus a fresh fileUploadUrl; update = PUT the whole object.",
)

ADDON_LIST_RESPONSE = obj(
    OrderedDict(
        [
            ("value", arr(ref("ms:AddOn", "Add-on."), "Add-ons of this page (for listinappproducts only `inAppProductId` is populated).")),
            ("@nextLink", s("Relative path of the next page; absent on the last page.")),
            ("totalCount", i("Total number of add-ons.")),
        ]
    ),
    "Paged list of add-ons.",
)

ADDON_RESOURCE = obj(
    OrderedDict(
        [
            ("id", s("Store ID of the add-on (read-only).")),
            ("productId", s("Developer-defined product id (the IAP id used in code; immutable once published).")),
            ("productType", s("Durable | Consumable | (Store-managed consumables and unmanaged consumables are not supported by the API for submissions).", enum=["Durable", "Consumable"])),
            ("applicationIds", arr(s("Store ID of the parent app."), "Parent app (exactly one id) - create only.")),
            ("applications", obj({}, "Read-only: `{value:[{id, resourceLocation}], totalCount}`.")),
            ("pendingInAppProductSubmission", ref("ms:SubmissionRef", "Pending add-on submission, if any.")),
            ("lastPublishedInAppProductSubmission", ref("ms:SubmissionRef", "Last published add-on submission, if any.")),
        ]
    ),
    "Add-on resource. Create body: applicationIds, productId, productType.",
)

ADDON_SUBMISSION = obj(
    OrderedDict(
        [
            ("id", s("Submission id (read-only).")),
            ("friendlyName", s("Submission name (read-only).")),
            ("pricing", ref("ms:Pricing", "Pricing resource (priceId etc.).")),
            ("visibility", s("Public | Private | Hidden | NotSet.", enum=["Public", "Private", "Hidden", "NotSet"])),
            ("targetPublishMode", s("Immediate | Manual | SpecificDate.", enum=["Immediate", "Manual", "SpecificDate"])),
            ("targetPublishDate", s("ISO 8601 date when targetPublishMode is SpecificDate.")),
            ("listings", obj({}, "Dictionary keyed by language -> listing resource {baseListing:{title, description, logo:{fileName, fileStatus, id, imageType}}, platformOverrides?}.")),
            ("tag", s("Custom developer tag (<= 3000 chars, not shown to customers).")),
            ("keywords", arr(s("Keyword (<= 50 chars)."), "Up to 10 keywords (each <= 50 chars).")),
            ("lifetime", s("Durable only: Forever | OneDay | ThreeDays | FiveDays | SevenDays | FourteenDays | ThirtyDays | SixtyDays | NinetyDays | OneHundredTwentyDays | OneHundredEightyDays | ThreeHundredSixtyFiveDays | TwoHundredSeventyDays | FourHundredEightyDays | SevenHundredThirtyDays.")),
            ("contentDeveloperDependencies", arr(obj(OrderedDict([("name", s("Framework name.")), ("minVersion", s("Minimum version."))]), "Dependency."), "Content developer dependencies (legacy, usually empty).")),
            ("storeLogos", arr(ref("ms:ListingImage", "Store logo."), "Store logos (create/add new ones with fileStatus PendingUpload).")),
            ("notesForCertification", s("Notes for certification testers (<= 1500 chars).")),
            ("status", s("Read-only status (same enum as app submissions).")),
            ("statusDetails", ref("ms:StatusDetails", "Errors, warnings, certification reports.")),
            ("fileUploadUrl", s("Read-only: SAS URI for listing images/logos (not needed when no new files are added).")),
        ]
    ),
    "Add-on submission resource. Create returns a copy of the last published add-on submission; update = PUT the whole object.",
)

BODY_SCHEMAS: dict[str, dict] = {
    "ms:ApplicationSubmission": APP_SUBMISSION,
    "ms:Flight": FLIGHT_RESOURCE,
    "ms:FlightSubmission": FLIGHT_SUBMISSION,
    "ms:AddOn": ADDON_RESOURCE,
    "ms:AddOnSubmission": ADDON_SUBMISSION,
}

RESOURCE_SCHEMAS: dict[str, dict] = {
    "ms:Application": APP_RESOURCE,
    "ms:ApplicationSubmission": APP_SUBMISSION,
    "ms:Flight": FLIGHT_RESOURCE,
    "ms:FlightSubmission": FLIGHT_SUBMISSION,
    "ms:FlightPackage": FLIGHT_PACKAGE,
    "ms:ApplicationPackage": APPLICATION_PACKAGE,
    "ms:AddOn": ADDON_RESOURCE,
    "ms:AddOnSubmission": ADDON_SUBMISSION,
    "ms:SubmissionRef": SUBMISSION_REF,
    "ms:SubmissionStatus": STATUS_RESPONSE,
    "ms:StatusDetails": STATUS_DETAILS,
    "ms:StatusDetail": STATUS_DETAIL,
    "ms:Pricing": PRICING,
    "ms:PackageRollout": PACKAGE_ROLLOUT,
    "ms:PackageDeliveryOptions": DELIVERY_OPTIONS,
    "ms:BaseListing": BASE_LISTING,
    "ms:ListingImage": LISTING_IMAGE,
    "ms:Trailer": TRAILER,
    "ms:TrailerImage": TRAILER_IMAGE,
    "ms:AppsListResponse": APPS_LIST_RESPONSE,
    "ms:FlightsListResponse": FLIGHTS_LIST_RESPONSE,
    "ms:AddOnsListResponse": ADDON_LIST_RESPONSE,
    "ms:PriceTiersResponse": PRICE_TIERS_RESPONSE,
}

# ── catalog ─────────────────────────────────────────────────────────────────

tools: list[dict] = []


def op(name, summary, description, method, path, category, *, path_params=(), query_params=(), has_body=False,
      body_schema=None, response_schema=None, dangerous=None, upload=None, docs=""):
    d = OrderedDict(
        [
            ("name", name),
            ("summary", summary),
            ("description", description + (f" [Docs]({DOCS}{docs})" if docs else "")),
            ("method", method),
            ("path", path),
            ("category", category),
            ("pathParams", list(path_params)),
            ("queryParams", list(query_params)),
            ("hasBody", has_body),
        ]
    )
    if body_schema:
        d["bodySchemaRef"] = body_schema
    if response_schema:
        d["responseSchema"] = response_schema
    d["api"] = API
    if dangerous:
        d["dangerous"] = dangerous
    if upload:
        d["upload"] = upload
    tools.append(d)


C_APP = f"{API}.applications"
C_APPSUB = f"{C_APP}.submissions"
C_FLIGHT = f"{C_APP}.flights"
C_FLIGHTSUB = f"{C_FLIGHT}.submissions"
C_ADDON = f"{API}.inappproducts"
C_ADDONSUB = f"{C_ADDON}.submissions"

TOKEN_NOTE = "Needs an Azure AD access token (Authorization: Bearer) obtained with client credentials for resource https://manage.devcenter.microsoft.com; the msstore-mcp server handles this."

# Applications
op("applications_list", "Lists the apps of the Partner Center account.",
   "Lists the apps registered to the Partner Center account, paged with top/skip (@nextLink carries the next page). Default page size 10. " + TOKEN_NOTE,
   "GET", "/applications", C_APP, query_params=[Q_TOP, Q_SKIP],
   response_schema=response("ms:AppsListResponse", "AppsListResponse"), docs="get-all-apps")

op("applications_get", "Gets one app.",
   "Gets the application resource (primaryName, packageFamilyName, packageIdentityName, publisherName, pending/lastPublished submission ids). " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}", C_APP, path_params=[P_APP],
   response_schema=response("ms:Application", "Application"), docs="get-an-app")

op("applications_listflights", "Lists the package flights of an app.",
   "Lists the package flights of the app (friendlyName, groupIds, rankHigherThan, pending/lastPublished flight submission ids), paged with top/skip. " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}/listflights", C_FLIGHT, path_params=[P_APP], query_params=[Q_TOP, Q_SKIP],
   response_schema=response("ms:FlightsListResponse", "FlightsListResponse"), docs="get-flights-for-an-app")

op("applications_listinappproducts", "Lists the add-on ids of an app.",
   "Lists the Store IDs of the add-ons belonging to the app (value[].inAppProductId), paged with top/skip; fetch details with inappproducts_get. " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}/listinappproducts", C_ADDON, path_params=[P_APP], query_params=[Q_TOP, Q_SKIP],
   response_schema=response("ms:AddOnsListResponse", "AddOnsListResponse"), docs="get-add-ons-for-an-app")

# App submissions
op("applications_submissions_create", "Creates an app submission (copy of the published one).",
   "Creates a new in-progress app submission as a copy of the last published submission. The response carries `id`, `fileUploadUrl` (Azure Blob SAS URI for the ZIP with new packages/images/trailers), the current listings/pricing/packages and status PendingCommit. No body. The app needs one completed submission with age ratings first. " + TOKEN_NOTE,
   "POST", "/applications/{applicationId}/submissions", C_APPSUB, path_params=[P_APP],
   response_schema=response("ms:ApplicationSubmission", "ApplicationSubmission"), docs="create-an-app-submission")

op("applications_submissions_get", "Gets an app submission.",
   "Gets the full app submission resource (listings, pricing, applicationPackages with fileStatus, packageDeliveryOptions, status and statusDetails). " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}/submissions/{submissionId}", C_APPSUB, path_params=[P_APP, P_SUB],
   response_schema=response("ms:ApplicationSubmission", "ApplicationSubmission"), docs="get-an-app-submission")

op("applications_submissions_update", "Updates an app submission.",
   "PUTs the whole app submission resource (send the object returned by create/get with your changes): listings text, applicationPackages (new packages with fileName + fileStatus `PendingUpload`), pricing/visibility/targetPublishMode, packageDeliveryOptions (gradual rollout), notesForCertification. Must be done before commit; the read-only fields (id, status, fileUploadUrl, package versions) are ignored. " + TOKEN_NOTE,
   "PUT", "/applications/{applicationId}/submissions/{submissionId}", C_APPSUB, path_params=[P_APP, P_SUB], has_body=True,
   body_schema="ms:ApplicationSubmission", response_schema=response("ms:ApplicationSubmission", "ApplicationSubmission"), docs="update-an-app-submission")

op("applications_submissions_commit", "Commits an app submission to the Store.",
   "Commits the new/updated submission: Microsoft ingests and validates the packages, then certification and publishing run (poll applications_submissions_status until Published or a *Failed state). Needs explicit user go-ahead: a committed submission goes to certification and cannot be edited (delete it to start over). No body. " + TOKEN_NOTE,
   "POST", "/applications/{applicationId}/submissions/{submissionId}/commit", C_APPSUB, path_params=[P_APP, P_SUB],
   response_schema=response("ms:SubmissionStatus", "SubmissionStatus"), docs="commit-an-app-submission")

op("applications_submissions_delete", "Deletes a draft app submission.",
   "Deletes an uncommitted app submission. Dangerous: the draft (listings, package references, rollout settings edited through the API) is lost; create a new submission from the published one instead of editing a deleted one.",
   "DELETE", "/applications/{applicationId}/submissions/{submissionId}", C_APPSUB, path_params=[P_APP, P_SUB],
   dangerous="deletes the draft submission; its edits cannot be recovered", docs="delete-an-app-submission")

op("applications_submissions_status", "Gets the status of an app submission.",
   "Gets the current status of an app submission (PendingCommit, CommitStarted, PreProcessing, Certification, Publishing, Published, *Failed ...) with statusDetails.errors/warnings/certificationReports. Poll this after commit; Published is the success state. " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}/submissions/{submissionId}/status", C_APPSUB, path_params=[P_APP, P_SUB],
   response_schema=response("ms:SubmissionStatus", "SubmissionStatus"), docs="get-the-status-of-an-app-submission")

op("applications_submissions_pricetiers", "Gets the price tiers available to an app submission (not routable in production as of 2026-12-11: answers 404, use the documented ids).",
   "Gets the legacy price tiers and market-specific retail prices available to the developer account (priceId values to use in the submission's pricing.priceId; Free/Tier2-Tier96 or Tier1012-Tier1424 with the advanced pricing model). Not routable in production as measured on 2026-12-11: the API answers HTTP 404 ResourceNotFound for every submission, even before authentication, while the submission itself is readable - expect that until Microsoft enables the route and use the documented ids meanwhile. " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}/submissions/{submissionId}/priceTiers", C_APPSUB, path_params=[P_APP, P_SUB],
   response_schema=response("ms:PriceTiersResponse", "PriceTiersResponse"), docs="get-price-tiers-for-an-app-submission")

op("applications_submissions_uploadarchive", "Uploads the ZIP (packages, images, trailers) to a submission's fileUploadUrl.",
   "Uploads a ZIP archive to the Azure Blob SAS URI returned as `fileUploadUrl` by applications_submissions_create / flights_submissions_create (also works for add-on listing images). The ZIP must contain the new packages, listing images and trailer files under the exact file names listed in the submission (applicationPackages[].fileName, listings.*.baseListing.images[].fileName, trailers[].fileName); PUT with x-ms-blob-type BlockBlob. Args: `sasUrl` (the fileUploadUrl), `filePath` (absolute path under MSSTORE_UPLOAD_ROOTS) or `contentBase64` (<= 20 MiB). After the upload, PUT the submission with the new entries set to fileStatus `PendingUpload` and commit. Handled by the server, no Store API call.",
   "PUT", "/applications/{applicationId}/submissions/{submissionId}/fileUploadUrl", C_APPSUB, path_params=[P_APP, P_SUB],
   upload={"kind": "sas", "method": "PUT", "mediaTypes": ["application/zip", "application/octet-stream"], "header": "x-ms-blob-type: BlockBlob", "maxBytes": 20 * 1024 * 1024},
   docs="create-an-app-submission")

# Flights
op("flights_create", "Creates a package flight.",
   "Creates a package flight for the app without any submission (body: friendlyName, groupIds (flight group ids), rankHigherThan (friendly name of the flight ranked right below; omit for the highest rank)). Returns flightId. The flight groups must already exist in Partner Center. " + TOKEN_NOTE,
   "POST", "/applications/{applicationId}/flights", C_FLIGHT, path_params=[P_APP], has_body=True,
   body_schema="ms:Flight", response_schema=response("ms:Flight", "Flight"), docs="create-a-flight")

op("flights_get", "Gets a package flight.",
   "Gets the package flight resource (friendlyName, groupIds, rankHigherThan, pending/lastPublished flight submission). " + TOKEN_NOTE,
   "GET", "/applications/{applicationId}/flights/{flightId}", C_FLIGHT, path_params=[P_APP, P_FLIGHT],
   response_schema=response("ms:Flight", "Flight"), docs="get-a-flight")

op("flights_update", "Updates a package flight (name, groups, ranking).",
   "PUTs the package flight resource (friendlyName, groupIds, rankHigherThan). Every flight of the app must stay ranked: changing rankHigherThan re-ranks the others. " + TOKEN_NOTE,
   "PUT", "/applications/{applicationId}/flights/{flightId}", C_FLIGHT, path_params=[P_APP, P_FLIGHT], has_body=True,
   body_schema="ms:Flight", response_schema=response("ms:Flight", "Flight"))

op("flights_delete", "Deletes a package flight.",
   "Deletes the package flight. Dangerous: the flight and its groups assignment are removed (published packages stay available to the flight's customers until the flight is published again without them).",
   "DELETE", "/applications/{applicationId}/flights/{flightId}", C_FLIGHT, path_params=[P_APP, P_FLIGHT],
   dangerous="deletes the package flight")

for kind, title, desc, docs in [
    ("create", "Creates a flight submission (copy of the published one).",
     "Creates a new in-progress package flight submission as a copy of the last published one; the response carries `id`, `fileUploadUrl` (SAS URI for the ZIP with the flight packages) and flightPackages. No body.", "create-a-flight-submission"),
    ("get", "Gets a flight submission.",
     "Gets the full flight submission resource (flightPackages with fileStatus, packageDeliveryOptions, status, statusDetails).", "get-a-flight-submission"),
    ("update", "Updates a flight submission.",
     "PUTs the whole flight submission: flightPackages (new packages with fileName + fileStatus `PendingUpload`), packageDeliveryOptions (gradual rollout).", "update-a-flight-submission"),
    ("commit", "Commits a flight submission.",
     "Commits the flight submission for ingestion, certification and publishing (poll flights_submissions_status). Needs explicit user go-ahead.", "commit-a-flight-submission"),
    ("status", "Gets the status of a flight submission.",
     "Gets the status and statusDetails of a flight submission; poll after commit until Published or a *Failed state.", "get-the-status-of-a-flight-submission"),
]:
    method = {"create": "POST", "get": "GET", "update": "PUT", "commit": "POST", "status": "GET"}[kind]
    suffix = "" if kind in ("create", "get", "update") else "/" + kind
    sub_seg = "" if kind == "create" else "/{submissionId}"
    has_body = kind == "update"
    op(f"flights_submissions_{kind}", title, desc + " " + TOKEN_NOTE, method,
       "/applications/{applicationId}/flights/{flightId}/submissions" + sub_seg + suffix,
       C_FLIGHTSUB, path_params=[P_APP, P_FLIGHT] + ([P_SUB] if kind != "create" else []),
       has_body=has_body, body_schema="ms:FlightSubmission" if has_body else None,
       response_schema=response("ms:FlightSubmission" if kind in ("create", "get", "update") else "ms:SubmissionStatus",
                                "FlightSubmission" if kind in ("create", "get", "update") else "SubmissionStatus"),
       docs=docs)

op("flights_submissions_delete", "Deletes a draft flight submission.",
   "Deletes an uncommitted flight submission. Dangerous: the draft is lost; create a new one from the published flight submission.",
   "DELETE", "/applications/{applicationId}/flights/{flightId}/submissions/{submissionId}", C_FLIGHTSUB, path_params=[P_APP, P_FLIGHT, P_SUB],
   dangerous="deletes the draft flight submission; its edits cannot be recovered", docs="delete-a-flight-submission")

# Add-ons
op("inappproducts_list", "Lists all add-ons of the account.",
   "Lists all add-ons (Durable and Consumable) registered to the Partner Center account across apps, paged with top/skip (@nextLink carries the next page). " + TOKEN_NOTE,
   "GET", "/inappproducts", C_ADDON, query_params=[Q_TOP, Q_SKIP],
   response_schema=response("ms:AddOnsListResponse", "AddOnsListResponse"), docs="get-all-add-ons")

op("inappproducts_get", "Gets an add-on.",
   "Gets the add-on resource (productId, productType, parent application, pending/lastPublished submission refs). " + TOKEN_NOTE,
   "GET", "/inappproducts/{inAppProductId}", C_ADDON, path_params=[P_ADDON],
   response_schema=response("ms:AddOn", "AddOn"), docs="get-an-add-on")

op("inappproducts_create", "Creates an add-on.",
   "Creates an add-on (in-app product) for an app: body applicationIds (exactly one Store ID), productId (developer-defined IAP id, <= 3000 chars, immutable after publishing), productType (Durable | Consumable; Store-managed consumables are not supported by the API). Returns the Store id of the new add-on; then create its submission with inappproducts_submissions_create. " + TOKEN_NOTE,
   "POST", "/inappproducts", C_ADDON, has_body=True,
   body_schema="ms:AddOn", response_schema=response("ms:AddOn", "AddOn"), docs="create-an-add-on")

op("inappproducts_delete", "Deletes an add-on.",
   "Deletes the add-on. Dangerous: the add-on (and its unpublished submissions) is removed; published durable add-ons already purchased by customers stay available to them.",
   "DELETE", "/inappproducts/{inAppProductId}", C_ADDON, path_params=[P_ADDON],
   dangerous="deletes the add-on", docs="delete-an-add-on")

for kind, title, desc, docs in [
    ("create", "Creates an add-on submission (copy of the published one).",
     "Creates a new in-progress add-on submission as a copy of the last published one (pricing, listings, keywords, lifetime ...). No body; no file upload unless new listing images are added.", "create-an-add-on-submission"),
    ("get", "Gets an add-on submission.",
     "Gets the full add-on submission resource (pricing, listings, tag, keywords, lifetime, status, statusDetails).", "get-an-add-on-submission"),
    ("update", "Updates an add-on submission.",
     "PUTs the whole add-on submission (send the object returned by create/get with your changes): pricing.priceId, listings.<lang>.baseListing.title/description/logo, visibility, targetPublishMode, keywords, lifetime, tag, notesForCertification.", "update-an-add-on-submission"),
    ("commit", "Commits an add-on submission.",
     "Commits the add-on submission for certification and publishing (poll inappproducts_submissions_status). Needs explicit user go-ahead.", "commit-an-add-on-submission"),
    ("status", "Gets the status of an add-on submission.",
     "Gets the status and statusDetails of an add-on submission; poll after commit until Published or a *Failed state.", "get-the-status-of-an-add-on-submission"),
]:
    method = {"create": "POST", "get": "GET", "update": "PUT", "commit": "POST", "status": "GET"}[kind]
    suffix = "" if kind in ("create", "get", "update") else "/" + kind
    sub_seg = "" if kind == "create" else "/{submissionId}"
    has_body = kind == "update"
    op(f"inappproducts_submissions_{kind}", title, desc + " " + TOKEN_NOTE, method,
       "/inappproducts/{inAppProductId}/submissions" + sub_seg + suffix,
       C_ADDONSUB, path_params=[P_ADDON] + ([P_SUB] if kind != "create" else []),
       has_body=has_body, body_schema="ms:AddOnSubmission" if has_body else None,
       response_schema=response("ms:AddOnSubmission" if kind in ("create", "get", "update") else "ms:SubmissionStatus",
                                "AddOnSubmission" if kind in ("create", "get", "update") else "SubmissionStatus"),
       docs=docs)

op("inappproducts_submissions_delete", "Deletes a draft add-on submission.",
   "Deletes an uncommitted add-on submission. Dangerous: the draft is lost; create a new one from the published submission.",
   "DELETE", "/inappproducts/{inAppProductId}/submissions/{submissionId}", C_ADDONSUB, path_params=[P_ADDON, P_SUB],
   dangerous="deletes the draft add-on submission; its edits cannot be recovered", docs="delete-an-add-on-submission")

# ── validate + emit ─────────────────────────────────────────────────────────

names = [t["name"] for t in tools]
assert len(names) == len(set(names)), "duplicate operation names"
for t in tools:
    # every {placeholder} in path is declared as a path param
    import re
    for ph in re.findall(r"\{(\w+)\}", t["path"]):
        assert ph in {p["name"] for p in t["pathParams"]}, f"{t['name']}: {ph} not in pathParams"
    if t.get("bodySchemaRef"):
        assert t["hasBody"] and t["bodySchemaRef"] in BODY_SCHEMAS, t["name"]
    if t.get("responseSchema"):
        assert t["responseSchema"]["data"]["resourceRef"] in RESOURCE_SCHEMAS, t["name"]

by_method: dict[str, int] = OrderedDict()
for t in tools:
    by_method[t["method"]] = by_method.get(t["method"], 0) + 1
categories = sorted({t["category"] for t in tools}, key=lambda c: (c.count("."), c))
# Resource schemas must cover every $ref used inside body/resource schemas.
text = json.dumps(BODY_SCHEMAS) + json.dumps(RESOURCE_SCHEMAS)
for r in set(re.findall(r'"\$ref": "(ms:[A-Za-z]+)"', text)):
    assert r in RESOURCE_SCHEMAS or r in BODY_SCHEMAS, f"unresolved $ref {r}"

doc = OrderedDict(
    [
        ("$comment", "Microsoft Store submission API catalog for msstore-mcp. Curated from learn.microsoft.com/windows/uwp/monetize (get-all-apps, get-an-app, get-flights-for-an-app, get-add-ons-for-an-app, manage-app-submissions, manage-add-on-submissions, manage-flight-submissions, manage-add-ons, create-a-flight, create-an-app-submission, create-and-manage-submissions-using-windows-store-services) on 2026-12-05. Regenerate: python3 scripts/generate-tools-msstore.py"),
        ("provider", "microsoft-store"),
        ("apiVersion", "v1.0"),
        ("baseUrl", BASE),
        ("stats", OrderedDict([("total", len(tools)), ("by_method", by_method), ("by_api", {API: len(tools)})])),
        ("categories", categories),
        ("bodySchemas", BODY_SCHEMAS),
        ("resourceSchemas", RESOURCE_SCHEMAS),
        ("tools", tools),
    ]
)

with open(OUT, "w", encoding="utf-8") as f:
    json.dump(doc, f, indent=2, ensure_ascii=False)
    f.write("\n")

print(f"msstore-tools.json: {len(tools)} operations, {len(categories)} categories, {len(BODY_SCHEMAS)} body schemas, {len(RESOURCE_SCHEMAS)} resource schemas")
for t in tools:
    print(f"  {t['method']:6} {t['path']}")
