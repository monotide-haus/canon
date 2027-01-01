//! External approval reference verifier for `canon workflows waive` (`require_approval_ref: true`)
//! and staged work hand-over receipts (`WorkStageRule.approval_verifier`).
//!
//! Configured via `CANON_APPROVAL_VERIFIER` (operator environment override), `workflows.approval_verifier`,
//! or per-stage `workflows.work_stages.<profile>.stages[].approval_verifier`:
//! - `file:<path>`: newline-separated allowlist (`<ref>` or `<ref>=<status>`; `approved|resolved|accepted|granted` pass,
//!   other statuses or missing entries fail). In-repo only when set in `canon.yaml`.
//! - `http://...` or `https://...`: HTTP GET (no redirects; `{ref}` substituted or `?ref=` appended).
//!   HTTP 2xx passes unless JSON `approved: false` or `status`/`state` is a non-approved state;
//!   HTTP 403/404/410/422 fails as rejected; other statuses or transport errors fail closed with `UPSTREAM_UNAVAILABLE`.
//! - any other string: local shell command ONLY via `CANON_APPROVAL_VERIFIER` in non-served local CLI mode.

use std::path::Path;

use canon_model::files::canon_yaml::WorkflowTrigger;

use super::define::Config;
use crate::cli_error::{CliError, refused};

/// Where an approval verifier spec came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApprovalVerifierSource {
    Env(String),
    RepoConfig(String),
}

/// Outcome of verifying an external approval reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApprovalCheck {
    Approved,
    Rejected(String),
    Unavailable(String),
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn env_verifier() -> Option<ApprovalVerifierSource> {
    std::env::var("CANON_APPROVAL_VERIFIER")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(ApprovalVerifierSource::Env)
}

fn is_approved_status(status: &str) -> Option<bool> {
    match status.trim().to_ascii_lowercase().as_str() {
        "approved" | "resolved" | "accepted" | "granted" | "decided" => Some(true),
        "open" | "pending" | "rejected" | "denied" | "withdrawn" | "cancelled" | "canceled"
        | "draft" | "expired" | "closed" => Some(false),
        _ => None,
    }
}

fn json_approval_outcome(value: &serde_json::Value, reference: &str) -> ApprovalCheck {
    let candidates: Vec<&serde_json::Map<String, serde_json::Value>> = [
        value.as_object(),
        value.get("data").and_then(serde_json::Value::as_object),
        value.get("ticket").and_then(serde_json::Value::as_object),
        value
            .get("data")
            .and_then(|d| d.get("ticket"))
            .and_then(serde_json::Value::as_object),
    ]
    .into_iter()
    .flatten()
    .collect();

    for obj in candidates {
        if let Some(flag) = obj.get("approved").and_then(serde_json::Value::as_bool) {
            return if flag {
                ApprovalCheck::Approved
            } else {
                ApprovalCheck::Rejected(format!(
                    "approval `{reference}` is marked `approved: false`"
                ))
            };
        }
        for key in ["status", "state", "decision", "verdict"] {
            if let Some(status) = obj.get(key).and_then(serde_json::Value::as_str) {
                return match is_approved_status(status) {
                    Some(true) => ApprovalCheck::Approved,
                    Some(false) => ApprovalCheck::Rejected(format!(
                        "approval `{reference}` has non-approved {key} `{status}`"
                    )),
                    None => ApprovalCheck::Rejected(format!(
                        "approval `{reference}` has unrecognized {key} `{status}`"
                    )),
                };
            }
        }
    }
    ApprovalCheck::Rejected(format!(
        "approval verifier JSON for `{reference}` did not include `approved: true` or a recognized approval status"
    ))
}

fn verify_file(repo: &Path, list_path: &str, from_env: bool, reference: &str) -> ApprovalCheck {
    let trimmed = list_path.trim();
    let path = Path::new(trimmed);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        repo.join(path)
    };
    let target = if from_env {
        full
    } else {
        let Ok(canon_repo) = std::fs::canonicalize(repo) else {
            return ApprovalCheck::Unavailable(
                "could not resolve repository root for `approval_verifier`".to_string(),
            );
        };
        let Ok(canon_target) = std::fs::canonicalize(&full) else {
            return ApprovalCheck::Unavailable(format!(
                "approval verifier file `{trimmed}` could not be resolved inside the repository"
            ));
        };
        if !canon_target.starts_with(&canon_repo) {
            return ApprovalCheck::Unavailable(format!(
                "repository `approval_verifier` file `{trimmed}` must stay inside the repository root"
            ));
        }
        canon_target
    };
    let text = match std::fs::read_to_string(&target) {
        Ok(text) => text,
        Err(err) => {
            return ApprovalCheck::Unavailable(format!(
                "approval verifier file `{}` could not be read: {err}",
                target.display()
            ));
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((id, status)) = line.split_once('=') {
            if id.trim() == reference {
                return match is_approved_status(status) {
                    Some(true) => ApprovalCheck::Approved,
                    _ => ApprovalCheck::Rejected(format!(
                        "approval `{reference}` has status `{}` in {}",
                        status.trim(),
                        target.display()
                    )),
                };
            }
        } else if line == reference {
            return ApprovalCheck::Approved;
        }
    }
    ApprovalCheck::Rejected(format!(
        "approval `{reference}` was not found in {}",
        target.display()
    ))
}

fn verify_http(spec: &str, from_env: bool, reference: &str) -> ApprovalCheck {
    if crate::served::served() && !from_env {
        return ApprovalCheck::Unavailable(
            "HTTP `approval_verifier` in `canon.yaml` is disabled in served mode; set `CANON_APPROVAL_VERIFIER` on the server or use an in-repo `file:` verifier"
                .to_string(),
        );
    }
    let encoded = percent_encode(reference);
    let url = if spec.contains("{ref}") {
        spec.replace("{ref}", &encoded)
    } else {
        let (base, frag) = match spec.split_once('#') {
            Some((b, f)) => (b, Some(f)),
            None => (spec, None),
        };
        let sep = if base.contains('?') { '&' } else { '?' };
        match frag {
            Some(f) => format!("{base}{sep}ref={encoded}#{f}"),
            None => format!("{base}{sep}ref={encoded}"),
        }
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    match agent.get(&url).call() {
        Ok(mut resp) => match resp.status().as_u16() {
            200..=299 => {
                let body = resp.body_mut().read_to_string().unwrap_or_default();
                match serde_json::from_str::<serde_json::Value>(&body) {
                    Ok(json) => json_approval_outcome(&json, reference),
                    Err(err) => ApprovalCheck::Unavailable(format!(
                        "external approval verifier returned non-JSON HTTP {} body for `{reference}`: {err}",
                        resp.status().as_u16()
                    )),
                }
            }
            403 | 404 | 410 | 422 => ApprovalCheck::Rejected(format!(
                "external approval verifier returned HTTP {} for `{reference}`",
                resp.status().as_u16()
            )),
            code => ApprovalCheck::Unavailable(format!(
                "external approval verifier returned HTTP {code} for `{reference}`"
            )),
        },
        Err(err) => ApprovalCheck::Unavailable(format!(
            "external approval verifier request failed for `{reference}`: {err}"
        )),
    }
}

fn verify_command(repo: &Path, spec: &str, from_env: bool, reference: &str) -> ApprovalCheck {
    if crate::served::served() || !from_env {
        return ApprovalCheck::Unavailable(
            "command-based approval verifier is only allowed via `CANON_APPROVAL_VERIFIER` in local CLI mode; use an `http(s)://` or in-repo `file:` verifier"
                .to_string(),
        );
    }
    match std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{spec} \"$1\""))
        .arg("--")
        .arg(reference)
        .current_dir(repo)
        .output()
    {
        Ok(out) if out.status.success() => ApprovalCheck::Approved,
        Ok(out) => {
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let msg = if detail.is_empty() {
                format!("external approval verifier rejected `{reference}`")
            } else {
                format!("external approval verifier rejected `{reference}`: {detail}")
            };
            if out.status.code() == Some(1) {
                ApprovalCheck::Rejected(msg)
            } else {
                ApprovalCheck::Unavailable(msg)
            }
        }
        Err(err) => ApprovalCheck::Unavailable(format!(
            "failed to invoke approval verifier for `{reference}`: {err}"
        )),
    }
}

/// Verify an approval reference against a resolved source.
pub(crate) fn verify(
    repo: &Path,
    source: &ApprovalVerifierSource,
    reference: &str,
) -> ApprovalCheck {
    let (spec, from_env) = match source {
        ApprovalVerifierSource::Env(s) => (s.trim(), true),
        ApprovalVerifierSource::RepoConfig(s) => (s.trim(), false),
    };
    if let Some(list_path) = spec.strip_prefix("file:") {
        verify_file(repo, list_path, from_env, reference)
    } else if spec.starts_with("http://") || spec.starts_with("https://") {
        verify_http(spec, from_env, reference)
    } else {
        verify_command(repo, spec, from_env, reference)
    }
}

/// Enforce `trigger.require_approval_ref` and verify `--approval-ref` for `canon workflows waive`.
pub(crate) fn check_waiver_approval(
    repo: &Path,
    config: &Config,
    trigger: &WorkflowTrigger,
    approval_ref: Option<&str>,
) -> Result<Option<String>, CliError> {
    let cleaned = approval_ref.map(str::trim).filter(|s| !s.is_empty());
    let Some(reference) = cleaned else {
        if trigger.require_approval_ref {
            return Err(refused(
                "APPROVAL_INVALID",
                format!(
                    "trigger `{}` sets `require_approval_ref: true` and requires `--approval-ref <ref>`",
                    trigger.id
                ),
            )
            .field("/approvalRef")
            .hint(atip::Hint::text(
                "obtain an external approval reference and pass `--approval-ref <ref>` to `canon workflows waive`",
            )));
        }
        return Ok(None);
    };
    let source = env_verifier().or_else(|| {
        config
            .approval_verifier
            .clone()
            .map(ApprovalVerifierSource::RepoConfig)
    });
    if let Some(source) = source {
        match verify(repo, &source, reference) {
            ApprovalCheck::Approved => {}
            ApprovalCheck::Rejected(why) => {
                return Err(refused(
                    "APPROVAL_INVALID",
                    format!(
                        "approval reference `{reference}` for trigger `{}` was rejected: {why}",
                        trigger.id
                    ),
                )
                .field("/approvalRef")
                .hint(atip::Hint::text(
                    "pass an approved external reference recognized by the configured approval verifier",
                )));
            }
            ApprovalCheck::Unavailable(why) => {
                return Err(refused(
                    "UPSTREAM_UNAVAILABLE",
                    format!("could not verify approval reference `{reference}`: {why}"),
                )
                .field("/approvalRef")
                .hint(atip::Hint::text(
                    "check `workflows.approval_verifier` / `CANON_APPROVAL_VERIFIER` availability and retry",
                )));
            }
        }
    }
    Ok(Some(reference.to_string()))
}

/// Outcome of verifying a stage-receipt approval reference.
pub(crate) enum ReceiptApprovalError {
    MissingRef,
    Rejected { reference: String, why: String },
    Unavailable { reference: String, why: String },
}

/// Extract an approval reference from a stage receipt JSON object and verify it when `stage_verifier` is set.
pub(crate) fn verify_stage_receipt_approval(
    repo: &Path,
    stage_verifier: &str,
    parsed_receipt: &serde_json::Value,
) -> Result<(), ReceiptApprovalError> {
    let reference = parsed_receipt.as_object().and_then(|obj| {
        ["approval_ref", "approvalRef", "ticket", "decision_ref", "decisionRef"]
            .into_iter()
            .find_map(|key| {
                obj.get(key)
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    });
    let Some(reference) = reference else {
        return Err(ReceiptApprovalError::MissingRef);
    };
    let source = env_verifier()
        .unwrap_or_else(|| ApprovalVerifierSource::RepoConfig(stage_verifier.to_string()));
    match verify(repo, &source, reference) {
        ApprovalCheck::Approved => Ok(()),
        ApprovalCheck::Rejected(why) => Err(ReceiptApprovalError::Rejected {
            reference: reference.to_string(),
            why,
        }),
        ApprovalCheck::Unavailable(why) => Err(ReceiptApprovalError::Unavailable {
            reference: reference.to_string(),
            why,
        }),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn json_outcome_accepts_approved_and_rejects_open_or_denied() {
        assert_eq!(
            json_approval_outcome(&json!({"status": "approved"}), "REF-1"),
            ApprovalCheck::Approved
        );
        assert_eq!(
            json_approval_outcome(&json!({"data": {"state": "resolved"}}), "REF-2"),
            ApprovalCheck::Approved
        );
        assert!(matches!(
            json_approval_outcome(&json!({"status": "open"}), "REF-3"),
            ApprovalCheck::Rejected(_)
        ));
        assert!(matches!(
            json_approval_outcome(&json!({"approved": false}), "REF-4"),
            ApprovalCheck::Rejected(_)
        ));
        // Fail closed on `closed`, unknown statuses, and empty JSON objects.
        assert!(matches!(
            json_approval_outcome(&json!({"status": "closed"}), "REF-5"),
            ApprovalCheck::Rejected(_)
        ));
        assert!(matches!(
            json_approval_outcome(&json!({"status": "in_review"}), "REF-6"),
            ApprovalCheck::Rejected(_)
        ));
        assert!(matches!(
            json_approval_outcome(&json!({}), "REF-7"),
            ApprovalCheck::Rejected(_)
        ));
    }
}
