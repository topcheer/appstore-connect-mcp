//! gplay — Google Play provider (specs/google-play-hub): service-account auth,
//! error normalization, edit sessions, uploads/downloads and the catalog.

pub mod auth;
pub mod demo;
pub mod error;
pub mod http;
pub mod next_steps;
pub mod paths;
pub mod quota;
pub mod uploads;

pub use http::Runtime;

/// Status of the production track for the Play Console Hub popover (R-MAC-2):
/// what `play-mcp --status <package>` prints. Pure; the CLI feeds it the
/// `edits_tracks` reply (or the error in place of the reply).
pub fn production_status(
    package: &str,
    tracks: &Result<serde_json::Value, String>,
) -> serde_json::Value {
    use serde_json::json;
    let reply = match tracks {
        Ok(v) => v,
        Err(e) => return json!({ "ok": false, "package": package, "error": e }),
    };
    let list = reply
        .get("tracks")
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();
    let Some(prod) = list
        .iter()
        .find(|t| t.get("track").and_then(|s| s.as_str()) == Some("production"))
    else {
        return json!({
            "ok": true, "package": package, "track": null, "versionCodes": [],
            "releaseName": null, "status": "none", "userFraction": 0.0, "rolloutPercent": 0,
            "inProgress": false,
        });
    };
    let releases = prod
        .get("releases")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    let release = releases.first().cloned().unwrap_or(serde_json::Value::Null);
    let codes: Vec<String> = release
        .get("versionCodes")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let status = release
        .get("status")
        .and_then(|s| s.as_str())
        .unwrap_or("unknown")
        .to_string();
    let fraction = release
        .get("userFraction")
        .and_then(|f| f.as_f64())
        .unwrap_or(1.0);
    let in_progress = status == "inProgress" || status == "draft";
    json!({
        "ok": true,
        "package": package,
        "track": "production",
        "versionCodes": codes,
        "releaseName": release.get("name").and_then(|n| n.as_str()),
        "status": status,
        "userFraction": fraction,
        "rolloutPercent": (fraction * 100.0).round() as i64,
        "inProgress": in_progress,
    })
}

#[cfg(test)]
mod status_tests {
    use super::production_status;
    use serde_json::json;

    #[test]
    fn production_status_reads_the_production_release() {
        let v = production_status(
            "com.x",
            &Ok(json!({ "tracks": [
                { "track": "internal", "releases": [{ "status": "completed", "versionCodes": ["9"] }] },
                { "track": "production", "releases": [{ "name": "1.2 (12)", "status": "inProgress",
                    "userFraction": 0.2, "versionCodes": ["12", "11"] }] }
            ] })),
        );
        assert_eq!(v["ok"], json!(true));
        assert_eq!(v["track"], json!("production"));
        assert_eq!(v["releaseName"], json!("1.2 (12)"));
        assert_eq!(v["status"], json!("inProgress"));
        assert_eq!(v["rolloutPercent"], json!(20));
        assert_eq!(v["versionCodes"], json!(["12", "11"]));
        assert_eq!(v["inProgress"], json!(true));
    }

    #[test]
    fn production_status_handles_missing_track_and_errors() {
        let none = production_status("com.x", &Ok(json!({ "tracks": [] })));
        assert_eq!(none["ok"], json!(true));
        assert_eq!(none["status"], json!("none"));
        let err = production_status("com.x", &Err("Package not found".into()));
        assert_eq!(err["ok"], json!(false));
        assert_eq!(err["error"], json!("Package not found"));
    }
}
