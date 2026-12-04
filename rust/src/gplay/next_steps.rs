//! next_steps.rs — "Next steps" for one Google Play package (design 5.11, R-FLOW-3).
//!
//! A pure rule engine over a handful of cheap reads (tracks, listings, graphics,
//! subscriptions, one-time products, reviews, vitals anomalies, error issues).
//! Every suggestion names the `gplay-*` recipe that fixes it and the reason.
//! Reads only; the edit opened to list tracks/listings is deleted, never committed.

use crate::mcp::Mcp;
use crate::suggest::Suggestion;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Raw API responses the rules look at. Kept verbatim so the app can show
/// what was observed; nothing here is a token or a request body.
#[derive(Serialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct PackageState {
    pub package: String,
    pub tracks: Value,
    pub listings: Value,
    pub images: Value,
    pub subscriptions: Value,
    pub one_time_products: Value,
    pub reviews: Value,
    pub anomalies: Value,
    pub error_issues: Value,
    /// Reads that failed (API disabled, permission); the rules depending on them are skipped.
    pub unavailable: Vec<String>,
}

fn arr<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v[key]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

fn seconds(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

/// Design 5.11, rule by rule. Lower priority runs first.
pub fn derive(state: &PackageState) -> Vec<Suggestion> {
    let mut out = Vec::new();
    let mut push =
        |recipe: &str, title: String, reason: String, priority: u8, destructive: bool| {
            if !out.iter().any(|s: &Suggestion| s.title == title) {
                out.push(Suggestion {
                    recipe_id: recipe.into(),
                    title,
                    reason,
                    priority,
                    destructive,
                });
            }
        };

    // 1. Staged rollout in progress on production.
    for t in arr(&state.tracks, "tracks") {
        for r in arr(t, "releases") {
            if r["status"] == "inProgress" {
                let frac = r["userFraction"].as_f64().unwrap_or(0.0);
                let pct = (frac * 1000.0).round() / 10.0;
                push(
                    "gplay-staged-rollout",
                    format!(
                        "Staged rollout at {pct}% on {}",
                        t["track"].as_str().unwrap_or("track")
                    ),
                    format!(
                        "Release {} is {}% complete; halt or raise it with edits_tracks_update.",
                        r["name"].as_str().unwrap_or("?"),
                        pct
                    ),
                    1,
                    true,
                );
            }
        }
    }

    // 2. A test track has a newer build than production.
    let max_codes = |track: &str| -> Vec<i64> {
        arr(&state.tracks, "tracks")
            .iter()
            .filter(|t| t["track"] == track)
            .flat_map(|t| arr(t, "releases"))
            .flat_map(|r| arr(r, "versionCodes"))
            .filter_map(|v| {
                v.as_str()
                    .and_then(|s| s.parse().ok())
                    .or_else(|| v.as_i64())
            })
            .collect()
    };
    let prod = max_codes("production").into_iter().max();
    for test in ["internal", "alpha", "beta"] {
        if let Some(newer) = max_codes(test)
            .into_iter()
            .max()
            .filter(|c| prod.is_some_and(|p| *c > p))
        {
            push(
                "gplay-release-to-track",
                format!("Promote build {newer} from {test} to production"),
                format!(
                    "Build {newer} is on the {test} track; production is on {}.",
                    prod.unwrap_or(0)
                ),
                2,
                true,
            );
            break;
        }
    }

    // 3. Any listing locale missing title or fullDescription.
    let missing: Vec<String> = arr(&state.listings, "listings")
        .iter()
        .filter(|l| {
            l["title"].as_str().is_none_or(|s| s.trim().is_empty())
                || l["fullDescription"]
                    .as_str()
                    .is_none_or(|s| s.trim().is_empty())
        })
        .filter_map(|l| l["language"].as_str().map(str::to_string))
        .collect();
    if !missing.is_empty() {
        push(
            "gplay-store-listing",
            format!("Complete store listing ({})", missing.join(", ")),
            "These locales have no title or no full description; Play requires both before a release can be reviewed.".into(),
            3,
            false,
        );
    }

    // 4. Default locale has fewer than 2 phone screenshots (edits_images_list -> {"images": [...]}).
    let default_lang = arr(&state.listings, "listings")
        .iter()
        .find_map(|l| l["language"].as_str())
        .unwrap_or("en-US");
    let phones = arr(&state.images, "images").len();
    if !state.images.is_null() && phones < 2 {
        push(
            "gplay-store-graphics",
            format!("Add phone screenshots ({default_lang})"),
            format!(
                "The default listing has {phones} phone screenshot(s); Google requires at least 2 and recommends 4-8."
            ),
            4,
            false,
        );
    }

    // 5. Subscription base plans / offers still in DRAFT.
    let drafts: Vec<String> = arr(&state.subscriptions, "subscriptions")
        .iter()
        .flat_map(|s| {
            let pid = s["productId"].as_str().unwrap_or("?");
            arr(s, "basePlans").into_iter().flat_map(move |b| {
                let mut v = Vec::new();
                if b["state"] == "DRAFT" {
                    v.push(format!("{pid}/{}", b["basePlanId"].as_str().unwrap_or("?")));
                }
                v.extend(
                    arr(b, "offers")
                        .into_iter()
                        .filter(|o| o["state"] == "DRAFT")
                        .map(move |o| {
                            format!(
                                "{pid}/{}#{}",
                                b["basePlanId"].as_str().unwrap_or("?"),
                                o["offerId"].as_str().unwrap_or("?")
                            )
                        }),
                );
                v
            })
        })
        .collect();
    if !drafts.is_empty() {
        push(
            "gplay-subscriptions",
            format!("Activate base plan / offer ({})", drafts.join(", ")),
            "Draft base plans and offers are not visible to testers or buyers; activate them before referencing them in a release.".into(),
            5,
            false,
        );
    }

    // 6. One-time products with no ACTIVE offer.
    let inactive: Vec<String> = arr(&state.one_time_products, "oneTimeProducts")
        .iter()
        .filter(|p| {
            let offers: Vec<&Value> = arr(p, "purchaseOptions")
                .iter()
                .flat_map(|o| arr(o, "offers"))
                .collect();
            offers.is_empty() || offers.iter().all(|o| o["state"] != "ACTIVE")
        })
        .filter_map(|p| p["productId"].as_str().map(str::to_string))
        .collect();
    if !inactive.is_empty() {
        push(
            "gplay-one-time-products",
            format!("Activate an offer ({})", inactive.join(", ")),
            "These in-app products have no active purchase-option offer, so they cannot be bought yet.".into(),
            5,
            false,
        );
    }

    // 7. Reviews from the last 7 days without a developer reply.
    let now = unix_now();
    let unanswered = arr(&state.reviews, "reviews")
        .iter()
        .filter(|r| {
            let comments = arr(r, "comments");
            let recent = comments
                .iter()
                .rev()
                .find(|c| c["userComment"].is_object())
                .and_then(|c| seconds(&c["userComment"]["lastModified"]["seconds"]))
                .is_some_and(|s| now - s <= 7 * 86400);
            let answered = comments.iter().any(|c| {
                c["developerComment"]["text"]
                    .as_str()
                    .is_some_and(|t| !t.trim().is_empty())
            });
            recent && !answered
        })
        .count();
    if unanswered > 0 {
        push(
            "gplay-reply-to-reviews",
            format!("{unanswered} unanswered reviews"),
            format!(
                "{unanswered} review(s) from the last 7 days have no developer reply; replying improves rating and surfaces bugs."
            ),
            6,
            false,
        );
    }

    // 8. Vitals anomalies (crash / ANR / LMK).
    fn metric_label(name: &str) -> &str {
        let n = name.rsplit('/').next().unwrap_or(name);
        match n {
            n if n.contains("crashRate") => "crash rate",
            n if n.contains("anrRate") => "ANR rate",
            n if n.contains("excessiveWakeupRate") => "wakeups",
            n if n.contains("stuckBackgroundWakelockRate") => "wakelocks",
            _ => n,
        }
    }
    let anomalies: Vec<&str> = arr(&state.anomalies, "anomalies")
        .iter()
        .filter_map(|a| a["metricSet"].as_str().or_else(|| a["name"].as_str()))
        .map(metric_label)
        .collect();
    if !anomalies.is_empty() {
        push(
            "gplay-vitals-crash-anr",
            format!("Vitals anomaly: {}", anomalies.join(", ")),
            format!(
                "Play flagged a new {} anomaly for this package; check the crash/ANR reports before the next rollout.",
                anomalies.join(", ")
            ),
            7,
            false,
        );
    }

    // 9. Error issues with a recent active period.
    // `recentTime.seconds` is a string in the real API and a number in the fixtures.
    let issue = arr(&state.error_issues, "errorIssues")
        .iter()
        .find(|i| {
            !i["activePeriod"]["recentTime"]["seconds"].is_null()
                || !i["activePeriod"]["recent"].is_null()
        })
        .map(|i| i["cause"].as_str().unwrap_or("an error").to_string());
    if let Some(cause) = issue {
        push(
            "gplay-error-reports",
            "Top error issue".into(),
            format!(
                "Recently active: {}",
                cause.chars().take(160).collect::<String>()
            ),
            7,
            false,
        );
    }
    out
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Read-only inspection: tracks and listings need an edit, which is deleted again.
pub async fn inspect(mcp: &Arc<Mcp>, package: &str) -> Result<PackageState, String> {
    let mut s = PackageState {
        package: package.into(),
        ..Default::default()
    };
    let pkg = json!({ "packageName": package });
    let edit = mcp.query_gplay("edits_insert", pkg.clone()).await?;
    let edit_id = edit["id"].as_str().unwrap_or("").to_string();
    if edit_id.is_empty() {
        return Err("could not open an edit".into());
    }
    let with_edit = json!({ "packageName": package, "editId": edit_id });
    s.tracks = mcp
        .query_gplay("edits_tracks_list", with_edit.clone())
        .await
        .unwrap_or(Value::Null);
    s.listings = mcp
        .query_gplay("edits_listings_list", with_edit.clone())
        .await
        .unwrap_or(Value::Null);
    s.images = mcp.query_gplay("edits_images_list", json!({ "packageName": package, "editId": edit_id, "language": "en-US", "imageType": "phoneScreenshots" })).await.unwrap_or(Value::Null);
    let _ = mcp.query_gplay("edits_delete", with_edit).await;

    s.subscriptions = mcp
        .query_gplay(
            "monetization_subscriptions_list",
            json!({ "packageName": package, "pageSize": 50 }),
        )
        .await
        .unwrap_or(Value::Null);
    s.one_time_products = mcp
        .query_gplay(
            "monetization_onetimeproducts_list",
            json!({ "packageName": package, "pageSize": 50 }),
        )
        .await
        .unwrap_or(Value::Null);
    s.reviews = mcp
        .query_gplay(
            "reviews_list",
            json!({ "packageName": package, "maxResults": 100 }),
        )
        .await
        .unwrap_or(Value::Null);
    s.anomalies = mcp
        .query_gplay(
            "playdeveloperreporting_anomalies_list",
            json!({ "parent": format!("apps/{package}"), "pageSize": 20 }),
        )
        .await
        .unwrap_or(Value::Null);
    s.error_issues = mcp
        .query_gplay(
            "playdeveloperreporting_vitals_errors_issues_search",
            json!({ "parent": format!("apps/{package}"), "pageSize": 5 }),
        )
        .await
        .unwrap_or(Value::Null);
    for (key, v) in [
        ("tracks", &s.tracks),
        ("listings", &s.listings),
        ("subscriptions", &s.subscriptions),
        ("oneTimeProducts", &s.one_time_products),
        ("reviews", &s.reviews),
        ("anomalies", &s.anomalies),
        ("errorIssues", &s.error_issues),
    ] {
        if v.is_null() {
            s.unavailable.push(key.into());
        }
    }
    Ok(s)
}

/// Inspect and derive (demo-aware).
pub async fn suggest(
    mcp: &Arc<Mcp>,
    package: &str,
) -> Result<(PackageState, Vec<Suggestion>), String> {
    let state = inspect(mcp, package).await?;
    Ok((state.clone(), derive(&state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::Telemetry;

    fn state(json_value: Value) -> PackageState {
        // `json_value` may override any field by name.
        let mut s = PackageState::default();
        for (k, v) in json_value.as_object().unwrap() {
            match k.as_str() {
                "tracks" => s.tracks = v.clone(),
                "listings" => s.listings = v.clone(),
                "images" => s.images = v.clone(),
                "subscriptions" => s.subscriptions = v.clone(),
                "oneTimeProducts" => s.one_time_products = v.clone(),
                "reviews" => s.reviews = v.clone(),
                "anomalies" => s.anomalies = v.clone(),
                "errorIssues" => s.error_issues = v.clone(),
                _ => {}
            }
        }
        s
    }

    fn titles(list: &[Suggestion]) -> Vec<&str> {
        list.iter().map(|s| s.title.as_str()).collect()
    }

    #[test]
    fn staged_rollout_and_promotion_rules() {
        let s = state(json!({ "tracks": { "tracks": [
            { "track": "production", "releases": [{ "name": "1041", "status": "inProgress", "userFraction": 0.2, "versionCodes": ["1041"] }] },
            { "track": "beta", "releases": [{ "name": "1042", "status": "completed", "versionCodes": ["1042"] }] }
        ] } }));
        let out = derive(&s);
        assert!(out.iter().any(|s| s.recipe_id == "gplay-staged-rollout"
            && s.title.contains("20%")
            && s.destructive));
        assert!(
            out.iter()
                .any(|s| s.recipe_id == "gplay-release-to-track" && s.title.contains("1042"))
        );
        assert_eq!(out[0].priority, 1);
    }

    #[test]
    fn listing_graphics_subscription_product_rules() {
        let s = state(json!({
            "listings": { "listings": [
                { "language": "en-US", "title": "Rocket", "fullDescription": "long" },
                { "language": "de-DE", "title": "Rocket", "fullDescription": "" }
            ] },
            "images": { "images": [{ "id": "a" }] },
            "subscriptions": { "subscriptions": [{ "productId": "premium", "basePlans": [
                { "basePlanId": "monthly", "state": "ACTIVE", "offers": [{ "offerId": "intro", "state": "DRAFT" }] },
                { "basePlanId": "yearly", "state": "DRAFT", "offers": [] }
            ] }] },
            "oneTimeProducts": { "oneTimeProducts": [{ "productId": "coins", "purchaseOptions": [{ "purchaseOptionId": "c", "offers": [{ "offerId": "f", "state": "INACTIVE" }] }] }] }
        }));
        let out = derive(&s);
        let t = titles(&out);
        assert!(
            t.iter()
                .any(|x| x.starts_with("Complete store listing (de-DE)"))
        );
        assert!(t.iter().any(|x| x.starts_with("Add phone screenshots")));
        let plans = t
            .iter()
            .find(|x| x.starts_with("Activate base plan / offer ("))
            .unwrap();
        assert!(
            plans.contains("premium/yearly") && plans.contains("premium/monthly#intro"),
            "{plans}"
        );
        assert!(t.iter().any(|x| x.starts_with("Activate an offer (coins)")));
    }

    #[test]
    fn review_anomaly_and_error_issue_rules() {
        let now = unix_now();
        let s = state(json!({
            "reviews": { "reviews": [
                { "reviewId": "a", "comments": [{ "userComment": { "lastModified": { "seconds": now - 86400 } } }] },
                { "reviewId": "b", "comments": [{ "userComment": { "lastModified": { "seconds": now - 86400 } } }, { "developerComment": { "text": "thanks" } }] },
                { "reviewId": "c", "comments": [{ "userComment": { "lastModified": { "seconds": now - 30 * 86400 } } }] }
            ] },
            "anomalies": { "anomalies": [{ "name": "apps/p/anomalies/x_crashRate" }] },
            "errorIssues": { "errorIssues": [{ "cause": "NPE in Widget.update", "activePeriod": { "recentTime": { "seconds": now } } }] }
        }));
        let out = derive(&s);
        assert!(out.iter().any(|s| s.title == "1 unanswered reviews"));
        assert!(out.iter().any(|s| s.title == "Vitals anomaly: crash rate"));
        assert!(
            out.iter()
                .any(|s| s.title == "Top error issue" && s.reason.contains("Widget.update"))
        );
        // A clean package yields nothing.
        assert!(derive(&PackageState::default()).is_empty());
    }

    #[tokio::test]
    async fn demo_package_yields_the_fixture_next_steps() {
        let m = Arc::new(Mcp::new_google(
            crate::gplay::auth::GoogleCredentials {
                access_token: Some("demo".into()),
                ..Default::default()
            },
            false,
        ));
        m.set_demo(true);
        let (state, list) = suggest(&m, "dev.fixture.app").await.unwrap();
        assert!(state.unavailable.is_empty(), "{:?}", state.unavailable);
        let t = titles(&list);
        assert!(
            t.iter().any(|x| x.starts_with("Staged rollout at 20%")),
            "{t:?}"
        );
        assert!(
            t.iter().any(|x| x.contains("Complete store listing")),
            "{t:?}"
        );
        assert!(
            t.iter().any(|x| x.starts_with("Activate base plan")),
            "{t:?}"
        );
        assert!(t.iter().any(|x| x.ends_with("unanswered reviews")), "{t:?}");
        assert!(t.iter().any(|x| x.starts_with("Vitals anomaly")), "{t:?}");
        assert!(t.iter().any(|x| *x == "Top error issue"), "{t:?}");
        assert!(list.iter().all(|s| s.recipe_id.starts_with("gplay-")));
        // Unknown package -> error, not a panic.
        assert!(suggest(&m, "com.unknown.app").await.is_err());
        let _ = Telemetry::default();
    }
}
