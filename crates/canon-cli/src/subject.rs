//! `canon subjects {new,adopt,move}` (s36 `subject-domain-loop`): the
//! authoring + lifecycle surface for the reviewed 13th record kind,
//! [`canon_model::Subject`] — the durable product/management unit a
//! team plans, designs, builds, verifies, and ships across many
//! changes. Every write goes through
//! [`canon_store::store::Store`] (the SAME path every other authored
//! kind uses via [`crate::stores`]), never a hand-rolled `GitTier`, so
//! records land in the ledger and `canon query --kind subject` reads
//! them back from the identical store.
//!
//! # Re-writes append; the query fold reads latest
//! `adopt`/`status` do NOT mutate a subject in place: the git tier is
//! append-only (`canon_store::partition` module doc — a logically
//! different record sharing one natural key resolves to a NEW path), so
//! each stamps a FRESH envelope `at = Utc::now()` and persists a new
//! record whose greater `at` deterministically wins `canon query`'s
//! `fold_latest_by_key` (winner = greatest `(at, schema, digest)`) — the
//! SAME fold `canon-gate::ledger` and `canon query`'s pg-routed reader
//! already apply, so adopt/status re-writes read back as ONE latest
//! row. `Subject`'s `at` is wall-clock, so its two re-writes never tie
//! and the `schema`/`digest` rungs below `at` never engage here — the
//! bumped `at` is load-bearing, not cosmetic. (The `schema` rung exists
//! for the kinds whose `at` is byte-stable and therefore CAN tie —
//! plan-derived `Task`/`Change`, `s38-evidence-bearing-memory`.)
//!
//! # `verifying → shipped` is evidence-gated, fail-closed
//! That ONE transition additionally requires the subject to own at least
//! one scenario, and every scenario it owns to carry a latest
//! NON-`Divergent` verdict in the ledger; with `spec_coverage.
//! require_cases`, each owned feature surface must also specify a
//! scenario of every required case; and no owned scenario may have a
//! `refuted` latest audit (`false-success`) or, under
//! `spec_coverage.require_audit`, an audit still owed. A subject owns the scenarios
//! whose `@subject:<id>` Gherkin tag `canon inventory sync` indexed onto
//! `Scenario.subject_id` — read through
//! [`canon_gate::spec_coverage::subject_scenarios`], the same join the
//! gate's `spec_coverage.scope` and `canon report`'s Subjects panel use.
//! Verdicts resolve by REUSING [`canon_gate::latest_verdicts`] over a
//! [`canon_gate::GateContext`] loaded exactly as `canon gate check`
//! loads it (never a second verdict fold). A violation prints by failure
//! class ([`canon_gate::FailureClass`]), exits `1`, and leaves the record
//! UNCHANGED (fail closed). Every other transition is the pure
//! [`is_valid_transition`] chain; an off-chain transition is refused
//! (exit `2`), the record likewise unchanged.
//!
//! # `verifying → shipped` needs the approved brief where one exists (0.16 D1, 0.17 D3)
//! The same transition also refuses when the subject's brief is
//! enforced and not approved, through [`crate::brief::brief_of`], the
//! one call `canon status` reports the brief with: its newest adopted
//! change has a brief to answer (its `.canon/changes/<change>/brief.md`),
//! and the canon `brief.md` carries no `Approved:` line outside
//! HTML comments and code fences. The refusal names that `brief.md`
//! (with the `Source:` pointer to write, for an external plan) and says
//! a human must answer the brief; the agent records the line only from
//! that answer. It is an
//! `unreviewed-promotion` naming the subject, a review check like those
//! below, so `--override-reason` lets it through and records it in the
//! waiver. With no adopted change or no brief to answer, the guard
//! prints an advisory saying the
//! brief is not approved and does not refuse. A brief that says the
//! human ships changes who runs the transition, not the guard. It runs
//! whatever the policy says, as status reports the brief whatever the
//! policy says.
//!
//! # `spec_coverage.require_review` guards every transition into its scope
//! With the policy present (issue #2), a transition whose target status
//! `require_review.scope` covers also runs
//! [`canon_gate::review_gate::subject_guard`]: every owned scenario needs
//! a qualifying review, and no adopted change may carry an open blocker
//! finding. A refusal exits `1` with the record unchanged, like the ship
//! gate. With `block_on_findings`, a Finding row the ledger read refused
//! is a `malformed-evidence` refusal naming its file
//! ([`canon_gate::review_gate::malformed_findings`]), never waivable.
//! So is evidence of the ledger that does not read
//! ([`canon_gate::ledger::unread_evidence`]): nobody can tell whether the
//! reviewer is the one who recorded it.
//! `--override-reason` lets ONLY the review checks through; the
//! reason, the waived classes, and the actor are recorded on the new
//! Subject record ([`canon_model::StatusOverride`]), and `canon gate
//! check` keeps reporting the gaps as advisories. The guard prints, on
//! stderr, which checks it ran and which it skipped. Without the policy
//! none of this runs and the output is unchanged.
//!
//! # A reason on any transition (0.21.1)
//! `--reason` is accepted on every transition and recorded with the actor
//! on the new record ([`canon_model::StatusReason`]); the reopen is the one
//! transition that requires it, and records [`canon_model::Reopen`] too.
//!
//! # Reopening a shipped subject (0.18 D3)
//! `shipped → verifying` is the one backward step: follow-up work on a
//! shipped subject (a fix, a review round, a scenario its gate now
//! misses) reopens it. It needs `--reason`, recorded with the actor on
//! the new record ([`canon_model::Reopen`], with the change the work goes
//! into). Inside the approved scope it needs no human: the subject's
//! newest adopted change has an approved brief, or there is no brief to
//! answer. Otherwise it refuses, unwaivably, naming the brief to approve.
//! The review guard does not run on it (it moves the subject back to fix
//! its gaps); shipping again runs every guard above, as the first ship
//! did.
//!
//! # A change may belong to several subjects (0.18 D4)
//! `canon subjects adopt` appends: adopting a change under a second
//! subject adds that subject to the change's `subject_ids` and the
//! change to the subject's `change_ids`, and says the change now belongs
//! to both. Every guard reads a subject's changes joined from both sides
//! ([`canon_gate::spec_coverage::subject_change_ids`]), so an open
//! blocker on a shared change gates each subject it belongs to.

use std::path::Path;

use canon_gate::review_gate::{active_require_review, malformed_findings, subject_guard};
use canon_gate::spec_coverage::{case_gaps, subject_change_ids, subject_scenarios};
use canon_gate::{
    latest_verdicts, FailureClass, GateContext, GateCtx, LedgerEntry, PolicyResolution,
    RequireReview, SpecCoverage, Violation,
};
use canon_model::{
    Change, ChangeId, Envelope, EvidenceVerdict, RawRecord, RecordKind, Reopen, RoleId,
    StatusOverride, StatusReason, Subject, SubjectId, SubjectStatus, WaivedViolation,
};
use canon_policy::SchemaRegistry;
use canon_store::store::Store;
use canon_store::tier::{StoreError, TierQuery};
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::{resolve_canon_yaml, resolve_repo_root};

/// `<id>` / `--subject`'s `clap` value parser — grammar-level
/// [`SubjectId::parse`] (kebab-case slug).
pub fn parse_subject_id(s: &str) -> Result<SubjectId, canon_model::ids::JoinKeyError> {
    SubjectId::parse(s)
}

/// `<change_id>`'s `clap` value parser — grammar-level
/// [`ChangeId::parse`].
pub fn parse_change_id(s: &str) -> Result<ChangeId, canon_model::ids::JoinKeyError> {
    ChangeId::parse(s)
}

/// `<state>`'s `clap` value parser — the closed [`SubjectStatus`]
/// vocabulary, snake_case wire spelling (mirrors the model's
/// `#[serde(rename_all = "snake_case")]`), never a second casing.
pub fn status_parser() -> impl clap::builder::TypedValueParser<Value = SubjectStatus> {
    crate::cli_error::closed_set(
        [
            "proposed",
            "specced",
            "building",
            "verifying",
            "shipped",
            "retired",
        ],
        parse_status,
    )
}

/// `<state>` named no subject status.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SubjectMoveError {
    #[error("unknown subjects move `{0}` (expected one of: proposed, specced, building, verifying, shipped, retired)")]
    Unknown(String),
}

/// A subjects move, as the CLI spells it.
pub fn parse_status(s: &str) -> Result<SubjectStatus, SubjectMoveError> {
    match s {
        "proposed" => Ok(SubjectStatus::Proposed),
        "specced" => Ok(SubjectStatus::Specced),
        "building" => Ok(SubjectStatus::Building),
        "verifying" => Ok(SubjectStatus::Verifying),
        "shipped" => Ok(SubjectStatus::Shipped),
        "retired" => Ok(SubjectStatus::Retired),
        _ => Err(SubjectMoveError::Unknown(s.to_string())),
    }
}

/// The stable wire string for a [`SubjectStatus`] — the same value its
/// `#[serde(rename_all = "snake_case")]` serialization produces, used
/// for human-readable messages only.
fn status_str(status: SubjectStatus) -> &'static str {
    match status {
        SubjectStatus::Proposed => "proposed",
        SubjectStatus::Specced => "specced",
        SubjectStatus::Building => "building",
        SubjectStatus::Verifying => "verifying",
        SubjectStatus::Shipped => "shipped",
        SubjectStatus::Retired => "retired",
    }
}

/// The subject lifecycle transition rule (s36 design D1): the forward
/// chain `proposed → specced → building → verifying → shipped`, the one
/// backward step `shipped → verifying` that reopens a shipped subject
/// for follow-up work (0.18 D3, which [`run_move`] also requires a
/// `--reason` and the approved scope for), plus any non-retired state →
/// `retired`. Every other transition (a skip, another backward step, a
/// self-loop, or anything out of `retired`) is invalid. The `verifying →
/// shipped` EVIDENCE gate is a SEPARATE, additional requirement layered
/// on top of this pure step check (see [`ship_gate_violations`]).
pub fn is_valid_transition(from: SubjectStatus, to: SubjectStatus) -> bool {
    use SubjectStatus::{Building, Proposed, Retired, Shipped, Specced, Verifying};
    if to == Retired {
        return from != Retired;
    }
    matches!(
        (from, to),
        (Proposed, Specced)
            | (Specced, Building)
            | (Building | Shipped, Verifying)
            | (Verifying, Shipped)
    )
}

/// Fold every retained version of `kind` to one latest row per natural
/// key — winner = greatest `(at, envelope.schema, content_digest)`,
/// via the shared [`canon_store::fold_latest_by_key`] every
/// multi-version reader uses, keyed by the SAME `resolve_partition`
/// natural key `canon query` derives. This is how an `adopt`/`status`
/// re-write (a new append at a bumped `at`) reads back as the one
/// current record; the `schema` rung
/// (`s38-evidence-bearing-memory`) is what keeps a same-`at` pair of
/// format generations from resolving by digest luck.
fn fold_latest(kind: RecordKind, records: Vec<RawRecord>) -> Vec<RawRecord> {
    struct Candidate {
        key: String,
        at: DateTime<Utc>,
        schema: u32,
        digest: String,
        record: RawRecord,
    }
    let candidates = records.into_iter().map(|record| {
        let key = canon_store::partition::resolve_partition(kind, &record.0)
            .map_or_default(|p| p.natural_key);
        let at = canon_store::tier::raw_record_at(&record);
        let schema = canon_store::tier::raw_record_schema(&record);
        let digest = canon_store::partition::content_digest(&record.0);
        Candidate {
            key,
            at,
            schema,
            digest,
            record,
        }
    });
    canon_store::fold_latest_by_key(
        candidates,
        |c| c.key.clone(),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .map(|c| c.record)
    .collect()
}

/// The current, folded-to-latest set of `kind` records read through
/// `registry` (also `crate::plans`' adoption read).
pub(crate) fn latest_records(
    registry: &Store,
    kind: RecordKind,
) -> Result<Vec<RawRecord>, StoreError> {
    let result = registry.query(&TierQuery::kind(kind))?;
    Ok(fold_latest(kind, result.records))
}

/// The latest [`Subject`] whose `subject_id` equals `id`, or `None`.
fn find_subject(registry: &Store, id: &SubjectId) -> Result<Option<Subject>, String> {
    let target = id.as_str();
    for raw in latest_records(registry, RecordKind::Subject).map_err(|e| e.to_string())? {
        if raw.0.get("subject_id").and_then(Value::as_str) == Some(target) {
            let subject: Subject = serde_json::from_value(raw.0)
                .map_err(|e| format!("stored subject `{target}` is malformed: {e}"))?;
            return Ok(Some(subject));
        }
    }
    Ok(None)
}

/// The latest [`Change`] whose `change_id` equals `id`, or `None`
/// (fold-latest semantics — a re-emitted change reads as its one
/// current lifecycle state).
fn find_change(registry: &Store, id: &ChangeId) -> Result<Option<Change>, String> {
    let target = id.as_str();
    for raw in latest_records(registry, RecordKind::Change).map_err(|e| e.to_string())? {
        if raw.0.get("change_id").and_then(Value::as_str) == Some(target) {
            let change: Change = serde_json::from_value(raw.0)
                .map_err(|e| format!("stored change `{target}` is malformed: {e}"))?;
            return Ok(Some(change));
        }
    }
    Ok(None)
}

/// Report a written subject: `human` and the `next:` line, or on `--json`
/// the full record body (the updated record) with `meta.next` for the
/// subject.
fn report_subject(
    repo: &Path,
    subject: &Subject,
    verb: &str,
    written: Option<bool>,
    json: bool,
    human: &str,
) {
    report_subject_warning(repo, subject, verb, written, json, human, &[]);
}

/// [`report_subject`] with `warnings`: said on stderr, and in `--json`
/// carried in `meta.warnings` ([`crate::json_out::warnings_meta`]).
fn report_subject_warning(
    repo: &Path,
    subject: &Subject,
    verb: &str,
    written: Option<bool>,
    json: bool,
    human: &str,
    warnings: &[crate::json_out::Warning],
) {
    // `written`: `None` for a dry run, else whether a record was written.
    let dry_run = written.is_none();
    if !json {
        println!("{human}");
    }
    let meta = crate::json_out::warnings_meta(warnings);
    for warning in warnings {
        crate::human_err!("canon subjects {verb}: warning: {}", warning.message);
    }
    let scope = crate::next::Scope::Subject(subject.subject_id.as_str().to_string());
    if dry_run {
        // A preview marks itself: the subject as it would stand, plus `dryRun`.
        crate::next::finish_with_meta(
            repo,
            &format!("subjects {verb}"),
            &scope,
            false,
            json,
            &SubjectPreviewReport {
                subject: SubjectReport::of(subject),
                dry_run: true,
            },
            meta,
        );
    } else if verb == "move" {
        let overrides = subject
            .status_override
            .iter()
            .flat_map(|waiver| {
                // One entry per distinct code of the refusals the waiver waived: the code each of them answers with.
                let codes: std::collections::BTreeSet<&'static str> = waiver
                    .waived
                    .iter()
                    .filter_map(|waived| canon_gate::FailureClass::from_str_exact(&waived.class))
                    .map(crate::gate_refusal::subject_code)
                    .collect();
                codes
                    .into_iter()
                    .map(|code| crate::reports::Override {
                        code: code.to_string(),
                        reason: waiver.reason.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        crate::next::finish_with_meta(
            repo,
            "subjects move",
            &scope,
            false,
            json,
            &SubjectMoveReport { subject, overrides },
            meta,
        );
    } else {
        crate::next::finish_with_meta(
            repo,
            &format!("subjects {verb}"),
            &scope,
            false,
            json,
            &SubjectReport::of(subject),
            meta,
        );
    }
}

/// `data` of the subject leaves: the item's `id` (the subject id, ATIP-0018 1.2) and the Subject record, embedded verbatim (it keeps the
/// ledger record's own schema and snake_case keys).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct SubjectReport<'a> {
    pub id: &'a str,
    #[serde(flatten)]
    pub subject: &'a Subject,
    /// `subjects get` only (0.56): how many of the subject's `@proof:live` scenarios still wait for live evidence. Omitted when none
    /// waits, and by every other command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_proof_waiting: Option<usize>,
    /// `subjects get` only (0.58): where each of the subject's changes stands in its workflows; omitted when none has an
    /// event or a tagged record, and by every other command.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<crate::workflow::commands::WorkflowSummary>,
}

impl<'a> SubjectReport<'a> {
    pub fn of(subject: &'a Subject) -> Self {
        Self {
            id: subject.subject_id.as_str(),
            subject,
            live_proof_waiting: None,
            workflows: Vec::new(),
        }
    }
}

impl crate::json_out::Report for SubjectReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
    const STATE_IN_DATA: bool = false;
}

/// One line per subject that stands in its status under a waiver (D12):
/// who waived which refusals, when, and why. `canon status` lists them as
/// warnings for the human; they never fail anything.
pub fn override_lines(ctx: &GateContext) -> Vec<String> {
    let mut lines: Vec<(chrono::DateTime<Utc>, String)> = canon_gate::spec_coverage::latest_subjects(ctx)
        .into_iter()
        .filter_map(|subject| {
            let waiver = subject.status_override.as_ref().filter(|w| w.to == subject.status)?;
            let waived = waiver.waived.iter().map(|w| format!("{} {}", w.class, w.subject)).collect::<Vec<_>>().join(", ");
            Some((
                subject.envelope.at,
                format!(
                    "subject {} was moved to {} by `{}` at {} past {} refusal(s) ({waived}) (override: {})",
                    subject.subject_id.as_str(),
                    status_str(subject.status),
                    waiver.actor.agent_id,
                    subject.envelope.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                    waiver.waived.len(),
                    waiver.reason
                ),
            ))
        })
        .collect();
    lines.sort();
    lines.into_iter().map(|(_, line)| line).collect()
}

/// `data` of `subjects move`: the Subject record, plus the refusals `--override-reason` waived (D12).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectMoveReport<'a> {
    #[serde(flatten)]
    pub subject: &'a Subject,
    /// The refusals this move waived under `--override-reason`; empty when nothing was waived. The record's `status_override` lists each waived violation.
    pub overrides: Vec<crate::reports::Override>,
}

impl crate::json_out::Report for SubjectMoveReport<'_> {}

/// `data` of a subject leaf under `--dry-run`: the Subject as it would stand, plus `dryRun`.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectPreviewReport<'a> {
    #[serde(flatten)]
    pub subject: SubjectReport<'a>,
    /// Always true.
    pub dry_run: bool,
}

impl crate::json_out::Report for SubjectPreviewReport<'_> {}

/// The `domain` enum name `canon.core` declares and a consumer repo
/// extends — the SAME key `canon context` renders under `vocab.enums`.
const DOMAIN_ENUM: &str = "domain";

/// Is `value` a member of this repo's ACTIVATED `enum_name` vocabulary?
/// `None` = acceptable (including when no such enum is declared),
/// `Some(message)` = the operator-facing refusal. Shared by `subject
/// new --domain` (`domain`) and `scenarios create --lane` (`lane`, s49) —
/// one write-time membership rule, one refusal grammar.
///
/// # Why this exists
/// `canon.core`'s `enums.yaml` has always declared the `domain` set, and
/// its own comment said it was "surfaced by `canon context` so an author
/// can see the activated domain set before writing a Subject" — surfaced,
/// never checked. No `Type::Domain` attr referenced it and this command
/// did not read it, so `domain` was the one declared enum in the
/// vocabulary that nothing enforced: a typo silently minted a new
/// category, and every `--domain`-filtered read
/// (`canon query --kind subject --domain …`, `canon report`'s Subjects
/// panel) then disagreed about how many categories the repo has.
/// `task-status` is checked through `Type::Domain`; this closes the
/// other case at its single write point, and `lane` reuses the closure.
///
/// # Why it stays dynamic
/// The member set is resolved from the vocabulary, never hardcoded here
/// — a team extends it in its own `.canon/vocab/<id>/enums.yaml` with no
/// canon-model or canon-cli change, exactly as
/// `canon_model::records::deserialize_domain_slug`'s doc promises
/// ("canon-model deliberately does NOT encode which domains a repo
/// activates"). A repo cutting categories by feature, by discipline, or
/// by anything else declares its own set and gets it enforced.
///
/// # Fail-soft when nothing is declared
/// A repo with no vocabulary plugin, or one whose plugins declare no
/// such enum, resolves to no constraint and every kebab slug is
/// accepted. `canon init` scaffolds no `.canon/vocab`, so the alternative
/// would make a freshly-inited repo unable to author its first Subject
/// or lane. This mirrors the empty-`risk_routing`-derives-zero-cells
/// default canon-gate already uses for policy.
///
/// This is a WRITE-time check at the one place a value is ever set, so
/// an already-persisted record whose value predates its vocabulary is
/// untouched and still reads back — the check tightens authoring, never
/// invalidates history.
pub fn enum_membership_violation(repo: &Path, enum_name: &str, value: &str) -> Option<String> {
    let (snapshot, _diags) = canon_vocab::resolve_snapshot(repo, None);
    enum_membership_in(&snapshot.enums, enum_name, value)
}

/// [`enum_membership_violation`] against enums already resolved, for a
/// caller that checks many values and resolves the snapshot once.
pub fn enum_membership_in(
    enums: &std::collections::BTreeMap<String, Vec<String>>,
    enum_name: &str,
    value: &str,
) -> Option<String> {
    let members = enums.get(enum_name)?;
    if members.is_empty() || members.iter().any(|m| m == value) {
        return None;
    }
    Some(format!(
        "`{value}` is not a valid value for `{enum_name}` (expected one of: {})",
        members.join(", ")
    ))
}

/// Is `domain` a member of this repo's ACTIVATED domain vocabulary?
/// `None` = acceptable, `Some(message)` = the operator-facing refusal.
fn domain_membership_violation(repo: &Path, domain: &str) -> Option<String> {
    enum_membership_violation(repo, DOMAIN_ENUM, domain)
}

/// Who wrote a subject, and in which session.
#[derive(Debug, Clone, Copy)]
pub struct Actor<'a> {
    pub id: &'a str,
    pub session: Option<&'a canon_model::SessionId>,
}

/// The fields of a new subject ([`run_new`]).
#[derive(Debug, Clone, Copy)]
pub struct NewSubject<'a> {
    pub subject_id: &'a SubjectId,
    pub domain: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub owner_role: &'a RoleId,
}

/// `canon subjects create --id <id> --domain <d> --title <t> [--summary <s>]
/// [--owner-role <r>]` (module doc): author a fresh [`Subject`] at
/// status `proposed`. The envelope is attributed to `actor_id` (default
/// `canon`, the same source `canon reviews scenario` uses) in the role
/// `owner_role`. `domain` is validated in two independent steps: SHAPE
/// here (kebab slug, the SAME grammar the model's
/// `deserialize_domain_slug` enforces — reused via `SubjectId`'s
/// identical grammar so the CLI never panics on the model's
/// debug-assert), then MEMBERSHIP against the repo's activated `domain`
/// enum ([`domain_membership_violation`]). A `subject_id` already
/// present in the store is a loud refusal (exit `2`), never a silent
/// second append.
pub fn run_new(repo: &Path, new: &NewSubject, actor: Actor, json: bool) -> u8 {
    let NewSubject {
        subject_id,
        domain,
        title,
        summary,
        owner_role,
    } = *new;
    let Actor {
        id: actor_id,
        session,
    } = actor;
    // `domain` shares `SubjectId`'s kebab-slug grammar (design D2: the
    // model validates the SAME shape via `is_kebab_slug`); validate it
    // BEFORE `Subject::new` so a malformed value is a clean refusal
    // here, never the model's debug-assert panic.
    if SubjectId::parse(domain).is_err() {
        return crate::cli_error::refused(
            "SUBJECT_ARGUMENT_INVALID",
            format!("domain `{domain}` is not a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)"),
        )
        .hint(atip::Hint::text(
            "`canon schema subjects.create` lists the accepted arguments and their forms",
        ))
        .field("/domain")
        .emit("canon subjects create", json);
    }

    // Membership is a SEPARATE question from shape, and needs the
    // resolved repo root to find the vocabulary — so it runs after
    // `resolve_repo_root` below, not here.

    let repo = resolve_repo_root(repo);
    if let Some(violation) = domain_membership_violation(&repo, domain) {
        return crate::cli_error::refused("SUBJECT_ARGUMENT_INVALID", violation)
            .hint(atip::Hint::text(
                "`canon schema subjects.create` lists the accepted arguments and their forms",
            ))
            .emit("canon subjects create", json);
    }
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = match crate::stores::open_store(&canon_yaml_path) {
        Ok(r) => r,
        Err(e) => {
            return crate::read_cause::store_cli_error(&e).emit("canon subjects create", json);
        }
    };

    match find_subject(&registry, subject_id) {
        Ok(Some(_)) => {
            return crate::cli_error::refused("SUBJECT_EXISTS", format!("subject `{}` already exists", subject_id.as_str())).field("/id").hint(atip::Hint::text("pick another id for a new subject, or look at this one with `canon subjects move <id>`")).emit("canon subjects create", json);
        }
        Ok(None) => {}
        Err(e) => {
            return crate::read_cause::repo_error(e).emit("canon subjects create", json);
        }
    }

    // The routed store must take the record before it is built: a refusal here changes nothing.
    if let Some(code) = crate::write_mode::refuse_unwritable_kinds(
        &canon_yaml_path,
        &[RecordKind::Subject],
        "canon subjects create",
        json,
    ) {
        return code;
    }

    let envelope = Envelope::current(
        RecordKind::Subject,
        Utc::now(),
        crate::role::attributed(actor_id, Some(owner_role), session),
    )
    .with_authority(crate::authority::for_policy(&repo));
    let subject = Subject::new(
        envelope,
        subject_id.clone(),
        title,
        summary,
        domain,
        SubjectStatus::Proposed,
        owner_role.clone(),
    );

    match registry.persist(&subject) {
        Ok(_) => {
            let human = format!(
                "canon subjects create: {} ({}, {}) — {}",
                subject.subject_id.as_str(),
                subject.domain,
                status_str(subject.status),
                crate::write_mode::DIRECT
            );
            report_subject(&repo, &subject, "create", Some(true), json, &human);
            0
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon subjects create", json),
    }
}

/// `canon subjects adopt <subject_id> --change <id>` (module doc): link
/// an imported plan [`Change`] to a [`Subject`] via [`adopt_change`],
/// printing the result. Exit `2` on any refusal or store failure.
/// Rerunning it on a linked pair writes nothing and exits `0`. A change
/// may belong to several subjects (0.18 D4): adopting it under a second
/// one adds that subject and says the change now belongs to each, never
/// re-points it.
pub fn run_adopt(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
    json: bool,
) -> u8 {
    // 0.31: the adoption judges the change's brief (the warning it owes), so one in the 0.30 format refuses it.
    if let Some(error) = crate::old_briefs::refusal_among(
        &crate::context::resolve_repo_root(repo),
        std::slice::from_ref(change_id),
    ) {
        return error.emit("canon subjects adopt", json);
    }
    match adopt_change(repo, change_id, subject_id, dry_run) {
        Ok((subject, owners, wrote)) => {
            let (link, now_belongs) = if dry_run {
                ("would link", "would belong")
            } else {
                ("linked", "now belongs")
            };
            let mode = if dry_run {
                "dry run, nothing written"
            } else {
                crate::write_mode::DIRECT
            };
            let human = if wrote && owners.len() > 1 {
                format!(
                    "canon subjects adopt: {link} change `{}` to subject `{}` as well; the change {now_belongs} to {} — {mode}",
                    change_id.as_str(),
                    subject_id.as_str(),
                    quoted_list(&owners),
                )
            } else if wrote {
                format!(
                    "canon subjects adopt: {link} change `{}` to subject `{}` — {mode}",
                    change_id.as_str(),
                    subject_id.as_str()
                )
            } else {
                crate::json_out::mark_unchanged();
                format!("canon subjects adopt: change `{}` is already linked to subject `{}`; nothing written", change_id.as_str(), subject_id.as_str())
            };
            let warnings: Vec<crate::json_out::Warning> =
                crate::brief::adoption_warning(repo, &subject, change_id)
                    .into_iter()
                    .collect();
            report_subject_warning(
                repo,
                &subject,
                "adopt",
                (!dry_run).then_some(wrote),
                json,
                &human,
                &warnings,
            );
            0
        }
        Err(error) => error.emit("canon subjects adopt", json),
    }
}

/// `canon subjects unadopt <subject_id> --change <id>` (0.25 D1): take
/// the link [`run_adopt`] made back, on both sides. Refused for a change
/// whose canon brief carries an `Approved:` line: it is the subject's
/// approved scope. An unlinked pair writes nothing and exits `0`.
pub fn run_unadopt(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
    json: bool,
) -> u8 {
    match unadopt_change(repo, change_id, subject_id, dry_run) {
        Ok(UnadoptOutcome::Refused(reason, message, hint)) => {
            crate::cli_error::refused("SUBJECT_CONFLICT", message)
                .reason(reason)
                .hint(atip::Hint::text(hint))
                .emit("canon subjects unadopt", json)
        }
        Ok(UnadoptOutcome::Failed(error)) => error.emit("canon subjects unadopt", json),
        Ok(UnadoptOutcome::Done(subject, wrote)) => {
            let human = if wrote {
                let (unlink, mode) = if dry_run {
                    ("would unlink", "dry run, nothing written")
                } else {
                    ("unlinked", crate::write_mode::DIRECT)
                };
                format!(
                    "canon subjects unadopt: {unlink} change `{}` from subject `{}` — {mode}",
                    change_id.as_str(),
                    subject_id.as_str()
                )
            } else {
                crate::json_out::mark_unchanged();
                format!("canon subjects unadopt: change `{}` is not linked to subject `{}`; nothing written", change_id.as_str(), subject_id.as_str())
            };
            report_subject(
                repo,
                &subject,
                "unadopt",
                (!dry_run).then_some(wrote),
                json,
                &human,
            );
            0
        }
        Err(e) => e.emit("canon subjects unadopt", json),
    }
}

enum UnadoptOutcome {
    /// The subject as it now stands, and whether anything was written.
    Done(Box<Subject>, bool),
    /// The reason of the `SUBJECT_CONFLICT`, the refusal message and its hint.
    Refused(&'static str, String, String),
    /// A failure or refusal that is already a [`CliError`]: a store the write would land in
    /// cannot be written (nothing changed), or the unlink stopped between its two records.
    Failed(CliError),
}

/// The unadopt write: the mirror of [`adopt_change`] and [`persist_adoption`].
/// Removes the change from the subject's `change_ids` and the subject from
/// the change's `subject_ids`, each re-stamped and persisted through the
/// store, only for the side that still carries the link, so a
/// half-written unadopt is finished by running it again.
fn unadopt_change(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
) -> Result<UnadoptOutcome, CliError> {
    let hint = "fix what the message names, then run `canon subjects unadopt` again";
    let unreadable =
        |message: String| crate::read_cause::repo_error(message).hint(atip::Hint::text(hint));
    let unwritten = |message: String| {
        crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message)
            .hint(atip::Hint::text(hint))
    };
    let (subject, change) = lookup_adoption(repo, subject_id, change_id).map_err(unreadable)?;
    let Some(mut subject) = subject else {
        return Err(crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist (author it with `canon subjects create` first)", subject_id.as_str())).hint(atip::Hint::text("author the subject with `canon subjects create --id <id> --domain <domain> --title <title>`, or check the id against the subjects `canon status` lists, then run `canon subjects unadopt` again")));
    };
    let Some(mut change) = change else {
        return Err(crate::cli_error::refused("CHANGE_NOT_FOUND", format!("change `{}` does not exist{}", change_id.as_str(), crate::served::or(" (import it with `canon ingest-plans` first)", ""))).hint(atip::Hint::text(format!("{}check the id against the changes `canon status` lists, then run `canon subjects unadopt` again", crate::served::or("import the change with `canon ingest-plans`, or ", "")))));
    };
    let on_subject = subject.change_ids.contains(change_id);
    let on_change = change.subject_ids.contains(subject_id);
    if !on_subject && !on_change {
        return Ok(UnadoptOutcome::Done(Box::new(subject), false));
    }
    let resolved = resolve_repo_root(repo);
    if let Some(brief) = crate::brief::canon_brief(&resolved, change_id) {
        let states = crate::change_state::local_states(&resolved);
        let approved = crate::change_state::has_any_approved(&states, change_id);
        if approved {
            return Ok(UnadoptOutcome::Refused(
                "APPROVED_BRIEF",
                format!(
                    "change `{}` has an approved brief ({}), so it is subject `{}`'s approved scope and cannot be unadopted",
                    change_id.as_str(),
                    brief.strip_prefix(&resolved).unwrap_or(&brief).display(),
                    subject_id.as_str()
                ),
                format!(
                    "an approved change is the subject's approved scope and stays adopted; to take it out of the plan a human decides with `canon changes defer {0}` or `canon changes drop {0}` (a reason, a reference and the approver; an agent relays the human's answer with --relayed-via); unadopt only a change nobody approved",
                    change_id.as_str()
                ),
            ));
        }
    }
    let tagged = tagged_scenarios(&resolved, subject_id, change_id).map_err(unreadable)?;
    if !tagged.is_empty() {
        return Ok(UnadoptOutcome::Refused(
            "FLOW_TAGGED",
            format!(
                "scenario(s) {} owned by subject `{}` carry a `@flow:{}.*` tag; unadopting the change would make them fall back to an older approval",
                tagged.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>().join(", "),
                subject_id.as_str(),
                change_id.as_str()
            ),
            format!("remove or retag the `@flow:{0}.*` tags on those scenarios first, then run `canon subjects unadopt` again; to take the whole change out of the plan instead, a human decides with `canon changes defer {0}` or `canon changes drop {0}`", change_id.as_str()),
        ));
    }
    let canon_yaml_path = resolve_canon_yaml(&resolved);
    let registry =
        crate::stores::open_store(&canon_yaml_path).map_err(|e| unreadable(e.to_string()))?;
    // Both sides must be writable before either is: a refusal here changes nothing.
    let sides: Vec<RecordKind> = [
        (on_subject, RecordKind::Subject),
        (on_change, RecordKind::Change),
    ]
    .into_iter()
    .filter_map(|(carries, kind)| carries.then_some(kind))
    .collect();
    if let Err(error) = crate::write_mode::check_kinds_writable(&canon_yaml_path, &sides) {
        return Ok(UnadoptOutcome::Failed(error));
    }
    let now = Utc::now();
    let authority = crate::authority::for_policy(repo);
    if on_subject {
        subject.change_ids.retain(|id| id != change_id);
        subject.envelope.at = now;
        subject.envelope.schema = RecordKind::Subject.schema_version();
        subject.envelope.digest = None;
        subject.envelope.authority = Some(authority.clone());
        if dry_run {
            registry.check_persist::<Subject>().map_err(|e| {
                unwritten(format!(
                    "failed to record the unadoption: {e}; nothing was written"
                ))
            })?;
        } else {
            registry.persist(&subject).map_err(|e| {
                unwritten(format!(
                    "failed to record the unadoption: {e}; nothing was written"
                ))
            })?;
        }
    }
    if on_change {
        change.subject_ids.retain(|id| id != subject_id);
        change.envelope.at = now;
        change.envelope.schema = RecordKind::Change.schema_version();
        change.envelope.digest = None;
        change.envelope.authority = Some(authority);
        let written = if dry_run {
            registry.check_persist::<Change>()
        } else {
            registry.persist(&change).map(drop)
        };
        if let Err(e) = written {
            let repair = format!(
                "canon subjects unadopt {} --change {}",
                subject_id.as_str(),
                change_id.as_str()
            );
            // Past the subject's write, the unlink is half done: a failure after the work began (exit 1), with the repair that finishes it.
            if on_subject && !dry_run {
                let message = format!("subject `{}` no longer lists change `{}`, but the change record could not be written: {e}; complete the unlink with `{repair}`", subject_id.as_str(), change_id.as_str());
                return Ok(UnadoptOutcome::Failed(
                    crate::cli_error::failed("CHANGE_ADOPTION_INCOMPLETE", message)
                        .reason("WRITE_FAILED")
                        .hint(atip::Hint::text(format!(
                            "finish the unlink: run `{repair}`"
                        ))),
                ));
            }
            return Err(unwritten(format!(
                "failed to record the unadoption: {e}; nothing was written"
            )));
        }
    }
    Ok(UnadoptOutcome::Done(Box::new(subject), true))
}

/// The ids of the scenarios `subject_id` owns that carry a
/// `@flow:<change_id>.*` tag.
fn tagged_scenarios(
    resolved: &Path,
    subject_id: &SubjectId,
    change_id: &ChangeId,
) -> Result<Vec<String>, String> {
    let schemas = SchemaRegistry::load();
    let ctx = GateContext::load(GateCtx::from_repo(resolved), &schemas, Utc::now())
        .map_err(|e| e.to_string())?;
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    Ok(subject_scenarios(&ctx, subject_id)
        .into_iter()
        .filter(|s| {
            flow_changes
                .changes_of(resolved, &s.project_id, &s.scenario_id)
                .contains(change_id)
        })
        .map(|s| s.scenario_id.as_str().to_string())
        .collect())
}

/// `` `a` ``, `` `a` and `b` ``, `` `a`, `b` and `c` ``.
fn quoted_list(ids: &[SubjectId]) -> String {
    let quoted: Vec<String> = ids.iter().map(|id| format!("`{}`", id.as_str())).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => quoted.join(""),
    }
}

/// Look up, then write, an adoption: `canon subjects adopt`'s whole
/// effect. Refuses (`SUBJECT_NOT_FOUND` or `CHANGE_NOT_FOUND`, the operator-facing message with
/// no command prefix) when either record is absent, or `WRITE_DENIED` / `WRITE_INVALID`
/// when a store it would write cannot be; see [`persist_adoption`] for
/// the write. `Ok` carries the subject, every subject the change now
/// belongs to ([`change_owners`]), and whether anything was written
/// (`false`: both sides already carried the link).
pub(crate) fn adopt_change(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
) -> Result<(Subject, Vec<SubjectId>, bool), CliError> {
    let refused = |code: &'static str, message: String| {
        crate::cli_error::refused(code, message).hint(atip::Hint::text(
            "fix what the message names, then run `canon subjects adopt` again",
        ))
    };
    let (subject, change) = lookup_adoption(repo, subject_id, change_id).map_err(|message| {
        crate::read_cause::repo_error(message).hint(atip::Hint::text(
            "fix what the message names, then run `canon subjects adopt` again",
        ))
    })?;
    let Some(subject) = subject else {
        return Err(crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist (author it with `canon subjects create` first)", subject_id.as_str())).hint(atip::Hint::text("author the subject with `canon subjects create --id <id> --domain <domain> --title <title>`, or check the id against the subjects `canon status` lists, then run `canon subjects adopt` again")));
    };
    let Some(change) = change else {
        return Err(change_not_found(repo, change_id));
    };
    let adopted = if dry_run {
        preview_adoption(repo, change, subject)
    } else {
        persist_adoption(repo, change, subject)
    };
    let (subject, change, wrote) = adopted.map_err(|e| {
        if let Some(error) = e.unavailable {
            return error;
        }
        let repair = adopt_command(change_id, subject_id);
        let message = e.describe(change_id, subject_id, &repair);
        // One record written and the other not is a failure after the work began (exit 1), with the repair that finishes it.
        if e.subject_written {
            crate::cli_error::failed("CHANGE_ADOPTION_INCOMPLETE", message)
                .reason("WRITE_FAILED")
                .hint(atip::Hint::text(format!(
                    "finish the adoption: run `{repair}`"
                )))
        } else {
            refused(crate::read_cause::write_code_of_text(&message), message)
        }
    })?;
    // The write is done; an owner list that cannot be read falls back to
    // the change's own side rather than reporting a written adoption as
    // refused.
    let owners = change_owners(repo, &change).unwrap_or_else(|_| change.subject_ids.clone());
    Ok((subject, owners, wrote))
}

/// `CHANGE_NOT_FOUND` of an adoption, with the step that gets the change a record. `canon ingest-plans` leaves a pointer
/// brief's change to its plan (0.69, #451), so for one the answer names the plan instead.
fn change_not_found(repo: &Path, change_id: &ChangeId) -> CliError {
    let id = change_id.as_str();
    let changes = resolve_repo_root(repo).join(canon_model::paths::CHANGES_DIR);
    let (message, hint) = match canon_ingest::plan_adapters::canon::left_brief(&changes, change_id) {
        Some(left) => {
            // A server has none of the product's files on its disk, so it cannot say that the plan is missing.
            let nothing = if left.plan_exists || crate::served::served() { "" } else { ", where nothing is" };
            let restore = if left.plan_exists { "" } else { "put the plan back or correct the path; " };
            let steps = format!("{restore}list the folder of the plan under `plans.sources` in canon.yaml (the plan's change takes the id of its file name) and run `canon ingest-plans`; or, if this brief is the change itself, write its `Source:` line as a sentence, not a path alone, and run `canon ingest-plans`; then run `canon subjects adopt` again");
            (
                format!("change `{id}` does not exist: the `Source:` line of {} points at {}{nothing}, so the change is left to that external plan", left.brief, left.plan),
                crate::served::or(&steps, "whoever runs the server imports the change from that plan; then run `canon subjects adopt` again").to_string(),
            )
        }
        None => (
            format!("change `{id}` does not exist{}", crate::served::or(" (import it with `canon ingest-plans` first)", "")),
            format!("{}check the id against the changes `canon status` lists, then run `canon subjects adopt` again", crate::served::or("import the change with `canon ingest-plans`, or ", "")),
        ),
    };
    crate::cli_error::refused("CHANGE_NOT_FOUND", message).hint(atip::Hint::text(hint))
}

/// Every subject `change` belongs to, joined from both sides (0.18 D4):
/// its own `subject_ids` in adoption order, then each latest subject
/// whose `change_ids` lists it, by subject id. The same join
/// [`canon_gate::spec_coverage::subject_change_ids`] reads from the
/// subject side.
pub(crate) fn change_owners(repo: &Path, change: &Change) -> Result<Vec<SubjectId>, String> {
    let repo = resolve_repo_root(repo);
    let registry =
        crate::stores::open_store(&resolve_canon_yaml(&repo)).map_err(|e| e.to_string())?;
    let mut owners = change.subject_ids.clone();
    let mut listing: Vec<SubjectId> = latest_records(&registry, RecordKind::Subject)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|raw| serde_json::from_value::<Subject>(raw.0).ok())
        .filter(|s| s.change_ids.contains(&change.change_id) && !owners.contains(&s.subject_id))
        .map(|s| s.subject_id)
        .collect();
    listing.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    owners.extend(listing);
    Ok(owners)
}

/// The latest `subject_id` Subject and `change_id` Change (fold-latest),
/// each `None` when absent — read through the stores the adopt
/// write uses.
pub(crate) fn lookup_adoption(
    repo: &Path,
    subject_id: &SubjectId,
    change_id: &ChangeId,
) -> Result<(Option<Subject>, Option<Change>), String> {
    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = crate::stores::open_store(&canon_yaml_path).map_err(|e| e.to_string())?;
    Ok((
        find_subject(&registry, subject_id)?,
        find_change(&registry, change_id)?,
    ))
}

/// `canon subjects adopt <subject> --change <change>`: the command that
/// completes a half-written adoption. Safe to rerun: [`persist_adoption`]
/// writes only the side that still lacks the link, and nothing once both
/// carry it.
pub(crate) fn adopt_command(change_id: &ChangeId, subject_id: &SubjectId) -> String {
    format!(
        "canon subjects adopt {} --change {}",
        subject_id.as_str(),
        change_id.as_str()
    )
}

/// A failed [`persist_adoption`]: the store error, and whether the
/// subject record had already been written when the change write failed.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
pub(crate) struct AdoptionWriteError {
    pub(crate) subject_written: bool,
    /// The store error that stopped the write.
    #[source]
    source: Box<dyn std::error::Error + Send + Sync>,
    /// Set when a store the write lands in cannot be written: the refusal
    /// made before either record was written (`WRITE_DENIED` or `WRITE_INVALID`).
    pub(crate) unavailable: Option<CliError>,
}

impl AdoptionWriteError {
    fn new(subject_written: bool, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self {
            subject_written,
            source: Box::new(source),
            unavailable: None,
        }
    }

    /// A store the write lands in cannot be written, known before either record is.
    fn unavailable(error: CliError) -> Self {
        Self {
            subject_written: false,
            source: Box::new(std::io::Error::other(error.message())),
            unavailable: Some(error),
        }
    }

    /// The operator-facing message (no command prefix). Before any write:
    /// the error and that nothing was written. Between the two writes:
    /// which record exists, and `repair`, the command that completes the
    /// link.
    pub(crate) fn describe(
        &self,
        change_id: &ChangeId,
        subject_id: &SubjectId,
        repair: &str,
    ) -> String {
        if self.subject_written {
            format!(
                "subject `{}` now lists change `{}`, but the change record could not be written: {}; complete the link with `{repair}`",
                subject_id.as_str(),
                change_id.as_str(),
                self.source
            )
        } else {
            format!(
                "failed to record the adoption: {}; nothing was written",
                self.source
            )
        }
    }
}

/// The stores an adoption writes (the subject's for a subject still lacking
/// the link, the change's for a change still lacking it) can take a record,
/// checked before either is written.
fn adoption_writable(
    canon_yaml_path: &Path,
    needs_subject: bool,
    needs_change: bool,
) -> Result<(), AdoptionWriteError> {
    let kinds: Vec<RecordKind> = [
        (needs_subject, RecordKind::Subject),
        (needs_change, RecordKind::Change),
    ]
    .into_iter()
    .filter_map(|(needed, kind)| needed.then_some(kind))
    .collect();
    crate::write_mode::check_kinds_writable(canon_yaml_path, &kinds)
        .map_err(AdoptionWriteError::unavailable)
}

/// The adopt write, shared by `canon subjects adopt` and `canon changes
/// create`: the subject with the change appended to `change_ids`, and the
/// change with the subject appended to `subject_ids` (design D3 —
/// stamped at adoption time, never derived in canon-model; 0.18 D4 —
/// appended, never re-pointed, so a change adopted by a second subject
/// belongs to both), each re-stamped with a fresh envelope `at` so it
/// deterministically supersedes the prior version in the query fold,
/// persisted through the store. The change is written at its
/// kind's current schema generation, since it is written in the current
/// format. Returns the subject, the change, and whether anything was
/// written.
///
/// # Two records, no transaction
/// The ledger is append-only and each record is its own file, so the
/// pair cannot be written atomically. Two rules make a
/// failure between the writes recoverable:
///
/// - **Subject first.** Readers join a subject's changes from both
///   sides ([`canon_gate::spec_coverage::subject_change_ids`]), and the
///   subject side is the one the gate reads. A subject that lists the change while the change record lacks
///   the link still has that change's open blockers counted, so a
///   half-done adoption errs toward enforcing.
/// - **Only what is missing.** A side that already carries the link is
///   not rewritten, and nothing is written once both do, so
///   [`adopt_command`] completes a half-written adoption and is a no-op
///   on a whole one.
pub(crate) fn persist_adoption(
    repo: &Path,
    mut change: Change,
    mut subject: Subject,
) -> Result<(Subject, Change, bool), AdoptionWriteError> {
    let needs_subject = !subject.change_ids.contains(&change.change_id);
    let needs_change = !change.subject_ids.contains(&subject.subject_id);
    if !needs_subject && !needs_change {
        return Ok((subject, change, false));
    }

    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = crate::stores::open_store(&canon_yaml_path)
        .map_err(|e| AdoptionWriteError::new(false, e))?;
    adoption_writable(&canon_yaml_path, needs_subject, needs_change)?;

    let now = Utc::now();
    let authority = crate::authority::for_policy(&repo);
    if needs_subject {
        subject.change_ids.push(change.change_id.clone());
        subject.envelope.at = now;
        subject.envelope.schema = RecordKind::Subject.schema_version();
        subject.envelope.digest = None;
        subject.envelope.authority = Some(authority.clone());
        registry
            .persist(&subject)
            .map_err(|e| AdoptionWriteError::new(false, e))?;
    }
    if needs_change {
        change.subject_ids.push(subject.subject_id.clone());
        change.envelope.at = now;
        change.envelope.schema = RecordKind::Change.schema_version();
        change.envelope.digest = None;
        change.envelope.authority = Some(authority);
        registry
            .persist(&change)
            .map_err(|e| AdoptionWriteError::new(needs_subject, e))?;
    }
    Ok((subject, change, true))
}

/// [`persist_adoption`] under `--dry-run`: the same decision and the same
/// tier refusals, the records as they would stand, nothing written.
fn preview_adoption(
    repo: &Path,
    mut change: Change,
    mut subject: Subject,
) -> Result<(Subject, Change, bool), AdoptionWriteError> {
    let needs_subject = !subject.change_ids.contains(&change.change_id);
    let needs_change = !change.subject_ids.contains(&subject.subject_id);
    if !needs_subject && !needs_change {
        return Ok((subject, change, false));
    }
    let repo = resolve_repo_root(repo);
    let registry = crate::stores::open_store(&resolve_canon_yaml(&repo))
        .map_err(|e| AdoptionWriteError::new(false, e))?;
    adoption_writable(&resolve_canon_yaml(&repo), needs_subject, needs_change)?;
    if needs_subject {
        registry
            .check_persist::<Subject>()
            .map_err(|e| AdoptionWriteError::new(false, e))?;
        subject.change_ids.push(change.change_id.clone());
    }
    if needs_change {
        registry
            .check_persist::<Change>()
            .map_err(|e| AdoptionWriteError::new(false, e))?;
        change.subject_ids.push(subject.subject_id.clone());
    }
    Ok((subject, change, true))
}

/// `canon subjects move <id> --to <state>` (module doc): apply a lifecycle
/// transition. Refuses an off-chain step ([`is_valid_transition`], exit
/// `2`); for `verifying → shipped` additionally runs
/// [`ship_gate_violations`], the brief check ([`brief_gap`]) and
/// the unrefreshable-index check ([`crate::inventory::unrefreshable_roots`],
/// unwaivable),
/// and for a target `require_review.scope` covers, the review guard
/// (module doc). On any violation it prints each by failure class and
/// exits `1` with the record UNCHANGED (fail closed), unless every
/// violation is a review check or the brief check and `override_reason`
/// waives them. The reopen `shipped → verifying` (0.18 D3) needs
/// `reason` and the approved scope ([`reopen_violation`], unwaivable),
/// runs no review guard, and records [`Reopen`]. A successful transition
/// re-stamps the subject (fresh `at`) and persists it through the routed
/// tier.
pub fn run_move(
    repo: &Path,
    subject_id: &SubjectId,
    target: SubjectStatus,
    override_reason: Option<&str>,
    reason: Option<&str>,
    actor: Actor,
    json: bool,
) -> u8 {
    let Actor {
        id: actor_id,
        session,
    } = actor;
    for (flag, text, recorded) in [
        (
            "--override-reason",
            override_reason,
            "the accountable reason",
        ),
        ("--reason", reason, "the transition note, with the actor"),
    ] {
        if text.is_some_and(|text| text.trim().is_empty() || text.contains(['\n', '\r'])) {
            return crate::cli_error::refused("SUBJECT_ARGUMENT_INVALID", format!("{flag} must be one non-empty line; it is recorded on the subject as {recorded}")).hint(atip::Hint::text("`canon schema subjects.move` lists the accepted arguments and their forms")).field(flag).emit("canon subjects move", json);
        }
    }

    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = match crate::stores::open_store(&canon_yaml_path) {
        Ok(r) => r,
        Err(e) => {
            return crate::read_cause::store_cli_error(&e).emit("canon subjects move", json);
        }
    };

    let mut subject = match find_subject(&registry, subject_id) {
        Ok(Some(s)) => s,
        Ok(None) => {
            return crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist", subject_id.as_str())).hint(atip::Hint::text("`canon subjects create --id <id> --domain <domain> --title <title>` creates it; check the id against the subjects `canon status` lists")).emit("canon subjects move", json);
        }
        Err(e) => {
            return crate::read_cause::repo_error(e).emit("canon subjects move", json);
        }
    };

    let current = subject.status;
    if !is_valid_transition(current, target) {
        return crate::cli_error::refused("SUBJECT_CONFLICT", format!("invalid transition {} → {} (allowed: the chain proposed → specced → building → verifying → shipped, shipped → verifying to reopen with --reason, or any non-retired state → retired)",
            status_str(current),
            status_str(target)
        )).hint(atip::Hint::text("follow the chain proposed → specced → building → verifying → shipped; `canon subjects move <id>` shows where the subject stands")).field("/to").reason("TRANSITION").expected(["proposed", "specced", "building", "verifying", "shipped", "retired"].into_iter().filter(|s| parse_status(s).is_ok_and(|to| is_valid_transition(current, to)))).emit("canon subjects move", json);
    }
    let reopens = current == SubjectStatus::Shipped && target == SubjectStatus::Verifying;
    if reopens && reason.is_none() {
        return crate::cli_error::refused("SUBJECT_REASON_REQUIRED", format!("reopening {} (shipped → verifying) needs --reason <text>: why it reopens, recorded on the subject with the actor",
            subject_id.as_str()
        ))
        .field("/reason").hint(atip::Hint::text(format!("canon subjects move {} --to verifying --reason <REASON> --as <ROLE>", subject_id.as_str())))
        .emit("canon subjects move", json);
    }
    if let Some(code) = crate::write_mode::refuse_unwritable_kinds(
        &canon_yaml_path,
        &[RecordKind::Subject],
        "canon subjects move",
        json,
    ) {
        return code;
    }

    let schemas = SchemaRegistry::load();
    let policy = PolicyResolution::resolve(&repo, &schemas);
    let ships = current == SubjectStatus::Verifying && target == SubjectStatus::Shipped;
    // A policy that no longer matches its approval fails closed (0.22 D3):
    // shipping or reopening would grade against bytes no human approved, and
    // `--override-reason` waives only review checks.
    if ships || reopens {
        if let Some((closed, detail)) = crate::policy_approval::closed_failure(&repo) {
            let error = match closed {
                crate::policy_approval::Closed::Unreadable => {
                    let detail = match crate::policy_approval::approval_state(&repo) {
                        crate::policy_approval::ApprovalState::Unreadable { detail } => detail,
                        _ => detail,
                    };
                    crate::policy_approval::unreadable_refusal(&detail, "canon subjects move")
                }
                crate::policy_approval::Closed::Changed => {
                    crate::cli_error::failed("POLICY_APPROVAL_STALE", detail)
                        .hint(atip::Hint::text(crate::policy_approval::reapprove_hint()))
                }
            };
            return error.emit("canon subjects move", json);
        }
    }
    // A reopen moves a subject back to fix its gaps, so the review guard
    // that gates moving forward into its scope does not run on it;
    // shipping again runs it.
    let reviews = !reopens
        && match &policy.spec_coverage {
            Some(SpecCoverage::Active {
                require_review: Some(rr),
                ..
            }) => rr.covers(target),
            _ => false,
        };
    let gate_context = if ships || reviews || reopens {
        match GateContext::load(GateCtx::from_repo(&repo), &schemas, Utc::now())
            .map_err(|e| e.to_string())
        {
            Ok(mut ctx) => {
                // The index a refresh would write, in memory: a refusal below must leave the files as they were (spec 8.2).
                crate::inventory::overlay_stale_index(&mut ctx);
                crate::brief_findings::attach(&mut ctx);
                Some(ctx)
            }
            Err(e) => {
                return crate::read_cause::repo_error(e).emit("canon subjects move", json);
            }
        }
    } else {
        None
    };
    // The subject's adopted changes, joined from both sides (0.18 D4).
    let changes = gate_context.as_ref().map_or_else(
        || subject.change_ids.clone(),
        |ctx| subject_change_ids(ctx, &subject),
    );
    // The subject-level brief rules judge every change the subject answers
    // for (tagged, approved or chore); a pending draft blocks nothing.
    let adopted = changes.len();
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let (judged, pending_drafts) = match &gate_context {
        Some(ctx) if ships || reopens => {
            let governing = crate::brief::governing(&repo, ctx, &flow_changes, &subject, &changes);
            (governing.judged(), governing.drafts)
        }
        _ => (changes, Vec::new()),
    };
    // 0.31: reopen and ship judge each of these briefs; one in the 0.30 format refuses the move.
    if ships || reopens {
        if let Some(error) = crate::old_briefs::refusal_among(&repo, &judged) {
            return error.emit("canon subjects move", json);
        }
    }
    let pending_note: Vec<String> = (!pending_drafts.is_empty())
        .then(|| crate::brief::pending_draft_line(&pending_drafts))
        .into_iter()
        .collect();

    // The brief checks of a reopen and a ship run only with the context loaded.
    let states: &[canon_model::ChangeState] = gate_context
        .as_ref()
        .map_or_default(|ctx| ctx.change_states.as_slice());
    let code_tree = crate::reverify::CodeTreeMemo::lazy();
    // With several briefs to approve, the one call that answers them all.
    let mut approve_call: Option<String> = None;
    let mut blocking = Vec::new();
    if reopens {
        let gap = reopen_violation(&repo, states, &subject, &judged);
        approve_call = gap.as_ref().and_then(|gap| gap.call.clone());
        blocking.extend(gap.map(|gap| gap.violation));
    }
    let mut waivable = Vec::new();
    report_review_guard(&policy, current, target, adopted);
    if let (true, Some(ctx)) = (reviews, &gate_context) {
        if !ships {
            // the ship guard's own list, below, holds the same for a ship
            blocking.extend(
                canon_gate::ledger::unread_evidence(ctx).map(|mut violation| {
                    let from_to = format!("{} → {}: ", status_str(current), status_str(target));
                    violation.detail.insert_str(0, &from_to);
                    violation
                }),
            );
            let (rr, exclude_lanes) =
                active_require_review(ctx).expect("`reviews` implies an active require_review");
            let (unwaivable, gaps) = review_checks(ctx, rr, exclude_lanes, &subject);
            blocking.extend(unwaivable);
            waivable.extend(gaps);
        }
        if let Some(note) =
            canon_gate::review_gate::unmigrated_review_note(ctx).map(crate::served::gate_said)
        {
            crate::warn_err!(
                "REVIEW_RECORDS_UNMIGRATED",
                "canon subjects move: advisory: {note}"
            );
        }
    }
    let mut brief_gap = None;
    if let (true, Some(ctx)) = (ships, &gate_context) {
        let shared = ShipReads {
            code_tree: &code_tree,
            flow_changes: &flow_changes,
            workflows: &crate::workflow::record::Workflows::lazy(
                &repo,
                ctx.records(),
                &flow_changes,
            ),
            flow_scenarios: &crate::brief_check::FlowScenarios::lazy(&repo, &ctx.scenario_states),
        };
        let standing = ship_standing(&repo, ctx, &shared, &subject, &judged, true);
        blocking.extend(standing.held);
        waivable.extend(standing.reviews);
        brief_gap = standing.brief;
    }
    for violation in &mut waivable {
        violation.detail = format!(
            "{} → {}: {}",
            status_str(current),
            status_str(target),
            violation.detail
        );
    }
    approve_call = approve_call.or_else(|| brief_gap.as_ref().and_then(|gap| gap.call.clone()));
    let review_gaps = !waivable.is_empty();
    // Whether a scenario lacks its review or a blocker is still open: a blocker closed `fixed` names its own step.
    let unreviewed = waivable.iter().any(|v| {
        !canon_gate::remedy::is_reverify(v)
            && canon_gate::remedy::brief_review_step(v).is_none()
            && canon_gate::remedy::look_step(v).is_none()
    });
    waivable.extend(brief_gap.iter().map(|gap| gap.violation.clone()));
    // A brief edited after its approval (0.62.2) stops neither move: the record names it.
    let carried: Vec<crate::brief::Carried> = match &gate_context {
        Some(ctx) if ships || reopens => judged
            .iter()
            .filter_map(|change| {
                crate::brief::brief_of(&repo, states, &subject, std::slice::from_ref(change))
            })
            .filter_map(|brief| crate::brief::carried(ctx, &brief))
            .collect(),
        _ => Vec::new(),
    };

    // A server words the findings once they are all gathered. What `canon gate check` compares with its own, the ship
    // guard's, stays as the gate wrote it until the check words both.
    crate::served::violations(&mut blocking);
    crate::served::violations(&mut waivable);

    // Advisory mode (0.62): the move is made when only process reasons stand against it. One reason of another kind
    // refuses it with every reason named, as without the mode. What `--override-reason` waives stays an override.
    let mut tolerance = crate::advisory::Tolerance::of(&repo);
    let overridden = override_reason.is_some();
    let only_process = blocking
        .iter()
        .chain(waivable.iter().filter(|_| !overridden))
        .all(Violation::is_process);
    let anything = !blocking.is_empty() || (!overridden && !waivable.is_empty());
    if anything && only_process && tolerance.on().is_some() {
        let mut passed = std::mem::take(&mut blocking);
        if !overridden {
            passed.append(&mut waivable);
        }
        for violation in passed {
            let cause = crate::gate_refusal::Cause::of_class(violation.class, violation.line());
            let refusal = crate::gate_refusal::refusal(vec![cause], ADVISORY_HINT);
            if let Err(error) = tolerance.allow(refusal, &violation.subject) {
                return error.emit("canon subjects move", json);
            }
        }
    }

    if !blocking.is_empty() {
        let mut hints: Vec<String> = crate::reverify::look_hints(blocking.iter().chain(&waivable));
        hints.extend(crate::reverify::hint(
            &repo,
            gate_context.as_ref(),
            &code_tree,
            &subject,
            &blocking.iter().chain(&waivable).collect::<Vec<_>>(),
        ));
        hints.extend(crate::reverify::brief_review_hints(
            blocking.iter().chain(&waivable),
        ));
        if let Some(ctx) = &gate_context {
            let divergent = divergent_cells(ctx, subject_id, &blocking);
            if !divergent.is_empty() {
                hints.push(canon_gate::acceptance::hint(&divergent));
            }
        }
        if override_reason.is_some() {
            hints.push("--override-reason waives only the review checks (unreviewed-promotion, open-blocker); the violations above that are not review checks still refuse this transition".to_string());
        }
        hints.extend(approve_call.iter().map(|call| {
            format!("the human answers every brief named above with one call: {call}")
        }));
        if hints.is_empty() {
            hints.push("fix each violation above (`canon gate check` lists them with their causes), then run this transition again".to_string());
        }
        hints.extend(pending_note.iter().cloned());
        let causes = blocking
            .iter()
            .chain(&waivable)
            .map(|v| crate::gate_refusal::Cause::of_class(v.class, v.line()))
            .collect();
        return crate::gate_refusal::refusal(causes, &hints.join("; "))
            .emit("canon subjects move", json);
    }

    // A waiver, a reopen note, and a transition reason belong to the
    // transition that needed them: every write starts without any, so
    // none carries forward.
    subject.status_override = None;
    subject.reopen = None;
    subject.status_reason = None;
    if !waivable.is_empty() {
        let Some(reason) = override_reason else {
            let mut fixes: Vec<String> = Vec::new();
            if unreviewed {
                fixes.push("record an independent review (`canon reviews scenario`) and close blocker findings".to_string());
            }
            fixes.extend(crate::reverify::look_hints(&waivable));
            fixes.extend(crate::reverify::brief_review_hints(&waivable));
            if brief_gap.is_some() {
                fixes.push(match &approve_call {
                    Some(call) => format!("get the human's answer to the briefs; {call}"),
                    None => "get the human's answer to the brief (show it with `canon briefs get --body`, ask, and record an explicit approval with `canon briefs approve --relayed-via <tool> --relay-ref <source>`)".to_string(),
                });
            }
            let reverify: Vec<&Violation> = waivable
                .iter()
                .filter(|v| canon_gate::remedy::is_reverify(v))
                .collect();
            if reverify
                .iter()
                .any(|v| !canon_gate::remedy::is_scoped_reverify(v))
            {
                let commands = gate_context.as_ref().map_or_default(|ctx| {
                    crate::reverify::batch_commands_of(&repo, ctx, &code_tree, &subject)
                });
                fixes.push(match commands.as_slice() {
                    [] => "record the suite again with `canon evidence add-all` and a --report for each test report of the suite (a review stays current while the verdicts and checks are the same)".to_string(),
                    many => format!("record the suite again for the scenarios named with {} (a review stays current while the verdicts and checks are the same)", many.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join("; ")),
                });
            } else if !reverify.is_empty() {
                fixes.push("record evidence again for the scenarios named with `canon evidence add --project <root> --scenario <id> --report <junit|cucumber|swift-testing>:<path> --role implementer`, one each (a review stays current while the verdicts and checks are the same)".to_string());
            }
            let causes = waivable
                .iter()
                .map(|v| crate::gate_refusal::Cause::of_class(v.class, v.line()))
                .collect();
            return crate::gate_refusal::refusal(
                causes,
                &format!(
                    "{}, or pass --override-reason <text> to move anyway; the waiver is recorded on the subject{}{}",
                    fixes.join("; "),
                    if review_gaps { " and `canon gate check` keeps listing these gaps" } else { "" },
                    pending_note.iter().map(|note| format!("; {note}")).collect::<String>()
                ))
                .emit("canon subjects move", json);
        };
        for v in &waivable {
            crate::warn_err!(
                "OVERRIDE_REFUSAL_WAIVED",
                "canon subjects move: waived {}",
                v.line()
            );
        }
        let waived: std::collections::BTreeSet<WaivedViolation> = waivable
            .iter()
            .map(|v| WaivedViolation {
                class: v.class.as_str().to_string(),
                subject: v.subject.clone(),
            })
            .collect();
        let count = waived.len();
        subject.status_override = Some(StatusOverride {
            to: target,
            reason: reason.to_string(),
            waived: waived.into_iter().collect(),
            actor: crate::role::attributed(actor_id, None, session),
        });
        crate::warn_err!(
            "OVERRIDE_RECORDED",
            "canon subjects move: override recorded by `{actor_id}` for the {count} violation(s) above: {reason}; a gap that appears later is not covered"
        );
    } else if override_reason.is_some() {
        crate::warn_err!("OVERRIDE_REASON_UNUSED", "canon subjects move: --override-reason not recorded — no review check refused this transition");
    }
    if let (true, Some(reason)) = (reopens, reason) {
        let change = judged.last().cloned();
        let into = match &change {
            Some(change) => format!(
                "keep the follow-up in its approved change `{}`",
                change.as_str()
            ),
            None => "keep the follow-up in its change".to_string(),
        };
        crate::warn_err!(
            "SUBJECT_REOPENED",
            "canon subjects move: reopened `{}` from shipped, recorded by `{actor_id}`: {reason}; {into}, then scenario, evidence and review; shipping again runs every guard",
            subject_id.as_str()
        );
        subject.reopen = Some(Reopen {
            reason: reason.to_string(),
            change,
            actor: crate::role::attributed(actor_id, None, session),
        });
    }
    if let Some(reason) = reason {
        subject.status_reason = Some(StatusReason {
            reason: reason.to_string(),
            actor: crate::role::attributed(actor_id, None, session),
        });
    }

    subject.status = target;
    subject.envelope.at = Utc::now();
    subject.envelope.schema = RecordKind::Subject.schema_version();
    subject.envelope.digest = None;
    subject.envelope.authority = Some(crate::authority::for_policy(&repo));
    // The mark is this move's own, as the waiver is: an earlier one never carries over.
    subject.envelope.advisory = tolerance.mark();
    subject.approval_carried = carried.iter().map(|carried| carried.note.clone()).collect();
    // Every refusal is behind us: the refresh this writer owes (`effectNote`) happens now, with the write it belongs to.
    crate::inventory::refresh_stale_index(&repo, "canon subjects move");
    match registry.persist(&subject) {
        Ok(_) => {
            tolerance.say("canon subjects move");
            crate::brief::say_carried("canon subjects move", &carried);
            let pending: Vec<crate::json_out::Warning> = pending_note
                .iter()
                .map(|note| crate::json_out::Warning::new("BRIEF_DRAFT_PENDING", note.clone()))
                .collect();
            report_subject_warning(
                &repo,
                &subject,
                "move",
                Some(true),
                json,
                &format!(
                    "canon subjects move: {} → {} — {}",
                    subject_id.as_str(),
                    status_str(target),
                    crate::write_mode::DIRECT
                ),
                &pending,
            );
            0
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon subjects move", json),
    }
}

/// What follows a reason advisory mode let a move past.
const ADVISORY_HINT: &str =
    "add what it names, or `canon gate check` fails on the shipped subject once the mode ends";

/// What leads every detail of the ship guard.
const SHIP_PREFIX: &str = "verifying → shipped: ";

/// What the ship guard reads besides the records of the context, each at most once for whoever holds it.
#[derive(Clone, Copy)]
pub(crate) struct ShipReads<'a, 'r> {
    pub code_tree: &'a crate::reverify::CodeTreeMemo,
    pub flow_changes: &'a crate::brief_check::FlowChangesIndex,
    pub workflows: &'a crate::workflow::record::Workflows<'r>,
    pub flow_scenarios: &'a crate::brief_check::FlowScenarios<'r>,
}

/// The part of the `verifying → shipped` guard `--override-reason` does not waive, for a subject that answers for the
/// changes `judged`: evidence of the ledger that does not read, of whatever scenario; [`ship_gate_violations`], the roots
/// whose index cannot be refreshed, the brief check, the chores, CI runs, proofs, the review round cap and the workflows.
fn ship_blocking(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
    judged: &[ChangeId],
) -> Vec<Violation> {
    let subject_id = &subject.subject_id;
    let mut blocking: Vec<Violation> = canon_gate::ledger::unread_evidence(ctx)
        .map(|mut violation| {
            violation.detail.insert_str(0, SHIP_PREFIX);
            violation
        })
        .collect();
    blocking.extend(ship_gate_violations(ctx, subject_id));
    // The same decision `canon gate check` fails on (0.16 M6): shipping on
    // an index the `.feature` edits are not in would ship ungraded specs.
    blocking.extend(
        crate::inventory::unrefreshable_roots(repo, ctx.records())
            .into_iter()
            .map(|root| root.violation(SHIP_PREFIX)),
    );
    blocking.extend(brief_check_violations(
        repo,
        ctx,
        shared.flow_scenarios,
        subject_id,
        judged,
    ));
    blocking.extend(crate::reverify::chore_violations(
        repo,
        ctx,
        shared.code_tree,
        subject,
    ));
    blocking.extend(ci_run_violations(
        repo,
        ctx,
        shared.code_tree,
        subject_id,
        SHIP_PREFIX,
    ));
    blocking.extend(proof_violations(ctx, subject_id, SHIP_PREFIX));
    // 0.61: an over-cap review round with no escalation, on a change the subject answers for. Not waivable.
    blocking.extend(crate::round_cap::ship_violations(
        repo,
        ctx,
        &subject_change_ids(ctx, subject),
    ));
    blocking.extend(crate::workflow::commands::ship_violations(
        repo,
        ctx,
        shared.workflows,
        judged,
        SHIP_PREFIX,
        true,
    ));
    blocking
}

/// What the ship guard holds against the subjects that stand `shipped` by a move made under advisory mode (0.62), less
/// what `found` says already: `canon gate check` lists it as warnings while the mode is on and fails on it after. A
/// subject shipped normally has no mark and is not asked.
pub(crate) fn shipped_under_advisory(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    found: &[Violation],
) -> Vec<Violation> {
    let marked: Vec<&Subject> = canon_gate::spec_coverage::latest_subjects(ctx)
        .into_iter()
        .filter(|s| s.status == SubjectStatus::Shipped && s.envelope.advisory.is_some())
        .collect();
    if marked.is_empty() {
        return Vec::new();
    }
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let shared = ShipReads {
        code_tree,
        flow_changes: &flow_changes,
        workflows: &crate::workflow::record::Workflows::lazy(repo, ctx.records(), &flow_changes),
        flow_scenarios: &crate::brief_check::FlowScenarios::lazy(repo, &ctx.scenario_states),
    };
    let mut out = Vec::new();
    for subject in marked {
        for mut violation in ship_guard(repo, ctx, &shared, subject) {
            let bare = violation
                .detail
                .strip_prefix(SHIP_PREFIX)
                .unwrap_or(&violation.detail);
            let said = found.iter().any(|known| {
                known.class == violation.class
                    && known.subject == violation.subject
                    && known.detail == bare
            });
            if !said {
                violation.detail = format!(
                    "`{}` was shipped under advisory mode: {bare}",
                    subject.subject_id.as_str()
                );
                out.push(violation);
            }
        }
    }
    out
}

/// What `verifying → shipped` holds against a subject.
struct ShipStanding {
    /// What no override waives.
    held: Vec<Violation>,
    /// The review gaps `--override-reason` waives, without the transition.
    reviews: Vec<Violation>,
    /// The brief that is not approved, which it waives too.
    brief: Option<BriefGap>,
}

impl ShipStanding {
    /// What no override waives, and what one does.
    fn split(self) -> (Vec<Violation>, Vec<Violation>) {
        let mut waivable = self.reviews;
        waivable.extend(self.brief.map(|gap| gap.violation));
        (self.held, waivable)
    }
}

/// [`ShipStanding`] of `subject`, which answers for the changes `judged`: the one list the move, `canon status` and the red flag of a
/// shipped subject read. `announce` is false for a caller that moves nothing ([`brief_gap`]).
fn ship_standing(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
    judged: &[ChangeId],
    announce: bool,
) -> ShipStanding {
    let mut held = ship_blocking(repo, ctx, shared, subject, judged);
    let mut reviews = Vec::new();
    if let Some((rr, exclude_lanes)) =
        active_require_review(ctx).filter(|(rr, _)| rr.covers(SubjectStatus::Shipped))
    {
        let (unwaivable, gaps) = review_checks(ctx, rr, exclude_lanes, subject);
        held.extend(unwaivable);
        reviews = gaps;
    }
    ShipStanding {
        held,
        reviews,
        brief: brief_gap(
            repo,
            &ctx.change_states,
            subject,
            judged,
            "verifying → shipped",
            "shipping",
            announce,
        ),
    }
}

/// Why `canon subjects move <id> --to shipped` would refuse `subject` now, in the order the refusal lists it, each without the
/// transition it names (0.68, #441); empty when the move is made. `canon status` asks before it names the move.
pub(crate) fn ship_refusals(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
) -> Vec<Violation> {
    let changes = subject_change_ids(ctx, subject);
    let judged =
        crate::brief::governing(repo, ctx, shared.flow_changes, subject, &changes).judged();
    if let Some(error) = crate::old_briefs::refusal_among(repo, &judged) {
        return vec![Violation::new(
            FailureClass::UnreviewedPromotion,
            subject.subject_id.as_str(),
            error.message(),
        )
        .with_command("canon migrate --json")];
    }
    let (mut held, waivable) = ship_standing(repo, ctx, shared, subject, &judged, false).split();
    held.extend(waivable);
    if held.is_empty() {
        return held;
    }
    // Advisory mode lets process reasons past, when nothing else stands against the move.
    if held.iter().all(Violation::is_process) && crate::advisory::Tolerance::of(repo).on().is_some()
    {
        return Vec::new();
    }
    for violation in &mut held {
        if let Some(bare) = violation.detail.strip_prefix(SHIP_PREFIX) {
            violation.detail = bare.to_string();
        }
    }
    crate::served::violations(&mut held);
    held
}

/// Everything `verifying → shipped` would hold against `subject` now, less what its own waiver covers.
fn ship_guard(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
) -> Vec<Violation> {
    let changes = subject_change_ids(ctx, subject);
    let judged =
        crate::brief::governing(repo, ctx, shared.flow_changes, subject, &changes).judged();
    let (mut held, waivable) = ship_standing(repo, ctx, shared, subject, &judged, false).split();
    // The round cap judges open changes only, and this move closed the change: a round it was let past stays asked for.
    let passed = subject
        .envelope
        .advisory
        .as_ref()
        .map_or(&[][..], |mark| mark.passed.as_slice());
    for violation in canon_gate::review_round_cap::change_violations(ctx, &changes) {
        if passed.iter().any(|p| p.subject == violation.subject) && !held.contains(&violation) {
            held.push(violation);
        }
    }
    let waiver = subject
        .status_override
        .as_ref()
        .filter(|waiver| waiver.to == subject.status);
    held.extend(
        waivable
            .into_iter()
            .filter(|v| !waiver.is_some_and(|waiver| waiver.covers(v.class.as_str(), &v.subject))),
    );
    held
}

/// `canon subjects get <id>` (0.21 D1): show the subject and write
/// nothing. `--override-reason` and `--reason` belong to `canon subjects move`.
pub fn run_show(repo: &Path, subject_id: &SubjectId, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = match crate::stores::open_store(&canon_yaml_path) {
        Ok(r) => r,
        Err(e) => return crate::read_cause::store_cli_error(&e).emit("canon subjects get", json),
    };
    let subject = match find_subject(&registry, subject_id) {
        Ok(Some(s)) => s,
        Ok(None) => return crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist", subject_id.as_str())).hint(atip::Hint::text("`canon subjects create --id <id> --domain <domain> --title <title>` creates it; check the id against the subjects `canon status` lists")).emit("canon subjects get", json),
        Err(e) => return crate::read_cause::repo_error(e).emit("canon subjects get", json),
    };
    // The cache effect `effectNote` declares, after every refusal: a subject that does not exist leaves the index as it was (spec 12.2).
    crate::inventory::refresh_stale_index(&repo, "canon subjects get");
    let schemas = SchemaRegistry::load();
    let ctx = match GateContext::load(GateCtx::from_repo(&repo), &schemas, Utc::now()) {
        Ok(ctx) => ctx,
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string()).emit("canon subjects get", json)
        }
    };
    let live_proof_waiting = canon_gate::proof::live_waiting(&ctx, &subject.subject_id).len();
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let shared = crate::workflow::record::Workflows::lazy(&repo, ctx.records(), &flow_changes);
    let workflows: Vec<crate::workflow::commands::WorkflowSummary> = subject
        .change_ids
        .iter()
        .filter_map(|change| crate::workflow::commands::summary(&shared, change))
        .collect();
    if json {
        let mut report = SubjectReport::of(&subject);
        report.live_proof_waiting = Some(live_proof_waiting).filter(|n| *n > 0);
        report.workflows = workflows;
        crate::json_out::data("subjects get", &report);
    } else {
        println!(
            "canon subjects get: {} ({}, {}) — {}",
            subject.subject_id.as_str(),
            subject.domain,
            status_str(subject.status),
            subject.title
        );
        if !subject.summary.is_empty() {
            println!("  summary: {}", subject.summary);
        }
        println!("  owner: {}", subject.owner_role.as_str());
        if !subject.change_ids.is_empty() {
            println!(
                "  changes: {}",
                subject
                    .change_ids
                    .iter()
                    .map(canon_model::ChangeId::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if let Some(reopen) = &subject.reopen {
            println!("  reopened: {}", reopen.reason);
        }
        if let Some(note) = &subject.status_reason {
            println!("  reason: {}", note.reason);
        }
        if live_proof_waiting > 0 {
            println!("  @proof:live waiting for live evidence: {live_proof_waiting}");
        }
        for summary in &workflows {
            for line in summary.lines() {
                println!("  workflow [{}]: {line}", summary.change);
            }
        }
    }
    0
}

/// Print, on stderr, which review checks this transition runs and which
/// it skips. Silent when `policy.yaml` has no `require_review`, so a repo
/// that never opted in sees exactly the pre-0.12 output.
fn report_review_guard(
    policy: &PolicyResolution,
    from: SubjectStatus,
    to: SubjectStatus,
    changes: usize,
) {
    let rr: &RequireReview = match &policy.spec_coverage {
        Some(SpecCoverage::Active {
            require_review: Some(rr),
            ..
        }) => rr,
        Some(SpecCoverage::Invalid { .. }) => {
            crate::warn_err!("POLICY_SPEC_COVERAGE_INVALID", "canon subjects move: review guard skipped — policy.yaml's `spec_coverage` section{} is invalid, so whether review is required cannot be read; `canon gate check` reports why", crate::served::within(canon_model::paths::POLICY_FILE));
            return;
        }
        _ => return,
    };
    let scope = if rr.scope.is_empty() {
        "every status".to_string()
    } else {
        rr.scope
            .iter()
            .map(|s| status_str(*s))
            .collect::<Vec<_>>()
            .join(", ")
    };
    crate::human_err!("canon subjects move: review guard for {} → {} (spec_coverage.require_review, scope: {scope})", status_str(from), status_str(to));
    if from == SubjectStatus::Shipped && to == SubjectStatus::Verifying {
        crate::human_err!("canon subjects move:   skipped unreviewed-promotion — a reopen moves the subject back to fix its gaps; shipping again runs it");
        crate::human_err!("canon subjects move:   skipped open-blocker — a reopen moves the subject back to fix its gaps; shipping again runs it");
        return;
    }
    if !rr.covers(to) {
        crate::human_err!("canon subjects move:   skipped unreviewed-promotion — `{}` is not in require_review.scope", status_str(to));
        crate::human_err!(
            "canon subjects move:   skipped open-blocker — `{}` is not in require_review.scope",
            status_str(to)
        );
        return;
    }
    let rule = if rr.distinct_actor {
        "a signed review, current with the spec and evidence it pinned, by an actor, and from a session, other than its evidence's"
    } else {
        "a signed review, current with the spec and evidence it pinned"
    };
    crate::human_err!(
        "canon subjects move:   ran unreviewed-promotion — every owned scenario needs {rule}"
    );
    if rr.block_on_findings {
        crate::human_err!("canon subjects move:   ran open-blocker — {changes} adopted change(s) checked for open blocker findings");
    } else {
        crate::human_err!("canon subjects move:   skipped open-blocker — require_review.block_on_findings is false");
    }
}

/// The `require_review` checks a transition into its scope runs for
/// `subject`: `(unwaivable, waivable)` — every malformed finding
/// (unwaivable: it might be an open blocker) and [`subject_guard`]'s
/// review and open-blocker gaps (waivable).
fn review_checks(
    ctx: &GateContext,
    rr: &RequireReview,
    exclude_lanes: &[String],
    subject: &Subject,
) -> (Vec<Violation>, Vec<Violation>) {
    (
        malformed_findings(ctx, rr),
        subject_guard(ctx, rr, exclude_lanes, subject),
    )
}

/// What the `verifying → shipped` guard would refuse `subject` on, from
/// `ctx` alone: [`ship_gate_violations`] (ownership, verdicts, cases,
/// audits, an unreadable scenario kind) and, when `require_review`
/// covers `shipped`, [`review_checks`], less any review gap the
/// subject's current waiver recorded (as `canon gate check` reports it
/// as an advisory). The same functions [`run_move`] runs, so `canon
/// status`'s red flag on a shipped subject (0.18 D3) and the ship guard
/// cannot disagree. The brief and the unrefreshable-index check are not
/// here: status reports both on their own.
pub(crate) fn shipped_gate_gaps(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    workflows: &crate::workflow::record::Workflows<'_>,
    subject: &Subject,
) -> Vec<Violation> {
    let mut gaps = ship_gate_violations(ctx, &subject.subject_id);
    gaps.extend(crate::reverify::chore_violations(
        repo, ctx, code_tree, subject,
    ));
    gaps.extend(ci_run_violations(
        repo,
        ctx,
        code_tree,
        &subject.subject_id,
        "",
    ));
    gaps.extend(proof_violations(ctx, &subject.subject_id, ""));
    let changes = subject_change_ids(ctx, subject);
    gaps.extend(crate::round_cap::ship_violations(repo, ctx, &changes));
    let governing = crate::brief::governing(repo, ctx, flow_changes, subject, &changes);
    gaps.extend(crate::workflow::commands::ship_violations(
        repo,
        ctx,
        workflows,
        &governing.judged(),
        "",
        false,
    ));
    if let Some((rr, exclude_lanes)) =
        active_require_review(ctx).filter(|(rr, _)| rr.covers(SubjectStatus::Shipped))
    {
        let (unwaivable, waivable) = review_checks(ctx, rr, exclude_lanes, subject);
        let waiver = subject
            .status_override
            .as_ref()
            .filter(|waiver| waiver.to == subject.status);
        gaps.extend(unwaivable);
        gaps.extend(
            waivable.into_iter().filter(|v| {
                !waiver.is_some_and(|waiver| waiver.covers(v.class.as_str(), &v.subject))
            }),
        );
    }
    gaps
}

/// `spec_coverage.require_ci_run` when it covers `shipped` (0.40): the one rule `canon gate check` applies
/// ([`canon_gate::ci_run::scenario_violation`]), as of the code tree `code_tree` holds. `--override-reason`
/// does not waive it, so it is a blocking gap. `prefix` leads each detail (the guard's transition).
fn ci_run_violations(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    subject_id: &SubjectId,
    prefix: &str,
) -> Vec<Violation> {
    canon_gate::ci_run::subject_violations(ctx, subject_id, SubjectStatus::Shipped, || {
        code_tree.get(repo).map(str::to_string)
    })
    .into_iter()
    .map(|mut violation| {
        violation.detail = format!("{prefix}{}", violation.detail);
        violation
    })
    .collect()
}

/// `spec_coverage.require_proof` under `mode: require` when it covers `shipped` (0.56): the one rule
/// `canon gate check` applies ([`canon_gate::proof::scenario_violation`]). `--override-reason` does not waive
/// it, so it is a blocking gap. `prefix` leads each detail (the guard's transition).
fn proof_violations(ctx: &GateContext, subject_id: &SubjectId, prefix: &str) -> Vec<Violation> {
    canon_gate::proof::subject_violations(ctx, subject_id, SubjectStatus::Shipped)
        .into_iter()
        .map(|mut violation| {
            violation.detail = format!("{prefix}{}", violation.detail);
            violation
        })
        .collect()
}

/// The `verifying → shipped` evidence gate (contract, fail-closed). The
/// scenarios checked are the ones the subject OWNS through their
/// `@subject:` tag ([`subject_scenarios`]); there is no second,
/// hand-maintained link list to drift from the spec corpus.
///
/// Refuses, each as `uncovered-cell` with a distinguishing detail (the
/// CLOSED [`FailureClass`] set has no "divergent" or "unlinked" member —
/// by canon-gate design those are reported facts, never their own gate
/// class):
/// - the subject owns NO scenario: shipping with zero evidence is the
///   exact pass-by-seeing-nothing this gate exists to stop;
/// - an owned scenario has no ledger verdict;
/// - an owned scenario's latest verdict (for any authoring role) is
///   `Divergent`;
/// - `spec_coverage.require_cases` is set and an owned feature surface
///   carries no scenario of a required case (through the SAME
///   [`case_gaps`] rule `canon gate check` applies), so a subject cannot
///   ship on a spec that only describes its golden path;
/// - an owned scenario's latest audit is `refuted` — `false-success`
///   (0.15 D3), whatever its declared verdict — or, with
///   `spec_coverage.require_audit` covering `shipped`, an owned scenario
///   in the audit sample still owes an audit (`uncovered-cell`), through
///   [`canon_gate::audit::subject_audit_gaps`], the rule `canon gate
///   check` applies.
fn ship_gate_violations(gate_context: &GateContext, subject_id: &SubjectId) -> Vec<Violation> {
    let subject = subject_id.as_str();

    let owned = subject_scenarios(gate_context, subject_id);
    if owned.is_empty() {
        let set_aside = canon_gate::spec_coverage::all_scenarios(gate_context)
            .into_iter()
            .filter(|s| s.subject_id.as_ref() == Some(subject_id))
            .count();
        let why = if set_aside > 0 {
            format!("every scenario tagged `@subject:{subject}` ({set_aside}) was set aside by a closed change — shipping needs evidence, not an empty set; tag the scenarios of a change that is still planned{}", crate::served::within(".canon/specs"))
        } else {
            format!("no scenario is tagged `@subject:{subject}` — tag its scenarios{} and run `canon inventory sync`; shipping needs evidence, not an empty set", crate::served::within(".canon/specs"))
        };
        return vec![Violation::new(
            FailureClass::UncoveredCell,
            subject,
            format!("verifying → shipped: {why}"),
        )
        .process()];
    }

    let verdicts = latest_verdicts(gate_context);
    // evidence of other steps than the scenario has now is no evidence of it (0.68)
    let mut violations =
        canon_gate::freshness::text_violations(gate_context, owned.iter().copied(), SHIP_PREFIX);
    for scenario in &owned {
        let sid = scenario.scenario_id.as_str().to_string();
        let entries: Vec<&LedgerEntry> = canon_gate::verdicts_of(verdicts, &sid)
            .map(|(_, entry)| entry)
            .collect();
        if entries.is_empty() {
            violations.push(
                Violation::new(
                    FailureClass::UncoveredCell,
                    sid.clone(),
                    "verifying → shipped: no ledger verdict for this linked scenario",
                )
                .process(),
            );
        } else if let Some(divergent) = entries
            .iter()
            .find(|e| e.verdict == EvidenceVerdict::Divergent)
            .filter(|_| !canon_gate::acceptance::is_accepted(gate_context, scenario))
        {
            violations.push(
                Violation::new(
                    FailureClass::UncoveredCell,
                    sid.clone(),
                    format!(
                        "verifying → shipped: {}",
                        canon_gate::acceptance::divergent_detail(
                            gate_context,
                            scenario,
                            &divergent.agent_id
                        )
                    ),
                )
                .process(),
            );
        }
    }

    if let Some(SpecCoverage::Active {
        exclude_lanes,
        require_cases,
        ..
    }) = &gate_context.policy.spec_coverage
    {
        let counted = owned.iter().copied().filter(|s| {
            !s.lane
                .as_ref()
                .is_some_and(|lane| exclude_lanes.contains(lane))
        });
        for gap in case_gaps(counted, require_cases) {
            let mut violation = gap.violation();
            violation.detail = format!("verifying → shipped: {}", violation.detail);
            violations.push(violation);
        }
    }
    violations.extend(
        canon_gate::audit::subject_audit_gaps(gate_context, subject_id, SubjectStatus::Shipped)
            .into_iter()
            .map(|mut violation| {
                violation.detail = format!("verifying → shipped: {}", violation.detail);
                violation
            }),
    );
    violations
}

/// The `(project_id, scenario_id)` of each divergent-verdict refusal among
/// `blocking` ([`canon_gate::acceptance::DIVERGENT_DETAIL`]), for the hint
/// that names the way out.
fn divergent_cells(
    ctx: &GateContext,
    subject_id: &SubjectId,
    blocking: &[Violation],
) -> Vec<(String, String)> {
    let owned = subject_scenarios(ctx, subject_id);
    blocking
        .iter()
        .filter(|v| {
            v.class == FailureClass::UncoveredCell
                && v.detail.contains(canon_gate::acceptance::DIVERGENT_DETAIL)
        })
        .filter_map(|v| owned.iter().find(|s| s.scenario_id.as_str() == v.subject))
        .map(|s| {
            (
                s.project_id.as_str().to_string(),
                s.scenario_id.as_str().to_string(),
            )
        })
        .collect()
}

/// The `verifying → shipped` brief-structure check (0.19 D2): the blocker
/// rules of `canon briefs check` over the brief of each change the subject
/// answers for (`judged`, 0.31), one `unreviewed-promotion` per brief naming
/// each finding. Not waivable by `--override-reason`: the brief waives its
/// own findings, one rule in one section (`canon:waive`). Nothing for a
/// change with no such brief, a pre-0.19 brief, or no blocker.
fn brief_check_violations(
    repo: &Path,
    ctx: &GateContext,
    flows: &crate::brief_check::FlowScenarios<'_>,
    subject_id: &SubjectId,
    judged: &[ChangeId],
) -> Vec<Violation> {
    judged
        .iter()
        .filter_map(|change| {
            let findings = crate::brief_check::guard_blockers(repo, ctx, flows, change);
            if findings.is_empty() {
                return None;
            }
            let listed = findings
                .iter()
                .map(|f| format!("{} [{}] line {}", f.rule, f.section.as_deref().unwrap_or("-"), f.line))
                .collect::<Vec<_>>()
                .join("; ");
            let which = if judged.len() == 1 { "the brief".to_string() } else { format!("the brief of `{}`", change.as_str()) };
            Some(Violation::new(
                FailureClass::UnreviewedPromotion,
                subject_id.as_str(),
                format!("verifying → shipped: {which} has {} blocker finding(s): {listed}; `canon briefs check` shows them", findings.len()),
            ).with_command(format!("canon briefs check {}", change.as_str())).process())
        })
        .collect()
}

/// The reopen check (0.18 D3, 0.31): `shipped → verifying` needs every
/// change the subject answers for to be approved now, or to have no brief to
/// answer. Otherwise it refuses with the same `unreviewed-promotion` the
/// ship guard prints, naming every brief to approve; `--override-reason`
/// does not waive it.
fn reopen_violation(
    repo: &Path,
    states: &[canon_model::ChangeState],
    subject: &Subject,
    judged: &[ChangeId],
) -> Option<BriefGap> {
    brief_gap(
        repo,
        states,
        subject,
        judged,
        "shipped → verifying",
        "reopening",
        true,
    )
}

/// What the brief check found: the violation, and, with several briefs to
/// approve, the one call that answers them all.
struct BriefGap {
    violation: Violation,
    call: Option<String>,
}

/// The brief check of `transition` (`verb` is how its advisory names it), the
/// ship guard's and [`reopen_violation`]: one `unreviewed-promotion` naming the
/// subject and every brief of `judged` that [`crate::brief::brief_of`], the
/// decision `canon status` reports, reads as enforced and not approved. An
/// unapproved brief that is not enforced (nothing to answer) prints an advisory
/// instead, when `announce` is set: false for a caller that moves nothing. `None`
/// when every brief is approved or not enforced, or the subject needs none.
/// `judged` is [`crate::brief::Governing::judged`].
fn brief_gap(
    repo: &Path,
    states: &[canon_model::ChangeState],
    subject: &Subject,
    judged: &[ChangeId],
    transition: &str,
    verb: &str,
    announce: bool,
) -> Option<BriefGap> {
    let id = subject.subject_id.as_str();
    // No adopted change at all: one status with no change, an advisory only.
    let briefs: Vec<crate::brief::BriefStatus> = if judged.is_empty() {
        crate::brief::brief_of(repo, states, subject, &[])
            .into_iter()
            .collect()
    } else {
        judged
            .iter()
            .filter_map(|change| {
                crate::brief::brief_of(repo, states, subject, std::slice::from_ref(change))
            })
            .collect()
    };
    let mut blockers: Vec<&crate::brief::BriefStatus> = Vec::new();
    for brief in briefs.iter().filter(|brief| !brief.approved) {
        if brief.enforced {
            blockers.push(brief);
            continue;
        }
        if !announce {
            continue;
        }
        let why = match &brief.change {
            Some(change) => format!(
                "its adopted change `{change}` has no brief (no {}/{change}/brief.md)",
                canon_model::paths::CHANGES_DIR
            ),
            None => format!("{id} adopts no change"),
        };
        crate::warn_err!("BRIEF_UNAPPROVED_NOT_ENFORCED", "canon subjects move: advisory: {id}'s brief is not approved — {why}, so there is no brief to answer and {verb} is not refused");
    }
    if blockers.is_empty() {
        return None;
    }
    let named = blockers
        .iter()
        .map(|brief| brief.unanswered())
        .collect::<Vec<_>>()
        .join("; ");
    let record = crate::brief::record_all(&blockers);
    let lead = match (verb, blockers.len()) {
        ("reopening", 1) => "reopening needs the approved scope, and the brief is not approved",
        ("reopening", _) => {
            "reopening needs every brief the subject answers for approved, and these are not"
        }
        _ => "brief not approved",
    };
    let call = (blockers.len() > 1).then(|| crate::brief::approve_all_call(&blockers));
    let violation = Violation::new(
        FailureClass::UnreviewedPromotion,
        id,
        format!("{transition}: {lead} — {named}; a human must answer the brief; {record}"),
    )
    .process();
    Some(BriefGap { violation, call })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forward_chain_and_the_reopen_are_the_only_paths() {
        use SubjectStatus::*;
        assert!(is_valid_transition(Proposed, Specced));
        assert!(is_valid_transition(Specced, Building));
        assert!(is_valid_transition(Building, Verifying));
        assert!(is_valid_transition(Verifying, Shipped));
        // The one backward step: reopening a shipped subject (0.18 D3).
        assert!(is_valid_transition(Shipped, Verifying));
        // Skips, other backward steps, and self-loops are all invalid.
        assert!(!is_valid_transition(Proposed, Building));
        assert!(!is_valid_transition(Building, Proposed));
        assert!(!is_valid_transition(Building, Building));
        assert!(!is_valid_transition(Shipped, Building));
        assert!(!is_valid_transition(Verifying, Building));
    }

    #[test]
    fn any_non_retired_state_may_retire_but_retired_is_terminal() {
        use SubjectStatus::*;
        for from in [Proposed, Specced, Building, Verifying, Shipped] {
            assert!(
                is_valid_transition(from, Retired),
                "{from:?} must be allowed to retire"
            );
        }
        assert!(!is_valid_transition(Retired, Retired));
        assert!(!is_valid_transition(Retired, Proposed));
    }

    #[test]
    fn status_wire_strings_round_trip_through_the_parser() {
        for status in [
            SubjectStatus::Proposed,
            SubjectStatus::Specced,
            SubjectStatus::Building,
            SubjectStatus::Verifying,
            SubjectStatus::Shipped,
            SubjectStatus::Retired,
        ] {
            assert_eq!(parse_status(status_str(status)).unwrap(), status);
        }
        parse_status("not-a-state").unwrap_err();
    }
}
