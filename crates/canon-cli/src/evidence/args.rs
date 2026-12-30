//! The options of `evidence add`, `add-all` and `audit`, their value parsers and the refusals of a wrong combination.

use crate::cli_error::CliError;
use canon_ingest::task_rows::first_row_line_break;
use canon_model::{
    AuditResult, EvidenceAudit, EvidenceCheck, EvidenceCheckKind, EvidenceVerdict, ProjectId,
    ProofLevel, ReportFormat, RoleId, RunId, ScenarioId, SessionId, SpecDigest, TaskId,
};
use std::path::{Path, PathBuf};

/// `--verdict`'s clap `value_parser`. Kebab-cased on the CLI, matching
/// `crate::divergence::parse_status`'s established spelling for a
/// snake_case-serialized model enum, and exhaustive over
/// [`EvidenceVerdict`] — including `divergent`, which is the one verdict
/// `canon_gate::gate_task` treats as blocking. Authoring it is a real
/// operation ("the evidence says this did NOT hold"), not a mistake to
/// be prevented here; refusing to flip on it is the gate's job.
pub fn verdict_parser() -> impl clap::builder::TypedValueParser<Value = EvidenceVerdict> {
    crate::cli_error::closed_set(["faithful", "not-applicable", "divergent"], parse_verdict)
}

/// A `canon evidence add` value that no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum EvidenceArgError {
    /// `--verdict` outside the three verdicts.
    #[error(
        "`{0}` is not an evidence verdict — expected one of: faithful, not-applicable, divergent"
    )]
    UnknownVerdict(String),
    /// A `--surface-ref` that is empty, padded or multi-line.
    #[error("surface refs must be non-empty, trimmed, and contain no line separators or NUL")]
    SurfaceRefMalformed,
    /// An `effect:` ref whose slug is not kebab-case.
    #[error("effect surface refs must use `effect:<kebab-slug>`")]
    EffectRefMalformed,
    /// A path ref that is absolute or leaves the repository.
    #[error("path surface refs must be repository-relative and stay inside the repository")]
    PathRefOutside,
}

/// `--verdict`'s clap `value_parser`.
pub fn parse_verdict(s: &str) -> Result<EvidenceVerdict, EvidenceArgError> {
    match s {
        "faithful" => Ok(EvidenceVerdict::Faithful),
        "not-applicable" => Ok(EvidenceVerdict::NotApplicable),
        "divergent" => Ok(EvidenceVerdict::Divergent),
        other => Err(EvidenceArgError::UnknownVerdict(other.to_string())),
    }
}

/// Validate one explicit risk-surface binding. Effects use the unambiguous
/// `effect:<kebab-slug>` form; all other refs are repository-relative paths.
/// This validates shape only — the CLI still records an attestation, not
/// proof that the caller's ref equals the changed paths.
/// The clap parser of `--surface-ref`: it takes the text; [`parse_surface_ref`] judges it in the stateless stage (`arg_rules::semantic`).
pub fn accept_surface_ref(s: &str) -> Result<String, std::convert::Infallible> {
    Ok(s.to_string())
}

/// Says `SURFACE_REF_UNMATCHED` for each `--surface-ref` value that is not `effect:...` and matches no file of the
/// working tree (0.39): a surface ref is a path pattern from the repository root ([`canon_model::path_glob`]), and
/// evidence that declares one nothing matches can never go stale. The value is recorded as given. Nothing is said
/// when git cannot list the files.
pub(crate) fn warn_unmatched_surface_refs(repo: &Path, values: &[String]) {
    let paths: Vec<&String> = values
        .iter()
        .filter(|value| !value.starts_with("effect:"))
        .collect();
    if paths.is_empty() {
        return;
    }
    let Some(files) = crate::git_rev::worktree_files(repo) else {
        return;
    };
    for value in paths {
        let glob = canon_model::path_glob::Glob::new(value, canon_model::path_glob::Anchor::Root);
        if !files.iter().any(|file| file == value || glob.matches(file)) {
            crate::json_out::warn_at(
                "SURFACE_REF_UNMATCHED",
                Some("/surfaceRef"),
                format!("--surface-ref `{value}` matches no file of {}, so this evidence never goes stale for it; it is a path pattern from the repository root (`src/` or `src` the directory, `src/**`, `src/*.rs`; `*` and `?` stop at `/`, `**` does not), recorded as given", crate::served::or("the working tree", "the repository")),
            );
        }
    }
}

pub fn parse_surface_ref(s: &str) -> Result<String, EvidenceArgError> {
    if s.is_empty() || s.trim() != s || s.contains('\n') || s.contains('\r') || s.contains('\0') {
        return Err(EvidenceArgError::SurfaceRefMalformed);
    }
    if let Some(effect) = s.strip_prefix("effect:") {
        if effect.is_empty()
            || !effect.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
            })
        {
            return Err(EvidenceArgError::EffectRefMalformed);
        }
        return Ok(s.to_string());
    }
    let path = std::path::Path::new(s);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(EvidenceArgError::PathRefOutside);
    }
    Ok(s.to_string())
}

pub(crate) fn normalized_strings(values: &[String]) -> Vec<String> {
    let mut values = values.to_vec();
    values.sort_unstable();
    values.dedup();
    values
}

/// Formal verification check options passed to `canon evidence add`.
#[derive(Debug, Clone, Default)]
pub struct EvidenceCheckInput {
    pub kind: Option<EvidenceCheckKind>,
    pub tool: Option<String>,
    pub model_path: Option<String>,
    pub property: Option<String>,
    pub theorem: Option<String>,
    pub samples: Option<u64>,
    pub max_steps: Option<u64>,
    pub seed: Option<String>,
    pub bound: Option<String>,
    pub axioms: Vec<String>,
    pub assumptions: Vec<String>,
    pub replay_ref: Option<String>,
}

impl EvidenceCheckInput {
    pub fn any_set(&self) -> bool {
        self.kind.is_some()
            || self.tool.is_some()
            || self.model_path.is_some()
            || self.property.is_some()
            || self.theorem.is_some()
            || self.samples.is_some()
            || self.max_steps.is_some()
            || self.seed.is_some()
            || self.bound.is_some()
            || !self.axioms.is_empty()
            || !self.assumptions.is_empty()
            || self.replay_ref.is_some()
    }
}

/// Resolve [`EvidenceCheckInput`] into an [`EvidenceCheck`], hashing `model_path` bytes into
/// `model_digest` (from `commit.sha` when `--rev` was named, else from the repository working tree).
pub(crate) fn resolve_evidence_check(
    repo: &Path,
    commit: &crate::git_rev::Bound,
    input: &EvidenceCheckInput,
) -> Result<Option<EvidenceCheck>, CliError> {
    use super::argument_checks::{validate_formal_check, ValidatedCheckInput};

    match validate_formal_check(false, input)? {
        ValidatedCheckInput::None => Ok(None),
        ValidatedCheckInput::Test => Ok(Some(EvidenceCheck::Test)),
        ValidatedCheckInput::Simulation {
            tool,
            model_path,
            property,
            samples,
            max_steps,
            seed,
            assumptions,
        } => {
            let model_digest = hash_model_file(repo, commit, model_path)?;
            Ok(Some(EvidenceCheck::Simulation {
                tool: tool.to_string(),
                model_path: model_path.to_string(),
                model_digest,
                property: property.to_string(),
                samples,
                max_steps,
                seed: seed.map(str::to_string),
                assumptions: assumptions.to_vec(),
            }))
        }
        ValidatedCheckInput::ModelCheck {
            tool,
            model_path,
            property,
            bound,
            assumptions,
        } => {
            let model_digest = hash_model_file(repo, commit, model_path)?;
            Ok(Some(EvidenceCheck::ModelCheck {
                tool: tool.to_string(),
                model_path: model_path.to_string(),
                model_digest,
                property: property.to_string(),
                bound: bound.map(str::to_string),
                assumptions: assumptions.to_vec(),
            }))
        }
        ValidatedCheckInput::Proof {
            tool,
            model_path,
            theorem,
            axioms,
            assumptions,
            replay_ref,
        } => {
            let model_digest = hash_model_file(repo, commit, model_path)?;
            Ok(Some(EvidenceCheck::Proof {
                tool: tool.to_string(),
                model_path: model_path.to_string(),
                model_digest,
                theorem: theorem.to_string(),
                axioms: axioms.to_vec(),
                assumptions: assumptions.to_vec(),
                replay_ref: replay_ref.map(str::to_string),
            }))
        }
    }
}

fn hash_model_file(
    repo: &Path,
    commit: &crate::git_rev::Bound,
    model_path: &str,
) -> Result<String, CliError> {
    if commit.named {
        let bytes = canon_store::code_commit::committed_at(repo, commit.sha.as_str(), model_path)
            .map_err(|err| {
                crate::cli_error::refused(
                    "EVIDENCE_BINDING_NOT_FOUND",
                    format!(
                        "--model-path `{model_path}` could not be read at commit {} ({err})",
                        commit.sha
                    ),
                )
                .field("/modelPath")
                .hint(atip::Hint::text(
                    "check the path and commit, or commit the model file before attesting against `--rev`",
                ))
            })?
            .ok_or_else(|| {
                crate::cli_error::refused(
                    "EVIDENCE_BINDING_NOT_FOUND",
                    format!(
                        "--model-path `{model_path}` is not a regular file at commit {}",
                        commit.sha
                    ),
                )
                .field("/modelPath")
                .hint(atip::Hint::text(
                    "check the path and commit, or commit the model file before attesting against `--rev`",
                ))
            })?;
        return Ok(SpecDigest::of(&bytes).as_str().to_string());
    }
    canon_gate::current_model_digest(repo, model_path)
        .map(|digest| digest.as_str().to_string())
        .ok_or_else(|| {
            crate::cli_error::refused(
                "EVIDENCE_BINDING_NOT_FOUND",
                format!("--model-path `{model_path}` does not exist or cannot be read inside the repository"),
            )
            .field("/modelPath")
            .hint(atip::Hint::text(
                "pass an existing repository-relative file path to `--model-path`",
            ))
        })
}

/// One `canon evidence add` invocation's already-parsed flags.
///
/// A named struct rather than a positional parameter list: thirteen
/// arguments, of which `kind`/`evidence_ref`/`summary`/`command_result`/
/// `actor_id`/`surface_ref`/`approval_by` are plain strings — every adjacent
/// pair of them would silently compile if transposed, and approval fields
/// end up in the permanent ledger body.
#[derive(Debug)]
pub struct EvidenceArgs {
    /// The plan task this evidence attests to, validated against the
    /// live plan corpus by [`crate::dispatch::validate_task_binding`]
    /// rather than merely grammar-checked. `None` for a SCENARIO-keyed
    /// attestation (s44): the spec corpus is a first-class attestation
    /// subject, not only a secondary join hanging off a task.
    /// At least one of `task_id`/`scenario_id` is required — a record
    /// with neither carries no coverage subject at all
    /// (`canon_gate::coverage::CellSubject::of` returns `None`) and
    /// could never be read back by any gate.
    pub task_id: Option<TaskId>,
    /// The spec corpus this evidence's `scenario_id` belongs to. Canon
    /// keys a scenario by the COMPOSITE `(project_id, scenario_id)`
    /// (`Scenario`'s own `project_id` is required), so a scenario-keyed
    /// record without one cannot close that join — two spec roots may
    /// carry the same scenario id.
    pub project_id: Option<ProjectId>,
    /// The `evidence.kind` companion — what CLASS of evidence is being
    /// attested to (`test-run`, `review`, …). Free text on the untyped
    /// path; on the typed path it must match the task atom's declared
    /// kind, and the vocabulary is what constrains the domain.
    pub kind: String,
    /// The `evidence.ref` companion — the reference a reader can go
    /// resolve (a command line, a commit sha, a report path). NEVER
    /// resolved, executed, or checked by this command (module doc's
    /// attestation section): the record says what was claimed, not what
    /// was observed.
    pub evidence_ref: String,
    /// Explicit `--verification` judgment (`None` defaults to `faithful` or derived from bound report).
    pub verification: Option<EvidenceVerdict>,
    /// Explicit `--validation` judgment (exclusive with `--verification`, `--report`, and `add-all`).
    pub validation: Option<EvidenceVerdict>,
    /// The `evidence_note.summary` companion: the one line a flipped
    /// row's ` — ✅ ` suffix is built from. Absent, `canon_gate::
    /// gate_task` falls back to its own `default_evidence_text`. Refused
    /// when it carries a line separator — it is written into a plan
    /// document as one row (module doc).
    pub summary: Option<String>,
    /// The `evidence_note.command_result` companion — a captured
    /// command result. Requires `summary`: the companion's own
    /// deserialize makes `summary` mandatory, so a command-result-only
    /// note is unreadable to the gate rather than partially readable.
    /// Legitimately multi-line (it is pasted output), and never part of
    /// the row suffix, so the line-separator refusal does not apply.
    pub command_result: Option<String>,
    pub scenario_id: Option<ScenarioId>,
    pub run_id: Option<RunId>,
    /// Explicit risk binding, persisted on the EvidenceRecord. This is
    /// caller-supplied attestation data; gate checks fail closed whenever a
    /// configured rule cannot be matched to a current binding.
    pub surface_ref: Vec<String>,
    /// The attesting actor's id — the ATTRIBUTION half of what this
    /// command buys (module doc). Refused when it carries a line
    /// separator: with no `--summary`, `default_evidence_text` embeds it
    /// in the row suffix, making it the second injection vector.
    pub actor_id: String,
    /// REQUIRED (module doc): `canon_gate::promote` derives its
    /// `run_seq` partition key from `actor.role`, and refuses a record
    /// that carries none.
    pub role: RoleId,
    /// The attesting session, recorded as `actor.session_id`. Under
    /// `distinct_actor` of `review-missing` a review from this session does
    /// not count for the scenario.
    pub session_id: Option<SessionId>,
    /// Optional authenticated approval. A complete approval additionally
    /// requires a detached SSH signature and exact artifact SHA binding.
    pub approval_by: Option<String>,
    pub approval_role: Option<RoleId>,
    pub approval_signature_file: Option<PathBuf>,
    /// RFC 3339 date-time covered by the external signature.
    pub approval_at: Option<String>,
    /// Signing meaning verified inside the DSSE statement (default `"approval"`).
    pub approval_meaning: String,
    /// Optional SPKI DER fingerprint (`sha256:<hex>`).
    pub fingerprint: Option<String>,
    /// Optional idempotency key for the `digital signature validation` preservation event.
    pub idempotency_key: Option<String>,
    /// The commit the evidence is about (`--rev`, resolved by the caller): its
    /// sha is persisted as `evidence_sha` and bound by an approval, with the
    /// code tree the command saw (0.28 D7b).
    pub commit: crate::git_rev::Bound,
    /// Experimental evidence binding: files bound by sha256
    /// ([`crate::evidence_attach`]). Never executed.
    pub artifacts: Vec<PathBuf>,
    /// Experimental evidence binding: parsed test reports.
    pub reports: Vec<(ReportFormat, PathBuf)>,
    /// Report cases to bind IN ADDITION to every case carrying the
    /// scenario id (repeatable; 0.14 D5).
    pub report_cases: Vec<String>,
    /// Optional explicit source test file inside the repository backing `--report` attachments (#285).
    pub test_file: Option<PathBuf>,
    /// `--proof` (0.56): where the code under test ran. `None` is `package` on a declared record; an audit has none.
    pub proof: Option<ProofLevel>,
    /// `--environment` (0.56): the host or device and the build, one non-blank line; required for `--proof live`
    /// ([`check_proof`](super::argument_checks::check_proof) refuses it elsewhere).
    pub environment: Option<String>,
    /// Formal verification check options (`--check-kind`, `--model-path`, …).
    pub check: EvidenceCheckInput,
    /// `evidence add-all` (0.18 D1): one record per indexed scenario of
    /// `--project` that owns a case in the `--report`s
    /// ([`run_add_all`](super::add_all::run_add_all)).
    pub all_scenarios: bool,
    /// `--from-ci` (0.40): record the batch as a CI run, with the `ci` block the CI environment says ([`crate::ci_env`]).
    pub from_ci: bool,
    /// The artifact store's per-file size limit, in MiB.
    pub max_artifact_mib: u64,
    /// `--kind audit` only (0.15 D3): the external evaluator's id,
    /// version, and sha256, and what it concluded. Required together with
    /// `--kind audit`, refused on every other kind. The digest and result
    /// are validated here, not by clap, so a `canon status` suggestion
    /// with placeholders still parses as printed.
    pub evaluator_id: Option<String>,
    pub evaluator_version: Option<String>,
    pub evaluator_digest: Option<String>,
    pub audit_result: Option<String>,
    /// 0.16 M7: attest anyway while a subject this record attests for has
    /// an enforced, unapproved brief ([`brief_refusals`](super::briefs::brief_refusals)); recorded on the
    /// record as its [`BriefOverride`](canon_model::BriefOverride), with the actor.
    pub override_reason: Option<String>,
    /// `--workflow` and `--step` (0.58): the tag every record of the run carries, checked before anything is written.
    pub workflow: Option<String>,
    pub step: Option<String>,
    /// `--promote`/`--no-promote` (0.16 D2): whether this run promotes
    /// the record it stages ([`crate::write_mode`]).
    pub promote: crate::write_mode::PromoteFlag,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    pub json: bool,
}

impl EvidenceArgs {
    /// The command path this invocation is, for `meta.command` and next steps: an audit is `evidence audit`.
    pub(crate) fn command(&self) -> &'static str {
        if self.all_scenarios {
            "evidence add-all"
        } else if self.kind == AUDIT_KIND {
            "evidence audit"
        } else {
            "evidence add"
        }
    }

    /// [`Self::command`] as the human lines name it.
    pub(crate) fn full(&self) -> String {
        format!("canon {}", self.command())
    }
}

/// The `--kind` value that marks an audited outcome (0.15 D3).
pub const AUDIT_KIND: &str = "audit";

/// `--audit-result`'s accepted values.
fn parse_audit_result(s: &str) -> Result<AuditResult, String> {
    match s {
        "confirmed" => Ok(AuditResult::Confirmed),
        "refuted" => Ok(AuditResult::Refuted),
        "indeterminate" => Ok(AuditResult::Indeterminate),
        other => Err(format!("--audit-result `{other}` is not an audit result — expected one of: confirmed, refuted, indeterminate")),
    }
}

/// `--evaluator-digest`: a sha256, 64 lowercase hex characters, as every
/// other digest canon records.
fn parse_sha256(s: &str) -> Result<String, String> {
    if s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(s.to_string())
    } else {
        Err("not a sha256: expected 64 lowercase hex characters".to_string())
    }
}

/// The verdict an audit record carries, derived from its result so a
/// reader that ignores `audit` still fails closed on a refutation:
/// `confirmed` → faithful, `refuted` → divergent, `indeterminate` →
/// not-applicable. The gate never reads it as the scenario's declared
/// verdict — audits are folded apart (`canon_gate::audit`).
pub fn audit_verdict(result: AuditResult) -> EvidenceVerdict {
    match result {
        AuditResult::Confirmed => EvidenceVerdict::Faithful,
        AuditResult::Refuted => EvidenceVerdict::Divergent,
        AuditResult::Indeterminate => EvidenceVerdict::NotApplicable,
    }
}

/// The refusal of an argument: what is wrong, and the argument at fault as the command line writes it (spec 7.1.1).
#[derive(Debug, Clone)]
pub(crate) struct ArgRefusal {
    pub(crate) message: String,
    pub(crate) field: Option<&'static str>,
    /// The condition: a value the caller gave is wrong, one is missing, or two contradict each other.
    pub(crate) code: &'static str,
}

impl ArgRefusal {
    /// A value of `field` is empty, malformed or outside its form.
    pub(crate) fn at(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_ARGUMENT_INVALID",
        }
    }

    /// `field` needs an argument that was not given.
    pub(crate) fn required(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_ARGUMENT_REQUIRED",
        }
    }

    /// `field` contradicts another argument.
    pub(crate) fn conflict(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_ARGUMENT_CONFLICT",
        }
    }

    /// Neither a task nor a scenario was given: the record has no subject.
    pub(crate) fn subject_required(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_REQUIRED",
        }
    }

    /// `error` naming the argument at fault, when this refusal knows it.
    pub(crate) fn name(&self, error: CliError) -> CliError {
        match self.field {
            Some(field) => error.field(field),
            None => error,
        }
    }
}

/// The audit an `--kind audit` invocation records, or `None` for every
/// other kind (0.15 D3). The four evaluator/result flags are required
/// with `--kind audit` and refused elsewhere; the declared-record flags
/// the gate reads only off declared evidence (`--task`, `--verdict`,
/// `--surface-ref`, the approval set) are refused on an audit, so no
/// value is recorded that nothing would ever read.
pub(crate) fn audit_of(args: &EvidenceArgs) -> Result<Option<EvidenceAudit>, ArgRefusal> {
    let audit_flags = [
        ("--evaluator", args.evaluator_id.is_some()),
        ("--evaluator-version", args.evaluator_version.is_some()),
        ("--evaluator-digest", args.evaluator_digest.is_some()),
        ("--audit-result", args.audit_result.is_some()),
    ];
    if args.kind != AUDIT_KIND {
        let given: Vec<&str> = audit_flags
            .iter()
            .filter(|(_, set)| *set)
            .map(|(flag, _)| *flag)
            .collect();
        if given.is_empty() {
            return Ok(None);
        }
        return Err(ArgRefusal::conflict(
            given[0],
            format!(
                "{} belong(s) to `--class {AUDIT_KIND}` only; this record is `--class {}`",
                given.join(", "),
                args.kind
            ),
        ));
    }
    let missing: Vec<&str> = audit_flags
        .iter()
        .filter(|(_, set)| !*set)
        .map(|(flag, _)| *flag)
        .collect();
    if !missing.is_empty() {
        return Err(ArgRefusal::required(
            missing[0],
            format!(
                "`--class {AUDIT_KIND}` records an external evaluator's re-audit and needs {}; canon never generates or runs the audit, it records the evaluator's result",
                missing.join(", ")
            ),
        ));
    }
    let declared_only = [
        ("--task", args.task_id.is_some()),
        ("--verification", args.verification.is_some()),
        ("--validation", args.validation.is_some()),
        ("--surface-ref", !args.surface_ref.is_empty()),
        ("--approver", args.approval_by.is_some()),
        ("--approval-role", args.approval_role.is_some()),
        ("--signature-file", args.approval_signature_file.is_some()),
        ("--approval-at", args.approval_at.is_some()),
    ];
    let refused: Vec<&str> = declared_only
        .iter()
        .filter(|(_, set)| *set)
        .map(|(flag, _)| *flag)
        .collect();
    if !refused.is_empty() {
        return Err(ArgRefusal::conflict(
            refused[0],
            format!(
                "{} do(es) not apply to `--class {AUDIT_KIND}`: an audit re-checks one scenario (--scenario/--project), its verdict is its --audit-result, and it never flips a task or approves a risk",
                refused.join(", ")
            ),
        ));
    }
    if args.scenario_id.is_none() {
        return Err(ArgRefusal::required("--scenario", format!("`--class {AUDIT_KIND}` needs --scenario and --project: an audit re-checks one scenario's declared success")));
    }
    let (Some(evaluator_id), Some(evaluator_version), Some(evaluator_digest), Some(result)) = (
        &args.evaluator_id,
        &args.evaluator_version,
        &args.evaluator_digest,
        &args.audit_result,
    ) else {
        unreachable!("every audit flag is present, checked above");
    };
    for (flag, value) in [
        ("--evaluator", evaluator_id),
        ("--evaluator-version", evaluator_version),
    ] {
        if value.is_empty() || value.trim() != value || first_row_line_break(value).is_some() {
            return Err(ArgRefusal::at(
                flag,
                format!("{flag} must be a non-empty, trimmed, single-line value"),
            ));
        }
    }
    Ok(Some(EvidenceAudit {
        evaluator_id: evaluator_id.clone(),
        evaluator_version: evaluator_version.clone(),
        evaluator_digest: parse_sha256(evaluator_digest)
            .map_err(|message| ArgRefusal::at("--evaluator-digest", message))?,
        result: parse_audit_result(result)
            .map_err(|message| ArgRefusal::at("--audit-result", message))?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::verdict_slug;

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_verdict("maybe").unwrap_err();
        parse_surface_ref(" x").unwrap_err();
        parse_surface_ref("effect:Bad").unwrap_err();
        parse_surface_ref("../x").unwrap_err();
    }

    /// Every accepted spelling round-trips to the wording
    /// [`verdict_slug`] prints, so the parser's domain and the
    /// reporter's vocabulary cannot drift apart.
    #[test]
    fn the_verdict_vocabulary_round_trips() {
        for slug in ["faithful", "not-applicable", "divergent"] {
            let verdict = parse_verdict(slug).expect("an accepted spelling");
            assert_eq!(verdict_slug(verdict), slug);
        }
        let err = parse_verdict("passing")
            .expect_err("an unknown verdict is refused")
            .to_string();
        assert!(
            err.contains("faithful"),
            "the refusal must name the domain: {err}"
        );
    }

    #[test]
    fn surface_ref_validation_preserves_effect_and_rejects_unsafe_paths() {
        assert_eq!(
            parse_surface_ref("effect:secret-access").unwrap(),
            "effect:secret-access"
        );
        assert_eq!(
            parse_surface_ref("src/auth/login.rs").unwrap(),
            "src/auth/login.rs"
        );
        parse_surface_ref("../outside").unwrap_err();
        parse_surface_ref("/absolute/path").unwrap_err();
        parse_surface_ref("effect:Secret-Access").unwrap_err();
    }
}
