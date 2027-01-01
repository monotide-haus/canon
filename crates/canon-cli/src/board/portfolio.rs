//! Multi-repository portfolio aggregation for `canon board --repos <REPO,...>`.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use chrono::{SecondsFormat, Utc};
use serde_json::{Map, Value, json};

use crate::board::types::{
    PortfolioArray, PortfolioBoardReport, PortfolioError, PortfolioHotSheet, PortfolioObject,
    PortfolioRepo, PortfolioSummary,
};
use crate::cli::top::BoardArgs;
use crate::cli_error::CliError;
use crate::works::report::DailyWorkCount;

/// Incremental aggregator that builds a deterministic [`PortfolioBoardReport`].
#[derive(Debug)]
pub(crate) struct PortfolioBuilder {
    since: Option<String>,
    omitted_repos: usize,
    repos: Vec<PortfolioRepo>,
    errors: Vec<PortfolioError>,
    summary: PortfolioSummary,
    waiting_on_operator: Vec<PortfolioObject>,
    hot_sheet: PortfolioHotSheet,
    daily: BTreeMap<String, (usize, usize)>,
    workflow_skips: Vec<PortfolioObject>,
}

impl PortfolioBuilder {
    pub(crate) fn new(since: Option<String>, omitted_repos: usize) -> PortfolioBuilder {
        PortfolioBuilder {
            since,
            omitted_repos,
            repos: Vec::new(),
            errors: Vec::new(),
            summary: PortfolioSummary::default(),
            waiting_on_operator: Vec::new(),
            hot_sheet: PortfolioHotSheet::default(),
            daily: BTreeMap::new(),
            workflow_skips: Vec::new(),
        }
    }

    /// Count one requested repository that could not be read due to access denial or absence.
    pub(crate) fn push_omitted(&mut self) {
        self.omitted_repos += 1;
    }

    /// Fold one repository's `board` `data` object into the portfolio.
    pub(crate) fn push_repo(&mut self, repo: &str, data: &Value) {
        let health = data
            .get("health")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let summary_val = data
            .get("summary")
            .filter(|v| v.is_object())
            .map_or_else(|| json!({}), Clone::clone);
        let milestones_val = data
            .get("milestones")
            .filter(|v| v.is_array())
            .map_or_else(|| json!([]), Clone::clone);
        let blockers_val = data
            .get("blockers")
            .filter(|v| v.is_array())
            .map_or_else(|| json!([]), Clone::clone);
        let delta = optional_object(data, "delta");
        let burnup = optional_object(data, "burnup");
        let calibration = optional_object(data, "calibration");
        let hot_sheet = optional_object(data, "hotSheet");
        let daily = optional_array(data, "daily");
        let workflow_skips = optional_array(data, "workflowSkips");

        if let Some(entries) = daily.as_ref().and_then(|v| v.0.as_array()) {
            for entry in entries {
                if let Some(date) = entry.get("date").and_then(Value::as_str) {
                    let opened = count_of(entry, "opened");
                    let closed = count_of(entry, "closed");
                    let bucket = self.daily.entry(date.to_string()).or_insert((0, 0));
                    bucket.0 += opened;
                    bucket.1 += closed;
                }
            }
        }
        if let Some(skips) = workflow_skips.as_ref().and_then(|v| v.0.as_array()) {
            for skip in skips {
                self.workflow_skips
                    .push(PortfolioObject(with_repo(repo, skip)));
            }
        }

        self.summary.repos_total += 1;
        if health == "ok" {
            self.summary.repos_healthy += 1;
        }
        self.summary.works_open += count_of(&summary_val, "worksOpen");
        self.summary.works_blocked += count_of(&summary_val, "worksBlocked");
        self.summary.milestones_total += count_of(&summary_val, "milestonesTotal");
        self.summary.milestones_done += count_of(&summary_val, "milestonesDone");
        self.summary.milestones_unknown += milestones_unknown_count(&summary_val, &milestones_val);
        self.summary.milestones_late += count_of(&summary_val, "milestonesLate");
        self.summary.milestones_at_risk += milestones_at_risk_count(&summary_val, &milestones_val);
        self.summary.milestones_on_time += count_of(&summary_val, "milestonesOnTime");
        self.summary.milestones_on_time_judged += count_of(&summary_val, "milestonesOnTimeJudged");
        self.summary.milestones_missing_target += count_of(&summary_val, "milestonesMissingTarget");
        self.summary.milestones_retroactive_target +=
            count_of(&summary_val, "milestonesRetroactiveTarget");

        let repo_waiting = extract_waiting(repo, data);
        merge_hot_sheet(repo, data, &repo_waiting, &mut self.hot_sheet);
        self.waiting_on_operator
            .extend(repo_waiting.into_iter().map(PortfolioObject));

        self.repos.push(PortfolioRepo {
            repo: repo.to_string(),
            health,
            summary: PortfolioObject(summary_val),
            milestones: PortfolioArray(milestones_val),
            blockers: PortfolioArray(blockers_val),
            delta,
            burnup,
            calibration,
            hot_sheet,
            daily,
            workflow_skips,
        });
    }

    /// Record a failed child `board` call for a repository.
    pub(crate) fn push_error(&mut self, repo: &str, error: String) {
        self.summary.repos_total += 1;
        self.errors.push(PortfolioError {
            repo: repo.to_string(),
            error,
        });
    }

    /// Finalize the portfolio snapshot stamped at `now`.
    pub(crate) fn finish(mut self) -> PortfolioBoardReport {
        self.summary.waiting_on_operator = self.waiting_on_operator.len();
        self.workflow_skips.sort_by(|a, b| {
            let at_a = a.0.get("at").and_then(Value::as_str).unwrap_or_default();
            let at_b = b.0.get("at").and_then(Value::as_str).unwrap_or_default();
            let repo_a = a.0.get("repo").and_then(Value::as_str).unwrap_or_default();
            let repo_b = b.0.get("repo").and_then(Value::as_str).unwrap_or_default();
            let step_a = a.0.get("step").and_then(Value::as_str).unwrap_or_default();
            let step_b = b.0.get("step").and_then(Value::as_str).unwrap_or_default();
            at_b.cmp(at_a)
                .then_with(|| repo_a.cmp(repo_b))
                .then_with(|| step_a.cmp(step_b))
        });
        let daily = self
            .daily
            .into_iter()
            .map(|(date, (opened, closed))| DailyWorkCount {
                date,
                opened,
                closed,
            })
            .collect();
        PortfolioBoardReport {
            as_of: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            since: self.since,
            repos: self.repos,
            errors: self.errors,
            omitted_repos: self.omitted_repos,
            summary: self.summary,
            waiting_on_operator: self.waiting_on_operator,
            hot_sheet: self.hot_sheet,
            daily,
            workflow_skips: self.workflow_skips,
        }
    }
}

/// Assemble a portfolio board across local repository paths given via `--repos`.
pub(crate) fn build_local(args: &BoardArgs) -> Result<PortfolioBoardReport, CliError> {
    if let Some(chosen) = crate::fields::choose_output(
        "board",
        Some("PortfolioBoardReport"),
        crate::cli::fields_text(&args.fields).as_deref(),
        None,
    )? {
        chosen.activate();
    }
    crate::directives::check_numbers("/directives", &args.directives)?;
    if let Some(raw) = args.since.as_deref() {
        super::delta::parse_since(raw)
            .map_err(|msg| crate::cli_error::refused("INPUT_INVALID", msg).field("/since"))?;
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for raw in &args.repos {
        for part in raw.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let repo_path = PathBuf::from(trimmed);
            let key = std::fs::canonicalize(&repo_path).unwrap_or_else(|_| repo_path.clone());
            if seen.insert(key) {
                entries.push((trimmed.to_string(), repo_path));
            }
        }
    }
    if entries.is_empty() {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "at least one repository is required with --repos",
        )
        .field("/repos"));
    }

    let mut builder = PortfolioBuilder::new(args.since.clone(), 0);
    for (trimmed, repo_path) in entries {
        match super::build_for_repo(&repo_path, &args.directives, args.since.as_deref()) {
            Ok(report) => {
                let label = if report.repository.is_empty() {
                    trimmed
                } else {
                    report.repository.clone()
                };
                let value = serde_json::to_value(&report).map_err(|e| {
                    crate::cli_error::failed("INTERNAL", format!("cannot serialize board: {e}"))
                })?;
                builder.push_repo(&label, &value);
            }
            Err(err) => {
                builder.push_error(&trimmed, err.message().to_string());
            }
        }
    }
    Ok(builder.finish())
}

/// Concise human-readable output for `canon board --repos`.
pub(crate) fn print_portfolio_human(report: &PortfolioBoardReport) {
    let s = &report.summary;
    println!(
        "portfolio board ({}/{} healthy)  as of {}",
        s.repos_healthy, s.repos_total, report.as_of
    );
    println!(
        "  works: {} open ({} blocked)  waiting on operator: {}",
        s.works_open, s.works_blocked, s.waiting_on_operator
    );
    println!(
        "  milestones: {} done, {} at risk, {} late, {} unknown / {} total",
        s.milestones_done,
        s.milestones_at_risk,
        s.milestones_late,
        s.milestones_unknown,
        s.milestones_total
    );
    if report.omitted_repos > 0 {
        println!("  omitted repos: {}", report.omitted_repos);
    }
    if !report.repos.is_empty() {
        println!("  repos:");
        for entry in &report.repos {
            let open = count_of(&entry.summary.0, "worksOpen");
            let blocked = count_of(&entry.summary.0, "worksBlocked");
            let ms_done = count_of(&entry.summary.0, "milestonesDone");
            let ms_total = count_of(&entry.summary.0, "milestonesTotal");
            let ms_unknown = milestones_unknown_count(&entry.summary.0, &entry.milestones.0);
            println!(
                "    - {} [{}]  works={} open ({} blocked)  milestones={}/{} done ({} unknown)",
                entry.repo, entry.health, open, blocked, ms_done, ms_total, ms_unknown
            );
        }
    }
    if !report.errors.is_empty() {
        println!("  errors ({}):", report.errors.len());
        for err in &report.errors {
            println!("    - {}: {}", err.repo, err.error);
        }
    }
}

fn count_of(value: &Value, key: &str) -> usize {
    value
        .get(key)
        .and_then(Value::as_u64)
        .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
}

fn optional_object(value: &Value, key: &str) -> Option<PortfolioObject> {
    value
        .get(key)
        .filter(|entry| entry.is_object())
        .cloned()
        .map(PortfolioObject)
}

fn optional_array(value: &Value, key: &str) -> Option<PortfolioArray> {
    value
        .get(key)
        .filter(|entry| entry.is_array())
        .cloned()
        .map(PortfolioArray)
}

fn is_at_risk_label(label: &str) -> bool {
    matches!(
        label.to_ascii_lowercase().as_str(),
        "at_risk"
            | "at-risk"
            | "off_track"
            | "off-track"
            | "blocked"
            | "late"
            | "high"
            | "critical"
            | "red"
            | "amber"
            | "yellow"
    )
}

fn is_milestone_at_risk(milestone: &Value) -> bool {
    if milestone.get("state").and_then(Value::as_str) == Some("done") {
        return false;
    }
    if milestone.get("late").and_then(Value::as_bool) == Some(true)
        || milestone.get("atRisk").and_then(Value::as_bool) == Some(true)
    {
        return true;
    }
    if milestone.get("state").and_then(Value::as_str) == Some("blocked") {
        return true;
    }
    for key in ["computedRisk", "risk", "declaredHealth", "health"] {
        if milestone
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(is_at_risk_label)
        {
            return true;
        }
    }
    milestone
        .get("blockers")
        .and_then(Value::as_array)
        .is_some_and(|blockers| !blockers.is_empty())
}

fn milestones_at_risk_count(summary: &Value, milestones: &Value) -> usize {
    if let Some(explicit) = summary.get("milestonesAtRisk").and_then(Value::as_u64) {
        return usize::try_from(explicit).unwrap_or(usize::MAX);
    }
    milestones.as_array().map_or(0, |items| {
        items.iter().filter(|m| is_milestone_at_risk(m)).count()
    })
}

fn milestones_unknown_count(summary: &Value, milestones: &Value) -> usize {
    if let Some(explicit) = summary.get("milestonesUnknown").and_then(Value::as_u64) {
        return usize::try_from(explicit).unwrap_or(usize::MAX);
    }
    milestones.as_array().map_or(0, |items| {
        items
            .iter()
            .filter(|m| m.get("state").and_then(Value::as_str) == Some("unknown"))
            .count()
    })
}

fn with_repo(repo: &str, item: &Value) -> Value {
    match item {
        Value::Object(map) => {
            let mut copy = map.clone();
            copy.entry("repo".to_string())
                .or_insert_with(|| Value::String(repo.to_string()));
            Value::Object(copy)
        }
        Value::String(text) => json!({"repo": repo, "summary": text}),
        other => json!({"repo": repo, "value": other}),
    }
}

fn extract_waiting(repo: &str, data: &Value) -> Vec<Value> {
    if let Some(items) = data
        .get("delta")
        .and_then(|delta| delta.get("waitingOnOperator"))
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    {
        return items.iter().map(|item| with_repo(repo, item)).collect();
    }
    if let Some(items) = data
        .get("waitingOnOperator")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    {
        return items.iter().map(|item| with_repo(repo, item)).collect();
    }
    let mut waiting = Vec::new();
    if let Some(works) = data.get("works").and_then(Value::as_array) {
        for work in works {
            let state = work
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if matches!(state, "closed" | "withdrawn" | "dropped") {
                continue;
            }
            let Some(asks) = work.get("openAsks").and_then(Value::as_array) else {
                continue;
            };
            let work_id = work.get("id").and_then(Value::as_str).unwrap_or_default();
            for ask in asks {
                let mut entry = Map::new();
                entry.insert("repo".to_string(), Value::String(repo.to_string()));
                entry.insert("workId".to_string(), Value::String(work_id.to_string()));
                if let Some(title) = work.get("title").filter(|v| !v.is_null()) {
                    entry.insert("title".to_string(), title.clone());
                }
                for key in ["to", "question", "where"] {
                    if let Some(val) = ask.get(key).filter(|v| !v.is_null()) {
                        entry.insert(key.to_string(), val.clone());
                    }
                }
                waiting.push(Value::Object(entry));
            }
        }
    }
    if let Some(questions) = data.get("questionsWaiting").and_then(Value::as_array) {
        for item in questions {
            waiting.push(with_repo(repo, item));
        }
    }
    waiting
}

fn merge_hot_sheet(
    repo: &str,
    data: &Value,
    repo_waiting: &[Value],
    hot_sheet: &mut PortfolioHotSheet,
) {
    let sheet = data.get("hotSheet").and_then(Value::as_object);
    let mut completed_added = false;
    let mut risk_added = false;
    let mut decision_added = false;

    if let Some(items) = sheet
        .and_then(|s| s.get("completed"))
        .and_then(Value::as_array)
    {
        hot_sheet.completed.extend(
            items
                .iter()
                .map(|item| PortfolioObject(with_repo(repo, item))),
        );
        completed_added = true;
    } else if let Some(delta) = data.get("delta").and_then(Value::as_object) {
        for (kind, key) in [
            ("work", "completedWorks"),
            ("milestone", "completedMilestones"),
        ] {
            if let Some(items) = delta.get(key).and_then(Value::as_array) {
                for item in items {
                    let entry = match item {
                        Value::String(id) => json!({"repo": repo, "kind": kind, "id": id}),
                        other => with_repo(repo, other),
                    };
                    hot_sheet.completed.push(PortfolioObject(entry));
                    completed_added = true;
                }
            }
        }
        if let Some(items) = delta.get("completedSince").and_then(Value::as_array) {
            for item in items {
                hot_sheet
                    .completed
                    .push(PortfolioObject(with_repo(repo, item)));
                completed_added = true;
            }
        }
    }
    if !completed_added
        && let Some(summary) = sheet
            .and_then(|s| s.get("completed"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
    {
        hot_sheet
            .completed
            .push(PortfolioObject(json!({"repo": repo, "summary": summary})));
    }

    if let Some(items) = sheet
        .and_then(|s| s.get("atRiskOrBlocked"))
        .and_then(Value::as_array)
    {
        hot_sheet.at_risk_or_blocked.extend(
            items
                .iter()
                .map(|item| PortfolioObject(with_repo(repo, item))),
        );
        risk_added = true;
    } else {
        if let Some(blockers) = data.get("blockers").and_then(Value::as_array) {
            for item in blockers {
                hot_sheet
                    .at_risk_or_blocked
                    .push(PortfolioObject(with_repo(repo, item)));
                risk_added = true;
            }
        }
        if let Some(milestones) = data.get("milestones").and_then(Value::as_array) {
            for milestone in milestones {
                if is_milestone_at_risk(milestone) {
                    let mut entry = Map::new();
                    entry.insert("repo".to_string(), Value::String(repo.to_string()));
                    entry.insert("source".to_string(), Value::String("milestone".to_string()));
                    for key in ["id", "title", "state"] {
                        if let Some(val) = milestone.get(key).filter(|v| !v.is_null()) {
                            entry.insert(key.to_string(), val.clone());
                        }
                    }
                    hot_sheet
                        .at_risk_or_blocked
                        .push(PortfolioObject(Value::Object(entry)));
                    risk_added = true;
                }
            }
        }
    }
    if !risk_added
        && let Some(summary) = sheet
            .and_then(|s| s.get("atRiskOrBlocked"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
    {
        hot_sheet
            .at_risk_or_blocked
            .push(PortfolioObject(json!({"repo": repo, "summary": summary})));
    }

    if let Some(items) = sheet
        .and_then(|s| s.get("needsDecision"))
        .and_then(Value::as_array)
    {
        hot_sheet.needs_decision.extend(
            items
                .iter()
                .map(|item| PortfolioObject(with_repo(repo, item))),
        );
        decision_added = true;
    } else if !repo_waiting.is_empty() {
        hot_sheet
            .needs_decision
            .extend(repo_waiting.iter().cloned().map(PortfolioObject));
        decision_added = true;
    }
    if !decision_added
        && let Some(summary) = sheet
            .and_then(|s| s.get("needsDecision"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
    {
        hot_sheet
            .needs_decision
            .push(PortfolioObject(json!({"repo": repo, "summary": summary})));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_aggregates_counts_unknown_milestones_daily_and_errors() {
        let mut builder = PortfolioBuilder::new(Some("7d".into()), 1);
        builder.push_repo(
            "acme/alpha",
            &json!({
                "health": "ok",
                "summary": {
                    "worksOpen": 3,
                    "worksBlocked": 1,
                    "milestonesTotal": 4,
                    "milestonesDone": 1,
                    "milestonesLate": 0,
                    "milestonesUnknown": 2
                },
                "milestones": [
                    {"id": "m1", "state": "done"},
                    {"id": "m2", "state": "unknown"},
                    {"id": "m3", "state": "unknown"},
                    {"id": "m4", "state": "planned"}
                ],
                "blockers": [],
                "daily": [{"date": "2026-12-30", "opened": 2, "closed": 1}]
            }),
        );
        builder.push_repo(
            "acme/beta",
            &json!({
                "health": "degraded",
                "summary": {
                    "worksOpen": 2,
                    "worksBlocked": 0,
                    "milestonesTotal": 2,
                    "milestonesDone": 1,
                    "milestonesLate": 1
                },
                "milestones": [
                    {"id": "b1", "state": "done"},
                    {"id": "b2", "state": "unknown", "late": true}
                ],
                "blockers": [],
                "daily": [{"date": "2026-12-30", "opened": 1, "closed": 3}]
            }),
        );
        builder.push_error("acme/broken", "cannot open repo".into());

        let report = builder.finish();
        assert_eq!(report.omitted_repos, 1);
        assert_eq!(report.repos.len(), 2);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.summary.repos_total, 3);
        assert_eq!(report.summary.repos_healthy, 1);
        assert_eq!(report.summary.works_open, 5);
        assert_eq!(report.summary.works_blocked, 1);
        assert_eq!(report.summary.milestones_total, 6);
        assert_eq!(report.summary.milestones_done, 2);
        assert_eq!(report.summary.milestones_unknown, 3);
        assert_eq!(report.summary.milestones_late, 1);
        assert_eq!(report.summary.milestones_at_risk, 1);
        assert_eq!(
            report.daily,
            vec![DailyWorkCount {
                date: "2026-12-30".into(),
                opened: 3,
                closed: 4,
            }]
        );
    }
}
