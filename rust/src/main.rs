//! appstore-connect-mcp (Rust port) - App Store Connect binary.
//!
//! The CLI lives in the library (`appstore_connect_mcp::cli`) so the Google
//! Play binary (`play-mcp`) can share it. Usage, environment variables and
//! `--check` are documented there.

#[tokio::main]
async fn main() {
    appstore_connect_mcp::cli::run(appstore_connect_mcp::provider::Provider::AppStoreConnect).await;
}
