//! `canon works ask`, `wait` and `block`: what keeps a work, or what it keeps, from going on.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use canon_model::work_event::{WaitKind, WorkQuestion, WorkSettlement, WorkState, WorkStop};
use canon_model::WorkContent;
use canon_store::git::GitCall;
use chrono::Utc;

use super::act::{self, Call};
use super::arguments::at;
use super::compare::is_repository;
use super::place::{db_error, Place};
use super::report::WorkEventReport;
use super::{find, open_state, view};
use crate::cli::works::{WorkAskArgs, WorkStopArgs, WorkWaitArgs};
use crate::cli_error::{refused, CliError};

type WorkNode = (String, String);

/// Parsed semantic version `(major, minor, patch, pre_release)` for release wait comparisons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SemVer {
    pub(crate) major: u64,
    pub(crate) minor: u64,
    pub(crate) patch: u64,
    pub(crate) pre: Option<String>,
}

/// Parses a strict semantic version (optional leading `v`, optional `-prerelease`, optional `+build`).
pub(crate) fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let without_v = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let without_build = without_v.split('+').next().unwrap_or(without_v);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
        Some(_) => return None,
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// Compares two SemVer 2.0.0 pre-release strings (§11.4).
fn cmp_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ap), Some(bp)) => {
                let ord = match (ap.parse::<u64>(), bp.parse::<u64>()) {
                    (Ok(an), Ok(bn)) => an.cmp(&bn),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => ap.cmp(bp),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Returns true when `actual >= target` under semantic version ordering (stable > pre-release).
pub(crate) fn semver_ge(actual: &SemVer, target: &SemVer) -> bool {
    match (actual.major, actual.minor, actual.patch).cmp(&(target.major, target.minor, target.patch))
    {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (&actual.pre, &target.pre) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(a), Some(t)) => cmp_prerelease(a, t) != std::cmp::Ordering::Less,
        },
    }
}

/// Parses `<owner/repo>@<semver>` for `WaitKind::Release`.
pub(crate) fn parse_release_ref(raw: &str) -> Option<(&str, SemVer)> {
    let (repo, version) = raw.trim().split_once('@')?;
    if !is_repository(repo) {
        return None;
    }
    Some((repo, parse_semver(version)?))
}

/// Returns true when `reference` looks like `<owner/repo>#<N>` or a structured ticket `<PREFIX>-<N>`.
fn is_work_ref_shape(reference: &str) -> bool {
    let trimmed = reference.trim();
    if trimmed.is_empty() || trimmed.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if let Some((repo, num)) = trimmed.split_once('#') {
        if is_repository(repo) && !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    if let Some((prefix, num)) = trimmed.split_once('-') {
        if (2..=12).contains(&prefix.len())
            && prefix.bytes().all(|b| b.is_ascii_uppercase())
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// Returns the first existing git tag in `repo` whose parsed semver satisfies `tag >= target`.
fn matching_released_tag(repo: &Path, target: &SemVer) -> Option<String> {
    let output = GitCall::new(repo).args(["tag", "--list"]).run().ok()?;
    let stdout = String::from_utf8(output.stdout).ok()?;
    for line in stdout.lines() {
        let tag = line.trim();
        if let Some(ver) = parse_semver(tag) {
            if semver_ge(&ver, target) {
                return Some(tag.to_string());
            }
        }
    }
    None
}

fn display_node(node: &WorkNode, here: &str) -> String {
    if node.0 == here {
        node.1.clone()
    } else {
        format!("{}:{}", node.0, node.1)
    }
}

/// Directed standing dependency edges (`blocker -> blocked`) across all readable open works,
/// covering standing `block` (`blocker -> target`) and `wait` on another work (`target -> waiter`).
pub(crate) fn open_block_edges(place: &Place) -> Result<Vec<(WorkNode, WorkNode)>, CliError> {
    let conn = place.db.conn();
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let readable: Vec<&str> = place
        .covered
        .iter()
        .filter(|held| held.readable)
        .map(|held| held.name.as_str())
        .collect();
    let readable_json = serde_json::Value::from(readable.as_slice()).to_string();
    let keys: Vec<i64> = conn
        .prepare_cached(
            "SELECT DISTINCT work.key FROM event
             JOIN work ON work.key = event.work
             JOIN repository ON repository.id = work.repository
             WHERE work.state = 'open'
               AND repository.name IN (SELECT value FROM json_each(?1))
               AND json_extract(event.body, '$.event') IN ('block', 'wait')",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map([&readable_json], |row| row.get(0))?;
            rows.collect()
        })
        .map_err(sql)?;
    let mut edges = Vec::new();
    for key in keys {
        let work = find::load(place, key)?;
        if work.hidden {
            continue;
        }
        let here_node = (work.repository.clone(), work.id.clone());
        for wait in view::waits(&work) {
            if wait.settled.is_some() {
                continue;
            }
            if wait.kind == "block" {
                let to = if let Some(dest) = find::anywhere(place, &wait.on)? {
                    (dest.repository, dest.id)
                } else {
                    let (repo, id) = wait
                        .on
                        .rsplit_once(':')
                        .unwrap_or((work.repository.as_str(), wait.on.as_str()));
                    (repo.to_string(), id.to_string())
                };
                edges.push((here_node.clone(), to));
            } else if wait.kind == "wait" {
                let target = if let Some(found) = find::anywhere(place, &wait.on)? {
                    Some(found)
                } else if let Some(ref_val) = wait.reference.as_deref() {
                    find::anywhere(place, ref_val)?
                } else {
                    None
                };
                if let Some(target) = target {
                    edges.push(((target.repository, target.id), here_node.clone()));
                }
            }
        }
    }
    Ok(edges)
}

/// Checks whether adding `from -> to` to the standing block graph forms a cycle, returning the cycle path if so.
fn find_cycle(
    edges: &[(WorkNode, WorkNode)],
    from: &WorkNode,
    to: &WorkNode,
) -> Option<Vec<WorkNode>> {
    if from == to {
        return Some(vec![from.clone(), to.clone()]);
    }
    let mut adj: HashMap<&WorkNode, Vec<&WorkNode>> = HashMap::new();
    for (src, dst) in edges {
        adj.entry(src).or_default().push(dst);
    }
    let mut visited: HashSet<&WorkNode> = HashSet::new();
    let mut parent: HashMap<&WorkNode, &WorkNode> = HashMap::new();
    let mut queue: VecDeque<&WorkNode> = VecDeque::new();
    visited.insert(to);
    queue.push_back(to);
    while let Some(curr) = queue.pop_front() {
        for &next in adj.get(curr).into_iter().flatten() {
            if !visited.insert(next) {
                continue;
            }
            parent.insert(next, curr);
            if next == from {
                let mut rev_path = vec![from.clone()];
                let mut cursor = next;
                while let Some(&prev) = parent.get(cursor) {
                    rev_path.push(prev.clone());
                    cursor = prev;
                }
                rev_path.push(from.clone());
                rev_path.reverse();
                return Some(rev_path);
            }
            queue.push_back(next);
        }
    }
    None
}

fn ask(args: &WorkAskArgs) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "works ask", "id": args.id, "whom": args.whom, "ref": args.reference, "note": args.note,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        open_state::require_open(&call.found)?;
        let question = WorkQuestion {
            whom: args.whom.clone(),
            reference: args.reference.clone(),
            note: args.note.clone(),
        };
        Ok((call.hold_of_caller()?, vec![WorkContent::Ask(question)]))
    })
}

/// Stateless argument checks for `canon works wait` (called from `validators::run`).
pub(crate) fn check_wait(args: &WorkWaitArgs) -> Result<(), CliError> {
    let explicit_kind = args.wait_kind.map(WaitKind::from);
    let on_text = match (args.on.as_deref(), explicit_kind) {
        (Some(on), _) => on,
        (None, Some(WaitKind::Due)) => "due date",
        (None, _) => {
            return Err(at(
                refused(
                    "INPUT_INVALID",
                    "`--on` is required unless `--wait-kind due` is given",
                ),
                "/on",
            )
            .hint(atip::Hint::text(
                "pass `--on <what>`, or `--wait-kind due --until <TIMESTAMP>` for a due-date wait",
            )));
        }
    };
    let effective_kind = explicit_kind.unwrap_or_else(|| WaitKind::infer_from_what(on_text));
    let note_nonempty = args
        .note
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    match effective_kind {
        WaitKind::Due => {
            if args.until.is_none() {
                return Err(at(
                    refused(
                        "INPUT_INVALID",
                        "a `due` wait requires `--until <TIMESTAMP>`",
                    ),
                    "/until",
                )
                .hint(atip::Hint::text(
                    "pass an RFC 3339 timestamp with `--until`",
                )));
            }
        }
        WaitKind::Window => {
            if args.until.is_none() {
                return Err(at(
                    refused(
                        "INPUT_INVALID",
                        "a `window` wait requires `--until <TIMESTAMP>`",
                    ),
                    "/until",
                )
                .hint(atip::Hint::text(
                    "pass both `--until <TIMESTAMP>` and `--note <TEXT>` for a window wait",
                )));
            }
            if !note_nonempty {
                return Err(at(
                    refused("INPUT_INVALID", "a `window` wait requires `--note <TEXT>`"),
                    "/note",
                )
                .hint(atip::Hint::text(
                    "describe the window with `--note <TEXT>`",
                )));
            }
        }
        WaitKind::Other => {
            if explicit_kind.is_some() && !note_nonempty {
                return Err(at(
                    refused(
                        "INPUT_INVALID",
                        "an explicit `other` wait requires `--note <TEXT>`",
                    ),
                    "/note",
                )
                .hint(atip::Hint::text(
                    "describe why the work is waiting with `--note <TEXT>`",
                )));
            }
        }
        WaitKind::Release => {
            let Some(ref_val) = args.reference.as_deref() else {
                return Err(at(
                    refused(
                        "INPUT_INVALID",
                        "a `release` wait requires `--ref <owner/repo>@<semver>`",
                    ),
                    "/ref",
                )
                .hint(atip::Hint::text(
                    "pass `--ref <owner/repo>@<major.minor.patch>`",
                )));
            };
            if parse_release_ref(ref_val).is_none() {
                return Err(at(
                    refused(
                        "INPUT_INVALID",
                        format!("`{ref_val}` is not `<owner/repo>@<semver>`"),
                    ),
                    "/ref",
                )
                .hint(atip::Hint::text(
                    "name the repository and semantic version, such as `acme/shop@1.2.0`",
                )));
            }
        }
        WaitKind::Work | WaitKind::Person | WaitKind::DeployWindow => {}
    }
    Ok(())
}

fn wait_call(args: &WorkWaitArgs) -> Result<(WorkEventReport, bool), CliError> {
    let explicit_kind = args.wait_kind.map(WaitKind::from);
    let on_text = args.on.clone().unwrap_or_else(|| "due date".to_string());
    let effective_kind = explicit_kind.unwrap_or_else(|| WaitKind::infer_from_what(&on_text));
    let asked = serde_json::json!({
        "call": "works wait",
        "id": args.id,
        "on": on_text,
        "waitKind": explicit_kind.map(WaitKind::as_str),
        "ref": args.reference,
        "note": args.note,
        "until": args.until,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        open_state::require_open(&call.found)?;

        let target_on = find::anywhere(&call.place, &on_text)?;
        let target_ref = match args.reference.as_deref() {
            Some(r) => find::anywhere(&call.place, r)?,
            None => None,
        };
        let linked_work = target_ref.as_ref().or(target_on.as_ref());

        // Stateful kind-specific checks.
        match effective_kind {
            WaitKind::Release => {
                if let Some((rel_repo, target_ver)) =
                    args.reference.as_deref().and_then(parse_release_ref)
                {
                    if rel_repo == call.place.here {
                        if let Some(tag) = matching_released_tag(&call.place.repo, &target_ver) {
                            let ref_val = args.reference.as_deref().unwrap_or_default();
                            return Err(at(
                                refused(
                                    "WORK_STATE_CONFLICT",
                                    format!(
                                        "release `{ref_val}` is already satisfied by existing tag `{tag}`"
                                    ),
                                ),
                                "/ref",
                            )
                            .hint(atip::Hint::text(
                                "the release has already shipped; proceed without adding a release wait",
                            )));
                        }
                    }
                }
            }
            WaitKind::Work => {
                if let Some(existing) = linked_work {
                    if existing.state() != WorkState::Open {
                        return Err(at(
                            refused(
                                "WORK_STATE_CONFLICT",
                                format!(
                                    "work `{}` is already {}; cannot wait on a finished work",
                                    existing.id,
                                    existing.state().as_str()
                                ),
                            ),
                            if target_ref.is_some() { "/ref" } else { "/on" },
                        )
                        .hint(atip::Hint::text(
                            "the prerequisite work has already ended; proceed or name an open work",
                        )));
                    }
                } else {
                    let valid_ref = args.reference.as_deref().is_some_and(is_work_ref_shape);
                    if !valid_ref {
                        return Err(at(
                            refused(
                                "INPUT_INVALID",
                                "a `work` wait requires an open work id or `--ref <owner/repo>#<N>` / `<PREFIX>-<N>`",
                            ),
                            "/ref",
                        )
                        .hint(atip::Hint::text(
                            "pass `--ref <owner/repo>#<N>`, a ticket id, or an open canon work id",
                        )));
                    }
                }
            }
            WaitKind::Due
            | WaitKind::Window
            | WaitKind::Person
            | WaitKind::DeployWindow
            | WaitKind::Other => {}
        }

        // Check dependency cycles when waiting on any existing work (via `--on` or `--ref`).
        if let Some(work) = linked_work {
            let from = (work.repository.clone(), work.id.clone());
            let to = (call.found.repository.clone(), call.found.id.clone());
            let edges = open_block_edges(&call.place)?;
            if let Some(cycle) = find_cycle(&edges, &from, &to) {
                let path = cycle
                    .iter()
                    .map(|node| display_node(node, &call.place.here))
                    .collect::<Vec<_>>()
                    .join(" -> ");
                let field = if target_on.is_some() { "/on" } else { "/ref" };
                return Err(at(
                    refused(
                        "DEPENDENCY_CYCLE_CONFLICT",
                        format!(
                            "waiting on `{}` would create a dependency cycle: {path}",
                            display_node(&from, &call.place.here)
                        ),
                    ),
                    field,
                )
                .hint(atip::Hint::text(
                    "settle an existing standing wait or block in the cycle before adding this dependency",
                )));
            }
        }

        // Canonicalize `what` when `--on` itself names a work.
        let what = match target_on {
            Some(work) => {
                if work.repository == call.place.here {
                    work.id
                } else {
                    format!("{}:{}", work.repository, work.id)
                }
            }
            None => on_text.clone(),
        };

        let stop = WorkStop {
            what,
            wait_kind: Some(effective_kind),
            reference: args.reference.clone(),
            note: args.note.clone(),
            until: args.until,
        };
        let mut contents = vec![WorkContent::Wait(stop)];

        // Atomically auto-settle standing `Due` waits according to wait kind rules.
        let now = Utc::now();
        let standing_stops: Vec<_> = call
            .found
            .work
            .stops()
            .filter(|s| {
                s.kind == "wait"
                    && s.wait_kind == Some(WaitKind::Due)
                    && !call.found.work.events.iter().any(|later| {
                        matches!(&later.content, WorkContent::Settle(end) if end.of == s.id)
                    })
            })
            .collect();
        match effective_kind {
            WaitKind::Due => {
                for old_due in standing_stops {
                    contents.push(WorkContent::Settle(WorkSettlement {
                        of: old_due.id,
                        reference: None,
                        note: Some("superseded by new due".to_string()),
                    }));
                }
            }
            WaitKind::Work
            | WaitKind::Release
            | WaitKind::Window
            | WaitKind::Person
            | WaitKind::DeployWindow => {
                for old_due in standing_stops {
                    if old_due.until.is_some_and(|u| u <= now) {
                        contents.push(WorkContent::Settle(WorkSettlement {
                            of: old_due.id,
                            reference: None,
                            note: Some("superseded by standing prerequisite wait".to_string()),
                        }));
                    }
                }
            }
            WaitKind::Other => {}
        }

        Ok((call.hold_of_caller()?, contents))
    })
}

fn block_call(args: &WorkStopArgs) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "works block", "id": args.id, "on": args.on, "ref": args.reference, "note": args.note, "until": serde_json::Value::Null,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        open_state::require_open(&call.found)?;
        let Some(target) = find::anywhere(&call.place, &args.on)? else {
            return Err(at(
                refused(
                    "BLOCK_TARGET_NOT_FOUND",
                    format!("there is no work `{}` to block", args.on),
                ),
                "/on",
            )
            .hint(atip::Hint::text(
                "`canon works list` shows open works; name a work in another repository as `<owner/name>:<id>`",
            )));
        };
        let from = (call.found.repository.clone(), call.found.id.clone());
        let to = (target.repository.clone(), target.id.clone());
        let edges = open_block_edges(&call.place)?;
        if let Some(cycle) = find_cycle(&edges, &from, &to) {
            let path = cycle
                .iter()
                .map(|node| display_node(node, &call.place.here))
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(at(
                refused(
                    "DEPENDENCY_CYCLE_CONFLICT",
                    format!(
                        "blocking `{}` would create a dependency cycle: {path}",
                        display_node(&to, &call.place.here)
                    ),
                ),
                "/on",
            )
            .hint(atip::Hint::text(
                "settle an existing standing block in the cycle before adding this dependency",
            )));
        }
        let what = if target.repository == call.place.here {
            target.id
        } else {
            format!("{}:{}", target.repository, target.id)
        };
        let stop = WorkStop {
            what,
            wait_kind: None,
            reference: args.reference.clone(),
            note: args.note.clone(),
            until: None,
        };
        Ok((call.hold_of_caller()?, vec![WorkContent::Block(stop)]))
    })
}

fn say(report: &WorkEventReport, what: &str) {
    crate::say!(
        false,
        "{} {what}. `canon works settle {} --event {} --note '<the answer>'` ends it",
        report.id,
        report.id,
        report.event
    );
}

pub(crate) fn run_ask(args: &WorkAskArgs) -> u8 {
    act::emit("canon works ask", args.json, ask(args), |report| {
        say(report, &format!("waits for an answer of {}", args.whom));
    })
}

pub(crate) fn run_wait(args: &WorkWaitArgs) -> u8 {
    let label = args.on.as_deref().unwrap_or("due date");
    act::emit("canon works wait", args.json, wait_call(args), |report| {
        say(report, &format!("waits for {label}"));
    })
}

pub(crate) fn run_block(args: &WorkStopArgs) -> u8 {
    act::emit("canon works block", args.json, block_call(args), |report| {
        say(report, &format!("blocks {}", args.on));
    })
}
