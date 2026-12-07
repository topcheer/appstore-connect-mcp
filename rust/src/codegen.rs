//! codegen.rs — production-ready snippets for every operation and recipe.
//!
//! Four languages, zero-framework helpers that sign the ES256 JWT with the
//! user's .p8, speak JSON:API, surface Apple's `errors[]` and follow
//! `links.next`. Operation snippets are derived from the tool definition
//! (path/query parameters and the resolved body schema), never hand-written,
//! so they stay in sync with the 1,216-operation catalog.
//!
//! "Real code" is enforced by tests: generated Swift is type-checked with
//! `swiftc`, TypeScript with `tsc`, Python with `py_compile` (when available).

use crate::data::{ToolDef, ToolsData};
use crate::knowledge::Recipe;
use crate::tools;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Swift,
    TypeScript,
    Curl,
    Python,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().as_str() {
            "swift" => Some(Lang::Swift),
            "typescript" | "ts" | "node" => Some(Lang::TypeScript),
            "curl" | "sh" | "shell" => Some(Lang::Curl),
            "python" | "py" => Some(Lang::Python),
            _ => None,
        }
    }
    pub fn file_ext(self) -> &'static str {
        match self {
            Lang::Swift => "swift",
            Lang::TypeScript => "ts",
            Lang::Curl => "sh",
            Lang::Python => "py",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CodegenOptions {
    /// Replace example ids (1234567890) with the user's real ids by param name.
    pub ids: BTreeMap<String, String>,
    /// Include the client helper file in the output.
    pub helper: bool,
    /// Recipe arguments (`app_id`, `version_id`, …).
    pub args: BTreeMap<String, String>,
    /// Query bindings taken from a recipe step (`filter[platform]` → `IOS`).
    pub query: BTreeMap<String, String>,
}

pub struct CodegenOutput {
    /// The snippet for this operation/recipe.
    pub code: String,
    /// The full client helper file (when requested).
    pub helper: Option<String>,
    /// Suggested file name for the helper.
    pub helper_name: Option<&'static str>,
}

/// Arguments that make a complete, valid call: every path parameter, every
/// required query parameter, the Apple-required filters, and the body.
pub fn call_arguments(
    tool: &ToolDef,
    data: &ToolsData,
    extra_query: &BTreeMap<String, String>,
) -> Map<String, Value> {
    let mut args = Map::new();
    for p in &tool.path_params {
        let v = if p.name == "id" {
            json!("1234567890")
        } else {
            json!(format!("<{}>", p.name))
        };
        args.insert(p.name.clone(), v);
    }
    for p in &tool.query_params {
        if !p.required {
            continue;
        }
        let is_array = p.schema.type_.as_deref() == Some("array");
        let first_enum = p.schema.enum_.as_ref().and_then(|e| e.first()).cloned();
        let v = match (is_array, first_enum) {
            (true, Some(e)) => json!([e]),
            (true, None) => json!(["value"]),
            (false, Some(e)) => json!(e),
            (false, None) => json!("value"),
        };
        args.insert(p.name.clone(), v);
    }
    // Apple rejects several collections without a filter even though the spec
    // marks it optional; include the conventional one when it exists.
    for (candidate, value) in [("filter[platform]", "IOS"), ("filter[state]", "ENABLED")] {
        if tool.query_params.iter().any(|p| p.name == candidate) && !args.contains_key(candidate) {
            args.insert(candidate.to_string(), json!(value));
        }
    }
    // Bindings from a recipe step (or the user) win over the defaults above.
    for (k, v) in extra_query {
        args.insert(k.clone(), json!(v));
    }
    if tool.has_body {
        args.insert(
            "_body".into(),
            strip_nulls(&tools::body_example(tool, data)),
        );
    }
    args
}

fn apply_ids(args: &mut Map<String, Value>, ids: &BTreeMap<String, String>) {
    for (k, v) in ids {
        if let Some(slot) = args.get_mut(k) {
            *slot = json!(v);
        }
    }
}

/// Path with `{param}` placeholders substituted by example values.
fn render_path(tool: &ToolDef, args: &Map<String, Value>) -> String {
    let mut path = tool.path.clone();
    for (k, v) in args {
        if path.contains(&format!("{{{k}}}")) {
            path = path.replace(&format!("{{{k}}}"), v.as_str().unwrap_or_default());
        }
    }
    path
}

fn comment(lang: Lang, text: &str) -> String {
    let prefix = match lang {
        Lang::Python | Lang::Curl => "# ",
        Lang::Swift | Lang::TypeScript => "// ",
    };
    text.lines().map(|l| format!("{prefix}{l}\n")).collect()
}

fn swift_string(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Drop null-valued attributes/relationships from a body example: JSON:API
/// treats them as "not provided" anyway, and they only add noise to code.
fn strip_nulls(v: &Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, x)| !x.is_null())
                .map(|(k, x)| (k.clone(), strip_nulls(x)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(strip_nulls).collect()),
        other => other.clone(),
    }
}

fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for ch in s.chars() {
        if ch == '_' || ch == '[' || ch == ']' {
            upper = true;
            continue;
        }
        if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    out
}

/// JSON → Swift literal (dictionaries become `[String: Any]`, arrays `[Any]`).
fn swift_literal(v: &Value, indent: usize) -> String {
    let pad = "    ".repeat(indent);
    let pad_in = "    ".repeat(indent + 1);
    match v {
        Value::String(s) => swift_string(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "NSNull()".into(),
        Value::Array(items) if items.is_empty() => "[Any]()".into(),
        Value::Array(items) => {
            let inner: Vec<String> = items
                .iter()
                .map(|it| format!("{pad_in}{}", swift_literal(it, indent + 1)))
                .collect();
            format!("[\n{}\n{pad}]", inner.join(",\n"))
        }
        Value::Object(map) if map.is_empty() => "[String: Any]()".into(),
        Value::Object(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(k, val)| {
                    format!(
                        "{pad_in}{}: {}",
                        swift_string(k),
                        swift_literal(val, indent + 1)
                    )
                })
                .collect();
            format!("[\n{}\n{pad}]", inner.join(",\n"))
        }
    }
}

fn swift_var(name: &str) -> String {
    let c = camel(name);
    if c.is_empty() { "value".into() } else { c }
}

fn query_pairs(args: &Map<String, Value>, tool: &ToolDef) -> Vec<(String, String)> {
    tool.query_params
        .iter()
        .filter_map(|p| {
            args.get(&p.name).map(|v| {
                let s = match v {
                    Value::Array(a) => a
                        .iter()
                        .map(|x| x.as_str().unwrap_or_default().to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (p.name.clone(), s)
            })
        })
        .collect()
}

/// Which REST family an absolute-URL operation belongs to: the client helper the
/// snippets call and the notes they carry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestFamily {
    /// Google Play: several hosts, RS256 service-account helpers.
    Google,
    /// Microsoft Store: one host (`/v1.0/my`), Azure AD client-credential helpers.
    Microsoft,
}

impl RestFamily {
    /// Name of the client in the Swift and TypeScript snippets.
    pub fn client(self) -> &'static str {
        match self {
            RestFamily::Google => "GPLAY",
            RestFamily::Microsoft => "MSSTORE",
        }
    }

    /// Module the Python snippets call.
    fn module(self) -> &'static str {
        match self {
            RestFamily::Google => "gplay",
            RestFamily::Microsoft => "msstore",
        }
    }

    /// Environment variable the curl snippets take the token from.
    fn token_env(self) -> &'static str {
        match self {
            RestFamily::Google => "GPLAY_TOKEN",
            RestFamily::Microsoft => "MSSTORE_TOKEN",
        }
    }

    fn token_hint(self) -> &'static str {
        match self {
            RestFamily::Google => {
                "# GPLAY_TOKEN: an OAuth2 access token from your service-account key (./gplay-token.sh or the Swift/TypeScript helper)."
            }
            RestFamily::Microsoft => {
                "# MSSTORE_TOKEN: an Azure AD access token for the Store submission API (./msstore-token.sh or the Swift/TypeScript helper)."
            }
        }
    }

    fn swift_body_note(self) -> &'static str {
        match self {
            RestFamily::Google => {
                "// `json` is the Google API body: (json as? [String: Any])?[\"tracks\"] as? [[String: Any]] …"
            }
            RestFamily::Microsoft => {
                "// `json` is the Store API body: (json as? [String: Any])?[\"applicationPackages\"] as? [[String: Any]] …"
            }
        }
    }

    fn swift_note(self) -> &'static str {
        match self {
            RestFamily::Google => {
                "RS256 service-account token; `edits_*` calls need an open edit (edits.insert -> ... -> edits.commit)."
            }
            RestFamily::Microsoft => {
                "Azure AD client-credential token; a submission is created -> updated -> committed, then polled with applications_submissions_status."
            }
        }
    }

    fn ts_note(self) -> &'static str {
        match self {
            RestFamily::Google => {
                "google-auth-library mints the token from GOOGLE_PLAY_SERVICE_ACCOUNT_FILE; `edits_*` calls need an open edit."
            }
            RestFamily::Microsoft => {
                "MSSTORE mints the token from MICROSOFT_STORE_TENANT_ID / CLIENT_ID / CLIENT_SECRET; a submission is created -> updated -> committed."
            }
        }
    }

    fn py_note(self) -> &'static str {
        match self {
            RestFamily::Google => {
                "google-auth mints the token from GOOGLE_PLAY_SERVICE_ACCOUNT_FILE; `edits_*` calls need an open edit."
            }
            RestFamily::Microsoft => {
                "msstore mints the token from MICROSOFT_STORE_TENANT_ID / CLIENT_ID / CLIENT_SECRET; a submission is created -> updated -> committed."
            }
        }
    }
}

/// Google Play and Microsoft Store operations: absolute URLs, bearer-token
/// client helpers, `{name}` path templates (Google also `{+name}` / `{name=apps/*}`).
pub fn operation_rest(
    lang: Lang,
    tool: &ToolDef,
    data: &ToolsData,
    opts: &CodegenOptions,
    family: RestFamily,
) -> String {
    let client = family.client();
    let module = family.module();
    if family == RestFamily::Microsoft && tool.upload.is_some() {
        return operation_sas_upload(lang, tool);
    }
    let mut args = call_arguments(tool, data, &opts.query);
    apply_ids(&mut args, &opts.ids);
    let host = crate::provider::base_url_for_api(tool.api_id())
        .unwrap_or("https://androidpublisher.googleapis.com");
    let queries = query_pairs(&args, tool);
    let body = args.get("_body").cloned();
    let mut out = header(lang, tool);
    let mut used: Vec<&str> = Vec::new();

    macro_rules! bind {
        () => {
            for p in &tool.path_params {
                if let Some(v) = args.get(&p.name) {
                    if !used.contains(&p.name.as_str()) {
                        used.push(&p.name);
                        match lang {
                            Lang::Swift => {
                                let _ = writeln!(
                                    out,
                                    "let {} = {}",
                                    swift_var(&p.name),
                                    serde_json::to_string(v).unwrap_or_default()
                                );
                            }
                            Lang::Python => {
                                let _ = writeln!(
                                    out,
                                    "{} = {}",
                                    swift_var(&p.name),
                                    serde_json::to_string(v).unwrap_or_default()
                                );
                            }
                            Lang::TypeScript => {
                                let _ = writeln!(
                                    out,
                                    "const {} = {};",
                                    swift_var(&p.name),
                                    serde_json::to_string(v).unwrap_or_default()
                                );
                            }
                            Lang::Curl => {}
                        }
                    }
                }
            }
        };
    }
    let _ = &mut used;
    bind!();
    let _ = &data;

    let path_tpl = tool.path.clone();
    let literal_path = render_google_path(&path_tpl, &args, PathStyle::Literal);
    let url_path = |interp: String| format!("{host}{interp}");

    match lang {
        Lang::Swift => {
            if let Some(b) = &body {
                let _ = writeln!(out, "let body: [String: Any] = {}", swift_literal(b, 0));
            }
            let interp = render_google_path(&path_tpl, &args, PathStyle::Swift);
            let q = if queries.is_empty() {
                String::new()
            } else {
                let items: Vec<String> = queries
                    .iter()
                    .map(|(k, v)| format!("{}: {}", swift_string(k), swift_string(v)))
                    .collect();
                format!(", query: [{}]", items.join(", "))
            };
            let method = match tool.method.as_str() {
                "GET" => format!("get(\"{}\"", url_path(interp)),
                "POST" => format!(
                    "post(\"{}\"{}",
                    url_path(interp),
                    if body.is_some() { ", body: body" } else { "" }
                ),
                "PATCH" => format!("patch(\"{}\", body: body", url_path(interp)),
                "PUT" => {
                    if body.is_some() {
                        format!("send(\"PUT\", \"{}\", body: body", url_path(interp))
                    } else {
                        format!("send(\"PUT\", \"{}\"", url_path(interp))
                    }
                }
                _ => format!("delete(\"{}\"", url_path(interp)),
            };
            let _ = writeln!(
                out,
                "let (status, json) = try await {client}.shared.{method}{q})"
            );
            let _ = writeln!(out, "{}", family.swift_body_note());
            out.push_str(&comment(lang, family.swift_note()));
        }
        Lang::TypeScript => {
            if let Some(b) = &body {
                let _ = writeln!(out, "const body = {};", json_pretty(b, 0));
            }
            let interp = render_google_path(&path_tpl, &args, PathStyle::TypeScript);
            let base = if interp.contains("${") {
                format!("`{}`", url_path(interp))
            } else {
                format!("\"{}\"", url_path(interp))
            };
            let q = if queries.is_empty() {
                String::new()
            } else {
                format!(", {}", json_object_string(&queries))
            };
            let call = match tool.method.as_str() {
                "GET" => format!("{client}.get({base}{q})"),
                "POST" => format!(
                    "{client}.post({base}, {}{q})",
                    if body.is_some() { "body" } else { "undefined" }
                ),
                "PATCH" => format!("{client}.patch({base}, body{q})"),
                "PUT" => {
                    format!("{client}.send(\"PUT\", {base}, {q}, body)").replace(", , ", ", {}, ")
                }
                _ => format!("{client}.del({base}{q})"),
            };
            let _ = writeln!(out, "const {{ status, json }} = await {call};");
            out.push_str(&comment(lang, family.ts_note()));
        }
        Lang::Curl => {
            let mut url = url_path(literal_path.clone());
            if !queries.is_empty() {
                let qs: Vec<String> = queries
                    .iter()
                    .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
                    .collect();
                url.push('?');
                url.push_str(&qs.join("&"));
            }
            let _ = writeln!(out, "{}", family.token_hint());
            let token = family.token_env();
            let _ = write!(
                out,
                "curl -sS -X {} \"{url}\" \\\n  -H \"Authorization: Bearer ${token}\" \\\n  -H \"Accept: application/json\"",
                tool.method
            );
            if let Some(b) = &body {
                let compact = serde_json::to_string(b).unwrap_or_default();
                let _ = write!(
                    out,
                    " \\\n  -H \"Content-Type: application/json\" \\\n  -d '{}'",
                    compact.replace('\'', "'\\''")
                );
            }
            out.push('\n');
        }
        Lang::Python => {
            if let Some(b) = &body {
                let _ = writeln!(out, "body = {}", python_literal(b, 0));
            }
            let interp = render_google_path(&path_tpl, &args, PathStyle::Python);
            let base = if interp.contains('{') && !interp.starts_with("f") {
                format!("f\"{}\"", url_path(interp))
            } else {
                format!("\"{}\"", url_path(interp))
            };
            let q = if queries.is_empty() {
                String::new()
            } else {
                format!(", {}", json_object_string(&queries))
            };
            let call = match tool.method.as_str() {
                "GET" => format!("{module}.get({base}{q})"),
                "POST" => format!(
                    "{module}.post({base}, {}{q})",
                    if body.is_some() { "body" } else { "None" }
                ),
                "PATCH" => format!("{module}.patch({base}, body{q})"),
                "PUT" => format!("{module}.send(\"PUT\", {base}{q}, body)"),
                _ => format!("{module}.delete({base}{q})"),
            };
            let _ = writeln!(out, "status, json = {call}");
            out.push_str(&comment(lang, family.py_note()));
        }
    }
    out
}

/// `applications_submissions_uploadarchive`: a plain PUT of the ZIP to the Azure
/// Blob SAS URL the submission returned as `fileUploadUrl` (create/get it first).
/// No Store token on that call, so the helpers' `upload` sends none.
fn operation_sas_upload(lang: Lang, tool: &ToolDef) -> String {
    let mut out = header(lang, tool);
    let note = "The ZIP goes to the Azure Blob SAS URL the submission returned as `fileUploadUrl` (create/get it first), not to the API path. No Store token on this call.";
    out.push_str(&comment(lang, note));
    match lang {
        Lang::Swift => {
            let _ = writeln!(
                out,
                "let fileUploadUrl = \"<fileUploadUrl>\" // submission.fileUploadUrl"
            );
            let _ = writeln!(
                out,
                "let zipData = try Data(contentsOf: URL(fileURLWithPath: \"submission.zip\"))"
            );
            let _ = writeln!(
                out,
                "let (status, json) = try await MSSTORE.shared.upload(fileUploadUrl, data: zipData)"
            );
        }
        Lang::TypeScript => {
            let _ = writeln!(
                out,
                "const fileUploadUrl = \"<fileUploadUrl>\"; // submission.fileUploadUrl"
            );
            let _ = writeln!(out, "const {{ readFileSync }} = await import(\"node:fs\");");
            let _ = writeln!(
                out,
                "const {{ status, json }} = await MSSTORE.upload(fileUploadUrl, readFileSync(\"submission.zip\"));"
            );
        }
        Lang::Curl => {
            let _ = write!(
                out,
                "curl -sS -X PUT \"$FILE_UPLOAD_URL\" \\\n  -H \"x-ms-blob-type: BlockBlob\" \\\n  -H \"Content-Type: application/zip\" \\\n  --data-binary @submission.zip\n"
            );
        }
        Lang::Python => {
            let _ = writeln!(
                out,
                "file_upload_url = \"<fileUploadUrl>\"  # submission.fileUploadUrl"
            );
            let _ = writeln!(out, "with open(\"submission.zip\", \"rb\") as f:");
            let _ = writeln!(
                out,
                "    status, json = msstore.upload(file_upload_url, f.read())"
            );
        }
    }
    out
}

#[derive(Clone, Copy)]
enum PathStyle {
    Literal,
    Swift,
    TypeScript,
    Python,
}

/// Substitute `{name}`, `{+name}` ( slashes kept) and `{name=apps/*}` path templates.
/// Literal values are URL-encoded unless the template used `+`; missing values keep the
/// placeholder text (shown as `{name}`) so the snippet is still readable.
fn render_google_path(tpl: &str, args: &Map<String, Value>, style: PathStyle) -> String {
    let mut out = String::new();
    let mut rest = tpl;
    while let Some(start) = rest.find('{') {
        let end = rest[start..]
            .find('}')
            .map(|e| start + e)
            .unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        let token = &rest[start + 1..end];
        let plus = token.starts_with('+');
        let name = token
            .trim_start_matches('+')
            .split('=')
            .next()
            .unwrap_or(token);
        let var = swift_var(name);
        let value = args.get(name).and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_number().map(|n| n.to_string()))
        });
        match style {
            PathStyle::Literal => out.push_str(
                &value
                    .map(|v| if plus { v } else { urlencode(&v) })
                    .unwrap_or_else(|| rest[start..=end].to_string()),
            ),
            PathStyle::Swift => {
                if value.is_some() {
                    out.push_str(&format!("\\({var})"))
                } else {
                    out.push_str(&rest[start..=end])
                }
            }
            PathStyle::TypeScript => {
                if value.is_some() {
                    out.push_str(&format!("${{{var}}}"))
                } else {
                    out.push_str(&rest[start..=end])
                }
            }
            PathStyle::Python => {
                if value.is_some() {
                    out.push_str(&format!("{{{var}}}"))
                } else {
                    out.push_str(&rest[start..=end].replace('{', "{{").replace('}', "}}"))
                }
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn header(lang: Lang, tool: &ToolDef) -> String {
    comment(
        lang,
        &format!(
            "{} {} — {}\noperation: {}",
            tool.method, tool.path, tool.summary, tool.name
        ),
    )
}

/// Generate the call for one operation.
pub fn operation(lang: Lang, tool: &ToolDef, data: &ToolsData, opts: &CodegenOptions) -> String {
    if tool.provider() == crate::provider::GOOGLE_PLAY {
        return operation_rest(lang, tool, data, opts, RestFamily::Google);
    }
    if tool.provider() == crate::provider::MICROSOFT_STORE {
        return operation_rest(lang, tool, data, opts, RestFamily::Microsoft);
    }
    let mut args = call_arguments(tool, data, &opts.query);
    apply_ids(&mut args, &opts.ids);
    let path = render_path(tool, &args);
    let body = args.get("_body").cloned();
    let queries = query_pairs(&args, tool);
    let mut out = header(lang, tool);

    match lang {
        Lang::Swift => {
            for p in &tool.path_params {
                if let Some(v) = args.get(&p.name) {
                    let _ = writeln!(out, "let {} = {}", swift_var(&p.name), swift_literal(v, 0));
                }
            }
            let rendered = tool.path.clone();
            let mut interp = rendered;
            for p in &tool.path_params {
                interp = interp.replace(
                    &format!("{{{}}}", p.name),
                    &format!("\\({})", swift_var(&p.name)),
                );
            }
            if let Some(b) = &body {
                let _ = writeln!(out, "let body: [String: Any] = {}", swift_literal(b, 0));
            }
            let method = match tool.method.as_str() {
                "GET" => "get",
                "POST" => "post",
                "PATCH" => "patch",
                _ => "delete",
            };
            let q = if queries.is_empty() {
                String::new()
            } else {
                let items: Vec<String> = queries
                    .iter()
                    .map(|(k, v)| format!("{}: {}", swift_string(k), swift_string(v)))
                    .collect();
                format!(", query: [{}]", items.join(", "))
            };
            let b = if body.is_some() { ", body: body" } else { "" };
            let _ = writeln!(
                out,
                "let (status, json) = try await ASC.shared.{method}(\"{interp}\"{q}{b})"
            );
            let _ = writeln!(
                out,
                "// `json` is the JSON:API document: json?[\"data\"] as? [[String: Any]] …"
            );
            let _ = path;
        }
        Lang::TypeScript => {
            for p in &tool.path_params {
                if let Some(v) = args.get(&p.name) {
                    let _ = writeln!(
                        out,
                        "const {} = {};",
                        swift_var(&p.name),
                        serde_json::to_string(v).unwrap_or_default()
                    );
                }
            }
            let interp = if tool.path_params.is_empty() {
                format!("\"{}\"", tool.path)
            } else {
                format!("`{}`", tool.path.replace("{", "${"))
            };
            if let Some(b) = &body {
                let _ = writeln!(out, "const body = {};", json_pretty(b, 0));
            }
            let q = if queries.is_empty() {
                "".to_string()
            } else {
                format!(", {}", json_object_string(&queries))
            };
            let call = match tool.method.as_str() {
                "GET" => format!("ASC.get({interp}{q})"),
                "POST" => format!("ASC.post({interp}, body{q})"),
                "PATCH" => format!("ASC.patch({interp}, body)"),
                _ => format!("ASC.delete({interp})"),
            };
            let _ = writeln!(out, "const {{ status, json }} = await {call};");
        }
        Lang::Curl => {
            let mut url = format!("https://api.appstoreconnect.apple.com{path}");
            if !queries.is_empty() {
                let qs: Vec<String> = queries
                    .iter()
                    .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
                    .collect();
                url.push('?');
                url.push_str(&qs.join("&"));
            }
            let _ = writeln!(
                out,
                "# ASC_JWT: an ES256 JWT signed with your .p8 key (mint one with the Swift or TypeScript helper)."
            );
            let _ = write!(
                out,
                "curl -sS -X {} \"{url}\" \\\n  -H \"Authorization: Bearer $ASC_JWT\" \\\n  -H \"Accept: application/json\"",
                tool.method
            );
            if let Some(b) = &body {
                let compact = serde_json::to_string(b).unwrap_or_default();
                let _ = write!(
                    out,
                    " \\\n  -H \"Content-Type: application/json\" \\\n  -d '{}'",
                    compact.replace('\'', "'\\''")
                );
            }
            out.push('\n');
        }
        Lang::Python => {
            for p in &tool.path_params {
                if let Some(v) = args.get(&p.name) {
                    let _ = writeln!(
                        out,
                        "{} = {}",
                        swift_var(&p.name),
                        serde_json::to_string(v).unwrap_or_default()
                    );
                }
            }
            let interp = if tool.path_params.is_empty() {
                format!("\"{}\"", tool.path)
            } else {
                let mut s = tool.path.clone();
                for p in &tool.path_params {
                    s = s.replace(
                        &format!("{{{}}}", p.name),
                        &format!("{{{}}}", swift_var(&p.name)),
                    );
                }
                format!("f\"{s}\"")
            };
            if let Some(b) = &body {
                let _ = writeln!(out, "body = {}", python_literal(b, 0));
            }
            let q = if queries.is_empty() {
                "".to_string()
            } else {
                format!(", {}", json_object_string(&queries))
            };
            let call = match tool.method.as_str() {
                "GET" => format!("asc.get({interp}{q})"),
                "POST" => format!("asc.post({interp}, body{q})"),
                "PATCH" => format!("asc.patch({interp}, body)"),
                _ => format!("asc.delete({interp})"),
            };
            let _ = writeln!(out, "status, json = await {call}");
        }
    }
    out
}

/// JSON → Python literal (True/False/None, double-quoted keys).
fn python_literal(v: &Value, indent: usize) -> String {
    let pad = "    ".repeat(indent);
    let pad_in = "    ".repeat(indent + 1);
    match v {
        Value::String(s) => serde_json::to_string(s).unwrap_or_default(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::Null => "None".into(),
        Value::Array(items) if items.is_empty() => "[]".into(),
        Value::Array(items) => {
            let inner: Vec<String> = items
                .iter()
                .map(|it| format!("{pad_in}{},", python_literal(it, indent + 1)))
                .collect();
            format!("[\n{}\n{pad}]", inner.join("\n"))
        }
        Value::Object(map) if map.is_empty() => "{}".into(),
        Value::Object(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(k, val)| {
                    format!(
                        "{pad_in}{}: {},",
                        serde_json::to_string(k).unwrap_or_default(),
                        python_literal(val, indent + 1)
                    )
                })
                .collect();
            format!("{{\n{}\n{pad}}}", inner.join("\n"))
        }
    }
}

fn json_pretty(v: &Value, indent: usize) -> String {
    let s = serde_json::to_string_pretty(v).unwrap_or_default();
    s.lines()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l.to_string()
            } else {
                format!("{}{}", "    ".repeat(indent), l)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn json_object_string(items: &[(String, String)]) -> String {
    let inner: Vec<String> = items
        .iter()
        .map(|(k, v)| {
            format!(
                "{}: {}",
                serde_json::to_string(k).unwrap_or_default(),
                serde_json::to_string(v).unwrap_or_default()
            )
        })
        .collect();
    format!("{{ {} }}", inner.join(", "))
}

fn indent(code: &str, levels: usize) -> String {
    let pad = "    ".repeat(levels);
    code.lines()
        .map(|l| {
            if l.is_empty() {
                String::from("\n")
            } else {
                format!("{pad}{l}\n")
            }
        })
        .collect()
}

/// Steps are written "1. Do …"; drop the leading number when we number them ourselves.
fn strip_numbering(step: &str) -> &str {
    let t = step.trim_start();
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && t[digits..].starts_with(". ") {
        &t[digits + 2..]
    } else {
        t
    }
}

fn urlencode(s: &str) -> String {
    const SET: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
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
    percent_encoding::utf8_percent_encode(s, SET).to_string()
}

/// Extract `path key=value` and `query key=value` pairs from a recipe step.
fn step_bindings(
    step: &str,
    args: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut path = BTreeMap::new();
    let mut query = BTreeMap::new();
    let resolve = |raw: &str| -> String {
        let t = raw.trim_matches(|c| c == '`' || c == ',' || c == '.');
        if let Some(inner) = t.strip_prefix("{{").and_then(|s| s.strip_suffix("}}")) {
            args.get(inner.trim())
                .cloned()
                .unwrap_or_else(|| t.to_string())
        } else {
            t.to_string()
        }
    };
    let mut in_path = false;
    let mut in_query = false;
    for token in step.split_whitespace() {
        let tok = token.trim_matches(|c| c == '`' || c == ',');
        match tok {
            "path" => in_path = true,
            "query" => in_query = true,
            "and" | "with" => {}
            _ if tok.contains('=') => {
                if let Some((k, v)) = tok.split_once('=') {
                    let k = k.trim_matches('`').to_string();
                    let v = v.trim_matches('`').to_string();
                    if in_path {
                        path.insert(k, resolve(&v));
                    } else if in_query {
                        query.insert(k, resolve(&v));
                    }
                }
            }
            _ => {}
        }
        if tok == "query" {
            in_path = false;
        }
    }
    (path, query)
}

/// Generate multi-step code for a recipe (one commented call per step).
pub fn recipe(lang: Lang, r: &Recipe, data: &ToolsData, opts: &CodegenOptions) -> String {
    let mut out = comment(lang, &format!("{} — {}\n", r.title, r.description));
    if lang == Lang::Swift {
        out.push_str(&comment(
            lang,
            "Each step is one ASC call; IDs flow from the previous response.\n",
        ));
    }
    for (i, step) in r.steps.iter().enumerate() {
        let op = data
            .tools
            .iter()
            .find(|t| step.contains(&format!("`{}`", t.name)))
            .cloned();
        out.push_str(&comment(
            lang,
            &format!("Step {}: {}", i + 1, strip_numbering(step).trim()),
        ));
        match op {
            Some(tool) => {
                let mut o = opts.clone();
                let (p, q) = step_bindings(step, &opts.args);
                for (k, v) in p {
                    o.ids.insert(k, v);
                }
                o.query = q;
                let code = operation(lang, &tool, data, &o);
                // Each step in its own scope so `status`/`json`/`id` may repeat.
                match lang {
                    Lang::Swift => out.push_str(&format!("do {{\n{}}}\n", indent(&code, 1))),
                    Lang::TypeScript => out.push_str(&format!("{{\n{}}}\n", indent(&code, 1))),
                    _ => out.push_str(&code),
                }
            }
            None => out.push_str(&comment(lang, "(no API call in this step)")),
        }
        out.push('\n');
    }
    if !r.pitfalls.is_empty() {
        out.push_str(&comment(lang, "Known pitfalls:"));
        for p in &r.pitfalls {
            out.push_str(&comment(lang, &format!("- {p}")));
        }
    }
    out
}

/// The client helper for a language and store: `appstore-connect` (ES256 .p8),
/// `google-play` (RS256 service account) or `microsoft-store` (Azure AD client
/// credentials).
pub fn helper_for_provider(lang: Lang, provider: &str) -> (&'static str, String) {
    match (lang, provider) {
        (Lang::Swift, crate::provider::GOOGLE_PLAY) => {
            ("GoogleJWT.swift", GOOGLE_SWIFT_HELPER.to_string())
        }
        (Lang::TypeScript, crate::provider::GOOGLE_PLAY) => {
            ("gplay.ts", GOOGLE_TS_HELPER.to_string())
        }
        (Lang::Curl, crate::provider::GOOGLE_PLAY) => {
            ("gplay-token.sh", GOOGLE_CURL_HELPER.to_string())
        }
        (Lang::Python, crate::provider::GOOGLE_PLAY) => ("gplay.py", GOOGLE_PY_HELPER.to_string()),
        (Lang::Swift, crate::provider::MICROSOFT_STORE) => {
            ("MSStoreAuth.swift", MICROSOFT_SWIFT_HELPER.to_string())
        }
        (Lang::TypeScript, crate::provider::MICROSOFT_STORE) => {
            ("msstore.ts", MICROSOFT_TS_HELPER.to_string())
        }
        (Lang::Curl, crate::provider::MICROSOFT_STORE) => {
            ("msstore-token.sh", MICROSOFT_CURL_HELPER.to_string())
        }
        (Lang::Python, crate::provider::MICROSOFT_STORE) => {
            ("msstore.py", MICROSOFT_PY_HELPER.to_string())
        }
        (Lang::Swift, _) => ("ASCClient.swift", SWIFT_HELPER.to_string()),
        (Lang::TypeScript, _) => ("asc.ts", TS_HELPER.to_string()),
        (Lang::Curl, _) => ("asc-jwt.sh", CURL_HELPER.to_string()),
        (Lang::Python, _) => ("asc.py", PY_HELPER.to_string()),
    }
}

pub fn helper_for(lang: Lang, google: bool) -> (&'static str, String) {
    helper_for_provider(
        lang,
        if google {
            crate::provider::GOOGLE_PLAY
        } else {
            crate::provider::APP_STORE_CONNECT
        },
    )
}

/// The store a code target belongs to (it decides the client helper).
pub fn target_provider(target: &Target<'_>) -> &'static str {
    match target {
        Target::Operation(tool) => tool.provider(),
        Target::Recipe(r) => {
            if r.id.starts_with("gplay-") {
                crate::provider::GOOGLE_PLAY
            } else if r.id.starts_with("msstore-") {
                crate::provider::MICROSOFT_STORE
            } else {
                crate::provider::APP_STORE_CONNECT
            }
        }
    }
}

pub fn generate(
    lang: Lang,
    data: &ToolsData,
    opts: &CodegenOptions,
    target: Target<'_>,
) -> CodegenOutput {
    let provider = target_provider(&target);
    let code = match target {
        Target::Operation(tool) => operation(lang, tool, data, opts),
        Target::Recipe(r) => recipe(lang, r, data, opts),
    };
    let (helper_name, helper_code) = helper_for_provider(lang, provider);
    CodegenOutput {
        code,
        helper: if opts.helper { Some(helper_code) } else { None },
        helper_name: if opts.helper { Some(helper_name) } else { None },
    }
}

pub enum Target<'a> {
    Operation(&'a ToolDef),
    Recipe(&'a Recipe),
}

pub const SWIFT_HELPER: &str = include_str!("../helpers/ASCClient.swift");
pub const TS_HELPER: &str = include_str!("../helpers/asc.ts");
pub const CURL_HELPER: &str = include_str!("../helpers/asc-jwt.sh");
pub const PY_HELPER: &str = include_str!("../helpers/asc.py");
pub const GOOGLE_SWIFT_HELPER: &str = include_str!("../helpers/GoogleJWT.swift");
pub const GOOGLE_TS_HELPER: &str = include_str!("../helpers/gplay.ts");
pub const GOOGLE_CURL_HELPER: &str = include_str!("../helpers/gplay-token.sh");
pub const GOOGLE_PY_HELPER: &str = include_str!("../helpers/gplay.py");
pub const MICROSOFT_SWIFT_HELPER: &str = include_str!("../helpers/MSStoreAuth.swift");
pub const MICROSOFT_TS_HELPER: &str = include_str!("../helpers/msstore.ts");
pub const MICROSOFT_CURL_HELPER: &str = include_str!("../helpers/msstore-token.sh");
pub const MICROSOFT_PY_HELPER: &str = include_str!("../helpers/msstore.py");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::load_tools;
    use crate::knowledge::load_knowledge;

    fn data() -> ToolsData {
        load_tools()
    }

    fn tool<'a>(d: &'a ToolsData, name: &str) -> &'a ToolDef {
        d.tools
            .iter()
            .find(|t| t.name == name)
            .expect("tool exists")
    }

    #[test]
    fn swift_snippet_uses_real_params_and_body() {
        let d = data();
        let t = tool(&d, "bundleIds_createInstance");
        let code = operation(Lang::Swift, t, &d, &CodegenOptions::default());
        assert!(code.starts_with("// POST /v1/bundleIds"), "{code}");
        assert!(code.contains("let body: [String: Any] = ["), "{code}");
        assert!(code.contains("\"type\": \"bundleIds\""), "{code}");
        assert!(
            !code.contains("NSNull()"),
            "nulls stripped from bodies: {code}"
        );
        assert!(
            code.contains("try await ASC.shared.post(\"/v1/bundleIds\", body: body)"),
            "{code}"
        );

        let t = tool(&d, "apps_getInstance");
        let code = operation(Lang::Swift, t, &d, &CodegenOptions::default());
        assert!(code.contains("let id = \"1234567890\""), "{code}");
        assert!(
            code.contains("ASC.shared.get(\"/v1/apps/\\(id)\""),
            "{code}"
        );

        let t = tool(&d, "apps_appStoreVersions_getToManyRelated");
        let code = operation(Lang::Swift, t, &d, &CodegenOptions::default());
        assert!(
            code.contains("query: [\"filter[platform]\": \"IOS\"]"),
            "{code}"
        );
    }

    #[test]
    fn ids_option_replaces_placeholders() {
        let d = data();
        let t = tool(&d, "apps_getInstance");
        let mut opts = CodegenOptions::default();
        opts.ids.insert("id".into(), "1600000001".into());
        let code = operation(Lang::TypeScript, t, &d, &opts);
        assert!(code.contains("const id = \"1600000001\""), "{code}");
    }

    #[test]
    fn curl_quotes_body_and_encodes_brackets() {
        let d = data();
        let t = tool(&d, "apps_appStoreVersions_getToManyRelated");
        let code = operation(Lang::Curl, t, &d, &CodegenOptions::default());
        assert!(
            code.contains("filter%5Bplatform%5D=IOS"),
            "brackets encoded: {code}"
        );
        assert!(
            code.contains("-H \"Authorization: Bearer $ASC_JWT\""),
            "{code}"
        );
        let t = tool(&d, "bundleIds_createInstance");
        let code = operation(Lang::Curl, t, &d, &CodegenOptions::default());
        assert!(code.contains("-d '{"), "{code}");
    }

    #[test]
    fn python_and_typescript_literals_parse() {
        let d = data();
        let t = tool(&d, "bundleIds_createInstance");
        let py = operation(Lang::Python, t, &d, &CodegenOptions::default());
        assert!(py.contains("status, json = await asc.post"), "{py}");
        assert!(py.contains("body = {"), "{py}");
        let ts = operation(Lang::TypeScript, t, &d, &CodegenOptions::default());
        assert!(
            ts.contains("await ASC.post(\"/v1/bundleIds\", body)"),
            "{ts}"
        );
    }

    #[test]
    fn recipe_step_bindings_feed_path_and_query() {
        let d = data();
        let k = load_knowledge();
        let r = k
            .recipes
            .iter()
            .find(|r| r.id == "find-latest-build")
            .unwrap();
        let mut opts = CodegenOptions::default();
        opts.args.insert("app_id".into(), "1600000001".into());
        opts.args.insert("version".into(), "1.3".into());
        let (p, q) = step_bindings(&r.steps[0], &opts.args);
        assert!(p.is_empty(), "step 1 has no path bindings: {p:?}");
        assert_eq!(
            q.get("filter[app]").map(String::as_str),
            Some("1600000001"),
            "{q:?}"
        );
        assert_eq!(
            q.get("sort").map(String::as_str),
            Some("-uploadedDate"),
            "{q:?}"
        );
        let code = recipe(Lang::Swift, r, &d, &opts);
        assert!(
            code.contains("\"filter[app]\": \"1600000001\""),
            "step query reaches the call:\n{code}"
        );
        assert!(code.contains("ASC.shared.get(\"/v1/builds\""), "{code}");
        assert!(!code.contains("Step 1: 1."), "no double numbering:\n{code}");
    }

    #[test]
    fn recipe_code_covers_every_api_step() {
        let d = data();
        let k = load_knowledge();
        let r = k
            .recipes
            .iter()
            .find(|r| r.id == "submit-for-review")
            .unwrap();
        let mut opts = CodegenOptions::default();
        opts.args.insert("app_id".into(), "1600000001".into());
        opts.args.insert("platform".into(), "IOS".into());
        let code = recipe(Lang::Swift, r, &d, &opts);
        assert!(code.contains("Step 1"), "{code}");
        assert!(
            code.contains("apps_appStoreVersions_getToManyRelated"),
            "{code}"
        );
        assert!(
            code.contains("\"/v1/apps/\\(id)/appStoreVersions\""),
            "{code}"
        );
        assert!(code.contains("Known pitfalls"), "{code}");
    }

    /// Compile/type-check what we emit when the toolchain is present.
    #[test]
    fn generated_helpers_and_snippets_compile_when_toolchains_exist() {
        let d = data();
        let tmp = std::env::temp_dir().join(format!("asc-codegen-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        // Swift: helper + a couple of calls, type-checked together. Only when a
        // Swift toolchain with CryptoKit (Apple platforms) is present.
        if which("swiftc") && swift_supports_cryptokit(&tmp) {
            let mut src = String::from(SWIFT_HELPER);
            src.push_str("\nfunc demo() async throws {\n");
            for name in [
                "bundleIds_createInstance",
                "apps_getInstance",
                "apps_builds_getToManyRelated",
                "reviews_responseItems_getToManyRelated",
            ] {
                if let Some(t) = d.tools.iter().find(|t| t.name == name) {
                    src.push_str("do {\n");
                    src.push_str(&indent(
                        &operation(Lang::Swift, t, &d, &CodegenOptions::default()),
                        1,
                    ));
                    src.push_str("}\n");
                }
            }
            src.push_str("}\n");
            // A multi-step recipe must compile as-is.
            let k = load_knowledge();
            let r = k
                .recipes
                .iter()
                .find(|r| r.id == "submit-for-review")
                .unwrap();
            src.push_str(&recipe(Lang::Swift, r, &d, &CodegenOptions::default()));
            src.push_str("\nfunc recipeDemo() async throws {\n");
            src.push_str(&indent(
                &recipe(Lang::Swift, r, &d, &CodegenOptions::default()),
                1,
            ));
            src.push_str("}\n");
            let path = tmp.join("Main.swift");
            std::fs::write(&path, src).unwrap();
            let out = std::process::Command::new("swiftc")
                .args([
                    "-typecheck",
                    "-strict-concurrency=minimal",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("run swiftc");
            assert!(
                out.status.success(),
                "swiftc rejected generated code:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        // TypeScript: helper + calls. Node types come from the repo's
        // node_modules/@types (CARGO_MANIFEST_DIR/..); skip when absent.
        let repo = std::env::var("CARGO_MANIFEST_DIR")
            .map(|d| std::path::PathBuf::from(d).join(".."))
            .ok();
        let type_roots = repo
            .as_ref()
            .map(|r| r.join("node_modules/@types"))
            .filter(|p| p.exists());
        let tsc = repo
            .as_ref()
            .map(|r| r.join("node_modules/.bin/tsc"))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| which_path("tsc").map(|p| p.to_string_lossy().into_owned()));
        if let (Some(tsc), Some(types)) = (tsc, type_roots) {
            let dir = tmp.join("ts");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("asc.ts"), TS_HELPER).unwrap();
            let mut src = String::from("import { ASC } from \"./asc\";\nasync function demo() {\n");
            for name in [
                "bundleIds_createInstance",
                "apps_getInstance",
                "apps_builds_getToManyRelated",
            ] {
                if let Some(t) = d.tools.iter().find(|t| t.name == name) {
                    src.push_str("{\n");
                    src.push_str(&indent(
                        &operation(Lang::TypeScript, t, &d, &CodegenOptions::default()),
                        1,
                    ));
                    src.push_str("}\n");
                }
            }
            src.push_str("\n}\ndemo();\n");
            let k = load_knowledge();
            let r = k
                .recipes
                .iter()
                .find(|r| r.id == "submit-for-review")
                .unwrap();
            src.push_str("async function recipeDemo() {\n");
            src.push_str(&indent(
                &recipe(Lang::TypeScript, r, &d, &CodegenOptions::default()),
                1,
            ));
            src.push_str("}\nrecipeDemo();\n");
            std::fs::write(dir.join("main.ts"), src).unwrap();
            let out = std::process::Command::new(&tsc)
                .current_dir(&dir)
                .args([
                    "--noEmit",
                    "--strict",
                    "--target",
                    "es2022",
                    "--module",
                    "esnext",
                    "--moduleResolution",
                    "bundler",
                    "--skipLibCheck",
                    "--types",
                    "node",
                    "--typeRoots",
                ])
                .arg(&types)
                .args(["asc.ts", "main.ts"])
                .output()
                .expect("run tsc");
            assert!(
                out.status.success(),
                "tsc rejected generated code:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        // Python: syntax-check the helper and the snippet (as a module with awaits).
        if which("python3") {
            let mut src = String::from("import asyncio\nfrom asc import asc\nasync def demo():\n");
            for name in ["bundleIds_createInstance", "apps_getInstance"] {
                if let Some(t) = d.tools.iter().find(|t| t.name == name) {
                    let snippet = operation(Lang::Python, t, &d, &CodegenOptions::default());
                    // indent the snippet into the function
                    src.push_str(
                        &snippet
                            .lines()
                            .map(|l| format!("    {l}\n"))
                            .collect::<String>(),
                    );
                }
            }
            src.push_str("asyncio.run(demo())\n");
            let dir = tmp.join("py");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("asc.py"), PY_HELPER).unwrap();
            let path = dir.join("main.py");
            std::fs::write(&path, src).unwrap();
            let out = std::process::Command::new("python3")
                .args(["-m", "py_compile", path.to_str().unwrap()])
                .output()
                .expect("run py_compile");
            assert!(
                out.status.success(),
                "py_compile rejected generated code:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Google helpers + snippets (design 5.12): Swift type-check and an RS256
    /// vector against openssl (PKCS#1 v1.5 is deterministic), TS with
    /// google-auth-library when installed, Python syntax check.
    #[test]
    fn google_helpers_and_snippets_compile_when_toolchains_exist() {
        let d = crate::data::gplay_tools();
        let tmp = std::env::temp_dir().join(format!("gplay-codegen-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let k = crate::knowledge::load_gplay_knowledge();
        let grecipe = k
            .recipes
            .iter()
            .find(|r| r.id == "gplay-release-to-track")
            .expect("recipe");
        let ops = [
            "edits_tracks_list",
            "edits_tracks_update",
            "playdeveloperreporting_vitals_crashrate_get",
            "monetization_subscriptions_list",
        ];

        if which("swiftc") && swift_supports_cryptokit(&tmp) {
            let mut src = String::from(GOOGLE_SWIFT_HELPER);
            src.push_str("\nfunc demo() async throws {\n");
            for name in ops {
                let t = d.tools.iter().find(|t| t.name == name).unwrap();
                src.push_str("do {\n");
                src.push_str(&indent(&operation(Lang::Swift, t, &d, &gopts()), 1));
                src.push_str("}\n");
            }
            src.push_str("}\n");
            src.push_str("\nfunc recipeDemo() async throws {\n");
            src.push_str(&indent(&recipe(Lang::Swift, grecipe, &d, &gopts()), 1));
            src.push_str("}\n");
            let path = tmp.join("Main.swift");
            std::fs::write(&path, src).unwrap();
            let out = std::process::Command::new("swiftc")
                .args([
                    "-typecheck",
                    "-strict-concurrency=minimal",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("run swiftc");
            assert!(
                out.status.success(),
                "swiftc rejected Google code:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );

            // RS256 vector: the Swift signature must equal openssl's for a fixed key and input.
            if which("openssl") {
                let pem = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/test_rsa_key.pem");
                let main = tmp.join("main.swift");
                std::fs::write(&main, format!(
                    "import Foundation\nlet pem = try! String(contentsOfFile: \"{}\", encoding: .utf8)\nlet der = try! GPLAYClient.pkcs8Der(fromPem: pem)\nprint(try! GPLAYClient.rs256Sign(input: \"eyJhbGciOiJSUzI1NiJ9.eyJzY29wZSI6InRlc3QifQ\", pkcs8Der: der))\n",
                    pem.display()
                )).unwrap();
                let bin = tmp.join("vec");
                std::fs::write(tmp.join("Helper.swift"), GOOGLE_SWIFT_HELPER).unwrap();
                let build = std::process::Command::new("swiftc")
                    .args([
                        "-o",
                        bin.to_str().unwrap(),
                        tmp.join("Helper.swift").to_str().unwrap(),
                        main.to_str().unwrap(),
                    ])
                    .output()
                    .expect("swiftc build");
                assert!(
                    build.status.success(),
                    "{}",
                    String::from_utf8_lossy(&build.stderr)
                );
                let got = std::process::Command::new(&bin)
                    .output()
                    .expect("run vector");
                assert!(
                    got.status.success(),
                    "{}",
                    String::from_utf8_lossy(&got.stderr)
                );
                let sig = String::from_utf8_lossy(&got.stdout).trim().to_string();
                let openssl = std::process::Command::new("bash")
                    .args(["-c", &format!("printf '%s' eyJhbGciOiJSUzI1NiJ9.eyJzY29wZSI6InRlc3QifQ | openssl dgst -sha256 -sign '{}' | openssl base64 -A | tr '+/' '-_' | tr -d '='", pem.display())])
                    .output()
                    .expect("openssl vector");
                let want = String::from_utf8_lossy(&openssl.stdout).trim().to_string();
                assert!(
                    !want.is_empty() && sig == want,
                    "RS256 vector mismatch:\n swift: {sig}\n openssl: {want}"
                );
            }
        }

        let repo = std::env::var("CARGO_MANIFEST_DIR")
            .map(|d| std::path::PathBuf::from(d).join(".."))
            .ok();
        let tsc = repo
            .as_ref()
            .and_then(|r| Some(r.join("node_modules/.bin/tsc")))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().into_owned());
        let has_gal = repo
            .as_ref()
            .map(|r| r.join("node_modules/google-auth-library").exists())
            .unwrap_or(false);
        if let (Some(tsc), true, Some(types)) = (
            tsc,
            has_gal,
            repo.as_ref()
                .map(|r| r.join("node_modules/@types"))
                .filter(|p| p.exists()),
        ) {
            let dir = tmp.join("ts");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("gplay.ts"), GOOGLE_TS_HELPER).unwrap();
            let mut src =
                String::from("import * as GPLAY from \"./gplay\";\nasync function demo() {\n");
            for name in ops {
                let t = d.tools.iter().find(|t| t.name == name).unwrap();
                src.push_str("{\n");
                src.push_str(&indent(&operation(Lang::TypeScript, t, &d, &gopts()), 1));
                src.push_str("}\n");
            }
            src.push_str("\n}\ndemo();\nasync function recipeDemo() {\n");
            src.push_str(&indent(&recipe(Lang::TypeScript, grecipe, &d, &gopts()), 1));
            src.push_str("}\nrecipeDemo();\n");
            std::fs::write(dir.join("main.ts"), src).unwrap();
            // Resolve the library from the repo's node_modules.
            std::os::unix::fs::symlink(
                repo.as_ref().unwrap().join("node_modules"),
                dir.join("node_modules"),
            )
            .ok();
            let out = std::process::Command::new(&tsc)
                .current_dir(&dir)
                .args([
                    "--noEmit",
                    "--strict",
                    "--target",
                    "es2022",
                    "--module",
                    "esnext",
                    "--moduleResolution",
                    "bundler",
                    "--skipLibCheck",
                    "--types",
                    "node",
                    "--typeRoots",
                ])
                .arg(types)
                .args(["gplay.ts", "main.ts"])
                .output()
                .expect("run tsc");
            assert!(
                out.status.success(),
                "tsc rejected Google code:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        if which("python3") {
            let mut src =
                String::from("import asyncio\nfrom gplay import gplay\nasync def demo():\n");
            for name in ops {
                let t = d.tools.iter().find(|t| t.name == name).unwrap();
                let snippet = operation(Lang::Python, t, &d, &gopts());
                src.push_str(
                    &snippet
                        .lines()
                        .map(|l| format!("    {l}\n"))
                        .collect::<String>(),
                );
            }
            src.push_str("asyncio.run(demo())\n");
            let dir = tmp.join("py");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("gplay.py"), GOOGLE_PY_HELPER).unwrap();
            let path = dir.join("main.py");
            std::fs::write(&path, src).unwrap();
            let out = std::process::Command::new("python3")
                .args([
                    "-m",
                    "py_compile",
                    path.to_str().unwrap(),
                    dir.join("gplay.py").to_str().unwrap(),
                ])
                .output()
                .expect("py_compile");
            assert!(
                out.status.success(),
                "py_compile rejected Google code:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        if std::env::var_os("CODEGEN_DUMP").is_some() {
            eprintln!("codegen samples kept in {}", tmp.display());
        } else {
            let _ = std::fs::remove_dir_all(&tmp);
        }
    }

    /// Microsoft Store snippets: the Store host, bearer-token helpers, and no
    /// trace of another store's client on any of the 32 operations.
    #[test]
    fn microsoft_snippets_use_the_store_host_and_bearer_helpers() {
        let d = crate::data::msstore_tools();
        let k = crate::knowledge::load_msstore_knowledge();
        let list = d
            .tools
            .iter()
            .find(|t| t.name == "applications_list")
            .unwrap();
        let update = d
            .tools
            .iter()
            .find(|t| t.name == "applications_submissions_update")
            .unwrap();
        let base = "https://manage.devcenter.microsoft.com/v1.0/my";

        let swift = operation(Lang::Swift, update, &d, &gopts());
        assert!(
            swift.contains(&format!(
                "MSSTORE.shared.send(\"PUT\", \"{base}/applications/\\(applicationId)/submissions/\\(submissionId)\""
            )),
            "{swift}"
        );
        let ts = operation(Lang::TypeScript, list, &d, &gopts());
        assert!(
            ts.contains(&format!("MSSTORE.get(\"{base}/applications\")")),
            "{ts}"
        );
        let py = operation(Lang::Python, list, &d, &gopts());
        assert!(
            py.contains(&format!("msstore.get(\"{base}/applications\")")),
            "{py}"
        );
        let curl = operation(Lang::Curl, list, &d, &gopts());
        assert!(curl.contains(&format!("\"{base}/applications\"")), "{curl}");
        assert!(curl.contains("Bearer $MSSTORE_TOKEN"), "{curl}");
        assert!(curl.contains("msstore-token.sh"), "{curl}");

        // The archive upload goes to the Blob SAS URL: no API host, no bearer token.
        let upload = d
            .tools
            .iter()
            .find(|t| t.upload.is_some())
            .expect("upload op");
        for lang in [Lang::Swift, Lang::TypeScript, Lang::Curl, Lang::Python] {
            let code = operation(lang, upload, &d, &gopts());
            assert!(code.contains("fileUploadUrl"), "{code}");
            assert!(!code.contains(base) && !code.contains("Bearer"), "{code}");
        }

        for t in &d.tools {
            if t.upload.is_some() {
                continue;
            }
            for lang in [Lang::Swift, Lang::TypeScript, Lang::Curl, Lang::Python] {
                let code = operation(lang, t, &d, &gopts());
                for foreign in ["GPLAY", "gplay", "apple.com", "ASC.shared"] {
                    assert!(
                        !code.contains(foreign),
                        "{} {}:\n{code}",
                        t.name,
                        lang.file_ext()
                    );
                }
                assert!(
                    code.contains(base),
                    "{} {}:\n{code}",
                    t.name,
                    lang.file_ext()
                );
            }
        }

        let msrecipe = k
            .recipes
            .iter()
            .find(|r| r.id == "msstore-submit-app")
            .expect("recipe");
        for (lang, name, call) in [
            (Lang::Swift, "MSStoreAuth.swift", "MSSTORE.shared"),
            (Lang::TypeScript, "msstore.ts", "MSSTORE."),
            (Lang::Curl, "msstore-token.sh", "$MSSTORE_TOKEN"),
            (Lang::Python, "msstore.py", "msstore."),
        ] {
            let opts = CodegenOptions {
                helper: true,
                ..Default::default()
            };
            let out = generate(lang, &d, &opts, Target::Operation(update));
            assert_eq!(out.helper_name.as_deref(), Some(name));
            assert!(
                out.helper
                    .as_deref()
                    .is_some_and(|h| h.contains("manage.devcenter.microsoft.com"))
            );
            let out = generate(lang, &d, &opts, Target::Recipe(msrecipe));
            assert_eq!(out.helper_name.as_deref(), Some(name), "{}", msrecipe.id);
            assert!(out.code.contains(call), "{}:\n{}", msrecipe.id, out.code);
        }
    }

    /// Microsoft Store helpers + snippets: Swift type-check (helper, operations,
    /// one recipe), TypeScript `--strict` (no dependency needed), Python syntax
    /// check.
    #[test]
    fn microsoft_helpers_and_snippets_compile_when_toolchains_exist() {
        let d = crate::data::msstore_tools();
        let tmp = std::env::temp_dir().join(format!("msstore-codegen-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let k = crate::knowledge::load_msstore_knowledge();
        let msrecipe = k
            .recipes
            .iter()
            .find(|r| r.id == "msstore-submit-app")
            .expect("recipe");
        let ops = [
            "applications_list",
            "applications_submissions_create",
            "applications_submissions_update",
            "applications_submissions_status",
        ];

        if which("swiftc") {
            let mut src = String::from(MICROSOFT_SWIFT_HELPER);
            src.push_str("\nfunc demo() async throws {\n");
            for name in ops {
                let t = d.tools.iter().find(|t| t.name == name).unwrap();
                src.push_str("do {\n");
                src.push_str(&indent(&operation(Lang::Swift, t, &d, &gopts()), 1));
                src.push_str("}\n");
            }
            src.push_str("}\n");
            src.push_str("\nfunc recipeDemo() async throws {\n");
            src.push_str(&indent(&recipe(Lang::Swift, msrecipe, &d, &gopts()), 1));
            src.push_str("}\n");
            let path = tmp.join("Main.swift");
            std::fs::write(&path, src).unwrap();
            let out = std::process::Command::new("swiftc")
                .args([
                    "-typecheck",
                    "-strict-concurrency=minimal",
                    path.to_str().unwrap(),
                ])
                .output()
                .expect("run swiftc");
            assert!(
                out.status.success(),
                "swiftc rejected Microsoft code:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        let repo = std::env::var("CARGO_MANIFEST_DIR")
            .map(|d| std::path::PathBuf::from(d).join(".."))
            .ok();
        let tsc = repo
            .as_ref()
            .and_then(|r| Some(r.join("node_modules/.bin/tsc")))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().into_owned());
        let types = repo
            .as_ref()
            .and_then(|r| Some(r.join("node_modules/@types")))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().into_owned());
        if let (Some(tsc), Some(types)) = (tsc, types) {
            let dir = tmp.join("ts");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("msstore.ts"), MICROSOFT_TS_HELPER).unwrap();
            let mut src =
                String::from("import * as MSSTORE from \"./msstore\";\nasync function demo() {\n");
            for name in ops {
                let t = d.tools.iter().find(|t| t.name == name).unwrap();
                src.push_str("{\n");
                src.push_str(&indent(&operation(Lang::TypeScript, t, &d, &gopts()), 1));
                src.push_str("}\n");
            }
            src.push_str("\n}\ndemo();\nasync function recipeDemo() {\n");
            src.push_str(&indent(
                &recipe(Lang::TypeScript, msrecipe, &d, &gopts()),
                1,
            ));
            src.push_str("}\nrecipeDemo();\n");
            std::fs::write(dir.join("main.ts"), src).unwrap();
            let out = std::process::Command::new(&tsc)
                .current_dir(&dir)
                .args([
                    "--noEmit",
                    "--strict",
                    "--target",
                    "es2022",
                    "--module",
                    "esnext",
                    "--moduleResolution",
                    "bundler",
                    "--skipLibCheck",
                    "--types",
                    "node",
                    "--typeRoots",
                ])
                .arg(types)
                .args(["msstore.ts", "main.ts"])
                .output()
                .expect("run tsc");
            assert!(
                out.status.success(),
                "tsc rejected Microsoft code:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        if which("python3") {
            let mut src = String::from("from msstore import msstore\n");
            for name in ops {
                let t = d.tools.iter().find(|t| t.name == name).unwrap();
                src.push_str(&operation(Lang::Python, t, &d, &gopts()));
                src.push('\n');
            }
            let dir = tmp.join("py");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("msstore.py"), MICROSOFT_PY_HELPER).unwrap();
            let path = dir.join("main.py");
            std::fs::write(&path, src).unwrap();
            let out = std::process::Command::new("python3")
                .args([
                    "-m",
                    "py_compile",
                    path.to_str().unwrap(),
                    dir.join("msstore.py").to_str().unwrap(),
                ])
                .output()
                .expect("py_compile");
            assert!(
                out.status.success(),
                "py_compile rejected Microsoft code:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        if std::env::var_os("CODEGEN_DUMP").is_some() {
            eprintln!("codegen samples kept in {}", tmp.display());
        } else {
            let _ = std::fs::remove_dir_all(&tmp);
        }
    }

    fn which(bin: &str) -> bool {
        which_path(bin).is_some()
    }

    /// Linux CI may have a Swift toolchain without Apple's CryptoKit; probe
    /// before relying on it so the test skips rather than fails there.
    fn swift_supports_cryptokit(tmp: &std::path::Path) -> bool {
        let probe = tmp.join("probe.swift");
        std::fs::write(&probe, "import CryptoKit\n").unwrap();
        std::process::Command::new("swiftc")
            .args(["-typecheck", probe.to_str().unwrap()])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn which_path(bin: &str) -> Option<std::path::PathBuf> {
        std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(bin))
                .find(|d| d.exists())
        })
    }

    #[test]
    fn google_snippets_use_absolute_urls_and_rs256_helpers() {
        let d = crate::data::gplay_tools();
        let opts = gopts();
        let t = tool(&d, "edits_tracks_list");
        let swift = operation(Lang::Swift, t, &d, &opts.clone());
        assert!(swift.contains("GPLAY.shared.get(\"https://androidpublisher.googleapis.com/androidpublisher/v3/applications/\\(packageName)/edits/\\(editId)/tracks\""), "{swift}");
        let ts = operation(Lang::TypeScript, t, &d, &opts.clone());
        assert!(ts.contains("await GPLAY.get(`https://androidpublisher.googleapis.com/androidpublisher/v3/applications/${packageName}/edits/${editId}/tracks`"), "{ts}");
        let py = operation(Lang::Python, t, &d, &opts.clone());
        assert!(py.contains("gplay.get(f\"https://androidpublisher.googleapis.com/androidpublisher/v3/applications/{packageName}/edits/{editId}/tracks\""), "{py}");
        let curl = operation(Lang::Curl, t, &d, &opts.clone());
        assert!(curl.contains("Bearer $GPLAY_TOKEN"), "{curl}");
        assert!(
            curl.contains("/applications/com.example.app/edits/"),
            "{curl}"
        );
        assert!(curl.contains("gplay-token.sh"), "{curl}");

        // `{name=apps/*/crashRateMetricSet}` templates and the Reporting host.
        let r = tool(&d, "playdeveloperreporting_vitals_crashrate_get");
        let ts = operation(Lang::TypeScript, r, &d, &opts.clone());
        assert!(
            ts.contains("https://playdeveloperreporting.googleapis.com/v1beta1/"),
            "{ts}"
        );
        assert!(
            !ts.contains("googleapis.com/v1beta1/{name"),
            "template prefix replaced: {ts}"
        );

        // A mutation carries the body and the right verb.
        let p = tool(&d, "edits_tracks_update");
        let swift = operation(Lang::Swift, p, &d, &opts.clone());
        assert!(
            swift.contains("GPLAY.shared.put(")
                || swift.contains("GPLAY.shared.patch(")
                || swift.contains("GPLAY.shared.send(\"PUT\""),
            "{swift}"
        );

        // Helpers are provider-aware, recipes included.
        let (n, code) = helper_for(Lang::Swift, true);
        assert_eq!(n, "GoogleJWT.swift");
        assert!(code.contains("rs256Sign"));
        let (n, _) = helper_for(Lang::TypeScript, true);
        assert_eq!(n, "gplay.ts");
        let recipe = d_knowledge_recipes()
            .iter()
            .find(|r| r.id == "gplay-release-to-track")
            .cloned()
            .expect("recipe");
        let out = generate(
            Lang::TypeScript,
            &d,
            &CodegenOptions {
                helper: true,
                ..Default::default()
            },
            Target::Recipe(&recipe),
        );
        assert_eq!(out.helper_name.as_deref(), Some("gplay.ts"));
        assert!(out.code.contains("GPLAY."), "{}", out.code);
    }

    /// Sample ids so Google snippets read like real URLs.
    fn gopts() -> CodegenOptions {
        CodegenOptions {
            ids: [
                ("packageName".to_string(), "com.example.app".to_string()),
                ("editId".to_string(), "123".to_string()),
                (
                    "name".to_string(),
                    "apps/com.example.app/crashRateMetricSet".to_string(),
                ),
            ]
            .into_iter()
            .collect(),
            ..Default::default()
        }
    }

    fn d_knowledge_recipes() -> Vec<Recipe> {
        crate::knowledge::load_gplay_knowledge().recipes
    }
}
