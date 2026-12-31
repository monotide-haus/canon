//! RFC 8785 JSON Canonicalization Scheme (JCS) helpers for self-describing
//! record content digests (0.58a F1).
//!
//! `digest` on a closed-kind record (or an overlay carrying one) is `sha256:`
//! followed by the lowercase hex SHA-256 of the RFC 8785 canonical JSON form
//! of the record object with its top-level `"digest"` field omitted.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Canonicalize `value` to RFC 8785 (JCS) UTF-8 JSON bytes.
pub fn canonicalize_value(value: &Value) -> Result<String, serde_json::Error> {
    serde_json_canonicalizer::to_string(value)
}

/// Compute `sha256:<64-lower-hex>` over the RFC 8785 (JCS) form of `value`
/// with its top-level `"digest"` field removed (if present).
///
/// Returns `None` if `value` is not a JSON object or canonicalization fails.
pub fn record_jcs_digest(value: &Value) -> Result<String, serde_json::Error> {
    let stripped = match value {
        Value::Object(map) => {
            if map.contains_key("digest") {
                let mut cloned: Map<String, Value> = map.clone();
                cloned.remove("digest");
                Value::Object(cloned)
            } else {
                value.clone()
            }
        }
        other => other.clone(),
    };
    let canonical = canonicalize_value(&stripped)?;
    let hash = Sha256::digest(canonical.as_bytes());
    Ok(format!("sha256:{}", crate::hex_lower(hash)))
}

/// Validate that `s` is `sha256:` followed by 64 lowercase hex digits.
pub fn is_valid_jcs_digest(s: &str) -> bool {
    let Some(hex) = s.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Official RFC 8785 Section 3.2.3 sorting test vector (UTF-16 code unit order).
    #[test]
    fn rfc8785_section_3_2_3_key_sorting() {
        let input: Value = serde_json::from_str(
            r#"{
                "\u20ac": "Euro Sign",
                "\r": "Carriage Return",
                "1": "One",
                "\u0080": "Control",
                "\ufb33": "Hebrew Letter Dalet With Dagesh",
                "\ud83d\ude00": "Emoji: Grinning Face",
                "\u00f6": "Latin Small Letter O With Diaeresis"
            }"#,
        )
        .expect("valid json");
        let canonical = canonicalize_value(&input).expect("canonicalize");
        assert_eq!(
            canonical,
            "{\"\\r\":\"Carriage Return\",\"1\":\"One\",\"\u{0080}\":\"Control\",\"\u{00f6}\":\"Latin Small Letter O With Diaeresis\",\"\u{20ac}\":\"Euro Sign\",\"\u{1f600}\":\"Emoji: Grinning Face\",\"\u{fb33}\":\"Hebrew Letter Dalet With Dagesh\"}"
        );
    }

    // Official RFC 8785 Section 3.2.2.3 number serialization test vectors.
    #[test]
    fn rfc8785_section_3_2_2_3_numbers() {
        let input: Value = serde_json::from_str(
            r#"{"numbers":[333333333.33333329, 1E30, 4.50, 2e-3, 0.000000000000000000000000001]}"#,
        )
        .expect("valid json");
        let canonical = canonicalize_value(&input).expect("canonicalize");
        assert_eq!(
            canonical,
            r#"{"numbers":[333333333.3333333,1e+30,4.5,0.002,1e-27]}"#
        );
    }

    // Official RFC 8785 Section 3.2.2.2 string escaping test vector.
    #[test]
    fn rfc8785_section_3_2_2_2_strings() {
        let input: Value = serde_json::from_str(r#"{"string":"\u20ac$\u000F\nA'B\"\\\\\"\/"}"#)
            .expect("valid json");
        let canonical = canonicalize_value(&input).expect("canonicalize");
        assert_eq!(
            canonical,
            "{\"string\":\"\u{20ac}$\\u000f\\nA'B\\\"\\\\\\\\\\\"/\"}"
        );
    }

    // Official RFC 8785 Appendix B combined structure test vector.
    #[test]
    fn rfc8785_appendix_b_structure() {
        let input: Value = serde_json::from_str(
            r#"{
                "numbers": [333333333.33333329, 1E30, 4.50, 2e-3, 0.000000000000000000000000001],
                "string": "\u20ac$\u000F\nA'B\"\\\\\"\/",
                "literals": [null, true, false]
            }"#,
        )
        .expect("valid json");
        let canonical = canonicalize_value(&input).expect("canonicalize");
        assert_eq!(
            canonical,
            "{\"literals\":[null,true,false],\"numbers\":[333333333.3333333,1e+30,4.5,0.002,1e-27],\"string\":\"\u{20ac}$\\u000f\\nA'B\\\"\\\\\\\\\\\"/\"}"
        );
    }

    #[test]
    fn record_jcs_digest_omits_top_level_digest_only() {
        let bare = json!({"b": 1, "a": {"digest": "keep-nested"}});
        let with_digest = json!({"digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "b": 1, "a": {"digest": "keep-nested"}});
        let d1 = record_jcs_digest(&bare).expect("digest bare");
        let d2 = record_jcs_digest(&with_digest).expect("digest with_digest");
        assert_eq!(d1, d2);
        assert!(is_valid_jcs_digest(&d1));
    }
}
