//! Read-only ClickHouse actuals reader for `works.close`.
//!
//! When `actuals` is configured on the server, closing a work queries the configured request-log
//! table over a bounded `[opened_at - 60s, closed_at + 60s]` window for HTTP 200 rows matching the
//! work's IDs (`forca_handoff`). Matched rows are merged into contiguous active intervals (gap <=
//! 5 minutes) and summed into conserved token totals (`attributionMethod = "direct"`).
//!
//! - Zero matched rows returns `Ok(None)` so the close record omits actuals ("unknown"), never 0.
//! - Any network, authentication, or query error returns `Err(...)`; callers fail open so closing
//!   a work is never blocked by telemetry unavailability.

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;

use crate::config::ActualsConfig;

/// Maximum gap between two consecutive request intervals that still counts as continuous active
/// work (5 minutes, matching `05-chain-actuals-notes.md`).
const ACTIVE_GAP_MS: u64 = 5 * 60 * 1_000;

/// Boundary padding applied before `opened_at` and after `closed_at` when querying the request log.
const WINDOW_PAD_SECS: i64 = 60;

/// Maximum HTTP response size read from ClickHouse (8 MiB).
const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;

/// Measured duration and token actuals derived from direct gateway request logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComputedActuals {
    pub actual_active_min: u32,
    pub actual_wait_min: u32,
    pub tokens_in: u64,
    pub tokens_total: u64,
    pub attribution_method: &'static str,
}

/// Read-only ClickHouse HTTP client for measuring closed-work actuals.
#[derive(Debug, Clone)]
pub struct ActualsReader {
    config: ActualsConfig,
}

impl ActualsReader {
    /// Create a reader bound to `config`.
    pub fn new(config: ActualsConfig) -> ActualsReader {
        ActualsReader { config }
    }

    /// Query ClickHouse for direct request logs matching any of `handoff_ids` within
    /// `[opened_at - 60s, closed_at + 60s]`.
    ///
    /// Returns `Ok(None)` when no valid handoff IDs are supplied or no HTTP 200 rows match.
    ///
    /// # Errors
    /// Returns an error string when the password file cannot be read, the HTTP request fails,
    /// ClickHouse returns a non-2xx status, or a response line fails to parse.
    pub fn measure(
        &self,
        handoff_ids: &[String],
        opened_at: DateTime<Utc>,
        closed_at: DateTime<Utc>,
    ) -> Result<Option<ComputedActuals>, String> {
        let ids = clean_handoff_ids(handoff_ids);
        if ids.is_empty() {
            return Ok(None);
        }
        let password = std::fs::read_to_string(&self.config.password_file)
            .map_err(|e| format!("cannot read actuals password file: {e}"))?;
        let password = password.trim_end_matches(['\r', '\n']);

        let query = build_query(&self.config.table, &ids, opened_at, closed_at);
        let endpoint = format!(
            "{}/?max_execution_time=20&readonly=2",
            self.config.clickhouse_url
        );
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(self.config.timeout_ms)))
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent(concat!("canon-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();

        let mut response = agent
            .post(&endpoint)
            .header("X-ClickHouse-User", &self.config.username)
            .header("X-ClickHouse-Key", password)
            .header("Content-Type", "text/plain; charset=utf-8")
            .send(query)
            .map_err(|e| format!("clickhouse request failed: {e}"))?;

        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|e| format!("clickhouse response read failed: {e}"))?;
        if !(200..=299).contains(&status) {
            let excerpt: String = body.chars().take(200).collect();
            return Err(format!("clickhouse returned HTTP {status}: {excerpt}"));
        }

        let rows = parse_json_each_row(&body)?;
        Ok(compute_from_rows(&rows, opened_at, closed_at))
    }
}

#[derive(Debug, Clone, Deserialize)]
struct GatewayRow {
    #[serde(deserialize_with = "deserialize_u64_lenient")]
    end_ms: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    duration_ms: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    input_tokens: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    cache_read_tokens: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    cache_write_tokens: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    output_tokens: u64,
}

fn deserialize_u64_lenient<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct Visitor;
    impl serde::de::Visitor<'_> for Visitor {
        type Value = u64;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a non-negative integer or numeric string")
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
            Ok(v)
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            u64::try_from(v).map_err(|err| E::custom(format!("negative integer: {err}")))
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            v.trim().parse::<u64>().map_err(E::custom)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(0)
        }
    }
    deserializer.deserialize_any(Visitor)
}

fn clean_handoff_ids(raw: &[String]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for id in raw {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
            set.insert(trimmed.to_string());
        }
    }
    set.into_iter().collect()
}

fn sql_quote(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '\'' => escaped.push_str("\\'"),
            _ => escaped.push(ch),
        }
    }
    escaped.push('\'');
    escaped
}

fn build_query(
    table: &str,
    handoff_ids: &[String],
    opened_at: DateTime<Utc>,
    closed_at: DateTime<Utc>,
) -> String {
    let end_anchor = closed_at.max(opened_at);
    let window_start = (opened_at - TimeDelta::seconds(WINDOW_PAD_SECS))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let window_end = (end_anchor + TimeDelta::seconds(WINDOW_PAD_SECS))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let quoted_ids: Vec<String> = handoff_ids.iter().map(|id| sql_quote(id)).collect();
    format!(
        "SELECT \
         toUnixTimestamp64Milli(toDateTime64(time, 3, 'UTC')) AS end_ms, \
         toUInt64(duration_ms) AS duration_ms, \
         toUInt64(input_tokens) AS input_tokens, \
         toUInt64(cache_read_tokens) AS cache_read_tokens, \
         toUInt64(cache_write_tokens) AS cache_write_tokens, \
         toUInt64(output_tokens) AS output_tokens \
         FROM {table} \
         WHERE time >= toDateTime64('{window_start}', 3, 'UTC') \
           AND time <= toDateTime64('{window_end}', 3, 'UTC') \
           AND status = 200 \
           AND forca_handoff IN ({}) \
         FORMAT JSONEachRow",
        quoted_ids.join(", ")
    )
}

fn parse_json_each_row(body: &str) -> Result<Vec<GatewayRow>, String> {
    let mut rows = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let row: GatewayRow = serde_json::from_str(trimmed)
            .map_err(|e| format!("invalid clickhouse JSONEachRow line: {e}"))?;
        rows.push(row);
    }
    Ok(rows)
}

fn merge_active_ms(intervals: &[(u64, u64)], max_gap_ms: u64) -> u64 {
    if intervals.is_empty() {
        return 0;
    }
    let mut sorted = intervals.to_vec();
    sorted.sort_unstable();
    let mut total = 0_u64;
    let mut cur_start = sorted[0].0;
    let mut cur_end = sorted[0].1;
    for &(start, end) in sorted.iter().skip(1) {
        if start <= cur_end.saturating_add(max_gap_ms) {
            cur_end = cur_end.max(end);
        } else {
            total = total.saturating_add(cur_end.saturating_sub(cur_start));
            cur_start = start;
            cur_end = end;
        }
    }
    total.saturating_add(cur_end.saturating_sub(cur_start))
}

fn round_minutes_u32(ms: u64, min_when_positive: bool) -> u32 {
    if ms == 0 {
        return 0;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ms is non-negative and clamped to u32::MAX"
    )]
    let rounded = ((ms as f64) / 60_000.0).round().min(f64::from(u32::MAX)) as u32;
    if min_when_positive && rounded == 0 {
        1
    } else {
        rounded
    }
}

fn compute_from_rows(
    rows: &[GatewayRow],
    opened_at: DateTime<Utc>,
    closed_at: DateTime<Utc>,
) -> Option<ComputedActuals> {
    if rows.is_empty() {
        return None;
    }
    let mut intervals = Vec::with_capacity(rows.len());
    let mut tokens_in = 0_u64;
    let mut tokens_total = 0_u64;

    for row in rows {
        let start_ms = row.end_ms.saturating_sub(row.duration_ms);
        intervals.push((start_ms, row.end_ms));
        let cached = row.cache_read_tokens.saturating_add(row.cache_write_tokens);
        let uncached_in = row.input_tokens.saturating_sub(cached);
        tokens_in = tokens_in.saturating_add(uncached_in);
        let row_total = uncached_in
            .saturating_add(row.cache_read_tokens)
            .saturating_add(row.cache_write_tokens)
            .saturating_add(row.output_tokens);
        tokens_total = tokens_total.saturating_add(row_total);
    }

    let active_ms = merge_active_ms(&intervals, ACTIVE_GAP_MS);
    let actual_active_min = round_minutes_u32(active_ms, true);
    let elapsed_ms = u64::try_from((closed_at - opened_at).num_milliseconds().max(0)).unwrap_or(0);
    let elapsed_min = round_minutes_u32(elapsed_ms, false);
    let actual_wait_min = elapsed_min.saturating_sub(actual_active_min);

    Some(ComputedActuals {
        actual_active_min,
        actual_wait_min,
        tokens_in,
        tokens_total,
        attribution_method: "direct",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s)
            .expect("valid RFC3339")
            .with_timezone(&Utc)
    }

    #[test]
    fn empty_rows_returns_none_never_zero() {
        let computed =
            compute_from_rows(&[], ts("2027-01-01T10:00:00Z"), ts("2027-01-01T11:00:00Z"));
        assert!(computed.is_none());
    }

    #[test]
    fn merges_active_intervals_within_five_minutes_and_splits_wait() {
        // Opened 10:00, closed 10:30 (30 min elapsed).
        // Call 1: 10:01:00..10:02:00 (1m)
        // Call 2: 10:05:00..10:06:00 (gap 3m <= 5m -> merged 10:01..10:06 = 5m)
        // Call 3: 10:20:00..10:25:00 (gap 14m > 5m -> separate 5m)
        // Total active = 10m, wait = 20m.
        let t0 = ts("2027-01-01T10:00:00Z");
        let base = u64::try_from(t0.timestamp_millis()).expect("positive");
        let rows = vec![
            GatewayRow {
                end_ms: base + 2 * 60_000,
                duration_ms: 60_000,
                input_tokens: 1000,
                cache_read_tokens: 600,
                cache_write_tokens: 100,
                output_tokens: 200,
            },
            GatewayRow {
                end_ms: base + 6 * 60_000,
                duration_ms: 60_000,
                input_tokens: 500,
                cache_read_tokens: 100,
                cache_write_tokens: 0,
                output_tokens: 100,
            },
            GatewayRow {
                end_ms: base + 25 * 60_000,
                duration_ms: 5 * 60_000,
                input_tokens: 2000,
                cache_read_tokens: 1500,
                cache_write_tokens: 200,
                output_tokens: 300,
            },
        ];

        let actuals = compute_from_rows(&rows, t0, ts("2027-01-01T10:30:00Z")).expect("measured");
        assert_eq!(actuals.actual_active_min, 10);
        assert_eq!(actuals.actual_wait_min, 20);
        // uncached_in: (1000-700) + (500-100) + (2000-1700) = 300 + 400 + 300 = 1000
        assert_eq!(actuals.tokens_in, 1000);
        // total: (1000+200) + (500+100) + (2000+300) = 1200 + 600 + 2300 = 4100
        assert_eq!(actuals.tokens_total, 4100);
        assert_eq!(actuals.attribution_method, "direct");
    }

    #[test]
    fn builds_time_bounded_sql_with_escaped_ids() {
        let ids = clean_handoff_ids(&[
            "chn_abc123".to_string(),
            "id'with\\quote".to_string(),
            "bad\nid".to_string(),
        ]);
        let sql = build_query(
            "llm_usage.gateway_requests",
            &ids,
            ts("2027-01-01T10:00:00Z"),
            ts("2027-01-01T10:30:00Z"),
        );
        assert!(sql.contains("FROM llm_usage.gateway_requests"));
        assert!(sql.contains("time >= toDateTime64('2027-01-01 09:59:00', 3, 'UTC')"));
        assert!(sql.contains("time <= toDateTime64('2027-01-01 10:31:00', 3, 'UTC')"));
        assert!(sql.contains("status = 200"));
        assert!(sql.contains("'chn_abc123'"));
        assert!(sql.contains("'id\\'with\\\\quote'"));
        assert!(!sql.contains("bad\nid"));
    }

    #[test]
    fn reader_queries_mock_clickhouse_and_parses_quoted_uint64_json_each_row() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pw_file = dir.path().join("password");
        std::fs::write(&pw_file, "secret-token\n").expect("write pw");

        let server = tiny_http::Server::http("127.0.0.1:0").expect("bind");
        let addr = server.server_addr().to_ip().expect("ip");
        let opened = ts("2027-01-01T10:00:00Z");
        let closed = ts("2027-01-01T10:20:00Z");
        let end_ms = u64::try_from(ts("2027-01-01T10:05:00Z").timestamp_millis()).expect("ms");

        let handle = std::thread::spawn(move || {
            let mut req = server.recv().expect("request");
            let user = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-ClickHouse-User"))
                .map(|h| h.value.as_str().to_string());
            let key = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-ClickHouse-Key"))
                .map(|h| h.value.as_str().to_string());
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            assert_eq!(user.as_deref(), Some("canon_actuals"));
            assert_eq!(key.as_deref(), Some("secret-token"));
            assert!(body.contains("forca_handoff IN ('chn_001', 'work_001')"));
            let reply = format!(
                "{{\"end_ms\":\"{end_ms}\",\"duration_ms\":\"180000\",\"input_tokens\":\"10000\",\"cache_read_tokens\":\"6000\",\"cache_write_tokens\":\"1000\",\"output_tokens\":\"2500\"}}\n"
            );
            let _ = req.respond(tiny_http::Response::from_string(reply));
        });

        let reader = ActualsReader::new(ActualsConfig {
            clickhouse_url: format!("http://{addr}"),
            username: "canon_actuals".to_string(),
            password_file: pw_file,
            table: "llm_usage.gateway_requests".to_string(),
            timeout_ms: 5_000,
        });

        let result = reader
            .measure(
                &["work_001".to_string(), "chn_001".to_string()],
                opened,
                closed,
            )
            .expect("query succeeds")
            .expect("measured");
        handle.join().expect("server thread");

        assert_eq!(result.actual_active_min, 3);
        assert_eq!(result.actual_wait_min, 17);
        assert_eq!(result.tokens_in, 3_000);
        assert_eq!(result.tokens_total, 12_500);
        assert_eq!(result.attribution_method, "direct");
    }

    #[test]
    fn reader_returns_none_on_empty_clickhouse_body_and_err_on_http_500() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pw_file = dir.path().join("password");
        std::fs::write(&pw_file, "pw").expect("write pw");

        let server = tiny_http::Server::http("127.0.0.1:0").expect("bind");
        let addr = server.server_addr().to_ip().expect("ip");
        let handle = std::thread::spawn(move || {
            let req1 = server.recv().expect("req1");
            let _ = req1.respond(tiny_http::Response::from_string(""));
            let req2 = server.recv().expect("req2");
            let _ = req2
                .respond(tiny_http::Response::from_string("query timeout").with_status_code(500));
        });

        let reader = ActualsReader::new(ActualsConfig {
            clickhouse_url: format!("http://{addr}"),
            username: "canon_actuals".to_string(),
            password_file: pw_file,
            table: "llm_usage.gateway_requests".to_string(),
            timeout_ms: 5_000,
        });

        let empty = reader
            .measure(
                &["chn_empty".to_string()],
                ts("2027-01-01T10:00:00Z"),
                ts("2027-01-01T10:05:00Z"),
            )
            .expect("empty query ok");
        assert!(empty.is_none());

        let err = reader
            .measure(
                &["chn_err".to_string()],
                ts("2027-01-01T10:00:00Z"),
                ts("2027-01-01T10:05:00Z"),
            )
            .expect_err("500 returns err");
        assert!(err.contains("HTTP 500"));
        handle.join().expect("server thread");
    }
}
