//! `canon works open` and `canon works close` workflow-started gate under `workflows.required: true` (0.77.1).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::paths;
use serde_json::{json, Value};
use works_shop::*;

const WORKFLOW_YAML: &str = r#"schema: workflow/1
id: feature-flow
version: 1.0.0
title: Feature workflow
steps:
  - id: design
    title: Design check
    skippable: false
    doneWhen:
      - design reviewed
    evidence:
      required: false
  - id: build
    title: Build implementation
    skippable: false
    requires: [design]
    doneWhen:
      - implementation complete
    evidence:
      required: false
"#;

const SCALE_YAML: &str = r#"schema: scale/1
version: 1.0.0
criteria:
  - id: scope
    question: Scope size?
    enum: [small, large]
levels:
  - id: standard
    title: Standard change
    workflows: [feature-flow@1.0.0]
"#;

fn workflow_shop(works_since: Option<&str>) -> Shop {
    let shop = shop();
    let repo = shop.repo();
    let mut cfg = format!(
        "{SETTINGS}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n"
    );
    if let Some(since) = works_since {
        cfg.push_str(&format!("  works_since: \"{since}\"\n"));
    }
    write(repo, "canon.yaml", &cfg);
    write(repo, ".canon/workflows/feature-flow/1.0.0.yaml", WORKFLOW_YAML);
    write(repo, ".canon/scale.yaml", SCALE_YAML);
    write(repo, "docs/notes.md", "# Notes {#notes}\n\n## Guide {#guide}\n");
    // Add a non-design item source so we can test non-design documentation works too.
    let cfg_with_notes = format!(
        "storage: {{ mode: local }}\nitems:\n  sources:\n    - {{id: design, headings: \"docs/design.md\"}}\n    - {{id: notes, headings: \"docs/notes.md\"}}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n{}",
        works_since
            .map(|since| format!("  works_since: \"{since}\"\n"))
            .unwrap_or_default()
    );
    write(repo, "canon.yaml", &cfg_with_notes);
    shop.ok("ada", &["workflows", "lock"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "enable required workflows"]);
    shop
}

fn head_commit(shop: &Shop) -> String {
    git(shop.repo(), &["rev-parse", "HEAD"])
}

fn open_build_work(shop: &Shop, actor: &str, item: &str) -> String {
    let report = shop.ok(
        actor,
        &[
            "works",
            "open",
            item,
            "--work-kind",
            "build",
            "--title",
            "Build feature",
            "--deliver",
            &format!("code={actor}"),
            "--deliver",
            "text=none",
            "--deliver",
            "tests=none",
            "--deliver",
            "measurement=none",
            "--deliver",
            "review=none",
            "--deliver",
            "release=none",
            "--closest",
            "code=src/session.rs",
        ],
    );
    report["id"].as_str().unwrap().to_string()
}

fn start_change_with_workflow(shop: &Shop, actor: &str, slug: &str) {
    shop.ok(
        actor,
        &["subjects", "create", "shop-auth", "--title", "Shop Auth"],
    );
    shop.ok(
        actor,
        &[
            "changes",
            "create",
            slug,
            "--subject",
            "shop-auth",
            "--title",
            "Auth flow",
        ],
    );
    shop.ok(
        actor,
        &[
            "workflows",
            "judge",
            slug,
            "--level",
            "standard",
            "--answer",
            "scope=large",
        ],
    );
    shop.ok(
        actor,
        &[
            "workflows",
            "done",
            slug,
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
        ],
    );
}

#[test]
fn works_open_without_work_kind_is_refused_when_workflows_required() {
    let shop = workflow_shop(None);
    let err = shop.refused(
        "ada",
        &["works", "open", "design#login"],
        "WORKFLOW_REQUIRED",
    );
    assert_eq!(err["field"], "/workKind");
}

#[test]
fn works_close_build_without_workflow_is_refused() {
    let shop = workflow_shop(None);
    let work_id = open_build_work(&shop, "ada", "design#login");
    let commit = head_commit(&shop);
    let delivered = format!("code={commit}");

    let err = shop.refused(
        "ada",
        &["works", "close", &work_id, "--delivered", &delivered],
        "WORKFLOW_REQUIRED",
    );
    assert_eq!(err["field"], "/change");
}

#[test]
fn works_close_design_documentation_without_workflow_is_refused() {
    let shop = workflow_shop(None);
    let report = shop.ok(
        "ada",
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "documentation",
            "--title",
            "Payment design spec",
            "--deliver",
            "text=ada",
            "--deliver",
            "review=none",
            "--closest",
            "text=docs/design.md",
        ],
    );
    let work_id = report["id"].as_str().unwrap().to_string();

    let err = shop.refused(
        "ada",
        &[
            "works",
            "close",
            &work_id,
            "--delivered",
            "text=docs/design.md",
        ],
        "WORKFLOW_REQUIRED",
    );
    assert_eq!(err["field"], "/change");
}

#[test]
fn works_close_fix_survey_and_non_design_doc_are_exempt_without_workflow() {
    let shop = workflow_shop(None);
    let commit = head_commit(&shop);
    let delivered_code = format!("code={commit}");

    // 1. Small fix passes without any workflow
    let fix = shop.ok(
        "ada",
        &["works", "open", "design#login", "--work-kind", "fix"],
    );
    let fix_id = fix["id"].as_str().unwrap();
    let closed_fix = shop.answer(
        "ada",
        &["works", "close", fix_id, "--delivered", &delivered_code],
    );
    assert_eq!(closed_fix["ok"], true);
    assert!(closed_fix["meta"].get("warnings").is_none());

    // 2. Non-design documentation passes without any workflow
    let doc = shop.ok(
        "bo",
        &[
            "works",
            "open",
            "notes#guide",
            "--work-kind",
            "documentation",
            "--title",
            "Notes guide update",
            "--deliver",
            "text=bo",
            "--deliver",
            "review=none",
            "--closest",
            "text=docs/notes.md",
        ],
    );
    let doc_id = doc["id"].as_str().unwrap();
    let closed_doc = shop.answer(
        "bo",
        &[
            "works",
            "close",
            doc_id,
            "--delivered",
            "text=docs/notes.md",
        ],
    );
    assert_eq!(closed_doc["ok"], true);

    // 3. Survey passes without any workflow
    let survey = shop.ok(
        "cy",
        &[
            "works",
            "open",
            "notes#notes",
            "--work-kind",
            "survey",
            "--title",
            "Survey existing docs",
            "--deliver",
            "rows=cy",
            "--deliver",
            "table=none",
            "--closest",
            "rows=docs/notes.md",
        ],
    );
    let survey_id = survey["id"].as_str().unwrap();
    let closed_survey = shop.answer(
        "cy",
        &[
            "works",
            "close",
            survey_id,
            "--delivered",
            "rows=docs/notes.md",
        ],
    );
    assert_eq!(closed_survey["ok"], true);
}

#[test]
fn works_close_build_passes_once_workflow_started_via_change_flag_or_linked_commit() {
    let shop = workflow_shop(None);
    start_change_with_workflow(&shop, "ada", "auth-flow");
    let commit = head_commit(&shop);
    let delivered = format!("code={commit}");

    // Case A: explicit --change
    let work_a = open_build_work(&shop, "ada", "design#login");
    let closed_a = shop.answer(
        "ada",
        &[
            "works",
            "close",
            &work_a,
            "--delivered",
            &delivered,
            "--change",
            "auth-flow",
        ],
    );
    assert_eq!(closed_a["ok"], true);
    assert!(closed_a["data"].get("workflowUnstarted").is_none());

    // Case B: implicit via linked commit on change (no --change flag required)
    let commit_url = format!("https://github.com/acme/shop/commit/{commit}");
    shop.ok("ada", &["changes", "link", "auth-flow", "--url", &commit_url]);
    let work_b = open_build_work(&shop, "bo", "design#payment");
    let closed_b = shop.answer(
        "bo",
        &["works", "close", &work_b, "--delivered", &delivered],
    );
    assert_eq!(closed_b["ok"], true);
    assert!(closed_b["data"].get("workflowUnstarted").is_none());
}

#[test]
fn works_close_build_refused_when_change_has_illegal_non_skippable_skip() {
    let shop = workflow_shop(None);
    shop.ok(
        "ada",
        &["subjects", "create", "shop-auth", "--title", "Shop Auth"],
    );
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "bad-skip",
            "--subject",
            "shop-auth",
            "--title",
            "Bad skip",
        ],
    );
    shop.ok(
        "ada",
        &[
            "workflows",
            "judge",
            "bad-skip",
            "--level",
            "standard",
            "--answer",
            "scope=large",
        ],
    );
    // Inject a raw skip event for skippable: false step `design` directly into the ledger.
    let event_path = shop
        .repo()
        .join(paths::LEDGER_DIR)
        .join("kind=workflow_event")
        .join("bad-skip_000002_injected.json");
    std::fs::create_dir_all(event_path.parent().unwrap()).unwrap();
    let raw_skip = json!({
        "schema": 1,
        "kind": "workflow_event",
        "at": "2026-12-30T12:00:00Z",
        "actor": {"agent_id": "ada", "role": "implementer", "session_id": "session-of-ada"},
        "event_id": "01J00000000000000000000999",
        "change_id": "bad-skip",
        "seq": 2,
        "event": "skip",
        "workflow": "feature-flow@1.0.0",
        "step": "design",
        "rationale": "attempted bypass"
    });
    std::fs::write(&event_path, serde_json::to_string_pretty(&raw_skip).unwrap()).unwrap();

    let work_id = open_build_work(&shop, "ada", "design#login");
    let commit = head_commit(&shop);
    let delivered = format!("code={commit}");

    let err = shop.refused(
        "ada",
        &[
            "works",
            "close",
            &work_id,
            "--delivered",
            &delivered,
            "--change",
            "bad-skip",
        ],
        "WORKFLOW_STEP_CONFLICT",
    );
    assert_eq!(err["reason"], "WORKFLOW_STEP_NOT_SKIPPABLE");
    assert_eq!(err["field"], "/change");
}

#[test]
fn works_close_respects_works_since_cutoff_for_legacy_vs_new_works() {
    // Set works_since far in the future first: a work opened now is BEFORE works_since
    // -> closes with workflow_unstarted: true recorded in ledger AND WORKFLOW_REQUIRED warning.
    let shop = workflow_shop(Some("2099-01-01T00:00:00Z"));
    let legacy_work = open_build_work(&shop, "ada", "design#login");
    let commit = head_commit(&shop);
    let delivered = format!("code={commit}");

    let closed = shop.answer(
        "ada",
        &["works", "close", &legacy_work, "--delivered", &delivered],
    );
    assert_eq!(closed["ok"], true);
    assert_eq!(closed["data"]["workflowUnstarted"], true);
    let warnings = closed["meta"]["warnings"]
        .as_array()
        .expect("meta.warnings present");
    assert!(
        warnings.iter().any(|w| w["code"] == "WORKFLOW_REQUIRED"),
        "expected WORKFLOW_REQUIRED warning: {warnings:#?}"
    );
    let close_event: Value = shop.event(&legacy_work, "close");
    assert_eq!(close_event["workflow_unstarted"], true);

    // Now move works_since to the past: a newly opened work is AT/AFTER works_since -> hard refused!
    let cfg_past = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n  works_since: \"2020-01-01T00:00:00Z\"\n";
    write(shop.repo(), "canon.yaml", cfg_past);
    let new_work = open_build_work(&shop, "bo", "design#payment");
    let err = shop.refused(
        "bo",
        &["works", "close", &new_work, "--delivered", &delivered],
        "WORKFLOW_REQUIRED",
    );
    assert_eq!(err["field"], "/change");
}
