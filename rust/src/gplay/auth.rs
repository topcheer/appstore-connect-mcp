//! gplay/auth.rs — service-account OAuth for the Google Play APIs.
//!
//! Google Play authenticates with a Google Cloud **service-account JSON key**
//! (R-AUTH-1): we mint an RS256 JWT assertion and exchange it at
//! `https://oauth2.googleapis.com/token` for a 1-hour access token that is
//! cached in memory exactly like the Apple JWT cache (`crate::auth`).
//!
//! Environment:
//!   GOOGLE_PLAY_SERVICE_ACCOUNT_FILE  path to the service-account JSON
//!   GOOGLE_PLAY_SERVICE_ACCOUNT_JSON  the same JSON inline
//!   GOOGLE_PLAY_SCOPES                space-separated scope override
//!   GOOGLE_PLAY_ACCESS_TOKEN          a ready access token (gcloud / CI):
//!                                     skips the service account entirely
//!   GOOGLE_PLAY_TOKEN_URL             token endpoint override (tests, proxies)

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const TOKEN_INFO_URL: &str = "https://oauth2.googleapis.com/tokeninfo";
/// Access tokens live one hour; refresh two minutes early.
const TOKEN_TTL_SECONDS: u64 = 3600;
const REFRESH_MARGIN_SECONDS: u64 = 120;
const ASSERTION_TTL_SECONDS: u64 = 3600;

/// Scopes needed by the catalogued APIs. `androidpublisher` also covers Play
/// Games configuration (publishing) and the custom-app API; the Reporting and
/// Integrity APIs have their own, and the Play Game Management API
/// (`games/v1management`: hidden players, achievement/score/event resets)
/// needs `games`.
pub const DEFAULT_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/androidpublisher",
    "https://www.googleapis.com/auth/playdeveloperreporting",
    "https://www.googleapis.com/auth/playintegrity",
    "https://www.googleapis.com/auth/games",
];

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("{0}")]
    Config(String),
    #[error("Failed to sign the service-account assertion: {0}")]
    Sign(String),
    #[error("Google token endpoint returned {status}: {message}")]
    Exchange { status: u16, message: String },
    #[error("Google token endpoint unreachable: {0}")]
    Transport(String),
}

/// The subset of a service-account JSON key the flow needs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ServiceAccount {
    #[serde(rename = "type", default)]
    pub account_type: String,
    #[serde(default)]
    pub project_id: String,
    pub client_email: String,
    /// PEM PKCS#8 (`-----BEGIN PRIVATE KEY-----`), `\n` escaped in the JSON.
    #[serde(default)]
    pub private_key: String,
}

impl ServiceAccount {
    /// Parse the JSON Google Console downloads ("keys" page). Accepts the
    /// file as-is or wrapped in `{"google": {...}}` like some secret stores.
    pub fn from_json(text: &str) -> Result<Self, AuthError> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| {
            AuthError::Config(format!("service-account JSON is not valid JSON: {e}"))
        })?;
        let obj = value.get("google").unwrap_or(&value);
        let sa: ServiceAccount = serde_json::from_value(obj.clone()).map_err(|e| {
            AuthError::Config(format!(
                "not a service-account key (expected client_email and private_key): {e}"
            ))
        })?;
        if sa.client_email.is_empty() || sa.private_key.is_empty() {
            return Err(AuthError::Config(
                "service-account JSON lacks client_email or private_key (is this an API key or an OAuth client instead?)".into(),
            ));
        }
        if !sa.account_type.is_empty() && sa.account_type != "service_account" {
            return Err(AuthError::Config(format!(
                "JSON is of type '{}' - download the JSON key of a *service account*",
                sa.account_type
            )));
        }
        Ok(sa)
    }

    pub fn load_file(path: &std::path::Path) -> Result<Self, AuthError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            AuthError::Config(format!(
                "cannot read service-account file {}: {e}",
                path.display()
            ))
        })?;
        Self::from_json(&text)
    }
}

/// Credentials resolved from the environment (R-AUTH-2): either a ready
/// access token, or the service account used to mint one.
#[derive(Clone, Debug)]
pub struct GoogleCredentials {
    pub service_account: Option<ServiceAccount>,
    pub access_token: Option<String>,
    pub scopes: Vec<String>,
    pub token_url: String,
}

impl Default for GoogleCredentials {
    fn default() -> Self {
        Self {
            service_account: None,
            access_token: None,
            scopes: default_scopes(),
            token_url: TOKEN_URL.to_string(),
        }
    }
}

impl GoogleCredentials {
    /// Flag-free resolution used by the CLI and the Hub apps.
    pub fn from_env() -> Result<Self, String> {
        let mut creds = GoogleCredentials::default();
        if let Ok(url) = std::env::var("GOOGLE_PLAY_TOKEN_URL")
            && !url.trim().is_empty()
        {
            creds.token_url = url;
        }
        if let Ok(scopes) = std::env::var("GOOGLE_PLAY_SCOPES")
            && !scopes.trim().is_empty()
        {
            creds.scopes = scopes.split_whitespace().map(str::to_string).collect();
        }
        if let Ok(token) = std::env::var("GOOGLE_PLAY_ACCESS_TOKEN")
            && !token.trim().is_empty()
        {
            creds.access_token = Some(token.trim().to_string());
            return Ok(creds);
        }
        let inline = std::env::var("GOOGLE_PLAY_SERVICE_ACCOUNT_JSON").unwrap_or_default();
        let path = std::env::var("GOOGLE_PLAY_SERVICE_ACCOUNT_FILE").unwrap_or_default();
        let sa = if !inline.trim().is_empty() {
            Some(ServiceAccount::from_json(&inline).map_err(|e| e.to_string())?)
        } else if !path.trim().is_empty() {
            let p = shellexpand(&path);
            Some(ServiceAccount::load_file(std::path::Path::new(&p)).map_err(|e| e.to_string())?)
        } else {
            None
        };
        creds.service_account = sa;
        creds.validate()?;
        Ok(creds)
    }

    /// Human-readable validation, same wording style as the Apple server.
    pub fn validate(&self) -> Result<(), String> {
        if self.service_account.is_none() && self.access_token.as_deref().unwrap_or("").is_empty() {
            return Err(
                "Missing Google Play credentials. Set GOOGLE_PLAY_SERVICE_ACCOUNT_FILE to the service-account JSON key (Google Cloud Console > IAM & Admin > Service Accounts > Keys) or GOOGLE_PLAY_ACCESS_TOKEN."
                    .into(),
            );
        }
        if self.scopes.is_empty() {
            return Err("GOOGLE_PLAY_SCOPES is set but empty.".into());
        }
        for scope in &self.scopes {
            if !scope.starts_with("https://www.googleapis.com/auth/") {
                return Err(format!(
                    "invalid OAuth scope {scope:?}: must start with https://www.googleapis.com/auth/"
                ));
            }
        }
        Ok(())
    }

    pub fn describe(&self) -> String {
        match (&self.service_account, &self.access_token) {
            (Some(sa), _) => format!("service account {}", sa.client_email),
            (None, Some(_)) => "ready access token (GOOGLE_PLAY_ACCESS_TOKEN)".to_string(),
            (None, None) => "no credentials".to_string(),
        }
    }
}

/// `application/x-www-form-urlencoded` escaping of one value.
fn urlencode(value: &str) -> String {
    crate::gplay::paths::encode_segment(value)
        .replace("%21", "!")
        .replace("%27", "'")
        .replace("%28", "(")
        .replace("%29", ")")
}

pub fn shellexpand(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return format!("{home}/{rest}");
    }
    path.to_string()
}

pub fn default_scopes() -> Vec<String> {
    DEFAULT_SCOPES.iter().map(|s| s.to_string()).collect()
}

/// The RS256 assertion Google expects: `scope` is space separated, `aud` is
/// the token endpoint, lifetime is one hour.
pub fn build_assertion(
    sa: &ServiceAccount,
    scopes: &[String],
    token_url: &str,
    now: u64,
) -> Result<String, AuthError> {
    if scopes.is_empty() {
        return Err(AuthError::Config(
            "at least one OAuth scope is required".into(),
        ));
    }
    let header = Header::new(Algorithm::RS256);
    let claims = json!({
        "iss": sa.client_email,
        "scope": scopes.join(" "),
        "aud": token_url,
        "iat": now,
        "exp": now + ASSERTION_TTL_SECONDS,
    });
    let pem = sa.private_key.replace("\\n", "\n");
    let key = EncodingKey::from_rsa_pem(pem.as_bytes()).map_err(|e| {
        AuthError::Sign(format!(
            "{} (is private_key a PEM RSA key?)",
            short_error(&e)
        ))
    })?;
    jsonwebtoken::encode(&header, &claims, &key).map_err(|e| AuthError::Sign(short_error(&e)))
}

fn short_error(e: &jsonwebtoken::errors::Error) -> String {
    // Key PEMs are long; never echo key material, only the error class.
    format!("{e}")
        .lines()
        .next()
        .unwrap_or("unknown")
        .to_string()
}

/// Token endpoint response (success and error shapes).
#[derive(Debug, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default, rename = "error_description")]
    #[allow(dead_code)] // parsed for completeness of the token endpoint contract
    error_description: Option<String>,
}

/// Google's two error shapes flattened into one message the agent can act on.
pub fn exchange_error_message(status: u16, body: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let error = parsed.as_ref().and_then(|v| v.get("error"));
    let (code, description, message) = match error {
        Some(serde_json::Value::String(s)) => (
            s.clone(),
            parsed
                .as_ref()
                .and_then(|v| v["error_description"].as_str())
                .unwrap_or("")
                .to_string(),
            String::new(),
        ),
        Some(serde_json::Value::Object(o)) => (
            o.get("status")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            String::new(),
            o.get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("")
                .to_string(),
        ),
        _ => (
            String::new(),
            String::new(),
            body.chars().take(300).collect(),
        ),
    };
    let base = if !description.is_empty() {
        format!("{code}: {description}")
    } else if !message.is_empty() {
        format!("{} {code}: {message}", status)
    } else {
        format!("{status}: {code}")
    };
    match code.as_str() {
        "invalid_grant" => format!(
            "{base}. The service-account key is invalid or deleted, or the JSON was modified: re-download the JSON key and check that GOOGLE_PLAY_SERVICE_ACCOUNT_FILE points at it."
        ),
        "invalid_client" => {
            format!("{base}. The service account does not exist in this project any more.")
        }
        "unauthorized_client" => format!(
            "{base}. Domain-wide delegation or the service account is not allowed to use this scope."
        ),
        "access_denied" => format!(
            "{base}. Grant the service account access in Play Console > Users and permissions."
        ),
        "deleted_client" => {
            format!("{base}. The OAuth client was deleted: create a new service-account key.")
        }
        _ if code.contains("api_not_enabled")
            || message.contains("has not been used in project") =>
        {
            format!(
                "{base}. Enable the API in Google Cloud Console > APIs & Services for the service account's project (androidpublisher / playdeveloperreporting / playintegrity)."
            )
        }
        _ => base,
    }
}

/// Exchange an assertion for an access token (network).
pub async fn exchange_assertion(
    http: &reqwest::Client,
    token_url: &str,
    assertion: &str,
) -> Result<(String, u64), AuthError> {
    let response = http
        .post(token_url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(format!(
            "grant_type={}&assertion={}",
            urlencode("urn:ietf:params:oauth:grant-type:jwt-bearer"),
            urlencode(assertion)
        ))
        .send()
        .await
        .map_err(|e| AuthError::Transport(e_without_url_tokens(&e.to_string())))?;
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    let parsed: TokenResponse = serde_json::from_str(&body).unwrap_or(TokenResponse {
        access_token: String::new(),
        expires_in: None,
        error: Some(format!(
            "unparseable response: {}",
            body.chars().take(200).collect::<String>()
        )),
        error_description: None,
    });
    if let Some(err) = parsed.error.filter(|_| status != 200) {
        return Err(AuthError::Exchange {
            status,
            message: exchange_error_message(status, &body),
        })
        .map_err(|_: AuthError| AuthError::Exchange {
            status,
            message: format!("{err}: check the service account, its key and the enabled APIs"),
        });
    }
    if parsed.access_token.is_empty() {
        return Err(AuthError::Exchange {
            status,
            message: exchange_error_message(status, &body),
        });
    }
    let ttl = parsed.expires_in.unwrap_or(TOKEN_TTL_SECONDS);
    Ok((parsed.access_token, ttl))
}

fn e_without_url_tokens(msg: &str) -> String {
    // reqwest errors can embed the request URL; never let a token leak into logs.
    msg.split_whitespace()
        .map(|w| {
            if w.contains("access_token=") || w.starts_with("ya29.") {
                "[redacted]"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bearer token cache: refreshes the service-account flow when < 2 minutes
/// of life remain; a provided access token is used as-is.
#[derive(Default)]
pub struct GoogleTokenCache {
    inner: Mutex<Option<(String, u64)>>,
    source: Mutex<Option<String>>,
}

impl GoogleTokenCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Valid bearer token. `force` ignores the cache (used after a 401).
    pub async fn get_token(
        &self,
        creds: &GoogleCredentials,
        force: bool,
    ) -> Result<String, AuthError> {
        if let Some(token) = &creds.access_token {
            return Ok(token.clone());
        }
        let sa = creds.service_account.as_ref().ok_or_else(|| {
            AuthError::Config("no service account or access token configured".into())
        })?;
        let fingerprint = format!(
            "{}|{}|{}",
            sa.client_email,
            creds.scopes.join(" "),
            creds.token_url
        );
        {
            let mut source = self.source.lock().unwrap();
            if source.as_deref() != Some(fingerprint.as_str()) {
                *source = Some(fingerprint.clone());
                *self.inner.lock().unwrap() = None;
            }
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if !force {
            let cached = self.inner.lock().unwrap();
            if let Some((token, expiry)) = cached.as_ref()
                && now < expiry.saturating_sub(REFRESH_MARGIN_SECONDS)
            {
                return Ok(token.clone());
            }
        }
        let assertion = build_assertion(sa, &creds.scopes, &creds.token_url, now)?;
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| AuthError::Transport(e.to_string()))?;
        let (token, ttl) = exchange_assertion(&http, &creds.token_url, &assertion).await?;
        *self.inner.lock().unwrap() = Some((token.clone(), now + ttl.min(TOKEN_TTL_SECONDS)));
        Ok(token)
    }

    pub fn clear(&self) {
        *self.inner.lock().unwrap() = None;
    }
}

/// What `--check` reports about the credentials (R-AUTH-5).
#[derive(Debug, Serialize)]
pub struct CredentialsCheck {
    pub ok: bool,
    /// Scopes the issued token actually carries (from the tokeninfo endpoint).
    pub scopes: Vec<String>,
    /// Apps visible to the Reporting API (also proves the API is enabled).
    pub apps: Vec<serde_json::Value>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Verify the credentials against Google: mint a token, read its scopes, probe
/// the Reporting API. Never fails hard: the result carries `ok: false` and
/// an actionable `error`.
pub async fn verify_credentials(creds: &GoogleCredentials) -> CredentialsCheck {
    let mut check = CredentialsCheck {
        ok: false,
        scopes: vec![],
        apps: vec![],
        warnings: vec![],
        error: None,
    };
    let token = match GoogleTokenCache::new().get_token(creds, false).await {
        Ok(t) => t,
        Err(e) => {
            check.error = Some(e.to_string());
            return check;
        }
    };
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("client");
    if let Ok(response) = http
        .get(format!(
            "{TOKEN_INFO_URL}?access_token={}",
            urlencode(&token)
        ))
        .send()
        .await
        && response.status().is_success()
        && let Ok(info) = response.json::<serde_json::Value>().await
        && let Some(scope) = info.get("scope").and_then(|s| s.as_str())
    {
        check.scopes = scope.split_whitespace().map(str::to_string).collect();
    }
    for wanted in DEFAULT_SCOPES {
        if !check.scopes.iter().any(|s| s == wanted) {
            check.warnings.push(format!(
                "scope {wanted} was not granted: the matching API calls will answer 403 (enable the API / grant access in Play Console > Users and permissions)"
            ));
        }
    }
    if creds.access_token.is_some() {
        check.warnings.push(
            "using GOOGLE_PLAY_ACCESS_TOKEN: it is not refreshed; set GOOGLE_PLAY_SERVICE_ACCOUNT_FILE for long-running servers".into(),
        );
    }
    let probe = http
        .get("https://playdeveloperreporting.googleapis.com/v1beta1/apps:search")
        .bearer_auth(&token)
        .send()
        .await;
    match probe {
        Ok(response) if response.status().is_success() => {
            if let Ok(body) = response.json::<serde_json::Value>().await {
                check.apps = body
                    .get("apps")
                    .and_then(|a| a.as_array())
                    .cloned()
                    .unwrap_or_default();
            }
            check.ok = true;
        }
        Ok(response) => {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            if status == 403 {
                check.warnings.push(format!(
                    "Play Developer Reporting API is not usable with these credentials ({}): enable it in Google Cloud Console or grant the service account access in Play Console.",
                    crate::gplay::error::hint_for(status, &body)
                ));
                check.ok = true;
            } else {
                check.error = Some(format!(
                    "Reporting API probe failed: {}",
                    crate::gplay::error::hint_for(status, &body)
                ));
            }
        }
        Err(e) => check.error = Some(format!("Reporting API unreachable: {e}")),
    }
    check
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{DecodingKey, Validation};
    use std::io::{Read, Write};

    const RSA_KEY: &str = include_str!("../../tests/fixtures/test_rsa_key.pem");
    const RSA_PUB: &str = include_str!("../../tests/fixtures/test_rsa_pub.pem");

    fn sa() -> ServiceAccount {
        ServiceAccount {
            account_type: "service_account".into(),
            project_id: "proj".into(),
            client_email: "bot@proj.iam.gserviceaccount.com".into(),
            private_key: RSA_KEY.replace('\n', "\\n"),
        }
    }

    #[test]
    fn builds_an_rs256_assertion_with_the_google_claims() {
        let scopes = default_scopes();
        let jwt = build_assertion(&sa(), &scopes, TOKEN_URL, 1_700_000_000).expect("sign");
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[TOKEN_URL]);
        validation.set_issuer(&["bot@proj.iam.gserviceaccount.com"]);
        validation.validate_exp = false;
        let data = jsonwebtoken::decode::<serde_json::Value>(
            &jwt,
            &DecodingKey::from_rsa_pem(RSA_PUB.as_bytes()).unwrap(),
            &validation,
        )
        .expect("assertion must verify against the public key");
        assert_eq!(data.claims["scope"], scopes.join(" "));
        assert_eq!(data.claims["iss"], "bot@proj.iam.gserviceaccount.com");
        assert_eq!(data.claims["iat"], 1_700_000_000);
        assert_eq!(data.claims["exp"], 1_700_000_000 + ASSERTION_TTL_SECONDS);
        assert!(build_assertion(&sa(), &[], TOKEN_URL, 0).is_err());
    }

    #[test]
    fn parses_service_account_json_and_rejects_other_files() {
        let ok = ServiceAccount::from_json(&serde_json::to_string_pretty(&sa()).unwrap()).unwrap();
        assert_eq!(ok.client_email, "bot@proj.iam.gserviceaccount.com");
        let wrapped = format!("{{\"google\": {}}}", serde_json::to_string(&sa()).unwrap());
        assert!(ServiceAccount::from_json(&wrapped).is_ok());
        let err = ServiceAccount::from_json(
            r#"{"type":"service_account","client_email":"x@y.iam.gserviceaccount.com"}"#,
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("lacks client_email or private_key"),
            "{err}"
        );
        let err = ServiceAccount::from_json(r#"{"installed":{"client_id":"abc"}}"#).unwrap_err();
        assert!(err.to_string().contains("service-account key"), "{err}");
        let err =
            ServiceAccount::from_json(r#"{"type":"api_key","client_email":"a","private_key":"b"}"#)
                .unwrap_err();
        assert!(err.to_string().contains("download the JSON key"), "{err}");
        assert!(ServiceAccount::from_json("not json").is_err());
    }

    #[test]
    fn exchanges_the_assertion_at_the_token_endpoint() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Local token endpoint: records the request, answers like Google.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/token", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // Read headers, then exactly Content-Length bytes (the body may arrive in a later segment).
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = stream.read(&mut buf).unwrap();
                assert!(n > 0, "client closed before sending the request");
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = find(&raw, b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                    let len: usize = head
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if raw.len() >= pos + 4 + len {
                        break;
                    }
                }
            }
            let request = String::from_utf8_lossy(&raw).to_string();
            let body =
                "{\"access_token\":\"ya29.test\",\"expires_in\":3599,\"token_type\":\"Bearer\"}";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            request
        });
        let http = reqwest::Client::new();
        let (token, ttl) = runtime
            .block_on(exchange_assertion(&http, &url, "JWT-ASSERTION"))
            .expect("exchange");
        assert_eq!(token, "ya29.test");
        assert_eq!(ttl, 3599);
        let request = server.join().unwrap();
        assert!(
            request.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer"),
            "{request}"
        );
        assert!(request.contains("assertion=JWT-ASSERTION"), "{request}");
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("content-type: application/x-www-form-urlencoded"),
            "{request}"
        );
    }

    fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    #[test]
    fn maps_google_error_shapes_to_actionable_messages() {
        let m = exchange_error_message(
            400,
            r#"{"error":"invalid_grant","error_description":"Invalid JWT Signature."}"#,
        );
        assert!(
            m.contains("invalid_grant: Invalid JWT Signature.")
                && m.contains("re-download the JSON key"),
            "{m}"
        );
        let m = exchange_error_message(
            403,
            r#"{"error":{"code":403,"message":"Google Play Android Developer API has not been used in project 123 before or it is disabled.","status":"PERMISSION_DENIED"}}"#,
        );
        assert!(m.contains("Enable the API in Google Cloud Console"), "{m}");
        let m = exchange_error_message(500, "<html>oops</html>");
        assert!(m.starts_with("500"), "{m}");
        assert!(
            exchange_error_message(401, r#"{"error":"access_denied"}"#)
                .contains("Users and permissions")
        );
    }

    #[tokio::test]
    async fn provided_access_token_skips_the_service_account() {
        let creds = GoogleCredentials {
            access_token: Some("ya29.provided".into()),
            ..Default::default()
        };
        let cache = GoogleTokenCache::new();
        assert_eq!(
            cache.get_token(&creds, true).await.unwrap(),
            "ya29.provided"
        );
        let none = GoogleCredentials::default();
        assert!(
            GoogleTokenCache::new()
                .get_token(&none, false)
                .await
                .is_err()
        );
        assert!(
            none.validate()
                .unwrap_err()
                .contains("GOOGLE_PLAY_SERVICE_ACCOUNT_FILE")
        );
        let bad_scope = GoogleCredentials {
            access_token: Some("t".into()),
            scopes: vec!["https://evil.example/api".into()],
            ..Default::default()
        };
        assert!(bad_scope.validate().is_err());
    }

    #[test]
    fn redacts_tokens_from_transport_errors() {
        let cleaned = e_without_url_tokens(
            "error sending request https://oauth2.googleapis.com/token?access_token=ya29.abc",
        );
        assert!(!cleaned.contains("ya29.abc"), "{cleaned}");
        assert!(
            short_error(&jsonwebtoken::errors::Error::from(
                jsonwebtoken::errors::ErrorKind::InvalidRsaKey("k".into())
            ))
            .len()
                < 200
        );
    }
}
