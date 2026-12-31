//! `canon adapter-authorize` and `canon adapter-validate` — the handlers of the two operations.

use crate::cli::adapter::{AdapterAuthorizeArgs, AdapterCommand, AdapterValidateArgs};
use crate::cli_error::CliErrorExt as _;
use canon_model::envelope::RecordKind;
use std::process::ExitCode;

pub fn run(cmd: AdapterCommand) -> ExitCode {
    match cmd {
        AdapterCommand::Validate(AdapterValidateArgs {
            response,
            repo,
            json,
        }) => run_adapter_validate(&response, &repo, json),
        AdapterCommand::Authorize(AdapterAuthorizeArgs {
            response,
            repo,
            json,
        }) => run_adapter_authorize(&response, &repo, json),
    }
}

/// `canon adapter-validate` is deliberately read-only: it parses one response
/// envelope and prints a redacted summary. Provider execution and capability
/// enforcement remain outside canon.
fn run_adapter_validate(
    response: &std::path::Path,
    repo: &std::path::Path,
    json: bool,
) -> ExitCode {
    let mut summary = match crate::adapter::validate_response(response) {
        Ok(summary) => summary,
        Err(error) => {
            // A missing or unreadable file is a refusal (2); an envelope that does not validate is the check's finding (1).
            let refused = matches!(error, crate::adapter::AdapterError::Io { .. });
            let message = error.to_string();
            if refused {
                let (code, _) = error.refusal_code();
                let error = crate::cli_error::refused(code, message).hint(atip::Hint::text("check that the --response path names a readable file; `canon adapter-validate --response <file>` re-checks it"));
                return ExitCode::from(error.emit("canon adapter-validate", json));
            }
            // The failure keeps the result in `data`.
            let failed = crate::cli_error::failed("ADAPTER_VALIDATION_FAILED", message.clone()).hint(atip::Hint::text("fix the response envelope the message names; `canon adapter-validate --response <file>` re-checks it"));
            return ExitCode::from(failed.emit_with_data(
                "canon adapter-validate",
                json,
                &crate::adapter::ValidationFailure {
                    valid: false,
                    problem: message,
                },
            ));
        }
    };

    // The context-pack join needs canon state: it runs when a canon.yaml is found (given or discovered) and is skipped otherwise.
    if repo.join("canon.yaml").is_file() {
        summary.context_join_verified = Some(verify_adapter_context_join(repo, &summary));
    }

    if json {
        crate::json_out::data("adapter-validate", &summary);
    } else {
        println!("adapter response: valid");
        println!("  protocol_version: {}", summary.protocol_version);
        println!("  run_id: {}", summary.run_id);
        println!("  provider: {}", summary.provider);
        println!("  model: {}", summary.model);
        println!("  context_pack_id: {}", summary.context_pack_id);
        println!(
            "  status: {}",
            format!("{:?}", summary.status).to_lowercase()
        );
        println!("  evidence_refs: {}", summary.evidence_count);
        println!(
            "  extensions: {}",
            if summary.extension_keys.is_empty() {
                "(none)".to_string()
            } else {
                summary.extension_keys.join(", ")
            }
        );
        if let Some(verified) = summary.context_join_verified {
            println!("  context_join_verified: {verified}");
        }
    }
    ExitCode::SUCCESS
}

fn run_adapter_authorize(
    response: &std::path::Path,
    repo: &std::path::Path,
    json: bool,
) -> ExitCode {
    let result = match crate::adapter::authorize_response(response, repo) {
        Ok(result) => result,
        Err(error) => {
            // Every refusal of `authorize` is exit 2: a response that cannot be read or validated, or a policy file that is broken. Exit 1 stays with ADAPTER_AUTHORIZATION_FAILED.
            let hint = match error {
                crate::adapter::AdapterError::Io { .. } => {
                    "check that the --response path names a readable file; `canon adapter-validate --response <file>` re-checks it"
                }
                crate::adapter::AdapterError::Policy(_) => {
                    "fix the policy file `.canon/policy.yaml` (its adapter_capabilities section), then run `canon adapter-authorize` again"
                }
                _ => {
                    "fix the response envelope the message names; `canon adapter-validate --response <file>` re-checks it"
                }
            };
            let (code, reason) = error.refusal_code();
            let refusal =
                crate::cli_error::refused(code, error.to_string()).hint(atip::Hint::text(hint));
            let error = match reason {
                Some(reason) => refusal.reason(reason),
                None => refusal,
            };
            return ExitCode::from(error.emit("canon adapter-authorize", json));
        }
    };
    if json && result.execution_authorized {
        crate::json_out::data("adapter-authorize", &result);
    } else if json {
        // The failure keeps the result in `data`.
        let error = crate::cli_error::failed("ADAPTER_AUTHORIZATION_FAILED", "execution_not_authorized").hint(atip::Hint::text("declare the capability in .canon/policy.yaml and approve it with `canon policy approve --approver <name>`, or drop it from the response"));
        return ExitCode::from(error.emit_with_data("canon adapter-authorize", true, &result));
    } else {
        println!("execution_authorized: {}", result.execution_authorized);
        println!("execution_performed: false");
        println!("sandbox_enforced: false");
        for reason in &result.reasons {
            println!("reason: {reason}");
        }
    }
    if result.execution_authorized {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(crate::cli_error::failed("ADAPTER_AUTHORIZATION_FAILED", "execution_not_authorized").hint(atip::Hint::text("declare the capability in .canon/policy.yaml and approve it with `canon policy approve --approver <name>`, or drop it from the response")).emit("canon adapter-authorize", false))
    }
}

fn verify_adapter_context_join(
    repo: &std::path::Path,
    summary: &crate::adapter::ValidationSummary,
) -> bool {
    if crate::context_pack::verify(repo, &summary.context_pack_id).is_err() {
        return false;
    }
    let Ok(outcome) = crate::query::run(repo, RecordKind::Run, None, None, None, None, false)
    else {
        return false;
    };
    outcome.records.iter().any(|record| {
        record.0.get("run_id").and_then(serde_json::Value::as_str) == Some(summary.run_id.as_str())
            && record
                .0
                .get("lineage")
                .and_then(|lineage| lineage.get("context"))
                .and_then(|context| context.get("pack_id"))
                .and_then(serde_json::Value::as_str)
                == Some(summary.context_pack_id.as_str())
    })
}
