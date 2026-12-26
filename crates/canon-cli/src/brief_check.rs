//! `canon briefs check` and `canon briefs get` (0.19 D2): a read-only
//! checker for a change's PRD brief ([`crate::brief_template`]).
//!
//! # Findings
//! Each finding carries a namespaced rule id ([`RULES`]), a severity, the
//! section key, a line, an excerpt and a hint. Exit `0` clean (advisories
//! allowed), `2` blocker findings, `1` an operational error with a stable
//! string `error.code`.
//!
//! - **Blockers (structure, `brief.*`)**: a missing, duplicated or
//!   out-of-order section; a flow with no steps or a duplicate step id;
//!   step-detail subheadings that do not match the flow ids in order;
//!   leftover placeholders (a section with nothing in it, `TODO`/`TBD`);
//!   once the subject is
//!   `building` or later, a flow step no scenario points at
//!   (`brief.flow-uncovered`) or one with no `@case:failure` scenario
//!   (`brief.flow-no-failure`); a waiver that is malformed; a frontmatter
//!   that does not read (`brief.frontmatter-invalid`); a brief in the old
//!   format (`brief.old-format`), which gets that one blocker and no other
//!   rule: `canon migrate` rewrites it, and its waiver comments are not read; once the repo sets
//!   `briefs.require_refs` (0.56, [`crate::brief_refs`]), a feature brief that does not cite a design
//!   anchor (`brief.design-ref`), a module of the map (`brief.module-place`) or its imported code
//!   (`brief.imports`): whole-brief findings, an advisory instead on an approved, unedited brief. With a design `pin`
//!   (0.62) an approved brief whose pinned citations differ from the approved ones draws the advisory
//!   `brief.pins-changed`, which no waiver hides.
//! - **Blockers of a draft (0.62)**: a brief that is neither approved nor shipped cites no code
//!   (`prose.code-citation`: file names, paths, dotted and snake-case names, names with parentheses, and camel-case
//!   names in code; canon's own names and those the one `User names:` line lists pass) and keeps every `##` heading
//!   inside a contract section (`brief.stray-heading`). No waiver clears either on a draft.
//! - **Advisories (prose, `prose.*`)**: closed per-language phrase lists
//!   (evaluative, connective, contrast, colloquial, degree, and the stock
//!   AI vocabulary `prose.ai-vocabulary`), sentence and paragraph length,
//!   a normative section without exactly one `==**key sentence**==`, and
//!   the 0.26 rules each reading one mechanism:
//!   `prose.parenthetical` (asides per section above a density),
//!   `prose.decision-history` (every calendar date in any language, and a
//!   closed list of past-tense decision acts (ko list on ko text, en on en);
//!   no boundary or verb gating, a date that is behavior is waived with
//!   `match="<the date>"`), `prose.ko-ending` (polite `~ㅂ니다`/`~ㅂ시다`,
//!   `~십시오`, and a plain imperative (a terminated, unlabeled sentence ending
//!   in 라 after a syllable with no final consonant: 하라, 해라, 남겨라; 달라 is
//!   not; open-syllable nouns 보라/카메라 are known false positives, waived
//!   with `match=`), anywhere; any other terminated non-list sentence not ending in `~다`,
//!   a plain hortative `~자` included, and not in a list item, where it is
//!   the noun suffix of 참가자/하자) and `prose.length` (a
//!   character budget per section and for the brief). The finding carries
//!   the matched text or the measured value and the threshold, never an
//!   authorship verdict.
//!
//!   Where they apply (0.26 D2): the phrase lists and the new rules read
//!   `role=normative` sections, `intent` and question sections
//!   (decision-history: normative and `intent` only); sentence length,
//!   paragraph length and the key sentence read normative sections only;
//!   `prose.length` reads every section that has a budget. A rule applies
//!   in the language its section is written in
//!   ([`crate::language::for_brief`], [`crate::language::section_language`]):
//!   `zh` text gets the structure rules and no prose rule but `prose.code-citation`; `ja` text gets the Japanese lists, `prose.ja-ending` (one style per section) and `prose.ja-wording`. The
//!   sentence rules read no `Source: <path>` or `Approved:` line; `prose.code-citation` reads every contract line, so
//!   of those it skips only the one `Source:` line above the first section and canon's approval line.
//! - **`brief.legacy` (advisory)**: a brief with fewer than two known section
//!   headings (every brief before 0.19) is read as before; no other rule
//!   applies to it.
//! - **Chore briefs (0.19 D5)**: a brief whose frontmatter says `kind: chore`
//!   is judged by the chore rule set: sections intent, category,
//!   invariants, checks, out-of-scope, in that order; a flow, detail or
//!   acceptance section is `brief.chore-section`; a category that is not
//!   one of [`CHORE_CATEGORIES`] is `brief.chore-category`; invariants or
//!   checks that say only "none" are `brief.chore-empty`. Placeholders
//!   block and the prose rules apply to the normative sections (invariants,
//!   checks) as for any brief. The flow-coverage rules never apply.
//!
//! Sections are found by their English `##` heading through the one shared
//! reader, [`canon_ingest::brief`]; a `##` line that is not a known heading
//! is body text of the section before it.
//!
//! # Waivers
//! The frontmatter's `waive` list waives one rule in one section; each entry
//! has `rule`, `section`, `reason` and optionally `match`, and the reason is
//! required. The output lists every waiver, with the severity of the rule it
//! waives. There is no global switch. With `match: "<text>"` only the rule's
//! findings in that section whose matched text (`Finding::matched`, the
//! phrase, date or value the rule matched) or excerpt contains `<text>` are
//! cleared, never the hint (an effective date is waived with `match: "<the
//! date>"`, not section-wide). An entry with an empty reason, an unknown rule
//! id, a missing field or a key canon does not know is `brief.waiver-invalid`,
//! never a silent section-wide waiver; a frontmatter that is not YAML, or has
//! a key canon does not know, is `brief.frontmatter-invalid` and no waiver of
//! it is read. A finding about the whole brief (no section: the total of
//! `prose.length`) is waived with the section key `brief`. The frontmatter is
//! outside the contract (0.62), so a waiver added after the approval keeps it.
//! No waiver clears `prose.code-citation` or `brief.stray-heading` on a draft.
//!
//! # Flow coverage
//! The flow rules read scenarios through [`flow_scenarios`], the one
//! place that maps a flow step to its scenarios by their
//! `@flow:<change>.<F-id>` tag (0.19 D4), written by `canon scenarios create
//! --flow <F-id>`. It reads the spec roots' `.feature` files through the
//! scan `canon inventory sync` uses (`canon_fmt::gherkin`), so a tag
//! counts as soon as it is written. `canon status` joins the same index
//! to each scenario's evidence and review state.
//!
//! # `canon briefs get`
//! Prints the brief's state, the guidance of every empty section in the
//! brief's language ([`crate::brief_template::guidance`]) and the next one to
//! three steps (`shape`, `clarify`, `harden`, `align`, `polish`, `approve`,
//! or `migrate` for an old-format brief), derived from the findings. It never
//! edits.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use canon_gate::{GateContext, GateCtx};
use canon_ingest::brief::{Brief, Frontmatter, Line};
use canon_ingest::contract::{self, ContractChanges, Layout};
use canon_ingest::markdown::{fence_of, field};
use canon_model::files::brief::{CHORE_SECTIONS, FEATURE_SECTIONS};
use canon_model::{paths, ChangeId, SubjectStatus};
use canon_store::snapshot::Snapshot;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advisory::Tolerance;
use crate::brief_refs::{RefFinding, Refs};
use crate::brief_template::{guidance, heading_of, ChangeKind, Role, CHORE_CATEGORIES};
use crate::brief_words::{self, Words};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::language::{Language, Resolved, Shipped, Tally};
use crate::record_scope;

/// Exit code for blocker findings (D4: a finding is exit 1).
const EXIT_BLOCKERS: u8 = crate::cli_error::EXIT_FAILED;

/// A finding's severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Blocker,
    Advisory,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Blocker => "blocker",
            Severity::Advisory => "advisory",
        }
    }
}

/// Every rule id and its severity. A waiver names one of these.
pub const RULES: [(&str, Severity); 45] = [
    ("brief.section-missing", Severity::Blocker),
    ("brief.section-duplicate", Severity::Blocker),
    ("brief.section-order", Severity::Blocker),
    ("brief.placeholder", Severity::Blocker),
    ("brief.flow-no-steps", Severity::Blocker),
    ("brief.flow-duplicate-id", Severity::Blocker),
    ("brief.detail-mismatch", Severity::Blocker),
    ("brief.flow-uncovered", Severity::Blocker),
    ("brief.flow-no-failure", Severity::Blocker),
    ("brief.chore-section", Severity::Blocker),
    ("brief.chore-category", Severity::Blocker),
    ("brief.chore-empty", Severity::Blocker),
    ("brief.waiver-invalid", Severity::Blocker),
    ("brief.frontmatter-invalid", Severity::Blocker),
    ("brief.old-format", Severity::Blocker),
    ("brief.design-ref", Severity::Blocker),
    ("brief.conditional-ref", Severity::Blocker),
    ("brief.module-place", Severity::Blocker),
    ("brief.imports", Severity::Blocker),
    ("brief.stray-heading", Severity::Blocker),
    ("brief.unattributed", Severity::Blocker),
    ("brief.legacy", Severity::Advisory),
    (brief_words::DELETION_RULE, Severity::Advisory),
    (brief_words::CONTACT_RULE, Severity::Advisory),
    (brief_words::NO_KIND_RULE, Severity::Advisory),
    (brief_words::TOUCHES_MISSING_RULE, Severity::Advisory),
    (REPLACED_RULE, Severity::Advisory),
    (crate::brief_refs::PINS_CHANGED_RULE, Severity::Advisory),
    (crate::brief_refs::DESIGN_PATH_RULE, Severity::Advisory),
    ("prose.evaluative", Severity::Advisory),
    ("prose.connective", Severity::Advisory),
    ("prose.contrast", Severity::Advisory),
    ("prose.colloquial", Severity::Advisory),
    ("prose.degree", Severity::Advisory),
    ("prose.sentence-length", Severity::Advisory),
    ("prose.paragraph-length", Severity::Advisory),
    ("prose.key-sentence", Severity::Advisory),
    ("prose.code-citation", Severity::Blocker),
    ("prose.parenthetical", Severity::Advisory),
    ("prose.decision-history", Severity::Advisory),
    ("prose.ai-vocabulary", Severity::Advisory),
    ("prose.ko-ending", Severity::Advisory),
    ("prose.ja-ending", Severity::Advisory),
    ("prose.ja-wording", Severity::Advisory),
    ("prose.length", Severity::Advisory),
];

/// The blocker rules that grade the scenarios against the brief rather than
/// the brief itself. They gate shipping; `canon briefs approve` ignores them,
/// since a scope is approved before its scenarios exist (0.19 D3).
pub const COVERAGE_RULES: [&str; 2] = ["brief.flow-uncovered", "brief.flow-no-failure"];

/// The non-waivable blocker emitted when an unapproved brief in a delegated repo lacks a valid author record.
pub const UNATTRIBUTED_RULE: &str = "brief.unattributed";

/// A line of `Decisions this replaces` that names no record or no answer. No waiver hides it.
pub(crate) const REPLACED_RULE: &str = "brief.replaced-decision";
/// A brief cites no code.
const CODE_CITATION_RULE: &str = "prose.code-citation";
/// A `##` heading no contract section holds.
const STRAY_HEADING_RULE: &str = "brief.stray-heading";

/// The blockers of a draft only: an approved or shipped brief skips them, and a draft takes no waiver of them.
fn is_draft_rule(rule: &str) -> bool {
    [CODE_CITATION_RULE, STRAY_HEADING_RULE].contains(&rule.trim())
}

/// Whether `finding` is one of the two a code name raises on a draft: the citation, and a waiver of its rule, which a draft
/// does not take. A standing approving review lets both by at approval (0.62.3).
pub(crate) fn names_code(finding: &Finding) -> bool {
    finding.rule == CODE_CITATION_RULE
        || (finding.rule == "brief.waiver-invalid"
            && finding.excerpt.starts_with("rule prose.code-citation "))
}

fn severity_of(rule: &str) -> Option<Severity> {
    RULES
        .iter()
        .find(|(id, _)| *id == rule)
        .map(|(_, severity)| *severity)
}

/// One finding.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Finding {
    pub rule: String,
    pub severity: Severity,
    /// The section key the finding is in; `None` for a whole-brief finding.
    pub section: Option<String>,
    pub line: usize,
    pub excerpt: String,
    pub hint: String,
    /// The phrase, date, path or value the rule matched, as its own field so
    /// `match=` never depends on the 80-character excerpt or the hint's wording.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<String>,
}

/// A prose hit of one sentence: the rule, the matched value and the hint.
struct Hit {
    rule: &'static str,
    matched: String,
    hint: String,
}

/// One waiver comment, with the severity of the rule it waives and
/// whether it matched a finding.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Waiver {
    pub rule: String,
    pub section: String,
    pub reason: String,
    pub line: usize,
    pub severity: Option<Severity>,
    pub applied: bool,
    /// `match="<text>"`: the waiver clears only the findings whose excerpt or
    /// matched text contains it; `None` clears the rule in the whole section.
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    pub match_text: Option<String>,
}

/// The finding counts `canon status` shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Counts {
    pub blockers: usize,
    pub advisories: usize,
}

/// What reading a brief found.
#[derive(Debug, Clone)]
pub struct Evaluation {
    pub findings: Vec<Finding>,
    pub waivers: Vec<Waiver>,
    /// Fewer than two known section headings: a pre-0.19 brief, read as before.
    pub legacy: bool,
    /// The brief is in the format canon 0.30 and earlier wrote: it gets one
    /// blocker, [`OLD_FORMAT_RULE`], and no section rule.
    pub old_format: bool,
    /// The keys of the sections that hold nothing yet, in brief order.
    pub empty_sections: Vec<String>,
    /// Lines of the questions section that are not a "none" answer.
    pub open_questions: usize,
    /// What the brief's `Approved:` line says about its text (0.19 D3).
    pub approval: crate::brief::Approval,
    /// Whether the check took the brief as approved: an approval of this text (or a pre-0.19 line with no digest), and
    /// for the readers that go on past an edit, one that holds ([`crate::brief::Approval::Carried`]).
    pub approved: bool,
    /// The pinned design citations read, sorted: `Some` when a design `pin` is on for the brief (0.62).
    pub pins: Option<Vec<String>>,
}

impl Evaluation {
    pub fn counts(&self) -> Counts {
        let blockers = self
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Blocker)
            .count();
        Counts {
            blockers,
            advisories: self.findings.len() - blockers,
        }
    }

    fn has(&self, rules: &[&str]) -> bool {
        self.findings
            .iter()
            .any(|f| rules.contains(&f.rule.as_str()))
    }
}

// ───────────────────────────── flow coverage ─────────────────────────────

/// One scenario a flow step points at.
#[derive(Debug, Clone)]
pub struct FlowScenario {
    /// The scenario's `<area>.<surface>.<nn>` id.
    pub id: String,
    pub title: String,
    /// Whether it is tagged `@case:failure`.
    pub failure: bool,
}

/// Flow step id (`F1`) → the scenarios tagged `@flow:<change>.<F-id>`.
pub type FlowIndex = BTreeMap<String, Vec<FlowScenario>>;

/// Why a flow lookup could not answer.
#[derive(Debug, thiserror::Error)]
pub enum FlowError {
    /// `canon.yaml`'s spec roots cannot be read.
    #[error(transparent)]
    SpecRoots(#[from] crate::inventory::InventoryError),
    /// No operand named the change and the repo's only live change could not be picked.
    #[error("{} — {}; name the change as the operand", .0.code(), .0.message())]
    ChangeUnresolved(#[source] CliError),
    /// The change has no `brief.md` to read flow steps from.
    #[error("change `{change}` has no brief at {}/{change}/brief.md; write it with `canon changes create`", paths::CHANGES_DIR)]
    NoBrief { change: String },
    /// The brief is in the old format: its flow steps are not read.
    #[error("{}", crate::old_briefs::message(&[(change.as_str(), what.as_str())]))]
    OldFormat { change: String, what: String },
    /// The brief defines no flow step at all.
    #[error("the brief of change `{change}` defines no flow steps (`F1`, `F2`, …); write the flow first")]
    NoFlowSteps { change: String },
    /// The brief defines steps, but not the one asked for.
    #[error("the brief of change `{change}` defines no flow step `{flow}` (it has {known})")]
    UnknownFlowStep {
        change: String,
        flow: String,
        known: String,
    },
    /// The ledger cannot be read into a gate context.
    #[error(transparent)]
    Ledger(#[from] canon_gate::GateContextError),
    /// A spec root directory of canon.yaml cannot be read (`SPEC_ROOT_DENIED`, `SPEC_ROOT_INVALID`, `SPEC_ROOT_UNAVAILABLE`).
    #[error("spec root `{root}` cannot be read: {source}")]
    SpecRootDir {
        root: String,
        #[source]
        source: std::io::Error,
    },
    /// No subject carries the id.
    #[error("no subject `{0}`")]
    NoSubject(String),
    /// The subject has adopted no change.
    #[error("subject `{0}` has not adopted a change; run `canon changes create --id <slug> --subject {0}`")]
    NoAdoptedChange(String),
}

/// The scenarios pointing at `change`'s flow steps (module doc, "Flow
/// coverage"): the one function the `@flow:` tag lookup lives in. It
/// reads the `.feature` files under the spec roots through the same
/// Gherkin scan `canon inventory sync` indexes them with (one scan per
/// file per process, [`crate::inventory::feature_file_scan`]), so the
/// gate, status and the brief rules cannot disagree, and a tag written a
/// moment ago counts without a sync.
pub fn flow_scenarios(repo: &Path, change: &ChangeId) -> Result<FlowIndex, FlowError> {
    flow_scenarios_among(repo, &crate::scenario_state::local_states(repo), change)
}

/// [`flow_scenarios`] for a caller that holds the ledger's `scenario_state` records.
fn flow_scenarios_among(
    repo: &Path,
    states: &[canon_model::ScenarioState],
    change: &ChangeId,
) -> Result<FlowIndex, FlowError> {
    Ok(flow_indexes(repo, states)?
        .remove(change.as_str())
        .unwrap_or_default())
}

/// [`flow_scenarios`] for a command that asks about several changes: the `.feature` files are walked when the first one
/// is asked for, and once.
#[derive(Debug)]
pub struct FlowScenarios<'a> {
    repo: &'a Path,
    states: &'a [canon_model::ScenarioState],
    by_change: std::cell::OnceCell<Result<BTreeMap<String, FlowIndex>, FlowError>>,
}

impl<'a> FlowScenarios<'a> {
    /// `states` are the ledger's `scenario_state` records: a retired or superseded scenario covers no step.
    pub fn lazy(repo: &'a Path, states: &'a [canon_model::ScenarioState]) -> Self {
        Self {
            repo,
            states,
            by_change: std::cell::OnceCell::new(),
        }
    }

    /// [`Self::lazy`] over an index the caller has already made, from scans it took itself ([`flow_indexes_over`]).
    pub(crate) fn made(
        repo: &'a Path,
        states: &'a [canon_model::ScenarioState],
        by_change: Result<BTreeMap<String, FlowIndex>, FlowError>,
    ) -> Self {
        Self {
            repo,
            states,
            by_change: std::cell::OnceCell::from(by_change),
        }
    }

    /// The scenarios pointing at `change`'s flow steps; empty when none does.
    pub fn of(&self, change: &ChangeId) -> Result<&FlowIndex, &FlowError> {
        static NONE: FlowIndex = FlowIndex::new();
        self.by_change
            .get_or_init(|| flow_indexes(self.repo, self.states))
            .as_ref()
            .map(|by_change| by_change.get(change.as_str()).unwrap_or(&NONE))
    }
}

/// The [`FlowIndex`] of every change a `@flow:<change>.<F-id>` tag names, by change id.
fn flow_indexes(
    repo: &Path,
    states: &[canon_model::ScenarioState],
) -> Result<BTreeMap<String, FlowIndex>, FlowError> {
    flow_indexes_over(repo, states, |path, each| {
        let Some(file) = crate::inventory::feature_file_scan(path) else {
            return;
        };
        for scenario in &file.scan.scenarios {
            each(
                &scenario.scenario_id,
                &scenario.title,
                scenario.case_tags.iter().any(|c| c == "failure"),
                &scenario.flow_tags,
            );
        }
    })
}

/// A scenario of a `.feature` file that points at a flow step: all the flow rules take of the file.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub(crate) struct TaggedScenario {
    pub id: String,
    pub title: String,
    pub failure: bool,
    /// The `@flow:` tags, `<change>.<F-id>`.
    pub flows: Vec<String>,
}

impl TaggedScenario {
    /// The tagged scenarios of the file at `path`, none when it is not text; `None` when it cannot be read.
    pub(crate) fn of_file(path: &Path) -> Option<Vec<TaggedScenario>> {
        let Some(file) = crate::inventory::feature_file_scan(path) else {
            return std::fs::read(path).ok().map(|_| Vec::new());
        };
        Some(
            file.scan
                .scenarios
                .iter()
                .filter(|scenario| !scenario.flow_tags.is_empty())
                .map(|scenario| TaggedScenario {
                    id: scenario.scenario_id.clone(),
                    title: scenario.title.clone(),
                    failure: scenario.case_tags.iter().any(|c| c == "failure"),
                    flows: scenario.flow_tags.clone(),
                })
                .collect(),
        )
    }
}

/// What [`flow_indexes_over`] is told of one scenario: its id, title, whether it is a failure case, and its `@flow:` tags.
pub(crate) type EachScenario<'a> = dyn FnMut(&str, &str, bool, &[String]) + 'a;

/// The [`FlowIndex`] of every change, from the scenarios `scan` gives of each `.feature` file of the spec roots.
pub(crate) fn flow_indexes_over(
    repo: &Path,
    states: &[canon_model::ScenarioState],
    mut scan: impl FnMut(&Path, &mut EachScenario<'_>),
) -> Result<BTreeMap<String, FlowIndex>, FlowError> {
    let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))?;
    let closed = crate::scenario_state::closed_scenario_keys(states);
    let mut by_change: BTreeMap<String, FlowIndex> = BTreeMap::new();
    for root in roots {
        // A root the system refuses, that is no directory, or that fails in a way a repeat can pass is refused; a root that is not there holds no scenarios.
        match canon_store::eio::read_dir(&root.root) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(FlowError::SpecRootDir {
                    root: root.id.as_str().to_string(),
                    source,
                })
            }
        }
        for path in canon_fmt::util::feature_files(&root.root) {
            scan(&path, &mut |id, title, failure, flows| {
                if closed.contains(&(root.id.as_str(), id)) {
                    return;
                }
                // A change id holds no dot, so the first one ends it.
                for (change, step) in flows.iter().filter_map(|tag| tag.split_once('.')) {
                    let steps = by_change
                        .entry(change.to_string())
                        .or_default()
                        .entry(step.to_string())
                        .or_default();
                    if !steps.iter().any(|s| s.id == id) {
                        steps.push(FlowScenario {
                            id: id.to_string(),
                            title: title.to_string(),
                            failure,
                        });
                    }
                }
            });
        }
    }
    Ok(by_change)
}

/// The changes the `@flow:<change>.<F-id>` tags of every scenario name
/// (0.25 D1), keyed by spec root and scenario id, in tag order, read
/// through the same Gherkin scan as [`flow_scenarios`]. Each spec root is
/// walked on its first lookup, and once: a command that never asks pays no
/// walk, one that asks about one scenario walks only that scenario's root,
/// and one that asks per scenario walks each root once.
#[derive(Debug)]
pub struct FlowChangesIndex(std::cell::OnceCell<Vec<RootFlows>>);

/// The spec roots of one project id of a [`FlowChangesIndex`] (in
/// configuration order) and, once read, their scenarios' flow changes by
/// scenario id.
#[derive(Debug)]
struct RootFlows {
    id: String,
    roots: Vec<std::path::PathBuf>,
    flows: std::cell::OnceCell<BTreeMap<String, Vec<ChangeId>>>,
}

impl FlowChangesIndex {
    /// An index that reads the spec configuration and walks a root on first
    /// lookup.
    pub fn lazy() -> Self {
        Self(std::cell::OnceCell::new())
    }

    /// The changes the `@flow:` tags of scenario `scenario_id` in spec
    /// root `project` name, in tag order. Empty for an untagged scenario,
    /// an unknown root or an unreadable spec configuration.
    pub fn changes_of(
        &self,
        repo: &Path,
        project: &canon_model::ProjectId,
        scenario_id: &canon_model::ScenarioId,
    ) -> &[ChangeId] {
        let roots = self.0.get_or_init(|| {
            let mut grouped: Vec<RootFlows> = Vec::new();
            for root in
                crate::inventory::load_spec_roots(&repo.join("canon.yaml")).unwrap_or_default()
            {
                match grouped
                    .iter_mut()
                    .find(|group| group.id == root.id.as_str())
                {
                    Some(group) => group.roots.push(root.root),
                    None => grouped.push(RootFlows {
                        id: root.id.as_str().to_string(),
                        roots: vec![root.root],
                        flows: std::cell::OnceCell::new(),
                    }),
                }
            }
            grouped
        });
        let Some(group) = roots.iter().find(|group| group.id == project.as_str()) else {
            return &[];
        };
        group
            .flows
            .get_or_init(|| Self::walk(&group.roots))
            .get(scenario_id.as_str())
            .map_or(&[], Vec::as_slice)
    }

    fn walk(roots: &[std::path::PathBuf]) -> BTreeMap<String, Vec<ChangeId>> {
        let mut flows: BTreeMap<String, Vec<ChangeId>> = BTreeMap::new();
        for path in roots
            .iter()
            .flat_map(|root| canon_fmt::util::feature_files(root))
        {
            let Some(file) = crate::inventory::feature_file_scan(&path) else {
                continue;
            };
            for scenario in &file.scan.scenarios {
                for tag in &scenario.flow_tags {
                    let Some(change) = tag
                        .rsplit_once('.')
                        .and_then(|(change, _)| ChangeId::parse(change).ok())
                    else {
                        continue;
                    };
                    let changes = flows.entry(scenario.scenario_id.clone()).or_default();
                    if !changes.contains(&change) {
                        changes.push(change);
                    }
                }
            }
        }
        flows
    }
}

/// The flow step ids `change`'s brief defines, in order; empty for a
/// legacy brief or no brief.
pub fn flow_ids(repo: &Path, change: &ChangeId) -> Vec<String> {
    let Some(path) = crate::brief::canon_brief(repo, change) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let brief = canon_ingest::brief::parse(&text);
    let secs = sections(&brief);
    let mut sink = Out {
        findings: Vec::new(),
    };
    flow_and_detail(&mut sink, &secs)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

/// The `<change>.<F-id>` value of the `@flow:` tag `canon scenarios create
/// --flow <flow>` writes. The change is `change` when given, else the
/// newest change `subject` adopted, else the repo's only live change.
/// Refuses a flow id the change's brief does not define.
pub fn flow_tag_value(
    repo: &Path,
    subject: Option<&canon_model::SubjectId>,
    change: Option<&ChangeId>,
    flow: &str,
) -> Result<String, FlowError> {
    let change = match (change, subject) {
        (Some(change), _) => change.clone(),
        (None, Some(subject)) => newest_change_of(repo, subject)?,
        (None, None) => resolve_change(repo, None)
            .map(|(change, _)| change)
            .map_err(FlowError::ChangeUnresolved)?,
    };
    let Some(path) = crate::brief::canon_brief(repo, &change) else {
        return Err(FlowError::NoBrief {
            change: change.as_str().to_string(),
        });
    };
    if let Some(old) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| canon_ingest::brief::parse(&text).old_format)
    {
        return Err(FlowError::OldFormat {
            change: change.as_str().to_string(),
            what: old.describe(),
        });
    }
    let ids = flow_ids(repo, &change);
    if ids.iter().any(|id| id == flow) {
        return Ok(format!("{}.{flow}", change.as_str()));
    }
    Err(if ids.is_empty() {
        FlowError::NoFlowSteps {
            change: change.as_str().to_string(),
        }
    } else {
        FlowError::UnknownFlowStep {
            change: change.as_str().to_string(),
            flow: flow.to_string(),
            known: ids.join(", "),
        }
    })
}

/// The newest change `subject` adopted ([`canon_gate::spec_coverage::subject_change_ids`]'s last).
pub fn newest_change_of(
    repo: &Path,
    subject: &canon_model::SubjectId,
) -> Result<ChangeId, FlowError> {
    use canon_gate::spec_coverage::{latest_subjects, subject_change_ids};
    let registry = canon_policy::SchemaRegistry::load();
    let ctx = GateContext::load(GateCtx::from_repo(repo), &registry, chrono::Utc::now())?;
    let found = latest_subjects(&ctx)
        .into_iter()
        .find(|s| &s.subject_id == subject)
        .ok_or_else(|| FlowError::NoSubject(subject.as_str().to_string()))?;
    subject_change_ids(&ctx, found)
        .pop()
        .ok_or_else(|| FlowError::NoAdoptedChange(subject.as_str().to_string()))
}

// ───────────────────────────── document scan ─────────────────────────────

/// One section of a brief: its key and role (from its heading), the line of
/// its heading and the lines from the heading to the next section.
struct Section<'a> {
    key: String,
    role: Role,
    marker_line: usize,
    lines: Vec<&'a Line>,
}

impl Section<'_> {
    /// The lines after the section's own heading, blanks dropped.
    fn body(&self) -> Vec<&Line> {
        let mut heading_seen = false;
        self.lines
            .iter()
            .copied()
            .filter(|l| !l.text.trim().is_empty())
            .filter(|l| {
                if !heading_seen && l.text.trim_start().starts_with('#') {
                    heading_seen = true;
                    return false;
                }
                true
            })
            .collect()
    }
}

fn sections(brief: &Brief) -> Vec<Section<'_>> {
    brief
        .sections
        .iter()
        .map(|section| Section {
            key: section.key.to_string(),
            role: section.role,
            marker_line: section.line,
            lines: brief.section_lines(section).iter().collect(),
        })
        .collect()
}

pub(crate) fn excerpt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 80 {
        format!("{}…", flat.chars().take(80).collect::<String>())
    } else {
        flat
    }
}

/// A step id (`F1`) at the start of `s`, after the markers a list item or
/// heading may carry (`1.`, `-`, `###`, `**`, `[`).
fn leading_flow_id(s: &str) -> Option<String> {
    let mut s = s.trim_start();
    s = s.trim_start_matches('#').trim_start();
    s = s.trim_start_matches(['-', '*']).trim_start();
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && s[digits..].starts_with(['.', ')']) {
        s = s[digits + 1..].trim_start();
    }
    s = s.trim_start_matches(['*', '[']);
    let rest = s.strip_prefix('F')?;
    let n = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if n == 0 || rest[n..].chars().next().is_some_and(char::is_alphanumeric) {
        return None;
    }
    Some(format!("F{}", &rest[..n]))
}

// ───────────────────────────── the rules ─────────────────────────────

struct Out {
    findings: Vec<Finding>,
}

impl Out {
    fn push(
        &mut self,
        rule: &str,
        section: Option<&str>,
        line: usize,
        excerpt: String,
        hint: String,
    ) {
        let severity = severity_of(rule).expect("every emitted rule is in RULES");
        self.findings.push(Finding {
            rule: rule.to_string(),
            severity,
            section: section.map(str::to_string),
            line,
            excerpt,
            hint,
            matched: None,
        });
    }

    /// A finding of [`crate::brief_refs`]: a blocker, or an advisory for a citation of an approved brief that no longer holds.
    fn push_ref(&mut self, found: RefFinding) {
        self.findings.push(finding_of(found));
    }

    fn push_hit(&mut self, hit: Hit, section: Option<&str>, line: usize, excerpt: String) {
        self.push(hit.rule, section, line, excerpt, hit.hint);
        if let Some(finding) = self.findings.last_mut() {
            finding.matched = Some(hit.matched);
        }
    }
}

fn finding_of(found: RefFinding) -> Finding {
    let severity = if found.advisory {
        Severity::Advisory
    } else {
        severity_of(found.rule).expect("every emitted rule is in RULES")
    };
    Finding {
        rule: found.rule.to_string(),
        severity,
        section: None,
        line: found.line,
        excerpt: found.excerpt,
        hint: found.hint,
        matched: found.matched,
    }
}

/// The rule id of the one blocker an old-format brief gets.
pub const OLD_FORMAT_RULE: &str = "brief.old-format";

/// Reads `text` against the rules. `flows` is `Some` once the subject is
/// `building` or later: only then do the flow-coverage rules apply.
pub fn evaluate(
    text: &str,
    resolved: &Resolved,
    flows: Option<&FlowIndex>,
    refs: Option<&Refs>,
) -> Evaluation {
    let rules = RepoRules {
        language: resolved,
        words: &Words::default(),
    };
    evaluate_with_approval(text, rules, flows, refs, None, false, &|| false)
}

/// What a repository's settings read a brief by: its language, and the words a delegated approval asks about.
#[derive(Debug, Clone, Copy)]
pub struct RepoRules<'a> {
    pub language: &'a Resolved,
    pub words: &'a Words,
}

/// Like [`evaluate`], using an authoritative `approval_override` (e.g. from `change_state`
/// `approved` records in 0.58b F4) when supplied instead of reading `Approved:` lines directly. `carries` says whether an
/// approval that holds past an edit counts: not for `canon briefs check` and a new approval, which judge the text itself.
pub fn evaluate_with_approval(
    text: &str,
    rules: RepoRules<'_>,
    flows: Option<&FlowIndex>,
    refs: Option<&Refs>,
    approval_override: Option<crate::brief::Approval>,
    carries: bool,
    shipped: &dyn Fn() -> bool,
) -> Evaluation {
    let RepoRules {
        language: resolved,
        words,
    } = rules;
    let language = &resolved.language;
    let approval = approval_override.unwrap_or_else(|| crate::brief::approval_of(text));
    let approved = approval.covers_text() || (carries && approval.approved());
    // The contract is laid out over `\n` line endings, so every rule reads the same lines.
    let unix: Cow<'_, str> = if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    };
    let text = unix.as_ref();
    let brief = canon_ingest::brief::parse(text);
    if let Some(old) = &brief.old_format {
        let mut out = Out {
            findings: Vec::new(),
        };
        out.push(
            OLD_FORMAT_RULE,
            None,
            old.markers.first().map_or(1, |m| m.line),
            old.describe(),
            format!("this brief is in the format canon 0.30 and earlier wrote; {}, and until then no section rule is applied and its waiver comments are not read", crate::served::or("run `canon migrate` (it previews first and writes nothing)", "rewrite it with `## ` headings and save it with `canon texts put`")),
        );
        return Evaluation {
            findings: out.findings,
            waivers: Vec::new(),
            legacy: false,
            old_format: true,
            empty_sections: Vec::new(),
            open_questions: 0,
            approval,
            approved,
            pins: None,
        };
    }
    let secs = sections(&brief);
    if secs.is_empty() {
        let mut out = Out {
            findings: Vec::new(),
        };
        out.push(
            "brief.legacy",
            None,
            1,
            "fewer than two known section headings".to_string(),
            "a pre-0.19 brief is read as before; the structure and prose rules do not apply to it. `canon changes create` writes the PRD format".to_string(),
        );
        word_rules(&mut out, text, &brief, words);
        let (mut findings, waivers) =
            apply_waivers(out.findings, brief.frontmatter.as_ref(), false);
        replaced_findings(&mut findings, text, language);
        return Evaluation {
            findings,
            waivers,
            legacy: true,
            old_format: false,
            empty_sections: Vec::new(),
            open_questions: 0,
            approval,
            approved,
            pins: None,
        };
    }

    let kind = if brief.kind == canon_model::files::brief::Kind::Chore {
        ChangeKind::Chore
    } else {
        ChangeKind::Feature
    };
    let mut out = Out {
        findings: Vec::new(),
    };
    structure(&mut out, &secs, &brief.other_h2, kind);
    placeholders(&mut out, &secs, language);
    match kind {
        ChangeKind::Feature => {
            let flow_ids = flow_and_detail(&mut out, &secs);
            if let Some(index) = flows {
                coverage(&mut out, &secs, &flow_ids, index);
            }
        }
        ChangeKind::Chore => chore_rules(&mut out, &secs),
    }
    let judged: Vec<&Section> = secs
        .iter()
        .filter(|s| kind == ChangeKind::Feature || kind.sections().iter().any(|k| k.key == s.key))
        .collect();
    for section in &judged {
        let Some(scope) = scope_of(section) else {
            continue;
        };
        let Some(shipped) =
            crate::language::section_language(resolved, &section_tally(section)).prose_rules()
        else {
            continue;
        };
        prose(&mut out, section, shipped, scope);
    }
    lengths(&mut out, &judged, resolved);
    let mut pins = None;
    let mut pins_changed = None;
    if kind == ChangeKind::Feature {
        if let Some(refs) = refs {
            let checked = refs.check(text, &brief);
            for found in checked.findings {
                out.push_ref(found);
            }
            pins = checked.pins;
            pins_changed = checked.changed;
        }
    }
    let required = refs.map_or_default(Refs::required_sections);
    let layout = contract::layout(text, &required);
    for (line, heading) in &layout.stray_headings {
        out.push(
            STRAY_HEADING_RULE,
            None,
            *line,
            excerpt(&format!("## {heading}")),
            format!("`## {heading}` is neither a section canon knows nor one the repository requires, and no contract section holds it (it sits above the first section or under `## Materials`); make it a `###` heading or move its text into a section"),
        );
    }
    code_citations(&mut out, text, &brief, &layout);
    touches_rules(&mut out, &brief, words);
    word_rules(&mut out, text, &brief, words);
    let open_questions = secs.iter().find(|s| s.key == "questions").map_or(0, |s| {
        s.body().iter().filter(|l| !is_none_answer(&l.text)).count()
    });
    let empty_sections: Vec<String> = secs
        .iter()
        .filter(|s| s.body().is_empty())
        .map(|s| s.key.clone())
        .collect();

    // `shipped` reads the ledger, so it is asked only when the answer matters.
    let touches_draft_rule = out.findings.iter().any(|f| is_draft_rule(&f.rule))
        || brief
            .frontmatter
            .iter()
            .flat_map(|f| f.waivers.iter())
            .any(|w| w.rule.as_deref().is_some_and(is_draft_rule));
    let draft = touches_draft_rule && !approved && !shipped();
    let (mut findings, waivers) = apply_waivers(out.findings, brief.frontmatter.as_ref(), draft);
    if !draft {
        findings.retain(|f| !is_draft_rule(&f.rule));
    }
    // Added after the waivers: none hides it.
    if let Some(changed) = pins_changed {
        findings.push(finding_of(changed));
        findings.sort_by_key(|f| f.line);
    }
    replaced_findings(&mut findings, text, language);
    Evaluation {
        findings,
        waivers,
        legacy: false,
        old_format: false,
        empty_sections,
        open_questions,
        approval,
        approved,
        pins,
    }
}

/// Adds what `Decisions this replaces` leaves unsaid, after the waivers.
fn replaced_findings(findings: &mut Vec<Finding>, text: &str, language: &Language) {
    let mut out = Out {
        findings: Vec::new(),
    };
    for entry in crate::brief_parts::unrecorded(text, language) {
        out.push(
            REPLACED_RULE,
            None,
            entry.line,
            excerpt(&entry.text),
            "write `<record>: <the answer then>`; the record is `decision:<reference>`, an address, `#<number>`, `<owner/name>#<number>`, a commit or `evidence:<id>`".to_string(),
        );
    }
    if !out.findings.is_empty() {
        findings.append(&mut out.findings);
        findings.sort_by_key(|f| f.line);
    }
}

/// The citations of pinned files in `text` that fail and no waiver clears, judged as on a brief not yet approved, a
/// citation that names no commit included: what keeps a new approval of an approved brief from being recorded.
pub(crate) fn failing_pins(repo: &Path, path: &Path, text: &str) -> Result<Vec<Finding>, CliError> {
    let Some(refs) = Refs::load(repo, path, false)? else {
        return Ok(Vec::new());
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let brief = canon_ingest::brief::parse(&text);
    let found = refs
        .check(&text, &brief)
        .findings
        .into_iter()
        .filter(|f| f.failed_pin)
        .map(finding_of)
        .collect();
    Ok(apply_waivers(found, brief.frontmatter.as_ref(), false).0)
}

/// Whether `text` is a chore brief ([`canon_ingest::brief::is_chore`]).
pub fn is_chore(text: &str) -> bool {
    canon_ingest::brief::is_chore(text)
}

pub(crate) fn is_none_answer(line: &str) -> bool {
    let word = line
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    [
        "none",
        "n/a",
        "없음",
        "해당 없음",
        "なし",
        "特になし",
        "該当なし",
    ]
    .contains(&word.as_str())
}

/// Missing, duplicated and out-of-order sections. A missing section whose
/// heading is nearly there (`## Intnet`, `## intent`) names that heading.
fn structure(out: &mut Out, secs: &[Section], other_h2: &[(usize, String)], kind: ChangeKind) {
    let expected_sections = kind.sections();
    for expected in expected_sections {
        let found: Vec<&Section> = secs.iter().filter(|s| s.key == expected.key).collect();
        let heading = heading_of(expected.key);
        if found.is_empty() {
            let hint = match canon_ingest::brief::near_miss(heading, other_h2) {
                Some((line, text)) => format!(
                    "`## {text}` on line {line} is not a known heading; rename it `## {heading}`"
                ),
                None => format!("add a `## {heading}` heading and write the section"),
            };
            out.push(
                "brief.section-missing",
                Some(expected.key),
                1,
                format!("no `{}` section", expected.key),
                hint,
            );
        }
        for extra in found.iter().skip(1) {
            out.push(
                "brief.section-duplicate",
                Some(expected.key),
                extra.marker_line,
                format!("second `{heading}` heading"),
                "keep one section per key".to_string(),
            );
        }
    }
    let order = |key: &str| expected_sections.iter().position(|s| s.key == key);
    let known: Vec<(&Section, usize)> = secs
        .iter()
        .filter_map(|s| order(&s.key).map(|o| (s, o)))
        .collect();
    if let Some(pair) = known.windows(2).find(|w| w[1].1 < w[0].1) {
        let section = pair[1].0;
        out.push(
            "brief.section-order",
            Some(&section.key),
            section.marker_line,
            format!("`{}` follows `{}`", section.key, pair[0].0.key),
            format!(
                "sections go in this order: {}",
                expected_sections
                    .iter()
                    .map(|s| s.key)
                    .collect::<Vec<_>>()
                    .join(" → ")
            ),
        );
    }
    if let Some(at) = secs.iter().position(|s| s.key == "materials") {
        for extra in secs[at + 1..].iter().filter(|s| s.key == "materials") {
            out.push(
                "brief.section-duplicate",
                Some("materials"),
                extra.marker_line,
                format!("second `{}` heading", heading_of("materials")),
                "keep one section per key".to_string(),
            );
        }
    }
}

/// The chore rule set's own rules: no flow, detail or acceptance; one
/// valid category; invariants and checks that say something.
fn chore_rules(out: &mut Out, secs: &[Section]) {
    for section in secs
        .iter()
        .filter(|s| ["flow", "detail", "acceptance"].contains(&s.key.as_str()))
    {
        out.push(
            "brief.chore-section",
            Some(&section.key),
            section.marker_line,
            format!("a chore brief has no `{}` section", section.key),
            "a chore adds no flow, detail or acceptance; work that changes behavior is a feature change (`canon changes create` without `--change-kind chore`)".to_string(),
        );
    }
    if let Some(category) = secs.iter().find(|s| s.key == "category") {
        let body = category.body();
        if !body.is_empty() {
            let joined = body
                .iter()
                .map(|l| l.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
            let value = joined
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            if !CHORE_CATEGORIES.contains(&value.as_str()) {
                out.push(
                    "brief.chore-category",
                    Some("category"),
                    body[0].no,
                    excerpt(&joined),
                    format!(
                        "the category is exactly one of: {}",
                        CHORE_CATEGORIES.join(", ")
                    ),
                );
            }
        }
    }
    for key in ["invariants", "checks"] {
        let Some(section) = secs.iter().find(|s| s.key == key) else {
            continue;
        };
        let body = section.body();
        if !body.is_empty() && body.iter().all(|l| is_none_answer(&l.text)) {
            out.push(
                "brief.chore-empty",
                Some(key),
                body[0].no,
                excerpt(&body[0].text),
                format!("a chore states what must not change and how that is checked; `{key}` cannot be \"none\""),
            );
        }
    }
}

/// Empty sections and `TODO`/`TBD`. An empty section is one not yet
/// written; its hint is that section's guidance, in the brief's language.
fn placeholders(out: &mut Out, secs: &[Section], language: &Language) {
    for section in secs {
        let body = section.body();
        if body.is_empty() {
            let key = section.key.as_str();
            out.push(
                "brief.placeholder",
                Some(key),
                section.marker_line,
                "the section is empty".to_string(),
                format!(
                    "write the section; if there is nothing to say, say so in one line. {}",
                    guidance(language, key)
                )
                .trim_end()
                .to_string(),
            );
        }
        for line in body {
            if line
                .text
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "TODO" || w == "TBD")
            {
                out.push(
                    "brief.placeholder",
                    Some(&section.key),
                    line.no,
                    excerpt(&line.text),
                    "resolve the TODO/TBD, or move it to the questions section".to_string(),
                );
            }
        }
    }
}

/// What the frontmatter's `touches` leaves unsaid (0.63.1): no value, or, where a delegation keeps something out, no key or
/// paths without a kind.
fn touches_rules(out: &mut Out, brief: &Brief, words: &Words) {
    let front = brief.frontmatter.as_ref();
    match front {
        Some(front) if front.touches_blank => out.push(
            "brief.placeholder",
            None,
            front.touches_line.unwrap_or(1),
            "touches:".to_string(),
            "write what the change touches: `touches: []` for none of `deletion`, `contact`, `hands`, `money`, else a list of those it does".to_string(),
        ),
        _ if !words.any_kept() => {}
        Some(front) if front.touches.is_some() || !front.problems.is_empty() => {
            if brief_words::names_no_kind(brief) {
                out.push(
                    brief_words::NO_KIND_RULE,
                    None,
                    front.touches_line.unwrap_or(1),
                    "`touches` names paths and no kind".to_string(),
                    "a delegation with `untouched` asks what the change does, not only where: add the kinds it has, or a `waive` entry with `rule: brief.no-kind`, `section: brief` and `reason` saying why it has none".to_string(),
                );
            }
        }
        _ => out.push(
            brief_words::TOUCHES_MISSING_RULE,
            None,
            1,
            "no `touches` in the frontmatter".to_string(),
            "say what the change touches: `touches: []` for none of `deletion`, `contact`, `hands`, `money`; a delegation with `untouched` leaves a brief without the key to a person".to_string(),
        ),
    }
}

/// The lines a delegated approval asks about (0.63.1), those of a kind `touches` declares left out.
fn word_rules(out: &mut Out, text: &str, brief: &Brief, words: &Words) {
    let declared = brief
        .frontmatter
        .as_ref()
        .and_then(|front| front.touches.as_deref())
        .unwrap_or_default();
    for line in brief_words::asked(text, brief, words) {
        if declared.contains(&line.touch) {
            continue;
        }
        let rule = brief_words::rule_of(line.touch);
        let kind = line.touch.as_str();
        let section = line.section;
        out.push(
            rule,
            (section != brief_words::WHOLE_BRIEF).then_some(section),
            line.line,
            line.text,
            format!("a delegation that keeps {kind} out asks for an answer to this line: add `{kind}` to `touches` when the change does that, else a `waive` entry with `rule: {rule}`, `section: {section}`, `match: \"<text of the line>\"` and `reason`"),
        );
    }
}

/// Flow-step rules and the detail-to-flow match. Returns the flow ids
/// (first occurrences, in order) with the line each is on.
fn flow_and_detail(out: &mut Out, secs: &[Section]) -> Vec<(String, usize)> {
    let Some(flow) = secs.iter().find(|s| s.key == "flow") else {
        return Vec::new();
    };
    let flow_body = flow.body();
    let mut ids: Vec<(String, usize)> = Vec::new();
    for line in &flow_body {
        if line.text.trim_start().starts_with('<') {
            continue;
        }
        if let Some(id) = leading_flow_id(&line.text) {
            if ids.iter().any(|(seen, _)| *seen == id) {
                out.push(
                    "brief.flow-duplicate-id",
                    Some("flow"),
                    line.no,
                    excerpt(&line.text),
                    format!("`{id}` is already a step; ids are stable and unique"),
                );
            } else {
                ids.push((id, line.no));
            }
        }
    }
    if ids.is_empty() && !flow_body.is_empty() {
        out.push(
            "brief.flow-no-steps",
            Some("flow"),
            flow_body[0].no,
            excerpt(&flow_body[0].text),
            format!("write the flow as a numbered list whose items start with `F1`, `F2`, …: `1. F1 …` (under `## {}`)", heading_of("flow")),
        );
    }
    let Some(detail) = secs.iter().find(|s| s.key == "detail") else {
        return ids;
    };
    let detail_body = detail.body();
    let headings: Vec<(String, usize)> = detail_body
        .iter()
        .filter(|l| l.text.trim_start().starts_with("###"))
        .map(|l| {
            (
                leading_flow_id(&l.text).unwrap_or_else(|| "?".to_string()),
                l.no,
            )
        })
        .collect();
    if !ids.is_empty() && !detail_body.is_empty() {
        let expected: Vec<&str> = ids.iter().map(|(id, _)| id.as_str()).collect();
        let actual: Vec<&str> = headings.iter().map(|(id, _)| id.as_str()).collect();
        if expected != actual {
            let at = (0..headings.len())
                .find(|&i| expected.get(i) != Some(&actual[i]))
                .and_then(|i| headings.get(i))
                .map_or(detail.marker_line, |h| h.1);
            out.push(
                "brief.detail-mismatch",
                Some("detail"),
                at,
                format!(
                    "detail headings: {}",
                    if actual.is_empty() {
                        "none".to_string()
                    } else {
                        actual.join(", ")
                    }
                ),
                format!(
                    "one `### <F-id> …` subheading per flow step, in order: {}",
                    expected.join(", ")
                ),
            );
        }
    }
    ids
}

/// A step no scenario points at, and a step with no failure scenario.
fn coverage(out: &mut Out, secs: &[Section], ids: &[(String, usize)], index: &FlowIndex) {
    if !secs.iter().any(|s| s.key == "flow") {
        return;
    }
    for (id, line) in ids {
        match index.get(id) {
            None => out.push(
                "brief.flow-uncovered",
                Some("flow"),
                *line,
                id.clone(),
                format!("no scenario is tagged `@flow:<change>.{id}`; add one with `canon scenarios create --flow {id}`"),
            ),
            Some(scenarios) if !scenarios.iter().any(|s| s.failure) => out.push(
                "brief.flow-no-failure",
                Some("flow"),
                *line,
                id.clone(),
                format!("{} scenario(s) cover {id}, none is `@case:failure`; add the failure path", scenarios.len()),
            ),
            Some(_) => {}
        }
    }
}

fn apply_waivers(
    findings: Vec<Finding>,
    frontmatter: Option<&Frontmatter>,
    draft: bool,
) -> (Vec<Finding>, Vec<Waiver>) {
    let mut kept = findings;
    let mut waivers = Vec::new();
    let mut invalid = Vec::new();
    for (line, message) in frontmatter.iter().flat_map(|f| f.problems.iter()) {
        invalid.push(Finding {
            rule: "brief.frontmatter-invalid".to_string(),
            severity: Severity::Blocker,
            section: None,
            line: *line,
            excerpt: excerpt(message),
            matched: None,
            hint: "the frontmatter is YAML with the keys `kind` (`chore`), `waive` (a list of `rule`, `section`, `reason`, optionally `match`), `touches` (a list of `deletion`, `contact`, `hands`, `money`; `[]` for none), `modules` (a list of module names) and `imports` (a list of `<repo>@<sha>:<path>`, or `{ none: \"<reason>\" }`); fix it, and no waiver is read until it parses"
                .to_string(),
        });
    }
    for entry in frontmatter.iter().flat_map(|f| f.waivers.iter()) {
        let rule = entry.rule.as_deref().map(str::trim).filter(|r| {
            severity_of(r).is_some() && *r != UNATTRIBUTED_RULE && !(draft && is_draft_rule(r))
        });
        let section = entry
            .section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let reason = entry
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        let needle_ok = match &entry.match_text {
            Some(text) => !text.trim().is_empty(),
            None => !rule.is_some_and(brief_words::needs_match),
        };
        match (rule, section, reason) {
            (Some(rule), Some(section), Some(reason)) if needle_ok && entry.unknown_keys.is_empty() && entry.not_text.is_empty() => {
                let match_text = entry.match_text.clone();
                let before = kept.len();
                kept.retain(|f| {
                    let hit = f.rule == rule && f.section.as_deref().unwrap_or("brief") == section && match_text.as_ref().is_none_or(|n| f.matched.as_deref().is_some_and(|m| m.contains(n.as_str())) || f.excerpt.contains(n.as_str()));
                    !hit
                });
                waivers.push(Waiver { severity: severity_of(rule), applied: kept.len() < before, rule: rule.to_string(), section: section.to_string(), reason: reason.to_string(), line: entry.line, match_text });
            }
            _ => invalid.push(Finding {
                rule: "brief.waiver-invalid".to_string(),
                severity: Severity::Blocker,
                section: None,
                line: entry.line,
                excerpt: excerpt(&format!(
                    "rule {} section {}{}",
                    entry.rule.as_deref().unwrap_or("(none)"),
                    entry.section.as_deref().unwrap_or("(none)"),
                    if entry.reason.as_deref().is_none_or(|r| r.trim().is_empty()) { ", no reason" } else { "" }
                )),
                matched: None,
                hint: "write each `waive` entry with `rule: <rule-id>` (a known id), `section: <section key or brief>` and `reason: \"<why>\"` that is not empty, and optionally `match: \"<text>\"`, which `brief.deletion-word` and `brief.contact-word` require; no other key".to_string(),
            }),
        }
    }
    kept.extend(invalid);
    kept.sort_by_key(|f| f.line);
    (kept, waivers)
}

// ───────────────────────────── prose rules ─────────────────────────────

const KO_EVALUATIVE: [&str; 5] = ["중요하", "핵심이", "필요가 있", "바람직하", "의미가 있"];
const KO_CONNECTIVES: [&str; 5] = ["따라서", "결론적으로", "이처럼", "사실", "참고로"];
const KO_COLLOQUIAL: [&str; 11] = [
    "세요", "어요", "아요", "해요", "에요", "예요", "네요", "군요", "나요", "까요", "죠",
];
const KO_DEGREE: [&str; 4] = ["매우", "겨우", "무려", "고작"];
const EN_EVALUATIVE: [&str; 3] = ["it is important", "it is crucial", "it is essential"];
const EN_CONNECTIVES: [&str; 2] = ["therefore", "in conclusion"];
const EN_DEGREE: [&str; 3] = ["very", "really", "extremely"];

// ── Japanese lists (closed, like the Korean ones; no dictionary or analyser) ──
const JA_EVALUATIVE: [&str; 7] = [
    "重要であ",
    "重要です",
    "重要でし",
    "不可欠",
    "望ましい",
    "必要があ",
    "意義があ",
];
/// Opening connectives; `true` needs a boundary after it (`実際、`, `実際は`),
/// because `実際の画面` is not a connective.
const JA_CONNECTIVES: [(&str, bool); 6] = [
    ("したがって", false),
    ("結論として", false),
    ("このように", false),
    ("実際", true),
    ("ちなみに", false),
    ("要するに", false),
];
const JA_CONTRAST: [&str; 4] = ["のではなく", "ではなくて", "ではなく", "というより"];
/// Degree words, not read after a kanji (`確実に` is not `実に`).
const JA_DEGREE: [&str; 6] = ["非常に", "とても", "極めて", "かなり", "わずか", "実に"];
const JA_AI_VOCABULARY: [&str; 8] = [
    "シームレス",
    "堅牢",
    "包括的",
    "画期的",
    "革新的",
    "パラダイム",
    "シナジー",
    "最先端",
];
const JA_DECISION_NOTES: [&str; 11] = [
    "決定した",
    "決定しました",
    "決まった",
    "決まりました",
    "合意した",
    "合意しました",
    "確定した",
    "確定しました",
    "ことにした",
    "ことにしました",
    "議論の結果",
];
/// `prose.ja-wording`: weak phrases (a sentence ending in `かも` is one too)
/// and redundant phrases.
const JA_WEAK: [&str; 9] = [
    "かもしれない",
    "かもしれません",
    "と思う",
    "と思います",
    "可能性を示唆",
    "と思われる",
    "と考えられる",
    "だろう",
    "でしょう",
];
const JA_REDUNDANT: [&str; 8] = [
    "することができる",
    "することができます",
    "することが可能",
    "することが不可能",
    "であると言える",
    "であると言えます",
    "であると考えている",
    "であると考えています",
];
/// Endings that make a Japanese sentence polite (`です・ます` forms).
const JA_POLITE: [&str; 8] = [
    "でした",
    "です",
    "ました",
    "ます",
    "ません",
    "ましょう",
    "でしょう",
    "ください",
];

// ── 0.26 D3 lists and thresholds ──
//
// Calibration (0.26). Each threshold below was set against four corpora:
// canon's own briefs (the 11 `conformance/cases/**/brief.md`, which are
// legacy or template briefs, and the 6 eval-13 fixture briefs, all
// English), the public fixtures under `tests/fixtures/briefs/` (3 bad
// Korean, 2 good Korean, 2 good English, invented products), and, as an
// aggregate only, 14 Korean briefs of a private consumer repo (P1..P14,
// 2.1k-13.3k characters of text, all detected `ko`). The rule: a bad
// fixture and every private brief that shows a mechanism get a finding
// for it; the good fixtures and canon's own briefs get none.
//
// Briefs with at least one finding / findings, per corpus:
//
// | rule                   | private (14) | bad fixtures (3) | good fixtures (4) | canon's own (17) |
// |------------------------|--------------|------------------|-------------------|------------------|
// | prose.code-citation    | 14 / 472     | 3 / 50           | 0                 | 0                |
// | prose.parenthetical    | 14 / 38      | 3 / 11           | 0                 | 0                |
// | prose.decision-history | 14 / 29      | 3 / 23           | 0                 | 0                |
// | prose.ai-vocabulary    | 0 / 0        | 3 / 8            | 0                 | 0                |
// | prose.ko-ending        | 1 / 1        | 3 / 11           | 0                 | 0                |
// | prose.length           | 14 / 63      | 3 / 4            | 0                 | 0                |
//
// Notes. `prose.ai-vocabulary`: the private briefs hold none of the
// listed words, so the Korean list rests on the stock words themselves
// and on the bad fixtures, not on a measured hit. `prose.ko-ending`: the
// private briefs write plain `~다` almost everywhere (1420 sentences); the
// 1 finding is a polite `~ㅂ니다` sentence (an earlier count of 17 in 8
// briefs included plain `아니다`-type words), and every non-`~다` sentence
// ending in them is a list-item fragment, which is why a fragment is exempt.
// `prose.decision-history` flags every calendar date and a closed list of
// undated phrases, with no gating, and hits all 14 (the private dated notes
// read "<date> 운영자 결정 \"…\""); a date that is part of the behavior is
// kept and waived. The good fixtures, canon's own briefs and the eval-14
// final and after briefs draw none of the six rules. `prose.parenthetical`: private sections
// carry 4-10 asides per 1000 characters, a good fixture none, so the
// line sits at more than 4 per 1000 with at least 3 asides. `prose.length`:
// private Intent sections measure 600-1100 characters (budget 400), whole
// briefs 2100-13300 (budget 4000); every private brief is over at least
// one section budget, 11 of 14 over the total. Detection: the private
// briefs are 43-66% Hangul of their raw letters, code and all, and more
// once code is removed; the 30% line is covered by the language unit
// tests and the mixed-script scenarios.

/// Stock AI words and metaphors, lowercase. `(term, prefix)`: a `prefix`
/// term also matches the words it starts (`leverag` → leverages); any
/// term needs a word boundary before it.
const EN_AI_VOCABULARY: [(&str, bool); 19] = [
    ("seamless", true),
    ("robust", true),
    ("leverag", true),
    ("delve", true),
    ("delving", false),
    ("tapestry", false),
    ("north star", false),
    ("holistic", true),
    ("pivotal", false),
    ("cornerstone", false),
    ("bedrock", false),
    ("streamlin", true),
    ("empower", true),
    ("game-changer", true),
    ("cutting-edge", false),
    ("ever-evolving", false),
    ("in the realm of", false),
    ("plays a crucial role", false),
    ("testament to", false),
];
const KO_AI_VOCABULARY: [&str; 15] = [
    "원활",
    "매끄러",
    "매끄럽",
    "견고",
    "탄탄",
    "유기적",
    "시너지",
    "혁신적",
    "패러다임",
    "북극성",
    "나침반",
    "초석",
    "토대",
    "청사진",
    "한 단계 도약",
];

/// Undated decision-history phrases, matched as whole phrases
/// (`prose.decision-history` (b)), kept to past-tense decision acts a
/// behavior sentence does not use (round 5: 회의에서, `approved by`,
/// `decision on`, `decided to`, `as agreed`, `decided on`, `per the …
/// decision` all read as behavior and are not in it). The Korean list runs
/// on Korean-judged text, the English one on English-judged text; a date
/// (`find_date`) is (a) in every language.
const EN_DECISION_NOTES: [&str; 4] = ["we decided", "we agreed", "was decided", "it was agreed"];
const KO_DECISION_NOTES: [&str; 11] = [
    "결정했다",
    "결정했고",
    "결정하여",
    "결정됐다",
    "결정되었다",
    "정해졌다",
    "합의했다",
    "확정했다",
    "기로 했다",
    "논의 결과",
    "운영자 결정",
];
const EN_MONTHS: [&str; 23] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Oct",
    "Nov",
    "Dec",
];

/// Programming-language extensions: a path with a directory and one of these is source code, which no `User names:`
/// line lists. Data files, such as an exported report, are not.
const PROGRAM_EXTENSIONS: [&str; 21] = [
    "rs", "ts", "tsx", "js", "jsx", "mjs", "py", "go", "java", "kt", "swift", "rb", "php", "c",
    "h", "cc", "cpp", "cs", "sql", "sh", "vue",
];

/// The start of the line that lists the names the user types or reads.
const USER_NAMES: &str = "User names:";

/// `prose.parenthetical` fires on a section with at least
/// [`PAREN_MIN`] asides and more than [`PAREN_PER_1000`] of them per
/// 1000 characters of its text.
const PAREN_MIN: usize = 3;
const PAREN_PER_1000: usize = 4;
/// An aside of this many characters or fewer with no space (`(F1)`,
/// `(30초)`, `(ms)`) is a label, not an aside.
const PAREN_LABEL_CHARS: usize = 6;

/// `prose.length` budgets, in characters of a section's text (headings,
/// comments, code fences and `Source:`/`Approved:` lines excluded):
/// `(section key, ko, en)`; `ja` counts characters and reads the `ko` column. A Korean character carries about twice what
/// an English one does, so the Korean budgets are about half. They sit a
/// little above the longest good fixture section and well below what the
/// private briefs measure (intent 600-1100, detail 2300-7600, total
/// 2100-13300 characters).
const LENGTH_BUDGETS: [(&str, usize, usize); 8] = [
    ("intent", 400, 700),
    ("outcome", 500, 900),
    ("flow", 800, 1500),
    ("detail", 2500, 3500),
    ("acceptance", 1000, 1800),
    ("questions", 800, 1200),
    ("invariants", 800, 1500),
    ("checks", 800, 1500),
];
/// `prose.length`'s budget for the sum of every section, `(ko, en)`; `ja` reads the `ko` number.
const TOTAL_BUDGET: (usize, usize) = (4000, 6000);

/// Sentence length above which `prose.sentence-length` fires: words for
/// `en`, characters for `ko` and `ja`.
const EN_SENTENCE_WORDS: usize = 30;
const KO_SENTENCE_CHARS: usize = 80;
const JA_SENTENCE_CHARS: usize = 100;
/// Sentences per paragraph above which `prose.paragraph-length` fires.
const PARAGRAPH_SENTENCES: usize = 5;

/// A run of text a prose rule reads: one paragraph or one list item, with
/// the line each character offset falls on.
struct Block {
    text: String,
    starts: Vec<(usize, usize)>,
    /// The block is one list item (a fragment is allowed there).
    item: bool,
}

impl Block {
    fn line_at(&self, offset: usize) -> usize {
        self.starts
            .iter()
            .rev()
            .find(|(start, _)| *start <= offset)
            .map_or(1, |(_, line)| *line)
    }
}

fn is_list_item(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("- ")
        || t.starts_with("* ")
        || t.chars().take_while(char::is_ascii_digit).count() > 0 && {
            let digits = t.chars().take_while(char::is_ascii_digit).count();
            t[digits..].starts_with(". ") || t[digits..].starts_with(") ")
        }
}

fn strip_list_marker(text: &str) -> &str {
    let t = text.trim_start();
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return rest;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        if let Some(rest) = t[digits..]
            .strip_prefix(". ")
            .or_else(|| t[digits..].strip_prefix(") "))
        {
            return rest;
        }
    }
    t
}

fn blocks(section: &Section) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut current: Option<Block> = None;
    let mut heading_seen = false;
    for line in &section.lines {
        let trimmed = line.text.trim();
        if crate::language::is_meta_line(trimmed) {
            out.extend(current.take());
            continue;
        }
        if trimmed.is_empty() {
            out.extend(current.take());
            continue;
        }
        // A markdown table row is not a sentence: tables are left out of
        // every sentence, paragraph, aside and ending measurement. Their cell
        // text is read by the token rules only (`table_cells`) and counted by
        // `prose.length`.
        if trimmed.starts_with('|') {
            out.extend(current.take());
            continue;
        }
        if trimmed.starts_with('#') {
            if heading_seen {
                out.extend(current.take());
            }
            heading_seen = true;
            continue;
        }
        let item = is_list_item(&line.text);
        if item {
            out.extend(current.take());
        }
        let content = strip_list_marker(&line.text).trim();
        let block = current.get_or_insert_with(|| Block {
            text: String::new(),
            starts: Vec::new(),
            item,
        });
        if !block.text.is_empty() {
            block.text.push(' ');
        }
        block.starts.push((block.text.len(), line.no));
        block.text.push_str(content);
    }
    out.extend(current.take());
    out
}

/// Bytes after a full-width sentence end that stay with that sentence: more
/// full-width stops, closing quotes and brackets, and the closing `**` / `==`
/// of a key sentence.
fn closers_len(rest: &str) -> usize {
    let quotes: usize = rest
        .chars()
        .take_while(|c| {
            matches!(
                c,
                '。' | '！' | '？' | '」' | '』' | '）' | ')' | '"' | '\'' | '”' | '’'
            )
        })
        .map(char::len_utf8)
        .sum();
    let tail = &rest[quotes..];
    let stars = tail.bytes().take_while(|b| *b == b'*').count();
    if stars == 0 {
        return quotes;
    }
    let eqs = tail[stars..].bytes().take_while(|b| *b == b'=').count();
    let closes = eqs > 0 || tail[stars..].chars().next().is_none_or(char::is_whitespace);
    quotes + if closes { stars + eqs } else { 0 }
}

/// The sentences of `text` with their byte offsets. `.`, `!` and `?` end one
/// when whitespace or a closing mark follows; `。`, `！` and `？` end one
/// whatever follows, since Japanese writes the next sentence with no space.
fn sentences(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (i, &(at, c)) in chars.iter().enumerate() {
        if at < start {
            continue;
        }
        let mut end = at + c.len_utf8();
        match c {
            '。' | '！' | '？' => end += closers_len(&text[end..]),
            '.' | '!' | '?' => {
                let after = chars.get(i + 1).map(|&(_, n)| n);
                if !after
                    .is_none_or(|n| n.is_whitespace() || matches!(n, '"' | '\'' | ')' | '*' | '='))
                {
                    continue;
                }
            }
            _ => continue,
        }
        let sentence = text[start..end].trim();
        if !sentence.is_empty() {
            out.push((
                start + (text[start..end].len() - text[start..end].trim_start().len()),
                sentence,
            ));
        }
        start = end;
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push((
            start + (text[start..].len() - text[start..].trim_start().len()),
            tail,
        ));
    }
    out
}

/// Sentence text as the phrase lists read it: emphasis marks and inline
/// code dropped.
fn plain(sentence: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for c in sentence.chars() {
        match c {
            '`' => in_code = !in_code,
            _ if in_code => {}
            '*' | '=' => {}
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
}

/// `(rule, matched phrase)` hits of the closed lists for one sentence.
fn phrase_hits(shipped: Shipped, sentence: &str) -> Vec<(&'static str, String)> {
    let s = plain(sentence);
    let mut hits = Vec::new();
    match shipped {
        Shipped::Ko => {
            if let Some(stem) = KO_EVALUATIVE.iter().find(|stem| s.contains(**stem)) {
                hits.push(("prose.evaluative", (*stem).to_string()));
            }
            let lead = s.trim_start_matches(['"', '\'', '(', '“', '‘']);
            if let Some(word) = KO_CONNECTIVES.iter().find(|w| {
                lead.strip_prefix(**w).is_some_and(|rest| {
                    rest.chars().next().is_none_or(|c| {
                        c.is_whitespace()
                            || c == ','
                            || (c == '은' && rest.chars().nth(1).is_none_or(char::is_whitespace))
                    })
                })
            }) {
                hits.push(("prose.connective", (*word).to_string()));
            }
            if let Some(at) = s.find("아니라") {
                if s[..at].trim_end().ends_with(['이', '가', '은', '는']) {
                    hits.push(("prose.contrast", "A가 아니라 B".to_string()));
                }
            }
            let end = s.trim_end_matches(['.', '!', '?', '~', '…', ')', '"', '\'', '”']);
            if let Some(ending) = KO_COLLOQUIAL.iter().find(|e| end.ends_with(**e)) {
                hits.push(("prose.colloquial", format!("~{ending}")));
            }
            if let Some(word) = s
                .split_whitespace()
                .find_map(|w| KO_DEGREE.iter().find(|d| w.starts_with(**d)))
            {
                hits.push(("prose.degree", (*word).to_string()));
            }
        }
        Shipped::En => {
            let lower = s.to_lowercase();
            if let Some(phrase) = EN_EVALUATIVE.iter().find(|p| lower.contains(**p)) {
                hits.push(("prose.evaluative", (*phrase).to_string()));
            }
            if let Some(word) = EN_CONNECTIVES.iter().find(|w| {
                lower
                    .strip_prefix(**w)
                    .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphabetic()))
            }) {
                hits.push(("prose.connective", (*word).to_string()));
            }
            let mut ws = words(&lower);
            if ws.any(|w| w == "not") && ws.any(|w| w == "but") {
                hits.push(("prose.contrast", "not X but Y".to_string()));
            }
            let degree = words(&lower)
                .find(|w| EN_DEGREE.contains(w))
                .map(str::to_string);
            if let Some(word) = degree {
                hits.push(("prose.degree", word));
            }
        }
        Shipped::Ja => {
            if let Some(stem) = JA_EVALUATIVE.iter().find(|stem| s.contains(**stem)) {
                hits.push(("prose.evaluative", (*stem).to_string()));
            }
            let lead = s.trim_start_matches(['"', '\'', '(', '（', '「', '『', '“', '‘']);
            if let Some((word, _)) = JA_CONNECTIVES.iter().find(|(word, bounded)| {
                lead.strip_prefix(*word).is_some_and(|rest| {
                    !*bounded
                        || rest.is_empty()
                        || rest.starts_with(['、', '，', ',', 'は', ' '])
                        || rest.starts_with("には")
                })
            }) {
                hits.push(("prose.connective", (*word).to_string()));
            }
            if let Some(phrase) = JA_CONTRAST.iter().find(|p| s.contains(**p)) {
                hits.push(("prose.contrast", (*phrase).to_string()));
            }
            if let Some(word) = JA_DEGREE.iter().find(|d| after_non_han(&s, d)) {
                hits.push(("prose.degree", (*word).to_string()));
            }
            let end =
                s.trim_end_matches(['。', '！', '？', '.', '!', '?', '…', '」', '』', ')', '）']);
            if let Some(phrase) = JA_WEAK
                .iter()
                .find(|p| s.contains(**p))
                .map(|p| (*p).to_string())
                .or_else(|| end.ends_with("かも").then(|| "かも".to_string()))
            {
                hits.push(("prose.ja-wording", phrase));
            }
            if let Some(phrase) = JA_REDUNDANT.iter().find(|p| s.contains(**p)) {
                hits.push(("prose.ja-wording", (*phrase).to_string()));
            }
        }
    }
    if let Some(term) = match shipped {
        Shipped::En => en_ai_vocabulary(&s.to_lowercase()),
        Shipped::Ko => KO_AI_VOCABULARY
            .iter()
            .find(|w| s.contains(**w))
            .map(|w| (*w).to_string()),
        Shipped::Ja => JA_AI_VOCABULARY
            .iter()
            .find(|w| s.contains(**w))
            .map(|w| (*w).to_string()),
    } {
        hits.push(("prose.ai-vocabulary", term));
    }
    hits
}

/// How much of the prose rules a section gets (0.26 D2): the phrase
/// lists and the new rules read normative sections, `intent` and
/// question sections; length, paragraph and key-sentence rules read
/// normative sections only; a decision note is judged in normative and
/// `intent` text, not in a question.
#[derive(Clone, Copy)]
struct Scope {
    structure: bool,
    history: bool,
}

fn scope_of(section: &Section) -> Option<Scope> {
    match (section.role, section.key.as_str()) {
        (Role::Normative, _) => Some(Scope {
            structure: true,
            history: true,
        }),
        (_, "intent") => Some(Scope {
            structure: false,
            history: true,
        }),
        (Role::Question, _) => Some(Scope {
            structure: false,
            history: false,
        }),
        _ => None,
    }
}

/// The matched values of a finding, at most three, then a count.
fn listed(values: &[String]) -> String {
    let shown: Vec<String> = values.iter().take(3).map(|v| format!("`{v}`")).collect();
    match values.len() - shown.len() {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

// ───────────────────────────── code citations ─────────────────────────────

/// One name of a brief's text that reads as code.
struct Name {
    /// As written, without the punctuation around it; a call is `name()`.
    shown: String,
    /// Where `shown` starts without a non-Latin stem: `결제.csv` passes when it or `.csv` does.
    tail: usize,
    /// It carries a line number.
    numbered: bool,
    /// It is a path with a directory and a programming-language extension.
    source: bool,
}

impl Name {
    /// Whether the brief may write it: canon's own, or listed in `allowed`. A line number cites code whatever the
    /// name, and no list takes a source path.
    fn passes(&self, allowed: &BTreeSet<String>) -> bool {
        let tail = &self.shown[self.tail..];
        !self.numbered
            && (is_canon_name(tail)
                || !self.source && (allowed.contains(&self.shown) || allowed.contains(tail)))
    }
}

/// `prose.code-citation` over every contract part of `layout`: one finding per line, naming what it cites.
fn code_citations(out: &mut Out, text: &str, brief: &Brief, layout: &Layout) {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let bound = || layout.parts.iter().filter(|part| part.bound);
    // One line lists the names; a second one is text like any other. `brief` blanks comments and code blocks, so a
    // line quoted in either lists nothing.
    let listing = bound()
        .filter(|part| part.name != contract::PREAMBLE)
        .flat_map(|part| part.lines.clone())
        .find(|&index| {
            brief
                .lines
                .get(index)
                .is_some_and(|line| line.text.trim_start().starts_with(USER_NAMES))
        });
    let allowed: BTreeSet<String> = listing.map_or_default(|index| {
        let mut names = Vec::new();
        scan_names(lines[index], true, &mut names);
        names.into_iter().map(|name| name.shown).collect()
    });
    let outside = [layout.title_line, layout.source_line, layout.approval_line];
    for part in bound() {
        let section = section_key(&part.name);
        for (index, names) in names_by_line(&lines, part.lines.clone(), &outside, listing) {
            let mut cited: Vec<String> = Vec::new();
            for name in names {
                if !name.passes(&allowed) && !cited.contains(&name.shown) {
                    cited.push(name.shown);
                }
            }
            if cited.is_empty() {
                continue;
            }
            let hint = format!("matched {}; a brief describes behavior: say what the user sees, and put provenance on the one `Source:` line above the first section. A name the user types or reads passes when the one `User names:` line of a contract section lists it, never a path with a line number or with a directory and a source extension", listed(&cited));
            out.push_hit(
                Hit {
                    rule: CODE_CITATION_RULE,
                    matched: cited.join(", "),
                    hint,
                },
                section,
                index + 1,
                excerpt(lines[index]),
            );
        }
    }
}

/// The section key a finding in the contract part `name` carries: canon's own for its headings, the title of a
/// section the repository requires, none for the text above the first section.
fn section_key(name: &str) -> Option<&str> {
    if name == contract::PREAMBLE {
        return None;
    }
    Some(
        FEATURE_SECTIONS
            .iter()
            .chain(CHORE_SECTIONS.iter())
            .find(|def| def.heading == name)
            .map_or(name, |def| def.key),
    )
}

/// The names of each line of `lines[range]`, by line index, the lines of `outside` not read. Code blocks and the
/// `listing` line are read as code; the rest a paragraph at a time, since a code span may wrap.
fn names_by_line(
    lines: &[&str],
    range: Range<usize>,
    outside: &[Option<usize>],
    listing: Option<usize>,
) -> BTreeMap<usize, Vec<Name>> {
    let mut found: BTreeMap<usize, Vec<Name>> = BTreeMap::new();
    let mut fence: Option<(char, usize)> = None;
    let mut paragraph = range.start..range.start;
    for index in range {
        let line = lines[index];
        // A fence may sit in a list item or a quote.
        let bare = line.trim_start_matches([' ', '\t', '>']);
        let mark = fence_of(bare);
        let fenced = fence.is_some() || mark.is_some();
        match (fence, mark) {
            (Some((open, run)), Some((ch, len, true))) if ch == open && len >= run => fence = None,
            (None, Some((ch, len, _))) => fence = Some((ch, len)),
            _ => {}
        }
        let skipped = outside.contains(&Some(index));
        if fenced || skipped || listing == Some(index) {
            paragraph_names(lines, paragraph, &mut found);
            paragraph = index + 1..index + 1;
            if !skipped {
                scan_names(line, true, found.entry(index).or_default());
            }
            continue;
        }
        // A code span never crosses a blank line, a heading, a table row or the start of a list item.
        if bare.is_empty() || bare.starts_with(['#', '|']) || is_list_item(bare) {
            paragraph_names(lines, paragraph, &mut found);
            paragraph = index..index;
        }
        paragraph.end = index + 1;
    }
    paragraph_names(lines, paragraph, &mut found);
    found
}

/// [`scan_names`] over the paragraph `lines[range]`: its code spans as code, the rest as plain text.
fn paragraph_names(lines: &[&str], range: Range<usize>, found: &mut BTreeMap<usize, Vec<Name>>) {
    if range.is_empty() {
        return;
    }
    let mut line = range.start;
    let text = lines[range].join("\n");
    for (code, segment) in code_spans(&text) {
        for (nth, piece) in segment.split('\n').enumerate() {
            if nth > 0 {
                line += 1;
            }
            scan_names(piece, code, found.entry(line).or_default());
        }
    }
}

/// `text` cut into its inline code spans (`true`) and what is between them: a run of backticks closes at the next run
/// as long, and one that never closes is text.
fn code_spans(text: &str) -> Vec<(bool, &str)> {
    let run_at = |at: usize| text[at..].len() - text[at..].trim_start_matches('`').len();
    let mut out = Vec::new();
    let (mut plain, mut at) = (0, 0);
    while let Some(open) = text[at..].find('`').map(|i| at + i) {
        let run = run_at(open);
        let body = open + run;
        let mut search = body;
        at = body;
        while let Some(close) = text[search..].find('`').map(|i| search + i) {
            let len = run_at(close);
            if len == run {
                out.push((false, &text[plain..open]));
                out.push((true, &text[body..close]));
                at = close + len;
                plain = at;
                break;
            }
            search = close + len;
        }
    }
    out.push((false, &text[plain..]));
    out
}

/// The names of one piece of a line that read as code; in `code` (a code span or a code block) a camel-case name and a
/// path of one directory count too.
fn scan_names(text: &str, code: bool, found: &mut Vec<Name>) {
    let mut text = without_urls(text);
    if !code && text.contains("\\_") {
        text = Cow::Owned(text.replace("\\_", "_"));
    }
    let text = take_calls(text, code, found);
    let mut at = 0;
    for piece in text.split_inclusive(ends_name) {
        let token = piece.strip_suffix(ends_name).unwrap_or(piece);
        found.extend(name_of(&text[..at], token, code));
        at += piece.len();
    }
}

fn ends_name(c: char) -> bool {
    !c.is_ascii() || c.is_ascii_whitespace() || "\"'`,;|[]{}()=!?".contains(c)
}

/// `text` with each `scheme://…` blanked: a URL is not a citation.
fn without_urls(text: &str) -> Cow<'_, str> {
    if !text.contains("://") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let start = rest[..at]
            .char_indices()
            .rfind(|(_, c)| !(c.is_ascii_alphanumeric() || "+.-".contains(*c)))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let end = rest[at..]
            .find(|c: char| !c.is_ascii() || c.is_ascii_whitespace() || ")]>\"'`".contains(c))
            .map_or(rest.len(), |i| at + i);
        out.push_str(&rest[..start]);
        out.push(' ');
        rest = &rest[end..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Pushes each call (`f()`, `Store.open(path)`) onto `found` as `name()` and blanks its name, so that only what is in
/// the parentheses is read again.
fn take_calls<'t>(text: Cow<'t, str>, code: bool, found: &mut Vec<Name>) -> Cow<'t, str> {
    let mut taken = Vec::new();
    for (open, _) in text.match_indices('(') {
        let head = &text[..open];
        let start = head
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphanumeric() || "_.:-<>$#@".contains(*c))
            .last()
            .map_or(open, |(i, _)| i);
        let name = head[start..]
            .trim_start_matches(|c: char| !(c.is_ascii_alphanumeric() || "_$.".contains(c)));
        if !name.bytes().any(|b| b.is_ascii_alphabetic()) {
            continue;
        }
        if arguments(&text[open..]).is_some_and(|args| is_call(name, args, code)) {
            found.push(Name {
                shown: format!("{name}()"),
                tail: 0,
                numbered: false,
                source: false,
            });
            taken.push(open - name.len()..open);
        }
    }
    if taken.is_empty() {
        return text;
    }
    let mut out = text.into_owned();
    for range in taken {
        let width = range.len();
        out.replace_range(range, &" ".repeat(width));
    }
    Cow::Owned(out)
}

/// What stands between the `(` that `text` starts with and the `)` that closes it.
fn arguments(text: &str) -> Option<&str> {
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[1..at]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `name(args)` is a call: `f()` always, a plural (`file(s)`) never. In plain text the name and what is in the
/// parentheses must both read as code, so `API(v2)` is an aside.
fn is_call(name: &str, args: &str, code: bool) -> bool {
    if args.is_empty() {
        return true;
    }
    if matches!(args, "s" | "es" | "ren") {
        return false;
    }
    code || args.is_ascii()
        // Every space follows a comma: `save(user, id)`, not `below(see above)`.
        && !args
            .as_bytes()
            .windows(2)
            .any(|w| w[1] == b' ' && !matches!(w[0], b',' | b' '))
        && (name.starts_with(|c: char| c.is_ascii_lowercase())
            || name.contains(['_', '.'])
            || name.contains("::")
            || name.contains("->")
            || has_hump(name.as_bytes()))
}

/// The name `token` is when it reads as code; `before` is the text ahead of it on its line.
fn name_of(before: &str, token: &str, code: bool) -> Option<Name> {
    let trimmed = token
        .trim_start_matches(['<', '>', '*', '-', ':', '&', '^', '#', '+'])
        .trim_end_matches(['<', '>', '*', '-', ':', '&', '.', '#', '+', '~']);
    // `~~struck~~` is markup; `~/` starts a path.
    let mut name = trimmed.strip_prefix("~~").unwrap_or(trimmed);
    // In plain text `_word_` is emphasis.
    while !code && name.len() > 2 && name.starts_with('_') && name.ends_with('_') {
        name = &name[1..name.len() - 1];
    }
    let (path, numbered) = without_line_number(name);
    // `docs/a.md#part` is the file `docs/a.md`.
    let path = path
        .split_once('#')
        .filter(|(head, _)| !head.is_empty())
        .map_or(path, |(head, _)| head);
    if !path.bytes().any(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let slashes = path.matches('/').count();
    // A single `dir/name` in plain text is `and/or`; a leading `/` is a route the user sees.
    let is_path = ["./", "../", "~/"]
        .iter()
        .any(|p| path.len() > p.len() && path.starts_with(p))
        || (numbered && slashes > 0)
        || (slashes >= 2 && !path.starts_with('/'))
        || (code && slashes == 1 && !path.starts_with('/') && !path.ends_with('/'));
    let cites = is_path
        || is_dotted(path, code)
        || path.contains('_')
        || path.contains("::")
        || path.contains("->")
        || (code
            && path
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| has_hump(word.as_bytes())));
    if !cites {
        return None;
    }
    let source = slashes > 0
        && path.rsplit_once('.').is_some_and(|(_, ext)| {
            PROGRAM_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        });
    // A file name in another script keeps its stem: `결제.csv` is listed whole.
    let stem = if token.starts_with('.') {
        before
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '_' | '-'))
            .last()
            .map_or("", |(i, _)| &before[i..])
    } else {
        ""
    };
    Some(Name {
        shown: format!("{stem}{name}"),
        tail: stem.len(),
        numbered,
        source,
    })
}

/// `name` without the line number it ends in (`:42`, `:3-9`, `:3:7`, `#L10`), and whether it had one.
fn without_line_number(mut name: &str) -> (&str, bool) {
    let is_number = |tail: &str| {
        tail.starts_with(|c: char| c.is_ascii_digit())
            && tail
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == 'L')
    };
    let mut numbered = false;
    while let Some((head, _)) = [":", "#L"].iter().find_map(|mark| {
        name.rsplit_once(*mark)
            .filter(|(head, tail)| !head.is_empty() && is_number(tail))
    }) {
        name = head;
        numbered = true;
    }
    (name, numbered)
}

/// Whether a `.` of `name` joins two parts of a name (`obj.member`, `.env`, `report.csv`). In plain text a run of
/// single letters (`e.g`, `U.S`) is an abbreviation.
fn is_dotted(name: &str, code: bool) -> bool {
    let bytes = name.as_bytes();
    let joins = bytes.iter().enumerate().any(|(at, b)| {
        if *b != b'.'
            || !bytes
                .get(at + 1)
                .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'_')
        {
            return false;
        }
        let head = &bytes[..at];
        match head.last() {
            // A name that starts with its dot, or a glob before it.
            None | Some(b'/' | b'*' | b')' | b'>') => true,
            // `v2.user` joins names, `2.x` is a version.
            Some(_) => head
                .iter()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                .any(u8::is_ascii_alphabetic),
        }
    });
    joins && (code || name.split('.').any(|part| part.len() > 1))
}

/// A camelCase or PascalCase hump (lower, Upper, lower): `holdTimer`,
/// `SeatHold`. A lowercase start needs two lowercase letters before the
/// hump, so `iPhone` and `eBay` are names; `macOS` and `iOS` have no hump.
fn has_hump(b: &[u8]) -> bool {
    (1..b.len().saturating_sub(1)).any(|i| {
        b[i - 1].is_ascii_lowercase()
            && b[i].is_ascii_uppercase()
            && b[i + 1].is_ascii_lowercase()
            && (b[0].is_ascii_uppercase() || i >= 2)
    })
}

/// canon's own names, which a brief writes without listing them: its file names, the settings keys of the files it
/// reads, its command options, error and warning codes, and rule ids. Read from the tables the commands are built
/// from.
static CANON_NAMES: LazyLock<HashSet<String>> = LazyLock::new(canon_names);

fn is_canon_name(name: &str) -> bool {
    let name = name.strip_prefix("./").unwrap_or(name);
    // Everything canon writes lives under its directory.
    name.strip_prefix(paths::CANON_DIR)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        || CANON_NAMES.contains(name)
}

fn canon_names() -> HashSet<String> {
    let mut names = HashSet::new();
    // The constants that name a file, and the three files no constant names.
    for path in [
        paths::POLICY_FILE,
        paths::POLICY_APPROVAL_FILE,
        paths::REPORT_FILE,
        paths::PROGRESS_DB_FILE,
        paths::ACCESS_AUDIT_FILE,
        paths::INDEX_FILE,
        canon_vocab::manifest::project::PROJECT_YAML_RELATIVE_PATH,
        crate::authors::FILE,
        crate::approval_relay::FILE,
        "canon.yaml",
        "brief.md",
        "tasks.md",
    ] {
        names.insert(path.to_string());
        if let Some((_, name)) = path.rsplit_once('/') {
            names.insert(name.to_string());
        }
    }
    for &file in canon_model::schema_export::FILE_SCHEMA_NAMES {
        names.insert(file.to_string());
        let schema = canon_model::schema_export::file_schema(file)
            .and_then(|schema| serde_json::to_value(schema).ok());
        if let Some(schema) = schema {
            settings_keys(&schema, &schema, 0, &mut Vec::new(), &mut names);
        }
    }
    for code in crate::cli_error::all_codes() {
        names.insert(code.code.to_string());
        names.extend(code.reasons.iter().map(|r| r.reason.to_string()));
    }
    names.extend(
        crate::cli_error::all_warnings()
            .iter()
            .map(|warning| warning.code.to_string()),
    );
    names.extend(RULES.iter().map(|(rule, _)| (*rule).to_string()));
    option_names(&crate::cli::command(), &mut names);
    names
}

/// Adds every key below `node` of the schema `root`, spelled from each level of its `path` down
/// (`briefs.require_refs`, `require_refs`).
fn settings_keys<'s>(
    root: &'s serde_json::Value,
    node: &'s serde_json::Value,
    depth: usize,
    path: &mut Vec<&'s str>,
    names: &mut HashSet<String>,
) {
    // A definition may hold itself.
    if depth > 24 {
        return;
    }
    let definition = node
        .get("$ref")
        .and_then(serde_json::Value::as_str)
        .and_then(|reference| root.pointer(reference.strip_prefix('#')?));
    for child in definition
        .into_iter()
        .chain(node.get("items"))
        .chain(node.get("additionalProperties"))
        .chain(
            ["anyOf", "oneOf", "allOf"]
                .iter()
                .filter_map(|key| node.get(*key).and_then(serde_json::Value::as_array))
                .flatten(),
        )
    {
        settings_keys(root, child, depth + 1, path, names);
    }
    let properties = node
        .get("properties")
        .and_then(serde_json::Value::as_object);
    for (key, value) in properties.into_iter().flatten() {
        path.push(key);
        names.extend((0..path.len()).map(|from| path[from..].join(".")));
        settings_keys(root, value, depth + 1, path, names);
        path.pop();
    }
}

/// Adds how `command` and its subcommands spell an option beside its flag: the `--input` key, the value's name in the
/// help and the values it takes.
fn option_names(command: &clap::Command, names: &mut HashSet<String>) {
    for arg in command.get_arguments() {
        names.extend(arg.get_long().map(atip::id::camel_case));
        names.extend(
            arg.get_value_names()
                .into_iter()
                .flatten()
                .map(ToString::to_string),
        );
        names.extend(
            arg.get_possible_values()
                .iter()
                .map(|value| value.get_name().to_string()),
        );
    }
    for subcommand in command.get_subcommands() {
        option_names(subcommand, names);
    }
}

/// Top-level `(…)` and `（…）` asides of `text` with their byte offsets,
/// outside code spans, labels ([`PAREN_LABEL_CHARS`]) excluded.
fn asides(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut in_code = false;
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '`' => in_code = !in_code,
            _ if in_code => {}
            '(' | '（' => {
                if depth == 0 {
                    start = at;
                }
                depth += 1;
            }
            ')' | '）' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let inner = text[start + c_len_at(text, start)..at].trim();
                    if inner.chars().count() > PAREN_LABEL_CHARS
                        || inner.contains(char::is_whitespace)
                    {
                        out.push((start, inner.to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Byte length of the character at `at`.
fn c_len_at(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(0, char::len_utf8)
}

/// The first date `s` writes: `2026-10-21` (also `/` and `.`),
/// `10월 21일`, `2026년 10월`, `12月15日`, `2026年12月15日`, `2026年12月`,
/// and for `english` also `Oct 21`, `October 21`, `21 October`.
fn find_date(s: &str, english: bool) -> Option<String> {
    let ch: Vec<char> = s.chars().collect();
    let run = |from: usize| {
        ch[from.min(ch.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let text = |a: usize, b: usize| ch[a..b].iter().collect::<String>();
    // The end of a year-month, taking a following `15日` with it.
    let with_day = |mark: usize| {
        let d = run(mark + 1);
        if ch[mark] == '月' && (1..=2).contains(&d) && ch.get(mark + 1 + d) == Some(&'日') {
            mark + 2 + d
        } else {
            mark + 1
        }
    };
    for i in 0..ch.len() {
        if !ch[i].is_ascii_digit()
            || (i > 0
                && ((ch[i - 1].is_alphanumeric() && !is_japanese(ch[i - 1]))
                    || matches!(ch[i - 1], '.' | '-' | '/')))
        {
            continue;
        }
        let n = run(i);
        let after = i + n;
        if n == 4 {
            if let Some(&sep) = ch.get(after).filter(|c| matches!(c, '-' | '/' | '.')) {
                let m = run(after + 1);
                if (1..=2).contains(&m) && ch.get(after + 1 + m) == Some(&sep) {
                    let d = run(after + 2 + m);
                    if (1..=2).contains(&d) {
                        return Some(text(i, after + 2 + m + d));
                    }
                }
            }
            if matches!(ch.get(after), Some('년' | '年')) {
                let mut k = after + 1;
                while ch.get(k) == Some(&' ') {
                    k += 1;
                }
                let m = run(k);
                if (1..=2).contains(&m) && matches!(ch.get(k + m), Some('월' | '月')) {
                    return Some(text(i, with_day(k + m)));
                }
            }
        }
        if n <= 2 && matches!(ch.get(after), Some('월' | '月')) {
            let mut k = after + 1;
            while ch.get(k) == Some(&' ') {
                k += 1;
            }
            let d = run(k);
            if (1..=2).contains(&d) && matches!(ch.get(k + d), Some('일' | '日')) {
                return Some(text(i, k + d + 1));
            }
        }
    }
    if english {
        let tokens: Vec<&str> = s.split_whitespace().collect();
        let day = |t: &str| {
            let t = t.trim_matches(|c: char| !c.is_alphanumeric());
            let digits = t.chars().take_while(char::is_ascii_digit).count();
            (1..=2).contains(&digits)
                && (matches!(&t[digits..], "" | "st" | "nd" | "rd" | "th")
                    || !t[digits..].is_ascii())
        };
        let month = |t: &str| EN_MONTHS.contains(&t.trim_matches(|c: char| !c.is_alphanumeric()));
        for (i, t) in tokens.iter().enumerate() {
            let name = t.trim_matches(|c: char| !c.is_alphanumeric());
            if !month(name) || (name == "May" && i == 0) {
                continue;
            }
            if tokens.get(i + 1).is_some_and(|n| day(n)) {
                return Some(format!(
                    "{name} {}",
                    tokens[i + 1].trim_matches(|c: char| !c.is_alphanumeric())
                ));
            }
            let year = |t: &str| {
                let t = t.trim_matches(|c: char| !c.is_alphanumeric());
                t.len() == 4
                    && (t.starts_with("19") || t.starts_with("20"))
                    && t.bytes().all(|b| b.is_ascii_digit())
            };
            if tokens.get(i + 1).is_some_and(|n| year(n)) {
                return Some(format!(
                    "{name} {}",
                    tokens[i + 1].trim_matches(|c: char| !c.is_alphanumeric())
                ));
            }
            if i > 0 && day(tokens[i - 1]) {
                return Some(format!(
                    "{} {name}",
                    tokens[i - 1].trim_matches(|c: char| !c.is_alphanumeric())
                ));
            }
        }
    }
    None
}

/// The decision-history evidence of one sentence: a date, else a
/// decision-note phrase.
fn decision_history(shipped: Shipped, sentence: &str) -> Option<String> {
    let s = plain(sentence);
    // A date is language-independent: found in Korean-judged and English-judged text alike.
    if let Some(date) = find_date(&s, true) {
        return Some(date);
    }
    match shipped {
        Shipped::Ko => KO_DECISION_NOTES
            .iter()
            .find(|p| s.contains(**p))
            .map(|p| (*p).to_string()),
        Shipped::En => {
            let lower = s.to_lowercase();
            EN_DECISION_NOTES
                .iter()
                .find(|p| lower.contains(**p))
                .map(|p| (*p).to_string())
        }
        Shipped::Ja => JA_DECISION_NOTES
            .iter()
            .find(|p| s.contains(**p))
            .map(|p| (*p).to_string()),
    }
}

/// The first of [`EN_AI_VOCABULARY`] in lowercase `s`, with a word
/// boundary before it (and after it for a whole-word term).
fn en_ai_vocabulary(s: &str) -> Option<String> {
    EN_AI_VOCABULARY.iter().find_map(|(term, prefix)| {
        s.match_indices(term).find_map(|(at, _)| {
            let before = s[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            let after = *prefix
                || s[at + term.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric());
            (before && after).then(|| (*term).to_string())
        })
    })
}

/// How a Korean sentence ends when it is not the plain declarative `~다`
/// and not an ending `prose.colloquial` already owns, as the matched
/// ending. `None` for a plain `~다`, a question, a sentence that ends in
/// code, a quote or a non-Hangul character, a flow step (`→` clauses), a
/// "none" answer, and, for a list item, a fragment: only a polite,
/// imperative or hortative ending is reported there.
fn ko_ending(sentence: &str, item: bool) -> Option<String> {
    if sentence.contains('→') || is_none_answer(sentence) {
        return None;
    }
    let raw = sentence
        .trim()
        .trim_end_matches(['.', '!', '。', '*', '=', ' ']);
    if raw.ends_with(['`', '"', '\'', '”', '’', '」', '』', '>', '?', '？'])
        || sentence
            .trim_end()
            .trim_end_matches(['*', '='])
            .ends_with(['?', '？'])
    {
        return None;
    }
    let terminated = sentence
        .trim_end()
        .trim_end_matches(['*', '='])
        .ends_with(['.', '!', '。']);
    let s = plain(&strip_asides(raw));
    let end = s.trim_end_matches(|c: char| !c.is_alphanumeric());
    let last = end.chars().next_back()?;
    if !('\u{AC00}'..='\u{D7A3}').contains(&last) {
        return None;
    }
    let tilde = |suffix: &str| Some(format!("~{suffix}"));
    if is_polite_ending(end) {
        return tilde(&end[end.len() - 6..]);
    }
    if end.ends_with("십시오") {
        return tilde("십시오");
    }
    if KO_COLLOQUIAL.iter().any(|e| end.ends_with(e)) {
        return None;
    }
    if end.ends_with('요') {
        return tilde("요");
    }
    // Plain imperative: a terminated sentence (list item or not), not a
    // `label:` item, whose last word ends in 라 after a syllable with no final
    // consonant (하라, 해라, 보라, 두라, 오라, 남겨라, 줘라, 넣으라); a syllable
    // with a final consonant (달라, 갈라) never. Known false positives:
    // open-syllable nouns (보라 'purple', 카메라, 오페라), pinned in the
    // corpus; the remedy is a waiver with `match=`. A plain hortative ~자 is
    // not detected in list items, where it is the noun suffix of 참가자, 후보자,
    // 하자, 주자; outside list items the generic rule below reports it.
    if terminated && !end.contains(':') && end.ends_with('라') {
        if let Some(before) = end.chars().rev().nth(1) {
            if ('\u{AC00}'..='\u{D7A3}').contains(&before)
                && (before as u32 - 0xAC00).is_multiple_of(28)
            {
                return tilde("라");
            }
        }
    }
    if end.ends_with('다') || item || !terminated {
        return None;
    }
    end.split_whitespace().next_back().map(|w| format!("…{w}"))
}

/// Whether `end` ends in the polite `~ㅂ니다` / `~ㅂ니까` / `~ㅂ시다` form: the syllable
/// before `니다` has the final consonant ㅂ (합니다, 입니다, 없습니다). A word
/// whose plain form ends in `니다` (아니다, 지니다, 다니다) is not polite.
fn is_polite_ending(end: &str) -> bool {
    ["니다", "니까", "시다"].iter().any(|tail| {
        end.strip_suffix(tail)
            .and_then(|head| head.chars().next_back())
            .is_some_and(|c| {
                ('\u{AC00}'..='\u{D7A3}').contains(&c) && (c as u32 - 0xAC00) % 28 == 17
            })
    })
}

/// `s` without its parenthesized asides.
fn strip_asides(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' | '（' => depth += 1,
            ')' | '）' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Hiragana, katakana or a Han character.
fn is_japanese(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c) || is_han(c)
}

fn is_han(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
}

/// Whether `term` is in `s` at a place not directly after a kanji.
fn after_non_han(s: &str, term: &str) -> bool {
    s.match_indices(term)
        .any(|(at, _)| !s[..at].chars().next_back().is_some_and(is_han))
}

/// The style of a Japanese sentence's predicate.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JaStyle {
    Polite,
    Plain,
}

/// How a Japanese sentence ends, as its style and the matched ending: polite
/// when the predicate ends in a `です・ます` form, plain when it ends in a
/// verb's dictionary form, `た`, `だ` or an adjective's `い` (`ない`, `である`
/// included). `None` for a sentence with no style: a flow step (`→`), a
/// "none" answer, a question (`か`, `？`), an ending in a noun, code, a quote
/// or any non-hiragana character, and a fragment such as `設定の保存`.
fn ja_ending(sentence: &str) -> Option<(JaStyle, String)> {
    if sentence.contains('→') || is_none_answer(sentence) {
        return None;
    }
    let trimmed = sentence.trim().trim_end_matches(['*', '=', ' ']);
    if trimmed.ends_with(['?', '？']) {
        return None;
    }
    let raw = trimmed.trim_end_matches(['.', '!', '！', '。', ' ', '　']);
    if raw.ends_with(['`', '"', '\'', '”', '’', '」', '』', '>']) {
        return None;
    }
    let s = plain(&strip_asides(raw));
    let end = s.trim_end_matches(|c: char| !c.is_alphanumeric());
    if end.ends_with('か') {
        return None;
    }
    let last = end.chars().next_back()?;
    let hiragana = |c: char| ('\u{3041}'..='\u{3096}').contains(&c);
    if !hiragana(last) {
        return None;
    }
    if let Some(polite) = JA_POLITE.iter().find(|p| end.ends_with(**p)) {
        return Some((JaStyle::Polite, (*polite).to_string()));
    }
    if !matches!(
        last,
        'う' | 'く' | 'ぐ' | 'す' | 'つ' | 'ぬ' | 'ぶ' | 'む' | 'る' | 'た' | 'だ' | 'い'
    ) {
        return None;
    }
    let mut tail = end.chars().rev().take(2);
    let ending = match (tail.next(), tail.next()) {
        (Some(a), Some(b)) if hiragana(b) => format!("{b}{a}"),
        _ => last.to_string(),
    };
    Some((JaStyle::Plain, ending))
}

/// `prose.ja-ending` over one section's judged sentences, `(line, excerpt,
/// style, ending)`: a section in one style passes; in a mix the sentences of
/// the smaller style are reported, the polite ones on a tie.
fn ja_style_findings(
    out: &mut Out,
    key: Option<&str>,
    found: Vec<(usize, String, JaStyle, String)>,
) {
    let polite = found.iter().filter(|f| f.2 == JaStyle::Polite).count();
    let plain_count = found.len() - polite;
    if polite == 0 || plain_count == 0 {
        return;
    }
    let report = if polite <= plain_count {
        JaStyle::Polite
    } else {
        JaStyle::Plain
    };
    let (name, mine, theirs, other) = match report {
        JaStyle::Polite => ("polite です・ます", polite, plain_count, "plain だ・である"),
        JaStyle::Plain => ("plain だ・である", plain_count, polite, "polite です・ます"),
    };
    for (line, text, style, ending) in found {
        if style != report {
            continue;
        }
        out.push_hit(
            Hit {
                rule: "prose.ja-ending",
                hint: format!("ends in `{ending}`, the {name} style; this section has {mine} such and {theirs} {other} sentences; write the whole section in one style"),
                matched: ending,
            },
            key,
            line,
            text,
        );
    }
}

/// The 0.26 D3 hits of one sentence: `(rule, hint)`.
fn sentence_hits(shipped: Shipped, sentence: &str, item: bool, scope: Scope) -> Vec<Hit> {
    let mut hits = Vec::new();
    if scope.history {
        if let Some(note) = decision_history(shipped, sentence) {
            hits.push(Hit { rule: "prose.decision-history", hint: format!("matched `{note}`; a brief states behavior, not when it was decided; if the date is part of the behavior (an effective date), keep it and waive it with `match=\"{note}\"` and a reason"), matched: note });
        }
    }
    if shipped == Shipped::Ko {
        if let Some(ending) = ko_ending(sentence, item) {
            hits.push(Hit {
                rule: "prose.ko-ending",
                hint: format!("ends in `{ending}`; write the plain declarative ending ~다"),
                matched: ending,
            });
        }
    }
    hits
}

/// `prose.parenthetical` over one section's blocks.
fn parentheticals(out: &mut Out, section: &Section, blocks: &[Block]) {
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut chars = 0;
    for block in blocks {
        chars += block.text.chars().count();
        found.extend(
            asides(&block.text)
                .into_iter()
                .map(|(at, inner)| (block.line_at(at), inner)),
        );
    }
    let n = found.len();
    if n >= PAREN_MIN && n * 1000 > PAREN_PER_1000 * chars {
        out.push(
            "prose.parenthetical",
            Some(&section.key),
            found[0].0,
            excerpt(&format!("({})", found[0].1)),
            format!("{n} asides in {chars} characters; threshold more than {PAREN_PER_1000} per 1000 characters and at least {PAREN_MIN}; make an aside its own sentence or cut it"),
        );
        if let Some(finding) = out.findings.last_mut() {
            finding.matched = Some(format!("({})", found[0].1));
        }
    }
}

/// The characters of a section's text `prose.length` measures.
fn text_chars(section: &Section) -> usize {
    section
        .body()
        .iter()
        .filter(|l| !crate::language::is_meta_line(&l.text))
        .map(|l| l.text.trim().chars().count())
        .sum()
}

/// `prose.length`: each judged section against its budget, then the sum.
fn lengths(out: &mut Out, secs: &[&Section], resolved: &Resolved) {
    let pick = |shipped: Shipped, (ko, en): (usize, usize)| {
        if matches!(shipped, Shipped::Ko | Shipped::Ja) {
            ko
        } else {
            en
        }
    };
    let mut total = 0;
    for section in secs {
        let chars = text_chars(section);
        total += chars;
        let Some(shipped) =
            crate::language::section_language(resolved, &section_tally(section)).prose_rules()
        else {
            continue;
        };
        let Some(&(_, ko, en)) = LENGTH_BUDGETS
            .iter()
            .find(|(key, _, _)| *key == section.key)
        else {
            continue;
        };
        let budget = pick(shipped, (ko, en));
        if chars > budget {
            let first = section.body().first().map_or(section.marker_line, |l| l.no);
            out.push("prose.length", Some(&section.key), first, format!("{chars} characters"), format!("{chars} characters; budget {budget} for `{}`; keep what states a condition, an action, a result or a number", section.key));
        }
    }
    if let Some(shipped) = resolved.language.prose_rules() {
        let budget = pick(shipped, TOTAL_BUDGET);
        if total > budget {
            out.push("prose.length", None, 1, format!("{total} characters in all sections"), format!("{total} characters; budget {budget} for the whole brief; waive it with section key `brief`"));
        }
    }
}

/// Prose rules over one judged section, in `shipped`, the language of
/// its own text.
fn prose(out: &mut Out, section: &Section, shipped: Shipped, scope: Scope) {
    let key = Some(section.key.as_str());
    let body = section.body();
    if body.is_empty() {
        return;
    }
    let blocks = blocks(section);
    let mut ja_styles: Vec<(usize, String, JaStyle, String)> = Vec::new();
    for block in &blocks {
        let all = sentences(&block.text);
        for (offset, sentence) in &all {
            let line = block.line_at(*offset);
            for (rule, phrase) in phrase_hits(shipped, sentence) {
                let hint = format!(
                    "matched `{phrase}`; say what the system does or the user sees instead"
                );
                out.push_hit(
                    Hit {
                        rule,
                        matched: phrase,
                        hint,
                    },
                    key,
                    line,
                    excerpt(sentence),
                );
            }
            for hit in sentence_hits(shipped, sentence, block.item, scope) {
                out.push_hit(hit, key, line, excerpt(sentence));
            }
            if shipped == Shipped::Ja {
                if let Some((style, ending)) = ja_ending(sentence) {
                    ja_styles.push((line, excerpt(sentence), style, ending));
                }
            }
            if !scope.structure {
                continue;
            }
            // A flow step is three clauses by design ("sees → does →
            // becomes"), so each clause is measured on its own.
            let longest = sentence
                .split('→')
                .map(|clause| match shipped {
                    Shipped::En => words(clause).count(),
                    Shipped::Ko | Shipped::Ja => plain(clause).chars().count(),
                })
                .max()
                .unwrap_or(0);
            let (threshold, unit) = match shipped {
                Shipped::En => (EN_SENTENCE_WORDS, "words"),
                Shipped::Ko => (KO_SENTENCE_CHARS, "characters"),
                Shipped::Ja => (JA_SENTENCE_CHARS, "characters"),
            };
            if longest > threshold {
                out.push(
                    "prose.sentence-length",
                    key,
                    line,
                    excerpt(sentence),
                    format!("{longest} {unit}; threshold {threshold}"),
                );
            }
        }
        if scope.structure && all.len() > PARAGRAPH_SENTENCES {
            out.push(
                "prose.paragraph-length",
                key,
                block.line_at(0),
                excerpt(&block.text),
                format!("{} sentences; threshold {PARAGRAPH_SENTENCES}", all.len()),
            );
        }
    }
    ja_style_findings(out, key, ja_styles);
    // Table cells: the token rules read them, the sentence rules do not.
    for (line, cell) in table_cells(section) {
        let mut hits: Vec<Hit> = phrase_hits(shipped, &cell)
            .into_iter()
            .filter(|(rule, _)| *rule == "prose.ai-vocabulary")
            .map(|(rule, phrase)| Hit {
                rule,
                hint: format!(
                    "matched `{phrase}`; say what the system does or the user sees instead"
                ),
                matched: phrase,
            })
            .collect();
        hits.extend(
            sentence_hits(shipped, &cell, true, scope)
                .into_iter()
                .filter(|hit| hit.rule != "prose.ko-ending"),
        );
        for hit in hits {
            out.push_hit(hit, key, line, excerpt(&cell));
        }
    }
    parentheticals(out, section, &blocks);
    if !scope.structure {
        return;
    }
    let marked: usize = body.iter().map(|l| l.text.matches("==**").count()).sum();
    if marked != 1 {
        let line = body[0].no;
        let (excerpt_text, hint) = if marked == 0 {
            (
                "no key sentence".to_string(),
                "mark the one sentence a reader must not miss as `==**…**==`".to_string(),
            )
        } else {
            (
                format!("{marked} key sentences"),
                "keep one `==**…**==` per normative section".to_string(),
            )
        };
        out.push("prose.key-sentence", key, line, excerpt_text, hint);
    }
}

/// The cells of the markdown table rows of `section` with their lines,
/// separator rows (`|---|:-:|`) left out.
fn table_cells(section: &Section) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for line in &section.lines {
        let t = line.text.trim();
        if !t.starts_with('|')
            || t.trim_matches(|c: char| matches!(c, '|' | '-' | ':' | ' '))
                .is_empty()
        {
            continue;
        }
        out.extend(
            t.split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(|c| (line.no, c.to_string())),
        );
    }
    out
}

/// Counts the prose letters of `section`'s lines.
fn section_tally(section: &Section) -> Tally {
    let mut tally = Tally::default();
    for line in &section.lines {
        tally.add_line(&line.text);
    }
    tally
}

/// The prose letters of a whole brief, for [`crate::language::resolve`].
pub fn prose_tally(text: &str) -> Tally {
    let mut tally = Tally::default();
    for line in canon_ingest::brief::parse(text).lines {
        tally.add_line(&line.text);
    }
    tally
}

// ───────────────────────────── loading ─────────────────────────────

/// The phase the flow-coverage rules need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// The brief is not approved yet, or no adopting subject is
    /// `building` yet: its scenarios are not due.
    Shaping,
    /// The brief carries an approval and an adopting subject is
    /// `building`, `verifying` or `shipped`.
    Building,
    /// The ledger could not be read, so the phase is not known and the
    /// coverage rules are skipped.
    Unknown,
}

/// The phase of `change`, whose brief reads `text`; `ledger` is the one loaded for it, `None` when it cannot be read.
/// Scenarios are written after the human approves the scope (0.19 D3), so an unapproved brief is `Shaping` even when
/// its subject is already past `building`: a new change on a shipped subject is not judged on scenarios that cannot
/// exist yet (dogfood eval 7).
fn phase_of(ledger: Option<&GateContext>, change: &ChangeId, text: &str) -> Phase {
    use canon_gate::spec_coverage::change_subjects;
    if field(text, "Approved:").is_none() {
        return Phase::Shaping;
    }
    let Some(ctx) = ledger else {
        return Phase::Unknown;
    };
    let building = change_subjects(ctx, change).iter().any(|s| {
        matches!(
            s.status,
            SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
        )
    });
    if building {
        Phase::Building
    } else {
        Phase::Shaping
    }
}

/// Whether `change` shipped among the records of `ctx`, as the round cap reads it.
fn change_shipped(repo: &Path, ctx: &GateContext, change: &ChangeId) -> bool {
    crate::change_state::shipped_among(repo, ctx, &BTreeSet::from([change.clone()]))
        .contains(change)
}

/// The ledger of `repo`, loaded into `ledger` when first asked for, over `records` as far as they have been read;
/// `None` when it cannot be read.
fn ledger_in<'a>(
    repo: &Path,
    ledger: &'a std::cell::OnceCell<Option<GateContext>>,
    records: &Snapshot,
) -> Option<&'a GateContext> {
    ledger
        .get_or_init(|| {
            GateContext::load_over(
                GateCtx::from_repo(repo),
                records.clone(),
                &canon_policy::SchemaRegistry::load(),
                chrono::Utc::now(),
            )
            .ok()
        })
        .as_ref()
}

/// A brief read from disk and judged.
#[derive(Debug)]
pub struct Checked {
    pub change: ChangeId,
    /// The brief, relative to the repo root.
    pub brief: String,
    /// The language the brief was judged in ([`crate::language::for_brief`]),
    /// where it came from, and the note when a configured language
    /// disagrees with the text.
    pub language: Language,
    pub language_source: crate::language::Source,
    pub language_note: Option<String>,
    pub phase: Phase,
    pub evaluation: Evaluation,
    /// The head of the change's `change_state` chain when it is `approved`, among the records the brief was judged against.
    pub approved_head: Option<canon_model::ChangeState>,
    /// The ledger this check loaded: for a brief that carries an `Approved:` line (its phase needs the subjects) or a
    /// draft whose change may have shipped, unless the caller held one; `None` otherwise, or when it cannot be read.
    pub ledger: Option<GateContext>,
}

impl Checked {
    /// The resolution, as [`crate::language::for_brief`] returned it.
    pub fn resolved(&self) -> Resolved {
        Resolved {
            language: self.language.clone(),
            source: self.language_source,
            note: self.language_note.clone(),
        }
    }
}

fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The change to check: `requested`, or the repo's only live change.
pub(crate) fn resolve_change(
    repo: &Path,
    requested: Option<&ChangeId>,
) -> Result<(ChangeId, PathBuf), CliError> {
    if let Some(change) = requested {
        return crate::brief::canon_brief(repo, change)
            .map(|path| (change.clone(), path))
            .ok_or_else(|| {
                let at = format!("{}/{}/brief.md", paths::CHANGES_DIR, change.as_str());
                // Something stands where the brief belongs but it is no file (a directory), or the system refuses the path (a change directory this user may not enter): the person's to fix, not a missing brief.
                match std::fs::metadata(repo.join(&at)) {
                    Ok(_) => crate::cli_error::failed("BRIEF_INVALID", format!("`{at}` is not a file")).reason("UNREADABLE").hint(atip::Hint::text(format!("replace it with {}, a UTF-8 text file, then run the command again", crate::served::place("the change's brief.md", &at)))),
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => crate::read_cause::brief_read_error(&e, format!("cannot read `{at}`: {e}")).hint(atip::Hint::text(crate::served::operators("make the change directory and its brief.md readable by this user, then run the command again"))),
                    Err(_) => crate::cli_error::failed("BRIEF_NOT_FOUND", format!("no brief at {at}")).hint(atip::Hint::text("check the slug against the changes directory, or create the change with `canon changes create --id <slug> --subject <id> --title <title>`")),
                }
            });
    }
    let dir = repo.join(paths::CHANGES_DIR);
    let mut live: Vec<(ChangeId, PathBuf)> = std::fs::read_dir(&dir)
        .map_or_default(|entries| entries.filter_map(Result::ok).collect::<Vec<_>>())
        .into_iter()
        .filter(|e| e.file_name() != "archive" && e.path().join("brief.md").is_file())
        .filter_map(|e| {
            Some((
                ChangeId::parse(e.file_name().to_str()?).ok()?,
                e.path().join("brief.md"),
            ))
        })
        .collect();
    live.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    match live.len() {
        0 => Err(crate::cli_error::failed("BRIEF_REQUIRED", format!("no brief under {}/; write one with `canon changes create`", paths::CHANGES_DIR)).hint(atip::Hint::text("create one with `canon changes create --id <slug> --subject <id> --title <title>`; it scaffolds brief.md"))),
        1 => Ok(live.remove(0)),
        _ => Err(crate::cli_error::failed(
            "CHANGE_REQUIRED",
            format!("{} live changes have a brief ({}); pass the change id as the operand", live.len(), live.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>().join(", ")),
        ).hint(atip::Hint::text("pass the change id of one of the listed changes as the operand"))),
    }
}

/// The refusal of a brief check whose flow lookup could not answer, by what is wrong: a `specs:` section that is malformed is the config's
/// (`CONFIG_INVALID`, reason `SPECS`, as `canon inventory sync` says it), a canon.yaml the system refuses or that does not parse is
/// `CONFIG_DENIED`, `CONFIG_UNAVAILABLE` or `CONFIG_INVALID`, a spec root directory on disk that cannot be read is `SPEC_ROOT_DENIED`,
/// `SPEC_ROOT_UNAVAILABLE` or `SPEC_ROOT_INVALID`, and the ledger is the repository's.
fn flow_refusal(error: &FlowError) -> CliError {
    use crate::inventory::InventoryError;
    let (message, hint) = (
        format!("cannot read the scenarios the flow steps point at: {error}"),
        format!(
            "fix {}{}, then run the command again",
            crate::served::place("canon.yaml", "canon.yaml"),
            crate::served::or(" (`canon init-check` reports what is wrong)", "")
        ),
    );
    match error {
        FlowError::SpecRoots(InventoryError::Config(_)) => crate::cli_error::refused("CONFIG_INVALID", message).reason("SPECS").hint(atip::Hint::text(format!("fix the `specs:` section of {}{}, then run the command again", crate::served::place("canon.yaml", "canon.yaml"), crate::served::or(" (`canon init-check` reports what is wrong)", "")))),
        FlowError::SpecRoots(InventoryError::Storage(open)) => crate::read_cause::store_cli_error(open),
        FlowError::SpecRootDir { source, .. } => crate::cli_error::refused(crate::read_cause::spec_root_dir_code(source), message).hint(atip::Hint::text(format!("make the spec root directory a readable directory (`specs.roots` in {} names it), then run the command again", crate::served::place("canon.yaml", "canon.yaml")))),
        FlowError::SpecRoots(_) | FlowError::Ledger(_) => crate::read_cause::repo_error(message),
        _ => crate::cli_error::refused("REPO_INVALID", message).hint(atip::Hint::text(hint)),
    }
}

/// Reads and judges the brief of `requested` (or the only live change).
pub fn check(repo: &Path, requested: Option<&ChangeId>) -> Result<Checked, CliError> {
    check_for(repo, requested, &mut Tolerance::none())
}

/// [`check`] for who reads a brief or approves it: a word list of the policy that does not read asks about nothing. It holds
/// up no person, and a delegated approval reads the list itself ([`crate::delegation::BriefFacts::read`]). With the text
/// judged: what stands on the answer is of that text, not of a later read.
pub fn check_to_read(
    repo: &Path,
    requested: Option<&ChangeId>,
) -> Result<(Checked, String), CliError> {
    let words = Words::read(repo).unwrap_or_default();
    check_file(repo, requested, &words, &mut Tolerance::none())
}

/// [`check`] for a write that stands on the brief: advisory mode may let it past what the workflow keys of the frontmatter
/// miss.
pub fn check_for(
    repo: &Path,
    requested: Option<&ChangeId>,
    tolerance: &mut Tolerance<'_>,
) -> Result<Checked, CliError> {
    check_file(repo, requested, &Words::read(repo)?, tolerance).map(|(checked, _)| checked)
}

fn check_file(
    repo: &Path,
    requested: Option<&ChangeId>,
    words: &Words,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, String), CliError> {
    let (change, path) = resolve_change(repo, requested)?;
    let text = read_brief(repo, &path)?;
    let checked = judge_text(
        repo,
        change,
        (&path, &text),
        words,
        (None, None),
        &whole_of(repo),
        tolerance,
        true,
    )?;
    Ok((checked, text))
}

/// [`check_file`] on the records the change turns on (#374), and those records.
fn check_one(
    repo: &Path,
    requested: Option<&ChangeId>,
    words: &Words,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, record_scope::Scope), CliError> {
    let (change, path) = resolve_change(repo, requested)?;
    let text = read_brief(repo, &path)?;
    let scope = record_scope::Scope::of(repo, &GateCtx::from_repo(repo).ledger_root, &change);
    let checked = judge_text(
        repo,
        change,
        (&path, &text),
        words,
        (None, None),
        &scope,
        tolerance,
        true,
    )?;
    Ok((checked, scope))
}

/// [`check_for`] on the records the change turns on (#374), for a plan review, and those records.
pub(crate) fn check_change_for(
    repo: &Path,
    change: &ChangeId,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, record_scope::Scope), CliError> {
    check_one(repo, Some(change), &Words::read(repo)?, tolerance)
}

fn read_brief(repo: &Path, path: &Path) -> Result<String, CliError> {
    canon_store::eio::read_to_string(path).map_err(|e| {
        crate::read_cause::brief_read_error(&e, format!("cannot read `{}`: {e}", rel(repo, path)))
            .hint(atip::Hint::text(crate::served::operators(
                "check that brief.md is a readable UTF-8 file, then run the command again",
            )))
    })
}

/// Every record of `repo`, none read yet.
fn whole_of(repo: &Path) -> record_scope::Scope {
    record_scope::Scope::whole(&GateCtx::from_repo(repo).ledger_root)
}

/// Judges `text`, the brief of `change` read from `path`: [`check`] for a
/// caller that has already read the file and must judge those same bytes.
/// `held` is a ledger the caller loaded before; it then answers every question
/// about records, and [`Checked::ledger`] stays `None`. `scanned` is the caller's
/// flow index, over that ledger's `scenario_state` records. The word list is read as [`check_to_read`] reads it.
pub fn check_text(
    repo: &Path,
    change: ChangeId,
    path: &Path,
    text: &str,
    held: Option<&GateContext>,
    scanned: Option<&FlowScenarios<'_>>,
) -> Result<Checked, CliError> {
    judge_text(
        repo,
        change,
        (path, text),
        &Words::read(repo).unwrap_or_default(),
        (held, scanned),
        &whole_of(repo),
        &mut Tolerance::none(),
        false,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "one brief, judged in one place: what a caller holds, what it may let pass, and how"
)]
fn judge_text(
    repo: &Path,
    change: ChangeId,
    (path, text): (&Path, &str),
    words: &Words,
    (held, scanned): (Option<&GateContext>, Option<&FlowScenarios<'_>>),
    scope: &record_scope::Scope,
    tolerance: &mut Tolerance<'_>,
    check_paths: bool,
) -> Result<Checked, CliError> {
    let resolved = crate::language::for_brief(repo, text)
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    let records = held.map_or(&scope.records, GateContext::records);
    // The phase of a brief that carries an `Approved:` line needs the subjects: without a `held` ledger one is loaded for
    // it, once, and what follows is answered from the records it holds.
    let ledger = std::cell::OnceCell::new();
    let loaded =
        held.or_else(|| field(text, "Approved:").and_then(|_| ledger_in(repo, &ledger, records)));
    let phase = phase_of(loaded, &change, text);
    let walked_flows;
    let flows = match (phase, loaded) {
        (Phase::Building, Some(ctx)) if !is_chore(text) => Some(if let Some(scanned) = scanned {
            scanned.of(&change).map_err(flow_refusal)?
        } else {
            walked_flows = match &scope.features {
                Some(features) => record_scope::flows(repo, &ctx.scenario_states, features)
                    .map(|mut by_change| by_change.remove(change.as_str()).unwrap_or_default()),
                None => flow_scenarios_among(repo, &ctx.scenario_states, &change),
            }
            .map_err(|e| flow_refusal(&e))?;
            &walked_flows
        }),
        _ => None,
    };
    // 0.58b F4: authoritative approval comes solely from `change_state` `approved` records
    // (`brief::approval_in`), never from a hand-added `Approved:` display line alone. Without a ledger at hand they are
    // read alone, and a draft that then has to be asked whether it shipped loads the ledger over that read.
    let read;
    let states: &[canon_model::ChangeState] = if let Some(ctx) = loaded {
        &ctx.change_states
    } else {
        read = crate::change_state::states_in(records);
        &read
    };
    let approval = crate::brief::approval_in(repo, states, &change, text);
    let approved_head = crate::change_state::approved_head(states, &change);
    let refs = Refs::load(repo, path, approval.covers_text())?.map(|refs| {
        let refs = refs.with_approval(approved_head.as_ref());
        if check_paths {
            refs.with_path_check()
        } else {
            refs
        }
    });
    let mut evaluation = evaluate_with_approval(
        text,
        RepoRules {
            language: &resolved,
            words,
        },
        flows,
        refs.as_ref(),
        Some(approval),
        false,
        &|| {
            loaded
                .or_else(|| ledger_in(repo, &ledger, records))
                .is_some_and(|ctx| change_shipped(repo, ctx, &change))
        },
    );
    // 0.58: the brief's `workflow:`/`step:` keys, checked like the tag of any record (F3, F6).
    if !evaluation.legacy && !evaluation.old_format {
        crate::workflow::commands::check_brief_tag(
            repo,
            records,
            &change,
            text,
            evaluation.approved,
            tolerance,
        )?;
        if let Some(finding) = unattributed_finding(repo, &change, text, evaluation.approved)? {
            evaluation.findings.insert(0, finding);
        }
    }
    Ok(Checked {
        change,
        brief: rel(repo, path),
        language: resolved.language,
        language_source: resolved.source,
        language_note: resolved.note,
        phase,
        evaluation,
        approved_head,
        ledger: ledger.into_inner().flatten(),
    })
}

/// One flow step of a brief: its id (`F1`), its text with the list marker
/// dropped, and its line.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FlowStep {
    pub id: String,
    pub text: String,
    pub line: usize,
}

/// One section of a brief as a reader shows it: found by its English
/// heading, with that heading and the body lines after it. Fenced code and
/// HTML comments are not part of a body, as in every other reading of the
/// brief.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefSection {
    pub key: String,
    pub role: &'static str,
    /// The heading's text, `#` marks dropped.
    pub heading: Option<String>,
    /// The heading's line in the file.
    pub line: usize,
    /// The body lines, a blank line between paragraphs.
    pub body: Vec<String>,
    /// The steps of the `flow` section; empty for any other.
    pub steps: Vec<FlowStep>,
}

/// The sections of `text`, in brief order: what [`evaluate`] reads, so the
/// page and the checker cannot disagree about where a section starts.
pub fn parse_sections(text: &str) -> Vec<BriefSection> {
    let brief = canon_ingest::brief::parse(text);
    sections(&brief)
        .iter()
        .map(|section| {
            let mut heading = None;
            let mut body: Vec<String> = Vec::new();
            for line in &section.lines {
                let trimmed = line.text.trim();
                if heading.is_none() && trimmed.starts_with('#') {
                    heading = Some(trimmed.trim_start_matches('#').trim().to_string());
                    continue;
                }
                if trimmed.is_empty() && body.last().is_none_or(std::string::String::is_empty) {
                    continue;
                }
                body.push(line.text.trim_end().to_string());
            }
            while body.last().is_some_and(std::string::String::is_empty) {
                body.pop();
            }
            let mut steps: Vec<FlowStep> = Vec::new();
            if section.key == "flow" {
                for line in section.body() {
                    if line.text.trim_start().starts_with('<') {
                        continue;
                    }
                    let text = strip_list_marker(&line.text).trim().to_string();
                    match leading_flow_id(&line.text) {
                        Some(id) => steps.push(FlowStep {
                            id,
                            text,
                            line: line.no,
                        }),
                        None => {
                            if let Some(last) = steps.last_mut() {
                                last.text.push(' ');
                                last.text.push_str(&text);
                            }
                        }
                    }
                }
            }
            BriefSection {
                key: section.key.clone(),
                role: section.role.as_str(),
                heading,
                line: section.marker_line,
                body,
                steps,
            }
        })
        .collect()
}

/// The blocker findings the ship guard refuses on, for `change`'s brief:
/// empty when it has no canon brief, or a legacy one, or when the
/// scenarios the flow rules read cannot be (the guard's own
/// spec-root check names that).
/// `ctx` is the command's ledger and `flows` its flow scenarios.
pub fn guard_blockers(
    repo: &Path,
    ctx: &GateContext,
    flows: &FlowScenarios<'_>,
    change: &ChangeId,
) -> Vec<Finding> {
    let Some(path) = crate::brief::canon_brief(repo, change) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let language = crate::language::for_brief(repo, &text)
        .unwrap_or_else(|_| crate::language::resolve(None, &crate::language::Tally::default()));
    let approval = crate::brief::approval_in(repo, &ctx.change_states, change, &text);
    let flows = flows.of(change).ok();
    let refs = refs_soft(repo, &path, approval.approved());
    let mut findings = evaluate_with_approval(
        &text,
        // Only blockers are kept, and the word rules are advisories.
        RepoRules {
            language: &language,
            words: &Words::default(),
        },
        flows,
        refs.as_ref(),
        Some(approval),
        true,
        &|| change_shipped(repo, ctx, change),
    )
    .findings;
    findings.retain(|f| f.severity == Severity::Blocker);
    findings
}

/// The `briefs.require_refs` setting for a caller that cannot refuse (the ship guard, `canon status`): a setting that cannot be read
/// checks nothing here, and `canon briefs check` and `canon briefs approve` refuse it with `CONFIG_INVALID`.
fn refs_soft(repo: &Path, path: &Path, approved: bool) -> Option<Refs> {
    Refs::load(repo, path, approved).ok().flatten()
}

/// The finding counts `canon status` shows for `change`'s brief, with the
/// advisory rule ids found (the one with the most findings first, ties by
/// rule id: what the planner's polish step names). `None` for a legacy
/// brief (read as before, nothing shown) or no brief.
/// `ctx` is the command's ledger and `flows` its flow scenarios.
pub fn status_report(
    repo: &Path,
    ctx: &GateContext,
    flows: &FlowScenarios<'_>,
    change: &ChangeId,
    building: bool,
) -> Option<(Counts, Vec<String>)> {
    let path = crate::brief::canon_brief(repo, change)?;
    let text = std::fs::read_to_string(&path).ok()?;
    let language = crate::language::for_brief(repo, &text).ok()?;
    let approval = crate::brief::approval_in(repo, &ctx.change_states, change, &text);
    let flows = if building && approval.approved() {
        flows.of(change).ok()
    } else {
        None
    };
    let refs = refs_soft(repo, &path, approval.approved()).map(|refs| {
        refs.with_approval(crate::change_state::approved_head(&ctx.change_states, change).as_ref())
    });
    let mut evaluation = evaluate_with_approval(
        &text,
        RepoRules {
            language: &language,
            words: &Words::read(repo).unwrap_or_default(),
        },
        flows,
        refs.as_ref(),
        Some(approval),
        true,
        &|| change_shipped(repo, ctx, change),
    );
    if evaluation.legacy || evaluation.old_format {
        return None;
    }
    if let Ok(Some(finding)) = unattributed_finding(repo, change, &text, evaluation.approved) {
        evaluation.findings.insert(0, finding);
    }
    let mut per_rule: BTreeMap<&str, usize> = BTreeMap::new();
    for f in evaluation
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Advisory)
    {
        *per_rule.entry(f.rule.as_str()).or_default() += 1;
    }
    let mut rules: Vec<(&str, usize)> = per_rule.into_iter().collect();
    rules.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    Some((
        evaluation.counts(),
        rules
            .into_iter()
            .map(|(rule, _)| rule.to_string())
            .collect(),
    ))
}

/// Emits blocker `brief.unattributed` on an unapproved brief in a repo with `delegation:` when `authors.jsonl` is unreadable,
/// corrupt, or carries no record that stands for the brief.
fn unattributed_finding(
    repo: &Path,
    change: &ChangeId,
    text: &str,
    approved: bool,
) -> Result<Option<Finding>, CliError> {
    if approved || !crate::delegation::read(repo).declares() {
        return Ok(None);
    }
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    let Some(issue) = crate::authors::check_attribution(repo, change, &judge, text) else {
        return Ok(None);
    };
    let (digest, _) = crate::brief_bind::bind(repo, text)?;
    Ok(Some(Finding {
        rule: UNATTRIBUTED_RULE.to_string(),
        severity: Severity::Blocker,
        section: None,
        line: 1,
        excerpt: excerpt(&issue.message(change, &digest)),
        matched: None,
        hint: issue.hint(change),
    }))
}

// ───────────────────────────── commands ─────────────────────────────

fn fail(command: &str, json: bool, error: &CliError) -> u8 {
    error.emit(command, json)
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
/// The `briefs check` report: the verdict over one change brief.
pub struct BriefCheckReport<'a> {
    change: &'a str,
    brief: &'a str,
    language: &'a str,
    language_source: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    language_note: Option<&'a str>,
    phase: Phase,
    legacy: bool,
    /// The brief is in the format canon 0.30 and earlier wrote; `canon migrate` rewrites it.
    old_format: bool,
    approved: bool,
    counts: Counts,
    findings: &'a [Finding],
    waivers: &'a [Waiver],
}

impl Report for BriefCheckReport<'_> {}

/// `canon briefs check [--change <slug>] [--json]`.
pub fn run_check(repo: &Path, change: Option<&ChangeId>, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let checked = match Words::read(&repo)
        .and_then(|words| check_one(&repo, change, &words, &mut Tolerance::none()))
    {
        Ok((checked, _)) => checked,
        Err(e) => return fail("canon briefs check", json, &e),
    };
    let ev = &checked.evaluation;
    let counts = ev.counts();
    if json {
        let body = BriefCheckReport {
            change: checked.change.as_str(),
            brief: &checked.brief,
            language: &checked.language.tag,
            language_source: checked.language_source.as_str(),
            language_note: checked.language_note.as_deref(),
            phase: checked.phase,
            legacy: ev.legacy,
            old_format: ev.old_format,
            approved: ev.approval.approved(),
            counts,
            findings: &ev.findings,
            waivers: &ev.waivers,
        };
        if counts.blockers > 0 {
            // The failure keeps the report in `data`.
            let error = crate::cli_error::refused(
                "BRIEF_CHECK_FAILED",
                format!("{} blocker(s) in {}", counts.blockers, checked.brief),
            )
            .reason("BLOCKERS")
            .hint(atip::Hint::text(format!(
                "fix each blocker in `findings`{}, then run `canon briefs check` again",
                crate::served::within(&checked.brief)
            )));
            return error.emit_with_data("canon briefs check", true, &body);
        }
        crate::json_out::data("briefs check", &body);
    } else {
        println!(
            "canon briefs check: {} — {} blocker(s), {} advisory(ies)",
            checked.brief, counts.blockers, counts.advisories
        );
        println!("  language: {}", checked.resolved().describe());
        if checked.phase == Phase::Unknown {
            println!("  note: the ledger cannot be read, so the flow-coverage rules were skipped");
        }
        for f in &ev.findings {
            let section = f.section.as_deref().map_or_default(|s| format!(" [{s}]"));
            println!(
                "  {} {}{section} line {}: {}",
                f.severity.as_str(),
                f.rule,
                f.line,
                f.excerpt
            );
            println!("    hint: {}", f.hint);
        }
        for w in &ev.waivers {
            let severity = w.severity.map_or("unknown", Severity::as_str);
            let state = if w.applied {
                "waived"
            } else {
                "waiver matches nothing"
            };
            let only = w
                .match_text
                .as_ref()
                .map_or_default(|m| format!(" match \"{m}\""));
            println!(
                "  {state}: {severity} {} [{}]{only} line {} — \"{}\"",
                w.rule, w.section, w.line, w.reason
            );
        }
    }
    if counts.blockers > 0 {
        EXIT_BLOCKERS
    } else {
        0
    }
}

/// One next step of `canon briefs get`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Step {
    step: &'static str,
    why: String,
}

/// The `approve` step: `fresh` when the brief was never approved, the
/// re-approval when its contract changed after the approval (0.19 D3, 0.62).
fn approve_step(ev: &Evaluation, fresh: &str) -> Step {
    let why = if let crate::brief::Approval::Changed { changes, .. } = &ev.approval {
        let named = changes
            .as_ref()
            .map_or_default(|changes| format!(": {changes}"));
        format!("the brief changed after its approval ({}{named}); show the human the changed brief (`canon briefs get --body`), ask them, and record their explicit approval with `canon briefs approve --relayed-via <the question tool> --relay-ref <source>` (or they approve {page})", crate::brief::CHANGED_CODE, page = crate::served::approval_place())
    } else {
        format!("{fresh}; show the human the brief (`canon briefs get --body`), ask them, and on their explicit approval record it with `canon briefs approve --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or they approve {page}); never unset your role to run it", page = crate::served::approval_place())
    };
    Step {
        step: "approve",
        why,
    }
}

/// The next one to three steps for `ev` (module doc). `delegated` are the steps a standing delegation gives (0.46, [`crate::delegation::steps`]): they
/// come before the human's `approve`, which stays after them because a human may answer for the brief as well.
fn next_steps(ev: &Evaluation, delegated: Vec<Step>) -> Vec<Step> {
    let mut steps = Vec::new();
    if ev.old_format {
        steps.push(Step {
            step: "migrate",
            why: crate::served::or(
                "the brief is in the format canon 0.30 and earlier wrote; `canon migrate` previews the rewrite and writes nothing, and re-binding an approval takes the human's explicit answer (`--commit --relayed-via <the question tool> --relay-ref <source>` records it, or the human runs `--commit`)",
                "the brief is in the format canon 0.30 and earlier wrote; rewrite it with `## ` headings and save it with `canon texts put`, and the human answers it again",
            )
            .to_string(),
        });
        return steps;
    }
    if ev.legacy {
        if !ev.approval.approved() {
            steps.push(approve_step(
                ev,
                "the brief has no `Approved:` line; the human answers it",
            ));
        }
        return steps;
    }
    let structural = ev.has(&[
        "brief.stray-heading",
        "brief.section-missing",
        "brief.section-duplicate",
        "brief.section-order",
        "brief.placeholder",
        "brief.flow-no-steps",
        "brief.waiver-invalid",
        "brief.frontmatter-invalid",
        "brief.chore-section",
        "brief.chore-category",
        "brief.chore-empty",
    ]);
    let cited = ev.findings.iter().any(|f| {
        f.severity == Severity::Blocker
            && [
                "brief.design-ref",
                "brief.conditional-ref",
                "brief.module-place",
                "brief.imports",
            ]
            .contains(&f.rule.as_str())
    });
    if structural || cited {
        let mut why = Vec::new();
        if structural {
            why.push(
                "sections are missing, out of order or still hold the template's placeholders",
            );
        }
        if cited {
            why.push("the brief does not cite the design, module or imported code the repo requires (`briefs.require_refs`)");
        }
        steps.push(Step {
            step: "shape",
            why: why.join("; "),
        });
    }
    if ev.open_questions > 0 {
        steps.push(Step {
            step: "clarify",
            why: format!(
                "{} line(s) under the questions section are still open",
                ev.open_questions
            ),
        });
    }
    if ev.has(&["brief.flow-duplicate-id", "brief.detail-mismatch"]) {
        steps.push(Step {
            step: "harden",
            why: "the step detail does not match the flow's step ids".to_string(),
        });
    }
    if ev.has(&["brief.flow-uncovered", "brief.flow-no-failure"]) {
        steps.push(Step {
            step: "align",
            why: "a flow step has no scenario, or no failure scenario".to_string(),
        });
    }
    if ev.has(&[CODE_CITATION_RULE]) {
        steps.push(Step {
            step: "polish",
            why: "the brief cites code, which blocks its approval: say the behavior instead, or list a name the user types or reads on a `User names:` line".to_string(),
        });
    } else if ev.findings.iter().any(|f| f.rule.starts_with("prose.")) {
        steps.push(Step {
            step: "polish",
            why: "prose advisories remain in the brief".to_string(),
        });
    }
    if crate::brief_approve::approval_blockers(&ev.findings).is_empty() && !ev.approval.approved() {
        steps.extend(delegated);
        steps.push(approve_step(ev, "no blockers; the human answers the brief"));
    }
    steps.truncate(3);
    steps
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
/// The `briefs get` report: the brief's state and the next steps.
pub struct BriefShowReport<'a> {
    /// The item's id: the change's slug.
    id: &'a str,
    change: &'a str,
    brief: &'a str,
    state: &'static str,
    /// Set when the brief's contract changed after its approval: the kind and the sections that differ (0.62). With
    /// `state` `approved` the approval holds past them (0.62.2).
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_contract: Option<&'a ContractChanges>,
    /// Set instead when the approval is a record of canon 0.61 whose text cannot be recovered.
    #[serde(skip_serializing_if = "Option::is_none")]
    unrecoverable: Option<&'static str>,
    counts: Counts,
    /// The sections that hold nothing yet, each with its guidance in the brief's language.
    empty_sections: Vec<EmptySection>,
    next: Vec<Step>,
    /// Set when an agent recorded the brief's approval for the human (0.32).
    #[serde(skip_serializing_if = "Option::is_none")]
    relay: Option<canon_model::ApprovalRelay>,
    /// Set when the brief's approval was given under the policy's delegation (0.46): who delegated, the role and actor that approved, the policy, and the plan review or the own reading it rests on.
    #[serde(skip_serializing_if = "Option::is_none")]
    approval: Option<ApprovalView>,
    /// One entry per valid `delegation:` entry of the policy (0.46): the role it gives the approval to, what it requires, whether the brief may be approved under it now, why not, and the plan review read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    delegation: Vec<crate::delegation::Entry>,
}

/// How the brief's approval was given, when not by a human's own answer or a relay of it (0.46).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalView {
    delegation: crate::delegation::ApprovalDelegation,
}

/// What a standing delegation says about the brief just checked: the steps it gives, and an entry per valid policy entry. Nothing without an
/// entry (the ledger is not read), and no steps for a brief that is approved, has blockers or is in an old format.
fn delegation_view(
    repo: &Path,
    checked: &Checked,
    records: &Snapshot,
) -> (Vec<Step>, Vec<crate::delegation::Entry>) {
    let standing = crate::delegation::Standing::read(repo);
    if standing.declared.grants.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let ev = &checked.evaluation;
    let loaded;
    let ctx = match &checked.ledger {
        // `load_context` refuses a `canon.yaml` that sets no usable storage; the ledger at hand answers under the same rule.
        Some(ctx) if crate::gate::checked_ctx(repo).is_ok() => ctx,
        Some(_) => return (Vec::new(), Vec::new()),
        None => {
            let Ok(ctx) = crate::delegation::load_context_over(repo, records.clone()) else {
                return (Vec::new(), Vec::new());
            };
            loaded = ctx;
            &loaded
        }
    };
    let Some(facts) = crate::delegation::facts_of(ctx, &checked.change, &checked.brief) else {
        return (Vec::new(), Vec::new());
    };
    let entries = crate::delegation::entries(ctx, &standing, &checked.change, &facts);
    let waiting = !ev.approval.approved()
        && !ev.old_format
        && !ev.legacy
        && crate::brief_approve::approval_blockers(&ev.findings).is_empty();
    let steps = if waiting {
        // With an entry ready every step is an approval, whatever role the entry names; else the reviewer's is the plan review.
        let approves = entries.iter().any(|entry| entry.ready);
        crate::delegation::steps(ctx, &standing, &checked.change, &checked.brief)
            .into_iter()
            .map(|step| {
                let kind = match step.role {
                    Some(crate::role::Role::Reviewer) if !approves => "review",
                    Some(crate::role::Role::Planner) if !approves => "revise",
                    _ => "delegate",
                };
                Step {
                    step: kind,
                    why: format!("{} — {}", step.command, step.why),
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    (steps, entries)
}

/// The `briefs get --body` report: the brief file as it is and the digest an approval of it records.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefBodyReport<'a> {
    /// The item's id: the change's slug.
    id: &'a str,
    change: &'a str,
    brief: &'a str,
    /// The brief file's text, byte for byte.
    body: &'a str,
    /// The digest of the brief's contract (`sha256:<hex>`): what `canon briefs approve` records for this text.
    digest: &'a str,
}

impl Report for BriefBodyReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// A section not yet written and what goes in it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EmptySection {
    key: String,
    /// The `##` heading the section is found by.
    heading: &'static str,
    guidance: &'static str,
}

impl Report for BriefShowReport<'_> {
    /// 1.3 (0.67): `editsSinceReview` of a `delegation` entry and of the approval's delegation.
    const SCHEMA_VERSION: &'static str = "1.3";
}

/// `canon briefs get --body [<change>] [--json]` (0.32): the brief file's
/// bytes as they are, then a last line `digest: sha256:<hex>` (a newline is
/// added first when the file does not end in one): what a human reads before
/// answering, and the digest `canon briefs approve` records for it. No file of
/// the work tree changes: the digest shown is noted in the git directory
/// (`shown.rs`).
pub fn run_body(repo: &Path, change: Option<&ChangeId>, json: bool) -> u8 {
    use std::io::Write;
    let repo = resolve_repo_root(repo);
    let (change, path) = match resolve_change(&repo, change) {
        Ok(found) => found,
        Err(e) => return fail("canon briefs get", json, &e),
    };
    let bytes = match canon_store::eio::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            return fail(
                "canon briefs get",
                json,
                &crate::read_cause::brief_read_error(
                    &e,
                    format!("cannot read `{}`: {e}", rel(&repo, &path)),
                )
                .hint(atip::Hint::text(crate::served::operators(
                    "check that brief.md is a readable UTF-8 file, then run the command again",
                ))),
            )
        }
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return fail(
            "canon briefs get",
            json,
            &crate::cli_error::failed(
                "BRIEF_INVALID",
                format!("cannot read `{}`: it is not UTF-8", rel(&repo, &path)),
            )
            .reason("UNREADABLE")
            .hint(atip::Hint::text(crate::served::operators(
                "check that brief.md is a readable UTF-8 file, then run the command again",
            ))),
        );
    };
    let digest = match crate::brief_bind::bind(&repo, &text) {
        Ok((digest, _)) => digest,
        Err(e) => return fail("canon briefs get", json, &e),
    };
    let language = crate::brief_parts::language_of(&repo, &text);
    let unrecorded: Vec<(usize, String)> = crate::brief_parts::unrecorded(&text, &language)
        .iter()
        .map(|entry| (entry.line, excerpt(&entry.text)))
        .collect();
    crate::brief_parts::warn_unrecorded(
        &rel(&repo, &path),
        unrecorded.iter().map(|(line, text)| (*line, text.as_str())),
    );
    if let Some(note) = crate::delegation::edits_note(&repo, &change, &text) {
        crate::json_out::warn("BRIEF_EDITED_SINCE_REVIEW", note);
    }
    // What `briefs approve` and `reviews brief` take when they name no digest (0.62.3).
    let noted = crate::shown::record_brief(&repo, change.as_str(), &digest);
    if json {
        let brief = rel(&repo, &path);
        crate::json_out::data(
            "briefs get",
            &BriefBodyReport {
                id: change.as_str(),
                change: change.as_str(),
                brief: &brief,
                body: &text,
                digest: &digest,
            },
        );
        return 0;
    }
    let mut out = std::io::stdout().lock();
    let tail = if text.ends_with('\n') || text.is_empty() {
        ""
    } else {
        "\n"
    };
    // A short number finds a text noted or committed: where no note was kept, the line holds the whole digest.
    let line = if noted {
        crate::short::of_hash(&digest)
    } else {
        &digest
    };
    let _ = writeln!(out, "{text}{tail}digest: {line}");
    0
}

/// `canon briefs get [<change>] [--json]`: state and next steps.
pub fn run_next(repo: &Path, change: Option<&ChangeId>, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    crate::old_briefs::announce(&repo);
    let words = Words::read(&repo).unwrap_or_default();
    let (checked, scope) = match check_one(&repo, change, &words, &mut Tolerance::none()) {
        Ok(checked) => checked,
        Err(e) => return fail("canon briefs get", json, &e),
    };
    let ev = &checked.evaluation;
    let counts = ev.counts();
    let unrecorded = ev.findings.iter().filter(|f| f.rule == REPLACED_RULE);
    crate::brief_parts::warn_unrecorded(
        &checked.brief,
        unrecorded.map(|f| (f.line, f.excerpt.as_str())),
    );
    let changed = matches!(ev.approval, crate::brief::Approval::Changed { .. });
    let state = match (ev.legacy, ev.approval.approved(), counts.blockers) {
        _ if ev.old_format => "old-format",
        _ if changed => "changed-since-approval",
        (true, true, _) => "legacy-approved",
        (true, false, _) => "legacy",
        (false, true, _) => "approved",
        (false, false, 0) => "ready",
        (false, false, _) => "draft",
    };
    let (changed_contract, unrecoverable) = match &ev.approval {
        crate::brief::Approval::Changed {
            changes: Some(changes),
            ..
        }
        | crate::brief::Approval::Carried {
            changes: Some(changes),
            ..
        } => (Some(changes), None),
        crate::brief::Approval::Changed { changes: None, .. }
        | crate::brief::Approval::Carried { changes: None, .. } => {
            let shallow = crate::brief_bind::Judge::new(&repo, &checked.change)
                .is_ok_and(|judge| judge.shallow());
            (None, Some(crate::brief_bind::unrecoverable(shallow)))
        }
        _ => (None, None),
    };
    let (delegated_steps, delegation) = delegation_view(&repo, &checked, &scope.records);
    let mut next = next_steps(ev, delegated_steps);
    for step in &mut next {
        if matches!(
            step.step,
            "shape" | "clarify" | "harden" | "align" | "polish"
        ) {
            step.why.push_str(&crate::served::within(&checked.brief));
        }
    }
    let empty_sections: Vec<EmptySection> = ev
        .empty_sections
        .iter()
        .map(|key| EmptySection {
            key: key.clone(),
            heading: heading_of(key),
            guidance: guidance(&checked.language, key),
        })
        .collect();
    // Who gave the approval is what its record says: the `Approved:` line of the brief only shows it, and may be gone or edited.
    let (relay, delegated) = match (&ev.approval, &checked.approved_head) {
        (
            crate::brief::Approval::Bound { line }
            | crate::brief::Approval::Unbound { line }
            | crate::brief::Approval::Carried { line, .. }
            | crate::brief::Approval::Changed { line, .. },
            Some(head),
        ) => (
            head.relay.clone(),
            crate::brief::delegation_from_record(head, Some(line)),
        ),
        _ => (None, None),
    };
    if json {
        let approval = delegated.map(|delegation| ApprovalView { delegation });
        let body = BriefShowReport {
            id: checked.change.as_str(),
            change: checked.change.as_str(),
            brief: &checked.brief,
            state,
            changed_contract,
            unrecoverable,
            counts,
            empty_sections,
            next,
            relay,
            approval,
            delegation,
        };
        crate::json_out::data("briefs get", &body);
    } else {
        println!(
            "canon briefs get: {} — {state} ({} blocker(s), {} advisory(ies))",
            checked.brief, counts.blockers, counts.advisories
        );
        if let Some(changes) = changed_contract {
            println!("  changed: {changes}");
        }
        if let Some(why) = unrecoverable {
            println!("  changed: {why}");
        }
        if matches!(ev.approval, crate::brief::Approval::Carried { .. }) {
            println!(
                "  the approval holds; `canon briefs approve` binds it to the text as it is now"
            );
        }
        if let Some(relay) = &relay {
            println!("  approval: {}", crate::relay::describe(relay));
        }
        if let Some(delegated) = &delegated {
            println!("  approval: {}", crate::delegation::describe(delegated));
        }
        for entry in &delegation {
            println!(
                "  delegation: {} — {}",
                entry.to,
                entry.unmet.as_deref().map_or_else(
                    || {
                        entry.edits_since_review.as_ref().map_or_else(
                            || "ready".to_string(),
                            |edits| format!("ready, edited since its plan review: {edits}"),
                        )
                    },
                    |reason| format!("not ready ({reason})")
                )
            );
        }
        for section in &empty_sections {
            println!("  empty: ## {} — {}", section.heading, section.guidance);
        }
        if next.is_empty() {
            println!("  next: nothing — the brief is approved and clean");
        }
        for (i, step) in next.iter().enumerate() {
            println!("  next {}: {} — {}", i + 1, step.step, step.why);
        }
        println!("  `canon briefs check` lists the findings");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_refusals_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let change = ChangeId::parse("add-cart").unwrap();
        flow_tag_value(dir.path(), None, Some(&change), "F1").unwrap_err();
    }

    /// What a line of plain text cites with no name listed.
    fn cited(s: &str) -> Vec<String> {
        names_by_line(&[s], 0..1, &[], None)
            .into_values()
            .flatten()
            .filter(|name| !name.passes(&BTreeSet::new()))
            .map(|name| name.shown)
            .collect()
    }

    #[test]
    fn a_code_citation_is_a_path_a_path_with_a_line_or_a_code_identifier_in_a_span() {
        assert_eq!(
            cited("The check lives in src/booking/seat_hold.rs:88 and reads it."),
            ["src/booking/seat_hold.rs:88"]
        );
        assert_eq!(
            cited("It calls `SeatHold::release()` once."),
            ["SeatHold::release()"]
        );
        assert_eq!(
            cited("The `hold_ttl_seconds` setting and the `holdTimer` field."),
            ["hold_ttl_seconds", "holdTimer"]
        );
        assert_eq!(
            cited("Read docs/plan.md, crates/tide, ./run.sh and `Reminder.due_now`."),
            ["docs/plan.md", "./run.sh", "Reminder.due_now"]
        );
        assert_eq!(
            cited("canon.yaml에서 `seat_hold.rs`를 읽는다."),
            ["seat_hold.rs"]
        );
        assert_eq!(
            cited("src/lib.rs에서 읽는다 (web/src/a.ts:3-9)."),
            ["src/lib.rs", "web/src/a.ts:3-9"]
        );
        // UI text, flags, commands, prose with a slash, dates, routes and URLs are not citations.
        for miss in [
            "The `Save` button and the `Save draft` label.",
            "`iPhone` 이용자와 `iOS`·`macOS` 이용자, src/dst 두 지점.",
            "The `저장` button and the `No calendar shared` label.",
            "Pass `--project` to `canon briefs check`.",
            "Read and/or write, yes/no, read/write access.",
            "On 2026/10/21 the 1/2 share opens.",
            "The /settings/profile route and https://example.com/a/b.html open.",
            "Version v1.2 of the `OK` and `README` flows, e.g. this.",
            "입력/수정 화면에서 \"저장\"을 누른다.",
        ] {
            assert!(cited(miss).is_empty(), "{miss}: {:?}", cited(miss));
        }
    }

    #[test]
    fn asides_outside_code_count_unless_they_are_labels() {
        let found: Vec<String> =
            asides("a (one two) b (F1) c (30초) d `f(x)` (see later) e （전각 설명）.")
                .into_iter()
                .map(|(_, s)| s)
                .collect();
        assert_eq!(found, ["one two", "see later", "전각 설명"]);
        assert_eq!(asides("an (unclosed aside and a closed one) (x").len(), 1);
    }

    #[test]
    fn dates_are_found_in_each_pattern() {
        let date = |s: &str, en: bool| find_date(s, en);
        assert_eq!(
            date("On 2026-10-21 it changed.", true).as_deref(),
            Some("2026-10-21")
        );
        assert_eq!(
            date("회의(2026.10.2)에서", false).as_deref(),
            Some("2026.10.2")
        );
        assert_eq!(
            date("10월 21일 회의에서", false).as_deref(),
            Some("10월 21일")
        );
        assert_eq!(
            date("2026년 10월 개편", false).as_deref(),
            Some("2026년 10월")
        );
        assert_eq!(
            date("Changed Oct 21 by hand.", true).as_deref(),
            Some("Oct 21")
        );
        assert_eq!(
            date("Shipped 21 October.", true).as_deref(),
            Some("21 October")
        );
        assert_eq!(
            date("Planned for October 2026.", true).as_deref(),
            Some("October 2026")
        );
        assert_eq!(
            date("We meet on May 5th.", true).as_deref(),
            Some("May 5th")
        );
        for miss in [
            "Version 1.2.3 ships.",
            "May 5 attempts are allowed.",
            "Wait 10 seconds.",
            "3월에 한 번",
            "5개월 21일 동안",
            "2026 is a year.",
            "1/2 of the rows.",
        ] {
            assert_eq!(date(miss, true), None, "{miss}");
        }
        // A date wins over a phrase: one finding names the date.
        assert_eq!(
            decision_history(Shipped::Ko, "2026-09-14 회의에서 결정했다.").as_deref(),
            Some("2026-09-14")
        );
        assert_eq!(
            decision_history(Shipped::Ko, "회의에서 결정했다.").as_deref(),
            Some("결정했다")
        );
    }

    #[test]
    fn the_closed_ai_vocabulary_matches_words_not_substrings() {
        for hit in [
            "a seamless flow",
            "it leverages the cache",
            "a robust design",
            "let us delve into it",
            "the north star metric",
            "streamlining checkout",
        ] {
            assert!(en_ai_vocabulary(hit).is_some(), "{hit}");
        }
        for miss in [
            "a smooth flow",
            "the lever moves",
            "unrobust is not a word",
            "a pivotally placed cornerstones",
        ] {
            assert!(en_ai_vocabulary(miss).is_none(), "{miss}");
        }
        assert!(phrase_hits(Shipped::Ko, "원활한 경험이다.")
            .iter()
            .any(|(rule, _)| *rule == "prose.ai-vocabulary"));
        assert!(!phrase_hits(Shipped::Ko, "서버가 응답한다.")
            .iter()
            .any(|(rule, _)| *rule == "prose.ai-vocabulary"));
    }

    #[test]
    fn a_full_width_stop_ends_a_sentence_whatever_follows() {
        let split = |t: &str| {
            sentences(t)
                .into_iter()
                .map(|(_, s)| s.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            split("保存する。結果を表示する！本当ですか？はい。"),
            ["保存する。", "結果を表示する！", "本当ですか？", "はい。"]
        );
        assert_eq!(
            split("「保存する。」次へ進む。"),
            ["「保存する。」", "次へ進む。"]
        );
        assert_eq!(
            split("==**保存する。**==次へ。"),
            ["==**保存する。**==", "次へ。"]
        );
        // The ASCII stops still need whitespace or a closing mark after them.
        assert_eq!(
            split("a.b is a path. Next one."),
            ["a.b is a path.", "Next one."]
        );
    }

    #[test]
    fn a_japanese_sentence_ending_is_polite_plain_or_not_judged() {
        let style = |s: &str| ja_ending(s).map(|(style, _)| style == JaStyle::Polite);
        for polite in [
            "設定を変更します。",
            "これは仕様です。",
            "保存しました。",
            "保存できません。",
            "確認しましょう。",
        ] {
            assert_eq!(style(polite), Some(true), "{polite}");
        }
        for plain_style in [
            "保存する。",
            "結果が表示される。",
            "保存した。",
            "保存しない。",
            "画面が速い。",
            "これは仕様だ。",
            "これは仕様である。",
        ] {
            assert_eq!(style(plain_style), Some(false), "{plain_style}");
        }
        for unjudged in [
            "設定の保存",
            "保存できますか。",
            "保存しますか？",
            "保存先は `a.txt`。",
            "「保存」。",
            "ユーザー。",
            "保存すること。",
            "なし。",
            "主催者は予定表を見て → 追加すると → 表示される。",
        ] {
            assert_eq!(style(unjudged), None, "{unjudged}");
        }
        assert_eq!(
            ja_ending("設定を変更します。").map(|(_, e)| e).as_deref(),
            Some("ます")
        );
        assert_eq!(
            ja_ending("結果を表示する。").map(|(_, e)| e).as_deref(),
            Some("する")
        );
    }

    #[test]
    fn the_japanese_lists_match_phrases_outside_code_spans() {
        let rules = |s: &str| -> Vec<(&'static str, String)> { phrase_hits(Shipped::Ja, s) };
        let has = |s: &str, rule: &str| rules(s).iter().any(|(r, _)| *r == rule);
        assert!(has("設定を保存することができる。", "prose.ja-wording"));
        assert!(has("遅くなるかもしれない。", "prose.ja-wording"));
        assert!(has("そうなる、かも。", "prose.ja-wording"));
        assert!(!has("`することができる` と書く。", "prose.ja-wording"));
        assert!(has("したがって一覧は並ぶ。", "prose.connective"));
        assert!(has("実際、一覧は並ぶ。", "prose.connective"));
        assert!(!has("実際の画面を開く。", "prose.connective"));
        assert!(has("名前の変更ではなく削除である。", "prose.contrast"));
        assert!(has("画面は非常に速い。", "prose.degree"));
        assert!(!has("確実に保存する。", "prose.degree"));
        assert!(has("堅牢な設計である。", "prose.ai-vocabulary"));
        assert!(has("保存する必要がある。", "prose.evaluative"));
        assert_eq!(
            decision_history(Shipped::Ja, "会議で決定した。").as_deref(),
            Some("決定した")
        );
    }

    #[test]
    fn japanese_dates_and_none_answers_are_read() {
        let date = |s: &str| find_date(s, false);
        assert_eq!(
            date("2026年12月15日に決定").as_deref(),
            Some("2026年12月15日")
        );
        assert_eq!(date("会議は12月15日です").as_deref(), Some("12月15日"));
        assert_eq!(date("2026年12月の会議").as_deref(), Some("2026年12月"));
        assert_eq!(date("の2026年12月15日").as_deref(), Some("2026年12月15日"));
        for miss in ["12月は寒い", "15日間", "3か月"] {
            assert_eq!(date(miss), None, "{miss}");
        }
        for none in ["なし。", "特になし。", "該当なし", "- なし"] {
            assert!(is_none_answer(none), "{none}");
        }
        assert!(!is_none_answer("なしにする。"));
    }

    #[test]
    fn a_korean_sentence_ending_is_plain_da_or_named() {
        let end = |s: &str, item: bool| ko_ending(s, item);
        assert_eq!(end("서버가 응답한다.", false), None);
        assert_eq!(end("서버가 응답합니다.", false).as_deref(), Some("~니다"));
        assert_eq!(end("다시 확인합시다.", false).as_deref(), Some("~시다"));
        assert_eq!(end("책을 다시 넣어라.", false).as_deref(), Some("~라"));
        assert_eq!(
            end("서류를 함께 살펴보자.", false).as_deref(),
            Some("…살펴보자"),
            "a plain hortative outside a list item is the generic rule's"
        );
        assert_eq!(
            end("고객에게 문자를 보내자.", true),
            None,
            "a plain hortative ~자 is not detected in a list item (참가자, 하자, 주자)"
        );
        for fragment in [
            "알림 받는 사람: 주최자, 참가자.",
            "상품 하자.",
            "선두 주자.",
            "주최자와 참가자.",
            "거절 사유: 하라.",
        ] {
            assert_eq!(end(fragment, true), None, "{fragment}");
        }
        for imperative in [
            "재고를 확인해라.",
            "요청은 로그로 남겨라.",
            "결과를 화면에 보여 줘라.",
            "사용자는 다시 시도하라.",
            "일찍 와라.",
        ] {
            assert_eq!(
                end(imperative, true).as_deref(),
                Some("~라"),
                "{imperative}"
            );
        }
        assert_eq!(end("사서를 부르십시오.", true).as_deref(), Some("~십시오"));
        assert_eq!(
            end("이 규칙은 로그인 화면.", false).as_deref(),
            Some("…화면")
        );
        assert_eq!(
            end("그렇게 해요.", false).as_deref(),
            None,
            "~요 in the colloquial list is prose.colloquial's"
        );
        assert_eq!(end("그렇게 하면 돼요.", false).as_deref(), Some("~요"));
        assert_eq!(end("그렇게 하면 된다는 말이에요.", false).as_deref(), None);
        assert_eq!(end("저장하세요.", false), None);
        assert_eq!(end("이 값은 좋지요.", false).as_deref(), Some("~요"));
        // Exempt: question, none answer, code or quote at the end, Latin end, flow step, aside-only tail.
        for exempt in [
            "무엇이 필요한가?",
            "없음.",
            "값은 `ok`.",
            "버튼은 \"저장\".",
            "이 값은 API.",
            "보고 → 누르면 → 열립니다.",
            "응답한다 (확인합니다).",
        ] {
            assert_eq!(end(exempt, false), None, "{exempt}");
        }
        // A list fragment is exempt, a polite list item is not; an unterminated tail is only judged when polite.
        assert_eq!(end("영수증 화면.", true), None);
        assert_eq!(end("영수증을 보냅니다.", true).as_deref(), Some("~니다"));
        assert_eq!(end("영수증 화면", false), None);
        assert_eq!(end("영수증이 열립니다", false).as_deref(), Some("~니다"));
        // Plain forms that end in 니다 are not polite.
        for plain in [
            "가정: 아니다.",
            "서버는 열쇠를 지니다.",
            "매일 학교에 다닌다.",
            "값이 다니다.",
        ] {
            assert_eq!(end(plain, false), None, "{plain}");
        }
        for polite in [
            "이것은 합니다.",
            "이것은 입니다.",
            "값이 없습니다.",
            "갑니다.",
        ] {
            assert_eq!(end(polite, false).as_deref(), Some("~니다"), "{polite}");
        }
    }

    #[test]
    fn the_scope_of_a_section_follows_its_role_and_key() {
        let line = Line {
            no: 1,
            text: String::new(),
        };
        let section = |key: &str, role| Section {
            key: key.to_string(),
            role,
            marker_line: 1,
            lines: vec![&line],
        };
        let scope = |s: &Section| scope_of(s).map(|s| (s.structure, s.history));
        assert_eq!(
            scope(&section("detail", Role::Normative)),
            Some((true, true))
        );
        assert_eq!(
            scope(&section("intent", Role::Context)),
            Some((false, true))
        );
        assert_eq!(
            scope(&section("questions", Role::Question)),
            Some((false, false))
        );
        assert_eq!(scope(&section("out-of-scope", Role::Context)), None);
        assert_eq!(scope(&section("category", Role::Context)), None);
    }
}
