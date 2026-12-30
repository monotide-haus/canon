//! `spec/status.json` (schemaVersion 3) freshness and ledger drift validation (0.60 F2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::asked::is_excluded;
use canon_gate::lint::{At, Level, RuleId};
use canon_gate::review_gate::{open_blockers, review_gap, wants_distinct_actor};
use canon_gate::spec_coverage::{latest_scenarios, latest_subjects, subject_change_ids};
use canon_gate::GateContext;
use canon_model::files::canon_yaml::RoadmapSection;
use canon_model::SubjectStatus;
use canon_store::code_commit;
use canon_store::git::GitCall;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

use crate::roadmap::{
    contained_text, normalize_rel_str, schema_violation, RoadmapViolation, StatusHealth,
    ViolationKind,
};

const FUTURE_SKEW_MINUTES: i64 = 5;

/// Live ledger summary counts for one subject, compared 1:1 against `spec/status.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LiveSubjectCounts {
    status: &'static str,
    scenarios: u64,
    evidenced: u64,
    reviewed: u64,
    divergent: u64,
    open_blockers: u64,
}

/// Evaluate `spec/status.json` schema, 3-condition freshness, and ledger drift.
pub(crate) fn evaluate_status(
    repo: &Path,
    ctx: &GateContext,
    cfg: &RoadmapSection,
    status_path: &Path,
    require_present: bool,
    violations: &mut Vec<RoadmapViolation>,
) -> StatusHealth {
    let rel_label = normalize_rel_str(status_path);
    let read = match contained_text(repo, status_path) {
        Err(msg) => {
            violations.push(RoadmapViolation {
                code: "ROADMAP_INVALID_PATH".to_string(),
                path: rel_label,
                message: msg,
                kind: ViolationKind::Config,
            });
            return StatusHealth::Broken;
        }
        Ok(None) => {
            if require_present {
                violations.push(RoadmapViolation {
                    code: "ROADMAP_STATUS_MISSING".to_string(),
                    path: rel_label.clone(),
                    message: format!("status snapshot `{rel_label}` is missing"),
                    kind: ViolationKind::Missing,
                });
            }
            return StatusHealth::Missing;
        }
        Ok(Some(read)) => read,
    };

    let raw = match read {
        Ok(s) => s,
        Err(e) => {
            violations.push(schema_violation(
                "ROADMAP_STATUS_INVALID",
                &rel_label,
                format!("cannot read status snapshot: {e}"),
            ));
            return StatusHealth::Broken;
        }
    };
    let doc: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            violations.push(schema_violation(
                "ROADMAP_STATUS_INVALID",
                &rel_label,
                format!("status snapshot is not valid JSON: {e}"),
            ));
            return StatusHealth::Broken;
        }
    };

    let Some(parsed) = parse_status_v3(&doc, &rel_label, violations) else {
        return StatusHealth::Broken;
    };

    let mut stale = false;
    if !check_freshness(
        repo,
        cfg,
        &rel_label,
        &parsed.commit,
        parsed.generated_at,
        ctx.now,
        violations,
    ) {
        stale = true;
    }

    if !check_ledger_drift(ctx, &rel_label, &parsed.subjects, violations) {
        stale = true;
    }

    if stale {
        StatusHealth::Stale
    } else {
        StatusHealth::Fresh
    }
}

struct ParsedStatus {
    generated_at: DateTime<Utc>,
    commit: String,
    subjects: BTreeMap<String, LiveSubjectCounts>,
}

fn parse_status_v3(
    doc: &Value,
    rel_label: &str,
    violations: &mut Vec<RoadmapViolation>,
) -> Option<ParsedStatus> {
    let before = violations.len();
    let Some(obj) = doc.as_object() else {
        violations.push(schema_violation(
            "ROADMAP_STATUS_INVALID",
            rel_label,
            "status snapshot root must be a JSON object",
        ));
        return None;
    };

    // Allowed v3 top-level keys: 5 required + 4 optional from canonical status.schema.json + `x-*` extensions.
    for key in obj.keys() {
        if !key.starts_with("x-")
            && !matches!(
                key.as_str(),
                "$schema"
                    | "schemaVersion"
                    | "generatedAt"
                    | "commit"
                    | "generatedBy"
                    | "changedSince"
                    | "readingGuide"
                    | "canon"
                    | "repository"
            )
        {
            violations.push(schema_violation(
                "ROADMAP_STATUS_INVALID",
                format!("{rel_label}#/{key}"),
                format!("unknown top-level key `{key}` in status snapshot"),
            ));
        }
    }

    match obj.get("schemaVersion").and_then(Value::as_u64) {
        Some(3) => {}
        _ => violations.push(schema_violation(
            "ROADMAP_STATUS_INVALID",
            format!("{rel_label}#/schemaVersion"),
            "`schemaVersion` must be integer `3`",
        )),
    }

    let generated_at = match obj.get("generatedAt").and_then(Value::as_str) {
        Some(s) if s.ends_with('Z') => match DateTime::parse_from_rfc3339(s) {
            Ok(dt) => Some(dt.with_timezone(&Utc)),
            Err(e) => {
                violations.push(schema_violation(
                    "ROADMAP_STATUS_INVALID",
                    format!("{rel_label}#/generatedAt"),
                    format!("`generatedAt` is not a valid RFC 3339 UTC timestamp: {e}"),
                ));
                None
            }
        },
        _ => {
            violations.push(schema_violation(
                "ROADMAP_STATUS_INVALID",
                format!("{rel_label}#/generatedAt"),
                "`generatedAt` must be an RFC 3339 UTC timestamp ending in `Z`",
            ));
            None
        }
    };

    let commit = match obj.get("commit").and_then(Value::as_str) {
        Some(s) if is_sha40(s) => Some(s.to_string()),
        _ => {
            violations.push(schema_violation(
                "ROADMAP_STATUS_INVALID",
                format!("{rel_label}#/commit"),
                "`commit` must be a 40-character lowercase hexadecimal SHA",
            ));
            None
        }
    };

    let mut subjects = BTreeMap::new();
    match obj
        .get("canon")
        .and_then(Value::as_object)
        .and_then(|c| c.get("subjects"))
        .and_then(Value::as_array)
    {
        Some(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                let ptr = format!("{rel_label}#/canon/subjects/{idx}");
                let Some(s_obj) = item.as_object() else {
                    violations.push(schema_violation(
                        "ROADMAP_STATUS_INVALID",
                        &ptr,
                        "subject entry must be a JSON object",
                    ));
                    continue;
                };
                let id = match s_obj.get("id").and_then(Value::as_str) {
                    Some(id) if !id.is_empty() => id.to_string(),
                    _ => {
                        violations.push(schema_violation(
                            "ROADMAP_STATUS_INVALID",
                            format!("{ptr}/id"),
                            "subject `id` must be a non-empty string",
                        ));
                        continue;
                    }
                };
                let status = match s_obj.get("status").and_then(Value::as_str) {
                    Some("proposed") => "proposed",
                    Some("specced") => "specced",
                    Some("building") => "building",
                    Some("verifying") => "verifying",
                    Some("shipped") => "shipped",
                    _ => {
                        violations.push(schema_violation(
                            "ROADMAP_STATUS_INVALID",
                            format!("{ptr}/status"),
                            "subject `status` must be one of proposed, specced, building, verifying, shipped",
                        ));
                        continue;
                    }
                };
                let scenarios = read_u64(s_obj, "scenarios", &ptr, violations);
                let evidenced = read_u64(s_obj, "evidenced", &ptr, violations);
                let reviewed = read_u64(s_obj, "reviewed", &ptr, violations);
                let divergent = read_u64(s_obj, "divergent", &ptr, violations);
                let open_blockers = read_u64(s_obj, "openBlockers", &ptr, violations);
                if !s_obj.get("changes").is_some_and(Value::is_array) {
                    violations.push(schema_violation(
                        "ROADMAP_STATUS_INVALID",
                        format!("{ptr}/changes"),
                        "subject `changes` must be an array",
                    ));
                }
                if let (Some(sc), Some(ev), Some(rv), Some(dv), Some(ob)) =
                    (scenarios, evidenced, reviewed, divergent, open_blockers)
                {
                    if subjects
                        .insert(
                            id.clone(),
                            LiveSubjectCounts {
                                status,
                                scenarios: sc,
                                evidenced: ev,
                                reviewed: rv,
                                divergent: dv,
                                open_blockers: ob,
                            },
                        )
                        .is_some()
                    {
                        violations.push(schema_violation(
                            "ROADMAP_STATUS_INVALID",
                            format!("{ptr}/id"),
                            format!("duplicate subject id `{id}` in status snapshot"),
                        ));
                    }
                }
            }
        }
        None => violations.push(schema_violation(
            "ROADMAP_STATUS_INVALID",
            format!("{rel_label}#/canon/subjects"),
            "`canon.subjects` must be an array",
        )),
    }

    match obj.get("repository").and_then(Value::as_object) {
        Some(repo_obj) => {
            if !repo_obj.get("layers").is_some_and(Value::is_array) {
                violations.push(schema_violation(
                    "ROADMAP_STATUS_INVALID",
                    format!("{rel_label}#/repository/layers"),
                    "`repository.layers` must be an array",
                ));
            }
            if !repo_obj.get("open").is_some_and(Value::is_array) {
                violations.push(schema_violation(
                    "ROADMAP_STATUS_INVALID",
                    format!("{rel_label}#/repository/open"),
                    "`repository.open` must be an array",
                ));
            }
        }
        None => violations.push(schema_violation(
            "ROADMAP_STATUS_INVALID",
            format!("{rel_label}#/repository"),
            "`repository` must be an object with `layers` and `open` arrays",
        )),
    }

    if violations.len() != before {
        return None;
    }
    Some(ParsedStatus {
        generated_at: generated_at?,
        commit: commit?,
        subjects,
    })
}

fn read_u64(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    ptr: &str,
    violations: &mut Vec<RoadmapViolation>,
) -> Option<u64> {
    if let Some(n) = obj.get(key).and_then(Value::as_u64) {
        Some(n)
    } else {
        violations.push(schema_violation(
            "ROADMAP_STATUS_INVALID",
            format!("{ptr}/{key}"),
            format!("`{key}` must be a non-negative integer"),
        ));
        None
    }
}

fn check_freshness(
    repo: &Path,
    cfg: &RoadmapSection,
    status_rel: &str,
    status_commit: &str,
    generated_at: DateTime<Utc>,
    now: DateTime<Utc>,
    violations: &mut Vec<RoadmapViolation>,
) -> bool {
    let max_age = Duration::hours(
        cfg.max_status_age_hours
            .min(i64::MAX.cast_unsigned() / 3600)
            .cast_signed(),
    );
    let future_skew = Duration::minutes(FUTURE_SKEW_MINUTES);

    let head_sha = match git_stdout(repo, &["rev-parse", code_commit::head()]) {
        Some(sha) if is_sha40(&sha) => sha,
        _ => {
            // Outside git: wall-clock window fallback.
            if generated_at <= now + future_skew && now - generated_at <= max_age {
                return true;
            }
            violations.push(RoadmapViolation {
                code: "ROADMAP_STATUS_STALE".to_string(),
                path: status_rel.to_string(),
                message: format!(
                    "status snapshot generatedAt `{}` is outside the {}h freshness window",
                    generated_at.to_rfc3339(),
                    cfg.max_status_age_hours
                ),
                kind: ViolationKind::Stale,
            });
            return false;
        }
    };

    // Condition 1: exact commit match with HEAD.
    if status_commit == head_sha {
        return true;
    }

    // Condition 2: status.commit is an ancestor of HEAD and diff(status.commit..HEAD) only touches status_self_files.
    let self_files: BTreeSet<String> = cfg
        .status_self_files
        .iter()
        .map(|s| normalize_rel_str(Path::new(s)))
        .collect();
    if GitCall::new(repo)
        .args([
            "merge-base",
            "--is-ancestor",
            status_commit,
            code_commit::head(),
        ])
        .run()
        .is_ok()
    {
        let range = format!("{status_commit}..{}", code_commit::head());
        if let Ok(out) = GitCall::new(repo)
            .args([
                "-c",
                "core.quotePath=false",
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                &range,
                "--",
            ])
            .run()
        {
            let changed: Vec<String> = out
                .stdout
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| normalize_rel_str(Path::new(&String::from_utf8_lossy(s).into_owned())))
                .collect();
            if changed.iter().all(|p| self_files.contains(p)) {
                return true;
            }
        }
    }

    // Condition 3 (Option A squash-merge / merge commit freshness):
    // HEAD itself added or modified `status_path` AND generatedAt lies within
    // `[headCommittedAt - max_status_age_hours, headCommittedAt + 5m]`.
    if let Some(head_committed_at) = git_head_committed_at(repo) {
        if head_touched_status_file(repo, status_rel)
            && generated_at <= head_committed_at + future_skew
            && head_committed_at - generated_at <= max_age
        {
            return true;
        }
    }

    violations.push(RoadmapViolation {
        code: "ROADMAP_STATUS_STALE".to_string(),
        path: status_rel.to_string(),
        message: format!(
            "status snapshot commit `{status_commit}` is stale relative to {} `{head_sha}` (non-status commits landed or {} did not update `{status_rel}` within {}h)",
            crate::served::or("HEAD", "the commit judged"),
            crate::served::or("HEAD", "that commit"),
            cfg.max_status_age_hours
        ),
        kind: ViolationKind::Stale,
    });
    false
}

fn git_stdout(repo: &Path, args: &[&str]) -> Option<String> {
    let out = GitCall::new(repo).args(args.iter().copied()).run().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git_head_committed_at(repo: &Path) -> Option<DateTime<Utc>> {
    let raw = git_stdout(repo, &["show", "-s", "--format=%cI", code_commit::head()])?;
    DateTime::parse_from_rfc3339(&raw)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn head_touched_status_file(repo: &Path, status_rel: &str) -> bool {
    // `-m --first-parent` handles both single-parent (squash) commits and 2-parent merge commits cleanly.
    let Ok(out) = GitCall::new(repo)
        .args([
            "-c",
            "core.quotePath=false",
            "diff-tree",
            "-m",
            "--first-parent",
            "--no-commit-id",
            "--name-status",
            "--no-renames",
            "-r",
            "--root",
            "-z",
            code_commit::head(),
        ])
        .run()
    else {
        return false;
    };
    let mut parts = out.stdout.split(|&b| b == 0).filter(|s| !s.is_empty());
    while let (Some(status_bytes), Some(path_bytes)) = (parts.next(), parts.next()) {
        let status = String::from_utf8_lossy(status_bytes);
        let path = normalize_rel_str(Path::new(&String::from_utf8_lossy(path_bytes).into_owned()));
        if path == status_rel && (status == "A" || status == "M") {
            return true;
        }
    }
    false
}

/// Compare `status.canon.subjects` against the live canon ledger across all six core fields:
/// `status`, `scenarios`, `evidenced`, `reviewed`, `divergent`, and `openBlockers`.
fn check_ledger_drift(
    ctx: &GateContext,
    status_rel: &str,
    snapshot_subjects: &BTreeMap<String, LiveSubjectCounts>,
    violations: &mut Vec<RoadmapViolation>,
) -> bool {
    let live = compute_live_subjects(ctx);
    let mut clean = true;

    for (id, expected) in &live {
        match snapshot_subjects.get(id) {
            None => {
                clean = false;
                violations.push(RoadmapViolation {
                    code: "ROADMAP_STATUS_DRIFT".to_string(),
                    path: format!("{status_rel}#/canon/subjects/{id}"),
                    message: format!("live canon subject `{id}` is missing from status snapshot"),
                    kind: ViolationKind::Drift,
                });
            }
            Some(actual) if actual != expected => {
                clean = false;
                violations.push(RoadmapViolation {
                    code: "ROADMAP_STATUS_DRIFT".to_string(),
                    path: format!("{status_rel}#/canon/subjects/{id}"),
                    message: format!(
                        "subject `{id}` drifted from canon ledger: snapshot=(status={}, scenarios={}, evidenced={}, reviewed={}, divergent={}, openBlockers={}), ledger=(status={}, scenarios={}, evidenced={}, reviewed={}, divergent={}, openBlockers={})",
                        actual.status,
                        actual.scenarios,
                        actual.evidenced,
                        actual.reviewed,
                        actual.divergent,
                        actual.open_blockers,
                        expected.status,
                        expected.scenarios,
                        expected.evidenced,
                        expected.reviewed,
                        expected.divergent,
                        expected.open_blockers,
                    ),
                    kind: ViolationKind::Drift,
                });
            }
            Some(_) => {}
        }
    }

    for id in snapshot_subjects.keys() {
        if !live.contains_key(id) {
            clean = false;
            violations.push(RoadmapViolation {
                code: "ROADMAP_STATUS_DRIFT".to_string(),
                path: format!("{status_rel}#/canon/subjects/{id}"),
                message: format!(
                    "status snapshot lists subject `{id}` which does not exist in the canon ledger"
                ),
                kind: ViolationKind::Drift,
            });
        }
    }

    clean
}

fn compute_live_subjects(ctx: &GateContext) -> BTreeMap<String, LiveSubjectCounts> {
    let now = ctx.policy.lint.settings_at(At::Now);
    let review = RuleId::REVIEW_MISSING;
    let distinct_actor = now.rule(review).level != Level::Off && wants_distinct_actor(now, review);
    let evidenced_keys = canon_gate::spec_coverage::evidenced_scenarios(ctx);
    let blockers = open_blockers(ctx);
    let all_scenarios = latest_scenarios(ctx);

    let mut out = BTreeMap::new();
    for subject in latest_subjects(ctx) {
        if subject.status == SubjectStatus::Retired {
            continue;
        }
        let counted: Vec<_> = all_scenarios
            .iter()
            .copied()
            .filter(|sc| {
                sc.subject_id.as_ref() == Some(&subject.subject_id) && !is_excluded(now, sc)
            })
            .collect();
        let mut evidenced = 0u64;
        let mut reviewed = 0u64;
        let mut divergent = 0u64;
        for sc in &counted {
            let key = (sc.project_id.clone(), sc.scenario_id.clone());
            if evidenced_keys.contains(&key) {
                evidenced += 1;
            }
            if review_gap(ctx, sc, distinct_actor).is_none() {
                reviewed += 1;
            }
            if canon_gate::acceptance::uncovered_divergence(ctx, sc).is_some() {
                divergent += 1;
            }
        }
        let changes = subject_change_ids(ctx, subject);
        let open_blocker_count = blockers
            .iter()
            .filter(|f| changes.contains(&f.change_id))
            .count() as u64;
        out.insert(
            subject.subject_id.as_str().to_string(),
            LiveSubjectCounts {
                status: subject_status_str(subject.status),
                scenarios: counted.len() as u64,
                evidenced,
                reviewed,
                divergent,
                open_blockers: open_blocker_count,
            },
        );
    }
    out
}

fn subject_status_str(status: SubjectStatus) -> &'static str {
    match status {
        SubjectStatus::Proposed => "proposed",
        SubjectStatus::Specced => "specced",
        SubjectStatus::Building => "building",
        SubjectStatus::Verifying => "verifying",
        SubjectStatus::Shipped => "shipped",
        SubjectStatus::Adopted => "adopted",
        SubjectStatus::Hotfixed => "hotfixed",
        SubjectStatus::Retired => "retired",
    }
}

fn is_sha40(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Optional structured sections passed through verbatim from `roadmap.status_path`.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatusExtras {
    pub(crate) layers: Option<Value>,
    pub(crate) rows: Option<Value>,
    pub(crate) questions_waiting: Option<Value>,
}

/// Read `layers`, `rows`, and `questionsWaiting` from a configured status file when present and valid JSON.
pub(crate) fn read_status_extras(repo: &Path, status_path: &Path) -> Option<StatusExtras> {
    let raw = contained_text(repo, status_path).ok()??.ok()?;
    let doc: Value = serde_json::from_str(&raw).ok()?;
    let obj = doc.as_object()?;
    let repo_obj = obj.get("repository").and_then(Value::as_object);
    let layers = repo_obj
        .and_then(|r| r.get("layers"))
        .or_else(|| obj.get("layers"))
        .or_else(|| obj.get("x-layers"))
        .cloned();
    let rows = repo_obj
        .and_then(|r| r.get("rows"))
        .or_else(|| obj.get("rows"))
        .or_else(|| obj.get("x-rows"))
        .cloned();
    let questions_waiting = repo_obj
        .and_then(|r| r.get("questionsWaiting"))
        .or_else(|| obj.get("questionsWaiting"))
        .or_else(|| obj.get("x-questionsWaiting"))
        .cloned();
    if layers.is_none() && rows.is_none() && questions_waiting.is_none() {
        return None;
    }
    Some(StatusExtras {
        layers,
        rows,
        questions_waiting,
    })
}
