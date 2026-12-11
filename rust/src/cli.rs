//! appstore-connect-mcp (Rust port)
//!
//! Usage:
//!   # Local (stdio) - for Claude Desktop, Cursor, etc.
//!   appstore-connect-mcp
//!   appstore-connect-mcp --transport stdio
//!
//!   # Remote (HTTP) - for server deployment
//!   appstore-connect-mcp --transport http --port 3000 --host 0.0.0.0
//!
//! Environment variables (same names as the TypeScript server):
//!   APP_STORE_CONNECT_ISSUER_ID    App Store Connect issuer ID
//!   APP_STORE_CONNECT_KEY_ID       API key ID
//!   APP_STORE_CONNECT_PRIVATE_KEY  PEM private key content (alternative: path)
//!   APP_STORE_CONNECT_P8_FILE      Path to your .p8 private key file
//!   APP_STORE_CONNECT_CREDENTIALS_FILE
//!                                   JSON file {"issuerId","keyId","p8"} (written by the
//!                                   ASC Hub app); falls back to the hub's own file under
//!                                   ~/Library/Containers/gg.ai.aschub/Data/Library/Application Support/ASC Hub/
//!   MCP_TRANSPORT                  'stdio' (default) or 'http'
//!   MCP_PORT                       HTTP port (default: 3000)
//!   MCP_HOST                       HTTP host (default: 0.0.0.0)
//!   MCP_VERBOSE                    Set to '1' for verbose logging
//!   MCP_DEMO                       '1' = demo mode: needs no credentials, call_api answers
//!                                   from fixtures and nothing is sent to Apple
//!   ASCHUB_DEMO_WITHOUT_KEY        '1' = demo mode only while no credentials were found
//!                                   (what the ASC Hub app writes into a client entry until
//!                                   the user adds a key; the same entry then makes real calls)
//!   ASCHUB_CLIENT                   Id of the MCP client ASC Hub registered us in
//!                                   (claude-code, codex, cursor…) — labels every
//!                                   event in the hub's activity log
//!   ASCHUB_ACTIVITY_FILE            Override for the activity log path
//!
//!   The hub also keeps an activity log (one JSON event per line) next to the
//!   credentials file in the app container, so the Mac app can show which
//!   client called which operation.
//!
//!   appstore-connect-mcp --check   Verify the credentials against Apple, print JSON, exit.

use crate::{auth, http, mcp, mobile, provider::Provider, telemetry, types};

use clap::{CommandFactory, FromArgMatches, Parser};
use std::path::PathBuf;
use types::{Credentials, ServerConfig, Transport};

#[derive(Parser, Debug)]
struct Args {
    /// Transport: stdio (default) or http
    #[arg(long)]
    transport: Option<String>,

    /// HTTP port (default 3000)
    #[arg(long)]
    port: Option<u16>,

    /// HTTP host (default 0.0.0.0)
    #[arg(long)]
    host: Option<String>,

    /// App Store Connect issuer ID
    #[arg(long)]
    issuer_id: Option<String>,

    /// App Store Connect API key ID
    #[arg(long)]
    key_id: Option<String>,

    /// Path to the .p8 private key file
    #[arg(long)]
    p8_file: Option<String>,

    /// Path to the Google Play service-account JSON key (play-mcp)
    #[arg(long)]
    service_account_file: Option<String>,

    /// Azure AD tenant id of the Partner Center application (msstore-mcp)
    #[arg(long)]
    tenant_id: Option<String>,

    /// Azure AD client id (msstore-mcp)
    #[arg(long)]
    client_id: Option<String>,

    /// Azure AD client secret / key (msstore-mcp)
    #[arg(long)]
    client_secret: Option<String>,

    /// Verbose logging to stderr
    #[arg(long)]
    verbose: bool,

    /// Verify the credentials against the store, print a JSON summary and exit
    #[arg(long)]
    check: bool,
}

/// Parse the command line with the binary name and description of the
/// provider being run (`appstore-connect-mcp`, `play-mcp` or `msstore-mcp`). The
/// other providers' credential flags are hidden so `--help` stays honest.
fn parse_args(provider: Provider) -> Args {
    let mut command = Args::command()
        .name(provider.bin_name())
        .about(provider.about());
    let hide = |c: clap::Command, names: &[&str]| {
        names.iter().fold(c, |c, n| c.mut_arg(n, |a| a.hide(true)))
    };
    command = match provider {
        Provider::GooglePlay => hide(
            command,
            &[
                "issuer_id",
                "key_id",
                "p8_file",
                "tenant_id",
                "client_id",
                "client_secret",
            ],
        ),
        Provider::MicrosoftStore => hide(
            command,
            &["issuer_id", "key_id", "p8_file", "service_account_file"],
        ),
        Provider::AppStoreConnect => hide(
            command,
            &[
                "service_account_file",
                "tenant_id",
                "client_id",
                "client_secret",
            ],
        ),
    };
    let matches = command.get_matches();
    Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit())
}

/// Bundle identifier of the ASC Hub app whose container holds the credentials file.
const HUB_BUNDLE_ID: &str = "gg.ai.aschub";
/// Bundle identifier of the Play Console Hub app (design 10.x) that keeps the
/// Google service-account key.
const PLAY_HUB_BUNDLE_ID: &str = "gg.ai.playconsolehub";

/// The service-account file the Play Console Hub app writes (both run modes).
fn default_service_account_files() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    vec![
        home.join("Library/Application Support/Play Console Hub/service-account.json"),
        home.join("Library/Containers")
            .join(PLAY_HUB_BUNDLE_ID)
            .join("Data/Library/Application Support/Play Console Hub/service-account.json"),
    ]
}

/// Bundle identifier of the MS Store Hub app (iOS + Mac) that keeps the Azure AD
/// application credentials.
const MS_HUB_BUNDLE_ID: &str = "gg.ai.msstorehub";

/// The Azure AD credentials file the MS Store Hub app writes (both run modes).
fn default_microsoft_credentials_files() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    vec![
        home.join("Library/Application Support/MS Store Hub/azure-ad.json"),
        home.join("Library/Containers")
            .join(MS_HUB_BUNDLE_ID)
            .join("Data/Library/Application Support/MS Store Hub/azure-ad.json"),
    ]
}

/// Read `{tenantId,clientId,clientSecret}` from the JSON file the MS Store Hub
/// app writes (snake_case keys are accepted too).
#[derive(serde::Deserialize)]
struct MicrosoftCredentialsFile {
    #[serde(rename = "tenantId", alias = "tenant_id")]
    tenant_id: String,
    #[serde(rename = "clientId", alias = "client_id")]
    client_id: String,
    #[serde(rename = "clientSecret", alias = "client_secret")]
    client_secret: String,
}

fn read_microsoft_credentials_file(
    path: &std::path::Path,
) -> Result<crate::msstore::MsCredentials, String> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "cannot read Microsoft Store credentials file {}: {e}",
            path.display()
        )
    })?;
    let file: MicrosoftCredentialsFile = serde_json::from_str(&text).map_err(|e| {
        format!(
            "invalid Microsoft Store credentials file {}: {e}",
            path.display()
        )
    })?;
    Ok(crate::msstore::MsCredentials {
        tenant_id: file.tenant_id.trim().to_string(),
        client_id: file.client_id.trim().to_string(),
        client_secret: file.client_secret.trim().to_string(),
        access_token: None,
    })
}

/// The credentials file the ASC Hub app writes (its sandboxed container).
/// In a sandboxed process `$HOME` *is* the container's Data directory; when the
/// binary is run from a terminal, `$HOME` is the real home. Try both.
fn default_credentials_files() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    vec![
        home.join("Library/Application Support/ASC Hub/credentials.json"),
        home.join("Library/Containers")
            .join(HUB_BUNDLE_ID)
            .join("Data/Library/Application Support/ASC Hub/credentials.json"),
    ]
}

/// Read `{issuerId,keyId,p8}` from a JSON file written by the ASC Hub app.
#[derive(serde::Deserialize)]
struct CredentialsFile {
    #[serde(rename = "issuerId", alias = "issuer_id")]
    issuer_id: String,
    #[serde(rename = "keyId", alias = "key_id")]
    key_id: String,
    /// PEM or raw .p8 content.
    #[serde(default)]
    p8: String,
    #[serde(default)]
    private_key: String,
}

/// Directory of the hub app's container (credentials, activity log): the
/// first candidate directory that holds the credentials file, else the first
/// that exists. Both run modes are covered: sandboxed (`$HOME` = container) and
/// a plain terminal (`$HOME` = real home).
fn hub_support_dir() -> Option<PathBuf> {
    pick_hub_dir(&default_credentials_files())
}

/// Same, for the provider being served.
fn hub_support_dir_for(provider: Provider) -> Option<PathBuf> {
    match provider {
        Provider::AppStoreConnect => hub_support_dir(),
        Provider::GooglePlay => pick_hub_dir(&default_service_account_files()),
        Provider::MicrosoftStore => pick_hub_dir(&default_microsoft_credentials_files()),
    }
}

fn pick_hub_dir(candidates: &[PathBuf]) -> Option<PathBuf> {
    let mut first_existing = None;
    for file in candidates {
        let Some(dir) = file.parent() else { continue };
        if file.is_file() {
            return Some(dir.to_path_buf());
        }
        if first_existing.is_none() && dir.is_dir() {
            first_existing = Some(dir.to_path_buf());
        }
    }
    first_existing
}

/// Where the activity log goes: explicit override, else `activity.jsonl` in the
/// hub container. None when the container does not exist (plain npm-style use).
fn activity_file_for(provider: Provider) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ASCHUB_ACTIVITY_FILE") {
        return Some(PathBuf::from(p));
    }
    hub_support_dir_for(provider).map(|d| d.join("activity.jsonl"))
}

/// Who is talking to us over stdio: the client ASC Hub registered us in, or
/// `unknown` when the entry was written by hand.
fn stdio_source() -> telemetry::Source {
    client_source(std::env::var("ASCHUB_CLIENT").ok())
}

fn client_source(marker: Option<String>) -> telemetry::Source {
    telemetry::Source {
        kind: "client".into(),
        client: Some(
            marker
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "unknown".into()),
        ),
        ..Default::default()
    }
}

fn read_credentials_file(path: &std::path::Path) -> Result<CredentialsFile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read credentials file {}: {e}", path.display()))?;
    serde_json::from_str::<CredentialsFile>(&text)
        .map_err(|e| format!("invalid credentials file {}: {e}", path.display()))
}

/// `MCP_DEMO=1`: answers come from fixtures and nothing is sent to the store (R-DEMO-1).
fn demo_env() -> bool {
    std::env::var("MCP_DEMO").as_deref() == Ok("1")
}

/// `ASCHUB_DEMO_WITHOUT_KEY=1`: what the hub apps write into a client entry while the
/// user has not entered a key. Same as `MCP_DEMO`, but only while no credentials were
/// found: once a key is saved the same entry makes real calls, so it is never rewritten.
fn demo_without_key_env() -> bool {
    std::env::var("ASCHUB_DEMO_WITHOUT_KEY").as_deref() == Ok("1")
}

/// Whether this run is a demo run: `MCP_DEMO=1` always is; the hub apps' keyless
/// switch only while `credentials_found` is false.
fn is_demo_run(demo_switch: bool, keyless_switch: bool, credentials_found: bool) -> bool {
    demo_switch || (keyless_switch && !credentials_found)
}

pub fn load_config(provider: Provider) -> Result<(ServerConfig, bool), String> {
    let args = parse_args(provider);
    let check = args.check;
    if provider == Provider::GooglePlay {
        return load_google_config(args, check);
    }
    if provider == Provider::MicrosoftStore {
        return load_microsoft_config(args, check);
    }

    let transport = parse_transport(args.transport)?;

    let issuer_id = args
        .issuer_id
        .or_else(|| std::env::var("APP_STORE_CONNECT_ISSUER_ID").ok())
        .unwrap_or_default();

    let key_id = args
        .key_id
        .or_else(|| std::env::var("APP_STORE_CONNECT_KEY_ID").ok())
        .unwrap_or_default();

    // Private key: env var content, then .p8 file path, then legacy env names
    let mut private_key = std::env::var("APP_STORE_CONNECT_PRIVATE_KEY").unwrap_or_default();
    let p8_file = args
        .p8_file
        .or_else(|| std::env::var("APP_STORE_CONNECT_P8_FILE").ok())
        .unwrap_or_default();
    if private_key.is_empty() && !p8_file.is_empty() {
        private_key = std::fs::read_to_string(&p8_file)
            .map_err(|e| format!("failed to read p8 file {p8_file}: {e}"))?;
    }
    if private_key.is_empty() {
        private_key = std::env::var("ASC_PRIVATE_KEY")
            .or_else(|_| std::env::var("APPSTORE_CONNECT_PRIVATE_KEY"))
            .unwrap_or_default();
    }

    // Last: the file the ASC Hub app maintains (explicit override, then the hub default).
    // Only consulted when the env/flags above did not provide a complete set.
    let mut issuer_id = issuer_id;
    let mut key_id = key_id;
    if issuer_id.is_empty() || key_id.is_empty() || private_key.is_empty() {
        let mut candidates: Vec<PathBuf> = std::env::var_os("APP_STORE_CONNECT_CREDENTIALS_FILE")
            .map(|p| vec![PathBuf::from(p)])
            .unwrap_or_default();
        candidates.extend(default_credentials_files());
        if let Some(path) = candidates.into_iter().find(|p| p.is_file()) {
            let f = read_credentials_file(&path)?;
            if issuer_id.is_empty() {
                issuer_id = f.issuer_id;
            }
            if key_id.is_empty() {
                key_id = f.key_id;
            }
            if private_key.is_empty() {
                private_key = if f.p8.is_empty() { f.private_key } else { f.p8 };
            }
        }
    }

    let credentials = Credentials {
        issuer_id,
        key_id,
        private_key: if private_key.is_empty() {
            String::new()
        } else {
            auth::parse_private_key(&private_key)
        },
    };

    let verbose = args.verbose || std::env::var("MCP_VERBOSE").as_deref() == Ok("1");

    let (port, host) = parse_port_host(args.port, args.host)?;

    // R-DEMO-1: a demo run answers from fixtures and needs no key. Without this the
    // hub apps' "Demo Mode works without it" could not start this server at all.
    let credentials_found = !credentials.issuer_id.is_empty()
        && !credentials.key_id.is_empty()
        && !credentials.private_key.is_empty();
    let demo = is_demo_run(demo_env(), demo_without_key_env(), credentials_found);

    Ok((
        ServerConfig {
            credentials,
            google: None,
            microsoft: None,
            transport,
            port,
            host,
            verbose,
            demo,
        },
        check,
    ))
}

/// `msstore-mcp`: Azure AD credentials from `--tenant-id/--client-id/--client-secret`
/// or the `MICROSOFT_STORE_*` environment. `MCP_DEMO=1` starts without any.
fn load_microsoft_config(args: Args, check: bool) -> Result<(ServerConfig, bool), String> {
    use crate::msstore::MsCredentials;
    let transport = parse_transport(args.transport)?;
    let verbose = args.verbose || std::env::var("MCP_VERBOSE").as_deref() == Ok("1");
    let (port, host) = parse_port_host(args.port, args.host)?;
    let flag = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let mut creds = MsCredentials::from_env();
    // The MS Store Hub app keeps the Azure AD app in its container and registers the
    // helper without a secret in the client configs: same file fallback as `play-mcp`
    // (`MICROSOFT_STORE_CREDENTIALS_FILE`, else the hub container), only when the
    // environment carries no credentials.
    if !creds.is_configured() {
        let hub_file = std::env::var_os("MICROSOFT_STORE_CREDENTIALS_FILE")
            .map(PathBuf::from)
            .into_iter()
            .chain(default_microsoft_credentials_files())
            .find(|p| p.is_file());
        if let Some(path) = hub_file {
            creds = read_microsoft_credentials_file(&path)?;
        }
    }
    if let Some(v) = flag(args.tenant_id) {
        creds.tenant_id = v;
    }
    if let Some(v) = flag(args.client_id) {
        creds.client_id = v;
    }
    if let Some(v) = flag(args.client_secret) {
        creds.client_secret = v;
    }
    // R-DEMO-1: `MCP_DEMO=1`, or the hub apps' keyless switch while nothing was found.
    let demo = is_demo_run(demo_env(), demo_without_key_env(), creds.is_configured());
    if demo {
        // R-DEMO-1: a placeholder token keeps `is_configured()` true; the demo
        // runtime never sends a request.
        if !creds.is_configured() {
            creds.access_token = Some("demo".into());
        }
    } else {
        creds.validate()?;
    }
    Ok((
        ServerConfig {
            credentials: Credentials::default(),
            google: None,
            microsoft: Some(creds),
            transport,
            port,
            host,
            verbose,
            demo,
        },
        check,
    ))
}

fn parse_transport(flag: Option<String>) -> Result<Transport, String> {
    match flag
        .or_else(|| std::env::var("MCP_TRANSPORT").ok())
        .unwrap_or_else(|| "stdio".to_string())
        .to_lowercase()
        .as_str()
    {
        "stdio" => Ok(Transport::Stdio),
        "http" => Ok(Transport::Http),
        other => Err(format!(
            "invalid transport '{other}': expected 'stdio' or 'http'"
        )),
    }
}

fn parse_port_host(
    flag_port: Option<u16>,
    flag_host: Option<String>,
) -> Result<(u16, String), String> {
    let port = flag_port
        .or_else(|| {
            std::env::var("MCP_PORT")
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
        })
        .unwrap_or(3000);
    let host = flag_host
        .or_else(|| std::env::var("MCP_HOST").ok())
        .unwrap_or_else(|| "0.0.0.0".to_string());
    Ok((port, host))
}

/// `play-mcp`: Google credentials from `--service-account-file`, the
/// `GOOGLE_PLAY_*` environment (R-AUTH-2) or the Play Console Hub file.
fn load_google_config(args: Args, check: bool) -> Result<(ServerConfig, bool), String> {
    use crate::gplay::auth::{GoogleCredentials, ServiceAccount};
    let transport = parse_transport(args.transport)?;
    let verbose = args.verbose || std::env::var("MCP_VERBOSE").as_deref() == Ok("1");
    let (port, host) = parse_port_host(args.port, args.host)?;
    // R-DEMO-1: `MCP_DEMO=1` starts without credentials and never calls Google. The hub
    // apps' keyless switch does the same only when nothing is found (`keyless`).
    let mut keyless = false;

    let google = match args.service_account_file {
        Some(path) => {
            let path = crate::gplay::auth::shellexpand(&path);
            let sa = ServiceAccount::load_file(std::path::Path::new(&path))
                .map_err(|e| format!("cannot read service-account file {path}: {e}"))?;
            let mut creds = GoogleCredentials::from_env().unwrap_or_default();
            creds.access_token = None;
            creds.service_account = Some(sa);
            creds
        }
        None => GoogleCredentials::from_env().or_else(|env_error| {
            let hub_file = std::env::var_os("PLAYHUB_SERVICE_ACCOUNT_FILE")
                .map(PathBuf::from)
                .into_iter()
                .chain(default_service_account_files())
                .find(|p| p.is_file());
            match hub_file {
                Some(path) => ServiceAccount::load_file(&path)
                    .map(|sa| GoogleCredentials {
                        service_account: Some(sa),
                        ..Default::default()
                    })
                    .map_err(|e| format!("invalid service-account file {}: {e}", path.display())),
                None if demo_env() || demo_without_key_env() => {
                    keyless = true;
                    Ok(GoogleCredentials::default())
                }
                None => Err(env_error),
            }
        })?,
    };
    let demo = is_demo_run(demo_env(), demo_without_key_env(), !keyless);
    let google = if demo {
        crate::gplay::auth::GoogleCredentials {
            access_token: Some("demo".into()),
            ..google
        }
    } else {
        google
    };
    google.validate()?;

    Ok((
        ServerConfig {
            credentials: Credentials::default(),
            google: Some(google),
            microsoft: None,
            transport,
            port,
            host,
            verbose,
            demo,
        },
        check,
    ))
}

/// Validate, then prove the key works by minting a token. A demo run (R-DEMO-1) has no
/// key to validate and nothing to prove: it must be able to start with no key at all.
async fn prove_credentials(
    demo: bool,
    credentials: &Credentials,
    google: Option<&crate::gplay::auth::GoogleCredentials>,
    microsoft: Option<&crate::msstore::MsCredentials>,
) -> Result<(), String> {
    match (google, microsoft) {
        (Some(g), _) => {
            g.validate()?;
            if !demo {
                crate::gplay::auth::GoogleTokenCache::new()
                    .get_token(g, false)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        (None, Some(m)) => {
            m.validate()?;
            if !demo {
                crate::msstore::auth::TokenCache::new()
                    .get_token(m, false)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        (None, None) => {
            if !demo {
                // The App Store Connect arm used to validate and mint unconditionally,
                // so neither `MCP_DEMO=1` nor the hub apps' keyless switch could start it.
                auth::validate_credentials(credentials)?;
                // The App Store Connect token cache is synchronous: it signs and fetches inline.
                auth::TokenCache::default()
                    .get_token(credentials, false)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

pub fn die(msg: &str) -> ! {
    eprintln!("Error: {msg}");
    eprintln!("\nSee https://github.com/topcheer/appstore-connect-mcp#setup for help.");
    std::process::exit(1);
}

/// Entry point shared by the `appstore-connect-mcp` and `play-mcp` binaries.
/// `--status <package>` (or `--status=<package>`): print the production-track
/// status of one package as JSON and exit instead of serving.
fn status_package() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--status" {
            return args.next().filter(|s| !s.is_empty());
        }
        if let Some(v) = a.strip_prefix("--status=") {
            return (!v.is_empty()).then(|| v.to_string());
        }
    }
    None
}

/// `MCP_DEMO=1 msstore-mcp --check`: the usual report, built from the fixture
/// world through the server's own demo-aware transport (R-DEMO-1: no network).
async fn microsoft_demo_check() -> (serde_json::Value, bool) {
    let mcp = mcp::Mcp::new_microsoft(crate::msstore::MsCredentials::default(), false);
    mcp.set_demo(true);
    let report = match mcp
        .query_msstore("applications_list", serde_json::json!({ "top": 10 }))
        .await
    {
        Ok(page) => crate::msstore::auth::demo_report(&page),
        Err(e) => crate::msstore::auth::CheckReport {
            ok: false,
            error: Some(e),
            ..Default::default()
        },
    };
    (serde_json::to_value(&report).unwrap_or_default(), report.ok)
}

/// `MCP_DEMO=1 play-mcp --check`: the usual report, built from the fixture studio
/// (R-DEMO-1: a rehearsal never sends the placeholder token to Google).
fn google_demo_check() -> (serde_json::Value, bool) {
    use crate::gplay::auth::{CredentialsCheck, DEFAULT_SCOPES};
    let check = CredentialsCheck {
        ok: true,
        scopes: DEFAULT_SCOPES.iter().map(|s| s.to_string()).collect(),
        apps: crate::gplay::demo::fixture_apps(),
        warnings: vec!["demo mode: these are the fixture apps, nothing was sent to Google".into()],
        error: None,
    };
    let ok = check.ok;
    (serde_json::to_value(&check).unwrap_or_default(), ok)
}

/// `MCP_DEMO=1 asc-mcp --check`: the usual report (`apps` = the account's app
/// count), read from the fixture world through the server's own demo-aware
/// transport (R-DEMO-1: no network).
async fn apple_demo_check() -> (serde_json::Value, bool) {
    let mcp = mcp::Mcp::new(Credentials::default(), false);
    mcp.set_demo(true);
    match mcp
        .query_operation("apps_getCollection", serde_json::json!({ "limit": 200 }))
        .await
    {
        Ok(page) => {
            let apps = page["meta"]["paging"]["total"]
                .as_u64()
                .or_else(|| page["data"].as_array().map(|a| a.len() as u64))
                .unwrap_or(0);
            (
                serde_json::json!({ "ok": true, "apps": apps, "via": "demo" }),
                true,
            )
        }
        Err(e) => (
            serde_json::json!({ "ok": false, "error": e, "via": "demo" }),
            false,
        ),
    }
}

/// Runs the whole server (or `--check` / `--status`) for one provider.
pub async fn run(provider: Provider) {
    let (config, check) = match load_config(provider) {
        Ok(c) => c,
        Err(e) => die(&e),
    };
    let google = config.google.clone();
    let microsoft = config.microsoft.clone();
    let demo = config.demo;

    // `--check`: what the hub app calls after the user enters a key.
    if check {
        let (report, ok) = match (&google, &microsoft) {
            // R-DEMO-1: a rehearsal answers from the fixture world, no network.
            (Some(_), _) if demo => google_demo_check(),
            (Some(g), _) => {
                let result = crate::gplay::auth::verify_credentials(g).await;
                let ok = result.ok;
                let report = serde_json::to_value(&result).unwrap_or_default();
                (report, ok)
            }
            // R-DEMO-1: a rehearsal answers from the fixture world, no network.
            (None, Some(_)) if demo => microsoft_demo_check().await,
            (None, Some(m)) => {
                match crate::msstore::auth::verify_credentials(m, &crate::msstore::http::api_base())
                    .await
                {
                    Ok(r) => (serde_json::to_value(&r).unwrap_or_default(), r.ok),
                    Err(e) => (serde_json::json!({ "ok": false, "error": e }), false),
                }
            }
            (None, None) if demo => apple_demo_check().await,
            (None, None) => match auth::validate_credentials(&config.credentials)
                .and_then(|_| block_on(mobile::verify_credentials(&config.credentials)))
            {
                Ok(apps) => (serde_json::json!({ "ok": true, "apps": apps }), true),
                Err(e) => (serde_json::json!({ "ok": false, "error": e }), false),
            },
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
        // The report is the whole job: stop right here. Falling through would
        // validate and mint a token a second time, then start the stdio server,
        // which only ends once stdin closes. The hub app waits for this exit to
        // read the report, so a stdin that never reaches EOF (an inherited
        // terminal) left the key check spinning forever after a successful check.
        let _ = std::io::Write::flush(&mut std::io::stdout());
        std::process::exit(if ok { 0 } else { 1 });
    }

    // Validate, then prove the key works by minting a token (skipped in demo mode).
    if let Err(e) = prove_credentials(
        demo,
        &config.credentials,
        google.as_ref(),
        microsoft.as_ref(),
    )
    .await
    {
        die(&e);
    }

    if config.verbose {
        let mode = match config.transport {
            Transport::Stdio => "stdio",
            Transport::Http => "http",
        };
        eprintln!("[{}] Starting in {mode} mode", provider.bin_name());
    }

    let telemetry_sink = match config.transport {
        Transport::Stdio => activity_file_for(provider),
        Transport::Http => None,
    };
    let verbose = config.verbose;
    let telemetry_of = |path: &PathBuf| {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::sync::Arc::new(telemetry::Telemetry::with_sink(Some(path.clone())))
    };
    let mcp: std::sync::Arc<mcp::Mcp> = match (&telemetry_sink, &google, &microsoft) {
        (Some(path), Some(g), _) => std::sync::Arc::new(mcp::Mcp::new_google_with_telemetry(
            g.clone(),
            verbose,
            Some(telemetry_of(path)),
        )),
        (None, Some(g), _) => std::sync::Arc::new(mcp::Mcp::new_google(g.clone(), verbose)),
        (Some(path), _, Some(m)) => std::sync::Arc::new(mcp::Mcp::new_microsoft_with_telemetry(
            m.clone(),
            verbose,
            Some(telemetry_of(path)),
        )),
        (None, _, Some(m)) => std::sync::Arc::new(mcp::Mcp::new_microsoft(m.clone(), verbose)),
        (Some(path), None, None) => std::sync::Arc::new(mcp::Mcp::new_with_telemetry(
            config.credentials.clone(),
            verbose,
            telemetry_of(path),
        )),
        (None, None, None) => {
            std::sync::Arc::new(mcp::Mcp::new(config.credentials.clone(), verbose))
        }
    };
    // `--status <package>`: what the Play Console Hub popover refreshes.
    if let Some(package) = status_package().filter(|_| provider == Provider::GooglePlay) {
        let tracks = mcp
            .query_gplay(
                "edits_tracks",
                serde_json::json!({ "packageName": package }),
            )
            .await;
        let report = crate::gplay::production_status(&package, &tracks);
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
        if report["ok"] != serde_json::Value::Bool(true) {
            std::process::exit(1);
        }
        return;
    }

    if demo {
        mcp.set_demo(true);
        let why = if demo_env() {
            "MCP_DEMO=1"
        } else {
            "no credentials yet; add a key in the hub app to make real calls"
        };
        eprintln!(
            "[{}] Demo mode ({why}): answers come from fixtures, nothing is sent to the store.",
            provider.bin_name()
        );
    }

    match config.transport {
        Transport::Http => {
            if let Err(e) = http::run_http(mcp, &config.host, config.port).await {
                eprintln!("Fatal error: {e}");
                std::process::exit(1);
            }
        }
        Transport::Stdio => mcp::run_stdio_as(mcp, stdio_source()).await,
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    // Inside #[tokio::main] we cannot block on the runtime; spawn a minimal
    // single-threaded runtime for the one-shot check instead.
    tokio::task::block_in_place(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(f)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_hub_credentials_file() {
        let dir = std::env::temp_dir().join(format!("asc-creds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("credentials.json");
        std::fs::write(
            &path,
            r#"{"issuerId":"ISS","keyId":"KEY","p8":"-----BEGIN PRIVATE KEY-----\nAA\n-----END PRIVATE KEY-----\n"}"#,
        )
        .unwrap();
        let f = read_credentials_file(&path).unwrap();
        assert_eq!(f.issuer_id, "ISS");
        assert_eq!(f.key_id, "KEY");
        assert!(f.p8.starts_with("-----BEGIN"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_credentials_files_cover_sandbox_and_terminal() {
        let paths = default_credentials_files();
        assert_eq!(paths.len(), 2, "HOME is set in tests");
        let first = paths[0].to_string_lossy().replace('\\', "/");
        let second = paths[1].to_string_lossy().replace('\\', "/");
        assert!(
            first.ends_with("Library/Application Support/ASC Hub/credentials.json"),
            "{first}"
        );
        assert!(second.ends_with("Library/Containers/gg.ai.aschub/Data/Library/Application Support/ASC Hub/credentials.json"), "{second}");
    }

    #[test]
    fn hub_dir_prefers_the_candidate_holding_credentials() {
        let root = std::env::temp_dir().join(format!("asc-hub-{}", std::process::id()));
        let a = root.join("a/ASC Hub");
        std::fs::create_dir_all(&a).unwrap(); // exists, no credentials
        let c = root.join("c/ASC Hub");
        std::fs::create_dir_all(&c).unwrap();
        std::fs::write(c.join("credentials.json"), "{}").unwrap();
        let candidates = vec![
            root.join("missing/ASC Hub/credentials.json"),
            a.join("credentials.json"),
            c.join("credentials.json"),
        ];
        assert_eq!(pick_hub_dir(&candidates), Some(c));
        assert_eq!(
            pick_hub_dir(&candidates[..2]),
            Some(a),
            "falls back to the first existing directory"
        );
        assert_eq!(pick_hub_dir(&[]), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn microsoft_check_in_demo_mode_answers_from_the_fixtures() {
        let (report, ok) = microsoft_demo_check().await;
        assert!(ok, "{report}");
        assert_eq!(report["via"], "demo");
        let apps = report["apps"].as_array().expect("apps array");
        assert!(!apps.is_empty());
        for app in apps {
            assert!(
                app["id"].is_string() && app["primaryName"].is_string(),
                "{app}"
            );
        }
    }

    #[tokio::test]
    async fn every_provider_answers_check_from_the_fixtures_in_demo_mode() {
        // `play-mcp --check` used to send the placeholder token to Google and then
        // fail, and `asc-mcp --check` refused to run without a key at all.
        let (report, ok) = apple_demo_check().await;
        assert!(ok, "{report}");
        assert_eq!(report["via"], "demo");
        assert!(report["apps"].as_u64().is_some_and(|n| n > 0), "{report}");

        let (report, ok) = google_demo_check();
        assert!(ok, "{report}");
        let apps = report["apps"].as_array().expect("apps array");
        assert!(!apps.is_empty());
        for app in apps {
            assert!(
                app["packageName"].is_string() && app["title"].is_string(),
                "{app}"
            );
        }
        assert_eq!(
            report["scopes"].as_array().map(Vec::len),
            Some(crate::gplay::auth::DEFAULT_SCOPES.len())
        );
    }

    #[test]
    fn a_demo_run_needs_the_switch_or_a_missing_key() {
        // `MCP_DEMO=1` is a demo run even when a key is present.
        assert!(is_demo_run(true, false, true));
        assert!(is_demo_run(true, false, false));
        // The hub apps' keyless switch: demo only while nothing was found ...
        assert!(is_demo_run(false, true, false));
        // ... and real calls once a key exists, so the entry needs no rewrite.
        assert!(!is_demo_run(false, true, true));
        // No switch: the server validates and mints as before.
        assert!(!is_demo_run(false, false, false));
    }

    #[tokio::test]
    async fn a_demo_run_of_the_app_store_server_starts_without_a_key() {
        // The App Store Connect arm used to validate and mint unconditionally, so neither
        // `MCP_DEMO=1` nor the hub apps' keyless switch could ever start the server.
        let none = Credentials::default();
        assert!(prove_credentials(true, &none, None, None).await.is_ok());
        let err = prove_credentials(false, &none, None, None)
            .await
            .expect_err("a real run without a key must still be refused");
        assert!(err.contains("APP_STORE_CONNECT_ISSUER_ID"), "{err}");
    }

    #[test]
    fn client_source_uses_the_marker_or_unknown() {
        assert_eq!(
            client_source(Some("claude-code".into())).client.as_deref(),
            Some("claude-code")
        );
        assert_eq!(
            client_source(Some("  ".into())).client.as_deref(),
            Some("unknown")
        );
        assert_eq!(client_source(None).client.as_deref(), Some("unknown"));
    }
}
