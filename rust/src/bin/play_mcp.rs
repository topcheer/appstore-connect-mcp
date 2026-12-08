//! play-mcp - Google Play binary.
//!
//! Same four MCP tools as `appstore-connect-mcp`, backed by a Google Play
//! service account: Play Developer API (publishing, monetization, orders,
//! purchases, reviews), Play Developer Reporting (vitals), Play Games Services
//! configuration/management, Play Integrity and managed Google Play.
//!
//! Environment variables:
//!   GOOGLE_PLAY_SERVICE_ACCOUNT_FILE  Path to the Google service-account JSON
//!   GOOGLE_PLAY_SERVICE_ACCOUNT_JSON  The same JSON inline
//!   GOOGLE_PLAY_SCOPES               Optional scope override (space separated)
//!   GPLAY_UPLOAD_ROOTS               Colon-separated directories uploads may read
//!   MCP_DEMO=1                       Rehearse against fixtures, no network
//!   ASCHUB_DEMO_WITHOUT_KEY=1        The same, only while no credentials were found
//!                                    (written by the hub app until the user adds a key)
//!   MCP_TRANSPORT / MCP_PORT / MCP_HOST / MCP_VERBOSE  as for the Apple server

#[tokio::main]
async fn main() {
    appstore_connect_mcp::cli::run(appstore_connect_mcp::provider::Provider::GooglePlay).await;
}
