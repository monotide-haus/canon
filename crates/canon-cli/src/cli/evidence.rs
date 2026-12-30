//! `canon evidence` — the clap tree of the group.

use super::PromoteArgs;
use canon_model::{
    EvidenceCheckKind, EvidenceVerdict, ProjectId, ProofLevel, RoleId, RunId, ScenarioId, TaskId,
};
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
#[expect(
    clippy::large_enum_variant,
    reason = "EvidenceCommand is already boxed in Command::Evidence"
)]
pub enum EvidenceCommand {
    /// Emit DSSE 1.0.2 JCS statement and PAE bytes for external Ed25519 signing
    ApprovalPayload(EvidenceApprovalPayloadArgs),
    /// Record one attributed EvidenceRecord for a task or scenario (promoted in the same run under `write: { promote: auto }` or with --promote; under `write.promote: manual`, commit it with `canon gate promote`)
    #[command(
        after_help = "ATTESTATION, NOT PROOF.\nThe evidence command never runs, resolves, or checks --ref. The attestor can authorize its own checkbox; this is an attestation, not independent approval.\nThe gate skips the staleness, trust-ladder, release-trust, and divergence dimensions.\nDetached approvals require an external signature; canon never signs on the user's behalf.\n\nEXPERIMENTAL BINDING (--artifact, --report).\nCanon reads files your runner or agent already wrote; it never runs a test. --artifact binds any file by sha256; --report junit:<path>, cucumber:<path> or swift-testing:<path> (the JSON-lines event stream of `swift test --experimental-event-stream-output`) also records the matched case and its outcome (a faithful verdict needs every bound case to pass). Every case whose own scenario id (the first id in its classname, then name, a Swift Testing display name, then function name, or a Cucumber tag) is this one is bound; a case that only mentions it is not; --report-case adds more. With --task and no --scenario, every case in the report is bound. Bound files are copied into .canon/artifacts/sha256/<hex> (commit them with the ledger; per-file limit --max-artifact-mib, default 25), and canon gate check re-hashes them: a bound file whose bytes are gone is stale-evidence. Strength requirements are opt-in via policy experimental.evidence_binding (off by default).\n\nONE REPORT, MANY SCENARIOS (`evidence add-all`).\nWith --report, writes one record per indexed scenario that owns a case in the report, each with its own cases and its own verification: --verification when given, else derived (faithful when every case passed, divergent when one failed, not-applicable when one was skipped). A case whose id is not indexed is named and skipped. A refusal of the whole batch (a claimed faithful verification over a failed case, a fabrication marker, a dropped binding) writes no record. A scenario whose own brief refuses it (not approved, changed after its approval, or in the 0.30 format) is skipped, named in data.briefSkipped and a BRIEF_SCENARIO_SKIPPED warning, and the others are recorded; when every scenario is skipped the batch is refused as one add is. The records share the stored report file.\n\nFILES BELONG TO TESTS (--artifact).\nA record binds the attachments of the cases it owns: JUnit `[[ATTACHMENT|<path>]]` lines in a test's <system-out> (Playwright's reporter; the path is relative to the report's directory) and Cucumber JSON embeddings, in a batch and with --scenario alike. A missing, out-of-repo or oversized attachment is refused naming the case and the path. With `evidence add-all` a bare --artifact <path> is refused (it would bind to every record); bind a file to one scenario with --artifact <scenario-id>=<path> (the part before the first `=` counts only when shaped like a scenario id; write ./<path> for a file named otherwise).\n\nA WRITE THAT BREAKS A REVIEW PIN SAYS SO.\nWhen the new record supersedes evidence a current pinned review saw, one line per review now stale names the reviewer, the scenario and the `canon reviews scenario` command that re-pins it (`--rev` names the commit).\n\nRE-ATTESTING NEVER DROPS A BINDING SILENTLY (--drop-attachment).\nFor a scenario, a record that leaves out a file the scenario's latest record binds is refused (exit 2) until it re-binds the file (new bytes at the same path are fine) or names it with --drop-attachment <path> (repeatable) --drop-reason <text>. The drop is recorded on the record and listed by canon status. Task-only evidence has no drop guard.\n\nNOTHING IS ATTESTED BEFORE THE BRIEF IS APPROVED (--override-reason).\nWhile a subject this record attests for (the scenario's @subject owner, or any subject adopting the task's change) has an unapproved brief the record answers to, the add is refused. A scenario tagged @flow:<change>.<F-id> answers to the changes its tags name; an untagged one to every adopted change whose brief has an `Approved:` line (an edit since refuses it), or, with none, to its subject's newest tagged change or newest adopted change; a task to its own change; an unapproved chore or a pending draft never blocks evidence (exit 2, nothing staged): stop, report the brief and wait for the human's answer. --override-reason <text> attests anyway; the reason, the waived subjects and --actor are recorded on the record and listed by canon status and canon gate check. A subject with no proposal.md to answer is unaffected; reviews scenario and findings create are never refused.\n\nAUDITS.\nAn external evaluator's re-audit is `canon evidence audit <SCENARIO_ID>`, not `--kind audit`."
    )]
    Add(EvidenceAddArgs),
    /// Record one attributed EvidenceRecord per indexed scenario of --project that owns a case in the --report(s), all or nothing (promoted like `evidence add`)
    #[command(
        name = "add-all",
        after_help = "Examples:\n  canon evidence add-all --report junit:target/report.xml --ref 'cargo test' --role implementer\n  canon evidence add-all --report junit:target/report.xml --ref 'cargo test' --role implementer --from-ci"
    )]
    AddAll(EvidenceAddAllArgs),
    /// Record an external evaluator's re-audit of one scenario (class `audit`; the verdict follows --audit-result; canon never runs the evaluator)
    #[command(
        after_help = "Records an external evaluator's re-audit of one scenario: --evaluator, --evaluator-version, --evaluator-digest <sha256>, --audit-result confirmed|refuted|indeterminate, and optional --report/--artifact counterexamples, bound and stored like any report. canon never generates or runs the audit. An audit never becomes the scenario's declared verdict; a refuted latest audit is false-success in canon gate check, whatever the declared verdict says."
    )]
    Audit(EvidenceAuditArgs),
}

#[derive(Debug, Args)]
pub struct EvidenceApprovalPayloadArgs {
    /// The plan task the approval is for (<change_id>#<n>); give this or --scenario
    #[arg(long = "task", value_parser = crate::dispatch::parse_task_id, value_name = "TASK_ID")]
    pub task_id: Option<TaskId>,
    /// Spec corpus id for --scenario. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// The scenario the approval is for; give this or --task
    #[arg(long = "scenario", value_parser = crate::review::parse_scenario_id, value_name = "SCENARIO_ID")]
    pub scenario_id: Option<ScenarioId>,
    /// The dispatch run the approved work belongs to, or 8 or more digits of its short number
    #[arg(long = "run", value_parser = crate::dispatch::parse_run_id, value_name = "RUN_ID")]
    pub run_id: Option<RunId>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// The risk surface being approved: a repository-relative path or `effect:<kebab-slug>` (repeatable)
    #[arg(long = "surface-ref", value_parser = crate::evidence::accept_surface_ref, value_name = "PATH_OR_EFFECT")]
    pub surface_ref: Vec<String>,
    /// Who approved (the human whose detached signature the payload is for)
    /// Who approved (the human whose Ed25519 signature the payload is for)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// The approval time that is signed into the payload: an RFC 3339 date-time (`2030-01-01T10:00:00Z`; a date alone is refused). Fix it once and give the same value to the signature and to `evidence add`
    #[arg(long, value_name = "TIMESTAMP")]
    pub approval_at: String,
    /// Signing meaning recorded in the DSSE statement (default: `approval`; any other value refuses at intake)
    #[arg(long, default_value = "approval", value_name = "MEANING", value_parser = crate::cli::trimmed)]
    pub meaning: String,
    /// Ed25519 SPKI DER key fingerprint (`sha256:<hex>`); inferred from `approval.allowed_signers` when omitted
    #[arg(long, value_name = "SHA256", value_parser = crate::cli::trimmed)]
    pub fingerprint: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct EvidenceAddArgs {
    /// Plan task this evidence attests to (<change_id>#<n>); required unless --scenario is given
    #[arg(long = "task", value_parser = crate::dispatch::parse_task_id, value_name = "TASK_ID")]
    pub task_id: Option<TaskId>,
    /// Spec corpus id for --scenario (canon keys a scenario by the composite (project_id, scenario_id)). Must name a spec root configured in canon.yaml, or the add is refused (SPEC_ROOT_NOT_FOUND) before anything is written
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// What CLASS of evidence is attested to (test-run, review, ...); default `test-run` when a --report is given. `audit` is refused: an external evaluator's re-audit is `canon evidence audit`
    #[arg(long, value_name = "CLASS")]
    pub class: Option<String>,
    /// The reference a reader can resolve: a command line, commit sha, or report path (default: the --report paths, comma-separated, when one is given). NEVER run or resolved by canon
    #[arg(long = "ref", value_name = "TEXT")]
    pub evidence_ref: Option<String>,
    /// Verification judgment: faithful / not-applicable / divergent. Given a --report and no --verification, derived from the bound cases (any failed: divergent; a skipped case and none failed: not-applicable; else faithful); with no report the default is faithful. An explicit faithful over a failed or skipped case is refused
    #[arg(long, value_parser = crate::evidence::verdict_parser(), value_name = "VERDICT")]
    pub verification: Option<EvidenceVerdict>,
    /// Validation judgment (does it serve its real user on a real device): faithful / not-applicable / divergent. Exclusive with --verification and --report; --artifact may bind files
    #[arg(long, value_parser = crate::evidence::verdict_parser(), value_name = "VERDICT")]
    pub validation: Option<EvidenceVerdict>,
    /// One line of text, with or without --task; a task's flipped row shows it as the latest summary (scanned for fabrication markers). The white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub summary: Option<String>,
    /// The real captured output backing --summary (requires --summary; scanned for fabrication markers)
    #[arg(long, value_name = "TEXT")]
    pub command_result: Option<String>,
    /// Scenario this evidence also joins to
    #[arg(long = "scenario", value_parser = crate::review::parse_scenario_id, value_name = "SCENARIO_ID")]
    pub scenario_id: Option<ScenarioId>,
    /// RunId (ULID) of the run that produced this evidence
    #[arg(long = "run", value_parser = crate::dispatch::parse_run_id, value_name = "RUN_ID")]
    pub run_id: Option<RunId>,
    /// A path pattern from the repository root (src/, src/**) or effect:<kebab-slug>; persisted as surface_ref
    #[arg(long = "surface-ref", value_parser = crate::evidence::accept_surface_ref, value_name = "PATH_OR_EFFECT")]
    pub surface_ref: Vec<String>,
    /// The attesting actor's id (recorded as the attestation's author). One line of text: the white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long = "actor", default_value = "canon", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// The attesting role; `canon gate promote` derives its run_seq partition key from it. Default: the declared role (--as / CANON_ROLE); required when none is declared
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The attesting session (recorded as actor.session_id): `--session`, else the CANON_SESSION environment variable, else the harness's own (PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set). A value that differs from the harness's is refused. Under `distinct_actor` of the rule `review-missing` a review from this session does not count
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    /// Human approval identity; authentication comes only from the detached signature.
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: Option<String>,
    /// Approval role; only human is eligible for risk approval.
    #[arg(long, value_parser = crate::cli_error::closed_set(["human"], |word| RoleId::parse(word)), value_name = "ROLE")]
    pub approval_role: Option<RoleId>,
    /// Ed25519 detached signature file (64 raw bytes or standard base64 decoding to 64 bytes). Canon never signs on the user's behalf.
    #[arg(long, value_name = "FILE")]
    pub signature_file: Option<PathBuf>,
    /// The approval time included in the signed DSSE statement: an RFC 3339 date-time (`2030-01-01T10:00:00Z`; a date alone is refused), the value the signature was made over
    #[arg(long, value_name = "TIMESTAMP")]
    pub approval_at: Option<String>,
    /// Signing meaning verified inside the DSSE statement (default: `approval`; any other value refuses with `MEANING_NOT_AUTHORIZING`)
    #[arg(long, default_value = "approval", value_name = "MEANING", value_parser = crate::cli::trimmed)]
    pub approval_meaning: String,
    /// Optional Ed25519 SPKI DER key fingerprint (`sha256:<hex>`); inferred from `approval.allowed_signers` when omitted
    #[arg(long, value_name = "SHA256", value_parser = crate::cli::trimmed)]
    pub fingerprint: Option<String>,
    /// Optional idempotency key for the `digital signature validation` preservation event
    #[arg(long, value_name = "KEY", value_parser = crate::cli::trimmed)]
    pub idempotency_key: Option<String>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// EXPERIMENTAL: bind any file (trace, screenshots, agent QA log, report) by sha256; repeatable; must be inside the repo; with `evidence add-all` only as <scenario-id>=<path>, bound to that scenario's record alone
    #[arg(long = "artifact", value_name = "PATH")]
    pub artifacts: Vec<PathBuf>,
    /// EXPERIMENTAL: bind and parse a test report, `junit:<path>`, `cucumber:<path>` or `swift-testing:<path>`; repeatable
    #[arg(long = "report", value_name = "FORMAT:PATH", value_parser = crate::evidence_attach::parse_report_spec)]
    pub reports: Vec<(canon_model::ReportFormat, PathBuf)>,
    /// EXPERIMENTAL: also bind this report case (a Rust test: its function name); repeatable. Cases whose own scenario id is this one are always bound
    #[arg(long = "report-case", value_name = "NAME")]
    pub report_cases: Vec<String>,
    /// Source test file inside the repository backing a `--report` whose runner omits file metadata (checked by `canon gate check`)
    #[arg(long = "test-file", value_name = "FILE")]
    pub test_file: Option<PathBuf>,
    /// Where the code under test ran (`package`, `stack` or `live`; default `package`): `package` is a test inside one package against fakes or memory stores, `stack` a real database or service started for the test, `live` the real server or device a person uses. A scenario tagged `@proof:live` (or `@proof:stack`) closes on matching evidence only under the lint rule `proof-level`
    #[arg(long, value_parser = crate::cli_error::closed_set(["package", "stack", "live"], |word| ProofLevel::parse(word).ok_or("expected one of: package, stack, live")), value_name = "LEVEL")]
    pub proof: Option<ProofLevel>,
    /// The host or device and the build the run was on (for example `gift-amd64b, serve image sha256:…`): one non-blank line, required for `--proof live` and refused for the other levels. Canon records it and does not check it; the reviewer does
    #[arg(long, value_name = "TEXT")]
    pub environment: Option<String>,
    /// Verification check method (`test`, `simulation`, `model-check` or `proof`). Formal methods bind `--model-path` by sha256 so model edits stale this evidence
    #[arg(long, value_parser = crate::cli_error::closed_set(["test", "simulation", "model-check", "proof"], |word| EvidenceCheckKind::parse_cli(word).ok_or("expected one of: test, simulation, model-check, proof")), value_name = "KIND")]
    pub check_kind: Option<EvidenceCheckKind>,
    /// Formal verification tool identifier (for example `quint`, `apalache`, `lean4`), required with `--check-kind simulation|model-check|proof`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_tool: Option<String>,
    /// Repository-relative `/`-separated path to the formal model or proof file; canon hashes its bytes into `check.model_digest`
    #[arg(long, value_name = "PATH")]
    pub model_path: Option<String>,
    /// Checked property or invariant name, required with `--check-kind simulation|model-check`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_property: Option<String>,
    /// Proven theorem name, required with `--check-kind proof`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_theorem: Option<String>,
    /// Number of traces sampled (`--check-kind simulation` only)
    #[arg(long, value_name = "N", value_parser = crate::cli::safe_min1)]
    pub check_samples: Option<u64>,
    /// Maximum steps per trace (`--check-kind simulation` only)
    #[arg(long, value_name = "N", value_parser = crate::cli::safe_min1)]
    pub check_max_steps: Option<u64>,
    /// Deterministic RNG seed (`--check-kind simulation` only)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_seed: Option<String>,
    /// Exploration depth or parameter bound (`--check-kind model-check` only)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_bound: Option<String>,
    /// Axiom depended on by a proof (`--check-kind proof` only; repeatable)
    #[arg(long = "check-axiom", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_axioms: Vec<String>,
    /// Explicit assumption relied on by a formal check (`simulation`, `model-check`, or `proof`; repeatable)
    #[arg(long = "check-assumption", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_assumptions: Vec<String>,
    /// Reference to an implementation witness or replay check (`--check-kind proof` only)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub check_replay_ref: Option<String>,
    /// Set by `evidence add-all`, never on the command line of `evidence add`
    #[arg(skip)]
    pub all_scenarios: bool,
    /// Set by `evidence add-all --from-ci`
    #[arg(skip)]
    pub from_ci: bool,
    /// Per-file size limit for the artifact store (.canon/artifacts/sha256/), in MiB; a larger bound file is refused
    #[arg(long, value_name = "N", default_value_t = canon_gate::DEFAULT_MAX_ARTIFACT_MIB, value_parser = crate::cli::safe_min1)]
    pub max_artifact_mib: u64,
    /// Attest anyway while a subject this record attests for has a brief awaiting the human's answer (one line of text, recorded on the record with --actor)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub override_reason: Option<String>,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub promote: PromoteArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `evidence add-all`: one record per scenario that owns a case of the reports.
#[derive(Debug, Args)]
pub struct EvidenceAddAllArgs {
    /// Spec corpus id whose scenarios the cases belong to. Must name a spec root configured in canon.yaml (SPEC_ROOT_NOT_FOUND)
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// What CLASS of evidence is attested to (test-run, review, ...); default `test-run`
    #[arg(long, value_name = "CLASS")]
    pub class: Option<String>,
    /// The reference a reader can resolve: a command line, commit sha, or report path (default: the --report paths, comma-separated). NEVER run or resolved by canon
    #[arg(long = "ref", value_name = "TEXT")]
    pub evidence_ref: Option<String>,
    /// Verification judgment (faithful / not-applicable / divergent) for every record; without it each record's verification is derived from its bound cases (any failed: divergent; a skipped case and none failed: not-applicable; else faithful). An explicit faithful over a failed or skipped case is refused
    #[arg(long, value_parser = crate::evidence::verdict_parser(), value_name = "VERDICT")]
    pub verification: Option<EvidenceVerdict>,
    /// One line of text recorded on every record. The white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub summary: Option<String>,
    /// The real captured output backing --summary (requires --summary; scanned for fabrication markers)
    #[arg(long, value_name = "TEXT")]
    pub command_result: Option<String>,
    /// RunId (ULID) of the run that produced this evidence
    #[arg(long = "run", value_parser = crate::dispatch::parse_run_id, value_name = "RUN_ID")]
    pub run_id: Option<RunId>,
    /// A path pattern from the repository root (src/, src/**) or effect:<kebab-slug>; persisted as surface_ref on every record
    #[arg(long = "surface-ref", value_parser = crate::evidence::accept_surface_ref, value_name = "PATH_OR_EFFECT")]
    pub surface_ref: Vec<String>,
    /// The attesting actor's id (recorded as the attestation's author). One line of text: the white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long = "actor", default_value = "canon", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// The attesting role; `canon gate promote` derives its run_seq partition key from it. Default: the declared role (--as / CANON_ROLE); required when none is declared
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The attesting session (recorded as actor.session_id): `--session`, else the CANON_SESSION environment variable, else the harness's own (PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set). A value that differs from the harness's is refused
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// EXPERIMENTAL: bind a file to one record of the batch, as `<scenario-id>=<path>`; repeatable; must be inside the repo
    #[arg(long = "artifact", value_name = "PATH")]
    pub artifacts: Vec<PathBuf>,
    /// The test report to split by scenario, `junit:<path>`, `cucumber:<path>` or `swift-testing:<path>`; repeatable
    #[arg(long = "report", value_name = "FORMAT:PATH", value_parser = crate::evidence_attach::parse_report_spec)]
    pub reports: Vec<(canon_model::ReportFormat, PathBuf)>,
    /// Where the code under test ran (`package`, `stack` or `live`; default `package`): `package` is a test inside one package against fakes or memory stores, `stack` a real database or service started for the test, `live` the real server or device a person uses. On every record. A scenario tagged `@proof:live` (or `@proof:stack`) closes on matching evidence only under the lint rule `proof-level`
    #[arg(long, value_parser = crate::cli_error::closed_set(["package", "stack", "live"], |word| ProofLevel::parse(word).ok_or("expected one of: package, stack, live")), value_name = "LEVEL")]
    pub proof: Option<ProofLevel>,
    /// The host or device and the build the run was on (for example `gift-amd64b, serve image sha256:…`): one non-blank line, required for `--proof live` and refused for the other levels. Canon records it and does not check it; the reviewer does
    #[arg(long, value_name = "TEXT")]
    pub environment: Option<String>,
    /// Record the batch as a CI run (the `ci` block of every record, from the GitHub Actions environment; needs --ref). Refused outside CI (CI_ENV_REQUIRED) and on a work tree that differs from HEAD (CI_WORKTREE_CONFLICT)
    #[arg(long)]
    pub from_ci: bool,
    /// Per-file size limit for the artifact store (.canon/artifacts/sha256/), in MiB; a larger bound file is refused
    #[arg(long, value_name = "N", default_value_t = canon_gate::DEFAULT_MAX_ARTIFACT_MIB, value_parser = crate::cli::safe_min1)]
    pub max_artifact_mib: u64,
    /// Attest anyway while a subject this record attests for has a brief awaiting the human's answer (one line of text, recorded on the record with --actor)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub override_reason: Option<String>,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub promote: PromoteArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

impl EvidenceAddAllArgs {
    /// The `evidence add` run this batch is: every scenario that owns a case of the reports, nothing else named.
    pub fn into_add(self) -> EvidenceAddArgs {
        EvidenceAddArgs {
            task_id: None,
            project_id: self.project_id,
            class: self.class,
            evidence_ref: self.evidence_ref,
            verification: self.verification,
            validation: None,
            summary: self.summary,
            command_result: self.command_result,
            scenario_id: None,
            run_id: self.run_id,
            surface_ref: self.surface_ref,
            actor_id: self.actor_id,
            role: self.role,
            session_id: self.session_id,
            approver: None,
            approval_role: None,
            signature_file: None,
            approval_at: None,
            approval_meaning: "approval".to_string(),
            fingerprint: None,
            idempotency_key: None,
            rev: self.rev,
            artifacts: self.artifacts,
            reports: self.reports,
            report_cases: Vec::new(),
            test_file: None,
            proof: self.proof,
            environment: self.environment,
            check_kind: None,
            check_tool: None,
            model_path: None,
            check_property: None,
            check_theorem: None,
            check_samples: None,
            check_max_steps: None,
            check_seed: None,
            check_bound: None,
            check_axioms: Vec::new(),
            check_assumptions: Vec::new(),
            check_replay_ref: None,
            all_scenarios: true,
            from_ci: self.from_ci,
            max_artifact_mib: self.max_artifact_mib,
            override_reason: self.override_reason,
            workflow_tag: self.workflow_tag,
            promote: self.promote,
            repo: self.repo,
            json: self.json,
        }
    }
}

/// The flags of `evidence audit`: an external evaluator's re-audit of one scenario.
#[derive(Debug, Args)]
pub struct EvidenceAuditArgs {
    /// The re-audited scenario (`<area>.<surface>.<nn>`)
    #[arg(id = "scenario", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Spec corpus id of the scenario. Required only when canon.yaml configures more than one spec root; refused (SPEC_ROOT_NOT_FOUND) when it names none
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// The reference a reader can resolve: a command line, commit sha, or report path. NEVER run or resolved by canon
    #[arg(long = "ref", value_name = "TEXT")]
    pub evidence_ref: String,
    /// One line of text (scanned for fabrication markers). The white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub summary: Option<String>,
    /// The real captured output backing --summary (requires --summary; scanned for fabrication markers)
    #[arg(long, value_name = "TEXT")]
    pub command_result: Option<String>,
    /// RunId (ULID) of the run that produced this evidence
    #[arg(long = "run", value_parser = crate::dispatch::parse_run_id, value_name = "RUN_ID")]
    pub run_id: Option<RunId>,
    /// The attesting actor's id (recorded as the attestation's author). One line of text: the white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long = "actor", default_value = "canon", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// The attesting role; `canon gate promote` derives its run_seq partition key from it. Default: the declared role (--as / CANON_ROLE); required when none is declared
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The attesting session (recorded as actor.session_id): `--session`, else the CANON_SESSION environment variable, else the harness's own (PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set). A value that differs from the harness's is refused
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// EXPERIMENTAL: bind any file (trace, log, report) by sha256; repeatable; must be inside the repo
    #[arg(long = "artifact", value_name = "PATH")]
    pub artifacts: Vec<PathBuf>,
    /// EXPERIMENTAL: bind and parse a test report, `junit:<path>`, `cucumber:<path>` or `swift-testing:<path>`; repeatable
    #[arg(long = "report", value_name = "FORMAT:PATH", value_parser = crate::evidence_attach::parse_report_spec)]
    pub reports: Vec<(canon_model::ReportFormat, PathBuf)>,
    /// EXPERIMENTAL: also bind this report case (a Rust test: its function name); repeatable
    #[arg(long = "report-case", value_name = "NAME")]
    pub report_cases: Vec<String>,
    /// Per-file size limit for the artifact store (.canon/artifacts/sha256/), in MiB; a larger bound file is refused
    #[arg(long, value_name = "N", default_value_t = canon_gate::DEFAULT_MAX_ARTIFACT_MIB, value_parser = crate::cli::safe_min1)]
    pub max_artifact_mib: u64,
    /// Refused (EVIDENCE_ARGUMENT_CONFLICT): an audit re-checks a scenario and proves no level
    #[arg(long, value_parser = crate::cli_error::closed_set(["package", "stack", "live"], |word| ProofLevel::parse(word).ok_or("expected one of: package, stack, live")), value_name = "LEVEL")]
    pub proof: Option<ProofLevel>,
    /// Refused (EVIDENCE_ARGUMENT_CONFLICT): an audit names no environment
    #[arg(long, value_name = "TEXT")]
    pub environment: Option<String>,
    /// The external evaluator that re-audited the scenario (canon never runs it)
    #[arg(long = "evaluator", value_name = "EVALUATOR_ID")]
    pub evaluator_id: String,
    /// The evaluator's version
    #[arg(long, value_name = "TEXT")]
    pub evaluator_version: String,
    /// sha256 of the evaluator (64 lowercase hex)
    #[arg(long, value_name = "DIGEST")]
    pub evaluator_digest: String,
    /// confirmed / refuted / indeterminate; the record's verdict follows it (confirmed → faithful, refuted → divergent, indeterminate → not-applicable)
    #[arg(long, value_parser = ["confirmed", "refuted", "indeterminate"], value_name = "RESULT")]
    pub audit_result: String,
    /// Attest anyway while a subject this record attests for has a brief awaiting the human's answer (one line of text, recorded on the record with --actor)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub override_reason: Option<String>,
    #[command(flatten)]
    pub promote: PromoteArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
