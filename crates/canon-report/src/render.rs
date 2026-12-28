//! Markdown rendering: [`render`] assembles the digest header + six
//! mart panels into one byte-stable markdown document — "generated,
//! never hand-edited" (design D16), a leading `<!-- GENERATED … DO NOT
//! EDIT -->` comment (task 1.3), and the [`crate::digest::DigestHeader`]
//! table (TIMESTAMP-FREE, decision 11 — no `generated_at` field
//! anywhere below). Every panel section is produced by straight,
//! deterministic string formatting over already-sorted mart rows
//! (`crate::marts`'s `ORDER BY` clauses) — no `HashMap`/wall-clock/
//! random-order input anywhere in this module, the byte-stability
//! property `crate::check` relies on.

use std::collections::BTreeSet;

use canon_model::short;

use crate::digest::{self, DigestHeader};
use crate::marts::{MartResult, ReportMarts};

/// The path a rendered report is conventionally written to when a
/// caller (this crate's own `[[bin]]`, or the future `canon-cli`
/// `canon report` arm, part2) does not have a `canon.yaml`-configured
/// override — mirrors `canon-learn`'s own `.canon/`-prefixed default
/// convention (`DEFAULT_LEARN_ROOT`, `DEFAULT_STRATEGIES_ROOT`).
pub const DEFAULT_REPORT_PATH: &str = canon_model::paths::REPORT_FILE;

/// The `## Role memory` panel's prose.
///
/// s42 (`close-the-open-loops`) re-review: the one-liner used to read
/// "Strategies, hit rate, effect per role namespace", which names two
/// quantities the view does not compute. `hit_rate` is the NOT-demoted
/// fraction of a namespace's distilled rows, and there is no effect
/// column at all — `avg_source_trajectories` stands in for one. The
/// view's own comment (`crates/canon-store/sql/views.sql`, panel 3)
/// already said so; the panel a reader actually sees did not, which is
/// the same defect class as the funnel below.
pub const ROLE_MEMORY_PANEL: &str = "Per-`(role, regime_key)` strategy counts (`mart_role_memory`). `hit_rate` is NOT a retrieval hit rate: it is the fraction of that namespace's distilled strategies carrying no `demotion` flag, i.e. exactly `active_count / strategy_count`. `avg_source_trajectories` is the mean number of source trajectories a strategy was distilled from — an explicitly-named stand-in, because canon records no per-strategy reward or effect metric.\n\n";

/// The `## Review burn-down` panel's prose.
///
/// s39 (`joined-evidence-grounding`): the panel is a per-day TREND over
/// raw `Divergence.status` events, and `divergence_open_running_total`
/// is a running `opened - resolved` count of those events — NOT how
/// many divergences are open now. The two differ whenever one
/// `resolved` record closes several findings on a scenario, which is
/// normal: `fold_to_current_state` ranks a scenario's records by
/// `run_seq`, so the latest wins per `(project_id, scenario_id)`. On
/// canon's own corpus this panel reads `2` while every scenario is in
/// fact resolved. The column name alone invites reading the trend as
/// current state, so the pointer to the surface that answers that
/// question ships in the panel itself rather than only in
/// `canon_report::divergence`'s module doc.
pub const REVIEW_BURNDOWN_PANEL: &str = "Review-feedback burn-down over time (`mart_review_burndown`) — a per-day trend over raw `Divergence.status` events, so `divergence_open_running_total` is a running `opened - resolved` event count, NOT the number open now. For current state per scenario, run `canon divergences list`.\n\n";

/// The `## Flywheel funnel` panel's prose, named so the honesty
/// property this string carries is testable on its own rather than
/// only through a fixture-backed full render (s42
/// (`close-the-open-loops`) re-review). Every sentence describes the
/// EXACT relation `mart_flywheel_funnel` computes — see the call site
/// in [`render`] for why the earlier, causal wording was wrong.
pub const FLYWHEEL_FUNNEL_PANEL: &str = "Verdicts → distilled → retrieved → applied (`mart_flywheel_funnel`) — the last three stages count STRATEGIES, so the funnel narrows by construction. `retrieved` counts the distinct strategies some run recorded in its `injected_guidance` that are still distilled today; strategy ids are derived from a strategy's own content, so re-ingesting unchanged evidence re-derives the same ids and leaves this stage intact. `applied` is that same set narrowed to the ones whose recipient run has something recorded about how it ended — NOT how many trajectories were resolved — and `applied_attributed`/`applied_proxy` say WHICH rule earned each count, partitioning `applied` exactly. Both rules are CO-OCCURRENCE inside one run, never causation. `applied_attributed`: the strategy is named in some run's `injected_guidance`, and that SAME run has at least one trajectory of the SAME role stamped with that run id (`Trajectory.run_id`, set only by `canon ingest-records --run`) whose `outcome` is resolved (`success`/`failure`/`rolled-back`). `applied_proxy`: no such trajectory exists, so all that is recorded is the recipient run's own terminal `Run.status` (`succeeded`/`failed`/`aborted`). Attribution is the stronger of the two — it requires a judged outcome out of that run, not merely that the run reached a terminal state — and is still weaker than tying the outcome TO the guidance: canon stores no edge from a strategy to a verdict, so this join cannot separate guidance that was followed from guidance that was ignored in an otherwise identical run, and a second still-distilled strategy of the same role injected into the same run counts identically. Closing that gap needs a record change canon has not made — a `StrategyId` stamped on the `Trajectory`/`VerdictRow` at judgment time, joined here instead of `run_id` alone — not a re-reading of this one. A repo that never passes `canon ingest-records --run` reads its whole `applied` under `applied_proxy`. `applied` can never exceed `retrieved`, and `retrieved 0` means no run's recorded guidance names a strategy that exists now.\n\n";

/// The ONE sentence every surface states about `fix_of_fix`, verbatim.
///
/// s43 round 2, findings 5 and 7: seven surfaces described this count
/// and each described it differently — `records.rs` and the CLI help
/// called it a FLOOR, `marts.rs` called it "a readable FLOOR rather
/// than a total", the dashboard's static markup called it "a derived
/// floor", and this panel had already retired the word while quietly
/// replacing it with a per-row attribution verdict the query cannot
/// reach. Paraphrase is how that happens: each surface restates the
/// claim in its own words and one of the restatements is wrong.
///
/// So there is exactly one sentence, and every surface repeats it
/// character for character. It carries all four things the join
/// supports — that the count bounds nothing, the two reasons it
/// under-counts, the reason it over-counts, and that no INDIVIDUAL
/// match is attributable either way — because a surface that quotes
/// half of it is back to paraphrasing.
pub const FIX_OF_FIX_MEANING: &str = "`fix_of_fix` bounds NOTHING — not from below, not from above: it UNDER-counts, because an unsourced finding is never counted and a fix in one change that breaks something first found while reviewing a DIFFERENT change is not counted at all; it OVER-counts, because a `resolution_sha` commit may carry work BEYOND the fix and every finding recording that commit is counted regardless; and for any individual match the data cannot say whether the fix or the other work in that commit introduced the defect.";

/// The `## Review rounds` panel's prose (s43 `findings-are-records`).
///
/// This change exists because a hand-written release summary claimed
/// "49 real issues, four of them defects in the previous round's fix"
/// and both numbers were wrong. So this panel's ONE job is to be a
/// number worth copying — which it only is if the prose beside it
/// claims exactly what `mart_review_rounds` computes.
///
/// Written from the SQL, clause by clause:
///
/// - "one row per `(change_id, round)`" — the view's `GROUP BY
///   change_id, "round"`.
/// - "folded to the latest version of each … finding first" — the
///   `QUALIFY row_number() … PARTITION BY change_id, round, seq`.
/// - "`introduced_by` equals the `resolution_sha` of a finding earlier
///   in the SAME change by `(round, seq)`" — the `EXISTS` clause,
///   field for field, including its `g.change_id = f.change_id` scope.
/// - "strictly" — `(g.round < f.round OR (g.round = f.round AND g.seq
///   < f.seq))`, which is irreflexive.
/// - "a commit-id equality join" — `g.resolution_sha =
///   f.introduced_by` is the whole predicate; there is no git read, no
///   blame, and no diff anywhere in the path.
/// - "NOT counted … reviewing a different change" — the same-change
///   scope again, stated as the cost it is.
/// - "`introduced_by_unsourced` … never as not-a-fix-of-fix" — the two
///   complementary `count(*) FILTER (WHERE introduced_by IS
///   [NOT] NULL)` columns.
/// - "bounds NOTHING" — follows from the clauses above, in BOTH
///   directions. UNDER: an unsourced `introduced_by` fails
///   `f.introduced_by IS NOT NULL`, and the `g.change_id = f.change_id`
///   scope drops the cross-change case. OVER: the `EXISTS` predicate is
///   `g.resolution_sha = f.introduced_by` and nothing else, so a
///   resolution commit that ALSO carries work other than the fix
///   matches every finding recording it. The count is exact; what it
///   counts is a commit-id coincidence. This bullet used to read
///   "FLOOR", which is the misreading the panel was written to
///   prevent, shipped by the panel itself.
/// - "for any individual match the data cannot say whether the fix or
///   the other work in that commit introduced the defect" — the same
///   `EXISTS` predicate, read one row at a time. s43 round 2: the
///   panel had upgraded the population claim into a per-row verdict,
///   saying round 9's mixed-commit matches were NOT attributable
///   while rounds 10 and 11's pure-fix matches WERE. The SQL
///   establishes neither. A fix-only `resolution_sha` narrows what the
///   commit CONTAINED and still leaves the match unattributable,
///   because the predicate compared two RECORDED ids and canon never
///   checks that `introduced_by` names the true cause. `tasks.md` 4.2
///   is the authoritative wording: a mixed commit's findings "cannot
///   be attributed either way".
/// - "counts the rounds that FOUND something, never the rounds RUN" —
///   `FROM stg_records WHERE kind = 'finding'` is the only source. A
///   round that found nothing wrote no `Finding` and cannot appear, and
///   canon has no round-completion record to supply the missing rows.
/// - "`reviewed_sha` is the greatest value any of the round's findings
///   recorded" — `max(reviewed_sha)`, and the panel does NOT say the
///   round's findings agree on it, nor that a blank one PROVES a
///   worktree round, because the view checks neither.
///
/// What the panel deliberately does NOT say: that a counted finding
/// was CAUSED by the earlier fix. The join reads two recorded SHA
/// fields for equality; it cannot distinguish a correctly-sourced
/// `introduced_by` from a careless one, and canon never infers the
/// field. Asserting causation here would be the ninth surface on this
/// release line to claim a relationship its query never computed
/// (s39's model-level ceiling, s40's funnel columns, s41's
/// burn-down-as-current-state, s42's applied split, and this panel's
/// own retired FLOOR — s43 round 1, seq 1), which is
/// precisely the failure this change exists to stop.
pub const REVIEW_ROUNDS_PANEL: &str = "Findings per review round (`mart_review_rounds`) — one row per `(change_id, round)` over `Finding` records, folded to the latest version of each `{change_id}__{round}__{seq}` finding first, so a finding re-authored from `open` to `fixed` is counted once and in one disposition bucket. A round that found NOTHING wrote no `Finding` and so has no row here: this table counts the rounds that FOUND something, never the rounds RUN. s42's round 12 returned MERGEABLE with zero findings and is absent from canon's own rows. canon has no record kind for a review round — `Review` is a per-scenario attestation, not a round — so the number of rounds RUN is not derivable from this corpus at all; it would take a record written when a round completes, and canon has none today.\n\n`fix_of_fix` counts the findings in this round whose SOURCED `introduced_by` equals the `resolution_sha` of a finding earlier in the SAME change, ordered strictly by the natural key's own `(round, seq)` pair — strictly, so no finding is ever matched against its own `resolution_sha`. That is a commit-id equality join over two recorded fields and nothing more: it reports that the commit which closed an earlier finding is the commit a later finding RECORDS as its introducing commit. It reads no git history, computes no blame, and is exactly as sound as the sourcing of `introduced_by` — a field canon never infers and a reviewer may leave unsourced, which is a discipline canon asks for and cannot enforce. Rounds are ordered by `round`, never by `reviewed_sha` (a round that reviewed an uncommitted working tree has none, and that is the common case) and never by `at` (that is when the record was WRITTEN — a backfill authors many rounds in one sitting, in any order). `introduced_by_unsourced` is the UNKNOWN bucket: a finding with no sourced `introduced_by` is counted there and NEVER as not-a-fix-of-fix, because absence of a sourced commit is not evidence that no earlier fix was involved.\n\n`fix_of_fix` bounds NOTHING — not from below, not from above: it UNDER-counts, because an unsourced finding is never counted and a fix in one change that breaks something first found while reviewing a DIFFERENT change is not counted at all; it OVER-counts, because a `resolution_sha` commit may carry work BEYOND the fix and every finding recording that commit is counted regardless; and for any individual match the data cannot say whether the fix or the other work in that commit introduced the defect. It is an EXACT count of a commit-id coincidence, and that coincidence errs in both directions — `round` restarts at 1 per change and canon holds no cross-change round order, and the join sees one commit id on both sides and cannot tell a fix-only commit from a commit that also carried the feature. Both directions are live in canon's own v0.4.0 review rounds — the `s42-close-the-open-loops` rows, which are the rows below in canon's own report. Round 9's six counted findings record `f438c610`, which closed round 8 AND shipped s42's whole feature, so they cannot be attributed either way; rounds 10 and 11's introducing commits (`49d3eb4f`, `b22fe8f5`) held no work but the fix, which narrows what those commits contained and still leaves their matches unattributable, because the predicate compared two RECORDED ids and whether `introduced_by` names the right commit is the author's sourcing, not the query's. Nothing in the table separates a mixed commit from a fix-only one, and reading the commits settles only what they contained. Round 9 also carries one unsourced finding, which could belong to the count and does not. So read the number as exactly what it joins — findings whose recorded introducing commit is a recorded earlier resolution commit of the same change — and as no statement whatever about how many defects this change's fixes introduced.\n\n`introduced_by_sourced + introduced_by_unsourced = findings` and `fix_of_fix <= introduced_by_sourced`, both by construction, so the size of the unknown is readable against the count. `reviewed_sha` is the greatest value any of the round's findings recorded, and reads `—` when NO finding in the round recorded one; a round that reviewed an uncommitted working tree is the usual reason, but the view cannot distinguish that from a round whose findings simply left the field unrecorded, and it neither requires a round's findings to agree on the value nor claims they do.\n\n";

/// The `## Review totals` panel's prose (s43 `findings-are-records`,
/// round 5).
///
/// s43 shipped [`REVIEW_ROUNDS_PANEL`] so a release narrative's issue
/// count would be DERIVED rather than typed, and stopped one step
/// short: `mart_review_rounds` emits one row per `(change_id, round)`,
/// so the per-change sentence a release note actually contains was
/// still hand arithmetic over a generated table. Hand
/// arithmetic over generated rows is the exact operation that put four
/// wrong figures into this release line's published notes. This panel
/// is the number, so the note is a copy.
///
/// A total is the cell someone pastes into a release note without
/// reading the paragraph under it, so the prose has to survive being
/// skipped: every column name here is chosen to be wrong-proof on its
/// own (`rounds_recorded`, never `rounds`), and the paragraph then says
/// what each one is NOT.
///
/// Written from the SQL, clause by clause:
///
/// - "one row per `change_id`" — the view's `GROUP BY change_id`.
/// - "every column a `sum()`, `count(*)` or `max()` over the
///   `mart_review_rounds` rows above" — the view's `FROM
///   mart_review_rounds`, which is its ONLY source. There is no second
///   aggregate over `finding_latest`.
/// - "one computation over one input and cannot disagree" — the SQL
///   half is the bullet above; the other half is
///   [`crate::marts::fetch_all`], which computes every panel in one
///   `duckdb` process over one materialized read of the corpus. s43
///   round 6 finding 1: the panel asserted the guarantee while
///   `report()` fetched the two marts with two `run_query` calls —
///   two processes, two globs of a LIVE ledger — so a finding written
///   between them landed in the totals row and not in the rounds
///   table. The sentence was true of the query and false of the
///   report. Both halves are named here because either one alone
///   leaves it false.
/// - "reaches BOTH tables or neither … though the digest header
///   beside these panels is a SEPARATE read outside that pin" — s43
///   round 7 finding 5. The panel used to say a mid-run write reached
///   NEITHER of them, which over-claims: [`crate::report`] computes
///   [`crate::digest::DigestHeader`] and only THEN calls `fetch_all`,
///   so a write between the two reaches every panel while the header
///   still describes the corpus before it. What the pin buys is
///   both-or-neither ACROSS PANELS, and the skew it does not cover is
///   named in the same sentence rather than four paragraphs away,
///   which is how the absolutised version survived a re-read.
///
///   Direction-neutral, because this string is read on two surfaces
///   whose digest order is opposite: `report()` digests then pins,
///   [`crate::snapshot::snapshot`] pins then digests, and
///   `packages/dashboard` renders a snapshot. Naming only the
///   report's order would put a fresh false sentence on the other.
/// - "`rounds_recorded` … counts the rounds that FOUND something,
///   never the rounds RUN" — `count(*)` over a view whose only source
///   is `FROM stg_records WHERE kind = 'finding'`. A round that found
///   nothing wrote no `Finding`, has no per-round row, and so is not
///   in the count. Naming the column `rounds` would have been the
///   whole defect in one word.
/// - "canon has no record kind for a review round" — `Review` is a
///   per-scenario attestation; nothing records a round as completed,
///   so the rounds-RUN number is unavailable rather than merely
///   unrendered.
/// - "`highest_round` … the greatest round NUMBER that recorded a
///   finding" — `max("round")`, and the panel now claims NOTHING from
///   the gap. s43 round 6 finding 2: the panel said a
///   `highest_round` above `rounds_recorded` witnessed a round that
///   ran and found nothing, in the same paragraph that admits `round`
///   is author-supplied and canon enforces no contiguous numbering.
///   `max("round") > count(*)` says exactly one thing — some round
///   number below the maximum has no row — and a change whose sole
///   finding is labelled round 7 produces it with no silent round
///   anywhere. So the panel states the missing-label fact and stops.
///   The true statement it keeps is the other one: a clean round
///   writes no `Finding`, which is why neither column can count the
///   rounds run.
/// - the three `= findings` identities — each split is a `sum()` of
///   the per-round `count(*) FILTER` columns over a closed `Finding`
///   enum, so summing a partition of each round's findings partitions
///   the change's.
/// - "the LATEST recorded state of each finding" — the round view's
///   `QUALIFY row_number() … PARTITION BY change_id, round, seq`,
///   inherited through the `FROM`.
/// - "`fix_of_fix` … DERIVED, never recorded" — `sum(fix_of_fix)` over
///   a column that exists only as the round view's `EXISTS` semi-join;
///   no `Finding` field carries it.
/// - "already scoped to one `change_id`, so summing … changes the
///   grain and nothing else" — the semi-join's `g.change_id =
///   f.change_id`, which makes a per-change `sum` of per-round counts
///   the same population as a per-change count would be.
/// - [`FIX_OF_FIX_MEANING`], verbatim — the sentence every surface
///   reporting this column repeats character for character.
/// - "no defect rate, no quality score and no comparison between
///   changes" — nothing in the `SELECT` list divides by anything, and
///   the view reads only `Finding` records: severity is a stored enum
///   a reviewer typed, disposition is a stored lifecycle state, and
///   neither is checked against anything. A total that reads as a
///   verdict on the change would be the tenth surface on this line to
///   claim what its query never computed.
/// - "`reviewed_sha` is deliberately absent" — it is not in the
///   `SELECT` list. `max()` over one round's findings is a documented
///   deterministic pick; over a whole change's it would be a hex
///   string standing for nothing.
pub const REVIEW_TOTALS_PANEL: &str = "Per-change review totals (`mart_review_totals`) — one row per `change_id`, and every column a `sum()`, `count(*)` or `max()` over the `mart_review_rounds` rows above. That view is this one's only `FROM`, and every panel in one report — or one `--snapshot` export — is computed in a single DuckDB process over one materialized read of the corpus, so the total and the rows it totals are one computation over one input and cannot disagree: a record written to the ledger mid-run reaches BOTH tables or neither, never one and not the other — though the digest header beside these panels is a SEPARATE read outside that pin, taken before it in a report and after it in a `--snapshot`, so header and panels can still describe the corpus a moment apart. This panel exists so a release note is a COPY rather than a computation: the sentence a release note wants — how many findings a change drew, over how many rounds — is two cells of one row here, and adding a per-round table up by hand is the operation that put four wrong figures into this release line's published notes.\n\n`rounds_recorded` is `count(*)` over those rows, and `mart_review_rounds` holds a row only for a round that RECORDED a finding — a round that found nothing wrote no `Finding` and is in neither table. So this column counts the rounds that FOUND something, never the rounds RUN, and a release note copying it has to say which: s42's round 12 returned MERGEABLE with zero findings and is absent from both. canon has no record kind for a review round — `Review` is a per-scenario attestation, not a round — so the rounds-RUN number is not derivable from this corpus, by this view or any other. `highest_round` is `max(round)` over the same rows, the greatest round NUMBER that recorded a finding, and it witnesses nothing about rounds. A `highest_round` above `rounds_recorded` says only that some round number below it has no row, and canon cannot say why: `round` is a number the author supplies and nothing requires a change's rounds to be numbered from 1 or without gaps, so a change whose only finding is labelled round 7 shows the same gap six silent rounds would. Neither the gap nor its absence evidences a round that RAN — a round that found nothing writes no `Finding`, and canon records nothing else about one. Neither column is the rounds-RUN count: `highest_round` is a round NUMBER rather than a count, and it equals the rounds run only if a change's rounds are numbered from 1 without gaps AND its last round found something — canon requires neither.\n\nEach split is a `sum()` of the per-round `count(*) FILTER` columns over a closed `Finding` enum, so it partitions the change's findings exactly as the per-round columns partition each round's: `severity_blocker + severity_should_fix + severity_note = findings`, `disposition_open + disposition_fixed + disposition_rejected + disposition_deferred = findings`, and `introduced_by_sourced + introduced_by_unsourced = findings`, all by construction. The dispositions are the LATEST recorded state of each finding, never its history — the fold underneath keeps one version per `{change_id}__{round}__{seq}`, so `disposition_open` is what is open NOW and not what was ever opened.\n\n`fix_of_fix` is `sum(fix_of_fix)`, and the relationship is DERIVED, never recorded: no `Finding` carries a fix-of-fix field, and the only place the edge exists is the round view's commit-id equality join between a finding's SOURCED `introduced_by` and the `resolution_sha` of a finding earlier in the SAME change, ordered strictly by `(round, seq)`. That join is already scoped to one `change_id`, so summing it per change changes the grain and nothing else — the total counts exactly the findings the rows above count, and the cross-change case is as invisible here as it is there. `fix_of_fix` bounds NOTHING — not from below, not from above: it UNDER-counts, because an unsourced finding is never counted and a fix in one change that breaks something first found while reviewing a DIFFERENT change is not counted at all; it OVER-counts, because a `resolution_sha` commit may carry work BEYOND the fix and every finding recording that commit is counted regardless; and for any individual match the data cannot say whether the fix or the other work in that commit introduced the defect.\n\nNone of these columns is a claim about the change. `findings` is how many findings reviewers RECORDED against it, which moves with how many rounds it got and how freely its reviewers wrote findings down; this view cannot tell a change reviewed hard from a change barely reviewed. `severity_blocker` is the severity a reviewer TYPED, which canon stores and never checks. `disposition_rejected` records that a finding was rejected, not that it was wrong. There is no defect rate, no quality score and no comparison between changes here: a row is one change's review HISTORY, and the denominator that would turn any of it into a rate is not in this corpus. `reviewed_sha` is deliberately absent — `max()` over one round's findings is a documented deterministic pick, but over a whole change's it would be a hex string standing for nothing, and a column a reader could take for the commit the change was reviewed at.\n\n";

/// The run observability panel reports bounded co-occurrence/count proxies.
/// It never emits guidance text and never claims causation.
pub const RUN_OBSERVABILITY_PANEL: &str = "Folded run lifecycle observability (`mart_run_observability`) — one row per folded `run_id`, with lineage identifiers, lifecycle timestamps, child run count and guidance count. `latency_ms` is present only when both lifecycle timestamps exist; null/unknown indicator columns make missing coverage explicit. `project_key` is the Run's own value, so a run stored without one reads `project_key_unknown`. Counts are observations, not tool-call, retry, intervention, or causal-outcome claims. Guidance text is intentionally omitted for privacy and bounded report output.\n\n";

fn cell(row: &crate::query::Row, column: &str) -> String {
    match row.get(column) {
        None | Some(serde_json::Value::Null) => "—".to_string(),
        Some(serde_json::Value::Bool(b)) => if *b { "✓" } else { "·" }.to_string(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// The mart column that holds a commit: a text shows it short.
const COMMIT_COLUMN: &str = "reviewed_sha";

fn render_table(out: &mut String, mart: &MartResult) {
    if mart.rows.is_empty() {
        out.push_str("_No rows._\n\n");
        return;
    }
    out.push('|');
    for column in mart.columns {
        out.push_str(&format!(" {column} |"));
    }
    out.push('\n');
    out.push('|');
    for _ in mart.columns {
        out.push_str("---|");
    }
    out.push('\n');
    // A commit is told apart from the others of its column, which is as far as a reader compares it.
    let commits: BTreeSet<&str> = mart
        .rows
        .iter()
        .filter_map(|row| row.get(COMMIT_COLUMN)?.as_str())
        .collect();
    for row in &mart.rows {
        out.push('|');
        for column in mart.columns {
            let cell = cell(row, column);
            let shown = if *column == COMMIT_COLUMN {
                short::among(&cell, &commits)
            } else {
                &cell
            };
            out.push_str(&format!(" {shown} |"));
        }
        out.push('\n');
    }
    out.push('\n');
}

/// Renders the full report markdown. Pure formatting over already-
/// computed inputs (`digest`, `marts`) — deterministic, so calling this
/// twice with identical inputs produces byte-identical output (the
/// property `crate::check::check`'s drift gate and this crate's own
/// byte-stability test both exercise).
pub fn render(digest: &DigestHeader, marts: &ReportMarts) -> String {
    let mut out = String::new();
    out.push_str("# canon report\n\n");
    out.push_str(
        "<!-- GENERATED by `canon report build` (design doc D16/S9 decision 11). DO NOT EDIT.\n",
    );
    out.push_str("     Run `canon report check` at the same inputs to verify freshness; a mismatch is drift, not a merge conflict to resolve by hand. -->\n\n");

    out.push_str("## Inputs (digest)\n\n");
    out.push_str("| input | digest |\n|---|---|\n");
    let inputs = BTreeSet::from([
        digest.corpus_hash.as_str(),
        digest.policy_hash.as_str(),
        digest.ledger_hash.as_str(),
    ]);
    out.push_str(&format!(
        "| corpus ({}) | `{}` |\n",
        digest::corpus_coverage_label(),
        short::among(&digest.corpus_hash, &inputs)
    ));
    out.push_str(&format!(
        "| policy | `{}` |\n",
        short::among(&digest.policy_hash, &inputs)
    ));
    out.push_str(&format!(
        "| ledger head ({}) | `{}` |\n",
        digest::ledger_coverage_label(),
        short::among(&digest.ledger_hash, &inputs)
    ));
    out.push('\n');

    out.push_str("## Trust matrix\n\n");
    out.push_str("Change/task coverage × green × who (`mart_trust_matrix`).\n\n");
    render_table(&mut out, &marts.trust_matrix);

    out.push_str("## Role memory\n\n");
    out.push_str(ROLE_MEMORY_PANEL);
    render_table(&mut out, &marts.role_memory);

    out.push_str("## Flywheel funnel\n\n");
    // s40 (`plan-vs-actual-diff`): `applied` used to count resolved
    // trajectories with no reference to retrieval at all, so it could
    // — and on canon's own corpus did — exceed `retrieved`, which is
    // an impossible reading for a funnel. It is now the retrieved set
    // narrowed by what is recorded about the recipient run, and the
    // last three stages share one unit (strategies). The panel says so
    // itself rather than leaving the reader to infer it from bare
    // column names, the same posture as the burn-down panel below.
    //
    // s42 (`close-the-open-loops`, task 3.3): s40 could only offer the
    // recipient run's terminal status, because the trajectory feeding
    // this panel carried no run id — so s40 task 3.1's own wording ("a
    // resolved trajectory joined to its own run") stayed open. It is
    // closed now, and the prose has to distinguish the two rules
    // rather than let one `applied` number stand for both: an
    // attribution and a proxy make DIFFERENT claims, and quietly
    // adding them is the same defect class as the burn-down panel that
    // read as current state. The split is quantified in the table's own
    // `applied_attributed`/`applied_proxy` columns, so this paragraph
    // only has to say what each rule means and which is the weaker.
    //
    // s42 re-review: the first wording of that split still overreached
    // — it said a stamped trajectory showed "the guidance was in
    // context AND that context produced a judged outcome". The SQL
    // joins `(run_id, role)` and nothing else, so ANY resolved
    // trajectory of a role admits EVERY still-distilled strategy of
    // that role injected into that run; there is no strategy→outcome
    // edge in any record kind, hence no basis for a causal reading.
    // This is the fourth panel on this release line to assert a
    // relationship its query never computed (s39's model-level
    // ceiling, s40's funnel columns, s41's burn-down-as-current-state),
    // so the fix is not a softer adjective: the prose below states the
    // exact join, ranks it against the proxy, and names the record
    // change real attribution would require. Keep it that way.
    //
    // The two retrieval stages join a `Run.injected_guidance` snapshot
    // against the CURRENT distilled rows, so the prose may claim no
    // more than "still distilled today" — it deliberately does NOT say
    // "ever injected". That stronger reading was false while a rebuild
    // re-keyed the strategy layer, and is only near-true now that
    // `StrategyId` is content-derived (`crates/canon-learn/src/ids.rs`);
    // a strategy re-derived from CHANGED evidence still lands under a
    // new id and drops out, which the wording has to leave room for.
    out.push_str(FLYWHEEL_FUNNEL_PANEL);
    render_table(&mut out, &marts.flywheel_funnel);

    out.push_str("## Review burn-down\n\n");
    out.push_str(REVIEW_BURNDOWN_PANEL);
    render_table(&mut out, &marts.review_burndown);

    out.push_str("## Scope status\n\n");
    out.push_str("Every specified scenario × evidence-verified × plan-carried × spec-covered (`mart_scope_status`). Driven by the spec corpus, so a scenario no plan task declares still appears — with a NULL `task_id`, which is the worklist entry.\n\n");
    render_table(&mut out, &marts.scope_status);

    out.push_str("## Subjects\n\n");
    out.push_str("Per-domain subject rollup: status × scenario coverage (`mart_subjects`).\n\n");
    render_table(&mut out, &marts.subjects);

    out.push_str("## Review rounds\n\n");
    // s43 (`findings-are-records`): the number this panel exists to
    // replace was typed from memory into a published git tag ("49 real
    // issues, four of them defects in the previous round's fix" — both
    // wrong). A generated number only beats a remembered one if the
    // prose beside it is exact, so `REVIEW_ROUNDS_PANEL` is written
    // from the view's own clauses, not from what a fix-of-fix count is
    // FOR: the join is commit-id equality between a recorded
    // `introduced_by` and an earlier finding's recorded
    // `resolution_sha`, scoped to one change and ordered strictly by
    // `(round, seq)`. It reads no git history and establishes no
    // causal claim, and the panel says both.
    //
    // It also says, since s43 round 1 found the panel claiming
    // otherwise about itself, that the count bounds NOTHING. Calling it
    // a FLOOR was true only of the two UNDER-counts (the UNSOURCED
    // bucket, the uncounted cross-change case) and blind to the
    // OVER-count sitting in the very table it introduces: `f438c610`
    // closed s42's round 8 AND shipped s42's feature, so round 9's six
    // counted findings are a commit-id coincidence, not defects
    // attributable to round 8's fixes. A directional word is a claim
    // like any other, and this one was the eighth on this release line.
    out.push_str(REVIEW_ROUNDS_PANEL);
    render_table(&mut out, &marts.review_rounds);

    out.push_str("## Review totals\n\n");
    // s43 (`findings-are-records`) round 5. The panel above made the
    // per-ROUND numbers generated; the release-note sentence is a
    // per-CHANGE number, and until this panel existed getting one
    // meant summing the rows above by hand — the same hand arithmetic
    // that produced the wrong figures s43 was opened to stop. So the
    // total is a view (`mart_review_totals`), its only `FROM` is
    // `mart_review_rounds`, and nothing here adds anything in Rust.
    //
    // Round 6 finding 1: that argument covers the SQL and stopped at
    // the process boundary. `report()` fetched the two marts with two
    // `run_query` calls, each a fresh `duckdb` over a live ledger, so
    // a finding written between them reached the totals row and not
    // the rounds table — the panel's "cannot disagree" was true of the
    // query and false of the report. `marts::fetch_all` now computes
    // every panel in one process over one pinned corpus, and the panel
    // says which two things it is resting on.
    //
    // `rounds_recorded` is the column a reader will copy fastest and
    // misread first, so the prose says what it is before it says
    // anything else: rounds that RECORDED a finding, never rounds RUN,
    // and canon cannot supply the second number at all. Round 6
    // finding 2 took the other round column's claim out: a gap between
    // `highest_round` and `rounds_recorded` witnesses a MISSING LABEL,
    // never a round that ran.
    out.push_str(REVIEW_TOTALS_PANEL);
    render_table(&mut out, &marts.review_totals);

    out.push_str("## Run observability\n\n");
    out.push_str(RUN_OBSERVABILITY_PANEL);
    render_table(&mut out, &marts.run_observability);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marts;
    use canon_model::envelope::RecordKind;

    fn empty(columns: &'static [&'static str]) -> MartResult {
        MartResult {
            columns,
            rows: Vec::new(),
        }
    }

    fn empty_marts() -> ReportMarts {
        ReportMarts {
            trust_matrix: empty(marts::TRUST_MATRIX_COLUMNS),
            role_memory: empty(marts::ROLE_MEMORY_COLUMNS),
            flywheel_funnel: empty(marts::FLYWHEEL_FUNNEL_COLUMNS),
            review_burndown: empty(marts::REVIEW_BURNDOWN_COLUMNS),
            scope_status: empty(marts::SCOPE_STATUS_COLUMNS),
            subjects: empty(marts::SUBJECTS_COLUMNS),
            review_rounds: empty(marts::REVIEW_ROUNDS_COLUMNS),
            review_totals: empty(marts::REVIEW_TOTALS_COLUMNS),
            run_observability: empty(marts::RUN_OBSERVABILITY_COLUMNS),
        }
    }

    fn rendered() -> String {
        let digest = DigestHeader {
            corpus_hash: "c".to_string(),
            policy_hash: "p".to_string(),
            ledger_hash: "l".to_string(),
        };
        render(&digest, &empty_marts())
    }

    /// s43 round 3, finding 5. The two `## Inputs (digest)` labels were
    /// hand-typed and still read `change/task/scenario` and
    /// `evidence/review/divergence` two kinds after `Subject` and
    /// `Finding` joined the digest — a header naming a strict subset of
    /// what it fingerprints. They are now generated from
    /// `crate::digest`'s own partition, and this asserts the RENDERED
    /// lines against that partition kind by kind: each digested kind
    /// names itself on its own row and on no other, and each excluded
    /// kind appears on neither. A subset, a superset, or a stale
    /// spelling (`evidence_record` for `evidence`) all fail here.
    #[test]
    fn the_inputs_labels_state_exactly_what_the_digest_hashes() {
        let report = rendered();
        let corpus_line = report
            .lines()
            .find(|line| line.starts_with("| corpus "))
            .expect("a corpus digest row");
        let ledger_line = report
            .lines()
            .find(|line| line.starts_with("| ledger head "))
            .expect("a ledger head digest row");

        let corpus_kinds = digest::corpus_kinds();
        let ledger_kinds = digest::ledger_kinds();
        for kind in RecordKind::ALL {
            let name = kind.as_str();
            assert_eq!(
                corpus_line.contains(name),
                corpus_kinds.contains(&kind),
                "corpus label disagrees with the corpus digest about `{name}`: {corpus_line}"
            );
            assert_eq!(
                ledger_line.contains(name),
                ledger_kinds.contains(&kind),
                "ledger label disagrees with the ledger digest about `{name}`: {ledger_line}"
            );
        }
    }

    /// The three values of the Inputs table, in its order.
    fn inputs_shown(corpus: &str, policy: &str, ledger: &str) -> Vec<String> {
        let digest = DigestHeader {
            corpus_hash: corpus.to_string(),
            policy_hash: policy.to_string(),
            ledger_hash: ledger.to_string(),
        };
        render(&digest, &empty_marts())
            .lines()
            .filter(|line| {
                ["| corpus ", "| policy ", "| ledger head "]
                    .iter()
                    .any(|row| line.starts_with(row))
            })
            .map(|line| line.split('`').nth(1).expect("a value").to_string())
            .collect()
    }

    #[test]
    fn report_generation_18_the_inputs_table_shows_eight_digits_and_longer_only_where_two_are_alike(
    ) {
        assert_eq!(
            inputs_shown("be4de02cd338", "0123456789ab", "811d889442b9"),
            ["be4de02c", "01234567", "811d8894"]
        );
        assert_eq!(
            inputs_shown("be4de02cd338", "—", "be4de02ca111"),
            ["be4de02cd", "—", "be4de02ca"]
        );
    }

    /// The `reviewed_sha` cells of a report whose review rounds recorded `commits`, one a round.
    fn commits_shown(commits: &[Option<&str>]) -> Vec<String> {
        let mut rounds = empty(marts::REVIEW_ROUNDS_COLUMNS);
        rounds.rows = commits
            .iter()
            .map(|commit| {
                let mut row = crate::query::Row::new();
                row.insert("change_id".into(), "a-change".into());
                row.insert("reviewed_sha".into(), serde_json::json!(commit));
                row
            })
            .collect();
        let mut marts = empty_marts();
        marts.review_rounds = rounds;
        let digest = DigestHeader {
            corpus_hash: "c".to_string(),
            policy_hash: "p".to_string(),
            ledger_hash: "l".to_string(),
        };
        render(&digest, &marts)
            .lines()
            .filter(|line| line.starts_with("| a-change |"))
            .map(|line| line.split('|').nth(3).expect("a cell").trim().to_string())
            .collect()
    }

    #[test]
    fn report_generation_20_the_review_rounds_table_shows_a_commit_in_eight_digits() {
        let commit = "f438c610d9b4a71e0c53e2b8a19d7c46f0b3e185";
        // The same commit in two rounds is one value, not two that begin alike.
        assert_eq!(
            commits_shown(&[Some(commit), Some(commit)]),
            ["f438c610", "f438c610"]
        );
    }

    #[test]
    fn report_generation_21_a_round_with_no_commit_keeps_its_dash_and_two_alike_commits_are_longer()
    {
        let first = format!("abcdef01a{}", "0".repeat(31));
        let second = format!("abcdef01b{}", "0".repeat(31));
        let third = "9c1d0a7b4e6f28315d0ab9c7e4f1268a35bd90c2";
        assert_eq!(
            commits_shown(&[None, Some(&first), Some(&second), Some(third)]),
            ["—", "abcdef01a", "abcdef01b", "9c1d0a7b"]
        );
    }
}
