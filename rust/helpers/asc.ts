import { createSign } from "node:crypto";

/**
 * Minimal App Store Connect API client (Node 18+, zero dependencies).
 *
 * - Signs the ES256 JWT with your .p8 key (App Store Connect → Users and
 *   Access → Integrations → App Store Connect API) and caches it for ~19 min.
 * - Speaks JSON:API: responses come back as plain JSON, Apple's `errors[]`
 *   becomes an Error with `status`/`code`/`detail`, `getAll` follows `links.next`.
 *
 * Configure via environment (APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _PRIVATE_KEY).
 */
export interface ASCResponse {
  status: number;
  json: any;
}

export type ASCQuery = Record<string, string | string[]>;

const BASE = "https://api.appstoreconnect.apple.com";
const issuerId = process.env.APP_STORE_CONNECT_ISSUER_ID ?? "<ISSUER_ID>";
const keyId = process.env.APP_STORE_CONNECT_KEY_ID ?? "<KEY_ID>";
const p8 =
  process.env.APP_STORE_CONNECT_PRIVATE_KEY ??
  "-----BEGIN PRIVATE KEY-----\n<PASTE YOUR .p8 KEY BODY HERE>\n-----END PRIVATE KEY-----";

let cached: { token: string; expiresAt: number } | undefined;

function b64url(input: string | Buffer): string {
  return Buffer.from(input).toString("base64url");
}

/** ES256 JWT (`kid` header, `iss`/`iat`/`exp`/`aud` claims), cached. */
export function token(): string {
  const now = Math.floor(Date.now() / 1000);
  if (cached && cached.expiresAt > now + 60) return cached.token;
  const header = b64url(JSON.stringify({ alg: "ES256", kid: keyId, typ: "JWT" }));
  const payload = b64url(JSON.stringify({ iss: issuerId, iat: now, exp: now + 20 * 60, aud: "appstoreconnect-v1" }));
  const input = `${header}.${payload}`;
  // P1363 (r||s) is what ES256 expects; Node's default would be DER.
  const signature = createSign("SHA256").update(input).sign({ key: p8, dsaEncoding: "ieee-p1363" });
  cached = { token: `${input}.${b64url(signature)}`, expiresAt: now + 20 * 60 };
  return cached.token;
}

function buildQuery(query: ASCQuery): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) out[key] = Array.isArray(value) ? value.join(",") : value;
  return out;
}

/** One request. `path` may be a full `links.next` URL. */
export async function send(method: string, path: string, query: ASCQuery = {}, body?: unknown): Promise<ASCResponse> {
  const url = new URL(path.startsWith("http") ? path : BASE + path);
  for (const [key, value] of Object.entries(buildQuery(query))) url.searchParams.set(key, value);
  const headers: Record<string, string> = { Authorization: `Bearer ${token()}`, Accept: "application/json" };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch(url, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  const text = await response.text();
  const json = text ? JSON.parse(text) : null;
  if (response.status < 200 || response.status >= 300) {
    const error = json?.errors?.[0];
    throw Object.assign(new Error(`ASC ${response.status} ${error?.code ?? ""}: ${error?.detail ?? text}`), {
      status: response.status,
      code: error?.code,
      detail: error?.detail,
    });
  }
  return { status: response.status, json };
}

export const ASC = {
  token,
  get: (path: string, query: ASCQuery = {}) => send("GET", path, query),
  post: (path: string, body: unknown, query: ASCQuery = {}) => send("POST", path, query, body),
  patch: (path: string, body: unknown) => send("PATCH", path, {}, body),
  delete: (path: string) => send("DELETE", path),
  /** Follow JSON:API `links.next`; `pluck` maps each page's `data` array to what you want. */
  getAll: async <T>(path: string, query: ASCQuery = {}, pluck: (data: any[]) => T[] = (data) => data as T[]): Promise<T[]> => {
    const items: T[] = [];
    let next: string | null = path;
    let pageQuery = query;
    while (next) {
      const { json } = await send("GET", next, pageQuery);
      pageQuery = {};
      if (json?.data) items.push(...pluck(json.data));
      next = json?.links?.next ?? null;
    }
    return items;
  },
};
