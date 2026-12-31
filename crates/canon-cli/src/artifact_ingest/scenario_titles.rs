//! The titles of the indexed scenarios, which name a scenario-keyed trajectory.

use canon_ingest::artifact_adapter::ArtifactJoinKey;
use canon_model::evidence::RawRecord;
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

/// The char cap [`ScenarioTitleIndex`] applies to an indexed scenario
/// title (s39 `joined-evidence-grounding`), mirroring the role
/// `canon_ingest::artifact_adapter`'s own `EVIDENCE_TEXT_MAX_CHARS`
/// plays for mined `detail` prose: a joined title lands in a
/// trajectory's `task`, which becomes a distilled
/// `canon_learn::StrategyItem`'s TITLE, and several of those are
/// injected into a dispatched agent's context at once — so one
/// pathological record must not be able to bloat every retrieval that
/// touches its regime.
///
/// 160 is measured, not guessed: the 16 `Scenario` records in this
/// repo's own `.canon/ledger/kind=scenario` carry titles of 33–63 chars
/// (one Gherkin `Scenario:` line), so 160 leaves every genuine title
/// INTACT with better than 2x headroom while bounding a pasted
/// paragraph to roughly two terminal lines. Deliberately far tighter
/// than the 512 chars evidence prose gets: this is a TITLE, and the
/// full narrative already has a home in `context`.
const SCENARIO_TITLE_MAX_CHARS: usize = 160;

/// `(project_id, scenario_id) -> title`, read ONCE per `canon ingest
/// artifacts` pass off the `Scenario` ledger index (s39
/// `joined-evidence-grounding`).
///
/// This exists because canon's join spine means a record does not have
/// to carry every fact about itself: `canon_model::records::Review` is
/// exactly `{envelope, project_id, scenario_id, reviewer, pin,
/// provenance_ref}` — genuinely no prose field — while `Scenario`
/// carries a real sentence in `title`. A review attests
/// `(project_id, scenario_id)`, so joining that pair is what lets its
/// trajectory say WHAT was attested instead of only naming the
/// scenario id and its pin sha.
///
/// Keyed scenario-id-OUTER / project-id-inner, which looks inverted
/// against the `(project_id, scenario_id)` join pair and is deliberate:
/// an [`ArtifactEvent`](canon_ingest::artifact_adapter::ArtifactEvent)'s `join_key` carries the scenario id ALONE
/// (`ArtifactJoinKey::Scenario`), and its `project_id` is only
/// recoverable from adapter-emitted `detail` ([`event_project_id`](super::identity::event_project_id)),
/// which not every adapter populates. Scenario-first therefore makes
/// the always-available half the lookup's first level, and keeps the
/// project level a real part of the key rather than dropping it: a
/// scenario id that two projects both define resolves only when the
/// event names its project, and otherwise contributes NO title (see
/// [`Self::title_for`]) instead of printing another project's sentence.
///
/// `BTreeMap` at both levels, so the index — and anything derived from
/// it — iterates in one total, data-derived order regardless of the
/// order the tier handed the records over.
#[derive(Debug, Default)]
pub(crate) struct ScenarioTitleIndex {
    titles: BTreeMap<String, BTreeMap<String, String>>,
}

/// One `Scenario` generation as [`ScenarioTitleIndex::from_records`]
/// folds it: its `(scenario_id, project_id)` key, the `(at, schema,
/// digest)` triple `canon_store::fold_latest_by_key` orders by, and its
/// title — `None` for a tombstone (`removed: true`), the generation
/// `canon inventory sync` appends once no `.feature` file declares the
/// scenario.
struct ScenarioGeneration<'a> {
    scenario_id: &'a str,
    project_id: &'a str,
    at: DateTime<Utc>,
    schema: u32,
    digest: String,
    title: Option<String>,
}

impl<'a> ScenarioGeneration<'a> {
    /// `None` for a record missing `scenario_id`/`project_id`, or a
    /// LIVE record missing a non-blank `title`: a strategy title must
    /// never be enriched with an empty sentence, and a partially-formed
    /// record is not evidence (the same "malformed evidence is no
    /// evidence" discipline `canon_ingest::ArtifactParseOutcome` applies
    /// one layer out), so it takes no part in the fold. A tombstone needs
    /// no title: it names nothing, it only supersedes.
    ///
    /// Reads `at` through [`raw_record_at_or_min`] rather than
    /// `canon_store::tier::raw_record_at`, which `expect`s a well-formed
    /// `at` and would PANIC on a hand-edited ledger file — unacceptable
    /// for a join whose whole contract is that it can only ever fail to
    /// enrich, never fail a run. `raw_record_schema` already takes that
    /// posture for ITS field (a missing/invalid `schema` floors to `0`,
    /// below every real generation).
    fn of(record: &'a RawRecord) -> Option<Self> {
        let scenario_id = raw_field(record, "scenario_id")?;
        let project_id = raw_field(record, "project_id")?;
        let title = match record.0.get("removed").and_then(serde_json::Value::as_bool) {
            Some(true) => None,
            _ => Some(compact_scenario_title(raw_field(record, "title")?)),
        };
        Some(Self {
            scenario_id,
            project_id,
            at: raw_record_at_or_min(record),
            schema: canon_store::tier::raw_record_schema(record),
            digest: canon_store::partition::content_digest(&record.0),
            title,
        })
    }
}

impl ScenarioTitleIndex {
    /// Indexes the LATEST well-formed `Scenario` generation per
    /// `(project_id, scenario_id)`, unless that generation is a
    /// tombstone ([`ScenarioGeneration::of`] says which records count).
    /// Reads the fields off the bare `RawRecord` JSON rather than
    /// deserializing `canon_model::records::Scenario`, so one
    /// unparseable record — or a future schema generation this build
    /// does not know — degrades to a missing title rather than aborting
    /// the whole index.
    ///
    /// "Which title is current" is a real question: the ledger's own
    /// file naming (`<project>__<scenario>__<digest>`) means a RETITLED
    /// scenario lands as a SECOND record beside its predecessor rather
    /// than replacing it, and a `LiveDb`-class rung retains historical
    /// versions outright (s21 P3). Determinism is load-bearing: the title
    /// reaches `Trajectory::task`, and the write-time idempotence skip
    /// only fires when a second pass derives byte-identical text. So the
    /// generations fold through `canon_store::fold_latest_by_key` — the
    /// `(at, schema, digest)` order every other multi-version reader
    /// uses (`s38-evidence-bearing-memory`): a ledger `at` is byte-stable
    /// rather than wall-clock, so ties are routine and `schema` (the
    /// per-kind format generation) then `digest` break them on the
    /// record's OWN data, making the resolved title a pure function of
    /// the input SET (ReviewCore).
    ///
    /// The tombstone takes part in that fold rather than being filtered
    /// first, so the gate's rule holds here too (`canon_gate::context`'s
    /// `without_removed`): a deleted scenario's latest generation evicts
    /// every earlier title, and a re-added scenario's later live
    /// generation supersedes the tombstone and names it again.
    pub(crate) fn from_records(records: &[RawRecord]) -> Self {
        let latest = canon_store::fold_latest_by_key(
            records.iter().filter_map(ScenarioGeneration::of),
            |generation| (generation.scenario_id, generation.project_id),
            |generation| generation.at,
            |generation| generation.schema,
            |generation| generation.digest.as_str(),
        );
        let mut index = Self::default();
        for ((scenario_id, project_id), generation) in latest {
            if let Some(title) = generation.title {
                index
                    .titles
                    .entry(scenario_id.to_string())
                    .or_default()
                    .insert(project_id.to_string(), title);
            }
        }
        index
    }

    /// The title `join_key` names, or `None` — which is the ONLY
    /// outcome for an id this index never saw, or an id two
    /// projects both define that `project_id` does not disambiguate.
    ///
    /// `None` is not a degraded rendering, it is the s38 rendering:
    /// [`RegimeEvidence::trajectory_text`](super::regime_evidence::RegimeEvidence::trajectory_text) then emits its pre-s39 `task`
    /// byte for byte, so this whole join is purely additive.
    pub(crate) fn title_for(
        &self,
        join_key: &ArtifactJoinKey,
        project_id: Option<&str>,
    ) -> Option<&str> {
        let ArtifactJoinKey::Scenario(scenario_id) = join_key;
        let by_project = self.titles.get(scenario_id.as_str())?;
        let title = match project_id {
            Some(project) => by_project.get(project)?,
            // Exactly one project defines this scenario id, so naming it
            // is unambiguous even though the event never said which
            // project it belongs to. Two or more and there is no honest
            // answer: pick nothing rather than another project's
            // sentence.
            None if by_project.len() == 1 => by_project.values().next()?,
            None => return None,
        };
        Some(title.as_str())
    }
}

/// One trimmed, non-blank string field off a bare `RawRecord`'s JSON —
/// the shape [`ScenarioGeneration::of`] needs for all three of its
/// fields, where a present-but-blank value must read exactly like an
/// absent one.
fn raw_field<'a>(record: &'a RawRecord, field: &str) -> Option<&'a str> {
    record
        .0
        .get(field)?
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// A bare `RawRecord`'s `at`, or `DateTime::<Utc>::MIN_UTC` when it is
/// absent or not RFC-3339 — the first rung of the `(at, schema,
/// digest)` triple [`ScenarioTitleIndex::from_records`] folds by.
///
/// `canon_store::tier::raw_record_at` is the shared accessor for this
/// field, but it `expect`s the parse to succeed ("already passed
/// validate_envelope_shape") and therefore PANICS on a record that
/// reached this index without that guarantee — a hand-edited ledger
/// file is enough. The scenario-title join must degrade, never abort a
/// `canon ingest-records` run, so it takes the same posture
/// `canon_store::tier::raw_record_schema` already takes for ITS field:
/// a malformed value falls back to a floor that sorts strictly below
/// every well-formed record, so it can never out-rank one.
fn raw_record_at_or_min(record: &RawRecord) -> DateTime<Utc> {
    record
        .0
        .get("at")
        .and_then(|value| value.as_str())
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map_or(DateTime::<Utc>::MIN_UTC, |at| at.with_timezone(&Utc))
}

/// Collapses whitespace runs to single spaces, trims, and caps at
/// [`SCENARIO_TITLE_MAX_CHARS`] CHARS (never bytes — canon's corpora
/// carry Korean prose and a byte cut would split a codepoint), marking a
/// cut with a trailing `…`.
///
/// Deliberately a canon-cli-local twin of
/// `canon_ingest::artifact_adapter`'s private `compact_evidence_text`
/// rather than a new public export from that crate: the two caps answer
/// different questions (a strategy TITLE versus its CONTENT, see
/// [`SCENARIO_TITLE_MAX_CHARS`]), and widening `canon-ingest`'s API to
/// share fifteen lines would couple them into moving together. The twin
/// tracks its original in shape too: it appends only THROUGH the budget
/// instead of normalizing the whole field first, so an artifact-supplied
/// title of unbounded size costs no copy of its discarded tail
/// (ReviewCore).
fn compact_scenario_title(raw: &str) -> String {
    // At most `SCENARIO_TITLE_MAX_CHARS` chars (4 bytes each at worst)
    // plus the 3-byte cut marker can ever land here, so the reserve is
    // an upper bound and no growth reallocation happens.
    let mut out = String::with_capacity(raw.len().min(SCENARIO_TITLE_MAX_CHARS * 4 + 4));
    let mut taken = 0usize;
    let mut cut = false;
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            if taken == SCENARIO_TITLE_MAX_CHARS {
                cut = true;
                break;
            }
            out.push(' ');
            taken += 1;
        }
        for c in word.chars() {
            if taken == SCENARIO_TITLE_MAX_CHARS {
                cut = true;
                break;
            }
            out.push(c);
            taken += 1;
        }
        if cut {
            break;
        }
    }
    if cut {
        // A separator pushed just before the budget ran out is the one
        // way `out` can end in whitespace; `…` must never follow it.
        let trimmed = out.trim_end().len();
        out.truncate(trimmed);
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_ingest::identity::event_project_id;
    use crate::artifact_ingest::regime_evidence::AntecedentIndex;
    use crate::artifact_ingest::regime_evidence::DerivedVerdict;
    use crate::artifact_ingest::regime_evidence::group_by_regime;
    use crate::artifact_ingest::tests::derived_from;
    use crate::artifact_ingest::tests::finding;
    use crate::artifact_ingest::tests::regime;
    use crate::artifact_ingest::tests::scenario_key;
    use canon_ingest::artifact_adapter::ArtifactEvent;
    use canon_ingest::artifact_adapter::ArtifactEventKind as Kind;
    use canon_model::ids::RegimeKey;

    // ── s39 `joined-evidence-grounding`: the scenario-title join ──

    /// One `Scenario` ledger record shaped exactly like the ones in this
    /// repo's `.canon/ledger/kind=scenario` — a bare `RawRecord`, which
    /// is what the tier read hands over.
    fn scenario_record(project_id: &str, scenario_id: &str, title: &str, at: &str) -> RawRecord {
        RawRecord(serde_json::json!({
            "actor": {"agent_id": "canon-inventory-sync"},
            "at": at,
            "kind": "scenario",
            "project_id": project_id,
            "scenario_id": scenario_id,
            "schema": 1,
            "title": title,
        }))
    }

    /// The one real record this repo's own corpus carries for
    /// `platformer.moving.01`, verbatim.
    fn moving_platform_index() -> ScenarioTitleIndex {
        ScenarioTitleIndex::from_records(&[scenario_record(
            "platformer",
            "platformer.moving.01",
            "A moving platform carries the standing player",
            "2026-07-14T19:27:35.016340Z",
        )])
    }

    /// [`derived_from`] plus [`run`]'s own title resolution — the SAME
    /// [`ScenarioTitleIndex::title_for`] + [`event_project_id`] pair over
    /// a real [`ArtifactEvent`], so these tests exercise the shipped join
    /// rather than a hand-set field. `project_id` is written into
    /// `detail` exactly as the emitting adapters write it; omitting it is
    /// the shape that drives `title_for`'s single-project fallback. The
    /// antecedent index is empty here on purpose: this is the `task` half
    /// of s39, and the `context` half has its own tests above.
    fn derived_joined(
        titles: &ScenarioTitleIndex,
        adapter_id: &'static str,
        regime: &RegimeKey,
        join_key: ArtifactJoinKey,
        project_id: Option<&str>,
        kind: Kind,
        at: &str,
    ) -> DerivedVerdict {
        let mut detail = finding("reveal reads the client cart");
        if let Some(project) = project_id {
            detail["project_id"] = serde_json::Value::String(project.to_string());
        }
        let event = ArtifactEvent {
            adapter_id,
            join_key,
            kind,
            authoring_role: Some(canon_model::ids::RoleId::parse("dev").unwrap()),
            area: Some("platformer".to_string()),
            trust_level: None,
            at: at.parse().unwrap(),
            detail,
        };
        DerivedVerdict {
            scenario_title: titles
                .title_for(&event.join_key, event_project_id(&event))
                .map(str::to_string),
            ..derived_from(&AntecedentIndex::new(), regime, &event)
        }
    }

    /// The `task` half of the text a group of exactly these verdicts
    /// renders.
    fn rendered_task(key: &RegimeKey, verdicts: Vec<DerivedVerdict>) -> String {
        group_by_regime(verdicts)
            .get(key)
            .expect("the group is keyed by the regime it was built with")
            .trajectory_text(key)
            .0
    }

    #[test]
    fn a_scenario_keyed_trajectory_names_its_joined_title() {
        // The exact shape s39 exists for: `records::Review` carries no
        // prose field at all, so pre-s39 a review-derived strategy was
        // titled by the scenario id and its kind label — nothing about
        // what was attested. The joined `Scenario.title` is the sentence
        // that fixes it, and the id stays FIRST because it is the join
        // key a reader follows back to the artifact.
        let key = regime("platformer", "41fdd8c5");
        let task = rendered_task(
            &key,
            vec![derived_joined(
                &moving_platform_index(),
                "review",
                &key,
                scenario_key("platformer.moving.01"),
                Some("platformer"),
                Kind::NonVerdict,
                "2026-07-14T21:38:36Z",
            )],
        );
        assert_eq!(
            task,
            "platformer.moving.01: review attestation — A moving platform carries the standing player"
        );
    }

    #[test]
    fn an_unknown_scenario_id_renders_the_s38_task_byte_for_byte() {
        let key = regime("platformer", "41fdd8c5");
        let joined = derived_joined(
            &moving_platform_index(),
            "review",
            &key,
            scenario_key("platformer.hud.02"),
            Some("platformer"),
            Kind::NonVerdict,
            "2026-07-14T21:38:36Z",
        );
        assert_eq!(
            joined.scenario_title, None,
            "an id the index never saw joins nothing"
        );
        assert_eq!(
            rendered_task(&key, vec![joined]),
            "platformer.hud.02: review attestation"
        );
    }

    #[test]
    fn an_empty_index_leaves_every_task_byte_identical_to_s38() {
        // The degrade path: a missing/unreadable `canon.yaml`, an
        // unrouted `scenario` kind, and an unreachable routed rung all
        // resolve to `ScenarioTitleIndex::default()` and a NORMAL run —
        // this join can only ever fail to ENRICH.
        let key = regime("platformer", "41fdd8c5");
        let empty = ScenarioTitleIndex::default();
        let joined = derived_joined(
            &empty,
            "review",
            &key,
            scenario_key("platformer.moving.01"),
            Some("platformer"),
            Kind::NonVerdict,
            "2026-07-14T21:38:36Z",
        );
        assert_eq!(joined.scenario_title, None);
        assert_eq!(
            rendered_task(&key, vec![joined]),
            "platformer.moving.01: review attestation"
        );
        assert_eq!(
            empty.title_for(&scenario_key("platformer.moving.01"), None),
            None,
            "and no project-less fallback invents one either"
        );
    }

    #[test]
    fn a_blank_or_missing_title_contributes_no_entry() {
        // A partially-formed record is not evidence: enriching a strategy
        // title with an empty sentence (`<id>: <label> — `) is strictly
        // worse than leaving the s38 text alone.
        let index = ScenarioTitleIndex::from_records(&[
            scenario_record(
                "platformer",
                "platformer.moving.01",
                "   \n\t ",
                "2026-07-14T19:27:35Z",
            ),
            RawRecord(
                serde_json::json!({"at": "2026-07-14T19:27:35Z", "kind": "scenario", "project_id": "platformer", "scenario_id": "platformer.moving.02"}),
            ),
            RawRecord(
                serde_json::json!({"at": "2026-07-14T19:27:35Z", "kind": "scenario", "scenario_id": "platformer.moving.03", "title": "No project_id at all"}),
            ),
        ]);
        assert!(
            index.titles.is_empty(),
            "a blank title, an absent title, and an absent project_id each contribute nothing: {index:?}"
        );
    }

    #[test]
    fn a_malformed_at_never_panics_and_never_outranks_a_well_formed_record() {
        // `canon_store::tier::raw_record_at` would PANIC on this record.
        // A hand-edited ledger file must cost a title lookup at most, so
        // the join reads `at` leniently and floors a malformed one.
        let mut broken = scenario_record(
            "platformer",
            "platformer.moving.01",
            "Indexed from a record with a broken timestamp",
            "2026-07-01T09:00:00Z",
        );
        broken.0["at"] = serde_json::Value::String("not-a-timestamp".to_string());
        let good = scenario_record(
            "platformer",
            "platformer.moving.01",
            "A moving platform carries the standing player",
            "2026-07-14T19:27:35Z",
        );

        let broken_only = ScenarioTitleIndex::from_records(&[broken.clone()]);
        assert_eq!(
            broken_only.title_for(&scenario_key("platformer.moving.01"), Some("platformer")),
            Some("Indexed from a record with a broken timestamp"),
            "a broken `at` is not a broken title — the record still indexes"
        );
        let both = ScenarioTitleIndex::from_records(&[broken, good]);
        assert_eq!(
            both.title_for(&scenario_key("platformer.moving.01"), Some("platformer")),
            Some("A moving platform carries the standing player"),
            "the floored timestamp sorts below every real one, so it can never win the slot"
        );
    }

    #[test]
    fn a_retitled_scenario_indexes_its_newest_title_regardless_of_read_order() {
        // The ledger names files `<project>__<scenario>__<digest>`, so a
        // RETITLED scenario lands beside its predecessor rather than
        // replacing it, and a `LiveDb`-class rung retains history
        // outright (s21 P3). Whichever order the tier yields them in, the
        // index must resolve the same current title — otherwise two
        // passes over an unchanged corpus could derive different `task`
        // strings and defeat the duplicate skip.
        let old = scenario_record(
            "platformer",
            "platformer.moving.01",
            "An older sentence",
            "2026-07-01T09:00:00Z",
        );
        let new = scenario_record(
            "platformer",
            "platformer.moving.01",
            "A moving platform carries the standing player",
            "2026-07-14T19:27:35Z",
        );
        let forward = ScenarioTitleIndex::from_records(&[old.clone(), new.clone()]);
        let reversed = ScenarioTitleIndex::from_records(&[new, old]);
        let key = scenario_key("platformer.moving.01");
        assert_eq!(
            forward.title_for(&key, Some("platformer")),
            Some("A moving platform carries the standing player")
        );
        assert_eq!(
            forward.title_for(&key, Some("platformer")),
            reversed.title_for(&key, Some("platformer"))
        );
    }

    #[test]
    fn a_deleted_scenario_names_nothing_until_it_is_re_added() {
        // `canon inventory sync` appends a `removed: true` generation
        // (a copy of the latest one, title included) once no `.feature`
        // file declares the scenario. The tombstone must win the fold and
        // evict every earlier title in either read order, and a later
        // live generation must supersede it and name the scenario again.
        let title = "A moving platform carries the standing player";
        let live = scenario_record(
            "platformer",
            "platformer.moving.01",
            title,
            "2026-07-14T19:27:35Z",
        );
        let mut tombstone = scenario_record(
            "platformer",
            "platformer.moving.01",
            title,
            "2026-07-20T08:00:00Z",
        );
        tombstone.0["removed"] = serde_json::json!(true);
        let re_added = scenario_record(
            "platformer",
            "platformer.moving.01",
            title,
            "2026-07-25T08:00:00Z",
        );
        let key = scenario_key("platformer.moving.01");

        for records in [
            [live.clone(), tombstone.clone()],
            [tombstone.clone(), live.clone()],
        ] {
            let index = ScenarioTitleIndex::from_records(&records);
            assert_eq!(
                index.title_for(&key, Some("platformer")),
                None,
                "a tombstoned latest generation names nothing"
            );
            assert_eq!(
                index.title_for(&key, None),
                None,
                "and the project-less fallback finds nothing either"
            );
        }
        let regime_key = regime("platformer", "41fdd8c5");
        let removed = ScenarioTitleIndex::from_records(&[live.clone(), tombstone.clone()]);
        let joined = derived_joined(
            &removed,
            "review",
            &regime_key,
            key.clone(),
            Some("platformer"),
            Kind::NonVerdict,
            "2026-07-21T08:00:00Z",
        );
        assert_eq!(
            joined.scenario_title, None,
            "an ingest after the deletion attaches no title"
        );

        for records in [
            [live.clone(), tombstone.clone(), re_added.clone()],
            [re_added, tombstone.clone(), live.clone()],
        ] {
            let index = ScenarioTitleIndex::from_records(&records);
            assert_eq!(
                index.title_for(&key, Some("platformer")),
                Some(title),
                "a re-added scenario's live generation supersedes its tombstone"
            );
        }

        // A tombstone in one project neither hides nor ambiguates the
        // same id another project still defines.
        let other = scenario_record(
            "world",
            "platformer.moving.01",
            "A wholly different sentence",
            "2026-07-14T19:27:35Z",
        );
        let index = ScenarioTitleIndex::from_records(&[live, tombstone, other]);
        assert_eq!(index.title_for(&key, Some("platformer")), None);
        assert_eq!(
            index.title_for(&key, None),
            Some("A wholly different sentence")
        );
    }

    #[test]
    fn one_scenario_id_defined_by_two_projects_resolves_only_when_the_event_names_its_project() {
        // `ArtifactJoinKey::Scenario` carries the scenario id ALONE, so a
        // project-less event falls back to the id — honest only while
        // exactly one project defines it. With two, printing either
        // sentence would attribute one project's spec to another
        // project's strategy memory.
        let index = ScenarioTitleIndex::from_records(&[
            scenario_record(
                "platformer",
                "platformer.moving.01",
                "A moving platform carries the standing player",
                "2026-07-14T19:27:35Z",
            ),
            scenario_record(
                "world",
                "platformer.moving.01",
                "A wholly different sentence",
                "2026-07-14T19:27:35Z",
            ),
        ]);
        let key = scenario_key("platformer.moving.01");
        assert_eq!(
            index.title_for(&key, Some("world")),
            Some("A wholly different sentence")
        );
        assert_eq!(
            index.title_for(&key, None),
            None,
            "ambiguous without a project: name nothing rather than the wrong sentence"
        );
        assert_eq!(index.title_for(&key, Some("absent-project")), None);
    }

    #[test]
    fn a_pathological_title_is_capped_before_it_reaches_a_strategy_title() {
        // Several distilled strategies are injected into a dispatched
        // agent's context at once, so one fat record must not be able to
        // bloat every retrieval that touches its regime. Multi-byte prose
        // (canon's corpora carry Korean) also proves the cap counts CHARS
        // — a byte cut would split a codepoint and panic in `truncate`.
        let fat = "가".repeat(SCENARIO_TITLE_MAX_CHARS + 40);
        let index = ScenarioTitleIndex::from_records(&[scenario_record(
            "platformer",
            "platformer.moving.01",
            &fat,
            "2026-07-14T19:27:35Z",
        )]);
        let key = regime("platformer", "41fdd8c5");
        let title = index
            .title_for(&scenario_key("platformer.moving.01"), Some("platformer"))
            .expect("a long title is capped, never dropped");
        assert_eq!(
            title.chars().count(),
            SCENARIO_TITLE_MAX_CHARS + 1,
            "the cap plus its one-char cut marker"
        );
        assert!(title.ends_with('…'), "a cut is marked, never silent");

        let joined = derived_joined(
            &index,
            "review",
            &key,
            scenario_key("platformer.moving.01"),
            Some("platformer"),
            Kind::NonVerdict,
            "2026-07-14T21:38:36Z",
        );
        let task = rendered_task(&key, vec![joined]);
        assert!(
            task.chars().count()
                <= "platformer.moving.01: review attestation — "
                    .chars()
                    .count()
                    + SCENARIO_TITLE_MAX_CHARS
                    + 1,
            "the cap bounds the RENDERED task, not just the index: {task}"
        );
    }

    #[test]
    fn a_joined_title_is_byte_identical_across_two_passes_over_the_same_events() {
        // s38's idempotence guarantee has to survive this join too:
        // `trajectory_content_digest` folds the rendered text, so a title
        // that wobbled between passes would supersede its own row on
        // every ingest instead of skipping as a duplicate.
        let key = regime("platformer", "41fdd8c5");
        let titles = moving_platform_index();
        let pass = || {
            vec![
                derived_joined(
                    &titles,
                    "review",
                    &key,
                    scenario_key("platformer.moving.01"),
                    Some("platformer"),
                    Kind::NonVerdict,
                    "2026-07-14T21:38:36Z",
                ),
                // No `project_id` in `detail`: resolves through the
                // single-project fallback to the SAME title, so the
                // rendered title never depends on absorb order.
                derived_joined(
                    &titles,
                    "ledger",
                    &key,
                    scenario_key("platformer.moving.01"),
                    None,
                    Kind::CodeReviewFinding,
                    "2026-07-14T22:00:00Z",
                ),
            ]
        };
        assert_eq!(rendered_task(&key, pass()), rendered_task(&key, pass()));
        assert_eq!(
            rendered_task(&key, pass()),
            "platformer.moving.01: review attestation, code-review finding — A moving platform carries the standing player"
        );
    }

    #[test]
    fn equal_at_scenario_titles_resolve_by_schema_then_digest_never_by_read_order() {
        // A ledger `at` is byte-stable, so a canon parser change emits a
        // fresh record whose `at` is IDENTICAL to the stale one it
        // supersedes. `at` alone then leaves the slot to whichever row
        // the tier returned first — and a live database read does not
        // order equal-`at` rows at all.
        let at = "2026-07-14T19:27:35Z";
        let mut old_gen = scenario_record(
            "platformer",
            "platformer.moving.01",
            "An older sentence",
            at,
        );
        old_gen.0["schema"] = serde_json::json!(1);
        let mut new_gen = scenario_record(
            "platformer",
            "platformer.moving.01",
            "A moving platform carries the standing player",
            at,
        );
        new_gen.0["schema"] = serde_json::json!(2);

        let key = scenario_key("platformer.moving.01");
        let forward = ScenarioTitleIndex::from_records(&[old_gen.clone(), new_gen.clone()]);
        let reversed = ScenarioTitleIndex::from_records(&[new_gen, old_gen]);
        assert_eq!(
            forward.title_for(&key, Some("platformer")),
            Some("A moving platform carries the standing player"),
            "the newer FORMAT GENERATION wins an `at` tie — that is what `schema` is"
        );
        assert_eq!(
            forward.title_for(&key, Some("platformer")),
            reversed.title_for(&key, Some("platformer"))
        );

        // Equal `at` AND equal `schema`: the content digest is the final
        // rung, and it too is the records' own data — never the order
        // they were handed over in.
        let a = scenario_record("platformer", "platformer.moving.01", "Sentence A", at);
        let b = scenario_record("platformer", "platformer.moving.01", "Sentence B", at);
        let ab = ScenarioTitleIndex::from_records(&[a.clone(), b.clone()]);
        let ba = ScenarioTitleIndex::from_records(&[b, a]);
        assert_eq!(
            ab.title_for(&key, Some("platformer")),
            ba.title_for(&key, Some("platformer"))
        );
    }

    #[test]
    fn a_pathological_title_allocates_only_the_capped_prefix() {
        // The 160-char bound applied to the OUTPUT while the peak
        // allocation stayed proportional to the artifact-supplied INPUT.
        // `capacity` is the observable that separates the two, since
        // `String::truncate` never gives memory back.
        let fat = "x".repeat(400_000);
        let title = compact_scenario_title(&fat);
        assert_eq!(
            title.chars().count(),
            SCENARIO_TITLE_MAX_CHARS + 1,
            "the cap plus its one-char cut marker"
        );
        assert!(title.ends_with('…'), "a cut is marked, never silent");
        assert!(
            title.capacity() <= SCENARIO_TITLE_MAX_CHARS * 4 + 8,
            "a joined title must never allocate the discarded tail of a record: {} bytes held for a {}-char title",
            title.capacity(),
            SCENARIO_TITLE_MAX_CHARS
        );
    }
}
