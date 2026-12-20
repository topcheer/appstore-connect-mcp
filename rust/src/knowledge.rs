//! knowledge.rs - Task recipes + ranked search over the operation catalog.
//!
//! Mirrors src/recipes.ts + src/search.ts. The curated knowledge lives in
//! `recipes.json` (single source of truth, generated into this crate by
//! scripts/build-skills.mjs so the binary stays self-contained).
//!
//! Why this exists: Apple's OpenAPI spec carries zero descriptions, so a
//! literal-substring search over operation names misses most natural-language
//! queries ("submit for review", "testflight", "pricing"). Recipes encode the
//! multi-call workflows (which operation ids form a task, in which order);
//! the ranked search uses tokenization, a synonym table, inverse document
//! frequency and intent phrases to put the right operation first.

use crate::data::{ToolDef, ToolsData};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

pub const RECIPES_JSON: &str = include_str!("../recipes.json");
/// Google Play task knowledge (specs/google-play-hub R-FLOW-1); same schema.
pub const GPLAY_RECIPES_JSON: &str = include_str!("../gplay-recipes.json");
/// Microsoft Store task knowledge (same schema), mirrored by scripts/build-skills.mjs.
pub const MSSTORE_RECIPES_JSON: &str = include_str!("../msstore-recipes.json");

// ── Knowledge data ─────────────────────────────────────────────────────────

#[derive(Deserialize, Debug, Clone)]
pub struct RecipeArg {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Recipe {
    pub id: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub args: Vec<RecipeArg>,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub pitfalls: Vec<String>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Knowledge {
    #[serde(default)]
    pub synonyms: HashMap<String, Vec<String>>,
    /// Intent phrases -> operations pinned to the top of search results.
    #[serde(default)]
    pub phrases: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub recipes: Vec<Recipe>,
}

pub fn load_knowledge() -> Knowledge {
    serde_json::from_str(RECIPES_JSON).expect("embedded recipes.json must parse")
}

/// Knowledge of the `play-mcp` binary (Google recipes, synonyms, phrases).
pub fn load_gplay_knowledge() -> Knowledge {
    serde_json::from_str(GPLAY_RECIPES_JSON).expect("embedded gplay-recipes.json must parse")
}

/// Knowledge for a provider id ("google-play", "microsoft-store" or App Store Connect).
pub fn load_knowledge_for(provider: &str) -> Knowledge {
    if provider == crate::provider::GOOGLE_PLAY {
        load_gplay_knowledge()
    } else if provider == crate::provider::MICROSOFT_STORE {
        load_msstore_knowledge()
    } else {
        load_knowledge()
    }
}

/// Knowledge of the `msstore-mcp` binary (Microsoft recipes, synonyms, phrases).
pub fn load_msstore_knowledge() -> Knowledge {
    serde_json::from_str(MSSTORE_RECIPES_JSON).expect("embedded msstore-recipes.json must parse")
}

// ── Tokenization ───────────────────────────────────────────────────────────

/// Split "reviewSubmissionItems_createInstance" / "appScreenshotSet" into words.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if part.is_empty() {
            continue;
        }
        let chars: Vec<char> = part.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let prev = chars[i - 1];
            let cur = chars[i];
            let next_lower = chars.get(i + 1).map(|c| c.is_ascii_lowercase());
            let boundary = (prev.is_ascii_lowercase() || prev.is_ascii_digit())
                && cur.is_ascii_uppercase()
                || (prev.is_ascii_uppercase()
                    && cur.is_ascii_uppercase()
                    && next_lower == Some(true));
            if boundary {
                out.push(chars[start..i].iter().collect::<String>().to_lowercase());
                start = i;
            }
        }
        out.push(chars[start..].iter().collect::<String>().to_lowercase());
    }
    out
}

/// Singularize so "tester" matches "betaTesters", "submission" matches "reviewSubmissions".
pub fn norm(t: &str) -> String {
    if t.len() > 3 && t.ends_with('s') {
        t[..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

const STOP: &[&str] = &[
    "the", "a", "an", "of", "for", "to", "in", "on", "and", "or", "my", "get", "list", "find",
    "show", "me", "all", "how", "do", "i", "can", "what", "is", "are", "with", "by", "from",
    "into", "new", "up", "use", "using", "that", "this",
];

pub fn query_tokens(query: &str) -> Vec<String> {
    tokenize(query)
        .into_iter()
        .filter(|t| t.len() > 1 && !STOP.contains(&t.as_str()))
        .collect()
}

fn expand(token: &str, synonyms: &HashMap<String, Vec<String>>) -> Vec<String> {
    let mut v = vec![token.to_string()];
    if let Some(s) = synonyms.get(token) {
        v.extend(s.iter().cloned());
    }
    v
}

/// Prefer the primary resource actions over linkage helpers.
fn action_bonus(name: &str) -> f32 {
    if name.ends_with("Relationship") {
        -1.0
    } else if name.ends_with("_createInstance") {
        1.0
    } else if name.ends_with("_updateInstance") {
        0.8
    } else if name.ends_with("_getCollection") || name.ends_with("_deleteInstance") {
        0.6
    } else if name.ends_with("_getInstance") {
        0.4
    } else {
        0.0
    }
}

struct Indexed {
    tool: ToolDef,
    /// first snake_case segment of the name, lowercased + singularized ("apps" -> "app")
    resource: String,
    tokens: HashSet<String>,
    name_tokens: HashSet<String>,
    path_tokens: HashSet<String>,
    category_tokens: HashSet<String>,
    action_bonus: f32,
    hay: String,
}

// ── Ranked search ──────────────────────────────────────────────────────────

pub struct OpSearch {
    index: Vec<Indexed>,
    synonyms: HashMap<String, Vec<String>>,
    phrases: Vec<(Vec<String>, Vec<String>)>,
    recipes: Vec<(String, HashSet<String>)>,
    idf: HashMap<String, f32>,
}

impl OpSearch {
    pub fn new(data: &ToolsData, knowledge: &Knowledge) -> Self {
        let mut df: HashMap<String, usize> = HashMap::new();
        let mut index = Vec::with_capacity(data.tools.len());
        for tool in &data.tools {
            let name_tokens: HashSet<String> =
                tokenize(&tool.name).iter().map(|t| norm(t)).collect();
            let path_tokens: HashSet<String> =
                tokenize(&tool.path).iter().map(|t| norm(t)).collect();
            let category_tokens: HashSet<String> =
                tokenize(&tool.category).iter().map(|t| norm(t)).collect();
            let summary_tokens: HashSet<String> =
                tokenize(&tool.summary).iter().map(|t| norm(t)).collect();
            let mut tokens = HashSet::new();
            for s in [
                &name_tokens,
                &path_tokens,
                &category_tokens,
                &summary_tokens,
            ] {
                tokens.extend(s.iter().cloned());
            }
            for t in &tokens {
                *df.entry(t.clone()).or_insert(0) += 1;
            }
            let resource = norm(
                tool.name
                    .split('_')
                    .next()
                    .unwrap_or("")
                    .to_lowercase()
                    .as_str(),
            );
            let hay = format!(
                "{} {} {} {}",
                tool.name, tool.summary, tool.path, tool.category
            )
            .to_lowercase();
            index.push(Indexed {
                tool: tool.clone(),
                resource,
                tokens,
                name_tokens,
                path_tokens,
                category_tokens,
                action_bonus: action_bonus(&tool.name),
                hay,
            });
        }
        let n = data.tools.len().max(1) as f32;
        let idf = df
            .iter()
            .map(|(t, c)| (t.clone(), (1.0 + n / *c as f32).ln()))
            .collect();

        let phrases = knowledge
            .phrases
            .iter()
            .map(|(p, ops)| (query_tokens(p), ops.clone()))
            .collect();
        let recipes = knowledge
            .recipes
            .iter()
            .map(|r| {
                let mut set = HashSet::new();
                for t in tokenize(&r.id)
                    .into_iter()
                    .chain(tokenize(&r.title))
                    .chain(tokenize(&r.description))
                {
                    set.insert(norm(&t));
                }
                (r.id.clone(), set)
            })
            .collect();

        Self {
            index,
            synonyms: knowledge.synonyms.clone(),
            phrases,
            recipes,
            idf,
        }
    }

    fn score_token(&self, ix: &Indexed, variants: &[String]) -> f32 {
        let mut best: f32 = 0.0;
        for (i, raw) in variants.iter().enumerate() {
            let v = norm(raw);
            let syn_w = if i == 0 { 1.0 } else { 0.6 };
            let mut s = 0.0;
            if ix.name_tokens.contains(&v) {
                s = 5.0;
            } else if ix.category_tokens.contains(&v) {
                s = 4.0;
            } else if ix.path_tokens.contains(&v) || ix.tokens.contains(&v) {
                // path token, or summary token (both medium signal)
                s = 3.0;
            } else if v.len() >= 4 && ix.name_tokens.iter().any(|t| t.starts_with(&v)) {
                s = 2.0;
            } else if ix.hay.contains(&v) {
                s = 1.0;
            }
            if s > 0.0 {
                let idf = self.idf.get(&v).copied().unwrap_or(1.0);
                best = best.max((s / 5.0) * idf * syn_w);
            }
        }
        best
    }

    /// Action words in the query should steer toward the matching HTTP method /
    /// operation kind: "latest build" wants builds_getCollection (not
    /// buildUploads_createInstance), "delete tester" wants a DELETE.
    fn action_intent_bonus(query: &str, method: &str, name: &str) -> f32 {
        let q = norm(query);
        let q2 = format!(" {q} ");
        let has = |w: &str| q2.contains(&format!(" {w} "));
        let is_read = name.contains("getCollection")
            || name.contains("getInstance")
            || name.contains("getToMany")
            || name.contains("getToOne");
        let is_create = name.contains("createInstance") || name.contains("createToMany");
        let is_update = name.contains("updateInstance") || name.contains("replaceToMany");
        let is_delete = name.contains("deleteInstance") || name.contains("deleteToMany");
        let mut bonus = 0.0;
        // Read intent.
        if [
            "latest", "newest", "list", "find", "get", "show", "status", "check", "read", "view",
            "which", "what",
        ]
        .iter()
        .any(|w| has(w))
        {
            if is_read && method == "GET" {
                bonus += 2.0;
            } else if is_create || is_delete {
                bonus -= 2.5;
            }
        }
        // Create intent.
        if [
            "create", "add", "new", "make", "register", "upload", "invite",
        ]
        .iter()
        .any(|w| has(w))
        {
            if is_create && method == "POST" {
                bonus += 2.0;
            } else if is_delete {
                bonus -= 2.5;
            }
        }
        // Update intent.
        if [
            "update", "change", "edit", "set", "replace", "modify", "attach", "swap", "toggle",
            "enable", "disable",
        ]
        .iter()
        .any(|w| has(w))
        {
            if (is_update || is_create) && (method == "PATCH" || method == "POST") {
                bonus += 2.0;
            } else if is_delete {
                bonus -= 2.5;
            }
        }
        // Delete intent.
        if ["delete", "remove", "revoke", "unregister"]
            .iter()
            .any(|w| has(w))
        {
            if is_delete && method == "DELETE" {
                bonus += 2.5;
            } else if is_create {
                bonus -= 2.5;
            }
        }
        // "latest X" / "newest X" further prefers listing over a single-instance read.
        if (has("latest") || has("newest")) && name.contains("getCollection") {
            bonus += 0.8;
        }
        bonus
    }

    /// Operations pinned by an intent phrase whose tokens are all in the query.
    fn pinned(&self, query_tokens: &[String]) -> Vec<String> {
        let q: HashSet<&str> = query_tokens.iter().map(String::as_str).collect();
        let mut hits: Vec<(usize, &Vec<String>)> = self
            .phrases
            .iter()
            .filter(|(pt, _)| !pt.is_empty() && pt.iter().all(|t| q.contains(t.as_str())))
            .map(|(pt, ops)| (pt.len(), ops))
            .collect();
        hits.sort_by_key(|(len, _)| std::cmp::Reverse(*len));
        hits.into_iter()
            .flat_map(|(_, ops)| ops.iter().cloned())
            .collect()
    }

    /// Recipe ids whose id/title/description share tokens with the query.
    pub fn related_recipes(&self, query: &str) -> Vec<String> {
        let tokens = query_tokens(query);
        if tokens.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(usize, String)> = self
            .recipes
            .iter()
            .map(|(id, set)| {
                let hits = tokens.iter().filter(|t| set.contains(&norm(t))).count();
                (hits, id.clone())
            })
            .filter(|(hits, id)| {
                *hits >= if tokens.len() == 1 { 1 } else { 2 } || tokens.iter().any(|t| t == id)
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().take(3).map(|(_, id)| id).collect()
    }

    pub fn search(
        &self,
        query: &str,
        category: Option<&str>,
        method: Option<&str>,
    ) -> Vec<ToolDef> {
        let tokens = query_tokens(query);
        let pins = self.pinned(&tokens);
        let mut scored: Vec<(f32, ToolDef)> = Vec::new();

        for ix in &self.index {
            if let Some(c) = category
                && ix.tool.category != c
            {
                continue;
            }
            if let Some(m) = method
                && ix.tool.method != m
            {
                continue;
            }
            if tokens.is_empty() {
                let q = query.trim().to_lowercase();
                if q.is_empty() || ix.hay.contains(&q) {
                    scored.push((1.0, ix.tool.clone()));
                }
                continue;
            }

            let mut total = 0.0;
            let mut strong = 0;
            for t in &tokens {
                let s = self.score_token(ix, &expand(t, &self.synonyms));
                total += s;
                if s >= 0.5 {
                    strong += 1;
                }
            }
            // A token naming the resource itself ("app" -> apps_*) is the strongest signal.
            if tokens.iter().any(|t| {
                let n = norm(t);
                ix.resource == n || (n.len() >= 4 && ix.resource.starts_with(&n))
            }) {
                total += 1.0;
            }

            let pin = pins.iter().position(|p| p == &ix.tool.name);
            if pin.is_none() && strong == 0 {
                continue;
            }
            total += Self::action_intent_bonus(query, &ix.tool.method, &ix.tool.name);
            // An exact operation id (ignoring case/underscores/spaces) always wins.
            let flat_q: String = query
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            let flat_n: String = ix
                .tool
                .name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            if !flat_q.is_empty() && flat_q == flat_n {
                total += 1_000.0;
            }
            if let Some(p) = pin {
                total += 100.0 - p as f32 * 10.0;
            }
            total += ix.action_bonus * total.min(1.0);
            total -= ix.tool.name.len() as f32 / 500.0;
            scored.push((total, ix.tool.clone()));
        }

        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.name.cmp(&b.1.name)));
        scored.into_iter().map(|(_, t)| t).collect()
    }
}

// ── Prompt rendering / instructions ────────────────────────────────────────

/// Substitute {{arg}} placeholders with caller-supplied values.
pub fn render_recipe(recipe: &Recipe, args: &HashMap<String, String>) -> String {
    render_recipe_for(crate::provider::APP_STORE_CONNECT, recipe, args)
}

/// `render_recipe` with the provider-specific preamble.
pub fn render_recipe_for(
    provider: &str,
    recipe: &Recipe,
    args: &HashMap<String, String>,
) -> String {
    let sub = |text: &str| -> String {
        let mut out = text.to_string();
        for a in &recipe.args {
            let v = args
                .get(&a.name)
                .cloned()
                .unwrap_or_else(|| format!("<{}>", a.name));
            out = out.replace(&format!("{{{{{}}}}}", a.name), &v);
        }
        out
    };

    let mut lines = vec![format!("# {}", recipe.title), String::new()];
    let preamble = if provider == crate::provider::GOOGLE_PLAY {
        "Every operation below is called through `call_api` with `name` = the operation name. \
         Call `get_tool_details(name)` before the first POST/PATCH of each operation: `_body` is the JSON body, \
         `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token` and dangerous \
         operations need `confirm: true`. Responses are plain JSON: ids come from the body \
         (editId, versionCode, reviewId...). The server keeps the newest edit per package open for 2 h, \
         so `edits_*` calls may omit editId; nothing is live until `edits_commit`. \
         If a step fails with 400/403/409, read the hint in the error and adjust instead of retrying blindly."
    } else if provider == crate::provider::MICROSOFT_STORE {
        "Every operation below is called through `call_api` with `name` = the operation name. \
         Call `get_tool_details(name)` before the first PUT/POST: PUT operations take the WHOLE submission \
         resource returned by create/get (read-only fields are ignored). The archive upload \
         (`applications_submissions_uploadarchive`) takes `sasUrl` (the submission's fileUploadUrl) plus \
         `filePath` or `contentBase64`. Responses are plain JSON: ids come from the body \
         (id, flightId, inAppProductId...); lists page with `@nextLink`. Destructive operations need \
         `confirm: true`. If a step fails with 400/409, read the hint in the error and adjust instead of retrying blindly."
    } else {
        "Every operation below is called through `call_api` with `name` = the operation name. \
         Call `get_tool_details(name)` before the first POST/PATCH of each operation to get the exact \
         body schema and attribute enums. Responses are JSON:API: ids come from `data.id` / `data[].id`. \
         Operation names and body fields are verified against the API catalog; the step order follows Apple's \
         documented workflows - if a step fails with 403/409, re-read the error and adjust rather than retrying blindly."
    };
    lines.push(preamble.to_string());
    lines.push(String::new());
    for step in &recipe.steps {
        lines.push(sub(step));
    }
    if !recipe.pitfalls.is_empty() {
        lines.push(String::new());
        lines.push("## Pitfalls".to_string());
        for p in &recipe.pitfalls {
            lines.push(format!("- {}", sub(p)));
        }
    }
    lines.join("\n")
}

/// Server instructions injected into the model's context at initialize.
pub fn instructions(knowledge: &Knowledge, total_ops: usize) -> String {
    instructions_for(crate::provider::APP_STORE_CONNECT, knowledge, total_ops)
}

/// `instructions` for one provider ("google-play" gets the Google Play section).
pub fn instructions_for(provider: &str, knowledge: &Knowledge, total_ops: usize) -> String {
    if provider == crate::provider::GOOGLE_PLAY {
        return google_instructions(knowledge, total_ops);
    }
    if provider == crate::provider::MICROSOFT_STORE {
        return microsoft_instructions(knowledge, total_ops);
    }
    let mut s = String::new();
    s.push_str(&format!(
        "App Store Connect API with {total_ops} operations exposed through 4 tools (search_apis, get_tool_details, call_api, list_categories).\n\n"
    ));
    s.push_str("## How to find the right operation\n");
    s.push_str("- search_apis is tokenized and ranked; use 1-4 keywords (e.g. 'review submit', 'beta tester', 'price'). Common terms are mapped to API vocabulary (testflight->beta, pricing->pricePoint, promo->offerCode, listing->appStoreVersionLocalization).\n");
    s.push_str("- Names follow <resource>_<action>: getCollection / getInstance / createInstance / updateInstance / deleteInstance / <related>_getToManyRelated / <related>_createToManyRelationship. Filtering is done with query params like filter[app], filter[platform], sort=-createdDate, limit, fields[<type>].\n");
    s.push_str("- Always call get_tool_details(name) before call_api for POST/PATCH: it returns the exact JSON:API body (data.type, attributes, relationships) and an example body. GETs only need the path params shown in the path.\n");
    s.push_str("- Live-verified quirks (run against a real test app): getInstance / getToOneRelated / getToOneRelationship reject `limit` (ILLEGAL); metrics endpoints (*_getMetrics) only accept `limit` together with `groupBy` or `filter`; collections that REQUIRE a filter the spec marks optional - reviewSubmissions (filter[app]), actors (filter[id]), betaAppReviewDetails (filter[app]), betaAppReviewSubmissions/buildBetaDetails (filter[build]), nominations (filter[state]), searchKeywords (filter[locale]), customerReviewSummarizations (filter[platform]); GET /v1/apps/{id}/appEncryptionDeclarations and /v1/bundleIds/{id}/app do not exist (use appEncryptionDeclarations_getCollection with filter[app]). GET collection on /v1/subscriptions and /v2/inAppPurchases is forbidden live (403) although in the spec - list them via subscriptionGroups_subscriptions_getToManyRelated / apps_inAppPurchasesV2_getToManyRelated. Devices cannot be deleted via the API at all (403: resource 'devices' does not allow DELETE - remove them in developer.apple.com or Xcode); profile, bundleId and certificate deletes work (verified 204 with an Admin key). A 403 'does not allow DELETE' is operation-level (no such endpoint), not a key-role problem. Report endpoints (salesReports, financeReports) return gzip files: pass `_accept` in call_api arguments ('application/a-gzip'; the npm server returns {_binary:{base64}} or a file path, the Rust build metadata only); perfPowerMetrics needs `_accept`=*/*.\n");
    s.push_str("- Results are JSON:API. Chain ids: data[0].id, data.id, included[]. For collections follow links.next - it carries a `cursor` query param - and read meta.paging.total for the count.\n");
    s.push_str("- Apps cannot be created through this API (create the app in App Store Connect first); everything else - IAPs, subscriptions, versions, testers, prices, screenshots - is supported.\n\n");
    s.push_str("## Task recipes (multi-call workflows)\n");
    s.push_str("For these tasks, fetch the recipe first with prompts/get (name = recipe id, pass its arguments) instead of discovering the chain by searching:\n");
    for r in &knowledge.recipes {
        let d = r
            .description
            .strip_prefix("Use when the user wants to ")
            .unwrap_or(&r.description);
        s.push_str(&format!("- {}: {}\n", r.id, d));
    }
    s.push_str("\nDestructive calls (deleteInstance, replace/delete relationships, submitted=true) require explicit user confirmation of the target id.\n");
    s.push_str("\n## Live-verified business rules (409s you will otherwise hit)\n");
    s.push_str("- One localization per locale per parent (appStoreVersionLocalizations, appInfoLocalizations, subscriptionGroupLocalizations, betaAppLocalizations): 'already exists. Try updating.' -> PATCH.\n");
    s.push_str("- ageRatingDeclarations_updateInstance must send the WHOLE questionnaire (incl. ageAssurance) - Apple reports one missing attribute at a time.\n");
    s.push_str("- certificates: CSR must be RSA 2048; APPLE_PAY types need merchantId ('merchant.' prefix), pass types passTypeId ('pass.').\n");
    s.push_str("- bundleIdCapabilities (live-verified on IOS / MAC_OS / UNIVERSAL bundle ids): ICLOUD needs settings [{ key: 'ICLOUD_VERSION', options: [{ key: 'XCODE_6' }] }] (or XCODE_5) and APPLE_ID_AUTH (Sign in with Apple) needs [{ key: 'APPLE_ID_AUTH_APP_CONSENT', options: [{ key: 'PRIMARY_APP_CONSENT' }] }] - without them 409. DATA_PROTECTION without settings answers 201 but is NOT stored - always send [{ key: 'DATA_PROTECTION_PERMISSION_LEVEL', options: [{ key: 'COMPLETE_PROTECTION' }] }] (or PROTECTED_UNTIL_FIRST_USER_AUTH / PROTECTED_UNLESS_OPEN) and re-read. settings = [{ key, options: [{ key }] }]; 'enabled' belongs to the option (on the setting it is an unknown property). A single capability cannot be read (GET is 403): use bundleIds_bundleIdCapabilities_getToManyRelated (no limit) or bundleIds_getCollection with include=bundleIdCapabilities. The capability id is <bundleId id>_<TYPE>. IN_APP_PURCHASE and GAME_CENTER cannot be deleted (403). Bundle id names may not contain an underscore. See the enable-app-capability recipe.\n");
    s.push_str("- subscriptions: price territories must be inside the app's availability (UNSUPPORTED_TERRITORY); submission needs pricing + review image (MISSING_PRICING_DATA); group submission needs a pending group version. IAP submission needs a pending version (localization + price).\n");
    s.push_str("- reviewSubmissions: multiple EMPTY READY_FOR_REVIEW submissions can coexist; once submitted the app has one active review. An empty READY_FOR_REVIEW submission can neither be canceled (canceled=true -> 409 ENTITY_STATE_INVALID) nor deleted - never create one speculatively. Adding an incomplete version -> 409 'cannot be reviewed, check associated errors'. Release request only when PENDING_DEVELOPER_RELEASE; one phased release per version.\n");
    s.push_str("- Media (screenshots, previews, images): commit with uploaded:true (+ sourceFileChecksum MD5 except appEventScreenshots) only after every uploadOperation returned 2xx; appEventScreenshots also needs appEventAssetType.\n");
    s.push_str("- buildUploadFiles uti must be com.apple.ipa or com.apple.pkg; sourceFileChecksums is an OBJECT {file:{algorithm,hash}}, not an array. buildUploads.attributes.state is an object {state,errors,warnings,infos} - FAILED lists ITMS codes there (arm64 needs UIRequiredDeviceCapabilities; DTSDKName must match the real SDK; icons via actool + CFBundleIconName; UILaunchScreen + orientations for iPad). builds have no buildNumber field - the number is attributes.version. Game Center creates need gameCenterDetail or gameCenterGroup relationships - the 409 message names the accepted alternatives. New apps cannot create experiments/PPO (need READY_FOR_DISTRIBUTION) or a second version. appPriceSchedules create shape is inconsistent on the live API (see change-app-price).\n");
    s.push_str("- TestFlight state machine: read builds_buildBetaDetail_getToOneRelated (internalBuildState/externalBuildState) after every step. Export compliance must be linked FROM the declaration (appEncryptionDeclarations_builds_createToManyRelationship) - the build-side link returns 204 but has no effect. Internal groups with hasAccessToAllBuilds=true reject explicit build assignment (422). External review needs beta app description (betaAppLocalizations.description) and a non-beta SDK build (BUILD_SDK_NOT_ALLOWED_FOR_EXTERNAL_TESTING).\n");
    s.push_str("- IAP & subscriptions (live-verified): first product of each type cannot be submitted standalone (FIRST_*_MUST_BE_SUBMITTED_ON_VERSION) - READY_TO_SUBMIT is the terminal state; required before that: localizations, price for every available territory, a 640x920 review screenshot (inAppPurchaseAppStoreReviewScreenshots / subscriptionAppStoreReviewScreenshots), and for IAP the app privacyPolicyUrl. IAP price schedule is a compound create (included + ${local-id} ids); subscription equalizations need include=territory to map territories; availability relationships cannot be replaced. On 409 always print meta.associatedErrors - it names the exact field to fix.\n");
    s.push_str("- Collections that reject GET although in the spec: subscriptions, inAppPurchases (list via groups). appEncryptionDeclarations/{id}/builds is CREATE-only. Device/profile/certificate deletes need a Developer+ key role.\n");
    s.push_str(
        "\n## No API for these - use App Store Connect or the developer portal, then come back\n",
    );
    s.push_str("- apps is list / read / update only: no creating, deleting or transferring an App record (no POST /v1/apps). No resource at all for App Groups, iCloud containers, Associated Domains, Services IDs, any key (App Store Connect API key, In-App Purchase key, APNs, DeviceCheck / App Attest, Sign in with Apple), agreements / banking / tax / tax category, App Privacy, shared secrets, App Review messages. (Subscription retention messages ARE in the API since 4.6.1 - retentionMessages / retentionOffers, recipe retention-messaging.) Readable but not creatable: sandboxTestersV2, ciProducts, scmProviders, scmRepositories. Type limits: certificates_createInstance takes only the certificateType enum (no Developer ID Installer, no cloud-managed certificates), profiles_createInstance only IOS / MAC / TVOS / MAC_CATALYST x DEVELOPMENT / APP_STORE / ADHOC / DIRECT / INHOUSE (no Developer ID, no DriverKit). If search_apis finds no create operation for a resource, say it is web-only and name the place - the portal-only-setup prompt has the locations. Do not send users to the portal for things that DO exist (routing app coverage, nominations, alternative distribution keys, custom product pages, merchant IDs, pass type IDs, user invitations).\n");
    s
}

/// Server instructions of the `play-mcp` binary (design 5.9).
pub fn google_instructions(knowledge: &Knowledge, total_ops: usize) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Google Play Developer API (androidpublisher v3, Play Developer Reporting, Play Games Services, Play Integrity, custom apps) with {total_ops} operations exposed through 4 tools (search_apis, get_tool_details, call_api, list_categories).\n\n"
    ));
    s.push_str("## How to find the right operation\n");
    s.push_str("- search_apis is tokenized and ranked; use 1-4 keywords (e.g. 'upload bundle', 'staged rollout', 'base plan', 'crash rate'). Names follow the Discovery flatName: `edits_tracks_update` = edits.tracks.update, `monetization_subscriptions_basePlans_activate`; the category names the API and resource (androidpublisher.edits.tracks, reporting.vitals.crashrate).\n");
    s.push_str("- Always call get_tool_details(name) before POST/PATCH/PUT: it returns path/query params, the body schema (nested refs inlined, enums expanded), the response schema and an example body. GETs only need the path params shown in the path. Placeholders written {+name} (users, grants, externalTransactions, Reporting) take a multi-segment value such as `developer/1234567890/users/me@example.com` or `apps/com.example.app/crashRateMetricSet`; {parent=apps/*} takes `apps/com.example.app`.\n");
    s.push_str("- call_api arguments: path and query params by name, the JSON body under `_body` (remaining keys are accepted as the body when `_body` is absent), `confirm: true` for the 24 dangerous operations flagged `dangerous` by search_apis/get_tool_details (refund, revoke, delete products/users/grants, deleteall, app signing, price migration, app recovery deploy).\n");
    s.push_str("- Uploads (bundles, apks, images, expansion/deobfuscation files, internal app sharing): pass `filePath` (absolute path under GPLAY_UPLOAD_ROOTS) or `contentBase64` (<= 20 MiB), optional `_uploadType` (media | multipart | resumable; resumable is the default for large files and when `_body` metadata is given). Downloads (generatedApks, systemApk variants) write a file: pass `_saveTo` and read `savedTo`/`bytes`/`sha256` from the result.\n");
    s.push_str("- Edits are transactions: edits_insert opens one (the server registers it per package for 2 h), mutations (tracks, listings, images, testers, bundles) change nothing until edits_validate + edits_commit; edits_commit/edits_delete close it. A 404 'invalid edit id' drops the session - call edits_insert again. Only one edit per package can be open.\n");
    s.push_str("- Collections page with pageToken/token and return nextPageToken verbatim; the server never auto-paginates. updateMask is an ordinary query param (comma-separated field paths).\n");
    s.push_str("- Errors: {error:{httpStatus, code, title, detail, reasons[], hint, retryable}} - read `hint`, it names the Play Console page or the follow-up operation (403 -> Users and permissions; API not enabled -> Cloud Console; 409 on an edit -> edits_delete + edits_insert; 412 -> edits_validate). 429/5xx are retried by the server with backoff; quotas are per bucket (publishing 60/min, reporting 10/min by default; GOOGLE_PLAY_QPM_<BUCKET> overrides).\n");
    s.push_str("- Scopes: the service account needs androidpublisher, playdeveloperreporting (+ games, playintegrity when used) and must be added under Play Console > Users and permissions; the Google Play Android Developer API must be enabled in the Cloud project linked in Play Console > API access.\n\n");
    s.push_str("## Catalog-only operations (call them directly, no recipe)\n");
    s.push_str("- Play App Signing: `appsigning_enrollApp` / `appsigning_rotateAppSigningKey` are for self-hosted Cloud KMS keys only (dangerous: a key change cannot be undone); everything else is Play Console > App integrity.\n");
    s.push_str("- Google Play hosted app store (experimental): `appstoreappsreview_createappstorehostedapp`, `appstoreappsreview_updateappstorehostedapp`, `appstoreappsreview_uploadapk` / `_uploadimage` / `_uploadappstoreapppolicydeclarationfile`, `appstorecatalog_recentappviews_get` / `_recentupdateevents_list`.\n");
    s.push_str("- `edits_deobfuscationfiles_upload` (ProGuard mapping, application/octet-stream) and `edits_expansionfiles_*` (OBB: get/patch/update/upload) work like the other edit uploads.\n\n");
    s.push_str("## Task recipes (multi-call workflows)\n");
    s.push_str("For these tasks, fetch the recipe first with prompts/get (name = recipe id, pass its arguments) instead of discovering the chain by searching:\n");
    for r in &knowledge.recipes {
        let d = r
            .description
            .strip_prefix("Use when the user wants to ")
            .unwrap_or(&r.description);
        s.push_str(&format!("- {}: {}\n", r.id, d));
    }
    s.push_str("\nDestructive calls (flagged dangerous) require confirm: true and the user's explicit go-ahead; refunds, revokes, deletes and app-recovery deploys cannot be undone.\n");
    s
}

/// Server instructions of the `msstore-mcp` binary.
pub fn microsoft_instructions(knowledge: &Knowledge, total_ops: usize) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Microsoft Store submission API (Partner Center, manage.devcenter.microsoft.com/v1.0/my) with {total_ops} operations exposed through 4 tools (search_apis, get_tool_details, call_api, list_categories).\n\n"
    ));
    s.push_str("## How to find the right operation\n");
    s.push_str("- search_apis is tokenized and ranked; use 1-4 keywords (e.g. 'create submission', 'package flight', 'add-on', 'price tiers'). Names follow <resource>_<action>: applications_list, applications_submissions_create / _get / _update / _commit / _status / _delete / _uploadarchive / _pricetiers, flights_* and flights_submissions_*, inappproducts_* and inappproducts_submissions_*.\n");
    s.push_str("- Always call get_tool_details(name) before PUT/POST: it returns path/query params, the body schema and the response schema. GETs only need the path params shown in the path.\n");
    s.push_str("- call_api arguments: path params by name (applicationId, submissionId, flightId, inAppProductId), query params by name (top, skip), the JSON body under `_body` (remaining keys are accepted as the body when `_body` is absent), `confirm: true` for the 5 dangerous operations (applications_submissions_delete, flights_delete, flights_submissions_delete, inappproducts_delete, inappproducts_submissions_delete).\n");
    s.push_str("- Submissions are the unit of work: `*_submissions_create` returns a COPY of the last published submission (or a template for a never-published product) with status PendingCommit and a `fileUploadUrl`; PUT the whole object back with your changes (`*_submissions_update`), then `*_commit`; poll `*_status` until Published or a *Failed state. The `id` of the pending submission is also on the parent resource (pendingApplicationSubmission / pendingFlightSubmission / pendingInAppProductSubmission).\n");
    s.push_str("- Packages, listing images and trailers travel in ONE ZIP uploaded to fileUploadUrl: `applications_submissions_uploadarchive` with `sasUrl` = fileUploadUrl and `filePath` (absolute path under MSSTORE_UPLOAD_ROOTS) or `contentBase64` (<= 20 MiB). Every new file must be listed in the submission with fileStatus `PendingUpload` (applicationPackages[].fileName / flightPackages[] / listings images / trailers), else ingestion fails with MissingFiles.\n");
    s.push_str("- Collections page with top/skip and return `@nextLink` verbatim (append to /v1.0/my); the server never auto-paginates.\n");
    s.push_str("- Errors: {error:{httpStatus, code, message, hint, retryable}} - read `hint`. 409 InvalidState = a pending submission already exists (reuse its id) or the submission was edited in Partner Center (delete and recreate); 409 by design for mandatory updates / Store-managed consumables / Pricing Version 2 products (use Partner Center). 429/5xx are retried by the server with backoff.\n");
    s.push_str("- Auth: Azure AD client credentials of an application associated with the Partner Center account (Account settings > User management) with the Store submission API; token resource https://manage.devcenter.microsoft.com, valid 60 minutes, refreshed automatically.\n\n");
    s.push_str("## Task recipes (multi-call workflows)\n");
    s.push_str("For these tasks, fetch the recipe first with prompts/get (name = recipe id, pass its arguments) instead of discovering the chain by searching:\n");
    for r in &knowledge.recipes {
        let d = r
            .description
            .strip_prefix("Use when the user wants to ")
            .unwrap_or(&r.description);
        s.push_str(&format!("- {}: {}\n", r.id, d));
    }
    s.push_str("\nDestructive calls (flagged dangerous) require confirm: true and the user's explicit go-ahead; committing a submission sends it to certification and cannot be edited afterwards (delete it to start over).\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::load_tools;

    fn setup() -> (ToolsData, Knowledge) {
        (load_tools(), load_knowledge())
    }

    #[test]
    fn action_words_steer_the_ranking() {
        let k = load_knowledge();
        let d = crate::data::load_tools();
        let ix = OpSearch::new(&d, &k);
        let top = |q: &str| {
            ix.search(q, None, None)
                .into_iter()
                .take(4)
                .map(|t| t.name)
                .collect::<Vec<_>>()
        };
        let latest = top("latest build");
        assert_eq!(latest[0], "builds_getCollection", "{latest:?}");
        assert!(
            latest[..4].contains(&"builds_getInstance".to_string()),
            "{latest:?}"
        );
        assert!(
            !latest[..3].iter().any(|n| n.contains("createInstance")),
            "{latest:?}"
        );

        let create = top("create in app purchase");
        assert!(
            create[0].contains("inAppPurchasesV2_createInstance")
                || create[0].contains("inAppPurchase") && create[0].contains("createInstance"),
            "{create:?}"
        );

        let del = top("delete tester");
        assert!(
            del[0].contains("delete") || del[0].contains("remove"),
            "{del:?}"
        );

        let upd = top("update app description");
        assert!(upd[0].contains("updateInstance"), "{upd:?}");

        // Exact ids always win, however generic their tokens are.
        assert_eq!(top("builds_getInstance")[0], "builds_getInstance");
        assert_eq!(top("builds getInstance")[0], "builds_getInstance");
        assert_eq!(
            top("BUILD_UPLOADS_CREATEINSTANCE")[0],
            "buildUploads_createInstance"
        );
    }

    #[test]
    fn tokenize_splits_camel_and_snake() {
        assert_eq!(
            tokenize("appStoreVersions_getToManyRelated"),
            ["app", "store", "versions", "get", "to", "many", "related"]
        );
    }

    #[test]
    fn natural_language_queries_find_the_operation() {
        let (data, k) = setup();
        let s = OpSearch::new(&data, &k);
        let top = |q: &str| {
            s.search(q, None, None)
                .iter()
                .take(10)
                .map(|t| t.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            top("submit app for review")[0],
            "reviewSubmissions_createInstance"
        );
        assert_eq!(top("replace build")[0], "appStoreVersions_updateInstance");
        assert_eq!(top("beta tester")[0], "betaTesters_createInstance");
        assert!(top("upload build")[0].starts_with("buildUploads_createInstance"));
        // "pricing" ranks price schedules/prices first; a PricePoint operation must still be near the top
        // (the 4.6.1 catalog adds subscriptionPriceTiers / equalizations to the same neighbourhood).
        assert!(
            top("pricing")
                .iter()
                .take(10)
                .any(|n| n.contains("PricePoint"))
        );
        assert!(top("testflight").iter().any(|n| n.starts_with("beta")));
        assert!(top("app")[0].starts_with("apps_"));
        assert!(s.search("zzzqqqxyz", None, None).is_empty());
        assert!(
            s.search("tester", Some("BetaTesters"), Some("POST"))
                .iter()
                .all(|t| t.method == "POST")
        );
    }

    #[test]
    fn related_recipes_point_at_the_task() {
        let (data, k) = setup();
        let s = OpSearch::new(&data, &k);
        assert!(
            s.related_recipes("replace build")
                .contains(&"replace-build-on-version".to_string())
        );
        assert!(
            s.related_recipes("submit for review")
                .contains(&"submit-for-review".to_string())
        );
    }

    #[test]
    fn growth_queries_point_at_the_growth_recipes() {
        let (data, k) = setup();
        let s = OpSearch::new(&data, &k);
        for (q, id) in [
            ("promoted purchase", "promoted-purchases"),
            ("promote in-app purchase product page", "promoted-purchases"),
            ("introductory offer", "subscription-offers"),
            ("promotional offer", "subscription-offers"),
            ("win-back offer", "subscription-offers"),
            ("custom product page", "custom-product-pages"),
            ("product page optimization", "product-page-optimization"),
            ("treatment test", "product-page-optimization"),
            ("nominate app featuring", "nominate-for-featuring"),
            ("promo codes", "promo-codes"),
        ] {
            assert!(
                s.related_recipes(q).contains(&id.to_string()),
                "{q} should point at {id}: {:?}",
                s.related_recipes(q)
            );
        }
    }

    #[test]
    fn retention_message_queries_point_at_the_retention_recipe() {
        let (data, k) = setup();
        let s = OpSearch::new(&data, &k);
        assert!(
            s.related_recipes("retention messages")
                .contains(&"retention-messaging".to_string()),
            "retention messages should route to retention-messaging: {:?}",
            s.related_recipes("retention messages")
        );
    }

    #[test]
    fn capability_queries_point_at_the_capability_recipe() {
        let (data, k) = setup();
        let s = OpSearch::new(&data, &k);
        for q in [
            "sign in with apple",
            "enable app capability",
            "icloud",
            "push notifications",
            "app groups",
            "data protection",
            "bundle id capability",
        ] {
            assert!(
                s.related_recipes(q)
                    .contains(&"enable-app-capability".to_string()),
                "{q} should point at enable-app-capability"
            );
        }
        for q in ["sign in with apple", "enable capability"] {
            let hits = s.search(q, None, None);
            assert!(
                hits.iter()
                    .take(3)
                    .any(|t| t.name == "bundleIdCapabilities_createInstance"),
                "{q}: {}",
                hits.iter()
                    .take(5)
                    .map(|t| t.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }

    #[test]
    fn portal_only_queries_point_at_the_portal_only_recipe() {
        let (data, k) = setup();
        let s = OpSearch::new(&data, &k);
        for q in [
            "create app record",
            "delete app record",
            "delete app",
            "transfer app",
            "app privacy",
            "api key",
            "paid apps agreement",
            "sandbox tester",
            "services id",
            "reply to app review",
            "shared secret",
            "developer id installer",
        ] {
            assert!(
                s.related_recipes(q)
                    .contains(&"portal-only-setup".to_string()),
                "{q} should point at portal-only-setup: {:?}",
                s.related_recipes(q)
            );
        }
        assert_eq!(
            s.related_recipes("create app record")
                .first()
                .map(String::as_str),
            Some("portal-only-setup")
        );
        let hits = s.search("create app record", None, None);
        assert_eq!(
            hits.first().map(|t| t.name.as_str()),
            Some("apps_getCollection"),
            "{:?}",
            hits.iter()
                .take(5)
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
        );
        let text = instructions(&k, 1342);
        assert!(text.contains("No API for these"));
        assert!(text.contains("portal-only-setup"));
    }

    #[test]
    fn embedded_recipes_reference_only_known_operations() {
        let (data, k) = setup();
        let names: HashSet<&str> = data.tools.iter().map(|t| t.name.as_str()).collect();
        assert!(k.recipes.len() >= 18);
        for r in &k.recipes {
            for text in r.steps.iter().chain(&r.pitfalls) {
                for op in text.split('`').skip(1).step_by(2) {
                    let looks_like_op = op.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        && op.contains('_')
                        && op
                            .chars()
                            .next()
                            .map(|c| c.is_ascii_lowercase())
                            .unwrap_or(false);
                    if looks_like_op {
                        assert!(
                            names.contains(op),
                            "{} references unknown operation {op}",
                            r.id
                        );
                    }
                }
            }
        }
        for ops in k.phrases.values() {
            for op in ops {
                assert!(
                    names.contains(op.as_str()),
                    "phrase references unknown operation {op}"
                );
            }
        }
    }

    #[test]
    fn render_substitutes_args_and_lists_pitfalls() {
        let (_, k) = setup();
        let r = k
            .recipes
            .iter()
            .find(|r| r.id == "submit-for-review")
            .unwrap();
        let mut args = HashMap::new();
        args.insert("app_id".to_string(), "123456789".to_string());
        let text = render_recipe(r, &args);
        assert!(text.contains("path id=123456789"));
        assert!(text.contains("reviewSubmissions_createInstance"));
        assert!(text.contains("## Pitfalls"));
        assert!(!text.contains("{{"));
    }

    #[test]
    fn instructions_index_every_recipe() {
        let (_, k) = setup();
        let text = instructions(&k, 1342);
        for r in &k.recipes {
            assert!(text.contains(&r.id));
        }
        assert!(text.contains("prompts/get"));
    }
}
