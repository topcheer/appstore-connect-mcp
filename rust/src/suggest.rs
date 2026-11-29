//! suggest.rs — explainable next-step recommendations for one app.
//!
//! A small rule engine over a handful of cheap reads (latest builds, the
//! draft version, IAPs, store listing, review submission). Every suggestion
//! names the recipe to run and the reason. Works in demo mode (fixtures) and
//! against Apple; nothing here mutates anything.

use crate::mcp::Mcp;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub recipe_id: String,
    pub title: String,
    pub reason: String,
    /// Lower runs first.
    pub priority: u8,
    pub destructive: bool,
}

#[derive(Serialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub app_id: String,
    pub app_name: String,
    pub latest_build: Option<BuildState>,
    pub draft_version: Option<VersionState>,
    pub latest_valid_build: Option<String>,
    pub iaps_missing_metadata: Vec<String>,
    pub privacy_policy_missing: bool,
    pub beta_groups: usize,
    pub review_submission_state: Option<String>,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BuildState {
    pub version: String,
    pub processing_state: String,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VersionState {
    pub id: String,
    pub version_string: String,
    pub app_version_state: String,
    pub has_build: bool,
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

/// Gather the app state with a few reads (demo-aware, no telemetry noise).
pub async fn inspect(mcp: &Arc<Mcp>, app_id: &str) -> Result<AppState, String> {
    let app = mcp
        .query_operation("apps_getInstance", serde_json::json!({ "id": app_id }))
        .await?;
    let app_name = s(&app["data"]["attributes"]["name"]).unwrap_or_else(|| "App".into());

    let builds = mcp
        .query_operation(
            "apps_builds_getToManyRelated",
            serde_json::json!({ "id": app_id, "sort": "-uploadedDate", "limit": 5 }),
        )
        .await
        .unwrap_or(Value::Null);
    let builds: Vec<&Value> = builds["data"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let latest_build = builds.first().and_then(|b| {
        Some(BuildState {
            version: s(&b["attributes"]["version"])?,
            processing_state: s(&b["attributes"]["processingState"])?,
        })
    });
    let latest_valid_build = builds
        .iter()
        .find(|b| s(&b["attributes"]["processingState"]).as_deref() == Some("VALID"))
        .and_then(|b| s(&b["attributes"]["version"]));

    let versions = mcp
        .query_operation(
            "apps_appStoreVersions_getToManyRelated",
            serde_json::json!({ "id": app_id, "filter[platform]": "IOS", "limit": 3 }),
        )
        .await
        .unwrap_or(Value::Null);
    let draft_version = versions["data"]
        .as_array()
        .and_then(|a| {
            a.iter().find(|v| {
                matches!(
                    s(&v["attributes"]["appVersionState"]).as_deref(),
                    Some("PREPARE_FOR_SUBMISSION")
                        | Some("DEVELOPER_REJECTED")
                        | Some("REJECTED")
                        | Some("METADATA_REJECTED")
                        | Some("WAITING_FOR_REVIEW")
                        | Some("INVALID_BINARY")
                )
            })
        })
        .and_then(|v| {
            Some(VersionState {
                id: s(&v["id"])?,
                version_string: s(&v["attributes"]["versionString"])?,
                app_version_state: s(&v["attributes"]["appVersionState"])?,
                has_build: !v["relationships"]["build"]["data"].is_null(),
            })
        });

    let iaps = mcp
        .query_operation(
            "apps_inAppPurchasesV2_getToManyRelated",
            serde_json::json!({ "id": app_id, "limit": 100 }),
        )
        .await
        .unwrap_or(Value::Null);
    let iaps_missing_metadata = iaps["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|i| s(&i["attributes"]["state"]).as_deref() == Some("MISSING_METADATA"))
                .filter_map(|i| s(&i["attributes"]["name"]))
                .collect()
        })
        .unwrap_or_default();

    // Privacy policy lives on the appInfo localization: app → appInfos → localizations.
    let app_infos = mcp
        .query_operation(
            "apps_appInfos_getToManyRelated",
            serde_json::json!({ "id": app_id, "limit": 1 }),
        )
        .await
        .unwrap_or(Value::Null);
    let app_info_id = app_infos["data"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|i| s(&i["id"]));
    let privacy_policy_missing = match app_info_id {
        Some(info_id) => {
            let listing = mcp
                .query_operation(
                    "appInfos_appInfoLocalizations_getToManyRelated",
                    serde_json::json!({ "id": info_id }),
                )
                .await
                .unwrap_or(Value::Null);
            listing["data"]
                .as_array()
                .map(|a| {
                    !a.is_empty()
                        && a.iter()
                            .all(|l| l["attributes"]["privacyPolicyUrl"].is_null())
                })
                .unwrap_or(false)
        }
        None => false,
    };

    let groups = mcp
        .query_operation(
            "apps_betaGroups_getToManyRelated",
            serde_json::json!({ "id": app_id, "limit": 1 }),
        )
        .await
        .unwrap_or(Value::Null);
    let beta_groups = groups["data"].as_array().map(|a| a.len()).unwrap_or(0);

    let submissions = mcp
        .query_operation(
            "apps_reviewSubmissions_getToManyRelated",
            serde_json::json!({ "id": app_id, "limit": 1, "sort": "-submittedDate" }),
        )
        .await
        .unwrap_or(Value::Null);
    let review_submission_state = submissions["data"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| s(&r["attributes"]["state"]));

    Ok(AppState {
        app_id: app_id.to_string(),
        app_name,
        latest_build,
        draft_version,
        latest_valid_build,
        iaps_missing_metadata,
        privacy_policy_missing,
        beta_groups,
        review_submission_state,
    })
}

/// The rules. Keep every reason concrete (names, versions, states).
pub fn rules(state: &AppState) -> Vec<Suggestion> {
    let mut out = Vec::new();
    if let Some(b) = &state.latest_build {
        if b.processing_state == "PROCESSING" {
            out.push(Suggestion {
                recipe_id: "find-latest-build".into(),
                title: format!("Build {} is still processing", b.version),
                reason: format!(
                    "Apple is still processing build {} ({}). Poll until it is VALID, then attach it to the version.",
                    b.version, b.processing_state
                ),
                priority: 1,
                destructive: false,
            });
        } else if b.processing_state == "INVALID" {
            out.push(Suggestion {
                recipe_id: "upload-build".into(),
                title: format!("Build {} failed processing", b.version),
                reason: format!(
                    "Build {} is INVALID — check the email from App Store Connect for the reason (bitcode, icons, entitlements) and upload a new build.",
                    b.version
                ),
                priority: 1,
                destructive: false,
            });
        }
    }
    if let Some(v) = &state.draft_version {
        if !v.has_build {
            if let Some(b) = &state.latest_valid_build {
                out.push(Suggestion {
                    recipe_id: "replace-build-on-version".into(),
                    title: format!("Attach build {} to v{}", b, v.version_string),
                    reason: format!(
                        "Version {} ({}) has no build yet; build {} is VALID and can be attached.",
                        v.version_string, v.app_version_state, b
                    ),
                    priority: 2,
                    destructive: false,
                });
            }
        } else if v.app_version_state == "PREPARE_FOR_SUBMISSION" {
            out.push(Suggestion {
                recipe_id: "submit-for-review".into(),
                title: format!("v{} is ready to submit", v.version_string),
                reason: format!(
                    "Version {} has build attached and is in PREPARE_FOR_SUBMISSION — create the review submission when the listing is complete.",
                    v.version_string
                ),
                priority: 5,
                destructive: false,
            });
        }
        if state.privacy_policy_missing {
            out.push(Suggestion {
                recipe_id: "update-store-listing".into(),
                title: "Add a privacy policy URL".into(),
                reason: "Every app listing needs a privacy policy URL before App Review will accept the submission.".into(),
                priority: 3,
                destructive: false,
            });
        }
    }
    if !state.iaps_missing_metadata.is_empty() {
        out.push(Suggestion {
            recipe_id: "create-iap".into(),
            title: format!(
                "{} IAP{} missing metadata",
                state.iaps_missing_metadata.len(),
                if state.iaps_missing_metadata.len() == 1 {
                    ""
                } else {
                    "s"
                }
            ),
            reason: format!(
                "{} cannot be submitted with the version until its metadata is complete.",
                state.iaps_missing_metadata.join(", ")
            ),
            priority: 3,
            destructive: false,
        });
    }
    if state.beta_groups == 0 && (state.draft_version.is_some() || state.latest_build.is_some()) {
        out.push(Suggestion {
            recipe_id: "testflight-distribute".into(),
            title: "Set up TestFlight".into(),
            reason: "No beta group yet — create one and add testers so builds can be distributed before review.".into(),
            priority: 6,
            destructive: false,
        });
    }
    if let Some(sub) = &state.review_submission_state {
        if sub == "UNRESOLVED_ISSUES" {
            out.push(Suggestion {
                recipe_id: "submit-for-review".into(),
                title: "Review submission has unresolved issues".into(),
                reason: "Apple flagged issues on the last submission — resolve them in App Store Connect and resubmit.".into(),
                priority: 1,
                destructive: false,
            });
        }
    }
    out.sort_by_key(|s| s.priority);
    out
}

pub async fn suggest(mcp: &Arc<Mcp>, app_id: &str) -> Result<(AppState, Vec<Suggestion>), String> {
    let state = inspect(mcp, app_id).await?;
    Ok((state.clone(), rules(&state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::Telemetry;

    fn mcp() -> Arc<Mcp> {
        let m = Arc::new(Mcp::new_mobile(Arc::new(Telemetry::new())));
        m.set_demo(true);
        m
    }

    #[tokio::test]
    async fn demo_app_yields_the_expected_suggestions_in_order() {
        let (state, list) = suggest(&mcp(), "1600000001").await.unwrap();
        assert_eq!(state.app_name, "Rocket Notes");
        assert_eq!(
            state.latest_build.as_ref().unwrap().processing_state,
            "PROCESSING"
        );
        assert_eq!(state.draft_version.as_ref().unwrap().version_string, "1.3");
        assert!(
            state.privacy_policy_missing,
            "privacy policy read via appInfo"
        );
        let ids: Vec<&str> = list.iter().map(|s| s.recipe_id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "find-latest-build",
                "replace-build-on-version",
                "update-store-listing",
                "create-iap"
            ]
        );
        assert!(
            list[1].reason.contains("1230"),
            "names the VALID build: {}",
            list[1].reason
        );
        assert!(list[2].reason.contains("privacy policy"));
    }

    /// Against the real API when ASC_LIVE=1 + env creds are present.
    #[tokio::test]
    async fn live_inspect_against_apple_when_configured() {
        let Ok(p8_path) = std::env::var("APP_STORE_CONNECT_P8_FILE") else {
            return;
        };
        if std::env::var("ASC_LIVE").as_deref() != Ok("1") {
            return;
        }
        let issuer = std::env::var("APP_STORE_CONNECT_ISSUER_ID").unwrap();
        let key_id = std::env::var("APP_STORE_CONNECT_KEY_ID").unwrap();
        let p8 = std::fs::read_to_string(p8_path).unwrap();
        let mcp = Arc::new(Mcp::new(
            crate::types::Credentials {
                issuer_id: issuer,
                key_id,
                private_key: crate::auth::parse_private_key(&p8),
            },
            false,
        ));
        let apps = mcp
            .query_operation(
                "apps_getCollection",
                serde_json::json!({ "limit": 200, "fields[apps]": "name,bundleId" }),
            )
            .await
            .unwrap();
        let n = apps["data"].as_array().map(|a| a.len()).unwrap_or(0);
        eprintln!("LIVE apps={n}");
        assert!(n > 0, "{apps}");
        let first = apps["data"][0]["id"].as_str().unwrap().to_string();
        let (state, list) = suggest(&mcp, &first).await.unwrap();
        eprintln!(
            "LIVE state={}",
            serde_json::to_string_pretty(&state).unwrap()
        );
        eprintln!(
            "LIVE suggestions={}",
            serde_json::to_string_pretty(&list).unwrap()
        );
    }

    #[test]
    fn rules_handle_missing_data_without_panicking() {
        let list = rules(&AppState::default());
        assert!(list.is_empty());
    }
}
