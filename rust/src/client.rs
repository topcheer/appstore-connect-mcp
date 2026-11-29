//! client.rs — HTTP client for the App Store Connect REST API.
//!
//! Mirrors src/client.ts: JWT auth, JSON:API conventions, error
//! normalisation, 204/empty-body handling.

use crate::auth::TokenCache;
use crate::types::Credentials;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use reqwest::Url;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Instant;
use thiserror::Error;

const BASE_URL: &str = "https://api.appstoreconnect.apple.com";

/// Matches JavaScript `encodeURIComponent`: everything except
/// A-Z a-z 0-9 - _ . ! ~ * ' ( )
const ENCODE_COMPONENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'$')
    .add(b'%')
    .add(b'&')
    .add(b'+')
    .add(b',')
    .add(b'/')
    .add(b':')
    .add(b';')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

#[derive(Debug, Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: u16,
    pub message: String,
}

/// Pure URL builder (unit-testable): substitute path params, append query params.
/// Query arrays become repeated keys; empty-string/null values are skipped,
/// matching the TypeScript client.
pub fn build_url(
    path: &str,
    path_params: &BTreeMap<String, String>,
    query_params: &BTreeMap<String, Value>,
) -> Url {
    let mut url_str = path.to_string();
    for (key, value) in path_params.iter() {
        let encoded = utf8_percent_encode(value, ENCODE_COMPONENT).to_string();
        url_str = url_str.replace(&format!("{{{key}}}"), &encoded);
    }

    let mut url = Url::parse(BASE_URL)
        .expect("BASE_URL is a valid URL")
        .join(&url_str)
        .expect("joined URL is valid");
    if !query_params.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in query_params.iter() {
            match value {
                Value::Null => {}
                Value::String(s) if s.is_empty() => {}
                Value::Array(items) => {
                    // App Store Connect expects comma-separated values
                    // (`fields[apps]=name,bundleId`), NOT repeated keys —
                    // repeated keys fail with 400 PARAMETER_ERROR.DUPLICATE.
                    let joined: String = items
                        .iter()
                        .filter(|item| !item.is_null())
                        .map(value_to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    if !joined.is_empty() {
                        pairs.append_pair(key, &joined);
                    }
                }
                other => {
                    pairs.append_pair(key, &value_to_string(other));
                }
            }
        }
    }
    url
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Per-request Apple API trace, consumed by the mobile app's telemetry.
#[derive(Debug, Default, Clone)]
pub struct ApiTrace {
    /// HTTP status (0 = request never completed).
    pub status: u16,
    pub duration_ms: u64,
    pub bytes: usize,
    /// First entry of Apple's `errors[]` (e.g. `FORBIDDEN_ERROR`).
    pub apple_error_code: Option<String>,
    pub apple_error_detail: Option<String>,
    /// Binary (non-JSON) body reported as `_binary` metadata.
    pub binary: bool,
}

/// `Display` of reqwest errors hides the cause (DNS, TLS, timeout…); walk
/// the source chain so the Activity screen explains *why* a call failed.
fn describe(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut cur = std::error::Error::source(e);
    while let Some(src) = cur {
        let s = src.to_string();
        if !msg.contains(&s) {
            msg.push_str(": ");
            msg.push_str(&s);
        }
        cur = src.source();
    }
    truncate_chars(&msg, 300)
}

/// Execute a single App Store Connect API request.
#[allow(clippy::too_many_arguments)] // mirrors the TypeScript client's ApiRequestOptions shape
///
/// Returns the parsed JSON response (or `{status, message}` for 204/empty),
/// mirroring the TypeScript client's contract.
pub async fn call_api(
    http: &reqwest::Client,
    tokens: &TokenCache,
    creds: &Credentials,
    method: &str,
    path: &str,
    path_params: &BTreeMap<String, String>,
    query_params: &BTreeMap<String, Value>,
    body: Option<&Value>,
    accept: Option<&str>,
) -> Result<Value, ApiError> {
    call_api_traced(
        http,
        tokens,
        creds,
        method,
        path,
        path_params,
        query_params,
        body,
        accept,
    )
    .await
    .0
}

/// Same as [`call_api`] plus an [`ApiTrace`] describing the round trip.
#[allow(clippy::too_many_arguments)]
pub async fn call_api_traced(
    http: &reqwest::Client,
    tokens: &TokenCache,
    creds: &Credentials,
    method: &str,
    path: &str,
    path_params: &BTreeMap<String, String>,
    query_params: &BTreeMap<String, Value>,
    body: Option<&Value>,
    accept: Option<&str>,
) -> (Result<Value, ApiError>, ApiTrace) {
    let started = Instant::now();
    let mut trace = ApiTrace::default();
    let result = call_api_inner(
        http,
        tokens,
        creds,
        method,
        path,
        path_params,
        query_params,
        body,
        accept,
        &mut trace,
    )
    .await;
    trace.duration_ms = started.elapsed().as_millis() as u64;
    (result, trace)
}

fn truncate_chars(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

#[allow(clippy::too_many_arguments)]
async fn call_api_inner(
    http: &reqwest::Client,
    tokens: &TokenCache,
    creds: &Credentials,
    method: &str,
    path: &str,
    path_params: &BTreeMap<String, String>,
    query_params: &BTreeMap<String, Value>,
    body: Option<&Value>,
    accept: Option<&str>,
    trace: &mut ApiTrace,
) -> Result<Value, ApiError> {
    let url = build_url(path, path_params, query_params);
    let accept = accept.unwrap_or("application/json");

    let send_body = body.is_some() && method != "GET" && method != "DELETE";
    let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| ApiError {
        status: 0,
        message: format!("invalid method: {e}"),
    })?;

    let mut attempt = |token: &str| {
        let mut req = http
            .request(method.clone(), url.clone())
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", accept);
        if send_body {
            req = req
                .header("Content-Type", "application/json")
                .json(body.unwrap());
        }
        req
    };
    // Transport-level failures (TLS handshake race, dropped connection) are
    // often transient: retry the send once before giving up.
    async fn send_with_retry<'a>(
        mut attempt: impl FnMut(&'a str) -> reqwest::RequestBuilder,
        token: &'a str,
    ) -> Result<reqwest::Response, reqwest::Error> {
        match attempt(token).send().await {
            Ok(r) => Ok(r),
            Err(e) if e.is_connect() || e.is_request() => {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                attempt(token).send().await
            }
            Err(e) => Err(e),
        }
    }

    let token = tokens.get_token(creds, false).map_err(|e| ApiError {
        status: 0,
        message: e.to_string(),
    })?;
    let mut response = send_with_retry(&mut attempt, &token)
        .await
        .map_err(|e| ApiError {
            status: 0,
            message: format!("request failed: {}", describe(&e)),
        })?;

    // Self-healing: a cached token can be rejected by Apple (clock skew,
    // server-side revocation between calls). Force-sign a fresh JWT and
    // retry exactly once - subsequent calls take the normal cache path.
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let fresh = tokens.get_token(creds, true).map_err(|e| ApiError {
            status: 0,
            message: e.to_string(),
        })?;
        response = send_with_retry(&mut attempt, &fresh)
            .await
            .map_err(|e| ApiError {
                status: 0,
                message: format!("request failed: {}", describe(&e)),
            })?;
    }

    let status = response.status().as_u16();
    trace.status = status;
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = response.bytes().await.map_err(|e| ApiError {
        status,
        message: format!("failed to read response: {e}"),
    })?;
    trace.bytes = bytes.len();
    let response_text = String::from_utf8_lossy(&bytes).to_string();

    if !(200..300).contains(&status) {
        let detail: Value =
            serde_json::from_str(&response_text).unwrap_or(Value::String(response_text.clone()));
        if let Some(first) = detail
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
        {
            trace.apple_error_code = first
                .get("code")
                .and_then(Value::as_str)
                .map(str::to_string);
            trace.apple_error_detail = first
                .get("detail")
                .and_then(Value::as_str)
                .map(|s| truncate_chars(s, 300));
        }
        return Err(ApiError {
            status,
            message: api_error_message(status, &detail),
        });
    }

    if status == 204 || bytes.is_empty() {
        return Ok(json!({ "status": status, "message": "Success (no content)" }));
    }

    // Binary bodies (gzip reports): the Rust build has no base64 dependency, so
    // it reports metadata only - use the npm server for file downloads.
    let looks_json = content_type.contains("json")
        || response_text.trim_start().starts_with('[')
        || response_text.trim_start().starts_with('{');
    if !looks_json && String::from_utf8(bytes.to_vec()).is_err() {
        trace.binary = true;
        return Ok(json!({
            "_binary": {
                "contentType": content_type,
                "size": bytes.len(),
                "note": "binary response; the Rust build returns metadata only - use the npm server (base64/file) or fetch the report directly"
            }
        }));
    }

    match serde_json::from_str::<Value>(&response_text) {
        Ok(v) => Ok(v),
        Err(_) => Ok(Value::String(response_text)),
    }
}

/// Error message format matching ApiError in client.ts.
fn api_error_message(status: u16, detail: &Value) -> String {
    if detail.as_object().is_some_and(|o| o.contains_key("errors")) {
        serde_json::to_string_pretty(&detail["errors"]).unwrap_or_default()
    } else {
        let rendered = match detail {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let cut = rendered
            .char_indices()
            .nth(200)
            .map(|(i, _)| i)
            .unwrap_or(rendered.len());
        format!("HTTP {status}: {}", &rendered[..cut])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(entries: &[(&str, Value)]) -> BTreeMap<String, Value> {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn substitutes_path_params_and_encodes_them() {
        let mut path_params = BTreeMap::new();
        path_params.insert("id".to_string(), "abc 123/456".to_string());
        let url = build_url("/v1/apps/{id}", &path_params, &BTreeMap::new());
        assert_eq!(
            url.as_str(),
            "https://api.appstoreconnect.apple.com/v1/apps/abc%20123%2F456"
        );
    }

    #[test]
    fn comma_joins_array_query_params_and_skips_empties() {
        let qp = map(&[
            ("filter[name]", json!("MyApp")),
            ("include", json!(["builds", "betaTesters"])),
            ("empty", json!("")),
            ("null", Value::Null),
            ("limit", json!(10)),
            ("blank-items", json!([])),
        ]);
        let url = build_url("/v1/apps", &BTreeMap::new(), &qp);
        let rendered = url.as_str();
        assert!(
            rendered.contains("filter%5Bname%5D=MyApp"),
            "bracket key must be form-encoded: {rendered}"
        );
        // ASC requires comma-separated values; repeated keys are rejected
        // with 400 PARAMETER_ERROR.DUPLICATE.
        assert_eq!(url.query_pairs().filter(|(k, _)| k == "include").count(), 1);
        assert!(
            rendered.contains("include=builds%2CbetaTesters"),
            "array values must be comma-joined: {rendered}"
        );
        assert!(!rendered.contains("empty="), "empty string must be skipped");
        assert!(!rendered.contains("null="), "null must be skipped");
        assert!(
            !rendered.contains("blank-items"),
            "empty array must be skipped"
        );
        assert!(rendered.contains("limit=10"));
    }

    #[test]
    fn api_error_message_prefers_errors_array() {
        let detail = json!({ "errors": [{ "status": "404", "title": "Not Found" }] });
        let msg = api_error_message(404, &detail);
        assert!(msg.contains("Not Found"));

        let msg2 = api_error_message(502, &json!("Bad Gateway"));
        assert_eq!(msg2, "HTTP 502: Bad Gateway");
    }
}
