//! `canon works ask`, `wait` and `block`: what keeps a work, or what it keeps, from going on.

use std::collections::{HashMap, HashSet, VecDeque};

use canon_model::work_event::{WorkQuestion, WorkStop};
use canon_model::WorkContent;

use super::act::{self, Call};
use super::arguments::at;
use super::place::{db_error, Place};
use super::report::WorkEventReport;
use super::{find, open_state, view};
use crate::cli::works::{WorkAskArgs, WorkStopArgs, WorkWaitArgs};
use crate::cli_error::{refused, CliError};

type Until = Option<chrono::DateTime<chrono::Utc>>;
type WorkNode = (String, String);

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
                if let Some(target) = find::anywhere(place, &wait.on)? {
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

fn stop(
    name: &str,
    args: &WorkStopArgs,
    until: Until,
) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": name, "id": args.id, "on": args.on, "ref": args.reference, "note": args.note, "until": until,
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
        let what = if name == "works block" {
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
            if target.repository == call.place.here {
                target.id
            } else {
                format!("{}:{}", target.repository, target.id)
            }
        } else {
            // a work is written with its whole id; anything else as it was given
            match find::anywhere(&call.place, &args.on)? {
                Some(work) => {
                    let from = (work.repository.clone(), work.id.clone());
                    let to = (call.found.repository.clone(), call.found.id.clone());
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
                                    "waiting on `{}` would create a dependency cycle: {path}",
                                    display_node(&from, &call.place.here)
                                ),
                            ),
                            "/on",
                        )
                        .hint(atip::Hint::text(
                            "settle an existing standing wait or block in the cycle before adding this dependency",
                        )));
                    }
                    if work.repository == call.place.here {
                        work.id
                    } else {
                        format!("{}:{}", work.repository, work.id)
                    }
                }
                None => args.on.clone(),
            }
        };
        let stop = WorkStop {
            what,
            reference: args.reference.clone(),
            note: args.note.clone(),
            until,
        };
        let content = if name == "works block" {
            WorkContent::Block(stop)
        } else {
            WorkContent::Wait(stop)
        };
        Ok((call.hold_of_caller()?, vec![content]))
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
    let until = args.until;
    let args = &args.stop;
    act::emit(
        "canon works wait",
        args.json,
        stop("works wait", args, until),
        |report| {
            say(report, &format!("waits for {}", args.on));
        },
    )
}

pub(crate) fn run_block(args: &WorkStopArgs) -> u8 {
    act::emit(
        "canon works block",
        args.json,
        stop("works block", args, None),
        |report| {
            say(report, &format!("blocks {}", args.on));
        },
    )
}
