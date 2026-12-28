//! Draining a staged kind that is assigned nothing: each candidate is committed as it was staged.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use canon_model::{RawRecord, RecordKind};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use canon_store::partition::{
    content_digest, expected_relative_path, resolve_name, resolve_partition,
};
use canon_store::tier::{RawWrite, StoreError, Tier};
use chrono::{DateTime, Utc};

#[cfg(doc)]
use super::run_seq::promote_with_run_seq;
#[cfg(doc)]
use super::{promote, StagedAssignment};
use super::{refuse, staged_in_scope, NaturalKeyRule, PromoteReport, Promoted, Scope, StagedKind};

/// Promote the staged candidates in `scope` of a kind promotion assigns
/// NOTHING to ([`StagedAssignment::Nothing`]): re-validate, commit the
/// staged body UNCHANGED, delete the staging source.
///
/// No `run_seq`, no `staging_id` companion, and no recovery index —
/// none of which is a simplification of [`promote_with_run_seq`]'s
/// scheme so much as a consequence of not needing one. Because the
/// committed body IS the staged body, `expected_relative_path` (a pure
/// function of `(kind, json)`) resolves the SAME tier-relative path
/// under both roots, so an interrupted call's own work is recognizable
/// by that path alone. `staging_id` exists precisely because promotion
/// REWRITES an `EvidenceRecord` body and so cannot find it that way;
/// here there is nothing to rewrite.
///
/// # Recovery is READ, never inferred from a path that exists
/// s43 round 1 found the earlier shape of this: it took
/// `target.exists()` as proof an interrupted call had committed the
/// record, then DELETED the staging copy on that basis. An interrupted
/// promotion that left a truncated, misfiled, or directory-shaped
/// target therefore destroyed the only readable copy of the finding and
/// reported `recovered` while doing it. `Path::exists` answers "is
/// there a directory entry here", which is not the question; the
/// question is "can a consumer read this record back", and only a read
/// answers it.
///
/// So recovery now requires the committed tier's OWN read
/// (`committed.read()`, the same layout + `validate_body` pass the gate
/// applies) to have returned a record at exactly this path whose body
/// EQUALS the staged one. Anything else at that path — a directory, an
/// unreadable or truncated file, JSON the read rejected, or a body that
/// is not this candidate — is a refusal that PRESERVES staging and
/// names what was found ([`obstruction_at`]).
///
/// # One natural key, one committed record
/// For a [`NaturalKeyRule::Unique`] kind, promotion is also where that
/// rule is ENFORCED, because it is the only place it can be. The
/// authoring command's preflight scan (`canon findings create`) refuses an
/// occupied key and gives the good sequential diagnostic, but it cannot
/// be the defence: its occupancy scan and its staged write are separate
/// steps, and two concurrent adds that both observe a free key write
/// two different bodies to two different paths (the content digest is
/// in the filename) and both succeed. Promotion is the single point
/// where a record becomes durable, and it already re-reads both tiers,
/// so it is where "at most one" can actually hold.
///
/// The first candidate at a key — first in the deterministic
/// sorted-path order this function already drains in — commits. Every
/// later DISTINCT body at that key, whether it came from the same batch
/// or was already committed, is REFUSED and left staged, named, and
/// byte-unmodified. So the batch still makes progress and the corpus
/// holds exactly one record per key, while the second author's work is
/// held for a human to re-number instead of being dropped — which is
/// what actually happened before: both committed, and every reader that
/// folds by natural key discarded one of them by digest order, leaving
/// the count short by one with nothing saying so.
///
/// Which one commits is therefore deliberately meaningless, and must
/// not be read as promotion adjudicating between two reviewers. The
/// refusal is the load-bearing half. The residual window — two
/// CONCURRENT promoters — is named in [`promote`]'s own doc.
pub(crate) fn promote_verbatim(
    staged_kind: StagedKind,
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    let kind = staged_kind.kind;

    // The same re-validation guarantee [`promote_with_run_seq`] states:
    // the staging read has already run
    // `canon_store::partition::validate_body` over every candidate —
    // for `Finding` that arm IS `Finding::from_body`, whose
    // `check_coherence` the committed read path runs identically — so a
    // candidate the gate's own read would reject cannot reach the write
    // below. A malformed candidate is refused with its staging file left
    // in place, never deleted, so it can be fixed and re-promoted.
    let (staged, malformed) = staged_in_scope(staging, kind, scope)?;
    report.refused.extend(malformed);

    // The committed versions of the candidates' own keys AS READ — every
    // record here survived the layout check and `validate_body`, so its
    // content-derived path IS its actual path and re-deriving one is not a
    // second source of truth. This index is what replaces `Path::exists` for
    // BOTH questions below: "did an earlier call already commit this exact
    // body" and "is this natural key already claimed". No record of another
    // key can answer either, so no other is opened (module doc, #374).
    let mut names: HashSet<String> = HashSet::with_capacity(staged.len());
    for raw in &staged {
        names.insert(resolve_name(kind, &raw.0).map_err(StoreError::Layout)?.key);
    }
    let mut committed_by_path: HashMap<PathBuf, RawRecord> = HashMap::new();
    let mut committed_versions: Vec<(String, PathBuf, RawRecord)> = Vec::new();
    // History, not just the ledger: a retry of a promotion whose commit was since
    // archived must be recognised as already committed (0.23 D2).
    for raw in committed
        .read_versions(kind, |key| names.contains(key))?
        .into_owned()
        .records
    {
        let relative = expected_relative_path(kind, &raw.0).map_err(StoreError::Layout)?;
        let natural_key = resolve_partition(kind, &raw.0)
            .map_err(StoreError::Layout)?
            .natural_key;
        committed_versions.push((natural_key, relative.clone(), raw.clone()));
        committed_by_path.insert(relative, raw);
    }
    // LATEST version wins per key, through the ONE supersession rule
    // every reader of this corpus already folds by
    // (`canon_store::fold::fold_latest_by_key`) — not the first path in
    // walk order.
    //
    // Which version is "the occupant" became a real question the moment
    // a key could legitimately carry more than one: `Unique`'s
    // transition exemption below asks whether the candidate supersedes
    // what is COMMITTED, and a corpus already holding `open` then
    // `fixed` must answer with `fixed` — the state every consumer sees.
    // Answering with `open` would re-admit an already-recorded
    // transition on every subsequent promote, appending a third body
    // that says nothing new.
    //
    // All three fold rungs are the record's own data, so the winner is
    // independent of the order this vector was built in.
    let mut committed_by_key: HashMap<String, PathBuf> = fold_latest_by_key(
        committed_versions,
        |(key, _, _)| key.clone(),
        |(_, _, raw)| record_at(raw),
        |(_, _, raw)| {
            u32::try_from(
                raw.0
                    .get("schema")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
                    & u64::from(u32::MAX),
            )
            .expect("masked to 32 bits")
        },
        |(_, relative, _)| relative.to_str().unwrap_or_default(),
    )
    .into_iter()
    .map(|(key, (_, relative, _))| (key, relative))
    .collect();

    // Paths resolved up front and sorted, so the same staging set drains
    // in the same order every run rather than in filesystem-walk order —
    // the determinism [`promote_with_run_seq`] gets from sorting by
    // subject, over the only total order this path has.
    let mut candidates: Vec<(PathBuf, String, RawRecord)> = Vec::with_capacity(staged.len());
    for raw in staged {
        let relative = expected_relative_path(kind, &raw.0).map_err(StoreError::Layout)?;
        let natural_key = resolve_partition(kind, &raw.0)
            .map_err(StoreError::Layout)?
            .natural_key;
        candidates.push((relative, natural_key, raw));
    }
    // The typed name components in table order, then the body digest (R5):
    // never the order the staging directory happened to scan in.
    candidates.sort_by_cached_key(|(_, _, raw)| {
        (
            canon_model::layout::components(kind, &raw.0).unwrap_or_default(),
            content_digest(&raw.0),
        )
    });

    // Natural keys this call has itself claimed. Tracked even under
    // `dry_run`, so the PLAN reports the same refusals a real run would
    // — a dry run that showed two candidates promoting where a real one
    // refuses the second would be worse than no plan.
    let mut claimed_here: std::collections::HashSet<String> = std::collections::HashSet::new();

    for (relative, natural_key, raw) in candidates {
        // Recovery, VERIFIED: a record the committed tier READ BACK at
        // exactly this path, whose body is this candidate's. Both halves
        // matter — the read proves a consumer can see it, the equality
        // proves it is THIS record and not something else that resolved
        // to the same path.
        if committed_by_path
            .get(&relative)
            .is_some_and(|existing| existing.0 == raw.0)
        {
            if !dry_run {
                std::fs::remove_file(staging.root().join(&relative))?;
            }
            report.recovered.push(Promoted {
                kind,
                assigned: None,
                target: relative,
            });
            continue;
        }

        // Something is at the target path that is NOT a readable copy of
        // this record. Refuse and PRESERVE staging: this is precisely the
        // case where the staged file may be the only intact copy left.
        if let Some(found) = obstruction_at(&committed.root().join(&relative)) {
            report.refused.push(refuse(
                natural_key,
                format!(
                    "committing `{}` would target a path that already holds {found}. Refusing rather than reading a path that merely EXISTS as proof an earlier promotion committed this record — the staged copy may be the only readable one left, so it is preserved. Repair or remove the committed path, then retry.",
                    relative.display()
                ),
            ));
            continue;
        }

        if staged_kind.natural_key == NaturalKeyRule::Unique {
            if let Some(occupant) = committed_by_key.get(&natural_key) {
                // The ONE exemption: the same finding, transitioned.
                // Judged by `Finding::is_disposition_transition_of`,
                // which lives on the record because only the kind knows
                // which of its fields carry identity and which carry
                // state — every identity/content field byte-equal, only
                // the disposition (and its coupled `resolution_sha`)
                // moved. Enforced HERE, at the authority, not merely in
                // whichever CLI verb authored the candidate: a
                // hand-written body must clear the same bar.
                //
                // Never for a body promoted earlier in THIS call: two
                // staged transitions of one finding in one drain have no
                // defined order between them, and picking by sorted path
                // would be the meaningless judgement the refusal below
                // exists to avoid.
                let superseding = !claimed_here.contains(&natural_key)
                    && is_disposition_transition(kind, &raw, occupant, committed);
                if !superseding {
                    // WHICH copy commits is the sorted-path order above:
                    // deterministic, and deliberately meaningless. The pick
                    // is not the point and must never be read as a judgement
                    // between two authors — the REFUSAL is the point, and it
                    // leaves the other body staged, named, and intact for a
                    // human to re-number rather than dropping it the way a
                    // natural-key fold silently would.
                    let origin = if claimed_here.contains(&natural_key) {
                        "a DIFFERENT staged body this same call already promoted"
                    } else {
                        "an already-committed record with a DIFFERENT body"
                    };
                    report.refused.push(refuse(
                        natural_key.clone(),
                        format!(
                            "natural key `{natural_key}` is held at `{}` by {origin}, so committing `{}` would put two {} records under one identity — the duplicate every natural-key fold then silently drops one half of, leaving a count short by one with nothing saying so. Left staged and unmodified; re-number or delete it, then retry.",
                            occupant.display(),
                            relative.display(),
                            kind.as_str()
                        ),
                    ));
                    continue;
                }
            }
        }

        // A superseding transition intentionally leaves the occupant in
        // place: the ledger is append-only, and the pair IS the
        // history — `open` at one instant, `fixed` at another. Every
        // reader folds by natural key to the latest version, so the
        // count stays one.

        if !dry_run {
            committed.write(&RawWrite(raw))?;
            // The same unprotected window as the run_seq path: if this
            // removal does not land, the record above is committed and
            // the staging file survives, and the next call takes the
            // VERIFIED recovery branch above rather than writing a
            // second copy.
            std::fs::remove_file(staging.root().join(&relative))?;
        }
        if staged_kind.natural_key == NaturalKeyRule::Unique {
            committed_by_key.insert(natural_key.clone(), relative.clone());
            claimed_here.insert(natural_key);
        }
        report.promoted.push(Promoted {
            kind,
            assigned: None,
            target: relative,
        });
    }
    Ok(())
}

/// A committed record's `Envelope::at`, for the supersession fold.
///
/// A body that reached this point already passed `validate_body`, so its
/// `at` parses; `unwrap_or_default` is the unreachable arm, and it is
/// the SAFE one — the epoch sorts before every real stamp, so a record
/// that somehow lost its timestamp can never win a fold and be mistaken
/// for the current state.
fn record_at(raw: &RawRecord) -> DateTime<Utc> {
    raw.0
        .get("at")
        .and_then(serde_json::Value::as_str)
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map_or_default(|at| at.with_timezone(&Utc))
}

/// Whether `candidate` supersedes the record committed at
/// `occupant_relative` by a DISPOSITION TRANSITION and nothing else —
/// the sole exemption [`NaturalKeyRule::Unique`] makes.
///
/// Both sides are deserialized through the kind's own typed reader, so
/// the judgement is made on records, never on raw JSON: a body that
/// does not parse as the kind is not a transition of anything, and
/// falls through to the ordinary refusal. `Finding` is the only
/// `Unique` kind today and the only one with a transition concept; any
/// other kind answers `false`, which is the pre-exemption behavior.
///
/// An unreadable occupant also answers `false`. Refusing on "I could
/// not read what is already there" is the safe direction: the
/// alternative admits a second body at one identity on the strength of
/// a failed read.
fn is_disposition_transition(
    kind: RecordKind,
    candidate: &RawRecord,
    occupant_relative: &Path,
    committed: &GitTier,
) -> bool {
    if kind != RecordKind::Finding {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(committed.root().join(occupant_relative)) else {
        return false;
    };
    let Ok(occupant_body) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let (Ok(new), Ok(old)) = (
        serde_json::from_value::<canon_model::Finding>(candidate.0.clone()),
        serde_json::from_value::<canon_model::Finding>(occupant_body),
    ) else {
        return false;
    };
    new.is_disposition_transition_of(&old)
}

/// What is sitting at a committed target path that is NOT the readable
/// record a retry would be recovering — the phrase
/// [`promote_verbatim`]'s refusal names. `None` when nothing is there at
/// all, which is the ordinary "this is a fresh commit" case.
///
/// Deliberately observed DIRECTLY rather than looked up in
/// `committed.read()`'s `violations`: a `TierReadResult` violation
/// carries a subject that is sometimes the offending path and sometimes
/// a field name (`layout`, `<candidate>`), so matching one back to a
/// path is guesswork, and a guess is exactly the wrong thing in a
/// diagnostic whose whole job is saying what was actually found. A
/// directory, a symlink, an unreadable file and a truncated one are
/// four different repairs, so they are four different sentences.
///
/// `symlink_metadata`, not `metadata`: a symlink pointing at a valid
/// record elsewhere is still not a record the append-only committed tier
/// wrote, and following it would report the target's shape instead of
/// the obstruction's.
pub(crate) fn obstruction_at(absolute: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(absolute).ok()?;
    if metadata.is_dir() {
        return Some("a DIRECTORY".to_string());
    }
    if metadata.is_symlink() {
        return Some("a SYMLINK, which no tier write ever creates".to_string());
    }
    if !metadata.is_file() {
        return Some("neither a regular file nor a directory".to_string());
    }
    match std::fs::read(absolute) {
        Err(e) => Some(format!("a file that cannot be read ({e})")),
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Err(e) => Some(format!(
                "{} bytes that are not valid JSON ({e}) — a truncated or torn write",
                bytes.len()
            )),
            Ok(_) => Some(
                "JSON that the committed tier's own read REJECTED as malformed or misfiled"
                    .to_string(),
            ),
        },
    }
}
