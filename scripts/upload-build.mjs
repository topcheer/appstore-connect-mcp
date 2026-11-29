#!/usr/bin/env node
/**
 * upload-build.mjs - Upload a signed IPA/pkg through the buildUploads API and
 * wait until the build is processed (live-verified flow, see recipe upload-build).
 *
 *   node scripts/upload-build.mjs --app <appId> --ipa <path.ipa> --version 1.0 --build 4 [--platform IOS]
 *
 * Env: APP_STORE_CONNECT_ISSUER_ID / APP_STORE_CONNECT_KEY_ID /
 *      APP_STORE_CONNECT_P8_FILE (or APP_STORE_CONNECT_PRIVATE_KEY)
 *
 * Prints one JSON line at the end: { uploadId, fileId, buildId, state, errors[] }.
 * Exit code 1 when processing fails; the ITMS errors are in the JSON.
 */
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { parseArgs } from "node:util";
import { callApi } from "../dist/client.js";
import { parsePrivateKey, validateCredentials } from "../dist/auth.js";

const { values: a } = parseArgs({ options: {
  app: { type: "string" }, ipa: { type: "string" }, version: { type: "string" },
  build: { type: "string" }, platform: { type: "string", default: "IOS" }, timeout: { type: "string", default: "900" },
} });
if (!a.app || !a.ipa || !a.version || !a.build) { console.error("usage: upload-build.mjs --app <id> --ipa <file> --version <v> --build <n>"); process.exit(2); }
let pk = process.env.APP_STORE_CONNECT_PRIVATE_KEY || "";
if (!pk && process.env.APP_STORE_CONNECT_P8_FILE) pk = readFileSync(process.env.APP_STORE_CONNECT_P8_FILE, "utf-8");
const creds = { issuerId: process.env.APP_STORE_CONNECT_ISSUER_ID || "", keyId: process.env.APP_STORE_CONNECT_KEY_ID || "", privateKey: pk ? parsePrivateKey(pk) : "" };
try { validateCredentials(creds); } catch (e) { console.error(e.message); process.exit(1); }
const api = (method, path, pathParams = {}, queryParams = {}, body) => callApi({ method, path, pathParams, queryParams, body, credentials: creds });
const bytes = readFileSync(a.ipa);
const t0 = Date.now(); const log = (...x) => console.error(`[+${((Date.now() - t0) / 1000).toFixed(1)}s]`, ...x);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** Poll helper that tolerates transient network errors (UND_ERR_CONNECT_TIMEOUT etc.). */
async function poll(fn, timeoutMs, intervalMs, done) {
  const deadline = Date.now() + timeoutMs; let last; let netErrors = 0;
  while (Date.now() < deadline) {
    try { last = await fn(); netErrors = 0; } catch (e) { if (++netErrors > 6) throw e; await sleep(intervalMs); continue; }
    if (done(last)) return last;
    await sleep(intervalMs);
  }
  return last;
}

const up = await api("POST", "/v1/buildUploads", {}, {}, { data: { type: "buildUploads", attributes: { cfBundleShortVersionString: a.version, cfBundleVersion: a.build, platform: a.platform }, relationships: { app: { data: { type: "apps", id: a.app } } } } });
const uploadId = up.data.id; log("buildUpload", uploadId, up.data.attributes?.state?.state);
const f = await api("POST", "/v1/buildUploadFiles", {}, {}, { data: { type: "buildUploadFiles", attributes: { assetType: "ASSET", fileName: a.ipa.split("/").pop(), fileSize: bytes.length, uti: a.ipa.endsWith(".pkg") ? "com.apple.pkg" : "com.apple.ipa" }, relationships: { buildUpload: { data: { type: "buildUploads", id: uploadId } } } } });
const fileId = f.data.id; const ops = f.data.attributes.uploadOperations;
for (const op of ops) {
  const start = Number(op.offset ?? 0), len = Number(op.length ?? bytes.length);
  const headers = Object.fromEntries(Object.entries(op.requestHeaders ?? {}).map(([k, v]) => [k, String(v)]));
  const res = await fetch(op.url, { method: op.method ?? "PUT", headers, body: bytes.subarray(start, start + len) });
  if (!res.ok) { console.error("chunk upload failed", res.status, await res.text()); process.exit(1); }
  log("chunk", start, "+", len, "->", res.status);
}
const md5 = createHash("md5").update(bytes).digest("hex");
await api("PATCH", "/v1/buildUploadFiles/{id}", { id: fileId }, {}, { data: { type: "buildUploadFiles", id: fileId, attributes: { uploaded: true, sourceFileChecksums: { file: { algorithm: "MD5", hash: md5 } } } } });
log("committed file", fileId);

const deadline = Number(a.timeout) * 1000;
const state = await poll(async () => (await api("GET", "/v1/buildUploads/{id}", { id: uploadId }, {})).data.attributes?.state ?? {}, deadline, 5000, (s) => s.state === "COMPLETE" || s.state === "FAILED");
console.error();
let build = null;
if (state?.state === "COMPLETE") {
  build = await poll(async () => (await api("GET", "/v1/builds", {}, { "filter[app]": a.app, "filter[preReleaseVersion.version]": a.version, sort: "-uploadedDate", limit: "5", "fields[builds]": "version,processingState,expired" })).data.find((x) => x.attributes.version === String(a.build)) ?? null, deadline, 10000, (b) => b && b.attributes.processingState !== "PROCESSING");
}
const out = { uploadId, fileId, buildId: build?.id ?? null, buildState: build?.attributes?.processingState ?? null, uploadState: state?.state, errors: (state?.errors ?? []).map((e) => ({ code: e.code, description: e.description })) };
console.log(JSON.stringify(out));
process.exit(state?.state === "COMPLETE" && build?.attributes?.processingState === "VALID" ? 0 : 1);
