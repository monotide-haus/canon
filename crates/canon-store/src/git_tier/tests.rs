//! The tests of the git tier.

use canon_model::envelope::{Actor, Envelope};
use canon_model::ids::{ChangeId, ProjectId, RoleId, ScenarioId, SpecDigest};
use canon_model::records::{Change, ChangeStatus, Scenario};
use chrono::Utc;

use super::*;

fn actor() -> Actor {
    Actor::new("test-agent", RoleId::parse("implementer").unwrap())
}

#[test]
fn write_then_read_round_trips_a_flat_kind() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let change = Change::new(
        Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
        ChangeId::parse("s2-tiered-storage").unwrap(),
        "S2",
        "tiered storage",
        ChangeStatus::InProgress,
    );
    let receipt = tier.write(&change).unwrap();
    assert!(!receipt.deduped);
    assert!(receipt.location.starts_with("kind=change/"));

    let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    assert!(
        result.violations.is_empty(),
        "unexpected violations: {:?}",
        result.violations
    );
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.records[0].0["change_id"], "s2-tiered-storage");
}

fn change_named(id: &str) -> Change {
    Change::new(
        Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
        ChangeId::parse(id).unwrap(),
        "S2",
        "tiered storage",
        ChangeStatus::InProgress,
    )
}

fn set_age(path: &Path, age: std::time::Duration) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(std::time::SystemTime::now() - age)
        .unwrap();
}

/// A scan repeated in one process reads what the disk holds now: an
/// edited file (same size, newer time), a deleted one and a new one are
/// all seen, memoized files included.
#[test]
fn a_repeated_scan_sees_an_edited_deleted_and_added_file() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let hour = std::time::Duration::from_secs(3600);
    let kept = tier.write(&change_named("kept-change")).unwrap().location;
    let edited = tier.write(&change_named("edited-change")).unwrap().location;
    let gone = tier.write(&change_named("gone-change")).unwrap().location;
    for location in [&kept, &edited, &gone] {
        set_age(&dir.path().join(location), hour);
    }
    let first = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    assert_eq!((first.records.len(), first.violations.len()), (3, 0));

    let edited_path = dir.path().join(&edited);
    let same_size_garbage =
        vec![b'x'; usize::try_from(std::fs::metadata(&edited_path).unwrap().len()).unwrap()];
    std::fs::write(&edited_path, same_size_garbage).unwrap();
    set_age(
        &edited_path,
        hour.checked_sub(std::time::Duration::from_secs(5)).unwrap(),
    );
    std::fs::remove_file(dir.path().join(&gone)).unwrap();
    tier.write(&change_named("added-change")).unwrap();

    let second = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    let ids: Vec<&str> = second
        .records
        .iter()
        .map(|r| r.0["change_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["added-change", "kept-change"]);
    assert_eq!(
        second.violations.len(),
        1,
        "the edited file is read again and refused: {:?}",
        second.violations
    );
}

/// `read_shared` returns what `read` does, and a repeat scan of
/// unchanged, settled files hands out the rows the cache holds instead
/// of copies of them.
#[test]
fn a_shared_read_matches_read_and_reuses_the_cached_rows() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let hour = std::time::Duration::from_secs(3600);
    for id in ["first-change", "second-change"] {
        let location = tier.write(&change_named(id)).unwrap().location;
        set_age(&dir.path().join(location), hour);
    }
    let query = TierQuery::kind(RecordKind::Change);
    let owned = tier.read(&query).unwrap();
    let first = tier.read_shared(&query).unwrap();
    let second = tier.read_shared(&query).unwrap();

    assert_eq!(
        first
            .records
            .iter()
            .map(std::convert::AsRef::as_ref)
            .collect::<Vec<_>>(),
        owned.records.iter().collect::<Vec<_>>()
    );
    assert!(
        first
            .records
            .iter()
            .zip(&second.records)
            .all(|(a, b)| Arc::ptr_eq(a, b)),
        "a repeat scan shares the cached rows"
    );
    assert_eq!(second.into_owned().records, owned.records);
}

/// The versions a reader sees, as a sorted list that keeps duplicates: digest and `at` of each record.
fn versions_of(
    records: impl IntoIterator<Item = RawRecord>,
) -> Vec<(String, chrono::DateTime<chrono::Utc>)> {
    let mut versions: Vec<_> = records
        .into_iter()
        .map(|raw| {
            (
                crate::partition::content_digest(&raw.0),
                crate::tier::raw_record_at(&raw),
            )
        })
        .collect();
    versions.sort();
    versions
}

fn visited(
    tier: &GitTier,
    kind: RecordKind,
) -> Result<(Vec<RawRecord>, Vec<EvidenceViolation>), StoreError> {
    let mut records = Vec::new();
    let violations = tier.visit(&TierQuery::kind(kind), |raw| records.push(raw))?;
    Ok((records, violations))
}

/// A visit hands out the versions `read` returns, across the batches a large kind is read in.
#[test]
fn a_visit_yields_the_versions_a_read_returns() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    for n in 0..300 {
        tier.write(&change_named(&format!("change-{n:03}")))
            .unwrap();
    }
    let read = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    let (records, violations) = visited(&tier, RecordKind::Change).unwrap();
    assert_eq!(records.len(), 300);
    assert!(violations.is_empty() && read.violations.is_empty());
    assert_eq!(versions_of(records), versions_of(read.records));
}

/// A file a scan reports instead of returning is reported by a visit too, and the visit succeeds.
#[test]
fn a_visit_reports_a_file_a_read_refuses_and_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    for id in ["first-change", "second-change"] {
        tier.write(&change_named(id)).unwrap();
    }
    std::fs::write(
        dir.path().join("kind=change/not-a-record.json"),
        b"{ not json",
    )
    .unwrap();
    let read = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    let (records, violations) = visited(&tier, RecordKind::Change).unwrap();
    assert_eq!((read.violations.len(), violations.len()), (1, 1));
    assert_eq!(versions_of(records), versions_of(read.records));
}

/// A link is refused by a visit as by a scan: an error, never a skipped file.
#[cfg(unix)]
#[test]
fn a_visit_refuses_a_symlink_as_a_scan_does() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let location = tier.write(&change_named("linked-change")).unwrap().location;
    std::os::unix::fs::symlink(
        dir.path().join(&location),
        dir.path().join("kind=change/link.json"),
    )
    .unwrap();
    assert!(matches!(
        tier.read(&TierQuery::kind(RecordKind::Change)),
        Err(StoreError::Policy(_))
    ));
    assert!(matches!(
        visited(&tier, RecordKind::Change),
        Err(StoreError::Policy(_))
    ));
}

/// A kind big enough to be read by several threads comes back in
/// path order, as the sequential scan returns it.
#[test]
fn a_large_kind_is_read_in_path_order() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let mut expected: Vec<String> = (0..80).map(|n| format!("change-{n:02}")).collect();
    for id in &expected {
        tier.write(&change_named(id)).unwrap();
    }
    expected.sort();
    let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    let ids: Vec<String> = result
        .records
        .iter()
        .map(|r| r.0["change_id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, expected);
}

#[test]
fn write_then_read_round_trips_a_scenario_named_by_project_and_scenario_id() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let scenario = Scenario::new(
        Envelope::new(1, RecordKind::Scenario, Utc::now(), actor()),
        ProjectId::parse("root").unwrap(),
        ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
        "hotdeal",
        "",
        SpecDigest::of(b"fixture .feature bytes"),
    );
    let receipt = tier.write(&scenario).unwrap();
    assert!(
        receipt
            .location
            .starts_with("kind=scenario/root_world.firstbuy-hotdeal.26_"),
        "no area= level (R1), got {}",
        receipt.location
    );

    let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
    assert_eq!(result.records.len(), 1);
}

/// Thousands of scenario files are written at once by the first write in a fresh clone, so none of them is synced; a
/// record of the ledger is.
#[cfg(all(unix, debug_assertions))]
#[test]
fn a_scenario_index_file_is_written_without_a_sync_and_a_record_is_synced() {
    use crate::atomic::trace::{self, Event};
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let scenario = |id: &str| {
        Scenario::new(
            Envelope::new(1, RecordKind::Scenario, Utc::now(), actor()),
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse(id).unwrap(),
            "title",
            "",
            SpecDigest::of(b"fixture .feature bytes"),
        )
    };
    let change = |id: &str| {
        Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse(id).unwrap(),
            "title",
            "summary",
            ChangeStatus::InProgress,
        )
    };
    let syncs = || {
        trace::take()
            .into_iter()
            .filter(|event| !matches!(event, Event::Rename { .. }))
            .count()
    };
    // The first write of each kind makes its directory and is synced either way.
    tier.write(&scenario("world.hotdeal.01")).unwrap();
    tier.write(&change("first")).unwrap();
    trace::take();

    tier.write(&scenario("world.hotdeal.02")).unwrap();
    assert_eq!(syncs(), 0, "the index is not synced");
    tier.write(&change("second")).unwrap();
    assert_eq!(syncs(), 2, "a record's file and its directory are synced");
    assert_eq!(
        tier.read(&TierQuery::kind(RecordKind::Scenario))
            .unwrap()
            .records
            .len(),
        2
    );
}

#[test]
fn duplicate_write_is_rejected_not_silently_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let envelope = Envelope::new(1, RecordKind::Change, Utc::now(), actor());
    let change = Change::new(
        envelope,
        ChangeId::parse("s2-tiered-storage").unwrap(),
        "S2",
        "x",
        ChangeStatus::Proposed,
    );
    tier.write(&change).unwrap();
    let err = tier.write(&change).unwrap_err();
    assert!(
        matches!(err, StoreError::DuplicatePath { .. }),
        "expected DuplicatePath, got {err:?}"
    );
}

#[test]
fn a_correction_with_different_content_is_a_new_append_not_a_collision() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let id = ChangeId::parse("s2-tiered-storage").unwrap();
    let e1 = Envelope::new(1, RecordKind::Change, Utc::now(), actor());
    let e2 = Envelope::new(1, RecordKind::Change, Utc::now(), actor());
    let first = Change::new(e1, id.clone(), "S2", "draft", ChangeStatus::Proposed);
    let second = Change::new(e2, id, "S2", "draft", ChangeStatus::InProgress);
    tier.write(&first).unwrap();
    tier.write(&second).unwrap(); // different `status` => different digest => different path, not rejected
    let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    assert_eq!(result.records.len(), 2);
}

#[test]
fn since_filter_excludes_older_records() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let old_at = Utc::now() - chrono::Duration::days(10);
    let new_at = Utc::now();
    let old = Change::new(
        Envelope::new(1, RecordKind::Change, old_at, actor()),
        ChangeId::parse("old-change").unwrap(),
        "old",
        "x",
        ChangeStatus::Completed,
    );
    let new = Change::new(
        Envelope::new(1, RecordKind::Change, new_at, actor()),
        ChangeId::parse("new-change").unwrap(),
        "new",
        "x",
        ChangeStatus::Proposed,
    );
    tier.write(&old).unwrap();
    tier.write(&new).unwrap();
    let cutoff = Utc::now() - chrono::Duration::days(1);
    let result = tier
        .read(&TierQuery::kind(RecordKind::Change).since(cutoff))
        .unwrap();
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.records[0].0["change_id"], "new-change");
}

#[test]
fn scan_order_is_sorted_lexicographically_not_creation_order() {
    // s21 D4/spec `cross-tier-supersession`: writing `zzz-change`
    // BEFORE `aaa-change` (reverse-lexicographic creation order) —
    // if the scan trusted raw filesystem directory-entry order it
    // would very likely return them in that same, non-sorted,
    // creation order. The sorted scan must return `aaa-change`
    // first regardless of which one was written first.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let zzz = Change::new(
        Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
        ChangeId::parse("zzz-change").unwrap(),
        "zzz",
        "x",
        ChangeStatus::Proposed,
    );
    let aaa = Change::new(
        Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
        ChangeId::parse("aaa-change").unwrap(),
        "aaa",
        "x",
        ChangeStatus::Proposed,
    );
    tier.write(&zzz).unwrap();
    tier.write(&aaa).unwrap();

    let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    assert_eq!(result.records.len(), 2);
    let ids: Vec<&str> = result
        .records
        .iter()
        .map(|r| r.0["change_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec!["aaa-change", "zzz-change"],
        "sorted (lexicographic-by-path) order, never creation order"
    );

    // Two scans of an unchanged directory must agree byte-for-byte.
    let second_read = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    let second_ids: Vec<&str> = second_read
        .records
        .iter()
        .map(|r| r.0["change_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids, second_ids,
        "two scans of an unchanged directory must return the identical order both times"
    );
}

#[test]
fn a_preexisting_misfiled_file_is_flagged_on_read_and_excluded() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    // Area-scoped `scenario` record planted FLAT (no `area=`
    // segment) — a Hive-nested layout is required.
    let bad_dir = dir.path().join("kind=scenario");
    std::fs::create_dir_all(&bad_dir).unwrap();
    std::fs::write(
        bad_dir.join("world.firstbuy-hotdeal.26.json"),
        serde_json::json!({
            "schema": 1, "kind": "scenario", "at": Utc::now().to_rfc3339(),
            "actor": {"agent_id": "a", "role": "implementer"},
            "project_id": "root", "scenario_id": "world.firstbuy-hotdeal.26", "title": "t"
        })
        .to_string(),
    )
    .unwrap();

    let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
    assert!(
        result.records.is_empty(),
        "misfiled record must be excluded from records"
    );
    assert_eq!(result.violations.len(), 1);
    assert_eq!(result.violations[0].class, FailureClass::Malformed);
}

#[test]
fn a_name_disagreeing_with_the_content_key_is_a_layout_violation() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    // The name says `world.firstbuy-hotdeal.26`, but the content's
    // scenario_id is `promise-date.play.03` — the parity-harness
    // six-mismatch gotcha, planted directly.
    let kind_dir = dir.path().join("kind=scenario");
    std::fs::create_dir_all(&kind_dir).unwrap();
    std::fs::write(
        kind_dir.join("root_world.firstbuy-hotdeal.26_aaaaaaaa.json"),
        serde_json::json!({
            "schema": 1, "kind": "scenario", "at": Utc::now().to_rfc3339(),
            "actor": {"agent_id": "a", "role": "implementer"},
            "project_id": "root", "scenario_id": "promise-date.play.03", "title": "t"
        })
        .to_string(),
    )
    .unwrap();

    let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
    assert!(result.records.is_empty());
    assert_eq!(result.violations.len(), 1);
    assert!(
        result.violations[0]
            .detail
            .contains("root_promise-date.play.03_"),
        "detail: {}",
        result.violations[0].detail
    );
}

#[test]
fn malformed_json_is_skipped_not_crashed_on() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let kind_dir = dir.path().join("kind=change");
    std::fs::create_dir_all(&kind_dir).unwrap();
    std::fs::write(
        kind_dir.join("not-json__abcdef123456.json"),
        "{not valid json",
    )
    .unwrap();

    let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
    assert!(result.records.is_empty());
    assert_eq!(result.violations.len(), 1);
}

/// A record that parses as JSON and sits at its own layout path but
/// fails the body schema is reported against that file — the
/// operator has to be able to open what the gate is refusing.
#[test]
fn a_schema_invalid_record_is_reported_against_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let record = canon_model::EvidenceRecord::new(
        Envelope::new(1, RecordKind::Evidence, Utc::now(), actor()),
        Some(canon_model::TaskId::parse("s5#1.7").unwrap()),
        None,
        None,
        canon_model::EvidenceVerdict::Faithful,
    );
    let valid = serde_json::to_value(&record).unwrap();

    let mut bad_verdict = valid.clone();
    bad_verdict["verdict"] = serde_json::json!("not-a-verdict");
    let mut no_agent = valid;
    no_agent["actor"]
        .as_object_mut()
        .unwrap()
        .remove("agent_id");

    let mut planted = Vec::new();
    for body in [bad_verdict, no_agent] {
        let relative = expected_relative_path(RecordKind::Evidence, &body).unwrap();
        std::fs::create_dir_all(dir.path().join(&relative).parent().unwrap()).unwrap();
        std::fs::write(
            dir.path().join(&relative),
            serde_json::to_string(&body).unwrap() + "\n",
        )
        .unwrap();
        planted.push(format!("{}:1", relative.display()));
    }

    let result = tier.read(&TierQuery::kind(RecordKind::Evidence)).unwrap();
    assert!(result.records.is_empty(), "{:?}", result.records);
    let mut subjects: Vec<_> = result
        .violations
        .iter()
        .map(|v| v.subject.clone())
        .collect();
    subjects.sort();
    planted.sort();
    assert_eq!(
        subjects, planted,
        "every refusal names its file: {:?}",
        result.violations
    );
    assert!(
        result
            .violations
            .iter()
            .any(|v| v.detail.starts_with("actor.agent_id: ")),
        "the field a validator named moves into the detail: {:?}",
        result.violations
    );
}

#[test]
fn scan_corpus_skips_and_reports_an_unrecognized_kind_directory_never_as_malformed() {
    // scenario-spine-layout spec: "An unrecognized kind=<x>/
    // directory is skipped and reported as foreign-namespace" —
    // the forward-compat seam for a future s16 plugin kind.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let foreign_dir = dir.path().join("kind=plugin-widget");
    std::fs::create_dir_all(&foreign_dir).unwrap();
    std::fs::write(foreign_dir.join("some-record.json"), "{not even valid json").unwrap();

    let change = Change::new(
        Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
        ChangeId::parse("s2-tiered-storage").unwrap(),
        "S2",
        "x",
        ChangeStatus::Proposed,
    );
    tier.write(&change).unwrap();

    let result = tier.scan_corpus().unwrap();
    assert_eq!(
        result.foreign_namespaces,
        vec![ForeignNamespace {
            kind: "plugin-widget".to_string()
        }]
    );
    assert!(
        result.violations.is_empty(),
        "an unrecognized kind dir must never contribute a malformed violation: {:?}",
        result.violations
    );
    assert_eq!(
        result.records.len(),
        1,
        "the one recognized `change` record must still be scanned normally"
    );
    assert_eq!(result.records[0].0, RecordKind::Change);
}

#[test]
fn scan_corpus_still_fails_a_malformed_record_under_a_known_kind() {
    // Only an UNRECOGNIZED kind directory is skipped+reported — a
    // malformed record under a recognized `kind=<x>/` directory
    // still fails exactly as before (spec: "the new rule changes
    // behavior ONLY for unrecognized kind directories").
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let kind_dir = dir.path().join("kind=change");
    std::fs::create_dir_all(&kind_dir).unwrap();
    std::fs::write(
        kind_dir.join("not-json__abcdef123456.json"),
        "{not valid json",
    )
    .unwrap();

    let result = tier.scan_corpus().unwrap();
    assert!(
        result.foreign_namespaces.is_empty(),
        "a known kind must never be reported as foreign-namespace"
    );
    assert!(result.records.is_empty());
    assert_eq!(
        result.violations.len(),
        1,
        "a malformed record under a known kind must still fail loud"
    );
    assert_eq!(result.violations[0].class, FailureClass::Malformed);
}

#[test]
fn scan_corpus_scans_every_recognized_kind_exactly_as_a_per_kind_read_would() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let change = Change::new(
        Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
        ChangeId::parse("s2-tiered-storage").unwrap(),
        "S2",
        "x",
        ChangeStatus::Proposed,
    );
    let scenario = Scenario::new(
        Envelope::new(1, RecordKind::Scenario, Utc::now(), actor()),
        ProjectId::parse("root").unwrap(),
        ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
        "hotdeal",
        "",
        SpecDigest::of(b"fixture .feature bytes"),
    );
    tier.write(&change).unwrap();
    tier.write(&scenario).unwrap();

    let result = tier.scan_corpus().unwrap();
    assert!(result.violations.is_empty());
    assert!(result.foreign_namespaces.is_empty());
    assert_eq!(result.records.len(), 2);
    assert!(
        result
            .records
            .iter()
            .any(|(kind, _, _)| *kind == RecordKind::Change)
    );
    assert!(
        result
            .records
            .iter()
            .any(|(kind, _, _)| *kind == RecordKind::Scenario)
    );
}

/// A well-formed `porting.coverage`-shaped overlay body -- canon-store's
/// own tests never depend on `canon-plugin`, so this is a plain
/// hand-built JSON body, not an `OverlayEnvelope`/`OverlayDecl`.
fn overlay_body(project_id: &str, scenario_id: &str, covered: bool) -> RawRecord {
    RawRecord(serde_json::json!({
        "schema": 1,
        "kind": "porting.coverage",
        "at": Utc::now().to_rfc3339(),
        "actor": {"agent_id": "porting-sync", "role": "implementer"},
        "project_id": project_id,
        "scenario_id": scenario_id,
        "covered": covered,
    }))
}

/// A call that ended between its renames and its directory syncs left names a power cut can still take: the next one
/// syncs the directories of what it finds written.
#[cfg(all(unix, debug_assertions))]
#[test]
fn a_resubmitted_record_has_its_directories_synced_again() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let body = overlay_body("root", "world.hotdeal.01", true);
    let key = ["root".to_string(), "world.hotdeal.01".to_string()];
    tier.write_namespaced("porting.coverage", &key, body.clone())
        .unwrap();
    crate::atomic::trace::take();
    let again = tier
        .write_namespaced("porting.coverage", &key, body)
        .unwrap();
    assert!(again.deduped);
    let synced = crate::atomic::trace::take();
    for folder in [
        dir.path().join("kind=porting.coverage"),
        dir.path().to_path_buf(),
    ] {
        assert!(
            synced.contains(&crate::atomic::trace::Event::DirSync(folder.clone())),
            "{folder:?}: {synced:?}"
        );
    }
}

#[test]
fn write_namespaced_then_scan_namespaced_kind_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let body = overlay_body("root", "world.hotdeal.01", true);
    let receipt = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body,
        )
        .unwrap();
    assert!(!receipt.deduped);
    assert_eq!(receipt.namespaced_kind, "porting.coverage");
    assert!(
        receipt
            .location
            .starts_with("kind=porting.coverage/root_world.hotdeal.01_"),
        "got {}",
        receipt.location
    );

    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(
        violations.is_empty(),
        "unexpected violations: {violations:?}"
    );
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].1.0["scenario_id"], "world.hotdeal.01");
}

#[test]
fn write_namespaced_byte_identical_resubmission_dedupes_to_same_path_never_erroring() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let envelope_at = Utc::now().to_rfc3339();
    let body = || {
        RawRecord(serde_json::json!({
            "schema": 1, "kind": "porting.coverage", "at": envelope_at,
            "actor": {"agent_id": "porting-sync", "role": "implementer"},
            "project_id": "root", "scenario_id": "world.hotdeal.01", "covered": true,
        }))
    };
    let first = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body(),
        )
        .unwrap();
    assert!(!first.deduped);
    let second = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body(),
        )
        .unwrap();
    assert!(
        second.deduped,
        "byte-identical resubmission must dedupe, never a rejected-duplicate error"
    );
    assert_eq!(first.location, second.location);
    assert_eq!(first.digest, second.digest);

    let (records, _) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert_eq!(
        records.len(),
        1,
        "a dedup no-op must never create a second distinct file"
    );
}

#[test]
fn write_namespaced_a_tampered_existing_path_with_different_content_is_rejected_not_deduped() {
    // F2: the resolved path already exists, but its on-disk bytes
    // are DIFFERENT from the incoming body -- a 12-hex digest
    // collision or a hand-tampered file. This must never be
    // silently reported as `deduped: true` over different content.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let envelope_at = Utc::now().to_rfc3339();
    let body = || {
        RawRecord(serde_json::json!({
            "schema": 1, "kind": "porting.coverage", "at": envelope_at,
            "actor": {"agent_id": "porting-sync", "role": "implementer"},
            "project_id": "root", "scenario_id": "world.hotdeal.01", "covered": true,
        }))
    };
    let receipt = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body(),
        )
        .unwrap();
    assert!(!receipt.deduped);

    // Hand-tamper the file at the exact resolved path: same
    // location, deliberately different content.
    std::fs::write(
        dir.path().join(&receipt.location),
        serde_json::json!({"tampered": true}).to_string(),
    )
    .unwrap();

    // Resubmitting the SAME logical body resolves to the SAME
    // digest-suffixed path (`body()` is deterministic) -- an
    // identical resubmission would normally dedupe, but the file
    // now sitting there is NOT what it claims to be.
    let err = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body(),
        )
        .unwrap_err();
    assert!(
        matches!(err, StoreError::KeyConflict { .. }),
        "expected a loud KeyConflict rejection (R7), got {err:?}"
    );
}

#[test]
fn write_namespaced_a_same_value_but_non_canonical_bytes_file_is_rejected_not_deduped() {
    // F2 (byte-level, not merely semantic): a file at the resolved
    // path holding the SAME logical JSON Value but NON-canonical bytes
    // (compact rather than the sorted-key pretty form the write emits)
    // is not what `write_namespaced` would have written, so dedup must
    // reject it loudly rather than report `deduped: true` over bytes it
    // did not author. Guards the corpus invariant that every namespaced
    // file is exactly canon's canonical serialization.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let envelope_at = Utc::now().to_rfc3339();
    let body = || {
        RawRecord(serde_json::json!({
            "schema": 1, "kind": "porting.coverage", "at": envelope_at,
            "actor": {"agent_id": "porting-sync", "role": "implementer"},
            "project_id": "root", "scenario_id": "world.hotdeal.01", "covered": true,
        }))
    };
    let receipt = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body(),
        )
        .unwrap();
    assert!(!receipt.deduped);

    // Overwrite with the SAME Value serialized COMPACT (to_string) --
    // parses back to an equal Value, but differs byte-for-byte from the
    // sorted-key pretty form on disk.
    let compact = serde_json::to_string(&body().0).unwrap();
    let pretty = serde_json::to_vec_pretty(&body().0).unwrap();
    assert_ne!(
        compact.as_bytes(),
        pretty.as_slice(),
        "the two serializations must actually differ"
    );
    std::fs::write(dir.path().join(&receipt.location), &compact).unwrap();

    let err = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body(),
        )
        .unwrap_err();
    assert!(
        matches!(err, StoreError::KeyConflict { .. }),
        "a same-Value but non-canonical-bytes file must be a loud KeyConflict rejection, got {err:?}"
    );
}

#[test]
fn write_namespaced_logically_different_body_same_join_key_appends_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let first_body = overlay_body("root", "world.hotdeal.01", false);
    let second_body = overlay_body("root", "world.hotdeal.01", true); // covered flips false -> true
    let first = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            first_body,
        )
        .unwrap();
    let second = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            second_body,
        )
        .unwrap();
    assert!(
        !second.deduped,
        "a logically different body must be a genuine append, not a dedup"
    );
    assert_ne!(
        first.location, second.location,
        "different content must resolve to a different digest-suffixed path"
    );

    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(violations.is_empty());
    assert_eq!(
        records.len(),
        2,
        "the first record must never be deleted or overwritten by the second"
    );
    assert!(
        dir.path().join(&first.location).exists(),
        "first record's file must still exist unchanged"
    );
}

#[test]
fn write_namespaced_rejects_namespaced_kind_colliding_with_a_core_recordkind() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let err = tier
        .write_namespaced(
            "scenario",
            &["x".to_string()],
            RawRecord(serde_json::json!({})),
        )
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Layout(_)),
        "expected a Layout rejection, got {err:?}"
    );
    assert!(
        !dir.path().join("kind=scenario").exists(),
        "a core kind directory must never be touched by a namespaced write"
    );
}

#[test]
fn write_namespaced_rejects_a_namespaced_kind_failing_the_two_token_kebab_grammar() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    for bad in [
        "porting/coverage",
        "porting",
        "porting.coverage.extra",
        "Porting.Coverage",
        "porting.cov erage",
        "porting..coverage",
    ] {
        let err = tier
            .write_namespaced(
                bad,
                &["x".to_string()],
                RawRecord(serde_json::json!({"x": "x"})),
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Layout(_)),
            "expected `{bad}` rejected as Layout, got {err:?}"
        );
    }
    assert!(
        std::fs::read_dir(dir.path()).unwrap().next().is_none(),
        "no directory must be created for any rejected namespaced_kind"
    );
}

#[test]
fn write_namespaced_rejects_a_natural_key_containing_a_path_traversal_before_touching_disk() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    for bad_key in ["../../etc/passwd", "a/b", "a\\b", "..", ".hidden", "/abs"] {
        let err = tier
            .write_namespaced(
                "porting.coverage",
                &[bad_key.to_string()],
                overlay_body("root", "world.hotdeal.01", true),
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Layout(_)),
            "expected `{bad_key}` rejected as Layout, got {err:?}"
        );
    }
    assert!(
        !dir.path().join("kind=porting.coverage").exists(),
        "no path may be constructed for a rejected natural_key"
    );
}

#[test]
fn write_namespaced_rejects_a_natural_key_disagreeing_with_the_bodys_join_key_values() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    // body carries scenario_id "world.hotdeal.99"; natural_key names ".01" instead.
    let body = overlay_body("root", "world.hotdeal.99", true);
    let err = tier
        .write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body,
        )
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Layout(_)),
        "expected a Layout rejection, got {err:?}"
    );
    assert!(!dir.path().join("kind=porting.coverage").exists());
}

#[test]
fn write_namespaced_rejects_a_body_kind_disagreeing_with_the_namespaced_kind_argument() {
    // F1 store-layer defense in depth: body's own top-level `kind`
    // must equal the `namespaced_kind` argument -- an overlay can
    // never be written under `kind=<x>/` while its body claims a
    // different kind.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let body = overlay_body("root", "world.hotdeal.01", true); // body kind is "porting.coverage"
    let err = tier
        .write_namespaced(
            "other.coverage",
            &["root".to_string(), "world.hotdeal.01".to_string()],
            body,
        )
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Layout(_)),
        "expected a Layout rejection, got {err:?}"
    );
    assert!(
        !dir.path().join("kind=other.coverage").exists(),
        "no path may be constructed for a body/namespaced_kind mismatch"
    );
}

#[test]
fn scan_namespaced_kind_of_an_absent_directory_returns_empty() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(records.is_empty());
    assert!(violations.is_empty());
}

#[test]
fn scan_namespaced_kind_rejects_namespaced_kind_colliding_with_a_core_recordkind() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let err = tier.scan_namespaced_kind("scenario").unwrap_err();
    assert!(
        matches!(err, StoreError::Layout(_)),
        "expected a Layout rejection, got {err:?}"
    );
}

#[test]
fn scan_namespaced_kind_skips_malformed_json_and_digest_mismatched_files() {
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let kind_dir = dir.path().join("kind=porting.coverage");
    std::fs::create_dir_all(&kind_dir).unwrap();
    std::fs::write(
        kind_dir.join("not-json__abcdef123456.json"),
        "{not valid json",
    )
    .unwrap();
    // Well-formed JSON, but the filename's digest suffix disagrees
    // with the file's own content -- a planted layout violation, not
    // just a malformed-JSON one.
    std::fs::write(
        kind_dir.join("root__world.hotdeal.02__000000000000.json"),
        serde_json::json!({
            "schema": 1, "kind": "porting.coverage", "at": Utc::now().to_rfc3339(),
            "actor": {"agent_id": "a", "role": "implementer"},
            "project_id": "root", "scenario_id": "world.hotdeal.02", "covered": true,
        })
        .to_string(),
    )
    .unwrap();

    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(records.is_empty());
    assert_eq!(violations.len(), 2);
}

#[test]
fn scan_namespaced_kind_excludes_a_planted_file_whose_body_kind_disagrees_with_its_directory() {
    // F1 store-layer defense in depth, scan half: a file living
    // under `kind=porting.coverage/` whose own body `kind` claims
    // a DIFFERENT overlay identity must be excluded/violation-
    // flagged, never returned as an active overlay record.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let kind_dir = dir.path().join("kind=porting.coverage");
    std::fs::create_dir_all(&kind_dir).unwrap();
    let planted = serde_json::json!({
        "schema": 1, "kind": "other.coverage", "at": Utc::now().to_rfc3339(),
        "actor": {"agent_id": "a", "role": "implementer"},
        "project_id": "root", "scenario_id": "world.hotdeal.03", "covered": true,
    });
    let digest = content_digest(&planted);
    std::fs::write(
        kind_dir.join(format!("root__world.hotdeal.03__{digest}.json")),
        planted.to_string(),
    )
    .unwrap();

    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(
        records.is_empty(),
        "a body/directory kind mismatch must never be returned as an active record"
    );
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].class, FailureClass::Malformed);
}

#[test]
fn scan_namespaced_kind_excludes_a_nested_path_and_a_non_json_extension_file() {
    // F3: the canonical overlay path shape is FLAT
    // (`kind=<x>/<file>.json`) -- a nested subdirectory or a
    // non-`.json` extension is a layout violation, never returned,
    // even when the file's own content is otherwise well-formed
    // and its digest suffix is self-consistent.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    let kind_dir = dir.path().join("kind=porting.coverage");
    let nested_dir = kind_dir.join("attic");
    std::fs::create_dir_all(&nested_dir).unwrap();

    let body_a = overlay_body("root", "world.hotdeal.04", true).0;
    let digest_a = content_digest(&body_a);
    std::fs::write(
        nested_dir.join(format!("root__world.hotdeal.04__{digest_a}.json")),
        body_a.to_string(),
    )
    .unwrap();

    let body_b = overlay_body("root", "world.hotdeal.05", true).0;
    let digest_b = content_digest(&body_b);
    std::fs::write(
        kind_dir.join(format!("root__world.hotdeal.05__{digest_b}.txt")),
        body_b.to_string(),
    )
    .unwrap();

    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(
        records.is_empty(),
        "neither a nested path nor a non-.json file may be returned as an active record"
    );
    assert_eq!(violations.len(), 2);
}

#[test]
fn scan_namespaced_kind_a_canonical_flat_json_file_still_round_trips() {
    // F3's positive twin: a genuinely canonical flat `.json` file
    // must still round-trip, unaffected by the new layout checks.
    let dir = tempfile::tempdir().unwrap();
    let tier = GitTier::new(dir.path());
    tier.write_namespaced(
        "porting.coverage",
        &["root".to_string(), "world.hotdeal.06".to_string()],
        overlay_body("root", "world.hotdeal.06", true),
    )
    .unwrap();

    let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
    assert!(violations.is_empty(), "{violations:?}");
    assert_eq!(records.len(), 1);
}
#[cfg(unix)]
#[test]
fn purge_rejects_a_symlink_record_instead_of_omitting_it_from_discovery() {
    let dir = tempfile::tempdir().unwrap();
    let source_root = dir.path().join("source");
    let managed_root = dir.path().join("managed");
    let source = GitTier::new(&source_root);
    let managed = GitTier::new(&managed_root);
    let old_at = Utc::now() - chrono::Duration::days(10);
    let change = Change::new(
        Envelope::new(1, RecordKind::Change, old_at, actor()),
        ChangeId::parse("symlinked-old-change").unwrap(),
        "old",
        "x",
        ChangeStatus::Completed,
    );
    let receipt = source.write(&change).unwrap();
    let managed_path = managed_root.join(&receipt.location);
    std::fs::create_dir_all(managed_path.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(source_root.join(&receipt.location), &managed_path).unwrap();

    let err = managed
        .purge_before(RecordKind::Change, Utc::now(), false)
        .unwrap_err();
    assert!(
        matches!(&err, StoreError::Policy(detail) if detail.contains("symlink")),
        "expected an explicit symlink policy error, got {err:?}"
    );
}
