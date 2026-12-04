//! gplay/http.rs — dispatch of one catalogued Google operation (design 6.2).
//!
//! `call_tool` is the Google counterpart of `Mcp::call_api`: it renders the
//! path (6.2), resolves edit sessions (6.4), takes a quota token (6.6), sends
//! with one token refresh on 401 and exponential backoff on 429/5xx, and turns
//! every Google error into the normalized form of `error.rs`.

use super::auth::{GoogleCredentials, GoogleTokenCache};
use super::error::{GoogleError, Retry, parse as parse_error};
use super::paths;
use super::quota::QuotaBuckets;
use super::uploads;
use crate::data::ToolDef;
use crate::mcp::ToolRun;
use crate::provider::{GOOGLE_PLAY, base_url_for_api};
use crate::telemetry::{RequestInfo, ResponseInfo};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

/// Successful responses above this size are truncated for the agent.
const MAX_RESPONSE_CHARS: usize = 200_000;

/// Everything a Google server keeps between calls.
pub struct Runtime {
    creds: RwLock<GoogleCredentials>,
    pub tokens: GoogleTokenCache,
    pub edits: EditRegistry,
    pub quota: QuotaBuckets,
    pub download_dir: PathBuf,
    pub upload_roots: Vec<PathBuf>,
    /// Demo mode (R-DEMO-1): when set, `call_tool` answers from fixtures.
    demo: RwLock<Option<std::sync::Arc<crate::gplay::demo::Demo>>>,
}

impl Runtime {
    pub fn new(creds: GoogleCredentials) -> Self {
        let download_dir = std::env::var_os("GOOGLE_PLAY_DOWNLOAD_DIR")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("google-play-downloads"));
        let quota = QuotaBuckets::new();
        quota.configure_from_env();
        Self {
            creds: RwLock::new(creds),
            tokens: GoogleTokenCache::default(),
            edits: EditRegistry::default(),
            quota,
            download_dir,
            demo: RwLock::new(None),
            upload_roots: uploads::default_roots(),
        }
    }

    pub fn credentials(&self) -> GoogleCredentials {
        self.creds.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Turn demo mode on or off (off clears the open demo edits).
    pub fn set_demo(&self, on: bool) {
        *self.demo.write().unwrap_or_else(|e| e.into_inner()) =
            on.then(|| std::sync::Arc::new(crate::gplay::demo::Demo::new()));
        if !on {
            self.edits.clear();
        }
    }

    pub fn demo(&self) -> Option<std::sync::Arc<crate::gplay::demo::Demo>> {
        self.demo.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn is_demo(&self) -> bool {
        self.demo
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Whether real credentials are installed (the Hub starts unconfigured).
    pub fn is_configured(&self) -> bool {
        let c = self.credentials();
        c.service_account.is_some() || c.access_token.is_some()
    }

    /// Install (or replace) credentials; cached token and open edits go away.
    pub fn set_credentials(&self, creds: GoogleCredentials) {
        *self.creds.write().unwrap_or_else(|e| e.into_inner()) = creds;
        self.tokens.clear();
        self.edits.clear();
    }
}

/// Open edit sessions per package (design 6.4): `package -> (editId, expiry)`.
/// Sessions live until Google's `expiryTimeSeconds` or 2 h after the last
/// use, whichever comes first (R-EDIT-2).
#[derive(Default)]
pub struct EditRegistry {
    open: Mutex<HashMap<String, OpenEdit>>,
}

/// Longest a session survives without being used.
pub const EDIT_IDLE_TTL_SECS: u64 = 2 * 60 * 60;

#[derive(Clone, Debug)]
struct OpenEdit {
    id: String,
    /// Unix seconds from `expiryTimeSeconds`, when Google sent one.
    expires_at: Option<i64>,
    last_used: Instant,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl EditRegistry {
    pub fn get(&self, package: &str) -> Option<String> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let now = unix_now();
        let stale = matches!(open.get(package), Some(e) if e.expires_at.is_some_and(|t| t <= now) || e.last_used.elapsed().as_secs() > EDIT_IDLE_TTL_SECS);
        if stale {
            open.remove(package);
            return None;
        }
        let entry = open.get_mut(package)?;
        entry.last_used = Instant::now();
        Some(entry.id.clone())
    }

    pub fn put(&self, package: &str, id: &str, expires_at: Option<i64>) {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).insert(
            package.to_string(),
            OpenEdit {
                id: id.to_string(),
                expires_at,
                last_used: Instant::now(),
            },
        );
    }

    /// Unix seconds when the session for `package` lapses (Google's expiry
    /// capped at 2 h from now), None when no session is open.
    pub fn expires_at(&self, package: &str) -> Option<i64> {
        self.get(package)?;
        let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let idle_cap = unix_now() + EDIT_IDLE_TTL_SECS as i64;
        open.get(package)
            .map(|e| e.expires_at.map_or(idle_cap, |t| t.min(idle_cap)))
    }

    pub fn remove(&self, package: &str) {
        self.open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(package);
    }

    pub fn clear(&self) {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn len(&self) -> usize {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Operation-specific arguments (`_body`, `_file`, …) split from path/query.
#[derive(Debug)]
pub struct GArgs {
    pub path_params: BTreeMap<String, String>,
    pub query_params: BTreeMap<String, Value>,
    pub body: Option<Value>,
    pub accept: Option<String>,
    pub file: Option<String>,
    pub content_type: Option<String>,
    pub upload_type: Option<String>,
    pub resume_session: Option<String>,
    pub save_to: Option<String>,
    pub content_base64: Option<String>,
}

fn opt_str(args: &Map<String, Value>, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `_file` / `filePath` and `_contentBase64` / `contentBase64` are the same
/// parameter (R-EDIT-3 names them without the underscore).
fn opt_file(args: &Map<String, Value>) -> Option<String> {
    opt_str(args, "_file").or_else(|| opt_str(args, "filePath"))
}

fn opt_inline(args: &Map<String, Value>) -> Option<String> {
    opt_str(args, "_contentBase64").or_else(|| opt_str(args, "contentBase64"))
}

/// Argument names reserved by the server (never path/query/body).
const RESERVED: &[&str] = &["filePath", "contentBase64"];

pub fn split_args(tool: &ToolDef, args: &Map<String, Value>) -> Result<GArgs, String> {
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
            _ if p.required && !(p.name == "editId" && tool.name != "edits_insert") => {
                // editId is resolved by the registry below; everything else must be given.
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
                && !(tool.has_body && k.as_str() == "_body")
        })
        .collect();
    if !extra.is_empty() && tool.has_body && body.is_none() {
        // Convenience: for body operations the remaining keys are the body
        // (agents often omit the `_body` wrapper).
        return Ok(GArgs {
            path_params,
            query_params,
            body: Some(Value::Object(
                args.iter()
                    .filter(|(k, _)| extra.contains(k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            )),
            accept: opt_str(args, "_accept"),
            file: opt_file(args),
            content_type: opt_str(args, "_contentType"),
            upload_type: opt_str(args, "_uploadType"),
            resume_session: opt_str(args, "_resumeSession"),
            save_to: opt_str(args, "_saveTo"),
            content_base64: opt_inline(args),
        });
    }
    if !extra.is_empty() {
        return Err(format!(
            "Unknown argument(s) {} for {}: path/query parameters are {} (see get_tool_details).",
            extra
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            tool.name,
            tool.path_params
                .iter()
                .chain(tool.query_params.iter())
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(GArgs {
        path_params,
        query_params,
        body,
        accept: opt_str(args, "_accept"),
        file: opt_file(args),
        content_type: opt_str(args, "_contentType"),
        upload_type: opt_str(args, "_uploadType"),
        resume_session: opt_str(args, "_resumeSession"),
        save_to: opt_str(args, "_saveTo"),
        content_base64: opt_inline(args),
    })
}

fn base_url(tool: &ToolDef) -> Result<String, String> {
    base_url_for_api(tool.api_id())
        .ok_or_else(|| format!("unknown API {} for {}", tool.api_id(), tool.name))?;
    Ok(crate::provider::resolve_base_url(tool.api_id()))
}

/// Removes a temp upload file when the call that created it ends.
struct TempGuard(std::path::PathBuf);

impl Drop for TempGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn request_info(
    tool: &ToolDef,
    rendered: &str,
    query: &BTreeMap<String, Value>,
    has_body: bool,
) -> RequestInfo {
    RequestInfo {
        operation_id: Some(tool.name.clone()),
        provider: Some(tool.provider().to_string()),
        api: Some(tool.api_id().to_string()),
        // Reporting/Games calls name the package inside `parent`; publishing calls
        // already have it rendered into the path.
        resource: query
            .get("parent")
            .or_else(|| query.get("packageName"))
            .and_then(Value::as_str)
            .map(str::to_string),
        http: Some(tool.method.clone()),
        path: Some(rendered.to_string()),
        query: serde_json::to_value(query).unwrap_or(Value::Null),
        has_body,
    }
}

fn error_run(request: RequestInfo, e: &GoogleError, operation: &str) -> ToolRun {
    let mut response = error_response(e);
    response.message = Some(crate::mcp::truncate_chars(&e.tool_text(operation), 600));
    ToolRun {
        text: Err(e.tool_text(operation)),
        request,
        response,
    }
}

fn error_response(e: &GoogleError) -> ResponseInfo {
    ResponseInfo {
        status: "error".into(),
        http_status: Some(e.status),
        google_error_status: Some(if e.status_name.is_empty() {
            "ERROR".into()
        } else {
            e.status_name.clone()
        }),
        message: Some(e.message.clone()),
        ..Default::default()
    }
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

/// Execute one Google operation on behalf of `call_api`.
pub(crate) async fn call_tool(
    http: &reqwest::Client,
    rt: &Runtime,
    tool: &ToolDef,
    args_in: &Map<String, Value>,
) -> ToolRun {
    if tool.provider() != GOOGLE_PLAY {
        return local_error(
            tool,
            format!(
                "{} is not a Google Play operation; it belongs to the appstore-connect-mcp server.",
                tool.name
            ),
        );
    }
    // R-G-5: a destructive operation runs only with an explicit `confirm: true`,
    // and the flag itself is never forwarded as a request parameter.
    let mut args = args_in.clone();
    let confirmed = args
        .remove("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if let Some(reason) = &tool.dangerous {
        if !confirmed {
            return local_error(
                tool,
                format!(
                    "{} is destructive: {}. Re-run with confirm: true once the target id has been verified.",
                    tool.name, reason
                ),
            );
        }
    }
    let g = match split_args(tool, &args) {
        Ok(g) => g,
        Err(m) => return local_error(tool, m),
    };
    let base = match base_url(tool) {
        Ok(b) => b,
        Err(m) => return local_error(tool, m),
    };
    let mut path_params = g.path_params.clone();
    let bucket = tool.quota_bucket.as_deref();

    // R-DEMO-1: fixtures instead of Google; the demo module manages edits itself.
    if let Some(demo) = rt.demo() {
        return crate::gplay::demo::call(&demo, &rt.edits, tool, &g).await;
    }

    // 6.4 edit sessions: `{editId}` is optional for every edit-scoped operation.
    let is_edit_op = tool.path.contains("{editId}");
    let is_commit = tool.name.ends_with("edits_commit");
    let is_delete = tool.name.ends_with("edits_delete");
    if is_edit_op {
        let package = path_params.get("packageName").cloned().unwrap_or_default();
        let existing = path_params
            .get("editId")
            .cloned()
            .or_else(|| rt.edits.get(&package));
        let edit_id = match existing {
            Some(id) => id,
            None => match insert_edit(http, rt, &package).await {
                Ok(id) => id,
                Err(e) => {
                    let mut request = request_info(tool, &tool.path, &g.query_params, false);
                    request.resource = Some(package.clone());
                    return error_run(
                        request,
                        &e,
                        &format!("edits_insert (auto-opened for {})", tool.name),
                    );
                }
            },
        };
        path_params.insert("editId".into(), edit_id);
    }

    if let Some(spec) = tool.upload.as_ref() {
        // `uploadPath` (from Discovery) already carries the `/upload/` prefix; the
        // fallback path does not and gets it from `paths::url`.
        let (upload_path, prefixed) = match spec.get("uploadPath").and_then(Value::as_str) {
            Some(p) => (
                paths::render_path(p.trim_start_matches('/'), &path_params),
                true,
            ),
            None => (
                paths::render_path(tool.path.trim_start_matches('/'), &path_params),
                false,
            ),
        };
        let plan = match uploads::plan(
            tool,
            g.file.as_deref(),
            g.content_base64.as_deref(),
            g.content_type.as_deref(),
            g.upload_type.as_deref(),
            g.body,
            &rt.upload_roots,
        ) {
            Ok(p) => p,
            Err(m) => return local_error(tool, m),
        };
        // Inline (`_contentBase64`) uploads go through a temp file; remove it however the call ends.
        let _temp = plan.temp.then(|| TempGuard(plan.file.clone()));
        let request = request_info(tool, &upload_path, &g.query_params, plan.metadata.is_some());
        let query = paths::render_query(&g.query_params);
        rt.quota.acquire(bucket).await;
        let mut last: Option<GoogleError> = None;
        for attempt in 0..3 {
            let token = match rt.tokens.get_token(&rt.credentials(), attempt > 0).await {
                Ok(t) => t,
                Err(e) => return error_run(request, &GoogleError::from(e), &tool.name),
            };
            match uploads::run(
                &plan,
                &paths::url(&base, &upload_path, !prefixed),
                &query,
                &token,
                g.resume_session.as_deref(),
            )
            .await
            {
                Ok(outcome) => {
                    return ToolRun {
                        text: Ok(render_json(outcome.json)),
                        request,
                        response: ResponseInfo {
                            status: "success".into(),
                            http_status: Some(outcome.status),
                            bytes: outcome.bytes,
                            message: Some(format!(
                                "{} {} ({:?}, {} bytes)",
                                tool.method, upload_path, plan.mode, plan.size
                            )),
                            ..Default::default()
                        },
                    };
                }
                Err((e, session)) => {
                    if e.status == 401 && attempt == 0 {
                        continue;
                    }
                    if matches!(e.retry, Retry::Backoff) && attempt < 2 {
                        tokio::time::sleep(Duration::from_millis(500 * (1 << attempt))).await;
                        last = Some(e);
                        continue;
                    }
                    let mut run = error_run(request, &e, &tool.name);
                    if let Some(session) = session
                        && let Err(text) = &mut run.text
                    {
                        *text = format!(
                            "{text} Resumable session kept: pass _resumeSession=\"{session}\" to continue the transfer without re-uploading."
                        );
                    }
                    return run;
                }
            }
        }
        return match last {
            Some(e) => error_run(request, &e, &tool.name),
            None => local_error(tool, "upload failed".into()),
        };
    }

    let rendered = paths::render_path(tool.path.trim_start_matches('/'), &path_params);
    let request = request_info(tool, &rendered, &g.query_params, g.body.is_some());

    if tool.download {
        let download_path = tool
            .download_path
            .as_deref()
            .map(|p| p.trim_start_matches('/'))
            .unwrap_or(&rendered);
        let rendered_download = paths::render_path(download_path, &path_params);
        return download(rt, tool, &request, &base, &rendered_download, &g).await;
    }

    let query = paths::render_query(&g.query_params);
    match send_json(
        http,
        rt,
        &tool.method,
        &paths::url(&base, &rendered, false),
        &query,
        g.body.as_ref(),
        g.accept.as_deref(),
        bucket,
    )
    .await
    {
        Ok((status, value, bytes, duration)) => {
            // 6.4: an explicit `edits_insert` opens the session for the package so
            // the following `edits_*` calls can omit `editId` (R-EDIT-2).
            let mut session: Option<Value> = None;
            if tool.name == "edits_insert"
                && let (Some(id), Some(package)) = (
                    value.get("id").and_then(Value::as_str),
                    path_params.get("packageName"),
                )
            {
                let expires = value
                    .get("expiryTimeSeconds")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<i64>().ok());
                rt.edits.put(package, id, expires);
                session = Some(json!({
                    "editId": id,
                    "packageName": package,
                    "expiresAt": rt.edits.expires_at(package),
                    "note": format!("Edit {id} is open for {package}: the next edits_* calls for this package reuse it unless they pass editId; edits_commit / edits_delete close it."),
                }));
            }
            // 6.4: a committed or deleted edit is closed.
            if is_commit || is_delete {
                if let Some(package) = path_params.get("packageName") {
                    rt.edits.remove(package);
                }
            }
            // Design 6.5: commit caveats travel next to the body, never instead of it.
            let mut warnings: Vec<String> = Vec::new();
            if is_commit {
                if value
                    .get("changesNotSentForReview")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    warnings.push(
                        "changesNotSentForReview=true: the edit is committed but nothing was submitted for review; store-listing changes stay saved and go live only after a later commit without that flag.".into(),
                    );
                }
                if let Some(package) = path_params.get("packageName") {
                    warnings.push(format!(
                        "Edit committed for {package}: it is closed. A country change may need up to 24 h to propagate; a release with status draft is not visible to testers until it is promoted."
                    ));
                }
            }
            let text = match (&value, warnings.is_empty(), &session) {
                (_, false, _) => render_json(json!({ "body": value, "warnings": warnings })),
                (_, _, Some(session)) => render_json(json!({ "body": value, "session": session })),
                (Value::String(s), _, _) => s.clone(),
                (other, _, _) => serde_json::to_string_pretty(other).unwrap_or_default(),
            };
            let (text, truncated) = if text.chars().count() > MAX_RESPONSE_CHARS {
                (crate::mcp::truncate_chars(&text, MAX_RESPONSE_CHARS), true)
            } else {
                (text, false)
            };
            ToolRun {
                text: Ok(text),
                request,
                response: ResponseInfo {
                    status: "success".into(),
                    http_status: Some(status),
                    duration_ms: duration,
                    bytes,
                    truncated,
                    message: Some(format!("{} {}", tool.method, rendered)),
                    ..Default::default()
                },
            }
        }
        Err(e) => {
            // 6.4: a 404 means the edit is gone (expired, committed elsewhere);
            // drop the session so the next call opens a fresh edit.
            let dropped = e.status == 404 && is_edit_op && path_params.contains_key("packageName");
            if dropped && let Some(package) = path_params.get("packageName") {
                rt.edits.remove(package);
            }
            let mut run = error_run(request, &e, &tool.name);
            if dropped && let Err(text) = &mut run.text {
                *text = format!(
                    "{text} The edit session for {} was dropped; call the operation again to open a new edit.",
                    path_params
                        .get("packageName")
                        .map(String::as_str)
                        .unwrap_or_default()
                );
            }
            run
        }
    }
}

/// Open a new edit for `package` and register it.
#[allow(clippy::result_large_err)] // GoogleError carries a formatted body; boxed errors would complicate every caller
async fn insert_edit(
    http: &reqwest::Client,
    rt: &Runtime,
    package: &str,
) -> Result<String, GoogleError> {
    let path = format!(
        "androidpublisher/v3/applications/{}/edits",
        paths::encode_segment(package)
    );
    let (_, value, _, _) = send_json(
        http,
        rt,
        "POST",
        &paths::url(
            &crate::provider::resolve_base_url("androidpublisher"),
            &path,
            false,
        ),
        "",
        None,
        None,
        Some("publishing"),
    )
    .await?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| GoogleError::transport(format!("edits_insert returned no id: {value}")))?;
    let expires = value
        .get("expiryTimeSeconds")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok());
    rt.edits.put(package, id, expires);
    Ok(id.to_string())
}

/// One JSON request with retries: 401 -> refresh once, 429/5xx -> backoff.
#[allow(clippy::too_many_arguments)] // one request = transport + routing + retry context
#[allow(clippy::result_large_err)]
async fn send_json(
    http: &reqwest::Client,
    rt: &Runtime,
    method: &str,
    url: &str,
    query: &str,
    body: Option<&Value>,
    accept: Option<&str>,
    bucket: Option<&str>,
) -> Result<(u16, Value, usize, u64), GoogleError> {
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| GoogleError::transport(format!("invalid HTTP method {method}")))?;
    let url = if query.is_empty() {
        url.to_string()
    } else {
        format!("{url}?{query}")
    };
    let mut forced = false;
    let mut last: Option<GoogleError> = None;
    for attempt in 0..4u32 {
        rt.quota.acquire(bucket).await;
        let token = rt.tokens.get_token(&rt.credentials(), forced).await?;
        let mut request = http
            .request(method.clone(), &url)
            .bearer_auth(&token)
            .header(
                reqwest::header::ACCEPT,
                accept.unwrap_or("application/json"),
            );
        if let Some(body) = body {
            request = request.json(body);
        } else if method == reqwest::Method::POST
            || method == reqwest::Method::PATCH
            || method == reqwest::Method::PUT
        {
            // Google rejects an empty body on POST without Content-Length.
            request = request.header(reqwest::header::CONTENT_LENGTH, 0);
        }
        let started = Instant::now();
        let response = match request.send().await {
            Ok(r) => r,
            Err(e) => {
                if attempt == 0 && method == reqwest::Method::GET {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    continue;
                }
                return Err(GoogleError::transport(format!("{method} {url}: {e}")));
            }
        };
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let duration = started.elapsed().as_millis() as u64;
        let bytes = response.content_length().unwrap_or(0) as usize;
        let text = response.text().await.unwrap_or_default();
        if (200..300).contains(&status) {
            let value = if text.trim().is_empty() {
                Value::Object(Map::new())
            } else {
                serde_json::from_str(&text).unwrap_or(Value::String(text))
            };
            return Ok((status, value, bytes, duration));
        }
        let e = parse_error(status, &text, bucket);
        if status == 401 && !forced {
            forced = true;
            continue;
        }
        if matches!(e.retry, Retry::Backoff) && attempt < 3 {
            let wait = retry_after.unwrap_or(Duration::from_millis(500 * (1 << attempt)));
            if retry_after.is_some() || status == 429 {
                rt.quota.pause(bucket, wait);
            }
            tokio::time::sleep(wait).await;
            last = Some(e);
            continue;
        }
        return Err(e);
    }
    Err(last.unwrap_or_else(|| GoogleError::transport("request failed".into())))
}
/// Binary downloads (R-DL-1..R-DL-4): saved under the download directory,
/// `_saveTo` (relative) names the file.
async fn download(
    rt: &Runtime,
    tool: &ToolDef,
    request: &RequestInfo,
    base: &str,
    rendered: &str,
    g: &GArgs,
) -> ToolRun {
    let save_to = match g.save_to.as_deref().map(sanitize_save_to).transpose() {
        Ok(s) => s,
        Err(m) => return local_error(tool, m),
    };
    let url = paths::url(base, rendered, false);
    let query = paths::render_query(&g.query_params);
    let url = if query.is_empty() {
        url
    } else {
        format!("{url}?{query}")
    };
    let bucket = tool.quota_bucket.as_deref();
    let mut forced = false;
    loop {
        rt.quota.acquire(bucket).await;
        let token = match rt.tokens.get_token(&rt.credentials(), forced).await {
            Ok(t) => t,
            Err(e) => return error_run(request.clone(), &GoogleError::from(e), &tool.name),
        };
        let client = match reqwest::Client::builder().build() {
            Ok(c) => c,
            Err(e) => return local_error(tool, format!("cannot build HTTP client: {e}")),
        };
        let response = match client.get(&url).bearer_auth(token).send().await {
            Ok(r) => r,
            Err(e) => {
                return error_run(
                    request.clone(),
                    &GoogleError::transport(format!("{e}")),
                    &tool.name,
                );
            }
        };
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .split(';')
            .next()
            .unwrap_or("application/octet-stream")
            .to_string();
        if !(200..300).contains(&status) {
            let body = response.text().await.unwrap_or_default();
            let e = parse_error(status, &body, bucket);
            if status == 401 && !forced {
                forced = true;
                continue;
            }
            return error_run(request.clone(), &e, &tool.name);
        }
        if content_type.contains("json") {
            // Errors that come back as 200 JSON (rare) are surfaced as text.
            let text = response.text().await.unwrap_or_default();
            return ToolRun {
                text: Ok(text.clone()),
                request: request.clone(),
                response: ResponseInfo {
                    status: "success".into(),
                    http_status: Some(status),
                    message: Some(format!("GET {} (json, not saved)", rendered)),
                    ..Default::default()
                },
            };
        }
        let bytes = match response.bytes().await {
            Ok(b) => b,
            Err(e) => {
                return error_run(
                    request.clone(),
                    &GoogleError::transport(format!("{e}")),
                    &tool.name,
                );
            }
        };
        let file_name = match save_to {
            Some(ref name) => name.clone(),
            None => format!(
                "{}-{}{}",
                tool.name.trim_end_matches("_download"),
                crate::mcp::stringify_arg(Some(&Value::String(
                    rendered.rsplit('/').next().unwrap_or("file").to_string()
                ))),
                extension_for(&content_type)
            ),
        };
        let target = rt.download_dir.join(&file_name);
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(&target, &bytes) {
            return local_error(tool, format!("cannot write {}: {e}", target.display()));
        }
        let sha256 = {
            use sha2::{Digest, Sha256};
            hex::encode(Sha256::digest(&bytes))
        };
        return ToolRun {
            text: Ok(render_json(json!({
                "savedTo": target.display().to_string(),
                "bytes": bytes.len(),
                "contentType": content_type,
                "sha256": sha256,
            }))),
            request: request.clone(),
            response: ResponseInfo {
                status: "success".into(),
                http_status: Some(status),
                bytes: bytes.len(),
                message: Some(format!("GET {} -> {}", rendered, target.display())),
                ..Default::default()
            },
        };
    }
}

fn sanitize_save_to(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('/') || name.contains("..") || name.contains('\\') {
        return Err("`_saveTo` must be a relative file name without '..' (files land under the download directory).".into());
    }
    Ok(name.to_string())
}

fn extension_for(content_type: &str) -> &'static str {
    match content_type {
        "application/vnd.android.package-archive" => ".apk",
        "application/zip" => ".zip",
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "video/mp4" => ".mp4",
        "text/plain" => ".txt",
        "application/pdf" => ".pdf",
        _ => ".bin",
    }
}

fn render_json(v: Value) -> String {
    match v {
        Value::String(s) => s,
        other => serde_json::to_string_pretty(&other).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn google_creds() -> GoogleCredentials {
        GoogleCredentials {
            access_token: Some("first-token".into()),
            ..Default::default()
        }
    }

    fn tool(name: &str) -> ToolDef {
        crate::data::gplay_tools()
            .tools
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
    }

    fn args(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    /// `call_tool` with owned arguments (for repeated calls in one test).
    async fn call_get(
        http: &reqwest::Client,
        rt: &Runtime,
        tool: &ToolDef,
        pairs: Vec<(&str, Value)>,
    ) -> ToolRun {
        let map = args(&pairs);
        call_tool(http, rt, tool, &map).await
    }

    #[test]
    fn edit_registry_tracks_open_edits_per_package() {
        let r = EditRegistry::default();
        assert!(r.is_empty());
        r.put("com.a", "100", None);
        r.put(
            "com.b",
            "200",
            Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs() as i64
                    - 1,
            ),
        );
        assert_eq!(r.get("com.a").as_deref(), Some("100"));
        assert_eq!(r.get("com.b"), None, "expired edits are dropped");
        r.remove("com.a");
        assert!(r.is_empty());
    }

    #[test]
    fn split_args_resolves_bodies_and_rejects_unknown_keys() {
        let commit = tool("edits_commit");
        let g = split_args(
            &commit,
            &args(&[
                ("packageName", json!("com.a")),
                ("editId", json!("1")),
                ("changesNotSentForReview", json!(true)),
            ]),
        )
        .unwrap();
        assert_eq!(g.path_params["editId"], "1");
        assert_eq!(g.query_params["changesNotSentForReview"], json!(true));

        let tracks = tool("edits_tracks_list");
        assert!(
            split_args(&tracks, &args(&[("editId", json!("1"))])).is_err(),
            "packageName is required"
        );
        let g = split_args(
            &tracks,
            &args(&[("packageName", json!("com.a")), ("editId", json!("1"))]),
        )
        .unwrap();
        assert_eq!(g.path_params["packageName"], "com.a");
        // Parameters that are not path/query of this operation are rejected before anything is sent.
        let err = split_args(
            &tracks,
            &args(&[
                ("packageName", json!("com.a")),
                ("editId", json!("1")),
                ("tracks", json!(["production", "beta"])),
            ]),
        )
        .unwrap_err();
        assert!(err.contains("Unknown argument"), "{err}");

        // Unwrapped body: remaining keys become the body when `_body` is absent.
        let g = split_args(
            &tool("edits_tracks_update"),
            &args(&[
                ("packageName", json!("com.a")),
                ("editId", json!("1")),
                ("track", json!("production")),
                ("releases", json!([])),
            ]),
        )
        .unwrap();
        assert_eq!(g.body, Some(json!({"releases": []})));
        let err = split_args(
            &tracks,
            &args(&[
                ("packageName", json!("com.a")),
                ("editId", json!("1")),
                ("bogus", json!(1)),
            ]),
        )
        .unwrap_err();
        assert!(err.contains("Unknown argument"), "{err}");
    }

    #[test]
    fn save_to_rejects_traversal() {
        assert!(sanitize_save_to("ok.apk").is_ok());
        assert!(sanitize_save_to("sub/dir/ok.apk").is_ok());
        assert!(sanitize_save_to("../x").is_err());
        assert!(sanitize_save_to("/abs/x").is_err());
        assert!(sanitize_save_to("").is_err());
    }

    #[tokio::test]
    async fn runtime_swaps_credentials_and_clears_state() {
        let mut creds = google_creds();
        creds.access_token = Some("second-token".into());
        let rt = Runtime::new(google_creds());
        rt.edits.put("com.a", "1", None);
        rt.set_credentials(creds);
        assert!(rt.edits.is_empty());
        assert_eq!(
            rt.credentials().access_token.as_deref(),
            Some("second-token")
        );
    }

    /// Header names reach the wire in lower case (hyper), so match insensitively.
    fn saw_bearer(request: &str, token: &str) -> bool {
        request
            .to_ascii_lowercase()
            .contains(&format!("authorization: bearer {token}"))
    }

    /// One-request-per-connection HTTP/1.1 server: hands out `responses` in
    /// order and records every request (head + body) it received.
    async fn serve(
        responses: Vec<(u16, &'static str, String)>,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        serve_with_headers(
            responses
                .into_iter()
                .map(|(s, ct, b)| (s, ct, b, vec![]))
                .collect(),
        )
        .await
    }

    /// `serve` with extra response headers (e.g. `Location` for resumable uploads).
    async fn serve_with_headers(
        responses: Vec<(u16, &'static str, String, Vec<(&'static str, String)>)>,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        let base_in = base.clone();
        tokio::spawn(async move {
            for (status, content_type, body, headers) in responses {
                let base = &base_in;
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let log = log.clone();
                let extra: String = headers
                    .iter()
                    .map(|(k, v)| format!("{k}: {}\r\n", v.replace("{base}", base)))
                    .collect();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 1 << 16];
                    let mut read = 0usize;
                    let header_end = loop {
                        let n = socket.read(&mut buf[read..]).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        read += n;
                        if let Some(p) = buf[..read].windows(4).position(|w| w == b"\r\n\r\n") {
                            break p + 4;
                        }
                        if read == buf.len() {
                            buf.resize(read * 2, 0);
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let len: usize = head
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.trim().parse().ok())
                        .unwrap_or(0);
                    while read < header_end + len {
                        if read == buf.len() {
                            buf.resize(read * 2, 0);
                        }
                        let n = socket.read(&mut buf[read..]).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        read += n;
                    }
                    log.lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&buf[..read]).to_string());
                    let response = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        (base, seen)
    }

    /// Clears the process-wide base override even when the test panics.
    struct BaseOverrideGuard;
    impl BaseOverrideGuard {
        fn install(base: &str) -> Self {
            crate::provider::set_api_base_override(Some(
                [("androidpublisher".to_string(), base.to_string())]
                    .into_iter()
                    .collect(),
            ));
            Self
        }
    }
    impl Drop for BaseOverrideGuard {
        fn drop(&mut self) {
            crate::provider::set_api_base_override(None);
        }
    }

    /// The base override is process-wide: tests that install it run one at a time.
    static SERIAL_HTTP: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn serial_http() -> std::sync::MutexGuard<'static, ()> {
        SERIAL_HTTP.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Drives real HTTP through a local server: edit-session reuse, the
    /// destructive-operation guard, downloads and Google error mapping.
    #[tokio::test]
    async fn end_to_end_over_http() {
        let _serial = serial_http();
        let (base, seen) = serve(vec![
            (200, "application/json", r#"{"id":"1100"}"#.into()),
            (
                200,
                "application/json",
                r#"{"track":"production","releases":[{"name":"1","status":"completed"}]}"#.into(),
            ),
            (
                403,
                "application/json",
                r#"{"error":{"code":403,"message":"no access","status":"PERMISSION_DENIED"}}"#
                    .into(),
            ),
            (200, "application/json", "{}".into()),
            (200, "application/octet-stream", "APKBYTES".into()),
        ])
        .await;
        let _guard = BaseOverrideGuard::install(&base);
        // Only androidpublisher is overridden; every other API keeps its real host.
        assert_eq!(base_url(&tool("edits_commit")).unwrap(), base);
        assert_eq!(
            base_url(&tool("playdeveloperreporting_vitals_crashrate_query")).unwrap(),
            "https://playdeveloperreporting.googleapis.com"
        );
        let rt = Runtime::new(google_creds());
        let http = reqwest::Client::new();
        let pkg = json!("com.example.app");

        // 1. First edit-scoped call opens an edit (POST .../edits) and reuses it.
        let get = |a: Vec<(&str, Value)>| args(&a);
        let first = call_tool(
            &http,
            &rt,
            &tool("edits_tracks_get"),
            &get(vec![
                ("packageName", pkg.clone()),
                ("track", json!("production")),
            ]),
        )
        .await;
        assert!(first.text.is_ok(), "{:?}", first.text);
        assert!(first.text.as_ref().unwrap().contains("production"));
        assert_eq!(rt.edits.get("com.example.app").as_deref(), Some("1100"));
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 2, "one edits_insert + one tracks_get");
        assert!(
            requests[0]
                .starts_with("POST /androidpublisher/v3/applications/com.example.app/edits ")
        );
        assert!(requests[1].starts_with(
            "GET /androidpublisher/v3/applications/com.example.app/edits/1100/tracks/production "
        ));
        assert!(saw_bearer(&requests[0], "first-token"), "{}", requests[0]);

        // 2. A 403 is surfaced as an error, not retried, and keeps the edit.
        let denied = call_tool(
            &http,
            &rt,
            &tool("edits_tracks_get"),
            &get(vec![("packageName", pkg.clone()), ("track", json!("beta"))]),
        )
        .await;
        let message = denied.text.as_ref().unwrap_err();
        assert!(
            message.contains("403") && message.contains("no access"),
            "{message}"
        );
        assert_eq!(seen.lock().unwrap().len(), 3);
        assert_eq!(rt.edits.get("com.example.app").as_deref(), Some("1100"));

        // 3. Destructive operations need confirm: true, which is not forwarded.
        let create = vec![
            ("packageName", pkg.clone()),
            ("versionCode", json!("1")),
            ("variantId", json!("1")),
        ];
        let mut guarded = get(create.clone());
        guarded.insert("confirm".into(), Value::Bool(true));
        let refused = call_tool(
            &http,
            &rt,
            &tool("systemapks_variants_create"),
            &get(create.clone()),
        )
        .await;
        let reason = refused.text.as_ref().unwrap_err();
        assert!(
            reason.contains("destructive") && reason.contains("confirm: true"),
            "{reason}"
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            3,
            "the guard must not reach the network"
        );
        let accepted = call_tool(&http, &rt, &tool("systemapks_variants_create"), &guarded).await;
        assert!(accepted.text.is_ok(), "{:?}", accepted.text);
        let sent = seen.lock().unwrap()[3].clone();
        assert!(sent.contains("systemApks/1/variants"));
        assert!(
            !sent.contains("confirm"),
            "confirm is a client flag, not an API field"
        );

        // 4. A download lands in the runtime's download directory.
        let saved = call_tool(
            &http,
            &rt,
            &tool("generatedapks_download"),
            &get(vec![
                ("packageName", pkg.clone()),
                ("versionCode", json!("1")),
                ("downloadId", json!("d1")),
                ("_saveTo", json!("e2e-smoke.apk")),
            ]),
        )
        .await;
        assert!(saved.text.is_ok(), "{:?}", saved.text);
        let target = rt.download_dir.join("e2e-smoke.apk");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "APKBYTES");
        let _ = std::fs::remove_file(&target);
        let last = seen.lock().unwrap().last().unwrap().clone();
        assert!(last.starts_with("GET /download/androidpublisher/v3/applications/com.example.app/generatedApks/1/downloads/d1:download "));
    }

    /// Edit-session rules that need real responses (R-EDIT-2): an explicit
    /// `editId` wins over the registry, a 404 drops the session, 401 refreshes
    /// and retries exactly once, 429 backs off and retries, 400 never retries.
    #[tokio::test]
    async fn edit_sessions_and_retry_rules_over_http() {
        let _serial = serial_http();
        let (base, seen) = serve(vec![
            (200, "application/json", r#"{"id":"2000"}"#.into()),
            // 2: tracks_get with explicit editId 9999 -> served, registry untouched.
            (200, "application/json", r#"{"track":"production"}"#.into()),
            // 3: tracks_get on the registered edit -> 404 -> session dropped.
            (404, "application/json", r#"{"error":{"code":404,"message":"Invalid edit id","status":"NOT_FOUND"}}"#.into()),
            // 4: a 401 then 200 -> exactly one refresh + retry.
            (401, "application/json", r#"{"error":{"code":401,"message":"unauthorized","status":"UNAUTHENTICATED"}}"#.into()),
            (200, "application/json", r#"{"ok":true}"#.into()),
            // 5: a 400 is returned at once.
            (400, "application/json", r#"{"error":{"code":400,"message":"bad","status":"INVALID_ARGUMENT"}}"#.into()),
            // 6: a 429 is retried with backoff.
            (429, "application/json", r#"{"error":{"code":429,"message":"Too many requests","status":"RESOURCE_EXHAUSTED"}}"#.into()),
            (200, "application/json", r#"{"ok":true}"#.into()),
            // 7: a 503 is retried with backoff.
            (503, "application/json", r#"{"error":{"code":503,"message":"backend error","status":"UNAVAILABLE"}}"#.into()),
            (200, "application/json", r#"{"ok":true}"#.into()),
        ])
        .await;
        let _guard = BaseOverrideGuard::install(&base);
        let rt = Runtime::new(google_creds());
        let http = reqwest::Client::new();
        let pkg = json!("com.example.app");

        // edits_insert registers the edit.
        let opened = call_tool(
            &http,
            &rt,
            &tool("edits_insert"),
            &args(&[("packageName", pkg.clone())]),
        )
        .await;
        assert!(opened.text.unwrap().contains("2000"));
        assert_eq!(rt.edits.get("com.example.app").as_deref(), Some("2000"));

        // Explicit editId wins and is not registered.
        let explicit = call_tool(
            &http,
            &rt,
            &tool("edits_tracks_get"),
            &args(&[
                ("packageName", pkg.clone()),
                ("editId", json!("9999")),
                ("track", json!("production")),
            ]),
        )
        .await;
        assert!(explicit.text.is_ok(), "{:?}", explicit.text);
        assert!(seen.lock().unwrap()[1].starts_with(
            "GET /androidpublisher/v3/applications/com.example.app/edits/9999/tracks/production "
        ));
        assert_eq!(
            rt.edits.get("com.example.app").as_deref(),
            Some("2000"),
            "explicit ids never replace the session"
        );

        // A 404 drops the session and the error says so.
        let gone = call_tool(
            &http,
            &rt,
            &tool("edits_tracks_get"),
            &args(&[("packageName", pkg.clone()), ("track", json!("production"))]),
        )
        .await;
        let gone_text = gone.text.unwrap_err();
        assert!(
            gone_text.contains("404") && gone_text.contains("dropped"),
            "{gone_text}"
        );
        assert!(rt.edits.is_empty());
        assert_eq!(seen.lock().unwrap().len(), 3);

        // Non-edit calls: no session needed.
        let tracks_list = tool("edits_tracks_list");

        // 401 -> refresh once -> retry once.
        let refreshed = call_get(
            &http,
            &rt,
            &tracks_list,
            vec![("packageName", pkg.clone()), ("editId", json!("1"))],
        )
        .await;
        assert!(refreshed.text.is_ok(), "{:?}", refreshed.text);
        assert_eq!(seen.lock().unwrap().len(), 5);

        // 400 is never retried.
        let bad = call_get(
            &http,
            &rt,
            &tracks_list,
            vec![("packageName", pkg.clone()), ("editId", json!("1"))],
        )
        .await;
        assert!(bad.text.unwrap_err().contains("400"));
        assert_eq!(seen.lock().unwrap().len(), 6);

        // 429 and 503 back off once each (second attempt succeeds).
        let limited = call_get(
            &http,
            &rt,
            &tracks_list,
            vec![("packageName", pkg.clone()), ("editId", json!("1"))],
        )
        .await;
        assert!(limited.text.is_ok(), "{:?}", limited.text);
        assert_eq!(seen.lock().unwrap().len(), 8);
        let unavailable = call_get(
            &http,
            &rt,
            &tracks_list,
            vec![("packageName", pkg.clone()), ("editId", json!("1"))],
        )
        .await;
        assert!(unavailable.text.is_ok(), "{:?}", unavailable.text);
        assert_eq!(seen.lock().unwrap().len(), 10);
    }

    /// Uploads over real HTTP (R-EDIT-3/4): the media protocol for a small
    /// file, the resumable protocol for `_uploadType=resumable`, the
    /// roots check before any network call, and `contentBase64` inline.
    #[tokio::test]
    async fn uploads_over_http() {
        let _serial = serial_http();
        let (base, seen) = serve_with_headers(vec![
            (
                200,
                "application/json",
                r#"{"versionCode":101,"sha1":"a","sha256":"b"}"#.into(),
                vec![],
            ),
            // resumable: initiate (Location points back at this mock), then PUT the bytes
            (
                200,
                "application/json",
                "{}".into(),
                vec![("Location", "{base}/resumable/session-1".into())],
            ),
            (
                200,
                "application/json",
                r#"{"versionCode":102}"#.into(),
                vec![],
            ),
            (
                200,
                "application/json",
                r#"{"image":{"id":"img-1","url":"https://x/y.png","sha1":"c"}}"#.into(),
                vec![],
            ), // inline base64
        ])
        .await;
        let _guard = BaseOverrideGuard::install(&base);
        let http = reqwest::Client::new();
        let pkg = json!("com.example.app");

        let dir = std::env::temp_dir().join(format!(
            "play-upload-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("uploads")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        let inside = dir.join("uploads").join("app.aab");
        std::fs::write(&inside, b"AAB-BYTES").unwrap();
        let outside = dir.join("outside").join("other.aab");
        std::fs::write(&outside, b"OTHER").unwrap();
        let upload_args = vec![
            ("packageName", pkg.clone()),
            ("editId", json!("7")),
            ("filePath", json!(inside.display().to_string())),
        ];

        // A root the file is not under: refused before the network.
        let mut rt = Runtime::new(google_creds());
        rt.upload_roots = vec![dir.join("elsewhere")];
        let refused = call_get(
            &http,
            &rt,
            &tool("edits_bundles_upload"),
            upload_args.clone(),
        )
        .await;
        let reason = refused.text.unwrap_err();
        assert!(reason.contains("PATH_NOT_ALLOWED"), "{reason}");
        // `..` that escapes the root is refused too (canonicalized before the check).
        let mut escaping = upload_args.clone();
        escaping[2].1 = json!(
            dir.join("uploads")
                .join("..")
                .join("outside")
                .join("other.aab")
                .display()
                .to_string()
        );
        let dotdot = call_get(&http, &rt, &tool("edits_bundles_upload"), escaping).await;
        assert!(dotdot.text.unwrap_err().contains("PATH_NOT_ALLOWED"));
        assert!(
            seen.lock().unwrap().is_empty(),
            "refused uploads never reach the network"
        );

        // Inside the root: media protocol for a small file, Google's body passthrough.
        rt.upload_roots = vec![dir.clone()];
        let ok = call_get(
            &http,
            &rt,
            &tool("edits_bundles_upload"),
            upload_args.clone(),
        )
        .await;
        let text = ok.text.unwrap();
        assert!(
            text.contains("101") && text.contains("\"sha256\""),
            "{text}"
        );
        let sent = seen.lock().unwrap()[0].clone();
        assert!(sent.starts_with("POST /upload/androidpublisher/v3/applications/com.example.app/edits/7/bundles?uploadType=media "), "{sent}");
        assert!(
            sent.to_ascii_lowercase()
                .contains("content-type: application/octet-stream"),
            "{sent}"
        );
        assert!(sent.ends_with("AAB-BYTES"));

        // Resumable: initiate, then PUT the bytes to the returned session URL.
        let mut resumable = upload_args.clone();
        resumable.push(("_uploadType", json!("resumable")));
        let resumed = call_get(&http, &rt, &tool("edits_bundles_upload"), resumable).await;
        let resumed_text = resumed.text.unwrap();
        assert!(resumed_text.contains("102"), "{resumed_text}");
        let requests = seen.lock().unwrap().clone();
        assert!(requests[1].starts_with("POST /upload/androidpublisher/v3/applications/com.example.app/edits/7/bundles?uploadType=resumable "));
        assert!(
            requests[1]
                .to_ascii_lowercase()
                .contains("x-upload-content-length: 9"),
            "{}",
            requests[1]
        );
        assert!(
            requests[2].starts_with("PUT /resumable/session-1 "),
            "{}",
            requests[2]
        );
        assert!(requests[2].ends_with("AAB-BYTES"));

        // Inline base64 (spec name `contentBase64`): media protocol, temp file removed afterwards.
        use base64::Engine;
        let inline = call_get(
            &http,
            &rt,
            &tool("edits_images_upload"),
            vec![
                ("packageName", pkg.clone()),
                ("editId", json!("7")),
                ("language", json!("en-US")),
                ("imageType", json!("phoneScreenshots")),
                (
                    "contentBase64",
                    json!(base64::engine::general_purpose::STANDARD.encode(b"PNGBYTES")),
                ),
                ("_uploadType", json!("media")),
            ],
        )
        .await;
        let inline_text = inline.text.unwrap();
        assert!(inline_text.contains("img-1"), "{inline_text}");
        let sent = seen.lock().unwrap().last().unwrap().clone();
        assert!(sent.contains("/edits/7/listings/"), "{sent}");
        assert!(sent.ends_with("PNGBYTES"));
        let leftovers: Vec<_> = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("play-mcp-upload-{}-", std::process::id()))
            })
            .collect();
        assert!(leftovers.is_empty(), "temp upload files are removed");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
