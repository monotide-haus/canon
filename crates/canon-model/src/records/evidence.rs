//! The evidence record: verdict, approval, attachments, CI run, audit and proof level.

#[cfg(doc)]
use super::{Run, Scenario, StatusOverride};
use super::{WaivedViolation, deserialize_sha256_hex, is_false, present_value};
use crate::approval::{DsseEnvelope, RetiredApproval};
use crate::envelope::{Actor, CanonRecord, Envelope, PassedRefusal, RecordActivity, RecordKind};
use crate::ids::{ProjectId, RoleId, RunId, ScenarioId, Sha, SpecDigest, TaskId, TotalOrder};
use crate::provenance::EvidenceJudgmentKind;
use crate::trust::{FlaggedOverlay, TrustLifecycle};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The three-way verdict an evidence record carries. `Divergent` is an
/// explicit third value rather than "no record exists" — the donor
/// parity harness represents non-faithful as *absence* of a
/// design-review/code-review record, which works for a directory-scanned
/// ledger but not for a single, standalone canon record whose own
/// `Deserialize` must always succeed or fail on its own — so canon makes
/// the state explicit instead of leaning on record-absence.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceVerdict {
    Faithful,
    NotApplicable,
    Divergent,
}

/// An approval attestation attached to an [`EvidenceRecord`].
///
/// `verified` is retained only as a non-authoritative display field for wire
/// compatibility. Gate decisions MUST reverify `signature` over the canonical
/// artifact-bound payload and MUST ignore this bit and process environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceApproval {
    pub approver: String,
    pub role: RoleId,
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub verified: bool,
    /// Legacy armored SSH signature (retired in 0.58b; deserialized only for migration and refused by gate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Durable Ed25519 DSSE 1.0.2 envelope verified offline by `canon gate check` (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    /// Retired pre-0.58b SSH signature metadata written by `canon migrate` (zero credit, 0.58b F2/F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredApproval>,
    /// Operation ULID linking this signed approval to its `digital signature validation` preservation event (0.58b F6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// Subject and artifact binding covered by the signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_sha: Option<Sha>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<RunId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
}

/// The machine-readable test-report formats `canon evidence add
/// --report` parses (experimental evidence binding). Canon never runs a
/// test; it reads the report the team's own runner already wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReportFormat {
    /// JUnit XML — emitted or convertible from nearly every ecosystem.
    Junit,
    /// Cucumber JSON — Gherkin runners; scenario tags travel in it.
    Cucumber,
    /// Swift Testing's JSON-lines event stream (`swift test
    /// --experimental-event-stream-output <path>`): the scenario id is
    /// read from a test's display name, else its function name.
    SwiftTesting,
}

/// The outcome a parsed report records for the case an attachment names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReportOutcome {
    Passed,
    Failed,
    Skipped,
}

/// A file an [`EvidenceRecord`] is bound to (experimental evidence
/// binding). Canon reads the file when the evidence is added — it never
/// executes anything — and records what it found: the bytes' sha256, and
/// for a parsed report the case it matched and that case's outcome. The
/// digest lets a reviewer later confirm exactly which file backed the
/// claim; an attachment with no `format` is an opaque artifact (a trace,
/// screenshots, an agent QA log) bound by digest alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceAttachment {
    /// Repository-relative path, `/`-separated, as read at attestation.
    pub path: String,
    /// 64 lowercase hex characters: sha256 over the file's bytes.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ReportFormat>,
    /// The report case this evidence was matched to (parsed reports only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<ReportOutcome>,
    /// Repository-relative `/`-separated source test file bound to this report case (additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_file: Option<String>,
    /// Concrete test function, case, or scenario-id token verified verbatim in `test_file` at bind time (additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_symbol: Option<String>,
}

/// The CI run that produced a batch of evidence (`canon evidence add-all
/// --from-ci`, 0.40): the identity the CI environment
/// variables claim, and what each bound report held. A CLAIM, not proof:
/// canon reads environment variables, and nothing signs them. `provider`
/// is a string so a later version's provider is readable here (a closed
/// enum would make a record of a newer provider unreadable). Every
/// record of one batch carries the same value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CiRun {
    /// The CI provider, today `github-actions`.
    pub provider: String,
    /// The provider's run number (`GITHUB_RUN_ID`).
    pub run: String,
    /// The attempt of that run (`GITHUB_RUN_ATTEMPT`); a re-run raises it.
    pub attempt: u64,
    /// The run's address: `<server>/<repository>/actions/runs/<run>/attempts/<attempt>`.
    pub url: String,
    /// The repository the run belongs to (`GITHUB_REPOSITORY`).
    pub repository: String,
    /// The commit the CI says it ran on (`GITHUB_SHA`), as given. It may differ from
    /// the record's `evidence_sha` (a pull request run that checks out the PR head).
    pub sha: String,
    /// `GITHUB_WORKFLOW`, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// `GITHUB_JOB`, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// One entry per bound report file, including one no scenario matched a case of.
    pub reports: Vec<CiReport>,
}

/// Where the code under test ran (0.56): the closed, ordered set `package < stack < live`.
/// `package` is a test inside one package against fakes or memory stores, `stack` a real
/// database or service started for the test, `live` the installation a person uses. A scenario
/// tagged `@proof:<level>` and a record written with `--proof <level>` both carry one; a repo
/// cannot replace the set, because the order, the default and the `live`-only rules depend on it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ProofLevel {
    Package,
    Stack,
    Live,
}

impl ProofLevel {
    /// Every level, weakest first.
    pub const ALL: [ProofLevel; 3] = [ProofLevel::Package, ProofLevel::Stack, ProofLevel::Live];

    /// What an absent `@proof` tag or `proof` field means.
    pub const DEFAULT: ProofLevel = ProofLevel::Package;

    pub fn as_str(self) -> &'static str {
        match self {
            ProofLevel::Package => "package",
            ProofLevel::Stack => "stack",
            ProofLevel::Live => "live",
        }
    }

    /// The level named `name`, `None` outside the closed set.
    pub fn parse(name: &str) -> Option<ProofLevel> {
        ProofLevel::ALL.into_iter().find(|l| l.as_str() == name)
    }

    /// The set as `package|stack|live`, for a refusal's message.
    pub fn allowed() -> String {
        ProofLevel::ALL
            .iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("|")
    }
}

impl CiRun {
    /// How many cases ran: `passed + failed` over every report. A skipped case did not run.
    pub fn cases_run(&self) -> u64 {
        self.reports.iter().map(CiReport::ran).sum()
    }
}

/// One report file of a [`CiRun`] and the cases it held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CiReport {
    /// Repository-relative path, `/`-separated.
    pub path: String,
    /// 64 lowercase hex characters: sha256 over the report's bytes.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub sha256: String,
    pub format: ReportFormat,
    /// Cases of the report that passed (every case counts, with or without a scenario id).
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
}

impl CiReport {
    /// `passed + failed`: the cases that ran.
    pub fn ran(&self) -> u64 {
        self.passed + self.failed
    }
}

/// What an external evaluator concluded when it re-audited a scenario's
/// declared success (0.15 D3). `Indeterminate` is a real outcome — the
/// evaluator ran and could not decide — never an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AuditResult {
    /// The evaluator re-checked the requirement and the declared success holds.
    Confirmed,
    /// The evaluator found the declared success false (a counterexample).
    Refuted,
    /// The evaluator ran but could not decide either way.
    Indeterminate,
}

impl AuditResult {
    /// This result's wire string — the value `#[serde(rename_all =
    /// "kebab-case")]` produces, exposed for diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            AuditResult::Confirmed => "confirmed",
            AuditResult::Refuted => "refuted",
            AuditResult::Indeterminate => "indeterminate",
        }
    }
}

/// An external evaluator's re-audit of a scenario (0.15 D3), carried on
/// an [`EvidenceRecord`] written by `canon evidence audit`.
/// Canon never generates or runs the audit; it records which evaluator
/// ran (id, version, and the sha256 of the evaluator itself) and what it
/// concluded. A record carrying this is an AUDITED outcome and is folded
/// apart from declared evidence: it never becomes a scenario's latest
/// declared verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceAudit {
    pub evaluator_id: String,
    pub evaluator_version: String,
    /// 64 lowercase hex characters: sha256 of the evaluator (its binary,
    /// image, or prompt bundle), as the evaluator's operator reports it.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub evaluator_digest: String,
    pub result: AuditResult,
}

/// The accountable waiver an attestation was let through under, when
/// `canon evidence add` refused it because a subject it attests for has
/// an enforced, unapproved brief (0.16 M7) and the operator passed
/// `--override-reason`. [`StatusOverride`]'s shape without `to`: an
/// attestation moves no status. `waived` lists the refusals it let
/// through as `(unreviewed-promotion, <subject id>)`, the pair the ship
/// guard's brief check prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BriefOverride {
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// Exactly the brief refusals this waiver let through, sorted.
    pub waived: Vec<WaivedViolation>,
    /// Who waived it.
    pub actor: Actor,
}

/// The verification method carried on an [`EvidenceRecord`] (`check` field).
///
/// Additive and tagged by `kind` (`test`, `simulation`, `model_check`, or `proof`).
/// Existing records without `check` deserialize with `check: None`, equivalent to a plain `test`
/// check, while preserving the separate `verification` (`EvidenceVerdict`) and `proof`
/// (`ProofLevel`) fields unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EvidenceCheck {
    /// Standard software test check (equivalent to omitting `check`).
    Test,
    /// Randomized state-machine simulation (for example Quint Rust simulator).
    Simulation {
        /// Tool identifier (for example `quint`).
        tool: String,
        /// Repository-relative `/`-separated path to the formal model file.
        model_path: String,
        /// 64 lowercase hex characters: sha256 over the model file's bytes at attestation.
        #[serde(deserialize_with = "deserialize_sha256_hex")]
        model_digest: String,
        /// Checked property or invariant name.
        property: String,
        /// Number of traces sampled, when reported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        samples: Option<u64>,
        /// Maximum steps per trace, when reported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_steps: Option<u64>,
        /// Deterministic RNG seed, when reported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<String>,
        /// Explicit assumptions the simulation relies on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assumptions: Vec<String>,
    },
    /// Bounded or explicit-state model checking (for example Apalache or TLC).
    ModelCheck {
        /// Tool identifier (for example `apalache` or `tlc`).
        tool: String,
        /// Repository-relative `/`-separated path to the formal model file.
        model_path: String,
        /// 64 lowercase hex characters: sha256 over the model file's bytes at attestation.
        #[serde(deserialize_with = "deserialize_sha256_hex")]
        model_digest: String,
        /// Checked property or invariant name.
        property: String,
        /// Exploration depth or parameter bound, when reported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bound: Option<String>,
        /// Explicit assumptions the model check relies on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assumptions: Vec<String>,
    },
    /// Machine-checked mathematical proof (for example Lean 4).
    Proof {
        /// Tool identifier (for example `lean4`).
        tool: String,
        /// Repository-relative `/`-separated path to the proof or model file.
        model_path: String,
        /// 64 lowercase hex characters: sha256 over the model file's bytes at attestation.
        #[serde(deserialize_with = "deserialize_sha256_hex")]
        model_digest: String,
        /// Proven theorem name.
        theorem: String,
        /// Axioms depended on by the theorem (for example `#print axioms`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        axioms: Vec<String>,
        /// Explicit assumptions the proof relies on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assumptions: Vec<String>,
        /// Reference to an implementation witness or replay check, when applicable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replay_ref: Option<String>,
    },
}

/// Discriminant of [`EvidenceCheck`], used by CLI flag parsing and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceCheckKind {
    Test,
    Simulation,
    ModelCheck,
    Proof,
}

impl EvidenceCheckKind {
    /// Every check kind, weakest to strongest.
    pub const ALL: [EvidenceCheckKind; 4] = [
        EvidenceCheckKind::Test,
        EvidenceCheckKind::Simulation,
        EvidenceCheckKind::ModelCheck,
        EvidenceCheckKind::Proof,
    ];

    /// Wire string matching [`EvidenceCheck`]'s `kind` tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            EvidenceCheckKind::Test => "test",
            EvidenceCheckKind::Simulation => "simulation",
            EvidenceCheckKind::ModelCheck => "model_check",
            EvidenceCheckKind::Proof => "proof",
        }
    }

    /// Kebab-case CLI flag spelling (`test`, `simulation`, `model-check`, `proof`).
    pub const fn cli_str(self) -> &'static str {
        match self {
            EvidenceCheckKind::Test => "test",
            EvidenceCheckKind::Simulation => "simulation",
            EvidenceCheckKind::ModelCheck => "model-check",
            EvidenceCheckKind::Proof => "proof",
        }
    }

    /// Parse a CLI flag value (`test`, `simulation`, `model-check`, `proof`).
    pub fn parse_cli(name: &str) -> Option<EvidenceCheckKind> {
        EvidenceCheckKind::ALL
            .into_iter()
            .find(|kind| kind.cli_str() == name)
    }
}

impl EvidenceCheck {
    /// The discriminant of this check.
    pub const fn kind(&self) -> EvidenceCheckKind {
        match self {
            Self::Test => EvidenceCheckKind::Test,
            Self::Simulation { .. } => EvidenceCheckKind::Simulation,
            Self::ModelCheck { .. } => EvidenceCheckKind::ModelCheck,
            Self::Proof { .. } => EvidenceCheckKind::Proof,
        }
    }

    /// Whether this check binds a formal model file (`simulation`, `model_check`, or `proof`).
    pub const fn is_formal(&self) -> bool {
        !matches!(self, Self::Test)
    }

    /// The tool name, for formal checks.
    pub fn tool(&self) -> Option<&str> {
        match self {
            Self::Test => None,
            Self::Simulation { tool, .. }
            | Self::ModelCheck { tool, .. }
            | Self::Proof { tool, .. } => Some(tool.as_str()),
        }
    }

    /// The repository-relative model file path, for formal checks.
    pub fn model_path(&self) -> Option<&str> {
        match self {
            Self::Test => None,
            Self::Simulation { model_path, .. }
            | Self::ModelCheck { model_path, .. }
            | Self::Proof { model_path, .. } => Some(model_path.as_str()),
        }
    }

    /// The recorded sha256 digest of the model file, for formal checks.
    pub fn model_digest(&self) -> Option<&str> {
        match self {
            Self::Test => None,
            Self::Simulation { model_digest, .. }
            | Self::ModelCheck { model_digest, .. }
            | Self::Proof { model_digest, .. } => Some(model_digest.as_str()),
        }
    }

    /// The property or theorem name verified by this check (`None` for `Test`).
    pub fn property_name(&self) -> Option<&str> {
        match self {
            Self::Test => None,
            Self::Simulation { property, .. } | Self::ModelCheck { property, .. } => {
                Some(property.as_str())
            }
            Self::Proof { theorem, .. } => Some(theorem.as_str()),
        }
    }

    /// Explicit assumptions declared by this check (empty for `Test`).
    pub fn assumptions(&self) -> &[String] {
        match self {
            Self::Test => &[],
            Self::Simulation { assumptions, .. }
            | Self::ModelCheck { assumptions, .. }
            | Self::Proof { assumptions, .. } => assumptions.as_slice(),
        }
    }
}

/// The evidence-integrity spec's own record kind: the candidate shape
/// [`crate::evidence::validate_evidence`] validates. Carries whichever
/// join keys are relevant to what it attests (join-spine `task_id`
/// row: task ↔ evidence ↔ trajectory). `project_id` is OPTIONAL
/// (design D6: real records may exist via `canon gate promote` before
/// every producer is project-aware). The native trust/evidence fields are
/// the home for what were `canon-gate`-owned raw-JSON companions (design
/// D9), and `approval` is the explicit accountable attestation for this
/// phase. Each companion reads THREE-way: a legitimately ABSENT key
/// deserializes to `None`/empty (the documented safe default —
/// `canon-gate` still owns what that default MEANS per field, e.g.
/// absent `lifecycle` = draft), a PRESENT well-formed value deserializes
/// typed, and a PRESENT malformed value fails this whole record's
/// `Deserialize` — never silently collapsed to absent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceRecord {
    #[serde(flatten)]
    pub envelope: Envelope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_id: Option<ScenarioId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<RunId>,
    /// Legacy pre-0.58a verdict (gen 1 only; reads as `verification`). Absent on gen 2+ records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<EvidenceVerdict>,
    /// 0.58a verification judgment (gen 2+, mutually exclusive with `validation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<EvidenceVerdict>,
    /// 0.58a validation judgment (gen 2+, mutually exclusive with `verification`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<EvidenceVerdict>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub lifecycle: Option<TrustLifecycle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub flagged: Option<FlaggedOverlay>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub evidence_sha: Option<Sha>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub run_seq: Option<TotalOrder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_ref: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<EvidenceApproval>,
    /// Files this evidence is bound to (experimental evidence binding;
    /// additive and skipped when empty, so unbound records are unchanged
    /// on the wire).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<EvidenceAttachment>,
    /// Present only on an audit record (`--kind audit`, 0.15 D3): the
    /// external evaluator and its result. Additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<EvidenceAudit>,
    /// Present only on a record attested under `--override-reason` while
    /// a subject it attests for had an enforced, unapproved brief (0.16
    /// M7). Additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_override: Option<BriefOverride>,
    /// The git tree id of the code the writing command saw (0.28 D7b):
    /// the working tree for the default `HEAD`, the commit's own code for
    /// an explicit rev; `.canon/`, spec roots and `code.exclude` are not
    /// part of it. Absent on a record written before 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    /// Whether the working tree's code differed from `HEAD`'s when this was
    /// written (0.28 D7b). Absent on a record written before 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_dirty: Option<bool>,
    /// The CI run that wrote this record (`--from-ci`, 0.40); absent on every
    /// record written another way and on a record written before 0.40.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub ci: Option<CiRun>,
    /// Where the code under test ran (0.56, `--proof`). Absent on a record written before 0.56
    /// and on an audit, and read as `package` ([`ProofLevel::DEFAULT`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ProofLevel>,
    /// The host or device and the build the run was on (0.56, `--environment`): one line of free
    /// text, required for `--proof live`. A claim: canon does not check it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The workflow version (`<id>@<version>`) the record was made in (0.58, `--workflow`): a tag that names where
    /// the record belongs and never settles the step. Absent on a record written without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The step of `workflow` (0.58, `--step`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The briefs edited after their approval while this was recorded (0.62.2): the code, the change and what changed.
    /// Skipped when empty, and an older canon ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approval_carried: Vec<PassedRefusal>,
    /// The digest of the steps its scenario had when this was recorded (0.68, [`Scenario::steps_digest`]): of the commit
    /// the call named, else of the files as they stood. The newest verification evidence of a scenario whose digest is not
    /// the one of the steps now is `stale-evidence`. Absent on a record of no scenario and on one written before 0.68,
    /// which are not judged; an older canon ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps_digest: Option<SpecDigest>,
    /// Formal or structured check metadata (`test`, `simulation`, `model_check`, or `proof`).
    /// Additive and omitted when absent so legacy records remain unchanged on the wire;
    /// distinct from `verification` (`EvidenceVerdict`) and `proof` (`ProofLevel`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub check: Option<EvidenceCheck>,
}

impl EvidenceRecord {
    /// Unchanged signature (s15 task 1.5: "keep existing callers
    /// working") — every field this constructor doesn't take defaults
    /// to `None`/empty, mirroring [`Run::new`]'s
    /// `injected_guidance: Vec::new()` precedent for an additive field
    /// no early caller needs to set. Use the `with_*` builders below to
    /// set them.
    /// Construct a verification evidence record. For gen 2+ envelopes stamps `verification`
    /// (and `activity: verification` when absent); for gen 1 legacy envelopes stamps `verdict`.
    pub fn new(
        mut envelope: Envelope,
        task_id: Option<TaskId>,
        scenario_id: Option<ScenarioId>,
        run_id: Option<RunId>,
        verdict: EvidenceVerdict,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Evidence);
        let is_legacy = envelope.schema < RecordKind::Evidence.schema_version();
        if !is_legacy && envelope.activity.is_none() {
            envelope.activity = Some(RecordActivity::Verification);
        }
        Self {
            envelope,
            project_id: None,
            task_id,
            scenario_id,
            run_id,
            verdict: is_legacy.then_some(verdict),
            verification: (!is_legacy).then_some(verdict),
            validation: None,
            lifecycle: None,
            flagged: None,
            evidence_sha: None,
            run_seq: None,
            surface_ref: Vec::new(),
            approval: None,
            attachments: Vec::new(),
            audit: None,
            brief_override: None,
            code_tree: None,
            worktree_dirty: None,
            ci: None,
            proof: None,
            environment: None,
            workflow: None,
            step: None,
            approval_carried: Vec::new(),
            steps_digest: None,
            check: None,
        }
    }

    /// Construct a 0.58a validation evidence record (`validation` + `activity: validation`).
    pub fn new_validation(
        mut envelope: Envelope,
        task_id: Option<TaskId>,
        scenario_id: Option<ScenarioId>,
        run_id: Option<RunId>,
        validation: EvidenceVerdict,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Evidence);
        envelope.activity = Some(RecordActivity::Validation);
        Self {
            envelope,
            project_id: None,
            task_id,
            scenario_id,
            run_id,
            verdict: None,
            verification: None,
            validation: Some(validation),
            lifecycle: None,
            flagged: None,
            evidence_sha: None,
            run_seq: None,
            surface_ref: Vec::new(),
            approval: None,
            attachments: Vec::new(),
            audit: None,
            brief_override: None,
            code_tree: None,
            worktree_dirty: None,
            ci: None,
            proof: None,
            environment: None,
            workflow: None,
            step: None,
            approval_carried: Vec::new(),
            steps_digest: None,
            check: None,
        }
    }

    /// Resolve this record's judgment kind and verdict across gen 1 (`verdict` -> Verification)
    /// and gen 2+ (`verification` or `validation`).
    pub fn judgment(&self) -> Option<(EvidenceJudgmentKind, EvidenceVerdict)> {
        if let Some(v) = self.verification {
            Some((EvidenceJudgmentKind::Verification, v))
        } else if let Some(v) = self.validation {
            Some((EvidenceJudgmentKind::Validation, v))
        } else {
            self.verdict
                .map(|v| (EvidenceJudgmentKind::Verification, v))
        }
    }

    /// Effective verdict value (verification, validation, or legacy `verdict`).
    pub fn effective_verdict(&self) -> EvidenceVerdict {
        self.judgment()
            .map_or(EvidenceVerdict::Divergent, |(_, v)| v)
    }

    /// Verification verdict (gen 2 `verification` or gen 1 `verdict`), `None` for validation records.
    pub fn verification_verdict(&self) -> Option<EvidenceVerdict> {
        if self.validation.is_some() {
            None
        } else {
            self.verification.or(self.verdict)
        }
    }

    /// Validation verdict (`None` for verification/legacy records).
    pub fn validation_verdict(&self) -> Option<EvidenceVerdict> {
        self.validation
    }
    /// The level this record proves at: its `proof`, `package` when it names none.
    pub fn proof_level(&self) -> ProofLevel {
        self.proof.unwrap_or(ProofLevel::DEFAULT)
    }

    /// Record where the code under test ran (0.56).
    pub fn with_proof(mut self, proof: ProofLevel, environment: Option<String>) -> Self {
        self.proof = Some(proof);
        self.environment = environment;
        self
    }

    /// Record the steps the scenario had ([`Self::steps_digest`]).
    pub fn with_steps_digest(mut self, digest: Option<SpecDigest>) -> Self {
        self.steps_digest = digest;
        self
    }

    /// Attach structured verification check metadata (`test`, `simulation`, `model_check`, or `proof`).
    pub fn with_check(mut self, check: EvidenceCheck) -> Self {
        self.check = Some(check);
        self
    }

    /// Record the code this evidence was recorded against (0.28 D7b).
    pub fn with_code(mut self, code_tree: impl Into<String>, worktree_dirty: bool) -> Self {
        self.code_tree = Some(code_tree.into());
        self.worktree_dirty = Some(worktree_dirty);
        self
    }

    /// Record the CI run this evidence came from (0.40).
    pub fn with_ci(mut self, ci: CiRun) -> Self {
        self.ci = Some(ci);
        self
    }

    pub fn with_project_id(mut self, project_id: ProjectId) -> Self {
        self.project_id = Some(project_id);
        self
    }

    pub fn with_lifecycle(mut self, lifecycle: TrustLifecycle) -> Self {
        self.lifecycle = Some(lifecycle);
        self
    }

    pub fn with_flagged(mut self, flagged: FlaggedOverlay) -> Self {
        self.flagged = Some(flagged);
        self
    }

    pub fn with_evidence_sha(mut self, evidence_sha: Sha) -> Self {
        self.evidence_sha = Some(evidence_sha);
        self
    }

    pub fn with_run_seq(mut self, run_seq: TotalOrder) -> Self {
        self.run_seq = Some(run_seq);
        self
    }

    pub fn with_surface_ref(mut self, surface_ref: Vec<String>) -> Self {
        self.surface_ref = surface_ref;
        self
    }
    pub fn with_approval(mut self, approval: EvidenceApproval) -> Self {
        self.approval = Some(approval);
        self
    }

    pub fn with_attachments(mut self, attachments: Vec<EvidenceAttachment>) -> Self {
        self.attachments = attachments;
        self
    }

    pub fn with_audit(mut self, audit: EvidenceAudit) -> Self {
        self.audit = Some(audit);
        if self.envelope.schema >= RecordKind::Evidence.schema_version() {
            self.envelope.activity = Some(RecordActivity::Audit);
        }
        self
    }

    pub fn with_brief_override(mut self, brief_override: BriefOverride) -> Self {
        self.brief_override = Some(brief_override);
        self
    }

    /// Tag the record with the workflow version and step it was made in (0.58).
    pub fn with_workflow_tag(
        mut self,
        workflow: impl Into<String>,
        step: impl Into<String>,
    ) -> Self {
        self.workflow = Some(workflow.into());
        self.step = Some(step.into());
        self
    }

    /// Whether this is an audited outcome rather than a declared one (gen 1: `audit` payload;
    /// gen 2+: `activity == audit`).
    pub fn is_audit(&self) -> bool {
        if self.envelope.schema >= RecordKind::Evidence.schema_version() {
            self.envelope.activity == Some(RecordActivity::Audit)
        } else {
            self.audit.is_some()
        }
    }
}

impl CanonRecord for EvidenceRecord {
    const KIND: RecordKind = RecordKind::Evidence;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};

    /// An attachment-bound record round-trips, an unbound one carries no
    /// `attachments` key at all (so every existing record's digest is
    /// unchanged), and a malformed sha256 fails the whole record rather
    /// than reading as an unbound attestation.
    #[test]
    fn evidence_attachments_round_trip_and_reject_a_malformed_digest() {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let unbound = EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse("a.b.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        assert!(
            serde_json::to_value(&unbound)
                .unwrap()
                .get("attachments")
                .is_none()
        );

        let bound = unbound.with_attachments(vec![EvidenceAttachment {
            path: "reports/junit.xml".into(),
            sha256: "a".repeat(64),
            format: Some(ReportFormat::Junit),
            case: Some("cart refuses out-of-stock".into()),
            outcome: Some(ReportOutcome::Passed),
            test_file: None,
            test_symbol: None,
        }]);
        let value = serde_json::to_value(&bound).unwrap();
        assert_eq!(value["attachments"][0]["format"], "junit");
        assert_eq!(value["attachments"][0]["outcome"], "passed");
        assert_eq!(
            serde_json::from_value::<EvidenceRecord>(value.clone()).unwrap(),
            bound
        );

        let mut bad = value;
        bad["attachments"][0]["sha256"] = serde_json::json!("not-a-digest");
        serde_json::from_value::<EvidenceRecord>(bad).unwrap_err();
    }

    round_trip_test!(
        evidence_record_round_trips,
        EvidenceRecord::new(
            envelope(RecordKind::Evidence),
            None,
            None,
            None,
            EvidenceVerdict::Faithful
        )
    );

    #[test]
    fn evidence_approval_is_additive_and_malformed_attestations_are_rejected() {
        let record = EvidenceRecord::new(
            envelope(RecordKind::Evidence),
            None,
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let legacy = serde_json::to_value(&record).unwrap();
        assert!(legacy.get("approval").is_none());
        assert!(
            serde_json::from_value::<EvidenceRecord>(legacy.clone())
                .unwrap()
                .approval
                .is_none()
        );
        let approval = EvidenceApproval {
            approver: "alice".to_string(),
            role: RoleId::parse("human").unwrap(),
            at: record.envelope.at,
            verified: false,
            signature: None,
            envelope: None,
            retired: None,
            operation_id: None,
            subject: None,
            project_id: None,
            artifact_sha: None,
            run_id: None,
            surface: Vec::new(),
            effects: Vec::new(),
        };
        let approved = record.with_approval(approval.clone());
        let approved_json = serde_json::to_value(&approved).unwrap();
        assert_eq!(
            serde_json::from_value::<EvidenceRecord>(approved_json)
                .unwrap()
                .approval,
            Some(approval)
        );
        for malformed in [
            serde_json::json!({"approver": "alice", "role": "human"}),
            serde_json::json!({"approver": "alice", "role": "Bad Role", "at": "2026-10-01T00:00:00Z"}),
            serde_json::json!({"approver": "alice", "role": "human", "at": "not-a-time"}),
            serde_json::json!({"approver": 7, "role": "human", "at": "2026-10-01T00:00:00Z"}),
        ] {
            let mut candidate = legacy.clone();
            candidate["approval"] = malformed;
            serde_json::from_value::<EvidenceRecord>(candidate).unwrap_err();
        }
    }

    #[test]
    fn evidence_record_with_no_native_fields_deserializes_to_defaults() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
        });
        let record: EvidenceRecord = serde_json::from_value(json).expect(
            "a pre-s15 EvidenceRecord with none of the five native fields must still deserialize",
        );
        assert!(record.project_id.is_none());
        assert!(record.lifecycle.is_none());
        assert!(record.flagged.is_none());
        assert!(record.evidence_sha.is_none());
        assert!(record.run_seq.is_none());
        assert!(record.surface_ref.is_empty());
    }

    #[test]
    fn evidence_record_with_present_but_garbage_flagged_fails_to_deserialize() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
            "flagged": {"not_a_valid_flagged_shape": true},
        });
        assert!(
            serde_json::from_value::<EvidenceRecord>(json).is_err(),
            "a present-but-malformed `flagged` must fail deserialize, never silently default to absent"
        );
    }

    #[test]
    fn evidence_record_with_an_explicit_null_native_field_fails_to_deserialize() {
        // A present `null` is present-but-malformed, NOT absent: it must
        // fail the record, never silently read as the absent default —
        // otherwise `"flagged": null` would be a silent flag-clear that
        // dodges the human-only ratchet (design D9 / R3).
        let at = serde_json::to_value(Utc::now()).unwrap();
        for field in ["lifecycle", "flagged", "evidence_sha", "run_seq"] {
            let mut obj = serde_json::json!({
                "schema": 1,
                "kind": "evidence",
                "at": at,
                "actor": {"agent_id": "codex-cli", "role": "implementer"},
                "verdict": "faithful",
            });
            obj[field] = serde_json::Value::Null;
            assert!(
                serde_json::from_value::<EvidenceRecord>(obj).is_err(),
                "a present `{field}: null` must fail deserialize, never collapse to the absent default"
            );
        }
    }

    #[test]
    fn proof_levels_are_the_closed_ordered_set_package_stack_live() {
        assert!(ProofLevel::Package < ProofLevel::Stack && ProofLevel::Stack < ProofLevel::Live);
        assert_eq!(ProofLevel::DEFAULT, ProofLevel::Package);
        assert_eq!(ProofLevel::allowed(), "package|stack|live");
        for level in ProofLevel::ALL {
            assert_eq!(ProofLevel::parse(level.as_str()), Some(level));
        }
        for outside in ["bogus", "Live", "", "live "] {
            assert_eq!(ProofLevel::parse(outside), None, "{outside:?}");
        }
    }

    #[test]
    fn a_record_without_proof_reads_as_package_and_stays_byte_identical() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
        });
        let record: EvidenceRecord = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(record.proof_level(), ProofLevel::Package);
        assert_eq!(serde_json::to_value(&record).unwrap(), json);

        let live = record.with_proof(ProofLevel::Live, Some("gift-amd64b".to_string()));
        let written = serde_json::to_value(&live).unwrap();
        assert_eq!(written["proof"], "live");
        assert_eq!(written["environment"], "gift-amd64b");
        let back: EvidenceRecord = serde_json::from_value(written).unwrap();
        assert_eq!(back, live);
    }

    #[test]
    fn a_record_with_a_proof_outside_the_set_fails_to_deserialize() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
            "proof": "sometimes",
        });
        serde_json::from_value::<EvidenceRecord>(json).unwrap_err();
    }

    #[test]
    fn evidence_check_variants_round_trip_without_colliding_with_verification_or_proof() {
        let digest = "a".repeat(64);
        let cases = vec![
            (EvidenceCheck::Test, "test"),
            (
                EvidenceCheck::Simulation {
                    tool: "quint".to_string(),
                    model_path: "models/hold.qnt".to_string(),
                    model_digest: digest.clone(),
                    property: "inv_no_silent_hijack".to_string(),
                    samples: Some(10_000),
                    max_steps: Some(15),
                    seed: Some("0x144f64c".to_string()),
                    assumptions: vec!["bounded_actors".to_string()],
                },
                "simulation",
            ),
            (
                EvidenceCheck::ModelCheck {
                    tool: "apalache".to_string(),
                    model_path: "models/hold.qnt".to_string(),
                    model_digest: digest.clone(),
                    property: "inv_safety".to_string(),
                    bound: Some("length=10".to_string()),
                    assumptions: vec!["finite_domain".to_string()],
                },
                "model_check",
            ),
            (
                EvidenceCheck::Proof {
                    tool: "lean4".to_string(),
                    model_path: "proofs/Lease/Proofs.lean".to_string(),
                    model_digest: digest,
                    theorem: "lease_exclusivity".to_string(),
                    axioms: vec!["propext".to_string(), "Quot.sound".to_string()],
                    assumptions: vec!["monotonic_clock".to_string()],
                    replay_ref: Some("proofs/Lease/Wire.lean".to_string()),
                },
                "proof",
            ),
        ];

        for (check, expected_kind) in cases {
            let record = EvidenceRecord::new(
                envelope(RecordKind::Evidence),
                None,
                Some(ScenarioId::parse("works.hold.01").unwrap()),
                None,
                EvidenceVerdict::Faithful,
            )
            .with_proof(ProofLevel::Stack, None)
            .with_check(check);

            let json = serde_json::to_value(&record).unwrap();
            assert_eq!(json["verification"], "faithful");
            assert_eq!(json["proof"], "stack");
            assert_eq!(json["check"]["kind"], expected_kind);
            let round_tripped: EvidenceRecord = serde_json::from_value(json).unwrap();
            assert_eq!(round_tripped, record);
            assert_eq!(
                round_tripped
                    .check
                    .as_ref()
                    .map(EvidenceCheck::kind)
                    .map(EvidenceCheckKind::as_str),
                Some(expected_kind)
            );
        }
    }

    #[test]
    fn evidence_check_is_additive_and_rejects_null_or_malformed_digest() {
        let base = EvidenceRecord::new(
            envelope(RecordKind::Evidence),
            None,
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let value = serde_json::to_value(&base).unwrap();
        assert!(
            value.get("check").is_none(),
            "absent check must be omitted so legacy records stay byte-identical"
        );
        let decoded: EvidenceRecord = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(decoded.check, None);

        let mut null_check = value.clone();
        null_check["check"] = serde_json::Value::Null;
        serde_json::from_value::<EvidenceRecord>(null_check).unwrap_err();

        let mut bad_digest = value.clone();
        bad_digest["check"] = serde_json::json!({
            "kind": "simulation",
            "tool": "quint",
            "model_path": "models/hold.qnt",
            "model_digest": "not-a-sha256",
            "property": "inv_all"
        });
        serde_json::from_value::<EvidenceRecord>(bad_digest).unwrap_err();

        let mut bad_kind = value;
        bad_kind["check"] = serde_json::json!({ "kind": "unknown_method" });
        serde_json::from_value::<EvidenceRecord>(bad_kind).unwrap_err();
    }
}
