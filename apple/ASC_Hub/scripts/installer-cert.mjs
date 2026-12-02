#!/usr/bin/env node
// Manages the "Mac Installer Distribution" certificate used to sign the .pkg of
// Mac App Store uploads. Works through the App Store Connect API and the macOS
// `security` tool, without an Xcode account.
//
//   node installer-cert.mjs status            team certificates + local identity
//   node installer-cert.mjs create            create + install (fails if one exists)
//   node installer-cert.mjs revoke <id>       revoke one certificate (explicit id only)
//
// Why the flow below looks the way it does (all verified on macOS 27):
//   * A p12 written by OpenSSL 3+/4 defaults (PBES2/AES-256 MAC) is rejected by
//     `security import` ("MAC verification failed", Apple Radar FB8988319); the
//     legacy RC2 format is what macOS reads. `/usr/bin/openssl` (LibreSSL) writes
//     that format by default.
//   * Private keys imported into the data-protection *login* keychain do not pair
//     into an identity; a file-based temporary keychain does (this is what CI
//     runners do). So: import into a temp keychain, then `security export` an
//     Apple-native p12 that holds exactly this one identity, and import THAT into
//     the login keychain.
//   * Keep the private key on disk (0600) until the identity is verified.
//
// Env: APP_STORE_CONNECT_ISSUER_ID / APP_STORE_CONNECT_KEY_ID / APP_STORE_CONNECT_P8_FILE
//      INSTALLER_P12_PASSWORD (optional; random when unset)
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const jwt = require("jsonwebtoken");

const API = "https://api.appstoreconnect.apple.com";
const TYPE = "MAC_INSTALLER_DISTRIBUTION";
const KEY_DIR = path.join(os.homedir(), ".appstoreconnect/private_keys");
const P12_OUT = path.join(KEY_DIR, "MacInstaller.p12");
const PWD_OUT = path.join(KEY_DIR, "MacInstaller.pwd");
// SHA-1 of the installed identity's certificate: `productbuild --sign` takes it,
// which avoids ambiguity when several same-named installer identities exist.
const SHA1_OUT = path.join(KEY_DIR, "MacInstaller.sha1");
const LOGIN_KC = path.join(os.homedir(), "Library/Keychains/login.keychain-db");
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
const sh = (cmd, opts = {}) => execSync(cmd, { stdio: ["ignore", "pipe", "pipe"], ...opts }).toString().trim();
// Installer certificates are not listed under the `codesigning` policy (they belong
// to productbuild/productsign); `basic` shows every identity.
const identities = (keychain, policy = "basic") =>
  sh(`security find-identity -v -p ${policy} ${keychain ? `'${keychain}'` : ""} 2>/dev/null`).split("\n").filter((l) => /Installer/.test(l));
const localIdentity = () => identities()[0] ?? "(none)";

async function teamCerts() {
  const r = await req("GET", `/v1/certificates?filter[certificateType]=${TYPE}&limit=200&fields[certificates]=name,serialNumber,expirationDate,certificateContent`);
  return r.data;
}

async function create() {
  const existing = await teamCerts();
  if (existing.length) {
    throw new Error(`${existing.length} ${TYPE} certificate(s) exist; revoke the unusable one explicitly first:\n` + existing.map((c) => `  ${c.id}  serial ${c.attributes.serialNumber}  exp ${c.attributes.expirationDate.slice(0, 10)}`).join("\n"));
  }
  fs.mkdirSync(KEY_DIR, { recursive: true });
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "asc-installer-"));
  const key = path.join(dir, "installer.key");        // PKCS#1 RSA (what Keychain Access / fastlane use)
  const csr = path.join(dir, "installer.csr");
  const cer = path.join(dir, "installer.cer");        // DER, as Apple returns it
  const legacyP12 = path.join(dir, "installer-legacy.p12");
  const tempKC = path.join(dir, "signing.keychain-db");
  const kcPassword = randomBytes(12).toString("base64url");
  const p12Password = process.env.INSTALLER_P12_PASSWORD ?? randomBytes(18).toString("base64url");
  try {
    sh(`openssl genrsa -out '${key}' 2048 2>/dev/null && openssl rsa -in '${key}' -traditional -out '${key}' 2>/dev/null`);
    sh(`openssl req -new -key '${key}' -out '${csr}' -subj '/CN=Mac Installer Distribution/C=CN'`);
    console.log("creating certificate through the App Store Connect API…");
    const created = await req("POST", "/v1/certificates", { data: { type: "certificates", attributes: { certificateType: TYPE, csrContent: fs.readFileSync(csr, "utf8") } } });
    const a = created.data.attributes;
    fs.writeFileSync(cer, Buffer.from(a.certificateContent, "base64"));
    console.log(`created ${a.name}  id ${created.data.id}  serial ${a.serialNumber}  exp ${a.expirationDate.slice(0, 10)}`);

    // 1) legacy-format p12 (LibreSSL = /usr/bin/openssl on macOS) → temp file keychain
    sh(`/usr/bin/openssl pkcs12 -export -inkey '${key}' -in <(/usr/bin/openssl x509 -inform DER -in '${cer}') -out '${legacyP12}' -passout 'pass:${p12Password}'`, { shell: "/bin/bash" });
    sh(`security create-keychain -p '${kcPassword}' '${tempKC}' && security set-keychain-settings -lut 3600 '${tempKC}' && security unlock-keychain -p '${kcPassword}' '${tempKC}'`);
    sh(`security import '${legacyP12}' -k '${tempKC}' -P '${p12Password}' -T /usr/bin/codesign -T /usr/bin/security -T /usr/bin/productbuild -T /usr/bin/productsign`);
    const inTemp = identities(tempKC);
    if (!inTemp.length) throw new Error("identity did not form in the temporary keychain:\n" + sh(`security find-identity -p basic '${tempKC}'`));
    const sha1 = inTemp[0].match(/[0-9A-F]{40}/)[0];
    console.log("temporary keychain:", inTemp[0]);

    // 2) Apple-native p12 holding exactly this identity (for CI secrets)
    sh(`security export -k '${tempKC}' -t identities -f pkcs12 -P '${p12Password}' -o '${P12_OUT}'`);
    fs.chmodSync(P12_OUT, 0o600);
    fs.writeFileSync(PWD_OUT, p12Password, { mode: 0o600 });
    fs.writeFileSync(SHA1_OUT, sha1 + "\n", { mode: 0o600 });
    console.log(`CI p12 saved: ${P12_OUT} (password: ${PWD_OUT}); identity sha1 ${sha1}`);

    // 3) install into the login keychain from the Apple-native p12, then verify
    try { sh(`security import '${P12_OUT}' -k '${LOGIN_KC}' -P '${p12Password}' -T /usr/bin/codesign -T /usr/bin/security -T /usr/bin/productbuild -T /usr/bin/productsign`); }
    catch (e) { if (!/already exists/.test(String(e.stdout ?? e.message))) throw e; }
    const inLogin = identities().find((l) => l.includes(sha1));
    if (!inLogin) {
      console.log("login keychain did not expose the identity; keeping the temporary keychain for signing.");
      const keep = path.join(KEY_DIR, "signing.keychain-db");
      fs.copyFileSync(tempKC, keep);
      fs.writeFileSync(path.join(KEY_DIR, "signing.keychain.pwd"), kcPassword, { mode: 0o600 });
      console.log(`signing keychain kept at ${keep}`);
    } else {
      console.log("login keychain identity:", inLogin);
    }
    console.log("done. id", created.data.id);
    // Success only now: clean up. (On any failure the catch block below keeps the
    // working directory so the new private key is never lost.)
    try { sh(`security delete-keychain '${tempKC}'`); } catch {}
    fs.rmSync(dir, { recursive: true, force: true });
  } catch (e) {
    console.error(`work dir kept for salvage: ${dir}  (temp keychain: ${tempKC}, password: ${kcPassword})`);
    throw e;
  }
}

async function main() {
  const cmd = process.argv[2] ?? "status";
  if (cmd === "revoke") {
    const id = process.argv[3];
    if (!id) throw new Error("usage: revoke <certificate id>");
    await req("DELETE", `/v1/certificates/${id}`);
    console.log("revoked", id);
    return;
  }
  const certs = await teamCerts();
  console.log(`team ${TYPE} certificates: ${certs.length}`);
  for (const c of certs) console.log(`  ${c.id}  ${c.attributes.name}  serial ${c.attributes.serialNumber}  exp ${c.attributes.expirationDate.slice(0, 10)}`);
  console.log("local identity:", localIdentity());
  if (cmd === "create") await create();
  else if (cmd !== "status") throw new Error(`unknown command ${cmd}`);
}
main().catch((e) => { console.error(e.message); process.exit(1); });
