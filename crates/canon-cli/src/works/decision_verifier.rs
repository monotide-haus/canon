//! External `decision:<ref>` verifier for `canon works close` (#527).

use std::path::Path;

use canon_model::work_event::Deliverable;

use super::arguments::at;
use super::place::DecisionVerifierSource;
use crate::cli_error::{CliError, refused};

fn invalid(field: &str, why: String, hint: &str) -> CliError {
    at(refused("WORK_RESULT_INVALID", why), field).hint(atip::Hint::text(hint))
}

/// Outcome of checking an external `decision:<ref>` identifier (#527).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DecisionCheck {
    Exists,
    NotFound(String),
    Unavailable(String),
}

/// Injectable external decision verifier seam so `decision:<ref>` existence checks are
/// deterministic in unit tests and pluggable in production (#527).
pub(crate) trait DecisionVerifier {
    fn verify(&self, reference: &str) -> DecisionCheck;
}

/// Default production decision verifier driven by `works.decision_verifier` / `CANON_DECISION_VERIFIER`.
///
/// Supported specs:
/// - `http://...` or `https://...`: performs HTTP GET (no redirects) to the URL with `{ref}` substituted
///   (or `?ref=<ref>` appended before any `#fragment`); HTTP 2xx => `Exists`, HTTP 404/410 => `NotFound`,
///   other status or transport error => `Unavailable`.
/// - `file:<path>`: reads a newline-separated allowlist file of known decision IDs (deterministic, no subprocess).
///   When configured in repository `canon.yaml`, the canonical path must stay inside the repository root.
/// - any other string: runs `sh -c "<cmd> \"$1\"" -- <ref>` ONLY when supplied by the operator-controlled
///   `CANON_DECISION_VERIFIER` environment variable in local CLI mode (never from `canon.yaml` or `canon-server`).
pub(crate) struct ConfiguredDecisionVerifier<'a> {
    pub(crate) source: &'a DecisionVerifierSource,
    pub(crate) repo: &'a Path,
}

fn percent_encode_ref(input: &str) -> String {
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

impl DecisionVerifier for ConfiguredDecisionVerifier<'_> {
    fn verify(&self, reference: &str) -> DecisionCheck {
        let (spec, from_env) = match self.source {
            DecisionVerifierSource::Env(s) => (s.trim(), true),
            DecisionVerifierSource::RepoConfig(s) => (s.trim(), false),
        };
        if let Some(list_path) = spec.strip_prefix("file:") {
            let trimmed = list_path.trim();
            let path = Path::new(trimmed);
            let full = if path.is_absolute() {
                path.to_path_buf()
            } else {
                self.repo.join(path)
            };
            let target = if from_env {
                full
            } else {
                let Ok(canon_repo) = std::fs::canonicalize(self.repo) else {
                    return DecisionCheck::Unavailable(
                        "could not resolve repository root for `works.decision_verifier`"
                            .to_string(),
                    );
                };
                let Ok(canon_target) = std::fs::canonicalize(&full) else {
                    return DecisionCheck::Unavailable(format!(
                        "decision verifier file `{trimmed}` could not be resolved inside the repository"
                    ));
                };
                if !canon_target.starts_with(&canon_repo) {
                    return DecisionCheck::Unavailable(format!(
                        "repository `works.decision_verifier` file `{trimmed}` must stay inside the repository root"
                    ));
                }
                canon_target
            };
            match std::fs::read_to_string(&target) {
                Ok(text) => {
                    if text.lines().map(str::trim).any(|line| line == reference) {
                        DecisionCheck::Exists
                    } else {
                        DecisionCheck::NotFound(format!(
                            "`decision:{reference}` was not found in {}",
                            target.display()
                        ))
                    }
                }
                Err(err) => DecisionCheck::Unavailable(format!(
                    "decision verifier file `{}` could not be read: {err}",
                    target.display()
                )),
            }
        } else if spec.starts_with("http://") || spec.starts_with("https://") {
            let encoded = percent_encode_ref(reference);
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
                Ok(resp) => match resp.status().as_u16() {
                    200..=299 => DecisionCheck::Exists,
                    404 | 410 => DecisionCheck::NotFound(format!(
                        "external decision verifier returned HTTP {} for `decision:{reference}`",
                        resp.status().as_u16()
                    )),
                    code => DecisionCheck::Unavailable(format!(
                        "external decision verifier returned HTTP {code} for `decision:{reference}`"
                    )),
                },
                Err(err) => DecisionCheck::Unavailable(format!(
                    "external decision verifier request failed for `decision:{reference}`: {err}"
                )),
            }
        } else {
            if crate::served::served() || !from_env {
                return DecisionCheck::Unavailable(
                    "command-based decision verifier is only allowed via `CANON_DECISION_VERIFIER` in local CLI mode; use an `http(s)://` or in-repo `file:` verifier in `canon.yaml`"
                        .to_string(),
                );
            }
            match std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("{spec} \"$1\""))
                .arg("--")
                .arg(reference)
                .current_dir(self.repo)
                .output()
            {
                Ok(out) if out.status.success() => DecisionCheck::Exists,
                Ok(out) => {
                    let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let msg = if detail.is_empty() {
                        format!("external decision verifier rejected `decision:{reference}`")
                    } else {
                        format!(
                            "external decision verifier rejected `decision:{reference}`: {detail}"
                        )
                    };
                    if out.status.code() == Some(1) {
                        DecisionCheck::NotFound(msg)
                    } else {
                        DecisionCheck::Unavailable(msg)
                    }
                }
                Err(err) => DecisionCheck::Unavailable(format!(
                    "failed to invoke decision verifier for `decision:{reference}`: {err}"
                )),
            }
        }
    }
}

/// Verifies `decision:<reference>` with an injectable verifier, failing closed on NotFound or Unavailable (#527).
pub(crate) fn verify_decision_ref_with(
    verifier: &dyn DecisionVerifier,
    row: Deliverable,
    reference: &str,
) -> Result<(), CliError> {
    match verifier.verify(reference) {
        DecisionCheck::Exists => Ok(()),
        DecisionCheck::NotFound(why) => Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `decision:{reference}`, does not exist externally: {why}",
                row.as_str()
            ),
            "pass a real, existing decision identifier (ticket, issue, or ADR) that the decision verifier recognizes",
        )),
        DecisionCheck::Unavailable(why) => Err(invalid(
            "/delivered",
            format!(
                "could not verify `decision:{reference}` for `{}`: {why}",
                row.as_str()
            ),
            "check `works.decision_verifier` / `CANON_DECISION_VERIFIER` availability and retry",
        )),
    }
}
