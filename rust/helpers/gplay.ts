import { GoogleAuth } from "google-auth-library";

/**
 * Minimal Google Play Developer API client (Node 18+).
 *
 * Dependencies: `npm i google-auth-library`. Authenticates as a service
 * account (Google Cloud Console > IAM & Admin > Service Accounts; the account
 * also needs permissions in Play Console > Users and permissions) through
 * `google-auth-library`, which mints and refreshes the OAuth2 access token.
 *
 * Snippets pass absolute URLs because Google spreads the Play APIs over
 * several hosts (androidpublisher, playdeveloperreporting, playgameservices,
 * playintegrity, playcustomapp).
 */
export interface GPLAYResponse {
  status: number;
  json: any;
}

export type GPLAYMethod = "GET" | "POST" | "PATCH" | "PUT" | "DELETE";

export type GPLAYQuery = Record<string, string | string[] | undefined>;

const keyFile = process.env.GOOGLE_PLAY_SERVICE_ACCOUNT_FILE ?? "<path/to/service-account.json>";
const scopes = (process.env.GOOGLE_PLAY_SCOPES ??
  "https://www.googleapis.com/auth/androidpublisher https://www.googleapis.com/auth/playdeveloperreporting"
).split(/\s+/);

export const auth = new GoogleAuth({ keyFile, scopes });

/** A valid access token (minted once, refreshed by the library when it expires). */
export async function token(): Promise<string> {
  const client = await auth.getClient();
  const res = await client.getAccessToken();
  if (!res.token) throw new Error("google-auth-library returned no access token");
  return res.token;
}

/** One request; Google's `{ error: { code, message, status } }` becomes an Error. */
export async function send(
  method: GPLAYMethod,
  url: string,
  query: GPLAYQuery = {},
  body?: unknown,
): Promise<GPLAYResponse> {
  const client = await auth.getClient();
  const res = await client.request<GPLAYResponse["json"]>({
    method,
    url,
    params: Object.fromEntries(Object.entries(query).filter(([, v]) => v !== undefined)),
    data: body,
  });
  return { status: res.status, json: res.data };
}

export async function get(url: string, query: GPLAYQuery = {}): Promise<GPLAYResponse> {
  return send("GET", url, query);
}

export async function post(url: string, body?: unknown, query: GPLAYQuery = {}): Promise<GPLAYResponse> {
  return send("POST", url, query, body);
}

export async function patch(url: string, body: unknown, query: GPLAYQuery = {}): Promise<GPLAYResponse> {
  return send("PATCH", url, query, body);
}

export async function del(url: string, query: GPLAYQuery = {}): Promise<GPLAYResponse> {
  return send("DELETE", url, query);
}
