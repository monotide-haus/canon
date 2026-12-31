//! The verdicts and antecedent findings gathered for one regime, and the text they render to.

use super::identity::event_identity;
use canon_ingest::artifact_adapter::ArtifactEvent;
use canon_ingest::verdict::{
    VerdictRow, derive_native_divergence_verdict, derive_native_review_verdict, derive_verdict,
};
use canon_model::ids::RegimeKey;
use canon_model::records::DivergenceStatus;
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

/// One derived verdict PLUS the salient evidence of the event it came
/// from (`s38-evidence-bearing-memory`).
///
/// [`run`](super::run)'s accumulator used to collapse to a bare
/// `(RegimeKey, VerdictRow, DateTime<Utc>)` tuple and drop the event on
/// the floor — so the only material left for the trajectory's
/// `task`/`context` (which become a distilled
/// `canon_learn::StrategyItem`'s TITLE and CONTENT, and from there the
/// guidance `canon retrieve` injects into a dispatched agent) was a
/// description of this driver's own plumbing. A named struct rather
/// than a wider tuple because six positional fields at one call site is
/// how the wrong two get swapped.
pub(crate) struct DerivedVerdict {
    pub(crate) regime_key: RegimeKey,
    pub(crate) row: VerdictRow,
    pub(crate) at: DateTime<Utc>,
    /// The event's [`ArtifactJoinKey::as_str`](canon_ingest::artifact_adapter::ArtifactJoinKey::as_str) — the CONCRETE artifact
    /// id (`platformer.hud.01`) the trajectory names.
    pub(crate) join_key: String,
    /// The joined `Scenario.title` for that id, when this pass's
    /// [`ScenarioTitleIndex`](super::scenario_titles::ScenarioTitleIndex) holds one (s39 `joined-evidence-grounding`)
    /// — resolved in [`run`](super::run)'s accumulation loop, the one place that has
    /// both the index and the event's own `detail` `project_id` in hand.
    /// `None` for a non-scenario join key, an unindexed id, or an
    /// unreadable/unrouted scenario tier, and then the rendered `task`
    /// stays exactly what s38 produced.
    pub(crate) scenario_title: Option<String>,
    pub(crate) kind_label: &'static str,
    pub(crate) evidence_line: String,
    /// The prose of the non-verdict events that preceded this one on
    /// the same join key (s39 `joined-evidence-grounding`), already
    /// `(at, line)`-ordered and deduped by [`antecedents_before`].
    pub(crate) antecedents: Vec<String>,
}

impl DerivedVerdict {
    /// A TOTAL, data-derived order over every field of this struct that
    /// can reach persisted bytes or rendered text — the sort
    /// [`group_by_regime`] applies before any absorption runs
    /// (ReviewCore).
    ///
    /// `at` alone is not enough. A `Records`-source read orders rows by
    /// `at` only (that is all the Pg/SQLite read path asks for), and a
    /// ledger record's `at` is byte-stable rather than wall-clock, so
    /// two records for one regime routinely carry the IDENTICAL
    /// timestamp and can arrive in either order. Everything downstream
    /// is order-sensitive — `rows` is an ORDERED list inside
    /// [`trajectory_content_digest`](super::identity::trajectory_content_digest), and `kind_labels`/`evidence_lines`
    /// render in first-seen order — so arrival order would decide the
    /// persisted bytes, and a repeat ingest of an unchanged record set
    /// would append another trajectory instead of skipping a duplicate.
    ///
    /// Spelled out rung by rung rather than returned as a wide tuple:
    /// the rungs' ORDER is the contract, and a ten-element positional
    /// key is exactly the shape [`DerivedVerdict`]'s own doc comment
    /// says this struct exists to avoid. Every rung is the verdict's own
    /// DATA, never its provenance, so the result is a pure function of
    /// the input SET (the discipline `canon_store::fold_latest_by_key`
    /// states for its own triple). The last rungs are total by
    /// construction: two verdicts equal through `antecedents` render
    /// byte-identically and dedupe into one line anyway.
    fn cmp_stable(&self, other: &Self) -> std::cmp::Ordering {
        self.at
            .cmp(&other.at)
            .then_with(|| self.regime_key.as_str().cmp(other.regime_key.as_str()))
            .then_with(|| self.join_key.cmp(&other.join_key))
            .then_with(|| self.row.role.as_str().cmp(other.row.role.as_str()))
            .then_with(|| self.row.polarity.as_str().cmp(other.row.polarity.as_str()))
            .then_with(|| self.row.becomes.as_str().cmp(other.row.becomes.as_str()))
            .then_with(|| self.kind_label.cmp(other.kind_label))
            .then_with(|| self.scenario_title.cmp(&other.scenario_title))
            .then_with(|| self.evidence_line.cmp(&other.evidence_line))
            .then_with(|| self.antecedents.cmp(&other.antecedents))
    }
}

/// One regime group's accumulated verdicts and evidence — the value
/// side of [`group_by_regime`]'s map (`s38-evidence-bearing-memory`).
pub(crate) struct RegimeEvidence {
    pub(crate) rows: Vec<VerdictRow>,
    /// The newest source-record timestamp in this group (the
    /// trajectory's `recorded_at`).
    pub(crate) latest_at: DateTime<Utc>,
    /// `Some(id)` while every absorbed verdict shared ONE join key —
    /// which is the invariant by construction, since `regime_key`'s
    /// `<hash>` component IS [`regime_hash`](super::identity::regime_hash) of the join key, so one
    /// regime group can only ever hold one key. `None` is the honest
    /// degrade if that ever stops holding: [`Self::trajectory_text`]
    /// then names the regime key rather than picking one member's id
    /// and printing a wrong one.
    join_key: Option<String>,
    /// The joined `Scenario.title` this group's `join_key` names (s39
    /// `joined-evidence-grounding`) — the only field
    /// [`Self::trajectory_text`]'s `task` half gained since s38, and
    /// `None` whenever no title was joined, which renders the s38 text
    /// byte for byte.
    scenario_title: Option<String>,
    /// Deduped [`ArtifactEvent::display_label`]s in first-seen order —
    /// the SAME strings [`ArtifactEvent::evidence_line`] prefixes its
    /// lines with, so a trajectory's title and its content always name
    /// the same things.
    kind_labels: Vec<&'static str>,
    /// Deduped [`ArtifactEvent::evidence_line`]s in first-seen order.
    evidence_lines: Vec<String>,
    /// The antecedent findings this regime's verdicts absorbed (s39
    /// `joined-evidence-grounding`) — deduped, in the `(at, line)` order
    /// [`antecedents_before`] hands them over, and capped by
    /// [`MAX_ANTECEDENT_LINES`]/[`MAX_ANTECEDENT_CHARS`].
    antecedent_lines: Vec<String>,
    /// The DISTINCT eligible antecedents those caps turned away, in
    /// first-seen order. Rendered as one short marker line (its
    /// `.len()`) rather than vanishing: this module reports every
    /// degrade it performs (module doc's "documented seam"), and a
    /// strategy quoting three of five findings without saying so reads
    /// as though there were only three.
    ///
    /// The rejected LINES are kept, not just a count (ReviewCore). A
    /// regime holding several verdicts absorbs the same indexed
    /// findings once per verdict; the kept ones dedupe against
    /// `antecedent_lines`, so without the same memory for rejections a
    /// counter re-counted the identical drop on every later verdict and
    /// the marker read "+4", then "+6", for two distinct omissions.
    antecedents_omitted: Vec<String>,
}

impl Default for RegimeEvidence {
    /// `latest_at` seeds `DateTime::<Utc>::MIN_UTC` so the first
    /// absorbed verdict always wins the running max — no `Option`
    /// dance, and no unreachable `unwrap` at the one place the
    /// timestamp is read. (`chrono` implements no `Default` for
    /// `DateTime<Utc>`, hence the hand-written impl.)
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            latest_at: DateTime::<Utc>::MIN_UTC,
            join_key: None,
            scenario_title: None,
            kind_labels: Vec::new(),
            evidence_lines: Vec::new(),
            antecedent_lines: Vec::new(),
            antecedents_omitted: Vec::new(),
        }
    }
}

impl RegimeEvidence {
    /// Folds one [`DerivedVerdict`] in, keeping the running max
    /// timestamp and both first-seen-ordered dedup lists.
    fn absorb(&mut self, derived: DerivedVerdict) {
        let DerivedVerdict {
            row,
            at,
            join_key,
            scenario_title,
            kind_label,
            evidence_line,
            antecedents,
            ..
        } = derived;
        if self.rows.is_empty() {
            self.join_key = Some(join_key);
        } else {
            // Unreachable by construction (see `join_key`'s doc): a
            // group's `regime_key` hash IS this key's digest. Asserted
            // in debug rather than assumed silently — and in release it
            // degrades to naming the regime key, never a wrong id.
            debug_assert_eq!(
                self.join_key.as_deref(),
                Some(join_key.as_str()),
                "a regime group must hold exactly one join key — regime_hash is content_digest of it"
            );
            if self.join_key.as_deref() != Some(join_key.as_str()) {
                self.join_key = None;
            }
        }
        // s39: every verdict in a group shares one join key, so they
        // resolve the SAME title — except one whose adapter recorded no
        // `project_id` in `detail`, which resolves `None` where its
        // siblings resolve `Some`. First non-`None` wins, so the
        // rendered title never depends on which member happened to be
        // absorbed first.
        if self.scenario_title.is_none() {
            self.scenario_title = scenario_title;
        }
        self.rows.push(row);
        if at > self.latest_at {
            self.latest_at = at;
        }
        push_first_seen(&mut self.kind_labels, kind_label);
        push_first_seen(&mut self.evidence_lines, evidence_line);
        // Strictly AFTER this verdict's own line lands in
        // `evidence_lines` — see `absorb_antecedents`' dedupe contract.
        self.absorb_antecedents(antecedents);
    }

    /// Folds one verdict's antecedent lines into the regime's shared
    /// block (s39 `joined-evidence-grounding`).
    ///
    /// Called from [`Self::absorb`] AFTER that verdict's own
    /// `evidence_line` is in `evidence_lines`, which is what lets the
    /// dedupe consult BOTH lists: a line already rendered as an outcome
    /// must not reappear under the "preceded by" heading, where it would
    /// read as a distinct earlier finding rather than the same sentence
    /// twice.
    ///
    /// The caps live here rather than in [`antecedents_before`] because
    /// what they bound is the RENDERED block, and that block is
    /// per-regime: a regime holding six verdicts would otherwise
    /// accumulate six separately-capped lists. Both bounds are checked
    /// before the push, so the block never transiently exceeds them, and
    /// a rejection is COUNTED rather than dropped.
    fn absorb_antecedents(&mut self, antecedents: Vec<String>) {
        for line in antecedents {
            // All THREE lists: a line already rendered as an outcome,
            // already kept as an antecedent, or already rejected once is
            // the same sentence in every case, and the marker counts
            // DISTINCT omissions.
            if self.evidence_lines.contains(&line)
                || self.antecedent_lines.contains(&line)
                || self.antecedents_omitted.contains(&line)
            {
                continue;
            }
            // Recomputed rather than carried as a running field: at
            // `MAX_ANTECEDENT_LINES` entries this sums at most four
            // short strings, and a cached counter is one more piece of
            // state that can desync from the vector it describes.
            let budget: usize = self
                .antecedent_lines
                .iter()
                .map(|kept| kept.chars().count())
                .sum::<usize>()
                + line.chars().count();
            if self.antecedent_lines.len() >= MAX_ANTECEDENT_LINES || budget > MAX_ANTECEDENT_CHARS
            {
                self.antecedents_omitted.push(line);
                continue;
            }
            self.antecedent_lines.push(line);
        }
    }

    /// This group's `(task, context)` — the trajectory fields
    /// `canon_learn::distill_trajectory` turns into a strategy's TITLE
    /// and CONTENT (`s38-evidence-bearing-memory`):
    ///
    /// - `task` names the concrete artifact plus its deduped kind
    ///   labels (`platformer.hud.01: review promotion`), so a retrieved
    ///   `avoid: …` guardrail says what to avoid on WHAT — followed,
    ///   when s39's [`ScenarioTitleIndex`](super::scenario_titles::ScenarioTitleIndex) joined one, by the
    ///   scenario's own `title` after an em dash
    ///   (`platformer.moving.01: review attestation — A moving platform
    ///   carries the standing player`). The id stays first and stays
    ///   verbatim: it is the join key a reader needs to find the
    ///   artifact, and the sentence after it is what makes the id mean
    ///   something. With no joined title the string is byte-identical
    ///   to s38's, so the enrichment is purely additive.
    /// - `context` is the deduped evidence lines, newline-joined — real
    ///   reviewer/divergence/task prose, never a `detail` blob (see
    ///   [`ArtifactEvent::evidence_line`]) — followed, when s39's
    ///   antecedent join found any, by a `preceded on this artifact by:`
    ///   heading and one bullet-indented line per finding. The heading
    ///   plus the indent are what make a finding tellable from the
    ///   outcome that closed it: both are one line of the same kind of
    ///   prose, and an undifferentiated list reads as N independent
    ///   outcomes rather than one outcome and its antecedents.
    ///
    /// Both are pure functions of the accumulated, first-seen-ordered
    /// input, and `canon_ingest::scanner::scan_dir` hands this driver a
    /// byte-lexically deterministic event order — so two passes over an
    /// unchanged corpus produce byte-identical strings and
    /// [`trajectory_content_digest`](super::identity::trajectory_content_digest)'s duplicate skip still fires.
    pub(crate) fn trajectory_text(&self, regime_key: &RegimeKey) -> (String, String) {
        let subject = self
            .join_key
            .as_deref()
            .unwrap_or_else(|| regime_key.as_str());
        let labelled = if self.kind_labels.is_empty() {
            subject.to_string()
        } else {
            format!("{subject}: {}", self.kind_labels.join(", "))
        };
        // One line, plain text: this lands in a distilled strategy's
        // title, which `canon retrieve` injects into a dispatched
        // agent's context — no markup to render, nothing to parse.
        let task = match &self.scenario_title {
            Some(title) => format!("{labelled} — {title}"),
            None => labelled,
        };
        let mut context = self.evidence_lines.join("\n");
        if !self.antecedent_lines.is_empty() {
            if !context.is_empty() {
                context.push('\n');
            }
            context.push_str("preceded on this artifact by:");
            for line in &self.antecedent_lines {
                context.push_str("\n  - ");
                context.push_str(line);
            }
            if !self.antecedents_omitted.is_empty() {
                context.push_str(&format!(
                    "\n  (+{} more omitted at the antecedent cap)",
                    self.antecedents_omitted.len()
                ));
            }
        }
        (task, context)
    }
}

/// Appends `item` only if absent, preserving FIRST-SEEN order
/// (`s38-evidence-bearing-memory`). A `BTreeSet` would dedupe too, but
/// would re-sort the labels/lines alphabetically — and the order a
/// regime's evidence was observed in is the order that reads as a
/// narrative. Linear `contains` is right at this size: a regime group
/// holds a handful of events, and the allocation a hash set would cost
/// exceeds the scan it saves.
fn push_first_seen<T: PartialEq>(seen: &mut Vec<T>, item: T) {
    if !seen.contains(&item) {
        seen.push(item);
    }
}

/// The most antecedent findings one regime's rendered `context` block
/// carries (s39 `joined-evidence-grounding`).
///
/// Four is sized off the corpus this join exists for: canon's own
/// `.canon/ledger/kind=divergence` records carry at most two `open`
/// findings on a scenario before the `resolved` record that closed
/// them, so four leaves headroom for an artifact that took two review
/// rounds while keeping the block scannable at a glance. The bound
/// matters because `canon retrieve` injects SEVERAL strategies into one
/// dispatched agent's context at once — unbounded, a single
/// heavily-reviewed artifact would crowd out every other strategy
/// retrieved for that role.
const MAX_ANTECEDENT_LINES: usize = 4;

/// The char budget that SAME block gets, enforced independently of
/// [`MAX_ANTECEDENT_LINES`] (s39 `joined-evidence-grounding`).
///
/// A count cap alone does not bound length. `ArtifactEvent::evidence_line`
/// caps each line at 512 chars, so four of them is ~2 KiB — several
/// times a typical trajectory's entire content. 1536 (three full-cap
/// lines) passes the real corpus untouched, whose findings run 157–485
/// chars so four of them fit comfortably, while bounding a pathological
/// record — a pasted stack trace, a diff — to roughly three lines'
/// worth. Dropping is whole-line by construction: half a finding is
/// worse than none, because its locator and its remedy sit at opposite
/// ends of the sentence.
const MAX_ANTECEDENT_CHARS: usize = 1536;

/// One prose-bearing NON-verdict event reduced to exactly what the
/// antecedent join reads (s39 `joined-evidence-grounding`): its
/// timestamp, to decide whether it PRECEDES a given verdict, and its
/// already-rendered [`ArtifactEvent::evidence_line`].
pub(crate) struct AntecedentEvent {
    pub(crate) at: DateTime<Utc>,
    pub(crate) line: String,
}

/// Prose-bearing non-verdict events bucketed by [`join_key_identity`](super::identity::join_key_identity),
/// each bucket totally ordered by `(at, line)` and deduped by line —
/// [`index_antecedents`]'s output and [`antecedents_before`]'s input
/// (s39 `joined-evidence-grounding`).
///
/// Keyed by the SOURCE-KIND-TAGGED identity rather than the bare
/// [`ArtifactJoinKey::as_str`](canon_ingest::artifact_adapter::ArtifactJoinKey::as_str). It is the same string
/// [`regime_hash`](super::identity::regime_hash) digests, which makes "shares my join key" and "would
/// have folded onto my regime" one question instead of two that can
/// disagree. `BTreeMap` (not a hash map) because a bucket's contents
/// reach rendered, agent-facing text.
pub(crate) type AntecedentIndex = BTreeMap<String, Vec<AntecedentEvent>>;

/// Indexes the events [`run`](super::run)'s accumulation loop is about to DROP but
/// which still carry real evidence (s39 `joined-evidence-grounding`) —
/// extracted from `run` for the same reason [`group_by_regime`] was:
/// the join it drives is then unit-testable without a live store.
///
/// Two filters, both required:
///
/// - **No verdict.** An event that derives one becomes a trajectory
///   line in its own right; indexing it too would print it twice, once
///   as the outcome and once as its own antecedent.
/// - **Real prose**, via [`ArtifactEvent::has_salient_prose`]. s38's
///   `evidence_line` degrades to the bare `display_label` when a record
///   carries no narrative, and to a `status <token>` marker one step
///   before that; neither is evidence, both are canon's own vocabulary,
///   and padding every retrieved strategy with it is the exact
///   regression `s38-evidence-bearing-memory` removed. The predicate
///   lives beside `salient_prose` in `canon-ingest` so this filter
///   cannot drift from the field-priority list it depends on — and so
///   it is not approximated by `evidence_line() != display_label()`,
///   which silently passes the status-token line.
///
/// Each bucket is then sorted by `(at, line)` — a TOTAL, data-derived
/// order, never the adapter scan order — and deduped by line text
/// keeping the EARLIEST occurrence. Earliest is not a coin flip: it is
/// the only choice that keeps [`antecedents_before`]'s cutoff honest,
/// since if the earliest copy of a line is too late to attach, every
/// copy is.
pub(crate) fn index_antecedents(events: &[ArtifactEvent]) -> AntecedentIndex {
    let mut index = AntecedentIndex::new();
    for event in events {
        if derive_verdict_for_event(event).is_some() || !event.has_salient_prose() {
            continue;
        }
        index
            .entry(event_identity(event))
            .or_default()
            .push(AntecedentEvent {
                at: event.at,
                line: event.evidence_line(),
            });
    }
    for bucket in index.values_mut() {
        bucket.sort_by(|a, b| (a.at, &a.line).cmp(&(b.at, &b.line)));
        let mut deduped: Vec<AntecedentEvent> = Vec::with_capacity(bucket.len());
        for candidate in std::mem::take(bucket) {
            if !deduped.iter().any(|kept| kept.line == candidate.line) {
                deduped.push(candidate);
            }
        }
        *bucket = deduped;
    }
    index
}

/// The antecedents one verdict-bearing event absorbs (s39
/// `joined-evidence-grounding`): the indexed events on its OWN join key
/// whose timestamp is at or before its own.
///
/// The cutoff is what makes this a JOIN rather than a bag. A finding
/// filed AFTER a resolution is a different, still-open problem that the
/// resolution demonstrably did not fix, so attaching it would distill a
/// claim the corpus does not support. Ties are inclusive on purpose: an
/// artifact whose finding and remediation were recorded in one batch
/// carries one timestamp for both, and excluding equality there would
/// lose exactly the pairing this join exists for.
///
/// The bucket is already `(at, line)`-ordered ascending, so the eligible
/// set is a prefix and a `take_while` suffices — no re-sort, and no
/// allocation at all for a key that has no antecedents.
pub(crate) fn antecedents_before(
    index: &AntecedentIndex,
    identity: &str,
    at: DateTime<Utc>,
) -> Vec<String> {
    let Some(bucket) = index.get(identity) else {
        return Vec::new();
    };
    bucket
        .iter()
        .take_while(|antecedent| antecedent.at <= at)
        .map(|antecedent| antecedent.line.clone())
        .collect()
}

/// Groups every derived verdict onto its `regime_key`
/// (`s38-evidence-bearing-memory`) — extracted from [`run`](super::run) so the
/// evidence accumulation this drives is unit-testable without a live
/// store. `BTreeMap` (not a hash map) keeps the persist loop's regime
/// order deterministic, as it was before.
///
/// The input is sorted by [`DerivedVerdict::cmp_stable`] FIRST — the one
/// choke point every verdict passes through on its way to
/// [`RegimeEvidence::absorb`], which is why the guarantee lives here
/// rather than at each call site (ReviewCore). Absorption preserves
/// arrival order for the ordered `rows` list and both first-seen dedup
/// lists, and all three reach persisted bytes; a records-source read
/// orders only by `at`, so without this the bytes would depend on how
/// a database happened to return two same-`at` rows.
pub(crate) fn group_by_regime(
    mut derived: Vec<DerivedVerdict>,
) -> BTreeMap<RegimeKey, RegimeEvidence> {
    derived.sort_by(DerivedVerdict::cmp_stable);
    let mut by_regime: BTreeMap<RegimeKey, RegimeEvidence> = BTreeMap::new();
    for verdict in derived {
        // `entry` needs an owned key while `absorb` consumes the rest
        // of the struct, so the key is cloned once per verdict — a
        // short `String`, and the alternative is a five-positional-
        // argument `absorb` whose call site invites exactly the
        // parameter mix-up `DerivedVerdict` exists to remove.
        by_regime
            .entry(verdict.regime_key.clone())
            .or_default()
            .absorb(verdict);
    }
    by_regime
}

/// Derives one `VerdictRow` from an `ArtifactEvent` — dispatching to
/// the S15 P4 native helpers
/// ([`derive_native_review_verdict`]/[`derive_native_divergence_verdict`],
/// design D7) for an event emitted by the native `review`/
/// `divergence-native` records-source adapters, identified by the
/// ADAPTER-CONTROLLED `event.adapter_id` (`"review"` |
/// `"divergence-native"`); every other event (`ledger`, `divergence`)
/// still goes through the frozen [`derive_verdict`]
/// table, UNCHANGED.
///
/// Dispatch is gated on `adapter_id`, NEVER on `detail["native_kind"]`
/// alone (ReviewP4): the S4 ledger/divergence raw-path adapters copy
/// raw artifact JSON verbatim into `detail`, so a raw record that
/// happens to carry a stray `native_kind` field must NOT hijack the
/// native branch and silently drop the verdict the frozen S4 table
/// would have scored. `adapter_id` is a `&'static str` each adapter
/// sets on its own events (never copied from source content), so it
/// cannot be spoofed by artifact data. The `divergence-native` arm
/// still reads the record's own `detail["status"]` (an
/// adapter-emitted payload, not a routing key) to recover the typed
/// `DivergenceStatus`.
///
/// The role is ALWAYS `event.authoring_role` (`envelope.actor.role`)
/// for a native event — never `derive_verdict`'s hard-coded
/// constants (spec `native-record-flywheel` Requirement 2). An event
/// with no derivable `authoring_role`, or a `divergence-native` event
/// whose `detail["status"]` fails to round-trip through
/// `DivergenceStatus` (a caller-contract violation, never expected
/// from `crate::artifact_ingest`'s own adapters), yields `None` —
/// skipped, never a fabricated role or status.
pub(crate) fn derive_verdict_for_event(event: &ArtifactEvent) -> Option<VerdictRow> {
    match event.adapter_id {
        "review" => event
            .authoring_role
            .as_ref()
            .map(derive_native_review_verdict),
        "divergence-native" => {
            let role = event.authoring_role.as_ref()?;
            let status = event
                .detail
                .get("status")
                .and_then(|v| serde_json::from_value::<DivergenceStatus>(v.clone()).ok())?;
            derive_native_divergence_verdict(&status, role)
        }
        _ => derive_verdict(event.kind, event.authoring_role.as_ref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_ingest::identity::regime_hash;
    use crate::artifact_ingest::identity::trajectory_content_digest;
    use crate::artifact_ingest::tests::APP_FINDING;
    use crate::artifact_ingest::tests::RESOLUTION;
    use crate::artifact_ingest::tests::derived_from;
    use crate::artifact_ingest::tests::finding;
    use crate::artifact_ingest::tests::native_divergence;
    use crate::artifact_ingest::tests::regime;
    use crate::artifact_ingest::tests::verdict_row;
    use canon_ingest::artifact_adapter::ArtifactEventKind as Kind;
    use canon_ingest::artifact_adapter::ArtifactJoinKey;

    #[test]
    fn a_spoofed_native_kind_in_s4_detail_does_not_hijack_the_s4_verdict_path() {
        // ReviewP4 regression: the S4 raw-path adapters copy raw
        // artifact JSON verbatim into `detail`, so a raw record could
        // carry a stray `native_kind` field. Dispatch is gated on the
        // adapter-controlled `adapter_id`, NOT the detail tag — so this
        // S4 (`ledger`) event still derives its normal S4 verdict and is
        // never silently dropped into the native (`None`-role) branch.
        let event = ArtifactEvent {
            adapter_id: "ledger",
            join_key: ArtifactJoinKey::Scenario(
                canon_model::ids::ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            ),
            kind: canon_ingest::artifact_adapter::ArtifactEventKind::CodeReviewFinding,
            authoring_role: None,
            area: Some("world".to_string()),
            trust_level: None,
            at: Utc::now(),
            detail: serde_json::json!({"native_kind": "review"}),
        };
        let via_dispatch = derive_verdict_for_event(&event);
        assert_eq!(
            via_dispatch,
            derive_verdict(
                canon_ingest::artifact_adapter::ArtifactEventKind::CodeReviewFinding,
                None
            ),
            "a spoofed `native_kind` in S4 `detail` must NOT hijack dispatch — the frozen S4 table still applies"
        );
        assert!(
            via_dispatch.is_some(),
            "the CodeReviewFinding verdict is derived, never silently skipped by the native branch"
        );
    }

    #[test]
    fn a_native_review_event_routes_by_adapter_id_even_with_nonverdict_kind() {
        // The native adapters set `kind = NonVerdict` (derive_verdict
        // would return `None`), so routing MUST come from `adapter_id`,
        // not `kind`/`detail`: a `review`-adapter event still derives a
        // native verdict whose role is the record's own actor.role.
        let role = canon_model::ids::RoleId::parse("content").unwrap();
        let event = ArtifactEvent {
            adapter_id: "review",
            join_key: ArtifactJoinKey::Scenario(
                canon_model::ids::ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            ),
            kind: canon_ingest::artifact_adapter::ArtifactEventKind::NonVerdict,
            authoring_role: Some(role.clone()),
            area: Some("world".to_string()),
            trust_level: None,
            at: Utc::now(),
            detail: serde_json::json!({"native_kind": "review"}),
        };
        let row = derive_verdict_for_event(&event)
            .expect("a native review event derives a verdict via adapter_id routing");
        assert_eq!(
            row,
            derive_native_review_verdict(&role),
            "role is the record's actor.role, routed by adapter_id despite NonVerdict kind"
        );
    }

    /// One `DerivedVerdict` built the way [`run`] builds it — through a
    /// real `ArtifactEvent`, so these tests exercise the actual
    /// `join_key`/`display_label`/`evidence_line` accessors rather than
    /// hand-written strings.
    fn derived_with(
        adapter_id: &'static str,
        regime: &RegimeKey,
        join_key: &str,
        kind: Kind,
        detail: serde_json::Value,
        at: &str,
    ) -> DerivedVerdict {
        let event = ArtifactEvent {
            adapter_id,
            join_key: ArtifactJoinKey::Scenario(
                canon_model::ids::ScenarioId::parse(join_key.to_string()).unwrap(),
            ),
            kind,
            authoring_role: Some(canon_model::ids::RoleId::parse("dev").unwrap()),
            area: Some("world".to_string()),
            trust_level: None,
            at: at.parse().unwrap(),
            detail,
        };
        DerivedVerdict {
            regime_key: regime.clone(),
            row: verdict_row(
                "dev",
                canon_ingest::verdict::Polarity::Failure,
                canon_ingest::verdict::Becomes::GuardrailCandidate,
            ),
            at: event.at,
            join_key: event.join_key.as_str().to_string(),
            kind_label: event.display_label(),
            evidence_line: event.evidence_line(),
            scenario_title: None,
            antecedents: Vec::new(),
        }
    }

    fn derived(
        regime: &RegimeKey,
        join_key: &str,
        kind: Kind,
        detail: serde_json::Value,
        at: &str,
    ) -> DerivedVerdict {
        derived_with("ledger", regime, join_key, kind, detail, at)
    }

    #[test]
    fn a_regime_groups_every_verdict_and_keeps_the_newest_timestamp() {
        let key = regime("world", "abc123");
        let scenario = "world.firstbuy-hotdeal.14";
        let group = group_by_regime(vec![
            derived(
                &key,
                scenario,
                Kind::CodeReviewFinding,
                finding("reveal reads the client cart"),
                "2026-07-08T20:05:49Z",
            ),
            derived(
                &key,
                scenario,
                Kind::RemediationResolved,
                finding("re-read the grant from the result"),
                "2026-07-09T10:15:00Z",
            ),
        ]);
        let evidence = group
            .get(&key)
            .expect("both verdicts fold onto the one regime");
        assert_eq!(evidence.rows.len(), 2);
        assert_eq!(
            evidence.latest_at,
            "2026-07-09T10:15:00Z".parse::<DateTime<Utc>>().unwrap(),
            "recorded_at is the newest source record"
        );
    }

    #[test]
    fn trajectory_text_names_the_artifact_with_deduped_labels_and_evidence_in_first_seen_order() {
        // The whole point of s38-evidence-bearing-memory: the TITLE
        // names a real scenario and what happened to it, and the CONTENT
        // quotes the reviewer's actual findings — no describing the
        // ingest driver, no `detail` blob, no alphabetical re-sorting of
        // a narrative.
        let key = regime("world", "abc123");
        let scenario = "world.firstbuy-hotdeal.14";
        let group = group_by_regime(vec![
            derived(
                &key,
                scenario,
                Kind::CodeReviewFinding,
                finding("reveal reads the client cart"),
                "2026-07-08T20:05:49Z",
            ),
            // Same kind AND same prose as the first: contributes neither
            // a duplicate label nor a duplicate line.
            derived(
                &key,
                scenario,
                Kind::CodeReviewFinding,
                finding("reveal reads the client cart"),
                "2026-07-08T21:00:00Z",
            ),
            derived(
                &key,
                scenario,
                Kind::RemediationResolved,
                finding("re-read the grant from the result"),
                "2026-07-09T10:15:00Z",
            ),
        ]);
        let (task, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(
            task,
            "world.firstbuy-hotdeal.14: code-review finding, remediation resolved"
        );
        assert_eq!(
            context,
            "code-review finding: reveal reads the client cart\nremediation resolved: re-read the grant from the result"
        );
        assert!(
            !context.contains("canon ingest-records") && !context.contains("VerdictRow"),
            "a strategy's content never describes the ingest driver: {context}"
        );
    }

    #[test]
    fn trajectory_text_is_byte_identical_across_two_passes_over_the_same_events() {
        // `trajectory_content_digest`'s duplicate skip only fires if the
        // text a second ingest pass derives matches the first exactly.
        let key = regime("world", "abc123");
        let scenario = "world.firstbuy-hotdeal.14";
        let events = || {
            vec![
                derived(
                    &key,
                    scenario,
                    Kind::CodeReviewFinding,
                    finding("reveal reads the client cart"),
                    "2026-07-08T20:05:49Z",
                ),
                derived(
                    &key,
                    scenario,
                    Kind::ClearAfterFlagged,
                    serde_json::json!({"pin": "9c93d024b"}),
                    "2026-07-09T09:00:00Z",
                ),
            ]
        };
        let first = group_by_regime(events());
        let second = group_by_regime(events());
        assert_eq!(
            first.get(&key).unwrap().trajectory_text(&key),
            second.get(&key).unwrap().trajectory_text(&key)
        );
    }

    #[test]
    fn trajectory_text_degrades_to_the_regime_key_rather_than_printing_a_wrong_artifact_id() {
        // Unreachable by construction (`regime_hash` IS the join key's
        // digest, and `absorb` debug-asserts it), so this exercises the
        // release-build degrade directly: a group that somehow spanned
        // two keys names the regime, never one arbitrary member's id.
        let key = regime("world", "abc123");
        let mut evidence = RegimeEvidence::default();
        evidence.absorb(derived(
            &key,
            "world.firstbuy-hotdeal.14",
            Kind::CodeReviewFinding,
            finding("a finding"),
            "2026-07-08T20:05:49Z",
        ));
        evidence.join_key = None;
        let (task, _) = evidence.trajectory_text(&key);
        assert_eq!(task, format!("{}: code-review finding", key.as_str()));
    }

    #[test]
    fn push_first_seen_dedupes_without_re_sorting() {
        let mut seen = Vec::new();
        for item in [
            "remediation resolved",
            "code-review finding",
            "remediation resolved",
        ] {
            push_first_seen(&mut seen, item);
        }
        assert_eq!(seen, vec!["remediation resolved", "code-review finding"]);
    }

    #[test]
    fn a_native_verdict_regime_titles_itself_by_the_record_never_non_verdict() {
        // The shape `canon retrieve` returns for a repo configured
        // `artifacts.native_records: true` (this one): the native
        // adapters set `kind = NonVerdict` — their verdicts come from the
        // native derivation path — so labelling off `kind` alone would
        // title every strategy here "non-verdict".
        let key = regime("platformer", "41fdd8c5");
        let native = |status: &str, prose: &str, at: &str| {
            let detail =
                serde_json::json!({"native_kind": "divergence", "status": status, "detail": prose});
            derived_with(
                "divergence-native",
                &key,
                "platformer.session.04",
                Kind::NonVerdict,
                detail,
                at,
            )
        };
        let group = group_by_regime(vec![
            native(
                "still_divergent",
                "SHIP-BLOCKER App.tsx:45 calls sim.setPaused inside a React updater",
                "2026-07-14T20:50:34Z",
            ),
            native(
                "resolved",
                "Fixed and re-verified at 505a668e",
                "2026-07-14T21:38:36Z",
            ),
        ]);
        let (task, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(
            task,
            "platformer.session.04: still-divergent divergence, resolved divergence"
        );
        assert!(
            !task.contains("non-verdict"),
            "a record that DID score must not be titled non-verdict: {task}"
        );
        assert_eq!(
            context,
            "still-divergent divergence: SHIP-BLOCKER App.tsx:45 calls sim.setPaused inside a React updater\nresolved divergence: Fixed and re-verified at 505a668e"
        );
    }

    const SIM_FINDING: &str = "SHIP-BLOCKER examples/platformer/src/engine/simulation.ts:151 clears jumpBuffered after consuming it";

    #[test]
    fn a_resolved_divergence_distills_together_with_the_open_findings_it_closed() {
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let events = vec![
            native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T20:50:34Z"),
            native_divergence(scenario, "open", Some(SIM_FINDING), "2026-07-14T20:51:02Z"),
            native_divergence(
                scenario,
                "resolved",
                Some(RESOLUTION),
                "2026-07-14T21:38:36Z",
            ),
        ];
        // s39 changes nothing about verdict derivation: the two findings
        // still score no verdict of their own, exactly as
        // `derive_native_divergence_verdict` maps `Open => None`.
        assert!(
            derive_verdict_for_event(&events[0]).is_none()
                && derive_verdict_for_event(&events[1]).is_none()
        );

        let index = index_antecedents(&events);
        let group = group_by_regime(vec![derived_from(&index, &key, &events[2])]);
        let (_, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(
            context,
            format!(
                "resolved divergence: {RESOLUTION}\npreceded on this artifact by:\n  - open divergence: {APP_FINDING}\n  - open divergence: {SIM_FINDING}"
            ),
            "the outcome AND both findings it closed, the findings visibly marked as antecedents"
        );
    }

    #[test]
    fn a_finding_on_a_different_artifact_is_never_absorbed() {
        // The join key is the whole join. A concurrent finding on a
        // sibling scenario is somebody else's problem, and quoting it
        // here would attribute it to this resolution.
        let key = regime("platformer", "41fdd8c5");
        let events = vec![
            native_divergence(
                "platformer.session.05",
                "open",
                Some(APP_FINDING),
                "2026-07-14T20:50:34Z",
            ),
            native_divergence(
                "platformer.session.04",
                "resolved",
                Some(RESOLUTION),
                "2026-07-14T21:38:36Z",
            ),
        ];
        let index = index_antecedents(&events);
        let group = group_by_regime(vec![derived_from(&index, &key, &events[1])]);
        let (_, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(context, format!("resolved divergence: {RESOLUTION}"));
        assert!(
            !context.contains("preceded"),
            "no heading at all when nothing attached: {context}"
        );
    }

    #[test]
    fn a_finding_filed_after_the_resolution_is_not_absorbed_by_it() {
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let resolution = native_divergence(
            scenario,
            "resolved",
            Some(RESOLUTION),
            "2026-07-14T21:38:36Z",
        );
        let later = native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-15T09:00:00Z");
        let index = index_antecedents(&[resolution.clone(), later]);
        let group = group_by_regime(vec![derived_from(&index, &key, &resolution)]);
        let (_, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(
            context,
            format!("resolved divergence: {RESOLUTION}"),
            "a later finding is a still-open problem this resolution did not fix"
        );

        // The boundary is INCLUSIVE: a finding and its remediation
        // recorded in one batch share a timestamp, and that pairing is
        // exactly what this join exists for.
        let same_instant =
            native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T21:38:36Z");
        let index = index_antecedents(&[resolution.clone(), same_instant]);
        let group = group_by_regime(vec![derived_from(&index, &key, &resolution)]);
        let (_, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert!(
            context.contains(APP_FINDING),
            "an equal timestamp still attaches: {context}"
        );
    }

    #[test]
    fn a_prose_free_non_verdict_event_contributes_no_antecedent() {
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let bare = native_divergence(scenario, "open", None, "2026-07-14T20:50:34Z");
        assert_eq!(
            bare.evidence_line(),
            "open divergence",
            "the label-only shape the prose filter exists for"
        );

        let events = vec![
            bare,
            native_divergence(
                scenario,
                "resolved",
                Some(RESOLUTION),
                "2026-07-14T21:38:36Z",
            ),
        ];
        let index = index_antecedents(&events);
        assert!(
            index.is_empty(),
            "a bare kind label is canon's own vocabulary, not evidence — it is never indexed"
        );
        let group = group_by_regime(vec![derived_from(&index, &key, &events[1])]);
        let (_, context) = group.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(context, format!("resolved divergence: {RESOLUTION}"));
    }

    #[test]
    fn a_finding_repeated_across_records_contributes_one_antecedent_line() {
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let events = vec![
            native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T20:50:34Z"),
            // The same finding re-filed in a later review round.
            native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T21:00:00Z"),
            native_divergence(
                scenario,
                "resolved",
                Some(RESOLUTION),
                "2026-07-14T21:38:36Z",
            ),
        ];
        let index = index_antecedents(&events);
        assert_eq!(
            index[&format!("scenario:{scenario}@-")].len(),
            1,
            "deduped by line text at index time, earliest copy kept"
        );
        let grouped = group_by_regime(vec![derived_from(&index, &key, &events[2])]);
        let evidence = grouped.get(&key).unwrap();
        assert_eq!(evidence.antecedent_lines.len(), 1);
        assert!(
            evidence.antecedents_omitted.is_empty(),
            "a dedupe is not a cap drop and must never be reported as one"
        );
    }

    #[test]
    fn the_antecedent_block_is_capped_by_line_count_and_says_how_many_it_dropped() {
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let mut events: Vec<ArtifactEvent> = (0..7)
            .map(|n| {
                native_divergence(
                    scenario,
                    "open",
                    Some(&format!("SHIP-BLOCKER finding {n}")),
                    &format!("2026-07-14T20:5{n}:00Z"),
                )
            })
            .collect();
        events.push(native_divergence(
            scenario,
            "resolved",
            Some(RESOLUTION),
            "2026-07-14T21:38:36Z",
        ));

        let index = index_antecedents(&events);
        assert_eq!(
            index[&format!("scenario:{scenario}@-")].len(),
            7,
            "all seven are indexed — the cap is an absorb-time bound on the RENDERED block"
        );
        let grouped = group_by_regime(vec![derived_from(&index, &key, events.last().unwrap())]);
        let evidence = grouped.get(&key).unwrap();
        assert_eq!(evidence.antecedent_lines.len(), MAX_ANTECEDENT_LINES);
        assert_eq!(evidence.antecedents_omitted.len(), 3);

        let (_, context) = evidence.trajectory_text(&key);
        assert!(
            context.contains("finding 3") && !context.contains("finding 4"),
            "the four EARLIEST survive, in `(at, line)` order: {context}"
        );
    }

    #[test]
    fn the_antecedent_char_budget_binds_before_the_line_cap_does() {
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        // Each renders as `"open divergence: "` plus s38's own 512-char
        // per-line cap, so three of them (~1590 chars) exceed
        // MAX_ANTECEDENT_CHARS while staying under MAX_ANTECEDENT_LINES.
        let mut events: Vec<ArtifactEvent> = (0..3)
            .map(|n| {
                native_divergence(
                    scenario,
                    "open",
                    Some(&format!("{n}{}", "x".repeat(600))),
                    &format!("2026-07-14T20:5{n}:00Z"),
                )
            })
            .collect();
        events.push(native_divergence(
            scenario,
            "resolved",
            Some(RESOLUTION),
            "2026-07-14T21:38:36Z",
        ));

        let index = index_antecedents(&events);
        let grouped = group_by_regime(vec![derived_from(&index, &key, events.last().unwrap())]);
        let evidence = grouped.get(&key).unwrap();
        assert_eq!(
            evidence.antecedent_lines.len(),
            2,
            "two full-cap lines fit the budget, the third does not"
        );
        assert!(
            evidence.antecedent_lines.len() < MAX_ANTECEDENT_LINES,
            "the CHAR budget bound this block, not the line count"
        );
        assert_eq!(evidence.antecedents_omitted.len(), 1);
        assert!(
            evidence
                .antecedent_lines
                .iter()
                .map(|line| line.chars().count())
                .sum::<usize>()
                <= MAX_ANTECEDENT_CHARS
        );
        assert!(
            evidence
                .antecedent_lines
                .iter()
                .all(|line| line.starts_with("open divergence: ")),
            "dropping is whole-line: the block budget never cuts a finding in half"
        );
    }

    #[test]
    fn trajectory_text_is_byte_identical_across_two_passes_with_antecedents_present() {
        // s38's idempotence guarantee has to survive the s39 join:
        // `trajectory_content_digest` now folds the rendered text, so a
        // trajectory whose text wobbled between passes would be written
        // afresh every pass — an ever-growing corpus of near-identical
        // rows in `.canon/learn`, each distilled beside the others.
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let pass = || {
            // Deliberately handed over in an order that is NOT time
            // order, so a scan-order-dependent render shows up here.
            let events = vec![
                native_divergence(scenario, "open", Some(SIM_FINDING), "2026-07-14T20:51:02Z"),
                native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T20:50:34Z"),
                native_divergence(
                    scenario,
                    "resolved",
                    Some(RESOLUTION),
                    "2026-07-14T21:38:36Z",
                ),
            ];
            let index = index_antecedents(&events);
            let grouped = group_by_regime(vec![derived_from(&index, &key, &events[2])]);
            grouped.get(&key).unwrap().trajectory_text(&key)
        };
        let first = pass();
        assert_eq!(
            first,
            pass(),
            "two passes over the same events must derive byte-identical task/context"
        );

        let (_, context) = first;
        assert!(
            context.contains(APP_FINDING) && context.contains(SIM_FINDING),
            "both antecedents are present: {context}"
        );
        assert!(
            context.find(APP_FINDING) < context.find(SIM_FINDING),
            "antecedents render in `(at, line)` order, never the adapter scan order they arrived in: {context}"
        );
    }

    #[test]
    fn two_same_instant_verdicts_render_identically_whichever_order_they_arrive_in() {
        // A records-source read orders by `at` ALONE, and a ledger `at`
        // is byte-stable rather than wall-clock, so two rows for one
        // regime routinely tie with no database tie-break. Arrival order
        // must reach neither the rendered text nor the ordered verdict
        // list the persisted identity folds.
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let at = "2026-07-14T21:38:36Z";
        let a = native_divergence(scenario, "resolved", Some(RESOLUTION), at);
        let b = native_divergence(scenario, "still_divergent", Some(APP_FINDING), at);
        let empty = AntecedentIndex::new();

        let forward = group_by_regime(vec![
            derived_from(&empty, &key, &a),
            derived_from(&empty, &key, &b),
        ]);
        let reversed = group_by_regime(vec![
            derived_from(&empty, &key, &b),
            derived_from(&empty, &key, &a),
        ]);
        let (task_f, context_f) = forward.get(&key).unwrap().trajectory_text(&key);
        let (task_r, context_r) = reversed.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(
            (&task_f, &context_f),
            (&task_r, &context_r),
            "same-`at` arrival order must never reach the rendered text"
        );
        assert_eq!(
            trajectory_content_digest(&key, &forward.get(&key).unwrap().rows, &task_f, &context_f),
            trajectory_content_digest(&key, &reversed.get(&key).unwrap().rows, &task_r, &context_r),
            "…nor the persisted identity, or a repeat ingest of an UNCHANGED record set writes another trajectory"
        );
    }

    #[test]
    fn one_omitted_finding_is_counted_once_however_many_verdicts_reject_it() {
        // Every verdict in a regime absorbs the SAME indexed findings.
        // The kept lines dedupe against `antecedent_lines`; before this
        // fix the rejected ones did not, so the rendered marker read
        // "+3", then "+6", for three distinct omissions.
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let mut events: Vec<ArtifactEvent> = (0..7)
            .map(|n| {
                native_divergence(
                    scenario,
                    "open",
                    Some(&format!("SHIP-BLOCKER finding {n}")),
                    &format!("2026-07-14T20:5{n}:00Z"),
                )
            })
            .collect();
        events.push(native_divergence(
            scenario,
            "resolved",
            Some(RESOLUTION),
            "2026-07-14T21:38:36Z",
        ));
        events.push(native_divergence(
            scenario,
            "still_divergent",
            Some(APP_FINDING),
            "2026-07-14T21:40:00Z",
        ));

        let index = index_antecedents(&events);
        let grouped = group_by_regime(vec![
            derived_from(&index, &key, &events[7]),
            derived_from(&index, &key, &events[8]),
        ]);
        let evidence = grouped.get(&key).unwrap();
        assert_eq!(
            evidence.antecedent_lines.len(),
            MAX_ANTECEDENT_LINES,
            "the same four survive both absorptions"
        );
        assert_eq!(
            evidence.antecedents_omitted.len(),
            3,
            "seven findings, four kept: three DISTINCT omissions, counted once each"
        );
    }

    #[test]
    fn a_finding_from_another_project_never_attaches_to_this_projects_verdict() {
        // BLOCKER: a `Scenario`'s identity is `(project_id,
        // scenario_id)` and one scenario id genuinely lives in several
        // projects. Keyed on the bare id, project `world`'s open finding
        // attached itself to project `platformer`'s later resolution.
        let key = regime("platformer", "41fdd8c5");
        let scenario = "platformer.session.04";
        let mut theirs =
            native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T20:50:34Z");
        theirs.detail["project_id"] = serde_json::json!("world");
        let mut ours = native_divergence(
            scenario,
            "resolved",
            Some(RESOLUTION),
            "2026-07-14T21:38:36Z",
        );
        ours.detail["project_id"] = serde_json::json!("platformer");

        let index = index_antecedents(&[theirs.clone(), ours.clone()]);
        let grouped = group_by_regime(vec![derived_from(&index, &key, &ours)]);
        let (_, context) = grouped.get(&key).unwrap().trajectory_text(&key);
        assert_eq!(context, format!("resolved divergence: {RESOLUTION}"));
        assert!(
            !context.contains(APP_FINDING),
            "another project's finding must never be quoted as this one's antecedent: {context}"
        );

        // The SAME identity drives the regime hash, so the two projects
        // cannot fold onto one trajectory either.
        assert_ne!(
            regime_hash(&event_identity(&theirs)),
            regime_hash(&event_identity(&ours))
        );

        // …and the join still works WITHIN one project, so this is a
        // correction, not a disabling.
        let mut same_project = theirs.clone();
        same_project.detail["project_id"] = serde_json::json!("platformer");
        let joined = index_antecedents(&[same_project, ours.clone()]);
        let grouped = group_by_regime(vec![derived_from(&joined, &key, &ours)]);
        let (_, context) = grouped.get(&key).unwrap().trajectory_text(&key);
        assert!(
            context.contains(APP_FINDING),
            "a same-project finding still attaches: {context}"
        );
    }
}
