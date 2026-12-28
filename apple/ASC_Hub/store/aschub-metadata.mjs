#!/usr/bin/env node
// aschub-metadata.mjs - write the ASC Hub App Store listing through the API.
// Usage: node aschub-metadata.mjs <step> [...args]
//   text        → en-US localization (description, keywords, promo, URLs) + privacy policy URL
//   whatsnew    → en-US "What's New" from listing.json (a new version inherits the old text)
//   category    → primary/secondary categories + age rating questionnaire
//   review      → review notes + demo hint + attach the newest build of ASC_PRERELEASE_VERSION (default 1.0.0)
//   shots <lang> <displayType> <files...> → screenshot set + uploads
//   audit       → print submission readiness (version, build, price, localization, shots, review)
//   submit      → reviewSubmission + item + submitted:true (run audit first)
//   beta        → wait for a build number to process (ASC_BUILD_NUMBER) and write TestFlight what-to-test
//   attach <file> → App Review attachment (the physical-device screen recording)
// Env: APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _P8_FILE; review also needs ASC_REVIEW_FIRST/_LAST/_PHONE/_EMAIL
//   Add --play for the Play Console Hub (gg.ai.playconsolehub): listing-play.json,
//   review notes from play-console-hub.md, app ids from env (below).
//   Add --ms for the MS Store Hub (gg.ai.msstorehub): listing-ms.json, review notes
//   from ms-store-hub.md, app ids from store/ms-store-hub.ids.json.
//      --play: ASC_APP / ASC_VERSION / ASC_APP_INFO (or store/play-console-hub.ids.json
//      with {app, version, appInfo}), ASC_PLATFORM (IOS default, MAC_OS for the Mac app)
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const jwt = require("jsonwebtoken");

// `--play` targets the Play Console Hub instead of the ASC Hub. Its App Store record is
// created by the account owner, so the ids come from env or an ids file; the ASC Hub
// ids below are the committed defaults for the default target.
const PLAY = process.argv.includes("--play");
const MS = process.argv.includes("--ms");
const idsFile = new URL(MS ? "./ms-store-hub.ids.json" : "./play-console-hub.ids.json", import.meta.url);
const IDS = (PLAY || MS) && fs.existsSync(idsFile) ? JSON.parse(fs.readFileSync(idsFile, "utf8")) : {};
const APP = process.env.ASC_APP ?? IDS.app ?? (PLAY || MS ? null : "6840640117");
// Default target = the current iOS version (1.0.6, build 11, 2026-12-28). Earlier iOS versions: 1.0.5 (live) 4c5da45c-9ec7-42a0-a100-26c8a7d31541, 1.0.4 c620e67a-20a0-4dbe-b892-4ff8ba149117,
// 1.0.3 54efb210-fc4d-493c-b97a-a894e7b43f87, 1.0.2 61ec1201-42e2-4579-97a3-3f8cb893b6b9,
// 1.0.1 4e8ed162-6f5a-4ead-886d-f84f509da4ac, 1.0 d375b62a-c482-462c-bee1-5a583887a975; the Mac app has its own version.
const VERSION = process.env.ASC_VERSION ?? IDS.version ?? (PLAY || MS ? null : "0668df4a-a57e-4052-8429-097cbc7d29c5");
// The iOS appInfo id rotates when a version changes state: read it back with
// GET /v1/apps/<app>/appInfos before `text` / `category` (2026-12-15: e928c66b was gone;
// 2026-12-20 after 1.0.3 was approved: 1fb5783d; 2026-12-21 after 1.0.4 was approved the live iOS
// record is 38dc6ea3-65b2-46bd-a2e8-8f5b04b41c6b - 883f8b7d is the Mac app, never use it for the iOS steps).
const APP_INFO = process.env.ASC_APP_INFO ?? IDS.appInfo ?? (PLAY || MS ? null : "38dc6ea3-65b2-46bd-a2e8-8f5b04b41c6b");
if ((PLAY || MS) && !(APP && VERSION && APP_INFO)) {
  console.error("--play / --ms: set ASC_APP / ASC_VERSION / ASC_APP_INFO (or fill the store/*.ids.json file) once the app record exists");
  process.exit(1);
}
const REPO = "https://github.com/topcheer/appstore-connect-mcp";
// App Store subtitle (max 30 characters).
const SUBTITLE = MS ? "Microsoft Store Dev API + MCP" : PLAY ? "Google Play Dev API + MCP" : "App Store Connect MCP server";
// Required by App Review on the appStoreVersion (409 'copyright' on submit otherwise).
const COPYRIGHT = process.env.ASC_COPYRIGHT ?? (PLAY || MS ? "2026 ggcode" : "2026 Junjun Zhang");
// Platform of this app record's review submission (IOS for the iPhone/iPad app, MAC_OS for the Mac app).
const PLATFORM = process.env.ASC_PLATFORM ?? "IOS";
// App Review contact. Apple requires all four fields (and a `+CC` phone) on the first
// write to a reviewDetail; PATCHes that omit any of them fail with 409 ATTRIBUTE.REQUIRED.
// Supplied via env (not committed): ASC_REVIEW_FIRST / _LAST / _PHONE / _EMAIL.
const CONTACT = {
  contactFirstName: process.env.ASC_REVIEW_FIRST, contactLastName: process.env.ASC_REVIEW_LAST,
  contactPhone: process.env.ASC_REVIEW_PHONE, contactEmail: process.env.ASC_REVIEW_EMAIL,
};
// Filled in once the physical-device recording exists, e.g.
// "SCREEN RECORDING: captured on a physical iPhone (iOS 26.1) via QuickTime; starts from app launch."
const RECORDING_NOTE = process.env.ASC_RECORDING_NOTE ?? "";

// App Review notes (Apple's `notes` field is capped at 4,000 chars). Structured to mirror
// the numbered items in Apple's Guideline 2.1 "Information Needed" request.
// The Play Console Hub notes live in play-console-hub.md (single source of truth): the
// bullets under "## Review notes", joined into plain text for Apple's `notes` field.
function playNotes() {
  return mdNotes("./play-console-hub.md");
}

/** The review notes of a hub, from the "## Review notes" bullets of its submission sheet. */
function mdNotes(file) {
  const md = fs.readFileSync(new URL(file, import.meta.url), "utf8");
  const m = md.match(/## Review notes[^\n]*\n([\s\S]*?)(?=\n## |$)/);
  if (!m) throw new Error(`${file}: '## Review notes' section not found`);
  const bullets = [];
  for (const raw of m[1].split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    if (line.startsWith("- ")) bullets.push(line.slice(2));
    else if (bullets.length) bullets[bullets.length - 1] += " " + line;
  }
  return [...bullets, RECORDING_NOTE].filter(Boolean).join("\n");
}

const NOTES = MS ? mdNotes("./ms-store-hub.md") : PLAY ? playNotes() : [
  "PURPOSE & AUDIENCE",
  "ASC Hub is a developer utility: it runs an App Store Connect (MCP) server on the iPhone so AI coding agents on the user's own Mac (ggcode, Claude Desktop, Cursor, VS Code...) can manage the user's OWN App Store Connect account. Audience: iOS developers who hold their own App Store Connect API key. Problem solved: agents can read builds, versions, TestFlight, IAPs and run release workflows while the .p8 key never leaves the phone. Value: 1,216 operations + 20 workflow recipes with copy-ready Swift/TypeScript/cURL/Python code, and a per-app 'what to do next' list.",
  "",
  "NO ACCOUNTS, NO PAID CONTENT IN-APP",
  "No account creation or login, no user-generated content, no in-app purchase (paid up front), no ads, no analytics. Account deletion is not applicable. Face ID is used only to approve pairing and optionally destructive calls.",
  "",
  "HOW TO REVIEW (no credentials needed)",
  "1. Launch the app: Today shows server status and 'Next steps'.",
  "2. Settings -> turn ON Demo Mode: fully offline fixtures of a fictional studio ('Orbit Labs' / 'Rocket Notes'); no key or network needed.",
  "3. Activity lists API calls. Reference is the searchable catalog of all 1,216 operations and 23 recipes (the Skills section shows each recipe as a skill document rendered as Markdown); tap one for parameters, the JSON:API body shape, verified pitfalls and generated Swift / TypeScript / cURL / Python code (Code tab, copy/share).",
  "4. Optional live flow (not required): on a Mac on the same Wi-Fi run `npx @ggaiteam/appstore-connect-mcp --mobile`; it discovers the phone over Bonjour, does an encrypted pairing handshake the user approves on the phone, and the user's own .p8 key is sealed in the Secure Enclave. Calls then go from the phone directly to api.appstoreconnect.apple.com.",
  "The attached screen recording shows: launch from the Home Screen -> Today -> Settings (Demo Mode ON) -> Activity -> Reference -> search -> recipe detail -> Code.",
  RECORDING_NOTE,
  "",
  "EXTERNAL SERVICES / PLATFORMS",
  "- App Store Connect API (api.appstoreconnect.apple.com): only in live mode, with the user's own key, called from the device.",
  "- Bonjour / local network: pairing with the user's own Mac on the same Wi-Fi only. No servers of ours.",
  "- npm package @ggaiteam/appstore-connect-mcp: the optional Mac-side bridge, open source (github.com/topcheer/appstore-connect-mcp).",
  "- No third-party AI, analytics, crash reporting, ads or payment services.",
  "",
  "REGIONAL DIFFERENCES",
  "None. One build, identical behaviour in every region, world-wide availability, en-US content.",
  "",
  "REGULATED INDUSTRY / THIRD-PARTY MATERIAL",
  "Not applicable: a developer tool using Apple's public App Store Connect API with the developer's own key; no regulated services or protected content. Sold to any developer on the public App Store (not a custom enterprise app).",
].filter(Boolean).join("\n");

function requireContact() {
  const missing = Object.entries(CONTACT).filter(([, v]) => !v).map(([k]) => k);
  if (missing.length) throw new Error(`missing App Review contact env: ${missing.join(", ")} (set ASC_REVIEW_FIRST/LAST/PHONE/EMAIL; phone must be +CC)`);
}

const p8 = fs.readFileSync(process.env.APP_STORE_CONNECT_P8_FILE, "utf8");
let token;
function auth() {
  if (!token) {
    const now = Math.floor(Date.now() / 1000);
    token = jwt.sign({ iss: process.env.APP_STORE_CONNECT_ISSUER_ID, iat: now, exp: now + 1100, aud: "appstoreconnect-v1" }, p8, {
      algorithm: "ES256", header: { kid: process.env.APP_STORE_CONNECT_KEY_ID, typ: "JWT" },
    });
  }
  return token;
}
const BASE = "https://api.appstoreconnect.apple.com";
async function api(method, p, body) {
  const r = await fetch(BASE + p, {
    method,
    headers: { Authorization: `Bearer ${auth()}`, Accept: "application/json", ...(body ? { "Content-Type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await r.text();
  const j = text ? JSON.parse(text) : null;
  if (!r.ok) throw new Error(`${method} ${p} → ${r.status}\n${JSON.stringify(j?.errors ?? j, null, 2)}`);
  return j;
}
const included = (j, type, id) => j.included?.find((x) => x.type === type && x.id === id);

async function ensureCopyright() {
  const v = await api("GET", `/v1/appStoreVersions/${VERSION}`);
  if (v.data.attributes.copyright === COPYRIGHT) return;
  await api("PATCH", `/v1/appStoreVersions/${VERSION}`, { data: { type: "appStoreVersions", id: VERSION, attributes: { copyright: COPYRIGHT } } });
  console.log("copyright set:", JSON.stringify(COPYRIGHT));
}

// Apple requires contentRightsDeclaration on the APP before a version can be added to a
// submission (409 "must provide contentRightsDeclaration" on reviewSubmissionItems; the
// attribute lives on /v1/apps/{id}, not on appInfos/appStoreVersions). Neither Hub ships
// third-party content; set it only when missing, never override an owner's explicit choice.
async function ensureContentRights() {
  const a = await api("GET", `/v1/apps/${APP}?fields[apps]=contentRightsDeclaration`);
  const cur = a.data.attributes.contentRightsDeclaration;
  if (cur) return;
  await api("PATCH", `/v1/apps/${APP}`, { data: { type: "apps", id: APP, attributes: { contentRightsDeclaration: "DOES_NOT_USE_THIRD_PARTY_CONTENT" } } });
  console.log("contentRightsDeclaration: unset → DOES_NOT_USE_THIRD_PARTY_CONTENT");
}

async function upsertLocalization() {
  await ensureCopyright();
  // Find (or create) the en-US version localization.
  let locId;
  const locs = await api("GET", `/v1/appStoreVersions/${VERSION}/appStoreVersionLocalizations`);
  const en = locs.data.find((l) => l.attributes.locale === "en-US");
  if (en) locId = en.id;
  else {
    const created = await api("POST", "/v1/appStoreVersionLocalizations", {
      data: { type: "appStoreVersionLocalizations", attributes: { locale: "en-US" }, relationships: { appStoreVersion: { data: { type: "appStoreVersions", id: VERSION } } } },
    });
    locId = created.data.id;
  }
  const meta = JSON.parse(fs.readFileSync(new URL(MS ? "./listing-ms.json" : PLAY ? "./listing-play.json" : "./listing.json", import.meta.url), "utf8"));
  await api("PATCH", `/v1/appStoreVersionLocalizations/${locId}`, {
    data: {
      type: "appStoreVersionLocalizations", id: locId,
      attributes: {
        description: meta.description, keywords: meta.keywords, promotionalText: meta.promotionalText,
        supportUrl: `${REPO}/issues`, marketingUrl: REPO,
        // whatsNew is rejected (409 STATE_ERROR) on an app's first version.
      },
    },
  });
  console.log("version localization", locId, "written");
  // whatsNew is left to `whatsnew`: a new version inherits the previous text and must replace it.

  // Privacy policy URL lives on the appInfo localization.
  const infos = await api("GET", `/v1/appInfos/${APP_INFO}/appInfoLocalizations`);
  const enInfo = infos.data.find((l) => l.attributes.locale === "en-US");
  if (enInfo) {
    await api("PATCH", `/v1/appInfoLocalizations/${enInfo.id}`, {
      data: { type: "appInfoLocalizations", id: enInfo.id, attributes: { privacyPolicyUrl: `${REPO}/blob/main/docs/privacy-policy.md`, subtitle: SUBTITLE } },
    });
    console.log("privacy policy URL written on", enInfo.id);
  } else {
    await api("POST", "/v1/appInfoLocalizations", {
      data: { type: "appInfoLocalizations", attributes: { locale: "en-US", privacyPolicyUrl: `${REPO}/blob/main/docs/privacy-policy.md`, subtitle: SUBTITLE }, relationships: { appInfo: { data: { type: "appInfos", id: APP_INFO } } } },
    });
    console.log("appInfo localization created with privacy policy URL");
  }
}

async function whatsNewStep() {
  const meta = JSON.parse(fs.readFileSync(new URL(MS ? "./listing-ms.json" : PLAY ? "./listing-play.json" : "./listing.json", import.meta.url), "utf8"));
  if (!meta.whatsNew) throw new Error("listing*.json has no whatsNew");
  const locs = await api("GET", `/v1/appStoreVersions/${VERSION}/appStoreVersionLocalizations`);
  const en = locs.data.find((l) => l.attributes.locale === "en-US");
  if (!en) throw new Error("no en-US version localization; run `text` first");
  await api("PATCH", `/v1/appStoreVersionLocalizations/${en.id}`, {
    data: { type: "appStoreVersionLocalizations", id: en.id, attributes: { whatsNew: meta.whatsNew } },
  });
  console.log("whatsNew written on", en.id, `(${meta.whatsNew.length} chars)`);
}

async function category() {
  const cats = await api("GET", "/v1/appCategories?limit=200");
  const byId = (id) => cats.data.find((c) => c.id === id);
  const primary = byId("DEVELOPER_TOOLS"), secondary = byId("PRODUCTIVITY");
  const rel = {};
  if (primary) rel.primaryCategory = { data: { type: "appCategories", id: primary.id } };
  if (secondary) rel.secondaryCategory = { data: { type: "appCategories", id: secondary.id } };
  await api("PATCH", `/v1/appInfos/${APP_INFO}`, { data: { type: "appInfos", id: APP_INFO, relationships: rel } });
  console.log("categories:", primary?.id, "+", secondary?.id);

  // Age rating: the whole questionnaire must be sent.
  const decl = await api("GET", `/v1/appInfos/${APP_INFO}/ageRatingDeclaration`);
  const d = decl.data;
  // Exactly the questionnaire attributes the catalog lists for this resource.
  const none = "NONE";
  const attributes = {
    alcoholTobaccoOrDrugUseOrReferences: none, contests: none, gamblingSimulated: none, medicalOrTreatmentInformation: none,
    profanityOrCrudeHumor: none, sexualContentGraphicAndNudity: none, sexualContentOrNudity: none, horrorOrFearThemes: none,
    matureOrSuggestiveThemes: none, violenceCartoonOrFantasy: none, violenceRealisticProlongedGraphicOrSadistic: none,
    violenceRealistic: none, gunsOrOtherWeapons: none,
    ageRatingOverrideV2: "NONE", koreaAgeRatingOverride: "NONE",
    gambling: false, advertising: false, unrestrictedWebAccess: false, parentalControls: false, lootBox: false,
    messagingAndChat: false, userGeneratedContent: false, ageAssurance: false, healthOrWellnessTopics: false,
    // Added by Apple after OpenAPI 4.4 (the live API rejects the PATCH with
    // 409 ATTRIBUTE.REQUIRED 'socialMedia' when they are omitted). All false: no social,
    // dating or location features in either Hub.
    socialMedia: false, socialMediaAgeRestricted: false, datingAndRelationships: false, sharedLocation: false,
  };
  await api("PATCH", `/v1/ageRatingDeclarations/${d.id}`, { data: { type: "ageRatingDeclarations", id: d.id, attributes } });
  console.log("age rating declaration updated");
}

async function review() {
  requireContact();
  if (NOTES.length > 4000) throw new Error(`notes are ${NOTES.length} chars; Apple's limit is 4000`);
  let detail = await api("GET", `/v1/appStoreVersions/${VERSION}/appStoreReviewDetail`);
  if (!detail.data) {
    detail = await api("POST", "/v1/appStoreReviewDetails", {
      data: { type: "appStoreReviewDetails", attributes: { ...CONTACT, demoAccountRequired: false }, relationships: { appStoreVersion: { data: { type: "appStoreVersions", id: VERSION } } } },
    });
  }
  const r = detail.data;
  await api("PATCH", `/v1/appStoreReviewDetails/${r.id}`, {
    data: {
      type: "appStoreReviewDetails", id: r.id,
      attributes: { ...CONTACT, notes: NOTES, demoAccountRequired: false },
    },
  });
  console.log("review detail written (notes", NOTES.length, "chars)");

  // Attach the processed build of THIS platform (a universal app has an iOS and a macOS
  // build with the same marketing version; without the platform filter the newest one won).
  // ASC_PRERELEASE_VERSION is the marketing version (1.0.4), not the build number: the newest
  // processed build of that version on this platform is attached. ASC_BUILD_VERSION is the old name.
  const buildVersion = process.env.ASC_PRERELEASE_VERSION ?? process.env.ASC_BUILD_VERSION ?? "1.0.0";
  const builds = await api("GET", `/v1/builds?filter[app]=${APP}&filter[preReleaseVersion.version]=${buildVersion}&filter[preReleaseVersion.platform]=${PLATFORM}&sort=-uploadedDate&limit=1`);
  const build = builds.data[0];
  await api("PATCH", `/v1/appStoreVersions/${VERSION}`, { data: { type: "appStoreVersions", id: VERSION, relationships: { build: { data: { type: "builds", id: build.id } } } } });
  console.log("build attached:", build.id, build.attributes.version, build.attributes.processingState);
}

async function shots(locale, displayType, ...files) {
  const locs = await api("GET", `/v1/appStoreVersions/${VERSION}/appStoreVersionLocalizations`);
  const loc = locs.data.find((l) => l.attributes.locale === locale);
  const sets = await api("GET", `/v1/appStoreVersionLocalizations/${loc.id}/appScreenshotSets?include=appScreenshots`);
  let set = sets.data.find((s) => s.attributes.screenshotDisplayType === displayType);
  if (!set) {
    const created = await api("POST", "/v1/appScreenshotSets", {
      data: { type: "appScreenshotSets", attributes: { screenshotDisplayType: displayType }, relationships: { appStoreVersionLocalization: { data: { type: "appStoreVersionLocalizations", id: loc.id } } } },
    });
    set = created.data;
    console.log("created set", set.id, displayType);
  }
  // Remove the screenshots already in THIS set (idempotent re-runs). Never delete via
  // `included`, which lists screenshots of every set in the localization.
  for (const old of set.relationships?.appScreenshots?.data ?? []) {
    await api("DELETE", `/v1/appScreenshots/${old.id}`);
  }
  const ids = [];
  console.log("uploading", files.length, "files:", files.map((f) => path.basename(f)).join(", "));
  for (const f of files) {
    if (!fs.statSync(f).isFile()) throw new Error(`not a file: ${f}`);
    const bytes = fs.readFileSync(f);
    const fileName = path.basename(f);
    const md5 = crypto.createHash("md5").update(bytes).digest("hex");
    const res = await api("POST", "/v1/appScreenshots", {
      data: { type: "appScreenshots", attributes: { fileName, fileSize: bytes.length }, relationships: { appScreenshotSet: { data: { type: "appScreenshotSets", id: set.id } } } },
    });
    const shot = res.data;
    const ops = shot.attributes.uploadOperations;
    for (const op of ops) {
      const chunk = bytes.subarray(op.offset, op.offset + op.length);
      // requestHeaders is an array of {name, value}; fetch needs a plain object.
      const headers = Object.fromEntries((op.requestHeaders ?? []).map((h) => [h.name, h.value]));
      const up = await fetch(op.url, { method: op.method, headers, body: chunk });
      if (!up.ok) throw new Error(`upload ${fileName} @${op.offset} → ${up.status} ${await up.text()}`);
    }
    await api("PATCH", `/v1/appScreenshots/${shot.id}`, {
      data: { type: "appScreenshots", id: shot.id, attributes: { uploaded: true, sourceFileChecksum: md5 } },
    });
    ids.push(shot.id);
    console.log("uploaded", displayType, fileName, bytes.length, "bytes →", shot.id);
  }
  // Keep the intended order.
  await api("PATCH", `/v1/appScreenshotSets/${set.id}/relationships/appScreenshots`, { data: ids.map((id) => ({ type: "appScreenshots", id })) });
  // Poll delivery state.
  for (let i = 0; i < 30; i++) {
    const s = await api("GET", `/v1/appScreenshotSets/${set.id}/appScreenshots`);
    const states = s.data.map((x) => x.attributes.assetDeliveryState?.state);
    if (states.every((x) => x === "COMPLETE")) { console.log("delivery COMPLETE for", states.length, "screenshots"); break; }
    if (states.some((x) => x === "FAILED")) throw new Error("asset delivery FAILED: " + JSON.stringify(s.data.map((x) => x.attributes.assetDeliveryState)));
    await new Promise((r) => setTimeout(r, 4000));
  }
}

async function audit() {
  const get = async (p) => { const r = await fetch(BASE + p, { headers: { Authorization: `Bearer ${auth()}` } }); const j = await r.json(); return r.ok ? j : { err: r.status, errors: j.errors }; };
  const v = await get(`/v1/appStoreVersions/${VERSION}?include=build`);
  const b = v.included?.find((x) => x.type === "builds");
  console.log("VERSION:", v.data?.attributes?.versionString, v.data?.attributes?.appStoreState, "| releaseType:", v.data?.attributes?.releaseType, "| copyright:", JSON.stringify(v.data?.attributes?.copyright), "| build:", b ? `${b.attributes.version} ${b.attributes.processingState} expired=${b.attributes.expired}` : "<none>");
  const ai = await get(`/v1/appInfos/${APP_INFO}?include=primaryCategory,secondaryCategory`);
  console.log("APPINFO:", ai.data?.attributes?.appStoreState, "| copyright:", JSON.stringify(ai.data?.attributes?.copyright), "| ageRating:", ai.data?.attributes?.appStoreAgeRating, "| cats:", ai.included?.map((c) => c.id).join(" + ") ?? "<none>");
  const ps = await get(`/v1/apps/${APP}/appPriceSchedule?include=manualPrices`);
  const schedId = ps.data?.id;
  const rel = schedId ? await get(`/v1/appPriceSchedules/${schedId}/manualPrices?include=appPricePoint`) : null;
  for (const pr of rel?.data ?? []) {
    const pt = (rel.included ?? []).find((x) => x.type === "appPricePoints" && x.id === pr.relationships?.appPricePoint?.data?.id);
    console.log("PRICE:", pr.attributes?.manual ? "manual" : "auto", "→", pt?.attributes?.customerPrice ?? "?", pt?.attributes?.proceeds ?? "", "| territory:", pt?.relationships?.territory?.data?.id ?? "?", "| start:", pr.attributes?.startDate);
  }
  if (!ps.data) console.log("PRICE: <no schedule - set the first price in App Store Connect UI>");
  // App Privacy (data collection) is NOT exposed by the public API (v4.4) — UI only.
  const locs = await get(`/v1/appStoreVersions/${VERSION}/appStoreVersionLocalizations`);
  for (const l of locs.data ?? []) {
    const at = l.attributes;
    console.log("LOC", at.locale, "desc:", at.description?.length, "kw:", at.keywords, "support:", at.supportUrl, "mkt:", at.marketingUrl, "whatsNew:", at.whatsNew);
    const sets = await get(`/v1/appStoreVersionLocalizations/${l.id}/appScreenshotSets?include=appScreenshots`);
    for (const s of sets.data ?? []) console.log("  SET", s.attributes.screenshotDisplayType, "shots:", s.relationships?.appScreenshots?.data?.length ?? 0);
  }
  const il = await get(`/v1/appInfos/${APP_INFO}/appInfoLocalizations`);
  for (const l of il.data ?? []) console.log("INFOLOC", l.attributes.locale, "name:", l.attributes.name, "| subtitle:", l.attributes.subtitle, "| privacy:", l.attributes.privacyPolicyUrl);
  const rd = await get(`/v1/appStoreVersions/${VERSION}/appStoreReviewDetail`);
  const r = rd.data?.attributes ?? {};
  console.log("REVIEW: contact:", r.contactFirstName, r.contactLastName, r.contactPhone, r.contactEmail, "| demoAcctReq:", r.demoAccountRequired, "| notes:", r.notes?.length);
}

// beta → wait for the newest build to process, then distribute it to the internal TestFlight group
// (physical-device installs for QA / the App Review screen recording).
async function beta() {
  const market = process.env.ASC_MARKETING_VERSION ?? "1.0.0";
  // Wait for THIS build number, not merely the newest VALID one (a fresh upload is not listed
  // for a few minutes, so the previous build would otherwise be picked).
  const expected = process.env.ASC_BUILD_NUMBER;
  let build;
  for (let i = 0; i < 80; i++) {
    const r = await api("GET", `/v1/builds?filter[app]=${APP}&filter[preReleaseVersion.version]=${market}&sort=-uploadedDate&limit=10`);
    const list = r.data ?? [];
    build = expected ? list.find((b) => String(b.attributes.version) === String(expected)) : list[0];
    const st = build?.attributes.processingState;
    if (!build) { if (i % 4 === 0) console.log(`waiting for build ${expected ?? "?"} to appear in App Store Connect`); }
    else if (st === "VALID") break;
    else if (st === "FAILED" || st === "INVALID") throw new Error(`build ${build.id} processingState ${st}`);
    else if (i % 4 === 0) console.log("waiting for processing:", st);
    await new Promise((res) => setTimeout(res, 15000));
  }
  if (!build) throw new Error(`build ${expected ?? "(latest)"} never appeared`);
  if (expected && String(build.attributes.version) !== String(expected)) throw new Error(`newest build is ${build.attributes.version}, expected ${expected}`);
  console.log("build", build.attributes.version, build.attributes.processingState, build.id);

  // TestFlight app info is required before a build can be handed to testers.
  const bl = await api("GET", `/v1/apps/${APP}/betaAppLocalizations`);
  if (!bl.data?.some((l) => l.attributes.locale === "en-US")) {
    await api("POST", "/v1/betaAppLocalizations", {
      data: { type: "betaAppLocalizations", attributes: { locale: "en-US", description: "ASC Hub runs an App Store Connect (MCP) server on your iPhone for the AI agents on your Mac.", feedbackEmail: "support@ggcode.dev" }, relationships: { app: { data: { type: "apps", id: APP } } } },
    });
    console.log("created beta app localization (en-US)");
  }

  const groups = await api("GET", `/v1/betaGroups?filter[app]=${APP}`);
  const internal = groups.data.filter((g) => g.attributes.isInternalGroup);
  const external = groups.data.filter((g) => !g.attributes.isInternalGroup);
  // Live-verified: internal groups reject build assignment ("Cannot add internal group to a
  // build") - account holders/admins see every valid build in TestFlight automatically.
  for (const g of process.env.ASC_BETA_EXTERNAL === "1" ? external : []) {
    await api("POST", `/v1/betaGroups/${g.id}/relationships/builds`, { data: [{ type: "builds", id: build.id }] });
  }

  const whatsNew = process.env.ASC_BETA_WHATS_NEW ?? (MS
    ? "First TestFlight build of MS Store Hub 1.0: Today / Activity / Reference with the Microsoft Store submission API catalog, offline Demo Mode in Settings, and generated code."
    : PLAY
    ? "First TestFlight build of Play Console Hub 1.0: Today / Activity / Reference with next steps for a Play package, offline Demo Mode in Settings, and generated code for the Google Play Developer API."
    : "First TestFlight build of ASC Hub 1.0: Today / Activity / Reference, offline Demo Mode in Settings, and generated code for 1,216 App Store Connect operations.");
  const bls = await api("GET", `/v1/builds/${build.id}/betaBuildLocalizations`);
  const en = bls.data?.find((l) => l.attributes.locale === "en-US");
  if (en) await api("PATCH", `/v1/betaBuildLocalizations/${en.id}`, { data: { type: "betaBuildLocalizations", id: en.id, attributes: { whatsNew } } });
  else await api("POST", "/v1/betaBuildLocalizations", { data: { type: "betaBuildLocalizations", attributes: { locale: "en-US", whatsNew }, relationships: { build: { data: { type: "builds", id: build.id } } } } });
  console.log("distributed to internal group(s):", internal.map((g) => g.attributes.name).join(", "), "| what to test written");
}

// attach <file> → App Review attachment on the reviewDetail (e.g. the physical-device recording).
async function attach(file) {
  const detail = await api("GET", `/v1/appStoreVersions/${VERSION}/appStoreReviewDetail`);
  if (!detail.data) throw new Error("no reviewDetail yet; run `review` first");
  const bytes = fs.readFileSync(file);
  const fileName = path.basename(file);
  const md5 = crypto.createHash("md5").update(bytes).digest("hex");
  const res = await api("POST", "/v1/appStoreReviewAttachments", {
    data: { type: "appStoreReviewAttachments", attributes: { fileName, fileSize: bytes.length }, relationships: { appStoreReviewDetail: { data: { type: "appStoreReviewDetails", id: detail.data.id } } } },
  });
  const a = res.data;
  for (const op of a.attributes.uploadOperations ?? []) {
    const headers = Object.fromEntries((op.requestHeaders ?? []).map((h) => [h.name, h.value]));
    const up = await fetch(op.url, { method: op.method, headers, body: bytes.subarray(op.offset, op.offset + op.length) });
    if (!up.ok) throw new Error(`upload ${fileName} @${op.offset} → ${up.status} ${await up.text()}`);
  }
  await api("PATCH", `/v1/appStoreReviewAttachments/${a.id}`, { data: { type: "appStoreReviewAttachments", id: a.id, attributes: { uploaded: true, sourceFileChecksum: md5 } } });
  for (let i = 0; i < 20; i++) {
    const st = (await api("GET", `/v1/appStoreReviewAttachments/${a.id}`)).data.attributes.assetDeliveryState;
    if (st?.state === "COMPLETE") { console.log("attached", fileName, bytes.length, "bytes →", a.id); return; }
    if (st?.state === "FAILED") throw new Error(`attachment failed: ${JSON.stringify(st.errors)}`);
    await new Promise((r) => setTimeout(r, 3000));
  }
  console.log("uploaded", fileName, "but state did not reach COMPLETE yet; id", a.id);
}

// Submits (or RE-submits) version VERSION for App Review.
// Live-verified flow after a rejection: the version stays attached to the rejected submission
// (state UNRESOLVED_ISSUES, item REJECTED), so adding it to a NEW submission fails with
// STATE_ERROR.ITEM_PART_OF_ANOTHER_SUBMISSION - the fix is to PATCH the submission that already
// holds the version. Right after metadata/build changes Apple answers 409 "Version is not ready
// to be submitted yet, please try again later", so submission is retried with backoff.
// That answer can also be permanent (2026-12-09, ASC Hub for Mac 1.0 after its first rejection:
// the Mac app record stayed WAITING_FOR_REVIEW): the submitted item cannot be deleted
// (409 "Item was already submitted"), but cancelling the submission releases the version; it is
// then added to an open empty submission of the same platform and that one is submitted.
async function submit() {
  const v = await api("GET", `/v1/appStoreVersions/${VERSION}`);
  const state = v.data.attributes.appStoreState;
  console.log("version", v.data.attributes.versionString, state);
  // The version knows its platform. With VERSION overridden (ASC_VERSION) PLATFORM is still the
  // hub's default (IOS): on 2026-12-09 that picked a leftover empty IOS submission for a Mac
  // version and adding it failed "Supported platforms are not compatible with this submission".
  const platform = v.data.attributes.platform ?? PLATFORM;
  await ensureCopyright();
  await ensureContentRights();
  // PREPARE_FOR_SUBMISSION is the normal "ready to add for review" state; the others are
  // re-submission states listed in skills/submit-for-review.
  if (!/PREPARE_FOR_SUBMISSION|READY_FOR_REVIEW|PREORDER_READY_FOR_REVIEW|DEVELOPER_REJECTED|REJECTED|REPLACED_WITH_NEW_DEVELOPER_REJECTED_VERSION/.test(state)) {
    throw new Error(`version state ${state} is not submittable; run \`audit\` and fix metadata first`);
  }

  // Which submission already holds this version? Keep the first open EMPTY one as a
  // fallback: Apple caps concurrent submissions per app (CONCURRENT_REVIEW_SUBMISSION_LIMIT_EXCEEDED,
  // 5 on 2026-12-04) and an empty submission can be neither cancelled nor deleted through the
  // API, so every failed attempt that creates a new one burns a slot for good. Reuse instead.
  const all = await api("GET", `/v1/reviewSubmissions?filter[platform]=${platform}&filter[app]=${APP}&limit=50`);
  let holder = null;
  let empty = null;
  for (const s of all.data ?? []) {
    if (!/READY_FOR_REVIEW|UNRESOLVED_ISSUES/.test(s.attributes.state)) continue;
    // `include=appStoreVersion`: without it an item carries no relationships.appStoreVersion.data,
    // so the holder was never recognised (2026-12-09) and the version went to the empty one.
    const items = await api("GET", `/v1/reviewSubmissions/${s.id}/items?include=appStoreVersion`);
    if ((items.data ?? []).some((it) => it.relationships?.appStoreVersion?.data?.id === VERSION)) { holder = s; break; }
    if (!empty && (items.data ?? []).length === 0) empty = s;
  }

  if (!holder) {
    if (empty) {
      holder = empty;
      console.log("reusing open empty review submission", holder.id, "(avoids the concurrent-submission cap)");
    } else {
      holder = (await api("POST", "/v1/reviewSubmissions", {
        data: { type: "reviewSubmissions", attributes: { platform }, relationships: { app: { data: { type: "apps", id: APP } } } },
      })).data;
      console.log("created review submission", holder.id);
    }
    await api("POST", "/v1/reviewSubmissionItems", {
      data: { type: "reviewSubmissionItems", relationships: { reviewSubmission: { data: { type: "reviewSubmissions", id: holder.id } }, appStoreVersion: { data: { type: "appStoreVersions", id: VERSION } } } },
    });
    console.log("added version to", holder.id);
  } else {
    console.log("submission already holds this version:", holder.id, holder.attributes.state);
  }

  // Cancels a rejected submission that keeps answering "not ready" and moves the version to
  // another submission of the same platform (an open empty one, else a new one). Returns it.
  async function releaseRejected(stuck) {
    console.log("the rejected submission does not take the version again; cancelling", stuck.id, "and moving the version");
    await api("PATCH", `/v1/reviewSubmissions/${stuck.id}`, {
      data: { type: "reviewSubmissions", id: stuck.id, attributes: { canceled: true } },
    });
    await new Promise((r) => setTimeout(r, 10000));
    const open = await api("GET", `/v1/reviewSubmissions?filter[platform]=${platform}&filter[app]=${APP}&limit=50`);
    let next = null;
    for (const s of open.data ?? []) {
      if (s.id === stuck.id || s.attributes.state !== "READY_FOR_REVIEW") continue;
      const its = await api("GET", `/v1/reviewSubmissions/${s.id}/items`);
      if ((its.data ?? []).length === 0) { next = s; break; }
    }
    if (next) {
      console.log("reusing open empty review submission", next.id);
    } else {
      next = (await api("POST", "/v1/reviewSubmissions", {
        data: { type: "reviewSubmissions", attributes: { platform }, relationships: { app: { data: { type: "apps", id: APP } } } },
      })).data;
      console.log("created review submission", next.id);
    }
    await api("POST", "/v1/reviewSubmissionItems", {
      data: { type: "reviewSubmissionItems", relationships: { reviewSubmission: { data: { type: "reviewSubmissions", id: next.id } }, appStoreVersion: { data: { type: "appStoreVersions", id: VERSION } } } },
    });
    console.log("added version to", next.id);
    return next;
  }

  let done;
  let moved = false;
  for (let attempt = 1; attempt <= 30; attempt++) {
    try {
      done = (await api("PATCH", `/v1/reviewSubmissions/${holder.id}`, {
        data: { type: "reviewSubmissions", id: holder.id, attributes: { submitted: true } },
      })).data;
      break;
    } catch (e) {
      const transient = /not ready to be submitted|try again later/i.test(e.message);
      if (!transient) {
        if (/state does not allow adding more items/i.test(e.message) || /ITEM_PART_OF_ANOTHER_SUBMISSION/.test(e.message)) {
          throw new Error(`${e.message}\n\nA submission that holds this version must be updated, not replaced; ` +
            `check \`/v1/reviewSubmissions?filter[app]=${APP}\` and its items.`);
        }
        throw e;
      }
      // Five "not ready" answers in a row on a rejected submission is the stuck case, not
      // propagation (2026-12-09: 30 attempts over 10 minutes with version and build complete).
      if (!moved && attempt > 5 && holder.attributes?.state === "UNRESOLVED_ISSUES") {
        moved = true;
        holder = await releaseRejected(holder);
        continue;
      }
      if (attempt % 3 === 1) console.log(`attempt ${attempt}: version not ready yet, retrying in 20s`);
      await new Promise((r) => setTimeout(r, 20000));
    }
  }
  if (!done) throw new Error("submission still not accepted after retries; try again later");
  console.log("submitted →", done.attributes.state);
  const items = await api("GET", `/v1/reviewSubmissions/${holder.id}/items`);
  for (const it of items.data ?? []) console.log("  item", it.attributes.state, it.relationships?.appStoreVersion?.data?.id === VERSION ? "version" : "");
  console.log("VERSION NOW:", (await api("GET", `/v1/appStoreVersions/${VERSION}`)).data.attributes.appStoreState);
}

// `--play` / `--ms` are position-independent flags (read above via argv.includes), so
// strip them before dispatch: otherwise `--play shots ...` makes step="--play" and the
// optional chaining below exits 0 silently without uploading anything.
const [step, ...args] = process.argv.slice(2).filter((a) => a !== "--play" && a !== "--ms");
const steps = { text: upsertLocalization, whatsnew: whatsNewStep, category, review, shots, audit, submit, beta, attach };
if (!steps[step]) {
  console.error(`unknown step ${JSON.stringify(step)}; expected one of: ${Object.keys(steps).join(", ")}`);
  process.exit(2);
}
await steps[step](...args);
