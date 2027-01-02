//! `canon works open` and `canon works close` workflow-started gate under `workflows.required: true` (0.77.1).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, SessionId, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind, paths,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use works_shop::*;

const WORKFLOW_YAML: &str = r"schema: workflow/1
id: feature-flow
version: 1.0.0
title: Feature workflow
steps:
  - id: design
    title: Design check
    skippable: false
    evidence:
      required: false
      kind: path
    next: [build]
  - id: build
    title: Build implementation
    skippable: false
    requires: [design]
    evidence:
      required: false
      kind: path
    next: []
";

const SCALE_YAML: &str = r"schema: scale/1
version: 1.0.0
levels:
  - id: standard
    title: Standard change
    criteria:
      - {id: touches-users, text: Does the change touch what users see?, yes: true}
    steps: all
";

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
    write(
        repo,
        ".canon/workflows/feature-flow/1.0.0.yaml",
        WORKFLOW_YAML,
    );
    write(repo, ".canon/scale.yaml", SCALE_YAML);
    write(
        repo,
        "docs/notes.md",
        "# Notes {#notes}\n\n## Guide {#guide}\n",
    );
    // Add a non-design item source so we can test non-design documentation works too.
    let cfg_with_notes = format!(
        "storage: {{ mode: local }}\nitems:\n  sources:\n    - {{id: design, headings: \"docs/design.md\"}}\n    - {{id: notes, headings: \"docs/notes.md\"}}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n{}",
        works_since.map_or_default(|since| format!("  works_since: \"{since}\"\n"))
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
        &[
            "subjects",
            "create",
            "--id",
            "shop-auth",
            "--domain",
            "auth",
            "--title",
            "Shop Auth",
        ],
    );
    shop.ok(
        actor,
        &[
            "changes",
            "create",
            "--id",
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
            "touches-users=yes",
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
    assert!(err["field"].is_null());
    assert!(
        err["hint"]["text"]
            .as_str()
            .is_some_and(|h| h.contains("--work-kind"))
    );
}

#[test]
fn works_close_11_a_build_without_a_workflow_is_refused() {
    let shop = workflow_shop(None);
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
            "--what-changed",
            "Implemented login change",
        ],
        "WORKFLOW_REQUIRED",
    );
    assert!(err["field"].is_null());
    assert!(
        err["hint"]["text"]
            .as_str()
            .is_some_and(|h| h.contains("--change"))
    );
}

#[test]
fn works_items_14_works_close_10_a_work_that_wrote_the_design_closes_and_builds_nothing() {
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

    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &work_id,
            "--delivered",
            "text=docs/design.md",
            "--what-changed",
            "Updated payment design spec",
        ],
    );

    let apart = shop.ok("ada", &["items", "list", "--out-of-step"]);
    let sections = apart["items"].as_array().unwrap();
    assert_eq!(sections.len(), 1, "{apart:#}");
    assert_eq!(sections[0]["id"], "design#payment");
    assert_eq!(sections[0]["state"], "open");
    assert_eq!(
        sections[0]["design"],
        serde_json::json!({
            "progress": "text_first",
            "textAhead": [{"kind": "work", "id": work_id}]
        })
    );
    let board = shop.ok("ada", &["board"]);
    let design = &board["design"];
    assert_eq!(design["textFirst"], 1, "{design:#}");
    assert_eq!(design["built"], 0, "{design:#}");
    assert_eq!(design["outOfStep"][0]["id"], "design#payment");
}

#[test]
fn works_close_14_a_documentation_that_delivers_code_of_the_design_needs_a_workflow() {
    let shop = workflow_shop(None);
    let design = std::fs::read_to_string(shop.repo().join("docs/design.md")).unwrap();
    let with_colon = format!("{design}\n## Two {{#api:v2}}\n");
    write(shop.repo(), "docs/design.md", &with_colon);
    git(shop.repo(), &["add", "docs/design.md"]);
    git(shop.repo(), &["commit", "-qm", "another design"]);
    let code = format!("code={}", head_commit(&shop));
    for section in ["design#payment", "design#api:v2"] {
        let mut open = vec!["works", "open", section, "--title", section];
        open.extend(["--work-kind", "documentation"]);
        for row in ["text=ada", "code=ada", "review=none"] {
            open.extend(["--deliver", row]);
        }
        for closest in ["text=docs/design.md", "code=docs/design.md"] {
            open.extend(["--closest", closest]);
        }
        let opened = shop.ok("ada", &open);
        let work = opened["id"].as_str().unwrap();
        let mut close = vec!["works", "close", work, "--what-changed", "Built it"];
        close.extend(["--delivered", "text=docs/design.md", "--delivered", &code]);
        shop.refused("ada", &close, "WORKFLOW_REQUIRED");
    }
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
        &[
            "works",
            "close",
            fix_id,
            "--delivered",
            &delivered_code,
            "--what-changed",
            "Applied small login fix",
        ],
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
            "--what-changed",
            "Updated non-design notes guide",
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
            "--what-changed",
            "Completed existing docs survey",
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
            "--what-changed",
            "Delivered login work via explicit change",
            "--change",
            "auth-flow",
        ],
    );
    assert_eq!(closed_a["ok"], true);
    assert!(closed_a["data"].get("workflowUnstarted").is_none());

    // Case B: implicit via linked commit on change (no --change flag required)
    let commit_url = format!("https://github.com/acme/shop/commit/{commit}");
    shop.ok(
        "ada",
        &["changes", "link", "auth-flow", "--url", &commit_url],
    );
    let work_b = open_build_work(&shop, "bo", "design#payment");
    let closed_b = shop.answer(
        "bo",
        &[
            "works",
            "close",
            &work_b,
            "--delivered",
            &delivered,
            "--what-changed",
            "Delivered payment work via linked commit",
        ],
    );
    assert_eq!(closed_b["ok"], true);
    assert!(closed_b["data"].get("workflowUnstarted").is_none());
}

#[test]
fn works_close_build_refused_when_change_has_illegal_non_skippable_skip() {
    let shop = workflow_shop(None);
    shop.ok(
        "ada",
        &[
            "subjects",
            "create",
            "--id",
            "shop-auth",
            "--domain",
            "auth",
            "--title",
            "Shop Auth",
        ],
    );
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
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
            "touches-users=yes",
        ],
    );
    // Inject a raw skip event for skippable: false step `design` directly into the ledger.
    let mut skip_event = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("ada", RoleId::parse("implementer").unwrap())
                .with_session(SessionId::parse("session-of-ada").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("bad-skip").unwrap(),
        2,
        WorkflowEventKind::Skip,
    );
    skip_event.workflow = Some("feature-flow@1.0.0".to_string());
    skip_event.step = Some("design".to_string());
    skip_event.rationale = Some("attempted bypass".to_string());
    let mut raw_value = serde_json::to_value(&skip_event).unwrap();
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut raw_value).unwrap();
    let sealed: WorkflowEvent = serde_json::from_value(raw_value).unwrap();
    GitTier::new(shop.repo().join(paths::LEDGER_DIR))
        .write(&sealed)
        .unwrap();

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
            "--what-changed",
            "Attempted close with illegal skip",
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
        &[
            "works",
            "close",
            &legacy_work,
            "--delivered",
            &delivered,
            "--what-changed",
            "Closed legacy work opened before cutoff",
        ],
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
    let close_event = shop.event(&legacy_work, "close");
    assert_eq!(close_event["workflow_unstarted"], true);

    // Now move works_since to the past: a newly opened work is AT/AFTER works_since -> hard refused!
    let cfg_past = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n  works_since: \"2020-01-01T00:00:00Z\"\n";
    write(shop.repo(), "canon.yaml", cfg_past);
    let new_work = open_build_work(&shop, "bo", "design#payment");
    let err = shop.refused(
        "bo",
        &[
            "works",
            "close",
            &new_work,
            "--delivered",
            &delivered,
            "--what-changed",
            "Attempted close after cutoff without workflow",
        ],
        "WORKFLOW_REQUIRED",
    );
    assert!(err["field"].is_null());
}

#[test]
fn workflows_min_versions_blocks_new_change_on_old_version_but_lets_started_change_finish() {
    let shop = workflow_shop(None);
    let v2 = r"schema: workflow/1
id: feature-flow
version: 2.0.0
title: Feature workflow v2
extends: feature-flow@1.0.0
steps:
  - id: search-and-research
    before: design
    title: Search and research first
    skippable: false
    requires: []
    evidence:
      required: false
      kind: path
    next: [design]
";
    write(shop.repo(), ".canon/workflows/feature-flow/2.0.0.yaml", v2);
    shop.ok("ada", &["workflows", "lock"]);

    // 1. Start legacy-ch on 1.0.0 BEFORE min_versions is enabled
    shop.ok(
        "ada",
        &[
            "subjects", "create", "--id", "shop-min", "--domain", "auth", "--title", "Shop Min",
        ],
    );
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
            "legacy-ch",
            "--subject",
            "shop-min",
            "--title",
            "Legacy change",
        ],
    );
    shop.ok(
        "ada",
        &[
            "workflows",
            "judge",
            "legacy-ch",
            "--level",
            "standard",
            "--answer",
            "touches-users=yes",
        ],
    );
    shop.ok(
        "ada",
        &[
            "workflows",
            "done",
            "legacy-ch",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
        ],
    );

    // 2. Enable workflows.min_versions: feature-flow -> 2.0.0
    let cfg = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n  min_versions:\n    feature-flow: \"2.0.0\"\n";
    write(shop.repo(), "canon.yaml", cfg);

    // 3. legacy-ch (already started on 1.0.0) finishes cleanly on 1.0.0
    let done_legacy = shop.answer(
        "ada",
        &[
            "workflows",
            "done",
            "legacy-ch",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "build",
        ],
    );
    assert_eq!(done_legacy["ok"], true);

    // 4. new-ch (even after judge, 0 events on 1.0.0) is REFUSED starting 1.0.0
    shop.ok(
        "bo",
        &[
            "changes",
            "create",
            "--id",
            "new-ch",
            "--subject",
            "shop-min",
            "--title",
            "New change",
        ],
    );
    shop.ok(
        "bo",
        &[
            "workflows",
            "judge",
            "new-ch",
            "--level",
            "standard",
            "--answer",
            "touches-users=yes",
        ],
    );
    let refused_old = shop.refused(
        "bo",
        &[
            "workflows",
            "done",
            "new-ch",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
        ],
        "WORKFLOW_RETIRE_CONFLICT",
    );
    assert_eq!(refused_old["reason"], "WORKFLOW_RETIRED");
    assert_eq!(refused_old["field"], "/workflow");

    // 5. new-ch on 2.0.0 cannot skip search-and-research, and succeeds once it does search-and-research
    let refused_skip = shop.refused(
        "bo",
        &[
            "workflows",
            "skip",
            "new-ch",
            "--workflow",
            "feature-flow@2.0.0",
            "--step",
            "search-and-research",
            "--rationale",
            "trying to skip",
        ],
        "WORKFLOW_STEP_CONFLICT",
    );
    assert_eq!(refused_skip["reason"], "WORKFLOW_STEP_NOT_SKIPPABLE");

    let done_new = shop.answer(
        "bo",
        &[
            "workflows",
            "done",
            "new-ch",
            "--workflow",
            "feature-flow@2.0.0",
            "--step",
            "search-and-research",
        ],
    );
    assert_eq!(done_new["ok"], true);

    // 6. In-flight change whose approved brief declares `workflow: feature-flow@1.0.0` (with zero workflow_event
    //    records yet) is recognized as already started under 1.0.0 and NOT refused by min_versions (0.79.1, #528).
    let cfg_v1 = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n";
    write(shop.repo(), "canon.yaml", cfg_v1);
    shop.ok(
        "bo",
        &[
            "changes",
            "create",
            "--id",
            "brief-only-ch",
            "--subject",
            "shop-min",
            "--title",
            "Brief-frontmatter started change",
            "--change-kind",
            "chore",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/brief-only-ch/brief.md",
        &clean_chore_brief("---\nkind: chore\nworkflow: feature-flow@1.0.0\nstep: design\n---\n"),
    );
    shop.ok(
        "bo",
        &[
            "workflows",
            "judge",
            "brief-only-ch",
            "--level",
            "standard",
            "--answer",
            "touches-users=yes",
        ],
    );
    shop.ok(
        "bo",
        &[
            "briefs",
            "approve",
            "brief-only-ch",
            "--approver",
            "Lead",
            "--note",
            "approved under v1",
        ],
    );

    // 7. In-flight change with a tagged record (finding) under feature-flow@1.0.0 (and zero workflow_event records
    //    and no brief frontmatter workflow:) also counts as already_started under min_versions (0.79.1, #528).
    shop.ok(
        "bo",
        &[
            "changes",
            "create",
            "--id",
            "tagged-only-ch",
            "--subject",
            "shop-min",
            "--title",
            "Tagged-record started change",
            "--change-kind",
            "chore",
        ],
    );
    shop.ok(
        "bo",
        &[
            "workflows",
            "judge",
            "tagged-only-ch",
            "--level",
            "standard",
            "--answer",
            "touches-users=yes",
        ],
    );
    shop.ok(
        "bo",
        &[
            "findings",
            "create",
            "--change",
            "tagged-only-ch",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--introduced-unknown",
            "--actor",
            "bo",
            "--summary",
            "early note on v1",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
            "--promote",
        ],
    );
    write(shop.repo(), "canon.yaml", cfg);
    let done_brief_old = shop.answer(
        "bo",
        &[
            "workflows",
            "done",
            "brief-only-ch",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
        ],
    );
    assert_eq!(
        done_brief_old["ok"], true,
        "approved brief frontmatter workflow: 1.0.0 must count as already_started under min_versions: {done_brief_old:#}"
    );
    let done_tagged_old = shop.answer(
        "bo",
        &[
            "workflows",
            "done",
            "tagged-only-ch",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
        ],
    );
    assert_eq!(
        done_tagged_old["ok"], true,
        "tagged record under 1.0.0 must count as already_started under min_versions: {done_tagged_old:#}"
    );

    // 8. An unapproved edit changing an already-approved brief's frontmatter `workflow:` to an older
    //    version MUST NOT bypass `min_versions` (0.79.1, #528).
    shop.ok(
        "bo",
        &[
            "changes",
            "create",
            "--id",
            "unapproved-edit-ch",
            "--subject",
            "shop-min",
            "--title",
            "Unapproved workflow edit change",
            "--change-kind",
            "chore",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/unapproved-edit-ch/brief.md",
        &clean_chore_brief("---\nkind: chore\nworkflow: feature-flow@2.0.0\nstep: design\n---\n"),
    );
    shop.ok(
        "bo",
        &[
            "workflows",
            "judge",
            "unapproved-edit-ch",
            "--level",
            "standard",
            "--answer",
            "touches-users=yes",
        ],
    );
    shop.ok(
        "bo",
        &[
            "briefs",
            "approve",
            "unapproved-edit-ch",
            "--approver",
            "Lead",
            "--note",
            "approved under v2",
        ],
    );
    // Edit frontmatter without re-approving: still must not grandfather feature-flow@1.0.0.
    write(
        shop.repo(),
        ".canon/changes/unapproved-edit-ch/brief.md",
        &clean_chore_brief("---\nkind: chore\nworkflow: feature-flow@1.0.0\nstep: design\n---\n"),
    );
    let refused_unapproved_edit = shop.refused(
        "bo",
        &[
            "workflows",
            "done",
            "unapproved-edit-ch",
            "--workflow",
            "feature-flow@1.0.0",
            "--step",
            "design",
        ],
        "WORKFLOW_RETIRE_CONFLICT",
    );
    assert_eq!(refused_unapproved_edit["reason"], "WORKFLOW_RETIRED");
}

fn clean_chore_brief(frontmatter: &str) -> String {
    format!(
        "{frontmatter}# Clean up internal helper\n\n## Intent\n\nRemove duplicated formatting helper without changing output.\n\n## Category\n\nrefactor\n\n## Invariants\n\n==**Public CLI output and exit codes stay identical.**==\n\n## Checks\n\n==**Existing test suite passes unchanged.**==\n\n## Out of scope\n\n- Any user-visible change.\n"
    )
}

#[test]
fn briefs_created_before_works_since_are_not_refused_by_required_or_min_versions() {
    let shop = workflow_shop(None);
    let v2 = r"schema: workflow/1
id: feature-flow
version: 2.0.0
title: Feature workflow v2
extends: feature-flow@1.0.0
steps:
  - id: search-and-research
    before: design
    title: Search and research first
    skippable: false
    requires: []
    evidence:
      required: false
      kind: path
    next: [design]
";
    write(shop.repo(), ".canon/workflows/feature-flow/2.0.0.yaml", v2);
    shop.ok("ada", &["workflows", "lock"]);

    // Temporarily disable required while authoring legacy unapproved changes.
    let cfg_off = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: false\n";
    write(shop.repo(), "canon.yaml", cfg_off);

    shop.ok(
        "ada",
        &[
            "subjects",
            "create",
            "--id",
            "legacy-subj",
            "--domain",
            "dev",
            "--title",
            "Legacy subject",
        ],
    );
    // 1. Legacy unapproved change with NO workflow:/step: frontmatter.
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
            "legacy-no-tag",
            "--subject",
            "legacy-subj",
            "--change-kind",
            "chore",
            "--title",
            "Legacy without tag",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/legacy-no-tag/brief.md",
        &clean_chore_brief("---\nkind: chore\ntouches: []\n---\n\n"),
    );

    // 2. Legacy unapproved change tagged with older version feature-flow@1.0.0.
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
            "legacy-old-ver",
            "--subject",
            "legacy-subj",
            "--change-kind",
            "chore",
            "--title",
            "Legacy old version",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/legacy-old-ver/brief.md",
        &clean_chore_brief(
            "---\nkind: chore\ntouches: []\nworkflow: feature-flow@1.0.0\nstep: design\n---\n\n",
        ),
    );

    // 3. Bare git-committed legacy brief (no Change record and no authors.jsonl) committed before cutoff.
    write(
        shop.repo(),
        ".canon/changes/legacy-git-only/brief.md",
        &clean_chore_brief(
            "---\nkind: chore\ntouches: []\nworkflow: feature-flow@1.0.0\nstep: design\n---\n\n",
        ),
    );
    git(
        shop.repo(),
        &["add", ".canon/changes/legacy-git-only/brief.md"],
    );
    git(shop.repo(), &["commit", "-qm", "add bare legacy brief"]);

    // Enable required: true + min_versions: 2.0.0 with works_since in the future:
    // all three legacy changes were created BEFORE works_since -> none becomes unreadable or refused.
    let cfg_future = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n  works_since: \"2099-01-01T00:00:00Z\"\n  min_versions:\n    feature-flow: \"2.0.0\"\n";
    write(shop.repo(), "canon.yaml", cfg_future);

    for slug in ["legacy-no-tag", "legacy-old-ver", "legacy-git-only"] {
        let checked = shop.answer("ada", &["briefs", "check", slug]);
        assert_eq!(
            checked["ok"], true,
            "pre-works_since brief {slug} must not be refused: {checked}"
        );
        let got = shop.answer("ada", &["changes", "get", slug]);
        assert_eq!(got["ok"], true, "changes get {slug}: {got}");
        assert_ne!(
            got["data"]["status"], "unreadable",
            "pre-works_since change {slug} must not become unreadable: {got}"
        );
    }

    // Move works_since into the past: newly created changes AT/AFTER works_since ARE refused.
    let cfg_past = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n  works_since: \"2020-01-01T00:00:00Z\"\n  min_versions:\n    feature-flow: \"2.0.0\"\n";
    write(shop.repo(), "canon.yaml", cfg_past);

    shop.ok(
        "bo",
        &[
            "changes",
            "create",
            "--id",
            "post-no-tag",
            "--subject",
            "legacy-subj",
            "--change-kind",
            "chore",
            "--title",
            "Post cutoff without tag",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/post-no-tag/brief.md",
        &clean_chore_brief("---\nkind: chore\ntouches: []\n---\n\n"),
    );
    let refused_no_tag = shop.refused(
        "bo",
        &["briefs", "check", "post-no-tag"],
        "WORKFLOW_REQUIRED",
    );
    assert_eq!(refused_no_tag["code"], "WORKFLOW_REQUIRED");

    shop.ok(
        "bo",
        &[
            "changes",
            "create",
            "--id",
            "post-old-ver",
            "--subject",
            "legacy-subj",
            "--change-kind",
            "chore",
            "--title",
            "Post cutoff old version",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/post-old-ver/brief.md",
        &clean_chore_brief(
            "---\nkind: chore\ntouches: []\nworkflow: feature-flow@1.0.0\nstep: design\n---\n\n",
        ),
    );
    let refused_old_ver = shop.refused(
        "bo",
        &["briefs", "check", "post-old-ver"],
        "WORKFLOW_RETIRE_CONFLICT",
    );
    assert_eq!(refused_old_ver["reason"], "WORKFLOW_RETIRED");
}

#[test]
fn approved_brief_keeps_approval_after_workflows_required_and_min_versions_enabled() {
    let shop = workflow_shop(None);
    let v2 = r"schema: workflow/1
id: feature-flow
version: 2.0.0
title: Feature workflow v2
extends: feature-flow@1.0.0
steps:
  - id: search-and-research
    before: design
    title: Search and research first
    skippable: false
    requires: []
    evidence:
      required: false
      kind: path
    next: [design]
";
    write(shop.repo(), ".canon/workflows/feature-flow/2.0.0.yaml", v2);
    shop.ok("ada", &["workflows", "lock"]);

    // Author and approve a brief BEFORE workflows.required and min_versions are enabled.
    let cfg_off = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: false\n";
    write(shop.repo(), "canon.yaml", cfg_off);
    shop.ok(
        "ada",
        &[
            "subjects",
            "create",
            "--id",
            "approved-subj",
            "--domain",
            "dev",
            "--title",
            "Approved subject",
        ],
    );
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
            "already-approved",
            "--subject",
            "approved-subj",
            "--change-kind",
            "chore",
            "--title",
            "Already approved change",
        ],
    );
    write(
        shop.repo(),
        ".canon/changes/already-approved/brief.md",
        &clean_chore_brief("---\nkind: chore\ntouches: []\n---\n\n"),
    );

    // Approve directly as a human (no CANON_ROLE).
    let approve_out = hermetic::canon()
        .current_dir(shop.repo())
        .args([
            "briefs",
            "approve",
            "already-approved",
            "--approver",
            "Journey",
            "--note",
            "approved before gate activation",
            "--json",
        ])
        .output()
        .expect("run briefs approve");
    assert_eq!(
        approve_out.status.code(),
        Some(0),
        "briefs approve failed: stdout={} stderr={}",
        String::from_utf8_lossy(&approve_out.stdout),
        String::from_utf8_lossy(&approve_out.stderr)
    );

    // Enable required: true + min_versions: 2.0.0 even with works_since in the past.
    let cfg_strict = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n    - {id: notes, headings: \"docs/notes.md\"}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n  works_since: \"2020-01-01T00:00:00Z\"\n  min_versions:\n    feature-flow: \"2.0.0\"\n";
    write(shop.repo(), "canon.yaml", cfg_strict);

    // The approved brief must stay approved without requiring re-approval.
    let check = shop.answer("ada", &["briefs", "check", "already-approved"]);
    assert_eq!(
        check["ok"], true,
        "approved brief must keep passing briefs check after gate activation: {check}"
    );
    let got = shop.answer("ada", &["changes", "get", "already-approved"]);
    assert_eq!(got["ok"], true, "changes get failed: {got}");
    assert_eq!(
        got["data"]["status"], "approved",
        "approved brief must retain approved status without re-approval: {got}"
    );
    assert_eq!(
        got["data"]["approval"]["current"], true,
        "approval must remain current: {got}"
    );
}

#[test]
fn works_close_cross_repo_change_and_without_code_auto_resolution() {
    let mut server = Server::of(["acme/work".to_string(), "acme/app".to_string()]);
    server.without_code = Some("acme/work");

    // Configure both repos with `workflows.required: true` and a locked workflow.
    for repo_name in ["acme/work", "acme/app"] {
        let repo = server.shop(repo_name).repo();
        let cfg = format!(
            "{SETTINGS}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n"
        );
        write(repo, "canon.yaml", &cfg);
        write(
            repo,
            ".canon/workflows/feature-flow/1.0.0.yaml",
            WORKFLOW_YAML,
        );
        write(repo, ".canon/scale.yaml", SCALE_YAML);
        server.shop(repo_name).ok("ada", &["workflows", "lock"]);
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-qm", "configure workflows"]);
    }

    // Start a real change + workflow in `acme/app` (target code repo), NOT in `acme/work`.
    start_change_with_workflow(server.shop("acme/app"), "ada", "app-login");
    git(server.shop("acme/app").repo(), &["add", "-A"]);
    git(
        server.shop("acme/app").repo(),
        &["commit", "-qm", "start app-login workflow"],
    );
    let app_commit = head_commit(server.shop("acme/app"));
    let commit_url = format!("https://github.com/acme/app/commit/{app_commit}");
    server.shop("acme/app").ok(
        "ada",
        &["changes", "link", "app-login", "--url", &commit_url],
    );
    let delivered_code = format!("code=acme/app@{app_commit}");

    // 1. Open a build work in `acme/work` (`without_code: true`), close with `--change acme/app:app-login`.
    let opened1 = server.run(
        "acme/work",
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "build",
            "--for-repository",
            "acme/app",
            "--title",
            "Cross-repo login build",
            "--deliver",
            "code=ada",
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
            "code=acme/app:src/login.rs",
        ],
    );
    assert_eq!(opened1["ok"], true, "{opened1:#}");
    let work1 = opened1["data"]["id"].as_str().unwrap().to_string();

    // Nonexistent cross-repo change MUST be refused with WORKFLOW_REQUIRED.
    let bad = server.run(
        "acme/work",
        "ada",
        &[
            "works",
            "close",
            &work1,
            "--delivered",
            &delivered_code,
            "--change",
            "acme/app:no-such-change",
            "--what-changed",
            "Implemented login in acme/app",
        ],
    );
    assert_eq!(bad["ok"], false, "{bad:#}");
    assert_eq!(bad["error"]["code"], "WORKFLOW_REQUIRED", "{bad:#}");

    // Valid `--change acme/app:app-login` MUST succeed!
    let closed1 = server.run(
        "acme/work",
        "ada",
        &[
            "works",
            "close",
            &work1,
            "--delivered",
            &delivered_code,
            "--change",
            "acme/app:app-login",
            "--what-changed",
            "Implemented login in acme/app",
        ],
    );
    assert_eq!(closed1["ok"], true, "{closed1:#}");

    // 2. Open another build work in `acme/work`, close WITHOUT `--change` (auto-resolves `acme/app` from `--delivered`).
    let opened2 = server.run(
        "acme/work",
        "ada",
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "build",
            "--for-repository",
            "acme/app",
            "--title",
            "Cross-repo payment build",
            "--deliver",
            "code=ada",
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
            "code=acme/app:src/pay.rs",
        ],
    );
    assert_eq!(opened2["ok"], true, "{opened2:#}");
    let work2 = opened2["data"]["id"].as_str().unwrap().to_string();

    let closed2 = server.run(
        "acme/work",
        "ada",
        &[
            "works",
            "close",
            &work2,
            "--delivered",
            &delivered_code,
            "--what-changed",
            "Implemented payment in acme/app",
        ],
    );
    assert_eq!(
        closed2["ok"], true,
        "without_code repo must auto-resolve started workflow in delivered target repo: {closed2:#}"
    );
}

/// Opens a build work in the hub `acme/work` for `repository` and answers what closing it with `code` says.
fn close_in_hub(server: &Server, item: &str, repository: &str, code: &str) -> Value {
    let mut call = vec!["works", "open", item, "--work-kind", "build"];
    call.extend(["--for-repository", repository, "--title", item]);
    for row in [
        "code=ada",
        "text=none",
        "tests=none",
        "measurement=none",
        "review=none",
    ] {
        call.extend(["--deliver", row]);
    }
    call.extend([
        "--deliver",
        "release=none",
        "--closest",
        "code=src/login.rs",
    ]);
    let opened = server.run("acme/work", "ada", &call);
    assert_eq!(opened["ok"], true, "{opened:#}");
    let work = opened["data"]["id"].as_str().unwrap();
    let delivered = format!("code={code}");
    let close = [
        "works",
        "close",
        work,
        "--delivered",
        &delivered,
        "--what-changed",
        "Built it",
    ];
    server.run("acme/work", "ada", &close)
}

#[test]
fn works_close_13_a_hub_asks_for_a_workflow_only_where_a_repository_it_delivers_in_asks_for_one() {
    let mut server = Server::of(["acme/work".to_string(), "acme/app".to_string()]);
    server.without_code = Some("acme/work");
    let required = format!(
        "{SETTINGS}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n"
    );
    let configure = |name: &str| {
        let repo = server.shop(name).repo();
        write(repo, "canon.yaml", &required);
        write(
            repo,
            ".canon/workflows/feature-flow/1.0.0.yaml",
            WORKFLOW_YAML,
        );
        write(repo, ".canon/scale.yaml", SCALE_YAML);
        server.shop(name).ok("ada", &["workflows", "lock"]);
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-qm", "configure workflows"]);
    };
    let more = "# One {#one}\n\n# Two {#two}\n\n# Three {#three}\n";
    write(server.shop("acme/work").repo(), "docs/more.md", more);
    configure("acme/work");
    let code = format!("acme/app@{}", head_commit(server.shop("acme/app")));

    let closed = close_in_hub(&server, "design#login", "acme/app", &code);
    assert_eq!(closed["ok"], true, "{closed:#}");
    assert_eq!(closed["data"]["workflowUnstarted"], true, "{closed:#}");
    let said = closed["meta"]["warnings"].to_string();
    assert!(
        said.contains("no workflow applied") && said.contains("acme/app"),
        "{said}"
    );

    // a repository of another server
    let elsewhere = format!("acme/elsewhere@{}", "a".repeat(40));
    let closed = close_in_hub(&server, "design#payment", "acme/elsewhere", &elsewhere);
    assert_eq!(closed["ok"], true, "{closed:#}");
    assert_eq!(closed["data"]["workflowUnstarted"], true, "{closed:#}");

    configure("acme/app");
    let commit = code.replace("acme/app@", "https://github.com/acme/app/commit/");
    for (item, repository, code) in [
        ("design#lockout", "acme/app", code.as_str()),
        // the code is of a repository that asks, however it is spelled and whatever else the work names
        ("design#one", "acme/elsewhere", &commit),
        ("design#two", "acme/elsewhere", &code.replace('@', ".git@")),
        (
            "design#three",
            "acme/elsewhere",
            "https://git.example.com/acme/app/commit/1",
        ),
    ] {
        let refused = close_in_hub(&server, item, repository, code);
        let error = &refused["error"]["code"];
        assert_eq!(error, "WORKFLOW_REQUIRED", "{code}: {refused:#}");
    }
}

#[test]
fn works_close_12_a_hub_closes_a_work_that_names_no_repository_and_delivers_no_code() {
    let mut server = Server::of(["acme/work".to_string()]);
    server.without_code = Some("acme/work");
    let hub = server.shop("acme/work").repo();
    let config = format!("{SETTINGS}\nworkflows:\n  required: true\n");
    write(hub, "canon.yaml", &config);
    git(hub, &["add", "-A"]);
    git(hub, &["commit", "-qm", "ask for workflows"]);
    let mut call = vec!["works", "open", "directive:41", "--work-kind", "build"];
    call.extend(["--for-repository", "none", "--title", "Measure the sign-in"]);
    for row in [
        "measurement=ada",
        "text=none",
        "code=none",
        "tests=none",
        "review=none",
        "release=none",
    ] {
        call.extend(["--deliver", row]);
    }
    call.extend(["--closest", "measurement=https://numbers.example.com/0"]);
    let opened = server.run("acme/work", "ada", &call);
    assert_eq!(opened["ok"], true, "{opened:#}");
    let close = [
        "works",
        "close",
        opened["data"]["id"].as_str().unwrap(),
        "--delivered",
        "measurement=https://numbers.example.com/1",
        "--what-changed",
        "Measured it",
    ];
    let closed = server.run("acme/work", "ada", &close);
    assert_eq!(closed["ok"], true, "{closed:#}");
    assert_eq!(closed["data"]["workflowUnstarted"], true, "{closed:#}");
    let said = closed["meta"]["warnings"].to_string();
    assert!(said.contains("names no repository"), "{said}");

    // code of the repository of records itself is no code it may hold
    let mut call = vec!["works", "open", "directive:42", "--work-kind", "build"];
    call.extend(["--for-repository", "none", "--title", "Build the sign-in"]);
    for row in [
        "code=ada",
        "text=none",
        "tests=none",
        "review=none",
        "release=none",
        "measurement=none",
    ] {
        call.extend(["--deliver", row]);
    }
    call.extend(["--closest", "code=https://numbers.example.com/0"]);
    let opened = server.run("acme/work", "ada", &call);
    let work = opened["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{opened:#}"));
    let close = [
        "works",
        "close",
        work,
        "--delivered",
        "code=acme/work#12",
        "--what-changed",
        "Built it",
    ];
    let refused = server.run("acme/work", "ada", &close);
    assert_eq!(refused["error"]["code"], "WORKFLOW_REQUIRED", "{refused:#}");
}

#[test]
fn a_hub_says_the_same_of_a_repository_that_may_not_be_read_and_of_one_that_is_not_there() {
    let mut server = Server::of(["acme/work".to_string(), "acme/app".to_string()]);
    server.without_code = Some("acme/work");
    let hub = server.shop("acme/work").repo();
    let config = format!("{SETTINGS}\nworkflows:\n  required: true\n");
    write(hub, "canon.yaml", &config);
    git(hub, &["add", "-A"]);
    git(hub, &["commit", "-qm", "ask for workflows"]);
    server.closed = Some("acme/app");
    let said = |item: &str, name: &str| {
        let code = format!("{name}@{}", "a".repeat(40));
        let closed = close_in_hub(&server, item, name, &code);
        assert_eq!(closed["data"]["workflowUnstarted"], true, "{closed:#}");
        let work = closed["data"]["id"].as_str().unwrap();
        let warnings = closed["meta"]["warnings"].to_string();
        warnings.replace(work, "<work>").replace(name, "<name>")
    };
    assert_eq!(
        said("design#login", "acme/app"),
        said("design#payment", "acme/elsewhere")
    );
}
