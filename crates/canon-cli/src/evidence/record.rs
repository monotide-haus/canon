//! The record a call writes, and whether it repeats the latest one.

use super::args::EvidenceArgs;
use crate::gate::evidence_staging_dir;
use canon_model::{EvidenceRecord, ProofLevel, RecordKind};
use canon_store::git_tier::GitTier;
use std::path::Path;

/// The existing evidence record that `body` would repeat (`crate::retry`):
/// the subject's latest one says the same, and no review of the scenario
/// landed after it (evidence added again after a review is deliberate: it
/// verifies again what the review saw, and the review stays current when
/// the new record says the same).
pub(crate) fn repeat_of_latest(
    ledger_root: &Path,
    picked: Option<&crate::record_scope::Scope>,
    body: &serde_json::Value,
) -> Option<crate::retry::Existing> {
    repeats_of_latest(ledger_root, picked, std::slice::from_ref(body))
        .into_iter()
        .next()
        .flatten()
}

/// [`repeat_of_latest`] for each of `bodies`, which a batch checks before
/// it writes any of them: the ledger, the staging area and the reviews are
/// read once for all of them, not once per body.
pub(crate) fn repeats_of_latest(
    ledger_root: &Path,
    picked: Option<&crate::record_scope::Scope>,
    bodies: &[serde_json::Value],
) -> Vec<Option<crate::retry::Existing>> {
    let staging = evidence_staging_dir(ledger_root);
    let at_hand = picked.and_then(|picked| {
        let (evidence, _) = picked.evidence.as_ref()?;
        Some((evidence, picked.reviews.as_deref()?))
    });
    let corpus = match at_hand {
        Some((evidence, reviews)) => crate::retry::RepeatCorpus::picked(
            ledger_root,
            &staging,
            RecordKind::Evidence,
            evidence,
            (RecordKind::Review, reviews),
        ),
        None => crate::retry::RepeatCorpus::read(
            ledger_root,
            Some(&staging),
            RecordKind::Evidence,
            Some(RecordKind::Review),
        ),
    };
    bodies
        .iter()
        .map(|body| {
            let reviewed = |review: &serde_json::Value| {
                ["project_id", "scenario_id"]
                    .iter()
                    .all(|key| review.get(key) == body.get(key))
            };
            corpus.repeats(
                body,
                |stored| same_evidence_subject(stored, body),
                Some(&reviewed),
            )
        })
        .collect()
}

/// The ledger a promotion writes to, told what is known of its evidence files.
pub(crate) fn committed(
    ledger_root: &Path,
    picked: Option<&crate::record_scope::Scope>,
) -> GitTier {
    let tier = GitTier::new(ledger_root);
    match picked.and_then(|picked| picked.outline.clone()) {
        Some(outline) => tier.with_outline(outline),
        None => tier,
    }
}

/// Whether the stored record `stored` attests the same subject as `body`:
/// the same task, scenario and spec root, and the same fold (a declared
/// record never repeats an audit).
fn same_evidence_subject(stored: &serde_json::Value, body: &serde_json::Value) -> bool {
    ["task_id", "scenario_id", "project_id"]
        .iter()
        .all(|key| stored.get(key) == body.get(key))
        && stored.get("audit").is_some() == body.get("audit").is_some()
}

/// The staged body of `record`: the record, plus the `evidence: {kind,
/// ref}` companion and, with `--summary`, the `evidence_note` companion
/// (module doc).
pub(crate) fn record_body(record: &EvidenceRecord, args: &EvidenceArgs) -> serde_json::Value {
    // `serde_json::to_value` on a record canon just constructed, and
    // `as_object_mut` on the object that produced — the identical pair
    // of canon-originated-data `expect`s `canon_gate::promote` states
    // when it stamps `run_seq` onto a body it just read.
    let mut body = serde_json::to_value(record).expect("an EvidenceRecord always serializes");
    let object = body
        .as_object_mut()
        .expect("an EvidenceRecord's serialized body is always a JSON object");
    object.insert(
        "evidence".to_string(),
        serde_json::json!({ "kind": args.kind, "ref": args.evidence_ref }),
    );
    if let Some(summary) = &args.summary {
        // The SAME values that were scanned, so the bytes on disk are the
        // bytes the scan cleared. `task_id` is already the record's own
        // typed field; the companion carries only what
        // `evidence_note_of` reads back.
        let mut companion = serde_json::Map::new();
        companion.insert(
            "summary".to_string(),
            serde_json::Value::String(summary.clone()),
        );
        if let Some(command_result) = &args.command_result {
            companion.insert(
                "command_result".to_string(),
                serde_json::Value::String(command_result.clone()),
            );
        }
        object.insert(
            "evidence_note".to_string(),
            serde_json::Value::Object(companion),
        );
    }
    body
}

/// `record` with the `proof` and `environment` the invocation names (`package` when it names none), the environment
/// as one trimmed line.
pub(crate) fn with_proof_of(record: EvidenceRecord, args: &EvidenceArgs) -> EvidenceRecord {
    record.with_proof(
        args.proof.unwrap_or(ProofLevel::DEFAULT),
        args.environment.as_deref().map(|e| e.trim().to_string()),
    )
}
