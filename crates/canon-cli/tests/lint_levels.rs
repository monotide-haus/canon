//! What `canon gate check`, `canon status` and a move of a subject do with the level of a lint rule, through the built
//! `canon` binary. The other writes are tested with their commands.

#[path = "support/lint_repo.rs"]
mod lint_repo;

use std::collections::BTreeSet;
use std::path::Path;

use canon_gate::lint::RULES;
use canon_model::{
    CiReport, CiRun, EvidenceVerdict, FindingSeverity, ReportFormat, SpecDigest, SubjectStatus,
};
use canon_store::tier::Tier;
use lint_repo::{
    ALWAYS, BY, CHANGE, FEATURE, PAID, REFUSED, SUBJECT, append_approved, approve_at, bare, canon,
    commit, drop_evidence, evidence, gate, json_of, ledger, of_rule, ok, plant_broken_finding,
    plant_evidence, plant_finding, plant_review, plant_subject, records, replace, repo, ship_at,
    subjects_of, text, write,
};
use serde_json::Value;

const LEVELS: [&str; 5] = ["off", "hint", "info", "warn", "error"];
/// After every record of the repository.
const LATER: &str = "2026-10-12T00:00:00Z";
const LATER_STILL: &str = "2026-10-13T00:00:00Z";
const BRIEF: &str = ".canon/changes/c-checkout/brief.md";

/// The process rules `canon gate check` does not ask.
const NOT_OF_THE_GATE: [&str; 2] = ["task-evidence", "brief-unapproved"];

/// A process rule, and what breaks it alone in [`repo`].
struct Case {
    rule: &'static str,
    options: &'static str,
    /// The rest of the policy.
    policy: &'static str,
    breaks: fn(&Path),
    /// Whether the gate asks it of a shipped subject only.
    shipped: bool,
    /// The code a ship is refused with; `None` where a ship does not ask the rule.
    ship: Option<&'static str>,
}

const APPROVAL: Option<&str> = Some("SUBJECT_APPROVAL_REQUIRED");
const INVALID: Option<&str> = Some("SUBJECT_INVALID");
const STALE: Option<&str> = Some("EVIDENCE_STALE");

const fn case(
    rule: &'static str,
    options: &'static str,
    ship: Option<&'static str>,
    breaks: fn(&Path),
) -> Case {
    Case {
        rule,
        options,
        policy: "",
        breaks,
        shipped: false,
        ship,
    }
}

const WORKFLOWS: &str = "workflows:\n  root: workflows\n";

fn workflow(repo: &Path, config: &str) {
    let canon_yaml = lint_repo::read(repo, "canon.yaml");
    write(
        repo,
        "canon.yaml",
        &format!("{canon_yaml}\n{WORKFLOWS}{config}"),
    );
    write(
        repo,
        "workflows/delivery/1.0.0.yaml",
        "schema: workflow/1\nid: delivery\nversion: 1.0.0\ntitle: Delivery\nsteps:\n  - id: build\n    title: Build\n    evidence: {required: false, kind: path}\n    next: []\n",
    );
    write(
        repo,
        "scale/1.0.0.yaml",
        "schema: scale/1\nversion: 1.0.0\nlevels:\n  - id: full\n    title: Full\n    criteria:\n      - {id: touches-users, text: Does it touch what users see?, yes: true}\n    steps: all\n",
    );
    ok(repo, &["workflows", "lock"]);
}

fn frontmatter(repo: &Path, keys: &str) {
    let brief = lint_repo::read(repo, BRIEF);
    write(repo, BRIEF, &format!("---\n{keys}\n---\n\n{brief}"));
}

const CASES: &[Case] = &[
    case("review-missing", "scope: all", APPROVAL, |_| {}),
    case("open-blocker", "scope: all", INVALID, |repo| {
        plant_finding(repo, (CHANGE, 1), FindingSeverity::Blocker, LATER, None);
    }),
    case(
        "blocker-unverified",
        "scope: all, distinct_actor: false",
        INVALID,
        |repo| {
            let fixed = Some(LATER_STILL);
            plant_finding(repo, (CHANGE, 1), FindingSeverity::Blocker, LATER, fixed);
        },
    ),
    case("review-rounds", "max_rounds: 1", INVALID, |repo| {
        plant_finding(repo, (CHANGE, 2), FindingSeverity::Note, LATER, None);
    }),
    case("evidence-missing", "scope: all", APPROVAL, drop_evidence),
    case("evidence-divergent", "scope: all", APPROVAL, |repo| {
        let record = evidence(PAID, EvidenceVerdict::Divergent, LATER);
        ledger(repo).write(&record).unwrap();
    }),
    case("evidence-steps", "scope: all", STALE, |repo| {
        let other = SpecDigest::parse("a".repeat(64)).unwrap();
        let record = evidence(PAID, EvidenceVerdict::Faithful, LATER);
        ledger(repo)
            .write(&record.with_steps_digest(Some(other)))
            .unwrap();
    }),
    case("evidence-reverify", "", APPROVAL, |repo| {
        frontmatter(repo, "kind: chore");
    }),
    Case {
        policy: "risk_routing: { auditor: true }\n",
        ..case("evidence-role", "", None, |_| {})
    },
    case("evidence-stale", "max_commits_behind: 0", None, |repo| {
        let sha = commit(repo);
        plant_evidence(repo, PAID, LATER, Some(&sha));
        commit(repo);
    }),
    case("test-missing", "", None, |repo| {
        write(
            repo,
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        );
        write(
            repo,
            "src/lib.rs",
            "#[test]\nfn checkout_pay_01_pays() {}\n",
        );
        write(
            repo,
            "junit.xml",
            "<testsuites name=\"nextest-run\"><testsuite name=\"demo\"><testcase classname=\"demo\" name=\"checkout_pay_01_pays\"/></testsuite></testsuites>",
        );
        commit(repo);
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                PAID,
                "--report",
                "junit:junit.xml",
                "--role",
                "implementer",
                "--actor",
                "impl",
                "--session",
                "s-impl",
                "--promote",
            ],
        );
        write(repo, "src/lib.rs", "");
    }),
    case("proof-level", "scope: all", APPROVAL, |repo| {
        tag(repo, PAID, "@proof:live");
    }),
    case("evidence-binding", "scope: all", None, |_| {}),
    case("ci-run", "scope: all", APPROVAL, |_| {}),
    case("ci-run-stale", "", None, |repo| {
        write(
            repo,
            "junit.xml",
            "<testsuites name=\"nextest-run\"><testsuite name=\"demo\"><testcase classname=\"demo\" name=\"checkout_pay_01_pays\"/><testcase classname=\"demo\" name=\"checkout_pay_02_refused\"/></testsuite></testsuites>",
        );
        for scenario in [PAID, REFUSED] {
            ok(
                repo,
                &[
                    "evidence",
                    "add",
                    "--scenario",
                    scenario,
                    "--report",
                    "junit:junit.xml",
                    "--role",
                    "implementer",
                    "--actor",
                    "impl",
                    "--session",
                    "s-impl",
                    "--promote",
                ],
            );
        }
        write(
            repo,
            "ci-fail.xml",
            "<testsuites name=\"nextest-run\"><testsuite name=\"demo\"><testcase classname=\"demo\" name=\"checkout_pay_01_pays\"><failure message=\"boom\"/></testcase><testcase classname=\"demo\" name=\"checkout_pay_02_refused\"/></testsuite></testsuites>",
        );
        let sha = commit(repo);
        let out = lint_repo::hermetic::canon()
            .args([
                "ci-runs",
                "add",
                "--report",
                "junit:ci-fail.xml",
                "--from-ci",
            ])
            .current_dir(repo)
            .env("GITHUB_ACTIONS", "true")
            .env("GITHUB_RUN_ID", "1001")
            .env("GITHUB_RUN_ATTEMPT", "1")
            .env("GITHUB_SERVER_URL", "https://github.com")
            .env("GITHUB_REPOSITORY", "acme/demo")
            .env("GITHUB_SHA", sha.as_str())
            .env("GITHUB_WORKFLOW", "Test")
            .env("GITHUB_JOB", "record")
            .env("GITHUB_EVENT_NAME", "push")
            .env("GITHUB_REF_NAME", "main")
            .output()
            .expect("spawn canon ci-runs add");
        assert!(out.status.success(), "ci-runs add: {}", text(&out));
    }),
    case("audit-missing", "rate: 1, scope: all", APPROVAL, |_| {}),
    case(
        "case-missing",
        "cases: [edge], scope: all",
        APPROVAL,
        |_| {},
    ),
    case("scenario-unowned", "", None, |repo| {
        let feature = lint_repo::read(repo, FEATURE);
        write(
            repo,
            FEATURE,
            &format!(
                "{feature}\n{BY}  @case:failure\n  @checkout.pay.03\n  Scenario: Nobody's\n    Given a cart\n"
            ),
        );
    }),
    case("reference-dangling", "", None, |repo| {
        plant_finding(repo, ("gone", 1), FindingSeverity::Note, LATER, None);
    }),
    case("surface-review-stale", "", None, |repo| {
        write(repo, "src/ui.rs", "pub fn view() {}\n");
        commit(repo);
        ok(
            repo,
            &[
                "reviews",
                "surface",
                "checkout-screen",
                "--subjects",
                SUBJECT,
                "--verdict",
                "pass",
                "--fidelity",
                "shown",
                "--code-scope",
                "src/**",
                "--actor",
                "rev-1",
                "--session",
                "s-rev-1",
                "--as",
                "reviewer",
            ],
        );
        write(repo, "src/ui.rs", "pub fn view() { /* changed */ }\n");
        commit(repo);
    }),
    Case {
        shipped: true,
        ..case("workflow-scale", "", APPROVAL, |repo| {
            workflow(repo, "");
            frontmatter(repo, "workflow: delivery@1.0.0\nstep: build");
            ok(
                repo,
                &[
                    "workflows",
                    "done",
                    CHANGE,
                    "--workflow",
                    "delivery@1.0.0",
                    "--step",
                    "build",
                    "--actor",
                    "impl",
                    "--session",
                    "s-impl",
                ],
            );
            replace(
                repo,
                "canon.yaml",
                WORKFLOWS,
                &format!("{WORKFLOWS}  required: true\n  scale: scale/1.0.0.yaml\n"),
            );
            ok(repo, &["workflows", "lock"]);
        })
    },
    Case {
        shipped: true,
        ..case("workflow-step", "", APPROVAL, |repo| {
            workflow(repo, "");
            frontmatter(repo, "workflow: delivery@1.0.0\nstep: build");
        })
    },
    Case {
        shipped: true,
        ..case("workflow-trigger", "", APPROVAL, |repo| {
            workflow(
                repo,
                "  triggers:\n    - id: ui\n      paths: [\"apps/**\"]\n      require_workflows: [\"delivery@1.0.0\"]\n",
            );
            frontmatter(repo, "touches: [apps/shop.ts]");
        })
    },
];

/// Puts `tag` on `scenario`.
fn tag(repo: &Path, scenario: &str, tag: &str) {
    replace(
        repo,
        FEATURE,
        &format!("  @{scenario}\n"),
        &format!("  {tag}\n  @{scenario}\n"),
    );
}

/// The rules of the table that are about the process.
fn process_rules() -> BTreeSet<&'static str> {
    RULES
        .iter()
        .map(|spec| spec.id.as_str())
        .filter(|rule| !rule.starts_with("brief.") && !rule.starts_with("prose."))
        .collect()
}

fn policy_of(case: &Case, level: &str) -> String {
    format!(
        "{}lint: {{ rules: {{ {}: {{ level: {level}, options: {{ {} }} }} }} }}\n",
        case.policy, case.rule, case.options
    )
}

/// gate.lint.01: every process rule is in [`CASES`], and a rule that is added has to be.
#[test]
fn gate_lint_01_every_process_rule_answers_by_its_level() {
    let mut asked: BTreeSet<&str> = CASES.iter().map(|case| case.rule).collect();
    asked.extend(NOT_OF_THE_GATE);
    assert_eq!(asked, process_rules(), "each rule has a case");
    std::thread::scope(|scope| {
        for case in CASES {
            scope.spawn(move || {
                let base = repo();
                (case.breaks)(base.path());
                if case.shipped {
                    ship_at(base.path(), LATER_STILL);
                }
                for level in LEVELS {
                    answers(base.path(), case, level);
                }
            });
        }
    });
}

fn answers(repo: &Path, case: &Case, level: &str) {
    let rule = case.rule;
    let what = format!("{rule} at {level}");
    let _ = std::fs::remove_file(repo.join(canon_model::paths::POLICY_APPROVAL_FILE));
    approve_at(repo, &policy_of(case, level), ALWAYS);

    let (exit, data) = gate(repo);
    let violations = data["violations"].as_array().unwrap();
    assert!(
        violations.iter().all(|item| item["rule"] == rule),
        "{what}: only this rule is broken: {data}"
    );
    let warned = of_rule(&data, "warnings", rule);
    let items = if level == "error" {
        violations
    } else {
        &warned
    };
    assert_eq!(exit, Some(i32::from(level == "error")), "{what}: {data}");
    assert_eq!(violations.is_empty(), level != "error", "{what}: {data}");
    assert_eq!(items.is_empty(), level == "off", "{what}: {data}");
    assert!(
        items.iter().all(|item| item["level"] == level),
        "{what}: {data}"
    );

    let said = text(&canon(repo, &["gate", "check"]));
    let shown = items
        .iter()
        .any(|item| said.contains(item["message"].as_str().unwrap()));
    let counted = said.contains("\nlint info: ") && level == "info";
    assert_eq!(
        shown || case_block(&said, rule),
        matches!(level, "error" | "warn"),
        "{what}: {said}"
    );
    assert_eq!(
        said.contains(&format!("\nlint info: {rule} {}\n", items.len())),
        level == "info",
        "{what}: {said}"
    );
    assert_eq!(counted, level == "info", "{what}: {said}");

    let status = canon(repo, &["status", "--json"]);
    assert!(status.status.success(), "{what}: {}", text(&status));
    let lint = &json_of(&status)["data"]["lint"];
    let listed = lint["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|line| line["rule"] == rule && line["level"] == level)
        .count();
    assert_eq!(listed > 0, level == "error", "{what}: {lint}");
    assert_eq!(
        lint["warned"][rule].as_u64().is_some_and(|count| count > 0),
        level == "warn",
        "{what}: {lint}"
    );
    let shown = text(&canon(repo, &["status"]));
    assert_eq!(
        shown.contains(&format!("\nlint warnings: {rule} ")),
        level == "warn",
        "{what}: {shown}"
    );
}

/// Whether the text of the gate tells of `rule` in a block of its own: the tests that are gone, by their names.
fn case_block(said: &str, rule: &str) -> bool {
    rule == "test-missing" && said.contains("rest on a test that is nowhere in the tree")
}

/// gate.lint.01: a `hint` is for `--json` alone, the block of the evidence binding included.
#[test]
fn gate_lint_01_a_hint_of_the_evidence_binding_is_not_in_the_text() {
    let base = repo();
    let repo = base.path();
    approve_at(
        repo,
        "lint: { rules: { evidence-binding: { level: hint, options: { scope: all } } } }\n",
        ALWAYS,
    );
    let said = text(&canon(repo, &["gate", "check"]));
    assert!(!said.contains("evidence binding"), "{said}");
}

/// gate.lint.02, the ship: a rule a ship asks refuses it at `error` alone, and is warned of at `warn` under the same code.
#[test]
fn gate_lint_02_a_ship_follows_the_level_of_each_rule_it_asks() {
    let unapproved = Case {
        ..case("brief-unapproved", "", APPROVAL, unapprove)
    };
    std::thread::scope(|scope| {
        for case in CASES.iter().chain([&unapproved]) {
            let Some(code) = case.ship else { continue };
            scope.spawn(move || {
                let base = repo();
                (case.breaks)(base.path());
                for level in LEVELS {
                    let policy = policy_of(case, level);
                    moves(
                        base.path(),
                        (case.rule, level),
                        &policy,
                        code,
                        &["--to", "shipped"],
                    );
                }
            });
        }
    });
}

/// Takes the approval of the brief away.
fn unapprove(repo: &Path) {
    std::fs::remove_dir_all(repo.join(".canon/ledger/kind=change_state")).unwrap();
    let brief = lint_repo::read(repo, BRIEF);
    let kept: Vec<&str> = brief
        .lines()
        .filter(|line| !line.starts_with("Approved:"))
        .collect();
    write(repo, BRIEF, &format!("{}\n", kept.join("\n")));
}

/// Moves `checkout` in a copy of `base` under `policy`, which puts `rule` at `level`, and checks what the level says.
fn moves(base: &Path, (rule, level): (&str, &str), policy: &str, code: &str, to: &[&str]) {
    let what = format!("{rule} at {level}: {}", to.join(" "));
    let dir = tempfile::TempDir::new().unwrap();
    let repo = dir.path();
    lint_repo::copy_dir(base, repo);
    approve_at(repo, policy, ALWAYS);
    let before = records(repo);
    let out = canon(
        repo,
        &[
            &["subjects", "move", SUBJECT, "--actor", "lead", "--json"][..],
            to,
        ]
        .concat(),
    );
    let after = records(repo);
    let body = json_of(&out);
    if level == "error" {
        assert_eq!(out.status.code(), Some(2), "{what}: {body}");
        assert_eq!(body["error"]["code"], code, "{what}: {body}");
        assert!(before == after, "{what}: nothing is written");
        return;
    }
    assert!(out.status.success(), "{what}: {}", text(&out));
    let warnings: Vec<&Value> = body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|warning| warning["code"] == code)
        // The brief of the repository is of an older format, which is told at every level of the other rules.
        .filter(|warning| {
            !warning["message"]
                .as_str()
                .unwrap()
                .contains("brief.legacy")
        })
        .collect();
    assert_eq!(!warnings.is_empty(), level == "warn", "{what}: {body}");
    let new: Vec<String> = after
        .iter()
        .filter(|(path, _)| !before.contains_key(*path))
        .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
        .collect();
    assert!(
        new.iter().any(|record| record.contains("\"subject\"")),
        "{what}: it is written"
    );
    assert!(
        new.iter()
            .all(|record| !record.contains("\"advisory\"") && !record.contains("status_override")),
        "{what}: neither a mark nor a waiver: {new:?}"
    );
}

/// gate.lint.02, the reopen and a move into the scope of a rule.
#[test]
fn gate_lint_02_a_reopen_and_a_move_into_a_scope_follow_the_level() {
    let reopened = repo();
    ship_at(reopened.path(), LATER);
    unapprove(reopened.path());
    let entered = repo();
    plant_subject(
        entered.path(),
        SUBJECT,
        SubjectStatus::Building,
        &[CHANGE],
        LATER,
    );
    for level in LEVELS {
        let policy = |rule: &str| format!("lint: {{ rules: {{ {rule}: {level} }} }}\n");
        moves(
            reopened.path(),
            ("brief-unapproved", level),
            &policy("brief-unapproved"),
            "SUBJECT_APPROVAL_REQUIRED",
            &["--to", "verifying", "--reason", "more to do"],
        );
        moves(
            entered.path(),
            ("review-missing", level),
            &policy("review-missing"),
            "SUBJECT_APPROVAL_REQUIRED",
            &["--to", "verifying"],
        );
    }
}

/// gate.lint.04: a rule at `warn` no longer holds a ship, and another at `error` still does, alone.
#[test]
fn gate_lint_04_what_is_left_at_error_still_holds_a_ship() {
    let dir = repo();
    let repo = dir.path();
    drop_evidence(repo);
    // A second subject that lacks its review as well.
    let feature = lint_repo::read(repo, FEATURE);
    write(
        repo,
        "specs/kind=feature/area=refund/add.feature",
        &feature
            .replace("checkout", "refund")
            .replace("refund pay", "refund"),
    );
    plant_subject(repo, "refund", SubjectStatus::Verifying, &[CHANGE], LATER);
    for scenario in [PAID, REFUSED] {
        plant_review(repo, scenario);
    }
    write(
        repo,
        ".canon/changes/c-other/brief.md",
        "# Other\n\n## Desired outcome\n\nThe cart is kept. ==**The cart follows the account.**==\n\n## Intent\n\nVisitors lose their cart.\n\n## User flow\n\n1. F1 The visitor signs in → sees the cart. ==**The cart is there.**==\n\n## Step detail\n\n### F1 Sign in\n\nThe server reads the cart. ==**It is the saved one.**==\n\n## Acceptance\n\n- F1: the cart is shown. ==**F1 is the happy path.**==\n\n## Questions and assumptions\n\nNone.\n\n## Out of scope\n\nSharing.\n",
    );
    approve_at(
        repo,
        "lint: { rules: { evidence-missing: warn, brief.section-order: warn, review-missing: error } }\n",
        ALWAYS,
    );
    let ship = |subject: &str| {
        canon(
            repo,
            &[
                "subjects", "move", subject, "--to", "shipped", "--actor", "lead", "--json",
            ],
        )
    };
    let shipped = ship(SUBJECT);
    assert!(shipped.status.success(), "{}", text(&shipped));
    let warnings = json_of(&shipped)["meta"]["warnings"].to_string();
    assert!(warnings.contains("no ledger verdict"), "{warnings}");

    let refused = ship("refund");
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    let error = json_of(&refused)["error"].to_string();
    assert!(error.contains("unreviewed-promotion"), "{error}");
    assert!(!error.contains("no ledger verdict"), "{error}");

    let approved = canon(
        repo,
        &[
            "briefs",
            "approve",
            "c-other",
            "--approver",
            "Ana",
            "--note",
            "go ahead",
            "--json",
        ],
    );
    assert!(approved.status.success(), "{}", text(&approved));
    assert!(
        text(&approved).contains("brief.section-order"),
        "{}",
        text(&approved)
    );
}

/// gate.lint.05: without a `lint` section every rule answers at its default, whatever the age of the record, and a record that
/// does not read is of no lint rule.
#[test]
fn gate_lint_05_a_policy_without_the_section_is_judged_as_before() {
    for policy in ["", "code_scopes: {}\n"] {
        let dir = repo();
        let repo = dir.path();
        // Broken: a rule on by default, one off by default, and one whose default asks a ship alone.
        let other = SpecDigest::parse("a".repeat(64)).unwrap();
        let old = evidence(PAID, EvidenceVerdict::Faithful, "2020-01-01T00:00:00Z");
        drop_evidence(repo);
        ledger(repo)
            .write(&old.with_steps_digest(Some(other)))
            .unwrap();
        if !policy.is_empty() {
            approve_at(repo, policy, LATER);
        }
        let (exit, data) = gate(repo);
        assert_eq!(exit, Some(1), "{data}");
        assert_eq!(
            subjects_of(&data, "violations", "evidence-steps"),
            [PAID],
            "{data}"
        );
        for rule in ["review-missing", "evidence-missing"] {
            for list in ["violations", "warnings"] {
                assert!(of_rule(&data, list, rule).is_empty(), "{rule}: {data}");
            }
        }
        assert!(data["passedOver"].is_null() && data["lowered"].is_null());
        let status = json_of(&ok(repo, &["status", "--json"]));
        assert!(status["data"]["lint"].is_null(), "{status}");
        let ship = canon(
            repo,
            &["subjects", "move", SUBJECT, "--to", "shipped", "--json"],
        );
        assert_eq!(ship.status.code(), Some(2), "{}", text(&ship));
        let error = json_of(&ship)["error"].to_string();
        assert!(
            error.contains("of other steps") && error.contains("no ledger verdict"),
            "{error}"
        );

        let before = data["violations"].clone();
        plant_broken_finding(repo);
        let (_, data) = gate(repo);
        let of_lint = |violations: &Value| -> Vec<Value> {
            violations
                .as_array()
                .unwrap()
                .iter()
                .filter(|violation| !violation["rule"].is_null())
                .cloned()
                .collect()
        };
        assert_eq!(of_lint(&data["violations"]), of_lint(&before), "{data}");
    }
}

/// gate.lint.07: a finding that does not read blocks where the policy writes a rule that reads findings, at `off` too, and is
/// named once. Under a policy that writes none of them the check of the ledger names it, as it always has.
#[test]
fn gate_lint_07_a_broken_record_blocks_when_a_rule_that_reads_it_is_written() {
    for (rule, by_the_ledger) in [
        ("open-blocker", false),
        ("blocker-unverified", false),
        ("review-rounds", false),
        ("test-missing", true),
    ] {
        let dir = repo();
        let repo = dir.path();
        let file = plant_broken_finding(repo);
        let policy = format!("lint: {{ rules: {{ {rule}: off }} }}\n");
        approve_at(repo, &policy, ALWAYS);
        let (exit, data) = gate(repo);
        assert_eq!(exit, Some(1), "{rule}: {data}");
        let named: Vec<&Value> = data["violations"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["line"].as_str().unwrap().contains(file))
            .collect();
        assert_eq!(named.len(), 1, "{rule}: {data}");
        assert!(named[0]["rule"].is_null(), "{rule}: {data}");
        assert_eq!(
            named[0]["message"]
                .as_str()
                .unwrap()
                .contains("restore the file from the history"),
            by_the_ledger,
            "{rule}: {data}"
        );
    }
}

/// gate.lint.08: what cannot be judged blocks at every level but `off`.
#[test]
fn gate_lint_08_what_cannot_be_judged_blocks_at_every_level_but_off() {
    // No git, so no code tree to compare a CI record with.
    let dir = bare();
    let repo = dir.path();
    for scenario in [PAID, REFUSED] {
        let run = CiRun {
            provider: "github".into(),
            run: "1".into(),
            attempt: 1,
            url: "https://ci.example.com/1".into(),
            repository: "shop/checkout".into(),
            sha: "c".repeat(40),
            workflow: None,
            job: None,
            reports: vec![CiReport {
                path: "junit.xml".into(),
                sha256: "e".repeat(64),
                format: ReportFormat::Junit,
                passed: 1,
                failed: 0,
                skipped: 0,
            }],
        };
        let record = evidence(scenario, EvidenceVerdict::Faithful, LATER)
            .with_ci(run)
            .with_code("d".repeat(40), false);
        ledger(repo).write(&record).unwrap();
    }
    tag(repo, PAID, "@proof:banana");
    for level in ["hint", "info", "warn", "off"] {
        let _ = std::fs::remove_file(repo.join(canon_model::paths::POLICY_APPROVAL_FILE));
        let set = format!("{{ level: {level}, options: {{ scope: all }} }}");
        let policy = format!("lint: {{ rules: {{ ci-run: {set}, proof-level: {set} }} }}\n");
        approve_at(repo, &policy, ALWAYS);
        let (exit, data) = gate(repo);
        let said = data["violations"].to_string();
        for reason in ["code_tree_unknown", "proof_tag_invalid"] {
            assert_eq!(said.contains(reason), level != "off", "{level}: {data}");
        }
        assert_eq!(exit, Some(i32::from(level != "off")), "{level}: {data}");
    }
}

/// gate.lint.10, the line of the gate: every rule below its default is named, whether or not anything breaks it.
#[test]
fn gate_lint_10_the_gate_names_each_rule_below_its_default() {
    let dir = repo();
    let repo = dir.path();
    approve_at(
        repo,
        "lint: { rules: { evidence-missing: off, prose.sentence-length: info, review-missing: error } }\n",
        ALWAYS,
    );
    let (_, data) = gate(repo);
    assert_eq!(
        data["lowered"],
        serde_json::json!([
            { "rule": "evidence-missing", "level": "off" },
            { "rule": "prose.sentence-length", "level": "info" },
        ])
    );
    let said = text(&canon(repo, &["gate", "check"]));
    assert!(
        said.contains("\nlowered: evidence-missing off, prose.sentence-length info\n"),
        "{said}"
    );
}

/// gate.lint.11: until its date advisory mode lowers `error` to `warn` and nothing else.
#[test]
fn gate_lint_11_advisory_mode_lowers_error_until_its_date() {
    let dir = repo();
    let repo = dir.path();
    drop_evidence(repo);
    plant_evidence(repo, REFUSED, LATER, None);
    let policy = "lint: { rules: { evidence-missing: { level: error, options: { scope: all } }, review-missing: { level: warn, options: { scope: all } }, ci-run: { level: info, options: { scope: all } }, audit-missing: { level: off, options: { rate: 1, scope: all } } } }\n";
    for (days, on) in [(5, true), (-2, false)] {
        let _ = std::fs::remove_file(repo.join(canon_model::paths::POLICY_APPROVAL_FILE));
        approve_at(repo, policy, ALWAYS);
        let until = (chrono::Utc::now() + chrono::Duration::days(days)).format("%Y-%m-%d");
        append_approved(
            repo,
            &format!("advisory: {{ until: {until}, reason: why }}\n"),
        );
        let (exit, data) = gate(repo);
        assert_eq!(exit, Some(i32::from(!on)), "{data}");
        let levels = |list: &str, rule: &str| -> BTreeSet<String> {
            of_rule(&data, list, rule)
                .iter()
                .map(|item| item["level"].as_str().unwrap().to_string())
                .collect()
        };
        let one = |level: &str| BTreeSet::from([level.to_string()]);
        if on {
            assert_eq!(levels("warnings", "evidence-missing"), one("warn"));
            assert_eq!(data["violations"], serde_json::json!([]));
        } else {
            assert_eq!(levels("violations", "evidence-missing"), one("error"));
            let violations = data["violations"].as_array().unwrap();
            assert!(
                violations.iter().all(|v| v["rule"] == "evidence-missing"),
                "{data}"
            );
        }
        assert_eq!(levels("warnings", "review-missing"), one("warn"), "{data}");
        assert_eq!(levels("warnings", "ci-run"), one("info"), "{data}");
        assert!(levels("warnings", "audit-missing").is_empty(), "{data}");
    }
}

/// gate.lint.12: a scenario whose subject has no record is one item, of the strictest rule that asked for a scope of statuses.
#[test]
fn gate_lint_12_a_scenario_of_a_missing_subject_counts_once() {
    let dir = repo();
    let repo = dir.path();
    write(
        repo,
        "specs/kind=feature/area=ghost/add.feature",
        &format!(
            "Feature: ghost\n{BY}\n{BY}  @subject:ghost\n  @case:failure\n  @ghost.pay.01\n  Scenario: Nobody's\n    Given a cart\n"
        ),
    );
    commit(repo);
    let both = |missing: &str, case: &str| {
        format!(
            "lint: {{ rules: {{ evidence-missing: {{ level: {missing}, options: {{ scope: [verifying] }} }}, case-missing: {{ level: {case}, options: {{ scope: [verifying], cases: [failure] }} }} }} }}\n"
        )
    };
    let advisory = {
        let until = (chrono::Utc::now() + chrono::Duration::days(5)).format("%Y-%m-%d");
        format!("advisory: {{ until: {until}, reason: why }}\n")
    };
    let steps =
        "lint: { rules: { evidence-steps: { level: error, options: { scope: [verifying] } } } }\n";
    for (policy, mode, expected) in [
        (
            both("error", "error"),
            "",
            Some(("violations", "evidence-missing", "error")),
        ),
        (
            both("warn", "warn"),
            "",
            Some(("warnings", "evidence-missing", "warn")),
        ),
        (
            both("warn", "error"),
            "",
            Some(("violations", "case-missing", "error")),
        ),
        (
            both("error", "error"),
            &advisory,
            Some(("warnings", "evidence-missing", "warn")),
        ),
        (steps.to_string(), "", None),
    ] {
        let _ = std::fs::remove_file(repo.join(canon_model::paths::POLICY_APPROVAL_FILE));
        approve_at(repo, &policy, ALWAYS);
        append_approved(repo, mode);
        let (exit, data) = gate(repo);
        let found: Vec<(&str, &str, &str)> = ["violations", "warnings"]
            .into_iter()
            .flat_map(|list| {
                data[list]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(move |item| {
                        (
                            list,
                            item["rule"].as_str().unwrap(),
                            item["level"].as_str().unwrap(),
                        )
                    })
            })
            .collect();
        assert_eq!(found, Vec::from_iter(expected), "{policy}{mode}: {data}");
        let blocks = expected.is_some_and(|(list, ..)| list == "violations");
        assert_eq!(exit, Some(i32::from(blocks)), "{policy}{mode}: {data}");
    }
}
