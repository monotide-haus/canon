//! The staleness check (design decision 4/D4/A3): a GREEN evidence
//! record degrades to `stale-evidence` once the surface it covers has
//! moved out from under it. Direct port of `tools/parity.py`'s
//! two-tier `_is_stale` (the donor parity-harness audit's staleness notes
//! §3.1) — surface-scoped git-diff SHORT-CIRCUITS to
//! stale when the record declares a surface ref; the
//! `max_commits_behind` ceiling ALWAYS applies underneath it as a
//! backstop, never bypassed even when the precise diff comes back
//! clean (staleness.md §4's own "Silent-downgrade risk" warning: "if
//! `surface_scoped` is on and the diff returns `False` ..., execution
//! still falls through to the `max_commits_behind` check below it ...
//! easy to misport as 'if `port_files` exist, skip the ceiling
//! entirely' — canon's reimplementation must preserve the ... control
//! flow").
//!
//! # s15 P3b: native `evidence_sha` / `surface_ref`, read off `ctx.evidence`
//! `evidence_sha`/`surface_ref` used to be an interim, canon-gate-owned
//! raw-JSON companion this module independently re-scanned the ledger
//! for (`crate::trust_ladder`'s own migration note named the identical
//! move for `lifecycle`/`flagged`). s15 P1 moved both onto
//! `canon_model::EvidenceRecord` natively — `evidence_sha:
//! Option<Sha>`, `surface_ref: Vec<String>` (the one `Vec` exception:
//! defaults to empty when absent rather than `None`, design D9/
//! `gate-native-record-fields` spec) — so this module now reads them
//! as plain field accesses on the already-typed `ctx.evidence`, never
//! a second `GitTier` construction. Absent `evidence_sha` (`None`)
//! still means the SAME "unresolvable" third state as before (neither
//! git-diff tier has a starting ref) — this check silently skips such
//! a record (stays at whatever verdict [`crate::ledger`] already
//! reported), never manufacturing a `stale-evidence` violation from an
//! absent signal; a present-malformed `evidence_sha`/`surface_ref`
//! never reaches `ctx.evidence` at all (it already failed
//! [`crate::context::GateContext::load`]'s deserialize and lives in
//! `ctx.violations`, surfaced by `crate::ledger::LedgerCheck`).
//!
//! # Only the LATEST verdict per cell is ever checked
//! Staleness only ever DEGRADES a passing verdict (spec.md "Staleness
//! detection": "degrade a PASSING evidence record to stale") — a
//! `Divergent`/`NotApplicable` cell is already not green;
//! [`crate::ledger::LedgerEntry::is_green`] is the exact predicate
//! this module's own fold mirrors, applied to the WINNER of a
//! last-wins-by-`at` fold ([`fold_latest_green_cells`]'s own doc) —
//! never to any individual historical record in isolation. An older
//! `Faithful` record superseded by a newer non-green record for the
//! SAME (subject, role) cell is not green either: the ledger's
//! current answer for that cell is whatever its LATEST record says,
//! exactly [`crate::ledger::latest_verdicts`]'s own read model.
//!
//! # A declared surface is a path pattern (0.39)
//! A `surface_ref` that is not `effect:...` is a pattern read from the repository root with the glob of
//! `code.exclude` ([`canon_model::path_glob`], [`Anchor::Root`]): `src/`, `src`, `src/**` and `src/*.rs` all
//! go stale when `src/a.rs` changes, `Cargo.toml` is the root manifest and not every crate's, and a value
//! identical to a changed path matches it. The reason names the declarations that matched and the paths they
//! matched (the first three of each, and the totals).
//!
//! # A base commit git could not read (0.39)
//! A cell that reaches git (a green cell with an `evidence_sha` whose code tree is not the current one) has a
//! base commit. When the base is not in the repository (`base_missing`: a shallow clone, a pruned commit) or
//! git cannot answer (`git_unavailable`: no `git`, past its deadline or its output limit, or a failure that is
//! neither yes nor no), the cell adds nothing, as before. The same goes for the later queries: the changed paths
//! (`git diff --name-only -z <base>..HEAD`) and the commits behind that git does not answer in time, or answers with a name that is
//! not UTF-8, make the cell `git_unavailable` (counted once, by `gate check` and `status` alike); a base that is there but not an ancestor of HEAD (`base_not_ancestor`) is computed as
//! `<base>..HEAD`, as before. [`Unresolvable`] counts the cells of each reason and names each with its record and the
//! commit, so `canon gate check` and `canon status` can say so: the verdicts, and the exit status, do not change.
//!
//! # Git is asked about all base commits at once (#374)
//! Where two or more base commits are to be asked about, `cat-file --batch-check` says which are commits and one
//! `rev-list --parents` of HEAD and those gives the graph in which canon counts what `merge-base --is-ancestor` and
//! `rev-list --count` would say of each. Every base the first call does not confirm, and every base where one of the two
//! fails, its deadline and its output limit included, is asked singly, so that `base_missing` and `git_unavailable` come
//! from the same questions whatever their number. Nothing is kept between commands.
//!
//! # What moved, for the list of `status` and `gate check` (0.70)
//! A scenario's cell the commits moved under is also held in parts ([`StaleCell`]): the changed paths its surfaces
//! matched, and the commits past the ceiling. The paths committed since the base of a cell past the ceiling are read
//! only when a list asks ([`looked`], [`GateContext::stale_cells`]), once for a base commit.
//!
//! # The commit a server judges (0.63)
//! With `CANON_CODE_COMMIT` ([`canon_store::code_commit`]) every `HEAD` above is that commit. A base commit that is not
//! there is judged as in local mode: the cell adds nothing and is counted as `base_missing`, so that a repository that
//! squashes and deletes branches does not turn red when it moves to a server. A server's clone lacks only what the code
//! host said it does not have: canon-server writes a record only once its commit is fetched and pinned, and an import
//! that gets no answer fails. Evidence git gives no answer for is `stale-evidence` with the reason [`GIT_UNAVAILABLE`],
//! which `canon gate check` reports as unverifiable, so that a failure never reads as green. That is not a missing process
//! step, so advisory mode does not let it pass, and it is no stale cell that `evidence-stale: warn` would only list. Evidence recorded on the code tree of the commit stays current whatever
//! became of its base, and a base that was squashed away but is there is judged as above.
//!
//! # A scenario no feature file declares (0.39)
//! A scenario cell whose scenario the corpus does not hold (the `.feature` file was deleted and `canon inventory sync`
//! tombstoned it, so it is no longer among the declared scenarios every other check starts from) is absent for the
//! gate: its old evidence is neither `stale-evidence` however many commits have passed, nor counted in [`Unresolvable`].
//! A corpus with no scenario at all is not read (an index not built), so no scenario is
//! judged absent from it, with one exception (0.40): a scenario whose tombstone was read
//! ([`GateContext::tombstoned_scenarios`]) is absent even when the corpus is empty, which is what deleting the last
//! `.feature` file leaves. A re-declared scenario is judged again.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use canon_model::path_glob::{Anchor, Glob};
use canon_model::{
    EvidenceRecord, EvidenceVerdict, ProjectId, RecordKind, Sha, validate_evidence_batch,
};
use canon_store::code_commit;
use canon_store::fold_latest_by_key;
use canon_store::git::{GitCall, GitError, NAMES_SHAPE};
use canon_store::partition::content_digest;
use chrono::{DateTime, Utc};

use crate::context::{GateCheck, GateContext};
use crate::coverage::CellSubject;
use crate::derived::Stamp;
use crate::failure_class::{FailureClass, Violation};
use crate::lint::options::{DEFAULT_MAX_COMMITS_BEHIND, DEFAULT_SURFACE_SCOPED};
use crate::lint::{At, Level, Options, RuleId, Settings};
use crate::spec_coverage::latest_scenario;

/// One (subject, role) cell's LATEST record's native staleness
/// signals, read directly off `ctx.evidence` (module doc) — no longer
/// a separate companion type. `raw` is the record's own
/// `serde_json::to_value` — the exact [`crate::PolicyResolution`] CEL
/// binding shape (`policy.rs` module doc), reused as-is for
/// `surface_scoped`/`max_commits_behind` evaluation. Only ever
/// constructed for a cell whose LATEST record's verdict is `Faithful`
/// — [`fold_latest_green_cells`] filters AFTER, never BEFORE, its
/// last-wins fold.
pub(crate) struct GreenCell {
    pub(crate) subject: String,
    /// The cell is a scenario's (not a task's).
    pub(crate) scenario: bool,
    pub(crate) scenario_id: Option<String>,
    pub(crate) project: Option<ProjectId>,
    pub(crate) evidence_sha: Option<Sha>,
    /// The code tree the record was written against (0.28 D7b).
    pub(crate) code_tree: Option<String>,
    pub(crate) surface_ref: Vec<String>,
    pub(crate) attachments: Vec<canon_model::EvidenceAttachment>,
    pub(crate) raw: serde_json::Value,
    /// The record's digest, the one its file name ends in.
    pub(crate) record: String,
    /// When the record was written: the policy of then judges it too.
    pub(crate) at: DateTime<Utc>,
}

impl GreenCell {
    /// The base commit git is asked about: none where the record names none, or where the code is what it was when the
    /// evidence was recorded (D7b): commits since then (docs, specs, briefs) did not move it, so no surface changed and
    /// the ceiling is not about code.
    pub(crate) fn asks_about(&self, code_tree: Option<&str>) -> Option<&Sha> {
        if self.code_tree.is_some() && self.code_tree.as_deref() == code_tree {
            return None;
        }
        self.evidence_sha.as_ref()
    }

    fn unread(&self, commit: &Sha, why: Unresolved) -> UnreadCell {
        UnreadCell {
            why,
            subject: self.subject.clone(),
            record: self.record.clone(),
            commit: commit.clone(),
        }
    }
}

/// One `ctx.evidence` record folded to its (subject, role) cell — the
/// input [`fold_latest_by_key`] (design D11/s21 D3,
/// `s38-evidence-bearing-memory`) folds to the
/// greatest-`(at, schema, digest)` winner per cell, mirroring
/// [`crate::ledger::latest_verdicts`]'s identical shape and total,
/// machine-independent tie-break.
struct Candidate<'a> {
    subject: String,
    role: Option<String>,
    at: DateTime<Utc>,
    /// The record's own `envelope.schema` — the equal-`at` generation
    /// discriminator, read off `record` rather than assumed.
    schema: u32,
    digest: String,
    /// The cell is a scenario's (not a task's).
    scenario: bool,
    record: &'a EvidenceRecord,
}

impl Candidate<'_> {
    /// The cell is a scenario's and that scenario is not declared any more: the corpus holds scenarios and none of
    /// them is this `(project_id, scenario_id)` (its `.feature` file was deleted and `canon inventory sync` dropped it,
    /// or it never was one). Every other check starts from the declared scenarios, so the gate treats it as absent and
    /// its old evidence is not judged: neither stale, nor counted among the cells whose base commit git could not read.
    /// A corpus with no scenario at all is not read (an index not built yet):
    /// nothing is known to be absent then, unless a tombstone for this very scenario was read (the last `.feature`
    /// file was deleted and synced: the tombstone is the fact, an empty list is not), and a record with no `project_id` names no scenario, so both are judged as before.
    fn of_an_undeclared_scenario(&self, ctx: &GateContext) -> bool {
        match (
            self.scenario,
            &self.record.project_id,
            &self.record.scenario_id,
        ) {
            (true, Some(project), Some(scenario)) => {
                latest_scenario(ctx, project, scenario).is_none()
                    && (!ctx.scenarios.is_empty()
                        || ctx
                            .tombstoned_scenarios
                            .contains(&(project.clone(), scenario.clone())))
            }
            _ => false,
        }
    }

    /// The cell is a scenario's and a closed change set that scenario aside (0.42): its old evidence is not judged.
    fn of_a_set_aside_scenario(&self, ctx: &GateContext) -> bool {
        match (
            self.scenario,
            &self.record.project_id,
            &self.record.scenario_id,
        ) {
            (true, Some(project), Some(scenario)) => ctx.set_aside.is_set_aside(project, scenario),
            _ => false,
        }
    }

    /// The cell is a scenario's and a committed `scenario_state` retired or superseded it (#219/#285).
    fn of_a_closed_scenario(&self, ctx: &GateContext) -> bool {
        match (
            self.scenario,
            &self.record.project_id,
            &self.record.scenario_id,
        ) {
            (true, Some(project), Some(scenario)) => ctx.is_scenario_closed(project, scenario),
            _ => false,
        }
    }
}

/// Folds `ctx.evidence` to the LATEST record per (subject, role) cell
/// FIRST — the exact last-wins-by-`(at, schema, digest)` discipline
/// [`crate::ledger::latest_verdicts`] applies, via the SAME hoisted
/// [`fold_latest_by_key`] (design D11/s21 D3) — THEN keeps only the
/// cells whose WINNING record's verdict is `Faithful`. Filtering out
/// non-`Faithful` records BEFORE the fold, instead of after, would let
/// an OLDER green record survive here even after a NEWER
/// `Divergent`/`NotApplicable` record for the SAME cell already
/// superseded it in the ledger's own last-wins read model — staleness
/// must only ever degrade the verdict the ledger ACTUALLY reports as
/// current for that cell, never a stale winner of its own that the
/// real ledger no longer agrees with (module doc's "Only the LATEST
/// verdict per cell is ever checked"). `ctx.evidence` already excludes
/// every content-malformed record (module doc) — no separate skip
/// logic needed here.
fn fold_latest_green_cells(ctx: &GateContext) -> Vec<GreenCell> {
    let stamps = ctx.evidence_index().stamps.iter().map(Option::as_ref);
    green_cells_of(ctx, ctx.evidence.iter().zip(stamps))
}

/// [`fold_latest_green_cells`] over `records`, each with its [`Stamp`], as if the ledger held no other evidence.
fn green_cells_of<'a>(
    ctx: &GateContext,
    records: impl Iterator<Item = (&'a EvidenceRecord, Option<&'a Stamp>)>,
) -> Vec<GreenCell> {
    // Every cell the record answers (`CellSubject::all_of`): a
    // task+scenario record's staleness degrades its scenario cell too.
    let candidates = records.flat_map(|(record, stamp)| {
        let role = record
            .envelope
            .actor
            .role
            .as_ref()
            .map(|r| r.as_str().to_string());
        // The record's digest is the one the shared stamp already holds.
        let digest = match stamp {
            Some(stamp) => stamp.digest.clone(),
            None => content_digest(&serde_json::to_value(record).unwrap_or_default()),
        };
        CellSubject::all_of(record).map(move |subject| Candidate {
            scenario: matches!(subject, CellSubject::Scenario(_)),
            subject: subject.as_str().to_string(),
            role: role.clone(),
            at: record.envelope.at,
            schema: record.envelope.schema,
            digest: digest.clone(),
            record,
        })
    });

    let faithful_by_role = fold_latest_by_key(
        candidates,
        |c| (c.subject.clone(), c.role.clone()),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .filter(|c| c.record.verification_verdict() == Some(EvidenceVerdict::Faithful))
    .filter(|c| {
        !c.of_an_undeclared_scenario(ctx)
            && !c.of_a_set_aside_scenario(ctx)
            && !c.of_a_closed_scenario(ctx)
    });

    // Across roles for the same subject, a newer passing record supersedes an older passing record
    // recorded under a different role (e.g. `orchestrator` followed by `implementer`).
    fold_latest_by_key(
        faithful_by_role,
        |c| c.subject.clone(),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .map(|c| GreenCell {
        subject: c.subject,
        scenario: c.scenario,
        scenario_id: c
            .record
            .scenario_id
            .as_ref()
            .map(|id| id.as_str().to_string()),
        project: c.record.project_id.clone(),
        evidence_sha: c.record.evidence_sha.clone(),
        code_tree: c.record.code_tree.clone(),
        surface_ref: c.record.surface_ref.clone(),
        attachments: c.record.attachments.clone(),
        raw: serde_json::to_value(c.record).unwrap_or(serde_json::Value::Null),
        record: c.digest,
        at: c.at,
    })
    .collect()
}

/// Why the base commit of a cell could not be read (module doc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unresolved {
    /// The base commit is not in this repository.
    BaseMissing,
    /// It is there, but not an ancestor of HEAD.
    BaseNotAncestor,
    /// Git did not answer: it did not start, ran past its deadline, or wrote what could not be read.
    GitUnavailable,
}

impl Unresolved {
    /// The name the reports use.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BaseMissing => "base_missing",
            Self::BaseNotAncestor => "base_not_ancestor",
            Self::GitUnavailable => "git_unavailable",
        }
    }
}

/// The reason of the violation of evidence git gave the server no answer for (module doc).
pub const GIT_UNAVAILABLE: &str = Unresolved::GitUnavailable.as_str();

/// How many cells a text names before it counts the rest.
const SHOWN: usize = 3;

/// One cell whose base commit git could not read: which record of what names which commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadCell {
    pub why: Unresolved,
    pub subject: String,
    /// The record's digest, the one its file name ends in.
    pub record: String,
    /// The commit the record names.
    pub commit: Sha,
}

impl UnreadCell {
    fn named(&self) -> String {
        let commit = self.commit.as_str();
        format!(
            "`{}` (record {}, commit {})",
            self.subject,
            self.record,
            commit.get(..8).unwrap_or(commit)
        )
    }
}

/// The cells of passing evidence whose base commit git could not read, counted by reason (module doc).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unresolvable {
    pub base_missing: usize,
    pub base_not_ancestor: usize,
    pub git_unavailable: usize,
    /// The repository is a shallow clone.
    pub shallow: bool,
    /// Each cell counted: by reason in the order of [`Unresolved`], then by subject.
    pub cells: Vec<UnreadCell>,
}

impl Unresolvable {
    /// Nothing unread: what `evidence-stale: off` reports, having read nothing.
    pub const fn none() -> Self {
        Self {
            base_missing: 0,
            base_not_ancestor: 0,
            git_unavailable: 0,
            shallow: false,
            cells: Vec::new(),
        }
    }

    fn counted(mut cells: Vec<UnreadCell>, shallow: bool) -> Self {
        cells.sort_by(|a, b| {
            (a.why as u8, &a.subject, &a.record).cmp(&(b.why as u8, &b.subject, &b.record))
        });
        let mut counted = Self {
            shallow,
            ..Self::none()
        };
        for cell in &cells {
            match cell.why {
                Unresolved::BaseMissing => counted.base_missing += 1,
                Unresolved::BaseNotAncestor => counted.base_not_ancestor += 1,
                Unresolved::GitUnavailable => counted.git_unavailable += 1,
            }
        }
        counted.cells = cells;
        counted
    }

    /// These cells, each with the digest of its record's line in the ledger of `ctx`, for the sentences that name a record.
    /// [`fold_latest_green_cells`] knows a record by the digest of its typed fields, and a line may hold more members than
    /// those (`evidence`, `evidence_note`): no line has the former. It reads every line, so a caller that judges records one
    /// at a time and names none does not ask for it.
    pub fn named(&self, ctx: &GateContext) -> Self {
        if self.is_empty() {
            return self.clone();
        }
        let mut cells = self.cells.clone();
        name_by_line(ctx, &mut cells);
        Self::counted(cells, self.shallow)
    }

    /// The cells of the subjects `keep` takes, counted alone.
    pub fn of(&self, keep: impl Fn(&str) -> bool) -> Self {
        let cells = self.cells.iter().filter(|cell| keep(&cell.subject));
        Self::counted(cells.cloned().collect(), self.shallow)
    }

    /// The cells counted, whatever the reason.
    pub const fn total(&self) -> usize {
        self.base_missing + self.base_not_ancestor + self.git_unavailable
    }

    /// Whether no cell is counted: nothing is said.
    pub const fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// The cells of each reason, the ones that are counted, in the order of [`Unresolved`].
    pub fn reasons(&self) -> Vec<(Unresolved, usize)> {
        [
            (Unresolved::BaseMissing, self.base_missing),
            (Unresolved::BaseNotAncestor, self.base_not_ancestor),
            (Unresolved::GitUnavailable, self.git_unavailable),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .collect()
    }

    /// The lines under the advisory of `canon gate check`: the cells of each reason, then every cell.
    pub fn items(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .reasons()
            .iter()
            .map(|(reason, count)| format!("{}: {count} cell(s)", reason.as_str()))
            .collect();
        lines.extend(self.cells.iter().map(|cell| {
            format!(
                "{}: {} record {} commit {}",
                cell.why.as_str(),
                cell.subject,
                cell.record,
                cell.commit
            )
        }));
        lines
    }

    /// The sentence `canon gate check` (its advisory) and `canon status` (its warning) both say. It names each cell's
    /// subject, record and commit, so that a commit that never existed can be told from one deleted with its branch: the
    /// first three and how many more, or with `every` all of them.
    pub fn message(&self, every: bool) -> String {
        let reasons = self
            .reasons()
            .iter()
            .map(|(reason, count)| format!("{} {count}", reason.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let shown = if every { self.cells.len() } else { SHOWN };
        let named = self
            .cells
            .iter()
            .take(shown)
            .map(UnreadCell::named)
            .collect::<Vec<_>>()
            .join(", ");
        let more = match self.cells.len().saturating_sub(shown) {
            0 => String::new(),
            more => format!(", and {more} more"),
        };
        let hint = if self.shallow {
            " This is a shallow clone: run `git fetch --unshallow` to read the base commits."
        } else {
            ""
        };
        // A server judges a named commit: there, what git gave no answer about is stale, and the rest is as everywhere.
        let verdicts = match code_commit::named().map(|_| self.git_unavailable) {
            None | Some(0) => "Their verdicts are unchanged.",
            Some(unavailable) if unavailable == self.total() => "They count as stale.",
            Some(_) => {
                "Those of git_unavailable count as stale; the verdicts of the others are unchanged."
            }
        };
        format!(
            "{} (subject, role) cell(s) of passing evidence could not be checked against their base commit ({reasons}): {named}{more}.{hint} {verdicts}",
            self.total()
        )
    }
}

/// What the staleness check found: the violations, and what it could not check.
#[derive(Debug, Default)]
pub struct Staleness {
    /// Every cell the commits moved under by the limits in force, whatever the level of `evidence-stale`: first the ones git
    /// gave no answer about, then those of the rule at `error`, those of it at a lower level, and last the cells the rule
    /// passes over, which only the risk check asks about.
    pub violations: Vec<Violation>,
    /// How many of [`Self::violations`] git gave no answer about: they block at every level but `off`.
    pub unanswered: usize,
    /// How many block: those, and the ones at `error`.
    pub blocking: usize,
    /// How many the rule says anything about.
    pub told: usize,
    pub unresolvable: Unresolvable,
    /// The scenarios' cells the commits moved under, in parts.
    stale: Vec<StaleCell>,
    /// The changed paths the judgement read, by base commit.
    changed: HashMap<String, Option<Vec<String>>>,
}

impl Staleness {
    pub(crate) fn from_parts(
        violations: Vec<Violation>,
        unanswered: usize,
        blocking: usize,
        told: usize,
        unresolvable: Unresolvable,
        stale: Vec<StaleCell>,
    ) -> Self {
        Self {
            violations,
            unanswered,
            blocking,
            told,
            unresolvable,
            stale,
            changed: HashMap::new(),
        }
    }
}

/// A scenario's cell the commits moved under (0.70): what its violation says, in parts.
#[derive(Debug, Clone)]
pub struct StaleCell {
    pub scenario: String,
    pub project: Option<ProjectId>,
    /// The commit of the evidence.
    pub commit: Sha,
    /// The changed paths its declared surfaces matched; empty when none did.
    pub surface: Vec<String>,
    /// Set when the commits since are more than the ceiling.
    pub behind: Option<Behind>,
    /// Set when a bound test failed, was skipped, or was missing in the latest default-branch `ci_run`.
    pub ci_run: Option<String>,
    /// The level the cell is told at.
    pub level: Level,
}

/// How far the commit of a cell is behind HEAD, past its ceiling.
#[derive(Debug, Clone)]
pub struct Behind {
    pub commits: u32,
    pub max: u32,
    /// The paths committed since the base, sorted; `None` when git did not say, and until a list asks.
    pub paths: Option<Arc<[String]>>,
}

/// Gives each cell past its ceiling the paths committed since its base: what `known` holds from the judgement, or one
/// reading for a base commit.
fn read_committed(
    repo: &Path,
    cells: &mut [StaleCell],
    known: &HashMap<String, Option<Vec<String>>>,
    memo: &mut GitMemo,
) {
    let mut read: HashMap<Sha, Option<Arc<[String]>>> = HashMap::new();
    for cell in cells {
        let Some(behind) = &mut cell.behind else {
            continue;
        };
        if let Some(paths) = read.get(&cell.commit) {
            behind.paths.clone_from(paths);
            continue;
        }
        let sha = cell.commit.as_str();
        behind.paths = match known.get(sha) {
            Some(paths) => paths.as_deref().map(Arc::from),
            None => memo.changed_files_since(repo, sha).map(Arc::from),
        };
        // the next cells of this commit share the list
        read.insert(cell.commit.clone(), behind.paths.clone());
    }
}

/// What git says of a base commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    Ancestor,
    NotAncestor,
    Missing,
    Unavailable,
}

/// A question git answers yes or no with its exit status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    Yes,
    No,
    Unanswered,
}

/// Memoized `git` subprocess boundary (staleness.md §3.3: "5k+ ledger
/// records share ~15 unique `app_sha`s ... one fork per unique query,
/// not per ledger row") — process-lifetime-per-`run()`-call, keyed by
/// the exact `(subcommand, sha)` pair; swallows every failure to
/// `None`, never panics (module doc's "unresolvable" third state).
///
/// A query git did not answer in time, or answered with more than the output limit
/// ([`canon_store::git::GitError::is_stopped`]), is `None`, and so is every later query of the run: one stuck git
/// is not asked again for each commit of the ledger (0.39). The next `gate check` asks afresh.
#[derive(Debug, Default)]
pub(crate) struct GitMemo {
    changed: HashMap<String, Option<Vec<String>>>,
    behind: HashMap<String, Option<u32>>,
    base: HashMap<String, Base>,
    shallow: Option<bool>,
    stopped: bool,
}

impl GitMemo {
    /// Asks git in two calls about all of `bases` at once, and keeps what [`Self::base`] and [`Self::commits_behind`]
    /// would be told of each. The batch is believed only where it says that an id is a commit: every other base, and
    /// every base where one of the two calls fails, is left to be asked singly. One base alone is asked singly too: that
    /// walks its range, not the whole history.
    fn prefill<'a>(&mut self, repo: &Path, bases: impl Iterator<Item = &'a str>) {
        if self.stopped {
            return;
        }
        let asked: BTreeSet<&str> = bases.filter(|sha| !self.base.contains_key(*sha)).collect();
        if asked.len() < 2 {
            return;
        }
        let head = code_commit::head();
        let names: String = std::iter::once(head)
            .chain(asked.iter().copied())
            .map(|name| format!("{name}^{{commit}}\n"))
            .collect();
        let Some(said) = batch(repo, &["cat-file", "--batch-check"], &names) else {
            return;
        };
        let said: Vec<Option<&str>> = said.lines().map(commit_of).collect();
        // one line for each name, the head's first
        let [Some(head), ids @ ..] = said.as_slice() else {
            return;
        };
        if ids.len() != asked.len() {
            return;
        }
        let there: Vec<(&str, &str)> = asked
            .iter()
            .zip(ids)
            .filter_map(|(sha, id)| Some((*sha, (*id)?)))
            .collect();
        if there.is_empty() {
            return;
        }
        let tips: String = std::iter::once(*head)
            .chain(there.iter().map(|(_, id)| *id))
            .map(|id| format!("{id}\n"))
            .collect();
        let walk = ["rev-list", "--topo-order", "--parents", "--stdin"];
        let Some(graph) = batch(repo, &walk, &tips) else {
            return;
        };
        for (sha, base, behind) in standing(&graph, head, &there) {
            self.base.insert(sha.to_string(), base);
            self.behind.insert(sha.to_string(), Some(behind));
        }
    }

    /// The paths that changed since `sha`, sorted.
    pub(crate) fn changed_files_since(&mut self, repo: &Path, sha: &str) -> Option<&[String]> {
        if !self.changed.contains_key(sha) {
            let answer = self.git_diff_names(repo, sha);
            self.changed.insert(sha.to_string(), answer);
        }
        self.changed[sha].as_deref()
    }

    fn commits_behind(&mut self, repo: &Path, sha: &str) -> Option<u32> {
        if !self.behind.contains_key(sha) {
            let answer = self.git_rev_list_count(repo, sha);
            self.behind.insert(sha.to_string(), answer);
        }
        self.behind[sha]
    }

    /// Where the base commit `sha` stands against HEAD: where [`Self::prefill`] did not say, two questions, asked once
    /// for a commit however many cells have it as their base.
    fn base(&mut self, repo: &Path, sha: &str) -> Base {
        if let Some(&known) = self.base.get(sha) {
            return known;
        }
        let ancestor = ["merge-base", "--is-ancestor", sha, code_commit::head()];
        let found = match self.probe(|| commit_is_here(repo, sha)) {
            Probe::Yes => match self.probe(|| asked(repo, &ancestor)) {
                Probe::Yes => Base::Ancestor,
                Probe::No => Base::NotAncestor,
                Probe::Unanswered => Base::Unavailable,
            },
            Probe::No => Base::Missing,
            Probe::Unanswered => Base::Unavailable,
        };
        self.base.insert(sha.to_string(), found);
        found
    }

    /// A question of [`asked`], unless git has stopped answering.
    fn probe(&mut self, question: impl FnOnce() -> Result<bool, GitError>) -> Probe {
        if self.stopped {
            return Probe::Unanswered;
        }
        match question() {
            Ok(true) => Probe::Yes,
            Ok(false) => Probe::No,
            Err(error) => {
                self.stopped = error.is_stopped();
                Probe::Unanswered
            }
        }
    }

    /// Whether the repository is a shallow clone, asked when a report needs it.
    fn shallow(&mut self, repo: &Path) -> bool {
        if let Some(known) = self.shallow {
            return known;
        }
        let shallow = self
            .run_git(repo, &["rev-parse", "--is-shallow-repository"])
            .is_some_and(|out| out.trim() == "true");
        self.shallow = Some(shallow);
        shallow
    }

    /// The ONE subprocess boundary this module ever crosses — swallows
    /// every failure (missing binary, unresolvable sha, non-zero exit,
    /// invalid UTF-8, past the deadline or the output limit) into `None`,
    /// never raises (staleness.md §3.3/`_git`; module doc's
    /// "unresolvable" third state).
    fn run_git(&mut self, repo: &Path, args: &[&str]) -> Option<String> {
        if self.stopped {
            return None;
        }
        #[cfg(test)]
        tests::ASKED.with_borrow_mut(|asked| asked.push(args.join(" ")));
        match GitCall::new(repo).args(args).run() {
            Ok(output) => String::from_utf8(output.stdout).ok(),
            Err(error) => {
                self.stopped = error.is_stopped();
                None
            }
        }
    }

    /// The precise tier: `git diff --name-only -z --no-renames --ignore-submodules=none <sha>..HEAD`
    /// (staleness.md §3.1/§6, `_changed_files_since` +
    /// `_git_diff_touches`). `-z` names a file as it is, whatever its characters.
    fn git_diff_names(&mut self, repo: &Path, sha: &str) -> Option<Vec<String>> {
        let range = format!("{sha}..{}", code_commit::head());
        let mut args = vec!["diff", "--name-only", "-z", "--no-renames"];
        args.extend(NAMES_SHAPE);
        args.push(&range);
        let out = self.run_git(repo, &args)?;
        let mut names: Vec<String> = out
            .split('\0')
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        names.sort_unstable();
        names.dedup();
        Some(names)
    }

    /// The coarse tier: `git rev-list --count <sha>..HEAD` (staleness.md
    /// §3.1, the `max_commits_behind` ceiling's own git query).
    fn git_rev_list_count(&mut self, repo: &Path, sha: &str) -> Option<u32> {
        let range = format!("{sha}..{}", code_commit::head());
        let out = self.run_git(repo, &["rev-list", "--count", &range])?;
        out.trim().parse().ok()
    }
}

/// A call whose answer is its exit status: zero is yes, one is no, anything else (git did not start, ran out of time or
/// size, or failed for a reason that is not the question) is no answer. No remote is asked.
fn asked(repo: &Path, args: &[&str]) -> Result<bool, GitError> {
    #[cfg(test)]
    tests::ASKED.with_borrow_mut(|asked| asked.push(args.join(" ")));
    match GitCall::new(repo).args(args).no_lazy_fetch().run() {
        Ok(_) => Ok(true),
        Err(GitError::Exit { code: Some(1), .. }) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Whether this clone holds the commit `sha`. A partial clone asks its remote for none it lacks, so it answers as a full
/// one does.
///
/// # Errors
/// Git gave no answer.
pub fn commit_is_here(repo: &Path, sha: &str) -> Result<bool, GitError> {
    let commit = format!("{sha}^{{commit}}");
    asked(repo, &["rev-parse", "--verify", "--quiet", &commit])
}

/// One call of [`GitMemo::prefill`]: what it wrote, when it succeeded. Whatever else it did says nothing: the batch is
/// more work than a single question, and one that ran out of time or size does not show that those would.
fn batch(repo: &Path, args: &[&str], stdin: &str) -> Option<String> {
    #[cfg(test)]
    tests::ASKED.with_borrow_mut(|asked| asked.push(args.join(" ")));
    let call = GitCall::new(repo).args(args).stdin(stdin.as_bytes());
    let output = call.no_lazy_fetch().run().ok()?;
    String::from_utf8(output.stdout).ok()
}

/// The id a line of `cat-file --batch-check` says is a commit, `<id> commit <size>`; nothing of any other line.
fn commit_of(line: &str) -> Option<&str> {
    let mut words = line.split(' ');
    let id = words.next()?;
    let commit = words.next() == Some("commit") && words.next().is_some() && words.next().is_none();
    (commit && matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then_some(id)
}

/// Where each base of `there` (as its record names it, and its id) stands against `head`: whether it is its ancestor, as
/// `merge-base --is-ancestor` says it, and how many commits `<base>..<head>` has, as `rev-list --count` says it. `graph`
/// is `rev-list --topo-order --parents` of the head and the bases, each commit before its parents. A base whose commit
/// has no line in the graph is left out, and every base where the head or a parent has none.
fn standing<'a>(graph: &str, head: &str, there: &[(&'a str, &str)]) -> Vec<(&'a str, Base, u32)> {
    // bit `i` of a commit: base `i` reaches it; the bit after those of the bases: the head does
    let heads = there.len();
    let mut tips: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, id) in there.iter().map(|(_, id)| *id).chain([head]).enumerate() {
        tips.entry(id).or_default().push(i);
    }
    let none = vec![0_u64; heads / 64 + 1];
    let bit = |i: usize| (i / 64, 1_u64 << (i % 64));
    // of each tip that has a line: whether the head reaches it
    let mut by_head: Vec<Option<bool>> = vec![None; heads + 1];
    let mut behind = vec![0_u32; heads];
    let mut reached: HashMap<&str, Vec<u64>> = HashMap::new();
    for line in graph.lines() {
        let mut ids = line.split(' ');
        let Some(commit) = ids.next() else {
            continue;
        };
        let mut from = reached.remove(commit).unwrap_or_else(|| none.clone());
        let own = tips.get(commit).map_or(&[][..], Vec::as_slice);
        for &i in own {
            let (word, mask) = bit(i);
            from[word] |= mask;
        }
        let (word, mask) = bit(heads);
        let of_head = from[word] & mask != 0;
        for &i in own {
            by_head[i] = Some(of_head);
        }
        if of_head {
            // the bases that do not reach this commit have it in `<base>..<head>`
            for (word, set) in from.iter().enumerate() {
                let first = word * 64;
                let bases = heads.saturating_sub(first);
                let mut not = !set
                    & if bases < 64 {
                        (1 << bases) - 1
                    } else {
                        u64::MAX
                    };
                while not != 0 {
                    behind[first + not.trailing_zeros() as usize] += 1;
                    not &= not - 1;
                }
            }
        }
        for parent in ids {
            let held = reached.entry(parent).or_insert_with(|| none.clone());
            for (held, from) in held.iter_mut().zip(&from) {
                *held |= from;
            }
        }
    }
    // a parent without a line: git left out a commit it cannot read, which git 2.53 calls a success
    if by_head[heads].is_none() || !reached.is_empty() {
        return Vec::new();
    }
    there
        .iter()
        .zip(by_head)
        .zip(behind)
        .filter_map(|((&(sha, _), by_head), behind)| {
            let base = if by_head? {
                Base::Ancestor
            } else {
                Base::NotAncestor
            };
            Some((sha, base, behind))
        })
        .collect()
}

/// What the declarations of a cell matched among the changed paths.
pub(crate) struct Matched<'a> {
    pub(crate) declared: Vec<&'a str>,
    pub(crate) paths: Vec<&'a str>,
}

/// The declarations among `declared` (never an `effect:`) that match a changed path, and the changed paths they
/// match: a declaration is a pattern from the root ([`Anchor::Root`]), and a value identical to a path matches it.
pub(crate) fn match_surface<'a>(declared: &'a [String], changed: &'a [String]) -> Matched<'a> {
    let mut hit = vec![false; changed.len()];
    let mut matched = Matched {
        declared: Vec::new(),
        paths: Vec::new(),
    };
    for declaration in declared
        .iter()
        .filter(|value| !value.starts_with("effect:"))
    {
        let glob = Glob::new(declaration, Anchor::Root);
        let mut any = false;
        for (i, path) in changed.iter().enumerate() {
            if path == declaration || glob.matches(path) {
                hit[i] = true;
                any = true;
            }
        }
        if any {
            matched.declared.push(declaration);
        }
    }
    matched.paths = changed
        .iter()
        .zip(&hit)
        .filter(|(_, hit)| **hit)
        .map(|(path, _)| path.as_str())
        .collect();
    matched
}

/// `items`, the first [`SHOWN`] of them in backticks and how many more.
pub(crate) fn first_of(items: &[&str]) -> String {
    let shown = items
        .iter()
        .take(SHOWN)
        .map(|item| format!("`{item}`"))
        .collect::<Vec<_>>()
        .join(", ");
    match items.len().checked_sub(SHOWN).filter(|more| *more > 0) {
        Some(more) => format!("{shown} and {more} more"),
        None => shown,
    }
}

/// The staleness [`crate::GateCheck`] (D4) — see module doc for the
/// two-tier decision and the native `evidence_sha`/`surface_ref`
/// fields.
#[derive(Debug)]
pub struct StalenessCheck;

impl GateCheck for StalenessCheck {
    fn name(&self) -> &'static str {
        "staleness"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        let mut violations = ctx.staleness_violations().to_vec();
        violations.extend_from_slice(ctx.staleness_advisories());
        // Whatever `evidence-stale` says, evidence of other steps than the scenario has now is stale (0.68).
        let statuses = crate::asked::statuses(ctx);
        violations.extend(crate::freshness::text_violations(
            ctx,
            crate::spec_coverage::latest_scenarios(ctx),
            "",
            |settings, scenario| {
                let status = crate::asked::status_of(&statuses, scenario);
                crate::asked::asks(settings, RuleId::EVIDENCE_STEPS, scenario, status)
            },
        ));
        violations.extend(crate::formal_check::model_digest_violations(ctx));
        violations
    }
}
/// What [`StalenessCheck`] reports for `ctx`. Callers go through
/// [`GateContext::staleness_violations`] and [`GateContext::staleness_unresolvable`], which hold the result for the
/// command: the staleness check, the risk check and the reports of what could not be read share it.
pub(crate) fn compute(ctx: &GateContext) -> Staleness {
    let cells = fold_latest_green_cells(ctx);
    let judge = |memo: &mut GitMemo| evaluate(ctx, &cells, ctx.code_tree.as_deref(), memo);
    // a read that judges records one at a time keeps one memo for all of them ([`GateContext::standing_alone`])
    if let Some(kept) = ctx.derived.git.get() {
        judge(&mut kept.lock().unwrap_or_else(PoisonError::into_inner))
    } else {
        let mut memo = GitMemo::default();
        let mut found = judge(&mut memo);
        found.changed = memo.changed;
        found
    }
}

/// What a record of passing evidence says of the code, judged alone ([`GateContext::standing_alone`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Current,
    Stale,
    /// Its base commit could not be read, or git gave no answer about it.
    Unknown,
}

impl GateContext {
    /// Where `record` stands against the code whose tree is `code_tree`, as if the ledger held no other evidence: what
    /// [`Self::staleness_violations`] and [`Self::staleness_unresolvable`] would say of it. For a read that judges the
    /// records one at a time: nothing the context derives from its corpus is derived again for one, and git is asked
    /// nothing twice.
    pub fn standing_alone(&self, record: &EvidenceRecord, code_tree: Option<&str>) -> Standing {
        if !self.asks_about_commits() {
            return Standing::Current;
        }
        let stamp = Stamp::of(record);
        let cells = green_cells_of(self, std::iter::once((record, stamp.as_ref())));
        let mut memo = self
            .answers_about_all_bases()
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let found = evaluate(self, &cells, code_tree, &mut memo);
        // what git gave no answer about is not known to be stale
        if found.blocking > found.unanswered {
            Standing::Stale
        } else if found.unresolvable.is_empty() {
            Standing::Current
        } else {
            Standing::Unknown
        }
    }

    /// Every answer of git's to a read that judges the records one at a time. The first call asks git at once about the
    /// base commits of all passing evidence.
    fn answers_about_all_bases(&self) -> &Mutex<GitMemo> {
        self.derived.git.get_or_init(|| {
            let mut memo = GitMemo::default();
            let passing = self
                .evidence
                .iter()
                .filter(|record| record.verification_verdict() == Some(EvidenceVerdict::Faithful));
            let bases = passing.filter_map(|record| record.evidence_sha.as_ref());
            memo.prefill(&self.ctx.repo, bases.map(Sha::as_str));
            Mutex::new(memo)
        })
    }
}

/// The cells whose base commit git could not read, without the violations: `canon status` says what `canon gate
/// check` does. With `listed`, also the scenarios' cells the commits moved under, as [`GateContext::stale_cells`]
/// gives them. `code_tree` is the code tree now (the one `canon gate check` sets on its context); it is asked for
/// only when a cell is unread or, for a list, stale without it, since a cell whose record's code tree is the current
/// one never reaches git.
pub fn looked(
    ctx: &GateContext,
    code_tree: impl FnOnce() -> Option<String>,
    listed: bool,
) -> (Unresolvable, Vec<StaleCell>) {
    // `off` asks git nothing, here and in `canon gate check` alike.
    if !ctx.asks_about_commits() {
        return (Unresolvable::none(), Vec::new());
    }
    let cells = fold_latest_green_cells(ctx);
    // The look with the code tree asks git nothing this one asked.
    let mut memo = GitMemo::default();
    let without = evaluate(ctx, &cells, None, &mut memo);
    if without.unresolvable.is_empty() && (!listed || without.stale.is_empty()) {
        return (without.unresolvable, Vec::new());
    }
    if memo.stopped {
        // A git that ran out of time may answer the second look.
        memo = GitMemo::default();
    }
    let mut found = evaluate(ctx, &cells, code_tree().as_deref(), &mut memo);
    if listed {
        read_committed(&ctx.ctx.repo, &mut found.stale, &HashMap::new(), &mut memo);
    } else {
        found.stale.clear();
    }
    (found.unresolvable, found.stale)
}

impl GateContext {
    /// Whether CI-run-based staleness (`ci-run-stale`) governs this repository instead of
    /// `max_commits_behind`: active when the rule is not `off` and either at least one
    /// Whether `ci-run-stale` is explicitly configured and active (level != `off`) in policy.
    pub fn ci_run_staleness_active(&self) -> bool {
        self.policy.lint.now(RuleId::CI_RUN_STALE).level != Level::Off
            && self.policy.lint.is_written(RuleId::CI_RUN_STALE)
    }

    /// Whether `evidence-stale` or `ci-run-stale` is on. At `off` git is asked nothing.
    pub fn asks_about_commits(&self) -> bool {
        self.policy.lint.now(RuleId::EVIDENCE_STALE).level != Level::Off
            || self.ci_run_staleness_active()
    }

    /// The scenarios' cells the commits moved under (0.70), for the list of `canon gate check`, at whatever level. None at
    /// `off`, which reads nothing. Of the scenarios `keep`
    /// does not take, nothing is read and none is given.
    pub fn stale_cells(&self, keep: impl Fn(&str) -> bool) -> Vec<StaleCell> {
        if !self.asks_about_commits() {
            return Vec::new();
        }
        let found = self.staleness();
        let mut cells: Vec<StaleCell> = found
            .stale
            .iter()
            .filter(|cell| keep(&cell.scenario))
            .cloned()
            .collect();
        read_committed(
            &self.ctx.repo,
            &mut cells,
            &found.changed,
            &mut GitMemo::default(),
        );
        cells
    }
}

/// Whether `violation` says that git gave no answer, so that it is not known whether the evidence still holds.
pub fn is_unanswered(violation: &Violation) -> bool {
    violation.reason.as_deref() == Some(GIT_UNAVAILABLE)
}

/// What a server says of a cell git gave it no answer about; nothing in local mode, where such a cell keeps its verdict
/// (module doc).
fn unread_violation(subject: &str, base: &Sha) -> Option<Violation> {
    let judged = code_commit::named()?;
    let detail = format!(
        "git gave no answer about commit {base} of the evidence, so it is not known whether it still holds at {judged}; run the check again"
    );
    Some(Violation::new(FailureClass::StaleEvidence, subject, detail).with_reason(GIT_UNAVAILABLE))
}

/// Gives each cell the digest of its record's line.
fn name_by_line(ctx: &GateContext, unread: &mut [UnreadCell]) {
    // the context was loaded from this read, so it is there
    let Ok(read) = ctx.records().ledger(RecordKind::Evidence) else {
        return;
    };
    let commits: HashSet<&str> = unread.iter().map(|cell| cell.commit.as_str()).collect();
    let mut names: HashMap<String, String> = HashMap::new();
    for raw in &read.records {
        let named = raw.0["evidence_sha"].as_str();
        if !named.is_some_and(|commit| commits.contains(commit)) {
            continue;
        }
        let (records, _) = validate_evidence_batch(std::slice::from_ref(raw));
        for record in records {
            if let Ok(typed) = serde_json::to_value(&record) {
                names.insert(content_digest(&typed), content_digest(&raw.0));
            }
        }
    }
    for cell in unread {
        if let Some(name) = names.get(&cell.record) {
            cell.record.clone_from(name);
        }
    }
}

/// What `evidence-stale` asks of one record under one policy.
struct Asks {
    surface_scoped: bool,
    max_commits_behind: u32,
}

impl Asks {
    /// The options of `settings` for the record `raw`; one whose predicate does not evaluate has its default.
    fn of(settings: &Settings, raw: &serde_json::Value, now: DateTime<Utc>) -> Self {
        let mut asks = Self {
            surface_scoped: DEFAULT_SURFACE_SCOPED,
            max_commits_behind: DEFAULT_MAX_COMMITS_BEHIND,
        };
        if let Options::Stale {
            max_commits_behind,
            surface_scoped,
        } = &settings.rule(RuleId::EVIDENCE_STALE).options
        {
            if let Ok(scoped) = surface_scoped.resolve(raw, now) {
                asks.surface_scoped = scoped;
            }
            if let Ok(max) = max_commits_behind.resolve(raw, now) {
                asks.max_commits_behind = max;
            }
        }
        asks
    }
}

/// The staleness of `cells`, the green ones of `ctx`, as of `code_tree` (the code now, `None` when unknown), and the cells whose
/// base commit could not be read, or whose changed paths or commits behind git could not answer.
fn evaluate(
    ctx: &GateContext,
    cells: &[GreenCell],
    code_tree: Option<&str>,
    memo: &mut GitMemo,
) -> Staleness {
    if ctx.ci_run_staleness_active() {
        return crate::ci_run_staleness::evaluate_ci_run_staleness(ctx, cells, code_tree, memo);
    }
    let repo = &ctx.ctx.repo;
    let lint = &ctx.policy.lint;
    let mut violations = Vec::new();
    let mut unread: Vec<UnreadCell> = Vec::new();
    let mut stale: Vec<StaleCell> = Vec::new();
    let bases = cells.iter().filter_map(|cell| cell.asks_about(code_tree));
    memo.prefill(repo, bases.map(Sha::as_str));

    for cell in cells {
        // Without a base commit neither tier has a starting ref to
        // query: unresolvable, never assumed stale (module doc).
        let Some(sha) = cell.asks_about(code_tree) else {
            continue;
        };

        let base = memo.base(repo, sha.as_str());
        match base {
            // Nothing to compare: as it always was, the cell adds nothing.
            Base::Missing => {
                unread.push(cell.unread(sha, Unresolved::BaseMissing));
                continue;
            }
            Base::Unavailable => {
                unread.push(cell.unread(sha, Unresolved::GitUnavailable));
                violations.extend(unread_violation(&cell.subject, sha));
                continue;
            }
            // Computed as `<base>..HEAD`, as it always was.
            Base::NotAncestor => unread.push(cell.unread(sha, Unresolved::BaseNotAncestor)),
            Base::Ancestor => {}
        }
        // A cell is counted once: a base that is not an ancestor and a range git cannot answer is one `git_unavailable` cell.
        let not_ancestor_at = (base == Base::NotAncestor).then(|| unread.len() - 1);
        let mut unanswered = false;

        let mut reasons: Vec<String> = Vec::new();
        let mut surface: Vec<String> = Vec::new();
        let mut behind = None;

        let asks = Asks::of(lint.settings_at(At::Now), &cell.raw, ctx.now);
        // What was in force when the record was written is asked about the same answers of git's.
        let then = Asks::of(lint.settings_at(At::Record(cell.at)), &cell.raw, ctx.now);
        let mut moved = false;
        if (asks.surface_scoped || then.surface_scoped) && !cell.surface_ref.is_empty() {
            // `None` (unresolvable diff query) contributes nothing
            // to this tier — never assumed stale.
            let changed = memo.changed_files_since(repo, sha.as_str());
            unanswered |= asks.surface_scoped && changed.is_none();
            if let Some(changed) = changed {
                let matched = match_surface(&cell.surface_ref, changed);
                moved = !matched.paths.is_empty();
                if moved && asks.surface_scoped {
                    reasons.push(format!(
                        "a declared surface changed since {sha}: {} declared surface ref(s) matched {} changed path(s) — declared {}; changed {}",
                        matched.declared.len(),
                        matched.paths.len(),
                        first_of(&matched.declared),
                        first_of(&matched.paths)
                    ));
                    surface = matched.paths.into_iter().map(str::to_string).collect();
                }
            }
        }

        // The ceiling is an UNCONDITIONAL backstop (module doc) —
        // it always runs, even when the precise diff above came
        // back clean.
        let commits_behind = memo.commits_behind(repo, sha.as_str());
        unanswered |= commits_behind.is_none();
        if let Some(commits_behind) = commits_behind {
            let ceiling = asks.max_commits_behind;
            if commits_behind > ceiling {
                reasons.push(format!(
                    "{commits_behind} commits behind HEAD (max_commits_behind={ceiling})"
                ));
                behind = Some(Behind {
                    commits: commits_behind,
                    max: ceiling,
                    paths: None,
                });
            }
        }

        if unanswered {
            violations.extend(unread_violation(&cell.subject, sha));
            match not_ancestor_at {
                Some(at) => unread[at].why = Unresolved::GitUnavailable,
                None => unread.push(cell.unread(sha, Unresolved::GitUnavailable)),
            }
        }

        if !reasons.is_empty() {
            let level = ctx.lint(
                RuleId::EVIDENCE_STALE,
                || At::Record(cell.at),
                &cell.subject,
                |settings| {
                    let asks = Asks::of(settings, &cell.raw, ctx.now);
                    asks.surface_scoped && moved
                        || commits_behind.is_some_and(|commits| commits > asks.max_commits_behind)
                },
            );
            if let Some(level) = level.filter(|_| cell.scenario) {
                stale.push(StaleCell {
                    scenario: cell.subject.clone(),
                    project: cell.project.clone(),
                    commit: sha.clone(),
                    surface,
                    behind,
                    ci_run: None,
                    level,
                });
            }
            let violation = Violation::new(
                FailureClass::StaleEvidence,
                cell.subject.clone(),
                reasons.join("; "),
            );
            violations.push(match level {
                Some(level) => violation.lint(RuleId::EVIDENCE_STALE, level),
                // passed over, or not asked: only the risk check reads it
                None => violation,
            });
        }
    }

    // stable, so that the order stays what it was where git answered
    let place = |violation: &Violation| match violation.level() {
        _ if is_unanswered(violation) => 0,
        Some(level) if level.blocks() => 1,
        Some(_) => 2,
        None => 3,
    };
    violations.sort_by_key(place);
    let up_to = |last: u8| violations.partition_point(|violation| place(violation) <= last);
    let (unanswered, blocking, told) = (up_to(0), up_to(1), up_to(2));
    let shallow = !unread.is_empty() && memo.shallow(repo);
    Staleness {
        violations,
        unanswered,
        blocking,
        told,
        unresolvable: Unresolvable::counted(unread, shallow),
        stale,
        changed: HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use canon_model::{Actor, Envelope, RawRecord, RoleId, TaskId};
    use canon_store::git_tier::GitTier;
    use canon_store::tier::{RawWrite, Tier, TierQuery};
    use tempfile::TempDir;

    use super::*;
    use crate::context::GateCtx;
    use crate::policy::PolicyResolution;
    use canon_policy::SchemaRegistry;

    thread_local! {
        /// What this thread asked git, kept outside [`GitMemo`]: a memo thrown away must not take the count with it.
        pub(crate) static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn git(repo: &Path, args: &[&str]) {
        GitCall::new(repo)
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn init_repo(repo: &Path) {
        git(repo, &["init", "-q"]);
        git(repo, &["config", "user.email", "test@example.com"]);
        git(repo, &["config", "user.name", "test"]);
    }

    fn write_and_commit(repo: &Path, relative: &str, content: &str, message: &str) -> String {
        let path = repo.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", message]);
        GitCall::new(repo)
            .args(["rev-parse", "HEAD"])
            .run()
            .unwrap()
            .stdout_trimmed()
    }

    /// Writes one green `EvidenceRecord` with its NATIVE
    /// `evidence_sha`/`surface_ref` fields set (s15 P3b — no longer a
    /// raw-JSON companion, module doc) into `ledger_root`, through the
    /// ordinary typed write path.
    fn write_green_record(
        ledger_root: &Path,
        task: &str,
        role: &str,
        evidence_sha: &str,
        surface_ref: &[&str],
    ) {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse(role).unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            Some(TaskId::parse(task).unwrap()),
            None,
            None,
            EvidenceVerdict::Faithful,
        )
        .with_evidence_sha(Sha::parse(evidence_sha).unwrap())
        .with_surface_ref(
            surface_ref
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
        );
        GitTier::new(ledger_root)
            .write(&record)
            .expect("write evidence record");
    }

    /// Same as [`write_green_record`] but with an explicit `verdict`
    /// and `at` timestamp — needed to construct two records for the
    /// SAME (subject, role) cell where the caller controls which one
    /// is "latest" by `at`, rather than relying on `Utc::now()`'s
    /// natural ordering across two calls a few nanoseconds apart.
    fn write_record_at(
        ledger_root: &Path,
        task: &str,
        role: &str,
        verdict: EvidenceVerdict,
        at: DateTime<Utc>,
        evidence_sha: &str,
        surface_ref: &[&str],
    ) {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            at,
            Actor::new("agent", RoleId::parse(role).unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            Some(TaskId::parse(task).unwrap()),
            None,
            None,
            verdict,
        )
        .with_evidence_sha(Sha::parse(evidence_sha).unwrap())
        .with_surface_ref(
            surface_ref
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
        );
        GitTier::new(ledger_root)
            .write(&record)
            .expect("write evidence record");
    }

    fn policy_with(max_commits_behind: u32, surface_scoped: bool) -> PolicyResolution {
        PolicyResolution {
            lint: crate::lint::LintPolicy::always(&format!(
                "{{ rules: {{ evidence-stale: {{ level: error, options: {{ max_commits_behind: {max_commits_behind}, surface_scoped: {surface_scoped} }} }} }} }}"
            )),
            ..PolicyResolution::default()
        }
    }

    /// A named, fixed UTC constant (s21 design.md R5: never
    /// `Utc::now()` in a test call site of `GateContext::load`) — none
    /// of this module's existing tests exercise a time-bearing CEL
    /// policy (`policy_with` builds `Flat`-only fields), so any fixed
    /// instant is equally valid here.
    fn fixed_now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    /// Builds a `GateContext` around a caller-supplied `policy`
    /// (bypassing a real `policy.yaml`) — `evidence`/`violations` are
    /// loaded for real off `ledger_root`, exactly as
    /// `GateContext::load` itself would (s15 P3b: `StalenessCheck` now
    /// reads `ctx.evidence` directly, so this fixture must actually
    /// populate it, never leave it empty).
    fn ctx_for(
        repo: &Path,
        ledger_root: &Path,
        policy: PolicyResolution,
        now: DateTime<Utc>,
    ) -> GateContext {
        let read = GitTier::new(ledger_root)
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap_or_default();
        let (evidence, _validation_violations) =
            canon_model::validate_evidence_batch(&read.records);
        GateContext {
            ctx: GateCtx {
                repo: repo.to_path_buf(),
                ledger_root: ledger_root.to_path_buf(),
            },
            policy,
            evidence,
            audits: Vec::new(),
            scenarios: Vec::new(),
            divergences: Vec::new(),
            subjects: Vec::new(),
            changes: Vec::new(),
            reviews: Vec::new(),
            findings: Vec::new(),
            violations: read.violations,
            corpus_violations: Vec::new(),
            review_record_violations: Vec::new(),
            tombstoned_scenarios: std::collections::BTreeSet::default(),
            change_states: Vec::new(),
            scenario_states: Vec::new(),
            set_aside: crate::set_aside::SetAside::default(),
            judge_brief_review: None,
            scenario_written: None,
            softened: std::sync::Mutex::default(),
            strategy_items: Vec::new(),
            ci_runs: Vec::new(),
            promoted_operations: std::collections::BTreeSet::new(),
            code_tree: None,
            derived: crate::derived::Derived::default(),
            now,
        }
    }

    #[test]
    fn stale_evidence_fires_when_a_declared_surface_file_changes_after_the_evidence_sha() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");

        let ledger_root = repo.join(".canon/ledger");
        write_green_record(
            &ledger_root,
            "s5#1.7",
            "implementer",
            &sha,
            &["crates/foo/src/bar.rs"],
        );

        // Move HEAD by touching the DECLARED surface file.
        write_and_commit(
            repo,
            "crates/foo/src/bar.rs",
            "fn bar() { /* changed */ }",
            "surface changed",
        );

        let ctx = ctx_for(repo, &ledger_root, policy_with(50, true), fixed_now());
        let violations = StalenessCheck.run(&ctx);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::StaleEvidence);
        assert_eq!(violations[0].subject, "s5#1.7");
    }

    /// git quotes a name with a non-ASCII character or a quote unless the list is NUL-terminated (0.39): the declared
    /// surface and the name git gave were two strings, and a changed file was reported clean.
    #[test]
    fn stale_evidence_fires_for_a_surface_file_whose_name_git_would_quote() {
        for name in ["é.rs", "a\"b.rs", "with space.rs", "dir/ü ñ.rs"] {
            let dir = TempDir::new().unwrap();
            let repo = dir.path();
            init_repo(repo);
            let sha = write_and_commit(repo, name, "fn a() {}", "initial");
            let ledger_root = repo.join(".canon/ledger");
            write_green_record(&ledger_root, "s5#1.7", "implementer", &sha, &[name]);
            write_and_commit(repo, name, "fn a() { /* changed */ }", "surface changed");

            let violations = StalenessCheck.run(&ctx_for(
                repo,
                &ledger_root,
                policy_with(50, true),
                fixed_now(),
            ));
            assert_eq!(violations.len(), 1, "{name}: {violations:?}");
        }
    }

    /// A commit that adds a file whose name is no UTF-8 string: the diff answer is unknown, never "stale" and never
    /// "clean" for the surface it also changed.
    #[test]
    fn gate_git_boundary_07_a_name_that_is_not_utf8_leaves_the_surface_query_unanswered_and_the_evidence_not_stale()
     {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");
        let ledger_root = repo.join(".canon/ledger");
        write_green_record(
            &ledger_root,
            "s5#1.7",
            "implementer",
            &sha,
            &["crates/foo/src/bar.rs"],
        );

        std::fs::write(
            repo.join("crates/foo/src/bar.rs"),
            "fn bar() { /* changed */ }",
        )
        .unwrap();
        git(repo, &["add", "-A"]);
        let blob = GitCall::new(repo)
            .args(["hash-object", "-w", "--stdin"])
            .stdin(b"x")
            .run()
            .unwrap()
            .stdout_trimmed();
        let mut entry = format!("100644 {blob}\tcrates/").into_bytes();
        entry.extend_from_slice(b"\xff.rs\n");
        GitCall::new(repo)
            .args(["update-index", "--add", "--index-info"])
            .stdin(&entry)
            .run()
            .unwrap();
        git(
            repo,
            &[
                "commit",
                "-q",
                "-m",
                "changes the surface and adds a name that is not UTF-8",
            ],
        );

        let violations = StalenessCheck.run(&ctx_for(
            repo,
            &ledger_root,
            policy_with(50, true),
            fixed_now(),
        ));
        assert!(
            violations.is_empty(),
            "the query has no answer, so nothing is asserted: {violations:?}"
        );
    }

    #[test]
    fn not_stale_when_declared_surfaces_are_untouched_and_well_under_the_ceiling() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");

        let ledger_root = repo.join(".canon/ledger");
        write_green_record(
            &ledger_root,
            "s5#1.7",
            "implementer",
            &sha,
            &["crates/foo/src/bar.rs"],
        );

        // Move HEAD via an UNRELATED file — the declared surface never changes.
        write_and_commit(
            repo,
            "crates/other/src/unrelated.rs",
            "fn unrelated() {}",
            "unrelated change",
        );

        let ctx = ctx_for(repo, &ledger_root, policy_with(50, true), fixed_now());
        assert!(StalenessCheck.run(&ctx).is_empty());
    }

    #[test]
    fn ceiling_applies_even_when_the_surface_scoped_diff_is_precisely_clean() {
        // staleness.md §4: the ceiling is an UNCONDITIONAL backstop —
        // never skipped just because the precise tier proved the
        // declared files untouched.
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");

        let ledger_root = repo.join(".canon/ledger");
        write_green_record(
            &ledger_root,
            "s5#1.7",
            "implementer",
            &sha,
            &["crates/foo/src/bar.rs"],
        );

        write_and_commit(
            repo,
            "crates/other/src/unrelated.rs",
            "fn unrelated() {}",
            "unrelated change 1",
        );
        write_and_commit(
            repo,
            "crates/other/src/unrelated2.rs",
            "fn unrelated() {}",
            "unrelated change 2",
        );

        // Ceiling of 1: two unrelated commits already exceed it, even
        // though the declared surface file is untouched.
        let ctx = ctx_for(repo, &ledger_root, policy_with(1, true), fixed_now());
        let violations = StalenessCheck.run(&ctx);
        assert_eq!(violations.len(), 1);
    }

    #[test]
    fn max_commits_behind_ceiling_fires_with_no_declared_surface_ref() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "README.md", "hello", "initial");

        let ledger_root = repo.join(".canon/ledger");
        write_green_record(&ledger_root, "s5#1.7", "implementer", &sha, &[]);

        write_and_commit(repo, "README.md", "hello again", "second");
        write_and_commit(repo, "README.md", "hello thrice", "third");

        let ctx = ctx_for(repo, &ledger_root, policy_with(1, true), fixed_now());
        let violations = StalenessCheck.run(&ctx);
        assert_eq!(violations.len(), 1);
    }

    #[test]
    fn unresolvable_evidence_sha_is_never_assumed_stale() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        write_and_commit(repo, "README.md", "hello", "initial");

        let ledger_root = repo.join(".canon/ledger");
        // Well-formed 40-hex sha grammar, but it never existed in this repo's history.
        let fake_sha = "0".repeat(40);
        write_green_record(
            &ledger_root,
            "s5#1.7",
            "implementer",
            &fake_sha,
            &["README.md"],
        );

        let ctx = ctx_for(repo, &ledger_root, policy_with(50, true), fixed_now());
        assert!(
            StalenessCheck.run(&ctx).is_empty(),
            "an unresolvable sha must never be treated as stale"
        );
    }

    #[test]
    fn a_record_with_no_evidence_sha_is_never_assumed_stale() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        write_and_commit(repo, "README.md", "hello", "initial");

        let ledger_root = repo.join(".canon/ledger");
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            Some(TaskId::parse("s5#1.7").unwrap()),
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let value = serde_json::to_value(&record).unwrap();
        GitTier::new(&ledger_root)
            .write(&RawWrite(RawRecord(value)))
            .unwrap();

        let ctx = ctx_for(repo, &ledger_root, policy_with(0, true), fixed_now());
        assert!(
            StalenessCheck.run(&ctx).is_empty(),
            "no evidence_sha at all means neither tier can be evaluated"
        );
    }

    #[test]
    fn a_non_green_verdict_is_never_checked_for_staleness() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");

        let ledger_root = repo.join(".canon/ledger");
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            Some(TaskId::parse("s5#1.7").unwrap()),
            None,
            None,
            EvidenceVerdict::Divergent,
        );
        let mut value = serde_json::to_value(&record).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("evidence_sha".to_string(), serde_json::json!(sha));
        value.as_object_mut().unwrap().insert(
            "surface_ref".to_string(),
            serde_json::json!(["crates/foo/src/bar.rs"]),
        );
        GitTier::new(&ledger_root)
            .write(&RawWrite(RawRecord(value)))
            .unwrap();

        write_and_commit(
            repo,
            "crates/foo/src/bar.rs",
            "fn bar() { /* changed */ }",
            "surface changed",
        );

        let ctx = ctx_for(repo, &ledger_root, policy_with(0, true), fixed_now());
        assert!(
            StalenessCheck.run(&ctx).is_empty(),
            "staleness only ever degrades an ALREADY-green record"
        );
    }

    #[test]
    fn a_newer_non_green_latest_verdict_suppresses_staleness_for_an_older_superseded_green_record()
    {
        // Reordering regression: `fold_latest_green_cells` must fold
        // to the LATEST record per cell FIRST, THEN test verdict —
        // never filter to `Faithful` records before the last-wins
        // fold, or an OLD green record would survive here even after
        // a NEWER `Divergent` record for the SAME cell already
        // demoted it in the ledger's own last-wins read model.
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");

        let ledger_root = repo.join(".canon/ledger");
        let old_at = Utc::now() - chrono::Duration::hours(1);
        let new_at = Utc::now();

        // OLD Faithful record for this cell...
        write_record_at(
            &ledger_root,
            "s5#1.7",
            "implementer",
            EvidenceVerdict::Faithful,
            old_at,
            &sha,
            &["crates/foo/src/bar.rs"],
        );
        // ...superseded by a NEWER Divergent record for the SAME
        // (subject, role) cell — last-wins makes this the cell's
        // current answer, and it is not green.
        write_record_at(
            &ledger_root,
            "s5#1.7",
            "implementer",
            EvidenceVerdict::Divergent,
            new_at,
            &sha,
            &["crates/foo/src/bar.rs"],
        );

        // Move HEAD by touching the declared surface file — would
        // trip staleness for a genuinely green cell.
        write_and_commit(
            repo,
            "crates/foo/src/bar.rs",
            "fn bar() { /* changed */ }",
            "surface changed",
        );

        let ctx = ctx_for(repo, &ledger_root, policy_with(50, true), fixed_now());
        assert!(
            StalenessCheck.run(&ctx).is_empty(),
            "the newer non-green latest verdict must suppress staleness for the older superseded green record"
        );
    }

    #[test]
    fn newer_faithful_from_another_role_supersedes_older_stale_faithful_cell() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let old_sha = write_and_commit(repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");
        let new_sha = write_and_commit(
            repo,
            "crates/foo/src/bar.rs",
            "fn bar() { /* updated */ }",
            "surface changed",
        );

        let ledger_root = repo.join(".canon/ledger");
        let old_at = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let new_at = DateTime::parse_from_rfc3339("2026-01-01T01:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        // Older Faithful record written by `orchestrator` at the stale commit.
        write_record_at(
            &ledger_root,
            "s5#1.7",
            "orchestrator",
            EvidenceVerdict::Faithful,
            old_at,
            &old_sha,
            &["crates/foo/src/bar.rs"],
        );
        // Newer Faithful record written by `implementer` at HEAD.
        write_record_at(
            &ledger_root,
            "s5#1.7",
            "implementer",
            EvidenceVerdict::Faithful,
            new_at,
            &new_sha,
            &["crates/foo/src/bar.rs"],
        );

        let ctx = ctx_for(repo, &ledger_root, policy_with(50, true), fixed_now());
        assert!(
            StalenessCheck.run(&ctx).is_empty(),
            "newer Faithful evidence from another role must supersede older stale Faithful evidence for the same subject"
        );
    }

    // ── s21 `deterministic-gate-clock`: a real `policy.yaml` carrying
    // an `age_days(...)` CEL predicate, loaded through the REAL
    // `GateContext::load` (never `ctx_for`'s hand-built
    // `PolicyResolution`, since the whole point here is that the CEL
    // predicate is compiled from an on-disk `policy.yaml`) at an
    // explicitly injected `now` — task 6. `evidence_at`/the two
    // injected-now helpers are EXPLICIT UTC constants (design.md R5:
    // never `Utc::now() - Duration::days(N)` computed at test-run
    // time), so this test's own expected verdict is reproducible.

    fn evidence_at() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    /// Age = 1 day: below the fixture's `age_days(record.at) > 5` threshold.
    fn now_before_threshold() -> DateTime<Utc> {
        evidence_at() + chrono::Duration::days(1)
    }

    /// Age = 10 days: above the threshold.
    fn now_after_threshold() -> DateTime<Utc> {
        evidence_at() + chrono::Duration::days(10)
    }

    /// A git repo with ONE green evidence record (fixed `at`,
    /// `evidence_sha` = the repo's initial commit, declaring the
    /// surface file as its own) followed by a SECOND commit that
    /// changes that exact surface file — plus a `.canon/policy.yaml`
    /// whose `surface_scoped` is a CEL predicate over
    /// `age_days(record.at)`. `surface_scoped` resolving `false`
    /// (age below threshold) means the surface-changed reason never
    /// even gets checked; resolving `true` (age above threshold)
    /// means it does, and the declared surface DID change since the
    /// evidence sha — the one violation this fixture is built to fire.
    fn time_bearing_fixture() -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let repo = dir.path().to_path_buf();
        init_repo(&repo);
        let sha = write_and_commit(&repo, "crates/foo/src/bar.rs", "fn bar() {}", "initial");

        let ledger_root = repo.join(canon_store::storage::LEDGER_ROOT);
        write_record_at(
            &ledger_root,
            "s5#1.7",
            "implementer",
            EvidenceVerdict::Faithful,
            evidence_at(),
            &sha,
            &["crates/foo/src/bar.rs"],
        );

        write_and_commit(
            &repo,
            "crates/foo/src/bar.rs",
            "fn bar() { /* changed */ }",
            "surface changed",
        );

        crate::selftest::write_policy_always_in_force(
            &repo,
            "lint: { rules: { evidence-stale: { level: error, options: { surface_scoped: { cel: \"age_days(record.at) > 5\" } } } } }\n",
        );

        (dir, repo)
    }

    #[test]
    fn time_bearing_policy_two_loads_at_the_same_injected_now_produce_byte_identical_reports() {
        let (_dir, repo) = time_bearing_fixture();
        let registry = SchemaRegistry::load();
        let now = now_after_threshold();

        let ctx1 = GateContext::load(GateCtx::from_repo(&repo), &registry, now).unwrap();
        assert!(
            ctx1.policy.is_clean(),
            "diagnostics: {:?}",
            ctx1.policy.diagnostics
        );
        let report1 = StalenessCheck.run(&ctx1);
        assert!(
            !report1.is_empty(),
            "sanity: this fixture at now_after_threshold must actually fire a violation, or this test proves nothing"
        );

        let ctx2 = GateContext::load(GateCtx::from_repo(&repo), &registry, now).unwrap();
        let report2 = StalenessCheck.run(&ctx2);

        assert_eq!(
            report1, report2,
            "two independent GateContext::load calls at the SAME injected `now` must produce byte-identical reports"
        );
    }

    #[test]
    fn time_bearing_policy_repeated_evaluation_at_a_fixed_now_never_drifts() {
        let (_dir, repo) = time_bearing_fixture();
        let registry = SchemaRegistry::load();
        let now = now_after_threshold();

        let reports: Vec<_> = (0..3)
            .map(|_| {
                StalenessCheck
                    .run(&GateContext::load(GateCtx::from_repo(&repo), &registry, now).unwrap())
            })
            .collect();
        assert_eq!(reports[0], reports[1], "run 1 vs run 2 must agree");
        assert_eq!(
            reports[1], reports[2],
            "run 2 vs run 3 must agree — no run-to-run drift at a fixed now"
        );
    }

    #[test]
    fn time_bearing_policy_verdict_flips_purely_by_advancing_the_injected_now() {
        let (_dir, repo) = time_bearing_fixture();
        let registry = SchemaRegistry::load();

        let ctx_before =
            GateContext::load(GateCtx::from_repo(&repo), &registry, now_before_threshold())
                .unwrap();
        assert!(
            ctx_before.policy.is_clean(),
            "diagnostics: {:?}",
            ctx_before.policy.diagnostics
        );
        assert!(
            StalenessCheck.run(&ctx_before).is_empty(),
            "age below the age_days threshold: surface_scoped resolves false, the surface-changed reason is never checked"
        );

        let ctx_after =
            GateContext::load(GateCtx::from_repo(&repo), &registry, now_after_threshold()).unwrap();
        let violations = StalenessCheck.run(&ctx_after);
        assert_eq!(
            violations.len(),
            1,
            "age above the age_days threshold: surface_scoped resolves true and the declared surface changed since the evidence sha"
        );
        assert_eq!(violations[0].class, FailureClass::StaleEvidence);
        assert_eq!(violations[0].subject, "s5#1.7");
    }

    /// The subjects a set of fixed-task records is about, as the check names them.
    fn stale_subjects(violations: &[Violation]) -> Vec<&str> {
        let mut subjects: Vec<&str> = violations
            .iter()
            .map(|violation| violation.subject.as_str())
            .collect();
        subjects.sort_unstable();
        subjects
    }

    /// A repository with one commit holding `files`, and a green record per `(task, declared)` pair of `declarations`
    /// whose base is that commit. Returns the repository, its ledger root and the base.
    fn repo_with_records(
        files: &[&str],
        declarations: &[(&str, &[&str])],
    ) -> (TempDir, PathBuf, String) {
        let dir = TempDir::new().unwrap();
        let repo = dir.path().to_path_buf();
        init_repo(&repo);
        for file in files {
            let path = repo.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "1").unwrap();
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        let base = GitCall::new(&repo)
            .args(["rev-parse", "HEAD"])
            .run()
            .unwrap()
            .stdout_trimmed();
        let ledger_root = repo.join(".canon/ledger");
        for (task, declared) in declarations {
            write_green_record(&ledger_root, task, "implementer", &base, declared);
        }
        (dir, ledger_root, base)
    }

    fn violations_of(dir: &TempDir, ledger_root: &Path) -> Vec<Violation> {
        StalenessCheck.run(&ctx_for(
            dir.path(),
            ledger_root,
            policy_with(50, true),
            fixed_now(),
        ))
    }

    #[test]
    fn a_directory_and_a_glob_declared_as_the_surface_go_stale_when_a_file_under_them_changes() {
        let declarations: [(&str, &[&str]); 4] = [
            ("s1#1.1", &["src/"]),
            ("s1#1.2", &["src"]),
            ("s1#1.3", &["src/**"]),
            ("s1#1.4", &["src/*.rs"]),
        ];
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs", "lib/z.rs"], &declarations);
        write_and_commit(dir.path(), "src/a.rs", "2", "edit");

        let violations = violations_of(&dir, &ledger_root);
        assert_eq!(
            stale_subjects(&violations),
            ["s1#1.1", "s1#1.2", "s1#1.3", "s1#1.4"],
            "{violations:?}"
        );
        for (violation, (_, declared)) in stale_subjects(&violations).iter().zip(&declarations) {
            let detail = &violations
                .iter()
                .find(|v| v.subject == *violation)
                .unwrap()
                .detail;
            assert!(
                detail.contains(&format!("`{}`", declared[0])) && detail.contains("`src/a.rs`"),
                "the reason names the declaration and the path: {detail}"
            );
        }
    }

    #[test]
    fn a_glob_that_does_not_cross_a_slash_is_not_stale_for_a_file_in_a_subdirectory() {
        let declarations: [(&str, &[&str]); 3] = [
            ("s1#1.1", &["src/*.rs"]),
            ("s1#1.2", &["src/"]),
            ("s1#1.3", &["Cargo.toml"]),
        ];
        let (dir, ledger_root, _) = repo_with_records(
            &[
                "src/a.rs",
                "src/x/b.rs",
                "Cargo.toml",
                "crates/x/Cargo.toml",
            ],
            &declarations,
        );
        write_and_commit(dir.path(), "src/x/b.rs", "2", "edit one below src");
        write_and_commit(
            dir.path(),
            "crates/x/Cargo.toml",
            "2",
            "edit another crate's manifest",
        );

        let violations = violations_of(&dir, &ledger_root);
        assert_eq!(
            stale_subjects(&violations),
            ["s1#1.2"],
            "only the directory covers src/x/b.rs; `src/*.rs` stops at the slash and `Cargo.toml` is the root manifest: {violations:?}"
        );
    }

    #[test]
    fn an_exact_file_and_an_effect_give_the_answer_they_gave_before() {
        let declarations: [(&str, &[&str]); 3] = [
            ("s1#1.1", &["src/a.rs"]),
            ("s1#1.2", &["effect:payments"]),
            ("s1#1.3", &["src/a.rs", "effect:payments"]),
        ];
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs", "src/b.rs"], &declarations);
        write_and_commit(dir.path(), "src/b.rs", "2", "edit another file");
        assert!(violations_of(&dir, &ledger_root).is_empty());

        write_and_commit(dir.path(), "src/a.rs", "2", "edit the declared file");
        let violations = violations_of(&dir, &ledger_root);
        assert_eq!(
            stale_subjects(&violations),
            ["s1#1.1", "s1#1.3"],
            "{violations:?}"
        );
    }

    #[test]
    fn a_base_commit_the_repository_does_not_have_is_counted_and_adds_nothing() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[]);
        write_green_record(
            &ledger_root,
            "s1#1.1",
            "implementer",
            &"1".repeat(40),
            &["src/"],
        );
        write_green_record(
            &ledger_root,
            "s1#1.2",
            "implementer",
            &"2".repeat(40),
            &["src/a.rs"],
        );
        write_and_commit(dir.path(), "src/a.rs", "2", "edit");

        let ctx = ctx_for(dir.path(), &ledger_root, policy_with(0, true), fixed_now());
        assert!(StalenessCheck.run(&ctx).is_empty());
        let unresolvable = ctx.staleness_unresolvable();
        assert_eq!(
            (
                unresolvable.base_missing,
                unresolvable.base_not_ancestor,
                unresolvable.git_unavailable
            ),
            (2, 0, 0)
        );
        let subjects: Vec<&str> = unresolvable
            .cells
            .iter()
            .map(|cell| cell.subject.as_str())
            .collect();
        assert_eq!(subjects, ["s1#1.1", "s1#1.2"]);
        assert!(!unresolvable.shallow);
    }

    /// A text names three cells and how many more, those of a missing commit first; `--json` names every one.
    #[test]
    fn a_warning_names_the_record_and_the_commit_of_three_cells_or_of_every_cell() {
        let cell = |why, n: u8| UnreadCell {
            why,
            subject: format!("s1#1.{n}"),
            record: format!("record{n}"),
            commit: Sha::parse(n.to_string().repeat(40)).unwrap(),
        };
        let unresolvable = Unresolvable::counted(
            vec![
                cell(Unresolved::BaseNotAncestor, 1),
                cell(Unresolved::BaseMissing, 4),
                cell(Unresolved::BaseMissing, 2),
                cell(Unresolved::BaseMissing, 3),
            ],
            false,
        );
        let text = unresolvable.message(false);
        assert!(
            text.contains("): `s1#1.2` (record record2, commit 22222222), `s1#1.3` (record record3, commit 33333333), `s1#1.4` (record record4, commit 44444444), and 1 more."),
            "{text}"
        );
        let every = unresolvable.message(true);
        assert!(
            every.contains("`s1#1.1` (record record1, commit 11111111)."),
            "{every}"
        );
    }

    #[test]
    fn a_base_commit_that_is_not_an_ancestor_is_counted_and_still_judged_from_its_range() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[]);
        let repo = dir.path();
        git(repo, &["checkout", "-q", "-b", "other"]);
        let other = write_and_commit(repo, "src/a.rs", "2", "the other branch");
        write_green_record(&ledger_root, "s1#1.1", "implementer", &other, &["src/"]);
        git(repo, &["checkout", "-q", "-"]);
        write_and_commit(repo, "lib/b.rs", "1", "the branch HEAD is on");

        let ctx = ctx_for(repo, &ledger_root, policy_with(50, true), fixed_now());
        let violations = StalenessCheck.run(&ctx);
        assert_eq!(
            stale_subjects(&violations),
            ["s1#1.1"],
            "`<base>..HEAD` differs in src/a.rs, as it did before: {violations:?}"
        );
        let unresolvable = ctx.staleness_unresolvable();
        assert_eq!(
            (
                unresolvable.base_missing,
                unresolvable.base_not_ancestor,
                unresolvable.git_unavailable
            ),
            (0, 1, 0)
        );
    }

    #[test]
    fn a_git_that_cannot_answer_counts_its_cells_as_unavailable() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[("s1#1.1", &["src/"])]);
        let gone = dir.path().join("no-such-directory");
        let ctx = ctx_for(&gone, &ledger_root, policy_with(0, true), fixed_now());
        assert!(StalenessCheck.run(&ctx).is_empty());
        let unresolvable = ctx.staleness_unresolvable();
        assert_eq!(
            (
                unresolvable.base_missing,
                unresolvable.base_not_ancestor,
                unresolvable.git_unavailable
            ),
            (0, 0, 1)
        );
    }

    #[test]
    fn nothing_is_counted_when_every_base_is_an_ancestor() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[("s1#1.1", &["src/"])]);
        write_and_commit(dir.path(), "src/a.rs", "2", "edit");
        let ctx = ctx_for(dir.path(), &ledger_root, policy_with(50, true), fixed_now());
        assert_eq!(StalenessCheck.run(&ctx).len(), 1);
        assert!(ctx.staleness_unresolvable().is_empty());
        assert!(
            looked(
                &ctx,
                || panic!("the code tree is not asked for when nothing is unread"),
                false
            )
            .0
            .is_empty()
        );
    }

    #[test]
    fn the_report_without_queries_counts_the_cells_the_check_counts() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[("s1#1.1", &["src/"])]);
        write_green_record(
            &ledger_root,
            "s1#1.2",
            "implementer",
            &"3".repeat(40),
            &["src/"],
        );
        write_green_record(
            &ledger_root,
            "s1#1.3",
            "reviewer",
            &"4".repeat(40),
            &["src/"],
        );
        let ctx = ctx_for(dir.path(), &ledger_root, policy_with(50, true), fixed_now());
        let asked = std::cell::Cell::new(0);
        let (alone, _) = looked(
            &ctx,
            || {
                asked.set(asked.get() + 1);
                None
            },
            false,
        );
        assert_eq!(&alone, ctx.staleness_unresolvable());
        assert_eq!(asked.get(), 1);
        assert_eq!(alone.base_missing, 2);
    }

    /// The look that knows the code tree asks git nothing the look before it asked (#374): the commit that is there is
    /// answered for by the batch, the one it does not confirm is asked singly, and each call is made once.
    #[test]
    fn git_is_asked_once_about_each_base_commit() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[("s1#1.1", &["src/"])]);
        let missing = "3".repeat(40);
        write_green_record(&ledger_root, "s1#1.2", "implementer", &missing, &["src/"]);
        let ctx = ctx_for(dir.path(), &ledger_root, policy_with(50, true), fixed_now());
        ASKED.take();
        let found = looked(&ctx, || Some("another tree".to_string()), false).0;
        let asked = ASKED.take();
        assert_eq!(found.base_missing, 1);
        let calls = |of: &str| asked.iter().filter(|call| call.starts_with(of)).count();
        assert_eq!(
            [
                calls("cat-file --batch-check"),
                calls("rev-list --topo-order"),
                calls("merge-base"),
                calls("rev-list --count"),
            ],
            [1, 1, 0, 0],
            "{asked:?}"
        );
        assert!(
            asked.iter().any(|call| call.contains(&missing)),
            "{asked:?}"
        );
        let once: std::collections::BTreeSet<&String> = asked.iter().collect();
        assert_eq!(once.len(), asked.len(), "{asked:?}");
    }

    /// A read that judges records one at a time (`changes get` and `changes list`, #374) asks about all their base commits
    /// at once, and is told of each record what it is told of it alone.
    #[test]
    fn records_judged_one_at_a_time_ask_about_their_base_commits_once() {
        let (dir, ledger_root, _) = repo_with_records(&["src/a.rs"], &[("s1#1.1", &["src/"])]);
        let second = write_and_commit(dir.path(), "src/a.rs", "2", "code moved");
        write_green_record(&ledger_root, "s1#1.2", "implementer", &second, &["src/"]);
        write_and_commit(dir.path(), "src/a.rs", "3", "code moved again");
        let missing = "3".repeat(40);
        write_green_record(&ledger_root, "s1#1.3", "implementer", &missing, &["src/"]);

        let mut ctx = ctx_for(dir.path(), &ledger_root, policy_with(0, true), fixed_now());
        ASKED.take();
        let told: Vec<Standing> = ctx
            .evidence
            .iter()
            .map(|record| ctx.standing_alone(record, None))
            .collect();
        let together = ASKED.take();
        let alone: Vec<Standing> = std::mem::take(&mut ctx.evidence)
            .into_iter()
            .map(|record| {
                let mut ctx = ctx_for(dir.path(), &ledger_root, policy_with(0, true), fixed_now());
                ctx.evidence = vec![record];
                if !ctx.staleness_violations().is_empty() {
                    Standing::Stale
                } else if ctx.staleness_unresolvable().is_empty() {
                    Standing::Current
                } else {
                    Standing::Unknown
                }
            })
            .collect();
        let singly = ASKED.take();
        assert_eq!(told, alone);
        let of = |standing| told.iter().filter(|said| **said == standing).count();
        assert_eq!((of(Standing::Stale), of(Standing::Unknown)), (2, 1));
        let calls = |asked: &[String]| {
            [
                "cat-file --batch-check",
                "rev-list --topo-order",
                "merge-base",
                "rev-list --count",
            ]
            .map(|of| asked.iter().filter(|call| call.starts_with(of)).count())
        };
        assert_eq!(calls(&singly), [0, 0, 2, 2], "{singly:?}");
        assert_eq!(calls(&together), [1, 1, 0, 0], "{together:?}");
    }

    /// One base commit is not worth a batch, and git is still asked once about it, however many records stand on it (#374).
    #[test]
    fn records_judged_one_at_a_time_on_one_base_commit_ask_about_it_once() {
        let (dir, ledger_root, base) = repo_with_records(&["src/a.rs"], &[("s1#1.1", &["src/"])]);
        write_green_record(&ledger_root, "s1#1.2", "implementer", &base, &["src/"]);
        write_green_record(&ledger_root, "s1#1.3", "implementer", &base, &["src/"]);
        write_and_commit(dir.path(), "src/a.rs", "2", "code moved");

        let ctx = ctx_for(dir.path(), &ledger_root, policy_with(50, true), fixed_now());
        assert_eq!(ctx.evidence.len(), 3);
        ASKED.take();
        for record in &ctx.evidence {
            assert_eq!(ctx.standing_alone(record, None), Standing::Stale);
        }
        let asked = ASKED.take();
        let once: std::collections::BTreeSet<&String> = asked.iter().collect();
        assert!(!asked.is_empty());
        assert_eq!(
            once.len(),
            asked.len(),
            "git is asked each thing once: {asked:?}"
        );
    }

    /// What git says, to set up a repository as canon never would.
    fn said(repo: &Path, args: &[&str]) -> String {
        GitCall::new(repo)
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{args:?}: {error}"))
            .stdout_trimmed()
    }

    /// A history of `n` commits with side branches, merges and a root or two, chosen by `seed`: every commit is held by a
    /// branch, `main` is at the last. The commits in the order they were made, each as a loose object.
    fn history(repo: &Path, n: usize, seed: u64) -> Vec<String> {
        init_repo(repo);
        git(repo, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        let tree = said(repo, &["write-tree"]);
        let mut state = seed * 2 + 0x9e37_79b9;
        let mut below = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % n as u64).unwrap()
        };
        let mut commits: Vec<String> = Vec::new();
        for i in 0..n {
            let mut parents = Vec::new();
            if i > 0 && below(32) > 0 {
                parents.push(i - 1 - below(i.min(6)));
            }
            if i > 3 && below(4) == 0 {
                let other = i - 1 - below(i.min(15));
                if !parents.contains(&other) {
                    parents.push(other);
                }
            }
            let message = format!("c{i}");
            let mut args = vec!["commit-tree", tree.as_str(), "-m", &message];
            for &parent in &parents {
                args.extend(["-p", commits[parent].as_str()]);
            }
            let made = said(repo, &args);
            git(repo, &["update-ref", &format!("refs/heads/b{i}"), &made]);
            commits.push(made);
        }
        git(repo, &["update-ref", "refs/heads/main", &commits[n - 1]]);
        commits
    }

    fn copy_tree(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    /// Asks what [`evaluate`] asks of each of `bases`, singly and after a batch, and holds the two to each other: how many
    /// of them the batch answered for.
    fn both_ways(case: &str, repo: &Path, bases: &[String]) -> usize {
        let found = |memo: &mut GitMemo| -> Vec<(Base, Option<u32>)> {
            bases
                .iter()
                .map(|sha| {
                    let base = memo.base(repo, sha);
                    let there = matches!(base, Base::Ancestor | Base::NotAncestor);
                    (
                        base,
                        there.then(|| memo.commits_behind(repo, sha)).flatten(),
                    )
                })
                .collect()
        };
        let singly = found(&mut GitMemo::default());
        let mut memo = GitMemo::default();
        memo.prefill(repo, bases.iter().map(String::as_str));
        let answered = memo.base.len();
        assert_eq!(found(&mut memo), singly, "{case}: {bases:?}");
        answered
    }

    /// The one answer the two differ in (#374): where commit dates run backwards, `git rev-list --count base..HEAD` stops
    /// too early and counts commits that the base holds too. The batch walks the whole history and counts the 3 that are
    /// there, where git says 5.
    #[test]
    fn commit_dates_that_run_backwards_are_counted_exactly_by_the_batch() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let tree = said(repo, &["write-tree"]);
        let made = |date: u64, parent: Option<&str>| {
            let parent = parent.map_or_else(String::new, |id| format!("parent {id}\n"));
            let who = format!("t <t@example.com> {date} +0000");
            let commit = format!("tree {tree}\n{parent}author {who}\ncommitter {who}\n\nm\n");
            GitCall::new(repo)
                .args(["hash-object", "-t", "commit", "-w", "--stdin"])
                .stdin(commit.as_bytes())
                .run()
                .unwrap()
                .stdout_trimmed()
        };
        let chain = |from: &str, date: u64, n: u64| {
            (0..n).fold(from.to_string(), |parent, i| made(date + i, Some(&parent)))
        };
        let x = made(1_700_000_100, Some(&made(1_700_000_000, None)));
        // ten commits dated before the one they stand on
        let base = chain(&x, 1_600_000_001, 10);
        let head = chain(&x, 1_700_001_001, 3);
        git(repo, &["update-ref", "refs/heads/main", &head]);
        git(repo, &["symbolic-ref", "HEAD", "refs/heads/main"]);

        let mut singly = GitMemo::default();
        assert_eq!(singly.base(repo, &base), Base::NotAncestor);
        assert_eq!(singly.commits_behind(repo, &base), Some(5));
        let mut batched = GitMemo::default();
        batched.prefill(repo, [base.as_str(), x.as_str()].into_iter());
        assert_eq!(batched.base(repo, &base), Base::NotAncestor);
        assert_eq!(batched.commits_behind(repo, &base), Some(3));
    }

    /// The batch says of every base commit what the single questions say, whatever the repository is like. Each commit asked
    /// starts git several times, so the histories are as short as the cases allow.
    #[cfg(unix)]
    #[test]
    fn a_batch_answers_as_the_single_questions_do() {
        use std::os::unix::fs::PermissionsExt as _;

        let gone = "0123456789abcdef0123456789abcdef01234567".to_string();
        for seed in 0..6 {
            let dir = TempDir::new().unwrap();
            let mut bases = history(dir.path(), 20, seed);
            bases.push(gone.clone());
            let case = format!("random history {seed}, one id missing");
            assert_eq!(both_ways(&case, dir.path(), &bases), 20, "{case}");
        }

        let dir = TempDir::new().unwrap();
        let odd = dir.path().join("odd");
        std::fs::create_dir(&odd).unwrap();
        let commits = history(&odd, 24, 7);
        let head = commits[23].clone();
        let blob = GitCall::new(&odd)
            .args(["hash-object", "-w", "--stdin"])
            .stdin(b"x")
            .run()
            .unwrap()
            .stdout_trimmed();
        git(&odd, &["tag", "-a", "-m", "t", "t1", &commits[10]]);
        let mut bases = commits.clone();
        bases.extend([
            said(&odd, &["rev-parse", "t1"]),
            said(&odd, &["write-tree"]),
            blob,
            commits[5][..8].to_string(),
            // longer where another object starts with the same four digits
            said(&odd, &["rev-parse", "--short=4", &commits[7]]),
        ]);
        assert!(both_ways("a tag, a tree, a blob and short ids", &odd, &bases) >= 24);

        let unborn = dir.path().join("unborn");
        std::fs::create_dir(&unborn).unwrap();
        init_repo(&unborn);
        let asked = [gone.clone(), commits[0].clone()];
        assert_eq!(both_ways("no commit at all", &unborn, &asked), 0);

        let mut with_gone = commits.clone();
        with_gone.push(gone);
        let url = format!("file://{}", odd.display());
        git(&odd, &["config", "uploadpack.allowFilter", "true"]);
        for (name, how) in [
            ("shallow-1", "--depth=1"),
            ("shallow-5", "--depth=5"),
            ("partial", "--filter=tree:0"),
        ] {
            let clone = dir.path().join(name);
            let mut args = vec!["clone", "-q", "--no-local", "--no-single-branch", how];
            args.extend(["--no-checkout", &url, name]);
            git(dir.path(), &args);
            assert!(both_ways(name, &clone, &with_gone) > 0, "{name}");
        }

        let grafted = dir.path().join("grafts");
        copy_tree(&odd, &grafted);
        std::fs::create_dir_all(grafted.join(".git/info")).unwrap();
        std::fs::write(
            grafted.join(".git/info/grafts"),
            format!("{} {}\n{head} {}\n", commits[12], commits[3], commits[12]),
        )
        .unwrap();
        assert_eq!(both_ways("grafts", &grafted, &commits), 24);
        let replaced = dir.path().join("replaced");
        copy_tree(&odd, &replaced);
        git(&replaced, &["replace", &commits[10], &commits[2]]);
        assert_eq!(both_ways("replace refs", &replaced, &commits), 24);

        // the history of a head that is not there
        let headless = dir.path().join("headless");
        copy_tree(&odd, &headless);
        git(&headless, &["symbolic-ref", "HEAD", "refs/heads/nowhere"]);
        assert_eq!(both_ways("no head", &headless, &commits[..10]), 0);

        // a commit that is lost or cannot be read: a base near the head, an old one, the head itself
        let listed = said(&odd, &["rev-list", "--topo-order", "HEAD"]);
        let listed: Vec<&str> = listed.lines().collect();
        let victims = [listed[2], listed[listed.len() - 1], head.as_str()];
        for how in ["gone", "empty", "junk", "closed"] {
            for (n, victim) in victims.iter().enumerate() {
                let name = format!("{how}-{n}");
                let damaged = dir.path().join(&name);
                copy_tree(&odd, &damaged);
                let object = damaged
                    .join(".git/objects")
                    .join(&victim[..2])
                    .join(&victim[2..]);
                let allow = |mode| {
                    std::fs::set_permissions(&object, std::fs::Permissions::from_mode(mode))
                        .unwrap();
                };
                allow(0o644);
                match how {
                    "gone" => std::fs::remove_file(&object).unwrap(),
                    "empty" => std::fs::write(&object, "").unwrap(),
                    "junk" => std::fs::write(&object, "garbage").unwrap(),
                    _ => allow(0),
                }
                both_ways(&name, &damaged, &commits);
            }
        }
    }

    /// A repo of one commit, one green scenario record `gone.leaf.01` of project `root`, and then `behind` commits: the context of it, with an empty corpus.
    fn scenario_ctx(behind: usize) -> (TempDir, GateContext) {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        init_repo(repo);
        let sha = write_and_commit(repo, "code.rs", "0", "initial");
        let ledger_root = repo.join(".canon/ledger");
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            None,
            Some(canon_model::ScenarioId::parse("gone.leaf.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(canon_model::ProjectId::parse("root").unwrap())
        .with_evidence_sha(Sha::parse(&sha).unwrap());
        GitTier::new(&ledger_root)
            .write(&record)
            .expect("write evidence record");
        for n in 0..behind {
            write_and_commit(repo, "code.rs", &format!("{}", n + 1), "later");
        }
        let ctx = ctx_for(repo, &ledger_root, policy_with(2, false), fixed_now());
        (dir, ctx)
    }

    /// gate.tombstone-corpus.02 (F1, failure path): an empty corpus with no tombstone is not read as a deleted scenario, so the evidence is judged as in 0.39.
    #[test]
    fn gate_tombstone_corpus_02_an_empty_corpus_with_an_empty_tombstone_set_does_not_make_a_scenario_undeclared()
     {
        let (_dir, ctx) = scenario_ctx(3);
        assert!(ctx.scenarios.is_empty() && ctx.tombstoned_scenarios.is_empty());
        let violations = StalenessCheck.run(&ctx);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(violations[0].class, FailureClass::StaleEvidence);
    }

    /// gate.tombstone-corpus.01 (F1): the same context with the scenario's tombstone read is absent for the gate; a tombstone of another scenario is not this one's.
    #[test]
    fn gate_tombstone_corpus_01_a_tombstone_in_an_empty_corpus_makes_the_scenario_undeclared() {
        let key = |id: &str| {
            (
                canon_model::ProjectId::parse("root").unwrap(),
                canon_model::ScenarioId::parse(id).unwrap(),
            )
        };
        // The context caches what it derives from the corpus on first use, so each tombstone set gets a context of its own.
        let (_other_dir, mut other) = scenario_ctx(3);
        other.tombstoned_scenarios.insert(key("other.leaf.01"));
        assert_eq!(
            StalenessCheck.run(&other).len(),
            1,
            "the tombstone of another scenario does not free this one"
        );
        let (_dir, mut ctx) = scenario_ctx(3);
        ctx.tombstoned_scenarios.insert(key("gone.leaf.01"));
        let (violations, unresolvable) = (StalenessCheck.run(&ctx), looked(&ctx, || None, false).0);
        assert!(violations.is_empty(), "{violations:?}");
        assert!(unresolvable.is_empty(), "{unresolvable:?}");
    }
}
