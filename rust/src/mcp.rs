//! mcp.rs - MCP protocol: JSON-RPC dispatch for the 4 tools + stdio loop.
//!
//! Mirrors src/server.ts. Protocol over stdio is newline-delimited JSON-RPC 2.0.

use crate::auth::TokenCache;
use crate::client::{self};
use crate::data::load_tools;
use crate::knowledge::{self, Knowledge, OpSearch};
use crate::telemetry::{EventBuilder, RequestInfo, ResponseInfo, Source, Telemetry};
use crate::tools;
use crate::types::Credentials;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub const SERVER_NAME: &str = "appstore-connect-mcp";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_RESPONSE_BYTES: usize = 25_000;

pub struct Mcp {
    pub data: crate::data::ToolsData,
    pub knowledge: Knowledge,
    /// Ranked, synonym-aware search over `data.tools` (see knowledge.rs).
    pub search: OpSearch,
    /// None until credentials are configured (mobile: until a client pairs).
    pub creds: RwLock<Option<Credentials>>,
    /// Present only on the `play-mcp` binary (Google Play provider).
    pub google: Option<std::sync::Arc<crate::gplay::http::Runtime>>,
    /// Present only on the `msstore-mcp` binary (Microsoft Store provider).
    pub microsoft: Option<std::sync::Arc<crate::msstore::http::Runtime>>,
    pub verbose: bool,
    pub tokens: TokenCache,
    pub http: reqwest::Client,
    /// Present only in the mobile app (feeds the Activity screen).
    pub telemetry: Option<Arc<Telemetry>>,
    /// Demo mode: `call_api` answers from fixtures instead of Apple.
    pub demo: AtomicBool,
    /// Which store this server serves (crate::provider::APP_STORE_CONNECT, GOOGLE_PLAY or MICROSOFT_STORE).
    pub provider: &'static str,
}
impl Mcp {
    pub fn new(creds: Credentials, verbose: bool) -> Self {
        Self::build(Some(creds), verbose, None, None, None)
    }

    /// Desktop helper: credentials up front, telemetry attached (ASC Hub Mac app).
    pub fn new_with_telemetry(
        creds: Credentials,
        verbose: bool,
        telemetry: Arc<Telemetry>,
    ) -> Self {
        Self::build(Some(creds), verbose, Some(telemetry), None, None)
    }

    /// Mobile: no credentials until pairing succeeds, telemetry attached.
    pub fn new_mobile(telemetry: Arc<Telemetry>) -> Self {
        Self::build(None, false, Some(telemetry), None, None)
    }

    /// `play-mcp`: the Google Play catalog with its own runtime (design 7.1).
    pub fn new_google(creds: crate::gplay::auth::GoogleCredentials, verbose: bool) -> Self {
        Self::new_google_with_telemetry(creds, verbose, None)
    }

    /// `play-mcp` with the activity log of the Play Console Hub attached.
    pub fn new_google_with_telemetry(
        creds: crate::gplay::auth::GoogleCredentials,
        verbose: bool,
        telemetry: Option<Arc<Telemetry>>,
    ) -> Self {
        Self::with_google_catalog(Self::build(
            None,
            verbose,
            telemetry,
            Some(std::sync::Arc::new(crate::gplay::http::Runtime::new(creds))),
            None,
        ))
    }

    /// `msstore-mcp`: the Microsoft Store catalog with its own runtime.
    pub fn new_microsoft(creds: crate::msstore::MsCredentials, verbose: bool) -> Self {
        Self::new_microsoft_with_telemetry(creds, verbose, None)
    }

    /// `msstore-mcp` with an activity log attached.
    pub fn new_microsoft_with_telemetry(
        creds: crate::msstore::MsCredentials,
        verbose: bool,
        telemetry: Option<Arc<Telemetry>>,
    ) -> Self {
        Self::with_microsoft_catalog(Self::build(
            None,
            verbose,
            telemetry,
            None,
            Some(std::sync::Arc::new(crate::msstore::http::Runtime::new(
                creds,
            ))),
        ))
    }

    /// Mobile server for any store: `google-play` / `microsoft-store` serve
    /// their catalogs with an (initially unconfigured) runtime; anything else
    /// is App Store Connect (design 6.1: the Hub picks the provider at `asc_server_start`).
    pub fn new_mobile_for(provider: &str, telemetry: Arc<Telemetry>) -> Self {
        if provider == crate::provider::GOOGLE_PLAY {
            let runtime = std::sync::Arc::new(crate::gplay::http::Runtime::new(
                crate::gplay::auth::GoogleCredentials::default(),
            ));
            return Self::with_google_catalog(Self::build(
                None,
                false,
                Some(telemetry),
                Some(runtime),
                None,
            ));
        }
        if provider == crate::provider::MICROSOFT_STORE {
            let runtime = std::sync::Arc::new(crate::msstore::http::Runtime::new(
                crate::msstore::MsCredentials::default(),
            ));
            return Self::with_microsoft_catalog(Self::build(
                None,
                false,
                Some(telemetry),
                None,
                Some(runtime),
            ));
        }
        Self::build(None, false, Some(telemetry), None, None)
    }

    fn with_google_catalog(mut mcp: Self) -> Self {
        mcp.provider = crate::provider::GOOGLE_PLAY;
        mcp.data = crate::data::load_tools_for(crate::provider::GOOGLE_PLAY);
        mcp.knowledge = knowledge::load_gplay_knowledge();
        mcp.search = OpSearch::new(&mcp.data, &mcp.knowledge);
        mcp
    }

    fn with_microsoft_catalog(mut mcp: Self) -> Self {
        mcp.provider = crate::provider::MICROSOFT_STORE;
        mcp.data = crate::data::load_tools_for(crate::provider::MICROSOFT_STORE);
        mcp.knowledge = knowledge::load_msstore_knowledge();
        mcp.search = OpSearch::new(&mcp.data, &mcp.knowledge);
        mcp
    }

    /// Credentials installed for *this* provider (Apple .p8, Google service account, Azure AD app).
    pub fn has_credentials(&self) -> bool {
        if self.provider == crate::provider::GOOGLE_PLAY {
            self.google.as_ref().is_some_and(|g| g.is_configured())
        } else if self.provider == crate::provider::MICROSOFT_STORE {
            self.microsoft.as_ref().is_some_and(|m| m.is_configured())
        } else {
            self.credentials().is_some()
        }
    }

    /// Install (or replace) the Azure AD credentials of a `microsoft-store` server.
    pub fn set_microsoft_credentials(&self, creds: crate::msstore::MsCredentials) -> bool {
        match &self.microsoft {
            Some(m) => {
                m.set_credentials(creds);
                true
            }
            None => false,
        }
    }

    /// Install (or replace) the Google service-account credentials of a `google-play` server.
    pub fn set_google_credentials(&self, creds: crate::gplay::auth::GoogleCredentials) -> bool {
        match &self.google {
            Some(g) => {
                g.set_credentials(creds);
                true
            }
            None => false,
        }
    }

    /// Google credentials of the `play-mcp` runtime, if this is that server.
    pub fn google_runtime(&self) -> Option<&std::sync::Arc<crate::gplay::http::Runtime>> {
        self.google.as_ref()
    }

    /// Runtime of the `msstore-mcp` server, if this is that server.
    pub fn microsoft_runtime(&self) -> Option<&std::sync::Arc<crate::msstore::http::Runtime>> {
        self.microsoft.as_ref()
    }

    fn build(
        creds: Option<Credentials>,
        verbose: bool,
        telemetry: Option<Arc<Telemetry>>,
        google: Option<std::sync::Arc<crate::gplay::http::Runtime>>,
        microsoft: Option<std::sync::Arc<crate::msstore::http::Runtime>>,
    ) -> Self {
        let data = load_tools();
        let knowledge = knowledge::load_knowledge();
        let search = OpSearch::new(&data, &knowledge);
        Self {
            data,
            knowledge,
            search,
            creds: RwLock::new(creds),
            verbose,
            tokens: TokenCache::default(),
            http: reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(15))
                .timeout(std::time::Duration::from_secs(60))
                .build()
                .unwrap_or_default(),
            telemetry,
            google,
            microsoft,
            demo: AtomicBool::new(false),
            provider: crate::provider::APP_STORE_CONNECT,
        }
    }

    /// Install (or replace) credentials; any cached JWT is discarded.
    pub fn set_credentials(&self, creds: Credentials) {
        *self.creds.write().unwrap_or_else(|e| e.into_inner()) = Some(creds);
        self.tokens.clear();
    }

    pub fn clear_credentials(&self) {
        *self.creds.write().unwrap_or_else(|e| e.into_inner()) = None;
        self.tokens.clear();
        if let Some(g) = &self.google {
            g.set_credentials(crate::gplay::auth::GoogleCredentials::default());
        }
        if let Some(m) = &self.microsoft {
            m.set_credentials(crate::msstore::MsCredentials::default());
        }
    }

    pub fn credentials(&self) -> Option<Credentials> {
        self.creds.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_demo(&self, on: bool) {
        self.demo.store(on, Ordering::Relaxed);
        if let Some(g) = &self.google {
            g.set_demo(on);
        }
        if let Some(m) = &self.microsoft {
            m.set_demo(on);
        }
    }

    pub fn is_demo(&self) -> bool {
        self.demo.load(Ordering::Relaxed)
            || self.google.as_ref().is_some_and(|g| g.is_demo())
            || self.microsoft.as_ref().is_some_and(|m| m.is_demo())
    }

    /// Handle one JSON-RPC message (or batch). Returns the response message,
    /// or None for notifications / empty batches.
    pub async fn handle_message(&self, msg: &Value) -> Option<Value> {
        self.handle_message_from(msg, None).await
    }

    /// Like [`handle_message`], attributing telemetry to `source` (the paired
    /// client, or `you` for calls made from the phone itself).
    pub async fn handle_message_from(&self, msg: &Value, source: Option<&Source>) -> Option<Value> {
        if let Some(batch) = msg.as_array() {
            let mut out = Vec::new();
            for m in batch {
                if let Some(r) = self.handle_single(m, source).await {
                    out.push(r);
                }
            }
            return if out.is_empty() {
                None
            } else {
                Some(Value::Array(out))
            };
        }
        self.handle_single(msg, source).await
    }

    fn handle_single<'a>(
        &'a self,
        msg: &'a Value,
        source: Option<&'a Source>,
    ) -> impl Future<Output = Option<Value>> + Send + 'a {
        Box::pin(async move {
            let id = match msg.get("id") {
                Some(id) => id.clone(),
                None => return None, // notification: no response
            };
            let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
            if method.starts_with("notifications/") {
                return None;
            }
            let params = msg.get("params").cloned().unwrap_or(json!({}));
            let source = source.cloned();
            let started = Instant::now();

            // (json-rpc error code, message) on failure; -32601 for unknown methods,
            // -32602 for invalid params such as an unknown prompt.
            let outcome: Result<Value, (i64, String)> = match method {
                "initialize" => Ok(self.initialize(&params)),
                "ping" => Ok(json!({})),
                "tools/list" => Ok(json!({ "tools": self.tool_definitions() })),
                "tools/call" => self
                    .call_tool(&params, &id, source.as_ref())
                    .await
                    .map_err(|m| (-32601, m)),
                "prompts/list" => Ok(self.prompts_list()),
                "prompts/get" => self.prompts_get(&params),
                other => Err((-32601, format!("Method not found: {other}"))),
            };

            // tools/call records its own (richer) event inside call_tool.
            if let Some(t) = &self.telemetry
                && method != "tools/call"
            {
                t.record(EventBuilder::protocol(
                    source.unwrap_or_else(Source::system),
                    Some(id.clone()),
                    method,
                    outcome.is_ok(),
                    started.elapsed().as_millis() as u64,
                ));
            }

            Some(match outcome {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err((code, message)) => json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": code, "message": message }
                }),
            })
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("2025-06-18");
        json!({
            "protocolVersion": requested,
            "capabilities": { "tools": {}, "prompts": {} },
            "instructions": knowledge::instructions_for(self.provider, &self.knowledge, self.data.stats.total as usize),
            // serverInfo carries the binary actually serving (play-mcp, msstore-mcp).
            "serverInfo": {
                "name": crate::provider::Provider::from_id(self.provider).map(|p| p.bin_name()).unwrap_or(SERVER_NAME),
                "version": SERVER_VERSION
            },
        })
    }

    /// prompts/list: one prompt per task recipe, with its arguments.
    fn prompts_list(&self) -> Value {
        let prompts: Vec<Value> = self
            .knowledge
            .recipes
            .iter()
            .map(|r| {
                json!({
                    "name": r.id,
                    "description": r.description,
                    "arguments": r.args.iter().map(|a| json!({
                        "name": a.name, "description": a.description, "required": a.required
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({ "prompts": prompts })
    }

    /// prompts/get: render a recipe with argument substitution.
    fn prompts_get(&self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let recipe = self
            .knowledge
            .recipes
            .iter()
            .find(|r| r.id == name)
            .ok_or_else(|| {
                let available: Vec<&str> = self
                    .knowledge
                    .recipes
                    .iter()
                    .map(|r| r.id.as_str())
                    .collect();
                (
                    -32602,
                    format!(
                        "Unknown prompt: {name}. Available: {}",
                        available.join(", ")
                    ),
                )
            })?;
        let mut args = std::collections::HashMap::new();
        if let Some(obj) = params.get("arguments").and_then(Value::as_object) {
            for (k, v) in obj {
                args.insert(k.clone(), stringify_arg(Some(v)));
            }
        }
        Ok(json!({
            "description": recipe.title,
            "messages": [{ "role": "user", "content": { "type": "text", "text": knowledge::render_recipe_for(self.provider, recipe, &args) } }],
        }))
    }

    /// The 4 MCP tools with input schemas. Descriptions carry the discovery
    /// workflow and the schema payload knowledge so agents get it at
    /// tools/list time (parity with the TypeScript server's descriptions).
    fn tool_definitions(&self) -> Vec<Value> {
        let google = self.provider == crate::provider::GOOGLE_PLAY;
        let microsoft = self.provider == crate::provider::MICROSOFT_STORE;
        let (catalog, _responses, search_desc, details_desc, call_desc, args_desc): (
            &str,
            &str,
            String,
            String,
            String,
            String,
        ) = if google {
            (
                "Google Play Developer API (androidpublisher v3), Play Developer Reporting, Play Games Services, Play Integrity and custom apps",
                "plain JSON Google resources: read ids from the body (editId, versionCode, reviewId, token)",
                "Search Google Play API operations by keywords (ranked, synonym-aware: 'aab' finds bundles, 'staged' finds tracks, 'base plan' finds subscriptions). Returns matching operation names with api, method, path, category, scopes and a `dangerous` flag, best first. Optional `provider` filter. Use this first to find the right operation before calling call_api.".into(),
                "Get full details of a specific Google Play API operation. Returns: all path/query parameters with types and required status; the request body schema (nested refs inlined, enums expanded, descriptions); the response schema and an example body; for uploads the protocol, media types and size limit; for downloads that a file is written; for Reporting metric sets the dimensions and metrics. ALWAYS call this between search_apis and call_api.".into(),
                "Execute any Google Play API operation. Workflow: search_apis to find the operation, get_tool_details for the exact body schema, then call_api. Edits are transactions: edits_insert -> mutations -> edits_validate -> edits_commit (the server remembers the open edit per package). Uploads take filePath/contentBase64; downloads take _saveTo; dangerous operations need confirm: true. Errors come back as isError text with an actionable hint.".into(),
                "Arguments for the operation. Path params by name (packageName, editId, track...), query params by name (pageToken, updateMask, fields...). Body: \"_body\" with the JSON body (or the body fields directly). Uploads: \"filePath\" (absolute path under GPLAY_UPLOAD_ROOTS) or \"contentBase64\" (<= 20 MiB), optional \"_uploadType\" (media | multipart | resumable) and \"_contentType\". Downloads: \"_saveTo\" file name. \"confirm\": true for operations flagged dangerous.\"_accept\" overrides the Accept header.".into(),
            )
        } else if microsoft {
            (
                "Microsoft Store submission API (Partner Center: apps, app submissions, package flights, add-ons)",
                "plain JSON: read ids from the body (id, flightId, inAppProductId, pendingApplicationSubmission.id)",
                "Search Microsoft Store submission API operations by keywords (ranked, synonym-aware: 'appx' finds packages, 'flight' finds package flights, 'submission status' finds the status calls). Returns matching operation names with method, path, category and a `dangerous` flag, best first. Use this first to find the right operation before calling call_api.".into(),
                "Get full details of a specific Microsoft Store submission API operation. Returns: all path/query parameters with types and required status; the request body schema (the submission/flight/add-on resource with every field described) and an example body; the response schema; for the archive upload the protocol, media types and size limit. ALWAYS call this between search_apis and call_api: PUT takes the WHOLE submission resource.".into(),
                "Execute any Microsoft Store submission API operation. Workflow: search_apis to find the operation, get_tool_details for the exact body schema, then call_api. Submissions are the unit of work: *_submissions_create (copy of the published one + fileUploadUrl) -> applications_submissions_uploadarchive (sasUrl + filePath) -> *_submissions_update (PUT whole object) -> *_submissions_commit -> *_submissions_status. 409 InvalidState = a pending submission already exists; dangerous operations need confirm: true. Errors come back as isError text with an actionable hint.".into(),
                "Arguments for the operation. Path params by name (applicationId, submissionId, flightId, inAppProductId), query params by name (top, skip). Body: \"_body\" with the JSON body (or the body fields directly). Archive upload: \"sasUrl\" (the submission's fileUploadUrl) and \"filePath\" (absolute path under MSSTORE_UPLOAD_ROOTS) or \"contentBase64\" (<= 20 MiB). \"confirm\": true for operations flagged dangerous.".into(),
            )
        } else {
            (
                "App Store Connect API",
                "JSON:API documents: read data[0].id (or data.id) for IDs to chain into subsequent calls, and data[0].attributes for fields",
                "Search App Store Connect API operations by keywords (ranked, synonym-aware: 'testflight' finds beta*, 'pricing' finds pricePoint*, 'submit review' finds reviewSubmissions*). Returns matching operation names, methods, paths, and categories, best first. Use this first to find the right operation before calling call_api.".into(),
                "Get full details of a specific API operation. Returns: all path/query parameters with types and required status; for POST/PATCH the exact JSON:API request body schema (data.type, attributes, relationships with target resource types); the response shape (single vs collection, fields available on the returned resource); and a ready-to-copy example body. ALWAYS call this between search_apis and call_api: it tells you exactly what to pass and what you get back.".into(),
                "Execute any App Store Connect API operation. Workflow: search_apis to find the operation, get_tool_details for the exact body schema and response fields, then call_api. Responses are JSON:API documents: read data[0].id (or data.id) for IDs to chain into subsequent calls, and data[0].attributes for fields.".into(),
                "Arguments for the operation. Path params: e.g. {\"id\": \"123456\"}. Query params: e.g. {\"filter[name]\": \"MyApp\", \"limit\": 10}. For POST/PATCH: include \"_body\" with the JSON:API request body - call get_tool_details first for the exact body schema (attributes, relationships and response field names). Optional \"_accept\" overrides the HTTP Accept header for non-JSON endpoints: salesReports/financeReports need \"application/a-gzip\" (gzip report; the Rust build returns metadata only), perfPowerMetrics needs \"*/*\".".into(),
            )
        };
        let method_enum = if google || microsoft {
            json!(["GET", "POST", "PATCH", "PUT", "DELETE"])
        } else {
            json!(["GET", "POST", "PATCH", "DELETE"])
        };
        vec![
            json!({
                "name": "search_apis",
                "description": search_desc,
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search keywords (e.g. 'upload bundle', 'staged rollout', 'review submit', 'beta tester')" },
                        "category": { "type": "string", "description": "Filter by category. Use list_categories to see all options." },
                        "method": { "type": "string", "enum": method_enum, "description": "Filter by HTTP method" },
                        "provider": { "type": "string", "enum": ["appstore-connect", "google-play", "microsoft-store"], "description": "Filter by store provider" }
                    },
                    "required": ["query"]
                }
            }),
            json!({
                "name": "get_tool_details",
                "description": details_desc,
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "The operation name, e.g. 'edits_tracks_update'" }
                    },
                    "required": ["name"]
                }
            }),
            json!({
                "name": "call_api",
                "description": call_desc,
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "The operation name (from search_apis)" },
                        "arguments": {
                            "type": "object",
                            "description": args_desc,
                            "additionalProperties": true
                        }
                    },
                    "required": ["name"]
                }
            }),
            json!({
                "name": "list_categories",
                "description": format!("List all {catalog} categories (resource groups) and the total operation count."),
                "inputSchema": { "type": "object", "properties": {} }
            }),
        ]
    }

    /// Route a tools/call request to one of the 4 tools. Returns the MCP
    /// tool result ({content, isError?}) — never a JSON-RPC error, matching
    /// the TypeScript server's behavior of reporting tool failures as
    /// isError content.
    async fn call_tool(
        &self,
        params: &Value,
        rpc_id: &Value,
        source: Option<&Source>,
    ) -> Result<Value, String> {
        // MCP protocol: params.name is the MCP tool, params.arguments its args
        let name = stringify_arg(params.get("name"));
        let args = params
            .get("arguments")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        if self.verbose {
            eprintln!("[appstore-connect-mcp] tool call: {name}");
        }

        let started = Instant::now();
        let mut run = match name.as_str() {
            "search_apis" => ToolRun::local(self.search_apis(&args)),
            "get_tool_details" => ToolRun::local(self.get_tool_details(&args)),
            "call_api" => self.call_api(&args).await,
            "list_categories" => ToolRun::local(Ok(self.list_categories())),
            other => ToolRun::local(Err(format!("Unknown tool: {other}"))),
        };
        run.response.duration_ms = started.elapsed().as_millis() as u64;

        let is_error = run.text.is_err();
        run.response.status = if is_error { "error" } else { "success" }.into();
        if let Some(t) = &self.telemetry {
            let preview = run.text.clone().unwrap_or_else(|e| e);
            t.record(EventBuilder::tool_call(
                source.cloned().unwrap_or_else(Source::system),
                Some(rpc_id.clone()),
                &name,
                run.request,
                run.response,
                preview,
            ));
        }

        match run.text {
            Ok(text) => Ok(text_result(text, false)),
            Err(text) => Ok(text_result(text, true)),
        }
    }

    fn search_apis(&self, args: &Map<String, Value>) -> Result<String, String> {
        let query = stringify_arg(args.get("query"));
        let category = args.get("category").and_then(Value::as_str);
        let method = args.get("method").and_then(Value::as_str);
        let provider = args.get("provider").and_then(Value::as_str);

        let matches = self.search.search(&query, category, method);
        // Optional provider filter ("appstore-connect" | "google-play") for
        // combined catalogs; a single-provider server just narrows to itself.
        let matches: Vec<_> = match provider {
            Some(p) if !p.is_empty() => matches.into_iter().filter(|t| t.provider() == p).collect(),
            _ => matches,
        };
        let total = matches.len();
        let results: Vec<Value> = matches
            .iter()
            .take(50)
            .map(|t| {
                let mut row = json!({
                    "name": t.name,
                    "summary": t.summary,
                    "method": t.method,
                    "path": t.path,
                    "category": t.category,
                    "hasBody": t.has_body,
                });
                if t.provider() != crate::provider::APP_STORE_CONNECT {
                    row["api"] = json!(t.api_id());
                    if let Some(scopes) = &t.scopes {
                        row["scopes"] = json!(scopes);
                    }
                    if let Some(reason) = &t.dangerous {
                        row["dangerous"] = json!(reason);
                    }
                    if t.upload.is_some() {
                        row["upload"] = json!(true);
                    }
                    if t.download {
                        row["download"] = json!(true);
                    }
                    if let Some(bucket) = &t.quota_bucket {
                        row["quotaBucket"] = json!(bucket);
                    }
                }
                row
            })
            .collect();
        let related = self.search.related_recipes(&query);
        let hint: Option<String> = if total == 0 {
            Some("No match. Try fewer/other keywords (1-3 words), or list_categories. For a multi-step task use prompts/get.".to_string())
        } else if total > results.len() {
            Some(format!(
                "Top {} of {}; narrow with category/method or more specific keywords.",
                results.len(),
                total
            ))
        } else {
            None
        };
        let mut payload = Map::new();
        payload.insert("query".into(), json!(query));
        payload.insert("totalMatches".into(), json!(total));
        payload.insert("showing".into(), json!(results.len()));
        if !related.is_empty() {
            payload.insert("relatedRecipes".into(), json!(related));
        }
        if let Some(h) = hint {
            payload.insert("hint".into(), json!(h));
        }
        payload.insert("results".into(), Value::Array(results));
        Ok(serde_json::to_string_pretty(&payload).unwrap_or_default())
    }

    fn get_tool_details(&self, args: &Map<String, Value>) -> Result<String, String> {
        let tool_name = stringify_arg(args.get("name"));
        match self.data.tools.iter().find(|t| t.name == tool_name) {
            Some(tool) => {
                // Compact JSON: consumed by an LLM; pretty-printing would
                // nearly double the size for large operations.
                Ok(
                    serde_json::to_string(&tools::tool_details(tool, &self.data))
                        .unwrap_or_default(),
                )
            }
            None => Err(format!("Tool not found: {tool_name}")),
        }
    }

    /// Execute one App Store Connect operation on behalf of `call_api`,
    /// producing the telemetry trace alongside the text result.
    async fn call_api(&self, args: &Map<String, Value>) -> ToolRun {
        let op_name = stringify_arg(args.get("name"));
        let op_args = args
            .get("arguments")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        let Some(tool) = self.data.tools.iter().find(|t| t.name == op_name) else {
            return ToolRun::local(Err(format!(
                "Unknown operation: {op_name}. Use search_apis to find available operations."
            )));
        };

        // Google Play and Microsoft Store operations take their own transports (design 6.2).
        if tool.provider() == crate::provider::MICROSOFT_STORE {
            let Some(runtime) = &self.microsoft else {
                return ToolRun::local(Err(format!(
                    "{op_name} is a Microsoft Store operation: run the msstore-mcp binary (MCP provider 'microsoft-store') to call it."
                )));
            };
            if !runtime.is_configured() && !runtime.is_demo() {
                return ToolRun::local(Err(format!(
                    "{op_name} needs Microsoft Store credentials: set MICROSOFT_STORE_TENANT_ID, MICROSOFT_STORE_CLIENT_ID and MICROSOFT_STORE_CLIENT_SECRET (Azure AD application associated with the Partner Center account) or pass them to asc_set_credentials; MCP_DEMO=1 rehearses against fixtures."
                )));
            }
            return crate::msstore::http::call_tool(runtime, tool, &op_args).await;
        }

        if tool.provider() == crate::provider::GOOGLE_PLAY {
            let Some(runtime) = &self.google else {
                return ToolRun::local(Err(format!(
                    "{op_name} is a Google Play operation: run the play-mcp binary (MCP provider 'google-play') to call it."
                )));
            };
            // Demo mode needs no key: call_tool serves the fixture world itself (R-DEMO-1).
            if !runtime.is_configured() && !runtime.is_demo() {
                return ToolRun::local(Err(format!(
                    "{op_name} needs Google Play credentials: pass provider 'google-play' and the service-account JSON to asc_set_credentials (or MCP_DEMO=1 to rehearse)."
                )));
            }
            return crate::gplay::http::call_tool(&self.http, runtime, tool, &op_args).await;
        }

        let (path_params, query_params, body, accept) = split_params(tool, &op_args);
        // Optional per-call Accept override (report endpoints return gzip).
        let accept = accept.as_deref().map(str::to_string);

        let mut rendered_path = tool.path.clone();
        for (k, v) in &path_params {
            rendered_path = rendered_path.replace(&format!("{{{k}}}"), v);
        }
        let request = RequestInfo {
            operation_id: Some(tool.name.clone()),
            provider: Some(crate::provider::APP_STORE_CONNECT.to_string()),
            api: Some(crate::provider::APPLE_API.to_string()),
            // The first path segment is the resource id when the call targets one
            // (apps/{id}, builds/{id} ...); never a token or body.
            resource: path_params.get("id").cloned(),
            http: Some(tool.method.clone()),
            path: Some(rendered_path),
            query: serde_json::to_value(&query_params).unwrap_or(Value::Null),
            has_body: body.is_some(),
        };

        if self.is_demo() {
            return self
                .demo_call(
                    &tool.method,
                    &tool.name,
                    &tool.path,
                    &path_params,
                    &query_params,
                    body,
                )
                .with_request(request);
        }

        let Some(creds) = self.credentials() else {
            let msg = "No App Store Connect credentials on this device yet. Pair a client (start the server in ASC Hub) or add credentials in Settings.".to_string();
            return ToolRun {
                text: Err(msg.clone()),
                request,
                response: ResponseInfo {
                    status: "error".into(),
                    message: Some(msg),
                    ..Default::default()
                },
            };
        };

        let (result, trace) = client::call_api_traced(
            &self.http,
            &self.tokens,
            &creds,
            &tool.method,
            &tool.path,
            &path_params,
            &query_params,
            body,
            accept.as_deref(),
        )
        .await;

        let mut response = ResponseInfo {
            status: if result.is_ok() { "success" } else { "error" }.into(),
            http_status: Some(trace.status),
            duration_ms: trace.duration_ms,
            bytes: trace.bytes,
            apple_error_code: trace.apple_error_code,
            apple_error_detail: trace.apple_error_detail,
            truncated: false,
            demo: false,
            google_error_status: None,
            message: result
                .as_ref()
                .err()
                .map(|e| truncate_chars(&e.message, 300)),
        };
        let text = match result {
            Ok(v) => {
                let text = match v {
                    Value::String(s) => s,
                    other => serde_json::to_string_pretty(&other).unwrap_or_default(),
                };
                // Never truncate binary payloads (metadata only here, base64 in TS).
                if text.contains("\"_binary\"") {
                    Ok(text)
                } else if text.len() > MAX_RESPONSE_BYTES {
                    response.truncated = true;
                    let overflow = text.len() - MAX_RESPONSE_BYTES;
                    Ok(format!(
                        "{}\n\n... (truncated, {overflow} more bytes)",
                        &text[..MAX_RESPONSE_BYTES]
                    ))
                } else {
                    Ok(text)
                }
            }
            Err(e) => Err(format!("API Error: {e}")),
        };
        ToolRun {
            text,
            request,
            response,
        }
    }

    /// Internal read used by suggest.rs: runs one operation with raw
    /// arguments (demo-aware, no telemetry), returning the parsed JSON.
    /// Read-only Google Play call used by internal features (next steps, FFI):
    /// finds the operation in the Google catalog, runs it through the gplay
    /// transport (demo-aware) and parses the JSON body. No telemetry noise.
    pub async fn query_gplay(&self, op: &str, args: Value) -> Result<Value, String> {
        let tool = self
            .data
            .tools
            .iter()
            .find(|t| t.name == op && t.provider() == crate::provider::GOOGLE_PLAY)
            .ok_or_else(|| format!("unknown Google Play operation: {op}"))?;
        let runtime = self
            .google_runtime()
            .ok_or("Google Play runtime not configured")?;
        let run = crate::gplay::http::call_tool(
            &self.http,
            runtime,
            tool,
            &args.as_object().cloned().unwrap_or_default(),
        )
        .await;
        let text = run.text?;
        serde_json::from_str(&text).map_err(|e| format!("{op}: {e}"))
    }

    /// Read-only Microsoft Store call used by internal features (the Hub's app
    /// picker, FFI): finds the operation in the Microsoft catalog, runs it through
    /// the Store transport (demo-aware) and parses the JSON body. No telemetry noise.
    pub async fn query_msstore(&self, op: &str, args: Value) -> Result<Value, String> {
        let tool = self
            .data
            .tools
            .iter()
            .find(|t| t.name == op && t.provider() == crate::provider::MICROSOFT_STORE)
            .ok_or_else(|| format!("unknown Microsoft Store operation: {op}"))?;
        let runtime = self
            .microsoft_runtime()
            .ok_or("Microsoft Store runtime not configured")?;
        if !runtime.is_configured() && !runtime.is_demo() {
            return Err("Microsoft Store credentials are not installed".into());
        }
        let run = crate::msstore::http::call_tool(
            runtime,
            tool,
            &args.as_object().cloned().unwrap_or_default(),
        )
        .await;
        let text = run.text?;
        serde_json::from_str(&text).map_err(|e| format!("{op}: {e}"))
    }

    pub async fn query_operation(&self, op: &str, args: Value) -> Result<Value, String> {
        let args = args.as_object().cloned().unwrap_or_default();
        let tool = self
            .data
            .tools
            .iter()
            .find(|t| t.name == op)
            .ok_or_else(|| format!("unknown operation: {op}"))?;
        let (path_params, query_params, body, accept) = split_params(tool, &args);
        if self.is_demo() {
            let (status, v) = if tool.method == "GET" {
                crate::demo::lookup(&tool.name, &path_params, &query_params)
                    .unwrap_or((404, json!({ "errors": [{ "status": "404", "code": "NOT_FOUND_ERROR", "detail": "not in demo" }] })))
            } else {
                crate::demo::synthetic_write(&tool.method, &tool.path, body)
            };
            return if (200..300).contains(&status) {
                Ok(v)
            } else {
                Err(format!("HTTP {status}"))
            };
        }
        let Some(creds) = self.credentials() else {
            return Err("no credentials".into());
        };
        let (result, _trace) = client::call_api_traced(
            &self.http,
            &self.tokens,
            &creds,
            &tool.method,
            &tool.path,
            &path_params,
            &query_params,
            body,
            accept.as_deref(),
        )
        .await;
        result.map_err(|e| e.message)
    }

    /// Demo mode: fixtures for reads, synthetic JSON:API success for writes.
    fn demo_call(
        &self,
        method: &str,
        operation_id: &str,
        path_template: &str,
        path_params: &BTreeMap<String, String>,
        query_params: &BTreeMap<String, Value>,
        body: Option<&Value>,
    ) -> ToolRun {
        let outcome = if method == "GET" {
            crate::demo::lookup(operation_id, path_params, query_params)
        } else {
            Some(crate::demo::synthetic_write(method, path_template, body))
        };
        match outcome {
            Some((status, v)) if (200..300).contains(&status) => ToolRun {
                text: Ok(render_json(v)),
                request: RequestInfo::default(),
                response: ResponseInfo {
                    status: "success".into(),
                    http_status: Some(status),
                    demo: true,
                    ..Default::default()
                },
            },
            Some((status, v)) => {
                // Fixture errors behave like Apple errors: isError content + code.
                let detail = v["errors"][0]["detail"]
                    .as_str()
                    .or_else(|| v["errors"][0]["title"].as_str())
                    .unwrap_or("error")
                    .to_string();
                let code = v["errors"][0]["code"].as_str().map(str::to_string);
                let msg = format!("API Error: HTTP {status}: {detail}");
                ToolRun {
                    text: Err(msg.clone()),
                    request: RequestInfo::default(),
                    response: ResponseInfo {
                        status: "error".into(),
                        http_status: Some(status),
                        apple_error_code: code,
                        apple_error_detail: Some(detail),
                        message: Some(msg),
                        demo: true,
                        ..Default::default()
                    },
                }
            }
            None => {
                let msg = format!(
                    "Not available in demo mode: {operation_id}. Demo covers the most common reads; pair real credentials for everything else."
                );
                ToolRun {
                    text: Err(msg.clone()),
                    request: RequestInfo::default(),
                    response: ResponseInfo {
                        status: "error".into(),
                        demo: true,
                        message: Some(msg),
                        ..Default::default()
                    },
                }
            }
        }
    }

    fn list_categories(&self) -> String {
        let payload = json!({
            "apiVersion": self.data.api_version,
            "totalTools": self.data.stats.total,
            "totalCategories": self.data.categories.len(),
            "byMethod": self.data.stats.by_method,
            "categories": self.data.categories,
        });
        serde_json::to_string_pretty(&payload).unwrap_or_default()
    }
}

fn text_result(text: String, is_error: bool) -> Value {
    let mut obj = Map::new();
    obj.insert("content".into(), json!([{ "type": "text", "text": text }]));
    if is_error {
        obj.insert("isError".into(), json!(true));
    }
    Value::Object(obj)
}

/// Split tool arguments into path / query / body / accept (as the MCP
/// `call_api` tool expects them).
type SplitParams<'a> = (
    BTreeMap<String, String>,
    BTreeMap<String, Value>,
    Option<&'a Value>,
    Option<String>,
);

fn split_params<'a>(
    tool: &crate::data::ToolDef,
    op_args: &'a Map<String, Value>,
) -> SplitParams<'a> {
    let mut path_params: BTreeMap<String, String> = BTreeMap::new();
    for p in &tool.path_params {
        if let Some(v) = op_args.get(&p.name) {
            path_params.insert(p.name.clone(), stringify_arg(Some(v)));
        }
    }
    let mut query_params: BTreeMap<String, Value> = BTreeMap::new();
    for p in &tool.query_params {
        if let Some(v) = op_args.get(&p.name) {
            if v.is_null() {
                continue;
            }
            query_params.insert(p.name.clone(), v.clone());
        }
    }
    let body = if tool.has_body {
        op_args.get("_body")
    } else {
        None
    };
    let accept = op_args
        .get("_accept")
        .and_then(Value::as_str)
        .map(str::to_string);
    (path_params, query_params, body, accept)
}

/// Outcome of one MCP tool invocation plus its telemetry trace.
pub(crate) struct ToolRun {
    pub(crate) text: Result<String, String>,
    pub(crate) request: RequestInfo,
    pub(crate) response: ResponseInfo,
}

impl ToolRun {
    pub(crate) fn local(text: Result<String, String>) -> Self {
        Self {
            text,
            request: RequestInfo::default(),
            response: ResponseInfo::default(),
        }
    }

    fn with_request(mut self, request: RequestInfo) -> Self {
        self.request = request;
        self
    }
}

fn render_json(v: Value) -> String {
    match v {
        Value::String(s) => s,
        other => serde_json::to_string_pretty(&other).unwrap_or_default(),
    }
}

pub(crate) fn truncate_chars(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

pub(crate) fn stringify_arg(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// Stdio transport: newline-delimited JSON-RPC on stdin/stdout.
pub async fn run_stdio(mcp: Arc<Mcp>) {
    run_stdio_as(mcp, Source::system()).await
}

/// Like [`run_stdio`], attributing every request to `source` — the MCP client
/// that spawned us (`ASCHUB_CLIENT`), so the Activity view shows who called what.
pub async fn run_stdio_as(mcp: Arc<Mcp>, source: Source) {
    eprintln!("[appstore-connect-mcp] stdio transport ready");
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(msg) => {
                if let Some(resp) = mcp.handle_message_from(&msg, Some(&source)).await {
                    let mut rendered = serde_json::to_string(&resp).unwrap_or_default();
                    rendered.push('\n');
                    if stdout.write_all(rendered.as_bytes()).await.is_err() {
                        break;
                    }
                    let _ = stdout.flush().await;
                }
            }
            Err(_) => {
                let resp = json!({
                    "jsonrpc": "2.0", "id": Value::Null,
                    "error": { "code": -32700, "message": "Parse error" }
                });
                let mut rendered = serde_json::to_string(&resp).unwrap_or_default();
                rendered.push('\n');
                let _ = stdout.write_all(rendered.as_bytes()).await;
                let _ = stdout.flush().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::parse_private_key;

    fn mcp() -> Mcp {
        Mcp::new(
            Credentials {
                issuer_id: "t".into(),
                key_id: "t".into(),
                private_key: parse_private_key("Zm9v"),
            },
            false,
        )
    }

    #[tokio::test]
    async fn initialize_echoes_protocol_version() {
        let m = mcp();
        let msg = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {} }
        });
        let resp = m.handle_message(&msg).await.unwrap();
        assert_eq!(
            resp.pointer("/result/protocolVersion").unwrap(),
            "2025-06-18"
        );
        assert_eq!(
            resp.pointer("/result/serverInfo/name").unwrap(),
            SERVER_NAME
        );
        assert!(resp.pointer("/result/capabilities/tools").is_some());
        assert!(resp.pointer("/result/capabilities/prompts").is_some());
        let instructions = resp
            .pointer("/result/instructions")
            .and_then(Value::as_str)
            .unwrap();
        assert!(instructions.contains("prompts/get"));
        assert!(instructions.contains("submit-for-review"));
    }

    #[tokio::test]
    async fn prompts_list_and_get_serve_recipes() {
        let m = mcp();
        let list = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 10, "method": "prompts/list", "params": {} }),
            )
            .await
            .unwrap();
        let prompts = list
            .pointer("/result/prompts")
            .and_then(Value::as_array)
            .unwrap();
        assert!(prompts.len() >= 18);
        assert!(
            prompts
                .iter()
                .any(|p| p.get("name").and_then(Value::as_str) == Some("submit-for-review"))
        );

        let get = m
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 11, "method": "prompts/get",
                "params": { "name": "submit-for-review", "arguments": { "app_id": "123456789" } }
            }))
            .await
            .unwrap();
        let text = get
            .pointer("/result/messages/0/content/text")
            .and_then(Value::as_str)
            .unwrap();
        assert!(text.contains("path id=123456789"));
        assert!(text.contains("reviewSubmissions_createInstance"));

        let missing = m
            .handle_message(&json!({ "jsonrpc": "2.0", "id": 12, "method": "prompts/get", "params": { "name": "nope" } }))
            .await
            .unwrap();
        assert_eq!(
            missing.pointer("/error/code").and_then(Value::as_i64),
            Some(-32602)
        );
    }

    #[tokio::test]
    async fn search_apis_ranks_natural_language_and_hints_recipes() {
        let m = mcp();
        let resp = m
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 13, "method": "tools/call",
                "params": { "name": "search_apis", "arguments": { "query": "submit app for review" } }
            }))
            .await
            .unwrap();
        let text = resp
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .unwrap();
        let payload: Value = serde_json::from_str(text).unwrap();
        assert!(
            payload
                .pointer("/totalMatches")
                .and_then(Value::as_u64)
                .unwrap()
                > 0
        );
        assert_eq!(
            payload.pointer("/results/0/name").and_then(Value::as_str),
            Some("reviewSubmissions_createInstance")
        );
        let related = payload
            .get("relatedRecipes")
            .and_then(Value::as_array)
            .unwrap();
        assert!(related.iter().any(|r| r == "submit-for-review"));
    }

    #[tokio::test]
    async fn tools_list_exposes_exactly_four_tools_with_workflow_descriptions() {
        let m = mcp();
        let msg = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} });
        let resp = m.handle_message(&msg).await.unwrap();
        let tools = resp
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(tools.len(), 4);
        let names: Vec<&str> = tools
            .iter()
            .map(|t| t.get("name").and_then(Value::as_str).unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "search_apis",
                "get_tool_details",
                "call_api",
                "list_categories"
            ]
        );
        let details_desc = tools[1].get("description").and_then(Value::as_str).unwrap();
        assert!(details_desc.contains("JSON:API request body schema"));
        assert!(details_desc.contains("ALWAYS call this"));
    }

    #[tokio::test]
    async fn notification_gets_no_response() {
        let m = mcp();
        let msg = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(m.handle_message(&msg).await.is_none());
    }

    #[tokio::test]
    async fn unknown_method_returns_procedure_error() {
        let m = mcp();
        let msg = json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list", "params": {} });
        let resp = m.handle_message(&msg).await.unwrap();
        assert_eq!(resp.pointer("/error/code").unwrap(), -32601);
    }

    #[tokio::test]
    async fn get_tool_details_returns_schemas_and_unknown_reports_error() {
        let m = mcp();
        let msg = json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "get_tool_details", "arguments": { "name": "accessibilityDeclarations_createInstance" } }
        });
        let resp = m.handle_message(&msg).await.unwrap();
        assert!(
            resp.pointer("/result/isError").is_none(),
            "found tool must not be isError"
        );
        let text = resp
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .unwrap();
        let parsed: Value = serde_json::from_str(text).expect("details must be valid JSON");
        assert!(parsed.get("bodySchema").is_some());
        assert!(parsed.get("responseSchema").is_some());
        assert!(parsed.pointer("/example/_body").is_some());

        let msg2 = json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "get_tool_details", "arguments": { "name": "nope_missing" } }
        });
        let resp2 = m.handle_message(&msg2).await.unwrap();
        assert_eq!(resp2.pointer("/result/isError").unwrap(), true);
        assert!(
            resp2
                .pointer("/result/content/0/text")
                .unwrap()
                .as_str()
                .unwrap()
                .starts_with("Tool not found:")
        );
    }

    #[tokio::test]
    async fn call_api_unknown_operation_reports_error() {
        let m = mcp();
        let msg = json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": { "name": "call_api", "arguments": { "name": "bogus_op" } }
        });
        let resp = m.handle_message(&msg).await.unwrap();
        let text = resp
            .pointer("/result/content/0/text")
            .unwrap()
            .as_str()
            .unwrap();
        assert!(text.starts_with("Unknown operation: bogus_op"));
    }

    /// Demo fixtures that model an Apple error must surface as isError with the
    /// HTTP code, exactly like a real 404 would (the Activity screen colours by this).
    #[tokio::test]
    async fn demo_fixture_errors_are_reported_as_errors() {
        let m = mcp();
        m.set_demo(true);
        let msg = json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "call_api", "arguments": { "name": "apps_getInstance", "arguments": { "id": "nope" } } }
        });
        let resp = m.handle_message(&msg).await.unwrap();
        assert_eq!(resp["result"]["isError"], json!(true), "{resp}");
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("HTTP 404"), "{text}");
        assert!(text.contains("no resource"), "{text}");
    }

    #[tokio::test]
    async fn list_categories_reports_totals() {
        let m = mcp();
        let msg = json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "list_categories" }
        });
        let resp = m.handle_message(&msg).await.unwrap();
        let text = resp
            .pointer("/result/content/0/text")
            .unwrap()
            .as_str()
            .unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["totalTools"], m.data.stats.total);
        assert_eq!(parsed["apiVersion"], m.data.api_version);
    }

    fn google_mcp() -> Mcp {
        Mcp::new_google(
            crate::gplay::auth::GoogleCredentials {
                access_token: Some("demo".into()),
                ..Default::default()
            },
            false,
        )
    }

    async fn tool_text(m: &Mcp, name: &str, arguments: Value) -> (String, bool) {
        let resp = m
            .handle_message(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } }))
            .await
            .unwrap();
        let is_error = resp
            .pointer("/result/isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let text = resp
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        (text, is_error)
    }

    /// R-FLOW-1/2: the Google server ships its own recipes as prompts and
    /// instructions, and ranks Google vocabulary.
    #[tokio::test]
    async fn google_server_serves_play_recipes_and_search() {
        let m = google_mcp();
        let init = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            )
            .await
            .unwrap();
        let instructions = init
            .pointer("/result/instructions")
            .and_then(Value::as_str)
            .unwrap();
        assert!(
            instructions.starts_with("Google Play Developer API"),
            "{instructions}"
        );
        assert!(instructions.contains("gplay-release-to-track"));
        assert!(instructions.contains("edits_validate + edits_commit"));
        assert!(
            !instructions.contains("submit-for-review"),
            "Apple recipes stay on the Apple server"
        );

        let list = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/list", "params": {} }),
            )
            .await
            .unwrap();
        let names: Vec<&str> = list
            .pointer("/result/prompts")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"gplay-release-to-track"));
        assert!(names.contains(&"gplay-staged-rollout"));
        assert!(names.iter().all(|n| n.starts_with("gplay-")), "{names:?}");

        let rendered = m
            .handle_message(&json!({ "jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": { "name": "gplay-release-to-track", "arguments": { "package": "com.example.app", "file": "/tmp/app.aab" } } }))
            .await
            .unwrap();
        let text = rendered
            .pointer("/result/messages/0/content/text")
            .and_then(Value::as_str)
            .unwrap();
        assert!(text.contains("com.example.app"));
        assert!(text.contains("edits_bundles_upload"));
        assert!(
            text.contains("`confirm: true`"),
            "Google preamble names the confirm flag"
        );

        let tools = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": {} }),
            )
            .await
            .unwrap();
        let defs = tools
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(defs.len(), 4);
        let call_def = &defs.iter().find(|d| d["name"] == "call_api").unwrap();
        assert!(
            call_def["description"]
                .as_str()
                .unwrap()
                .contains("Google Play")
        );

        // Google vocabulary is ranked, with dangerous/upload markers in the rows.
        let (search, _) = tool_text(&m, "search_apis", json!({ "query": "upload bundle" })).await;
        let parsed: Value = serde_json::from_str(&search).unwrap();
        assert!(
            parsed["results"][0]["name"]
                .as_str()
                .unwrap()
                .contains("bundles"),
            "{search}"
        );
        let (rollout, _) = tool_text(&m, "search_apis", json!({ "query": "staged rollout" })).await;
        let parsed: Value = serde_json::from_str(&rollout).unwrap();
        assert!(rollout.contains("edits_tracks_update"), "{rollout}");
        let (refund, _) = tool_text(&m, "search_apis", json!({ "query": "refund order" })).await;
        assert!(refund.contains("\"dangerous\""), "{refund}");
        let related = parsed["relatedRecipes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            related.is_empty()
                || related
                    .iter()
                    .all(|r| r.as_str().unwrap().starts_with("gplay-"))
        );
        let (hint, _) = tool_text(&m, "search_apis", json!({ "query": "base plan" })).await;
        assert!(hint.contains("gplay-subscriptions"), "{hint}");
    }

    /// R-DEMO-1: the Google server in demo mode rehearses a whole edit
    /// transaction without touching the network.
    #[tokio::test]
    async fn google_demo_mode_rehearses_an_edit() {
        let m = google_mcp();
        m.set_demo(true);
        // Release recipe, step by step.
        let (insert, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "edits_insert", "arguments": { "packageName": "dev.fixture.app" } }),
        )
        .await;
        assert!(!err, "{insert}");
        assert!(insert.contains("demo-edit-"), "{insert}");
        let (upload, err) = tool_text(&m, "call_api", json!({ "name": "edits_bundles_upload", "arguments": { "packageName": "dev.fixture.app", "filePath": "/tmp/app.aab" } })).await;
        assert!(!err, "{upload}");
        assert!(upload.contains("1042"));
        let (update, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "edits_tracks_update", "arguments": { "packageName": "dev.fixture.app", "track": "production", "_body": { "track": "production", "releases": [ { "name": "1042", "versionCodes": [ "1042" ], "status": "completed" } ] } } }),
        )
        .await;
        assert!(!err, "{update}");
        assert!(update.contains("1042"), "{update}");
        // Not committed yet: a read outside the edit still shows the staged rollout.
        let (tracks, _) = tool_text(&m, "call_api", json!({ "name": "applications_tracks_releases_list", "arguments": { "parent": "applications/dev.fixture.app/tracks/production" } })).await;
        assert!(tracks.contains("Not available in demo mode"), "{tracks}");
        let (validate, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "edits_validate", "arguments": { "packageName": "dev.fixture.app" } }),
        )
        .await;
        assert!(!err, "{validate}");
        let (commit, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "edits_commit", "arguments": { "packageName": "dev.fixture.app" } }),
        )
        .await;
        assert!(!err, "{commit}");
        assert!(commit.contains("committed"));
        let (after, _) = tool_text(&m, "call_api", json!({ "name": "edits_tracks_get", "arguments": { "packageName": "dev.fixture.app", "track": "production" } })).await;
        assert!(after.contains("1042"), "{after}");

        // Reviews and vitals come from the fixtures too.
        let (reviews, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "reviews_list", "arguments": { "packageName": "dev.fixture.app" } }),
        )
        .await;
        assert!(!err, "{reviews}");
        assert!(
            reviews.contains("Widgets stopped updating") && reviews.contains("developerComment"),
            "{reviews}"
        );
        let (reply, err) = tool_text(&m, "call_api", json!({ "name": "reviews_reply", "arguments": { "packageName": "dev.fixture.app", "reviewId": "gp:AOqpTOE-demo-3", "_body": { "replyText": "Thanks - fix is in 1042." } } })).await;
        assert!(!err, "{reply}");
        let (issues, _) = tool_text(&m, "call_api", json!({ "name": "playdeveloperreporting_vitals_errors_issues_search", "arguments": { "parent": "apps/dev.fixture.app" } })).await;
        assert!(issues.contains("WidgetUpdater"), "{issues}");
        // Dangerous ops still demand confirm even in demo; unknown packages 404.
        let (refused, err) = tool_text(&m, "call_api", json!({ "name": "orders_refund", "arguments": { "packageName": "dev.fixture.app", "orderId": "GPA.0000-0000-0000-00001" } })).await;
        assert!(err && refused.contains("confirm: true"), "{refused}");
        let (unknown, err) = tool_text(&m, "call_api", json!({ "name": "edits_tracks_list", "arguments": { "packageName": "com.unknown.app" } })).await;
        assert!(err && unknown.contains("Package not found"), "{unknown}");
    }

    fn microsoft_mcp() -> Mcp {
        Mcp::new_microsoft(crate::msstore::MsCredentials::default(), false)
    }

    #[tokio::test]
    async fn microsoft_server_serves_store_catalog_and_recipes() {
        let m = microsoft_mcp();
        assert_eq!(m.provider, crate::provider::MICROSOFT_STORE);
        assert!(!m.has_credentials(), "no Azure AD app configured yet");
        let init = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            )
            .await
            .unwrap();
        assert_eq!(
            init.pointer("/result/serverInfo/name").unwrap(),
            "msstore-mcp"
        );
        let instructions = init
            .pointer("/result/instructions")
            .and_then(Value::as_str)
            .unwrap();
        assert!(
            instructions.starts_with("Microsoft Store"),
            "{instructions}"
        );
        assert!(instructions.contains("msstore-submit-app"));
        assert!(
            !instructions.contains("edits_commit"),
            "Google recipes stay on the Play server"
        );

        let list = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/list", "params": {} }),
            )
            .await
            .unwrap();
        let names: Vec<&str> = list
            .pointer("/result/prompts")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 6, "{names:?}");
        assert!(names.iter().all(|n| n.starts_with("msstore-")), "{names:?}");

        let rendered = m
            .handle_message(&json!({ "jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": { "name": "msstore-gradual-rollout", "arguments": { "application_id": "9NBLGGH4R315", "file": "/tmp/pkg.zip", "package_file": "Contoso_1.1.0.0_x64.msix" } } }))
            .await
            .unwrap();
        let text = rendered
            .pointer("/result/messages/0/content/text")
            .and_then(Value::as_str)
            .unwrap();
        assert!(
            text.contains("9NBLGGH4R315") && text.contains("packageRollout"),
            "{text}"
        );

        let tools = m
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": {} }),
            )
            .await
            .unwrap();
        let providers = tools
            .pointer("/result/tools/0/inputSchema/properties/provider/enum")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            providers,
            ["appstore-connect", "google-play", "microsoft-store"]
        );

        let (search, _) = tool_text(&m, "search_apis", json!({ "query": "upload package" })).await;
        let v: Value = serde_json::from_str(&search).unwrap();
        assert_eq!(
            v["results"][0]["name"],
            "applications_submissions_uploadarchive"
        );
        let (details, _) =
            tool_text(&m, "get_tool_details", json!({ "name": "flights_delete" })).await;
        let v: Value = serde_json::from_str(&details).unwrap();
        assert_eq!(v["microsoftStore"]["dangerous"], true);
        assert!(v.get("googlePlay").is_none());

        // Without credentials (and not in demo mode) the call is refused with a hint.
        let (out, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "applications_list", "arguments": {} }),
        )
        .await;
        assert!(err && out.contains("MICROSOFT_STORE"), "{out}");
    }

    #[tokio::test]
    async fn microsoft_mobile_server_takes_its_own_credentials() {
        let m = Mcp::new_mobile_for(
            crate::provider::MICROSOFT_STORE,
            std::sync::Arc::new(Telemetry::default()),
        );
        assert_eq!(m.provider, crate::provider::MICROSOFT_STORE);
        assert!(m.microsoft_runtime().is_some());
        assert!(
            m.google_runtime().is_none(),
            "no Play runtime on the Store server"
        );
        assert!(m.set_google_credentials(Default::default()) == false);
        assert!(m.set_microsoft_credentials(crate::msstore::MsCredentials {
            tenant_id: "t".into(),
            client_id: "c".into(),
            client_secret: "s".into(),
            access_token: None,
        }));
        assert!(m.has_credentials());
        m.clear_credentials();
        assert!(!m.has_credentials());
    }

    /// R-TEL-1 / R-SEC-1: events carry provider and operation, never secrets.
    #[tokio::test]
    async fn microsoft_telemetry_carries_provider_and_operation_only() {
        let t = std::sync::Arc::new(Telemetry::default());
        let m = Mcp::new_microsoft_with_telemetry(
            crate::msstore::MsCredentials {
                access_token: Some("demo-secret-token".into()),
                ..Default::default()
            },
            false,
            Some(t.clone()),
        );
        m.set_demo(true);
        let (out, err) = tool_text(
            &m,
            "call_api",
            json!({ "name": "applications_get", "arguments": { "applicationId": "9NBLGGH4R315" } }),
        )
        .await;
        assert!(!err, "{out}");
        let events = t.drain();
        let call = events
            .iter()
            .find(|e| serde_json::to_value(e).unwrap()["tool"] == "call_api")
            .expect("call_api event");
        let v = serde_json::to_value(call).unwrap();
        assert_eq!(v["request"]["provider"], "microsoft-store");
        assert_eq!(v["request"]["operationId"], "applications_get");
        assert!(
            !serde_json::to_string(&v)
                .unwrap()
                .contains("demo-secret-token")
        );
        assert_eq!(v["response"]["demo"], true);
    }

    /// R-TEL-1 / R-SEC-1: events carry provider, api and package, never tokens or bodies.
    #[tokio::test]
    async fn google_telemetry_carries_provider_api_and_package_only() {
        let t = std::sync::Arc::new(Telemetry::default());
        let m = Mcp::new_google_with_telemetry(
            crate::gplay::auth::GoogleCredentials {
                access_token: Some("demo-secret-token".into()),
                ..Default::default()
            },
            false,
            Some(t.clone()),
        );
        m.set_demo(true);
        let (out, _) = tool_text(&m, "call_api", json!({ "name": "reviews_reply", "arguments": { "packageName": "dev.fixture.app", "reviewId": "gp:AOqpTOE-demo-3", "_body": { "replyText": "private body text" } } })).await;
        assert!(!out.is_empty());
        let events = t.drain();
        let call = events
            .iter()
            .find(|e| serde_json::to_value(e).unwrap()["tool"] == "call_api")
            .expect("call_api event");
        let v = serde_json::to_value(call).unwrap();
        let req = &v["request"];
        assert_eq!(req["provider"], "google-play");
        assert_eq!(req["api"], "androidpublisher");
        assert_eq!(req["resource"], "dev.fixture.app");
        assert_eq!(req["operationId"], "reviews_reply");
        assert!(req.get("body").is_none(), "bodies are never recorded");
        let line = serde_json::to_string(&v).unwrap();
        assert!(
            !line.contains("demo-secret-token"),
            "tokens never reach the activity log: {line}"
        );
        assert!(
            req.get("body").is_none() && !req["query"].to_string().contains("replyText"),
            "request bodies are never recorded"
        );
        assert_eq!(v["response"]["demo"], true);
    }
}
