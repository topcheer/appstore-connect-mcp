//! msstore/error.rs - normalise Microsoft Store submission API failures.
//!
//! The API answers with plain JSON, usually `{ "code": "...", "message": "..." }`
//! (sometimes nested under `error`, sometimes only a text body). Codes follow
//! `InvalidParameterValue`/`InvalidOperation`/`InvalidState`/`ResourceNotFound`/
//! `ServiceError`, and HTTP 409 marks a state problem (pending submission exists,
//! API-created submission edited in Partner Center, unsupported feature).

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct MsError {
    pub status: u16,
    /// `code` from the body, else the HTTP reason; `ERROR` when unknown.
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Retried by the server with backoff (429 / 5xx / transport).
    pub retryable: bool,
}

impl MsError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            source: None,
            retryable: status == 429 || status >= 500,
        }
    }

    pub fn transport(message: String) -> Self {
        Self {
            status: 0,
            code: "TRANSPORT".into(),
            message,
            source: None,
            retryable: true,
        }
    }

    /// One-line text for the MCP tool result.
    pub fn tool_text(&self, operation: &str) -> String {
        let hint = hint_for_operation(operation, self.status, &self.code, &self.message);
        let mut s = format!(
            "{} failed: HTTP {} {} - {}",
            operation,
            self.status_text(),
            self.code,
            self.message
        );
        if let Some(src) = &self.source
            && !src.is_empty()
        {
            s.push_str(&format!(" ({src})"));
        }
        if !hint.is_empty() {
            s.push_str(&format!(". Hint: {hint}"));
        }
        s
    }

    fn status_text(&self) -> String {
        if self.status == 0 {
            "-".into()
        } else {
            self.status.to_string()
        }
    }

    pub fn to_json(&self, operation: &str) -> Value {
        serde_json::json!({
            "error": {
                "operation": operation,
                "httpStatus": self.status,
                "code": self.code,
                "message": self.message,
                "hint": hint_for_operation(operation, self.status, &self.code, &self.message),
                "retryable": self.retryable,
            }
        })
    }
}

/// Parse an error reply.
pub fn parse(status: u16, body: &str) -> MsError {
    let trimmed = body.trim();
    let json: Option<Value> = serde_json::from_str(trimmed).ok();
    let root = json
        .as_ref()
        .and_then(|v| v.get("error").filter(|e| e.is_object()).or(Some(v)));
    let code = root
        .and_then(|v| v.get("code"))
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .unwrap_or_default();
    let message = root
        .and_then(|v| {
            v.get("message")
                .or_else(|| v.get("error_description"))
                .or_else(|| v.get("detail"))
        })
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if trimmed.is_empty() {
                String::new()
            } else {
                crate::mcp::truncate_chars(trimmed, 400)
            }
        });
    MsError {
        status,
        code: if code.is_empty() {
            default_code(status).into()
        } else {
            code
        },
        message,
        source: None,
        retryable: status == 429 || status >= 500,
    }
}

fn default_code(status: u16) -> &'static str {
    match status {
        400 => "INVALID_REQUEST",
        401 => "UNAUTHORIZED",
        403 => "FORBIDDEN",
        404 => "RESOURCE_NOT_FOUND",
        409 => "INVALID_STATE",
        429 => "TOO_MANY_REQUESTS",
        s if s >= 500 => "SERVICE_ERROR",
        _ => "ERROR",
    }
}

/// `hint_for`, for the operations whose failure means something else than the
/// status alone says.
fn hint_for_operation(operation: &str, status: u16, code: &str, message: &str) -> String {
    if operation == "applications_submissions_pricetiers" && status == 404 {
        return "not a wrong id: the Store submission API has no route for priceTiers in production yet (measured 2026-12-11: every submission answers 404, even before authentication, while the submission itself is readable). Use the documented legacy ids instead: Free, Tier2-Tier96, or Tier1012-Tier1424 with the advanced pricing model.".into();
    }
    hint_for(status, code, message)
}

/// Domain advice for the frequent failures (the API's own messages are terse).
pub fn hint_for(status: u16, code: &str, message: &str) -> String {
    let m = message.to_lowercase();
    match (status, code) {
        (401, _) => "the Azure AD token expired or is for the wrong resource: the server re-mints it once; if it persists, check the client id/secret (Partner Center > User management > the Azure AD application and its key).".into(),
        (403, _) => "the Azure AD application lacks access: in Partner Center > User management make sure the application is associated with this account with the Store submission API and the right permissions (Manager for submissions).".into(),
        (404, _) => "no such app/add-on/flight/submission under this account - list the ids first (applications_list, inappproducts_list, applications_listflights) and check pendingApplicationSubmission/pendingInAppProductSubmission ids.".into(),
        (409, _) if m.contains("pending") || m.contains("already") => "a pending submission already exists: use its id (pendingApplicationSubmission / pendingInAppProductSubmission / pendingFlightSubmission on the parent) or delete it first; do not create a second one.".into(),
        (409, _) if m.contains("partner center") => "this submission was created in the API and then edited in Partner Center (or the other way round): such a submission can no longer be changed or committed through the API - delete it and create a new one.".into(),
        (409, _) if m.contains("mandatory") || m.contains("consumable") => "apps with mandatory updates or Store-managed consumable add-ons cannot be managed through this API (409 by design) - use Partner Center for them.".into(),
        (409, _) => "the resource is not in a state that allows this (e.g. commit before update, update after commit, pending submission exists). Re-read the parent resource and act on the pending/last-published submission ids.".into(),
        (_, c) if c == "InvalidParameterValue" || c == "INVALID_REQUEST" => "a body field is wrong: send the whole object returned by create/get with your changes (read-only fields are ignored), and call get_tool_details for the exact body shape before PUT/POST.".into(),
        (_, c) if c == "MissingFiles" || c == "InvalidArchive" => "the ZIP must contain every file named in the submission (applicationPackages[].fileName, listing images, trailers) at its root, with matching names; re-upload to fileUploadUrl, then PUT the submission and commit again.".into(),
        (_, "PackageValidationFailed") => "a package failed validation; read statusDetails.errors for the per-package code and fix the package (identity/version/architecture must match the app and the previous submission).".into(),
        (_, c) if c == "ServiceError" || c == "TOO_MANY_REQUESTS" => "transient: the server retries with backoff; wait before retrying by hand.".into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_and_nested_bodies() {
        let e = parse(
            409,
            r#"{"code":"InvalidState","message":"A pending submission already exists for this application"}"#,
        );
        assert_eq!(e.code, "InvalidState");
        assert_eq!(e.status, 409);
        assert!(!e.retryable);
        assert!(
            e.tool_text("applications_submissions_create")
                .contains("Hint: a pending submission already exists")
        );
        let nested = parse(
            400,
            r#"{"error":{"code":"InvalidParameterValue","message":"bad priceId"}}"#,
        );
        assert_eq!(nested.code, "InvalidParameterValue");
        let text = parse(503, "<html>busy</html>");
        assert_eq!(text.code, "SERVICE_ERROR");
        assert!(text.retryable && text.message.contains("busy"));
        let empty = parse(404, "");
        assert_eq!(empty.code, "RESOURCE_NOT_FOUND");
    }

    #[test]
    fn hints_cover_the_common_states() {
        assert!(
            hint_for(409, "InvalidOperation", "edited in Partner Center").contains("delete it")
        );
        assert!(hint_for(409, "InvalidOperation", "mandatory update").contains("Partner Center"));
        assert!(hint_for(400, "InvalidParameterValue", "x").contains("get_tool_details"));
        assert!(hint_for(401, "UNAUTHORIZED", "").contains("re-mints"));
        // a documented operation without a route in production must not read as a wrong id
        assert!(
            hint_for_operation(
                "applications_submissions_pricetiers",
                404,
                "ResourceNotFound",
                "Resource not found"
            )
            .contains("no route for priceTiers")
        );
        assert!(
            hint_for_operation(
                "applications_get",
                404,
                "ResourceNotFound",
                "Resource not found"
            )
            .contains("no such app")
        );
        assert!(hint_for(418, "Other", "nothing").is_empty());
    }

    #[test]
    fn json_shape_is_stable() {
        let v = parse(429, "{\"code\":\"TooManyRequests\"}").to_json("applications_list");
        assert_eq!(v["error"]["httpStatus"], 429);
        assert_eq!(v["error"]["retryable"], true);
        assert!(v["error"]["hint"].is_string());
    }
}
