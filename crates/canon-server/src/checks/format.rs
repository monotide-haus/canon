//! Formatting GitHub check runs from `canon gate check` output.
//!
//! Only safe identifiers (verdicts, change/scenario/trigger/rule names, counts, and server page
//! links) leave the server; record prose and violation messages never do.

use std::collections::BTreeSet;

use canon_model::{ChangeId, ScenarioId};
use serde_json::{Map, Value, json};

use crate::run::Repository;

/// The name of the check run.
pub const NAME: &str = "canon";
/// How many names a list in the summary holds.
pub(crate) const NAMES: usize = 50;
/// The longest summary; GitHub takes 65535 characters.
const SUMMARY: usize = 60_000;
/// What the subject of a violation begins with when a workflow trigger has no open change to ask; its id follows.
const TRIGGER: &str = "workflow trigger:";
/// What the subject of a violation begins with when a workflow step is incomplete; `<change>:<workflow>:<step>` follows.
const WORKFLOW_STEP: &str = "workflow ";

/// The repository and the number of the pull request `url` names.
pub(crate) fn pull_of(url: &str) -> Option<(Repository, u64)> {
    let (_, rest) = url.split_once("://")?;
    let mut parts = rest.split('/').skip(1);
    let repository = format!("{}/{}", parts.next()?, parts.next()?);
    if parts.next()? != "pull" {
        return None;
    }
    let number = parts.next()?.split(['?', '#']).next()?.parse().ok()?;
    Some((Repository::parse(&repository).ok()?, number))
}

/// The input of `gate.check` for the pull request `number` of `repository` at `head`; `range` names its files.
pub(crate) fn question(
    repository: &Repository,
    number: u64,
    head: &str,
    range: Option<String>,
) -> Map<String, Value> {
    let mut input = Map::from_iter([
        (
            "pullRequest".to_string(),
            json!(format!("{repository}#{number}")),
        ),
        ("rev".to_string(), json!(head)),
    ]);
    input.extend(range.map(|range| ("diff".to_string(), json!(range))));
    input
}

/// What the gate says of a pull request, the one that decides over the others last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verdict {
    None,
    Pass,
    Unverifiable,
    Fail,
}

/// The part of the gate's answer GitHub may be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Judged {
    pub(crate) verdict: Verdict,
    pub(crate) changes: BTreeSet<String>,
    /// The scenarios something is held against.
    pub(crate) scenarios: BTreeSet<String>,
    /// The incomplete workflow steps (`<change>: <workflow> / <step>`) something is held against.
    pub(crate) workflows: BTreeSet<String>,
    /// Other safe rule identifiers (`<change>: <rule>` or `<rule>`) for violations outside scenarios and workflows.
    pub(crate) other_rules: BTreeSet<String>,
    pub(crate) problems: usize,
    /// The workflow triggers the pull request raises and has no open change for.
    pub(crate) triggers: BTreeSet<String>,
    /// Of each workflow trigger that not every linked change was asked for, who was and who was not.
    pub(crate) claims: BTreeSet<String>,
    /// The links of this number to another repository, `<change>: <owner>/<name>#<number>`: the repository may have been
    /// renamed, and its old links would then be missing without a word.
    pub(crate) not_counted: BTreeSet<String>,
}

impl Judged {
    /// The answer of `gate.check` for the commit `head`. Whatever does not read as an answer about that commit is
    /// unverifiable, so that no broken answer is ever green.
    pub(crate) fn read(answer: Option<&Value>, head: &str) -> Judged {
        let mut judged = Judged {
            verdict: Verdict::Unverifiable,
            changes: BTreeSet::new(),
            scenarios: BTreeSet::new(),
            workflows: BTreeSet::new(),
            other_rules: BTreeSet::new(),
            problems: 0,
            triggers: BTreeSet::new(),
            claims: BTreeSet::new(),
            not_counted: BTreeSet::new(),
        };
        let Some(data) = answer.and_then(|answer| answer.get("data")) else {
            return judged;
        };
        judged.changes = data["pullRequest"]["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            // nothing but a name gets out
            .filter(|name| ChangeId::parse(*name).is_ok())
            .map(str::to_string)
            .collect();
        judged.not_counted = data["pullRequest"]["notCounted"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|link| {
                let change = ChangeId::parse(link["change"].as_str()?).ok()?;
                let (elsewhere, number) = pull_of(link["url"].as_str()?)?;
                Some(format!("{}: {elsewhere}#{number}", change.as_str()))
            })
            .collect();
        let violations = data["violations"].as_array().map_or(&[][..], Vec::as_slice);
        judged.problems = violations.len();
        judged.scenarios = violations
            .iter()
            .filter_map(|violation| violation["subject"].as_str())
            .filter(|subject| ScenarioId::parse(*subject).is_ok())
            .map(str::to_string)
            .collect();
        judged.workflows = violations
            .iter()
            .filter_map(|violation| violation["subject"].as_str())
            .filter_map(parse_workflow_step)
            .collect();
        judged.triggers = violations
            .iter()
            .filter_map(|violation| violation["subject"].as_str()?.strip_prefix(TRIGGER))
            .filter(|id| is_trigger_id(id))
            .map(str::to_string)
            .collect();
        judged.other_rules = violations.iter().filter_map(other_rule_item).collect();
        judged.claims = data["triggerClaims"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(claim_line)
            .collect();
        judged.verdict = match data["verdict"].as_str() {
            Some("none") => Verdict::None,
            Some("fail") => Verdict::Fail,
            Some("pass") if data["commit"] == head => Verdict::Pass,
            _ => Verdict::Unverifiable,
        };
        judged
    }
}

fn is_trigger_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Parse a `workflow <change>:<workflow>:<step>` violation subject into a safe identifier-only label.
fn parse_workflow_step(subject: &str) -> Option<String> {
    let rest = subject.strip_prefix(WORKFLOW_STEP)?;
    let mut parts = rest.split(':');
    let change = parts.next()?;
    let workflow = parts.next()?;
    let step = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if ChangeId::parse(change).is_err() {
        return None;
    }
    if workflow.is_empty()
        || !workflow.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.' | b'@')
        })
    {
        return None;
    }
    if step.is_empty()
        || !step
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(format!("{change}: {workflow} / {step}"))
}

/// Safe rule-identifier label for a violation that is not a scenario, workflow trigger, or workflow step.
fn other_rule_item(violation: &Value) -> Option<String> {
    let subject = violation["subject"].as_str();
    if let Some(sub) = subject
        && (ScenarioId::parse(sub).is_ok()
            || sub.strip_prefix(TRIGGER).is_some_and(is_trigger_id)
            || parse_workflow_step(sub).is_some())
    {
        return None;
    }
    let rule = violation["rule"].as_str().filter(|id| is_trigger_id(id))?;
    if let Some(sub) = subject
        && ChangeId::parse(sub).is_ok()
    {
        return Some(format!("{sub}: {rule}"));
    }
    Some(rule.to_string())
}

/// What the summary says of one of the answer's `triggerClaims`, of nothing but names.
pub(crate) fn claim_line(claim: &Value) -> Option<String> {
    let trigger = claim["trigger"].as_str().filter(|id| is_trigger_id(id))?;
    let named = |changes: &Value| {
        let mut names = changes
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| ChangeId::parse(*name).is_ok());
        let listed: Vec<String> = names
            .by_ref()
            .take(NAMES)
            .map(|name| format!("`{name}`"))
            .collect();
        let mut said = listed.join(", ");
        let more = names.count();
        if more > 0 {
            said.push_str(&format!(", and {more} more"));
        }
        (!listed.is_empty()).then_some(said)
    };
    let mut line = format!("`{trigger}`: asked of {}", named(&claim["asked"])?);
    if let Some(not_asked) = named(&claim["notAsked"]) {
        line.push_str(&format!(
            "; not of {not_asked}, whose `touches` names none of the files that raised it"
        ));
    }
    if let Some(before) = named(&claim["answeredBefore"]) {
        line.push_str(&format!(
            "; answer older than the files, so `touches` not counted: {before}"
        ));
    }
    if let Some(undated) = named(&claim["undated"]) {
        line.push_str(&format!(
            "; dates could not be read, so `touches` not counted: {undated}"
        ));
    }
    Some(line)
}

fn count(number: usize, one: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {one}{plural}")
}

/// The check run GitHub is sent for the pull requests `judged` at `head`. Its `external_id` is a digest of the rest, by
/// which a run is known again.
pub(crate) fn check_run(
    url: &str,
    repository: &Repository,
    head: &str,
    judged: &[(u64, &Judged)],
) -> Value {
    let verdict = judged
        .iter()
        .map(|(_, judged)| judged.verdict)
        .max()
        .unwrap_or(Verdict::Unverifiable);
    let changes: BTreeSet<&str> = judged
        .iter()
        .flat_map(|(_, judged)| &judged.changes)
        .map(String::as_str)
        .collect();
    let problems: usize = judged.iter().map(|(_, judged)| judged.problems).sum();
    let triggers: usize = judged.iter().map(|(_, judged)| judged.triggers.len()).sum();
    let (conclusion, title) = match verdict {
        Verdict::Pass => (
            "success",
            format!("Pass: {} judged", count(changes.len(), "change")),
        ),
        Verdict::Fail if triggers > 0 && triggers == problems => (
            "failure",
            format!(
                "Fail: no open change is linked for {}",
                count(triggers, "workflow trigger")
            ),
        ),
        Verdict::Fail => (
            "failure",
            format!(
                "Fail: {} in {}",
                count(problems, "problem"),
                count(changes.len(), "change")
            ),
        ),
        Verdict::Unverifiable => (
            "action_required",
            "Unverifiable: the commit or the records could not be read".to_string(),
        ),
        Verdict::None => (
            "success",
            if judged
                .iter()
                .all(|(_, judged)| judged.not_counted.is_empty())
            {
                "Nothing judged: no change is linked".to_string()
            } else {
                "Nothing judged: the links are of another repository".to_string()
            },
        ),
    };
    let page = format!("{url}/web/{repository}");
    let change_page = |change: &str| format!("{page}/changes/{change}");
    let mut summary = String::new();
    for (number, judged) in judged {
        summary.push_str(&section(*number, judged, &change_page));
    }
    if summary.len() > SUMMARY {
        let end = summary[..summary.floor_char_boundary(SUMMARY)]
            .rfind('\n')
            .unwrap_or_default();
        summary.truncate(end);
    }
    let details = match changes.iter().next() {
        Some(change) if changes.len() == 1 => change_page(change),
        _ => page,
    };
    let mark = ring::digest::digest(
        &ring::digest::SHA256,
        format!("{conclusion}\n{title}\n{details}\n{summary}").as_bytes(),
    );
    let mark: String = mark
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    json!({
        "name": NAME,
        "head_sha": head,
        "status": "completed",
        "conclusion": conclusion,
        "external_id": mark,
        "details_url": details,
        "output": {"title": title, "summary": summary},
    })
}

/// What the summary says of one pull request.
fn section(number: u64, judged: &Judged, page: &dyn Fn(&str) -> String) -> String {
    let mut text = format!("**Pull request #{number}**: ");
    text.push_str(match judged.verdict {
        Verdict::Pass => "nothing is held against the linked changes.\n",
        Verdict::Fail if judged.triggers.is_empty() => {
            "the server's page of each change says what is missing.\n"
        }
        Verdict::Fail => {
            "its files raise the workflow triggers below, and no open change is linked. `canon changes link <change> --url <address of this pull request>` links the one that answers them, and the check runs again.\n"
        }
        Verdict::Unverifiable => {
            "nothing is said of the changes. The server asks again by itself; a record that does not read needs a person.\n"
        }
        Verdict::None => {
            "nothing was judged. `canon changes link <change> <address of this pull request>` links a change, and the check runs again.\n"
        }
    });
    list(&mut text, "Changes", &judged.changes, |change| {
        format!("[`{change}`]({})", page(change))
    });
    list(
        &mut text,
        "Scenarios with a problem",
        &judged.scenarios,
        |scenario| format!("`{scenario}`"),
    );
    list(
        &mut text,
        "Workflow steps with a problem",
        &judged.workflows,
        |step| format!("`{step}`"),
    );
    list(
        &mut text,
        "Other rules with a problem",
        &judged.other_rules,
        |rule| format!("`{rule}`"),
    );
    list(
        &mut text,
        "Workflow triggers no open change answers",
        &judged.triggers,
        |trigger| format!("`{trigger}`"),
    );
    list(
        &mut text,
        "Workflow triggers asked by the `touches` of the briefs",
        &judged.claims,
        str::to_string,
    );
    list(
        &mut text,
        "Links not counted, because they are of another repository (after a rename, link the change again)",
        &judged.not_counted,
        |link| format!("`{link}`"),
    );
    text.push('\n');
    text
}

fn list(text: &mut String, title: &str, names: &BTreeSet<String>, item: impl Fn(&str) -> String) {
    if names.is_empty() {
        return;
    }
    text.push_str(&format!("\n{title}:\n"));
    for name in names.iter().take(NAMES) {
        text.push_str(&format!("- {}\n", item(name)));
    }
    if names.len() > NAMES {
        text.push_str(&format!("- and {} more\n", names.len() - NAMES));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "ce587453ced02b1526dfb4cb910479d431683101";

    fn repository() -> Repository {
        Repository::parse("acme/widget").unwrap()
    }

    fn answer(verdict: &str, commit: &str) -> Value {
        json!({"ok": verdict == "pass", "data": {"verdict": verdict, "commit": commit,
        "pullRequest": {"number": 7, "changes": ["add-cart"], "notCounted": [
            {"change": "old-cart", "url": "https://github.com/acme/former/pull/7"},
            {"change": "old-cart", "url": "https://github.com/private words/x/pull/7"},
        ]},
        "violations": [
            {"class": "stale", "subject": "cart.add.01", "message": "private words", "line": "private words"},
            {"class": "open-blocker", "subject": "private subject", "message": "private words", "line": "x"},
        ]}})
    }

    #[test]
    fn an_answer_that_is_not_about_the_head_is_never_green() {
        let verdict = |answer: Option<&Value>| Judged::read(answer, HEAD).verdict;
        assert_eq!(verdict(Some(&answer("pass", HEAD))), Verdict::Pass);
        let other = "0".repeat(40);
        for broken in [
            answer("pass", &other),
            answer("maybe", HEAD),
            json!({"ok": false}),
        ] {
            assert_eq!(verdict(Some(&broken)), Verdict::Unverifiable, "{broken}");
        }
        assert_eq!(verdict(None), Verdict::Unverifiable);
    }

    #[test]
    fn an_unverifiable_commit_cannot_be_merged_and_an_unlinked_one_can() {
        let conclusion = |verdict: &str| {
            let judged = Judged::read(Some(&answer(verdict, HEAD)), HEAD);
            check_run(
                "https://canon.example",
                &repository(),
                HEAD,
                &[(7, &judged)],
            )["conclusion"]
                .clone()
        };
        assert_eq!(conclusion("unverifiable"), "action_required");
        assert_eq!(conclusion("none"), "success");
    }

    #[test]
    fn server_github_01_a_check_run_holds_names_and_no_text_of_a_record() {
        let judged = Judged::read(Some(&answer("fail", HEAD)), HEAD);
        let run = check_run(
            "https://canon.example",
            &repository(),
            HEAD,
            &[(7, &judged)],
        );
        let text = run.to_string();
        assert!(!text.contains("private"), "{text}");
        assert!(
            text.contains("add-cart")
                && text.contains("cart.add.01")
                && text.contains("`old-cart: acme/former#7`"),
            "{text}"
        );
        assert_eq!(run["output"]["title"], "Fail: 2 problems in 1 change");
        assert_eq!(
            run["details_url"],
            "https://canon.example/web/acme/widget/changes/add-cart"
        );
    }

    #[test]
    fn server_github_02_check_run_lists_workflow_steps_and_rules_without_leaking_text() {
        let answer = json!({"ok": true, "data": {
            "verdict": "fail",
            "commit": HEAD,
            "pullRequest": {"number": 7, "changes": ["add-cart"]},
            "violations": [
                {
                    "rule": "workflow-trigger",
                    "subject": "workflow add-cart:cold-review@1.1.0:cold-review",
                    "message": "private workflow detail"
                },
                {
                    "rule": "brief-approval",
                    "subject": "add-cart",
                    "message": "private brief text"
                },
                {
                    "rule": "workflow-trigger",
                    "subject": "workflow bad change:private words:step",
                    "message": "private bad subject"
                }
            ]
        }});
        let judged = Judged::read(Some(&answer), HEAD);
        let run = check_run(
            "https://canon.example",
            &repository(),
            HEAD,
            &[(7, &judged)],
        );
        let summary = run["output"]["summary"].as_str().unwrap_or("");
        assert!(!summary.contains("private"), "{summary}");
        assert!(
            summary.contains(
                "Workflow steps with a problem:\n- `add-cart: cold-review@1.1.0 / cold-review`"
            ),
            "{summary}"
        );
        assert!(
            summary.contains("Other rules with a problem:\n- `add-cart: brief-approval`"),
            "{summary}"
        );
    }

    #[test]
    fn two_pull_requests_with_one_head_get_the_worse_verdict() {
        let pass = Judged::read(Some(&answer("pass", HEAD)), HEAD);
        let fail = Judged::read(Some(&answer("fail", HEAD)), HEAD);
        let run = check_run(
            "https://canon.example",
            &repository(),
            HEAD,
            &[(7, &fail), (8, &pass)],
        );
        assert_eq!(run["conclusion"], "failure");
    }

    #[test]
    fn a_link_names_a_repository_and_a_pull_request() {
        let widget = Some((repository(), 57));
        for url in [
            "https://github.com/Acme/widget/pull/57",
            "https://github.com/acme/widget/pull/57/files",
            "https://github.com/acme/widget/pull/57#discussion",
        ] {
            assert_eq!(pull_of(url), widget, "{url}");
        }
        assert_eq!(pull_of("https://github.com/acme/widget/issues/57"), None);
    }

    #[test]
    fn gate_claims_09_a_long_list_of_names_says_how_many_it_leaves_out() {
        let names: Vec<String> = (0..NAMES + 2).map(|n| format!("change-{n}")).collect();
        let claim = json!({"trigger": "ui", "asked": ["a"], "notAsked": names, "undated": ["b"]});
        let said = claim_line(&claim).unwrap();
        assert!(said.contains("`change-49`, and 2 more, whose"), "{said}");
        assert!(
            said.ends_with("dates could not be read, so `touches` not counted: `b`"),
            "{said}"
        );
    }
}
