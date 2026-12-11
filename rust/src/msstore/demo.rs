//! msstore/demo.rs - `MCP_DEMO=1`: rehearse every operation without
//! credentials; nothing leaves the process.
//!
//! The fixture world is a small Partner Center tenant (two apps, one flight,
//! two add-ons) with the real submission state machine: create refuses while a
//! pending submission exists, status walks CommitStarted -> PreProcessing ->
//! Certification -> Publishing -> Published, ingestion fails with
//! `MissingFiles` when a declared package was never uploaded (and stays failed
//! until that submission is deleted), and a committed submission can no longer
//! be updated or deleted.

use super::error::MsError;
use super::http::Args;
use crate::data::ToolDef;
use serde_json::{Value, json};
use std::sync::Mutex;

const T0: &str = "2026-11-20T10:00:00Z";

pub(crate) enum DemoOut {
    Json(Value),
    NoContent,
    Error(MsError),
}

#[derive(Clone)]
struct Sub {
    id: String,
    /// `app` | `flight` | `addon`
    kind: &'static str,
    body: Value,
    committed: bool,
    polls: u32,
}

#[derive(Clone)]
struct Flight {
    id: String,
    friendly_name: String,
    group_ids: Vec<String>,
    rank_higher_than: String,
    published: Option<Sub>,
    pending: Option<Sub>,
}

#[derive(Clone)]
struct App {
    id: String,
    primary_name: String,
    package_family_name: String,
    package_identity_name: String,
    publisher_name: String,
    first_published_date: String,
    published: Option<Sub>,
    pending: Option<Sub>,
    flights: Vec<Flight>,
    addon_ids: Vec<String>,
}

#[derive(Clone)]
struct AddOn {
    id: String,
    product_id: String,
    product_type: String,
    app_id: String,
    published: Option<Sub>,
    pending: Option<Sub>,
}

#[derive(Default)]
struct World {
    apps: Vec<App>,
    addons: Vec<AddOn>,
    next_id: u128,
    /// File names seen inside uploaded archives, per submission id.
    uploaded: Vec<(String, Vec<String>)>,
    /// Monotonic counter for generated flight ids.
    flight_seq: u32,
}

pub struct Demo {
    world: Mutex<World>,
}

// ── fixtures ───────────────────────────────────────────────────────────────

fn listing(title: &str, description: &str) -> Value {
    json!({
        "baseListing": {
            "title": title,
            "shortTitle": "",
            "subtitle": "",
            "description": description,
            "shortDescription": description,
            "copyrightAndTrademarkInfo": "© Contoso",
            "keywords": ["contoso", "sample"],
            "licenseTerms": "",
            "privacyPolicy": "https://contoso.example/privacy",
            "supportContact": "support@contoso.example",
            "websiteUrl": "https://contoso.example",
            "releaseNotes": "Initial release",
            "features": ["Works offline"],
            "images": [{
                "fileName": "screenshot1.png", "fileStatus": "Uploaded", "id": "1",
                "imageType": "Screenshot", "caption": "Main screen"
            }],
            "recommendedHardware": []
        },
        "platformOverrides": {}
    })
}

fn package(file: &str, version: &str, arch: &str) -> Value {
    json!({
        "fileName": file, "fileStatus": "Uploaded", "id": format!("pkg-{version}"),
        "version": version, "architecture": arch, "languages": ["en-US"],
        "capabilities": ["internetClient"], "minimumDirectXVersion": "None",
        "minimumSystemRam": "None",
        "targetDeviceFamilies": ["Windows.Desktop min version 10.0.17763.0"]
    })
}

fn rollout() -> Value {
    json!({
        "packageRollout": { "isPackageRollout": false, "packageRolloutPercentage": 0.0,
                           "packageRolloutStatus": "PackageRolloutNotStarted", "fallbackSubmissionId": "0" },
        "isMandatoryUpdate": false,
        "mandatoryUpdateEffectiveDate": "1601-01-01T00:00:00.0000000Z"
    })
}

fn clean_details() -> Value {
    json!({ "errors": [], "warnings": [], "certificationReports": [] })
}

fn app_body(id: &str, status: &str, packages: Vec<Value>, images: Vec<Value>) -> Value {
    let mut l = listing(
        "Contoso sample app",
        "A sample app that demonstrates the Store submission API.",
    );
    l["baseListing"]["images"] = json!(images);
    json!({
        "id": id,
        "friendlyName": "Submission 1",
        "applicationCategory": "Productivity_NotesAndReminders",
        "pricing": { "trialPeriod": "NoFreeTrial", "marketSpecificPricings": {}, "sales": [],
                     "priceId": "Free", "isAdvancedPricingModel": true },
        "visibility": "Public",
        "targetPublishMode": "Immediate",
        "targetPublishDate": "1601-01-01T00:00:00Z",
        "listings": { "en-us": l },
        "hardwarePreferences": ["Touch", "Mouse"],
        "automaticBackupEnabled": false,
        "canInstallOnRemovableMedia": false,
        "isGameDvrEnabled": false,
        "gamingOptions": [],
        "hasExternalInAppProducts": false,
        "meetAccessibilityGuidelines": true,
        "notesForCertification": "No special steps needed.",
        "status": status,
        "statusDetails": clean_details(),
        "fileUploadUrl": "",
        "applicationPackages": packages,
        "packageDeliveryOptions": rollout(),
        "enterpriseLicensing": "Online",
        "allowMicrosoftDecideAppAvailabilityToFutureDeviceFamilies": false,
        "allowTargetFutureDeviceFamilies": { "Desktop": true, "Mobile": false, "Holographic": false, "Xbox": false, "Team": false },
        "trailers": []
    })
}

fn addon_body(id: &str, status: &str, title: &str, logos: Vec<Value>) -> Value {
    let logo = logos.first().cloned().map(|l| {
        let mut l = l;
        l["imageType"] = json!("StoreLogo9x16");
        l
    });
    json!({
        "id": id,
        "friendlyName": "Submission 1",
        "pricing": { "trialPeriod": "NoFreeTrial", "marketSpecificPricings": {}, "sales": [],
                     "priceId": "Tier2", "isAdvancedPricingModel": true },
        "visibility": "Public",
        "targetPublishMode": "Immediate",
        "targetPublishDate": "1601-01-01T00:00:00Z",
        "listings": { "en-us": {
            "baseListing": { "title": title, "description": "Unlock the pro features.", "logo": logo },
            "platformOverrides": {}
        } },
        "tag": "demo",
        "keywords": ["pro", "upgrade"],
        "lifetime": "Forever",
        "storeLogos": logos,
        "notesForCertification": "",
        "status": status,
        "statusDetails": clean_details(),
        "fileUploadUrl": ""
    })
}

fn flight_body(id: &str, status: &str, packages: Vec<Value>) -> Value {
    json!({
        "id": id,
        "friendlyName": "Flight submission 1",
        "fileUploadUrl": "",
        "flightPackages": packages,
        "packageDeliveryOptions": rollout(),
        "status": status,
        "statusDetails": clean_details()
    })
}

fn sub(id: &str, kind: &'static str, body: Value, committed: bool, polls: u32) -> Sub {
    Sub {
        id: id.into(),
        kind,
        body,
        committed,
        polls,
    }
}

fn seed() -> World {
    let logo = json!({ "fileName": "addon.png", "fileStatus": "Uploaded", "id": "7" });
    let image = json!({ "fileName": "screenshot1.png", "fileStatus": "Uploaded", "id": "1", "imageType": "Screenshot", "caption": "Main screen" });
    World {
        apps: vec![
            App {
                id: "9NBLGGH4R315".into(),
                primary_name: "Contoso sample app".into(),
                package_family_name: "5224ContosoDeveloper.ContosoSampleApp_ng6try80pwt52".into(),
                package_identity_name: "5224ContosoDeveloper.ContosoSampleApp".into(),
                publisher_name: "CN=Contoso Developer".into(),
                first_published_date: "2016-03-11T01:32:11.0747851Z".into(),
                published: Some(sub(
                    "1152921504621086517",
                    "app",
                    app_body(
                        "1152921504621086517",
                        "Published",
                        vec![package("contoso_1.0.2.0.appx", "1.0.2.0", "x64")],
                        vec![image],
                    ),
                    true,
                    10,
                )),
                pending: None,
                flights: vec![Flight {
                    id: "7bfc11d5-f710-47c5-8a98-e04bb5aad310".into(),
                    friendly_name: "Beta testers".into(),
                    group_ids: vec!["1152921504606962205".into()],
                    rank_higher_than: "Non-flighted submission".into(),
                    published: Some(sub(
                        "1152921504621086517",
                        "flight",
                        flight_body(
                            "1152921504621086517",
                            "Published",
                            vec![package("contoso_1.0.3.0.appx", "1.0.3.0", "x64")],
                        ),
                        true,
                        10,
                    )),
                    pending: None,
                }],
                addon_ids: vec!["9NBLGGH4TNMP".into()],
            },
            App {
                id: "9NBLGGH29DM8".into(),
                primary_name: "Contoso sample app 2 (never published)".into(),
                package_family_name: "5224ContosoDeveloper.ContosoSampleApp2_ng6try80pwt52".into(),
                package_identity_name: "5224ContosoDeveloper.ContosoSampleApp2".into(),
                publisher_name: "CN=Contoso Developer".into(),
                first_published_date: "1601-01-01T00:00:00Z".into(),
                published: None,
                pending: None,
                flights: vec![],
                addon_ids: vec!["9NBLGGH4TNNR".into()],
            },
        ],
        addons: vec![
            AddOn {
                id: "9NBLGGH4TNMP".into(),
                product_id: "ProUpgrade".into(),
                product_type: "Durable".into(),
                app_id: "9NBLGGH4R315".into(),
                published: Some(sub(
                    "1152921504621243705",
                    "addon",
                    addon_body(
                        "1152921504621243705",
                        "Published",
                        "Contoso Pro",
                        vec![logo],
                    ),
                    true,
                    10,
                )),
                pending: None,
            },
            AddOn {
                id: "9NBLGGH4TNNR".into(),
                product_id: "Coins100".into(),
                product_type: "Consumable".into(),
                app_id: "9NBLGGH29DM8".into(),
                published: None,
                pending: None,
            },
        ],
        next_id: 1_152_921_504_621_300_000,
        uploaded: vec![],
        flight_seq: 1,
    }
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl Demo {
    pub fn new() -> Self {
        Self {
            world: Mutex::new(seed()),
        }
    }

    /// Remember the file names an archive contained for `submission_id`
    /// (ingestion checks them when the submission is polled after commit).
    pub fn record_upload(&self, submission_id: &str, names: Vec<String>) {
        self.world
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .uploaded
            .push((submission_id.to_string(), names));
    }
}

// ── errors ─────────────────────────────────────────────────────────────────

fn not_found(what: &str) -> MsError {
    MsError::new(
        404,
        "ResourceNotFound",
        format!("{what} could not be found."),
    )
}

fn conflict(code: &str, message: &str) -> MsError {
    MsError::new(409, code, message)
}

fn bad(message: &str) -> MsError {
    MsError::new(400, "InvalidParameterValue", message)
}

// ── helpers ────────────────────────────────────────────────────────────────

impl World {
    fn next_id(&mut self) -> String {
        self.next_id += 1;
        self.next_id.to_string()
    }

    fn app(&self, id: &str) -> Result<usize, MsError> {
        self.apps
            .iter()
            .position(|a| a.id == id)
            .ok_or_else(|| not_found(&format!("Application {id}")))
    }

    fn addon(&self, id: &str) -> Result<usize, MsError> {
        self.addons
            .iter()
            .position(|a| a.id == id)
            .ok_or_else(|| not_found(&format!("Add-on {id}")))
    }

    fn flight(&self, app: usize, id: &str) -> Result<usize, MsError> {
        self.apps[app]
            .flights
            .iter()
            .position(|f| f.id == id)
            .ok_or_else(|| not_found(&format!("Package flight {id}")))
    }

    fn uploaded_names(&self, sub_id: &str) -> Vec<String> {
        self.uploaded
            .iter()
            .filter(|(s, _)| s == sub_id)
            .flat_map(|(_, n)| n.clone())
            .collect()
    }
}

fn page(values: Vec<Value>, top: Option<u64>, skip: Option<u64>, path: &str) -> Value {
    let total = values.len();
    let skip = skip.unwrap_or(0) as usize;
    let top = top.unwrap_or(10) as usize;
    let slice: Vec<Value> = values.into_iter().skip(skip).take(top).collect();
    let mut v = json!({ "value": slice, "totalCount": total });
    if skip + top < total {
        v["@nextLink"] = json!(format!("{path}?skip={}&top={}", skip + top, top));
    }
    v
}

fn sub_ref(s: &Option<Sub>) -> Value {
    match s {
        Some(s) => json!({ "id": s.id, "resourceLocation": format!("submissions/{}", s.id) }),
        None => Value::Null,
    }
}

fn app_json(a: &App) -> Value {
    json!({
        "id": a.id, "primaryName": a.primary_name, "packageFamilyName": a.package_family_name,
        "packageIdentityName": a.package_identity_name, "publisherName": a.publisher_name,
        "firstPublishedDate": a.first_published_date,
        "lastPublishedApplicationSubmission": sub_ref(&a.published),
        "pendingApplicationSubmission": sub_ref(&a.pending),
        "hasAdvancedListingPermission": false
    })
}

fn flight_json(f: &Flight) -> Value {
    json!({
        "flightId": f.id, "friendlyName": f.friendly_name, "groupIds": f.group_ids,
        "rankHigherThan": f.rank_higher_than,
        "lastPublishedFlightSubmission": sub_ref(&f.published),
        "pendingFlightSubmission": sub_ref(&f.pending)
    })
}

fn addon_json(a: &AddOn) -> Value {
    json!({
        "applications": { "value": [{ "id": a.app_id, "resourceLocation": format!("applications/{}", a.app_id) }], "totalCount": 1 },
        "id": a.id, "productId": a.product_id, "productType": a.product_type,
        "lastPublishedInAppProductSubmission": sub_ref(&a.published),
        "pendingInAppProductSubmission": sub_ref(&a.pending)
    })
}

fn status_value(sub: &Sub) -> Value {
    json!({ "status": sub.body["status"], "statusDetails": sub.body["statusDetails"] })
}

/// A new pending submission: a copy of the published one with a fresh id and
/// upload URL, or a first-submission template for a never-published product.
fn fresh_copy(published: Option<&Sub>, id: String, kind: &'static str) -> Sub {
    let mut body = match published {
        Some(p) => p.body.clone(),
        None => match kind {
            "app" => app_body("", "PendingCommit", vec![], vec![]),
            "addon" => addon_body("", "PendingCommit", "New add-on", vec![]),
            _ => flight_body("", "PendingCommit", vec![]),
        },
    };
    body["id"] = json!(id);
    body["friendlyName"] = json!(format!("Submission {}", &id[id.len().saturating_sub(6)..]));
    body["status"] = json!("PendingCommit");
    body["statusDetails"] = clean_details();
    body["fileUploadUrl"] = json!(format!(
        "https://msstoredemo.blob.core.windows.net/ingestion/{id}?sv=demo-sig"
    ));
    Sub {
        id,
        kind,
        body,
        committed: false,
        polls: 0,
    }
}

fn packages_key(kind: &str) -> &'static str {
    if kind == "flight" {
        "flightPackages"
    } else {
        "applicationPackages"
    }
}

/// Packages declared by the submission that were never uploaded.
fn missing_packages(s: &Sub, uploaded: &[String]) -> Vec<String> {
    let key = packages_key(s.kind);
    s.body[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|p| {
                    let known = p["fileStatus"] == "Uploaded"
                        && p["id"].as_str().is_some_and(|i| !i.is_empty());
                    let now = p["fileName"]
                        .as_str()
                        .is_some_and(|f| uploaded.iter().any(|u| u == f));
                    p["fileStatus"] != "PendingDelete" && !known && !now
                })
                .map(|p| p["fileName"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// One status poll of a committed submission.
fn advance(s: &mut Sub, uploaded: &[String]) -> Value {
    // A failure is final in Partner Center: the submission keeps answering the
    // same state until it is deleted and replaced, however often it is polled.
    if s.body["status"] == "PreProcessingFailed" {
        return status_value(s);
    }
    s.polls += 1;
    let status = match s.polls {
        1 => "CommitStarted",
        2 => {
            let missing = missing_packages(s, uploaded);
            if !missing.is_empty() {
                s.body["status"] = json!("PreProcessingFailed");
                s.body["statusDetails"]["errors"] = json!([{
                    "code": "MissingFiles",
                    "details": format!("The ZIP archive does not have all files which were listed in your submission data: {}. Upload them to fileUploadUrl (applications_submissions_uploadarchive), then update and commit a new submission.", missing.join(", "))
                }]);
                return status_value(s);
            }
            "PreProcessing"
        }
        3 => "Certification",
        4 => "Publishing",
        _ => {
            s.body["statusDetails"]["certificationReports"] =
                json!([{ "date": T0, "reportUrl": "https://contoso.example/cert-report" }]);
            "Published"
        }
    };
    s.body["status"] = json!(status);
    status_value(s)
}

// ── submission operations shared by apps, flights and add-ons ───────────────

enum Parent<'a> {
    App(&'a str),
    Flight(&'a str, &'a str),
    AddOn(&'a str),
}

/// Mutable (pending, published, kind) slots of a product.
fn slots<'w>(
    w: &'w mut World,
    parent: &Parent<'_>,
) -> Result<(&'w mut Option<Sub>, &'w mut Option<Sub>, &'static str), MsError> {
    match parent {
        Parent::App(id) => {
            let i = w.app(id)?;
            let a = &mut w.apps[i];
            Ok((&mut a.pending, &mut a.published, "app"))
        }
        Parent::Flight(app, flight) => {
            let i = w.app(app)?;
            let f = w.flight(i, flight)?;
            let fl = &mut w.apps[i].flights[f];
            Ok((&mut fl.pending, &mut fl.published, "flight"))
        }
        Parent::AddOn(id) => {
            let i = w.addon(id)?;
            let a = &mut w.addons[i];
            Ok((&mut a.pending, &mut a.published, "addon"))
        }
    }
}

fn create_sub(w: &mut World, parent: Parent<'_>) -> Result<Value, MsError> {
    let id = w.next_id();
    let (pending, published, kind) = slots(w, &parent)?;
    if pending.is_some() {
        return Err(conflict(
            "InvalidState",
            "A pending submission already exists for this app, flight or add-on. Use its id (pendingApplicationSubmission / pendingFlightSubmission / pendingInAppProductSubmission) or delete it before creating a new one.",
        ));
    }
    let s = fresh_copy(published.as_ref(), id, kind);
    let body = s.body.clone();
    *pending = Some(s);
    Ok(body)
}

fn get_sub(w: &mut World, parent: Parent<'_>, sub_id: &str) -> Result<Value, MsError> {
    let (pending, published, _) = slots(w, &parent)?;
    let s = pending
        .as_ref()
        .filter(|s| s.id == sub_id)
        .or_else(|| published.as_ref().filter(|s| s.id == sub_id))
        .ok_or_else(|| not_found(&format!("Submission {sub_id}")))?;
    Ok(s.body.clone())
}

fn update_sub(
    w: &mut World,
    parent: Parent<'_>,
    sub_id: &str,
    body: Option<Value>,
) -> Result<Value, MsError> {
    let Some(body) = body.filter(|b| b.is_object()) else {
        return Err(bad(
            "The request body must be the submission resource (a JSON object).",
        ));
    };
    let (pending, _, _) = slots(w, &parent)?;
    let s = pending
        .as_mut()
        .filter(|s| s.id == sub_id)
        .ok_or_else(|| not_found(&format!("Pending submission {sub_id}")))?;
    if s.committed {
        return Err(conflict(
            "InvalidOperation",
            "This submission has already been committed and can no longer be updated.",
        ));
    }
    let mut merged = body;
    for k in ["id", "fileUploadUrl", "friendlyName"] {
        merged[k] = s.body[k].clone();
    }
    merged["status"] = json!("PendingCommit");
    merged["statusDetails"] = clean_details();
    s.body = merged;
    Ok(s.body.clone())
}

fn commit_sub(w: &mut World, parent: Parent<'_>, sub_id: &str) -> Result<Value, MsError> {
    let (pending, _, _) = slots(w, &parent)?;
    let s = pending
        .as_mut()
        .filter(|s| s.id == sub_id)
        .ok_or_else(|| not_found(&format!("Pending submission {sub_id}")))?;
    if s.committed {
        return Err(conflict(
            "InvalidOperation",
            "This submission has already been committed.",
        ));
    }
    s.committed = true;
    s.polls = 0;
    Ok(clean_details())
}

fn status_sub(w: &mut World, parent: Parent<'_>, sub_id: &str) -> Result<Value, MsError> {
    let uploaded = w.uploaded_names(sub_id);
    let (pending, published, _) = slots(w, &parent)?;
    if pending.as_ref().is_none_or(|s| s.id != sub_id) {
        return if published.as_ref().is_some_and(|s| s.id == sub_id) {
            Ok(
                json!({ "status": "Published", "statusDetails": published.as_ref().unwrap().body["statusDetails"] }),
            )
        } else {
            Err(not_found(&format!("Submission {sub_id}")))
        };
    }
    let s = pending.as_mut().unwrap();
    if !s.committed {
        return Err(conflict(
            "InvalidOperation",
            "The submission has not been committed; call commit first.",
        ));
    }
    let status = advance(s, &uploaded);
    if s.body["status"] == "Published" {
        let done = pending.take().unwrap();
        *published = Some(done);
    }
    Ok(status)
}

fn delete_sub(w: &mut World, parent: Parent<'_>, sub_id: &str) -> Result<DemoOut, MsError> {
    let (pending, _, _) = slots(w, &parent)?;
    match pending.as_ref() {
        Some(s) if s.id == sub_id && s.committed && s.body["status"] != "PreProcessingFailed" => {
            Err(conflict(
                "InvalidOperation",
                "A committed submission cannot be deleted while publishing is in progress; wait until publishing finished or it failed.",
            ))
        }
        Some(s) if s.id == sub_id => {
            pending.take();
            Ok(DemoOut::NoContent)
        }
        _ => Err(not_found(&format!("Pending submission {sub_id}"))),
    }
}

// ── flights and add-ons ────────────────────────────────────────────────────

fn create_flight(w: &mut World, app: &str, body: Option<Value>) -> Result<Value, MsError> {
    let i = w.app(app)?;
    let body = body.unwrap_or(json!({}));
    w.flight_seq += 1;
    // Deterministic pseudo-GUID from the sequence (the Store assigns real GUIDs).
    let mut x: u64 =
        0x9e37_79b9_7f4a_7c15_u64 ^ (w.flight_seq as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let byte = |v: &mut u64| {
        *v ^= *v << 13;
        *v ^= *v >> 7;
        *v ^= *v << 17;
        (*v & 0xff) as u8
    };
    let mut hex = String::with_capacity(32);
    for _ in 0..16 {
        hex.push_str(&format!("{:02x}", byte(&mut x)));
    }
    let (a, b, c, d) = (&hex[0..8], &hex[8..12], &hex[12..16], &hex[16..32]);
    let id = format!("{a}-{b}-4{}-{}-{d}", &hex[13..16], c);
    let flight = Flight {
        id: id.clone(),
        friendly_name: body["friendlyName"]
            .as_str()
            .unwrap_or("New flight")
            .to_string(),
        group_ids: body["groupIds"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|g| crate::mcp::stringify_arg(Some(g)))
                    .collect()
            })
            .unwrap_or_default(),
        rank_higher_than: body["rankHigherThan"]
            .as_str()
            .unwrap_or("Non-flighted submission")
            .to_string(),
        published: None,
        pending: None,
    };
    let v = flight_json(&flight);
    w.apps[i].flights.push(flight);
    Ok(v)
}

fn update_flight(
    w: &mut World,
    app: &str,
    flight: &str,
    body: Option<Value>,
) -> Result<Value, MsError> {
    let i = w.app(app)?;
    let f = w.flight(i, flight)?;
    let body = body
        .filter(|b| b.is_object())
        .ok_or_else(|| bad("The request body must be the flight resource (a JSON object: friendlyName, groupIds, rankHigherThan)."))?;
    let fl = &mut w.apps[i].flights[f];
    if let Some(n) = body["friendlyName"].as_str() {
        fl.friendly_name = n.to_string();
    }
    if let Some(g) = body["groupIds"].as_array() {
        fl.group_ids = g
            .iter()
            .map(|x| crate::mcp::stringify_arg(Some(x)))
            .collect();
    }
    if let Some(r) = body["rankHigherThan"].as_str() {
        fl.rank_higher_than = r.to_string();
    }
    Ok(flight_json(fl))
}

fn create_addon(w: &mut World, body: Option<Value>) -> Result<Value, MsError> {
    let body = body.ok_or_else(|| {
        bad("The request body must be the add-on resource: applicationIds, productId, productType.")
    })?;
    let app = body["applicationIds"]
        .as_array()
        .and_then(|a| a.first())
        .map(|x| crate::mcp::stringify_arg(Some(x)))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("applicationIds must contain the Store ID of exactly one app."))?;
    w.app(&app)?;
    let product_id = body["productId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("productId is required (the developer-defined IAP id)."))?;
    let product_type = body["productType"].as_str().unwrap_or("Durable");
    if !["Durable", "Consumable"].contains(&product_type) {
        return Err(bad(
            "productType must be Durable or Consumable (Store-managed consumables are not supported by the API).",
        ));
    }
    let seq = w.next_id;
    w.next_id += 1;
    let id = format!("9N{:09}", seq % 1_000_000_000);
    let addon = AddOn {
        id: id.clone(),
        product_id: product_id.to_string(),
        product_type: product_type.to_string(),
        app_id: app.clone(),
        published: None,
        pending: None,
    };
    let v = addon_json(&addon);
    w.addons.push(addon);
    if let Some(a) = w.apps.iter_mut().find(|a| a.id == app) {
        a.addon_ids.push(id);
    }
    Ok(v)
}

// ── dispatch ───────────────────────────────────────────────────────────────

/// Serve one operation from the fixture world. The archive upload is handled
/// by the transport before this point (it only records file names).
pub(crate) async fn call(demo: &std::sync::Arc<Demo>, tool: &ToolDef, g: &Args) -> DemoOut {
    let mut guard = demo.world.lock().unwrap_or_else(|e| e.into_inner());
    let w = &mut *guard;
    let p = &g.path_params;
    let q = &g.query_params;
    let top = q.get("top").and_then(Value::as_u64);
    let skip = q.get("skip").and_then(Value::as_u64);
    let id = |k: &str| p.get(k).cloned().unwrap_or_default();
    match tool.name.as_str() {
        "applications_list" => DemoOut::Json(page(
            w.apps.iter().map(app_json).collect(),
            top,
            skip,
            "applications",
        )),
        "applications_get" => w
            .app(&id("applicationId"))
            .map(|i| app_json(&w.apps[i]))
            .into_out(),
        "applications_listflights" => w
            .app(&id("applicationId"))
            .map(|i| {
                page(
                    w.apps[i].flights.iter().map(flight_json).collect(),
                    top,
                    skip,
                    &format!("applications/{}/listflights", w.apps[i].id),
                )
            })
            .into_out(),
        "applications_listinappproducts" => w
            .app(&id("applicationId"))
            .map(|i| {
                let a = &w.apps[i];
                page(
                    a.addon_ids
                        .iter()
                        .map(|x| json!({ "inAppProductId": x }))
                        .collect(),
                    top,
                    skip,
                    &format!("applications/{}/listinappproducts", a.id),
                )
            })
            .into_out(),
        "applications_submissions_create" => {
            create_sub(w, Parent::App(&id("applicationId"))).into_out()
        }
        "applications_submissions_get" => {
            get_sub(w, Parent::App(&id("applicationId")), &id("submissionId")).into_out()
        }
        "applications_submissions_update" => update_sub(
            w,
            Parent::App(&id("applicationId")),
            &id("submissionId"),
            g.body.clone(),
        )
        .into_out(),
        "applications_submissions_commit" => {
            commit_sub(w, Parent::App(&id("applicationId")), &id("submissionId")).into_out()
        }
        "applications_submissions_status" => {
            status_sub(w, Parent::App(&id("applicationId")), &id("submissionId")).into_out()
        }
        "applications_submissions_delete" => {
            delete_sub(w, Parent::App(&id("applicationId")), &id("submissionId")).into_out()
        }
        "applications_submissions_pricetiers" => DemoOut::Json(json!({ "value": [
            { "priceId": "Free", "price": "Free", "isAdvancedPricingModel": true, "marketSpecificPrices": {} },
            { "priceId": "Tier2", "price": "$1.99", "isAdvancedPricingModel": true, "marketSpecificPrices": { "DE-DE": "1,99 €", "JP": "¥250" } },
            { "priceId": "Tier3", "price": "$2.49", "isAdvancedPricingModel": true, "marketSpecificPrices": { "DE-DE": "2,49 €" } },
            { "priceId": "Tier1012", "price": "$0.99", "isAdvancedPricingModel": true, "marketSpecificPrices": {} }
        ] })),
        "flights_create" => create_flight(w, &id("applicationId"), g.body.clone()).into_out(),
        "flights_get" => w
            .app(&id("applicationId"))
            .and_then(|i| w.flight(i, &id("flightId")).map(|f| (i, f)))
            .map(|(i, f)| flight_json(&w.apps[i].flights[f]))
            .into_out(),
        "flights_update" => {
            update_flight(w, &id("applicationId"), &id("flightId"), g.body.clone()).into_out()
        }
        "flights_delete" => w
            .app(&id("applicationId"))
            .and_then(|i| w.flight(i, &id("flightId")).map(|f| (i, f)))
            .map(|(i, f)| {
                w.apps[i].flights.remove(f);
                DemoOut::NoContent
            })
            .into_out(),
        "flights_submissions_create" => {
            create_sub(w, Parent::Flight(&id("applicationId"), &id("flightId"))).into_out()
        }
        "flights_submissions_get" => get_sub(
            w,
            Parent::Flight(&id("applicationId"), &id("flightId")),
            &id("submissionId"),
        )
        .into_out(),
        "flights_submissions_update" => update_sub(
            w,
            Parent::Flight(&id("applicationId"), &id("flightId")),
            &id("submissionId"),
            g.body.clone(),
        )
        .into_out(),
        "flights_submissions_commit" => commit_sub(
            w,
            Parent::Flight(&id("applicationId"), &id("flightId")),
            &id("submissionId"),
        )
        .into_out(),
        "flights_submissions_status" => status_sub(
            w,
            Parent::Flight(&id("applicationId"), &id("flightId")),
            &id("submissionId"),
        )
        .into_out(),
        "flights_submissions_delete" => delete_sub(
            w,
            Parent::Flight(&id("applicationId"), &id("flightId")),
            &id("submissionId"),
        )
        .into_out(),
        "inappproducts_list" => DemoOut::Json(page(
            w.addons.iter().map(addon_json).collect(),
            top,
            skip,
            "inappproducts",
        )),
        "inappproducts_get" => w
            .addon(&id("inAppProductId"))
            .map(|i| addon_json(&w.addons[i]))
            .into_out(),
        "inappproducts_create" => create_addon(w, g.body.clone()).into_out(),
        "inappproducts_delete" => w
            .addon(&id("inAppProductId"))
            .map(|i| {
                let a = w.addons.remove(i);
                if let Some(app) = w.apps.iter_mut().find(|x| x.id == a.app_id) {
                    app.addon_ids.retain(|x| *x != a.id);
                }
                DemoOut::NoContent
            })
            .into_out(),
        "inappproducts_submissions_create" => {
            create_sub(w, Parent::AddOn(&id("inAppProductId"))).into_out()
        }
        "inappproducts_submissions_get" => {
            get_sub(w, Parent::AddOn(&id("inAppProductId")), &id("submissionId")).into_out()
        }
        "inappproducts_submissions_update" => update_sub(
            w,
            Parent::AddOn(&id("inAppProductId")),
            &id("submissionId"),
            g.body.clone(),
        )
        .into_out(),
        "inappproducts_submissions_commit" => {
            commit_sub(w, Parent::AddOn(&id("inAppProductId")), &id("submissionId")).into_out()
        }
        "inappproducts_submissions_status" => {
            status_sub(w, Parent::AddOn(&id("inAppProductId")), &id("submissionId")).into_out()
        }
        "inappproducts_submissions_delete" => {
            delete_sub(w, Parent::AddOn(&id("inAppProductId")), &id("submissionId")).into_out()
        }
        other => DemoOut::Error(MsError::transport(format!("{other} has no demo fixture"))),
    }
}

/// `Result<Value|DemoOut, MsError>` -> `DemoOut`.
trait IntoOut {
    fn into_out(self) -> DemoOut;
}

impl IntoOut for Result<Value, MsError> {
    fn into_out(self) -> DemoOut {
        match self {
            Ok(v) => DemoOut::Json(v),
            Err(e) => DemoOut::Error(e),
        }
    }
}

impl IntoOut for Result<DemoOut, MsError> {
    fn into_out(self) -> DemoOut {
        match self {
            Ok(o) => o,
            Err(e) => DemoOut::Error(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::msstore_tools;
    use std::collections::BTreeMap;

    fn args(path: &[(&str, &str)], body: Option<Value>) -> Args {
        Args {
            path_params: path
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<BTreeMap<_, _>>(),
            query_params: BTreeMap::new(),
            body,
            file: None,
            content_base64: None,
            content_type: None,
            sas_url: None,
        }
    }

    async fn run(
        d: &std::sync::Arc<Demo>,
        op: &str,
        path: &[(&str, &str)],
        body: Option<Value>,
    ) -> DemoOut {
        let data = msstore_tools();
        let tool = data
            .tools
            .iter()
            .find(|t| t.name == op)
            .cloned()
            .unwrap_or_else(|| ToolDef {
                name: op.into(),
                summary: String::new(),
                description: String::new(),
                method: "GET".into(),
                path: "/".into(),
                category: String::new(),
                path_params: vec![],
                query_params: vec![],
                has_body: false,
                body_schema_ref: None,
                response_schema: None,
                api: Some(crate::provider::MICROSOFT_API.into()),
                quota_bucket: None,
                scopes: None,
                dangerous: None,
                edit_scoped: false,
                upload: None,
                download: false,
                download_path: None,
                metric_set: None,
            });
        call(d, &tool, &args(path, body)).await
    }

    fn json_of(o: DemoOut) -> Value {
        match o {
            DemoOut::Json(v) => v,
            DemoOut::NoContent => panic!("expected json"),
            DemoOut::Error(e) => panic!("unexpected error: {}", e.tool_text("op")),
        }
    }

    fn err_of(o: DemoOut) -> MsError {
        match o {
            DemoOut::Error(e) => e,
            _ => panic!("expected error"),
        }
    }

    #[test]
    fn seed_covers_every_operation() {
        let names: Vec<String> = msstore_tools()
            .tools
            .iter()
            .map(|t| t.name.clone())
            .collect();
        for n in &names {
            // The archive upload is a transport operation (http::upload_archive).
            if n == "applications_submissions_uploadarchive" {
                continue;
            }
            assert!(
                matches!(
                    n.as_str(),
                    "applications_list"
                        | "applications_get"
                        | "applications_listflights"
                        | "applications_listinappproducts"
                        | "applications_submissions_create"
                        | "applications_submissions_get"
                        | "applications_submissions_update"
                        | "applications_submissions_commit"
                        | "applications_submissions_status"
                        | "applications_submissions_delete"
                        | "applications_submissions_pricetiers"
                        | "flights_create"
                        | "flights_get"
                        | "flights_update"
                        | "flights_delete"
                        | "flights_submissions_create"
                        | "flights_submissions_get"
                        | "flights_submissions_update"
                        | "flights_submissions_commit"
                        | "flights_submissions_status"
                        | "flights_submissions_delete"
                        | "inappproducts_list"
                        | "inappproducts_get"
                        | "inappproducts_create"
                        | "inappproducts_delete"
                        | "inappproducts_submissions_create"
                        | "inappproducts_submissions_get"
                        | "inappproducts_submissions_update"
                        | "inappproducts_submissions_commit"
                        | "inappproducts_submissions_status"
                        | "inappproducts_submissions_delete"
                ),
                "{n} has no demo fixture"
            );
        }
        assert_eq!(names.len(), 32);
    }

    #[tokio::test]
    async fn app_submission_lifecycle() {
        let d = std::sync::Arc::new(Demo::new());
        let app = [("applicationId", "9NBLGGH4R315")];
        let created = json_of(run(&d, "applications_submissions_create", &app, None).await);
        assert_eq!(created["status"], "PendingCommit");
        let sid = created["id"].as_str().unwrap().to_string();
        assert!(created["fileUploadUrl"].as_str().unwrap().contains(&sid));
        // copy of the published one
        assert_eq!(
            created["applicationPackages"][0]["fileName"],
            "contoso_1.0.2.0.appx"
        );
        // second create while pending -> 409
        let e = err_of(run(&d, "applications_submissions_create", &app, None).await);
        assert_eq!(e.status, 409);
        assert!(e.message.contains("pending submission already exists"));
        // status before commit -> 409
        let e = err_of(
            run(
                &d,
                "applications_submissions_status",
                &[("applicationId", "9NBLGGH4R315"), ("submissionId", &sid)],
                None,
            )
            .await,
        );
        assert_eq!(e.status, 409);
        // update with a new package
        let mut body = created.clone();
        body["applicationPackages"] = json!([{ "fileName": "contoso_1.1.0.0.msix", "fileStatus": "PendingUpload",
            "minimumDirectXVersion": "None", "minimumSystemRam": "None" }]);
        let sid2 = sid.clone();
        let s = [("applicationId", "9NBLGGH4R315"), ("submissionId", &sid2)];
        let updated = json_of(run(&d, "applications_submissions_update", &s, Some(body)).await);
        assert_eq!(
            updated["applicationPackages"][0]["fileName"],
            "contoso_1.1.0.0.msix"
        );
        assert_eq!(updated["id"], sid.as_str(), "read-only id is kept");
        // commit + polls: fails at ingestion because the package was never uploaded
        run(&d, "applications_submissions_commit", &s, None).await;
        run(&d, "applications_submissions_status", &s, None).await;
        let st = json_of(run(&d, "applications_submissions_status", &s, None).await);
        assert_eq!(st["status"], "PreProcessingFailed");
        assert_eq!(st["statusDetails"]["errors"][0]["code"], "MissingFiles");
        // the failure is final: polling again answers the same state
        let again = json_of(run(&d, "applications_submissions_status", &s, None).await);
        assert_eq!(
            again["status"], "PreProcessingFailed",
            "a failed submission never resumes"
        );
        // committed -> cannot be updated
        assert_eq!(
            err_of(
                run(
                    &d,
                    "applications_submissions_update",
                    &s,
                    Some(created.clone())
                )
                .await
            )
            .status,
            409
        );
        // failed -> the submission can be deleted, and only then a new one created
        assert!(matches!(
            run(&d, "applications_submissions_delete", &s, None).await,
            DemoOut::NoContent
        ));
        let replacement = json_of(run(&d, "applications_submissions_create", &app, None).await);
        assert_ne!(replacement["id"], json!(sid.as_str()));
    }

    #[tokio::test]
    async fn a_submission_in_progress_cannot_be_deleted() {
        let d = std::sync::Arc::new(Demo::new());
        let app = [("applicationId", "9NBLGGH4R315")];
        let created = json_of(run(&d, "applications_submissions_create", &app, None).await);
        let sid = created["id"].as_str().unwrap().to_string();
        let s = [("applicationId", "9NBLGGH4R315"), ("submissionId", &sid)];
        run(&d, "applications_submissions_commit", &s, None).await;
        let first = json_of(run(&d, "applications_submissions_status", &s, None).await);
        assert_eq!(first["status"], "CommitStarted");
        assert_eq!(
            err_of(run(&d, "applications_submissions_delete", &s, None).await).status,
            409
        );
    }

    #[tokio::test]
    async fn app_submission_publishes_after_upload() {
        let d = std::sync::Arc::new(Demo::new());
        let app = [("applicationId", "9NBLGGH4R315")];
        let created = json_of(run(&d, "applications_submissions_create", &app, None).await);
        let sid = created["id"].as_str().unwrap().to_string();
        d.record_upload(&sid, vec!["contoso_1.1.0.0.msix".into()]);
        let mut body = created.clone();
        body["applicationPackages"] = json!([{ "fileName": "contoso_1.1.0.0.msix", "fileStatus": "PendingUpload",
            "minimumDirectXVersion": "None", "minimumSystemRam": "None" }]);
        let s = [("applicationId", "9NBLGGH4R315"), ("submissionId", &sid)];
        run(&d, "applications_submissions_update", &s, Some(body)).await;
        run(&d, "applications_submissions_commit", &s, None).await;
        let mut statuses = Vec::new();
        for _ in 0..5 {
            let v = json_of(run(&d, "applications_submissions_status", &s, None).await);
            statuses.push(v["status"].as_str().unwrap().to_string());
        }
        assert_eq!(
            statuses,
            [
                "CommitStarted",
                "PreProcessing",
                "Certification",
                "Publishing",
                "Published"
            ]
        );
        // published -> moved to the published slot
        let app_json = json_of(run(&d, "applications_get", &app, None).await);
        assert_eq!(
            app_json["lastPublishedApplicationSubmission"]["id"],
            sid.as_str()
        );
        assert!(app_json["pendingApplicationSubmission"].is_null());
    }

    #[tokio::test]
    async fn flights_and_addons() {
        let d = std::sync::Arc::new(Demo::new());
        let f = json_of(
            run(
                &d,
                "flights_create",
                &[("applicationId", "9NBLGGH29DM8")],
                Some(json!({ "friendlyName": "Canary", "groupIds": ["0"] })),
            )
            .await,
        );
        let fid = f["flightId"].as_str().unwrap().to_string();
        assert_eq!(f["friendlyName"], "Canary");
        assert_eq!(f["rankHigherThan"], "Non-flighted submission");
        let fl = [("applicationId", "9NBLGGH29DM8"), ("flightId", &fid)];
        let created = json_of(run(&d, "flights_submissions_create", &fl, None).await);
        assert_eq!(created["status"], "PendingCommit");
        assert!(
            created["flightPackages"].as_array().unwrap().is_empty(),
            "never-published flight has no packages"
        );
        let a = json_of(run(&d, "inappproducts_create", &[], Some(json!({ "applicationIds": ["9NBLGGH29DM8"], "productId": "Tip", "productType": "Consumable" }))).await);
        assert_eq!(a["productId"], "Tip");
        assert_eq!(a["applications"]["value"][0]["id"], "9NBLGGH29DM8");
        let aid = a["id"].as_str().unwrap().to_string();
        let listed = json_of(
            run(
                &d,
                "applications_listinappproducts",
                &[("applicationId", "9NBLGGH29DM8")],
                None,
            )
            .await,
        );
        assert_eq!(listed["totalCount"], 2);
        assert!(
            listed["value"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["inAppProductId"] == aid)
        );
        let sub = json_of(
            run(
                &d,
                "inappproducts_submissions_create",
                &[("inAppProductId", &aid)],
                None,
            )
            .await,
        );
        assert_eq!(sub["status"], "PendingCommit");
        // unknown add-on -> 404
        assert_eq!(
            err_of(
                run(
                    &d,
                    "inappproducts_submissions_create",
                    &[("inAppProductId", "9ZZZZZZZZZZ")],
                    None
                )
                .await
            )
            .status,
            404
        );
        assert_eq!(
            err_of(
                run(
                    &d,
                    "inappproducts_get",
                    &[("inAppProductId", "9ZZZZZZZZZZ")],
                    None
                )
                .await
            )
            .status,
            404
        );
        assert_eq!(
            err_of(
                run(
                    &d,
                    "inappproducts_create",
                    &[],
                    Some(json!({ "applicationIds": ["nope"], "productId": "x" }))
                )
                .await
            )
            .status,
            404
        );
        // delete the draft flight and add-on
        assert!(matches!(
            run(
                &d,
                "inappproducts_submissions_delete",
                &[
                    ("inAppProductId", &aid),
                    ("submissionId", sub["id"].as_str().unwrap())
                ],
                None
            )
            .await,
            DemoOut::NoContent
        ));
        assert!(matches!(
            run(&d, "flights_delete", &fl, None).await,
            DemoOut::NoContent
        ));
    }

    #[tokio::test]
    async fn paging_and_unknown_operations() {
        let d = std::sync::Arc::new(Demo::new());
        let one = json_of(run(&d, "applications_list", &[], None).await);
        assert_eq!(one["totalCount"], 2);
        assert!(one.get("@nextLink").is_none());
        assert!(matches!(
            run(&d, "nope", &[], None).await,
            DemoOut::Error(_)
        ));
    }
}
