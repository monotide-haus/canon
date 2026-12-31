//! `canon board` through the real binary (`canon-0-75-board` F1 & F2).
//! A test named `works_board_NN_…` proves the scenario `works.board.NN`
//! (`.canon/specs/kind=feature/area=works/board.feature`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use serde_json::{json, Value};
use works_shop::{git, said, served, shop, write, Shop, SETTINGS};

fn board_roadmap_settings(status_path: Option<&str>) -> String {
    let mut cfg =
        format!("{SETTINGS}roadmap:\n  path: spec/roadmap.json\n  require_present: true\n");
    if let Some(sp) = status_path {
        cfg.push_str(&format!("  status_path: {sp}\n"));
    }
    cfg
}

fn write_roadmap(shop: &Shop, milestones: Value) {
    let doc = json!({
        "schemaVersion": 2,
        "milestones": milestones,
    });
    write(
        shop.repo(),
        "spec/roadmap.json",
        &serde_json::to_string_pretty(&doc).unwrap(),
    );
}

#[test]
fn works_board_01_single_snapshot_returns_works_milestones_subjects_directives_blockers_timeline_health_and_flags(
) {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &board_roadmap_settings(None));
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1-auth",
                "title": "Auth Milestone",
                "order": 1,
                "target": "2020-01-01",
                "owner": "ada",
                "priority": "p0",
                "links": {
                    "items": ["design#login"],
                    "canon": ["auth"],
                    "directives": ["1001"]
                }
            }
        ]),
    );

    // Create a subject in the canon ledger.
    let subj = shop.run(
        "planner-1",
        &[
            "--as",
            "planner",
            "subjects",
            "create",
            "--id",
            "auth",
            "--domain",
            "dev",
            "--title",
            "Authentication",
            "--actor",
            "planner-1",
            "--session",
            "sess-p1",
            "--json",
        ],
    );
    assert!(subj.status.success(), "subjects create: {}", said(&subj));

    // Open an active work on design#login answering directive 1001, add an open ask and a wait.
    let active_id = shop.opened(
        "ada",
        &[
            "design#login",
            "--title",
            "Implement login",
            "--directive",
            "1001",
        ],
    );
    shop.ok(
        "ada",
        &[
            "works",
            "ask",
            &active_id,
            "--whom",
            "lead",
            "--note",
            "Confirm token TTL?",
        ],
    );
    shop.ok(
        "ada",
        &["works", "wait", &active_id, "--on", "design sign-off"],
    );

    // Open an unlinked work and close it with empty results to trigger emptyEvidenceClose.
    let closed_id = shop.opened("bo", &["design#payment", "--title", "Payment cleanup"]);
    shop.record(&closed_id, 2, &json!({"event": "close", "results": []}));

    // Commit files so git state is clean.
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "board fixture"]);

    let answer = shop.answer("cy", &["board", "--directives", "1001"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    let data = &answer["data"];

    // Top-level snapshot fields.
    assert!(
        data["asOf"].as_str().is_some_and(|s| !s.is_empty()),
        "asOf missing: {data:#}"
    );
    assert!(
        data["repository"].as_str().is_some_and(|s| !s.is_empty()),
        "repository missing: {data:#}"
    );
    assert_eq!(data["health"], "blocked", "{data:#}");
    assert_eq!(data["uncountedPrivate"], 0, "{data:#}");

    // Summary counts.
    let summary = &data["summary"];
    assert_eq!(summary["worksTotal"], 2, "{summary:#}");
    assert_eq!(summary["worksOpen"], 1, "{summary:#}");
    assert_eq!(summary["worksBlocked"], 1, "{summary:#}");
    assert_eq!(summary["worksClosed"], 1, "{summary:#}");
    assert_eq!(summary["milestonesTotal"], 1, "{summary:#}");
    assert_eq!(summary["milestonesLate"], 1, "{summary:#}");
    assert_eq!(summary["subjectsTotal"], 1, "{summary:#}");
    assert_eq!(summary["directivesTotal"], 1, "{summary:#}");
    assert_eq!(summary["openAsks"], 1, "{summary:#}");
    assert!(
        summary["blockersTotal"].as_u64().unwrap() >= 2,
        "{summary:#}"
    );
    assert_eq!(summary["alerts"]["emptyEvidenceClose"], 1, "{summary:#}");

    // Works rows & integrity flags.
    let works = data["works"].as_array().unwrap();
    let active = works.iter().find(|w| w["id"] == active_id).unwrap();
    assert_eq!(active["state"], "open");
    assert_eq!(active["title"], "Implement login");
    assert_eq!(active["askedBy"], "ada");
    assert_eq!(active["quiet"], "lt1h");
    assert_eq!(active["openAsks"].as_array().unwrap().len(), 1);
    assert_eq!(active["openAsks"][0]["to"], "lead");
    assert_eq!(active["openAsks"][0]["question"], "Confirm token TTL?");
    assert_eq!(active["openAsks"][0]["blocking"], true);
    assert_eq!(active["milestones"][0]["id"], "m1-auth");
    assert_eq!(active["directives"], json!(["1001"]));
    assert_eq!(active["unverifiedLink"], false);
    assert_eq!(active["unknownActivity"], false);
    assert_eq!(active["emptyEvidenceClose"], false);
    assert_eq!(active["directiveBackrefMissing"], false);

    let closed = works.iter().find(|w| w["id"] == closed_id).unwrap();
    assert_eq!(closed["state"], "closed");
    assert_eq!(closed["emptyEvidenceClose"], true, "{closed:#}");

    // Milestones.
    let milestones = data["milestones"].as_array().unwrap();
    assert_eq!(milestones.len(), 1);
    let m1 = &milestones[0];
    assert_eq!(m1["id"], "m1-auth");
    assert_eq!(m1["title"], "Auth Milestone");
    assert_eq!(m1["target"], "2020-01-01");
    assert_eq!(m1["owner"], "ada");
    assert_eq!(m1["priority"], "p0");
    assert_eq!(m1["late"], true);
    assert_eq!(m1["directives"], json!(["1001"]));
    assert!(
        m1["workIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == &active_id),
        "{m1:#}"
    );
    assert!(
        m1["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["kind"] == "item" && l["ref"] == "design#login"),
        "{m1:#}"
    );

    // Subjects.
    let subjects = data["subjects"].as_array().unwrap();
    assert_eq!(subjects.len(), 1);
    assert_eq!(subjects[0]["id"], "auth");
    assert_eq!(subjects[0]["title"], "Authentication");

    // Directives.
    assert_eq!(data["directives"]["summary"]["total"], 1);
    assert_eq!(data["directives"]["items"][0]["directive"], "1001");

    // Blockers and timeline.
    assert!(
        data["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["source"] == "work" && b["id"] == active_id && b["kind"] == "open_ask"),
        "{data:#}"
    );
    assert!(
        !data["timeline"].as_array().unwrap().is_empty(),
        "timeline should record recent work activity: {data:#}"
    );

    // Human-readable output succeeds and summarizes the board.
    let human = shop.run("cy", &["board"]);
    assert!(human.status.success(), "human board: {}", said(&human));
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(
        text.contains("board ") && text.contains("m1-auth"),
        "{text}"
    );
}

#[test]
fn works_board_02_passes_through_status_file_layers_rows_and_questions_waiting() {
    let shop = shop();
    write(
        shop.repo(),
        "canon.yaml",
        &board_roadmap_settings(Some("spec/status.json")),
    );
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1",
                "title": "Milestone 1",
                "order": 1,
                "links": { "items": ["design#login"] }
            }
        ]),
    );

    let layers = json!([
        {"id": "core", "label": "Core Engine", "status": "green"},
        {"id": "web", "label": "Web UI", "status": "amber"}
    ]);
    let rows = json!([
        {"id": "row-1", "layer": "core", "title": "Session persistence", "owner": "ada"}
    ]);
    let questions_waiting = json!([
        {"id": "q-1", "to": "product", "question": "Ship v1 without SSO?"}
    ]);
    let status_doc = json!({
        "schemaVersion": 1,
        "updatedAt": "2026-12-29T12:00:00Z",
        "repository": {
            "layers": layers,
            "rows": rows,
            "questionsWaiting": questions_waiting
        }
    });
    write(
        shop.repo(),
        "spec/status.json",
        &serde_json::to_string_pretty(&status_doc).unwrap(),
    );

    let data = shop.ok("ada", &["board"]);
    assert_eq!(data["layers"], layers, "{data:#}");
    assert_eq!(data["rows"], rows, "{data:#}");
    assert_eq!(data["questionsWaiting"], questions_waiting, "{data:#}");
}

#[test]
fn works_board_04_rejects_invalid_fields_and_missing_repo_root() {
    let shop = shop();

    // Unknown --fields entry must fail with exit 2 and INPUT_INVALID.
    let bad_fields = shop.run("ada", &["board", "--fields", "nonexistentField", "--json"]);
    assert_eq!(
        bad_fields.status.code(),
        Some(2),
        "unknown --fields: {}",
        said(&bad_fields)
    );
    let err: Value = serde_json::from_slice(&bad_fields.stdout).unwrap();
    assert_eq!(err["ok"], false, "{err:#}");
    assert_eq!(err["error"]["code"], "INPUT_INVALID", "{err:#}");

    // Directory without a canon repository (no canon.yaml).
    let empty = tempfile::tempdir().unwrap();
    let missing_canon = hermetic::canon()
        .args(["board", "--repo"])
        .arg(empty.path())
        .arg("--json")
        .current_dir(empty.path())
        .output()
        .unwrap();
    assert_ne!(
        missing_canon.status.code(),
        Some(0),
        "empty dir should fail: {}",
        said(&missing_canon)
    );
    let err: Value = serde_json::from_slice(&missing_canon.stdout).unwrap();
    assert_eq!(err["ok"], false, "{err:#}");
    assert!(
        err["error"]["code"].as_str().is_some_and(|c| !c.is_empty()),
        "structured error code expected: {err:#}"
    );

    // Nonexistent --repo path.
    let nonexistent = empty.path().join("does-not-exist");
    let missing_path = hermetic::canon()
        .args(["board", "--repo"])
        .arg(&nonexistent)
        .arg("--json")
        .current_dir(empty.path())
        .output()
        .unwrap();
    assert_ne!(
        missing_path.status.code(),
        Some(0),
        "nonexistent path should fail: {}",
        said(&missing_path)
    );
    let err: Value = serde_json::from_slice(&missing_path.stdout).unwrap();
    assert_eq!(err["ok"], false, "{err:#}");
    assert!(
        err["error"]["code"].as_str().is_some_and(|c| !c.is_empty()),
        "structured error code expected: {err:#}"
    );
}

#[test]
fn works_board_05_succeeds_with_empty_milestones_and_omits_status_fields_when_absent() {
    let shop = shop();

    let answer = shop.answer("ada", &["board"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    let data = &answer["data"];
    assert_eq!(data["milestones"], json!([]), "{data:#}");
    assert!(
        data.get("layers").is_none(),
        "layers should be omitted: {data:#}"
    );
    assert!(
        data.get("rows").is_none(),
        "rows should be omitted: {data:#}"
    );
    assert!(
        data.get("questionsWaiting").is_none(),
        "questionsWaiting should be omitted: {data:#}"
    );

    // Valid --fields projection succeeds and narrows output cleanly.
    let projected = shop.answer("ada", &["board", "--fields", "health,summary"]);
    assert_eq!(projected["ok"], true, "{projected:#}");
    assert!(projected["data"].get("health").is_some(), "{projected:#}");
    assert!(projected["data"].get("summary").is_some(), "{projected:#}");
    assert!(projected["data"].get("works").is_none(), "{projected:#}");
}

#[test]
fn works_board_06_omits_private_work_details_increments_uncounted_private_and_marks_milestones_partial(
) {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &board_roadmap_settings(None));
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1-login",
                "title": "Login Milestone",
                "order": 1,
                "links": { "items": ["design#login"] }
            }
        ]),
    );

    // Writer opens a private work on design#login.
    let writer = served(&shop, true);
    let opened = shop.on_server(
        &writer,
        "lou",
        &[
            "works",
            "open",
            "design#login",
            "--private",
            "--title",
            "Confidential Launch",
        ],
    );
    assert_eq!(opened["ok"], true, "{opened:#}");
    let private_id = opened["data"]["id"].as_str().unwrap().to_string();

    // Read-only caller queries the board under restricted visibility.
    let reader = served(&shop, false);
    let board = shop.on_server(&reader, "cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let data = &board["data"];

    assert_eq!(data["uncountedPrivate"], 1, "{data:#}");
    assert_eq!(data["health"], "degraded", "{data:#}");

    // Protected work details must not leak anywhere in works or timeline.
    let works_json = data["works"].to_string().to_lowercase();
    let timeline_json = data["timeline"].to_string().to_lowercase();
    for secret in ["confidential launch", "design#login", "lou"] {
        assert!(
            !works_json.contains(secret),
            "`{secret}` leaked in works: {works_json}"
        );
        assert!(
            !timeline_json.contains(secret),
            "`{secret}` leaked in timeline: {timeline_json}"
        );
    }

    // Hidden private work must be absent from `works`, `summary.works*`, `blockers`, `unlinkedWorks`, and `timeline`.
    let works = data["works"].as_array().unwrap();
    assert!(
        works.iter().all(|w| w["id"] != private_id),
        "hidden private work must not appear in works: {works:#?}"
    );
    assert_eq!(data["summary"]["worksTotal"], 0, "{data:#}");
    assert_eq!(data["summary"]["worksOpen"], 0, "{data:#}");
    assert_eq!(data["summary"]["worksClosed"], 0, "{data:#}");
    assert!(
        !data["blockers"].to_string().contains(&private_id),
        "hidden private work leaked in blockers: {data:#}"
    );
    assert!(
        !data["unlinkedWorks"].to_string().contains(&private_id),
        "hidden private work leaked in unlinkedWorks: {data:#}"
    );

    // Affected milestone must be marked partial.
    let m1 = data["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "m1-login")
        .unwrap();
    assert_eq!(m1["partial"], true, "{m1:#}");
}

#[test]
fn works_board_07_records_unread_item_sources_and_returns_partial_results() {
    let shop = shop();

    // Open a work on the healthy source first so partial results are populated.
    let wid = shop.opened("ada", &["design#login", "--title", "Healthy work"]);

    // Add a malformed JSON item source afterwards so `canon board` must degrade honestly.
    let cfg = "\
storage: { mode: local }
items:
  sources:
    - {id: design, headings: \"docs/*.md\"}
    - {id: broken, json: \"docs/broken.json\", list: \"/items\", item: \"id\", title: \"title\"}
";
    write(shop.repo(), "canon.yaml", cfg);
    write(shop.repo(), "docs/broken.json", "{ not valid json");

    let answer = shop.answer("cy", &["board"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    let data = &answer["data"];

    // Healthy work is still returned.
    assert!(
        data["works"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["id"] == wid),
        "healthy work should still be present: {data:#}"
    );

    // Failing source is listed under `unread`.
    let unread = data["unread"].as_array().unwrap();
    assert!(
        unread
            .iter()
            .any(|u| u["name"] == "broken" && u["reason"].as_str().is_some_and(|r| !r.is_empty())),
        "expected failing source `broken` in unread: {unread:#?}"
    );
    assert_eq!(data["health"], "degraded", "{data:#}");
}

#[test]
fn works_board_01_settled_directive_and_unverified_link_flags() {
    let shop = shop();

    // Mark directive 2001 settled into `design#login`.
    let marked = shop.answer(
        "ada",
        &[
            "directives",
            "mark",
            "2001",
            "settled",
            "--into",
            "design#login",
        ],
    );
    assert_eq!(marked["ok"], true, "{marked:#}");

    // 1) A work declaring `--directive 2001` on `design#login` matches the settled directive cleanly.
    let linked_id = shop.opened(
        "ada",
        &[
            "design#login",
            "--directive",
            "2001",
            "--title",
            "Build settled login",
        ],
    );

    // 2) A work opened on `design#login` without declaring `directive:2001` gets `directiveBackrefMissing: true`.
    let sep_answer = format!("separately:{linked_id}");
    let missing_ref_id = shop.opened(
        "ada",
        &[
            "design#login",
            "--title",
            "Missing directive ref",
            "--answer",
            &sep_answer,
            "--reason",
            "parallel work without directive backref",
        ],
    );

    // 3) A work whose target item was later removed from docs gets `unverifiedLink: true`.
    let bad_link_id = shop.opened("ada", &["design#payment", "--title", "Removed item target"]);
    write(
        shop.repo(),
        "docs/design.md",
        "# Shop {#shop}\n\n## Login {#login}\n\n### Lockout {#lockout}\n",
    );

    let answer = shop.answer("cy", &["board", "--directives", "2001"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    let works = answer["data"]["works"].as_array().unwrap();

    let linked = works.iter().find(|w| w["id"] == linked_id).unwrap();
    assert_eq!(linked["directiveBackrefMissing"], false, "{linked:#}");
    assert_eq!(linked["unverifiedLink"], false, "{linked:#}");

    let missing_ref = works.iter().find(|w| w["id"] == missing_ref_id).unwrap();
    assert_eq!(
        missing_ref["directiveBackrefMissing"], true,
        "{missing_ref:#}"
    );

    let bad_link = works.iter().find(|w| w["id"] == bad_link_id).unwrap();
    assert_eq!(bad_link["unverifiedLink"], true, "{bad_link:#}");
}

#[test]
fn works_board_01_exposes_milestone_stage_lacks_done_at_and_top_level_stages() {
    let shop = shop();

    let w_done = shop.opened("ada", &["design#login", "--title", "Finish login"]);
    let closed = shop.answer(
        "ada",
        &[
            "works",
            "close",
            &w_done,
            "--delivered",
            "code=docs/design.md",
            "--what-changed",
            "Completed login flow milestone",
        ],
    );
    assert_eq!(closed["ok"], true, "{closed:#}");

    let roadmap = serde_json::json!({
        "schemaVersion": 2,
        "stages": [
            { "id": "s0", "title": "Foundation" },
            { "id": "s1", "title": "Core flow" }
        ],
        "milestones": [
            {
                "id": "m-done",
                "title": "Login shipped",
                "order": 1,
                "stage": "s0",
                "links": { "works": [w_done] }
            },
            {
                "id": "m-open",
                "title": "Payment pending",
                "order": 2,
                "stage": "s1",
                "lacks": "Missing refund webhook verification.",
                "links": { "items": ["design#payment"] }
            }
        ]
    });
    write(shop.repo(), "canon.yaml", &board_roadmap_settings(None));
    write(
        shop.repo(),
        "spec/roadmap.json",
        &serde_json::to_string_pretty(&roadmap).unwrap(),
    );

    let answer = shop.answer("cy", &["board"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    let data = &answer["data"];

    // Top-level stages pass-through.
    let stages = data["stages"].as_array().expect("top-level stages");
    assert_eq!(stages.len(), 2, "{data:#}");
    assert_eq!(stages[0]["id"], "s0");
    assert_eq!(stages[1]["title"], "Core flow");

    let milestones = data["milestones"].as_array().unwrap();
    let m_done = milestones.iter().find(|m| m["id"] == "m-done").unwrap();
    assert_eq!(m_done["state"], "done", "{m_done:#}");
    assert_eq!(m_done["stage"], "s0", "{m_done:#}");
    assert!(m_done.get("lacks").is_none(), "{m_done:#}");
    assert!(
        m_done["doneAt"].as_str().is_some_and(|s| s.contains('T')),
        "expected RFC 3339 doneAt on completed milestone: {m_done:#}"
    );

    let m_open = milestones.iter().find(|m| m["id"] == "m-open").unwrap();
    assert_eq!(m_open["stage"], "s1", "{m_open:#}");
    assert_eq!(
        m_open["lacks"], "Missing refund webhook verification.",
        "{m_open:#}"
    );
    assert!(
        m_open.get("doneAt").is_none(),
        "non-done milestone must omit doneAt: {m_open:#}"
    );
}

#[test]
fn works_board_10_unlinked_milestone_is_unknown_and_counted_in_summary() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &board_roadmap_settings(None));
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-unlinked",
                "title": "Unlinked Milestone",
                "order": 1,
                "links": {}
            },
            {
                "id": "m-planned",
                "title": "Planned Linked Milestone",
                "order": 2,
                "links": { "items": ["design#login"] }
            }
        ]),
    );

    let answer = shop.answer("cy", &["board"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    assert_eq!(answer["meta"]["output"], "BoardReport", "{answer:#}");
    let data = &answer["data"];
    assert_eq!(data["summary"]["milestonesTotal"], 2, "{data:#}");
    assert_eq!(data["summary"]["milestonesUnknown"], 1, "{data:#}");
    let milestones = data["milestones"].as_array().unwrap();
    let unlinked = milestones.iter().find(|m| m["id"] == "m-unlinked").unwrap();
    assert_eq!(unlinked["state"], "unknown", "{unlinked:#}");
    assert_eq!(unlinked["counted"]["what"], "nothing", "{unlinked:#}");
    let planned = milestones.iter().find(|m| m["id"] == "m-planned").unwrap();
    assert_eq!(planned["state"], "planned", "{planned:#}");
}

#[test]
fn works_board_11_portfolio_repos_aggregates_local_repos_errors_fields_and_since() {
    let shop_a = shop();
    write(shop_a.repo(), "canon.yaml", &board_roadmap_settings(None));
    write_roadmap(
        &shop_a,
        json!([
            {
                "id": "m-unlinked",
                "title": "Unlinked",
                "order": 1,
                "links": {}
            },
            {
                "id": "m-login",
                "title": "Login",
                "order": 2,
                "links": { "items": ["design#login"] }
            }
        ]),
    );
    let open_a = shop_a.ok(
        "ada",
        &["works", "open", "design#login", "--title", "Login work"],
    );
    assert!(open_a["id"].is_string(), "{open_a:#}");

    let shop_b = shop();
    write(shop_b.repo(), "canon.yaml", &board_roadmap_settings(None));
    let w_done = shop_b.ok(
        "ada",
        &["works", "open", "design#login", "--title", "Done work"],
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let closed = shop_b.answer(
        "ada",
        &[
            "works",
            "close",
            &w_done,
            "--delivered",
            "code=docs/design.md",
            "--what-changed",
            "Done",
        ],
    );
    assert_eq!(closed["ok"], true, "{closed:#}");
    write_roadmap(
        &shop_b,
        json!([
            {
                "id": "m-done",
                "title": "Done",
                "order": 1,
                "links": { "works": [w_done] }
            }
        ]),
    );

    let missing_dir = shop_a.repo().join("does-not-exist");
    let repos_arg = format!(
        "{},{},{}",
        shop_a.repo().display(),
        shop_b.repo().display(),
        missing_dir.display()
    );

    let answer = shop_a.answer("cy", &["board", "--repos", &repos_arg, "--since", "7d"]);
    assert_eq!(answer["ok"], true, "{answer:#}");
    assert_eq!(
        answer["meta"]["output"], "PortfolioBoardReport",
        "{answer:#}"
    );
    let data = &answer["data"];
    assert_eq!(data["since"], "7d", "{data:#}");
    assert_eq!(data["omittedRepos"], 0, "{data:#}");
    assert_eq!(data["repos"].as_array().map(Vec::len), Some(2), "{data:#}");
    assert_eq!(data["errors"].as_array().map(Vec::len), Some(1), "{data:#}");
    assert_eq!(data["summary"]["reposTotal"], 3, "{data:#}");
    assert_eq!(data["summary"]["worksOpen"], 1, "{data:#}");
    assert_eq!(data["summary"]["milestonesTotal"], 3, "{data:#}");
    assert_eq!(data["summary"]["milestonesDone"], 1, "{data:#}");
    assert_eq!(data["summary"]["milestonesUnknown"], 1, "{data:#}");

    let projected = shop_a.answer(
        "cy",
        &["board", "--repos", &repos_arg, "--fields", "summary,errors"],
    );
    assert_eq!(projected["ok"], true, "{projected:#}");
    assert_eq!(
        projected["meta"]["output"], "PortfolioBoardReport",
        "{projected:#}"
    );
    assert!(projected["data"].get("summary").is_some(), "{projected:#}");
    assert!(projected["data"].get("errors").is_some(), "{projected:#}");
    assert!(projected["data"].get("repos").is_none(), "{projected:#}");

    let human = shop_a.run("cy", &["board", "--repos", &repos_arg]);
    assert!(human.status.success(), "{}", said(&human));
    assert!(
        said(&human).contains("portfolio board"),
        "expected portfolio summary header: {}",
        said(&human)
    );

    let dup_arg = format!(
        "{},{}",
        shop_a.repo().display(),
        shop_a.repo().join(".").display()
    );
    let deduped = shop_a.answer("cy", &["board", "--repos", &dup_arg]);
    assert_eq!(deduped["ok"], true, "{deduped:#}");
    assert_eq!(deduped["data"]["summary"]["reposTotal"], 1, "{deduped:#}");
    assert_eq!(deduped["data"]["summary"]["worksOpen"], 1, "{deduped:#}");

    let blank_out = shop_a.run("cy", &["board", "--repos", " , ", "--json"]);
    assert!(!blank_out.status.success(), "{}", said(&blank_out));
    let blank: Value = serde_json::from_slice(&blank_out.stdout).expect("blank error JSON");
    assert_eq!(blank["ok"], false, "{blank:#}");
    assert_eq!(blank["error"]["code"], "INPUT_INVALID", "{blank:#}");
}
