//! gplay/error.rs — Google's error model, normalized for agents (design 6.3).
//!
//! Google answers with
//! `{"error":{"code":409,"message":"...","status":"ABORTED","errors":[{"reason":...}],"details":[...]}}`
//! (older upload endpoints with the v2 shape `{"error":{"errors":[...]}}`), or
//! plain HTML from proxies. We flatten that into one `GoogleError` with the
//! reasons, field violations, a **hint** naming the Play Console page or the
//! follow-up operation, and a retry class the transport honours.

use serde_json::{Value, json};

/// What the transport should do after this error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retry {
    /// Surface immediately (everything that is a request problem).
    None,
    /// Exponential backoff, a few attempts (per-minute limits, backend errors).
    Backoff,
    /// Daily quota: retrying now is pointless.
    UntilReset,
}

#[derive(Debug, Clone)]
pub struct GoogleError {
    pub status: u16,
    pub code: i64,
    pub status_name: String,
    pub message: String,
    pub reasons: Vec<String>,
    pub field_violations: Vec<Value>,
    pub hint: String,
    pub retry: Retry,
    /// Quota bucket of the operation when known (`quotaBucket` in the catalog).
    pub quota_bucket: Option<String>,
}

impl GoogleError {
    /// A network-level failure (DNS, TLS, timeout): no HTTP status.
    pub fn transport(message: String) -> GoogleError {
        GoogleError {
            status: 0,
            code: 0,
            status_name: "TRANSPORT_ERROR".into(),
            message,
            reasons: vec![],
            field_violations: vec![],
            hint: "Could not reach Google. Check the network/proxy and retry; resumable uploads continue where they stopped.".into(),
            retry: Retry::Backoff,
            quota_bucket: None,
        }
    }

    /// Tool error text: the message agents see, with the hint appended.
    pub fn tool_text(&self, operation: &str) -> String {
        let mut s = format!(
            "API Error: HTTP {} {} - {} ({operation})",
            self.status,
            if self.status_name.is_empty() {
                String::new()
            } else {
                self.status_name.clone()
            },
            self.message
        );
        if !self.reasons.is_empty() {
            s.push_str(&format!(" [{}]", self.reasons.join(", ")));
        }
        if !self.hint.is_empty() {
            s.push_str(&format!(". {}", self.hint));
        }
        s
    }

    /// Structured form for `--json` output and the Hub apps.
    pub fn to_json(&self, operation: &str) -> Value {
        let mut error = json!({
            "provider": crate::provider::GOOGLE_PLAY,
            "operation": operation,
            "status": self.status,
            "code": self.code,
            "title": self.status_name,
            "detail": self.message,
            "reasons": self.reasons,
            "hint": self.hint,
            "retryable": match self.retry {
                Retry::None => "no",
                Retry::Backoff => "backoff",
                Retry::UntilReset => "after-quota-reset",
            },
        });
        if !self.field_violations.is_empty() {
            error["meta"] = json!({ "fieldViolations": self.field_violations });
        }
        if let Some(bucket) = &self.quota_bucket {
            error["meta"]["quotaBucket"] = json!(bucket);
        }
        json!({ "error": error })
    }
}

/// Parse any Google error body. `quota_bucket` is attached by the caller.
pub fn parse(status: u16, body: &str, quota_bucket: Option<&str>) -> GoogleError {
    let value: Option<Value> = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok();
    let error = value.as_ref().and_then(|v| v.get("error"));
    let mut code = status as i64;
    let mut status_name = String::new();
    let mut message;
    let mut reasons = Vec::new();
    let mut field_violations = Vec::new();

    match error {
        Some(Value::String(s)) => message = s.clone(),
        Some(Value::Object(map)) => {
            if let Some(c) = map.get("code").and_then(Value::as_i64) {
                code = c;
            }
            if let Some(s) = map.get("status").and_then(Value::as_str) {
                status_name = s.to_string();
            }
            message = map
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(items) = map.get("errors").and_then(Value::as_array) {
                for item in items {
                    if let Some(r) = item.get("reason").and_then(Value::as_str) {
                        reasons.push(r.to_string());
                    }
                    if message.is_empty()
                        && let Some(m) = item.get("message").and_then(Value::as_str)
                    {
                        message = m.to_string();
                    }
                }
            }
            if let Some(details) = map.get("details").and_then(Value::as_array) {
                for detail in details {
                    if let Some(fv) = detail.get("fieldViolations").and_then(Value::as_array) {
                        field_violations.extend(fv.iter().cloned());
                    }
                    if let Some(r) = detail.get("reason").and_then(Value::as_str)
                        && !reasons.iter().any(|x| x == r)
                    {
                        reasons.push(r.to_string());
                    }
                    if let Some(m) = detail.get("metadata").and_then(Value::as_object)
                        && let Some(quota) = m.get("quota_metric").and_then(Value::as_str)
                    {
                        reasons.push(quota.to_string());
                    }
                }
            }
        }
        _ => {
            // HTML / plain text from proxies: keep a short, tag-free excerpt.
            message = strip_tags(body);
        }
    }
    if message.is_empty() {
        message = format!("HTTP {status}");
    }

    let lower = message.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    let reason_is = |names: &[&str]| {
        let norm = |s: &str| s.replace(['_', '-'], "").to_ascii_lowercase();
        reasons
            .iter()
            .any(|r| names.iter().any(|n| norm(r) == norm(n)))
            || names
                .iter()
                .any(|n| norm(&status_name) == norm(n) || lower.contains(n))
    };
    let bucket = quota_bucket.map(str::to_string);
    let bucket_label = quota_bucket.unwrap_or("publishing");

    let (hint, retry) = match (status, status_name.as_str()) {
        _ if reason_is(&["rateLimitExceeded", "userRateLimitExceeded", "RESOURCE_EXHAUSTED"]) && !has(&["daily"]) || status == 429 || has(&["requests per minute", "per minute"]) => (
            format!(
                "Per-minute quota of the {bucket_label} bucket exhausted. The server backs off and retries automatically; spread calls out or batch them (edits carry many changes in one commit)."
            ),
            Retry::Backoff,
        ),
        _ if reason_is(&["dailyLimitExceeded", "quotaExceeded"]) && !has(&["per minute"]) || has(&["daily limit", "daily quota", "exceeded your daily"]) => (
            format!(
                "Daily quota of the {bucket_label} bucket exhausted; it resets at midnight Pacific time. See Play Console > Settings > API access for usage."
            ),
            Retry::UntilReset,
        ),
        (401, _) => (
            "Access token rejected (expired, revoked key or wrong GOOGLE_PLAY_ACCESS_TOKEN). The server refreshes a service-account token once automatically; if it persists re-download the JSON key or generate a fresh token (gcloud auth print-access-token)."
                .to_string(),
            Retry::None,
        ),
        (403, _) if has(&["has not been used in project", "is disabled", "api_not_enabled", "api not enabled"]) => (
            "Enable the API for the service account's project: Google Cloud Console > APIs & Services > Library, one API at a time - Play Console admin rights and the other APIs being on do not cover it (Google Play Android Developer API = androidpublisher.googleapis.com, Play Developer Reporting API = playdeveloperreporting.googleapis.com, Play Integrity API = playintegrity.googleapis.com, Google Play Games Services Publishing API = gamesconfiguration.googleapis.com, Google Play Games Services Management API = gamesmanagement.googleapis.com), then wait a few minutes.".to_string(),
            Retry::None,
        ),
        (403, _) if has(&["project", "not found"]) && has(&["deleted"]) => (
            "The service account's Google Cloud project was deleted: create a new service account in an active project and grant it access in Play Console > Users and permissions."
                .to_string(),
            Retry::None,
        ),
        (403, _) if has(&["insufficient authentication scopes", "insufficient scope"]) => (
            "The token lacks the OAuth scope this operation needs; the service account's Play Console permissions are not the cause. Request it through GOOGLE_PLAY_SCOPES (the defaults cover every catalogued operation: androidpublisher, playdeveloperreporting, playintegrity, games).".to_string(),
            Retry::None,
        ),
        (403, _) if has(&["migrate to the new publishing api"]) => (
            "Google has retired the legacy in-app-products API for this developer account - nothing to enable or grant brings it back: use monetization_onetimeproducts_list / monetization_onetimeproducts_get for one-time products and monetization_subscriptions_list / monetization_subscriptions_get for subscriptions.".to_string(),
            Retry::None,
        ),
        (403, _) if reason_is(&["PERMISSION_DENIED", "forbidden", "accessNotConfigured"]) => (
            "The service account lacks access: add its email under Play Console > Users and permissions (account-level app permissions, or per-app), or the key belongs to another developer account."
                .to_string(),
            Retry::None,
        ),
        (404, _) if has(&["package not found", "package name"]) => (
            "No app with that package name is visible to this service account: check packageName and the account it belongs to (new apps appear only after their first release)."
                .to_string(),
            Retry::None,
        ),
        (404, _) if has(&["edit not found", "editid"]) => (
            "The edit does not exist (expired, deleted or already committed). Call edits_insert to open a new edit and apply the changes there."
                .to_string(),
            Retry::None,
        ),
        (404, _) if has(&["subscription", "baseplan", "base plan", "offer"]) => (
            "Subscription/base plan/offer not found: call monetization_subscriptions_list on the package to see the ids (ids are case-sensitive)."
                .to_string(),
            Retry::None,
        ),
        (404, _) => (
            "Resource not found: it was deleted, the id is wrong, or it belongs to another package. Re-read the collection to see the current ids."
                .to_string(),
            Retry::None,
        ),
        (409, _) if has(&["only one edit session", "edit session", "lock"]) => (
            "Another edit is open for this package (edits are exclusive per user). Call edits_delete on the stale edit id, or reuse that id, then insert again."
                .to_string(),
            Retry::None,
        ),
        (409, _) if has(&["modification not allowed", "cannot be changed", "already exists", "duplicate"]) => (
            "State conflict: the resource changed underneath the request or already exists. Re-read it (the *get operation) and apply the change to the current state."
                .to_string(),
            Retry::None,
        ),
        (412, _) => (
            "Precondition failed: typically an edit must pass edits_validate before edits_commit, or a resource needs its prerequisites first (e.g. a base plan needs a price before activation)."
                .to_string(),
            Retry::None,
        ),
        (400, _) | (422, _) if !field_violations.is_empty() => {
            let fields: Vec<String> = field_violations
                .iter()
                .map(|v| {
                    format!(
                        "{}: {}",
                        v.get("field").and_then(Value::as_str).unwrap_or("?"),
                        v.get("description").and_then(Value::as_str).unwrap_or("invalid")
                    )
                })
                .collect();
            (
                format!("Invalid fields - {}. Compare the body with get_tool_details for the operation.", fields.join("; ")),
                Retry::None,
            )
        }
        (400, _) if has(&["invalid", "unknown", "required", "missing"]) => (
            "Invalid request: compare the arguments and body with get_tool_details for this operation (required fields, enum values, id formats like 'subscriptions/basePlans/{id}')."
                .to_string(),
            Retry::None,
        ),
        (500, _) | (502, _) | (503, _) | (504, _) => (
            "Google-side transient error. The server retries with backoff; if it persists check the Google Workspace/Cloud status page.".to_string(),
            Retry::Backoff,
        ),
        (s, _) if (300..400).contains(&s) => (
            "Unexpected redirect: check that no proxy rewrites *.googleapis.com and that the configured endpoints are the official ones.".to_string(),
            Retry::None,
        ),
        _ => (String::new(), Retry::None),
    };

    GoogleError {
        status,
        code,
        status_name,
        message,
        reasons,
        field_violations,
        hint,
        retry,
        quota_bucket: bucket,
    }
}

/// Auth problems surface through the same shape so `call_api` has one
/// error path (design 6.3).
impl From<super::auth::AuthError> for GoogleError {
    fn from(e: super::auth::AuthError) -> Self {
        use super::auth::AuthError;
        match e {
            AuthError::Exchange { status, message } => {
                let mut parsed = parse(status, &format!("{{\"error\":{{\"code\":{status},\"message\":{message:?}}}}}"), None);
                if message.contains("invalid_grant") || message.contains("invalid_client") {
                    parsed.hint = "The service-account key was rejected: the key may have been revoked or deleted. Download a fresh JSON key (Google Cloud Console > IAM & Admin > Service Accounts > Keys) and update GOOGLE_PLAY_SERVICE_ACCOUNT_FILE.".into();
                }
                parsed
            }
            AuthError::Config(c) => GoogleError {
                status: 0,
                code: 0,
                status_name: "AUTH_CONFIG".into(),
                message: c.clone(),
                reasons: vec![],
                field_violations: vec![],
                hint: format!("{c} (GOOGLE_PLAY_SERVICE_ACCOUNT_FILE / GOOGLE_PLAY_SERVICE_ACCOUNT_JSON / GOOGLE_PLAY_ACCESS_TOKEN)"),
                retry: Retry::None,
                quota_bucket: None,
            },
            AuthError::Sign(s) => GoogleError {
                status: 0,
                code: 0,
                status_name: "AUTH_KEY".into(),
                message: format!("Failed to sign the service-account assertion: {s}"),
                reasons: vec![],
                field_violations: vec![],
                hint: "The private_key in the service-account JSON is not a valid RSA PKCS#8 PEM. Re-download the key file.".into(),
                retry: Retry::None,
                quota_bucket: None,
            },
            AuthError::Transport(s) => GoogleError::transport(s),
        }
    }
}

/// Short message + hint, for logs and the `--check` output.
pub fn hint_for(status: u16, body: &str) -> String {
    let e = parse(status, body, None);
    if e.hint.is_empty() {
        e.message
    } else {
        format!("{} {}", e.message, e.hint)
    }
}

fn strip_tags(body: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in body.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
        if out.chars().count() >= 300 {
            break;
        }
    }
    let trimmed: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        format!("HTTP error body ({} bytes)", body.len())
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quota_body() -> &'static str {
        r#"{"error":{"code":429,"message":"Quota exceeded for quota group 'publishing'","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","domain":"androidpublisher.googleapis.com","metadata":{"service":"androidpublisher.googleapis.com","quota_metric":"androidpublisher.googleapis.com/default_requests"}}]}}"#
    }

    #[test]
    fn daily_and_per_minute_quotas_classify_differently() {
        let per_min = parse(429, quota_body(), Some("publishing"));
        assert_eq!(per_min.retry, Retry::Backoff);
        assert!(
            per_min
                .reasons
                .iter()
                .any(|r| r.contains("androidpublisher.googleapis.com"))
        );
        assert!(
            per_min
                .hint
                .contains("Per-minute quota of the publishing bucket")
        );

        let daily = parse(
            403,
            r#"{"error":{"code":403,"message":"Daily limit exceeded","status":"PERMISSION_DENIED","errors":[{"reason":"dailyLimitExceeded"}]}}"#,
            Some("subscription_updates"),
        );
        assert_eq!(daily.retry, Retry::UntilReset);
        assert!(daily.hint.contains("midnight Pacific"));
        assert_eq!(
            daily.to_json("x")["error"]["meta"]["quotaBucket"],
            "subscription_updates"
        );
        assert_eq!(
            daily.to_json("x")["error"]["retryable"],
            "after-quota-reset"
        );
    }

    #[test]
    fn scope_and_retired_api_errors_do_not_blame_the_console_permissions() {
        let scope = parse(
            403,
            r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.","status":"PERMISSION_DENIED"}}"#,
            None,
        );
        assert!(scope.hint.contains("GOOGLE_PLAY_SCOPES"), "{}", scope.hint);
        assert!(
            !scope.hint.contains("Users and permissions"),
            "{}",
            scope.hint
        );

        let legacy = parse(
            403,
            r#"{"error":{"code":403,"message":"Please migrate to the new publishing API.","status":"PERMISSION_DENIED"}}"#,
            None,
        );
        assert!(
            legacy.hint.contains("monetization_onetimeproducts_list"),
            "{}",
            legacy.hint
        );
        assert!(
            !legacy.hint.contains("Users and permissions"),
            "{}",
            legacy.hint
        );
    }

    #[test]
    fn permission_and_api_errors_point_to_the_console_pages() {
        let api = parse(
            403,
            r#"{"error":{"code":403,"message":"Google Play Android Developer API has not been used in project 123 before or it is disabled. Enable it by visiting https://console.developers.google.com/apis/api/androidpublisher.googleapis.com/overview?project=123 then retry.","status":"PERMISSION_DENIED"}}"#,
            None,
        );
        assert!(api.hint.contains("Enable the API"), "{}", api.hint);
        assert_eq!(api.code, 403);
        assert_eq!(api.status_name, "PERMISSION_DENIED");

        let perm = parse(
            403,
            r#"{"error":{"code":403,"message":"The caller does not have permission","status":"PERMISSION_DENIED"}}"#,
            None,
        );
        assert!(perm.hint.contains("Users and permissions"));
        assert!(perm.retry == Retry::None);

        let project = parse(
            403,
            r#"{"error":{"code":403,"message":"Project 'x' not found or deleted.","status":"PERMISSION_DENIED"}}"#,
            None,
        );
        assert!(project.hint.contains("project was deleted"));
    }

    #[test]
    fn edit_conflicts_explain_the_follow_up_operation() {
        let lock = parse(
            409,
            r#"{"error":{"code":409,"message":"Only one edit session may be open per user, per package. Try again later.","status":"ABORTED"}}"#,
            None,
        );
        assert!(lock.hint.contains("edits_delete"), "{}", lock.hint);
        let stale = parse(
            404,
            r#"{"error":{"code":404,"message":"Edit not found: 123","status":"NOT_FOUND"}}"#,
            None,
        );
        assert!(stale.hint.contains("edits_insert"));
        let validate = parse(
            412,
            r#"{"error":{"code":412,"message":"Precondition check failed.","status":"FAILED_PRECONDITION"}}"#,
            None,
        );
        assert!(validate.hint.contains("edits_validate"));
        assert!(
            validate
                .tool_text("edits_commit")
                .starts_with("API Error: HTTP 412 FAILED_PRECONDITION")
        );
    }

    #[test]
    fn field_violations_and_v2_shapes_parse() {
        let invalid = parse(
            400,
            r#"{"error":{"code":400,"message":"Invalid JSON payload received.","status":"INVALID_ARGUMENT","details":[{"@type":"type.googleapis.com/google.rpc.BadRequest","fieldViolations":[{"field":"track","description":"Invalid track ID"},{"field":"releases[0].versionCodes","description":"Missing"}]}]}}"#,
            None,
        );
        assert_eq!(invalid.field_violations.len(), 2);
        assert!(
            invalid.hint.contains("track: Invalid track ID")
                && invalid.hint.contains("releases[0].versionCodes: Missing"),
            "{}",
            invalid.hint
        );
        assert_eq!(
            invalid.to_json("x")["error"]["meta"]["fieldViolations"][0]["field"],
            "track"
        );

        // v2-style body of the upload endpoints: error is a string, errors live under it.
        let v2 = parse(
            400,
            r#"{"error":{"errors":[{"domain":"androidpublisher","reason":"invalidApk","message":"APK specifies a version code that has already been used."}],"code":400,"message":"APK specifies a version code that has already been used."}}"#,
            None,
        );
        assert_eq!(v2.code, 400);
        assert_eq!(v2.reasons, vec!["invalidApk"]);
        assert!(v2.message.contains("version code"));

        let text = parse(
            502,
            "<html><body><h1>502 Bad Gateway</h1></body></html>",
            None,
        );
        assert_eq!(text.message, "502 Bad Gateway");
        assert_eq!(text.retry, Retry::Backoff);
        let plain = parse(401, "Unauthorized", None);
        assert!(plain.hint.contains("Access token rejected"));
    }

    #[test]
    fn quota_precedence_ignores_daily_in_backoff_rule() {
        let e = parse(
            403,
            r#"{"error":{"code":403,"message":"Quota exceeded for quota group 'subscriptions' and limit 'requests per minute'","status":"PERMISSION_DENIED","errors":[{"reason":"rateLimitExceeded"}]}}"#,
            Some("subscriptions"),
        );
        assert_eq!(e.retry, Retry::Backoff);
        assert!(e.hint.contains("subscriptions bucket"));
    }
}
