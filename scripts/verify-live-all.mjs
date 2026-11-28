#!/usr/bin/env node
/**
 * verify-live-all.mjs - Execute EVERY App Store Connect operation against a
 * dedicated test app and record what Apple actually does.
 *
 *   node scripts/verify-live-all.mjs --app <appId> [--out reports/live-all.json] [--skip-cleanup]
 *
 * How it builds requests (nothing is hand-written per operation):
 *   - bodies are generated from the request-body schema in tools.json
 *     (required attributes + name-aware fixtures, required relationships
 *     resolved from an id pool that grows as resources are created)
 *   - linkage bodies ({data:[{type,id}]}) get the target type from the sibling
 *     *_getToManyRelated operation's responseSchema or from relationship names
 *   - path `id` comes from the pool, preferring resources created in this run
 *   - DELETE is only issued for resources this run created (cleanup wave)
 *
 * Hard exclusions (recorded, never executed): anything that emails people
 * (users/userInvitations/betaTesters/betaTesterInvitations writes), deleting
 * the app itself or Apple-created core records, and Xcode Cloud / SCM writes.
 */
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { parseArgs } from "node:util";
import { randomBytes, createHash } from "node:crypto";
import { callApi } from "../dist/client.js";
import { parsePrivateKey, validateCredentials } from "../dist/auth.js";
import { loadTools } from "../dist/tools.js";

const { values: args } = parseArgs({
  options: {
    app: { type: "string" },
    out: { type: "string", default: "reports/live-all.json" },
    "skip-cleanup": { type: "boolean", default: false },
    only: { type: "string", default: "" }, // regex filter on operation names
    delay: { type: "string", default: "120" },
  },
});
if (!args.app) { console.error("usage: verify-live-all.mjs --app <appId>"); process.exit(2); }

const data = loadTools();
const byName = new Map(data.tools.map((t) => [t.name, t]));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TAG = `ASCMCP V${Date.now().toString(36).slice(-5)}`;
let creds;
{
  let pk = process.env.APP_STORE_CONNECT_PRIVATE_KEY || "";
  if (!pk && process.env.APP_STORE_CONNECT_P8_FILE) pk = readFileSync(process.env.APP_STORE_CONNECT_P8_FILE, "utf-8");
  creds = { issuerId: process.env.APP_STORE_CONNECT_ISSUER_ID || "", keyId: process.env.APP_STORE_CONNECT_KEY_ID || "", privateKey: pk ? parsePrivateKey(pk) : "" };
  try { validateCredentials(creds); } catch (e) { console.error(e.message); process.exit(1); }
}

// ── state ──────────────────────────────────────────────────────────────────
const APP = args.app;
const pool = { apps: APP };           // type -> id (prefer created)
const created = [];                   // [{type,id,name}] in creation order (cleanup reverse)
const links = [];                     // [{ownerType,ownerId,relType,targetType,targetIds,op}]
const results = [];                   // per-op records
const startedAt = new Date().toISOString();
const started = new Date();
const onlyRe = args.only ? new RegExp(args.only) : null;

const typeOf = (camel) => camel; // owner prefix already equals the JSON:API type for ops
const singularize = (s) => (s.endsWith("ies") ? s.slice(0, -3) + "y" : s.endsWith("s") ? s.slice(0, -1) : s);

// relationship-name -> target type, harvested from every create/update body schema
const relMap = new Map();
for (const t of data.tools) {
  if (!t.bodySchemaRef) continue;
  const d = data.bodySchemas[t.bodySchemaRef]?.data;
  for (const [k, v] of Object.entries(d?.relationships?.properties ?? {})) {
    const ty = v?.data?.type?.enum?.[0] ?? v?.data?.items?.type?.enum?.[0];
    if (ty) { relMap.set(k, ty); relMap.set(singularize(k), ty); }
  }
}
// singular resourceRef -> plural type, e.g. "Build" -> "builds"
const refMap = new Map();
for (const t of data.tools) {
  const ref = t.responseSchema?.data?.resourceRef;
  if (!ref) continue;
  const sing = ref[0].toLowerCase() + ref.slice(1);
  const cands = [sing + "s", sing + "es", sing];
  const hit = cands.find((c) => data.tools.some((x) => x.name.startsWith(c + "_")) || relMap.has(sing));
  if (hit) refMap.set(sing, relMap.get(sing) ?? hit);
}

function resolveRelType(tool) {
  const parts = tool.name.split("_");
  const relName = parts[1];
  if (relMap.has(relName)) return relMap.get(relName);
  if (relMap.has(singularize(relName))) return relMap.get(singularize(relName));
  const sib = byName.get(`${parts[0]}_${relName}_getToManyRelated`) ?? byName.get(`${parts[0]}_${relName}_getToOneRelated`);
  const ref = sib?.responseSchema?.data?.resourceRef;
  if (ref) { const sing = ref[0].toLowerCase() + ref.slice(1); if (refMap.has(sing)) return refMap.get(sing); }
  return null;
}

// ── request execution ──────────────────────────────────────────────────────
async function exec(tool, { id, query = {}, body, extra = {} } = {}) {
  if (!tool) { results.push({ name: extra.missingName ?? "(unknown)", method: "?", status: "skipped", error: "operation not in catalog" }); return { ok: false, error: "operation not in catalog" }; }
  if (onlyRe && !onlyRe.test(tool.name) && !extra.force) return { skipped: "filter" };
  const t0 = Date.now();
  const rec = { name: tool.name, method: tool.method, path: tool.path, kind: extra.kind ?? "", id: id ?? "", body: summarize(body) };
  try {
    const res = await callApi({ method: tool.method, path: tool.path, pathParams: id ? { id } : {}, queryParams: query, body, credentials: creds, ...(extra.accept ? { accept: extra.accept } : {}) });
    rec.status = "ok"; rec.ms = Date.now() - t0;
    rec.result = summarize(res);
    results.push(rec); await sleep(Number(args.delay));
    return { ok: true, res, rec };
  } catch (e) {
    rec.status = "error"; rec.http = e.status ?? null; rec.ms = Date.now() - t0;
    rec.error = String(e.message).replace(/\s+/g, " ").slice(0, 400);
    results.push(rec);
    if (e.status === 429) await sleep(3000); else await sleep(Number(args.delay));
    return { ok: false, status: e.status, error: e.message, rec };
  }
}
function summarize(v) {
  try {
    const d = v?.data;
    if (d?.type && d?.id) return { type: d.type, id: d.id, state: d.attributes?.state ?? d.attributes?.appStoreState ?? undefined };
    if (Array.isArray(d)) return { count: d.length };
    if (v?._binary) return { _binary: v._binary.contentType, size: v._binary.size };
    return undefined;
  } catch { return undefined; }
}
// JSON:API type aliases: endpoints name relationships differently from the resource types in the pool.
const TYPE_ALIAS = { appPrices: "appPricePoints", inAppPurchaseV2: "inAppPurchases", inAppPurchasePrices: "inAppPurchasePricePoints" };
const poolId = (type) => pool[type] ?? pool[TYPE_ALIAS[type] ?? ""];

const firstId = (res, type) => {
  const arr = [...(Array.isArray(res?.data) ? res.data : res?.data ? [res.data] : []), ...(res?.included ?? [])];
  const hit = arr.find((x) => x.type === type) ?? arr.find((x) => !type || x.type !== "apps");
  return hit?.id;
};

// ── fixtures ───────────────────────────────────────────────────────────────
let counter = 0;
const nextName = (prefix = "Verify") => `${TAG} ${prefix} ${++counter}`;
const ISO_DATE = new Date().toISOString().slice(0, 10);
const ENUM_PREF = ["IOS", "IOS_DEVELOPMENT", "IOS_DISTRIBUTION", "EN_US", "ACTIVE", "MANUAL", "VALID", "CONSUMABLE", "NON_CONSUMABLE", "ONE_MONTH", "MONTHLY", "FREE_TRIAL", "NEW", "HIGH", "NORMAL", "DAILY", "SUMMARY", "SALES", "FINANCIAL", "APP_IPHONE_67", "IPHONE_67", "PNG", "IMAGE", "SMALL", "PRIMARY", "zh-Hans", "en-US", "AUTO_RENEWABLE", "PAY_AS_YOU_GO", "LIVE_EVENT", "APPROPRIATE_FOR_ALL_USERS", "APP_STORE_REVIEW_REQUESTED", "DRAFT", "VISIBLE", "PUBLIC"];
const SPECIAL = {
  csrContent: () => makeCsr(),
  productId: () => `com.ascmcp.verify.${Date.now().toString(36)}.${++counter}`,
  offerId: () => `ASCVERIFY${Date.now().toString(36).toUpperCase()}${counter}`,
  identifier: () => `gg.ai.ascmcp.verify.${Date.now().toString(36)}.${++counter}`,
  udid: () => `00008030-${randomBytes(8).toString("hex").toUpperCase().slice(0, 16)}`,
  locale: () => "en-US", primaryLocale: () => "en-US",
  url: () => "https://httpbin.org/status/200",
  marketingUrl: () => "https://example.com/ascmcp/marketing", supportUrl: () => "https://example.com/ascmcp/support", privacyPolicyUrl: () => "https://example.com/ascmcp/privacy",
  fileName: () => "verify.png", fileSize: () => PNG.length, mimeType: () => "image/png",
  versionString: () => "1.0.1", cfBundleShortVersionString: () => "1.0.1", cfBundleVersion: () => "1",
  reviewNote: () => "Automated verification on a dedicated test app.", description: () => "Created by an automated verification run; safe to delete.", whatsNew: () => "Verification run.", keywords: () => "verify,ascmcp",
  customCode: () => `VERIFY${randomBytes(3).toString("hex").toUpperCase()}`,
  email: () => `ascmcp.verify.${Date.now().toString(36)}@example.com`,
  startDate: () => null, endDate: () => null, uploaded: () => true, sourceFileChecksum: () => createHash("md5").update(PNG).digest("hex"),
  eventTypes: () => ["APP_STORE_REVIEW_REQUESTED"],
};
function fixture(name, schema) {
  if (SPECIAL[name]) return SPECIAL[name]();
  if (schema?.enum?.length) return schema.enum.find((v) => ENUM_PREF.includes(v)) ?? schema.enum[0];
  switch (schema?.type) {
    case "boolean": return /enabled|sharable|visible|uploaded/i.test(name) ? true : false;
    case "integer": case "number": return schema.minimum ?? schema.maximum ?? 1;
    case "array": return schema.items?.enum?.length ? [schema.items.enum[0]] : schema.items?.type === "object" ? [fixtureObject(name, schema.items, true)] : ["verify"];
    case "object": return fixtureObject(name, schema, true);
    default:
      if (/name|title|reference/i.test(name)) return nextName(name.replace(/Name$|reference$/, "") || "item");
      if (/url/i.test(name)) return SPECIAL.url();
      if (/date/i.test(name)) return new Date().toISOString();
      if (/code|identifier/i.test(name)) return `V${counter}`;
      return "verify";
  }
}
function fixtureObject(name, schema, includeAll) {
  const out = {};
  const req = new Set(schema.required ?? []);
  const NAMEISH = /^(name|referenceName|title|locale|productId|offerId|identifier|cfBundleShortVersionString|cfBundleVersion|uti|assetType|previewType|screenshotDisplayType|certificateType|profileType|platform|inAppPurchaseType|subscriptionPeriod|phasedReleaseState|priority|purpose|deviceFamily|fileSize|fileName|mimeType|deepLink|minPlayers|maxPlayers)$/;
  for (const [k, v] of Object.entries(schema.properties ?? {})) {
    if (!includeAll && !req.has(k) && !NAMEISH.test(k)) continue;
    if (v?.nullable && !req.has(k) && !NAMEISH.test(k)) continue;
    out[k] = fixture(k, v);
  }
  return out;
}
// Minimal valid PNG (1x1) just to have bytes/size for reservations.
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==", "base64");
let CSR = null;
function makeCsr() {
  if (CSR) return CSR;
  try {
    execFileSync("openssl", ["req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-keyout", "/tmp/ascmcp-verify.key", "-out", "/tmp/ascmcp-verify.csr", "-subj", "/CN=ASCMCP Verify/O=ASCMCP"], { stdio: "ignore" });
    CSR = readFileSync("/tmp/ascmcp-verify.csr", "utf-8");
  } catch (e) { CSR = "-----BEGIN CERTIFICATE REQUEST-----\nMIIB\n-----END CERTIFICATE REQUEST-----\n"; }
  return CSR;
}

// body for create/update from schema
function buildBody(tool, id) {
  const bs = tool.bodySchemaRef ? data.bodySchemas[tool.bodySchemaRef] : null;
  const d = bs?.data;
  if (!d) return { body: undefined, why: "no body schema" };
  const type = d.type?.enum?.[0] ?? tool.name.split("_")[0];
  // linkage requests: data is a plain {type:string} or array of them
  const isLinkage = /Linkages?(Request)?$/.test(tool.bodySchemaRef ?? "") || (d.type?.type === "string" && !d.type?.enum);
  if (isLinkage) return { linkage: true, type };
  if (!d.attributes && !d.relationships) return { body: undefined, why: "empty data schema" };
  const body = { data: { type, ...(id ? { id } : {}) } };
  if (d.attributes?.properties) body.data.attributes = fixtureObject("attributes", d.attributes, tool.method === "POST" ? false : false);
  const rels = {};
  const relReq = new Set(d.relationships?.required ?? []);
  let missing = null;
  for (const [k, v] of Object.entries(d.relationships?.properties ?? {})) {
    const target = v?.data?.type?.enum?.[0] ?? v?.data?.items?.type?.enum?.[0];
    if (!target) continue;
    const tid = poolId(target);
    if (!tid) { if (relReq.has(k)) missing = target; continue; }
    rels[k] = v.kind === "toMany" || v.data?.items ? { data: [{ type: target, id: tid }] } : { data: { type: target, id: tid } };
  }
  if (Object.keys(rels).length) body.data.relationships = rels;
  if (missing) return { body, why: `no fixture for required relationship -> ${missing}` };
  return { body };
}

function learn(res) {
  const items = [...(Array.isArray(res?.data) ? res.data : res?.data ? [res.data] : []), ...(res?.included ?? [])];
  for (const it of items) if (it.type && it.id && it.type !== "apps" && !pool[it.type]) { pool[it.type] = it.id; if (it.type === "inAppPurchases") pool.inAppPurchasesV2 = it.id; }
}

/** Media resources: perform the returned uploadOperations against our PNG, then commit. */
async function uploadMedia(tool, res) {
  const d = res?.data;
  const ops = d?.attributes?.uploadOperations;
  const uploadId = d?.id, type = d?.type;
  if (!Array.isArray(ops) || ops.length === 0 || !uploadId) return { uploaded: false, why: "no uploadOperations" };
  const bytes = PNG;
  const attempts = [];
  for (const op of ops.slice(0, 20)) {
    const start = Number(op.offset ?? 0), len = Number(op.length ?? bytes.length);
    const chunk = bytes.subarray(start, start + len);
    const headers = Object.fromEntries(Object.entries(op.requestHeaders ?? {}).map(([k, v]) => [k, String(v)]));
    try {
      const up = await fetch(op.url, { method: op.method ?? "PUT", headers, body: chunk });
      attempts.push(up.status);
      if (!up.ok) break;
    } catch (e) { attempts.push(String(e.message).slice(0, 60)); break; }
  }
  const commit = byName.get(`${type}_updateInstance`);
  if (!commit) return { uploaded: false, why: `no commit op for ${type}`, attempts };
  const r = await exec(commit, { id: uploadId, body: { data: { type, id: uploadId, attributes: { uploaded: true, sourceFileChecksum: createHash("md5").update(bytes).digest("hex") } } }, extra: { kind: "media-commit" } });
  return { uploaded: r.ok, attempts, why: r.ok ? undefined : r.error };
}
async function discover() {
  console.error("discovering ids on the app...");
  for (const t of data.tools.filter((t) => t.name.startsWith("apps_") && t.name.endsWith("_getToManyRelated") && (!onlyRe || onlyRe.test(t.name)))) {
    const r = await exec(t, { id: APP, query: { limit: "5" }, extra: { kind: "discover" } });
    if (r.ok) learn(r.res);
  }
  for (const t of data.tools.filter((t) => t.name.endsWith("_getCollection") && t.method === "GET" && (!onlyRe || onlyRe.test(t.name)))) {
    const q = { limit: "5" };
    if (t.queryParams.some((p) => p.name === "filter[app]")) q["filter[app]"] = APP;
    const r = await exec(t, { query: q, extra: { kind: "discover" } });
    if (r.ok) learn(r.res);
  }
  // appInfo id doubles as the ageRatingDeclaration id; localizations hang off both
  pool.ageRatingDeclarations = pool.appInfos;
  if (pool.appInfos) {
    const r = await exec(byName.get("appInfos_appInfoLocalizations_getToManyRelated"), { id: pool.appInfos, query: { limit: "5" }, extra: { kind: "discover" } });
    if (r.ok) learn(r.res);
  }
  const ver = pool.appStoreVersions;
  if (ver) {
    const r = await exec(byName.get("appStoreVersions_appStoreVersionLocalizations_getToManyRelated"), { id: ver, query: { limit: "5" }, extra: { kind: "discover" } });
    if (r.ok) learn(r.res);
  }
  console.error("pool:", Object.keys(pool).sort().join(", "));
}

// (V2 aliases are applied in learn() as resources get created)

// ── exclusion policy ───────────────────────────────────────────────────────
const EXCLUDE_WRITE = /^(users|userInvitations|betaTesters|betaTesterInvitations|scm|ci(Products|BuildRuns|Workflows|Artifacts|MacOsVersions|XcodeVersions))_/
  .source;
function excluded(tool) {
  const n = tool.name;
  if (n === "apps_deleteInstance") return "deletes the app";
  if (/^(users|userInvitations|betaTesters|betaTesterInvitations)_/.test(n) && tool.method !== "GET") return "emails people / team access";
  if (/^(scmProviders|scmRepositories|scmGitReferences|scmPullRequests|ciProducts|ciBuildRuns|ciWorkflows|ciArtifacts)_/.test(n) && tool.method !== "GET") return "external SCM / Xcode Cloud";
  if (/customerReviewResponses_createInstance/.test(n)) return "public reply";
  if (tool.method === "DELETE" && /^(appStoreVersions|appInfos|appStoreVersionLocalizations|appInfoLocalizations|preReleaseVersions|builds)_deleteInstance/.test(n)) return "deletes Apple-created records";
  return null;
}

// ── waves ──────────────────────────────────────────────────────────────────
async function waveReads() {
  console.error("wave 1: all GET operations");
  for (const t of data.tools.filter((t) => t.method === "GET")) {
    if (onlyRe && !onlyRe.test(t.name)) continue;
    const declared = new Set(t.queryParams.map((p) => p.name));
    const q = {};
    if (declared.has("limit") && !/_getMetrics$/.test(t.name)) q.limit = "5";
    const pp = t.pathParams.map((p) => p.name);
    const accept = /perfPowerMetrics/.test(t.name) ? "*/*" : undefined;
    if (pp.length === 0) {
      if (declared.has("filter[app]") && t.name.endsWith("_getCollection")) q["filter[app]"] = APP;
      await exec(t, { query: q, extra: { kind: "read", accept } });
    } else if (pp.length === 1 && pp[0] === "id") {
      const owner = typeOf(t.name.split("_")[0]);
      const id = pool[owner] ?? poolId(owner);
      if (id) await exec(t, { id, query: q, extra: { kind: "read", accept } });
      else results.push({ name: t.name, method: "GET", path: t.path, status: "skipped", error: `no ${owner} on this app` });
    } else {
      results.push({ name: t.name, method: "GET", path: t.path, status: "skipped", error: `multi path params ${pp.join(",")}` });
    }
  }
}

async function waveCreates() {
  console.error("wave 2: createInstance (dependency passes)");
  const creates = data.tools.filter((t) => t.method === "POST" && t.name.endsWith("_createInstance") && !excluded(t) && (!onlyRe || onlyRe.test(t.name)));
  const done = new Set();
  const pending = new Map(); // name -> last 'why' (may resolve in a later pass)
  for (let pass = 0; pass < 6; pass++) {
    let progressed = false;
    for (const t of creates) {
      if (done.has(t.name)) continue;
      const { body, linkage, why } = buildBody(t);
      if (why) { pending.set(t.name, why); continue; }
      if (!body) { results.push({ name: t.name, method: t.method, kind: "create", status: "skipped", error: "no body" }); done.add(t.name); continue; }
      const r = await exec(t, { body, extra: { kind: "create" } });
      done.add(t.name); progressed = true;
      if (r.ok) {
        learn(r.res);
        const d = r.res?.data;
        if (d?.id && d?.type && d.type !== "apps") {
          pool[d.type] = d.id; // created resources win for subsequent owner picks
          if (d.type === "inAppPurchases") pool.inAppPurchasesV2 = d.id;
          created.push({ type: d.type, id: d.id, name: t.name });
          if (/screenshot|preview|image/i.test(d.type) && r.res?.data?.attributes?.uploadOperations) {
            const up = await uploadMedia(t, r.res);
            results.push({ name: `${t.name}::upload+commit`, method: "PUT+PATCH", kind: "media-upload", status: up.uploaded ? "ok" : "error", error: up.why, attempts: up.attempts, id: d.id });
          }
        }
      }
    }
    if (!progressed) break;
  }
  for (const [name, why] of pending) if (!done.has(name)) results.push({ name, method: "POST", kind: "create", status: "skipped", error: why });
}

async function waveUpdates() {
  console.error("wave 3: updateInstance + toOne relationship updates");
  for (const t of data.tools.filter((t) => t.method === "PATCH" && !excluded(t) && (!onlyRe || onlyRe.test(t.name)))) {
    if (t.name.endsWith("_updateToOneRelationship")) {
      const owner = typeOf(t.name.split("_")[0]);
      const id = pool[owner] ?? poolId(owner); const target = resolveRelType(t);
      if (!id || !target || !poolId(target)) { results.push({ name: t.name, method: t.method, kind: "toOne", status: "skipped", error: `no ${owner} or ${target}` }); continue; }
      const r = await exec(t, { id, body: { data: { type: target, id: poolId(target) } }, extra: { kind: "toOne" } });
      if (r.ok) links.push({ ownerType: owner, ownerId: id, targetType: target });
      continue;
    }
    if (t.name.endsWith("_replaceToManyRelationship")) {
      const owner = typeOf(t.name.split("_")[0]);
      const id = pool[owner] ?? poolId(owner); const target = resolveRelType(t);
      if (!id || !target || !poolId(target)) { results.push({ name: t.name, method: t.method, kind: "toMany", status: "skipped", error: `no ${owner} or ${target}` }); continue; }
      await exec(t, { id, body: { data: [{ type: target, id: poolId(target) }] }, extra: { kind: "toMany" } });
      continue;
    }
    const owner = typeOf(t.name.split("_")[0]);
    const id = pool[owner] ?? poolId(owner);
    if (!id) { results.push({ name: t.name, method: t.method, kind: "update", status: "skipped", error: `no ${owner}` }); continue; }
    const { body, why } = buildBody(t, id);
    if (!body) { results.push({ name: t.name, method: t.method, kind: "update", status: "skipped", error: why ?? "no body" }); continue; }
    await exec(t, { id, body, extra: { kind: "update" } });
  }
}

async function waveLinks() {
  console.error("wave 4: toMany relationship links");
  for (const t of data.tools.filter((t) => (t.method === "POST" || t.method === "DELETE") && /Relationship$/.test(t.name) && !excluded(t) && (!onlyRe || onlyRe.test(t.name)))) {
    if (/_deleteToManyRelationship$/.test(t.name)) continue; // cleanup phase
    const owner = typeOf(t.name.split("_")[0]);
    const id = pool[owner] ?? poolId(owner); const target = resolveRelType(t);
    if (!id || !target || !poolId(target)) { results.push({ name: t.name, method: t.method, kind: "link", status: "skipped", error: `no ${owner} or ${target}` }); continue; }
    const r = await exec(t, { id, body: { data: [{ type: target, id: poolId(target) }] }, extra: { kind: "link" } });
    if (r.ok) links.push({ ownerType: owner, ownerId: id, targetType: target, targetId: poolId(target) });
  }
}

async function waveSubmissions() {
  console.error("wave 5: submission loops (test app)");
  const ver = pool.appStoreVersions;
  // review submission: create -> add version -> submit
  const sub = await exec(byName.get("reviewSubmissions_createInstance"), { body: { data: { type: "reviewSubmissions", attributes: { platform: "IOS" }, relationships: { app: { data: { type: "apps", id: APP } } } } }, extra: { kind: "submission" } });
  if (sub.ok) {
    const sid = sub.res.data.id; pool.reviewSubmissions = sid;
    learn(sub.res);
    const item = await exec(byName.get("reviewSubmissionItems_createInstance"), { body: { data: { type: "reviewSubmissionItems", relationships: { reviewSubmission: { data: { type: "reviewSubmissions", id: sid } }, ...(ver ? { appStoreVersion: { data: { type: "appStoreVersions", id: ver } } } : {}) } } }, extra: { kind: "submission" } });
    if (item.ok) {
      learn(item.res);
      await exec(byName.get("reviewSubmissions_updateInstance"), { id: sid, body: { data: { type: "reviewSubmissions", id: sid, attributes: { submitted: true } } }, extra: { kind: "submission" } });
    }
  }
  // phased release + release request + legacy version submission
  if (ver) {
    await exec(byName.get("appStoreVersionPhasedReleases_createInstance"), { body: { data: { type: "appStoreVersionPhasedReleases", attributes: { phasedReleaseState: "ACTIVE" }, relationships: { appStoreVersion: { data: { type: "appStoreVersions", id: ver } } } } }, extra: { kind: "submission" } });
    await exec(byName.get("appStoreVersionReleaseRequests_createInstance"), { body: { data: { type: "appStoreVersionReleaseRequests", relationships: { appStoreVersion: { data: { type: "appStoreVersions", id: ver } } } } }, extra: { kind: "submission" } });
    await exec(byName.get("appStoreVersionSubmissions_createInstance"), { body: { data: { type: "appStoreVersionSubmissions", relationships: { appStoreVersion: { data: { type: "appStoreVersions", id: ver } } } } }, extra: { kind: "submission", missingName: "appStoreVersionSubmissions_createInstance" } });
  }
  // beta review for any processed build
  if (pool.builds) await exec(byName.get("betaAppReviewSubmissions_createInstance"), { body: { data: { type: "betaAppReviewSubmissions", relationships: { build: { data: { type: "builds", id: pool.builds } } } } }, extra: { kind: "submission" } });
  // subscription / IAP submissions (resources created earlier)
  if (pool.subscriptions) {
    await exec(byName.get("subscriptionSubmissions_createInstance"), { body: { data: { type: "subscriptionSubmissions", relationships: { subscription: { data: { type: "subscriptions", id: pool.subscriptions } } } } }, extra: { kind: "submission" } });
    if (pool.subscriptionGroups) await exec(byName.get("subscriptionGroupSubmissions_createInstance"), { body: { data: { type: "subscriptionGroupSubmissions", relationships: { subscriptionGroup: { data: { type: "subscriptionGroups", id: pool.subscriptionGroups } } } } }, extra: { kind: "submission" } });
  }
  if (pool.inAppPurchases) await exec(byName.get("inAppPurchaseSubmissions_createInstance"), { body: { data: { type: "inAppPurchaseSubmissions", relationships: { inAppPurchaseV2: { data: { type: "inAppPurchases", id: pool.inAppPurchases } } } } }, extra: { kind: "submission" } });
}

async function waveCleanup() {
  if (args["skip-cleanup"]) return;
  console.error("wave 6: cleanup (only resources created in this run)");
  for (const l of links.reverse()) {
    const op = byName.get(`${l.ownerType}_${l.targetType}_deleteToManyRelationship`) ?? byName.get(`${l.ownerType}_${singularize(l.targetType)}_deleteToManyRelationship`);
    if (op) await exec(op, { id: l.ownerId, body: { data: [{ type: l.targetType, id: l.targetId }] }, extra: { kind: "cleanup" } });
  }
  for (const c of [...created].reverse()) {
    const op = byName.get(`${c.type}_deleteInstance`);
    if (!op) { results.push({ name: `${c.type}_deleteInstance`, method: "DELETE", kind: "cleanup", status: "skipped", error: "no delete operation" }); continue; }
    if (/^(appStoreVersions|appInfos|builds)$/.test(c.type)) continue;
    await exec(op, { id: c.id, extra: { kind: "cleanup" } });
    if (pool[c.type] === c.id) delete pool[c.type];
  }
}

// ── run ────────────────────────────────────────────────────────────────────
const app = await exec(byName.get("apps_getInstance"), { id: APP, query: { "fields[apps]": "name,bundleId" }, extra: { kind: "preflight", force: true } });
if (!app.ok) { console.error("cannot read app", app.error); process.exit(1); }
const appName = app.res.data.attributes.name;
if (!/test/i.test(appName)) { console.error(`Refusing: "${appName}" is not a test app`); process.exit(1); }
console.error(`Target: "${appName}" (${APP})`);

await discover();
save();
await waveReads();
save();
await waveCreates();
save();
await waveUpdates();
save();
await waveLinks();
save();
await waveSubmissions();
save();
await waveCleanup();

// ── report ─────────────────────────────────────────────────────────────────
function save(final = false) {
const byKind = {};
for (const r of results) {
  const k = r.kind || "read";
  byKind[k] ??= { ok: 0, error: 0, skipped: 0, http: {} };
  byKind[k][r.status] = (byKind[k][r.status] ?? 0) + 1;
  if (r.http) byKind[k].http[r.http] = (byKind[k].http[r.http] ?? 0) + 1;
}
const summary = { app: appName, appId: APP, total: data.tools.length, executed: results.filter((r) => r.status !== "skipped" && r.status !== "excluded").length, ok: results.filter((r) => r.status === "ok").length, error: results.filter((r) => r.status === "error").length, skipped: results.filter((r) => r.status === "skipped").length, created: created.length, durationSec: Math.round((Date.now() - started) / 1000), byKind, final };
mkdirSync(args.out.replace(/\/[^/]+$/, "") || ".", { recursive: true });
writeFileSync(args.out, JSON.stringify({ startedAt, finishedAt: new Date().toISOString(), summary, pool, created, results }, null, 2));
return summary;
}
const summary = save(true);
console.log(JSON.stringify(summary, null, 2));
console.log("report:", args.out);
