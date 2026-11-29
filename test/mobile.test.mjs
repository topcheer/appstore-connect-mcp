// mobile.test.mjs — the `--mobile` bridge against a fake ASC Hub "phone".
//
// The fake phone implements the SERVER side of protocol p256-aesgcm v1 with
// node:crypto (independent of src/mobile.ts, mirrors rust/src/pairing.rs), so
// these tests prove the handshake + relay logic end to end without hardware.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { createECDH, createHmac, createDecipheriv, hkdfSync, randomBytes, timingSafeEqual } from "node:crypto";
import { PassThrough } from "node:stream";
import { mkdtempSync, readFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { MobileBridge, PairingClient, __testing } from "../dist/mobile.js";

const HKDF_INFO = "asc-hub-pair/v1";
const hmac = (key, parts) => {
  const h = createHmac("sha256", key);
  for (const p of parts) h.update(p);
  return h.digest();
};

/** Fake ASC Hub: /v1/info, /v1/pair/start, /v1/pair/credentials, /mcp. */
function startFakePhone(opts = {}) {
  const state = {
    pairSecrets: new Map(),
    trusted: new Map(), // token -> { name, ip }
    sessions: new Set(),
    seen: { credentials: null, bearer: [], mcpBodies: [], pairStarts: 0 },
    rejectTokens: new Set(), // simulate revocation
    dropSessions: false,
    approve: opts.approve ?? true,
    pairingMode: "ask",
    appName: opts.appName ?? "ASC Hub",
    serverName: "appstore-connect-mcp",
  };
  const json = (res, status, body) => {
    res.writeHead(status, { "Content-Type": "application/json" });
    res.end(JSON.stringify(body));
  };
  const server = createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const url = req.url;
      if (req.method === "GET" && url === "/v1/info") {
        return json(res, 200, {
          name: state.appName, version: "1.0.0", protocol: "streamable-http", path: "/mcp",
          pairing: state.pairingMode === "off" ? "off" : "p256-aesgcm",
          deviceName: "Test iPhone", deviceId: "dev-test-1", clients: state.trusted.size, credentialsReady: !!state.seen.credentials,
        });
      }
      if (req.method === "POST" && url === "/v1/pair/start") {
        state.seen.pairStarts++;
        if (state.pairingMode === "off") return json(res, 403, { error: "Pairing is disabled on this device" });
        const { client, clientKey, nonce } = JSON.parse(body);
        const ecdh = createECDH("prime256v1");
        ecdh.generateKeys();
        const phoneKey = ecdh.getPublicKey();
        const shared = ecdh.computeSecret(Buffer.from(clientKey, "base64url"));
        const nonceBuf = Buffer.from(nonce, "base64url");
        const sessionKey = Buffer.from(hkdfSync("sha256", shared, nonceBuf, HKDF_INFO, 32));
        const confirm = hmac(sessionKey, [nonceBuf, Buffer.from(clientKey, "base64url"), phoneKey]);
        const pairId = `pair-${state.seen.pairStarts}`;
        if (!state.approve) return json(res, 403, { error: "Pairing denied by the user" });
        state.pairSecrets.set(pairId, { sessionKey, phoneKey, nonce: nonceBuf, clientKey: Buffer.from(clientKey, "base64url"), client });
        return json(res, 200, { pairId, phoneKey: phoneKey.toString("base64url"), confirm: confirm.toString("base64url"), expiresInMs: 90000 });
      }
      if (req.method === "POST" && url === "/v1/pair/credentials") {
        const { pairId, clientConfirm, iv, ciphertext, tag } = JSON.parse(body);
        const secret = state.pairSecrets.get(pairId);
        if (!secret) return json(res, 410, { error: "Unknown or expired pairId" });
        state.pairSecrets.delete(pairId);
        const expected = hmac(secret.sessionKey, [secret.nonce, secret.phoneKey, secret.clientKey]);
        const given = Buffer.from(clientConfirm, "base64url");
        if (given.length !== expected.length || !timingSafeEqual(given, expected)) return json(res, 403, { error: "clientConfirm does not match" });
        let plain;
        try {
          const d = createDecipheriv("aes-256-gcm", secret.sessionKey, Buffer.from(iv, "base64url"));
          d.setAAD(Buffer.from(pairId));
          d.setAuthTag(Buffer.from(tag, "base64url"));
          plain = Buffer.concat([d.update(Buffer.from(ciphertext, "base64url")), d.final()]).toString("utf8");
        } catch {
          return json(res, 400, { error: "decryption failed" });
        }
        state.seen.credentials = JSON.parse(plain);
        const token = randomBytes(32).toString("base64url");
        state.trusted.set(token, { name: secret.client.name, ip: "127.0.0.1" });
        return json(res, 200, { deviceToken: token, device: { id: "dev-1", name: secret.client.name }, verified: { apps: 25, keyId: state.seen.credentials.keyId } });
      }
      if (url === "/mcp") {
        const auth = req.headers.authorization || "";
        const token = auth.replace(/^Bearer\s+/i, "");
        state.seen.bearer.push(token);
        if (!state.trusted.has(token) || state.rejectTokens.has(token)) {
          return json(res, 401, { error: "Unknown device token. Pair this client in ASC Hub again." });
        }
        if (state.dropSessions && req.headers["mcp-session-id"]) {
          state.sessions.clear();
          state.dropSessions = false;
        }
        const msg = JSON.parse(body);
        const sid = req.headers["mcp-session-id"];
        if (sid && !state.sessions.has(sid)) return json(res, 404, { error: "Session not found" });
        if (!sid && msg.method !== "initialize") return json(res, 400, { error: "No valid session" });
        state.seen.mcpBodies.push(msg);
        if (msg.id === undefined) { res.writeHead(202); return res.end(); }
        const headers = { "Content-Type": "application/json" };
        if (!sid) {
          const newSid = `s-${state.sessions.size + 1}`;
          state.sessions.add(newSid);
          headers["mcp-session-id"] = newSid;
        }
        const result = msg.method === "initialize"
          ? { protocolVersion: "2025-06-18", capabilities: {}, serverInfo: { name: state.serverName, version: "1.0.0" } }
          : msg.method === "tools/list" ? { tools: [{ name: "call_api" }] } : { echo: msg.method };
        res.writeHead(200, headers);
        return res.end(JSON.stringify({ jsonrpc: "2.0", id: msg.id, result }));
      }
      json(res, 404, { error: "not found" });
    });
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      resolve({ server, state, url: `http://127.0.0.1:${port}`, close: () => new Promise((r) => { server.closeAllConnections?.(); server.close(r); }) });
    });
  });
}

const creds = { issuerId: "ISSUER", keyId: "KEYID12345", privateKey: "-----BEGIN PRIVATE KEY-----\nABC\n-----END PRIVATE KEY-----" };

async function pump(bridge, lines) {
  const input = new PassThrough();
  const output = new PassThrough();
  let out = "";
  output.on("data", (c) => (out += c));
  const done = bridge.relayWith(input, output);
  for (const l of lines) input.write(l + "\n");
  input.end();
  await done;
  return out.trim().split("\n").filter(Boolean).map((l) => JSON.parse(l));
}

test("bridge pairs over p256-aesgcm, saves the device token and relays MCP", async () => {
  const phone = await startFakePhone();
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  const configPath = join(tmp, "mobile.json");
  const bridge = await MobileBridge.create({ url: phone.url, credentials: creds, configPath, verbose: false });
  assert.ok(existsSync(configPath), "config saved");
  const saved = JSON.parse(readFileSync(configPath, "utf8"));
  assert.equal(saved.deviceId, "dev-test-1");
  assert.ok(saved.deviceToken.length > 30);
  assert.ok((saved.clientId ?? "").length >= 10, "stable client install id saved");
  assert.equal(phone.state.seen.credentials.keyId, "KEYID12345", "phone decrypted the credentials");
  assert.equal(phone.state.seen.credentials.issuerId, "ISSUER");
  assert.equal(phone.state.seen.credentials.remember, true);

  const replies = await pump(bridge, [
    JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18" } }),
    JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }),
    JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list", params: {} }),
  ]);
  assert.equal(replies.length, 2, "notifications produce no output");
  assert.equal(replies[0].result.serverInfo.name, "appstore-connect-mcp");
  assert.equal(replies[1].result.tools[0].name, "call_api");
  assert.ok(phone.state.seen.bearer.every((t) => t === saved.deviceToken), "bearer token on every request");
  assert.deepEqual(phone.state.seen.mcpBodies.map((m) => m.method), ["initialize", "notifications/initialized", "tools/list"]);
  await phone.close();
});

test("saved config is reused without pairing again", async () => {
  const phone = await startFakePhone();
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  const configPath = join(tmp, "mobile.json");
  await MobileBridge.create({ url: phone.url, credentials: creds, configPath });
  assert.equal(phone.state.seen.pairStarts, 1);
  const again = await MobileBridge.create({ configPath, credentials: creds });
  assert.equal(phone.state.seen.pairStarts, 1, "no second pairing");
  assert.equal(again.deviceName, "Test iPhone");
  await phone.close();
});

test("a dropped session is recovered by re-initializing and retrying once", async () => {
  const phone = await startFakePhone();
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  const bridge = await MobileBridge.create({ url: phone.url, credentials: creds, configPath: join(tmp, "mobile.json") });
  phone.state.dropSessions = true; // next /mcp call finds no session
  const replies = await pump(bridge, [
    JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: {} }),
    JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list", params: {} }),
  ]);
  assert.equal(replies.length, 2);
  assert.equal(replies[1].result.tools[0].name, "call_api", "tools/list succeeded after recovery");
  const methods = phone.state.seen.mcpBodies.map((m) => m.method);
  assert.ok(methods.includes("initialize") && methods.filter((m) => m === "initialize").length >= 2, "bridge re-initialized");
  await phone.close();
});

test("a revoked token yields a clear JSON-RPC error and forgets the config", async () => {
  const phone = await startFakePhone();
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  const configPath = join(tmp, "mobile.json");
  const bridge = await MobileBridge.create({ url: phone.url, credentials: creds, configPath });
  for (const t of phone.state.trusted.keys()) phone.state.rejectTokens.add(t);
  const replies = await pump(bridge, [JSON.stringify({ jsonrpc: "2.0", id: 7, method: "tools/list", params: {} })]);
  assert.equal(replies[0].error.code, -32000);
  assert.match(replies[0].error.message, /rejected this device token/);
  assert.equal(JSON.parse(readFileSync(configPath, "utf8") || "null"), null, "config cleared");
  await phone.close();
});

test("an unreachable phone yields a JSON-RPC error mentioning the URL", async () => {
  const phone = await startFakePhone();
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  const bridge = await MobileBridge.create({ url: phone.url, credentials: creds, configPath: join(tmp, "mobile.json") });
  await phone.close(); // app closed / phone left the Wi‑Fi
  const replies = await pump(bridge, [JSON.stringify({ jsonrpc: "2.0", id: 3, method: "tools/list", params: {} })]);
  assert.equal(replies.length, 1);
  assert.equal(replies[0].error.code, -32000);
  assert.match(replies[0].error.message, /unreachable at http:\/\/127\.0\.0\.1:\d+/);
});

test("pairing disabled on the phone is reported", async () => {
  const phone = await startFakePhone({ pairingMode: "off" });
  phone.state.pairingMode = "off";
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  await assert.rejects(
    MobileBridge.create({ url: phone.url, credentials: creds, configPath: join(tmp, "mobile.json") }),
    /Pairing is disabled/,
  );
  await phone.close();
});

test("denied on the phone is reported", async () => {
  const phone = await startFakePhone({ approve: false });
  const tmp = mkdtempSync(join(tmpdir(), "aschub-"));
  await assert.rejects(
    MobileBridge.create({ url: phone.url, credentials: creds, configPath: join(tmp, "mobile.json") }),
    /denied by the user|403/,
  );
  await phone.close();
});

test("client rejects a tampered phone confirm", () => {
  const c = new PairingClient();
  // Derive against a wrong confirm must throw.
  const ecdh = createECDH("prime256v1");
  ecdh.generateKeys();
  assert.throws(() => c.derive(ecdh.getPublicKey().toString("base64url"), Buffer.alloc(32).toString("base64url")), /confirm mismatch/);
});

test("helpers: b64url round trip and ipv4 preference", () => {
  const buf = Buffer.from([0xff, 0xfe, 0x00, 0x2b]);
  assert.equal(__testing.b64url(buf), "__4AKw");
  assert.deepEqual(__testing.unb64url("__4AKw"), buf);
  assert.equal(__testing.ipv4Of(["127.0.0.1", "10.0.0.5"]), "10.0.0.5");
  assert.equal(__testing.ipv4Of([], "192.168.1.5"), "192.168.1.5");
});
