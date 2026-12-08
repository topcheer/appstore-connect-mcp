//! types.rs — shared configuration types.

use serde::{Deserialize, Serialize};

/// Credentials for the App Store Connect API.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Credentials {
    pub issuer_id: String,
    pub key_id: String,
    /// PEM-formatted ECDSA P-256 private key.
    pub private_key: String,
}

/// Server configuration resolved from CLI flags + environment.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub credentials: Credentials,
    /// `play-mcp`: the Google Play credentials (service account or token).
    pub google: Option<crate::gplay::auth::GoogleCredentials>,
    /// `msstore-mcp`: the Azure AD credentials of the Microsoft Store server.
    pub microsoft: Option<crate::msstore::MsCredentials>,
    pub transport: Transport,
    pub port: u16,
    pub host: String,
    pub verbose: bool,
    /// R-DEMO-1: this run answers from fixtures and nothing is sent to the store
    /// (`MCP_DEMO=1`, or the hub apps' `ASCHUB_DEMO_WITHOUT_KEY=1` with no key found).
    /// Decided once in the loader, so startup never validates or mints in a demo run.
    pub demo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Stdio,
    Http,
}
