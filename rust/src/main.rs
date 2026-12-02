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

use appstore_connect_mcp::{auth, http, mcp, mobile, telemetry, types};

use clap::Parser;
use std::path::PathBuf;
use types::{Credentials, ServerConfig, Transport};

#[derive(Parser, Debug)]
#[command(
    name = "appstore-connect-mcp",
    version,
    about = "App Store Connect MCP server exposing the full ASC API via 4 tools"
)]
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

    /// Verbose logging to stderr
    #[arg(long)]
    verbose: bool,

    /// Verify the credentials against Apple, print a JSON summary and exit
    #[arg(long)]
    check: bool,
}

/// Bundle identifier of the ASC Hub app whose container holds the credentials file.
const HUB_BUNDLE_ID: &str = "gg.ai.aschub";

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

/// Directory of the ASC Hub app's container (credentials, activity log): the
/// first candidate directory that holds `credentials.json`, else the first that
/// exists. Both run modes are covered: sandboxed (`$HOME` = container) and a
/// plain terminal (`$HOME` = real home).
fn hub_support_dir() -> Option<PathBuf> {
    pick_hub_dir(&default_credentials_files())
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
fn activity_file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ASCHUB_ACTIVITY_FILE") {
        return Some(PathBuf::from(p));
    }
    hub_support_dir().map(|d| d.join("activity.jsonl"))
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

fn load_config() -> Result<(ServerConfig, bool), String> {
    let args = Args::parse();
    let check = args.check;

    let transport = match args
        .transport
        .or_else(|| std::env::var("MCP_TRANSPORT").ok())
        .unwrap_or_else(|| "stdio".to_string())
        .to_lowercase()
        .as_str()
    {
        "stdio" => Transport::Stdio,
        "http" => Transport::Http,
        other => {
            return Err(format!(
                "invalid transport '{other}': expected 'stdio' or 'http'"
            ));
        }
    };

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

    let port = args
        .port
        .or_else(|| {
            std::env::var("MCP_PORT")
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
        })
        .unwrap_or(3000);
    let host = args
        .host
        .or_else(|| std::env::var("MCP_HOST").ok())
        .unwrap_or_else(|| "0.0.0.0".to_string());

    Ok((
        ServerConfig {
            credentials,
            transport,
            port,
            host,
            verbose,
        },
        check,
    ))
}

fn die(msg: &str) -> ! {
    eprintln!("Error: {msg}");
    eprintln!("\nSee https://github.com/topcheer/appstore-connect-mcp#setup for help.");
    std::process::exit(1);
}

#[tokio::main]
async fn main() {
    let (config, check) = match load_config() {
        Ok(c) => c,
        Err(e) => die(&e),
    };

    // `--check`: what the ASC Hub app calls after the user enters a key.
    if check {
        let result = auth::validate_credentials(&config.credentials)
            .and_then(|_| block_on(mobile::verify_credentials(&config.credentials)));
        match result {
            Ok(apps) => println!("{}", serde_json::json!({ "ok": true, "apps": apps })),
            Err(e) => {
                println!("{}", serde_json::json!({ "ok": false, "error": e }));
                std::process::exit(1);
            }
        }
    }

    if let Err(e) = auth::validate_credentials(&config.credentials) {
        die(&e);
    }

    // Verify the key works by generating a test token
    let cache = auth::TokenCache::default();
    if let Err(e) = cache.get_token(&config.credentials, false) {
        die(&format!("{e}"));
    }

    if config.verbose {
        let mode = match config.transport {
            Transport::Stdio => "stdio",
            Transport::Http => "http",
        };
        eprintln!("[appstore-connect-mcp] Starting in {mode} mode");
    }

    let telemetry_sink = match config.transport {
        Transport::Stdio => activity_file(),
        Transport::Http => None,
    };
    let mcp: std::sync::Arc<mcp::Mcp> = match telemetry_sink {
        Some(path) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::sync::Arc::new(mcp::Mcp::new_with_telemetry(
                config.credentials.clone(),
                config.verbose,
                std::sync::Arc::new(telemetry::Telemetry::with_sink(Some(path))),
            ))
        }
        None => std::sync::Arc::new(mcp::Mcp::new(config.credentials.clone(), config.verbose)),
    };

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
