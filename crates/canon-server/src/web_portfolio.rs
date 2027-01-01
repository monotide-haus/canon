//! Multi-repository portfolio board query parsing and aggregation for `GET /web/api/board`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::run::{Repository, WebResponse};

/// Parsed query parameters accepted by `GET /web/api/board` (and `since` on single-repo board).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PortfolioQuery {
    /// Requested `owner/name` repository filters; `None` means all readable repositories.
    pub(crate) repos: Option<Vec<String>>,
    /// Optional period filter forwarded to each child `board` call (`--since`).
    pub(crate) since: Option<String>,
}

/// Readable repositories chosen for the portfolio plus the count of requested repositories omitted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) selected: Vec<Repository>,
    pub(crate) omitted: usize,
}

/// Aggregated daily opened/closed work counts across portfolio repositories (`YYYY-MM-DD`, 0.79).
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortfolioDailyCount {
    pub(crate) date: String,
    pub(crate) opened: usize,
    pub(crate) closed: usize,
}

/// Aggregated portfolio board JSON payload returned inside `{"ok": true, "data": ...}`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortfolioBoard {
    pub(crate) as_of: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) since: Option<String>,
    pub(crate) repos: Vec<PortfolioRepo>,
    pub(crate) errors: Vec<PortfolioError>,
    pub(crate) omitted_repos: usize,
    pub(crate) summary: PortfolioSummary,
    pub(crate) waiting_on_operator: Vec<Value>,
    pub(crate) hot_sheet: PortfolioHotSheet,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) daily: Vec<PortfolioDailyCount>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) workflow_skips: Vec<Value>,
}

/// One repository entry inside [`PortfolioBoard::repos`].
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortfolioRepo {
    pub(crate) repo: String,
    pub(crate) health: String,
    pub(crate) summary: Value,
    pub(crate) milestones: Value,
    pub(crate) blockers: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) delta: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) burnup: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) calibration: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hot_sheet: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) daily: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) workflow_skips: Option<Value>,
}

/// One readable repository whose child `board` call failed.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortfolioError {
    pub(crate) repo: String,
    pub(crate) error: String,
}

/// Portfolio-wide rollup counts across selected repositories.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortfolioSummary {
    pub(crate) repos_total: usize,
    pub(crate) repos_healthy: usize,
    pub(crate) works_open: usize,
    pub(crate) works_blocked: usize,
    pub(crate) milestones_total: usize,
    pub(crate) milestones_done: usize,
    pub(crate) milestones_unknown: usize,
    pub(crate) milestones_at_risk: usize,
    pub(crate) milestones_late: usize,
    pub(crate) milestones_on_time: usize,
    pub(crate) milestones_on_time_judged: usize,
    pub(crate) milestones_missing_target: usize,
    pub(crate) milestones_retroactive_target: usize,
    pub(crate) waiting_on_operator: usize,
}

/// Three-bucket executive hot sheet aggregated across selected repositories.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortfolioHotSheet {
    pub(crate) completed: Vec<Value>,
    pub(crate) at_risk_or_blocked: Vec<Value>,
    pub(crate) needs_decision: Vec<Value>,
}

/// Parse `repos` (comma-separated or repeated) and `since` from a raw URL query string.
pub(crate) fn parse_query(query: &str) -> Result<PortfolioQuery, WebResponse> {
    let mut parsed = PortfolioQuery::default();
    if query.is_empty() {
        return Ok(parsed);
    }
    let mut requested = Vec::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = super::decoded(raw_key) else {
            return Err(super::refusal(
                422,
                "INPUT_INVALID",
                "invalid query parameter encoding",
            ));
        };
        let Some(value) = super::decoded(raw_value) else {
            return Err(super::refusal(
                422,
                "INPUT_INVALID",
                "invalid query parameter encoding",
            ));
        };
        match key.as_str() {
            "repos" => {
                for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    requested.push(item.to_string());
                }
            }
            "since" => {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    parsed.since = Some(trimmed.to_string());
                }
            }
            _ => {}
        }
    }
    if !requested.is_empty() {
        parsed.repos = Some(requested);
    }
    Ok(parsed)
}

/// JSON input arguments for one child `board` invocation.
pub(crate) fn board_arguments(since: Option<&str>) -> Value {
    match since {
        Some(value) => json!({"since": value}),
        None => json!({}),
    }
}

/// Select readable repositories deterministically; requested entries that do not exist or are not
/// readable by the caller are counted in [`Selection::omitted`] without revealing their names.
pub(crate) fn select_repositories(
    readable: &[Repository],
    requested: Option<&[String]>,
) -> Selection {
    let readable_set: BTreeSet<Repository> = readable.iter().cloned().collect();
    let Some(requested) = requested else {
        return Selection {
            selected: readable_set.into_iter().collect(),
            omitted: 0,
        };
    };
    let mut selected = BTreeSet::new();
    let mut seen_tokens = BTreeSet::new();
    let mut omitted = 0;
    for raw in requested {
        let normalized = raw.trim().to_ascii_lowercase();
        if normalized.is_empty() || seen_tokens.contains(&normalized) {
            continue;
        }
        match Repository::parse(&normalized) {
            Ok(repo) if readable_set.contains(&repo) => {
                selected.insert(repo);
            }
            _ => {
                omitted += 1;
            }
        }
        seen_tokens.insert(normalized);
    }
    Selection {
        selected: selected.into_iter().collect(),
        omitted,
    }
}

/// Incremental aggregator that builds a deterministic [`PortfolioBoard`].
#[derive(Debug)]
pub(crate) struct PortfolioBuilder {
    since: Option<String>,
    omitted_repos: usize,
    repos: Vec<PortfolioRepo>,
    errors: Vec<PortfolioError>,
    summary: PortfolioSummary,
    waiting_on_operator: Vec<Value>,
    hot_sheet: PortfolioHotSheet,
    daily: BTreeMap<String, (usize, usize)>,
    workflow_skips: Vec<Value>,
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

    /// Fold one readable repository's `board` `data` object into the portfolio.
    pub(crate) fn push_repo(&mut self, repo: &str, data: &Value) {
        let health = data
            .get("health")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let summary_val = data.get("summary").map_or_else(|| json!({}), Clone::clone);
        let milestones_val = data
            .get("milestones")
            .map_or_else(|| json!([]), Clone::clone);
        let blockers_val = data.get("blockers").map_or_else(|| json!([]), Clone::clone);
        let delta = optional_value(data, "delta");
        let burnup = optional_value(data, "burnup");
        let calibration = optional_value(data, "calibration");
        let hot_sheet = optional_value(data, "hotSheet");
        let daily = optional_value(data, "daily");
        let workflow_skips = optional_value(data, "workflowSkips");

        if let Some(entries) = daily.as_ref().and_then(Value::as_array) {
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
        if let Some(skips) = workflow_skips.as_ref().and_then(Value::as_array) {
            for skip in skips {
                self.workflow_skips.push(with_repo(repo, skip));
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
        self.waiting_on_operator.extend(repo_waiting);

        self.repos.push(PortfolioRepo {
            repo: repo.to_string(),
            health,
            summary: summary_val,
            milestones: milestones_val,
            blockers: blockers_val,
            delta,
            burnup,
            calibration,
            hot_sheet,
            daily,
            workflow_skips,
        });
    }

    /// Record a failed child `board` call for a readable repository.
    pub(crate) fn push_error(&mut self, repo: &str, error: String) {
        self.summary.repos_total += 1;
        self.errors.push(PortfolioError {
            repo: repo.to_string(),
            error,
        });
    }

    /// Finalize the portfolio snapshot stamped at `now`.
    pub(crate) fn finish(mut self) -> PortfolioBoard {
        self.summary.waiting_on_operator = self.waiting_on_operator.len();
        self.workflow_skips.sort_by(|a, b| {
            let at_a = a.get("at").and_then(Value::as_str).unwrap_or_default();
            let at_b = b.get("at").and_then(Value::as_str).unwrap_or_default();
            let repo_a = a.get("repo").and_then(Value::as_str).unwrap_or_default();
            let repo_b = b.get("repo").and_then(Value::as_str).unwrap_or_default();
            let step_a = a.get("step").and_then(Value::as_str).unwrap_or_default();
            let step_b = b.get("step").and_then(Value::as_str).unwrap_or_default();
            at_b.cmp(at_a)
                .then_with(|| repo_a.cmp(repo_b))
                .then_with(|| step_a.cmp(step_b))
        });
        let daily = self
            .daily
            .into_iter()
            .map(|(date, (opened, closed))| PortfolioDailyCount {
                date,
                opened,
                closed,
            })
            .collect();
        PortfolioBoard {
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

fn count_of(value: &Value, key: &str) -> usize {
    value
        .get(key)
        .and_then(Value::as_u64)
        .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
}

fn optional_value(value: &Value, key: &str) -> Option<Value> {
    value.get(key).filter(|entry| !entry.is_null()).cloned()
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
        hot_sheet
            .completed
            .extend(items.iter().map(|item| with_repo(repo, item)));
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
                    hot_sheet.completed.push(entry);
                    completed_added = true;
                }
            }
        }
        if let Some(items) = delta.get("completedSince").and_then(Value::as_array) {
            for item in items {
                hot_sheet.completed.push(with_repo(repo, item));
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
            .push(json!({"repo": repo, "summary": summary}));
    }

    if let Some(items) = sheet
        .and_then(|s| s.get("atRiskOrBlocked"))
        .and_then(Value::as_array)
    {
        hot_sheet
            .at_risk_or_blocked
            .extend(items.iter().map(|item| with_repo(repo, item)));
        risk_added = true;
    } else {
        if let Some(blockers) = data.get("blockers").and_then(Value::as_array) {
            for item in blockers {
                hot_sheet.at_risk_or_blocked.push(with_repo(repo, item));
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
                    hot_sheet.at_risk_or_blocked.push(Value::Object(entry));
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
            .push(json!({"repo": repo, "summary": summary}));
    }

    if let Some(items) = sheet
        .and_then(|s| s.get("needsDecision"))
        .and_then(Value::as_array)
    {
        hot_sheet
            .needs_decision
            .extend(items.iter().map(|item| with_repo(repo, item)));
        decision_added = true;
    } else if !repo_waiting.is_empty() {
        hot_sheet
            .needs_decision
            .extend(repo_waiting.iter().cloned());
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
            .push(json!({"repo": repo, "summary": summary}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(name: &str) -> Repository {
        Repository::parse(name).expect("valid repo")
    }

    #[test]
    fn parse_query_handles_repos_since_and_percent_encoding() {
        assert_eq!(parse_query("").expect("empty"), PortfolioQuery::default());
        assert_eq!(
            parse_query("repos=acme/widget,acme/other&since=7d").expect("both"),
            PortfolioQuery {
                repos: Some(vec!["acme/widget".into(), "acme/other".into()]),
                since: Some("7d".into()),
            }
        );
        assert_eq!(
            parse_query("repos=acme%2Fwidget&repos=acme%2Fother&since=2026-12-01T00%3A00%3A00Z")
                .expect("encoded"),
            PortfolioQuery {
                repos: Some(vec!["acme/widget".into(), "acme/other".into()]),
                since: Some("2026-12-01T00:00:00Z".into()),
            }
        );
        assert_eq!(
            parse_query("repos=&since=").expect("blank values"),
            PortfolioQuery::default()
        );
    }

    #[test]
    fn parse_query_rejects_invalid_percent_encoding() {
        let refused = parse_query("repos=%ZZ").expect_err("invalid encoding");
        assert_eq!(refused.status, 422);
    }

    #[test]
    fn select_repositories_filters_and_omits_unreadable_without_leaking() {
        let readable = vec![repo("acme/beta"), repo("acme/alpha")];
        assert_eq!(
            select_repositories(&readable, None),
            Selection {
                selected: vec![repo("acme/alpha"), repo("acme/beta")],
                omitted: 0,
            }
        );
        assert_eq!(
            select_repositories(
                &readable,
                Some(&[
                    "ACME/BETA".into(),
                    "acme/beta".into(),
                    "acme/secret".into(),
                    "invalid".into(),
                ]),
            ),
            Selection {
                selected: vec![repo("acme/beta")],
                omitted: 2,
            }
        );
    }

    #[test]
    fn select_repositories_respects_caller_scope_without_exposing_unreadable_repos() {
        use crate::run::{Caller, Kind, Repositories};

        let all = [repo("acme/alpha"), repo("acme/secret")];
        let caller = Caller {
            kind: Kind::Person,
            name: "reader".into(),
            repositories: Repositories::Named(vec!["acme/alpha".into()]),
            may_approve: false,
            may_write: false,
            ci: None,
        };
        let readable: Vec<Repository> = all
            .into_iter()
            .filter(|repository| caller.may(repository))
            .collect();
        assert_eq!(
            select_repositories(&readable, None),
            Selection {
                selected: vec![repo("acme/alpha")],
                omitted: 0,
            }
        );
        assert_eq!(
            select_repositories(
                &readable,
                Some(&["acme/alpha".into(), "acme/secret".into()]),
            ),
            Selection {
                selected: vec![repo("acme/alpha")],
                omitted: 1,
            }
        );
    }

    #[test]
    fn portfolio_builder_rolls_up_explicit_delta_and_hot_sheet_fields() {
        let mut builder = PortfolioBuilder::new(Some("7d".into()), 1);
        builder.push_repo(
            "acme/alpha",
            &json!({
                "health": "ok",
                "summary": {
                    "worksOpen": 3,
                    "worksBlocked": 0,
                    "milestonesTotal": 2,
                    "milestonesDone": 1,
                    "milestonesAtRisk": 0,
                    "milestonesLate": 0
                },
                "milestones": [{"id": "m1", "state": "done"}, {"id": "m2", "state": "open"}],
                "blockers": [],
                "delta": {
                    "completedSince": [{"id": "w1"}],
                    "waitingOnOperator": [{"id": "w2", "question": "Approve rollout?"}]
                },
                "burnup": {"totalScope": 4, "completed": 1},
                "hotSheet": {
                    "completed": [{"summary": "Shipped m1"}],
                    "atRiskOrBlocked": [],
                    "needsDecision": [{"summary": "Approve rollout?"}]
                }
            }),
        );
        builder.push_repo(
            "acme/beta",
            &json!({
                "health": "blocked",
                "summary": {
                    "worksOpen": 2,
                    "worksBlocked": 1,
                    "milestonesTotal": 1,
                    "milestonesDone": 0,
                    "milestonesLate": 1
                },
                "milestones": [{"id": "m3", "title": "Launch", "state": "open", "late": true}],
                "blockers": [{"source": "work", "id": "w9", "summary": "Waiting on upstream"}],
                "works": [{
                    "id": "w9",
                    "state": "open",
                    "title": "Fix upstream",
                    "openAsks": [{"to": "operator", "question": "Pick mirror?"}]
                }]
            }),
        );
        builder.push_error("acme/gamma", "upstream unavailable".into());

        let board = builder.finish();
        let value = serde_json::to_value(&board).expect("serializes");
        assert!(value["asOf"].is_string());
        assert_eq!(value["since"], "7d");
        assert_eq!(value["omittedRepos"], 1);
        assert_eq!(value["repos"].as_array().map(Vec::len), Some(2));
        assert_eq!(value["errors"].as_array().map(Vec::len), Some(1));
        assert_eq!(value["errors"][0]["repo"], "acme/gamma");
        assert_eq!(
            board.summary,
            PortfolioSummary {
                repos_total: 3,
                repos_healthy: 1,
                works_open: 5,
                works_blocked: 1,
                milestones_total: 3,
                milestones_done: 1,
                milestones_unknown: 0,
                milestones_at_risk: 1,
                milestones_late: 1,
                milestones_on_time: 0,
                milestones_on_time_judged: 0,
                milestones_missing_target: 0,
                milestones_retroactive_target: 0,
                waiting_on_operator: 2,
            }
        );
        assert_eq!(value["waitingOnOperator"].as_array().map(Vec::len), Some(2));
        assert_eq!(value["waitingOnOperator"][0]["repo"], "acme/alpha");
        assert_eq!(value["waitingOnOperator"][1]["repo"], "acme/beta");
        assert_eq!(value["hotSheet"]["completed"][0]["repo"], "acme/alpha");
        assert_eq!(
            value["hotSheet"]["atRiskOrBlocked"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        assert_eq!(
            value["hotSheet"]["needsDecision"].as_array().map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn portfolio_builder_handles_string_hot_sheet_and_real_delta_fields() {
        let mut builder = PortfolioBuilder::new(Some("7d".into()), 0);
        builder.push_repo(
            "acme/alpha",
            &json!({
                "health": "at_risk",
                "summary": {
                    "worksOpen": 1,
                    "worksBlocked": 1,
                    "milestonesTotal": 2,
                    "milestonesDone": 1,
                    "milestonesAtRisk": 1,
                    "milestonesLate": 0
                },
                "milestones": [
                    {"id": "m1", "title": "Done", "state": "done"},
                    {"id": "m2", "title": "Risk", "state": "in_progress", "atRisk": true}
                ],
                "blockers": [],
                "works": [{
                    "id": "w2",
                    "state": "open",
                    "title": "Waiting work",
                    "openAsks": [{"to": "operator", "question": "Confirm date?"}]
                }],
                "delta": {
                    "completedWorks": ["w1"],
                    "completedMilestones": ["m1"],
                    "waitingOnOperator": []
                },
                "hotSheet": {
                    "completed": "1 work(s) and 1 milestone(s) completed since 2026-12-23T00:00:00Z",
                    "atRiskOrBlocked": "1 milestone(s) at risk or off track, 0 late, 1 blocked work(s)",
                    "needsDecision": "1 open ask(s) (0 stale), 0 open directive(s)"
                }
            }),
        );
        builder.push_repo(
            "acme/beta",
            &json!({
                "health": "ok",
                "summary": {
                    "worksOpen": 0,
                    "worksBlocked": 0,
                    "milestonesTotal": 0,
                    "milestonesDone": 0,
                    "milestonesAtRisk": 0,
                    "milestonesLate": 0
                },
                "milestones": [],
                "blockers": [],
                "hotSheet": {
                    "completed": "0 work(s) and 0 milestone(s) completed",
                    "atRiskOrBlocked": "0 milestone(s) at risk or off track, 0 late, 0 blocked work(s)",
                    "needsDecision": "0 open ask(s) (0 stale), 0 open directive(s)"
                }
            }),
        );

        let board = builder.finish();
        let value = serde_json::to_value(&board).expect("serializes");
        let completed = value["hotSheet"]["completed"]
            .as_array()
            .expect("completed");
        assert!(
            completed
                .iter()
                .any(|e| e["repo"] == "acme/alpha" && e["kind"] == "work" && e["id"] == "w1"),
            "{completed:?}"
        );
        assert!(
            completed
                .iter()
                .any(|e| e["repo"] == "acme/alpha" && e["kind"] == "milestone" && e["id"] == "m1"),
            "{completed:?}"
        );
        assert!(
            completed
                .iter()
                .any(|e| e["repo"] == "acme/beta" && e["summary"].is_string()),
            "{completed:?}"
        );
        let at_risk = value["hotSheet"]["atRiskOrBlocked"]
            .as_array()
            .expect("atRiskOrBlocked");
        assert!(
            at_risk.iter().any(|e| e["repo"] == "acme/alpha"
                && e["source"] == "milestone"
                && e["id"] == "m2"),
            "{at_risk:?}"
        );
        let needs = value["hotSheet"]["needsDecision"]
            .as_array()
            .expect("needsDecision");
        assert!(
            needs
                .iter()
                .any(|e| e["repo"] == "acme/alpha" && e["workId"] == "w2"),
            "{needs:?}"
        );
    }

    #[test]
    fn portfolio_builder_aggregates_daily_counts_and_workflow_skips() {
        let mut builder = PortfolioBuilder::new(None, 0);
        builder.push_repo(
            "acme/alpha",
            &json!({
                "health": "ok",
                "summary": {"worksOpen": 1, "worksBlocked": 0},
                "milestones": [],
                "blockers": [],
                "daily": [
                    {"date": "2026-12-30", "opened": 2, "closed": 1},
                    {"date": "2026-12-31", "opened": 1, "closed": 0}
                ],
                "workflowSkips": [
                    {
                        "change": "ch-a",
                        "workflow": "owner@1.0.0",
                        "step": "design",
                        "actor": "ada",
                        "rationale": "backend only",
                        "at": "2026-12-30T10:00:00Z"
                    }
                ]
            }),
        );
        builder.push_repo(
            "acme/beta",
            &json!({
                "health": "ok",
                "summary": {"worksOpen": 0, "worksBlocked": 0},
                "milestones": [],
                "blockers": [],
                "daily": [
                    {"date": "2026-12-30", "opened": 3, "closed": 2}
                ],
                "workflowSkips": [
                    {
                        "change": "ch-b",
                        "workflow": "owner@1.0.0",
                        "step": "verify",
                        "actor": "bo",
                        "rationale": "docs only",
                        "at": "2026-12-31T01:00:00Z"
                    }
                ]
            }),
        );
        let board = builder.finish();
        assert_eq!(
            board.daily,
            vec![
                PortfolioDailyCount {
                    date: "2026-12-30".into(),
                    opened: 5,
                    closed: 3,
                },
                PortfolioDailyCount {
                    date: "2026-12-31".into(),
                    opened: 1,
                    closed: 0,
                },
            ]
        );
        assert_eq!(board.workflow_skips.len(), 2);
        assert_eq!(board.workflow_skips[0]["repo"], "acme/beta");
        assert_eq!(board.workflow_skips[0]["actor"], "bo");
        assert_eq!(board.workflow_skips[0]["rationale"], "docs only");
        assert_eq!(board.workflow_skips[1]["repo"], "acme/alpha");
    }
}
