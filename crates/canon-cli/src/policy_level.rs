//! Starter policy levels (0.16 D3, issue #23): the three `lint` sections
//! `canon init --policy light|standard|strict` writes, and how
//! `canon status` names the level a `.canon/policy.yaml` is at.
//!
//! - `light`: `evidence-missing` and `evidence-divergent` for every scenario.
//! - `standard`: light plus `case-missing` with `cases: [failure]`.
//! - `strict` (the default): standard plus `review-missing`, `open-blocker` and `blocker-unverified`.
//!
//! Every level also caps the review rounds of a change (`review-rounds`).
//!
//! The starter writes the level as its first line,
//! `# canon policy level: <level>`. [`detect`] reads that line when the
//! leading comment block carries one naming a known level; otherwise it
//! infers the level from the rules about the spec corpus, and rules that
//! match no level exactly (a narrower `scope`, another option, `ci-run`, …)
//! are `custom`.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::lint::{At, Level, LintPolicy, RULES, RuleId, Setting};
use canon_gate::{PolicyDiagnostic, PolicyResolution};
use canon_model::paths;

/// A starter policy level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum PolicyLevel {
    /// Evidence on every scenario.
    Light,
    /// Light, plus a `@case:failure` scenario per feature surface.
    Standard,
    /// Standard, plus independent review.
    Strict,
}

impl PolicyLevel {
    pub const ALL: [PolicyLevel; 3] = [
        PolicyLevel::Light,
        PolicyLevel::Standard,
        PolicyLevel::Strict,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PolicyLevel::Light => "light",
            PolicyLevel::Standard => "standard",
            PolicyLevel::Strict => "strict",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == name)
    }
}

/// The level line's prefix, up to the level name.
const LEVEL_LINE_PREFIX: &str = "# canon policy level: ";

const HEADER: &str = "\
# .canon/policy.yaml -- scaffolded by `canon init`.
#
# This file is what `canon gate check` grades the work against. A human
# should review and approve it, and every later change to it, with
# `canon policy approve --approver <who>`: the agent doing the work should not
# write the rules it is graded by.
#
";

// The comments of the `lint` section, which `canon migrate` writes too.
pub(crate) const LEVELS_DOC: &str = "\
# A rule under `lint` has a level: off, hint, info, warn or error. Only error
# blocks. A rule that is turned on judges the records written after its
# approval. `canon policy get` lists every rule with its level and options.
";

pub(crate) const EVIDENCE_DOC: &str =
    "    # Every scenario needs evidence (`canon evidence add`), and none that
    # contradicts another. `scope: [building, verifying]` instead of `all` asks
    # it only of scenarios whose subject is in one of those statuses.
";
const EVIDENCE_KEY: &str = "    evidence-missing: { level: error, options: { scope: all } }
    evidence-divergent: { level: error, options: { scope: all } }
";

pub(crate) const ROUNDS_DOC: &str =
    "    # A change records at most this many review rounds in each stage (plan,
    # code). A later round needs an escalation to the human
    # (`--escalation <ref>` on `canon reviews brief` and `canon findings create`).
";
const ROUNDS_KEY: &str = "    review-rounds: { level: error, options: { max_rounds: 3 } }\n";

pub(crate) const CASES_DOC: &str =
    "    # Every feature surface (`<area>.<surface>`) needs at least one
    # `@case:failure` scenario, so no feature is specified by its golden
    # path alone.
";
const CASES_KEY: &str = "    case-missing: { level: error, options: { cases: [failure] } }\n";

pub(crate) const REVIEW_DOC: &str =
    "    # Every scenario of a subject in `verifying` or `shipped` needs a
    # review (`canon reviews scenario`) by an actor other than its evidence
    # author. An open blocker finding on an adopted change blocks, and so does
    # one closed as fixed until new evidence and a review saw the fix.
";
const REVIEW_KEY: &str =
    "    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n";

const RAISE: &str = "    # To raise the level, uncomment what the next level adds below and
    # change the level line at the top of this file; a human approves the
    # edit with `canon policy approve --approver <who>`.
";

/// The `delegation:` example every starter policy ends with, commented out (0.46): canon writes no entry, the owner does, and approves the policy.
pub const DELEGATION_DOC: &str = "\n# To let an agent role approve briefs while you are away, uncomment this and run `canon policy approve --approver <who>`:\n# delegation:\n#   - approver: <your name>          # who delegates; written into the delegated `Approved:` line\n#     to: orchestrator               # one canon role\n#     acts: [brief-approve]          # the one act of this release\n#     requires: clean-plan-review    # the latest plan review of the brief is an approve with no open blocker;\n#                                    # `approver-reading`: the role reads the brief itself and gives its words, with no plan review\n#     # Optional (0.53), all of them must hold for a brief; a brief outside them goes to a human:\n#     untouched: [deletion, contact, hands, money]  # the brief's frontmatter `touches` holds none of these (a brief with no `touches` is outside)\n#     kinds: [feature, chore]        # the brief's kind\n#     when: {cel: '\"my-subject\" in record.subject_ids'}  # over the brief's Change record: only record.change_id and record.subject_ids\n";

/// Comment every line of `text` out (`# ` after the indent).
fn commented(text: &str) -> String {
    text.lines()
        .map(|line| format!("    # {}\n", line.trim_start()))
        .collect()
}

/// The starter `.canon/policy.yaml` for `level`. Every level parses with
/// zero diagnostics through `canon_gate::PolicyResolution::resolve`, and
/// [`detect`] infers `level` from its rules alone.
pub fn starter_policy(level: PolicyLevel) -> String {
    let mut out = format!(
        "{LEVEL_LINE_PREFIX}{}\n{HEADER}{LEVELS_DOC}lint:\n  rules:\n\
         {EVIDENCE_DOC}{EVIDENCE_KEY}{ROUNDS_DOC}{ROUNDS_KEY}",
        level.as_str()
    );
    match level {
        PolicyLevel::Light => {
            out.push_str(RAISE);
            out.push_str("    #\n    # standard:\n");
            out.push_str(CASES_DOC);
            out.push_str(&commented(CASES_KEY));
            out.push_str("    #\n    # strict, on top of standard:\n");
            out.push_str(REVIEW_DOC);
            out.push_str(&commented(REVIEW_KEY));
        }
        PolicyLevel::Standard => {
            out.push_str(CASES_DOC);
            out.push_str(CASES_KEY);
            out.push_str(RAISE);
            out.push_str("    #\n    # strict:\n");
            out.push_str(REVIEW_DOC);
            out.push_str(&commented(REVIEW_KEY));
        }
        PolicyLevel::Strict => {
            out.push_str(CASES_DOC);
            out.push_str(CASES_KEY);
            out.push_str(REVIEW_DOC);
            out.push_str(REVIEW_KEY);
        }
    }
    out.push_str(DELEGATION_DOC);
    out
}

/// The level a `# canon policy level: <level>` line in `text`'s leading
/// comment block names, when it names a known one.
fn level_from_comment(text: &str) -> Option<PolicyLevel> {
    text.lines()
        .map(str::trim)
        .take_while(|line| line.is_empty() || line.starts_with('#'))
        .find_map(|line| line.strip_prefix(LEVEL_LINE_PREFIX))
        .and_then(|name| PolicyLevel::parse(name.trim()))
}

/// What `rule` is in the starter policy of `level`.
fn asked_at(level: PolicyLevel, rule: RuleId) -> (Level, BTreeMap<String, serde_json::Value>) {
    let default = Setting::default_of(rule);
    let mut options = default.options.to_json();
    let level = match rule {
        RuleId::EVIDENCE_MISSING | RuleId::EVIDENCE_DIVERGENT => {
            options.insert("scope".to_string(), "all".into());
            Level::Error
        }
        RuleId::CASE_MISSING if level != PolicyLevel::Light => {
            options.insert("cases".to_string(), vec!["failure"].into());
            Level::Error
        }
        RuleId::REVIEW_MISSING | RuleId::OPEN_BLOCKER | RuleId::BLOCKER_UNVERIFIED
            if level == PolicyLevel::Strict =>
        {
            Level::Error
        }
        _ => default.level,
    };
    (level, options)
}

/// The level the rules about the spec corpus match exactly, if any. The other rules (the review round cap, how old evidence
/// may be) do not make a level.
fn level_from_rules(lint: &LintPolicy) -> Option<PolicyLevel> {
    if !lint.settings_at(At::Now).exclude_lanes().is_empty() {
        return None;
    }
    PolicyLevel::ALL.into_iter().find(|level| {
        RULES
            .iter()
            .filter(|spec| spec.judges_corpus || spec.id == RuleId::EVIDENCE_STEPS)
            .all(|spec| {
                let now = lint.now(spec.id);
                asked_at(*level, spec.id) == (now.level, now.options.to_json())
            })
    })
}

/// The level `canon status` reports for `repo`'s policy: `None` when
/// `.canon/policy.yaml` is absent; otherwise the level line's level, else
/// the level the rules match, else `custom`.
pub fn detect(repo: &Path, policy: &PolicyResolution) -> Option<&'static str> {
    if policy
        .diagnostics
        .iter()
        .any(|d| matches!(d, PolicyDiagnostic::Missing { .. }))
    {
        return None;
    }
    let text = canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE)).unwrap_or_default();
    let level = level_from_comment(&text).or_else(|| level_from_rules(&policy.lint));
    Some(level.map_or("custom", PolicyLevel::as_str))
}

/// What `canon status` adds after a level to say how to raise it.
pub fn raise_hint(level: &str) -> Option<&'static str> {
    match level {
        "light" => Some(
            "raise it by adding `case-missing: { level: error, options: { cases: [failure] } }` (standard) and `review-missing`, `open-blocker` and `blocker-unverified` at `error` (strict) under `lint.rules` in .canon/policy.yaml and changing its level line; a human approves the edit with `canon policy approve --approver <who>`",
        ),
        "standard" => Some(
            "raise it by adding `review-missing`, `open-blocker` and `blocker-unverified` at `error` (strict) under `lint.rules` in .canon/policy.yaml and changing its level line; a human approves the edit with `canon policy approve --approver <who>`",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(text: &str) -> (tempfile::TempDir, PolicyResolution) {
        let dir = tempfile::tempdir().unwrap();
        canon_gate::selftest::write_policy_always_in_force(dir.path(), text);
        let policy = PolicyResolution::resolve(dir.path(), &canon_policy::SchemaRegistry::load());
        (dir, policy)
    }

    #[test]
    fn every_starter_level_loads_clean_and_is_inferred_from_its_rules_alone() {
        for level in PolicyLevel::ALL {
            let text = starter_policy(level);
            assert!(
                text.starts_with(&format!("# canon policy level: {}\n", level.as_str())),
                "{text}"
            );
            let (dir, policy) = resolve(&text);
            assert!(
                policy.diagnostics.is_empty(),
                "{level:?}: {:?}",
                policy.diagnostics
            );
            assert_eq!(level_from_rules(&policy.lint), Some(level), "{text}");
            let cap = policy.lint.now(RuleId::REVIEW_ROUNDS);
            assert_eq!(cap.level, Level::Error, "{level:?}");
            assert_eq!(cap.options.to_json()["max_rounds"], 3, "{level:?}");
            assert_eq!(detect(dir.path(), &policy), Some(level.as_str()));
        }
    }

    #[test]
    fn the_level_line_wins_and_an_unknown_level_line_falls_back_to_the_rules() {
        let body =
            starter_policy(PolicyLevel::Strict).replacen("# canon policy level: strict\n", "", 1);
        let (dir, policy) = resolve(&format!("# canon policy level: light\n{body}"));
        assert_eq!(detect(dir.path(), &policy), Some("light"));
        let (dir, policy) = resolve(&format!("# canon policy level: extreme\n{body}"));
        assert_eq!(detect(dir.path(), &policy), Some("strict"));
        let (dir, policy) = resolve(&body);
        assert_eq!(detect(dir.path(), &policy), Some("strict"));
    }

    #[test]
    fn a_policy_matching_no_level_is_custom_and_an_absent_one_has_no_level() {
        let every = "evidence-missing: { level: error, options: { scope: all } }, evidence-divergent: { level: error, options: { scope: all } }";
        for rules in [
            "evidence-missing: { level: error, options: { scope: [building] } }, evidence-divergent: { level: error, options: { scope: [building] } }",
            &format!(
                "{every}, case-missing: {{ level: error, options: {{ cases: [failure] }} }}, open-blocker: error, blocker-unverified: error, review-missing: {{ level: error, options: {{ distinct_actor: false }} }}"
            ),
            &format!("{every}, audit-missing: {{ level: error, options: {{ rate: 0.5 }} }}"),
            &format!("{every}, ci-run: error"),
            &format!("{every}, case-missing: {{ level: warn, options: {{ cases: [failure] }} }}"),
            "evidence-stale: { level: error, options: { max_commits_behind: 3 } }",
        ] {
            let (dir, policy) = resolve(&format!("lint: {{ rules: {{ {rules} }} }}\n"));
            assert!(
                policy.diagnostics.is_empty(),
                "{rules}: {:?}",
                policy.diagnostics
            );
            assert_eq!(detect(dir.path(), &policy), Some("custom"), "{rules}");
        }
        let dir = tempfile::tempdir().unwrap();
        let policy = PolicyResolution::resolve(dir.path(), &canon_policy::SchemaRegistry::load());
        assert_eq!(detect(dir.path(), &policy), None);
    }
}
