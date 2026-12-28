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
use std::path::Path;

use canon_ingest::contract;
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief_refs::{RefFinding, Refs};
use crate::brief_template::ChangeKind;
use crate::brief_words::{self, Words};
use crate::cli_error::CliError;
use crate::language::{Language, Resolved};

mod code_citations;
mod commands;
mod flow;
mod load;
mod prose;
mod structure;
mod wording;

use code_citations::code_citations;
pub use commands::{
    run_body, run_check, run_next, ApprovalView, BriefBodyReport, BriefCheckReport,
    BriefShowReport, EmptySection, Step,
};
pub use flow::{
    flow_ids, flow_scenarios, flow_tag_value, newest_change_of, FlowChangesIndex, FlowError,
    FlowIndex, FlowScenario, FlowScenarios,
};
pub(crate) use flow::{flow_indexes_over, TaggedScenario};
pub use load::{
    check, check_for, check_text, check_to_read, guard_blockers, parse_sections, ship_violations,
    status_report, BriefSection, Checked, FlowStep, Phase,
};
pub(crate) use load::{check_change_for, resolve_change};
pub use prose::prose_tally;
use prose::{lengths, prose, scope_of, section_tally};
pub(crate) use structure::excerpt;
use structure::{
    apply_waivers, chore_rules, coverage, flow_and_detail, placeholders, sections, structure,
    touches_rules, word_rules, Out, Section,
};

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
