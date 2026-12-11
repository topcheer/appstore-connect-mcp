//! gplay/demo.rs — Google Play demo mode (design 5.10, R-DEMO-1).
//!
//! With demo mode on, `call_tool` never talks to Google: a curated set of
//! operations is answered from `demo/google-play.json` (the fictional studio
//! "Orbit Labs") and mutated in memory, so multi-step recipes (open edit ->
//! upload -> update track -> validate -> commit, reply to a review, activate a
//! base plan) can be rehearsed. Mutations inside an edit are staged on a
//! snapshot of the package and only become visible after `edits_commit`, like
//! the real API. Anything not covered is reported as unavailable.

use super::http::{EditRegistry, GArgs};
use crate::data::ToolDef;
use crate::mcp::ToolRun;
use crate::telemetry::{RequestInfo, ResponseInfo};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const DEMO_JSON: &str = include_str!("../../demo/google-play.json");

const NOT_A_DEMO_PACKAGE: &str = "Package not found: this demo knows dev.fixture.app (Rocket Notes) and dev.fixture.clock (Orbit Clock).";
const NOT_IN_DEMO: &str = "Not available in demo mode: this operation is not rehearsed here. Demo covers edits (tracks, listings, images, testers, bundles), reviews, products and subscriptions, orders, voided purchases, vitals and app discovery.";

/// Shared, mutable demo world (one per server).
pub struct Demo {
    world: Mutex<Value>,
    /// Open edits: editId -> (package, staged copy of the package's edit data).
    edits: Mutex<BTreeMap<String, (String, Value)>>,
    counter: Mutex<u64>,
}

type Answer = Option<(u16, Value, Option<String>)>;

/// The fixtures carry fixed epoch seconds (reviews, orders, anomalies). Shift them
/// so the newest review is one day old and the anomaly window ends yesterday:
/// "Next steps" (7-day unanswered-review rule) must fire in a demo run on any date.
fn refresh_timestamps(world: &mut Value) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let newest = world["reviews"]
        .as_array()
        .map(|rs| {
            rs.iter()
                .filter_map(|r| r["comments"][0]["userComment"]["lastModified"]["seconds"].as_i64())
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    if newest == 0 {
        return;
    }
    let shift = now - 86400 - newest;
    if shift == 0 {
        return;
    }
    if let Some(rs) = world["reviews"].as_array_mut() {
        for r in rs {
            if let Some(comments) = r["comments"].as_array_mut() {
                for c in comments {
                    for side in ["userComment", "developerComment"] {
                        if let Some(s) = c[side]["lastModified"]["seconds"].as_i64() {
                            c[side]["lastModified"]["seconds"] = json!(s + shift);
                        }
                    }
                }
            }
        }
    }
}

impl Demo {
    pub fn new() -> Self {
        let mut world: Value =
            serde_json::from_str(DEMO_JSON).expect("demo/google-play.json must parse");
        refresh_timestamps(&mut world);
        Self {
            world: Mutex::new(world),
            edits: Mutex::new(BTreeMap::new()),
            counter: Mutex::new(1),
        }
    }

    fn next_id(&self, prefix: &str) -> String {
        let mut c = self.counter.lock().unwrap_or_else(|e| e.into_inner());
        let id = format!("{prefix}{}", *c);
        *c += 1;
        id
    }

    /// Snapshot of everything an edit can change for one package.
    fn snapshot(&self, package: &str) -> Value {
        let w = self.world.lock().unwrap_or_else(|e| e.into_inner());
        json!({
            "tracks": w["tracks"][package].clone(),
            "listings": w["listings"][package].clone(),
            "images": w["images"][package].clone(),
            "testers": w["testers"][package].clone(),
        })
    }

    fn commit(&self, edit_id: &str) -> Result<(), String> {
        let mut edits = self.edits.lock().unwrap_or_else(|e| e.into_inner());
        let Some((package, staged)) = edits.remove(edit_id) else {
            return Err("The edit id is no longer valid (demo): it was committed, deleted or expired. Call edits_insert to open a new edit.".into());
        };
        let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
        for key in ["tracks", "listings", "images", "testers"] {
            w[key][&package] = staged[key].clone();
        }
        Ok(())
    }
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

fn pkg(g: &GArgs) -> &str {
    g.path_params
        .get("packageName")
        .map(String::as_str)
        .unwrap_or("dev.fixture.app")
}

fn str_arg(g: &GArgs, name: &str) -> String {
    g.path_params.get(name).cloned().unwrap_or_default()
}

fn body_obj(g: &GArgs) -> serde_json::Map<String, Value> {
    g.body
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn is_demo_package(d: &Demo, package: &str) -> bool {
    let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
    w["packages"]
        .as_array()
        .is_some_and(|p| p.iter().any(|p| p["packageName"] == package))
}

/// The packages of the fixture studio, in the shape of the Reporting API's
/// `apps:search` (`packageName` + `title`): what `play-mcp --check` reports in
/// demo mode.
pub fn fixture_apps() -> Vec<Value> {
    let d = Demo::new();
    let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
    w["packages"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| json!({ "packageName": p["packageName"], "title": p["appName"] }))
                .collect()
        })
        .unwrap_or_default()
}

fn err(status: u16, message: &str) -> Answer {
    Some((status, Value::Null, Some(message.to_string())))
}

fn ok(status: u16, v: Value) -> Answer {
    Some((status, v, None))
}

/// Serve one operation from the fixtures. `None` means "not rehearsed".
pub(crate) async fn call(
    d: &Arc<Demo>,
    edits: &EditRegistry,
    tool: &ToolDef,
    g: &GArgs,
) -> ToolRun {
    let package = pkg(g).to_string();
    let global = matches!(
        tool.name.as_str(),
        "playdeveloperreporting_apps_search" | "users_list"
    );
    let answer = if !global && !is_demo_package(d, &package) {
        err(404, NOT_A_DEMO_PACKAGE)
    } else {
        dispatch(d, edits, tool, g, &package)
    };
    let request = RequestInfo {
        operation_id: Some(tool.name.clone()),
        provider: Some(tool.provider().to_string()),
        api: Some(tool.api_id().to_string()),
        resource: Some(package.clone()),
        http: Some(tool.method.clone()),
        path: Some(format!("{} (demo)", tool.path)),
        query: serde_json::to_value(&g.query_params).unwrap_or(Value::Null),
        has_body: g.body.is_some(),
    };
    match answer {
        Some((status, v, None)) => ToolRun {
            text: Ok(serde_json::to_string_pretty(&v).unwrap_or_default()),
            request,
            response: ResponseInfo {
                status: "success".into(),
                http_status: Some(status),
                demo: true,
                ..Default::default()
            },
        },
        Some((status, _, Some(message))) => ToolRun {
            text: Err(format!("API Error: HTTP {status} (demo) - {message}")),
            request,
            response: ResponseInfo {
                status: "error".into(),
                http_status: Some(status),
                message: Some(message),
                demo: true,
                ..Default::default()
            },
        },
        None => {
            let msg = format!("{NOT_IN_DEMO} ({})", tool.name);
            ToolRun {
                text: Err(msg.clone()),
                request,
                response: ResponseInfo {
                    status: "error".into(),
                    message: Some(msg),
                    demo: true,
                    ..Default::default()
                },
            }
        }
    }
}

/// Resolve the edit this call belongs to: explicit `editId`, else the open
/// edit registered for the package (the real registry, so the recipe flow
/// works without passing ids).
fn resolve_edit(d: &Demo, edits: &EditRegistry, g: &GArgs, package: &str) -> Option<String> {
    if let Some(id) = g.path_params.get("editId") {
        return Some(id.clone());
    }
    let id = edits.get(package)?;
    d.edits
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&id)
        .then_some(id)
}

fn dispatch(
    d: &Arc<Demo>,
    edits: &EditRegistry,
    tool: &ToolDef,
    g: &GArgs,
    package: &str,
) -> Answer {
    let name = tool.name.as_str();
    let mut edit_id = resolve_edit(d, edits, g, package);
    let needs_edit = tool.path.contains("{editId}") && name != "edits_insert";
    if needs_edit && edit_id.is_none() {
        // Parity with the real transport: an edit-scoped call without an open
        // edit opens one (and reports it as auto-opened).
        edit_id = Some(open_edit(d, edits, package));
    }
    match name {
        // ── edits ────────────────────────────────────────────────────────────
        "edits_insert" => {
            let id = open_edit(d, edits, package);
            ok(200, json!({ "id": id, "expiryTimeSeconds": "7200" }))
        }
        "edits_get" => ok(200, json!({ "id": edit_id.unwrap_or_default() })),
        "edits_validate" => ok(200, json!({ "warnings": [] })),
        "edits_commit" => match d.commit(&edit_id.unwrap_or_default()) {
            Ok(()) => ok(200, json!({ "result": "committed", "demo": true })),
            Err(m) => err(404, &m),
        },
        "edits_delete" => {
            let removed = d
                .edits
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&edit_id.unwrap_or_default())
                .is_some();
            if removed {
                ok(200, json!({}))
            } else {
                err(404, "The edit id is no longer valid (demo).")
            }
        }
        "edits_bundles_upload" | "edits_apks_upload" => {
            if g.file.is_none() && g.content_base64.is_none() {
                return err(
                    400,
                    "This is an upload: pass `filePath` or `contentBase64` (the file is not read in demo mode).",
                );
            }
            ok(
                200,
                json!({ "versionCode": 1042, "sha1": "demo-sha1", "sha256": "demo-sha256" }),
            )
        }
        "edits_tracks_list" => ok(
            200,
            json!({ "tracks": view(d, &edit_id, package, "tracks") }),
        ),
        "edits_tracks_get" => {
            let tracks = view(d, &edit_id, package, "tracks");
            match tracks
                .as_array()
                .and_then(|a| a.iter().find(|t| t["track"] == str_arg(g, "track")))
            {
                Some(t) => ok(200, t.clone()),
                None => err(404, "Track not found (demo)."),
            }
        }
        "edits_tracks_update" | "edits_tracks_patch" => {
            let track = str_arg(g, "track");
            let body = g.body.clone().unwrap_or(Value::Null);
            let releases = body
                .get("releases")
                .or_else(|| body.get("releases"))
                .cloned()
                .unwrap_or(Value::Null);
            if releases.is_null() {
                return err(400, "Missing required field: releases (demo).");
            }
            mutate(d, &edit_id, "tracks", |tracks| {
                if let Some(arr) = tracks.as_array_mut() {
                    let row = arr.iter_mut().find(|t| t["track"] == track);
                    match row {
                        Some(t) => t["releases"] = releases.clone(),
                        None => arr.push(json!({ "track": track, "releases": releases.clone(), "countryTargeting": [] })),
                    }
                }
            });
            let tracks = view(d, &edit_id, package, "tracks");
            let updated = tracks
                .as_array()
                .and_then(|a| a.iter().find(|t| t["track"] == track))
                .cloned()
                .unwrap_or(Value::Null);
            ok(200, updated)
        }
        "edits_listings_list" => {
            let listings = view(d, &edit_id, package, "listings");
            let list: Vec<Value> = listings
                .as_object()
                .map(|o| o.values().cloned().collect())
                .unwrap_or_default();
            ok(200, json!({ "listings": list }))
        }
        "edits_listings_get" => {
            let listings = view(d, &edit_id, package, "listings");
            let l = listings[&str_arg(g, "language")].clone();
            if l.is_null() {
                err(404, "Listing language not found (demo).")
            } else {
                ok(200, l)
            }
        }
        "edits_listings_patch" | "edits_listings_update" => {
            let language = str_arg(g, "language");
            let body = g.body.clone().unwrap_or(Value::Null);
            mutate(d, &edit_id, "listings", |listings| {
                let entry = listings
                    .as_object_mut()
                    .map(|o| o.entry(language.clone()).or_insert(json!({})));
                if let Some(entry) = entry {
                    for (k, v) in body.as_object().cloned().unwrap_or_default() {
                        entry[k] = v;
                    }
                    entry["language"] = json!(language);
                }
            });
            let listings = view(d, &edit_id, package, "listings");
            ok(200, listings[&language].clone())
        }
        "edits_images_list" => {
            let images = view(d, &edit_id, package, "images");
            let lang = str_arg(g, "language");
            let kind = str_arg(g, "imageType");
            ok(
                200,
                json!({ "images": images[&lang][&kind].as_array().cloned().unwrap_or_default() }),
            )
        }
        "edits_images_upload" => {
            let lang = str_arg(g, "language");
            let kind = str_arg(g, "imageType");
            let image = json!({ "id": d.next_id("demo-image-"), "url": "https://demo/image.png", "sha1": "demo", "sha256": "demo", "dimensions": { "width": 1080, "height": 1920 } });
            mutate(d, &edit_id, "images", |images| {
                if let Some(a) = images[&lang][&kind].as_array_mut() {
                    a.push(image.clone())
                }
            });
            ok(200, json!({ "image": image }))
        }
        "edits_images_delete" | "edits_images_deleteall" => {
            let lang = str_arg(g, "language");
            let kind = str_arg(g, "imageType");
            let id = str_arg(g, "imageId");
            mutate(d, &edit_id, "images", |images| {
                if let Some(a) = images[&lang][&kind].as_array_mut() {
                    if name.ends_with("deleteall") || id.is_empty() {
                        a.clear();
                    } else {
                        a.retain(|i| i["id"] != id);
                    }
                }
            });
            ok(200, json!({}))
        }
        "edits_testers_get" => {
            let testers = view(d, &edit_id, package, "testers");
            let t = testers[&str_arg(g, "track")].clone();
            if t.is_null() {
                err(404, "Track not found (demo).")
            } else {
                ok(200, t)
            }
        }
        "edits_testers_update" | "edits_testers_patch" => {
            let track = str_arg(g, "track");
            let groups = body_obj(g)
                .get("googleGroups")
                .cloned()
                .unwrap_or(json!([]));
            mutate(d, &edit_id, "testers", |testers| {
                if let Some(o) = testers.as_object_mut() {
                    o.insert(track.clone(), json!({ "googleGroups": groups }));
                }
            });
            let testers = view(d, &edit_id, package, "testers");
            ok(200, testers[&track].clone())
        }
        "edits_details_get" | "edits_details_patch" => {
            let body = g.body.clone();
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let mut app = w["packages"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["packageName"] == package))
                .cloned()
                .unwrap_or(Value::Null);
            if let Some(b) = body.and_then(|b| b.as_object().cloned()) {
                for (k, v) in b {
                    app[k] = v;
                }
            }
            ok(200, app)
        }
        "edits_countryavailability_get" => ok(
            200,
            json!({ "availabilities": [ { "countryCode": "US", "availability": "AVAILABLE" }, { "countryCode": "DE", "availability": "AVAILABLE" }, { "countryCode": "JP", "availability": "AVAILABLE" } ] }),
        ),
        // ── reviews ──────────────────────────────────────────────────────────
        "reviews_list" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let stars = g.query_params.get("stars").cloned();
            let reviews: Vec<Value> = w["reviews"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|r| stars.as_ref().is_none_or(|s| r["starRating"] == *s))
                .collect();
            ok(
                200,
                json!({ "reviews": reviews, "tokenPagination": { "nextPageToken": "" } }),
            )
        }
        "reviews_get" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            match w["reviews"]
                .as_array()
                .and_then(|a| a.iter().find(|r| r["reviewId"] == str_arg(g, "reviewId")))
            {
                Some(r) => ok(200, r.clone()),
                None => err(404, "Review not found (demo)."),
            }
        }
        "reviews_reply" => {
            let text = body_obj(g).get("replyText").cloned().unwrap_or(Value::Null);
            let mut w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let id = str_arg(g, "reviewId");
            let now = json!({ "seconds": 1794200000 });
            let found = w["reviews"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|r| r["reviewId"] == id));
            match found {
                Some(r) => {
                    r["comments"][0]["developerComment"] =
                        json!({ "text": text, "lastModified": now });
                    let review = r.clone();
                    drop(w);
                    ok(
                        200,
                        json!({ "result": { "replyText": text }, "review": review }),
                    )
                }
                None => err(404, "Review not found (demo)."),
            }
        }
        // ── products / subscriptions ─────────────────────────────────────────
        "monetization_onetimeproducts_list" | "inappproducts_list" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(
                200,
                json!({ "oneTimeProducts": w["oneTimeProducts"].clone() }),
            )
        }
        "monetization_onetimeproducts_get" | "inappproducts_get" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            // The legacy operation names the product `sku`, the current one `productId`.
            let key = match str_arg(g, "productId") {
                k if !k.is_empty() => k,
                _ => str_arg(g, "sku"),
            };
            match w["oneTimeProducts"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["productId"] == key))
            {
                Some(p) => ok(200, p.clone()),
                None => err(404, "Product not found (demo)."),
            }
        }
        "monetization_onetimeproducts_purchaseOptions_offers_list" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let offers = w["oneTimeProducts"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["productId"] == str_arg(g, "productId")))
                .and_then(|p| p["purchaseOptions"].as_array())
                .and_then(|o| {
                    o.iter()
                        .find(|o| o["purchaseOptionId"] == str_arg(g, "purchaseOptionId"))
                })
                .map(|o| o["offers"].clone());
            ok(200, json!({ "offers": offers.unwrap_or(Value::Null) }))
        }
        "monetization_onetimeproducts_purchaseOptions_offers_activate" => {
            let (product, option, offer) = (
                str_arg(g, "productId"),
                str_arg(g, "purchaseOptionId"),
                str_arg(g, "offerId"),
            );
            let mut w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(o) = w["oneTimeProducts"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|p| p["productId"] == product))
                .and_then(|p| p["purchaseOptions"].as_array_mut())
                .and_then(|o| o.iter_mut().find(|o| o["purchaseOptionId"] == option))
                .and_then(|o| o["offers"].as_array_mut())
                .and_then(|a| a.iter_mut().find(|f| f["offerId"] == offer))
            {
                o["state"] = json!("ACTIVE");
                ok(200, json!({ "result": "activated" }))
            } else {
                err(404, "Offer not found (demo).")
            }
        }
        "monetization_subscriptions_list" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(200, json!({ "subscriptions": w["subscriptions"].clone() }))
        }
        "monetization_subscriptions_get" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            match w["subscriptions"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["productId"] == str_arg(g, "productId")))
            {
                Some(p) => ok(200, p.clone()),
                None => err(404, "Subscription not found (demo)."),
            }
        }
        "monetization_subscriptions_basePlans_activate"
        | "monetization_subscriptions_basePlans_deactivate" => {
            let (product, plan) = (str_arg(g, "productId"), str_arg(g, "basePlanId"));
            let mut w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let state = if name.ends_with("activate") {
                "ACTIVE"
            } else {
                "INACTIVE"
            };
            if let Some(b) = w["subscriptions"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|p| p["productId"] == product))
                .and_then(|p| p["basePlans"].as_array_mut())
                .and_then(|a| a.iter_mut().find(|b| b["basePlanId"] == plan))
            {
                b["state"] = json!(state);
                ok(200, json!({ "result": state }))
            } else {
                err(404, "Base plan not found (demo).")
            }
        }
        "monetization_subscriptions_basePlans_offers_list" => {
            let (product, plan) = (str_arg(g, "productId"), str_arg(g, "basePlanId"));
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let offers = w["subscriptions"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["productId"] == product))
                .and_then(|p| p["basePlans"].as_array())
                .and_then(|a| a.iter().find(|b| b["basePlanId"] == plan))
                .map(|b| b["offers"].clone());
            ok(200, json!({ "offers": offers.unwrap_or(Value::Null) }))
        }
        "monetization_subscriptions_basePlans_offers_activate"
        | "monetization_subscriptions_basePlans_offers_deactivate" => {
            let (product, plan, offer) = (
                str_arg(g, "productId"),
                str_arg(g, "basePlanId"),
                str_arg(g, "offerId"),
            );
            let mut w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let state = if name.ends_with("activate") {
                "ACTIVE"
            } else {
                "INACTIVE"
            };
            if let Some(o) = w["subscriptions"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|p| p["productId"] == product))
                .and_then(|p| p["basePlans"].as_array_mut())
                .and_then(|a| a.iter_mut().find(|b| b["basePlanId"] == plan))
                .and_then(|b| b["offers"].as_array_mut())
                .and_then(|a| a.iter_mut().find(|f| f["offerId"] == offer))
            {
                o["state"] = json!(state);
                ok(200, json!({ "result": state }))
            } else {
                err(404, "Offer not found (demo).")
            }
        }
        "monetization_convertRegionPrices" => ok(
            200,
            json!({ "convertedRegionPrices": { "DE": { "convertedPriceMicros": 1990000, "convertedCurrencyCode": "EUR" }, "JP": { "convertedPriceMicros": 298000000, "convertedCurrencyCode": "JPY" } } }),
        ),
        // ── orders / purchases ───────────────────────────────────────────────
        "orders_get" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            match w["orders"]
                .as_array()
                .and_then(|a| a.iter().find(|o| o["orderId"] == str_arg(g, "orderId")))
            {
                Some(o) => ok(200, o.clone()),
                None => err(404, "Order not found (demo)."),
            }
        }
        "orders_batchget" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(200, json!({ "orders": w["orders"].clone() }))
        }
        "orders_reviewrefund" => ok(
            200,
            json!({ "eligibleRefundableProducts": [ { "productId": "premium_monthly", "eligibleRefundQuantity": 1 } ] }),
        ),
        "purchases_voidedpurchases_list" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(
                200,
                json!({ "voidedPurchases": w["voidedPurchases"].clone() }),
            )
        }
        // ── reporting (global: not package-bound in the demo) ────────────────
        "playdeveloperreporting_apps_search" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            let apps: Vec<Value> = w["packages"].as_array().map(|a| a.iter().map(|p| {
                let pkg = p["packageName"].as_str().unwrap_or_default();
                json!({ "name": format!("apps/{pkg}"), "packageName": pkg, "displayName": p["appName"] })
            }).collect()).unwrap_or_default();
            ok(200, json!({ "apps": apps }))
        }
        "playdeveloperreporting_vitals_crashrate_get" => ok(
            200,
            json!({ "name": format!("apps/{package}/crashRateMetricSet"), "displayName": "Crash rate", "dimensions": [ { "metricName": "eventCount" }, { "metricName": "crashRate" } ], "metrics": [ { "name": "eventCount", "displayName": "Event count" }, { "name": "crashRate", "displayName": "Crash rate" }, { "name": "crashRate7dUserWeighted", "displayName": "7-day user-weighted crash rate" } ] }),
        ),
        "playdeveloperreporting_vitals_crashrate_query" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(
                200,
                json!({ "metricBuckets": w["metricRows"]["crashRate"].clone() }),
            )
        }
        "playdeveloperreporting_vitals_errors_issues_search" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(
                200,
                json!({ "errorIssues": w["errorIssues"].clone(), "nextPageToken": "" }),
            )
        }
        "playdeveloperreporting_vitals_errors_reports_search" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(
                200,
                json!({ "errorReports": w["errorReports"].clone(), "nextPageToken": "" }),
            )
        }
        "playdeveloperreporting_anomalies_list" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(200, json!({ "anomalies": w["anomalies"].clone() }))
        }
        "playdeveloperreporting_apps_fetchReleaseFilterOptions" => ok(
            200,
            json!({ "tracks": [ "production", "beta", "alpha", "internal" ], "versionCodes": [ "1041", "1040", "1039", "1038" ] }),
        ),
        // ── misc ─────────────────────────────────────────────────────────────
        "internalappsharingartifacts_uploadbundle" | "internalappsharingartifacts_uploadapk" => {
            let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
            ok(200, w["internalAppSharing"][0].clone())
        }
        "generatedapks_list" => ok(
            200,
            json!({ "generatedSplitApks": [ { "splitId": "config.en", "variantId": 1001, "downloadId": "demo-split-en" } ], "generatedUniversalApks": [ { "variantId": 2001, "downloadId": "demo-universal" } ], "generatedAssetPackSlices": [], "generatedRecoveryApks": [] }),
        ),
        "users_list" => ok(
            200,
            json!({ "users": [ { "name": "developer/1234567890/users/dev@orbitlabs.example", "email": "dev@orbitlabs.example", "accessState": "GRANTED", "grantedPermissions": [ "CAN_SEE", "CAN_MANAGE_DRAFT_APPS" ] } ] }),
        ),
        _ => None,
    }
}

/// Open a demo edit for `package` (snapshot + registry entry).
fn open_edit(d: &Arc<Demo>, edits: &EditRegistry, package: &str) -> String {
    let id = d.next_id("demo-edit-");
    let snap = d.snapshot(package);
    d.edits
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone(), (package.to_string(), snap));
    edits.put(package, &id, None);
    id
}

/// Edit-scoped reads see the staged snapshot while an edit is open, the
/// committed world otherwise.
fn view(d: &Arc<Demo>, edit_id: &Option<String>, package: &str, key: &str) -> Value {
    if let Some(id) = edit_id {
        let edits = d.edits.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, staged)) = edits.get(id) {
            return staged[key].clone();
        }
    }
    let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
    w[key][package].clone()
}

/// Apply a change to the open edit's snapshot (no-op without an open edit).
fn mutate<F: FnOnce(&mut Value)>(d: &Arc<Demo>, edit_id: &Option<String>, key: &str, f: F) {
    let Some(id) = edit_id else { return };
    let mut edits = d.edits.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, staged)) = edits.get_mut(id) {
        f(&mut staged[key]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(pairs: &[(&str, &str)]) -> GArgs {
        GArgs {
            path_params: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            query_params: BTreeMap::new(),
            body: None,
            accept: None,
            file: None,
            content_type: None,
            upload_type: None,
            resume_session: None,
            save_to: None,
            content_base64: None,
        }
    }

    #[test]
    fn fixtures_parse_and_expose_the_studio() {
        let d = Demo::new();
        assert_eq!(
            d.world.lock().unwrap_or_else(|e| e.into_inner())["studio"],
            "Orbit Labs"
        );
        assert!(is_demo_package(&d, "dev.fixture.app"));
        assert!(!is_demo_package(&d, "com.unknown.app"));
    }

    #[test]
    fn tracks_fixture_has_a_staged_rollout() {
        let d = Demo::new();
        let w = d.world.lock().unwrap_or_else(|e| e.into_inner());
        let prod = w["tracks"]["dev.fixture.app"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["track"] == "production")
            .unwrap();
        assert_eq!(prod["releases"][0]["status"], "inProgress");
        assert_eq!(prod["releases"][0]["userFraction"], 0.2);
    }

    #[test]
    fn edit_mutations_are_staged_until_commit() {
        let d = Arc::new(Demo::new());
        let edits = EditRegistry::default();
        let r = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let insert = g(&[("packageName", "dev.fixture.app")]);
        let edits_insert = crate::data::gplay_tools()
            .tools
            .into_iter()
            .find(|t| t.name == "edits_insert")
            .unwrap();
        let _ = r.block_on(call(&d, &edits, &edits_insert, &insert));
        let id = edits.get("dev.fixture.app").expect("edit registered");
        // Mutate through the staged snapshot: the world must not change yet.
        mutate(&d, &Some(id.clone()), "tracks", |tracks| {
            if let Some(a) = tracks.as_array_mut() {
                a.push(json!({ "track": "demo-new", "releases": [] }));
            }
        });
        let before = view(&d, &None, "dev.fixture.app", "tracks");
        assert_eq!(
            before.as_array().map(Vec::len),
            Some(4),
            "world unchanged before commit"
        );
        d.commit(&id).unwrap();
        let after = view(&d, &None, "dev.fixture.app", "tracks");
        assert_eq!(after.as_array().map(Vec::len), Some(5));
        assert!(d.commit(&id).is_err(), "an edit can be committed once");
    }

    #[test]
    fn unknown_package_and_unknown_operation_are_reported() {
        let d = Arc::new(Demo::new());
        let edits = EditRegistry::default();
        let r = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let tools = crate::data::gplay_tools();
        let tracks = tools
            .tools
            .iter()
            .find(|t| t.name == "edits_tracks_list")
            .unwrap();
        let unknown = r.block_on(call(
            &d,
            &edits,
            tracks,
            &g(&[("packageName", "com.unknown.app")]),
        ));
        assert!(unknown.text.unwrap_err().contains("Package not found"));
        let integrity = tools
            .tools
            .iter()
            .find(|t| t.name == "v1_decodeIntegrityToken")
            .unwrap();
        let mut args = g(&[("packageName", "dev.fixture.app")]);
        args.path_params.remove("packageName");
        let out = r.block_on(call(&d, &edits, integrity, &args));
        assert!(out.text.unwrap_err().contains("Not available in demo mode"));
    }

    #[test]
    fn legacy_product_lookup_accepts_the_sku_parameter() {
        let d = Arc::new(Demo::new());
        let edits = EditRegistry::default();
        let r = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let get = crate::data::gplay_tools()
            .tools
            .into_iter()
            .find(|t| t.name == "inappproducts_get")
            .expect("legacy product lookup is in the catalog");
        // The catalog identifies a legacy product by `sku`, not by `productId`.
        assert!(get.path_params.iter().any(|p| p.name == "sku"));
        let by_sku = r.block_on(call(
            &d,
            &edits,
            &get,
            &g(&[("packageName", "dev.fixture.app"), ("sku", "coins_small")]),
        ));
        assert!(by_sku.text.unwrap().contains("coins_small"));
        let unknown = r.block_on(call(
            &d,
            &edits,
            &get,
            &g(&[("packageName", "dev.fixture.app"), ("sku", "nope")]),
        ));
        assert!(unknown.text.unwrap_err().contains("Product not found"));
    }
}
