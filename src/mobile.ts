/**
 * mobile.ts — the `--mobile` bridge.
 *
 * Turns the ASC Hub iPhone app into an MCP server for clients that only speak
 * stdio (ggcode, Claude Desktop, Cursor, VS Code):
 *
 *   1. Discover the phone over Bonjour (`_mcp._tcp`, TXT vendor=asc-hub) or use
 *      an explicit URL / saved config.
 *   2. Pair using protocol `p256-aesgcm` v1: ECDH P-256 → HKDF-SHA256 →
 *      AES-256-GCM, HMAC confirms both ways (mirrors rust/src/pairing.rs).
 *      The .p8 key only ever crosses the LAN encrypted.
 *   3. Relay newline-delimited JSON-RPC from stdin to `POST /mcp` (bearer
 *      device token, `mcp-session-id`), writing responses back to stdout.
 *
 * Everything diagnostic goes to stderr; stdout is the protocol.
 */

import { createCipheriv, createECDH, createHmac, hkdfSync, randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { timingSafeEqual } from "node:crypto";
import Bonjour from "bonjour-service";
import { SERVER_VERSION } from "./version.js";

export const PAIR_PROTOCOL = "p256-aesgcm";
const HKDF_INFO = "asc-hub-pair/v1";
const SERVICE_TYPE = "mcp._tcp";

export interface MobileCredentials {
  issuerId: string;
  keyId: string;
  /** PEM string (as returned by parsePrivateKey). */
  privateKey: string;
}

export interface MobileSavedConfig {
  version: 1;
  /** Stable id for this bridge install (one trusted-client entry per install). */
  clientId?: string;
  url: string;
  deviceToken: string;
  deviceId: string;
  deviceName: string;
  pairedAt: number;
}

export interface MobileBridgeOptions {
  verbose?: boolean;
  /** Explicit `http://ip:port` — skips discovery. */
  url?: string;
  /** deviceId or device name to prefer when several phones are visible. */
  device?: string;
  configPath?: string;
  credentials?: MobileCredentials;
  /** Ask the phone to keep the key in its Keychain (default true). */
  remember?: boolean;
  clientName?: string;
  clientVersion?: string;
  fetch?: typeof fetch;
  /** Test seams; default to process.stdin / process.stdout. */
  input?: NodeJS.ReadableStream;
  output?: NodeJS.WritableStream;
  /** Test seam: skip mDNS and return candidates directly. */
  discover?: () => Promise<DiscoveredPhone[]>;
}

export interface DiscoveredPhone {
  name: string;
  deviceId: string;
  url: string;
  pairing: string;
  version: string;
}

export function defaultConfigPath(): string {
  const base = process.env.XDG_CONFIG_HOME || join(homedir(), ".config");
  return join(base, "appstore-connect-mcp", "mobile.json");
}

// ---------------------------------------------------------------------------
// crypto helpers (base64url, no padding — same wire encoding as the phone)
// ---------------------------------------------------------------------------

function b64url(buf: Buffer): string {
  return buf.toString("base64url");
}

function unb64url(s: string): Buffer {
  return Buffer.from(s, "base64url");
}

function hmac(key: Buffer, parts: Buffer[]): Buffer {
  const h = createHmac("sha256", key);
  for (const p of parts) h.update(p);
  return h.digest();
}

/** Client side of the handshake, split so tests can verify each step. */
export class PairingClient {
  readonly ecdh = createECDH("prime256v1");
  readonly clientKey: Buffer;
  readonly nonce = randomBytes(16);

  constructor() {
    this.ecdh.generateKeys();
    this.clientKey = this.ecdh.getPublicKey();
  }

  /** Derive the session key from the phone's public key and verify its confirm. */
  derive(phoneKeyB64: string, confirmB64: string): { sessionKey: Buffer; clientConfirm: Buffer } {
    const phoneKey = unb64url(phoneKeyB64);
    const shared = this.ecdh.computeSecret(phoneKey);
    const sessionKey = Buffer.from(hkdfSync("sha256", shared, this.nonce, HKDF_INFO, 32));
    const expectedConfirm = hmac(sessionKey, [this.nonce, this.clientKey, phoneKey]);
    const confirm = unb64url(confirmB64);
    if (confirm.length !== expectedConfirm.length || !timingSafeEqual(confirm, expectedConfirm)) {
      throw new Error("phone confirm mismatch");
    }
    const clientConfirm = hmac(sessionKey, [this.nonce, phoneKey, this.clientKey]);
    return { sessionKey, clientConfirm };
  }

  /** AES-256-GCM with AAD = pairId, tag returned separately. */
  encrypt(sessionKey: Buffer, pairId: string, plaintext: Buffer): { iv: string; ciphertext: string; tag: string } {
    const iv = randomBytes(12);
    const cipher = createCipheriv("aes-256-gcm", sessionKey, iv);
    cipher.setAAD(Buffer.from(pairId, "utf8"));
    const ct = Buffer.concat([cipher.update(plaintext), cipher.final()]);
    return { iv: b64url(iv), ciphertext: b64url(ct), tag: b64url(cipher.getAuthTag()) };
  }
}

// ---------------------------------------------------------------------------
// discovery
// ---------------------------------------------------------------------------

function ipv4Of(addresses: string[] | undefined, host: string | undefined): string | undefined {
  const v4 = (addresses ?? []).find((a) => /^\d+\.\d+\.\d+\.\d+$/.test(a) && !a.startsWith("127."));
  if (v4) return v4;
  if (host && /^\d+\.\d+\.\d+\.\d+$/.test(host)) return host;
  return undefined;
}

async function discoverPhones(timeoutMs = 15_000): Promise<DiscoveredPhone[]> {
  return new Promise((resolve) => {
    const found = new Map<string, DiscoveredPhone>();
    const bonjour = new Bonjour();
    const finish = () => {
      bonjour.destroy();
      resolve([...found.values()]);
    };
    const timer = setTimeout(finish, timeoutMs);
    timer.unref();
    try {
      // bonjour-service takes the bare service name (`mcp` → `_mcp._tcp`).
      bonjour.find({ type: "mcp", protocol: "tcp" }, (service) => {
        const txt = (service.txt ?? {}) as Record<string, string>;
        if (txt.vendor !== "asc-hub") return;
        const ip = ipv4Of(service.addresses, service.host);
        if (!ip) return;
        found.set(`${service.name}@${ip}`, {
          name: txt.name || service.name,
          deviceId: txt.deviceId || service.name,
          url: `http://${ip}:${service.port}`,
          pairing: txt.pairing || PAIR_PROTOCOL,
          version: txt.version || "",
        });
        // Give mDNS a moment to collect all phones, then stop early.
        setTimeout(() => {
          clearTimeout(timer);
          finish();
        }, 2500).unref();
      });
    } catch {
      clearTimeout(timer);
      finish();
    }
  });
}

// ---------------------------------------------------------------------------
// the bridge
// ---------------------------------------------------------------------------

export class MobileBridge {
  private constructor(
    readonly url: string,
    private deviceToken: string,
    readonly deviceName: string,
    private readonly deviceId: string,
    private readonly configPath: string,
    private readonly opts: Required<Pick<MobileBridgeOptions, "verbose" | "fetch" | "remember">> & MobileBridgeOptions,
    private sessionId?: string,
  ) {}

  static async create(opts: MobileBridgeOptions = {}): Promise<MobileBridge> {
    const fetchImpl = opts.fetch ?? fetch;
    const configPath = opts.configPath ?? defaultConfigPath();
    const verbose = !!opts.verbose;
    const log = (m: string) => {
      if (verbose) process.stderr.write(`[appstore-connect-mcp] ${m}\n`);
    };

    // 1. Saved config for this phone (explicit URL match or Bonjour probe) that
    //    still answers → reuse. If the phone has no key and we have one, pair
    //    again to hand it over.
    const saved = readConfig(configPath);
    const explicitUrl = opts.url?.replace(/\/+$/, "");
    const savedMatches = !!saved && (explicitUrl ? saved.url === explicitUrl : await probe(fetchImpl, saved.url, saved.deviceId));
    if (saved && savedMatches) {
      const info = await infoOf(fetchImpl, saved.url).catch(() => undefined);
      const credsNow = opts.credentials ?? credentialsFromEnv();
      if (info && info.credentialsReady) {
        log(`reusing ${saved.deviceName} at ${saved.url}`);
        return new MobileBridge(saved.url, saved.deviceToken, saved.deviceName, saved.deviceId, configPath, { ...opts, verbose, fetch: fetchImpl, remember: opts.remember ?? true });
      }
      if (!credsNow) {
        throw new Error(
          `${saved.deviceName} has no App Store Connect key yet. Set APP_STORE_CONNECT_ISSUER_ID / KEY_ID / P8_FILE so it can be delivered on the next pairing.`,
        );
      }
      log(`${saved.deviceName} has no key yet - pairing again to deliver it (approve on the iPhone)`);
      opts = { ...opts, url: saved.url, credentials: credsNow };
    }
    // 2. Resolve the phone (explicit URL or Bonjour).
    let phone: DiscoveredPhone | undefined;
    if (opts.url) {
      const info = await infoOf(fetchImpl, opts.url);
      phone = { name: info.deviceName, deviceId: info.deviceId, url: opts.url, pairing: info.pairing, version: info.version };
    } else {
      const candidates = opts.discover ? await opts.discover() : await discoverPhones();
      if (opts.device) {
        phone = candidates.find((c) => c.deviceId === opts.device || c.name === opts.device);
      } else if (saved) {
        phone = candidates.find((c) => c.deviceId === saved.deviceId) ?? candidates[0];
      } else {
        phone = candidates[0];
      }
      if (!phone) {
        const seen = candidates.map((c) => `${c.name} (${c.url})`).join(", ");
        throw new Error(
          candidates.length
            ? `No ASC Hub matching "${opts.device}". Found: ${seen}`
            : "No ASC Hub found on this network. Open the app on your iPhone (same Wi‑Fi) or pass --mobile-url http://<ip>:47470",
        );
      }
    }
    if (phone.pairing === "off") {
      throw new Error("Pairing is disabled on this phone (ASC Hub → Today → Pairing → Off).");
    }

    // 3. Pair (needs credentials the first time).
    const creds = opts.credentials ?? credentialsFromEnv();
    if (!creds) {
      throw new Error(
        `First connection to ${phone.name} needs your App Store Connect key: set APP_STORE_CONNECT_ISSUER_ID / APP_STORE_CONNECT_KEY_ID / APP_STORE_CONNECT_P8_FILE (or --issuer-id/--key-id/--p8-file). It is sent once, encrypted, and then lives on the phone.`,
      );
    }

    log(`pairing with ${phone.name} at ${phone.url} — approve the request on the iPhone`);
    // One trusted-client entry per bridge install: a stable random id kept in
    // the config, so two Macs with the same default name never replace each other.
    const clientId = saved?.clientId ?? randomBytes(9).toString("base64url");
    const paired = await pair(fetchImpl, phone.url, creds, {
      remember: opts.remember ?? true,
      clientName: opts.clientName,
      clientVersion: opts.clientVersion,
      clientId,
    });

    // `device` in the pair response is THIS client's trusted-client record on
    // the phone; the phone's own identity (for Bonjour re-resolution) comes
    // from /v1/info or the TXT record.
    writeConfig(configPath, {
      version: 1,
      clientId,
      url: phone.url,
      deviceToken: paired.deviceToken,
      deviceId: phone.deviceId,
      deviceName: phone.name,
      pairedAt: Date.now(),
    });
    log(`paired: key ${paired.verified.keyId} verified · ${paired.verified.apps} apps`);

    return new MobileBridge(phone.url, paired.deviceToken, phone.name, phone.deviceId, configPath, {
      ...opts,
      verbose,
      fetch: fetchImpl,
      remember: opts.remember ?? true,
    });
  }

  /** Forget the saved device token (after a 401). */
  forget(): void {
    try {
      writeConfig(this.configPath, undefined);
    } catch {
      /* ignore */
    }
  }

  /** Relay stdin → POST /mcp → stdout until stdin ends. */
  async relay(): Promise<void> {
    return this.relayWith(process.stdin, process.stdout);
  }

  /** Same with explicit streams (tests). */
  async relayWith(input: NodeJS.ReadableStream, output: NodeJS.WritableStream): Promise<void> {
    const rl = createInterface({ input, crlfDelay: Infinity });
    const write = (line: string) => {
      output.write(line + "\n");
    };

    let queue: Promise<void> = Promise.resolve();
    for await (const line of rl) {
      const text = line.trim();
      if (!text) continue;
      // Preserve ordering: requests are processed sequentially.
      queue = queue.then(async () => {
        const reply = await this.handleLine(text);
        if (reply) write(reply);
      });
    }
    await queue;
  }

  private async handleLine(text: string): Promise<string | undefined> {
    let msg: unknown;
    try {
      msg = JSON.parse(text);
    } catch {
      return JSON.stringify({ jsonrpc: "2.0", id: null, error: { code: -32700, message: "Parse error" } });
    }
    const method = (msg as { method?: string }).method ?? "";
    const isNotification = method.startsWith("notifications/") || (msg as { id?: unknown }).id === undefined;
    const id = (msg as { id?: unknown }).id ?? null;

    let res = await this.post(text);
    if (res.status === 401) {
      // Token revoked or the phone forgot us: tell the client clearly.
      this.forget();
      return JSON.stringify({
        jsonrpc: "2.0",
        id,
        error: { code: -32000, message: "ASC Hub rejected this device token. Restart the bridge to pair again." },
      });
    }
    if ((res.status === 404 || res.status === 400) && !isNotification) {
      // Session lost (app restarted): re-initialize quietly and retry once.
      await this.establishSession();
      res = await this.post(text);
    }
    if (res.status === 202) return undefined; // notification accepted
    const body = await res.text();
    if (!body) return undefined;
    if (res.status >= 400) {
      return JSON.stringify({ jsonrpc: "2.0", id, error: { code: -32000, message: `ASC Hub HTTP ${res.status}: ${body.slice(0, 300)}` } });
    }
    return body;
  }

  private async post(text: string): Promise<Response> {
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
      Authorization: `Bearer ${this.deviceToken}`,
    };
    if (this.sessionId) headers["mcp-session-id"] = this.sessionId;
    try {
      const res = await this.opts.fetch!(`${this.url}/mcp`, { method: "POST", headers, body: text });
      const sid = res.headers.get("mcp-session-id");
      if (sid) this.sessionId = sid;
      return res;
    } catch (err) {
      const message = `ASC Hub unreachable at ${this.url} — is the app open on your iPhone and on the same Wi‑Fi? (${(err as Error).message})`;
      return new Response(JSON.stringify({ error: message }), { status: 503 });
    }
  }

  /** Internal initialize to obtain a fresh session id after the app restarted. */
  private async establishSession(): Promise<void> {
    this.sessionId = undefined;
    const init = JSON.stringify({
      jsonrpc: "2.0",
      id: "bridge-init",
      method: "initialize",
      params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "appstore-connect-mcp bridge", version: SERVER_VERSION } },
    });
    const res = await this.post(init);
    if (res.ok) {
      try {
        await res.text();
      } catch {
        /* ignore */
      }
      const notified = await this.post(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }));
      if (notified.status >= 400) {
        /* the server treats unknown notifications leniently; ignore */
      }
    }
  }
}

// ---------------------------------------------------------------------------
// HTTP helpers
// ---------------------------------------------------------------------------

interface PhoneInfo {
  name: string;
  version: string;
  deviceName: string;
  deviceId: string;
  pairing: string;
  credentialsReady: boolean;
}

async function infoOf(fetchImpl: typeof fetch, url: string): Promise<PhoneInfo> {
  const res = await fetchImpl(`${url}/v1/info`, { signal: AbortSignal.timeout(4000) });
  if (!res.ok) throw new Error(`${url} is not an ASC Hub (/v1/info → ${res.status})`);
  return (await res.json()) as PhoneInfo;
}

async function probe(fetchImpl: typeof fetch, url: string, deviceId: string): Promise<boolean> {
  try {
    const info = await infoOf(fetchImpl, url);
    return info.deviceId === deviceId && info.name === "ASC Hub";
  } catch {
    return false;
  }
}

interface PairResult {
  deviceToken: string;
  device: { id?: string; name?: string };
  verified: { apps: number; keyId: string; issuerId: string };
}

/** Run the p256-aesgcm handshake against the phone. */
export async function pair(
  fetchImpl: typeof fetch,
  url: string,
  creds: MobileCredentials,
  opts: { remember?: boolean; clientName?: string; clientVersion?: string; clientId?: string },
): Promise<PairResult> {
  const client = new PairingClient();
  const startRes = await fetchImpl(`${url}/v1/pair/start`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      client: {
        id: opts.clientId,
        name: opts.clientName ?? "appstore-connect-mcp",
        version: opts.clientVersion ?? SERVER_VERSION,
        platform: process.platform,
      },
      clientKey: b64url(client.clientKey),
      nonce: b64url(client.nonce),
    }),
  });
  if (!startRes.ok) {
    const body = await startRes.text().catch(() => "");
    throw new Error(`Pairing failed (${startRes.status}): ${body.slice(0, 200)}`);
  }
  const start = (await startRes.json()) as { pairId: string; phoneKey: string; confirm: string };
  const { sessionKey, clientConfirm } = client.derive(start.phoneKey, start.confirm);
  const plaintext = Buffer.from(
    JSON.stringify({ issuerId: creds.issuerId, keyId: creds.keyId, p8: creds.privateKey, remember: opts.remember ?? true }),
    "utf8",
  );
  const enc = client.encrypt(sessionKey, start.pairId, plaintext);
  const credRes = await fetchImpl(`${url}/v1/pair/credentials`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ pairId: start.pairId, clientConfirm: b64url(clientConfirm), ...enc }),
  });
  const body = await credRes.json().catch(() => ({ error: "invalid response" }));
  if (!credRes.ok) {
    throw new Error(`Phone rejected the credentials (${credRes.status}): ${(body as { error?: string }).error ?? ""}`);
  }
  return body as unknown as PairResult;
}

// ---------------------------------------------------------------------------
// config + credentials
// ---------------------------------------------------------------------------

function readConfig(path: string): MobileSavedConfig | undefined {
  try {
    if (!existsSync(path)) return undefined;
    const parsed = JSON.parse(readFileSync(path, "utf8")) as MobileSavedConfig;
    if (parsed?.version !== 1 || !parsed.url || !parsed.deviceToken) return undefined;
    return parsed;
  } catch {
    return undefined;
  }
}

function writeConfig(path: string, config: MobileSavedConfig | undefined): void {
  if (!config) {
    try {
      writeFileSync(path, "");
    } catch {
      /* ignore */
    }
    return;
  }
  mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
  writeFileSync(path, JSON.stringify(config, null, 2), { mode: 0o600 });
}

/** Credentials from the usual env vars, if present (optional in mobile mode). */
export function credentialsFromEnv(): MobileCredentials | undefined {
  const issuerId = process.env.APP_STORE_CONNECT_ISSUER_ID || "";
  const keyId = process.env.APP_STORE_CONNECT_KEY_ID || "";
  let p8 = process.env.APP_STORE_CONNECT_PRIVATE_KEY || "";
  const p8File = process.env.APP_STORE_CONNECT_P8_FILE;
  if (!p8 && p8File && existsSync(p8File)) p8 = readFileSync(p8File, "utf8");
  if (!p8 && keyId) {
    // Conventional fastlane / App Store Connect Connect location.
    const candidate = join(homedir(), ".appstoreconnect", "private_keys", `AuthKey_${keyId}.p8`);
    if (existsSync(candidate)) p8 = readFileSync(candidate, "utf8");
    const candidate2 = join(homedir(), "private_keys", `AuthKey_${keyId}.p8`);
    if (!p8 && existsSync(candidate2)) p8 = readFileSync(candidate2, "utf8");
  }
  if (!issuerId || !keyId || !p8) return undefined;
  return { issuerId, keyId, privateKey: p8 };
}

/** Entry point used by index.ts for `--mobile`. */
export async function runMobileBridge(flags: Record<string, string | boolean>): Promise<void> {
  const verbose = flags.verbose === true || process.env.MCP_VERBOSE === "1";
  const creds = credentialsFromEnv();
  if (creds) {
    const { parsePrivateKey } = await import("./auth.js");
    creds.privateKey = parsePrivateKey(creds.privateKey);
  }
  const bridge = await MobileBridge.create({
    verbose,
    url: (flags["mobile-url"] as string) || process.env.ASC_HUB_URL || undefined,
    device: (flags["mobile-device"] as string) || undefined,
    configPath: (flags["mobile-config"] as string) || undefined,
    credentials: creds,
    remember: flags["mobile-session-only"] !== true,
  });
  if (verbose) process.stderr.write(`[appstore-connect-mcp] mobile bridge ready → ${bridge.url}\n`);
  await bridge.relay();
}

// Re-exported for tests.
export const __testing = { hmac, b64url, unb64url, ipv4Of, readConfig, writeConfig };
