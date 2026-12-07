/**
 * Minimal Microsoft Store submission API client (Node 18+, no dependencies).
 *
 * Authenticates with the Azure AD client-credential flow (`POST
 * https://login.microsoftonline.com/{tenant}/oauth2/token`) and caches the
 * access token until 5 minutes before it expires. The Azure AD application must
 * be associated with the Partner Center account (Account settings > User
 * management > Add Azure AD application).
 *
 * Snippets pass absolute URLs: the submission API lives under
 * https://manage.devcenter.microsoft.com/v1.0/my.
 *
 * Configure via environment (MICROSOFT_STORE_TENANT_ID, MICROSOFT_STORE_CLIENT_ID,
 * MICROSOFT_STORE_CLIENT_SECRET, optional MSSTORE_AUTH_BASE).
 */
export interface MSSTOREResponse {
  status: number;
  json: any;
}

export type MSSTOREMethod = "GET" | "POST" | "PATCH" | "PUT" | "DELETE";

export type MSSTOREQuery = Record<string, string | string[] | undefined>;

const tenantId = process.env.MICROSOFT_STORE_TENANT_ID ?? "<TENANT_ID>";
const clientId = process.env.MICROSOFT_STORE_CLIENT_ID ?? "<CLIENT_ID>";
const clientSecret = process.env.MICROSOFT_STORE_CLIENT_SECRET ?? "<CLIENT_SECRET>";
const authority = (process.env.MSSTORE_AUTH_BASE ?? "https://login.microsoftonline.com").replace(/\/$/, "");

let cached: { token: string; expiresAt: number } | undefined;

/** A valid Azure AD access token (minted again 5 minutes before it expires). */
export async function token(): Promise<string> {
  if (cached && Date.now() < cached.expiresAt) return cached.token;
  const form = new URLSearchParams({
    grant_type: "client_credentials",
    client_id: clientId,
    client_secret: clientSecret,
    resource: "https://manage.devcenter.microsoft.com",
  });
  const res = await fetch(`${authority}/${tenantId}/oauth2/token`, {
    method: "POST",
    headers: {
      "Content-Type": "application/x-www-form-urlencoded",
      Accept: "application/json",
    },
    body: form,
  });
  const json: any = await res.json().catch(() => undefined);
  if (!res.ok || !json?.access_token) {
    throw new Error(
      `token endpoint HTTP ${res.status}: ${json?.error_description ?? json?.error ?? "no access token"}`,
    );
  }
  const lifetime = Number(json.expires_in ?? 3600);
  cached = { token: json.access_token as string, expiresAt: Date.now() + Math.max(60, lifetime - 300) * 1000 };
  return cached.token;
}

/** One request; the Store's `errors[]` object becomes an Error. */
export async function send(
  method: MSSTOREMethod,
  url: string,
  query: MSSTOREQuery = {},
  body?: unknown,
): Promise<MSSTOREResponse> {
  const target = new URL(url);
  for (const [k, v] of Object.entries(query)) {
    if (v !== undefined) target.searchParams.set(k, String(v));
  }
  const res = await fetch(target, {
    method,
    headers: {
      Authorization: `Bearer ${await token()}`,
      Accept: "application/json",
      ...(body !== undefined ? { "Content-Type": "application/json" } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json: any = await res.json().catch(() => undefined);
  if (!res.ok) {
    const err = Array.isArray(json?.errors) ? json.errors[0] : (json ?? {});
    throw new Error(`HTTP ${res.status} ${err?.code ?? ""}: ${err?.message ?? JSON.stringify(json).slice(0, 200)}`);
  }
  return { status: res.status, json };
}

export async function get(url: string, query: MSSTOREQuery = {}): Promise<MSSTOREResponse> {
  return send("GET", url, query);
}

export async function post(url: string, body?: unknown, query: MSSTOREQuery = {}): Promise<MSSTOREResponse> {
  return send("POST", url, query, body);
}

export async function patch(url: string, body: unknown, query: MSSTOREQuery = {}): Promise<MSSTOREResponse> {
  return send("PATCH", url, query, body);
}

export async function del(url: string, query: MSSTOREQuery = {}): Promise<MSSTOREResponse> {
  return send("DELETE", url, query);
}

/** PUT raw bytes to an Azure Blob SAS URL: the submission ZIP to the `fileUploadUrl` of a submission. No Store token. */
export async function upload(url: string, data: Uint8Array | ArrayBuffer | Blob): Promise<MSSTOREResponse> {
  const res = await fetch(url, {
    method: "PUT",
    headers: { "x-ms-blob-type": "BlockBlob", "Content-Type": "application/zip" },
    body: data as BodyInit,
  });
  const text = await res.text();
  let json: unknown;
  try {
    json = text ? JSON.parse(text) : undefined;
  } catch {
    json = text;
  }
  if (!res.ok) throw new Error(`HTTP ${res.status}: ${text.slice(0, 200)}`);
  return { status: res.status, json };
}
