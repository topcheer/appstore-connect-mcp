//! provider.rs - store provider abstraction shared by the three binaries.
//!
//! One library serves three providers: App Store Connect (Apple, JSON:API),
//! Google Play (six REST APIs) and Microsoft Store (submission API). Every
//! catalog operation carries an `api` id and `ToolDef::provider()` maps it to a
//! provider. Apple operations predate the field and default to `APPLE_API`.

use crate::data::ToolDef;

pub const APP_STORE_CONNECT: &str = "appstore-connect";
pub const GOOGLE_PLAY: &str = "google-play";
pub const MICROSOFT_STORE: &str = "microsoft-store";

/// Apple's API id; `ToolDef.api` is absent in tools.json.
pub const APPLE_API: &str = "appstoreconnect";

/// Microsoft Store submission API id and base URL (`/v1.0/my` prefix included:
/// catalog paths are relative to it).
pub const MICROSOFT_API: &str = "submission";
pub const MICROSOFT_API_BASE: &str = "https://manage.devcenter.microsoft.com/v1.0/my";

/// Google REST APIs in scope (catalog order) with their hosts. Play EMM
/// (`androidenterprise`) is deliberately excluded: it is for EMM vendors only.
pub const GOOGLE_APIS: &[(&str, &str)] = &[
    (
        "androidpublisher",
        "https://androidpublisher.googleapis.com",
    ),
    ("reporting", "https://playdeveloperreporting.googleapis.com"),
    (
        "gamesconfiguration",
        "https://gamesconfiguration.googleapis.com",
    ),
    ("gamesmanagement", "https://gamesmanagement.googleapis.com"),
    ("playcustomapp", "https://playcustomapp.googleapis.com"),
    ("playintegrity", "https://playintegrity.googleapis.com"),
];

/// Base URL of a Google or Microsoft API id, None for unknown ids.
pub fn base_url_for_api(api: &str) -> Option<&'static str> {
    if api == MICROSOFT_API {
        return Some(MICROSOFT_API_BASE);
    }
    GOOGLE_APIS
        .iter()
        .find(|(id, _)| *id == api)
        .map(|(_, url)| *url)
}

pub fn is_google_api(api: &str) -> bool {
    api != MICROSOFT_API && base_url_for_api(api).is_some()
}

/// In-process API base overrides (api id -> base URL), consulted before the
/// `GOOGLE_PLAY_API_BASE` environment variable. Tests install them per test
/// instead of mutating the process environment.
static API_BASE_OVERRIDE: std::sync::RwLock<Option<std::collections::BTreeMap<String, String>>> =
    std::sync::RwLock::new(None);

/// Install (or clear with `None`) API base URL overrides for this process.
pub fn set_api_base_override(map: Option<std::collections::BTreeMap<String, String>>) {
    *API_BASE_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = map;
}

/// Base URL for an API id, honouring the in-process override and the
/// `GOOGLE_PLAY_API_BASE` environment variable (a JSON object of api id ->
/// base URL; used by tests and corporate proxies).
pub fn resolve_base_url(api: &str) -> String {
    if let Some(base) = API_BASE_OVERRIDE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(api))
    {
        return base.trim_end_matches('/').to_string();
    }
    if let Ok(raw) = std::env::var("GOOGLE_PLAY_API_BASE")
        && let Ok(map) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&raw)
        && let Some(base) = map.get(api)
    {
        return base.trim_end_matches('/').to_string();
    }
    base_url_for_api(api).unwrap_or_default().to_string()
}

/// Provider id for an API id; unknown ids fall back to Apple so a malformed
/// catalog entry can never be routed to Google by accident.
pub fn provider_for_api(api: &str) -> &'static str {
    if api == MICROSOFT_API {
        return MICROSOFT_STORE;
    }
    if is_google_api(api) {
        GOOGLE_PLAY
    } else {
        APP_STORE_CONNECT
    }
}

/// Which store a binary serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    AppStoreConnect,
    GooglePlay,
    MicrosoftStore,
}

impl Provider {
    pub fn id(&self) -> &'static str {
        match self {
            Provider::AppStoreConnect => APP_STORE_CONNECT,
            Provider::GooglePlay => GOOGLE_PLAY,
            Provider::MicrosoftStore => MICROSOFT_STORE,
        }
    }

    /// Binary name used in `--help`.
    pub fn bin_name(&self) -> &'static str {
        match self {
            Provider::AppStoreConnect => "appstore-connect-mcp",
            Provider::GooglePlay => "play-mcp",
            Provider::MicrosoftStore => "msstore-mcp",
        }
    }

    pub fn about(&self) -> &'static str {
        match self {
            Provider::AppStoreConnect => {
                "App Store Connect MCP server exposing the full ASC API via 4 tools"
            }
            Provider::GooglePlay => {
                "Google Play MCP server exposing the Play Developer, Reporting, Play Games and Integrity APIs via 4 tools"
            }
            Provider::MicrosoftStore => {
                "Microsoft Store MCP server exposing the Partner Center submission API (apps, packages, flights, add-ons) via 4 tools"
            }
        }
    }

    pub fn from_id(id: &str) -> Option<Provider> {
        match id {
            APP_STORE_CONNECT => Some(Provider::AppStoreConnect),
            GOOGLE_PLAY => Some(Provider::GooglePlay),
            MICROSOFT_STORE => Some(Provider::MicrosoftStore),
            _ => None,
        }
    }
}

/// What a provider has to answer before `call_api` can run an operation.
/// The transport half (authorize / prepare / normalize_error) is added with the
/// Google HTTP module; Apple's implementation wraps the existing client code.
pub trait ProviderApi: Send + Sync {
    fn id(&self) -> &'static str;
    /// Absolute base URL (no trailing slash) for an operation.
    fn base_url(&self, op: &ToolDef) -> String;
    /// Reason when the operation is destructive and needs `confirm: true`.
    fn is_dangerous<'a>(&self, op: &'a ToolDef) -> Option<&'a str>;
}

pub struct AppStoreConnect;

impl ProviderApi for AppStoreConnect {
    fn id(&self) -> &'static str {
        APP_STORE_CONNECT
    }

    fn base_url(&self, _op: &ToolDef) -> String {
        "https://api.appstoreconnect.apple.com".to_string()
    }

    fn is_dangerous<'a>(&self, op: &'a ToolDef) -> Option<&'a str> {
        // Apple operations carry no danger flag in the catalog (every write is
        // reversible through the API), so the catalog flag is the only source.
        op.dangerous.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_apis_map_to_their_hosts() {
        assert_eq!(
            base_url_for_api("androidpublisher"),
            Some("https://androidpublisher.googleapis.com")
        );
        assert!(is_google_api("reporting"));
        assert!(!is_google_api("androidenterprise"), "EMM stays excluded");
        assert_eq!(base_url_for_api("nope"), None);
    }

    #[test]
    fn provider_ids_round_trip() {
        assert_eq!(provider_for_api(APPLE_API), APP_STORE_CONNECT);
        assert_eq!(provider_for_api("playintegrity"), GOOGLE_PLAY);
        assert_eq!(provider_for_api("unknown"), APP_STORE_CONNECT);
        assert_eq!(provider_for_api(MICROSOFT_API), MICROSOFT_STORE);
        assert_eq!(base_url_for_api(MICROSOFT_API), Some(MICROSOFT_API_BASE));
        assert!(!is_google_api(MICROSOFT_API));
        for p in [
            Provider::AppStoreConnect,
            Provider::GooglePlay,
            Provider::MicrosoftStore,
        ] {
            assert_eq!(Provider::from_id(p.id()), Some(p));
            assert!(!p.bin_name().is_empty());
        }
    }

    #[test]
    fn apple_provider_uses_the_catalog_danger_flag() {
        let op = crate::data::ToolDef {
            name: "x".into(),
            summary: String::new(),
            description: String::new(),
            method: "DELETE".into(),
            path: "/".into(),
            category: String::new(),
            path_params: vec![],
            query_params: vec![],
            has_body: false,
            body_schema_ref: None,
            response_schema: None,
            api: None,
            quota_bucket: None,
            scopes: None,
            dangerous: Some("deletes the app".into()),
            edit_scoped: false,
            upload: None,
            download: false,
            download_path: None,
            metric_set: None,
        };
        let p = AppStoreConnect;
        assert_eq!(p.base_url(&op), "https://api.appstoreconnect.apple.com");
        assert_eq!(p.is_dangerous(&op), Some("deletes the app"));
        assert_eq!(op.api_id(), APPLE_API);
        assert_eq!(op.provider(), APP_STORE_CONNECT);
    }
}
