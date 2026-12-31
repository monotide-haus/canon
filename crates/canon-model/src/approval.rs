//! Ed25519 DSSE 1.0.2 approval envelopes, JCS statements, PAE encoding, and
//! retired-SSH metadata (0.58b F5).
//!
//! Canon never reads a private key and never signs. External signers sign the
//! DSSE 1.0.2 Pre-Authentication Encoding (PAE) of a JCS-canonicalized statement
//! using Ed25519; `canon-gate` verifies the signature in process against the
//! JSON signer list (`allowed-signers.schema.json`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::jcs::canonicalize_value;

/// DSSE `payloadType` for risk approvals (`canon evidence add`).
pub const RISK_APPROVAL_PAYLOAD_TYPE: &str = "application/vnd.canon.risk-approval+json";
/// DSSE `payloadType` for strategy promotions (`canon strategies promote`).
pub const STRATEGY_PROMOTION_PAYLOAD_TYPE: &str = "application/vnd.canon.strategy-promotion+json";
/// DSSE `payloadType` for strategy rollbacks (`canon strategies rollback`).
pub const STRATEGY_ROLLBACK_PAYLOAD_TYPE: &str = "application/vnd.canon.strategy-rollback+json";

/// Only signing algorithm accepted by Canon 0.58b F5.
pub const ED25519_ALGORITHM: &str = "ed25519";

/// Fixed RFC 8410 ASN.1 DER SubjectPublicKeyInfo header for a 32-byte Ed25519 public key.
/// `SEQUENCE { SEQUENCE { OID 1.3.101.112 }, BIT STRING (32 bytes, 0 unused bits) }`.
pub const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Total length of an RFC 8410 Ed25519 SubjectPublicKeyInfo DER encoding (12-byte header + 32-byte key).
pub const ED25519_SPKI_LEN: usize = 44;

/// One signature entry inside a [`DsseEnvelope`] (DSSE 1.0.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DsseSignature {
    /// SPKI DER fingerprint (`sha256:<64-lower-hex>`), matching `statement.key.fingerprint`.
    pub keyid: String,
    /// Standard base64-encoded 64-byte Ed25519 signature over the DSSE PAE bytes.
    pub sig: String,
}

/// DSSE 1.0.2 envelope stored durably on signed approval records (F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DsseEnvelope {
    #[serde(rename = "payloadType")]
    pub payload_type: String,
    /// Standard base64-encoded RFC 8785 (JCS) statement bytes.
    pub payload: String,
    pub signatures: Vec<DsseSignature>,
}

/// Signing key descriptor embedded in every DSSE approval statement (D3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalKey {
    /// Must be `"ed25519"`.
    pub algorithm: String,
    /// `sha256:<64-lower-hex>` over the signer's Ed25519 SPKI DER bytes.
    pub fingerprint: String,
}

/// Risk-approval DSSE statement (`application/vnd.canon.risk-approval+json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RiskApprovalStatement {
    pub signer: String,
    pub signed_at: String,
    pub meaning: String,
    pub key: ApprovalKey,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub artifact_sha: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    pub surface: Vec<String>,
    pub effects: Vec<String>,
    pub role: String,
}

impl RiskApprovalStatement {
    /// Return a copy with `surface` and `effects` normalized as sorted deduplicated sets.
    pub fn normalized(mut self) -> Self {
        self.surface.sort();
        self.surface.dedup();
        self.effects.sort();
        self.effects.dedup();
        self
    }

    /// RFC 8785 (JCS) canonical JSON bytes for this normalized statement.
    pub fn jcs_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let normalized = self.clone().normalized();
        let value = serde_json::to_value(&normalized)?;
        canonicalize_value(&value).map(String::into_bytes)
    }
}

/// Strategy-promotion DSSE statement (`application/vnd.canon.strategy-promotion+json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrategyPromotionStatement {
    pub signer: String,
    pub signed_at: String,
    pub meaning: String,
    pub key: ApprovalKey,
    pub strategy: String,
    pub evaluation_digest: String,
    pub approver_role: String,
}

impl StrategyPromotionStatement {
    /// RFC 8785 (JCS) canonical JSON bytes for this statement.
    pub fn jcs_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let value = serde_json::to_value(self)?;
        canonicalize_value(&value).map(String::into_bytes)
    }
}

/// Strategy-rollback DSSE statement (`application/vnd.canon.strategy-rollback+json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrategyRollbackStatement {
    pub signer: String,
    pub signed_at: String,
    pub meaning: String,
    pub key: ApprovalKey,
    pub strategy: String,
    pub reason_digest: String,
}

impl StrategyRollbackStatement {
    /// RFC 8785 (JCS) canonical JSON bytes for this statement.
    pub fn jcs_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let value = serde_json::to_value(self)?;
        canonicalize_value(&value).map(String::into_bytes)
    }
}

/// Metadata recorded when `canon migrate` retires a pre-0.58b SSH signature or
/// legacy `approval_digest` (F2/F5). Retired approvals count zero approval credit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RetiredApproval {
    /// Tracked archive path under `.canon/history/0.57/<rel-path>` for git-tracked sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_path: Option<String>,
    /// `sha256:<64-lower-hex>` of the archived original tracked bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_sha256: Option<String>,
    /// `true` when the original SSH file was gitignored/local-only (private path & hash omitted from tracked records).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_only: Option<bool>,
    /// Legacy `approval_digest` when original detached signature bytes were not present in the repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_approval_digest: Option<String>,
    /// `true` when legacy rollback/frontmatter carried only a digest with no detached signature bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_unavailable: Option<bool>,
}

/// DSSE 1.0.2 Pre-Authentication Encoding (PAE):
/// `"DSSEv1 " || len(payloadType) || " " || payloadType || " " || len(payload) || " " || payload`.
pub fn dsse_pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let prefix = format!(
        "DSSEv1 {} {} {} ",
        payload_type.len(),
        payload_type,
        payload.len()
    );
    let mut out = Vec::with_capacity(prefix.len() + payload.len());
    out.extend_from_slice(prefix.as_bytes());
    out.extend_from_slice(payload);
    out
}

/// Build a DSSE 1.0.2 envelope from raw JCS `payload_bytes`, `payload_type`, `keyid`, and 64-byte Ed25519 `sig`.
pub fn build_dsse_envelope(
    payload_type: &str,
    payload_bytes: &[u8],
    keyid: &str,
    sig: &[u8; 64],
) -> DsseEnvelope {
    DsseEnvelope {
        payload_type: payload_type.to_string(),
        payload: BASE64_STANDARD.encode(payload_bytes),
        signatures: vec![DsseSignature {
            keyid: keyid.to_string(),
            sig: BASE64_STANDARD.encode(sig),
        }],
    }
}

/// Extract the raw 32-byte Ed25519 public key from a 44-byte RFC 8410 SPKI DER encoding.
pub fn ed25519_raw_public_key(spki_der: &[u8]) -> Result<[u8; 32], &'static str> {
    if spki_der.len() != ED25519_SPKI_LEN || !spki_der.starts_with(&ED25519_SPKI_PREFIX) {
        return Err(
            "public_key must be a 44-byte Ed25519 SubjectPublicKeyInfo (SPKI) DER encoding",
        );
    }
    let mut raw = [0u8; 32];
    raw.copy_from_slice(&spki_der[ED25519_SPKI_PREFIX.len()..]);
    Ok(raw)
}

/// Compute the `sha256:<64-lower-hex>` fingerprint of an Ed25519 SPKI DER public key (D3).
pub fn ed25519_spki_fingerprint(spki_der: &[u8]) -> Result<String, &'static str> {
    let _ = ed25519_raw_public_key(spki_der)?;
    Ok(sha256_digest(spki_der))
}

/// Encode a raw 32-byte Ed25519 public key as 44-byte RFC 8410 SPKI DER.
pub fn ed25519_spki_der(raw_public_key: &[u8; 32]) -> [u8; ED25519_SPKI_LEN] {
    let mut der = [0u8; ED25519_SPKI_LEN];
    der[..ED25519_SPKI_PREFIX.len()].copy_from_slice(&ED25519_SPKI_PREFIX);
    der[ED25519_SPKI_PREFIX.len()..].copy_from_slice(raw_public_key);
    der
}

/// Decode a base64-encoded Ed25519 SPKI DER public key from `allowed-signers.json`.
pub fn decode_spki_base64(b64: &str) -> Result<Vec<u8>, &'static str> {
    let der = BASE64_STANDARD
        .decode(b64.trim())
        .map_err(|_err| "public_key is not valid base64")?;
    let _ = ed25519_raw_public_key(&der)?;
    Ok(der)
}

/// Encode bytes as lowercase hex.
pub fn hex_lower(bytes: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let raw = bytes.as_ref();
    let mut out = String::with_capacity(raw.len() * 2);
    for &b in raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Compute lowercase 64-char SHA-256 hex over arbitrary bytes.
pub fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    hex_lower(Sha256::digest(bytes.as_ref()))
}

/// Compute `sha256:<64-lower-hex>` over arbitrary UTF-8 text (e.g. rollback `--reason`).
pub fn sha256_digest(bytes: impl AsRef<[u8]>) -> String {
    format!("sha256:{}", sha256_hex(bytes))
}

/// Why an Ed25519 signature intake failed before cryptographic verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureDecodeError {
    /// Input was empty or whitespace-only.
    Empty,
    /// Armored SSHSIG (`-----BEGIN SSH SIGNATURE-----`) is retired in 0.58b.
    SshSignatureRetired,
    /// Input was neither 64 raw bytes nor valid standard base64 decoding to 64 bytes.
    Malformed,
}

/// Decode signature intake (`--signature-file` or `signature` field): accepts
/// 64 raw Ed25519 bytes or standard base64 decoding to 64 bytes; explicitly
/// identifies armored SSHSIG blobs as [`SignatureDecodeError::SshSignatureRetired`].
pub fn decode_ed25519_signature(input: &[u8]) -> Result<[u8; 64], SignatureDecodeError> {
    if input.is_empty() || input.iter().all(u8::is_ascii_whitespace) {
        return Err(SignatureDecodeError::Empty);
    }
    if let Ok(text) = std::str::from_utf8(input)
        && text.contains("-----BEGIN SSH SIGNATURE-----")
    {
        return Err(SignatureDecodeError::SshSignatureRetired);
    }
    if input.len() == 64 {
        let mut sig = [0u8; 64];
        sig.copy_from_slice(input);
        return Ok(sig);
    }
    let text = std::str::from_utf8(input).map_err(|_err| SignatureDecodeError::Malformed)?;
    let compact: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if compact.is_empty() {
        return Err(SignatureDecodeError::Empty);
    }
    let decoded = BASE64_STANDARD
        .decode(compact.as_bytes())
        .map_err(|_err| SignatureDecodeError::Malformed)?;
    if decoded.len() != 64 {
        return Err(SignatureDecodeError::Malformed);
    }
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&decoded);
    Ok(sig)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_pae_vectors_for_all_three_statement_kinds() {
        let key = ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: format!("sha256:{}", "a".repeat(64)),
        };

        // 1. Risk approval (surface/effects sorted + deduplicated)
        let risk = RiskApprovalStatement {
            signer: "alice@example.com".to_string(),
            signed_at: "2026-12-17T00:00:00Z".to_string(),
            meaning: "approval".to_string(),
            key: key.clone(),
            subject: "scenario:auth.login.01".to_string(),
            project: Some("canon".to_string()),
            artifact_sha: "b".repeat(40),
            run: Some("01J0Z9Z9Z9Z9Z9Z9Z9Z9Z9Z9Z9".to_string()),
            surface: vec!["z".into(), "a".into(), "a".into()],
            effects: vec!["write".into(), "read".into()],
            role: "human".to_string(),
        };
        let risk_jcs = risk.jcs_bytes().unwrap();
        let expected_risk_jcs = format!(
            concat!(
                r#"{{"artifact_sha":"{}","effects":["read","write"],"key":{{"algorithm":"ed25519","fingerprint":"sha256:{}"}},"#,
                r#""meaning":"approval","project":"canon","role":"human","run":"01J0Z9Z9Z9Z9Z9Z9Z9Z9Z9Z9Z9","#,
                r#""signed_at":"2026-12-17T00:00:00Z","signer":"alice@example.com","subject":"scenario:auth.login.01","surface":["a","z"]}}"#
            ),
            "b".repeat(40),
            "a".repeat(64)
        );
        assert_eq!(
            String::from_utf8(risk_jcs.clone()).unwrap(),
            expected_risk_jcs
        );
        let risk_pae = dsse_pae(RISK_APPROVAL_PAYLOAD_TYPE, &risk_jcs);
        assert_eq!(
            risk_pae,
            format!(
                "DSSEv1 {} {} {} {}",
                RISK_APPROVAL_PAYLOAD_TYPE.len(),
                RISK_APPROVAL_PAYLOAD_TYPE,
                risk_jcs.len(),
                expected_risk_jcs
            )
            .into_bytes()
        );

        // 2. Strategy promotion
        let promo = StrategyPromotionStatement {
            signer: "alice@example.com".to_string(),
            signed_at: "2026-12-17T00:00:00Z".to_string(),
            meaning: "approval".to_string(),
            key: key.clone(),
            strategy: "strat-01".to_string(),
            evaluation_digest: format!("sha256:{}", "c".repeat(64)),
            approver_role: "human".to_string(),
        };
        let promo_jcs = promo.jcs_bytes().unwrap();
        let promo_pae = dsse_pae(STRATEGY_PROMOTION_PAYLOAD_TYPE, &promo_jcs);
        assert!(
            promo_pae.starts_with(
                format!(
                    "DSSEv1 {} {} {} ",
                    STRATEGY_PROMOTION_PAYLOAD_TYPE.len(),
                    STRATEGY_PROMOTION_PAYLOAD_TYPE,
                    promo_jcs.len()
                )
                .as_bytes()
            )
        );

        // 3. Strategy rollback
        let rollback = StrategyRollbackStatement {
            signer: "alice@example.com".to_string(),
            signed_at: "2026-12-17T00:00:00Z".to_string(),
            meaning: "approval".to_string(),
            key,
            strategy: "strat-01".to_string(),
            reason_digest: sha256_digest(b"regression in latency"),
        };
        let rollback_jcs = rollback.jcs_bytes().unwrap();
        let rollback_pae = dsse_pae(STRATEGY_ROLLBACK_PAYLOAD_TYPE, &rollback_jcs);
        assert!(
            rollback_pae.starts_with(
                format!(
                    "DSSEv1 {} {} {} ",
                    STRATEGY_ROLLBACK_PAYLOAD_TYPE.len(),
                    STRATEGY_ROLLBACK_PAYLOAD_TYPE,
                    rollback_jcs.len()
                )
                .as_bytes()
            )
        );
    }

    #[test]
    fn signature_decoder_accepts_raw_and_base64_and_flags_ssh() {
        let raw = [0x42u8; 64];
        assert_eq!(decode_ed25519_signature(&raw), Ok(raw));
        let b64 = BASE64_STANDARD.encode(raw);
        assert_eq!(decode_ed25519_signature(b64.as_bytes()), Ok(raw));
        assert_eq!(
            decode_ed25519_signature(
                b"-----BEGIN SSH SIGNATURE-----\nabc\n-----END SSH SIGNATURE-----"
            ),
            Err(SignatureDecodeError::SshSignatureRetired)
        );
        assert_eq!(
            decode_ed25519_signature(b"   \n"),
            Err(SignatureDecodeError::Empty)
        );
        assert_eq!(
            decode_ed25519_signature(b"not-valid!!!"),
            Err(SignatureDecodeError::Malformed)
        );
    }

    #[test]
    fn spki_der_round_trip_and_fingerprint() {
        let raw = [7u8; 32];
        let der = ed25519_spki_der(&raw);
        assert_eq!(ed25519_raw_public_key(&der), Ok(raw));
        let fp = ed25519_spki_fingerprint(&der).unwrap();
        assert!(fp.starts_with("sha256:"));
        assert_eq!(fp.len(), 7 + 64);
    }
}
