//! `canon migrate`'s review pinning (0.23 D6): rewrites the reviews and
//! accepted divergences that predate 0.23's pins to what the evidence says
//! now, so the gate needs one freshness rule and no compatibility branch.
//!
//! # What is converted
//! The gate reads one pin: the scenario's spec digest and, per role, the
//! verdict and checks of its latest evidence ([`canon_gate::freshness`]).
//! Two older shapes cannot be compared that way:
//!
//! - **0.15–0.22 reviews and acceptances** pin the evidence *record files*
//!   they saw. Current under that rule means the spec pin still matches the
//!   scenario and the latest evidence record per role is the pinned file.
//! - **pre-0.15 reviews** pin nothing, only the commit they reviewed.
//!   Current means no declared evidence is newer than the review and the
//!   scenario's digest at that commit is its digest now
//!   ([`crate::migrate_legacy_pins`], read out of git). Newer evidence
//!   settles it without git.
//!
//! A *current* one is rewritten in place with the 0.23 pin of the scenario
//! as it reads now, keeping its envelope, reviewer and artifacts. Every
//! other one is left alone and listed ([`LeftReview`]): its scenario
//! changed, its evidence is newer, or it cannot be checked (no commit id, a
//! commit or scenario that is not there, not a git checkout). The gate reads
//! a review without the 0.23 pin as stale, so the scenario needs a new
//! review; a later run judges the old one again. A review of a scenario no
//! `.feature` file declares any more reviews nothing the gate reads, and is
//! left alone too.
//!
//! # History a clone leaves out
//! When the answer of a review the gate still waits for is in history the
//! clone leaves out, the run refuses whole, before its first write
//! ([`MissingHistory`]): a preview and a commit judge every review first.
//!
//! The old record is replaced, not appended to: the new one carries the
//! same `at`, so two versions would tie, and git keeps the history.
//! Running it again finds nothing more to convert.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::freshness::{current_checks, current_pins, scenario_evidence};
use canon_gate::lint::{Level, Options, RuleId};
use canon_gate::review_gate::{in_effect_reviews, review_gap};
use canon_gate::spec_coverage::{latest_by_key, latest_scenarios};
use canon_gate::{GateContext, GateCtx};
use canon_model::EvidenceViolation;
use canon_model::{
    CheckPin, Divergence, DivergenceStatus, EvidencePin, PinnedSpec, ProjectId, RecordKind, Review,
    Scenario, ScenarioId,
};
use canon_policy::SchemaRegistry;
use canon_store::git_tier::GitTier;
use canon_store::snapshot::Snapshot;
use canon_store::tier::{StoreError, Tier, TierQuery};
use chrono::{SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::migrate_legacy_pins::{self, HistoryError, Lack, LegacyPins, PinnedScenario};
use crate::migrate_names::{v029, OldWorld};

/// How one old review stands under the rule it was written under.
enum Judgement {
    Current,
    /// Left as it is: why, and what was found.
    Left(LeftReason, String),
    /// Only a pre-0.15 review: its answer is in history the clone leaves out.
    NotFetched(Lack),
}

/// Why an old review stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LeftReason {
    ScenarioChanged,
    NewerEvidence,
    CannotCheck,
}

impl LeftReason {
    fn words(self) -> &'static str {
        match self {
            Self::ScenarioChanged => "scenario changed",
            Self::NewerEvidence => "newer evidence",
            Self::CannotCheck => "cannot check",
        }
    }
}

/// An old review a run leaves as it is, so it does not count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeftReview {
    pub project_id: String,
    pub scenario_id: String,
    pub reviewer: String,
    /// When the review was written (RFC 3339).
    pub at: String,
    pub reason: LeftReason,
    /// What was found.
    pub detail: String,
}

impl LeftReview {
    fn new(review: &Review, scenario: &Scenario, reason: LeftReason, detail: String) -> Self {
        Self {
            project_id: scenario.project_id.as_str().to_string(),
            scenario_id: scenario.scenario_id.as_str().to_string(),
            reviewer: review.reviewer.as_str().to_string(),
            at: review
                .envelope
                .at
                .to_rfc3339_opts(SecondsFormat::Micros, true),
            reason,
            detail,
        }
    }
}

/// The old reviews whose answer is in history this clone leaves out: the
/// run's refusal, with what brings the history in.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MissingHistory {
    pub reviews: usize,
    pub scenarios: BTreeSet<String>,
    /// The git commands, in the order to run them.
    pub commands: Vec<String>,
}

impl MissingHistory {
    /// The refusal's hint. Its second half is the way through for a clone
    /// nothing can complete: without git data the reviews cannot be checked,
    /// so the run leaves them instead of refusing.
    pub const HINT: &'static str = "complete the clone with the commands the message lists, or migrate from a fresh full clone; with no remote, or a remote that is itself shallow or partial, nothing completes the history: move the checkout's `.git` out of the checkout, run `canon migrate`, apply its plan with `canon migrate --commit --plan-digest <digest>` and move `.git` back, which leaves these reviews unchecked, so they do not count until each scenario is reviewed again (`canon reviews scenario`)";
}

impl std::fmt::Display for MissingHistory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scenarios: Vec<&str> = self.scenarios.iter().map(String::as_str).collect();
        write!(
            f,
            "cannot check {} review(s) written before canon 0.15, because this clone lacks the history they reviewed; scenario(s): {}. Nothing was written. Complete the clone, then run `canon migrate` again:",
            self.reviews,
            scenarios.join(", ")
        )?;
        for command in &self.commands {
            write!(f, "\n  {command}")?;
        }
        f.write_str("\nA fresh full clone (`git clone` without `--depth`, `--filter` or `--single-branch`) works too.")
    }
}

/// What a run found and (unless it was a dry run) did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Reviews pinned to evidence record files, now rewritten.
    pub record_pinned: usize,
    /// Pre-0.15 reviews that checked out against their commit, now rewritten.
    pub unpinned_current: usize,
    /// Old reviews left as they are.
    pub left: Vec<LeftReview>,
    /// Old reviews of a scenario no `.feature` file declares any more.
    pub gone: usize,
    /// Accepted divergences rewritten.
    pub acceptances: usize,
    /// Accepted divergences left stale.
    pub acceptances_stale: usize,
    /// Every record file the run rewrites (a preview lists the same ones): the record is replaced by a new file, so both paths are named.
    pub rewrites: Vec<Rewrite>,
}

/// One review or acceptance record replaced by its pinned successor, repo-relative.
#[derive(Debug, PartialEq, Eq)]
pub struct Rewrite {
    pub kind: RecordKind,
    pub from: Option<String>,
    pub to: String,
}

impl Report {
    fn converted(&self) -> usize {
        self.record_pinned + self.unpinned_current
    }

    /// The lines `canon migrate` prints: nothing when nothing was old.
    pub fn lines(&self, dry_run: bool) -> Vec<String> {
        let mut lines = Vec::new();
        let verb = if dry_run { "would pin" } else { "pinned" };
        if self.converted() > 0 {
            lines.push(format!(
                "canon migrate: {verb} {} review(s) to what their evidence says (the verdict and the checks of its latest record): {} were pinned to evidence records, {} to a commit before 0.15",
                self.converted(),
                self.record_pinned,
                self.unpinned_current
            ));
        }
        if !self.left.is_empty() {
            lines.push(format!(
                "canon migrate: {} {} old review(s) as they are; none of them counts until its scenario is reviewed again (`canon reviews scenario`), and a later `canon migrate` judges them again:",
                if dry_run { "would leave" } else { "left" },
                self.left.len()
            ));
            for left in &self.left {
                lines.push(format!(
                    "  {} (project {}), reviewed by {} at {}: {}: {}",
                    left.scenario_id,
                    left.project_id,
                    left.reviewer,
                    left.at,
                    left.reason.words(),
                    left.detail
                ));
            }
        }
        if self.gone > 0 {
            lines.push(format!(
                "canon migrate: left {} review(s) of scenarios no .feature file declares any more",
                self.gone
            ));
        }
        if self.acceptances > 0 {
            lines.push(format!(
                "canon migrate: {verb} {} accepted divergence(s) to what their evidence says",
                self.acceptances
            ));
        }
        if self.acceptances_stale > 0 {
            lines.push(format!("canon migrate: left {} stale accepted divergence(s) as they are; each needs `canon divergences accept` again", self.acceptances_stale));
        }
        lines
    }
}

/// Why a pin migration stopped.
#[derive(Debug, thiserror::Error)]
pub enum MigratePinsError {
    /// The ledger cannot be read into a gate context.
    #[error(transparent)]
    Context(#[from] canon_gate::GateContextError),
    /// The clone leaves out history a review's answer is in.
    #[error("{0}")]
    HistoryMissing(MissingHistory),
    /// Git cannot be asked about the reviewed commits.
    #[error("cannot read the reviewed commits: {0}")]
    History(#[from] HistoryError),
    /// A record kind's ledger cannot be read.
    #[error("cannot read the {kind} ledger: {source}")]
    ReadLedger {
        kind: &'static str,
        #[source]
        source: StoreError,
    },
    /// A migrated record cannot be serialized.
    #[error("cannot write the migrated {kind}: {source}")]
    Serialize {
        kind: &'static str,
        #[source]
        source: serde_json::Error,
    },
    /// A migrated record has no ledger file name.
    #[error("cannot place the migrated {kind}: {source}")]
    Place {
        kind: &'static str,
        #[source]
        source: EvidenceViolation,
    },
    /// A migrated record cannot be written.
    #[error("cannot write the migrated {kind}: {source}")]
    Write {
        kind: &'static str,
        #[source]
        source: StoreError,
    },
    /// The file the old record was read from cannot be removed.
    #[error("cannot replace {path}: {source}")]
    Remove {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

/// Convert every old-pinned review and acceptance of `repo` (module doc).
/// `apply: false` reports what would change and writes nothing.
pub fn run(repo: &Path, apply: bool) -> Result<Report, MigratePinsError> {
    run_in(repo, None, &OldWorld::default(), apply)
}

/// [`run`] over `ledger_root` instead of the repo's own (a preview of a ledger the renaming has not moved yet),
/// judging the file digests legacy pins hold against `old`, the 0.29 record of the evidence files.
pub fn run_in(
    repo: &Path,
    ledger_root: Option<&Path>,
    old: &OldWorld,
    apply: bool,
) -> Result<Report, MigratePinsError> {
    let mut ctx = GateCtx::from_repo(repo);
    if let Some(root) = ledger_root {
        ctx.ledger_root = root.to_path_buf();
    }
    let records = Snapshot::of(crate::migrate_layout::tier(&ctx.ledger_root));
    let mut ctx = GateContext::load_over(ctx, records, &SchemaRegistry::load(), Utc::now())?;
    if !apply {
        // A preview judges the reviews against the scenario index the migration rebuilds first, in memory, so it names the records the commit rewrites.
        crate::inventory::overlay_migration_index(&mut ctx);
    }
    let prefix = GateCtx::from_repo(repo)
        .ledger_root
        .strip_prefix(repo)
        .unwrap_or(&ctx.ctx.ledger_root)
        .to_path_buf();
    let live: BTreeMap<(&ProjectId, &ScenarioId), &Scenario> = latest_scenarios(&ctx)
        .into_iter()
        .map(|s| ((&s.project_id, &s.scenario_id), s))
        .collect();
    let tier = crate::migrate_layout::tier(&ctx.ctx.ledger_root);
    let file_digests = evidence_file_digests(old);
    let mut report = Report::default();

    let mut old_reviews: Vec<(&Review, &Scenario)> = Vec::new();
    for review in in_effect_reviews(&ctx)
        .into_iter()
        .filter(|r| r.pins.as_ref().is_none_or(|p| p.checks.is_none()))
    {
        let Some(scenario_id) = &review.scenario_id else {
            continue;
        };
        match live.get(&(&review.project_id, scenario_id)) {
            Some(&scenario) => old_reviews.push((review, scenario)),
            None => report.gone += 1,
        }
    }
    let to_read: Vec<&Review> = old_reviews
        .iter()
        .filter(|(review, scenario)| {
            review.pins.is_none() && !has_newer_evidence(&ctx, review, scenario)
        })
        .map(|(review, _)| *review)
        .collect();
    let legacy =
        migrate_legacy_pins::resolve(repo, &to_read, || crate::inventory::spec_sources(repo))?;

    // Every review is judged before the first write: a run that cannot judge one refuses whole.
    let rule = ctx.policy.lint.now(RuleId::REVIEW_MISSING);
    let distinct_actor = rule.level != Level::Off
        && matches!(
            rule.options,
            Options::ReviewMissing {
                distinct_actor: true,
                ..
            }
        );
    let mut current = Vec::new();
    let mut missing = MissingHistory::default();
    let (mut commits, mut files) = (false, false);
    for (review, scenario) in old_reviews {
        match judge(&ctx, review, scenario, &legacy, &file_digests) {
            Judgement::Current => {
                if review.pins.is_some() {
                    report.record_pinned += 1;
                } else {
                    report.unpinned_current += 1;
                }
                current.push((review, scenario));
            }
            Judgement::Left(reason, detail) => {
                report
                    .left
                    .push(LeftReview::new(review, scenario, reason, detail));
            }
            // A scenario another review covers is owed nothing, so it asks for no history.
            Judgement::NotFetched(_) if review_gap(&ctx, scenario, distinct_actor).is_none() => {
                report.left.push(LeftReview::new(
                    review,
                    scenario,
                    LeftReason::CannotCheck,
                    "this clone lacks the history it reviewed; another review of the scenario is current, so nothing is owed".to_string(),
                ));
            }
            Judgement::NotFetched(lack) => {
                missing.reviews += 1;
                missing
                    .scenarios
                    .insert(scenario.scenario_id.as_str().to_string());
                match lack {
                    Lack::Commit => commits = true,
                    Lack::Files => files = true,
                }
            }
        }
    }
    if missing.reviews > 0 {
        missing.commands = legacy.clone_history().completion_commands(commits, files);
        return Err(MigratePinsError::HistoryMissing(missing));
    }

    let on_disk = records_of::<Review>(&tier, RecordKind::Review)?;
    for (review, scenario) in current {
        let mut pinned = review.clone();
        let mut pins = current_pins(&ctx, scenario);
        if let Some(checks) = pins.checks.take() {
            pins.checks = Some(checks_for_schema(
                checks,
                pinned.envelope.schema,
                RecordKind::Review.schema_version(),
            ));
        }
        pinned.pins = Some(pins);
        pinned.envelope.digest = None;
        report.rewrites.push(rewrite(
            &tier,
            &prefix,
            &on_disk,
            review,
            &pinned,
            RecordKind::Review,
        )?);
        if !apply {
            continue;
        }
        replace(
            &tier,
            &ctx.ctx.ledger_root,
            &on_disk,
            review,
            &pinned,
            RecordKind::Review,
        )?;
    }

    let on_disk = records_of::<Divergence>(&tier, RecordKind::Divergence)?;
    for scenario in latest_scenarios(&ctx) {
        let Some(latest) = ctx
            .divergences
            .iter()
            .filter(|d| {
                d.project_id == scenario.project_id
                    && d.scenario_id == scenario.scenario_id
                    && matches!(d.status, DivergenceStatus::Accepted { .. })
            })
            .max_by_key(|d| (d.envelope.at, d.run_seq, d.round))
        else {
            continue;
        };
        let DivergenceStatus::Accepted {
            reason,
            tracking,
            expiry,
            role,
            judgment_kind,
            checks: None,
            evidence,
            relay,
            on_behalf_of,
            quoted_from,
        } = &latest.status
        else {
            continue;
        };
        let mut pinned_files = evidence.clone();
        pinned_files.sort();
        if pinned_files != legacy_evidence_pins(&ctx, scenario, &file_digests) {
            report.acceptances_stale += 1;
            continue;
        }
        report.acceptances += 1;
        let mut pinned = latest.clone();
        pinned.status = DivergenceStatus::Accepted {
            reason: reason.clone(),
            tracking: tracking.clone(),
            expiry: *expiry,
            role: role.clone(),
            judgment_kind: *judgment_kind,
            checks: Some(checks_for_schema(
                current_checks(&ctx, scenario),
                pinned.envelope.schema,
                RecordKind::Divergence.schema_version(),
            )),
            evidence: Vec::new(),
            relay: relay.clone(),
            on_behalf_of: on_behalf_of.clone(),
            quoted_from: quoted_from.clone(),
        };
        pinned.envelope.digest = None;
        report.rewrites.push(rewrite(
            &tier,
            &prefix,
            &on_disk,
            latest,
            &pinned,
            RecordKind::Divergence,
        )?);
        if !apply {
            continue;
        }
        replace(
            &tier,
            &ctx.ctx.ledger_root,
            &on_disk,
            latest,
            &pinned,
            RecordKind::Divergence,
        )?;
    }
    Ok(report)
}

/// Match each pin's wire shape to the record generation being rewritten so an
/// older-generation review or divergence keeps legacy `verdict` pins rather
/// than mixing 0.58a `verification` fields onto a pre-0.58a schema.
fn checks_for_schema(checks: Vec<CheckPin>, schema: u32, current: u32) -> Vec<CheckPin> {
    if schema >= current {
        return checks;
    }
    checks
        .into_iter()
        .map(|pin| {
            let verdict = pin.effective_verdict();
            CheckPin {
                role: pin.role,
                verdict,
                verification: None,
                validation: None,
                checks: pin.checks,
            }
        })
        .collect()
}

/// Whether `scenario` has declared evidence recorded after `review`.
fn has_newer_evidence(ctx: &GateContext, review: &Review, scenario: &Scenario) -> bool {
    scenario_evidence(ctx, scenario)
        .iter()
        .any(|e| e.envelope.at > review.envelope.at)
}

/// How `review` stands under the rule it was written under.
fn judge(
    ctx: &GateContext,
    review: &Review,
    scenario: &Scenario,
    legacy: &LegacyPins,
    file_digests: &BTreeMap<String, String>,
) -> Judgement {
    let left = |reason, detail: &str| Judgement::Left(reason, detail.to_string());
    if let Some(pins) = &review.pins {
        let spec_current = match pins.scenario_digest_scope {
            PinnedSpec::File => pins.scenario_digest == scenario.source_digest,
            PinnedSpec::Scenario => {
                scenario.scenario_digest.as_ref() == Some(&pins.scenario_digest)
            }
            PinnedSpec::Brief => false,
        };
        if !spec_current {
            return left(
                LeftReason::ScenarioChanged,
                "the spec it pinned is not the spec now",
            );
        }
        let mut pinned = pins.evidence.clone();
        pinned.sort();
        return if pinned == legacy_evidence_pins(ctx, scenario, file_digests) {
            Judgement::Current
        } else {
            left(
                LeftReason::NewerEvidence,
                "the evidence it pinned is not the latest",
            )
        };
    }
    if has_newer_evidence(ctx, review, scenario) {
        return left(
            LeftReason::NewerEvidence,
            "evidence was recorded after the review",
        );
    }
    let pin = &review.pin;
    let cannot_check = |detail: String| Judgement::Left(LeftReason::CannotCheck, detail);
    match legacy.get(review) {
        Some(PinnedScenario::Digest(at_pin)) => match &scenario.scenario_digest {
            Some(now) if now == at_pin => Judgement::Current,
            Some(_) => Judgement::Left(
                LeftReason::ScenarioChanged,
                format!("it differs from the scenario at the reviewed commit {pin}"),
            ),
            None => cannot_check("the scenario index holds no digest of it".to_string()),
        },
        Some(PinnedScenario::NoCommit) | None => {
            cannot_check(format!("the review names no commit id (`pin`: {pin:?})"))
        }
        Some(PinnedScenario::NotCheckout) => {
            cannot_check("this folder is not a git checkout".to_string())
        }
        Some(PinnedScenario::CommitMissing) => cannot_check(format!(
            "commit {pin} is not in this repository; if it exists elsewhere, run `git fetch <remote> {pin}` and preview again"
        )),
        Some(PinnedScenario::ScenarioMissing) => cannot_check(format!(
            "no feature file at commit {pin} holds the scenario"
        )),
        Some(PinnedScenario::NotFetched(lack)) => Judgement::NotFetched(*lack),
    }
}

/// What a 0.15–0.22 review or acceptance of `scenario` pinned right now:
/// the latest evidence record per role, each named by its 0.29 ledger file, the
/// natural key and digest of `kind=evidence_record/<key>__<digest>.json`. Judged
/// with the frozen 0.29 functions ([`v029`]): the live records are named by the
/// 0.30 rule and carry `kind: "evidence"`, so the 0.29 key, and the 12-hex digest
/// of the record with its 0.29 kind value, are computed the 0.29 way, and the
/// file digest comes from the record of the old world.
fn legacy_evidence_pins(
    ctx: &GateContext,
    scenario: &Scenario,
    file_digests: &BTreeMap<String, String>,
) -> Vec<EvidencePin> {
    let evidence = scenario_evidence(ctx, scenario);
    let mut pins: Vec<EvidencePin> = latest_by_key(&evidence, |e| {
        e.envelope
            .actor
            .role
            .as_ref()
            .map(|r| r.as_str().to_string())
    })
    .into_iter()
    .map(|record| {
        let body = serde_json::to_value(record).unwrap_or_default();
        let key = v029::evidence_key(&body);
        let typed = v029::typed_digest12(record);
        let digest = file_digests.get(&typed).cloned().unwrap_or(typed);
        EvidencePin { key, digest }
    })
    .collect();
    pins.sort();
    pins
}

/// The 0.29 file digest of each evidence record (the 12 hex characters of
/// `<natural_key>__<digest>.json`), by the 12-hex digest of the typed record
/// ([`v029::typed_digest12`]): the typed record leaves out raw-only keys
/// (`evidence.ref`, `staging_id`, …), so its own digest is not its file's. The
/// plan recorded both before it renamed anything.
fn evidence_file_digests(old: &OldWorld) -> BTreeMap<String, String> {
    old.file_digests()
}

/// Every record of `kind` in the ledger that reads as `T`, with the path it
/// is filed at (relative to the ledger root).
fn records_of<T: serde::de::DeserializeOwned>(
    tier: &GitTier,
    kind: RecordKind,
) -> Result<Vec<(T, String)>, MigratePinsError> {
    let read =
        tier.read(&TierQuery::kind(kind))
            .map_err(|source| MigratePinsError::ReadLedger {
                kind: kind.as_str(),
                source,
            })?;
    Ok(read
        .records
        .iter()
        .filter_map(|raw| {
            Some((
                serde_json::from_value::<T>(raw.0.clone()).ok()?,
                tier.path_of(kind, &raw.0).ok()?.display().to_string(),
            ))
        })
        .collect())
}

/// The files `old` is read from and `new` is written to, as the effect names them.
fn rewrite<T: canon_model::CanonRecord + PartialEq + serde::Serialize>(
    tier: &GitTier,
    prefix: &Path,
    on_disk: &[(T, String)],
    old: &T,
    new: &T,
    kind: RecordKind,
) -> Result<Rewrite, MigratePinsError> {
    let mut body = serde_json::to_value(new).map_err(|source| MigratePinsError::Serialize {
        kind: kind.as_str(),
        source,
    })?;
    if body
        .get("schema")
        .and_then(serde_json::Value::as_u64)
        .is_some_and(|s| s >= u64::from(kind.schema_version()))
    {
        if let Ok(digest) = canon_model::jcs::record_jcs_digest(&body) {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("digest".to_string(), serde_json::Value::String(digest));
            }
        }
    }
    let to = tier
        .path_of(kind, &body)
        .map_err(|source| MigratePinsError::Place {
            kind: kind.as_str(),
            source,
        })?;
    let from = on_disk
        .iter()
        .find(|(record, _)| record == old)
        .map(|(_, path)| prefix.join(path).display().to_string());
    Ok(Rewrite {
        kind,
        from,
        to: prefix.join(to).display().to_string(),
    })
}

/// Write `new` and remove the file `old` was read from. Unarchived: the
/// migrated record keeps `old`'s time, so the archive's latest-version
/// rule could pick either copy; this replacement removes `old` itself.
fn replace<T: canon_model::CanonRecord + PartialEq + serde::Serialize>(
    tier: &GitTier,
    ledger_root: &Path,
    on_disk: &[(T, String)],
    old: &T,
    new: &T,
    kind: RecordKind,
) -> Result<(), MigratePinsError> {
    let old_path = on_disk
        .iter()
        .find(|(record, _)| record == old)
        .map(|(_, path)| path.clone());
    tier.write_unarchived(new)
        .map_err(|source| MigratePinsError::Write {
            kind: kind.as_str(),
            source,
        })?;
    if let Some(path) = old_path {
        std::fs::remove_file(ledger_root.join(&path))
            .map_err(|source| MigratePinsError::Remove { path, source })?;
    }
    Ok(())
}
