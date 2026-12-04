//! gplay/uploads.rs — media uploads (design 6.4, R-UP-1..R-UP-6).
//!
//! Every catalogued upload takes `_file` (a path under an allowed root) plus
//! optional `_contentType`, `_uploadType` (`media` | `multipart` | `resumable`)
//! and `_body` (metadata). Default mode: `media` for small files without
//! metadata, `resumable` otherwise (apks/bundles, or images with metadata) -
//! resumable sessions are recorded so a failed transfer can be repeated.

use super::error::{GoogleError, parse as parse_error};
use crate::data::ToolDef;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Media,
    Multipart,
    Resumable,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub mode: Mode,
    pub content_type: String,
    pub file: PathBuf,
    pub size: u64,
    pub metadata: Option<Value>,
    /// The file was materialised from `_contentBase64` and is removed after the upload.
    pub temp: bool,
}

/// Files passed inline as `_contentBase64` may be at most this big.
pub const INLINE_UPLOAD_LIMIT: u64 = 20 * 1024 * 1024;

/// Files up to this size may go through the simple `media` protocol.
pub const SIMPLE_UPLOAD_LIMIT: u64 = 8 * 1024 * 1024;

/// Default roots a `_file` may live under: the working directory, ~/Downloads
/// and ~/Desktop. `GPLAY_UPLOAD_ROOTS` (R-EDIT-4, colon/os-separated paths; the
/// `GOOGLE_PLAY_UPLOAD_ROOTS` spelling is accepted too) replaces them.
pub fn default_roots() -> Vec<PathBuf> {
    if let Some(raw) = std::env::var_os("GPLAY_UPLOAD_ROOTS")
        .or_else(|| std::env::var_os("GOOGLE_PLAY_UPLOAD_ROOTS"))
    {
        let roots: Vec<PathBuf> = std::env::split_paths(&raw).collect();
        if !roots.is_empty() {
            return roots;
        }
    }
    let mut roots = vec![];
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join("Downloads"));
        roots.push(home.join("Desktop"));
    }
    roots
}

pub fn infer_content_type(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "apk" => "application/vnd.android.package-archive",
        "aab" => "application/octet-stream",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "txt" | "map" | "pro" => "text/plain",
        "zip" => "application/zip",
        "pdf" => "application/pdf",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// Resolve `_file` (or inline `_contentBase64`) against the allowed roots and
/// choose the protocol.
pub fn plan(
    tool: &ToolDef,
    file_arg: Option<&str>,
    content_base64: Option<&str>,
    content_type: Option<&str>,
    upload_type: Option<&str>,
    metadata: Option<Value>,
    roots: &[PathBuf],
) -> Result<Plan, String> {
    let (file, temp) = match (
        file_arg.map(str::trim).filter(|f| !f.is_empty()),
        content_base64.map(str::trim).filter(|c| !c.is_empty()),
    ) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "{} takes either `_file` or `_contentBase64`, not both.",
                tool.name
            ));
        }
        (Some(file_arg), None) => {
            let expanded = if let Some(rest) = file_arg.strip_prefix("~/") {
                PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest)
            } else {
                PathBuf::from(file_arg)
            };
            let file = expanded
                .canonicalize()
                .map_err(|e| format!("cannot read `_file` {}: {e}", expanded.display()))?;
            if !file.is_file() {
                return Err(format!("`_file` {} is not a regular file", file.display()));
            }
            let roots: Vec<PathBuf> = roots.iter().filter_map(|r| r.canonicalize().ok()).collect();
            if !roots.iter().any(|root| file.starts_with(root)) {
                return Err(format!(
                    "PATH_NOT_ALLOWED: `_file` {} is outside the allowed upload roots ({}). Move the file under one of them, extend GPLAY_UPLOAD_ROOTS, or pass `_contentBase64` for files up to 20 MiB.",
                    file.display(),
                    roots
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            (file, false)
        }
        (None, Some(content)) => {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(content)
                .map_err(|e| format!("`_contentBase64` is not valid base64: {e}"))?;
            if bytes.is_empty() {
                return Err("`_contentBase64` is empty".into());
            }
            if bytes.len() as u64 > INLINE_UPLOAD_LIMIT {
                return Err(format!(
                    "`_contentBase64` is {} bytes; inline uploads are limited to {} bytes. Write the file to disk and pass `_file` instead.",
                    bytes.len(),
                    INLINE_UPLOAD_LIMIT
                ));
            }
            let file = std::env::temp_dir().join(format!(
                "play-mcp-upload-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            std::fs::write(&file, &bytes).map_err(|e| {
                format!("cannot write the inline upload to {}: {e}", file.display())
            })?;
            (file, true)
        }
        (None, None) => {
            return Err(format!(
                "{} is an upload: pass `_file` with the path of the file to send (must be under an allowed root: {}), or `_contentBase64` (<= 20 MiB), optionally `_contentType`, `_uploadType` and `_body` (metadata).",
                tool.name,
                roots
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    };
    let size = std::fs::metadata(&file)
        .map(|m| m.len())
        .map_err(|e| format!("cannot stat {}: {e}", file.display()))?;
    if let Some(spec) = tool.upload.as_ref()
        && let Some(max) = spec.get("maxSize").and_then(Value::as_u64)
        && size > max
    {
        return Err(format!(
            "{} is {} bytes; Google accepts at most {} bytes for this upload ({}).",
            file.display(),
            size,
            max,
            tool.name
        ));
    }
    if let Some(spec) = tool.upload.as_ref()
        && let Some(types) = spec.get("mediaTypes").and_then(Value::as_array)
        && !types.is_empty()
        && let Some(ct) = content_type
    {
        let base = ct.split(';').next().unwrap_or(ct).trim().to_string();
        let ok = types.iter().filter_map(|t| t.as_str()).any(|t| {
            t.eq_ignore_ascii_case(&base)
                || (t.ends_with("/*")
                    && base.rsplit('/').nth(1).map(|b| format!("{b}/*")).as_deref() == Some(t))
        });
        if !ok {
            return Err(format!(
                "_contentType {ct:?} is not accepted by {} (expected one of {}).",
                tool.name,
                types
                    .iter()
                    .filter_map(|t| t.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    let content_type = content_type
        .map(str::to_string)
        .unwrap_or_else(|| infer_content_type(&file));
    let mode = match upload_type.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("media") | Some("simple") => Mode::Media,
        Some("multipart") => Mode::Multipart,
        Some("resumable") => Mode::Resumable,
        Some(other) => {
            return Err(format!(
                "invalid _uploadType {other:?}: expected media, multipart or resumable"
            ));
        }
        None => {
            if metadata.is_some() {
                Mode::Resumable
            } else if size <= SIMPLE_UPLOAD_LIMIT {
                Mode::Media
            } else {
                Mode::Resumable
            }
        }
    };
    if mode == Mode::Media && metadata.is_some() {
        return Err("the simple media protocol cannot carry metadata: use _uploadType=resumable (default when _body is given) or multipart".into());
    }
    Ok(Plan {
        mode,
        content_type,
        file,
        size,
        metadata,
        temp,
    })
}

/// `multipart/related` body: a JSON part then the raw bytes.
pub fn multipart_body(
    boundary: &str,
    metadata: &Value,
    content_type: &str,
    bytes: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 512);
    let meta = serde_json::to_vec(metadata).unwrap_or_else(|_| b"{}".to_vec());
    out.extend_from_slice(
        format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes(),
    );
    out.extend_from_slice(&meta);
    out.extend_from_slice(
        format!("\r\n--{boundary}\r\nContent-Type: {content_type}\r\n\r\n").as_bytes(),
    );
    out.extend_from_slice(bytes);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

pub struct Outcome {
    pub status: u16,
    pub json: Value,
    pub bytes: usize,
}

/// Run one upload attempt. On failure the resumable session URL (if one was
/// started) is returned next to the error so the caller can expose it.
#[allow(clippy::result_large_err)] // the resume session URI rides along a failed upload
pub async fn run(
    plan: &Plan,
    url: &str,
    query: &str,
    token: &str,
    resume_session: Option<&str>,
) -> Result<Outcome, (GoogleError, Option<String>)> {
    // Uploads have no client timeout; Google's own limits apply.
    let http = reqwest::Client::builder()
        .build()
        .map_err(|e| (GoogleError::transport(e.to_string()), None))?;
    let join = |q: &str| {
        if q.is_empty() {
            String::new()
        } else {
            format!("{q}&")
        }
    };
    match plan.mode {
        Mode::Media => {
            let body = open_body(&plan.file)
                .await
                .map_err(|e| (GoogleError::transport(e), None))?;
            let request = http
                .post(format!("{url}?{}uploadType=media", join(query)))
                .bearer_auth(token)
                .header(reqwest::header::CONTENT_TYPE, plan.content_type.clone())
                .header(reqwest::header::CONTENT_LENGTH, plan.size)
                .body(body);
            let response = request
                .send()
                .await
                .map_err(|e| (GoogleError::transport(e.to_string()), None))?;
            finish(response).await
        }
        Mode::Multipart => {
            let bytes = std::fs::read(&plan.file).map_err(|e| {
                (
                    GoogleError::transport(format!("cannot read {}: {e}", plan.file.display())),
                    None,
                )
            })?;
            let boundary = format!(
                "play-mcp-{:016x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            );
            let body = multipart_body(
                &boundary,
                plan.metadata
                    .as_ref()
                    .unwrap_or(&Value::Object(Default::default())),
                &plan.content_type,
                &bytes,
            );
            let response = http
                .post(format!("{url}?{}uploadType=multipart", join(query)))
                .bearer_auth(token)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    format!("multipart/related; boundary={boundary}"),
                )
                .header(reqwest::header::CONTENT_LENGTH, body.len() as u64)
                .body(body)
                .send()
                .await
                .map_err(|e| (GoogleError::transport(e.to_string()), None))?;
            finish(response).await
        }
        Mode::Resumable => {
            let session = match resume_session.filter(|s| !s.trim().is_empty()) {
                Some(s) => s.to_string(),
                None => {
                    let meta = plan
                        .metadata
                        .clone()
                        .unwrap_or_else(|| Value::Object(Default::default()));
                    let response = http
                        .post(format!("{url}?{}uploadType=resumable", join(query)))
                        .bearer_auth(token)
                        .header("X-Upload-Content-Type", plan.content_type.clone())
                        .header("X-Upload-Content-Length", plan.size)
                        .header(
                            reqwest::header::CONTENT_TYPE,
                            "application/json; charset=UTF-8",
                        )
                        .json(&meta)
                        .send()
                        .await
                        .map_err(|e| (GoogleError::transport(e.to_string()), None))?;
                    let status = response.status().as_u16();
                    let location = response
                        .headers()
                        .get(reqwest::header::LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    if !(200..300).contains(&status) || location.is_none() {
                        let body = response.text().await.unwrap_or_default();
                        return Err((parse_error(status, &body, None), None));
                    }
                    location.unwrap_or_default()
                }
            };
            let body = open_body(&plan.file)
                .await
                .map_err(|e| (GoogleError::transport(e), Some(session.clone())))?;
            let response = http
                .put(&session)
                .bearer_auth(token)
                .header(reqwest::header::CONTENT_TYPE, plan.content_type.clone())
                .header(reqwest::header::CONTENT_LENGTH, plan.size)
                .body(body)
                .send()
                .await
                .map_err(|e| (GoogleError::transport(e.to_string()), Some(session.clone())))?;
            finish(response)
                .await
                .map_err(|(e, _)| (e, Some(session.clone())))
        }
    }
}

async fn open_body(file: &Path) -> Result<reqwest::Body, String> {
    let f = tokio::fs::File::open(file)
        .await
        .map_err(|e| format!("cannot open {}: {e}", file.display()))?;
    Ok(reqwest::Body::from(f))
}

#[allow(clippy::result_large_err)]
async fn finish(response: reqwest::Response) -> Result<Outcome, (GoogleError, Option<String>)> {
    let status = response.status().as_u16();
    let bytes = response.content_length().unwrap_or(0) as usize;
    let body = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err((parse_error(status, &body, None), None));
    }
    let json = if body.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(&body).unwrap_or(Value::String(body))
    };
    Ok(Outcome {
        status,
        json,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str) -> ToolDef {
        crate::data::gplay_tools()
            .tools
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
    }

    fn temp_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn plan_validates_roots_size_type_and_picks_the_protocol() {
        let dir = std::env::temp_dir().join(format!("gplay-up-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let apk = temp_file(&dir, "app.apk", b"PK\x03\x04abc");
        let png = temp_file(&dir, "icon.png", b"\x89PNG");
        let roots = vec![dir.clone()];
        let bundles = tool("edits_bundles_upload");
        let images = tool("edits_images_upload");

        let p = plan(
            &bundles,
            Some(apk.to_str().unwrap()),
            None,
            None,
            None,
            None,
            &roots,
        )
        .unwrap();
        assert_eq!(
            p.mode,
            Mode::Media,
            "small file without metadata goes media"
        );
        assert_eq!(p.content_type, "application/vnd.android.package-archive");
        assert_eq!(p.size, 7);

        let p = plan(
            &bundles,
            Some(apk.to_str().unwrap()),
            None,
            None,
            Some("resumable"),
            None,
            &roots,
        )
        .unwrap();
        assert_eq!(p.mode, Mode::Resumable);
        let p = plan(
            &bundles,
            Some(apk.to_str().unwrap()),
            None,
            None,
            None,
            Some(json!({"deviceTierConfigId": "LATEST"})),
            &roots,
        )
        .unwrap();
        assert_eq!(p.mode, Mode::Resumable, "metadata forces a session");

        let p = plan(
            &images,
            Some(png.to_str().unwrap()),
            None,
            None,
            Some("multipart"),
            Some(json!({"imageType": "phoneScreenshots"})),
            &roots,
        )
        .unwrap();
        assert_eq!(p.mode, Mode::Multipart);
        assert_eq!(p.content_type, "image/png");

        let err = plan(&bundles, None, None, None, None, None, &roots).unwrap_err();
        assert!(err.contains("_file"), "{err}");
        let err = plan(&bundles, Some("/etc/hosts"), None, None, None, None, &roots).unwrap_err();
        assert!(err.contains("outside the allowed upload roots"), "{err}");
        let err = plan(
            &bundles,
            Some(apk.to_str().unwrap()),
            None,
            Some("text/html"),
            None,
            None,
            &roots,
        )
        .unwrap_err();
        assert!(err.contains("_contentType"), "{err}");
        let err = plan(
            &bundles,
            Some(apk.to_str().unwrap()),
            None,
            None,
            Some("chunked"),
            None,
            &roots,
        )
        .unwrap_err();
        assert!(err.contains("_uploadType"), "{err}");
        let err = plan(
            &bundles,
            Some(apk.to_str().unwrap()),
            None,
            None,
            Some("media"),
            Some(json!({})),
            &roots,
        )
        .unwrap_err();
        assert!(err.contains("cannot carry metadata"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multipart_body_has_both_parts() {
        let body = multipart_body("B", &json!({"a": 1}), "image/png", b"\x89PNG");
        let text = String::from_utf8_lossy(&body).to_string();
        assert!(text.starts_with("--B\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{\"a\":1}\r\n--B\r\nContent-Type: image/png\r\n\r\n"));
        assert!(text.ends_with("\r\n--B--\r\n"));
    }

    #[test]
    fn content_types_come_from_the_extension() {
        assert_eq!(
            infer_content_type(Path::new("/x/a.apk")),
            "application/vnd.android.package-archive"
        );
        assert_eq!(infer_content_type(Path::new("/x/Icon.PNG")), "image/png");
        assert_eq!(
            infer_content_type(Path::new("/x/mapping.txt")),
            "text/plain"
        );
        assert_eq!(
            infer_content_type(Path::new("/x/blob")),
            "application/octet-stream"
        );
    }
}
