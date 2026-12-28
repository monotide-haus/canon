//! `canon evidence approval-payload`: the bytes a risk approval signs.

use super::args::{normalized_strings, parse_surface_ref, ArgRefusal};
use super::load_gate_context;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_gate::{find_signer_by_principal, load_allowed_signers};
use canon_ingest::task_rows::first_row_line_break;
use canon_model::approval::{
    dsse_pae, ApprovalKey, RiskApprovalStatement, ED25519_ALGORITHM, RISK_APPROVAL_PAYLOAD_TYPE,
};
use canon_model::{ProjectId, RunId, ScenarioId, Sha, TaskId};
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;

/// Inputs shared by payload export and authenticated evidence staging.
#[derive(Debug)]
pub struct ApprovalPayloadArgs {
    pub task_id: Option<TaskId>,
    pub scenario_id: Option<ScenarioId>,
    pub project_id: Option<ProjectId>,
    pub run_id: Option<RunId>,
    pub artifact_sha: Sha,
    pub surface_ref: Vec<String>,
    pub approval_by: String,
    pub approval_at: String,
    pub meaning: String,
    pub fingerprint: Option<String>,
    pub json: bool,
}

pub(crate) struct ApprovalBinding {
    pub(crate) statement: RiskApprovalStatement,
    pub(crate) jcs_bytes: Vec<u8>,
    pub(crate) pae_bytes: Vec<u8>,
    pub(crate) surface: Vec<String>,
    pub(crate) effects: Vec<String>,
}

pub(crate) fn approval_binding(
    repo: &Path,
    args: &ApprovalPayloadArgs,
) -> Result<ApprovalBinding, ApprovalRefusal> {
    let subject = args
        .task_id
        .as_ref()
        .map(ToString::to_string)
        .or_else(|| args.scenario_id.as_ref().map(ToString::to_string))
        .ok_or_else(|| ArgRefusal::subject_required("--task", "give --task or --scenario"))?;
    if args.scenario_id.is_some() && args.project_id.is_none() {
        return Err(ArgRefusal::required("--project", "--scenario requires --project").into());
    }
    if args.approval_by.is_empty()
        || args.approval_by.trim() != args.approval_by
        || first_row_line_break(&args.approval_by).is_some()
    {
        return Err(ArgRefusal::at(
            "--approver",
            "--approver must be a non-empty trimmed single-line identity",
        )
        .into());
    }
    let at = canon_model::timestamp::parse_date_time(&args.approval_at).map_err(|error| {
        ArgRefusal::at(
            "--approval-at",
            format!("--approval-at is not an RFC 3339 date-time: {error}"),
        )
    })?;
    // An argument that is wrong is refused before any state is read: a surface ref that is no repository-relative path or `effect:<slug>` is the
    // same `EVIDENCE_ARGUMENT_INVALID` `canon evidence add` answers (the argument validator already stops one in the command line).
    for value in &args.surface_ref {
        parse_surface_ref(value).map_err(|error| {
            ArgRefusal::at(
                "--surface-ref",
                format!("--surface-ref `{value}` is invalid: {error}"),
            )
        })?;
    }
    // A task that names no task is the same refusal `canon evidence add` makes for it (`TASK_NOT_FOUND`, or the plan document's own code).
    if let Some(task) = &args.task_id {
        crate::dispatch::validate_task_binding(repo, task).map_err(|error| error.to_cli_error())?;
    }
    // The commit was resolved before this: a failure here is the repository's (git cannot run, the object is gone).
    let mut surface = canon_gate::risk::artifact_changed_paths(repo, &args.artifact_sha)
        .map_err(|error| crate::read_cause::repo_error(error.to_string()))?;
    surface.extend(
        args.surface_ref
            .iter()
            .filter(|value| value.starts_with("effect:"))
            .cloned(),
    );
    let surface = normalized_strings(&surface);
    let effects = normalized_strings(
        &surface
            .iter()
            .filter_map(|value| value.strip_prefix("effect:").map(str::to_string))
            .collect::<Vec<_>>(),
    );
    let fingerprint = args.fingerprint.clone().unwrap_or_else(|| {
        canon_gate::policy::allowed_signers_path(repo)
            .ok()
            .flatten()
            .and_then(|path| load_allowed_signers(&path).ok())
            .and_then(|signers| {
                find_signer_by_principal(&signers, &args.approval_by)
                    .map(|entry| entry.fingerprint.clone())
            })
            .unwrap_or_else(|| "sha256:<signer-spki-der-sha256>".to_string())
    });
    let statement = RiskApprovalStatement {
        signer: args.approval_by.clone(),
        signed_at: at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        meaning: args.meaning.clone(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint,
        },
        subject,
        project: args.project_id.as_ref().map(ToString::to_string),
        artifact_sha: args.artifact_sha.to_string(),
        run: args.run_id.as_ref().map(ToString::to_string),
        surface: surface.clone(),
        effects: effects.clone(),
        role: "human".to_string(),
    };
    let jcs_bytes = statement.jcs_bytes().map_err(|err| {
        ApprovalRefusal::Refused(crate::cli_error::failed(
            "SERIALIZE_FAILED",
            format!("cannot serialize DSSE risk approval statement: {err}"),
        ))
    })?;
    let pae_bytes = dsse_pae(RISK_APPROVAL_PAYLOAD_TYPE, &jcs_bytes);
    Ok(ApprovalBinding {
        statement,
        jcs_bytes,
        pae_bytes,
        surface,
        effects,
    })
}

/// `canon evidence approval-payload --json`: the DSSE 1.0.2 statement and PAE bytes an external signer signs.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceApprovalPayloadReport {
    pub payload_type: String,
    pub statement: canon_model::approval::RiskApprovalStatement,
    /// The DSSE PAE bytes, standard base64-encoded.
    pub pae_base64: String,
    /// The DSSE PAE bytes, hex-encoded.
    pub payload_hex: String,
    /// The JCS statement JSON as UTF-8 text.
    pub payload: Option<String>,
    /// Example external signing command (Canon never reads private keys).
    pub signing_command: String,
    pub surface: Vec<String>,
    pub effects: Vec<String>,
}

impl crate::reports::Report for EvidenceApprovalPayloadReport {}

/// Emit only the exact signable bytes to stdout; never stage or sign.
pub fn run_approval_payload(repo: &Path, args: &ApprovalPayloadArgs) -> u8 {
    use std::io::Write;
    let repo = resolve_repo_root(repo);
    if let Some(project_id) = &args.project_id {
        if let Err(error) = crate::inventory::require_spec_root(&repo, project_id) {
            return error.emit("canon evidence approval-payload", args.json);
        }
    }
    let bound = approval_binding(&repo, args).and_then(|bound| {
        ensure_scenario_indexed(&repo, args)?;
        Ok(bound)
    });
    match bound {
        Ok(binding) if args.json => {
            let hex: String = binding
                .pae_bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            crate::json_out::data(
                "evidence approval-payload",
                &EvidenceApprovalPayloadReport {
                    payload_type: RISK_APPROVAL_PAYLOAD_TYPE.to_string(),
                    statement: binding.statement,
                    pae_base64: BASE64_STANDARD.encode(&binding.pae_bytes),
                    payload_hex: hex,
                    payload: String::from_utf8(binding.jcs_bytes).ok(),
                    signing_command: "openssl pkeyutl -sign -rawin -inkey <key> -in <file>"
                        .to_string(),
                    surface: binding.surface,
                    effects: binding.effects,
                },
            );
            0
        }
        Ok(binding) => match std::io::stdout().lock().write_all(&binding.pae_bytes) {
            Ok(()) => 0,
            Err(error) => {
                crate::cli_error::refused("WRITE_FAILED", error.to_string()).hint(atip::Hint::text(crate::served::operators("check that the path is writable and the disk has room, then run the command again"))).emit("canon evidence approval-payload", false)
            }
        },
        Err(ApprovalRefusal::Refused(error)) => error.emit("canon evidence approval-payload", args.json),
        Err(ApprovalRefusal::Binding(error)) => {
            error.name(crate::cli_error::refused(error.code, error.message.clone()).hint(atip::Hint::text("fix what the message names, then run `canon evidence approval-payload` again (`canon schema evidence.approval-payload` lists the arguments)"))).emit("canon evidence approval-payload", args.json)
        }
    }
}

/// Why `approval-payload` printed no bytes.
pub(crate) enum ApprovalRefusal {
    /// The binding itself was refused by an argument (the refusal says which argument condition).
    Binding(ArgRefusal),
    /// A refusal that has its own code: a task that names no task in the plan corpus (`TASK_NOT_FOUND`), a plan document or git state that
    /// cannot be read, a scenario the index does not hold (`SCENARIO_INDEX_REQUIRED`).
    Refused(CliError),
}

impl From<ArgRefusal> for ApprovalRefusal {
    fn from(refusal: ArgRefusal) -> Self {
        Self::Binding(refusal)
    }
}

impl From<CliError> for ApprovalRefusal {
    fn from(error: CliError) -> Self {
        Self::Refused(error)
    }
}

/// Refuse a `--scenario` the scenario index does not hold: there is nothing a signer could attest to.
fn ensure_scenario_indexed(repo: &Path, args: &ApprovalPayloadArgs) -> Result<(), ApprovalRefusal> {
    let (Some(scenario), Some(project)) = (&args.scenario_id, &args.project_id) else {
        return Ok(());
    };
    let context = load_gate_context(repo)
        .map_err(|e| ApprovalRefusal::Refused(crate::read_cause::repo_error(e)))?;
    if canon_gate::spec_coverage::all_scenarios(&context)
        .iter()
        .any(|s| &s.project_id == project && &s.scenario_id == scenario)
    {
        return Ok(());
    }
    Err(ApprovalRefusal::Refused(
        crate::cli_error::refused("SCENARIO_INDEX_REQUIRED", format!("scenario `{scenario}` is not in the scenario index of spec root `{project}`; no bytes were produced")).hint(atip::Hint::text("run `canon inventory sync` so the spec root's scenarios are indexed (and check the id), then run `canon evidence approval-payload` again")),
    ))
}
