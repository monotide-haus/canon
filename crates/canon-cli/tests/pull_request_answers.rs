//! `canon gate check --pull-request` answers from the records it picks as it does from all of them.
//!
//! Each case is a small repository whose two sides, the shop and the bank, are entangled in one way. The pull request of the shop
//! is judged in this process by the records picked and by every record ([`Reads`]), and the two answers are held to each other
//! whole: the exit, the failure, the verdict, the reasons, the violations and what the report counts.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
#[path = "support/two_sides.rs"]
mod two_sides;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use canon_cli::gate::{check, Answer, CheckAsked, Reads};
use canon_cli::links::PullRequestRef;
use canon_gate::{PolicyResolution, SpecCoverage};
use canon_model::RecordKind;
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use tempfile::TempDir;

use two_sides::{
    canon, commit, naming, put, repo, sample, settle, tear, time, ARCHIVE, BANK, LEDGER, SHOP,
};

// ------------------------------------------------------------------------------------------------ records written by hand

/// The newest record of `kind` in the ledger that names `text`, changed as `edit` says and written now.
fn again(repo: &Path, kind: RecordKind, text: &str, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let held = naming(repo, LEDGER, kind.as_str(), text)
        .iter()
        .flat_map(|file| records::records_in(file))
        .max_by_key(|body| body["at"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("no {} names {text}", kind.as_str()));
    let mut body = held;
    body["at"] = time(Utc::now());
    edit(&mut body);
    put(repo, LEDGER, kind, body)
}

/// Whose a record is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Ours,
    Theirs,
}

/// A record of `kind` that is of the shop or of the bank as far as its kind says whose it is.
fn of(kind: RecordKind, whose: Whose) -> Value {
    let side = match whose {
        Whose::Ours => SHOP,
        Whose::Theirs => BANK,
    };
    let scenario = format!("{}.01", side.feature);
    let mut body = sample(kind);
    let edits: Vec<(&str, Value)> = match kind {
        RecordKind::Change => vec![
            ("change_id", side.change.into()),
            ("subject_ids", json!([side.subject])),
        ],
        RecordKind::Task | RecordKind::Run | RecordKind::Trajectory => {
            vec![("task_id", format!("{}#1", side.change).into())]
        }
        RecordKind::Scenario => vec![
            ("project_id", "root".into()),
            ("scenario_id", scenario.into()),
            ("subject_id", side.subject.into()),
        ],
        RecordKind::Review | RecordKind::Divergence => vec![
            ("project_id", "root".into()),
            ("scenario_id", scenario.into()),
        ],
        RecordKind::Evidence => vec![
            ("project_id", "root".into()),
            ("scenario_id", scenario.into()),
            ("task_id", format!("{}#1", side.change).into()),
        ],
        RecordKind::Subject => vec![
            ("subject_id", side.subject.into()),
            ("change_ids", json!([side.change])),
        ],
        RecordKind::Finding | RecordKind::ChangeState | RecordKind::FindingSettlement => {
            vec![("change_id", side.change.into())]
        }
        RecordKind::WorkflowEvent => vec![
            ("change_id", side.change.into()),
            ("workflow", "delivery@1.0.0".into()),
        ],
        RecordKind::ScenarioState => vec![
            ("project_id", "root".into()),
            ("scenario_id", scenario.into()),
            ("superseded_by", json!([format!("{}.02", side.feature)])),
        ],
        RecordKind::StrategyItem => vec![("source_task_id", format!("{}#1", side.change).into())],
        // of no change
        RecordKind::WorkEvent
        | RecordKind::PreservationEvent
        | RecordKind::ItemEvent
        | RecordKind::DirectiveEvent => Vec::new(),
    };
    for (field, value) in edits {
        body[field] = value;
    }
    body
}

/// Takes the subject to `status` with `changes` from now on; `advised` when advisory mode let the move past.
fn stand(repo: &Path, subject: &str, status: &str, advised: bool, changes: Option<&[&str]>) {
    let name = format!("\"subject_id\": \"{subject}\"");
    again(repo, RecordKind::Subject, &name, |body| {
        body["status"] = status.into();
        if let Some(changes) = changes {
            body["change_ids"] = json!(changes);
        }
        body.as_object_mut().unwrap().remove("advisory");
        if advised {
            body["advisory"] = json!({
                "until": "2026-12-31",
                "policy": format!("sha256:{}", "a".repeat(64)),
                "passed": [],
            });
        }
    });
}

fn decide(repo: &Path, change: &str, state: &str, reason: &str) {
    let mut body = sample(RecordKind::ChangeState);
    body["change_id"] = change.into();
    body["at"] = time(Utc::now());
    body["state"] = state.into();
    body["reason"] = reason.into();
    body["quoted_from"]["exact"] = reason.into();
    body["activity"] = match state {
        "approved" => "approval",
        "dropped" => "drop",
        _ => "deferral",
    }
    .into();
    let name = format!("\"change_id\": \"{change}\"");
    let before = naming(repo, LEDGER, "change_state", &name);
    let before = before.iter().flat_map(|file| records::records_in(file));
    if let Some(before) = before.max_by_key(|body| body["at"].as_str().map(str::to_string)) {
        body["supersedes"] = before["digest"].clone();
    }
    put(repo, LEDGER, RecordKind::ChangeState, body);
}

/// The finding `seq` of `round` of the shop or the bank, open, changed as `edit` says.
fn find(repo: &Path, change: &str, round: u32, seq: u32, edit: impl FnOnce(&mut Value)) {
    let name = format!("\"change_id\": \"{change}\"");
    again(repo, RecordKind::Finding, &name, |body| {
        for closed in ["resolution_sha", "first_fixed", "closed_at"] {
            body.as_object_mut().unwrap().remove(closed);
        }
        body["disposition"] = "open".into();
        body["activity"] = "finding-raised".into();
        body["round"] = round.into();
        body["seq"] = seq.into();
        body["summary"] = format!("finding {round}.{seq}").into();
        edit(body);
    });
}

fn step(repo: &Path, change: &str, seq: u32, edit: impl FnOnce(&mut Value)) {
    let mut body = sample(RecordKind::WorkflowEvent);
    body["at"] = time(Utc::now());
    body["change_id"] = change.into();
    body["seq"] = seq.into();
    body["workflow"] = "delivery@1.0.0".into();
    body.as_object_mut().unwrap().remove("from");
    edit(&mut body);
    put(repo, LEDGER, RecordKind::WorkflowEvent, body);
}

/// Changes the text of the file at `path` of `repo`, where `from` stands once.
fn edit(repo: &Path, path: &str, from: &str, to: &str) {
    let path = repo.join(path);
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from:?} in {text}");
    std::fs::write(path, text.replace(from, to)).unwrap();
}

/// Gives the scenario `number` of the shop's feature to `subject` and the flow of `change`.
fn give(repo: &Path, number: &str, subject: &str, change: &str) {
    let path = ".canon/specs/kind=feature/area=shop/cart.feature";
    let text = std::fs::read_to_string(repo.join(path)).unwrap();
    let end = text.find(&format!("@shop.cart.{number}")).unwrap();
    let start = text[..end].rfind("@subject:").unwrap();
    let tags = text[start..end]
        .replace("@subject:shop", &format!("@subject:{subject}"))
        .replace("@flow:cart-save.", &format!("@flow:{change}."));
    let text = format!("{}{tags}{}", &text[..start], &text[end..]);
    std::fs::write(repo.join(path), text).unwrap();
}

fn retire(repo: &Path, scenario: &str) {
    let mut body = of(RecordKind::ScenarioState, Whose::Ours);
    body["scenario_id"] = scenario.into();
    body["state"] = "retired".into();
    body.as_object_mut().unwrap().remove("superseded_by");
    put(repo, LEDGER, RecordKind::ScenarioState, body);
}

fn append(repo: &Path, path: &str, more: &str) {
    let path = repo.join(path);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, format!("{}\n{more}", text.trim_end())).unwrap();
}

/// Two roles kept apart, so that one actor who holds both breaks a rule.
const DELIVERY: &str = "schema: workflow/1
id: delivery
version: 1.0.0
title: Delivery
separate:
  - [implementer, owner]
steps:
  - {id: build, title: Build, role: implementer, evidence: {required: false, kind: path}, next: [accept]}
  - {id: accept, title: Accept, role: owner, evidence: {required: false, kind: path}, next: []}
";

/// `workflows.root` with [`DELIVERY`] locked, and `extra` lines of the section.
fn workflows(repo: &Path, extra: &str) {
    append(
        repo,
        "canon.yaml",
        &format!("workflows:\n  root: workflows\n{extra}"),
    );
    std::fs::create_dir_all(repo.join("workflows/delivery")).unwrap();
    std::fs::write(repo.join("workflows/delivery/1.0.0.yaml"), DELIVERY).unwrap();
    canon(repo, &["workflows", "lock"]);
}

// ------------------------------------------------------------------------------------------------ the policies

/// Every clause of a policy a verdict turns on, held against the subjects that are being verified or have shipped.
const STRICT: &str = "spec_coverage:
  require_evidence: true
  scope: [verifying, shipped]
  require_cases: [failure]
  require_review: {}
  require_audit: {rate: 1}
  require_ci_run: {scope: [verifying, shipped]}
  require_proof: {}
  disallow_unowned: true
  disallow_dangling_references: true
reviews: {max_rounds: 1}
staleness: {mode: require, max_commits_behind: 1}
risk_tiers:
  high: {rank: 1, paths: [\"**\"], effects: [], min_human_approvals: 1}
trust_required: {test-run: human}
test_targets: {mode: require}
experimental:
  evidence_binding: {mode: require, strength: report}
";

/// The same clauses held against every scenario there is.
const EVERYWHERE: &str = "spec_coverage:
  require_evidence: true
  require_cases: [failure]
  require_review: {scope: [], distinct_actor: true, block_on_findings: true}
  require_audit: {rate: 1, scope: []}
  require_ci_run: {scope: []}
  require_proof: {scope: []}
  disallow_unowned: true
  disallow_dangling_references: true
reviews: {max_rounds: 1, since: 2026-01-01}
staleness: {mode: require, max_commits_behind: 1}
";

/// One clause at a time, so that none is hidden behind another; each by the field of the policy it sets.
fn clauses() -> Vec<(&'static str, String)> {
    let coverage =
        |clause: &str| format!("spec_coverage:\n  scope: [verifying, shipped]\n  {clause}\n");
    let mut all = vec![
        ("no policy", String::new()),
        ("strict", STRICT.to_string()),
        ("everywhere", EVERYWHERE.to_string()),
    ];
    for clause in [
        "require_evidence: true",
        "require_cases: [failure]",
        "require_review: {}",
        "require_audit: {rate: 1}",
        "require_ci_run: {}",
        "require_proof: {}",
        "disallow_unowned: true",
        "disallow_dangling_references: true",
        "exclude_lanes: [later]",
        "require_nothing: known",
    ] {
        all.push((clause, coverage(clause)));
    }
    for clause in [
        "reviews: {max_rounds: 1}",
        "reviews: {max_rounds: 1, since: 2026-01-01}",
        "reviews: {max_rounds: none}",
        "staleness: {mode: require, max_commits_behind: 1}",
        "risk_tiers: {high: {rank: 1, paths: [\"**\"], effects: [], min_human_approvals: 1}}",
        "risk_tiers: known",
        "risk_routing: {human: true}",
        "trust_required: {test-run: human}",
        "test_targets: {mode: require}",
        "experimental: {evidence_binding: {mode: require, strength: report}}",
    ] {
        all.push((clause, format!("{clause}\n")));
    }
    all
}

/// Fails to compile when the policy gains a field: [`clauses`] and [`STRICT`] are then to set it.
#[expect(
    clippy::unneeded_field_pattern,
    reason = "each field is named so that a new one does not compile"
)]
fn every_field_of_the_policy_is_named_above(policy: PolicyResolution) {
    let PolicyResolution {
        trust_required: _,
        // counted by the dashboard, never a verdict
        trust_sample: _,
        staleness: _,
        risk_routing: _,
        risk_tiers: _,
        spec_coverage,
        evidence_binding: _,
        reviews: _,
        test_targets: _,
        diagnostics: _,
    } = policy;
    if let Some(SpecCoverage::Active {
        require_evidence: _,
        scope: _,
        exclude_lanes: _,
        require_cases: _,
        require_review: _,
        require_audit: _,
        require_ci_run: _,
        require_proof: _,
        disallow_unowned: _,
        disallow_dangling_references: _,
    }) = spec_coverage
    {}
}

// ------------------------------------------------------------------------------------------------ the entanglements

/// One way the records of the two sides are entangled.
struct Case {
    name: &'static str,
    tangle: fn(&Path),
    /// Whether the check is asked about the range that tangles them.
    ranged: bool,
    /// Whether the picked records can tell the answer; where they cannot, every record is read.
    picked: bool,
}

const fn case(name: &'static str, tangle: fn(&Path)) -> Case {
    Case {
        name,
        tangle,
        ranged: false,
        picked: true,
    }
}

const CASES: &[Case] = &[
    case("two sides apart", |_| {}),
    case("the change made a scenario of another subject", |r| {
        give(r, "02", "bank", "cart-save");
    }),
    case("another subject has the failure case of the surface", |r| {
        give(r, "02", "bank", "pay-now");
    }),
    case(
        "another subject's failure case of the surface is retired",
        |r| {
            give(r, "02", "bank", "pay-now");
            retire(r, "shop.cart.02");
        },
    ),
    case("nobody's scenario is on the surface", |r| {
        give(r, "02", "nobody", "pay-now");
    }),
    case(
        "a scenario of ours and one of theirs supersede each other",
        |r| {
            for (from, to) in [
                ("shop.cart.01", "zoo.cage.02"),
                ("zoo.cage.02", "zoo.cage.01"),
                ("zoo.cage.01", "shop.cart.01"),
            ] {
                let mut body = of(RecordKind::ScenarioState, Whose::Ours);
                body["scenario_id"] = from.into();
                body["superseded_by"] = json!([to]);
                put(r, LEDGER, RecordKind::ScenarioState, body);
            }
        },
    ),
    case("a round past the cap", |r| {
        find(r, "cart-save", 4, 1, |_| {});
    }),
    case(
        "a round past the cap, and an archived version of another subject does not read",
        |r| {
            find(r, "cart-save", 4, 1, |_| {});
            tear(&naming(r, ARCHIVE, "subject", "bank")[0]);
        },
    ),
    case(
        "a round past the cap, and an archived decision on another change does not read",
        |r| {
            find(r, "cart-save", 4, 1, |_| {});
            tear(&put(
                r,
                ARCHIVE,
                RecordKind::ChangeState,
                of(RecordKind::ChangeState, Whose::Theirs),
            ));
        },
    ),
    case("another subject had the change once", |r| {
        find(r, "cart-save", 4, 1, |_| {});
        stand(r, "bank", "shipped", false, Some(&["pay-now", "cart-save"]));
        for file in naming(r, LEDGER, "subject", "\"cart-save\"") {
            if records::records_in(&file)[0]["subject_id"] == "bank" {
                let archived = r
                    .join(ARCHIVE)
                    .join(file.strip_prefix(r.join(LEDGER)).unwrap());
                std::fs::rename(&file, archived).unwrap();
            }
        }
    }),
    case("a feature file nobody indexes is not in form", |r| {
        std::fs::create_dir_all(r.join(".canon/specs/kind=feature/area=notes")).unwrap();
        let notes = r.join(".canon/specs/kind=feature/area=notes/broken.feature");
        std::fs::write(
            notes,
            "Feature: notes\n\n  Scenario: it has no id\n    Given a step\n",
        )
        .unwrap();
    }),
    case(
        "another subject adopts the change by the change alone",
        |r| {
            again(r, RecordKind::Change, "\"cart-save\"", |body| {
                body["subject_ids"] = json!(["shop", "bank"]);
            });
        },
    ),
    case("another subject lists the change", |r| {
        stand(
            r,
            "bank",
            "building",
            false,
            Some(&["pay-now", "cart-save"]),
        );
    }),
    case(
        "a fixed blocker of another change names a scenario of ours",
        |r| {
            find(r, "pay-now", 2, 1, |body| {
                body["severity"] = "blocker".into();
                body["disposition"] = "fixed".into();
                body["activity"] = "finding-closed".into();
                body["scenario_ids"] = json!(["shop.cart.01"]);
                body["resolution_sha"] = body["reviewed_sha"].clone();
                body["first_fixed"] = body["at"].clone();
            });
        },
    ),
    case("a finding without a stage names a review of another", |r| {
        let theirs = naming(r, LEDGER, "review", "bank.till.01");
        let review = records::records_in(&theirs[0])[0]["review_id"].clone();
        find(r, "cart-save", 2, 1, |body| {
            body["severity"] = "blocker".into();
            body["review_id"] = review;
            body.as_object_mut().unwrap().remove("stage");
        });
    }),
    case("the change is closed", |r| {
        decide(r, "cart-save", "dropped", "no");
    }),
    case("a closed change made a scenario of the surface", |r| {
        give(r, "02", "shop", "pay-now");
        decide(r, "pay-now", "dropped", "no");
    }),
    case("decisions on a change nobody knows fork", |r| {
        decide(r, "ghost", "approved", "go");
        decide(r, "ghost", "deferred", "wait");
        for file in naming(r, LEDGER, "change_state", "ghost") {
            two_sides::rewrite(&file, RecordKind::ChangeState, |body| {
                body["supersedes"] = format!("sha256:{}", "b".repeat(64)).into();
            });
        }
    }),
    case(
        "a review of a change nobody knows binds a file that is gone",
        |r| {
            let mut body = sample(RecordKind::Review);
            body.as_object_mut().unwrap().remove("scenario_id");
            body["change_id"] = "ghost".into();
            body["activity"] = "change-review".into();
            body["artifacts"] =
                json!([{"kind": "log", "path": "gone.txt", "sha256": "c".repeat(64)}]);
            put(r, LEDGER, RecordKind::Review, body);
        },
    ),
    case("a step hands over from another change", |r| {
        workflows(r, "");
        let handed = "01M9ZZN98KG7C8RR2WP9J5VPKA";
        step(r, "pay-now", 1, |body| {
            body["event_id"] = handed.into();
        });
        step(r, "cart-save", 1, |body| {
            body["event_id"] = "01M9ZZN98KG7C8RR2WP9J5VPKB".into();
        });
        step(r, "cart-save", 2, |body| {
            body["event_id"] = "01M9ZZN98KG7C8RR2WP9J5VPKC".into();
            body["step"] = "accept".into();
            body["workflow_role"] = "owner".into();
            body["from"] = handed.into();
        });
    }),
    case("events of a change nobody knows", |r| {
        workflows(r, "");
        for seq in [1, 1] {
            step(r, "ghost", seq, |body| {
                body["event_id"] = canon_model::WorkflowEventId::new().to_string().into();
            });
        }
        stand(r, "bank", "building", false, Some(&["pay-now", "ghost"]));
    }),
    Case {
        name: "the brief of another change follows a workflow there is none of",
        tangle: |r| {
            workflows(r, "");
            edit(
                r,
                ".canon/changes/pay-now/brief.md",
                "kind: feature\n",
                "kind: feature\nworkflow: gone@1.0.0\n",
            );
        },
        ranged: false,
        picked: false,
    },
    Case {
        name: "a trigger fires",
        tangle: |r| {
            workflows(
            r,
            "  triggers:\n    - id: any\n      paths: [\"**\"]\n      require_workflows: [\"delivery@1.0.0\"]\n",
        );
            step(r, "pay-now", 1, |_| {});
            append(r, ".canon/changes/pay-now/brief.md", "More words.\n");
            append(r, ".canon/changes/cart-save/brief.md", "More words.\n");
        },
        ranged: true,
        picked: true,
    },
    Case {
        name: "a trigger fires and the change is closed",
        tangle: |r| {
            workflows(
            r,
            "  triggers:\n    - id: any\n      paths: [\"**\"]\n      require_workflows: [\"delivery@1.0.0\"]\n",
        );
            step(r, "pay-now", 1, |_| {});
            append(r, ".canon/changes/pay-now/brief.md", "More words.\n");
            decide(r, "cart-save", "dropped", "no");
        },
        ranged: true,
        picked: true,
    },
    Case {
        name: "a trigger fires and every linked change is closed",
        tangle: |r| {
            workflows(
            r,
            "  triggers:\n    - id: any\n      paths: [\"**\"]\n      require_workflows: [\"delivery@1.0.0\"]\n",
        );
            decide(r, "cart-save", "dropped", "no");
        },
        ranged: true,
        picked: true,
    },
    case("there is no scenario index", |r| {
        std::fs::remove_dir_all(r.join(".canon/ledger/kind=scenario")).unwrap();
    }),
    case(
        "there is no scenario index, and the failure case of the surface is nobody's and retired",
        |r| {
            give(r, "02", "nobody", "pay-now");
            let feature = ".canon/specs/kind=feature/area=shop/cart.feature";
            for tag in ["  @subject:nobody\n", "  @flow:pay-now.F1\n"] {
                edit(r, feature, tag, "");
            }
            retire(r, "shop.cart.02");
            std::fs::remove_dir_all(r.join(".canon/ledger/kind=scenario")).unwrap();
        },
    ),
    case(
        "findings point at what nobody committed, and one is settled",
        |r| {
            for (change, seq) in [("cart-save", 7), ("pay-now", 8)] {
                find(r, change, 1, seq, |body| {
                    body["review_id"] = "01J9ZXQ4M2K7V8R3T5W6Y0N1PB".into();
                });
            }
            for root in [LEDGER, ARCHIVE] {
                for whose in [Whose::Ours, Whose::Theirs] {
                    let mut body = of(RecordKind::FindingSettlement, whose);
                    body["missing"] =
                        json!([{"id": "01J9ZXQ4M2K7V8R3T5W6Y0N1PB", "target": "review"}]);
                    body["seq"] = 7.into();
                    put(r, root, RecordKind::FindingSettlement, body);
                }
            }
        },
    ),
    case("scenarios of both diverge", |r| {
        for whose in [Whose::Ours, Whose::Theirs] {
            put(
                r,
                LEDGER,
                RecordKind::Divergence,
                of(RecordKind::Divergence, whose),
            );
        }
    }),
    case("a record of every kind on both sides", |r| {
        for kind in RecordKind::ALL {
            for whose in [Whose::Ours, Whose::Theirs] {
                for root in [LEDGER, ARCHIVE] {
                    put(r, root, kind, of(kind, whose));
                }
            }
        }
    }),
];

// ------------------------------------------------------------------------------------------------ the comparison

/// What `answer` says, less the time it was given at.
fn said(answer: &Answer) -> Value {
    json!({
        "exit": answer.exit(),
        "failure": answer.failure.as_ref().map(|failure| failure.message().to_string()),
        "report": answer.report,
        "meta": answer.meta,
    })
}

/// The leaves of `value` by their pointer.
fn leaves(value: &Value, at: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                leaves(inner, &format!("{at}/{key}"), out);
            }
        }
        Value::Array(list) => {
            for inner in list {
                leaves(inner, &format!("{at}/-"), out);
            }
        }
        leaf => out.push((at.to_string(), leaf.to_string())),
    }
}

/// Checks the pull request of the shop by the records picked and by every record. What differs is added to `differ` under
/// `name`.
fn hold(repo: &Path, asked: CheckAsked<'_>, picks: bool, name: &str, differ: &mut String) {
    let shop = PullRequestRef {
        repository: None,
        number: SHOP.pull_request.parse().unwrap(),
    };
    let asked = CheckAsked {
        pull_request: Some(&shop),
        ..asked
    };
    let picked = check(repo, &asked, Reads::Picked, true);
    if picks && picked.reads != Reads::Picked {
        writeln!(differ, "{name}: every record was read").unwrap();
    }
    let picked = said(&picked);
    let every = said(&check(repo, &asked, Reads::Every, true));
    if picked == every {
        return;
    }
    let (mut one, mut other) = (Vec::new(), Vec::new());
    leaves(&every, "", &mut one);
    leaves(&picked, "", &mut other);
    writeln!(differ, "{name}:").unwrap();
    for (sign, from, without) in [("every ", &one, &other), ("picked", &other, &one)] {
        for (at, leaf) in from.iter().filter(|leaf| !without.contains(leaf)) {
            writeln!(differ, "    {sign} {at} {leaf}").unwrap();
        }
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (path, to) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copy(&path, &to);
        } else {
            std::fs::copy(path, to).unwrap();
        }
    }
}

/// The two sides with both changes approved, committed: what the cases copy.
fn base() -> (TempDir, String) {
    let dir = repo();
    for change in ["cart-save", "pay-now"] {
        decide(dir.path(), change, "approved", "go");
    }
    let head = commit(dir.path());
    (dir, head)
}

fn policy(repo: &Path, text: &str) {
    std::fs::write(repo.join(".canon/policy.yaml"), text).unwrap();
}

/// How far the shop and the bank have come, and whether advisory mode let them. The cases stand at the first, where the most
/// is asked of a change; the clauses of a policy at each.
const STANDS: [(&str, &str, bool); 3] = [
    ("shipped", "shipped", true),
    ("verifying", "building", false),
    ("verifying", "verifying", false),
];

/// Holds the cases of `part` to the answer of every record. Of the two policies the first finds no index and the second the
/// one the first left.
fn holds(part: usize) {
    let (base, head) = base();
    let range = format!("{head}..HEAD");
    let (shop, bank, advised) = STANDS[0];
    for subject in [("shop", shop), ("bank", bank)] {
        stand(base.path(), subject.0, subject.1, advised, None);
    }
    let mut differ = String::new();
    for case in CASES.iter().skip(part).step_by(PARTS) {
        let dir = TempDir::new().unwrap();
        let r = dir.path();
        copy(base.path(), r);
        (case.tangle)(r);
        commit(r);
        settle(r);
        for (clause, text) in [("strict", STRICT), ("everywhere", EVERYWHERE)] {
            policy(r, text);
            let asked = CheckAsked {
                diff: case.ranged.then_some(range.as_str()),
                ..CheckAsked::default()
            };
            let name = format!("{}; {clause}", case.name);
            hold(r, asked, case.picked, &name, &mut differ);
        }
    }
    assert!(differ.is_empty(), "\n{differ}");
}

const PARTS: usize = 2;

/// The cases in two parts, which run beside each other.
macro_rules! parts {
    ($($name:ident: $part:literal,)*) => {$(
        #[test]
        fn $name() {
            holds($part);
        }
    )*};
}
parts! {
    the_picked_records_give_the_answer_of_every_record_1: 0,
    the_picked_records_give_the_answer_of_every_record_2: 1,
}

/// Each clause of a policy alone, over a repository where every case but the closed change holds at once.
#[test]
fn each_clause_of_a_policy_gives_the_answer_of_every_record() {
    let (base, _) = base();
    let r = base.path();
    every_field_of_the_policy_is_named_above(PolicyResolution::resolve(
        r,
        &canon_policy::SchemaRegistry::load(),
    ));
    for name in [
        "the change made a scenario of another subject",
        "a fixed blocker of another change names a scenario of ours",
        "a finding without a stage names a review of another",
        "scenarios of both diverge",
        "findings point at what nobody committed, and one is settled",
    ] {
        let case = CASES.iter().find(|case| case.name == name).unwrap();
        (case.tangle)(r);
    }
    let mut differ = String::new();
    for (shop, bank, advised) in STANDS {
        stand(r, "shop", shop, advised, None);
        stand(r, "bank", bank, advised, None);
        commit(r);
        settle(r);
        for (clause, text) in clauses() {
            policy(r, &text);
            let name = format!("shop {shop}, bank {bank}, advised {advised}; {clause}");
            let asked = CheckAsked {
                release: clause == "strict",
                ..CheckAsked::default()
            };
            hold(r, asked, true, &name, &mut differ);
        }
    }
    assert!(differ.is_empty(), "\n{differ}");
}

/// Records of every kind that do not read, in one repository a side: theirs, then ours beside them, then both brought in by
/// the range.
#[test]
fn records_of_every_kind_that_do_not_read_give_the_answer_of_every_record() {
    let (base, head) = base();
    let range = format!("{head}..HEAD");
    let mut differ = String::new();
    for root in [LEDGER, ARCHIVE] {
        let dir = TempDir::new().unwrap();
        let r = dir.path();
        copy(base.path(), r);
        stand(r, "shop", "shipped", false, None);
        find(r, "cart-save", 4, 1, |_| {});
        policy(r, STRICT);
        for (whose, diff) in [(Whose::Theirs, None), (Whose::Ours, Some(range.as_str()))] {
            for kind in RecordKind::ALL {
                tear(&put(r, root, kind, of(kind, whose)));
            }
            commit(r);
            settle(r);
            let name = format!("{whose:?} of {root} torn");
            hold(r, CheckAsked::default(), true, &name, &mut differ);
            if diff.is_some() {
                let asked = CheckAsked {
                    diff,
                    ..CheckAsked::default()
                };
                hold(
                    r,
                    asked,
                    true,
                    &format!("{name}, in the range"),
                    &mut differ,
                );
            }
        }
    }
    assert!(differ.is_empty(), "\n{differ}");
}

// ------------------------------------------------------------------------------------------------ no open change is linked

const TRIGGERS: &str = "  triggers:
    - {id: screens, paths: [\"apps/**\"], require_workflows: [\"delivery@1.0.0\"]}
    - {id: code, paths: [\"**/*.ts\"], require_workflows: [\"delivery@1.0.0\"]}
    - {id: guides, paths: [\"docs/**\"], require_workflows: [\"delivery@1.0.0\"]}
";
const LINK: &str = "canon changes link <change> --url <address>";

/// A repository without a change, and with `triggers`: its folder and the commit a pull request begins at.
fn unlinked(triggers: &str) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    two_sides::git(r, &["init", "-q", "-b", "main"]);
    two_sides::git(r, &["config", "user.name", "t"]);
    two_sides::git(r, &["config", "user.email", "t@example.com"]);
    canon(r, &["init", "--no-harness", "--no-agents-md"]);
    workflows(r, triggers);
    let start = commit(r);
    (dir, start)
}

/// Commits a file at `path`: the range from `start` to that commit.
fn change_file(repo: &Path, start: &str, path: &str) -> String {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "words\n").unwrap();
    format!("{start}..{}", commit(repo))
}

/// What the check says of the pull request 5, the same by the records picked and by every record.
fn asked(repo: &Path, diff: Option<&str>) -> Value {
    let pull_request = PullRequestRef {
        repository: None,
        number: 5,
    };
    let asked = CheckAsked {
        pull_request: Some(&pull_request),
        diff,
        ..CheckAsked::default()
    };
    let [picked, every] =
        [Reads::Picked, Reads::Every].map(|reads| said(&check(repo, &asked, reads, true)));
    assert_eq!(picked, every);
    picked
}

/// The message of each of `rows` about a trigger, by its subject.
fn of_triggers(rows: &Value) -> Vec<(&str, &str)> {
    let mut found: Vec<(&str, &str)> = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row["subject"].as_str()?, row["message"].as_str()?)))
        .filter(|(subject, _)| subject.starts_with("workflow trigger:"))
        .collect();
    found.sort_unstable();
    found
}

/// A change of the subject `shop`.
fn propose(repo: &Path, id: &str) {
    let change = ["changes", "create", "--id", id];
    canon(
        repo,
        &[&change[..], &["--subject", "shop", "--title", id]].concat(),
    );
}

#[test]
fn gate_unlinked_01_a_pull_request_without_a_linked_change_fails_for_each_raised_trigger() {
    let (dir, start) = unlinked(TRIGGERS);
    let range = change_file(dir.path(), &start, "apps/cart.ts");
    let answer = asked(dir.path(), Some(&range));
    assert_eq!(answer["exit"], 1, "{answer:#}");
    assert_eq!(answer["report"]["verdict"], "fail", "{answer:#}");
    assert_eq!(answer["report"]["clean"], false);
    let violations = &answer["report"]["violations"];
    assert_eq!(violations.as_array().unwrap().len(), 2, "{answer:#}");
    let found = of_triggers(violations);
    let subjects: Vec<&str> = found.iter().map(|(subject, _)| *subject).collect();
    assert_eq!(
        subjects,
        ["workflow trigger:code", "workflow trigger:screens"]
    );
    for (_, message) in found {
        assert!(
            message.contains("apps/cart.ts") && message.contains(LINK),
            "{message}"
        );
    }
}

#[test]
fn gate_unlinked_02_a_range_that_raises_no_trigger_leaves_nothing_judged() {
    let (dir, start) = unlinked(TRIGGERS);
    let r = dir.path();
    let quiet = change_file(r, &start, "notes.txt");
    let raising = change_file(r, &start, "apps/cart.ts");
    assert_eq!(asked(r, Some(&raising))["report"]["verdict"], "fail");
    for diff in [Some(quiet.as_str()), None] {
        let answer = asked(r, diff);
        assert_eq!(answer["exit"], 0, "{answer:#}");
        assert_eq!(answer["report"]["verdict"], "none", "{answer:#}");
        assert_eq!(answer["report"]["clean"], true);
    }
}

#[test]
fn gate_unlinked_03_a_range_that_cannot_be_read_is_refused_where_there_are_triggers() {
    let range = format!("{}..HEAD", "1".repeat(40));
    let (dir, _) = unlinked(TRIGGERS);
    let answer = asked(dir.path(), Some(&range));
    assert_eq!(answer["exit"], 2, "{answer:#}");
    assert!(answer["report"].is_null(), "{answer:#}");
    let out = hermetic::canon()
        .args(["gate", "check", "--pull-request", "7", "--json"])
        .args(["--diff", &range])
        .current_dir(dir.path())
        .output()
        .expect("spawn canon binary");
    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(body["error"]["code"], "GATE_DIFF_INVALID", "{body}");

    let (without, _) = unlinked("");
    let answer = asked(without.path(), Some(&range));
    assert_eq!(answer["exit"], 0, "{answer:#}");
    assert_eq!(answer["report"]["verdict"], "none", "{answer:#}");
}

/// gate.unlinked.12, then gate.unlinked.04: the range comes to edit an open change.
#[test]
fn gate_unlinked_12_04_a_closed_change_answers_no_trigger_and_an_open_one_in_the_range_is_asked() {
    let (dir, _) = unlinked(TRIGGERS);
    let r = dir.path();
    canon(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "shop",
        ],
    );
    propose(r, "old");
    propose(r, "new");
    let url = "https://github.com/acme/shop/pull/5";
    canon(r, &["changes", "link", "old", "--url", url]);
    decide(r, "old", "dropped", "no");
    let start = commit(r);
    let range = change_file(r, &start, "apps/cart.ts");
    let answer = asked(r, Some(&range));
    assert_eq!(answer["report"]["verdict"], "fail", "{answer:#}");
    let found = of_triggers(&answer["report"]["violations"]);
    assert_eq!(found.len(), 2, "{answer:#}");
    assert!(
        found.iter().all(|(_, message)| message.contains(LINK)),
        "{answer:#}"
    );

    append(r, ".canon/changes/new/brief.md", "More words.\n");
    let range = format!("{start}..{}", commit(r));
    let answer = asked(r, Some(&range));
    assert_eq!(
        of_triggers(&answer["report"]["violations"]),
        [],
        "{answer:#}"
    );
    assert_eq!(answer["report"]["verdict"], "fail", "{answer:#}");
    assert!(answer.to_string().contains("workflow new:"), "{answer:#}");
}

/// What is asked of a change as a whole, here a scale judgement, is asked of the open one in the range too, and nothing of a
/// closed one there.
#[test]
fn gate_unlinked_04_the_open_change_is_asked_for_more_than_its_steps() {
    let (dir, _) = unlinked(TRIGGERS);
    let r = dir.path();
    canon(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "shop",
        ],
    );
    // `workflows.required` asks each brief for its step
    let brief = two_sides::BRIEF.replacen(
        "kind: feature\n",
        "kind: feature\nworkflow: delivery@1.0.0\nstep: build\n",
        1,
    );
    for change in ["old", "new", "gone"] {
        propose(r, change);
        std::fs::write(r.join(format!(".canon/changes/{change}/brief.md")), &brief).unwrap();
    }
    let url = "https://github.com/acme/shop/pull/5";
    canon(r, &["changes", "link", "old", "--url", url]);
    for (step, role) in [("build", "implementer"), ("accept", "owner")] {
        let done = ["workflows", "done", "new", "--workflow", "delivery@1.0.0"];
        let by = ["--workflow-role", role, "--actor", role, "--session", role];
        canon(r, &[&done[..], &["--step", step], &by].concat());
    }
    std::fs::write(
        r.join("scale.yaml"),
        "schema: scale/1
version: 1.0.0
levels:
  - id: full
    title: Full
    criteria:
      - {id: touches-users, text: Does the change touch what users see?, yes: true}
    steps: all
",
    )
    .unwrap();
    let root = "  root: workflows\n";
    edit(
        r,
        "canon.yaml",
        root,
        &format!("{root}  required: true\n  scale: scale.yaml\n"),
    );
    canon(r, &["workflows", "lock"]);
    // the check of a pull request reads the brief of a linked change, closed or not, and that asks for its judgement
    canon(
        r,
        &[
            "workflows",
            "judge",
            "old",
            "--level",
            "full",
            "--answer",
            "touches-users=yes",
        ],
    );
    for closed in ["old", "gone"] {
        decide(r, closed, "dropped", "no");
    }
    let start = commit(r);
    change_file(r, &start, "apps/cart.ts");
    // a done step that waives a trigger is held against a change that is judged
    step(r, "gone", 1, |body| {
        body["waived_trigger"] = "screens".into();
    });
    append(r, ".canon/changes/new/brief.md", "More words.\n");
    let answer = asked(r, Some(&format!("{start}..{}", commit(r))));
    assert_eq!(answer["report"]["verdict"], "fail", "{answer:#}");
    let held: Vec<&Value> = answer["report"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| &violation["subject"])
        .collect();
    assert_eq!(held, ["workflow new"], "{answer:#}");
}

#[test]
fn gate_unlinked_05_advisory_mode_warns_of_the_raised_triggers() {
    let (dir, start) = unlinked(TRIGGERS);
    let r = dir.path();
    let until = (Utc::now() + Duration::days(10)).format("%Y-%m-%d");
    policy(
        r,
        &format!("advisory: {{ until: {until}, reason: record only }}\n"),
    );
    canon(r, &["policy", "approve", "--approver", "Ana"]);
    let range = change_file(r, &start, "apps/cart.ts");
    let answer = asked(r, Some(&range));
    assert_eq!(answer["exit"], 0, "{answer:#}");
    assert_eq!(answer["report"]["verdict"], "none", "{answer:#}");
    assert_eq!(answer["report"]["violations"], json!([]));
    assert_eq!(
        of_triggers(&answer["report"]["warnings"]).len(),
        2,
        "{answer:#}"
    );
    assert_eq!(answer["report"]["advisoryMode"]["warned"], 2);
}

// ------------------------------------------------------------------------------------------------ whose the files are

#[test]
fn gate_claims_01_a_trigger_asks_only_the_change_whose_touches_lists_the_files() {
    let screens = "  triggers:
    - {id: screens, paths: [\"apps/**\"], require_workflows: [\"delivery@1.0.0\"]}
";
    let (dir, _) = unlinked(screens);
    let r = dir.path();
    canon(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "shop",
        ],
    );
    for (change, touches) in [("screen", "\"**/cart.ts\""), ("server", "\"server/**\"")] {
        propose(r, change);
        let brief = two_sides::BRIEF.replacen("touches: []", &format!("touches: [{touches}]"), 1);
        std::fs::write(r.join(format!(".canon/changes/{change}/brief.md")), brief).unwrap();
        let url = "https://github.com/acme/shop/pull/5";
        canon(r, &["changes", "link", change, "--url", url]);
    }
    let start = commit(r);
    change_file(r, &start, "apps/cart.ts");
    // dated back, so that what is recorded from here on is newer than the file
    let dated = ["commit", "-q", "--amend", "--no-edit", "--date"];
    two_sides::git(r, &[&dated[..], &["2020-01-01T00:00:00Z"]].concat());
    let range = format!("{start}..{}", two_sides::git(r, &["rev-parse", "HEAD"]));
    let held = |answer: &Value| -> Vec<String> {
        answer["report"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|violation| violation["subject"].as_str())
            .filter(|subject| subject.starts_with("workflow "))
            .map(str::to_string)
            .collect()
    };
    let claims = json!([{"trigger": "screens", "asked": ["screen"], "notAsked": ["server"]}]);

    let answer = asked(r, Some(&range));
    assert_eq!(answer["report"]["verdict"], "fail", "{answer:#}");
    assert_eq!(
        held(&answer),
        [
            "workflow screen:delivery@1.0.0:build",
            "workflow screen:delivery@1.0.0:accept"
        ],
        "{answer:#}"
    );
    assert_eq!(answer["report"]["triggerClaims"], claims, "{answer:#}");

    for (step, role) in [("build", "implementer"), ("accept", "owner")] {
        let done = [
            "workflows",
            "done",
            "screen",
            "--workflow",
            "delivery@1.0.0",
        ];
        let by = ["--workflow-role", role, "--actor", role, "--session", role];
        canon(r, &[&done[..], &["--step", step], &by].concat());
    }
    let answer = asked(r, Some(&range));
    assert_eq!(answer["report"]["verdict"], "pass", "{answer:#}");
    assert_eq!(answer["report"]["triggerClaims"], claims, "{answer:#}");
}

#[test]
fn gate_claims_13_a_change_of_shipped_subjects_takes_no_file_from_the_others() {
    let screens = "  triggers:
    - {id: screens, paths: [\"apps/**\"], require_workflows: [\"delivery@1.0.0\"]}
";
    let (dir, _) = unlinked(screens);
    let r = dir.path();
    for subject in ["shop", "old"] {
        let create = ["subjects", "create", "--id", subject, "--domain", "dev"];
        canon(r, &[&create[..], &["--title", subject]].concat());
    }
    for (change, subject, touches) in [
        ("screen", "old", "\"**/cart.ts\""),
        ("server", "shop", "\"server/**\""),
    ] {
        let create = ["changes", "create", "--id", change, "--subject", subject];
        canon(r, &[&create[..], &["--title", change]].concat());
        let brief = two_sides::BRIEF.replacen("touches: []", &format!("touches: [{touches}]"), 1);
        std::fs::write(r.join(format!(".canon/changes/{change}/brief.md")), brief).unwrap();
        let url = "https://github.com/acme/shop/pull/5";
        canon(r, &["changes", "link", change, "--url", url]);
    }
    let start = commit(r);
    let range = change_file(r, &start, "apps/cart.ts");
    let asked_of = |answer: &Value| -> Vec<String> {
        answer["report"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|violation| violation["subject"].as_str())
            .filter(|subject| subject.ends_with(":build"))
            .map(str::to_string)
            .collect()
    };

    let answer = asked(r, Some(&range));
    assert_eq!(
        asked_of(&answer),
        ["workflow screen:delivery@1.0.0:build"],
        "{answer:#}"
    );

    stand(r, "old", "shipped", false, Some(&["screen"]));
    let answer = asked(r, Some(&range));
    assert_eq!(
        asked_of(&answer),
        [
            "workflow screen:delivery@1.0.0:build",
            "workflow server:delivery@1.0.0:build"
        ],
        "{answer:#}"
    );
}
