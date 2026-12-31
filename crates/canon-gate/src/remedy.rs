//! What a refusal of the review gate tells its reader to run: the commands
//! that record evidence again, and the words by which a caller knows which
//! step a refusal names. [`crate::review_gate`] judges what is owed; this
//! module only words it and reads the words back.

use std::collections::BTreeSet;

use crate::context::GateContext;
use crate::failure_class::Violation;

/// The report files `scenario` of spec root `project` bound to its latest
/// evidence, as `<format>:<path>` words (`junit:reports/a.xml`), sorted, each
/// once. Empty when that evidence bound no report.
fn latest_report_words(ctx: &GateContext, project: &str, scenario: &str) -> BTreeSet<String> {
    let evidence: Vec<&canon_model::EvidenceRecord> = ctx
        .evidence_index()
        .by_scenario
        .get(scenario)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.evidence[i])
        .filter(|e| e.project_id.as_ref().is_none_or(|p| p.as_str() == project))
        .collect();
    let Some(latest) = crate::freshness::latest_evidence(&evidence) else {
        return BTreeSet::new();
    };
    latest
        .attachments
        .iter()
        .filter_map(|a| {
            let format = serde_json::to_value(a.format?).ok()?;
            Some(format!("{}:{}", format.as_str()?, a.path))
        })
        .collect()
}

/// The ONE batch command that records the suite again (0.28 D11): `canon
/// evidence add-all` with a `--report` for every report file bound
/// to the latest evidence of `scenarios` (`(project_id, scenario_id)` pairs),
/// as the roles a re-verification runs under. Never a per-scenario loop.
/// `--project` is added only when the repo has several spec roots
/// (`multi_root`), where it is required, and then once per root that has
/// evidenced scenarios: one command each, in root order. A root whose
/// evidence bound no report has no command (the caller says to pass its
/// `--report`s).
pub fn batch_commands(
    ctx: &GateContext,
    scenarios: &[(&str, &str)],
    multi_root: bool,
) -> Vec<String> {
    let mut roots: Vec<(&str, BTreeSet<String>)> = Vec::new();
    for (project, scenario) in scenarios {
        let words = latest_report_words(ctx, project, scenario);
        match roots.iter_mut().find(|(p, _)| p == project) {
            Some((_, all)) => all.extend(words),
            None => roots.push((project, words)),
        }
    }
    roots
        .into_iter()
        .filter(|(_, reports)| !reports.is_empty())
        .map(|(project, reports)| {
            let mut command = String::from("canon evidence add-all");
            if multi_root {
                command.push_str(&format!(" --project {project}"));
            }
            for word in reports {
                command.push_str(&format!(" --report {}", crate::audit::shell_quote(&word)));
            }
            command.push_str(" --role implementer");
            command
        })
        .collect()
}

/// What a re-verification refusal says, ending in the command that
/// clears it ([`batch_commands`]). `scenarios` are `(project_id, scenario_id)` pairs.
pub fn reverify_remedy(ctx: &GateContext, scenarios: &[(&str, &str)], multi_root: bool) -> String {
    let commands = batch_commands(ctx, scenarios, multi_root);
    let how = match commands.as_slice() {
        [] => "record the evidence again with `canon evidence add-all` and one --report for each test report of the suite (junit:, cucumber: or swift-testing: followed by its path; add --project when the repo has several spec roots)".to_string(),
        [one] => format!("record the evidence again with `{one}`"),
        many => format!("record the evidence again, once per spec root: {}", many.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join("; ")),
    };
    format!(
        "{how}; a scenario review stays current when the verdict and the checks are the same, and a changed verdict or check stales it"
    )
}

/// The re-verification remedy of a finding that names its scenarios: the
/// per-scenario `canon evidence add` (it takes one `--scenario`, and
/// no filter on a batch), once for each scenario, grouped by spec root so
/// each command carries its own `--project`. Not the whole-suite batch.
pub fn scoped_reverify_remedy(scenarios: &[(&str, &str)]) -> String {
    let mut roots: Vec<(&str, Vec<&str>)> = Vec::new();
    for (project, id) in scenarios {
        match roots.iter_mut().find(|(p, _)| p == project) {
            Some((_, ids)) => ids.push(id),
            None => roots.push((project, vec![id])),
        }
    }
    if roots.is_empty() {
        roots.push(("<root>", vec!["<scenario-id>"]));
    }
    let commands = roots
        .iter()
        .map(|(project, ids)| {
            let ids = ids.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
            format!("`canon evidence add --project {project} --scenario <id> --report <junit|cucumber|swift-testing>:<path> --role implementer` for each of {ids}")
        })
        .collect::<Vec<_>>()
        .join("; and ");
    format!(
        "record the evidence again for {SCOPED_MARK} with {commands}; the rest of the suite needs nothing; a scenario review stays current when the verdict and the checks are the same, and a changed verdict or check stales it"
    )
}

/// `<first three>, … N more`: the scenarios a re-verification names.
pub fn reverify_scenarios(scenarios: &[(&str, &str)]) -> String {
    let shown = scenarios
        .iter()
        .take(3)
        .map(|(_, id)| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(", ");
    match scenarios.len().saturating_sub(3) {
        0 => shown,
        more => format!("{shown}, … {more} more"),
    }
}

/// How many spec roots the indexed scenarios come from: the gate does not read
/// `canon.yaml`, so this stands in for "the repo has several spec roots".
pub(crate) fn distinct_projects(ctx: &GateContext) -> usize {
    ctx.scenarios
        .iter()
        .map(|s| s.project_id.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// Whether `violation` is a re-verification refusal ([`reverify_remedy`]),
/// so a caller can add the batch command as the refusal's hint.
pub fn is_reverify(violation: &Violation) -> bool {
    violation.detail.contains(REVERIFY_MARK)
}

/// Whether `violation` is a re-verification refusal that names only the
/// scenarios its finding is about ([`scoped_reverify_remedy`]).
pub fn is_scoped_reverify(violation: &Violation) -> bool {
    violation.detail.contains(SCOPED_MARK)
}

const SCOPED_MARK: &str = "the scenarios the finding names";

pub(crate) const REVERIFY_MARK: &str = "no evidence recorded after";

/// The brief review step a refusal names ([`crate::review_gate::BriefStep::text`]) when its
/// finding waits for a brief review; `None` for any other violation.
pub fn brief_review_step(violation: &Violation) -> Option<&str> {
    violation
        .detail
        .split_once(BRIEF_REVIEW_MARK)
        .map(|(_, step)| step)
}

pub(crate) const BRIEF_REVIEW_MARK: &str = "is closed `fixed` and waits for a brief review: ";

/// The look a refusal names ([`crate::review_gate::Look::text`]) when its blocker waits for one,
/// alone or beside new evidence; `None` for any other violation.
pub fn look_step(violation: &Violation) -> Option<&str> {
    violation.detail.split_once(LOOK_MARK).map(|(_, step)| step)
}

pub(crate) const LOOK_MARK: &str = "waits for one look at its fix: ";
