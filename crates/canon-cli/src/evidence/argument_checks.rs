//! The checks of the arguments of `evidence add`, `add-all` and `audit` that run before anything is read.

use super::args::{ArgRefusal, EvidenceArgs, AUDIT_KIND};
use crate::cli_error::CliError;
use canon_ingest::task_rows::first_row_line_break;
use canon_model::{ProofLevel, ScenarioId};

/// `evidence add-all` (0.18 D1) checks its flag combination before
/// anything else: it needs a `--report` to split and the `--project`
/// whose indexed scenarios own the cases, and refuses every flag that
/// names one subject (`--scenario`, `--task`, `--report-case`, an
/// audit, an approval).
pub(crate) fn check_all_scenarios_flags(args: &EvidenceArgs) -> Result<(), ArgRefusal> {
    if !args.all_scenarios {
        return Ok(());
    }
    let one_subject = [
        ("--scenario", args.scenario_id.is_some()),
        ("--task", args.task_id.is_some()),
        ("--report-case", !args.report_cases.is_empty()),
        ("--class audit", args.kind == AUDIT_KIND),
        ("--approver", args.approval_by.is_some()),
        ("--approval-role", args.approval_role.is_some()),
        ("--signature-file", args.approval_signature_file.is_some()),
        ("--approval-at", args.approval_at.is_some()),
    ];
    let refused: Vec<&str> = one_subject
        .iter()
        .filter(|(_, set)| *set)
        .map(|(flag, _)| *flag)
        .collect();
    if !refused.is_empty() {
        return Err(ArgRefusal::conflict(
            refused[0].split(' ').next().unwrap_or("--scenario"),
            format!(
                "{} name(s) one subject and do(es) not combine with `evidence add-all`, which writes one record per scenario the --report owns; attest one scenario on its own with `evidence add --scenario`",
                refused.join(", ")
            ),
        ));
    }
    if args.reports.is_empty() {
        return Err(ArgRefusal::required("--report", "`evidence add-all` splits a --report <format>:<path> by the scenario each case belongs to; none was given"));
    }
    if args.project_id.is_none() {
        return Err(ArgRefusal::required("--project", "`evidence add-all` needs --project: the cases are matched against that spec root's indexed scenarios"));
    }
    Ok(())
}

const PROOF_HINT: &str = "`--proof live` records the run on the real server or device with `--environment \"<host or device, and the build>\"` (one line); `--proof package` and `--proof stack` take no --environment";

/// `--proof` and `--environment` of a declared record (0.56): `live` needs one non-blank line of `--environment`
/// (`EVIDENCE_ARGUMENT_REQUIRED` when absent, `EVIDENCE_ARGUMENT_INVALID` when blank or more than one line), and the
/// other levels refuse it (`EVIDENCE_ARGUMENT_CONFLICT`).
fn check_proof(proof: Option<ProofLevel>, environment: Option<&str>) -> Result<(), CliError> {
    let hint = || atip::Hint::text(PROOF_HINT);
    match (proof.unwrap_or(ProofLevel::DEFAULT), environment) {
        (ProofLevel::Live, None) => Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_REQUIRED", "`--proof live` needs --environment: one line naming the host or device and the build the run was on")
            .field("/environment")
            .hint(hint())),
        (ProofLevel::Live, Some(environment)) => {
            if environment.trim().is_empty() {
                return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", "--environment must name the host or device and the build the run was on; it is blank")
                    .field("/environment")
                    .hint(hint()));
            }
            if let Some((offset, separator)) = first_row_line_break(environment) {
                return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", format!("--environment must be one line; it carries the line separator {separator:?} at byte offset {offset}"))
                    .field("/environment")
                    .hint(hint()));
            }
            Ok(())
        }
        (level, Some(_)) => Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_CONFLICT", format!("--environment belongs to `--proof live` only; this record is `--proof {}`", level.as_str()))
            .field("/environment")
            .hint(hint())),
        (_, None) => Ok(()),
    }
}

/// `canon evidence add`: `--class audit` is `canon evidence audit`'s; `--artifact` binds to one record.
pub(crate) fn check_add(args: &crate::cli::evidence::EvidenceAddArgs) -> Result<(), CliError> {
    if args.class.as_deref() == Some(AUDIT_KIND) {
        return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", "`--class audit` is not an `evidence add` class: an external evaluator's re-audit is its own command")
            .field("/class").hint(atip::Hint::text("use `canon evidence audit <SCENARIO_ID> --ref <REF> --evaluator <ID> --evaluator-version <TEXT> --evaluator-digest <SHA256> --audit-result <confirmed|refuted|indeterminate>`")));
    }
    check_artifact_scopes(
        &args.artifacts,
        args.all_scenarios,
        args.scenario_id.as_ref(),
    )?;
    check_proof(args.proof, args.environment.as_deref())?;
    crate::authors::resolve_optional_session(args.session_id.as_ref())?;
    check_approval(args)
}

/// `canon evidence add-all`: every explicit attachment must name its scenario.
pub(crate) fn check_add_all(
    args: &crate::cli::evidence::EvidenceAddAllArgs,
) -> Result<(), CliError> {
    check_artifact_scopes(&args.artifacts, true, None)?;
    check_proof(args.proof, args.environment.as_deref())?;
    crate::authors::resolve_optional_session(args.session_id.as_ref()).map(|_| ())
}

const APPROVAL_HINT: &str = "pass --approver, --approval-role human, --signature-file and --approval-at together (--rev names the commit it binds); `canon evidence approval-payload` prints the bytes to sign";

/// The authenticated approval's arguments alone (spec 10.8.3, the validator of `EVIDENCE_APPROVAL_INVALID`, reason `MALFORMED`): the four
/// go together, the approver is one trimmed line, the role is `human`, the time is RFC 3339. That the signature file exists and verifies
/// reads state and is the precondition's, reason `SIGNATURE_MISMATCH`.
pub(crate) fn check_approval(args: &crate::cli::evidence::EvidenceAddArgs) -> Result<(), CliError> {
    let refuse = |message: &str, field: &str| {
        Err(
            crate::cli_error::refused("EVIDENCE_APPROVAL_INVALID", message)
                .reason("MALFORMED")
                .field(field)
                .hint(atip::Hint::text(APPROVAL_HINT)),
        )
    };
    let missing = |message: &str, field: &str| {
        Err(
            crate::cli_error::refused("EVIDENCE_APPROVAL_REQUIRED", message)
                .field(field)
                .hint(atip::Hint::text(APPROVAL_HINT)),
        )
    };
    let given = [
        args.approver.is_some(),
        args.approval_role.is_some(),
        args.signature_file.is_some(),
        args.approval_at.is_some(),
    ];
    // `evidence add-all` forbids the approval options: that rule (a constraint, which precedes a validator, spec 11.7) refuses first.
    if !given.iter().any(|one| *one) || args.all_scenarios {
        return Ok(());
    }
    if let Some(at) = given.iter().position(|one| !*one) {
        return missing("authenticated approval requires --approver, --approval-role human, --signature-file and --approval-at", ["--approver", "--approval-role", "--signature-file", "--approval-at"][at]);
    }
    let approver = args.approver.as_deref().unwrap_or_default();
    if approver.trim().is_empty()
        || approver.trim() != approver
        || approver.chars().any(|ch| matches!(ch, '\n' | '\r'))
    {
        return refuse(
            "approval identity must be a non-empty trimmed single-line value",
            "--approver",
        );
    }
    if args
        .approval_role
        .as_ref()
        .is_none_or(|role| role.as_str() != "human")
    {
        return refuse(
            "only the human approval role can satisfy risk approval",
            "--approval-role",
        );
    }
    if args
        .approval_at
        .as_deref()
        .and_then(|value| canon_model::timestamp::parse_date_time(value).ok())
        .is_none()
    {
        return refuse(
            "--approval-at must be an RFC 3339 date-time (`2030-01-01T10:00:00Z`)",
            "--approval-at",
        );
    }
    Ok(())
}

/// `canon evidence audit`: `--artifact` binds to the audited scenario's record.
pub(crate) fn check_audit(args: &crate::cli::evidence::EvidenceAuditArgs) -> Result<(), CliError> {
    for (flag, ptr, given) in [
        ("--proof", "/proof", args.proof.is_some()),
        ("--environment", "/environment", args.environment.is_some()),
    ] {
        if given {
            return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_CONFLICT", format!("{flag} does not apply to `canon evidence audit`: an audit re-checks one scenario and proves no level; record where the run happened with `canon evidence add --proof`"))
                .field(ptr)
                .hint(atip::Hint::text("an audit takes neither --proof nor --environment")));
        }
    }
    check_artifact_scopes(&args.artifacts, false, Some(&args.scenario_id))?;
    crate::authors::resolve_optional_session(args.session_id.as_ref()).map(|_| ())
}

/// `--artifact` binds to ONE record (0.24 D4, #83): `evidence add-all` refuses a bare
/// `--artifact <path>` (it would bind to every record of the batch) and takes
/// `--artifact <scenario-id>=<path>`; a single record accepts the bare form and the form naming
/// its own scenario.
fn check_artifact_scopes(
    artifacts: &[std::path::PathBuf],
    all_scenarios: bool,
    scenario: Option<&ScenarioId>,
) -> Result<(), CliError> {
    let refuse = |message: String, hint: &str| {
        crate::cli_error::refused("EVIDENCE_ARGUMENT_CONFLICT", message)
            .field("/artifact")
            .hint(atip::Hint::text(hint.to_string()))
    };
    for value in artifacts {
        match crate::evidence_attach::parse_artifact(value) {
            (None, path) if all_scenarios => {
                return Err(refuse(
                    format!("--artifact `{}` would be bound to every scenario's record of the batch; no record is written", path.display()),
                    "let the report carry per-test attachments (Playwright's JUnit reporter writes `[[ATTACHMENT|<path>]]` per test; Cucumber JSON embeddings do the same), or bind a file to one scenario with `--artifact <scenario-id>=<path>`",
                ));
            }
            (Some(scope), path)
                if !all_scenarios && scenario.map(ScenarioId::as_str) != Some(scope.as_str()) =>
            {
                let own = scenario.map_or("this record names no scenario".to_string(), |id| {
                    format!("this record is for `{}`", id.as_str())
                });
                return Err(refuse(
                    format!("--artifact `{scope}={}` is scoped to scenario `{scope}`, but {own}", path.display()),
                    "pass the plain path (`--artifact <path>`) to bind the file to this record, or `--artifact <this-scenario-id>=<path>`; a path that really contains `=` is written `./<path>`",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}
