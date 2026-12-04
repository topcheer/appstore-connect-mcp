//! gplay/paths.rs — rendering Google REST paths and query strings.
//!
//! Google templates carry two flavours of placeholders:
//!   `{packageName}`            strict: the value is percent-encoded as one segment
//!   `{name=apps/*}` `{+parent}` loose: the value may itself contain `/`
//!                               (resource names such as `apps/com.app/crashRateMetricSet`)
//! Query arrays (`tracks`, `regions`) are repeated keys, never comma-joined.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Percent-encode one path segment (RFC 3986 unreserved characters stay).
pub fn encode_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// Like [`encode_segment`] but keeps `/` so resource names stay readable.
pub fn encode_loose(value: &str) -> String {
    value
        .split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Substitute every `{...}` placeholder in a template. Unknown names are left
/// untouched (the caller validates them beforehand).
pub fn render_path(template: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let Some(end_rel) = rest[start..].find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &rest[start + 1..start + end_rel];
        rest = &rest[start + end_rel + 1..];
        let loose = token.contains('=') || token.contains('+');
        let name = token
            .trim_matches(|c| c == '+' || c == '=')
            .split('=')
            .next()
            .unwrap_or(token);
        let name = name.trim_matches('+');
        out.push_str(&match params.get(name) {
            Some(v) if loose => encode_loose(v),
            Some(v) => encode_segment(v),
            None => format!("{{{token}}}"),
        });
    }
    out.push_str(rest);
    out
}

/// Query string (without `?`) for Google's conventions: arrays repeat the
/// key, nested objects are flattened as `key[sub]=v`, `null` is skipped.
pub fn render_query(params: &BTreeMap<String, serde_json::Value>) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut push = |key: &str, v: &serde_json::Value| {
        let s = match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Null => return,
            other => other.to_string(),
        };
        pairs.push((encode_segment(key), encode_segment(&s)));
    };
    for (k, v) in params {
        match v {
            serde_json::Value::Array(items) => {
                for item in items {
                    push(k, item);
                }
            }
            serde_json::Value::Object(map) => {
                for (sub, sv) in map {
                    push(&format!("{k}[{sub}]"), sv);
                }
            }
            other => push(k, other),
        }
    }
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// Absolute URL for an operation: `{base}/{path}` (upload endpoints use
/// `{base}/upload/{path}`).
pub fn url(base: &str, path: &str, upload: bool) -> String {
    let base = base.trim_end_matches('/');
    let path = path.trim_start_matches('/');
    if upload {
        format!("{base}/upload/{path}")
    } else {
        format!("{base}/{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn strict_placeholders_encode_one_segment() {
        let p = params(&[("packageName", "com.example.app"), ("editId", "12 34")]);
        assert_eq!(
            render_path(
                "androidpublisher/v3/applications/{packageName}/edits/{editId}",
                &p
            ),
            "androidpublisher/v3/applications/com.example.app/edits/12%2034"
        );
        assert_eq!(encode_segment("a/b c?d"), "a%2Fb%20c%3Fd");
        assert_eq!(encode_segment("~._-"), "~._-");
    }

    #[test]
    fn loose_placeholders_keep_slashes() {
        let p = params(&[("name", "apps/com.example/crashRateMetricSet")]);
        assert_eq!(
            render_path("/v1beta1/{name=apps/*}:query", &p),
            "/v1beta1/apps/com.example/crashRateMetricSet:query"
        );
        let p = params(&[("parent", "apps/com.example")]);
        assert_eq!(
            render_path("/v1beta1/{+parent}/anomalies", &p),
            "/v1beta1/apps/com.example/anomalies"
        );
        let p = params(&[("resourceId", "a/b")]);
        assert_eq!(render_path("/v1/{resourceId+}:get", &p), "/v1/a/b:get");
    }

    #[test]
    fn missing_placeholders_are_left_in_place() {
        let p = params(&[]);
        let rendered = render_path("/v1beta1/{name=apps/*}:query", &p);
        assert_eq!(rendered, "/v1beta1/{name=apps/*}:query");
        assert!(render_path("/v1beta1/apps:search", &p).ends_with("apps:search"));
    }

    #[test]
    fn query_arrays_repeat_and_objects_flatten() {
        let mut q = BTreeMap::new();
        q.insert("tracks".to_string(), json!(["production", "internal"]));
        q.insert("pageSize".to_string(), json!(50));
        q.insert("uploadType".to_string(), json!("media"));
        q.insert("skip".to_string(), serde_json::Value::Null);
        assert_eq!(
            render_query(&q),
            "pageSize=50&tracks=production&tracks=internal&uploadType=media"
        );
        let mut o = BTreeMap::new();
        o.insert("filter".to_string(), json!({"a": "b c"}));
        assert_eq!(render_query(&o), "filter%5Ba%5D=b%20c");
    }

    #[test]
    fn urls_join_base_path_and_upload_prefix() {
        assert_eq!(
            url(
                "https://androidpublisher.googleapis.com/",
                "androidpublisher/v3/applications/x/edits",
                false
            ),
            "https://androidpublisher.googleapis.com/androidpublisher/v3/applications/x/edits"
        );
        assert_eq!(
            url(
                "https://androidpublisher.googleapis.com",
                "/androidpublisher/v3/applications/x/edits/bundles",
                true
            ),
            "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/x/edits/bundles"
        );
        assert_eq!(
            url(
                "https://playdeveloperreporting.googleapis.com",
                "/v1beta1/apps:search",
                false
            ),
            "https://playdeveloperreporting.googleapis.com/v1beta1/apps:search"
        );
    }
}
