//! The tests of draining the staging area.

mod divergence;

use canon_model::{Actor, Envelope, EvidenceVerdict, Sha};
use tempfile::TempDir;

use super::verbatim::obstruction_at;
use super::*;
use canon_model::DivergenceFields;
use canon_store::tier::{RawWrite, StoredRecord};

fn tiers(dir: &TempDir) -> (GitTier, GitTier) {
    let ledger_root = dir.path().join(".canon").join("ledger");
    (
        GitTier::new(ledger_root.join("_staging")),
        GitTier::new(ledger_root),
    )
}

fn evidence(role: &str, scenario_id: Option<&str>) -> EvidenceRecord {
    EvidenceRecord::new(
        Envelope::new(
            1,
            RecordKind::Evidence,
            chrono::Utc::now(),
            Actor::new("test-agent", RoleId::parse(role).unwrap()),
        ),
        None,
        scenario_id.map(|s| ScenarioId::parse(s).unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
}

fn finding(change_id: &str, round: u32, seq: u32) -> canon_model::Finding {
    canon_model::Finding::new(
        Envelope::new(
            1,
            RecordKind::Finding,
            chrono::Utc::now(),
            Actor::new("reviewer-1", RoleId::parse("reviewer").unwrap()),
        ),
        canon_model::ChangeId::parse(change_id).unwrap(),
        round,
        seq,
        canon_model::FindingSeverity::Blocker,
        "reviewer-1",
        "the count was typed from memory",
    )
}

/// s43: a kind registered under [`StagedAssignment::Nothing`] is
/// drained by the SAME `canon gate promote` call, in the same
/// report. The regression this pins is the one that made the whole
/// registry necessary: before it, `promote` read one hardcoded
/// kind, so a staged `Finding` was invisible — `canon findings create`
/// printed "run `canon gate promote`", promote printed "nothing
/// staged", and the record sat in `_staging/` unreadable by every
/// committed-tier query, forever.
#[test]
fn promote_drains_a_registered_kind_it_assigns_nothing_to() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    staging
        .write(&finding("s43-findings-are-records", 1, 1))
        .unwrap();
    staging
        .write(&finding("s43-findings-are-records", 1, 2))
        .unwrap();
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);

    // One report, readable per kind — the property `canon gate
    // promote`'s tally line is printed from.
    let findings: Vec<&Promoted> = report
        .promoted
        .iter()
        .filter(|p| p.kind == RecordKind::Finding)
        .collect();
    assert_eq!(
        findings.len(),
        2,
        "both findings promoted: {:?}",
        report.promoted
    );
    assert_eq!(
        report
            .promoted
            .iter()
            .filter(|p| p.kind == RecordKind::Evidence)
            .count(),
        1
    );

    // Nothing was assigned, and nothing is CLAIMED to have been —
    // a fabricated `run_seq=0` here would be indistinguishable from
    // a real assignment in the promote output.
    assert!(
        findings.iter().all(|p| p.assigned.is_none()),
        "a finding has no run_seq partition to report"
    );
    assert!(findings.iter().all(|p| p.run_seq().is_none()));
    assert_eq!(
        findings[0].label(),
        "finding",
        "an unassigned kind's label is the kind alone, never a placeholder"
    );

    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty(),
        "promotion drains finding staging"
    );
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        2
    );
}

/// 0.16 promote on write: [`promote_staged`] commits the ONE named
/// candidate through the same per-kind rules [`promote`] applies —
/// `run_seq` assigned within the committed partition, a finding's
/// occupied natural key refused — and leaves every other staged
/// record exactly where it was.
#[test]
fn promote_staged_commits_only_the_named_candidate_under_the_batch_rules() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let bystander = staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
        .unwrap()
        .location;
    let own = staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.26")))
        .unwrap()
        .location;
    let report = promote_staged(&staging, &committed, Path::new(&own)).unwrap();
    assert!(
        report.is_clean() && report.recovered.is_empty(),
        "{report:?}"
    );
    assert_eq!(report.promoted.len(), 1);
    assert_eq!(
        report.promoted[0].run_seq(),
        Some(1),
        "the same per-(role, surface) run_seq the batch assigns"
    );
    assert!(
        !staging.root().join(&own).exists(),
        "the named candidate leaves staging"
    );
    assert!(
        staging.root().join(&bystander).exists(),
        "every other staged record stays"
    );

    // A second finding body under a committed natural key: the
    // `Unique` rule refuses it on this path exactly as in the batch.
    let first = staging
        .write(&finding("s43-findings-are-records", 1, 1))
        .unwrap()
        .location;
    assert!(
        promote_staged(&staging, &committed, Path::new(&first))
            .unwrap()
            .is_clean()
    );
    let mut duplicate = finding("s43-findings-are-records", 1, 1);
    duplicate.summary = "a different finding under the same key".to_string();
    let second = staging.write(&duplicate).unwrap().location;
    let report = promote_staged(&staging, &committed, Path::new(&second)).unwrap();
    assert_eq!(
        (report.promoted.len(), report.refused.len()),
        (0, 1),
        "{report:?}"
    );
    assert!(
        staging.root().join(&second).exists(),
        "a refused candidate stays staged"
    );

    let gone = promote_staged(&staging, &committed, Path::new(&own)).unwrap();
    assert_eq!(
        gone.refused.len(),
        1,
        "nothing staged at the path is a refusal, never a silent success: {gone:?}"
    );
    let outside = promote_staged(&staging, &committed, Path::new("kind=review/x.json")).unwrap();
    assert_eq!(
        outside.refused.len(),
        1,
        "a path outside every promotable kind is refused: {outside:?}"
    );
}

/// The committed body of an unassigned kind is the staged body
/// BYTE FOR BYTE — nothing is stamped onto it, which is exactly why
/// it needs no `staging_id` to be recognizable later.
#[test]
fn promoting_an_unassigned_kind_rewrites_nothing_in_the_body() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let record =
        finding("s43-findings-are-records", 2, 1).fixed_by(Sha::parse("b".repeat(40)).unwrap());
    let staged_path = staging
        .root()
        .join(staging.write(&record).unwrap().location);
    let staged_bytes = std::fs::read(&staged_path).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    let target = &report
        .promoted
        .iter()
        .find(|p| p.kind == RecordKind::Finding)
        .expect("the finding promoted")
        .target;
    assert_eq!(
        std::fs::read(committed.root().join(target)).unwrap(),
        staged_bytes,
        "the committed body must be the staged body, unmodified"
    );
    assert!(!staged_path.exists(), "the staging source is drained");
}

/// The re-validation guarantee, over the arm that is `Finding`'s:
/// `validate_body` runs `Finding::check_coherence`, so an incoherent
/// candidate (`fixed` naming no closing commit) is refused at
/// `staging.read()` and never reaches the committed ledger — with
/// its staging file left in place to be fixed, and a well-formed
/// sibling promoted anyway.
#[test]
fn promote_refuses_an_incoherent_finding_and_leaves_it_staged() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let mut incoherent = serde_json::to_value(finding("s43-findings-are-records", 3, 1)).unwrap();
    incoherent
        .as_object_mut()
        .unwrap()
        .insert("disposition".to_string(), serde_json::json!("fixed"));
    staging.write(&RawWrite(RawRecord(incoherent))).unwrap();
    staging
        .write(&finding("s43-findings-are-records", 3, 2))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert_eq!(
        report.promoted.len(),
        1,
        "only the coherent sibling promotes: {:?}",
        report.promoted
    );
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        report.refused[0].violation.class,
        FailureClass::MalformedEvidence
    );

    let staged_after = staging.read(&TierQuery::kind(RecordKind::Finding)).unwrap();
    assert!(
        staged_after.records.is_empty(),
        "the coherent one is drained"
    );
    assert_eq!(
        staged_after.violations.len(),
        1,
        "the incoherent one stays on disk to be fixed"
    );
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1
    );
}

/// A retry after an interrupted promote of an unassigned kind
/// RECOVERS rather than aborting. Without the existence check,
/// `GitTier::write` would refuse the already-occupied path with
/// `DuplicatePath` and take the whole batch down with it.
#[test]
fn a_retried_promote_of_an_unassigned_kind_recovers_instead_of_erroring() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let record = finding("s43-findings-are-records", 4, 1);
    staging.write(&record).unwrap();
    let first = promote(&staging, &committed, false).unwrap();
    assert_eq!(first.promoted.len(), 1);
    assert!(first.recovered.is_empty());

    // The interruption: the committed write landed, the staging
    // removal did not.
    staging.write(&record).unwrap();

    let retry = promote(&staging, &committed, false).unwrap();
    assert!(
        retry.promoted.is_empty(),
        "the retry must not write a second record: {:?}",
        retry.promoted
    );
    assert_eq!(retry.recovered.len(), 1);
    assert_eq!(retry.recovered[0].target, first.promoted[0].target);
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1,
        "exactly one committed record, however many retries"
    );
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty()
    );
}

/// s43 round 1, blocker 1 — the race the required-`--seq` rationale
/// CLAIMED to prevent and did not.
///
/// `canon findings create`'s occupancy scan and its staged write are two
/// steps, so two concurrent adds for one `(change_id, round, seq)`
/// both observe a free key and both stage. Their bodies differ, so
/// the content digest in the filename differs, so the paths differ
/// and `GitTier::write`'s duplicate-PATH check waves both through.
/// The interleaving is simulated directly — two distinct staged
/// bodies at one key IS the state that race leaves behind, and
/// reproducing it by timing would test the scheduler rather than
/// promotion.
///
/// Before the fix, promote drained both and the committed corpus
/// carried two findings claiming to be the same numbered finding.
#[test]
fn two_staged_bodies_at_one_natural_key_commit_exactly_one_and_refuse_the_other() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    // Same (change_id, round, seq); different summaries, so different
    // bodies, so different digest-suffixed paths.
    let reviewer_a = finding("s43-findings-are-records", 2, 5);
    let mut reviewer_b = finding("s43-findings-are-records", 2, 5);
    reviewer_b.summary = "a completely different defect, same seq".to_string();
    let path_a = staging.write(&reviewer_a).unwrap().location;
    let path_b = staging.write(&reviewer_b).unwrap().location;
    assert_ne!(
        path_a, path_b,
        "the premise: two bodies at one key are two paths, which is why the path check misses"
    );

    let report = promote(&staging, &committed, false).unwrap();

    assert_eq!(
        report.promoted.len(),
        1,
        "exactly one may become durable: {:?}",
        report.promoted
    );
    assert_eq!(
        report.refused.len(),
        1,
        "the other must be refused, not silently dropped: {:?}",
        report.refused
    );
    assert_eq!(
        report.refused[0].violation.subject,
        "s43-findings-are-records_2_5"
    );

    let durable = committed
        .read(&TierQuery::kind(RecordKind::Finding))
        .unwrap();
    assert_eq!(
        durable.records.len(),
        1,
        "the whole point: one natural key, one durable record"
    );
    assert!(durable.violations.is_empty());

    // The loser is PRESERVED, byte-unmodified, for a human to
    // re-number — refusing is not deleting.
    let still_staged = staging.read(&TierQuery::kind(RecordKind::Finding)).unwrap();
    assert_eq!(
        still_staged.records.len(),
        1,
        "the refused body stays staged"
    );
    assert_ne!(
        still_staged.records[0].0, durable.records[0].0,
        "and it is the OTHER body, not a copy of the committed one"
    );
}

/// The same rule against a key the COMMITTED tier already holds — the
/// case a later add reaches when its racing partner was promoted
/// first.
#[test]
fn a_staged_body_at_an_already_committed_natural_key_is_refused_and_kept() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    staging
        .write(&finding("s43-findings-are-records", 2, 6))
        .unwrap();
    assert_eq!(
        promote(&staging, &committed, false).unwrap().promoted.len(),
        1
    );

    let mut latecomer = finding("s43-findings-are-records", 2, 6);
    latecomer.summary = "raised by the other reviewer in the same round".to_string();
    staging.write(&latecomer).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.promoted.is_empty(), "{:?}", report.promoted);
    assert!(
        report.recovered.is_empty(),
        "a DIFFERENT body is not recovery of the committed one"
    );
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1
    );
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1,
        "the refused candidate is preserved"
    );
}

/// The exemption `Unique` makes, at the authority: the SAME finding
/// with only its disposition moved commits alongside the record it
/// supersedes.
///
/// Both stay. The ledger is append-only and the pair IS the
/// history — `open` at one instant, `fixed` at another — and every
/// reader folds by natural key to the latest, so the finding is
/// still counted once.
#[test]
fn a_disposition_transition_commits_alongside_the_record_it_supersedes() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let open = finding("s44-spec-derived-worklist", 1, 1);
    staging.write(&open).unwrap();
    assert_eq!(
        promote(&staging, &committed, false).unwrap().promoted.len(),
        1
    );

    let mut fixed = open.clone().fixed_by(Sha::parse("a".repeat(40)).unwrap());
    fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
    staging.write(&fixed).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(
        report.refused.is_empty(),
        "a disposition transition is the one supersession `Unique` admits: {:?}",
        report.refused
    );
    assert_eq!(report.promoted.len(), 1);
    let dispositions: Vec<String> = committed
        .read_history(RecordKind::Finding)
        .unwrap()
        .records
        .iter()
        .filter_map(|raw| {
            raw.0
                .get("disposition")
                .and_then(|d| d.as_str())
                .map(str::to_string)
        })
        .collect();
    assert_eq!(
        dispositions.len(),
        2,
        "the superseded record STAYS — the pair is the history"
    );
    assert!(
        dispositions.contains(&"open".to_string()) && dispositions.contains(&"fixed".to_string())
    );
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty(),
        "an admitted transition drains like any promotion"
    );
}

/// The exemption is judged against the CURRENT version, not the
/// first one read. Without the supersession fold over the committed
/// corpus, a key already holding `open` then `fixed` would compare a
/// re-submitted `fixed` against `open`, call it a transition, and
/// append a third body saying nothing new — forever, once per run.
#[test]
fn a_resubmitted_current_disposition_is_refused_against_the_latest_version() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let sha = Sha::parse("a".repeat(40)).unwrap();

    let open = finding("s44-spec-derived-worklist", 1, 1);
    staging.write(&open).unwrap();
    promote(&staging, &committed, false).unwrap();

    let mut fixed = open.clone().fixed_by(sha.clone());
    fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
    staging.write(&fixed).unwrap();
    promote(&staging, &committed, false).unwrap();

    let mut again = open.clone().fixed_by(sha);
    again.envelope.at = open.envelope.at + chrono::Duration::hours(2);
    staging.write(&again).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(
        report.promoted.is_empty(),
        "the current disposition is already `fixed`, so this body carries no new fact"
    );
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        committed
            .read_history(RecordKind::Finding)
            .unwrap()
            .records
            .len(),
        2,
        "no third body"
    );
}

/// Two transitions of one key in a SINGLE drain have no defined
/// order between them, so the second is refused rather than
/// committed on the strength of sorted-path order — the same
/// meaningless judgement the duplicate refusal exists to avoid.
#[test]
fn two_transitions_of_one_key_in_one_drain_refuse_the_second() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let open = finding("s44-spec-derived-worklist", 1, 1);
    staging.write(&open).unwrap();
    promote(&staging, &committed, false).unwrap();

    let mut fixed = open.clone().fixed_by(Sha::parse("a".repeat(40)).unwrap());
    fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
    let mut rejected = open.clone().rejected();
    rejected.envelope.at = open.envelope.at + chrono::Duration::hours(2);
    staging.write(&fixed).unwrap();
    staging.write(&rejected).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert_eq!(report.promoted.len(), 1, "exactly one of the two commits");
    assert_eq!(
        report.refused.len(),
        1,
        "the other is refused, not silently dropped"
    );
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1,
        "the refused candidate is preserved"
    );
}

/// The exemption is narrow by field, not by kind: a body that moved
/// the disposition AND the summary is a DIFFERENT finding claiming
/// an occupied identity, and is refused exactly as before.
#[test]
fn a_body_that_moves_more_than_the_disposition_is_still_refused() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    let open = finding("s44-spec-derived-worklist", 1, 1);
    staging.write(&open).unwrap();
    promote(&staging, &committed, false).unwrap();

    let mut forged = open.clone().rejected();
    forged.summary = "a defect the recorded reviewer never raised".to_string();
    forged.envelope.at = open.envelope.at + chrono::Duration::hours(1);
    staging.write(&forged).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.promoted.is_empty());
    assert_eq!(report.refused.len(), 1);
}

/// A DIFFERENT `seq` in the same round is a different finding and must
/// still promote — the uniqueness rule must not become a per-round
/// refusal.
#[test]
fn distinct_natural_keys_in_one_round_all_promote() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    for seq in 1..=3 {
        staging
            .write(&finding("s43-findings-are-records", 7, seq))
            .unwrap();
    }
    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);
    assert_eq!(report.promoted.len(), 3);
}

/// s43 round 1, blocker 2 — promotion must not treat a path that
/// merely EXISTS as proof an earlier call committed the record.
///
/// The scenario is an interrupted promotion that left a TORN target:
/// the committed file is truncated (or a directory) while the staged
/// copy — the only readable one — survived. The old code read
/// `target.exists()`, reported `recovered`, and deleted that only
/// readable copy, leaving the committed tier with no readable finding
/// at all.
#[test]
fn a_retry_against_a_torn_committed_target_refuses_and_preserves_staging() {
    let break_truncated: fn(&Path) = |p| std::fs::write(p, b"{\"kind\":\"fin").unwrap();
    let break_directory: fn(&Path) = |p| std::fs::create_dir_all(p).unwrap();
    let break_empty: fn(&Path) = |p| std::fs::write(p, b"").unwrap();

    for (label, break_target) in [
        ("truncated file", break_truncated),
        ("directory", break_directory),
        ("empty file", break_empty),
    ] {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let record = finding("s43-findings-are-records", 8, 1);
        let relative = staging.write(&record).unwrap().location;
        let target = committed.root().join(&relative);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        break_target(&target);

        let report = promote(&staging, &committed, false).unwrap();

        assert!(
            report.recovered.is_empty(),
            "{label}: a broken target is not a prior successful commit: {:?}",
            report.recovered
        );
        assert!(report.promoted.is_empty(), "{label}: {:?}", report.promoted);
        assert_eq!(report.refused.len(), 1, "{label}: {:?}", report.refused);

        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1,
            "{label}: the only readable copy of the finding must survive the refusal"
        );
    }
}

/// The obstruction diagnostic names the SHAPE it found, because a
/// directory, a torn write and a rejected body are three different
/// repairs.
#[test]
fn the_obstruction_diagnostic_distinguishes_what_it_found() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    assert_eq!(
        obstruction_at(&root.join("absent.json")),
        None,
        "nothing there is an ordinary fresh commit, not an obstruction"
    );

    std::fs::create_dir(root.join("a-dir")).unwrap();
    assert!(obstruction_at(&root.join("a-dir")).is_some());

    std::fs::write(root.join("torn.json"), b"{\"kind\":\"fin").unwrap();
    assert!(obstruction_at(&root.join("torn.json")).is_some());

    std::fs::write(root.join("wrong.json"), b"{\"kind\":\"finding\"}").unwrap();
    assert!(obstruction_at(&root.join("wrong.json")).is_some());
}

/// `--dry-run` is side-effect free for an unassigned kind too.
#[test]
fn dry_run_over_an_unassigned_kind_writes_and_deletes_nothing() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    staging
        .write(&finding("s43-findings-are-records", 5, 1))
        .unwrap();

    let report = promote(&staging, &committed, true).unwrap();
    assert_eq!(
        report.promoted.len(),
        1,
        "the plan still names the candidate"
    );
    assert!(
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty(),
        "dry-run must not write"
    );
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1,
        "dry-run must not delete"
    );
}

/// Every kind an authoring command can stage MUST be registered, or
/// its records are stranded (module doc). Pinning the exact set makes
/// adding a staging writer without registering its kind a test failure
/// rather than a silent hole.
#[test]
fn the_staged_kind_registry_is_exactly_the_kinds_promote_drains() {
    let kinds: Vec<RecordKind> = STAGED_KINDS.iter().map(|staged| staged.kind).collect();
    assert_eq!(
        kinds,
        vec![
            RecordKind::Evidence,
            RecordKind::Finding,
            RecordKind::Divergence
        ]
    );
}

#[test]
fn promote_assigns_monotonic_gap_free_run_seq_within_one_invocation() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    // Same (area, surface) -> same surface_key(), different `nn`.
    let a = ScenarioId::parse("world.firstbuy-hotdeal.14").unwrap();
    let b = ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap();
    assert_eq!(a.surface_key(), b.surface_key());

    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
        .unwrap();
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.26")))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);
    assert_eq!(report.promoted.len(), 2);
    let mut seqs: Vec<Option<u64>> = report
        .promoted
        .iter()
        .map(super::Promoted::run_seq)
        .collect();
    seqs.sort_unstable();
    assert_eq!(seqs, vec![Some(1), Some(2)], "no gaps, strictly increasing");

    // Staging is now empty (both candidates landed + were deleted).
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty()
    );
    // Both committed files exist, each carrying its own run_seq.
    let landed = committed
        .read(&TierQuery::kind(RecordKind::Evidence))
        .unwrap();
    assert_eq!(landed.records.len(), 2);

    // A THIRD candidate for the SAME (role, surface), promoted in a
    // SEPARATE invocation, continues from the committed max — never
    // restarts at 1.
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.33")))
        .unwrap();
    let report2 = promote(&staging, &committed, false).unwrap();
    assert_eq!(report2.promoted.len(), 1);
    assert_eq!(report2.promoted[0].run_seq(), Some(3));
}

/// The evidence files of `<dir>/.canon/<tier>`.
fn evidence_names(dir: &TempDir, tier: &str) -> Vec<PathBuf> {
    GitTier::new(dir.path().join(".canon").join(tier))
        .evidence_paths()
        .unwrap()
}

fn stage_together(staging: &GitTier, records: &[EvidenceRecord]) -> PathBuf {
    let records: Vec<&dyn StoredRecord> = records
        .iter()
        .map(|record| record as &dyn StoredRecord)
        .collect();
    let receipts = staging.write_batch(&records).unwrap();
    assert!(receipts.iter().all(|r| r.location == receipts[0].location));
    PathBuf::from(&receipts[0].location)
}

/// The records one command staged together become one ledger file, numbered as they would be one by one.
#[test]
fn a_staged_file_becomes_one_ledger_file() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let first = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
    let mut second = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
    second.envelope.at = first.envelope.at + chrono::Duration::seconds(5);
    let other = evidence("implementer", Some("world.firstbuy-hotdeal.26"));
    let staged = stage_together(&staging, &[first, second, other]);

    let report = promote_staged(&staging, &committed, &staged).unwrap();
    assert!(report.is_clean(), "{report:?}");
    let mut seqs: Vec<_> = report.promoted.iter().map(Promoted::run_seq).collect();
    seqs.sort_unstable();
    assert_eq!(seqs, [Some(1), Some(2), Some(3)]);
    assert_eq!(evidence_names(&dir, "ledger").len(), 1);
    assert!(evidence_names(&dir, "ledger/_staging").is_empty());
    assert!(
        evidence_names(&dir, "archive").is_empty(),
        "the file has lines in force, so it stays whole"
    );
    let held = |tier: &GitTier| {
        tier.read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len()
    };
    assert_eq!(held(&committed), 2, "the older record of .14 is superseded");
    assert_eq!(held(&committed.archive_tier().unwrap()), 1);
}

/// One record promotion refuses keeps its whole file staged: nothing of it is committed, and no number is taken.
#[test]
fn a_staged_file_with_a_refused_record_is_refused_whole() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let good = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
    let mut unnumbered = evidence("implementer", Some("world.firstbuy-hotdeal.26"));
    unnumbered.envelope.actor = Actor::new_unattributed("agent-x");
    let staged = stage_together(&staging, &[good, unnumbered]);
    let before = std::fs::read(staging.root().join(&staged)).unwrap();

    for _ in 0..2 {
        let report = promote(&staging, &committed, false).unwrap();
        assert_eq!((report.promoted.len(), report.refused.len()), (0, 1));
        assert!(
            report.refused[0]
                .violation
                .subject
                .contains("world.firstbuy-hotdeal.26")
        );
    }
    assert!(evidence_names(&dir, "ledger").is_empty());
    assert_eq!(std::fs::read(staging.root().join(&staged)).unwrap(), before);

    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.33")))
        .unwrap();
    let report = promote(&staging, &committed, false).unwrap();
    assert_eq!(report.promoted[0].run_seq(), Some(1));
}

/// The ledger file landed and the staged one was not removed: the next run removes it and commits nothing twice.
#[test]
fn an_interrupted_promotion_of_a_file_is_finished_without_a_double() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let staged = stage_together(
        &staging,
        &[
            evidence("implementer", Some("world.firstbuy-hotdeal.14")),
            evidence("implementer", Some("world.firstbuy-hotdeal.26")),
        ],
    );
    let absolute = staging.root().join(&staged);
    let bytes = std::fs::read(&absolute).unwrap();
    promote(&staging, &committed, false).unwrap();
    std::fs::write(&absolute, bytes).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert_eq!((report.promoted.len(), report.recovered.len()), (0, 2));
    assert!(!absolute.exists());
    assert_eq!(evidence_names(&dir, "ledger").len(), 1);
}

#[test]
fn promote_refuses_a_malformed_candidate_without_consuming_a_run_seq() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    // Malformed: missing the required `verdict` field.
    let malformed = serde_json::json!({
        "schema": 1,
        "kind": "evidence",
        "at": chrono::Utc::now().to_rfc3339(),
        "actor": {"agent_id": "agent-x", "role": "implementer"},
        "scenario_id": "world.firstbuy-hotdeal.40",
    });
    staging.write(&RawWrite(RawRecord(malformed))).unwrap();

    // A well-formed sibling for the SAME (role, surface).
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.41")))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert_eq!(report.promoted.len(), 1);
    assert_eq!(
        report.promoted[0].run_seq(),
        Some(1),
        "the malformed sibling must not have consumed run_seq 1"
    );
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        report.refused[0].violation.class,
        FailureClass::MalformedEvidence
    );

    // The malformed staging file is left in place, never committed;
    // the well-formed one is gone (promoted + deleted from staging).
    let staged_after = staging
        .read(&TierQuery::kind(RecordKind::Evidence))
        .unwrap();
    assert!(staged_after.records.is_empty());
    assert_eq!(staged_after.violations.len(), 1);
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1
    );
}

#[test]
fn promote_refuses_a_staged_record_with_a_present_malformed_native_field() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    // A present-malformed native `lifecycle` field fails
    // `EvidenceRecord`'s own `Deserialize` — `staging.read()`
    // catches it at the SAME point `GateContext::load` would,
    // landing it in `staged.violations`, never `staged.records`
    // (module doc: no more per-candidate re-check needed).
    let malformed = serde_json::json!({
        "schema": 1,
        "kind": "evidence",
        "at": chrono::Utc::now().to_rfc3339(),
        "actor": {"agent_id": "agent-x", "role": "implementer"},
        "scenario_id": "world.firstbuy-hotdeal.80",
        "verdict": "faithful",
        "lifecycle": "bogus-lifecycle",
    });
    staging.write(&RawWrite(RawRecord(malformed))).unwrap();

    // A well-formed sibling for the SAME (role, surface).
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.81")))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert_eq!(report.promoted.len(), 1, "promoted: {:?}", report.promoted);
    assert_eq!(
        report.promoted[0].run_seq(),
        Some(1),
        "the malformed sibling must not have consumed run_seq 1"
    );
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        report.refused[0].violation.class,
        FailureClass::MalformedEvidence
    );

    // The malformed candidate is caught at `staging.read()` time —
    // it lands in `staged.violations`, so it never even reaches
    // `staged.records`, and stays on disk (never deleted, never
    // committed).
    let staged_after = staging
        .read(&TierQuery::kind(RecordKind::Evidence))
        .unwrap();
    assert!(staged_after.records.is_empty());
    assert_eq!(staged_after.violations.len(), 1);
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1
    );
}

#[test]
fn promote_refuses_a_candidate_with_no_derivable_partition_key() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);

    // Well-formed EvidenceRecord, but no `actor.role` at all.
    let record = EvidenceRecord::new(
        Envelope::new(
            1,
            RecordKind::Evidence,
            chrono::Utc::now(),
            Actor::new_unattributed("legacy-writer"),
        ),
        None,
        Some(ScenarioId::parse("world.firstbuy-hotdeal.50").unwrap()),
        None,
        EvidenceVerdict::Faithful,
    );
    staging.write(&record).unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.promoted.is_empty());
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        report.refused[0].violation.class,
        FailureClass::MalformedEvidence
    );
    assert!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty()
    );
}

#[test]
fn dry_run_computes_the_plan_without_writing_or_deleting() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.60")))
        .unwrap();

    let report = promote(&staging, &committed, true).unwrap();
    assert_eq!(report.promoted.len(), 1);
    assert_eq!(report.promoted[0].run_seq(), Some(1));

    assert!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty(),
        "dry-run must not write"
    );
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1,
        "dry-run must not delete"
    );
}

#[test]
fn distinct_surfaces_get_independent_run_seq_sequences() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.70")))
        .unwrap();
    staging
        .write(&evidence("implementer", Some("place.lock.71")))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);
    assert_eq!(report.promoted.len(), 2);
    // Different surfaces -> both independently start at run_seq 1.
    assert!(report.promoted.iter().all(|p| p.run_seq() == Some(1)));
    let surfaces: std::collections::HashSet<&str> =
        report.promoted.iter().filter_map(|p| p.surface()).collect();
    assert_eq!(surfaces.len(), 2);
}

/// 0.23 D2: a retry whose original commit was since ARCHIVED (a newer
/// version of the same cell superseded it) is still recognised as
/// already committed, never appended again.
#[test]
fn a_retried_promote_recognises_a_commit_that_was_archived_since() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let original = evidence("implementer", Some("world.firstbuy-hotdeal.15"));

    staging.write(&original).unwrap();
    let first = promote(&staging, &committed, false).unwrap();
    assert_eq!(first.promoted.len(), 1);

    let mut newer = evidence("implementer", Some("world.firstbuy-hotdeal.15"));
    newer.envelope.at = original.envelope.at + chrono::Duration::seconds(30);
    staging.write(&newer).unwrap();
    assert_eq!(
        promote(&staging, &committed, false).unwrap().promoted.len(),
        1
    );
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1,
        "the first commit is archived now"
    );
    assert_eq!(
        committed
            .read_history(RecordKind::Evidence)
            .unwrap()
            .records
            .len(),
        2
    );

    // The interruption, replayed: the original's staging file survives.
    staging.write(&original).unwrap();
    let retry = promote(&staging, &committed, false).unwrap();
    assert!(
        retry.promoted.is_empty(),
        "nothing new is appended: {:?}",
        retry.promoted
    );
    assert_eq!(retry.recovered.len(), 1);
    assert_eq!(retry.recovered[0].target, first.promoted[0].target);
    assert_eq!(
        committed
            .read_history(RecordKind::Evidence)
            .unwrap()
            .records
            .len(),
        2,
        "history is unchanged by the retry"
    );
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1
    );
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty(),
        "the retry drains staging"
    );
}

/// The same for the generic (finding) path: a body already committed at
/// an archived path is drained, not re-appended.
#[test]
fn a_retried_finding_promote_recognises_an_archived_commit() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let open = finding("s44-spec-derived-worklist", 1, 1);
    staging.write(&open).unwrap();
    promote(&staging, &committed, false).unwrap();
    let mut fixed = open.clone().fixed_by(Sha::parse("a".repeat(40)).unwrap());
    fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
    staging.write(&fixed).unwrap();
    promote(&staging, &committed, false).unwrap();
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .len(),
        1,
        "the open version is archived"
    );

    staging.write(&open).unwrap();
    let retry = promote(&staging, &committed, false).unwrap();
    assert!(retry.promoted.is_empty(), "{:?}", retry.promoted);
    assert_eq!(
        committed
            .read_history(RecordKind::Finding)
            .unwrap()
            .records
            .len(),
        2,
        "nothing was appended"
    );
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty()
    );
}

/// The `ReviewEvidence` BLOCKER (module doc's recovery section): the
/// committed write lands, the staging removal does not, and the retry
/// operators are told to run used to append the SAME attestation
/// again at the next `run_seq` — permanently, into an append-only
/// ledger.
///
/// Re-writing the identical record reproduces the surviving staging
/// file byte-for-byte (its path AND its contents are content-derived),
/// which is precisely the on-disk state a killed process or a failed
/// `remove_file` leaves behind — so this exercises the real recovery
/// input, not a stand-in for it.
#[test]
fn a_retried_promote_after_an_interrupted_one_recovers_instead_of_duplicating() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let record = evidence("implementer", Some("world.firstbuy-hotdeal.14"));

    staging.write(&record).unwrap();
    let first = promote(&staging, &committed, false).unwrap();
    assert_eq!(first.promoted.len(), 1);
    assert!(
        first.recovered.is_empty(),
        "nothing to recover on a first, uninterrupted promote"
    );
    assert_eq!(first.promoted[0].run_seq(), Some(1));

    // The interruption.
    staging.write(&record).unwrap();
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1
    );

    let retry = promote(&staging, &committed, false).unwrap();
    assert!(
        retry.is_clean(),
        "a recovery must exit clean or the retry is unusable: {:?}",
        retry.refused
    );
    assert!(
        retry.promoted.is_empty(),
        "the retry must not write a second record: {:?}",
        retry.promoted
    );
    assert_eq!(retry.recovered.len(), 1);
    assert_eq!(
        retry.recovered[0].run_seq(),
        Some(1),
        "the recovery reports the run_seq the interrupted call already assigned"
    );
    assert_eq!(
        retry.recovered[0].target, first.promoted[0].target,
        "and the committed path that call actually wrote"
    );

    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1,
        "exactly one committed record survives the retry"
    );
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty(),
        "the retry drains staging"
    );

    // The identity is per-CANDIDATE, not per-(role, surface): a
    // different attestation in the SAME run_seq partition
    // (`world.firstbuy-hotdeal.26` shares `surface_key()` with `.14`)
    // still promotes, at the next run_seq. Without this the recovery
    // would silently swallow every later record for the surface.
    // Distinguished by scenario rather than by `at`, so the assertion
    // does not depend on two `Utc::now()` calls landing in different
    // serialized timestamps.
    staging
        .write(&evidence("implementer", Some("world.firstbuy-hotdeal.26")))
        .unwrap();
    let third = promote(&staging, &committed, false).unwrap();
    assert_eq!(
        third.promoted.len(),
        1,
        "a distinct attestation is not a recovery: {third:?}"
    );
    assert_eq!(third.promoted[0].run_seq(), Some(2));
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        2
    );
}

/// `--dry-run` stays side-effect free on the recovery path too: it
/// reports what the retry WOULD drain without removing the staging
/// file, so an operator can inspect the situation before acting.
#[test]
fn a_dry_run_retry_reports_the_recovery_without_draining_staging() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let record = evidence("implementer", Some("world.firstbuy-hotdeal.14"));

    staging.write(&record).unwrap();
    promote(&staging, &committed, false).unwrap();
    staging.write(&record).unwrap();

    let dry = promote(&staging, &committed, true).unwrap();
    assert_eq!(dry.recovered.len(), 1);
    assert!(dry.promoted.is_empty());
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1,
        "--dry-run removes nothing"
    );
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .len(),
        1,
        "--dry-run writes nothing"
    );
}

/// The identity is carried by the committed record itself, so it
/// survives a fresh process: `promote` recovers by READING
/// `staging_id` back off the committed ledger, never from in-memory
/// state a crash would have taken with it.
#[test]
fn the_committed_record_carries_the_staging_identity_it_was_promoted_under() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let record = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
    let staged_body = serde_json::to_value(&record).unwrap();

    staging.write(&record).unwrap();
    promote(&staging, &committed, false).unwrap();

    let landed = committed
        .read(&TierQuery::kind(RecordKind::Evidence))
        .unwrap();
    assert_eq!(landed.records.len(), 1);
    assert_eq!(
        landed.records[0]
            .0
            .get(STAGING_ID_KEY)
            .and_then(serde_json::Value::as_str),
        Some(staging_candidate_id(&staged_body).as_str()),
        "the committed record must carry the digest of the staged body it came from: {:?}",
        landed.records[0].0
    );
}
