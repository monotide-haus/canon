//! `canon briefs check` and `canon briefs get` (0.19 D2): a read-only
//! checker for a change's PRD brief ([`crate::brief_template`]).
//!
//! # Findings
//! Each finding carries a namespaced rule id, a level, the section key, a
//! line, an excerpt and a hint. Exit `0` without a finding at `error`, `1`
//! with one or with an operational error with a stable string `error.code`.
//!
//! The rules and their defaults are the `brief.*` and `prose.*` rows of
//! [`canon_gate::lint::RULES`]; the policy gives each one a level. A rule of
//! [`FIXED_BRIEF_RULES`] takes none and its finding says `fixed`: the brief is
//! false or does not read, or its writer had no right. An approved brief is
//! judged by what was approved when it was approved, a draft by the policy in
//! force. Below, a blocker is a rule at `error` by default, an advisory one at
//! `warn`. `info` is counted in the text, `hint` is in `--json` only, and a rule
//! at `off` is not asked.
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
//!   inside a contract section (`brief.stray-heading`). No waiver clears either on a draft while its rule blocks.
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
//!   sentence rules read no `Source: <path>` or `Approved:` line; `prose.code-citation` reads the contract, the
//!   header (`#` title and `Source:` line), and `## Materials` (skipping only canon's `Approved:` line), allowing
//!   line-number-free design/research document references and governance IDs in `Source:` and `## Materials`.
//! - **`brief.set-aside` (advisory)**: a line that sets an option aside names no decision, or nothing but the
//!   decision (0.73). A decision is a word that matches `workflows.patterns`; without a pattern the rule is not asked.
//! - **`brief.legacy` (advisory)**: a brief with fewer than two known section
//!   headings (every brief before 0.19) is read as before; no other rule
//!   applies to it.
//! - **Chore briefs (0.19 D5)**: a brief whose frontmatter says `kind: chore`
//!   is judged by the chore rule set: sections intent, category,
//!   invariants, checks, out-of-scope, in that order; a flow, detail or
//!   acceptance section is `brief.chore-section`; a category that is not
//!   one of [`CHORE_CATEGORIES`](crate::brief_template::CHORE_CATEGORIES) is `brief.chore-category`; invariants or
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
//! required. The output lists every waiver, with the level of the rule it
//! waives. Waivers come first and what is left takes its level, so a waiver of a
//! rule at `off` matches nothing. With `match: "<text>"` only the rule's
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
//! No waiver clears `prose.code-citation` or `brief.stray-heading` on a draft while the rule is at `error`.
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
use std::path::Path;

use canon_gate::lint::{At, FIXED_BRIEF_RULES, Level, LintPolicy, Outcome, RULES, RuleId};
use canon_ingest::contract;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief_refs::{RefFinding, Refs};
use crate::brief_template::ChangeKind;
use crate::brief_words::Words;
use crate::cli_error::CliError;
use crate::language::{Language, Resolved};

mod code_citations;
mod commands;
mod flow;
mod load;
mod prose;
mod set_aside;
mod structure;
mod wording;

use code_citations::code_citations;
pub use commands::{
    ApprovalView, BriefBodyReport, BriefCheckReport, BriefShowReport, EmptySection, Step, run_body,
    run_check, run_next,
};
pub use flow::{
    FlowChangesIndex, FlowError, FlowIndex, FlowScenario, FlowScenarios, flow_ids, flow_scenarios,
    flow_tag_value, newest_change_of,
};
pub(crate) use flow::{TaggedScenario, flow_indexes_over};
pub use load::{
    BriefSection, Checked, FlowStep, Phase, check, check_for, check_text, check_to_read,
    parse_sections, ship_violations, status_report,
};
pub(crate) use load::{check_change_for, resolve_change};
pub use prose::prose_tally;
use prose::{lengths, prose, scope_of, section_tally};
pub use set_aside::References;
use set_aside::set_aside_rules;
pub(crate) use structure::excerpt;
use structure::{
    Out, Section, apply_waivers, chore_rules, coverage, fix_rules, flow_and_detail, placeholders,
    sections, structure, touches_rules,
};

/// Exit code for blocker findings (D4: a finding is exit 1).
const EXIT_BLOCKERS: u8 = crate::cli_error::EXIT_FAILED;

/// The rules of [`FIXED_BRIEF_RULES`] that block. The rest of them only tell, and what a delegated approval asks reads them.
const FIXED_BLOCKERS: [&str; 6] = [
    "brief.section-duplicate",
    "brief.flow-duplicate-id",
    "brief.waiver-invalid",
    "brief.frontmatter-invalid",
    OLD_FORMAT_RULE,
    UNATTRIBUTED_RULE,
];

/// The name of every rule a finding or a waiver may carry: the brief rules of the table of the lint rules, and those that
/// take no level.
pub(crate) fn rule_names() -> impl Iterator<Item = &'static str> {
    RULES
        .iter()
        .map(|spec| spec.id.as_str())
        .filter(|name| name.starts_with("brief.") || name.starts_with("prose."))
        .chain(FIXED_BRIEF_RULES)
}

/// The level of `rule` where no policy says one, and whether none can: `None` for a name that is no rule of a brief.
fn default_level(rule: &str) -> Option<(Level, bool)> {
    if FIXED_BRIEF_RULES.contains(&rule) {
        let level = if FIXED_BLOCKERS.contains(&rule) {
            Level::Error
        } else {
            Level::Warn
        };
        return Some((level, true));
    }
    rule_names()
        .any(|name| name == rule)
        .then(|| RuleId::parse(rule))
        .flatten()
        .map(|rule| (rule.spec().default, false))
}

/// What gives the rules of one brief their levels: the policy, and when the brief was written.
#[derive(Debug, Clone, Copy)]
struct Levels<'a> {
    lint: &'a LintPolicy,
    at: At,
}

impl Levels<'_> {
    /// The level of `rule` for this brief, `off` where it is not asked; `None` for a name that is no rule of a brief.
    fn of(self, rule: &str) -> Option<Level> {
        let (level, fixed) = default_level(rule)?;
        if fixed {
            return Some(level);
        }
        match self.lint.judge(RuleId::parse(rule)?, self.at, |_| true) {
            Outcome::Broken(level) => Some(level),
            Outcome::Clear | Outcome::Spared => Some(Level::Off),
        }
    }

    /// `findings` at their levels, less those of a rule that is not asked. A finding made below the default of its rule (a
    /// citation of an approved brief that no longer holds) stays at or below that.
    fn grade(self, mut findings: Vec<Finding>) -> Vec<Finding> {
        findings.retain_mut(|finding| {
            let (Some(level), Some((default, _))) =
                (self.of(&finding.rule), default_level(&finding.rule))
            else {
                return true;
            };
            finding.level = if finding.level < default {
                level.min(finding.level)
            } else {
                level
            };
            finding.level != Level::Off
        });
        findings
    }
}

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

/// The rules of a draft only: an approved or shipped brief skips them, and a draft takes no waiver of one that blocks it.
fn is_draft_rule(rule: &str) -> bool {
    [CODE_CITATION_RULE, STRAY_HEADING_RULE].contains(&rule.trim())
}

/// Whether `finding` is one of the two a code name blocks a draft with: the citation, and a waiver of its rule, which a draft
/// does not take. A standing approving review lets both by at approval (0.62.3).
pub(crate) fn names_code(finding: &Finding) -> bool {
    finding.level.blocks() && finding.rule == CODE_CITATION_RULE
        || (finding.rule == "brief.waiver-invalid"
            && finding.excerpt.starts_with("rule prose.code-citation "))
}

/// One finding.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Finding {
    pub rule: String,
    /// `error` stops the check; `warn` is said, `info` is counted and `hint` is here only.
    pub level: Level,
    /// The rule takes no level: it says that the brief is false or does not read, or that its writer had no right.
    pub fixed: bool,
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

/// One `waive` entry, with the level of the rule it waives and whether it
/// matched a finding.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Waiver {
    pub rule: String,
    pub section: String,
    pub reason: String,
    pub line: usize,
    pub level: Level,
    pub applied: bool,
    /// `match="<text>"`: the waiver clears only the findings whose excerpt or
    /// matched text contains it; `None` clears the rule in the whole section.
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    pub match_text: Option<String>,
}

/// The finding counts `canon status` shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Counts {
    /// The findings at `error`.
    pub blockers: usize,
    /// The findings at `warn`.
    pub advisories: usize,
    /// The findings at `info`, when there are any.
    #[serde(skip_serializing_if = "is_zero")]
    pub info: usize,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
const fn is_zero(count: &usize) -> bool {
    *count == 0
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
        let at = |level| self.findings.iter().filter(|f| f.level == level).count();
        Counts {
            blockers: at(Level::Error),
            advisories: at(Level::Warn),
            info: at(Level::Info),
        }
    }

    /// Whether a finding of one of `rules` blocks.
    fn blocked_by(&self, rules: &[&str]) -> bool {
        self.findings
            .iter()
            .any(|f| f.level.blocks() && rules.contains(&f.rule.as_str()))
    }
}

/// `found` before a policy gives its rule a level.
fn finding_of(found: RefFinding) -> Finding {
    let (default, fixed) = default_level(found.rule).expect("every emitted rule is a rule");
    Finding {
        rule: found.rule.to_string(),
        level: if found.advisory {
            default.min(Level::Warn)
        } else {
            default
        },
        fixed,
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
        references: &References::default(),
        lint: &LintPolicy::default(),
        approved_at: None,
    };
    evaluate_with_approval(text, rules, flows, refs, None, false, &|| false)
}

/// What a repository reads a brief by: its language, the words a delegated approval asks about, what names a decision, the
/// levels of its rules, and when the brief was approved. An approved brief is judged by what was approved then, a draft by
/// the policy in force.
#[derive(Debug, Clone, Copy)]
pub struct RepoRules<'a> {
    pub language: &'a Resolved,
    pub words: &'a Words,
    pub references: &'a References,
    pub lint: &'a LintPolicy,
    pub approved_at: Option<DateTime<Utc>>,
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
        references,
        lint,
        approved_at,
    } = rules;
    let language = &resolved.language;
    let approval = approval_override.unwrap_or_else(|| crate::brief::approval_of(text));
    let approved = approval.covers_text() || (carries && approval.approved());
    let levels = Levels {
        lint,
        at: approved_at.filter(|_| approved).map_or(At::Now, At::Record),
    };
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
        let (mut findings, waivers) = apply_waivers(
            levels.grade(out.findings),
            brief.frontmatter.as_ref(),
            false,
            levels,
        );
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

    let kind = match brief.kind {
        canon_model::files::brief::Kind::Feature => ChangeKind::Feature,
        canon_model::files::brief::Kind::Chore => ChangeKind::Chore,
        canon_model::files::brief::Kind::Fix => ChangeKind::Fix,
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
        ChangeKind::Fix => fix_rules(&mut out, &secs),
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
    if kind == ChangeKind::Feature
        && let Some(refs) = refs
    {
        let checked = refs.check(text, &brief);
        for found in checked.findings {
            out.push_ref(found);
        }
        pins = checked.pins;
        pins_changed = checked.changed;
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
    set_aside_rules(&mut out, text, &secs, language, references);
    let open_questions = secs.iter().find(|s| s.key == "questions").map_or(0, |s| {
        s.body().iter().filter(|l| !is_none_answer(&l.text)).count()
    });
    let empty_sections: Vec<String> = secs
        .iter()
        .filter(|s| s.body().is_empty())
        .map(|s| s.key.clone())
        .collect();

    let graded = levels.grade(out.findings);
    // `shipped` reads the ledger, so it is asked only when the answer matters.
    let touches_draft_rule = graded.iter().any(|f| is_draft_rule(&f.rule))
        || brief
            .frontmatter
            .iter()
            .flat_map(|f| f.waivers.iter())
            .any(|w| w.rule.as_deref().is_some_and(is_draft_rule));
    let draft = touches_draft_rule && !approved && !shipped();
    let (mut findings, waivers) = apply_waivers(graded, brief.frontmatter.as_ref(), draft, levels);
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
/// citation that names no commit included, at the levels of `lint`: what keeps a new approval of an approved brief from being recorded.
pub(crate) fn failing_pins(
    repo: &Path,
    path: &Path,
    text: &str,
    lint: &LintPolicy,
) -> Result<Vec<Finding>, CliError> {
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
    let levels = Levels { lint, at: At::Now };
    let (mut found, _) = apply_waivers(
        levels.grade(found),
        brief.frontmatter.as_ref(),
        false,
        levels,
    );
    found.retain(|finding| finding.level.blocks());
    Ok(found)
}

/// Whether `text` is a chore brief ([`canon_ingest::brief::is_chore`]).
pub fn is_chore(text: &str) -> bool {
    canon_ingest::brief::is_chore(text)
}

/// Whether `text` is a fix brief ([`canon_ingest::brief::is_fix`]).
pub fn is_fix(text: &str) -> bool {
    canon_ingest::brief::is_fix(text)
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
