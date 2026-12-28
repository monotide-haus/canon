//! `canon gate check --pull-request` answers from the records it picks as it does from all of them.
//!
//! Each case is a small repository whose two sides, the shop and the bank, are entangled in one way. The pull request of the shop
//! is judged in this process by the records picked and by every record ([`Reads`]), and the two answers are held to each other
//! whole: the exit, the failure, the verdict, the reasons, the violations and what the report counts.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
#[path = "support/two_sides.rs"]
mod two_sides;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use canon_cli::gate::{check, Answer, CheckAsked, Reads};
use canon_cli::links::PullRequestRef;
use canon_gate::lint::RULES;
use canon_gate::PolicyResolution;
use canon_model::RecordKind;
use chrono::Utc;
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
const STRICT: &str = "lint:
  rules:
    evidence-steps: {level: error, options: {scope: [verifying, shipped]}}
    evidence-missing: {level: error, options: {scope: [verifying, shipped]}}
    evidence-divergent: {level: error, options: {scope: [verifying, shipped]}}
    case-missing: {level: error, options: {scope: [verifying, shipped], cases: [failure]}}
    review-missing: {level: error}
    open-blocker: {level: error}
    blocker-unverified: {level: error}
    audit-missing: {level: error, options: {rate: 1}}
    ci-run: {level: error, options: {scope: [verifying, shipped]}}
    proof-level: {level: error}
    scenario-unowned: {level: error}
    reference-dangling: {level: error}
    review-rounds: {level: error, options: {max_rounds: 1}}
    evidence-stale: {level: error, options: {max_commits_behind: 1}}
    test-missing: {level: error}
    evidence-binding: {level: error, options: {strength: report}}
risk_tiers:
  high: {rank: 1, paths: [\"**\"], effects: [], min_human_approvals: 1}
trust_required: {test-run: human}
";

/// The same clauses held against every scenario there is.
const EVERYWHERE: &str = "lint:
  rules:
    evidence-missing: {level: error, options: {scope: all}}
    evidence-divergent: {level: error, options: {scope: all}}
    case-missing: {level: error, options: {scope: all, cases: [failure]}}
    review-missing: {level: error, options: {scope: all}}
    open-blocker: {level: error, options: {scope: all}}
    blocker-unverified: {level: error, options: {scope: all}}
    audit-missing: {level: error, options: {rate: 1, scope: all}}
    ci-run: {level: error, options: {scope: all}}
    proof-level: {level: error, options: {scope: all}}
    scenario-unowned: error
    reference-dangling: error
    review-rounds: {level: error, options: {max_rounds: 1}}
    evidence-stale: {level: error, options: {max_commits_behind: 1}}
";

/// One clause at a time, so that none is hidden behind another; each by the rule or the key of the policy it sets.
fn clauses() -> Vec<(&'static str, String)> {
    let mut all = vec![
        ("no policy", String::new()),
        ("strict", STRICT.to_string()),
        (
            "strict, at warn",
            STRICT.replace("level: error", "level: warn"),
        ),
        ("everywhere", EVERYWHERE.to_string()),
    ];
    for clause in [
        "evidence-steps: {level: error, options: {scope: [verifying, shipped]}}",
        "evidence-missing: {level: error, options: {scope: [verifying, shipped]}}",
        "evidence-divergent: {level: error, options: {scope: [verifying, shipped]}}",
        "evidence-reverify: error",
        "evidence-role: error",
        "case-missing: {level: error, options: {scope: [verifying, shipped], cases: [failure]}}",
        "review-missing: error",
        "open-blocker: error",
        "blocker-unverified: error",
        "audit-missing: {level: error, options: {rate: 1}}",
        "ci-run: error",
        "proof-level: error",
        "scenario-unowned: error",
        "reference-dangling: error",
        "review-rounds: {level: error, options: {max_rounds: 1}}",
        "review-rounds: {level: error, options: {max_rounds: none}}",
        "evidence-stale: {level: error, options: {max_commits_behind: 1}}",
        "test-missing: error",
        "evidence-binding: {level: error, options: {strength: report}}",
        "workflow-scale: error",
        "workflow-step: error",
        "workflow-trigger: error",
        "task-evidence: error",
        "brief-unapproved: error",
        "no-such-rule: error",
    ] {
        all.push((clause, format!("lint: {{rules: {{{clause}}}}}\n")));
    }
    for clause in [
        "lint: {exclude_lanes: [later]}",
        "risk_tiers: {high: {rank: 1, paths: [\"**\"], effects: [], min_human_approvals: 1}}",
        "risk_tiers: known",
        "risk_routing: {human: true}",
        "trust_required: {test-run: human}",
    ] {
        all.push((clause, format!("{clause}\n")));
    }
    all
}

/// Writes the policy `text` as one no person approved: its lint rules judge no record that is there already, and count
/// what they pass over.
fn unapproved(repo: &Path, text: &str) {
    std::fs::write(repo.join(".canon/policy.yaml"), text).unwrap();
    let approval = repo.join(".canon/policy.approval.json");
    if approval.exists() {
        std::fs::remove_file(approval).unwrap();
    }
}

/// Fails to compile when the policy gains a field, and fails when a lint rule of the process is in no clause: [`clauses`]
/// and [`STRICT`] are then to set it.
#[expect(
    clippy::unneeded_field_pattern,
    reason = "each field is named so that a new one does not compile"
)]
fn every_part_of_the_policy_is_named_above(policy: PolicyResolution) {
    let PolicyResolution {
        trust_required: _,
        // counted by the dashboard, never a verdict
        trust_sample: _,
        risk_routing: _,
        risk_tiers: _,
        lint: _,
        diagnostics: _,
    } = policy;
    let clauses = clauses();
    for spec in &RULES {
        let rule = spec.id.as_str();
        if rule.starts_with("brief.") || rule.starts_with("prose.") {
            continue;
        }
        let set = format!("{{{rule}:");
        assert!(
            clauses.iter().any(|(_, text)| text.contains(&set)),
            "no clause sets {rule}"
        );
    }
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
        for (clause, text, approved) in [
            ("strict", STRICT, true),
            ("everywhere", EVERYWHERE, true),
            ("strict, unapproved", STRICT, false),
        ] {
            if approved {
                policy::put(r, text);
            } else {
                unapproved(r, text);
            }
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
    every_part_of_the_policy_is_named_above(PolicyResolution::resolve(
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
            policy::put(r, &text);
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
        policy::put(r, STRICT);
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
