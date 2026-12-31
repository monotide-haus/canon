//! Read-time live assembly of verbatim directive text from an external text source (0.82.1).
//!
//! Canon stores only directive metadata (id, timestamp, sourceRef, actor, kind) and never writes
//! verbatim directive text to disk or its ledger. When `settings.directives.textSourceUrl` is
//! configured, the server fetches text live in bounded batches and attaches `text` (or
//! `textUnavailable: true` when the upstream is unreachable or omits an id) directly to read
//! responses.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::config::DirectivesConfig;

/// Maximum number of directive ids sent in a single upstream batch query.
pub const DIRECTIVE_TEXT_BATCH_MAX: usize = 200;

/// Maximum number of recursive 400/422 binary splits performed across a `fetch_texts` call.
///
/// Caps worst-case requests when the upstream rejects every request (e.g. invalid auth/client
/// header) while still isolating up to several malformed/poison directive ids in a 200-id batch.
const MAX_BAD_REQUEST_SPLITS: usize = 24;

/// Maximum response body size read from the external directive text source (16 MiB).
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// Result of a live batch text lookup against the configured external text source.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TextLookup {
    /// Directive id -> verbatim text returned by the upstream source.
    pub texts: BTreeMap<String, String>,
    /// True when the upstream could not be reached, returned a non-2xx status, or sent invalid JSON.
    pub upstream_error: Option<String>,
}

/// Fetches verbatim directive text for `ids` live from `config.text_source_url`.
///
/// Never caches or writes text to disk. Returns partial results plus `upstream_error` if any batch
/// fails, so callers can fall back to `textUnavailable: true` per directive.
pub fn fetch_texts(config: &DirectivesConfig, ids: &[String]) -> TextLookup {
    let mut out = TextLookup::default();
    let Some(base_url) = config.text_source_url.as_deref() else {
        return out;
    };
    if ids.is_empty() {
        return out;
    }

    let token = match &config.token_file {
        Some(path) => {
            let Ok(raw) = std::fs::read_to_string(path) else {
                out.upstream_error = Some("directive text source token file cannot be read".into());
                return out;
            };
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                out.upstream_error = Some("directive text source token file is empty".into());
                return out;
            }
            Some(trimmed)
        }
        None => None,
    };

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_millis(config.timeout_ms)))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent(concat!("canon-server/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();

    let sep = if base_url.contains('?') { '&' } else { '?' };
    let mut remaining_splits = MAX_BAD_REQUEST_SPLITS;

    for chunk in ids.chunks(DIRECTIVE_TEXT_BATCH_MAX) {
        fetch_chunk(
            &agent,
            config,
            token.as_deref(),
            base_url,
            sep,
            chunk,
            &mut remaining_splits,
            &mut out,
        );
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn fetch_chunk(
    agent: &ureq::Agent,
    config: &DirectivesConfig,
    token: Option<&str>,
    base_url: &str,
    sep: char,
    chunk: &[String],
    remaining_splits: &mut usize,
    out: &mut TextLookup,
) {
    if chunk.is_empty() {
        return;
    }
    let encoded_ids: String = chunk
        .iter()
        .map(|id| encode_query_value(id))
        .collect::<Vec<String>>()
        .join(",");
    let url = format!("{base_url}{sep}ids={encoded_ids}");
    let mut req = agent.get(&url).header("Accept", "application/json");
    if let Some(secret) = token {
        let value = format!("{}{secret}", config.token_prefix);
        req = req.header(&config.token_header, &value);
    }
    for (name, value) in &config.headers {
        req = req.header(name, value);
    }
    match req.call() {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            if !(200..=299).contains(&status) {
                if matches!(status, 400 | 422) && chunk.len() > 1 && *remaining_splits > 0 {
                    *remaining_splits -= 1;
                    let mid = chunk.len() / 2;
                    fetch_chunk(
                        agent,
                        config,
                        token,
                        base_url,
                        sep,
                        &chunk[..mid],
                        remaining_splits,
                        out,
                    );
                    fetch_chunk(
                        agent,
                        config,
                        token,
                        base_url,
                        sep,
                        &chunk[mid..],
                        remaining_splits,
                        out,
                    );
                    return;
                }
                out.upstream_error = Some(format!("directive text source returned HTTP {status}"));
                return;
            }
            let Ok(body) = resp
                .body_mut()
                .with_config()
                .limit(MAX_BODY_BYTES)
                .read_to_string()
            else {
                out.upstream_error = Some("failed to read directive text source response".into());
                return;
            };
            match serde_json::from_str::<Value>(&body) {
                Ok(root) => extract_texts(&root, &mut out.texts),
                Err(_) => {
                    out.upstream_error = Some("directive text source returned invalid JSON".into());
                }
            }
        }
        Err(_) => {
            out.upstream_error = Some("directive text source unreachable".into());
        }
    }
}

/// Attaches live `text` (or `textUnavailable: true`) to `directives.list` and `directives.get`
/// JSON envelopes when `config` has a `text_source_url`.
pub fn enrich_directive_envelope(
    config: Option<&DirectivesConfig>,
    operation: &str,
    envelope: &mut Value,
) {
    let Some(cfg) = config.filter(|c| c.text_source_url.is_some()) else {
        return;
    };
    if envelope.get("ok") != Some(&Value::Bool(true)) {
        return;
    }
    match operation {
        "directives.list" => {
            let Some(rows) = envelope
                .get_mut("data")
                .and_then(|d| d.get_mut("directives"))
                .and_then(Value::as_array_mut)
            else {
                return;
            };
            let ids: Vec<String> = rows
                .iter()
                .filter_map(|row| row.get("directive").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect();
            if ids.is_empty() {
                return;
            }
            let lookup = fetch_texts(cfg, &ids);
            for row in rows {
                apply_text_to_row(row, &lookup.texts);
            }
        }
        "directives.get" => {
            let Some(row) = envelope
                .get_mut("data")
                .and_then(|d| d.get_mut("directive"))
            else {
                return;
            };
            let Some(id) = row.get("directive").and_then(Value::as_str) else {
                return;
            };
            let lookup = fetch_texts(cfg, &[id.to_string()]);
            apply_text_to_row(row, &lookup.texts);
        }
        _ => {}
    }
}

fn apply_text_to_row(row: &mut Value, texts: &BTreeMap<String, String>) {
    let Some(obj) = row.as_object_mut() else {
        return;
    };
    let Some(id) = obj.get("directive").and_then(Value::as_str) else {
        return;
    };
    let found = texts.get(id).or_else(|| {
        let tilde = id.replace('/', "~");
        (tilde != id).then(|| texts.get(&tilde)).flatten()
    });
    if let Some(text) = found {
        obj.insert("text".to_string(), Value::String(text.clone()));
        obj.remove("textUnavailable");
    } else {
        obj.insert("textUnavailable".to_string(), json!(true));
    }
}

/// Extracts `(id, text)` entries from common JSON response envelopes:
/// - `{"ok": true, "data": {"items": [{"id": "...", "text": "..."}]}}`
/// - `{"items": [{"id": "...", "text": "..."}]}`
/// - `{"data": {"texts": {"id": "..."}}}` or `{"texts": {"id": "..."}}`
/// - `[{"id": "...", "text": "..."}]`
pub fn extract_texts(root: &Value, out: &mut BTreeMap<String, String>) {
    if let Some(items) = root
        .as_array()
        .or_else(|| root.get("items").and_then(Value::as_array))
        .or_else(|| {
            root.get("data")
                .and_then(|d| d.get("items"))
                .and_then(Value::as_array)
        })
    {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(id) = obj
                .get("id")
                .or_else(|| obj.get("directive"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(text) = obj
                .get("text")
                .or_else(|| obj.get("words"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            out.insert(id.to_string(), text.to_string());
        }
        return;
    }

    if let Some(map) = root.get("texts").and_then(Value::as_object).or_else(|| {
        root.get("data")
            .and_then(|d| d.get("texts"))
            .and_then(Value::as_object)
    }) {
        extract_text_map(map, out);
    }
}

fn extract_text_map(map: &Map<String, Value>, out: &mut BTreeMap<String, String>) {
    for (id, value) in map {
        if let Some(text) = value.as_str() {
            out.insert(id.clone(), text.to_string());
        }
    }
}

fn encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_texts_handles_envelope_items_and_maps() {
        let mut out = BTreeMap::new();
        let envelope = json!({
            "ok": true,
            "data": {
                "items": [
                    {"id": "d-1", "text": "Ship the release"},
                    {"id": "d-2", "words": "Keep tests green"}
                ]
            }
        });
        extract_texts(&envelope, &mut out);
        assert_eq!(out.get("d-1").map(String::as_str), Some("Ship the release"));
        assert_eq!(out.get("d-2").map(String::as_str), Some("Keep tests green"));

        let mut map_out = BTreeMap::new();
        extract_texts(&json!({"texts": {"d-3": "Verify live"}}), &mut map_out);
        assert_eq!(map_out.get("d-3").map(String::as_str), Some("Verify live"));
    }

    #[test]
    fn apply_text_sets_text_or_text_unavailable() {
        let mut texts = BTreeMap::new();
        texts.insert("d-1".to_string(), "Hello".to_string());

        let mut found = json!({"directive": "d-1", "state": "open"});
        apply_text_to_row(&mut found, &texts);
        assert_eq!(found["text"], "Hello");
        assert!(found.get("textUnavailable").is_none());

        let mut missing = json!({"directive": "d-2", "state": "open"});
        apply_text_to_row(&mut missing, &texts);
        assert!(missing.get("text").is_none());
        assert_eq!(missing["textUnavailable"], true);

        texts.insert("d-1~2".to_string(), "Second part".to_string());
        let mut part = json!({"directive": "d-1/2", "state": "open"});
        apply_text_to_row(&mut part, &texts);
        assert_eq!(part["text"], "Second part");
        assert!(part.get("textUnavailable").is_none());
    }

    #[test]
    fn fetch_texts_isolates_poison_id_on_400_via_binary_split() {
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub server");
        let addr = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_server = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !stop_server.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if stop_server.load(Ordering::Relaxed) {
                    break;
                }
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("");
                let query = path.split_once("ids=").map_or("", |(_, q)| q);
                let requested: Vec<&str> = query.split(',').filter(|s| !s.is_empty()).collect();
                let (status_line, body) = if requested.contains(&"poison_bad") {
                    ("HTTP/1.1 400 Bad Request", r#"{"ok":false}"#.to_string())
                } else {
                    let items: Vec<Value> = requested
                        .iter()
                        .map(|id| json!({"id": id, "text": format!("Text for {id}")}))
                        .collect();
                    (
                        "HTTP/1.1 200 OK",
                        json!({"ok": true, "data": {"items": items}}).to_string(),
                    )
                };
                let resp = format!(
                    "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        let config = DirectivesConfig {
            text_source_url: Some(format!("http://{addr}/v1/directives")),
            token_header: "Authorization".to_string(),
            token_prefix: "Bearer ".to_string(),
            token_file: None,
            headers: BTreeMap::new(),
            timeout_ms: 2_000,
            repository: None,
        };
        let ids: Vec<String> = vec![
            "d_1".into(),
            "d_2".into(),
            "poison_bad".into(),
            "d_3".into(),
            "d_4".into(),
        ];
        let lookup = fetch_texts(&config, &ids);
        stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(addr);
        let _ = handle.join();

        assert_eq!(lookup.texts.get("d_1").map(String::as_str), Some("Text for d_1"));
        assert_eq!(lookup.texts.get("d_2").map(String::as_str), Some("Text for d_2"));
        assert_eq!(lookup.texts.get("d_3").map(String::as_str), Some("Text for d_3"));
        assert_eq!(lookup.texts.get("d_4").map(String::as_str), Some("Text for d_4"));
        assert!(!lookup.texts.contains_key("poison_bad"));
        assert!(lookup.upstream_error.is_some());
    }
}
