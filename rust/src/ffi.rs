//! ffi.rs — the C ABI consumed by the Swift app.
//!
//! Every function takes/returns JSON as UTF-8 C strings. Returned strings
//! must be released with [`asc_free`]. Functions that may block (network,
//! server start/stop) should be called off the Swift main thread. Panics are
//! caught and reported as `{"ok":false,"error":...}` so nothing unwinds
//! across the FFI boundary.
//!
//! Header: include/appstore_connect_mcp.h

use crate::mcp::{Mcp, SERVER_VERSION};
use crate::mobile::{MobileConfig, MobileState};
use crate::telemetry::{EventBuilder, Source, Telemetry};
use crate::types::Credentials;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::net::SocketAddr;
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::oneshot;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static TELEMETRY: OnceLock<Arc<Telemetry>> = OnceLock::new();
static MCP: std::sync::RwLock<Option<Arc<Mcp>>> = std::sync::RwLock::new(None);
static STATE: OnceLock<Arc<MobileState>> = OnceLock::new();
static RUNNING: Mutex<Option<RunningServer>> = Mutex::new(None);

struct RunningServer {
    port: u16,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("asc-hub")
            .build()
            .expect("tokio runtime")
    })
}

fn telemetry() -> &'static Arc<Telemetry> {
    TELEMETRY.get_or_init(|| Arc::new(Telemetry::new()))
}

/// The server of the current provider. `asc_server_start` switches it; the
/// hub apps call `asc_server_state` to learn which store is served.
fn mcp() -> Arc<Mcp> {
    if let Some(m) = MCP.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return m.clone();
    }
    let fresh = Arc::new(Mcp::new_mobile_for(
        crate::provider::APP_STORE_CONNECT,
        telemetry().clone(),
    ));
    let _ = MCP
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .replace(fresh.clone());
    fresh
}

/// `google-play` selects the Play store, `microsoft-store` the Store server;
/// anything else (including absent) is App Store Connect.
fn provider_of(name: Option<&str>) -> &'static str {
    match name {
        Some(crate::provider::GOOGLE_PLAY) => crate::provider::GOOGLE_PLAY,
        Some(crate::provider::MICROSOFT_STORE) => crate::provider::MICROSOFT_STORE,
        _ => crate::provider::APP_STORE_CONNECT,
    }
}

/// Switch both the standalone server (`mcp()`) and the mobile state to `provider`.
fn set_provider(provider: &str) {
    let current = mcp();
    if current.provider == provider {
        return;
    }
    let fresh = Arc::new(Mcp::new_mobile_for(provider, telemetry().clone()));
    fresh.set_demo(current.is_demo());
    let _ = MCP
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .replace(fresh);
    state().set_provider(provider);
}

fn state() -> &'static Arc<MobileState> {
    STATE.get_or_init(|| {
        MobileState::new(
            mcp().clone(),
            telemetry().clone(),
            MobileConfig {
                device_name: "ASC Hub".into(),
                device_id: uuid::Uuid::new_v4().to_string(),
                pairing_mode: "ask".into(),
                session_idle_ms: 30 * 60_000,
            },
        )
    })
}

// ----- string helpers -------------------------------------------------------

fn to_c(s: String) -> *mut c_char {
    CString::new(s)
        .map(|c| c.into_raw())
        .unwrap_or(ptr::null_mut())
}

/// Copy a C string argument (NULL → empty). Validity of the pointer is the
/// caller's contract (Swift passes `CString`/string literals).
fn c_str(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

type FfiResult = Result<Value, String>;

fn guarded(f: impl FnOnce() -> FfiResult) -> *mut c_char {
    let out = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => json!({ "ok": false, "error": e }),
        Err(_) => json!({ "ok": false, "error": "internal error (panic)" }),
    };
    to_c(out.to_string())
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}"))
}

/// Run a future on the core runtime from any thread (including a Swift GCD
/// thread) and wait for it. Unlike `Runtime::block_on` this is safe to call
/// from inside another runtime's worker thread.
fn block_on_core<T: Send + 'static>(
    fut: impl std::future::Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    runtime().spawn(async move {
        let _ = tx.send(fut.await);
    });
    rx.recv_timeout(Duration::from_secs(90))
        .map_err(|_| "core did not respond in time".to_string())
}

fn ok(mut v: Value) -> FfiResult {
    if let Value::Object(ref mut o) = v {
        o.entry("ok").or_insert(json!(true));
    }
    Ok(v)
}

// ----- server lifecycle -----------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartConfig {
    #[serde(default = "default_host")]
    host: String,
    #[serde(default = "default_port")]
    port: u16,
    /// If `port` is busy (another ASC Hub instance, another app), try the
    /// next `port_range - 1` ports before giving up.
    #[serde(default = "default_port_range")]
    port_range: u16,
    /// Which store this server serves: `appstore-connect` (default) or `google-play`.
    #[serde(default)]
    provider: Option<String>,
    #[serde(flatten)]
    mobile: MobileConfig,
    /// Where trusted clients are persisted (Application Support/trusted.json).
    #[serde(default)]
    state_path: Option<String>,
}

fn default_host() -> String {
    "0.0.0.0".into()
}
fn default_port() -> u16 {
    47470
}
fn default_port_range() -> u16 {
    10
}

/// Start (or restart) the LAN server. Returns the bound port.
#[unsafe(no_mangle)]
pub extern "C" fn asc_server_start(config_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let cfg: StartConfig = parse(&c_str(config_json))?;
        stop_running()?;
        set_provider(provider_of(cfg.provider.as_deref()));
        let (host, first_port, port_range) = (cfg.host.clone(), cfg.port, cfg.port_range);
        let listener = block_on_core(async move {
            let mut last_err: Option<std::io::Error> = None;
            for p in first_port..=first_port.saturating_add(port_range.saturating_sub(1)) {
                match tokio::net::TcpListener::bind((host.as_str(), p)).await {
                    Ok(l) => return Ok(l),
                    Err(e) => {
                        let in_use = e.kind() == std::io::ErrorKind::AddrInUse;
                        last_err = Some(e);
                        if !in_use {
                            break;
                        }
                    }
                }
            }
            Err(last_err.unwrap_or_else(|| std::io::Error::other("no port available")))
        })?
        .map_err(|e| {
            format!(
                "cannot bind {}:{}..{}: {e}",
                cfg.host,
                cfg.port,
                cfg.port + cfg.port_range
            )
        })?;
        let addr: SocketAddr = listener
            .local_addr()
            .map_err(|e| format!("local addr: {e}"))?;
        let st = state();
        st.set_config(cfg.mobile.clone());
        st.set_state_path(cfg.state_path.as_ref().map(std::path::PathBuf::from));
        let (tx, rx) = oneshot::channel::<()>();
        let s = st.clone();
        let task = runtime().spawn(async move {
            let _ = crate::mobile::serve(s, listener, async {
                let _ = rx.await;
            })
            .await;
        });
        *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(RunningServer {
            port: addr.port(),
            shutdown: Some(tx),
            task: Some(task),
        });
        telemetry().record(EventBuilder::system(&format!(
            "Server started on port {}",
            addr.port()
        )));
        ok(json!({
            "port": addr.port(),
            "host": cfg.host,
            "provider": st.mcp().provider,
            "info": st.info(),
        }))
    })
}

/// Stop the server (idempotent).
#[unsafe(no_mangle)]
pub extern "C" fn asc_server_stop() -> *mut c_char {
    guarded(|| {
        stop_running()?;
        ok(json!({ "running": false }))
    })
}

fn stop_running() -> Result<(), String> {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(mut r) = running {
        if let Some(tx) = r.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = r.task.take() {
            let _ = block_on_core(async {
                let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
            });
        }
        state().on_server_stopped();
        telemetry().record(EventBuilder::system("Server stopped"));
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_server_state() -> *mut c_char {
    guarded(|| {
        let running = RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|r| r.port);
        let mut v = state().server_state();
        if let Value::Object(ref mut o) = v {
            o.insert("running".into(), json!(running.is_some()));
            o.insert("port".into(), json!(running));
            o.insert("coreVersion".into(), json!(SERVER_VERSION));
        }
        ok(v)
    })
}

// ----- credentials ------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialsInput {
    /// `google-play` installs a service-account key; absent/other = App Store Connect.
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    issuer_id: Option<String>,
    #[serde(default)]
    key_id: Option<String>,
    /// PEM or raw .p8 file content (App Store Connect).
    #[serde(default)]
    p8: Option<String>,
    /// Service-account JSON text (Google Play).
    #[serde(default)]
    service_account_json: Option<String>,
    /// Path to a service-account JSON file (Google Play).
    #[serde(default)]
    service_account_file: Option<String>,
    /// Azure AD tenant id / client id / client secret (Microsoft Store).
    #[serde(default)]
    tenant_id: Option<String>,
    #[serde(default)]
    client_id: Option<String>,
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default = "default_true")]
    remember: bool,
}

fn default_true() -> bool {
    true
}

/// Install credentials and verify them against Apple (GET /v1/apps?limit=1).
#[unsafe(no_mangle)]
pub extern "C" fn asc_set_credentials(config_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let input: CredentialsInput = parse(&c_str(config_json))?;
        let provider = provider_of(input.provider.as_deref());
        if provider == crate::provider::GOOGLE_PLAY {
            let text = match (&input.service_account_json, &input.service_account_file) {
                (Some(json), _) => json.clone(),
                (None, Some(path)) => {
                    std::fs::read_to_string(crate::gplay::auth::shellexpand(path))
                        .map_err(|e| format!("cannot read service-account file {path}: {e}"))?
                }
                (None, None) => {
                    return Err(
                        "google-play credentials need serviceAccountJson or serviceAccountFile"
                            .into(),
                    );
                }
            };
            let sa =
                crate::gplay::auth::ServiceAccount::from_json(&text).map_err(|e| format!("{e}"))?;
            let creds = crate::gplay::auth::GoogleCredentials {
                service_account: Some(sa),
                ..Default::default()
            };
            let check = block_on_core(state().install_google_credentials(creds, input.remember))??;
            telemetry().record(EventBuilder::system(&format!(
                "Google Play credentials installed · verified · {} app(s)",
                check.apps.len()
            )));
            // The Reporting API entries are passed through raw ({name, title, ...});
            // the Swift onboarding derives the package from `packageName` or `name`.
            return ok(json!({
                "provider": "google-play",
                "apps": check.apps.len(),
                "appsList": check.apps,
                "scopes": check.scopes,
                "warnings": check.warnings,
            }));
        }
        if provider == crate::provider::MICROSOFT_STORE {
            let creds = crate::msstore::MsCredentials {
                tenant_id: input.tenant_id.clone().unwrap_or_default(),
                client_id: input.client_id.clone().unwrap_or_default(),
                client_secret: input.client_secret.clone().unwrap_or_default(),
                access_token: None,
            };
            let check =
                block_on_core(state().install_microsoft_credentials(creds, input.remember))??;
            telemetry().record(EventBuilder::system(&format!(
                "Microsoft Store credentials installed · verified · {} app(s)",
                check.apps.len()
            )));
            return ok(json!({
                "provider": "microsoft-store",
                "apps": check.apps.len(),
                "appsList": check.apps,
            }));
        }
        let issuer_id = input.issuer_id.ok_or("issuerId is required")?;
        let key_id = input.key_id.ok_or("keyId is required")?;
        let p8 = input.p8.ok_or("p8 is required")?;
        let creds = Credentials {
            issuer_id: issuer_id.trim().to_string(),
            key_id: key_id.trim().to_string(),
            private_key: crate::auth::parse_private_key(&p8),
        };
        let apps = block_on_core(state().install_credentials(creds, input.remember))??;
        telemetry().record(EventBuilder::system(&format!(
            "Credentials installed · verified · {apps} apps"
        )));
        ok(json!({ "apps": apps }))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_clear_credentials() -> *mut c_char {
    guarded(|| {
        state().forget_credentials();
        telemetry().record(EventBuilder::system("Credentials forgotten"));
        ok(json!({}))
    })
}

/// Credentials captured during pairing, handed to Swift exactly once so it
/// can store them in the Keychain. Rust never persists the key itself.
#[unsafe(no_mangle)]
pub extern "C" fn asc_take_credentials() -> *mut c_char {
    guarded(|| {
        let handoff = state().take_handoff();
        if let Some(h) = &handoff {
            telemetry().record(EventBuilder::system(&format!(
                "Key {} handed to Keychain storage",
                h.key_id
            )));
        }
        ok(json!({ "credentials": handoff }))
    })
}

// ----- telemetry --------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn asc_take_events() -> *mut c_char {
    guarded(|| {
        let events = telemetry().drain();
        let events = serde_json::to_value(&events).unwrap_or(Value::Null);
        ok(json!({ "events": events }))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotOpts {
    #[serde(default = "default_bucket_ms")]
    bucket_ms: u64,
    #[serde(default = "default_bucket_count")]
    bucket_count: usize,
}

fn default_bucket_ms() -> u64 {
    3_600_000
}
fn default_bucket_count() -> usize {
    24
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_telemetry_snapshot(opts_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let opts: SnapshotOpts = if opts_json.is_null() {
            SnapshotOpts {
                bucket_ms: default_bucket_ms(),
                bucket_count: default_bucket_count(),
            }
        } else {
            parse(&c_str(opts_json))?
        };
        let (stats, recent) = telemetry().snapshot(opts.bucket_ms, opts.bucket_count);
        let recent: Vec<Value> = recent
            .into_iter()
            .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
            .collect();
        let stats = serde_json::to_value(stats).map_err(|e| e.to_string())?;
        ok(json!({ "stats": stats, "recent": recent }))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_clear_events() -> *mut c_char {
    guarded(|| {
        telemetry().clear();
        ok(json!({}))
    })
}

// ----- pairing approvals / clients --------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn asc_pending_approvals() -> *mut c_char {
    guarded(|| {
        let list: Vec<Value> = state()
            .pending_approvals()
            .into_iter()
            .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            .collect();
        ok(json!({ "approvals": list }))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApprovalDecision {
    id: String,
    approve: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_resolve_approval(decision_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let d: ApprovalDecision = parse(&c_str(decision_json))?;
        if state().resolve_approval(&d.id, d.approve) {
            ok(json!({}))
        } else {
            Err("approval is no longer pending".into())
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdOnly {
    id: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_revoke_client(id_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let d: IdOnly = parse(&c_str(id_json))?;
        if state().revoke_device(&d.id) {
            telemetry().record(EventBuilder::system("Trusted client revoked"));
            ok(json!({}))
        } else {
            Err("unknown client".into())
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairingMode {
    mode: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_set_pairing_mode(mode_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let m: PairingMode = parse(&c_str(mode_json))?;
        if m.mode != "ask" && m.mode != "off" {
            return Err("mode must be 'ask' or 'off'".into());
        }
        state().set_pairing_mode(&m.mode);
        ok(json!({}))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoFlag {
    enabled: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_set_demo(flag_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let f: DemoFlag = parse(&c_str(flag_json))?;
        mcp().set_demo(f.enabled);
        if let Some(g) = GPLAY.get() {
            g.set_demo(f.enabled);
        }
        telemetry().record(EventBuilder::system(if f.enabled {
            "Demo mode on — calls are answered from fixtures"
        } else {
            "Demo mode off"
        }));
        ok(json!({ "demo": f.enabled }))
    })
}

// ----- reference: search / operations / recipes -------------------------------

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SearchInput {
    query: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    method: Option<String>,
}

fn default_limit() -> usize {
    30
}

fn op_summary(t: &crate::data::ToolDef) -> Value {
    json!({
        "name": t.name,
        "summary": t.summary,
        "method": t.method,
        "path": t.path,
        "category": t.category,
        "hasBody": t.has_body,
        "requiredQuery": t.query_params.iter().filter(|p| p.required).map(|p| p.name.clone()).collect::<Vec<_>>(),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_search(input_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let input: SearchInput = if input_json.is_null() {
            SearchInput::default()
        } else {
            parse(&c_str(input_json))?
        };
        let m = mcp();
        let matches = m.search.search(
            &input.query,
            input.category.as_deref(),
            input.method.as_deref(),
        );
        let total = matches.len();
        let results: Vec<Value> = matches.iter().take(input.limit).map(op_summary).collect();
        let related = m.search.related_recipes(&input.query);
        let related: Vec<Value> = related
            .iter()
            .filter_map(|id| m.knowledge.recipes.iter().find(|r| &r.id == id))
            .map(|r| json!({ "id": r.id, "title": r.title, "description": r.description }))
            .collect();
        ok(json!({ "total": total, "results": results, "recipes": related }))
    })
}

fn recipes_using(m: &Mcp, op_id: &str) -> Vec<Value> {
    m.knowledge
        .recipes
        .iter()
        .filter(|r| r.steps.iter().any(|s| s.contains(op_id)))
        .map(|r| json!({ "id": r.id, "title": r.title, "description": r.description }))
        .collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_get_operation(id_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let d: IdOnly = parse(&c_str(id_json))?;
        let m = mcp();
        let tool = m
            .data
            .tools
            .iter()
            .find(|t| t.name == d.id)
            .ok_or_else(|| format!("unknown operation: {}", d.id))?;
        let mut details = crate::tools::tool_details(tool, &m.data);
        if let Value::Object(o) = &mut details {
            o.insert(
                "recipes".into(),
                Value::Array(recipes_using(m.as_ref(), &d.id)),
            );
            o.insert("example".into(), crate::tools::build_example(tool, &m.data));
        }
        ok(details)
    })
}

fn recipe_summary(r: &crate::knowledge::Recipe) -> Value {
    let args: Vec<Value> = r
        .args
        .iter()
        .map(|a| json!({ "name": a.name, "description": a.description, "required": a.required }))
        .collect();
    json!({
        "id": r.id,
        "title": r.title,
        "description": r.description,
        "args": args,
        "stepCount": r.steps.len(),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_list_recipes() -> *mut c_char {
    guarded(|| {
        let m = mcp();
        let list: Vec<Value> = m.knowledge.recipes.iter().map(recipe_summary).collect();
        ok(json!({ "recipes": list }))
    })
}

/// Size of the served catalog, for the Reference screen's copy (follows the active
/// provider): `{ "operations": n, "recipes": m }`.
#[unsafe(no_mangle)]
pub extern "C" fn asc_catalog_stats() -> *mut c_char {
    guarded(|| {
        let m = mcp();
        ok(json!({ "operations": m.data.tools.len(), "recipes": m.knowledge.recipes.len() }))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecipeInput {
    id: String,
    #[serde(default)]
    #[serde(rename = "args")]
    args: HashMap<String, String>,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_get_recipe(input_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let input: RecipeInput = parse(&c_str(input_json))?;
        let m = mcp();
        let r = m
            .knowledge
            .recipes
            .iter()
            .find(|r| r.id == input.id)
            .ok_or_else(|| format!("unknown recipe: {}", input.id))?;
        let ops: Vec<String> = m
            .data
            .tools
            .iter()
            .filter(|t| r.steps.iter().any(|s| s.contains(&t.name)))
            .map(|t| t.name.clone())
            .collect();
        let rendered = crate::knowledge::render_recipe(r, &input.args);
        ok(json!({
            "recipe": recipe_summary(r),
            "steps": r.steps,
            "pitfalls": r.pitfalls,
            "operations": ops,
            "rendered": rendered,
        }))
    })
}

// ----- code generation (Reference → copy/share real code) ---------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodegenInput {
    lang: String,
    /// Operation id or recipe id (recipes win if both match).
    id: String,
    #[serde(default)]
    #[serde(rename = "args")]
    args: HashMap<String, String>,
    /// Real ids to substitute, e.g. {"id": "1600000001"}.
    #[serde(default)]
    ids: HashMap<String, String>,
    /// Extra query bindings to force, e.g. {"filter[app]": "…"}.
    #[serde(default)]
    query: HashMap<String, String>,
    #[serde(default)]
    helper: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_codegen(input_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let input: CodegenInput = parse(&c_str(input_json))?;
        let lang = crate::codegen::Lang::parse(&input.lang)
            .ok_or_else(|| format!("unsupported language: {}", input.lang))?;
        let m = mcp();
        let opts = crate::codegen::CodegenOptions {
            ids: input.ids.into_iter().collect(),
            helper: input.helper,
            args: input.args.into_iter().collect(),
            query: input.query.into_iter().collect(),
        };
        let out = if let Some(r) = m.knowledge.recipes.iter().find(|r| r.id == input.id) {
            crate::codegen::generate(lang, &m.data, &opts, crate::codegen::Target::Recipe(r))
        } else if let Some(t) = m.data.tools.iter().find(|t| t.name == input.id) {
            crate::codegen::generate(lang, &m.data, &opts, crate::codegen::Target::Operation(t))
        } else {
            return Err(format!("unknown operation or recipe: {}", input.id));
        };
        ok(json!({
            "code": out.code,
            "helper": out.helper,
            "helperName": out.helper_name,
            "ext": lang.file_ext(),
        }))
    })
}

/// Suggest next steps for one app (demo-aware; a few reads, no writes).
#[unsafe(no_mangle)]
pub extern "C" fn asc_suggest(id_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let d: IdOnly = parse(&c_str(id_json))?;
        let app_id = d.id.clone();
        let (state, list) =
            block_on_core(async move { crate::suggest::suggest(&mcp(), &app_id).await })??;
        let state = serde_json::to_value(state).map_err(|e| e.to_string())?;
        let list = serde_json::to_value(list).map_err(|e| e.to_string())?;
        ok(json!({ "state": state, "suggestions": list }))
    })
}

/// The Google Play Mcp for the Hub (R-FLOW-3): credentials from the same env as
/// `play-mcp`, demo flag mirrors the App Store server's.
static GPLAY: OnceLock<Arc<Mcp>> = OnceLock::new();

fn gplay_mcp() -> &'static Arc<Mcp> {
    GPLAY.get_or_init(|| {
        let creds = crate::gplay::auth::GoogleCredentials::from_env().unwrap_or_default();
        let m = Arc::new(Mcp::new_google(creds, false));
        m.set_demo(mcp().is_demo());
        m
    })
}

/// "Next steps" for one Google Play package (design 5.11): reads only, demo-aware.
/// In: `{ "id": "com.example.app" }`; out: `{ "state": {...}, "suggestions": [...] }`.
#[unsafe(no_mangle)]
pub extern "C" fn asc_gplay_next_steps(id_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let d: IdOnly = parse(&c_str(id_json))?;
        let package = d.id.clone();
        let (state, list) = block_on_core(async move {
            crate::gplay::next_steps::suggest(gplay_mcp(), &package).await
        })??;
        let state = serde_json::to_value(state).map_err(|e| e.to_string())?;
        let list = serde_json::to_value(list).map_err(|e| e.to_string())?;
        ok(json!({ "state": state, "suggestions": list }))
    })
}

/// The account's apps (id, name, bundleId) — for pickers and "insert my ids".
#[unsafe(no_mangle)]
pub extern "C" fn asc_list_apps() -> *mut c_char {
    guarded(|| {
        // The Play API has no "list my packages" call; the Hub asks for the package name
        // instead (R-IOS-2). Demo mode is the exception: the fixtures' packages are listed
        // so Today can show next steps before any onboarding (R-DEMO-1).
        if mcp().provider == crate::provider::GOOGLE_PLAY {
            if !mcp().is_demo() {
                return ok(json!({ "apps": [], "provider": "google-play" }));
            }
            let v = block_on_core(async move {
                gplay_mcp()
                    .query_gplay("playdeveloperreporting_apps_search", json!({}))
                    .await
            })??;
            let apps: Vec<Value> = v["apps"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            let pkg = x["packageName"].as_str()?;
                            Some(json!({
                                "id": pkg,
                                "name": x["displayName"].as_str().unwrap_or(pkg),
                                "bundleId": pkg,
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();
            return ok(json!({ "apps": apps, "provider": "google-play" }));
        }
        // Microsoft Store: `applications_list` answers in live and demo mode, so the
        // Hub always has the account's apps (id, primaryName, packageFamilyName).
        if mcp().provider == crate::provider::MICROSOFT_STORE {
            let v = block_on_core(async move {
                mcp().query_msstore("applications_list", json!({})).await
            })??;
            let apps: Vec<Value> = v["value"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            let id = x["id"].as_str()?;
                            Some(json!({
                                "id": id,
                                "name": x["primaryName"].as_str().unwrap_or(id),
                                "bundleId": x["packageFamilyName"].as_str().unwrap_or(id),
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();
            return ok(json!({ "apps": apps, "provider": "microsoft-store" }));
        }
        let v = block_on_core(async move {
            mcp()
                .query_operation(
                    "apps_getCollection",
                    json!({ "limit": 200, "fields[apps]": "name,bundleId" }),
                )
                .await
        })??;
        let apps: Vec<Value> = v["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| {
                        json!({
                            "id": x["id"],
                            "name": x["attributes"]["name"],
                            "bundleId": x["attributes"]["bundleId"],
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        ok(json!({ "apps": apps }))
    })
}

// ----- execute from the phone ("Try it") ----------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CallInput {
    id: String,
    #[serde(default)]
    arguments: Value,
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_call_operation(input_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let input: CallInput = parse(&c_str(input_json))?;
        let msg = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "call_api", "arguments": { "name": input.id, "arguments": input.arguments } }
        });
        let response =
            block_on_core(
                async move { mcp().handle_message_from(&msg, Some(&Source::you())).await },
            )?;
        let Some(response) = response else {
            return Err("no response".into());
        };
        if let Some(err) = response.get("error") {
            return Err(err["message"].as_str().unwrap_or("error").to_string());
        }
        let content = &response["result"]["content"][0]["text"];
        let is_error = response["result"]["isError"].as_bool().unwrap_or(false);
        let text = content.as_str().unwrap_or("").to_string();
        // The matching telemetry event carries the status/duration. Read it without
        // draining: Swift's Activity feed polls asc_take_events for the same event.
        let last = telemetry().latest_tool_call();
        ok(json!({
            "isError": is_error,
            "text": text,
            "event": last
                .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
        }))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn asc_version() -> *mut c_char {
    to_c(json!({ "version": SERVER_VERSION, "abi": 1 }).to_string())
}

/// Free a string returned by any `asc_*` function.
///
/// `s` must be a pointer returned by this module and not used afterwards;
/// the signature stays non-`unsafe` because it is called from Swift/C code.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn asc_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: contract above (pointer from `to_c`, freed once).
        unsafe { drop(CString::from_raw(s)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn take(p: *mut c_char) -> Value {
        assert!(!p.is_null(), "FFI returned NULL");
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        // SAFETY: pointer came from `to_c` above and is freed exactly once.
        asc_free(p);
        serde_json::from_str(&s).expect("valid JSON")
    }

    /// Design 6.1: `provider` on `asc_server_start` serves the other store;
    /// the catalog, state and credential shape follow it (no network here).
    #[tokio::test]
    async fn provider_field_switches_catalog_and_credentials_shape() {
        let _g = LOCK.lock().await;
        let started = take(asc_server_start(to_c(
            json!({ "port": 0, "provider": "google-play", "deviceName": "Play Hub", "deviceId": "dev-play-test", "pairingMode": "ask" }).to_string(),
        )));
        assert_eq!(started["provider"], json!("google-play"), "{started}");
        assert_eq!(
            started["info"]["provider"],
            json!("google-play"),
            "{started}"
        );
        let state = take(asc_server_state());
        assert_eq!(state["provider"], json!("google-play"), "{state}");

        // The Google catalog is served and the Apple one is not.
        let found = take(asc_search(to_c(
            json!({ "query": "edits tracks" }).to_string(),
        )));
        assert!(found.to_string().contains("edits_tracks"), "{found}");
        assert!(!found.to_string().contains("apps_getCollection"), "{found}");
        let apps = take(asc_list_apps());
        assert_eq!(apps["provider"], json!("google-play"), "{apps}");

        // Google credentials: a malformed key is a validation error, not a crash.
        let err = take(asc_set_credentials(to_c(
            json!({ "provider": "google-play", "serviceAccountJson": "{\"client_email\": \"x@y.iam.gserviceaccount.com\"}" })
                .to_string(),
        )));
        assert_eq!(err["ok"], json!(false), "{err}");
        let missing = take(asc_set_credentials(to_c(
            json!({ "provider": "google-play" }).to_string(),
        )));
        assert!(
            missing.to_string().contains("serviceAccountJson"),
            "{missing}"
        );

        // Back to App Store Connect: the Apple catalog is served again.
        let back = take(asc_server_start(to_c(
            json!({ "port": 0, "provider": "appstore-connect", "deviceName": "Test", "deviceId": "dev-test", "pairingMode": "ask" }).to_string(),
        )));
        assert_eq!(back["provider"], json!("appstore-connect"), "{back}");
        let found = take(asc_search(to_c(
            json!({ "query": "list apps" }).to_string(),
        )));
        assert!(found.to_string().contains("apps_getCollection"), "{found}");
        let _ = take(asc_server_stop());
    }

    /// MS Store Hub: `provider: "microsoft-store"` serves the Store catalog, lists
    /// the account's apps (demo: fixtures) and validates Azure AD credentials (no network).
    #[tokio::test]
    async fn microsoft_provider_serves_its_catalog_and_apps() {
        let _g = LOCK.lock().await;
        let started = take(asc_server_start(to_c(
            json!({ "port": 0, "provider": "microsoft-store", "deviceName": "MS Hub", "deviceId": "dev-ms-test", "pairingMode": "ask" }).to_string(),
        )));
        assert_eq!(started["provider"], json!("microsoft-store"), "{started}");
        let state = take(asc_server_state());
        assert_eq!(state["provider"], json!("microsoft-store"), "{state}");

        let found = take(asc_search(to_c(
            json!({ "query": "application submission" }).to_string(),
        )));
        let results = found["results"].as_array().expect("results");
        assert!(!results.is_empty(), "{found}");
        // Every hit is a Store operation (category `<api>.<group>`), none is Apple's or Google's.
        assert!(
            results.iter().all(|r| r["category"]
                .as_str()
                .is_some_and(|c| c.starts_with("submission."))),
            "{found}"
        );
        assert!(
            found
                .to_string()
                .contains("applications_submissions_create"),
            "{found}"
        );
        assert_eq!(found["total"], json!(32), "{found}");
        let stats = take(asc_catalog_stats());
        assert_eq!(stats["operations"], json!(32), "{stats}");
        assert_eq!(stats["recipes"], json!(6), "{stats}");

        // Without credentials the list is refused; demo mode answers from the fixtures.
        let refused = take(asc_list_apps());
        assert_eq!(refused["ok"], json!(false), "{refused}");
        let demo = take(asc_set_demo(to_c(json!({ "enabled": true }).to_string())));
        assert_eq!(demo["ok"], json!(true), "{demo}");
        let apps = take(asc_list_apps());
        assert_eq!(apps["provider"], json!("microsoft-store"), "{apps}");
        let list = apps["apps"].as_array().expect("apps");
        assert!(!list.is_empty(), "{apps}");
        assert!(
            list.iter()
                .all(|a| a["id"].as_str().is_some_and(|s| !s.is_empty())
                    && a["name"].as_str().is_some_and(|s| !s.is_empty())),
            "{apps}"
        );

        // Azure AD credentials: an incomplete triple is a validation error, not a crash.
        let missing = take(asc_set_credentials(to_c(
            json!({ "provider": "microsoft-store", "tenantId": "t" }).to_string(),
        )));
        assert_eq!(missing["ok"], json!(false), "{missing}");
        assert!(
            missing.to_string().contains("MICROSOFT_STORE_CLIENT_ID"),
            "{missing}"
        );

        let _ = take(asc_set_demo(to_c(json!({ "enabled": false }).to_string())));
        // Back to App Store Connect for the other tests.
        let back = take(asc_server_start(to_c(
            json!({ "port": 0, "provider": "appstore-connect", "deviceName": "Test", "deviceId": "dev-test", "pairingMode": "ask" }).to_string(),
        )));
        assert_eq!(back["provider"], json!("appstore-connect"), "{back}");
        let _ = take(asc_server_stop());
    }

    #[tokio::test]
    async fn codegen_suggest_and_apps_work_in_demo_mode() {
        let _g = LOCK.lock().await;
        // Another test may have left the server on the Google Play provider.
        let _ = take(asc_server_start(to_c(
            json!({ "port": 0, "provider": "appstore-connect", "deviceName": "Test", "deviceId": "dev-test", "pairingMode": "ask" }).to_string(),
        )));
        assert_eq!(
            take(asc_set_demo(to_c(json!({ "enabled": true }).to_string())))["demo"],
            json!(true)
        );

        let cg = take(asc_codegen(to_c(
            json!({ "lang": "swift", "id": "bundleIds_createInstance", "helper": true })
                .to_string(),
        )));
        assert_eq!(cg["ok"], json!(true), "{cg}");
        let code = cg["code"].as_str().unwrap();
        assert!(
            code.contains("try await ASC.shared.post(\"/v1/bundleIds\", body: body)"),
            "{code}"
        );
        assert!(
            cg["helper"]
                .as_str()
                .unwrap()
                .contains("public final class ASCClient")
        );
        assert_eq!(cg["helperName"], "ASCClient.swift");

        let recipe = take(asc_codegen(to_c(json!({ "lang": "typescript", "id": "find-latest-build", "args": { "app_id": "1600000001" } }).to_string())));
        assert!(
            recipe["code"].as_str().unwrap().contains("1600000001"),
            "{recipe}"
        );
        assert_eq!(
            take(asc_codegen(to_c(
                json!({ "lang": "cobol", "id": "x" }).to_string()
            )))["ok"],
            json!(false)
        );

        let sug = take(asc_suggest(to_c(json!({ "id": "1600000001" }).to_string())));
        assert_eq!(sug["ok"], json!(true), "{sug}");
        assert_eq!(sug["state"]["appName"], "Rocket Notes");
        let ids: Vec<&str> = sug["suggestions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["recipeId"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            [
                "find-latest-build",
                "replace-build-on-version",
                "update-store-listing",
                "create-iap"
            ]
        );

        let apps = take(asc_list_apps());
        assert_eq!(apps["apps"].as_array().unwrap().len(), 2);
        assert_eq!(apps["apps"][0]["name"], "Rocket Notes");
        assert_eq!(
            take(asc_set_demo(to_c(json!({ "enabled": false }).to_string())))["demo"],
            json!(false)
        );
    }

    #[test]
    fn version_and_bad_json_are_safe() {
        let v = take(asc_version());
        assert_eq!(v["abi"], 1);
        let bad = take(asc_server_start(to_c("not json".into())));
        assert_eq!(bad["ok"], json!(false));
        // even a NULL pointer must not crash
        let null = take(asc_get_operation(ptr::null()));
        assert_eq!(null["ok"], json!(false));
    }

    #[tokio::test]
    async fn server_lifecycle_and_search() {
        let _g = LOCK.lock().await;
        // Occupy a port (wildcard, like the real server binds) so the fallback
        // path (port + 1) is exercised.
        let blocker = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let busy = blocker.local_addr().unwrap().port();
        let started = take(asc_server_start(to_c(
            json!({ "port": busy, "portRange": 3, "deviceName": "Test", "deviceId": "dev-test", "pairingMode": "ask" }).to_string(),
        )));
        assert_eq!(started["ok"], json!(true), "{started}");
        let port = started["port"].as_u64().unwrap();
        assert!(
            port > busy as u64 && port <= busy as u64 + 2,
            "fallback picked {port} for busy {busy}"
        );
        drop(blocker);

        let st = take(asc_server_state());
        assert_eq!(st["running"], json!(true));
        assert_eq!(st["port"], port);

        // The server started through the FFI must actually answer requests.
        let info: Value = reqwest::get(format!("http://127.0.0.1:{port}/v1/info"))
            .await
            .expect("FFI-started server answers")
            .json()
            .await
            .unwrap();
        assert_eq!(info["name"], "ASC Hub");
        let unauthorized = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/mcp"))
            .body("{}")
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(unauthorized, 401);

        let search = take(asc_search(to_c(
            json!({ "query": "upload build", "limit": 3 }).to_string(),
        )));
        assert_eq!(search["ok"], json!(true));
        assert!(search["total"].as_u64().unwrap() > 0);
        assert!(search["results"].as_array().unwrap().len() <= 3);
        assert!(search["recipes"].as_array().is_some_and(|r| !r.is_empty()));

        let op = take(asc_get_operation(to_c(
            json!({ "id": "apps_getCollection" }).to_string(),
        )));
        assert_eq!(op["method"], "GET");
        assert_eq!(op["path"], "/v1/apps");

        let recipes = take(asc_list_recipes());
        assert!(recipes["recipes"].as_array().unwrap().len() >= 21);
        let recipe = take(asc_get_recipe(to_c(
            json!({ "id": "find-latest-build", "args": { "app_id": "123" } }).to_string(),
        )));
        assert!(recipe["rendered"].as_str().unwrap().contains("123"));

        let stopped = take(asc_server_stop());
        assert_eq!(stopped["ok"], json!(true));
        let st = take(asc_server_state());
        assert_eq!(st["running"], json!(false));
    }

    #[tokio::test]
    async fn gplay_next_steps_work_in_demo_mode() {
        let _g = LOCK.lock().await;
        take(asc_set_demo(to_c(json!({ "enabled": true }).to_string())));
        let out = take(asc_gplay_next_steps(to_c(
            json!({ "id": "dev.fixture.app" }).to_string(),
        )));
        assert_eq!(out["ok"], json!(true), "{out}");
        let titles: Vec<&str> = out["suggestions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["title"].as_str().unwrap())
            .collect();
        assert!(
            titles
                .iter()
                .any(|t| t.starts_with("Staged rollout at 20%")),
            "{titles:?}"
        );
        let suggestions = out["suggestions"].as_array().unwrap();
        assert!(
            suggestions
                .iter()
                .all(|s| s["recipeId"].as_str().unwrap().starts_with("gplay-")),
            "{suggestions:?}"
        );
        assert!(out["state"]["package"] == "dev.fixture.app");
        take(asc_set_demo(to_c(json!({ "enabled": false }).to_string())));
    }

    /// R-DEMO-1 on the Hub: in demo mode the Play packages of the fixtures are listed
    /// (same `{id, name, bundleId}` shape as the Apple list), so Today has next steps
    /// before any onboarding. Live mode still has no package list (R-IOS-2).
    #[tokio::test]
    async fn gplay_demo_lists_the_fixture_packages() {
        let _g = LOCK.lock().await;
        take(asc_set_demo(to_c(json!({ "enabled": true }).to_string())));
        take(asc_server_start(to_c(
            json!({ "port": 0, "provider": "google-play", "deviceName": "Play Hub", "deviceId": "dev-play-demo", "pairingMode": "ask" }).to_string(),
        )));
        let out = take(asc_list_apps());
        assert_eq!(out["ok"], json!(true), "{out}");
        assert_eq!(out["provider"], json!("google-play"), "{out}");
        let apps = out["apps"].as_array().unwrap();
        let ids: Vec<&str> = apps.iter().map(|a| a["id"].as_str().unwrap()).collect();
        assert!(ids.contains(&"dev.fixture.app"), "{ids:?}");
        assert!(
            apps.iter()
                .all(|a| a["bundleId"] == a["id"] && a["name"].is_string()),
            "{apps:?}"
        );
        let stats = take(asc_catalog_stats());
        assert!(
            stats["operations"].as_u64().unwrap() > 0 && stats["recipes"].as_u64().unwrap() > 0,
            "{stats}"
        );
        // The Reference "Try it" path (asc_call_operation → tools/call call_api) must be
        // answered from the fixtures in demo mode without any service-account key.
        let run = take(asc_call_operation(to_c(
            json!({ "id": "playdeveloperreporting_apps_search", "arguments": {} }).to_string(),
        )));
        assert_eq!(run["ok"], json!(true), "{run}");
        assert_eq!(run["isError"], json!(false), "{run}");
        assert!(
            run["text"].as_str().unwrap().contains("dev.fixture.app"),
            "{run}"
        );
        // ...and the same call must still reach the Activity feed (no draining of the ring).
        let events = take(asc_take_events());
        assert!(
            events["events"]
                .as_array()
                .is_some_and(|v| v.iter().any(|e| e["method"] == "tools/call")),
            "{events}"
        );
        let stopped = take(asc_server_stop());
        assert_eq!(stopped["ok"], json!(true));
        take(asc_set_demo(to_c(json!({ "enabled": false }).to_string())));
    }
}
