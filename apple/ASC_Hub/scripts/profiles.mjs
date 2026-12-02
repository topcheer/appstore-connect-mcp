#!/usr/bin/env node
// Profiles for the ASC Hub Mac app, created through the App Store Connect API so
// no Xcode account is needed on this machine.
//
//   node profiles.mjs dev     MAC_APP_DEVELOPMENT profile for this Mac (Debug builds)
//   node profiles.mjs store   MAC_APP_STORE profile (archive-macos.sh)
//   node profiles.mjs list
//
// Credentials come from the same env vars as aschub-metadata.mjs:
//   APP_STORE_CONNECT_ISSUER_ID / APP_STORE_CONNECT_KEY_ID / APP_STORE_CONNECT_P8_FILE
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const jwt = require("jsonwebtoken");

const BUNDLE_ID = "D59J99PHP6"; // bundleId resource for gg.ai.aschub (UNIVERSAL)
const TEAM = "EGZFS7M525";
const APPLE_TEAM = "8KNYUZ47F2"; // App Store Connect API key id (same team)
const DEV_PROFILE = "gg.ai.aschub Mac Development";
const STORE_PROFILE = "gg.ai.aschub Mac AppStore";
const API = "https://api.appstoreconnect.apple.com";

const p8 = fs.readFileSync(process.env.APP_STORE_CONNECT_P8_FILE, "utf8");
function token() {
  const now = Math.floor(Date.now() / 1000);
  return jwt.sign({ iss: process.env.APP_STORE_CONNECT_ISSUER_ID, iat: now, exp: now + 1100, aud: "appstoreconnect-v1" }, p8, { algorithm: "ES256", header: { kid: process.env.APP_STORE_CONNECT_KEY_ID, typ: "JWT" } });
}
async function req(method, p, body) {
  const r = await fetch(API + p, { method, headers: { Authorization: `Bearer ${token()}`, ...(body ? { "Content-Type": "application/json" } : {}) }, body: body ? JSON.stringify(body) : undefined });
  const text = await r.text();
  const j = text ? JSON.parse(text) : null;
  if (!r.ok) throw new Error(`${method} ${p} -> ${r.status} ${JSON.stringify(j?.errors ?? j)}`);
  return j;
}
const rel = (type, id) => ({ data: { type, id } });
const list = (type, ids) => ({ data: ids.map((id) => ({ type, id })) });

function macUDID() {
  // The identifier Xcode uses for this Mac ("Provisioning UDID" in System Information),
  // e.g. 00006022-000260503422601E on Apple Silicon - not the hardware UUID.
  const info = execSync("system_profiler SPHardwareDataType").toString();
  const m = info.match(/Provisioning UDID:\s*([0-9A-Fa-f-]+)/);
  if (!m) throw new Error("could not read the Provisioning UDID of this Mac");
  return m[1].toUpperCase();
}

async function ensureDevice() {
  const udid = macUDID();
  const existing = await req("GET", `/v1/devices?filter[udid]=${udid}`);
  if (existing.data.length) return existing.data[0];
  const name = `${os.hostname().split(".")[0]} (${process.arch})`;
  const created = await req("POST", "/v1/devices", { data: { type: "devices", attributes: { name, platform: "MAC_OS", udid } } });
  console.log(`device registered: ${created.data.attributes.name} ${udid}`);
  return created.data;
}

function localIdentitySHA1s() {
  try {
    return new Set(execSync("security find-identity -v -p codesigning").toString().match(/[0-9A-F]{40}/g) ?? []);
  } catch {
    return new Set();
  }
}

async function certificate(type) {
  const certs = await req("GET", `/v1/certificates?filter[certificateType]=${type}&limit=200&fields[certificates]=name,certificateContent,expirationDate,certificateType`);
  const valid = certs.data.filter((c) => new Date(c.attributes.expirationDate) > new Date());
  if (!valid.length) throw new Error(`no valid ${type} certificate`);
  // Prefer a certificate whose private key lives in THIS Mac's keychain, so the
  // profile can be used for local signing; otherwise the one that expires last.
  const local = localIdentitySHA1s();
  const score = (c) => {
    const der = Buffer.from(c.attributes.certificateContent ?? "", "base64");
    const sha1 = createHash("sha1").update(der).digest("hex").toUpperCase();
    return (local.has(sha1) ? 1e12 : 0) + new Date(c.attributes.expirationDate).getTime();
  };
  valid.sort((a, b) => score(b) - score(a));
  return valid[0];
}

async function ensureProfile(kind) {
  const isDev = kind === "dev";
  const name = isDev ? DEV_PROFILE : STORE_PROFILE;
  const profileType = isDev ? "MAC_APP_DEVELOPMENT" : "MAC_APP_STORE";
  const certType = isDev ? "DEVELOPMENT" : "DISTRIBUTION";
  const existing = await req("GET", `/v1/profiles?filter[name]=${encodeURIComponent(name)}&filter[profileType]=${profileType}&filter[profileState]=ACTIVE`);
  const cert = await certificate(certType);
  let device = null;
  if (isDev) device = await ensureDevice();
  if (existing.data.length) {
    const p = existing.data[0];
    // Recreate when the certificate or device set changed.
    const rels = p.relationships;
    const certIds = (rels.certificates?.data ?? []).map((c) => c.id);
    const deviceIds = (rels.devices?.data ?? []).map((d) => d.id);
    const ok = certIds.includes(cert.id) && (!isDev || deviceIds.includes(device.id));
    if (ok && p.attributes.profileState === "ACTIVE") {
      await install(p);
      console.log(`profile exists: ${name} (${p.id}) ${p.attributes.expirationDate.slice(0, 10)}`);
      return;
    }
    await req("DELETE", `/v1/profiles/${p.id}`);
    console.log(`deleted stale profile ${name} (${p.id})`);
  }
  const rels = { bundleId: rel("bundleIds", BUNDLE_ID), certificates: list("certificates", [cert.id]) };
  if (isDev) rels.devices = list("devices", [device.id]);
  // `platform` is derived by Apple from the bundle id / certificates; it is read-only.
  const created = await req("POST", "/v1/profiles", { data: { type: "profiles", attributes: { name, profileType }, relationships: rels } });
  await install(created.data);
  console.log(`profile created: ${name} (${created.data.id}) exp ${created.data.attributes.expirationDate.slice(0, 10)} cert=${cert.attributes.name}`);
}

async function install(profile) {
  const dir = path.join(os.homedir(), "Library/Developer/Xcode/UserData/Provisioning Profiles");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${profile.id}.provisionprofile`);
  fs.writeFileSync(file, Buffer.from(profile.attributes.profileContent, "base64"));
  console.log(`installed: ${file}`);
}

async function main() {
  const cmd = process.argv[2] ?? "list";
  if (cmd === "dev") await ensureProfile("dev");
  else if (cmd === "store") await ensureProfile("store");
  else {
    const profiles = await req("GET", "/v1/profiles?filter[name]=aschub&limit=50");
    for (const p of profiles.data) console.log(`${p.id}  ${p.attributes.name}  ${p.attributes.profileState}  ${p.attributes.platform}  exp ${p.attributes.expirationDate.slice(0, 10)}`);
    console.log(`team ${TEAM}, api key ${APPLE_TEAM}`);
  }
}
main().catch((e) => { console.error(e.message); process.exit(1); });
