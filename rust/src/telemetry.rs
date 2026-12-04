//! telemetry.rs — in-memory ring buffer of call events for the Activity screen
//! (iOS) plus an optional append-only JSONL sink the macOS app reads.
//!
//! Every MCP request (and the Apple API request it triggers) is recorded as
//! one [`Event`]. Swift drains new events with `asc_take_events()` while the
//! Activity screen is visible and reads aggregates via `snapshot()`.
//! Authorization headers are never recorded; previews are capped.

use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RING_CAPACITY: usize = 1000;
const PREVIEW_BYTES: usize = 2048;
const RECENT_IN_SNAPSHOT: usize = 200;
/// The macOS sink is compacted to the last `SINK_KEEP_LINES` events once it
/// grows past `SINK_MAX_BYTES` (one line per event, ~2 KB with a preview).
const SINK_MAX_BYTES: u64 = 1_048_576;
const SINK_KEEP_LINES: usize = 300;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Who triggered the call.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// `client` (a paired MCP client), `you` (Try-it from the phone), `system`.
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

impl Source {
    pub fn system() -> Self {
        Self {
            kind: "system".into(),
            ..Default::default()
        }
    }
    pub fn you() -> Self {
        Self {
            kind: "you".into(),
            ..Default::default()
        }
    }
}

/// The Apple API request an operation resolved to (None for local tools).
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RequestInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// R-TEL-1: store provider (`appstore-connect` | `google-play`) and, for Google,
    /// the API id (`androidpublisher`, `reporting`, ...) the operation belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
    /// The package / app the call targets (`packageName`, app id); never a token or body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub query: Value,
    pub has_body: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResponseInfo {
    /// `success` | `error`
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    pub duration_ms: u64,
    pub bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple_error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple_error_detail: Option<String>,
    /// Google: canonical status of the error (`PERMISSION_DENIED`, `ABORTED`…).
    #[serde(rename = "googleErrorStatus", skip_serializing_if = "Option::is_none")]
    pub google_error_status: Option<String>,
    pub truncated: bool,
    /// Served from demo fixtures instead of Apple.
    pub demo: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub seq: u64,
    pub id: String,
    pub ts: u64,
    pub source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpc_id: Option<Value>,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    pub request: RequestInfo,
    pub response: ResponseInfo,
    pub preview: String,
    /// Protocol chatter (initialize / tools/list / ping): hidden by default in the UI.
    pub protocol: bool,
}

/// Aggregates for the Today screen.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total: u64,
    pub ok: u64,
    pub error: u64,
    pub api_calls: u64,
    pub avg_ms: u64,
    /// Buckets of `bucket_ms` width, oldest first, ending at the current bucket.
    pub buckets: Vec<u64>,
    pub bucket_ms: u64,
    pub since_ms: u64,
}

struct Inner {
    ring: VecDeque<Event>,
    seq: u64,
    drained_seq: u64,
    since_ms: u64,
}

pub struct Telemetry {
    inner: Mutex<Inner>,
    /// JSONL file every event is appended to (the ASC Hub Mac app's Activity view).
    sink: Option<PathBuf>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl Telemetry {
    pub fn new() -> Self {
        Self::with_sink(None)
    }

    /// Ring buffer that also appends every event as one JSON line to `path`.
    pub fn with_sink(path: Option<PathBuf>) -> Self {
        Self {
            inner: Mutex::new(Inner {
                ring: VecDeque::with_capacity(RING_CAPACITY),
                seq: 0,
                drained_seq: 0,
                since_ms: now_ms(),
            }),
            sink: path,
        }
    }

    /// Builder entry point: records one event and returns its id.
    pub fn record(&self, mut ev: EventBuilder) -> String {
        let seq = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.seq += 1;
            let seq = g.seq;
            ev.seq = seq;
            ev.ts = now_ms();
            let event = ev.into_event();
            if let Some(path) = &self.sink {
                Self::persist(path, &event);
            }
            g.ring.push_back(event);
            while g.ring.len() > RING_CAPACITY {
                g.ring.pop_front();
            }
            seq
        };
        format!("{seq:08x}")
    }

    /// Append one event as a JSON line; compact the file when it grows too large.
    /// Best effort: a read-only or missing directory must never fail a tool call.
    fn persist(path: &Path, event: &Event) {
        let line = match serde_json::to_string(event) {
            Ok(l) => l,
            Err(_) => return,
        };
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| writeln!(f, "{line}"));
        if written.is_err() {
            return;
        }
        if let Ok(meta) = std::fs::metadata(path)
            && meta.len() > SINK_MAX_BYTES
        {
            compact(path);
        }
    }

    /// Events recorded since the previous drain (Swift polls this).
    pub fn drain(&self) -> Vec<Event> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let out = g
            .ring
            .iter()
            .filter(|e| e.seq > g.drained_seq)
            .cloned()
            .collect();
        g.drained_seq = g.seq;
        out
    }

    /// The most recent `tools/call` event, without consuming the ring: the
    /// Reference "Try it" path returns it to Swift, and the Activity feed must
    /// still see it on its next `drain()`.
    pub fn latest_tool_call(&self) -> Option<Event> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.ring
            .iter()
            .rev()
            .find(|e| e.method == "tools/call")
            .cloned()
    }

    /// Stats for the Today screen plus the most recent events.
    pub fn snapshot(&self, bucket_ms: u64, bucket_count: usize) -> (Stats, Vec<Event>) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_ms();
        let mut stats = Stats {
            since_ms: g.since_ms,
            bucket_ms,
            buckets: vec![0; bucket_count],
            ..Default::default()
        };
        let total_dur = {
            let mut d = 0u64;
            for e in &g.ring {
                if e.protocol {
                    continue;
                }
                stats.total += 1;
                if e.response.status == "success" {
                    stats.ok += 1;
                } else {
                    stats.error += 1;
                }
                if e.request.operation_id.is_some() {
                    stats.api_calls += 1;
                }
                d += e.response.duration_ms;
                let age = now.saturating_sub(e.ts);
                let width = bucket_ms.max(1);
                if age < width * bucket_count as u64 {
                    let idx = bucket_count - 1 - (age / width) as usize;
                    stats.buckets[idx] += 1;
                }
            }
            d
        };
        stats.avg_ms = total_dur.checked_div(stats.total).unwrap_or(0);
        let recent: Vec<Event> = g
            .ring
            .iter()
            .rev()
            .take(RECENT_IN_SNAPSHOT)
            .cloned()
            .collect();
        (stats, recent)
    }

    /// Drop everything (used when the user clears the activity log).
    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.ring.clear();
        g.drained_seq = g.seq;
        g.since_ms = now_ms();
    }
}

/// Keep only the last `SINK_KEEP_LINES` lines of the sink (atomic replace).
fn compact(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() <= SINK_KEEP_LINES {
        return;
    }
    lines.drain(..lines.len() - SINK_KEEP_LINES);
    let mut out = String::new();
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    let tmp = path.with_extension("jsonl.tmp");
    if std::fs::write(&tmp, out).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Event under construction (keeps `record` call sites short).
pub struct EventBuilder {
    pub seq: u64,
    pub ts: u64,
    pub source: Source,
    pub rpc_id: Option<Value>,
    pub method: String,
    pub tool: Option<String>,
    pub request: RequestInfo,
    pub response: ResponseInfo,
    pub text: String,
    pub protocol: bool,
}

impl EventBuilder {
    pub fn protocol(
        source: Source,
        rpc_id: Option<Value>,
        method: &str,
        ok: bool,
        ms: u64,
    ) -> Self {
        Self {
            seq: 0,
            ts: 0,
            source,
            rpc_id,
            method: method.to_string(),
            tool: None,
            request: RequestInfo::default(),
            response: ResponseInfo {
                status: if ok { "success" } else { "error" }.into(),
                duration_ms: ms,
                ..Default::default()
            },
            text: String::new(),
            protocol: true,
        }
    }

    pub fn tool_call(
        source: Source,
        rpc_id: Option<Value>,
        tool: &str,
        request: RequestInfo,
        response: ResponseInfo,
        text: String,
    ) -> Self {
        Self {
            seq: 0,
            ts: 0,
            source,
            rpc_id,
            method: "tools/call".into(),
            tool: Some(tool.to_string()),
            request,
            response,
            text,
            protocol: false,
        }
    }

    pub fn system(message: &str) -> Self {
        Self {
            seq: 0,
            ts: 0,
            source: Source::system(),
            rpc_id: None,
            method: "system".into(),
            tool: None,
            request: RequestInfo::default(),
            response: ResponseInfo {
                status: "success".into(),
                message: Some(message.to_string()),
                ..Default::default()
            },
            text: String::new(),
            protocol: true,
        }
    }

    fn into_event(mut self) -> Event {
        let preview: String = {
            let mut chars = self.text.chars();
            let mut s: String = chars.by_ref().take(PREVIEW_BYTES).collect();
            if chars.next().is_some() {
                self.response.truncated = true;
                s.push_str("\n…");
            }
            s
        };
        Event {
            seq: self.seq,
            id: format!("{:08x}", self.seq),
            ts: self.ts,
            source: self.source,
            rpc_id: self.rpc_id,
            method: self.method,
            tool: self.tool,
            request: self.request,
            response: self.response,
            preview,
            protocol: self.protocol,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_returns_only_new_events_and_ring_is_bounded() {
        let t = Telemetry::new();
        assert!(t.drain().is_empty());
        for i in 0..(RING_CAPACITY as u64 + 10) {
            t.record(EventBuilder::system(&format!("e{i}")));
        }
        let first = t.drain();
        assert_eq!(first.len(), RING_CAPACITY);
        assert_eq!(first.last().unwrap().seq, RING_CAPACITY as u64 + 10);
        assert!(t.drain().is_empty(), "second drain has nothing new");
        t.record(EventBuilder::system("again"));
        assert_eq!(t.drain().len(), 1);
    }

    #[test]
    fn preview_is_capped_and_flagged() {
        let t = Telemetry::new();
        let mut ev = EventBuilder::tool_call(
            Source::you(),
            None,
            "call_api",
            RequestInfo::default(),
            ResponseInfo {
                status: "success".into(),
                ..Default::default()
            },
            "x".repeat(10_000),
        );
        ev.response.truncated = false;
        t.record(ev);
        let events = t.drain();
        assert!(events[0].preview.chars().count() <= PREVIEW_BYTES + 2);
        assert!(events[0].response.truncated);
    }

    #[test]
    fn snapshot_counts_only_tool_calls_and_builds_buckets() {
        let t = Telemetry::new();
        t.record(EventBuilder::protocol(
            Source::system(),
            None,
            "initialize",
            true,
            1,
        ));
        t.record(EventBuilder::tool_call(
            Source::you(),
            None,
            "call_api",
            RequestInfo {
                operation_id: Some("apps_getCollection".into()),
                ..Default::default()
            },
            ResponseInfo {
                status: "success".into(),
                duration_ms: 100,
                ..Default::default()
            },
            "{}".into(),
        ));
        t.record(EventBuilder::tool_call(
            Source::you(),
            None,
            "call_api",
            RequestInfo {
                operation_id: Some("apps_getInstance".into()),
                ..Default::default()
            },
            ResponseInfo {
                status: "error".into(),
                duration_ms: 300,
                ..Default::default()
            },
            "{}".into(),
        ));
        let (stats, recent) = t.snapshot(3_600_000, 24);
        assert_eq!(stats.total, 2);
        assert_eq!(stats.ok, 1);
        assert_eq!(stats.error, 1);
        assert_eq!(stats.api_calls, 2);
        assert_eq!(stats.avg_ms, 200);
        assert_eq!(stats.buckets.iter().sum::<u64>(), 2);
        assert_eq!(
            recent.len(),
            3,
            "snapshot includes protocol events for the list"
        );
    }

    #[test]
    fn sink_appends_one_json_line_per_event_and_compacts() {
        let dir = std::env::temp_dir().join(format!("asc-tel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("activity.jsonl");
        let t = Telemetry::with_sink(Some(path.clone()));
        t.record(EventBuilder::protocol(
            Source {
                kind: "client".into(),
                client: Some("claude-code".into()),
                ..Default::default()
            },
            None,
            "initialize",
            true,
            1,
        ));
        t.record(EventBuilder::tool_call(
            Source {
                kind: "client".into(),
                client: Some("codex".into()),
                ..Default::default()
            },
            Some(Value::String("rpc-1".into())),
            "call_api",
            RequestInfo {
                operation_id: Some("apps_getCollection".into()),
                http: Some("GET".into()),
                ..Default::default()
            },
            ResponseInfo {
                status: "success".into(),
                http_status: Some(200),
                duration_ms: 42,
                ..Default::default()
            },
            "{}".into(),
        ));
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(first["source"]["kind"], "client");
        assert_eq!(first["source"]["client"], "claude-code");
        assert_eq!(first["method"], "initialize");
        assert_eq!(first["protocol"], true);
        let second: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(second["source"]["client"], "codex");
        assert_eq!(second["tool"], "call_api");
        assert_eq!(second["request"]["operationId"], "apps_getCollection");
        assert_eq!(second["response"]["durationMs"], 42);
        assert_eq!(second["rpcId"], "rpc-1");

        // Over the size cap: the next record compacts to the last SINK_KEEP_LINES lines.
        std::fs::write(&path, format!("{}\n", "x".repeat(5000))).unwrap();
        t.record(EventBuilder::protocol(
            Source::system(),
            None,
            "ping",
            true,
            1,
        ));
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.len() <= SINK_KEEP_LINES);
        assert!(text.contains("\"ping\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
