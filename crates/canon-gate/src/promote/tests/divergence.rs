//! The tests of draining the staged divergences.

use super::*;
use canon_model::{Divergence, ProjectId};

fn staged_divergence(
    project_id: &str,
    scenario_id: &str,
    role: Option<&str>,
    round: u32,
) -> Divergence {
    let actor = match role {
        Some(role) => Actor::new("reviewer-1", RoleId::parse(role).unwrap()),
        None => Actor::new_unattributed("legacy-writer"),
    };
    Divergence::new(DivergenceFields {
        envelope: Envelope::new(1, RecordKind::Divergence, chrono::Utc::now(), actor),
        project_id: ProjectId::parse(project_id).unwrap(),
        scenario_id: ScenarioId::parse(scenario_id).unwrap(),
        sha: canon_model::Sha::parse("a".repeat(40)).unwrap(),
        status: canon_model::DivergenceStatus::Open,
        run_seq: canon_model::TotalOrder::new(UNASSIGNED_RUN_SEQ),
        round,
        reviewer: "reviewer-1".into(),
        detail: "detail".into(),
    })
}

#[test]
fn divergence_stage_then_promote_assigns_a_monotonic_run_seq() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.14",
            Some("reviewer"),
            1,
        ))
        .unwrap();
    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.26",
            Some("reviewer"),
            1,
        ))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);
    let mut seqs: Vec<Option<u64>> = report
        .promoted
        .iter()
        .map(super::Promoted::run_seq)
        .collect();
    seqs.sort_unstable();
    assert_eq!(seqs, vec![Some(1), Some(2)]);
    assert!(
        staging
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .is_empty()
    );
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .len(),
        2
    );

    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.33",
            Some("reviewer"),
            1,
        ))
        .unwrap();
    let report2 = promote_only(RecordKind::Divergence, &staging, &committed, false).unwrap();
    assert_eq!(report2.promoted.len(), 1);
    assert_eq!(
        report2.promoted[0].run_seq(),
        Some(3),
        "continues from the committed max"
    );
}

#[test]
fn divergence_promote_refuses_a_candidate_with_no_derivable_partition_key() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.50",
            None,
            1,
        ))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.promoted.is_empty());
    assert_eq!(report.refused.len(), 1);
    assert_eq!(
        report.refused[0].violation.class,
        FailureClass::MalformedEvidence
    );
    assert!(
        committed
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .is_empty()
    );
}

#[test]
fn divergence_promotion_partitions_run_seq_by_project_id_role_surface() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.14",
            Some("reviewer"),
            1,
        ))
        .unwrap();
    staging
        .write(&staged_divergence(
            "app-b",
            "world.firstbuy-hotdeal.26",
            Some("reviewer"),
            1,
        ))
        .unwrap();

    let report = promote(&staging, &committed, false).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);
    assert!(
        report.promoted.iter().all(|p| p.run_seq() == Some(1)),
        "a different project_id starts its own sequence"
    );
}

#[test]
fn promote_staged_promotes_one_divergence_and_leaves_the_rest_staged() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let mine = staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.14",
            Some("reviewer"),
            1,
        ))
        .unwrap();
    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.26",
            Some("reviewer"),
            1,
        ))
        .unwrap();

    let report = promote_staged(&staging, &committed, Path::new(&mine.location)).unwrap();
    assert!(report.is_clean(), "refused: {:?}", report.refused);
    assert_eq!(report.promoted.len(), 1);
    assert_eq!(
        staging
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .len(),
        1,
        "the other candidate is untouched"
    );
}

#[test]
fn a_retried_divergence_promote_recovers_instead_of_duplicating() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let record = staged_divergence("app-a", "world.firstbuy-hotdeal.14", Some("reviewer"), 1);
    staging.write(&record).unwrap();
    let first = promote(&staging, &committed, false).unwrap();
    assert_eq!(first.promoted.len(), 1);

    staging.write(&record).unwrap();
    let retry = promote(&staging, &committed, false).unwrap();
    assert!(retry.promoted.is_empty());
    assert_eq!(retry.recovered.len(), 1);
    assert_eq!(
        committed
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .len(),
        1
    );
}

#[test]
fn a_retried_divergence_promote_recognises_an_archived_commit() {
    let dir = TempDir::new().unwrap();
    let (staging, committed) = tiers(&dir);
    let original = staged_divergence("app-a", "world.firstbuy-hotdeal.14", Some("reviewer"), 1);
    staging.write(&original).unwrap();
    let first = promote(&staging, &committed, false).unwrap();
    staging
        .write(&staged_divergence(
            "app-a",
            "world.firstbuy-hotdeal.14",
            Some("reviewer"),
            2,
        ))
        .unwrap();
    promote(&staging, &committed, false).unwrap();
    let held = committed.read(&TierQuery::kind(RecordKind::Divergence));
    assert_eq!(held.unwrap().records.len(), 1, "the first is archived");

    staging.write(&original).unwrap();
    let retry = promote(&staging, &committed, false).unwrap();
    assert!(retry.promoted.is_empty(), "{:?}", retry.promoted);
    assert_eq!(retry.recovered[0].target, first.promoted[0].target);
    let history = committed.read_history(RecordKind::Divergence).unwrap();
    assert_eq!(history.records.len(), 2, "nothing was appended");
}
