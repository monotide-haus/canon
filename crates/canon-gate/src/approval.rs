//! In-process Ed25519 DSSE 1.0.2 verification for authenticated approvals (0.58b F5).
//!
//! Replaces `ssh-keygen -Y verify` completely. Canon never reads a private key
//! and never signs; every signed approval (risk approval, strategy promotion,
//! strategy rollback) is an Ed25519 DSSE 1.0.2 envelope verified offline against
//! the JSON signer list (`allowed-signers.schema.json`).

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use canon_model::approval::{
    DsseEnvelope, ED25519_ALGORITHM, RISK_APPROVAL_PAYLOAD_TYPE, RiskApprovalStatement,
    STRATEGY_PROMOTION_PAYLOAD_TYPE, STRATEGY_ROLLBACK_PAYLOAD_TYPE, SignatureDecodeError,
    StrategyPromotionStatement, StrategyRollbackStatement, build_dsse_envelope,
    decode_ed25519_signature, decode_spki_base64, dsse_pae, ed25519_raw_public_key,
    ed25519_spki_fingerprint, sha256_digest,
};
use canon_model::files::allowed_signers::AllowedSignerEntry;
use ring::signature::{ED25519, UnparsedPublicKey};

/// One parsed and validated Ed25519 signer entry from `approval.allowed_signers`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedSigner {
    pub principal: String,
    pub spki_der: Vec<u8>,
    pub raw_public_key: [u8; 32],
    pub fingerprint: String,
}

/// Why an Ed25519 DSSE approval could not be verified.
#[derive(Debug, thiserror::Error)]
pub enum ApprovalError {
    /// Signer list file could not be read due to an OS I/O error (`CONFIG_DENIED` / `CONFIG_UNAVAILABLE`).
    #[error("read allowed signers file: {0}")]
    AllowedSignersUnreadable(#[source] std::io::Error),
    /// Signer list file is not valid JSON or breaks `allowed-signers.schema.json` (`CONFIG_INVALID` `POLICY`).
    #[error("allowed signers file is invalid: {0}")]
    AllowedSignersInvalid(String),
    /// Signature input is empty (`SIGNATURE_REQUIRED`).
    #[error("signature input is empty")]
    SignatureRequired,
    /// Armored SSHSIG signature is retired in 0.58b (`SSH_SIGNATURE_RETIRED`).
    #[error("armored SSH signatures are retired; sign the DSSE PAE bytes with Ed25519")]
    SshSignatureRetired,
    /// Signature bytes are malformed base64 or wrong length != 64 bytes (`SIGNATURE_MALFORMED`).
    #[error("signature must be 64 raw Ed25519 bytes or standard base64 decoding to 64 bytes")]
    SignatureMalformed,
    /// Signer principal is not listed or SPKI DER fingerprint does not match (`SIGNER_DENIED`).
    #[error(
        "signer `{signer}` with key fingerprint `{fingerprint}` is not authorized in allowed_signers"
    )]
    SignerDenied { signer: String, fingerprint: String },
    /// Ed25519 cryptographic verification failed or unsupported algorithm (`SIGNATURE_MISMATCH` / `SIGNATURE_INVALID`).
    #[error("Ed25519 DSSE signature verification failed: {detail}")]
    SignatureMismatch { detail: String },
    /// Statement `meaning` is not `"approval"` (`MEANING_NOT_AUTHORIZING`).
    #[error("approval meaning `{meaning}` does not authorize; expected `approval`")]
    MeaningNotAuthorizing { meaning: String },
    /// Stored DSSE envelope is structurally corrupt or carries the wrong `payloadType` (`approval-envelope-malformed`).
    #[error("DSSE envelope malformed: {detail}")]
    EnvelopeMalformed { detail: String },
    /// Stored DSSE statement does not match the enclosing record's operation bindings (`approval-signature-invalid`).
    #[error("DSSE statement binding mismatch: {detail}")]
    BindingMismatch { detail: String },
}

/// Load and validate the JSON Ed25519 signer list (`allowed-signers.schema.json`).
pub fn load_allowed_signers(path: &Path) -> Result<Vec<AllowedSigner>, ApprovalError> {
    let bytes = std::fs::read(path).map_err(ApprovalError::AllowedSignersUnreadable)?;
    let entries: Vec<AllowedSignerEntry> = serde_json::from_slice(&bytes)
        .map_err(|e| ApprovalError::AllowedSignersInvalid(e.to_string()))?;
    let mut out = Vec::with_capacity(entries.len());
    for (idx, entry) in entries.into_iter().enumerate() {
        if entry.principal.trim().is_empty() || entry.principal.trim() != entry.principal {
            return Err(ApprovalError::AllowedSignersInvalid(format!(
                "entry {idx}: `principal` must be a non-empty trimmed string"
            )));
        }
        if entry.algorithm != ED25519_ALGORITHM {
            return Err(ApprovalError::AllowedSignersInvalid(format!(
                "entry {idx}: `algorithm` must be `{ED25519_ALGORITHM}`, found `{}`",
                entry.algorithm
            )));
        }
        let spki_der = decode_spki_base64(&entry.public_key)
            .map_err(|msg| ApprovalError::AllowedSignersInvalid(format!("entry {idx}: {msg}")))?;
        let raw_public_key = ed25519_raw_public_key(&spki_der)
            .map_err(|msg| ApprovalError::AllowedSignersInvalid(format!("entry {idx}: {msg}")))?;
        let fingerprint = ed25519_spki_fingerprint(&spki_der)
            .map_err(|msg| ApprovalError::AllowedSignersInvalid(format!("entry {idx}: {msg}")))?;
        out.push(AllowedSigner {
            principal: entry.principal,
            spki_der,
            raw_public_key,
            fingerprint,
        });
    }
    Ok(out)
}

/// Find the unique authorized key for `(signer, fingerprint)`, or return [`ApprovalError::SignerDenied`].
pub fn find_authorized_signer<'a>(
    signers: &'a [AllowedSigner],
    signer: &str,
    fingerprint: &str,
) -> Result<&'a AllowedSigner, ApprovalError> {
    signers
        .iter()
        .find(|entry| entry.principal == signer && entry.fingerprint == fingerprint)
        .ok_or_else(|| ApprovalError::SignerDenied {
            signer: signer.to_string(),
            fingerprint: fingerprint.to_string(),
        })
}

/// Find the first authorized key for `signer` when `--fingerprint` is inferred from `allowed_signers`.
pub fn find_signer_by_principal<'a>(
    signers: &'a [AllowedSigner],
    signer: &str,
) -> Option<&'a AllowedSigner> {
    signers.iter().find(|entry| entry.principal == signer)
}

/// Verify an Ed25519 signature over DSSE 1.0.2 PAE(`payload_type`, `payload_bytes`).
pub fn verify_ed25519_pae(
    authorized: &AllowedSigner,
    payload_type: &str,
    payload_bytes: &[u8],
    sig: &[u8; 64],
) -> Result<(), ApprovalError> {
    let pae = dsse_pae(payload_type, payload_bytes);
    UnparsedPublicKey::new(&ED25519, &authorized.raw_public_key)
        .verify(&pae, sig)
        .map_err(|_err| ApprovalError::SignatureMismatch {
            detail: format!(
                "Ed25519 verification failed for signer `{}` (`{}`)",
                authorized.principal, authorized.fingerprint
            ),
        })
}

/// Intake verification for CLI writers (`evidence add`, `strategies promote`, `strategies rollback`):
/// checks meaning, decodes raw/base64 64-byte signature (flagging retired SSH signatures),
/// verifies signer+fingerprint authorization and Ed25519 over PAE, and returns the durable [`DsseEnvelope`].
pub fn verify_and_wrap_signature(
    signers: &[AllowedSigner],
    signer: &str,
    fingerprint: &str,
    meaning: &str,
    payload_type: &str,
    payload_bytes: &[u8],
    signature_input: &[u8],
) -> Result<DsseEnvelope, ApprovalError> {
    if meaning != "approval" {
        return Err(ApprovalError::MeaningNotAuthorizing {
            meaning: meaning.to_string(),
        });
    }
    let sig = decode_ed25519_signature(signature_input).map_err(|err| match err {
        SignatureDecodeError::Empty => ApprovalError::SignatureRequired,
        SignatureDecodeError::SshSignatureRetired => ApprovalError::SshSignatureRetired,
        SignatureDecodeError::Malformed => ApprovalError::SignatureMalformed,
    })?;
    let authorized = find_authorized_signer(signers, signer, fingerprint)?;
    verify_ed25519_pae(authorized, payload_type, payload_bytes, &sig)?;
    Ok(build_dsse_envelope(
        payload_type,
        payload_bytes,
        fingerprint,
        &sig,
    ))
}

/// Decode and structurally validate a stored [`DsseEnvelope`], returning `(payload_bytes, keyid, sig_bytes)`.
fn decode_stored_envelope(
    envelope: &DsseEnvelope,
    expected_payload_type: &str,
) -> Result<(Vec<u8>, String, [u8; 64]), ApprovalError> {
    if envelope.payload_type != expected_payload_type {
        return Err(ApprovalError::EnvelopeMalformed {
            detail: format!(
                "expected payloadType `{expected_payload_type}`, found `{}`",
                envelope.payload_type
            ),
        });
    }
    if envelope.signatures.len() != 1 {
        return Err(ApprovalError::EnvelopeMalformed {
            detail: format!(
                "expected exactly 1 DSSE signature, found {}",
                envelope.signatures.len()
            ),
        });
    }
    let payload_bytes = BASE64_STANDARD
        .decode(envelope.payload.as_bytes())
        .map_err(|e| ApprovalError::EnvelopeMalformed {
            detail: format!("envelope payload is not valid base64: {e}"),
        })?;
    let sig_entry = &envelope.signatures[0];
    let sig_vec = BASE64_STANDARD
        .decode(sig_entry.sig.as_bytes())
        .map_err(|e| ApprovalError::EnvelopeMalformed {
            detail: format!("envelope signature is not valid base64: {e}"),
        })?;
    if sig_vec.len() != 64 {
        return Err(ApprovalError::EnvelopeMalformed {
            detail: format!(
                "envelope signature must decode to 64 bytes, found {}",
                sig_vec.len()
            ),
        });
    }
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&sig_vec);
    Ok((payload_bytes, sig_entry.keyid.clone(), sig))
}

/// Expected enclosing-record bindings for offline risk-approval DSSE re-verification (F5).
#[derive(Debug, Clone, Copy)]
pub struct RiskApprovalBinding<'a> {
    pub approver: &'a str,
    pub signed_at_rfc3339: &'a str,
    pub subject: &'a str,
    pub project: Option<&'a str>,
    pub artifact_sha: &'a str,
    pub run: Option<&'a str>,
    pub surface: &'a [String],
    pub effects: &'a [String],
}

/// Offline full DSSE re-verification for `EvidenceRecord.approval.envelope` (F5).
pub fn verify_risk_approval_envelope(
    envelope: &DsseEnvelope,
    signers: &[AllowedSigner],
    expected: &RiskApprovalBinding<'_>,
) -> Result<RiskApprovalStatement, ApprovalError> {
    let (payload_bytes, keyid, sig) = decode_stored_envelope(envelope, RISK_APPROVAL_PAYLOAD_TYPE)?;
    let stmt: RiskApprovalStatement =
        serde_json::from_slice(&payload_bytes).map_err(|e| ApprovalError::EnvelopeMalformed {
            detail: format!("risk approval statement JSON invalid: {e}"),
        })?;
    if stmt.jcs_bytes().ok().as_deref() != Some(payload_bytes.as_slice()) {
        return Err(ApprovalError::EnvelopeMalformed {
            detail: "risk approval statement payload is not canonical RFC 8785 (JCS) JSON"
                .to_string(),
        });
    }
    verify_common_statement_and_sig(
        &stmt.signer,
        &stmt.meaning,
        &stmt.key.algorithm,
        &stmt.key.fingerprint,
        &keyid,
        signers,
        RISK_APPROVAL_PAYLOAD_TYPE,
        &payload_bytes,
        &sig,
    )?;
    let normalized = stmt.clone().normalized();
    let mut exp_surface = expected.surface.to_vec();
    exp_surface.sort();
    exp_surface.dedup();
    let mut exp_effects = expected.effects.to_vec();
    exp_effects.sort();
    exp_effects.dedup();

    if normalized.signer != expected.approver
        || normalized.role != "human"
        || normalized.subject != expected.subject
        || normalized.project.as_deref() != expected.project
        || normalized.artifact_sha != expected.artifact_sha
        || normalized.run.as_deref() != expected.run
        || normalized.surface != exp_surface
        || normalized.effects != exp_effects
    {
        return Err(ApprovalError::BindingMismatch {
            detail: format!(
                "risk approval statement for `{}` does not match enclosing evidence record",
                expected.subject
            ),
        });
    }
    let signed_at_ok = normalized.signed_at == expected.signed_at_rfc3339
        || chrono::DateTime::parse_from_rfc3339(&normalized.signed_at)
            .ok()
            .zip(chrono::DateTime::parse_from_rfc3339(expected.signed_at_rfc3339).ok())
            .is_some_and(|(a, b)| a == b);
    if !signed_at_ok {
        return Err(ApprovalError::BindingMismatch {
            detail: format!(
                "risk approval signed_at `{}` does not match approval.at `{}`",
                normalized.signed_at, expected.signed_at_rfc3339
            ),
        });
    }
    Ok(stmt)
}

/// Offline full DSSE re-verification for `StrategyItem.promotion_approval.envelope` (F5).
pub fn verify_strategy_promotion_envelope(
    envelope: &DsseEnvelope,
    signers: &[AllowedSigner],
    expected_strategy: &str,
    expected_evaluation_digest: &str,
    expected_approver: &str,
) -> Result<StrategyPromotionStatement, ApprovalError> {
    let (payload_bytes, keyid, sig) =
        decode_stored_envelope(envelope, STRATEGY_PROMOTION_PAYLOAD_TYPE)?;
    let stmt: StrategyPromotionStatement =
        serde_json::from_slice(&payload_bytes).map_err(|e| ApprovalError::EnvelopeMalformed {
            detail: format!("strategy promotion statement JSON invalid: {e}"),
        })?;
    if stmt.jcs_bytes().ok().as_deref() != Some(payload_bytes.as_slice()) {
        return Err(ApprovalError::EnvelopeMalformed {
            detail: "strategy promotion statement payload is not canonical RFC 8785 (JCS) JSON"
                .to_string(),
        });
    }
    verify_common_statement_and_sig(
        &stmt.signer,
        &stmt.meaning,
        &stmt.key.algorithm,
        &stmt.key.fingerprint,
        &keyid,
        signers,
        STRATEGY_PROMOTION_PAYLOAD_TYPE,
        &payload_bytes,
        &sig,
    )?;
    if stmt.strategy != expected_strategy
        || stmt.evaluation_digest != expected_evaluation_digest
        || stmt.approver_role != "human"
        || stmt.signer != expected_approver
    {
        return Err(ApprovalError::BindingMismatch {
            detail: format!(
                "strategy promotion statement for `{expected_strategy}` does not match enclosing StrategyItem"
            ),
        });
    }
    Ok(stmt)
}

/// Offline full DSSE re-verification for `StrategyItem.rollback.envelope` (F5).
pub fn verify_strategy_rollback_envelope(
    envelope: &DsseEnvelope,
    signers: &[AllowedSigner],
    expected_strategy: &str,
    expected_reason: &str,
    expected_actor: &str,
) -> Result<StrategyRollbackStatement, ApprovalError> {
    let (payload_bytes, keyid, sig) =
        decode_stored_envelope(envelope, STRATEGY_ROLLBACK_PAYLOAD_TYPE)?;
    let stmt: StrategyRollbackStatement =
        serde_json::from_slice(&payload_bytes).map_err(|e| ApprovalError::EnvelopeMalformed {
            detail: format!("strategy rollback statement JSON invalid: {e}"),
        })?;
    if stmt.jcs_bytes().ok().as_deref() != Some(payload_bytes.as_slice()) {
        return Err(ApprovalError::EnvelopeMalformed {
            detail: "strategy rollback statement payload is not canonical RFC 8785 (JCS) JSON"
                .to_string(),
        });
    }
    verify_common_statement_and_sig(
        &stmt.signer,
        &stmt.meaning,
        &stmt.key.algorithm,
        &stmt.key.fingerprint,
        &keyid,
        signers,
        STRATEGY_ROLLBACK_PAYLOAD_TYPE,
        &payload_bytes,
        &sig,
    )?;
    let expected_reason_digest = sha256_digest(expected_reason.as_bytes());
    if stmt.strategy != expected_strategy
        || stmt.reason_digest != expected_reason_digest
        || stmt.signer != expected_actor
    {
        return Err(ApprovalError::BindingMismatch {
            detail: format!(
                "strategy rollback statement for `{expected_strategy}` does not match enclosing StrategyItem"
            ),
        });
    }
    Ok(stmt)
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared offline DSSE header + signature verification checks all 9 invariant fields together"
)]
fn verify_common_statement_and_sig(
    signer: &str,
    meaning: &str,
    algorithm: &str,
    fingerprint: &str,
    keyid: &str,
    signers: &[AllowedSigner],
    payload_type: &str,
    payload_bytes: &[u8],
    sig: &[u8; 64],
) -> Result<(), ApprovalError> {
    if meaning != "approval" {
        return Err(ApprovalError::MeaningNotAuthorizing {
            meaning: meaning.to_string(),
        });
    }
    if algorithm != ED25519_ALGORITHM {
        return Err(ApprovalError::SignatureMismatch {
            detail: format!("unsupported signing algorithm `{algorithm}` (expected `ed25519`)"),
        });
    }
    if keyid != fingerprint {
        return Err(ApprovalError::BindingMismatch {
            detail: format!(
                "DSSE signature keyid `{keyid}` does not match statement key.fingerprint `{fingerprint}`"
            ),
        });
    }
    let authorized = find_authorized_signer(signers, signer, fingerprint)?;
    verify_ed25519_pae(authorized, payload_type, payload_bytes, sig)
}

#[cfg(test)]
mod tests {
    use canon_model::approval::{ApprovalKey, ed25519_spki_der};
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair as _};

    use super::*;

    fn test_keypair() -> (Ed25519KeyPair, Vec<AllowedSigner>, String) {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let raw: [u8; 32] = kp.public_key().as_ref().try_into().unwrap();
        let der = ed25519_spki_der(&raw);
        let fp = ed25519_spki_fingerprint(&der).unwrap();
        let signers = vec![AllowedSigner {
            principal: "alice@example.com".to_string(),
            spki_der: der.to_vec(),
            raw_public_key: raw,
            fingerprint: fp.clone(),
        }];
        (kp, signers, fp)
    }

    #[test]
    fn ed25519_dsse_risk_approval_round_trip_and_transplant_rejection() {
        let (kp, signers, fp) = test_keypair();
        let stmt = RiskApprovalStatement {
            signer: "alice@example.com".to_string(),
            signed_at: "2026-12-17T00:00:00Z".to_string(),
            meaning: "approval".to_string(),
            key: ApprovalKey {
                algorithm: ED25519_ALGORITHM.to_string(),
                fingerprint: fp.clone(),
            },
            subject: "scenario:auth.login.01".to_string(),
            project: Some("canon".to_string()),
            artifact_sha: "a".repeat(40),
            run: None,
            surface: vec!["auth".into()],
            effects: vec![],
            role: "human".to_string(),
        };
        let payload = stmt.jcs_bytes().unwrap();
        let pae = dsse_pae(RISK_APPROVAL_PAYLOAD_TYPE, &payload);
        let sig = kp.sign(&pae);
        let env = verify_and_wrap_signature(
            &signers,
            "alice@example.com",
            &fp,
            "approval",
            RISK_APPROVAL_PAYLOAD_TYPE,
            &payload,
            sig.as_ref(),
        )
        .unwrap();

        let binding = RiskApprovalBinding {
            approver: "alice@example.com",
            signed_at_rfc3339: "2026-12-17T00:00:00Z",
            subject: "scenario:auth.login.01",
            project: Some("canon"),
            artifact_sha: &"a".repeat(40),
            run: None,
            surface: &["auth".into()],
            effects: &[],
        };
        verify_risk_approval_envelope(&env, &signers, &binding).unwrap();

        // Transplant onto another subject must fail closed.
        let transplanted = RiskApprovalBinding {
            subject: "scenario:other.01",
            ..binding
        };
        assert!(matches!(
            verify_risk_approval_envelope(&env, &signers, &transplanted),
            Err(ApprovalError::BindingMismatch { .. })
        ));
    }
}
