//! Webhook-driven directive transitions (`merged` and `released`) executed by the checks runner.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{Gate, log};
use crate::run::Repository;

/// On a merged PR, find answering works (never standing directives or PR-body reference mentions)
/// that match this PR by URL/reference or branch+repo, and record `directives.mark merged`.
pub(crate) fn on_pull_merged(
    gate: &dyn Gate,
    target_repo: &Repository,
    repository: &Repository,
    number: u64,
    rev: &str,
    head_branch: Option<&str>,
) {
    let works_doc = match gate.call_system(
        target_repo,
        "works.list",
        json_map(json!({"all": true})),
        None,
    ) {
        Ok(doc) => doc,
        Err(err) => {
            log(repository, &json!({"pullMerged": number, "error": err}));
            return;
        }
    };
    let skip_directives = match non_mergeable_directives(gate, target_repo) {
        Ok(skip) => skip,
        Err(err) => {
            log(repository, &json!({"pullMerged": number, "error": err}));
            return;
        }
    };
    let repo_lower = repository.to_string().to_ascii_lowercase();
    let target_repo_lower = target_repo.to_string().to_ascii_lowercase();
    let pr_url_needle = format!("{repo_lower}/pull/{number}");
    let pr_short_needle = format!("{repo_lower}#{number}");
    let mut matched_directives = BTreeSet::new();

    for work in works_doc["data"]["works"].as_array().into_iter().flatten() {
        let linked_directives: Vec<&str> = work["directives"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|id| !skip_directives.contains(*id))
            .collect();
        if linked_directives.is_empty() {
            continue;
        }
        if work_matches_merged_pr(
            work,
            &repo_lower,
            &target_repo_lower,
            &pr_url_needle,
            &pr_short_needle,
            head_branch,
        ) {
            for directive in linked_directives {
                matched_directives.insert(directive.to_string());
            }
        }
    }

    for directive in matched_directives {
        let key = format!("webhook:pr-merged:{repo_lower}:{number}:{rev}:{directive}");
        let input = json_map(json!({
            "directive": directive,
            "mark": "merged",
            "pr": number,
            "rev": rev,
            "releaseRepo": repository.to_string(),
            "actor": "canon-server",
            "session": "canon-server-webhook",
        }));
        match gate.call_system(target_repo, "directives.mark", input, Some(&key)) {
            Ok(doc) => log(
                repository,
                &json!({"directiveMerged": directive, "pr": number, "rev": rev, "ok": doc["ok"]}),
            ),
            Err(err) => log(
                repository,
                &json!({"directiveMerged": directive, "pr": number, "error": err}),
            ),
        }
    }
}

/// On a pushed release tag, advance actionable directives currently in `merged` state for
/// `repository` to `released` (never `deployed`).
pub(crate) fn on_tag_released(
    gate: &dyn Gate,
    target_repo: &Repository,
    repository: &Repository,
    tag: &str,
    rev: &str,
) {
    let list_doc = match gate.call_system(
        target_repo,
        "directives.list",
        json_map(json!({"all": true, "directiveState": "merged", "directiveKind": "actionable"})),
        None,
    ) {
        Ok(doc) => doc,
        Err(err) => {
            log(repository, &json!({"tagReleased": tag, "error": err}));
            return;
        }
    };
    let repo_lower = repository.to_string().to_ascii_lowercase();
    let target_repo_lower = target_repo.to_string().to_ascii_lowercase();
    for row in list_doc["data"]["directives"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(directive) = row["directive"].as_str() else {
            continue;
        };
        if !directive_matches_release_repo(row, &repo_lower, &target_repo_lower) {
            continue;
        }
        let key = format!("webhook:tag-released:{repo_lower}:{tag}:{rev}:{directive}");
        let input = json_map(json!({
            "directive": directive,
            "mark": "released",
            "tag": tag,
            "rev": rev,
            "releaseRepo": repository.to_string(),
            "actor": "canon-server",
            "session": "canon-server-webhook",
        }));
        match gate.call_system(target_repo, "directives.mark", input, Some(&key)) {
            Ok(doc) => log(
                repository,
                &json!({"directiveReleased": directive, "tag": tag, "rev": rev, "ok": doc["ok"]}),
            ),
            Err(err) => log(
                repository,
                &json!({"directiveReleased": directive, "tag": tag, "error": err}),
            ),
        }
    }
}

fn non_mergeable_directives(
    gate: &dyn Gate,
    target_repo: &Repository,
) -> Result<BTreeSet<String>, String> {
    let doc = gate.call_system(
        target_repo,
        "directives.list",
        json_map(json!({"all": true})),
        None,
    )?;
    Ok(doc["data"]["directives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| directive_should_skip_merge(row))
        .filter_map(|row| row["directive"].as_str())
        .map(ToString::to_string)
        .collect())
}

fn json_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn contains_pr_ref(haystack_lower: &str, needle_lower: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = haystack_lower[start..].find(needle_lower) {
        let end = start + offset + needle_lower.len();
        let next_is_digit = haystack_lower
            .as_bytes()
            .get(end)
            .is_some_and(u8::is_ascii_digit);
        if !next_is_digit {
            return true;
        }
        start += offset + needle_lower.len();
    }
    false
}

fn directive_should_skip_merge(row: &Value) -> bool {
    if row["directiveKind"].as_str() == Some("standing") {
        return true;
    }
    matches!(
        row["state"].as_str(),
        Some(
            "released"
                | "deployed"
                | "needs_verification"
                | "done"
                | "answered"
                | "dropped"
                | "superseded"
                | "nothing"
        )
    )
}

fn work_matches_merged_pr(
    work: &Value,
    repo_lower: &str,
    target_repo_lower: &str,
    pr_url_needle: &str,
    pr_short_needle: &str,
    head_branch: Option<&str>,
) -> bool {
    let mentions_pr = work["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|s| {
            let lower = s.to_ascii_lowercase();
            contains_pr_ref(&lower, pr_url_needle) || contains_pr_ref(&lower, pr_short_needle)
        });
    if mentions_pr {
        return true;
    }
    // only a branch of the repository itself is given: one of a fork merged nothing that a work declared
    let Some(branch) = head_branch.filter(|b| !b.is_empty()) else {
        return false;
    };
    // an ended work may have declared a branch that lives on, and of several branches one is not the whole work
    let declared = work["branches"].as_array().map_or(0, Vec::len);
    if work["state"].as_str() != Some("open") || declared != 1 {
        return false;
    }
    let for_repos: Vec<&str> = work["forRepositories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    // a bare name is a branch of the repositories the work is for, or of its own
    let is_of_a_bare_name = || {
        if !for_repos.is_empty() {
            return for_repos.iter().any(|r| r.eq_ignore_ascii_case(repo_lower));
        }
        let work_repo = work["repository"].as_str().unwrap_or(target_repo_lower);
        work_repo.eq_ignore_ascii_case(repo_lower)
    };
    work["branches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|declared| match declared.split_once(':') {
            // `<owner>/<name>:<branch>`, as a brought-in work declares it; a branch name has no colon
            Some((named, name)) => name == branch && named.eq_ignore_ascii_case(repo_lower),
            None => declared == branch && is_of_a_bare_name(),
        })
}

fn directive_matches_release_repo(row: &Value, repo_lower: &str, target_repo_lower: &str) -> bool {
    if let Some(merged_repo) = row["merged"]["repository"].as_str() {
        return merged_repo.eq_ignore_ascii_case(repo_lower);
    }
    row["works"].as_array().into_iter().flatten().any(|work| {
        let work_repo = work["repository"].as_str().unwrap_or(target_repo_lower);
        work_repo.eq_ignore_ascii_case(repo_lower)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "ce587453ced02b1526dfb4cb910479d431683101";

    #[test]
    fn work_matches_merged_pr_by_url_short_ref_or_branch_and_repo() {
        let work_url = json!({
            "results": ["code: https://github.com/acme/widget/pull/42"],
            "branches": [],
            "forRepositories": ["acme/widget"]
        });
        assert!(work_matches_merged_pr(
            &work_url,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/42",
            "acme/widget#42",
            None
        ));
        assert!(!work_matches_merged_pr(
            &work_url,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/4",
            "acme/widget#4",
            None
        ));

        let work_short = json!({
            "results": ["code: acme/widget#42 (merged)"],
            "branches": []
        });
        assert!(work_matches_merged_pr(
            &work_short,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/42",
            "acme/widget#42",
            None
        ));
        assert!(!work_matches_merged_pr(
            &work_short,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/4",
            "acme/widget#4",
            None
        ));

        let work_branch = json!({
            "state": "open",
            "results": [],
            "branches": ["feat/checkout"],
            "forRepositories": ["acme/widget"]
        });
        assert!(work_matches_merged_pr(
            &work_branch,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/42",
            "acme/widget#42",
            Some("feat/checkout")
        ));
        assert!(!work_matches_merged_pr(
            &work_branch,
            "acme/other",
            "acme/hub",
            "acme/other/pull/42",
            "acme/other#42",
            Some("feat/checkout")
        ));

        let work_same_repo = json!({
            "state": "open",
            "results": [],
            "branches": ["feat/same-repo"]
        });
        assert!(work_matches_merged_pr(
            &work_same_repo,
            "acme/widget",
            "acme/widget",
            "acme/widget/pull/99",
            "acme/widget#99",
            Some("feat/same-repo")
        ));
    }

    #[test]
    fn a_branch_declared_with_its_repository_is_of_that_repository_alone() {
        let work = json!({"state": "open", "branches": ["Acme/Widget:feat/line"], "forRepositories": ["acme/other"]});
        let matches = |repository: &str, branch: Option<&str>| {
            work_matches_merged_pr(
                &work,
                repository,
                "acme/hub",
                &format!("{repository}/pull/7"),
                &format!("{repository}#7"),
                branch,
            )
        };
        assert!(matches("acme/widget", Some("feat/line")));
        // the repository it names, not the one the work is for
        assert!(!matches("acme/other", Some("feat/line")));
        assert!(!matches("acme/widget", Some("feat/other")));
        // a fork's branch and one of no known repository arrive as no branch
        assert!(!matches("acme/widget", None));
        for (state, branches) in [
            ("closed", json!(["acme/widget:feat/line"])),
            (
                "open",
                json!(["acme/widget:feat/line", "acme/widget:feat/two"]),
            ),
        ] {
            let work = json!({"state": state, "branches": branches});
            let (url, short) = ("acme/widget/pull/7", "acme/widget#7");
            let branch = Some("feat/line");
            assert!(
                !work_matches_merged_pr(&work, "acme/widget", "acme/hub", url, short, branch),
                "{work}"
            );
        }
    }

    #[test]
    fn directive_matches_release_repo_by_merged_or_work_repo_with_target_fallback() {
        let with_merged = json!({
            "directive": "d-1",
            "merged": {"pr": 42, "commit": HEAD, "repository": "Acme/Widget"}
        });
        assert!(directive_matches_release_repo(
            &with_merged,
            "acme/widget",
            "acme/hub"
        ));
        assert!(!directive_matches_release_repo(
            &with_merged,
            "acme/other",
            "acme/hub"
        ));

        let with_work = json!({
            "directive": "d-2",
            "works": [{"id": "w1", "repository": "acme/widget"}]
        });
        assert!(directive_matches_release_repo(
            &with_work,
            "acme/widget",
            "acme/hub"
        ));
        assert!(!directive_matches_release_repo(
            &with_work,
            "acme/other",
            "acme/hub"
        ));

        let with_same_repo_work = json!({
            "directive": "d-3",
            "works": [{"id": "w2"}]
        });
        assert!(directive_matches_release_repo(
            &with_same_repo_work,
            "acme/widget",
            "acme/widget"
        ));
        assert!(!directive_matches_release_repo(
            &with_same_repo_work,
            "acme/other",
            "acme/widget"
        ));
    }

    #[test]
    fn directive_should_skip_merge_guards_standing_and_released_states() {
        assert!(directive_should_skip_merge(&json!({
            "directive": "d-standing",
            "directiveKind": "standing",
            "state": "registered"
        })));
        assert!(directive_should_skip_merge(&json!({
            "directive": "d-released",
            "directiveKind": "actionable",
            "state": "released"
        })));
        assert!(directive_should_skip_merge(&json!({
            "directive": "d-done",
            "directiveKind": "actionable",
            "state": "done"
        })));
        assert!(!directive_should_skip_merge(&json!({
            "directive": "d-open",
            "directiveKind": "actionable",
            "state": "open"
        })));
    }
}
