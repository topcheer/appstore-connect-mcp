//! demo.rs — offline demo mode.
//!
//! With demo mode on, `call_api` never touches Apple: reads are answered from
//! `demo/demo.json` (a fictional team "Orbit Labs" / app "Rocket Notes") and
//! writes return synthetic JSON:API success responses so multi-step recipes
//! can be rehearsed. Used for App Review, screenshots and the in-app trial.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const DEMO_JSON: &str = include_str!("../demo/demo.json");

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(DEMO_JSON).expect("demo.json must parse"))
}

pub fn is_demo_app(app_id: &str) -> bool {
    data()["apps"]
        .as_array()
        .is_some_and(|apps| apps.iter().any(|a| a["id"] == app_id))
}

/// Resolve an operation from the fixtures. Returns `(http status, body)` when
/// the operation is demo-able, None when it must be reported as unavailable.
pub fn lookup(
    operation_id: &str,
    path_params: &BTreeMap<String, String>,
    query_params: &BTreeMap<String, Value>,
) -> Option<(u16, Value)> {
    let op = &data()["operations"][operation_id];
    if op.is_null() {
        return None;
    }
    if let Some(by_id) = op.get("byId") {
        let id = path_params.values().next().cloned().unwrap_or_default();
        return match by_id.get(&id) {
            Some(v) => Some((op["status"].as_u64().unwrap_or(200) as u16, v.clone())),
            None => op.get("default").map(|v| {
                let status = op["_defaultStatus"].as_u64().unwrap_or(404) as u16;
                (status, v.clone())
            }),
        };
    }
    let mut body = op.get("response").cloned()?;
    // Honour `limit` on collection reads so paging demos work.
    if let Some(limit) = query_params.get("limit").and_then(Value::as_u64) {
        if let Some(arr) = body.get_mut("data").and_then(Value::as_array_mut) {
            let total = arr.len();
            arr.truncate(limit as usize);
            if let Some(meta) = body.get_mut("meta").and_then(Value::as_object_mut) {
                meta.insert("paging".into(), json!({ "total": total, "limit": limit }));
            }
        }
    }
    Some((op["status"].as_u64().unwrap_or(200) as u16, body))
}

/// Synthetic success for a write. `resource_type` is the JSON:API `data.type`.
pub fn synthetic_write(method: &str, path_template: &str, body: Option<&Value>) -> (u16, Value) {
    let resource_type = body
        .and_then(|b| b.get("data"))
        .and_then(|d| d.get("type"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| infer_type_from_path(path_template));
    let id = format!("demo-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let attributes = body
        .and_then(|b| b.get("data"))
        .and_then(|d| d.get("attributes"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut data_obj = Map::new();
    data_obj.insert("type".into(), json!(resource_type));
    data_obj.insert("id".into(), json!(id));
    data_obj.insert("attributes".into(), attributes);
    data_obj.insert("demo".into(), json!(true));
    let relationships = body
        .and_then(|b| b.get("data"))
        .and_then(|d| d.get("relationships"))
        .cloned();
    if let Some(rel) = relationships {
        data_obj.insert("relationships".into(), rel);
    }
    let status = match method {
        "POST" => 201,
        "DELETE" => 200,
        _ => 200,
    };
    if method == "DELETE" {
        return (
            status,
            json!({ "status": 200, "message": "Success (no content)", "demo": true }),
        );
    }
    (
        status,
        json!({ "data": Value::Object(data_obj), "links": { "self": "demo" } }),
    )
}

fn infer_type_from_path(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or("resources");
    last.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_come_from_fixtures_and_honour_limit() {
        let (status, body) =
            lookup("apps_getCollection", &BTreeMap::new(), &BTreeMap::new()).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body["data"].as_array().unwrap().len(), 2);
        let mut q = BTreeMap::new();
        q.insert("limit".to_string(), json!(1));
        let (_, body) = lookup("apps_getCollection", &BTreeMap::new(), &q).unwrap();
        assert_eq!(body["data"].as_array().unwrap().len(), 1);
        assert!(lookup("nope_nope", &BTreeMap::new(), &BTreeMap::new()).is_none());
    }

    #[test]
    fn by_id_lookup_falls_back_to_default() {
        let mut p = BTreeMap::new();
        p.insert("id".to_string(), "1600000001".to_string());
        let (_, body) = lookup("apps_getInstance", &p, &BTreeMap::new()).unwrap();
        assert_eq!(body["data"]["attributes"]["name"], "Rocket Notes");
        p.insert("id".to_string(), "999".to_string());
        let (status, _) = lookup("apps_getInstance", &p, &BTreeMap::new()).unwrap();
        assert_eq!(status, 404);
    }

    #[test]
    fn writes_return_json_api_success() {
        let body = json!({ "data": { "type": "bundleIds", "attributes": { "name": "x", "identifier": "gg.ai.x", "platform": "IOS" } } });
        let (status, out) = synthetic_write("POST", "/v1/bundleIds", Some(&body));
        assert_eq!(status, 201);
        assert_eq!(out["data"]["type"], "bundleIds");
        assert_eq!(out["data"]["attributes"]["identifier"], "gg.ai.x");
        assert!(out["data"]["id"].as_str().unwrap().starts_with("demo-"));
        let (status, out) = synthetic_write("DELETE", "/v1/bundleIds/{id}", None);
        assert_eq!(status, 200);
        assert!(out["message"].as_str().unwrap().contains("Success"));
    }
}
