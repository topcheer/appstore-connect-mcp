//! msstore/auth.rs - Azure AD client-credential authentication for the
//! Microsoft Store submission API (specs: "Create and manage submissions using
//! Microsoft Store services", step 2).
//!
//! Prerequisites (Partner Center > Account settings > User management): an
//! Azure AD application is associated with the Partner Center account and the
//! Store submission API; its **tenant id**, **client id** and a **key** (client
//! secret) are the credentials. The token endpoint is
//! `POST https://login.microsoftonline.com/{tenant}/oauth2/token` with
//! `grant_type=client_credentials` and
//! `resource=https://manage.devcenter.microsoft.com`; the token lives 60 minutes.
//!
//! Environment (R-AUTH): `MICROSOFT_STORE_TENANT_ID`, `MICROSOFT_STORE_CLIENT_ID`,
//! `MICROSOFT_STORE_CLIENT_SECRET`, or a pre-minted `MICROSOFT_STORE_ACCESS_TOKEN`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Token endpoint of the public cloud; `MSSTORE_AUTH_BASE` overrides it (tests,
/// sovereign clouds such as `https://login.microsoftonline.us`).
pub const DEFAULT_AUTH_BASE: &str = "https://login.microsoftonline.com";
/// Resource the access token is minted for; also the API host.
pub const RESOURCE: &str = "https://manage.devcenter.microsoft.com";
/// Refresh the cached token this long before its 60-minute expiry.
const TOKEN_TTL: Duration = Duration::from_secs(50 * 60);
/// Refresh earlier when `--check` forces it (`force = true`).
const FORCE_WINDOW: Duration = Duration::from_secs(55 * 60);

/// Credentials of the `msstore-mcp` server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MsCredentials {
    #[serde(rename = "tenantId", default, skip_serializing_if = "String::is_empty")]
    pub tenant_id: String,
    #[serde(rename = "clientId", default)]
    pub client_id: String,
    #[serde(
        rename = "clientSecret",
        default,
        skip_serializing_if = "String::is_empty"
    )]
    pub client_secret: String,
    /// A pre-minted access token (skips the token endpoint; expires within the hour).
    #[serde(
        rename = "accessToken",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub access_token: Option<String>,
}

impl MsCredentials {
    /// Credentials from the environment; all empty when nothing is set.
    pub fn from_env() -> Self {
        let var = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Self {
            tenant_id: var("MICROSOFT_STORE_TENANT_ID").unwrap_or_default(),
            client_id: var("MICROSOFT_STORE_CLIENT_ID").unwrap_or_default(),
            client_secret: var("MICROSOFT_STORE_CLIENT_SECRET").unwrap_or_default(),
            access_token: var("MICROSOFT_STORE_ACCESS_TOKEN"),
        }
    }

    /// Something to authenticate with: a token, or the client-credential triple.
    pub fn is_configured(&self) -> bool {
        self.access_token.is_some()
            || (!self.tenant_id.is_empty()
                && !self.client_id.is_empty()
                && !self.client_secret.is_empty())
    }

    /// Full client credentials (the token endpoint needs all three).
    pub fn has_client_credentials(&self) -> bool {
        !self.tenant_id.is_empty() && !self.client_id.is_empty() && !self.client_secret.is_empty()
    }

    /// Reject a partial configuration early with the names of the missing parts.
    pub fn validate(&self) -> Result<(), String> {
        if self.access_token.is_some() {
            return Ok(());
        }
        let missing: Vec<&str> = [
            (!self.tenant_id.is_empty(), "MICROSOFT_STORE_TENANT_ID"),
            (!self.client_id.is_empty(), "MICROSOFT_STORE_CLIENT_ID"),
            (
                !self.client_secret.is_empty(),
                "MICROSOFT_STORE_CLIENT_SECRET",
            ),
        ]
        .into_iter()
        .filter(|(ok, _)| !ok)
        .map(|(_, name)| name)
        .collect();
        if missing.is_empty() {
            Ok(())
        } else if missing.len() == 3 {
            Err("Microsoft Store credentials are not configured: set MICROSOFT_STORE_TENANT_ID, MICROSOFT_STORE_CLIENT_ID and MICROSOFT_STORE_CLIENT_SECRET (Azure AD application associated with the Partner Center account), or MICROSOFT_STORE_ACCESS_TOKEN.".into())
        } else {
            Err(format!(
                "incomplete Microsoft Store credentials: {} missing",
                missing.join(", ")
            ))
        }
    }
}

/// One cached access token.
#[derive(Clone)]
struct Cached {
    token: String,
    obtained: Instant,
}

/// Thread-safe token cache: at most one token per credentials set, refreshed
/// 10 minutes before the 60-minute expiry. `force` re-mints unconditionally
/// (after a 401, or for `--check`).
#[derive(Clone, Default)]
pub struct TokenCache {
    inner: Arc<Mutex<Option<Cached>>>,
}

impl TokenCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&self) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn cached(&self, force: bool, window: Duration) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|c| (!force && c.obtained.elapsed() < window).then(|| c.token.clone()))
    }

    fn store(&self, token: String) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cached {
            token,
            obtained: Instant::now(),
        });
    }

    /// A bearer token for the API. Demo mode answers without a network call.
    pub async fn get_token(&self, creds: &MsCredentials, force: bool) -> Result<String, String> {
        if let Some(t) = &creds.access_token {
            return Ok(t.clone());
        }
        if let Some(t) = self.cached(force, if force { FORCE_WINDOW } else { TOKEN_TTL }) {
            return Ok(t);
        }
        let token = mint(creds).await?;
        self.store(token.clone());
        Ok(token)
    }
}

fn auth_base() -> String {
    std::env::var("MSSTORE_AUTH_BASE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim_end_matches('/').to_string())
        .unwrap_or_else(|| DEFAULT_AUTH_BASE.to_string())
}

/// Client-credentials grant. Errors carry the Azure AD `error` code and
/// `error_description` (e.g. `invalid_client` for a revoked key, `unauthorized_client`
/// when the application is not associated with the Partner Center account).
pub async fn mint(creds: &MsCredentials) -> Result<String, String> {
    creds.validate()?;
    if !creds.has_client_credentials() {
        return Err(
            "cannot mint a token: tenant id, client id and client secret are all required".into(),
        );
    }
    // `MSSTORE_AUTH_BASE` may carry a `{}` tenant placeholder.
    let base = auth_base();
    let url = if base.contains("{}") {
        format!("{}/oauth2/token", base.replace("{}", &creds.tenant_id))
    } else {
        format!("{}/{}/oauth2/token", base, creds.tenant_id)
    };
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default();
    let form = format!(
        "grant_type=client_credentials&client_id={}&client_secret={}&resource={}",
        urlencode(&creds.client_id),
        urlencode(&creds.client_secret),
        urlencode(RESOURCE)
    );
    let resp = http
        .post(&url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(form)
        .send()
        .await
        .map_err(|e| {
            format!(
                "cannot reach the Azure AD token endpoint {}: {e}",
                auth_base()
            )
        })?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    let json: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    if !status.is_success() {
        let code = json["error"].as_str().unwrap_or("unknown");
        let detail = json["error_description"]
            .as_str()
            .map(|d| d.split('\n').next().unwrap_or(d).to_string())
            .unwrap_or_default();
        return Err(format!(
            "Azure AD token request failed (HTTP {}): {code}. {detail} {}. {HINT}",
            status.as_u16(),
            hint_for_auth(code)
        ));
    }
    json["access_token"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "Azure AD returned no access_token".to_string())
}

const HINT: &str = "Check Partner Center > Account settings > User management: the Azure AD application must be associated with the account, and its client id/secret must match (Add new key).";

/// `application/x-www-form-urlencoded` escaping of one value.
fn urlencode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn hint_for_auth(code: &str) -> &'static str {
    match code {
        "invalid_client" => "The client id/secret is wrong or the key was revoked or expired.",
        "unauthorized_client" => {
            "The Azure AD application is not allowed to use the client-credentials grant: add an application permission or associate it with Partner Center."
        }
        "invalid_request" => {
            "The tenant id is malformed (use the Tenant ID GUID shown in Partner Center)."
        }
        "invalid_grant" => "The tenant does not exist or the application is not in that tenant.",
        _ => "",
    }
}

/// What `--check` prints: whether the credentials reach the Store API and the
/// first apps of the account.
#[derive(Serialize, Debug, Default)]
pub struct CheckReport {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// `azure-ad` when a token was minted here, `token` when a pre-minted one was used.
    #[serde(rename = "via", skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    pub apps: Vec<Value>,
}

/// Verify the credentials: mint a token (unless a pre-minted one is given) and
/// list the account's apps. Never prints the token or the secret.
pub async fn verify_credentials(
    creds: &MsCredentials,
    api_base: &str,
) -> Result<CheckReport, String> {
    let mut report = CheckReport::default();
    let token = TokenCache::new().get_token(creds, true).await?;
    report.via = Some(
        if creds.access_token.is_some() {
            "token"
        } else {
            "azure-ad"
        }
        .into(),
    );
    report.tenant_id = (!creds.tenant_id.is_empty()).then(|| creds.tenant_id.clone());
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default();
    let resp = http
        .get(format!(
            "{}/applications?top=10",
            api_base.trim_end_matches('/')
        ))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("cannot reach the Microsoft Store submission API: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let err = super::error::parse(status.as_u16(), &body);
        return Err(err.tool_text("applications_list"));
    }
    let json: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    report.apps = app_summaries(&json);
    report.ok = true;
    Ok(report)
}

/// `id` / `primaryName` of every app in an `applications` page.
fn app_summaries(page: &Value) -> Vec<Value> {
    page["value"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| serde_json::json!({ "id": v["id"], "primaryName": v["primaryName"] }))
                .collect()
        })
        .unwrap_or_default()
}

/// `MCP_DEMO=1 --check`: the successful report built from a page of the fixture
/// world, so a rehearsal never calls the Store (R-DEMO-1). `via` says `demo`.
pub fn demo_report(page: &Value) -> CheckReport {
    CheckReport {
        ok: true,
        error: None,
        via: Some("demo".into()),
        tenant_id: None,
        apps: app_summaries(page),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_report_lists_the_apps_of_a_fixture_page() {
        let page = serde_json::json!({ "value": [
            { "id": "9NBLGGH4R315", "primaryName": "Contoso App", "packageFamilyName": "x" },
            { "id": "9ABC", "primaryName": "Second" }
        ] });
        let r = demo_report(&page);
        assert!(r.ok && r.via.as_deref() == Some("demo"));
        assert_eq!(r.apps.len(), 2);
        assert_eq!(r.apps[0]["id"], "9NBLGGH4R315");
        assert_eq!(r.apps[0]["primaryName"], "Contoso App");
        assert_eq!(
            r.apps[0].as_object().map(|o| o.len()),
            Some(2),
            "only the summary fields"
        );
        assert!(demo_report(&serde_json::json!({})).apps.is_empty());
    }

    #[test]
    fn validate_names_the_missing_parts() {
        let e = MsCredentials::default().validate().unwrap_err();
        assert!(e.contains("MICROSOFT_STORE_TENANT_ID"), "{e}");
        let partial = MsCredentials {
            tenant_id: "t".into(),
            ..Default::default()
        };
        let e = partial.validate().unwrap_err();
        assert!(
            e.contains("MICROSOFT_STORE_CLIENT_ID") && e.contains("MICROSOFT_STORE_CLIENT_SECRET"),
            "{e}"
        );
        assert!(!partial.is_configured() && !partial.has_client_credentials());
        let full = MsCredentials {
            tenant_id: "t".into(),
            client_id: "c".into(),
            client_secret: "s".into(),
            access_token: None,
        };
        assert!(full.is_configured() && full.has_client_credentials());
        assert!(full.validate().is_ok());
        let token_only = MsCredentials {
            access_token: Some("ey...".into()),
            ..Default::default()
        };
        assert!(token_only.is_configured() && token_only.validate().is_ok());
        assert!(!token_only.has_client_credentials());
    }

    #[tokio::test]
    async fn token_endpoint_is_the_tenant_one() {
        assert_eq!(
            format!("{}/{}/oauth2/token", DEFAULT_AUTH_BASE, "T"),
            "https://login.microsoftonline.com/T/oauth2/token"
        );
        assert!(auth_base().starts_with("https://login.microsoftonline."));
        assert_eq!(RESOURCE, "https://manage.devcenter.microsoft.com");
    }

    #[tokio::test]
    async fn mint_rejects_incomplete_credentials_without_a_request() {
        let e = mint(&MsCredentials::default()).await.unwrap_err();
        assert!(e.contains("MICROSOFT_STORE_TENANT_ID"), "{e}");
        let e = mint(&MsCredentials {
            tenant_id: "t".into(),
            client_id: "c".into(),
            client_secret: String::new(),
            access_token: None,
        })
        .await
        .unwrap_err();
        assert!(e.contains("MICROSOFT_STORE_CLIENT_SECRET"), "{e}");
    }

    #[tokio::test]
    async fn token_cache_returns_the_preminted_token_and_skips_the_endpoint() {
        let cache = TokenCache::new();
        let creds = MsCredentials {
            access_token: Some("pre".into()),
            ..Default::default()
        };
        assert_eq!(cache.get_token(&creds, false).await.unwrap(), "pre");
        assert_eq!(cache.get_token(&creds, true).await.unwrap(), "pre");
    }

    #[test]
    fn check_report_hides_the_secret() {
        let r = CheckReport {
            ok: true,
            error: None,
            via: Some("azure-ad".into()),
            tenant_id: Some("t".into()),
            apps: vec![serde_json::json!({ "id": "9NBLGGH4R315", "primaryName": "A" })],
        };
        let s = serde_json::to_string(&r).unwrap();
        assert!(s.contains("9NBLGGH4R315") && !s.contains("secret"));
    }
}
