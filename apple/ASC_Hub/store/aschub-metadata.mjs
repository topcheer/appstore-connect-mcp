#!/usr/bin/env node
// aschub-metadata.mjs - write the ASC Hub App Store listing through the API.
// Usage: node aschub-metadata.mjs <step> [...args]
//   text        → en-US localization (description, keywords, promo, URLs) + privacy policy URL
//   category    → primary/secondary categories + age rating questionnaire
//   review      → review notes + demo hint + attach build 1.0.0 (1)
//   shots <lang> <displayType> <files...> → screenshot set + uploads
//   audit       → print submission readiness (version, build, price, localization, shots, review)
//   submit      → reviewSubmission + item + submitted:true (run audit first; UI-only prerequisites:
//                 App Privacy "Data Not Collected" + active Paid Apps Agreement must be done by the owner)
// Env: APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _P8_FILE; review also needs ASC_REVIEW_FIRST/_LAST/_PHONE/_EMAIL
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const jwt = require("jsonwebtoken");

const APP = "6840640117";
const VERSION = "d375b62a-c482-462c-bee1-5a583887a975";
const APP_INFO = "f5e3758a-96e6-4c90-a279-ebb2479dcdac";
const REPO = "https://github.com/topcheer/appstore-connect-mcp";
// App Store subtitle (max 30 characters).
const SUBTITLE = "App Store Connect MCP server";
// Required by App Review on the appStoreVersion (409 'copyright' on submit otherwise).
const COPYRIGHT = process.env.ASC_COPYRIGHT ?? "2026 Junjun Zhang";
// App Review contact. Apple requires all four fields (and a `+CC` phone) on the first
// write to a reviewDetail; PATCHes that omit any of them fail with 409 ATTRIBUTE.REQUIRED.
// Supplied via env (not committed): ASC_REVIEW_FIRST / _LAST / _PHONE / _EMAIL.
const CONTACT = {
  contactFirstName: process.env.ASC_REVIEW_FIRST, contactLastName: process.env.ASC_REVIEW_LAST,
  contactPhone: process.env.ASC_REVIEW_PHONE, contactEmail: process.env.ASC_REVIEW_EMAIL,
};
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
  const meta = JSON.parse(fs.readFileSync(new URL("./listing.json", import.meta.url), "utf8"));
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
  };
  await api("PATCH", `/v1/ageRatingDeclarations/${d.id}`, { data: { type: "ageRatingDeclarations", id: d.id, attributes } });
  console.log("age rating declaration updated");
}

async function review() {
  requireContact();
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
      attributes: {
        ...CONTACT,
        notes: "No sign-in required. The app is a local App Store Connect API (MCP) server for developers.\n\nTo review without an App Store Connect API key: open Settings → enable Demo mode. Today shows the server status and 'Next steps'; Activity lists API calls; Reference lists all operations and recipes with generated code. With Demo mode on, run the bridge (npx @ggaiteam/appstore-connect-mcp --mobile) on a Mac on the same Wi‑Fi to see live calls in Activity.\n\nLive API calls need a Team Agent/App Manager App Store Connect API key (.p8); the reviewer is not expected to supply one.",
        demoAccountRequired: false,
      },
    },
  });
  console.log("review detail written");

  // Attach the processed build.
  const builds = await api("GET", `/v1/builds?filter[app]=${APP}&filter[preReleaseVersion.version]=1.0.0&sort=-uploadedDate&limit=1`);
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

// Follows skills/submit-for-review: reuse an open submission, never create one speculatively.
async function submit() {
  const v = await api("GET", `/v1/appStoreVersions/${VERSION}`);
  const state = v.data.attributes.appStoreState;
  console.log("version", v.data.attributes.versionString, state);
  await ensureCopyright();
  // PREPARE_FOR_SUBMISSION is the normal "ready to add for review" state; the others are
  // re-submission states listed in skills/submit-for-review.
  if (!/PREPARE_FOR_SUBMISSION|READY_FOR_REVIEW|PREORDER_READY_FOR_REVIEW|DEVELOPER_REJECTED|REJECTED|REPLACED_WITH_NEW_DEVELOPER_REJECTED_VERSION/.test(state)) {
    throw new Error(`version state ${state} is not submittable; run \`audit\` and fix metadata first`);
  }
  const open = await api("GET", `/v1/reviewSubmissions?filter[platform]=IOS&filter[app]=${APP}`);
  let sub = open.data.find((s) => /READY_FOR_REVIEW|UNRESOLVED_ISSUES/.test(s.attributes.state));
  if (!sub) {
    sub = (await api("POST", "/v1/reviewSubmissions", {
      data: { type: "reviewSubmissions", attributes: { platform: "IOS" }, relationships: { app: { data: { type: "apps", id: APP } } } },
    })).data;
    console.log("created review submission", sub.id);
  } else {
    console.log("reusing open review submission", sub.id, sub.attributes.state);
  }
  await api("POST", "/v1/reviewSubmissionItems", {
    data: { type: "reviewSubmissionItems", relationships: { reviewSubmission: { data: { type: "reviewSubmissions", id: sub.id } }, appStoreVersion: { data: { type: "appStoreVersions", id: VERSION } } } },
  });
  const done = await api("PATCH", `/v1/reviewSubmissions/${sub.id}`, {
    data: { type: "reviewSubmissions", id: sub.id, attributes: { submitted: true } },
  });
  console.log("submitted →", done.data.attributes.state);
  const items = await api("GET", `/v1/reviewSubmissions/${sub.id}/items`);
  for (const it of items.data ?? []) console.log("  item", it.attributes.state, it.relationships?.appStoreVersion?.data?.id === VERSION ? "version" : "");
}

const [step, ...args] = process.argv.slice(2);
const steps = { text: upsertLocalization, category, review, shots, audit, submit };
await steps[step]?.(...args);
