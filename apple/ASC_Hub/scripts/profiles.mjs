#!/usr/bin/env node
// Profiles for the hub Mac apps, created through the App Store Connect API so
// no Xcode account is needed on this machine.
//
//   node profiles.mjs dev            MAC_APP_DEVELOPMENT profile for this Mac (Debug builds)
//   node profiles.mjs store          MAC_APP_STORE profile (archive-macos.sh)
//   node profiles.mjs ios            IOS_APP_STORE profile (archive-appstore.sh)
//   node profiles.mjs list
//
// Append --play for the Play Console Hub (gg.ai.playconsolehub) or --ms for the
// MS Store Hub (gg.ai.msstorehub); the default is the ASC Hub (gg.ai.aschub). All
// three bundle ids are UNIVERSAL (iOS + Mac, one purchase), so the same bundleId
// resource serves the iOS and the Mac app.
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

const PLAY = process.argv.includes("--play");
const MS = process.argv.includes("--ms");
const APP = MS
  ? { identifier: "gg.ai.msstorehub", name: "MS Store Hub", dev: "gg.ai.msstorehub Mac Development", store: "gg.ai.msstorehub Mac AppStore" }
  : PLAY
  ? { identifier: "gg.ai.playconsolehub", name: "Play Console Hub", dev: "gg.ai.playconsolehub Mac Development", store: "gg.ai.playconsolehub Mac AppStore" }
  : { identifier: "gg.ai.aschub", name: "ASC Hub", dev: "gg.ai.aschub Mac Development", store: "gg.ai.aschub Mac AppStore" };
const TEAM = "EGZFS7M525";
const APPLE_TEAM = "8KNYUZ47F2"; // App Store Connect API key id (same team)
// Profile kinds: App Store Connect name / type / certificate, device-bound or not.
// `ios` is the IOS_APP_STORE profile archive-appstore.sh signs with; the iOS and the
// Mac app share the UNIVERSAL bundle id but need their own profile types.
const KINDS = {
  dev:   { name: APP.dev,                      type: "MAC_APP_DEVELOPMENT", cert: "DEVELOPMENT",  device: true },
  store: { name: APP.store,                    type: "MAC_APP_STORE",       cert: "DISTRIBUTION", device: false },
  ios:   { name: `${APP.identifier} AppStore`, type: "IOS_APP_STORE",       cert: "DISTRIBUTION", device: false },
};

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

let bundleResourceId = null;
/** The bundleId resource of APP: looked up by identifier, registered once when missing. */
async function bundleId() {
  if (bundleResourceId) return bundleResourceId;
  const found = await req("GET", `/v1/bundleIds?filter[identifier]=${encodeURIComponent(APP.identifier)}`);
  if (found.data.length) return (bundleResourceId = found.data[0].id);
  const created = await req("POST", "/v1/bundleIds", { data: { type: "bundleIds", attributes: { identifier: APP.identifier, name: APP.name, platform: "UNIVERSAL" } } });
  console.log(`bundle id registered: ${APP.identifier} (${created.data.id})`);
  return (bundleResourceId = created.data.id);
}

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
  const k = KINDS[kind];
  const isDev = k.device;
  const name = k.name;
  const profileType = k.type;
  const certType = k.cert;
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
      await install(p, kind);
      console.log(`profile exists: ${name} (${p.id}) ${p.attributes.expirationDate.slice(0, 10)}`);
      return;
    }
    await req("DELETE", `/v1/profiles/${p.id}`);
    console.log(`deleted stale profile ${name} (${p.id})`);
  }
  const rels = { bundleId: rel("bundleIds", await bundleId()), certificates: list("certificates", [cert.id]) };
  if (isDev) rels.devices = list("devices", [device.id]);
  // `platform` is derived by Apple from the bundle id / certificates; it is read-only.
  const created = await req("POST", "/v1/profiles", { data: { type: "profiles", attributes: { name, profileType }, relationships: rels } });
  await install(created.data, kind);
  console.log(`profile created: ${name} (${created.data.id}) exp ${created.data.attributes.expirationDate.slice(0, 10)} cert=${cert.attributes.name}`);
}

async function install(profile, kind) {
  // Xcode reads Mac profiles from its own UserData dir and iOS profiles from MobileDevice.
  const ios = kind === "ios";
  const dir = ios
    ? path.join(os.homedir(), "Library/MobileDevice/Provisioning Profiles")
    : path.join(os.homedir(), "Library/Developer/Xcode/UserData/Provisioning Profiles");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${profile.id}.${ios ? "mobileprovision" : "provisionprofile"}`);
  fs.writeFileSync(file, Buffer.from(profile.attributes.profileContent, "base64"));
  console.log(`installed: ${file}`);
}

async function main() {
  const cmd = process.argv[2] ?? "list";
  if (cmd === "dev") await ensureProfile("dev");
  else if (cmd === "store") await ensureProfile("store");
  else if (cmd === "ios") await ensureProfile("ios");
  else {
    const profiles = await req("GET", `/v1/profiles?filter[name]=${MS ? "msstorehub" : PLAY ? "playconsolehub" : "aschub"}&limit=50`);
    for (const p of profiles.data) console.log(`${p.id}  ${p.attributes.name}  ${p.attributes.profileState}  ${p.attributes.platform}  exp ${p.attributes.expirationDate.slice(0, 10)}`);
    console.log(`team ${TEAM}, api key ${APPLE_TEAM}, app ${APP.identifier}`);
  }
}
main().catch((e) => { console.error(e.message); process.exit(1); });
