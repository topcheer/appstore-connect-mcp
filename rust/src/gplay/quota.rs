//! gplay/quota.rs — client-side token buckets per published quota group
//! (design 6.6). Google bills per app per day and throttles per minute; the
//! server paces itself to stay under the per-minute limit of the bucket the
//! operation belongs to, and pauses a bucket after a 429 (`Retry-After`).

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;

/// Every bucket the catalog and the transport can ask for (design 7.2).
pub const KNOWN_BUCKETS: &[&str] = &[
    "publishing",
    "reporting",
    "read",
    "uploads",
    "subscriptions",
    "subscription_updates",
    "one_time_purchases",
    "orders",
    "voided_purchases",
    "external_transactions",
    "other",
];

/// Per-minute defaults of the published quota groups (per app): 1200 reads,
/// 10 Reporting queries, 60 everything else. Override with
/// `GOOGLE_PLAY_QUOTA_PER_MINUTE='{"publishing":120}'` or `GOOGLE_PLAY_QPM_<BUCKET>`.
pub fn default_per_minute(bucket: &str) -> u32 {
    match bucket {
        "read" => 1200,
        "reporting" => 10,
        _ => 60,
    }
}

struct Bucket {
    per_minute: u32,
    tokens: f64,
    updated: Instant,
    paused_until: Option<Instant>,
}

fn new_bucket(per_minute: u32) -> Bucket {
    Bucket {
        per_minute,
        tokens: per_minute as f64,
        updated: Instant::now(),
        paused_until: None,
    }
}

#[derive(Default)]
pub struct QuotaBuckets {
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl QuotaBuckets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn configure(&self, bucket: &str, per_minute: u32) {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let entry = buckets
            .entry(bucket.to_string())
            .or_insert_with(|| new_bucket(default_per_minute(bucket)));
        entry.per_minute = per_minute.max(1);
        // A bucket holds one minute of tokens; (re)configuring it starts full.
        entry.tokens = entry.per_minute as f64;
    }

    /// Environment overrides: `GOOGLE_PLAY_QUOTA_PER_MINUTE` (JSON object of
    /// bucket -> requests per minute) and `GOOGLE_PLAY_QPM_<BUCKET>` (one
    /// bucket, e.g. `GOOGLE_PLAY_QPM_REPORTING=20`). Bucket names are matched
    /// case-insensitively.
    pub fn configure_from_env(&self) {
        if let Ok(raw) = std::env::var("GOOGLE_PLAY_QUOTA_PER_MINUTE")
            && let Ok(map) = serde_json::from_str::<BTreeMap<String, u32>>(&raw)
        {
            for (bucket, per_minute) in map {
                self.configure(&bucket, per_minute);
            }
        }
        for (key, value) in std::env::vars() {
            if let Some(bucket) = key.strip_prefix("GOOGLE_PLAY_QPM_")
                && let Ok(per_minute) = value.trim().parse::<u32>()
                && per_minute > 0
                && let Some(bucket) = self.resolve_bucket_name(bucket)
            {
                self.configure(&bucket, per_minute);
            }
        }
    }

    /// Match an environment bucket name (`REPORTING`, `publishing`) against the
    /// known buckets; unknown names are ignored (they would never be used).
    fn resolve_bucket_name(&self, name: &str) -> Option<String> {
        let lower = name.to_ascii_lowercase();
        KNOWN_BUCKETS
            .iter()
            .find(|b| **b == lower)
            .map(|b| b.to_string())
    }

    /// Refill, then return (per_minute, tokens, paused_until).
    fn refill(&self, name: &str) -> (u32, f64, Option<Instant>) {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let b = buckets
            .entry(name.to_string())
            .or_insert_with(|| new_bucket(default_per_minute(name)));
        let now = Instant::now();
        let elapsed = now.duration_since(b.updated).as_secs_f64();
        if elapsed > 0.0 {
            b.tokens = (b.tokens + elapsed * b.per_minute as f64 / 60.0).min(b.per_minute as f64);
            b.updated = now;
        }
        (b.per_minute, b.tokens, b.paused_until)
    }

    fn take(&self, name: &str) {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = buckets.get_mut(name) {
            b.tokens -= 1.0;
            if b.paused_until.is_some_and(|u| u <= Instant::now()) {
                b.paused_until = None;
            }
        }
    }

    /// Wait until the bucket has a token and is not paused, then take one.
    pub async fn acquire(&self, bucket: Option<&str>) {
        let name = bucket.unwrap_or("other").to_string();
        loop {
            let (per_minute, tokens, paused_until) = self.refill(&name);
            if let Some(until) = paused_until {
                let wait = until.saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                    continue;
                }
            }
            if tokens >= 1.0 {
                self.take(&name);
                return;
            }
            // One token refills every 60/per_minute seconds.
            let per_token = Duration::from_millis((60_000 / per_minute.max(1)) as u64 + 5);
            tokio::time::sleep(per_token).await;
        }
    }

    /// After a 429: do not touch this bucket for `wait` (Retry-After or 30 s).
    pub fn pause(&self, bucket: Option<&str>, wait: Duration) {
        let name = bucket.unwrap_or("other").to_string();
        let default = default_per_minute(&name);
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let b = buckets.entry(name).or_insert_with(|| new_bucket(default));
        b.paused_until = Some(Instant::now() + wait);
        b.tokens = 0.0;
    }

    /// `bucket -> {perMinute, remaining, pausedMs}` for status output.
    pub fn snapshot(&self) -> BTreeMap<String, serde_json::Value> {
        let mut out = BTreeMap::new();
        for name in self.bucket_names() {
            let (per_minute, tokens, paused_until) = self.refill(&name);
            out.insert(
                name.clone(),
                serde_json::json!({
                    "perMinute": per_minute,
                    "remaining": tokens.floor() as u32,
                    "pausedMs": paused_until
                        .map(|u| u.saturating_duration_since(Instant::now()).as_millis() as u64)
                        .unwrap_or(0),
                }),
            );
        }
        out
    }

    fn bucket_names(&self) -> Vec<String> {
        self.buckets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn buckets_pace_themselves_and_honour_pauses() {
        let q = QuotaBuckets::new();
        q.configure("publishing", 6000); // 100 tokens/s, burst capacity 6000
        for _ in 0..3 {
            q.acquire(Some("publishing")).await;
        }
        assert_eq!(q.snapshot()["publishing"]["remaining"], 5997);
        q.pause(Some("publishing"), Duration::from_secs(2));
        assert!(q.snapshot()["publishing"]["pausedMs"].as_u64().unwrap() >= 1900);
        // acquire() waits out the pause (the paused clock jumps), then proceeds.
        let before = Instant::now();
        q.acquire(Some("publishing")).await;
        assert!(Instant::now() >= before + Duration::from_secs(2));
        assert_eq!(q.snapshot()["publishing"]["pausedMs"], 0);
        // Unknown buckets fall back to the conservative default.
        assert_eq!(default_per_minute("read"), 1200);
        assert_eq!(default_per_minute("something-else"), 60);
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_bucket_waits_for_one_token() {
        let q = QuotaBuckets::new();
        q.configure("read", 600); // 10 tokens/s -> 100 ms per token
        q.pause(Some("read"), Duration::from_millis(1));
        q.acquire(Some("read")).await;
        let before = Instant::now();
        q.acquire(Some("read")).await;
        q.acquire(Some("read")).await;
        assert!(
            Instant::now() >= before + Duration::from_millis(100),
            "second token must wait for a refill"
        );
    }
}
