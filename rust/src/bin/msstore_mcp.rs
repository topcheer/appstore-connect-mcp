//! msstore-mcp - Microsoft Store binary.
//!
//! Same four MCP tools as `appstore-connect-mcp`, backed by the Microsoft Store
//! submission API of Partner Center (apps, app submissions, package flights,
//! add-ons): create a submission from the published one, upload the package
//! archive to its fileUploadUrl, update the resource, commit and poll.
//!
//! Environment variables:
//!   MICROSOFT_STORE_TENANT_ID        Azure AD tenant id of the application
//!   MICROSOFT_STORE_CLIENT_ID        Azure AD client id
//!   MICROSOFT_STORE_CLIENT_SECRET    Azure AD client secret (key)
//!   MICROSOFT_STORE_ACCESS_TOKEN     A pre-minted token instead of the triple
//!   MSSTORE_UPLOAD_ROOTS             Os-separated directories uploads may read
//!   MSSTORE_API_BASE                 API base URL override (tests, proxies)
//!   MCP_DEMO=1                       Rehearse against fixtures, no network
//!   ASCHUB_DEMO_WITHOUT_KEY=1        The same, only while no credentials were found
//!                                    (written by the hub app until the user adds a key)
//!   MCP_TRANSPORT / MCP_PORT / MCP_HOST / MCP_VERBOSE  as for the Apple server

#[tokio::main]
async fn main() {
    appstore_connect_mcp::cli::run(appstore_connect_mcp::provider::Provider::MicrosoftStore).await;
}
