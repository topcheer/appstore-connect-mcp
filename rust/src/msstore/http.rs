//! msstore/http.rs - dispatch of one catalogued Microsoft Store operation.
//!
//! `call_tool` is the Microsoft counterpart of `Mcp::call_api`: it renders the
//! path, sends with one token re-mint on 401 and exponential backoff on
//! 429/5xx, and turns every Store error into the normalized form of `error.rs`.
//! `applications_submissions_uploadarchive` is served here (a PUT of a ZIP to the
//! Azure Blob SAS URL returned as `fileUploadUrl`), not by the Store API.

use super::auth::{MsCredentials, TokenCache};
use super::demo::{Demo, DemoOut};
use super::error::{MsError, parse as parse_error};
use crate::data::ToolDef;
use crate::mcp::ToolRun;
use crate::provider::MICROSOFT_STORE;
use crate::telemetry::{RequestInfo, ResponseInfo};
use base64::Engine;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// Successful responses above this size are truncated for the agent.
const MAX_RESPONSE_CHARS: usize = 200_000;
/// Archive uploads passed inline as `contentBase64` may be at most this big.
pub const INLINE_UPLOAD_LIMIT: u64 = 20 * 1024 * 1024;
/// The catalogued name of the archive upload.
pub const UPLOAD_OP: &str = "applications_submissions_uploadarchive";

/// Everything the Microsoft server keeps between calls.
pub struct Runtime {
    creds: RwLock<MsCredentials>,
    pub tokens: TokenCache,
    pub http: reqwest::Client,
    demo: RwLock<Option<Arc<Demo>>>,
    /// Directories `filePath` may read from for the archive upload.
    pub upload_roots: Vec<PathBuf>,
}

impl Runtime {
    pub fn new(creds: MsCredentials) -> Self {
        Self {
            creds: RwLock::new(creds),
            tokens: TokenCache::new(),
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(120))
                .build()
                .unwrap_or_default(),
            demo: RwLock::new(None),
            upload_roots: upload_roots(),
        }
    }

    pub fn credentials(&self) -> MsCredentials {
        self.creds.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_credentials(&self, creds: MsCredentials) {
        *self.creds.write().unwrap_or_else(|e| e.into_inner()) = creds;
        self.tokens.clear();
    }

    pub fn set_demo(&self, on: bool) {
        *self.demo.write().unwrap_or_else(|e| e.into_inner()) = on.then(|| Arc::new(Demo::new()));
        if on {
            self.tokens.clear();
        }
    }

    pub fn demo(&self) -> Option<Arc<Demo>> {
        self.demo.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn is_demo(&self) -> bool {
        self.demo
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn is_configured(&self) -> bool {
        self.credentials().is_configured()
    }
}

/// Base URL of the Store API: the in-process override, then `MSSTORE_API_BASE`,
/// else the documented host (`MSSTORE_API_BASE` wins for proxies and tests).
pub fn api_base() -> String {
    if let Some(base) = std::env::var("MSSTORE_API_BASE")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        return base.trim_end_matches('/').to_string();
    }
    crate::provider::resolve_base_url(crate::provider::MICROSOFT_API)
}

/// Default roots a `filePath` may live under: the working directory, ~/Downloads
/// and ~/Desktop. `MSSTORE_UPLOAD_ROOTS` (os-separated paths) replaces them.
pub fn upload_roots() -> Vec<PathBuf> {
    if let Some(raw) = std::env::var_os("MSSTORE_UPLOAD_ROOTS") {
        let roots: Vec<PathBuf> = std::env::split_paths(&raw).collect();
        if !roots.is_empty() {
            return roots;
        }
    }
    let mut roots = vec![];
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join("Downloads"));
        roots.push(home.join("Desktop"));
    }
    roots
}

/// Arguments of one call after splitting.
#[derive(Debug)]
pub struct Args {
    pub path_params: BTreeMap<String, String>,
    pub query_params: BTreeMap<String, Value>,
    pub body: Option<Value>,
    pub file: Option<String>,
    pub content_base64: Option<String>,
    pub content_type: Option<String>,
    /// The `fileUploadUrl` of the submission (archive upload only).
    pub sas_url: Option<String>,
}

/// Argument names reserved by the server (never path/query/body).
const RESERVED: &[&str] = &["filePath", "contentBase64", "sasUrl"];

fn opt_str(args: &Map<String, Value>, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn split_args(tool: &ToolDef, args: &Map<String, Value>) -> Result<Args, String> {
    let mut path_params = BTreeMap::new();
    for p in &tool.path_params {
        let v = args
            .get(&p.name)
            .filter(|v| !v.is_null())
            .map(|v| crate::mcp::stringify_arg(Some(v)));
        match v {
            Some(s) if !s.is_empty() => {
                path_params.insert(p.name.clone(), s);
            }
            _ if p.required => {
                return Err(format!(
                    "Missing path parameter '{}' for {} ({}).",
                    p.name, tool.name, p.description
                ));
            }
            _ => {}
        }
    }
    let mut query_params = BTreeMap::new();
    for p in &tool.query_params {
        if let Some(v) = args.get(&p.name)
            && !v.is_null()
        {
            query_params.insert(p.name.clone(), v.clone());
        }
    }
    let body = if tool.has_body {
        args.get("_body").cloned()
    } else {
        None
    };
    let extra: Vec<&String> = args
        .keys()
        .filter(|k| {
            !k.starts_with('_')
                && !RESERVED.contains(&k.as_str())
                && !tool.path_params.iter().any(|p| &p.name == *k)
                && !tool.query_params.iter().any(|p| &p.name == *k)
        })
        .collect();
    // Convenience: for body operations the remaining keys are the body when
    // `_body` is absent (agents often omit the wrapper).
    let body = match body {
        Some(b) => Some(b),
        None if tool.has_body && !extra.is_empty() => {
            let mut m = Map::new();
            for k in extra {
                m.insert(k.clone(), args[k].clone());
            }
            Some(Value::Object(m))
        }
        None => None,
    };
    Ok(Args {
        path_params,
        query_params,
        body,
        file: opt_str(args, "filePath").or_else(|| opt_str(args, "_file")),
        content_base64: opt_str(args, "contentBase64").or_else(|| opt_str(args, "_contentBase64")),
        content_type: opt_str(args, "_contentType").or_else(|| opt_str(args, "contentType")),
        sas_url: opt_str(args, "sasUrl").or_else(|| opt_str(args, "fileUploadUrl")),
    })
}

fn local_error(tool: &ToolDef, message: String) -> ToolRun {
    ToolRun {
        text: Err(message.clone()),
        request: RequestInfo {
            operation_id: Some(tool.name.clone()),
            provider: Some(tool.provider().to_string()),
            api: Some(tool.api_id().to_string()),
            resource: None,
            http: Some(tool.method.clone()),
            path: Some(tool.path.clone()),
            query: Value::Null,
            has_body: false,
        },
        response: ResponseInfo {
            status: "error".into(),
            google_error_status: Some("INVALID_ARGUMENT".into()),
            message: Some(message),
            ..Default::default()
        },
    }
}

fn request_info(
    tool: &ToolDef,
    rendered: &str,
    path_params: &BTreeMap<String, String>,
    query: &BTreeMap<String, Value>,
    has_body: bool,
) -> RequestInfo {
    RequestInfo {
        operation_id: Some(tool.name.clone()),
        provider: Some(tool.provider().to_string()),
        api: Some(tool.api_id().to_string()),
        // The app / add-on / flight the call targets (never a token or body).
        resource: ["applicationId", "inAppProductId", "flightId"]
            .iter()
            .find_map(|k| path_params.get(*k).cloned()),
        http: Some(tool.method.clone()),
        path: Some(rendered.to_string()),
        query: serde_json::to_value(query).unwrap_or(Value::Null),
        has_body,
    }
}

fn error_run(request: RequestInfo, e: &MsError, operation: &str) -> ToolRun {
    ToolRun {
        text: Err(e.tool_text(operation)),
        request,
        response: ResponseInfo {
            status: "error".into(),
            http_status: Some(e.status),
            google_error_status: Some(e.code.clone()),
            message: Some(e.message.clone()),
            ..Default::default()
        },
    }
}

fn render_query(query: &BTreeMap<String, Value>) -> String {
    let mut s = String::new();
    for (k, v) in query {
        if v.is_null() {
            continue;
        }
        s.push_str(if s.is_empty() { "?" } else { "&" });
        s.push_str(
            &percent_encoding::utf8_percent_encode(k, percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
        s.push('=');
        s.push_str(
            &percent_encoding::utf8_percent_encode(
                &crate::mcp::stringify_arg(Some(v)),
                percent_encoding::NON_ALPHANUMERIC,
            )
            .to_string(),
        );
    }
    s
}

/// Execute one Microsoft Store operation on behalf of `call_api`.
pub(crate) async fn call_tool(
    rt: &Runtime,
    tool: &ToolDef,
    args_in: &Map<String, Value>,
) -> ToolRun {
    if tool.provider() != MICROSOFT_STORE {
        return local_error(
            tool,
            format!(
                "{} is not a Microsoft Store operation; it belongs to the appstore-connect-mcp or play-mcp server.",
                tool.name
            ),
        );
    }
    // Destructive operations run only with an explicit `confirm: true`, which is
    // never forwarded.
    let mut args = args_in.clone();
    let confirmed = args
        .remove("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if let Some(reason) = &tool.dangerous
        && !confirmed
    {
        return local_error(
            tool,
            format!(
                "{} is destructive: {}. Re-run with confirm: true once the target id has been verified.",
                tool.name, reason
            ),
        );
    }
    let g = match split_args(tool, &args) {
        Ok(g) => g,
        Err(m) => return local_error(tool, m),
    };

    // The archive upload is a plain PUT to the SAS URL (no Store API call).
    if tool.name == UPLOAD_OP {
        return upload_archive(rt, tool, &g).await;
    }

    // Demo mode needs no credentials: the fixture world serves the call.
    if let Some(demo) = rt.demo() {
        let rendered = render_path(tool, &g.path_params);
        let request = request_info(
            tool,
            &rendered,
            &g.path_params,
            &g.query_params,
            g.body.is_some(),
        );
        return match super::demo::call(&demo, tool, &g).await {
            DemoOut::Json(v) => ToolRun {
                text: Ok(render_json(&v)),
                request,
                response: ResponseInfo {
                    status: "success".into(),
                    http_status: Some(200),
                    demo: true,
                    bytes: v.to_string().len(),
                    ..Default::default()
                },
            },
            DemoOut::NoContent => ToolRun {
                text: Ok("(204 No Content)".into()),
                request,
                response: ResponseInfo {
                    status: "success".into(),
                    http_status: Some(204),
                    demo: true,
                    ..Default::default()
                },
            },
            DemoOut::Error(e) => {
                let mut response = ResponseInfo {
                    status: "error".into(),
                    http_status: Some(e.status),
                    google_error_status: Some(e.code.clone()),
                    message: Some(e.message.clone()),
                    demo: true,
                    ..Default::default()
                };
                if e.status == 200 {
                    response.http_status = None;
                    response.google_error_status = Some("INVALID_STATE".into());
                }
                ToolRun {
                    text: Err(e.tool_text(&tool.name)),
                    request,
                    response,
                }
            }
        };
    }

    let rendered = render_path(tool, &g.path_params);
    let request = request_info(
        tool,
        &rendered,
        &g.path_params,
        &g.query_params,
        g.body.is_some(),
    );
    let base = api_base();
    let url = format!("{}{}{}", base, rendered, render_query(&g.query_params));

    let mut last: Option<MsError> = None;
    // Only a 401 forces a new token; 429/5xx retries reuse the cached one.
    let mut remint = false;
    for attempt in 0..3 {
        let token = match rt.tokens.get_token(&rt.credentials(), remint).await {
            Ok(t) => t,
            Err(m) => {
                return ToolRun {
                    text: Err(m.clone()),
                    request,
                    response: ResponseInfo {
                        status: "error".into(),
                        message: Some(m),
                        ..Default::default()
                    },
                };
            }
        };
        remint = false;
        let started = Instant::now();
        let mut req = rt
            .http
            .request(
                reqwest::Method::from_bytes(tool.method.as_bytes()).unwrap_or(reqwest::Method::GET),
                &url,
            )
            .bearer_auth(&token);
        if let Some(body) = &g.body {
            req = req.json(body);
        }
        let outcome = req.send().await;
        let duration = started.elapsed().as_millis() as u64;
        match outcome {
            Ok(resp) => {
                let status = resp.status();
                let bytes = resp.bytes().await.unwrap_or_default();
                if status.is_success() {
                    let status_u16 = status.as_u16();
                    let text = if bytes.is_empty() || status_u16 == 204 {
                        format!("({status_u16} No Content)")
                    } else {
                        render_bytes(&bytes)
                    };
                    let truncated = text.len() > MAX_RESPONSE_CHARS;
                    return ToolRun {
                        text: Ok(if truncated {
                            crate::mcp::truncate_chars(&text, MAX_RESPONSE_CHARS)
                        } else {
                            text
                        }),
                        request,
                        response: ResponseInfo {
                            status: "success".into(),
                            http_status: Some(status_u16),
                            duration_ms: duration,
                            bytes: bytes.len(),
                            truncated,
                            ..Default::default()
                        },
                    };
                }
                let e = parse_error(status.as_u16(), &String::from_utf8_lossy(&bytes));
                if e.status == 401 && attempt == 0 && rt.credentials().has_client_credentials() {
                    // Expired or wrong token: re-mint once.
                    rt.tokens.clear();
                    remint = true;
                    continue;
                }
                if e.retryable && attempt < 2 {
                    last = Some(e);
                    tokio::time::sleep(Duration::from_millis(400 * (1 << attempt))).await;
                    continue;
                }
                return error_run(request, &e, &tool.name);
            }
            Err(err) => {
                let e = MsError::transport(format!(
                    "cannot reach {}: {err}",
                    crate::provider::base_url_for_api(crate::provider::MICROSOFT_API)
                        .unwrap_or("manage.devcenter.microsoft.com")
                ));
                if attempt < 2 {
                    last = Some(e);
                    tokio::time::sleep(Duration::from_millis(400 * (1 << attempt))).await;
                    continue;
                }
                return error_run(request, &e, &tool.name);
            }
        }
    }
    error_run(
        request,
        &last.unwrap_or_else(|| MsError::transport("request failed".into())),
        &tool.name,
    )
}

fn render_path(tool: &ToolDef, path_params: &BTreeMap<String, String>) -> String {
    let mut rendered = tool.path.clone();
    for (k, v) in path_params {
        rendered = rendered.replace(
            &format!("{{{k}}}"),
            &percent_encoding::utf8_percent_encode(v, percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
    }
    rendered
}

fn render_json(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

fn render_bytes(bytes: &[u8]) -> String {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(v) => render_json(&v),
        Err(_) => String::from_utf8_lossy(bytes).to_string(),
    }
}

// ── archive upload ─────────────────────────────────────────────────────────

/// Upload the ZIP to a submission's `fileUploadUrl`. In demo mode the archive is
/// only inspected (its file names are recorded for the ingestion check).
async fn upload_archive(rt: &Runtime, tool: &ToolDef, g: &Args) -> ToolRun {
    let sub_id = g
        .path_params
        .get("submissionId")
        .cloned()
        .unwrap_or_default();
    let request = RequestInfo {
        operation_id: Some(tool.name.clone()),
        provider: Some(tool.provider().to_string()),
        api: Some(tool.api_id().to_string()),
        resource: g.path_params.get("applicationId").cloned(),
        http: Some("PUT".into()),
        path: Some(format!(
            "{}/submissions/{}/fileUploadUrl",
            g.path_params
                .get("applicationId")
                .map(String::as_str)
                .unwrap_or(""),
            sub_id
        )),
        query: Value::Null,
        has_body: true,
    };
    let fail = |m: String, request: RequestInfo| ToolRun {
        text: Err(m.clone()),
        request,
        response: ResponseInfo {
            status: "error".into(),
            google_error_status: Some("INVALID_ARGUMENT".into()),
            message: Some(m),
            ..Default::default()
        },
    };
    let (bytes, label, temp) = match (g.file.as_deref(), g.content_base64.as_deref()) {
        (Some(path), _) => {
            let path = std::path::PathBuf::from(crate::gplay::auth::shellexpand(path));
            match read_under_roots(&path, &rt.upload_roots) {
                Ok(b) => (
                    b,
                    path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "archive".into()),
                    None,
                ),
                Err(m) => return fail(m, request),
            }
        }
        (None, Some(b64)) => {
            let decoded = match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                Ok(b) => b,
                Err(e) => return fail(format!("contentBase64 is not valid base64: {e}"), request),
            };
            if decoded.len() as u64 > INLINE_UPLOAD_LIMIT {
                return fail(
                    format!(
                        "contentBase64 uploads are limited to {} MiB; pass filePath instead",
                        INLINE_UPLOAD_LIMIT / 1024 / 1024
                    ),
                    request,
                );
            }
            // Inline bytes are written to a temp file only to keep one code path.
            let tmp =
                std::env::temp_dir().join(format!("msstore-upload-{}.zip", uuid::Uuid::new_v4()));
            if std::fs::write(&tmp, &decoded).is_err() {
                return fail(
                    "cannot write the inline upload to a temporary file".into(),
                    request,
                );
            }
            (decoded, "archive.zip".to_string(), Some(tmp))
        }
        (None, None) => {
            return fail(
                "applications_submissions_uploadarchive needs `filePath` (absolute path of the ZIP under MSSTORE_UPLOAD_ROOTS) or `contentBase64` (<= 20 MiB), plus `sasUrl` (the submission's fileUploadUrl).".into(),
                request,
            );
        }
    };
    let _guard = temp.map(TempGuard);
    let names = zip_names(&bytes).unwrap_or_else(|| vec![label.clone()]);
    let digest = hex::encode(Sha256::digest(&bytes));

    if let Some(demo) = rt.demo() {
        demo.record_upload(&sub_id, names.clone());
        let v = json!({
            "ok": true,
            "demo": true,
            "submissionId": sub_id,
            "fileName": label,
            "bytes": bytes.len(),
            "sha256": digest,
            "files": names,
            "next": "PUT the submission (applications_submissions_update) with every new package/image listed as fileStatus PendingUpload, then applications_submissions_commit."
        });
        return ToolRun {
            text: Ok(render_json(&v)),
            request,
            response: ResponseInfo {
                status: "success".into(),
                http_status: Some(201),
                duration_ms: 0,
                bytes: bytes.len(),
                demo: true,
                ..Default::default()
            },
        };
    }

    // Plain http is accepted for loopback only (local mocks and proxies).
    let Some(sas) = g.sas_url.as_deref().filter(|s| {
        s.starts_with("https://")
            || (s.starts_with("http://")
                && (s.contains("//127.0.0.1") || s.contains("//localhost")))
    }) else {
        return fail(
            "`sasUrl` must be the https fileUploadUrl returned by the create call".into(),
            request,
        );
    };
    let started = Instant::now();
    let resp = rt
        .http
        .put(sas)
        .header("x-ms-blob-type", "BlockBlob")
        .header(
            reqwest::header::CONTENT_TYPE,
            g.content_type
                .clone()
                .unwrap_or_else(|| "application/zip".into()),
        )
        .body(bytes.to_vec())
        .send()
        .await;
    let duration = started.elapsed().as_millis() as u64;
    match resp {
        Ok(r) if r.status().is_success() => {
            let status = r.status().as_u16();
            let v = json!({
                "ok": true,
                "submissionId": sub_id,
                "fileName": label,
                "bytes": bytes.len(),
                "sha256": digest,
                "files": names,
                "httpStatus": status,
                "next": "PUT the submission (applications_submissions_update) with every new package/image listed as fileStatus PendingUpload, then applications_submissions_commit."
            });
            ToolRun {
                text: Ok(render_json(&v)),
                request,
                response: ResponseInfo {
                    status: "success".into(),
                    http_status: Some(status),
                    duration_ms: duration,
                    bytes: bytes.len(),
                    ..Default::default()
                },
            }
        }
        Ok(r) => {
            let status = r.status().as_u16();
            let body = r.text().await.unwrap_or_default();
            let e = MsError::new(
                status,
                if status == 403 {
                    "SAS_EXPIRED_OR_INVALID"
                } else {
                    "UPLOAD_FAILED"
                },
                format!(
                    "Azure Blob rejected the archive (HTTP {status}): {}",
                    crate::mcp::truncate_chars(&body, 300)
                ),
            );
            error_run(request, &e, &tool.name)
        }
        Err(err) => {
            let e = MsError::transport(format!("cannot reach the Azure Blob upload URL: {err}"));
            error_run(request, &e, &tool.name)
        }
    }
}

/// Read `path` when it lies under one of the allowed roots.
fn read_under_roots(path: &Path, roots: &[PathBuf]) -> Result<Vec<u8>, String> {
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    let allowed = roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|r| canonical.starts_with(&r));
    if !allowed {
        return Err(format!(
            "PATH_NOT_ALLOWED: `{}` is outside the allowed upload roots ({}). Move the file under one of them, extend MSSTORE_UPLOAD_ROOTS, or pass contentBase64 for archives up to 20 MiB.",
            path.display(),
            roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    std::fs::read(&canonical).map_err(|e| format!("cannot read `{}`: {e}", path.display()))
}

struct TempGuard(PathBuf);

impl Drop for TempGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// File names inside a ZIP (central directory, no dependency); None when the
/// bytes are not a ZIP archive.
pub fn zip_names(bytes: &[u8]) -> Option<Vec<String>> {
    // Locate the end-of-central-directory record (no comment handling beyond 64 KiB).
    if bytes.len() < 22 {
        return None;
    }
    let tail_start = bytes.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut i = bytes.len() - 22;
    while i >= tail_start {
        if bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd = Some(i);
            break;
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let eocd = eocd?;
    let u16at = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]) as usize;
    let u32at = |o: usize| {
        u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize
    };
    let count = u16at(eocd + 10);
    let mut off = u32at(eocd + 16);
    let mut names = Vec::with_capacity(count);
    for _ in 0..count {
        if off + 46 > bytes.len() || bytes[off..off + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return None;
        }
        let name_len = u16at(off + 28);
        let extra_len = u16at(off + 30);
        let comment_len = u16at(off + 32);
        let name = bytes.get(off + 46..off + 46 + name_len)?;
        let name = String::from_utf8_lossy(name).replace('\\', "/");
        if !name.ends_with('/') {
            names.push(name);
        }
        off += 46 + name_len + extra_len + comment_len;
    }
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::msstore_tools;

    fn tool(name: &str) -> ToolDef {
        msstore_tools()
            .tools
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
    }

    fn m(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn splits_path_query_and_unwrapped_body() {
        let t = tool("applications_submissions_update");
        let g = split_args(
            &t,
            &m(&[
                ("applicationId", json!("A")),
                ("submissionId", json!("S")),
                ("visibility", json!("Public")),
                ("pricing", json!({"priceId": "Free"})),
            ]),
        )
        .unwrap();
        assert_eq!(g.path_params["applicationId"], "A");
        assert_eq!(g.body.unwrap()["visibility"], "Public");
        let g = split_args(
            &t,
            &m(&[
                ("applicationId", json!("A")),
                ("submissionId", json!("S")),
                ("_body", json!({"visibility": "Hidden"})),
            ]),
        )
        .unwrap();
        assert_eq!(g.body.unwrap()["visibility"], "Hidden");
        assert!(
            split_args(&t, &m(&[("applicationId", json!("A"))]))
                .unwrap_err()
                .contains("submissionId")
        );
        let g = split_args(
            &tool("applications_list"),
            &m(&[("top", json!(5)), ("skip", json!(10))]),
        )
        .unwrap();
        assert_eq!(g.query_params["top"], 5);
        assert!(g.body.is_none());
        let g = split_args(
            &tool("applications_submissions_uploadarchive"),
            &m(&[
                ("applicationId", json!("A")),
                ("submissionId", json!("S")),
                ("sasUrl", json!("https://x")),
                ("filePath", json!("/tmp/a.zip")),
            ]),
        )
        .unwrap();
        assert_eq!(g.sas_url.as_deref(), Some("https://x"));
        assert_eq!(g.file.as_deref(), Some("/tmp/a.zip"));
    }

    #[test]
    fn renders_paths_and_queries() {
        let t = tool("applications_submissions_status");
        let mut p = BTreeMap::new();
        p.insert("applicationId".to_string(), "9NBLGGH4R315".to_string());
        p.insert(
            "submissionId".to_string(),
            "1152921504621086517".to_string(),
        );
        assert_eq!(
            render_path(&t, &p),
            "/applications/9NBLGGH4R315/submissions/1152921504621086517/status"
        );
        let mut q = BTreeMap::new();
        q.insert("top".to_string(), json!(5));
        q.insert("skip".to_string(), json!(10));
        assert_eq!(render_query(&q), "?skip=10&top=5");
        assert_eq!(api_base(), "https://manage.devcenter.microsoft.com/v1.0/my");
    }

    #[tokio::test]
    async fn demo_serves_a_call_without_credentials() {
        let rt = Runtime::new(MsCredentials::default());
        rt.set_demo(true);
        assert!(rt.is_demo() && !rt.is_configured());
        let out = call_tool(
            &rt,
            &tool("applications_get"),
            &m(&[("applicationId", json!("9NBLGGH4R315"))]),
        )
        .await;
        let text = out.text.unwrap();
        assert!(text.contains("Contoso sample app"));
        assert!(out.response.demo);
        let missing = call_tool(&rt, &tool("applications_get"), &m(&[])).await;
        assert!(missing.text.unwrap_err().contains("applicationId"));
    }

    #[tokio::test]
    async fn dangerous_needs_confirm_and_flag_is_not_forwarded() {
        let rt = Runtime::new(MsCredentials::default());
        rt.set_demo(true);
        let t = tool("flights_delete");
        let args = m(&[
            ("applicationId", json!("9NBLGGH4R315")),
            ("flightId", json!("7bfc11d5-f710-47c5-8a98-e04bb5aad310")),
        ]);
        let err = call_tool(&rt, &t, &args).await.text.unwrap_err();
        assert!(err.contains("confirm: true"), "{err}");
        let mut ok = args.clone();
        ok.insert("confirm".into(), json!(true));
        assert_eq!(
            call_tool(&rt, &t, &ok).await.text.unwrap(),
            "(204 No Content)"
        );
    }

    /// Minimal stored (uncompressed) ZIP writer for the reader test.
    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn zip_reader_lists_files_and_rejects_other_bytes() {
        let zip = make_zip(&[
            ("Contoso_1.1.0.0_x64.msix", b"pk"),
            ("images/", b""),
            ("images/screenshot1.png", b"png"),
        ]);
        assert_eq!(
            zip_names(&zip),
            Some(vec![
                "Contoso_1.1.0.0_x64.msix".to_string(),
                "images/screenshot1.png".to_string()
            ]),
            "directory entries are skipped, folders kept in the name"
        );
        assert_eq!(zip_names(b"not a zip at all"), None);
        assert_eq!(zip_names(&[]), None);
        let mut truncated = zip.clone();
        truncated.truncate(zip.len() - 5);
        assert_eq!(zip_names(&truncated), None, "no EOCD, no archive");
    }

    #[test]
    fn upload_roots_default_to_cwd_downloads_desktop() {
        let roots = upload_roots();
        assert!(roots.iter().any(|r| r.ends_with("Downloads")), "{roots:?}");
    }
}
