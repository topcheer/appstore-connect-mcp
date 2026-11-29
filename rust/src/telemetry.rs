//! telemetry.rs — in-memory ring buffer of call events for the mobile app's
//! Activity screen.
//!
//! Every MCP request (and the Apple API request it triggers) is recorded as
//! one [`Event`]. Swift drains new events with `asc_take_events()` while the
//! Activity screen is visible and reads aggregates via `snapshot()`.
//! Authorization headers are never recorded; previews are capped.

use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RING_CAPACITY: usize = 1000;
const PREVIEW_BYTES: usize = 2048;
const RECENT_IN_SNAPSHOT: usize = 200;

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
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl Telemetry {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                ring: VecDeque::with_capacity(RING_CAPACITY),
                seq: 0,
                drained_seq: 0,
                since_ms: now_ms(),
            }),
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
            g.ring.push_back(ev.into_event());
            while g.ring.len() > RING_CAPACITY {
                g.ring.pop_front();
            }
            seq
        };
        format!("{seq:08x}")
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
}
