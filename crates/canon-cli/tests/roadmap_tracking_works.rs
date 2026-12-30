//! Integration tests for `canon 0.76.0` roadmap tracking (`works`, `milestones`, `roadmap check`) through the real
//! binary. Tests are named `roadmap_tracking_NN_…` matching scenario IDs `roadmap.tracking.01`–`06`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::paths;
use serde_json::{json, Value};
use works_shop::{git, said, shop, write, Server, Shop, SETTINGS};

const ROADMAP: &str = "spec/roadmap.json";

fn write_roadmap(shop: &Shop, milestones: Value) {
    let document = json!({"schemaVersion": 2, "milestones": milestones});
    write(shop.repo(), ROADMAP, &document.to_string());
}

fn close_with(shop: &Shop, work: &str, extra: &[&str]) -> Value {
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");
    let mut args = vec![
        "works",
        "close",
        work,
        "--delivered",
        &code,
        "--what-changed",
        "Completed tracked roadmap work",
    ];
    args.extend_from_slice(extra);
    shop.ok("ada", &args)
}

fn server_open(server: &Server, repository: &str, who: &str, args: &[&str]) -> String {
    let answer = server.run(repository, who, &[&["works", "open"], args].concat());
    assert_eq!(answer["ok"], true, "{answer:#}");
    answer["data"]["id"].as_str().unwrap().to_string()
}

#[test]
fn roadmap_tracking_01_direct_milestone_binding_and_cross_repo_visibility() {
    let shop = shop();
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{SETTINGS}roadmap:\n  works: require\n"),
    );
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1-core",
                "title": "Core Launch",
                "order": 1,
                "links": {"directives": ["41"]}
            }
        ]),
    );

    // Without --milestone or --off-roadmap, roadmap.works: require refuses opening.
    shop.refused(
        "ada",
        &["works", "open", "design#login"],
        "WORK_MILESTONE_REQUIRED",
    );

    // Direct --milestone satisfies roadmap.works: require without --off-roadmap.
    let opened = shop.ok(
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--milestone",
            "m1-core",
            "--estimate-raw-min",
            "90",
        ],
    );
    let work_id = opened["id"].as_str().unwrap().to_string();
    assert_eq!(opened["estimateRawMin"], 90);

    // works get surfaces both milestones and estimateRawMin.
    let got = shop.ok("ada", &["works", "get", &work_id]);
    assert_eq!(got["estimateRawMin"], 90);
    assert_eq!(got["milestones"][0]["id"], "m1-core");

    // milestones get counts the directly bound work even though roadmap.json had only directives.
    let ms = shop.ok("ada", &["milestones", "get", "m1-core"]);
    assert_eq!(ms["milestone"]["state"], "in_progress");
    assert_eq!(
        ms["milestone"]["counted"],
        json!({"what": "works", "named": 1, "finished": 0})
    );
    assert_eq!(ms["milestone"]["progress"]["total"], 1);
    assert_eq!(ms["milestone"]["progress"]["inProgress"], 1);

    // canon board agrees with milestones get on directly bound works.
    let board_in_progress = shop.ok("ada", &["board"]);
    let bm = &board_in_progress["milestones"][0];
    assert_eq!(bm["id"], "m1-core");
    assert_eq!(bm["state"], "in_progress", "{bm:#}");
    assert_eq!(
        bm["counted"],
        json!({"what": "works", "named": 1, "finished": 0})
    );
    assert!(
        bm["workIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == work_id.as_str()),
        "{bm:#}"
    );

    // Closing the work completes the milestone in both milestones get and canon board.
    close_with(&shop, &work_id, &[]);
    let ms_done = shop.ok("ada", &["milestones", "get", "m1-core"]);
    assert_eq!(ms_done["milestone"]["state"], "done");
    assert_eq!(ms_done["milestone"]["progress"]["pct"], 100);
    let board_done = shop.ok("ada", &["board"]);
    let bm_done = &board_done["milestones"][0];
    assert_eq!(bm_done["state"], "done", "{bm_done:#}");
    assert_eq!(
        bm_done["counted"],
        json!({"what": "works", "named": 1, "finished": 1})
    );
    assert!(
        bm_done["doneAt"].is_string(),
        "expected doneAt on board: {bm_done:#}"
    );

    // Cross-repository visibility via --for-repository and direct cross-repo --milestone.
    let mut server = Server::of(["acme/app".to_string(), "acme/ops".to_string()]);
    server.private = true;
    server.read_only = Some("acme/ops");
    server.without_code = Some("acme/ops");
    write_roadmap(
        server.shop("acme/app"),
        json!([
            {
                "id": "m1-app",
                "title": "App Milestone",
                "order": 1,
                "links": {"directives": ["41"]}
            }
        ]),
    );
    let ops_for_app = server_open(
        &server,
        "acme/ops",
        "ada",
        &["design#login", "--for-repository", "acme/app"],
    );
    let ops_for_ms = server_open(
        &server,
        "acme/ops",
        "ada",
        &[
            "directive:41",
            "--for-repository",
            "none",
            "--milestone",
            "acme/app:m1-app",
        ],
    );
    // Private work in acme/ops targeting acme/app must not leak to a caller who cannot write acme/ops.
    let ops_private = server_open(
        &server,
        "acme/ops",
        "ada",
        &[
            "design#lockout",
            "--for-repository",
            "acme/app",
            "--private",
        ],
    );

    let app_list_bo = server.run("acme/app", "bo", &["works", "list"]);
    assert_eq!(app_list_bo["ok"], true, "{app_list_bo:#}");
    let listed_ids: Vec<&str> = app_list_bo["data"]["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert!(listed_ids.contains(&ops_for_app.as_str()), "{listed_ids:?}");
    assert!(listed_ids.contains(&ops_for_ms.as_str()), "{listed_ids:?}");
    assert!(
        !listed_ids.contains(&ops_private.as_str()),
        "hidden private cross-repo work must not appear on acme/app list: {listed_ids:?}"
    );

    // acme/app board also surfaces cross-repo works and counts direct cross-repo milestone bindings.
    let app_board = server.run("acme/app", "bo", &["board"]);
    assert_eq!(app_board["ok"], true, "{app_board:#}");
    let app_ms = &app_board["data"]["milestones"][0];
    assert_eq!(app_ms["id"], "m1-app");
    assert_eq!(app_ms["state"], "in_progress", "{app_ms:#}");
    assert_eq!(
        app_ms["counted"],
        json!({"what": "works", "named": 1, "finished": 0}),
        "{app_ms:#}"
    );
    let expected_qualified = format!("acme/ops:{ops_for_ms}");
    assert!(
        app_ms["workIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == expected_qualified.as_str()),
        "expected qualified cross-repo work id {expected_qualified} on board: {app_ms:#}"
    );
    let board_work_ids: Vec<&str> = app_board["data"]["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap())
        .collect();
    assert!(
        !board_work_ids.contains(&ops_private.as_str()),
        "hidden private cross-repo work must not leak to acme/app board: {board_work_ids:?}"
    );
}

#[test]
fn roadmap_tracking_02_invalid_or_unreadable_milestone_refused() {
    let shop = shop();
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1-core",
                "title": "Core",
                "order": 1,
                "links": {"items": ["design#login"]}
            }
        ]),
    );

    // Unknown local milestone refuses with MILESTONE_NOT_FOUND at /milestone and writes zero events.
    let err = shop.refused(
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--milestone",
            "does-not-exist",
        ],
        "MILESTONE_NOT_FOUND",
    );
    assert_eq!(err["field"], "/milestone");

    // Explicit milestone targeting an unreadable/uncovered repository also refuses with MILESTONE_NOT_FOUND.
    let err_remote = shop.refused(
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--milestone",
            "acme/unreadable:m1",
        ],
        "MILESTONE_NOT_FOUND",
    );
    assert_eq!(err_remote["field"], "/milestone");

    // Missing roadmap file when --milestone is explicitly passed refuses with MILESTONE_NOT_FOUND.
    let bare = shop_without_roadmap();
    let err_missing = bare.refused(
        "ada",
        &["works", "open", "design#login", "--milestone", "m1"],
        "MILESTONE_NOT_FOUND",
    );
    assert_eq!(err_missing["field"], "/milestone");

    // works describe on an undescribed work refuses unknown --milestone with MILESTONE_NOT_FOUND.
    let imported_id = "01jimp00000000000000000001";
    shop.record(
        imported_id,
        1,
        &json!({
            "event": "import",
            "title": "Imported work",
            "opened_at": "2026-12-25T09:00:00Z",
            "for_repositories": []
        }),
    );
    shop.refused(
        "ada",
        &[
            "works",
            "describe",
            imported_id,
            "directive:41",
            "--milestone",
            "does-not-exist",
        ],
        "MILESTONE_NOT_FOUND",
    );

    // Immutable estimate_raw_min: attempting to re-describe an already-opened work with a different estimate refuses.
    let work_id = shop.opened(
        "ada",
        &[
            "design#login",
            "--milestone",
            "m1-core",
            "--estimate-raw-min",
            "60",
        ],
    );
    shop.refused(
        "ada",
        &[
            "works",
            "describe",
            &work_id,
            "design#login",
            "--estimate-raw-min",
            "120",
        ],
        "WORK_STATE_CONFLICT",
    );
}

fn shop_without_roadmap() -> Shop {
    shop()
}

#[test]
fn roadmap_tracking_03_auto_unblock_ready_frontier_and_cross_repo_depends_on() {
    let shop = shop();
    let blocker = shop.opened("ada", &["design#login"]);
    let dependent = shop.opened("ada", &["design#payment"]);

    shop.ok("ada", &["works", "block", &blocker, "--on", &dependent]);

    // Ready frontier includes blocker (no standing stops) and excludes dependent (blocked by blocker).
    let ready_before = shop.ok("ada", &["works", "list", "--ready"]);
    let ready_ids_before: Vec<&str> = ready_before["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert!(
        ready_ids_before.contains(&blocker.as_str()),
        "{ready_ids_before:?}"
    );
    assert!(
        !ready_ids_before.contains(&dependent.as_str()),
        "{ready_ids_before:?}"
    );

    // Closing blocker atomically settles the standing block and reports dependent in newlyReadyWorks.
    let closed = close_with(&shop, &blocker, &[]);
    assert_eq!(closed["newlyReadyWorks"], json!([dependent]));

    // Both close and settle events were persisted for blocker.
    let blocker_events: Vec<String> = shop
        .records()
        .into_iter()
        .map(|(_, rec)| rec)
        .filter(|rec| rec["work_id"] == blocker)
        .map(|rec| rec["event"].as_str().unwrap().to_string())
        .collect();
    assert!(
        blocker_events.contains(&"close".to_string()),
        "{blocker_events:?}"
    );
    assert!(
        blocker_events.contains(&"settle".to_string()),
        "{blocker_events:?}"
    );

    // Dependent now appears on the ready frontier.
    let ready_after = shop.ok("ada", &["works", "list", "--ready"]);
    let ready_ids_after: Vec<&str> = ready_after["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert!(
        ready_ids_after.contains(&dependent.as_str()),
        "{ready_ids_after:?}"
    );

    // Cross-repo dependsOn in roadmap check: valid remote milestone passes, unknown fails, unreadable goes to notChecked.
    let mut server = Server::of(["acme/app".to_string(), "acme/ops".to_string()]);
    write_roadmap(
        server.shop("acme/ops"),
        json!([
            {
                "id": "m-infra",
                "title": "Infra Ready",
                "order": 1,
                "links": {"items": ["design#login"]}
            }
        ]),
    );
    write_roadmap(
        server.shop("acme/app"),
        json!([
            {
                "id": "m-app",
                "title": "App Launch",
                "order": 1,
                "dependsOn": ["acme/ops:m-infra"],
                "links": {"items": ["design#login"]}
            }
        ]),
    );
    let ok_check = server.run("acme/app", "ada", &["roadmap", "check"]);
    assert_eq!(ok_check["ok"], true, "{ok_check:#}");

    // Unknown milestone in readable covered repo fails with ROADMAP_UNKNOWN_DEPENDENCY.
    write_roadmap(
        server.shop("acme/app"),
        json!([
            {
                "id": "m-app",
                "title": "App Launch",
                "order": 1,
                "dependsOn": ["acme/ops:m-missing"],
                "links": {"items": ["design#login"]}
            }
        ]),
    );
    let bad_check = server.run("acme/app", "ada", &["roadmap", "check"]);
    assert_eq!(bad_check["ok"], false, "{bad_check:#}");
    let codes: Vec<&str> = bad_check["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["code"].as_str().unwrap())
        .collect();
    assert!(
        codes.contains(&"ROADMAP_UNKNOWN_DEPENDENCY"),
        "{bad_check:#}"
    );

    // Unreadable covered repo records notChecked without failing local check.
    server.closed = Some("acme/ops");
    let closed_check = server.run("acme/app", "ada", &["roadmap", "check"]);
    assert_eq!(closed_check["ok"], true, "{closed_check:#}");
    assert!(
        !closed_check["data"]["notChecked"]
            .as_array()
            .unwrap()
            .is_empty(),
        "{closed_check:#}"
    );
}

#[test]
fn roadmap_tracking_04_block_validation_cycle_detection_and_required_fields() {
    let shop = shop();
    let w1 = shop.opened("ada", &["design#login"]);
    let w2 = shop.opened("ada", &["design#payment"]);
    let w3 = shop.opened("ada", &["design#lockout"]);

    // Missing block target refuses with BLOCK_TARGET_NOT_FOUND at /on.
    let err_missing = shop.refused(
        "ada",
        &["works", "block", &w1, "--on", "01jmissing0000000000000000"],
        "BLOCK_TARGET_NOT_FOUND",
    );
    assert_eq!(err_missing["field"], "/on");

    // Self-block refuses with DEPENDENCY_CYCLE_CONFLICT.
    shop.refused(
        "ada",
        &["works", "block", &w1, "--on", &w1],
        "DEPENDENCY_CYCLE_CONFLICT",
    );

    // Transitive cycle w1 -> w2 -> w3 -> w1 refuses with DEPENDENCY_CYCLE_CONFLICT.
    shop.ok("ada", &["works", "block", &w1, "--on", &w2]);
    shop.ok("ada", &["works", "block", &w2, "--on", &w3]);
    let err_cycle = shop.refused(
        "ada",
        &["works", "block", &w3, "--on", &w1],
        "DEPENDENCY_CYCLE_CONFLICT",
    );
    assert!(
        err_cycle["message"].as_str().unwrap().contains("->"),
        "{err_cycle:#}"
    );

    // Roadmap required fields (require_owner & require_target) skip done/doneAt milestones.
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{SETTINGS}roadmap:\n  require_owner: true\n  require_target: true\n"),
    );
    git(shop.repo(), &["tag", "v0.1.0"]);
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-historical",
                "title": "Historical",
                "order": 1,
                "doneAt": "2026-10-01",
                "links": {"directives": ["10"]}
            },
            {
                "id": "m-shipped",
                "title": "Shipped Release",
                "order": 2,
                "links": {"release": {"tagPrefix": "v", "version": "0.1.0"}}
            },
            {
                "id": "m-open",
                "title": "Open Without Metadata",
                "order": 3,
                "links": {"items": ["design#login"]}
            }
        ]),
    );
    let out = shop.run("ada", &["roadmap", "check", "--json"]);
    assert!(!out.status.success(), "{}", said(&out));
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    let violations = parsed["data"]["violations"].as_array().unwrap();
    let codes_and_paths: Vec<(&str, &str)> = violations
        .iter()
        .map(|v| (v["code"].as_str().unwrap(), v["path"].as_str().unwrap()))
        .collect();
    assert!(
        codes_and_paths
            .iter()
            .any(|(c, p)| *c == "ROADMAP_OWNER_REQUIRED" && p.contains("/milestones/2/")),
        "{codes_and_paths:?}"
    );
    assert!(
        codes_and_paths
            .iter()
            .any(|(c, p)| *c == "ROADMAP_TARGET_REQUIRED" && p.contains("/milestones/2/")),
        "{codes_and_paths:?}"
    );
    // Neither historical (doneAt) nor shipped (Done) milestone is flagged.
    assert!(
        !codes_and_paths
            .iter()
            .any(|(_, p)| p.contains("/milestones/0/") || p.contains("/milestones/1/")),
        "{codes_and_paths:?}"
    );

    // Recording a target in the `milestone_event` ledger satisfies `require_target` even when
    // `spec/roadmap.json` itself has no `target` field (e.g. remote repositories).
    let parsed_ev: canon_model::MilestoneEvent = serde_json::from_value(json!({
        "schema": 1,
        "kind": "milestone_event",
        "at": "2026-12-30T01:00:00Z",
        "actor": {"agent_id": "ada"},
        "authority": "unapproved-policy",
        "event_id": ulid::Ulid::new().to_string(),
        "milestone_id": "m-open",
        "event": "target_set",
        "target": "2027-02-01",
        "reason": "ledger target satisfies require_target"
    }))
    .unwrap();
    canon_store::store::Store::new(shop.repo(), false)
        .persist(&parsed_ev)
        .unwrap();
    let out_after_ledger = shop.run("ada", &["roadmap", "check", "--json"]);
    assert!(
        !out_after_ledger.status.success(),
        "{}",
        said(&out_after_ledger)
    );
    let parsed_after: Value = serde_json::from_slice(&out_after_ledger.stdout).unwrap();
    let codes_after: Vec<(&str, &str)> = parsed_after["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (v["code"].as_str().unwrap(), v["path"].as_str().unwrap()))
        .collect();
    assert!(
        codes_after
            .iter()
            .any(|(c, p)| *c == "ROADMAP_OWNER_REQUIRED" && p.contains("/milestones/2/")),
        "{codes_after:?}"
    );
    assert!(
        !codes_after
            .iter()
            .any(|(c, _)| *c == "ROADMAP_TARGET_REQUIRED"),
        "ledger target should satisfy require_target: {codes_after:?}"
    );

    // Unified cycle check catches milestone dependsOn cycle.
    write(shop.repo(), "canon.yaml", SETTINGS);
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1",
                "title": "One",
                "order": 1,
                "dependsOn": ["m2"],
                "links": {"items": ["design#login"]}
            },
            {
                "id": "m2",
                "title": "Two",
                "order": 2,
                "dependsOn": ["m1"],
                "links": {"items": ["design#payment"]}
            }
        ]),
    );
    let cyc_out = shop.run("ada", &["roadmap", "check", "--json"]);
    assert!(!cyc_out.status.success(), "{}", said(&cyc_out));
    let cyc_json: Value = serde_json::from_slice(&cyc_out.stdout).unwrap();
    assert!(
        cyc_json["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "ROADMAP_DEPENDENCY_CYCLE"),
        "{cyc_json:#}"
    );

    // Unified cycle check also catches workflow step `requires` cycles (even though `defs.effective` drops invalid workflows).
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{SETTINGS}workflows:\n  root: workflows\n"),
    );
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-clean",
                "title": "Clean Milestone",
                "order": 1,
                "links": {"items": ["design#login"]}
            }
        ]),
    );
    write(
        shop.repo(),
        "workflows/cyclic/1.0.0.yaml",
        "schema: workflow/1\nid: cyclic\nversion: 1.0.0\ntitle: Cyclic\nsteps:\n  - id: step-a\n    title: Step A\n    requires: [step-b]\n    evidence: {required: false, kind: path}\n    next: [step-b]\n  - id: step-b\n    title: Step B\n    requires: [step-a]\n    evidence: {required: false, kind: path}\n    next: []\n",
    );
    let wf_cyc_out = shop.run("ada", &["roadmap", "check", "--json"]);
    assert!(!wf_cyc_out.status.success(), "{}", said(&wf_cyc_out));
    let wf_cyc_json: Value = serde_json::from_slice(&wf_cyc_out.stdout).unwrap();
    assert!(
        wf_cyc_json["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| {
                v["code"] == "ROADMAP_DEPENDENCY_CYCLE"
                    && v["path"]
                        .as_str()
                        .is_some_and(|p| p.contains("#/workflows/cyclic@1.0.0"))
            }),
        "{wf_cyc_json:#}"
    );
}

#[test]
fn roadmap_tracking_05_milestone_events_progress_and_server_tags() {
    let shop = shop();
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1",
                "title": "First Release",
                "order": 1,
                "links": {"release": {"tagPrefix": "v", "version": "1.0.0"}}
            }
        ]),
    );

    // First reschedule without prior target emits target_set and updates spec/roadmap.json.
    let first = shop.ok(
        "ada",
        &[
            "milestones",
            "reschedule",
            "m1",
            "--target",
            "2027-02-01",
            "--reason",
            "initial plan",
        ],
    );
    assert_eq!(first["event"], "target_set");
    assert_eq!(first["target"], "2027-02-01");
    assert_eq!(first["roadmapUpdated"], true);

    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(shop.repo().join(ROADMAP)).unwrap()).unwrap();
    assert_eq!(on_disk["milestones"][0]["target"], "2027-02-01");

    // Second reschedule emits target_slipped with from, to, reason, decision.
    let second = shop.ok(
        "ada",
        &[
            "milestones",
            "reschedule",
            "m1",
            "--target",
            "2027-02-15",
            "--reason",
            "upstream delayed",
            "--decision",
            "#42",
        ],
    );
    assert_eq!(second["event"], "target_slipped");
    assert_eq!(second["from"], "2027-02-01");
    assert_eq!(second["to"], "2027-02-15");
    assert_eq!(second["decision"], "#42");
    assert_eq!(second["roadmapUpdated"], true);

    // Moving the target earlier emits target_pulled_in instead of target_slipped.
    let pulled = shop.ok(
        "ada",
        &[
            "milestones",
            "reschedule",
            "m1",
            "--target",
            "2027-01-25",
            "--reason",
            "scope trimmed",
            "--decision",
            "#43",
        ],
    );
    assert_eq!(pulled["event"], "target_pulled_in");
    assert_eq!(pulled["from"], "2027-02-15");
    assert_eq!(pulled["to"], "2027-01-25");
    assert_eq!(pulled["decision"], "#43");
    assert_eq!(pulled["roadmapUpdated"], true);

    // Health declaration emits health_declared without rewriting spec/roadmap.json.
    let health = shop.ok(
        "ada",
        &[
            "milestones",
            "health",
            "m1",
            "--health",
            "at-risk",
            "--note",
            "review queue growing",
        ],
    );
    assert_eq!(health["event"], "health_declared");
    assert_eq!(health["health"], "at_risk");
    assert_eq!(health["roadmapUpdated"], false);

    // Invalid calendar date (passing regex domain) and non-matching date format are both refused with INPUT_INVALID.
    let bad_calendar_date = shop.refused(
        "ada",
        &[
            "milestones",
            "reschedule",
            "m1",
            "--target",
            "2027-02-30",
            "--reason",
            "oops",
        ],
        "INPUT_INVALID",
    );
    assert_eq!(bad_calendar_date["field"], "/target");
    let bad_format_out = shop.run(
        "ada",
        &[
            "milestones",
            "reschedule",
            "m1",
            "--target",
            "not-a-date",
            "--reason",
            "oops",
            "--json",
        ],
    );
    assert_eq!(
        bad_format_out.status.code(),
        Some(2),
        "{}",
        said(&bad_format_out)
    );
    let bad_format: Value = serde_json::from_slice(&bad_format_out.stdout).unwrap();
    assert_eq!(bad_format["error"]["code"], "INPUT_INVALID");
    assert_eq!(bad_format["error"]["field"], "/target");
    let unknown_ms = shop.refused(
        "ada",
        &[
            "milestones",
            "health",
            "unknown-ms",
            "--health",
            "on-track",
            "--note",
            "ok",
        ],
        "MILESTONE_NOT_FOUND",
    );
    assert_eq!(unknown_ms["field"], "/id");

    // Conservation-of-total progress on milestones list.
    let list = shop.ok("ada", &["milestones", "list"]);
    let prog = &list["milestones"][0]["progress"];
    let sum = prog["done"].as_u64().unwrap()
        + prog["inProgress"].as_u64().unwrap()
        + prog["open"].as_u64().unwrap()
        + prog["deferred"].as_u64().unwrap()
        + prog["dropped"].as_u64().unwrap()
        + prog["unverified"].as_u64().unwrap()
        + prog["unknown"].as_u64().unwrap();
    assert_eq!(sum, prog["total"].as_u64().unwrap(), "{prog:#}");

    // Server-mode release tag resolution via refs/canon/tags/<tag> when CANON_SERVED=1 and CANON_CODE_COMMIT is set.
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "add roadmap"]);
    let head = git(shop.repo(), &["rev-parse", "HEAD"]);
    git(
        shop.repo(),
        &["update-ref", "refs/canon/tags/v1.0.0", &head],
    );
    let served_out = shop
        .command("ada", &["milestones", "get", "m1", "--json"])
        .env(paths::SERVED_ENV, "1")
        .env(canon_store::code_commit::CODE_COMMIT_ENV, &head)
        .output()
        .unwrap();
    assert!(served_out.status.success(), "{}", said(&served_out));
    let served_json: Value = serde_json::from_slice(&served_out.stdout).unwrap();
    assert_eq!(served_json["data"]["milestone"]["state"], "done");
    assert_eq!(served_json["data"]["milestone"]["progress"]["pct"], 100);
}

#[test]
fn roadmap_tracking_06_close_telemetry_and_for_repositories_guard() {
    let shop = shop();
    let work_id = shop.opened("ada", &["design#login", "--estimate-raw-min", "120"]);
    close_with(
        &shop,
        &work_id,
        &[
            "--actual-active-min",
            "18",
            "--actual-subagent-min",
            "6",
            "--actual-wait-min",
            "12",
            "--machine-wait-min",
            "4",
            "--blocked-wait-min",
            "8",
            "--wait-split-status",
            "split",
            "--tokens-in",
            "45000",
            "--tokens-total",
            "62000",
            "--attribution-method",
            "direct",
            "--variance-reason",
            "under_estimated",
        ],
    );

    let close_ev = shop.event(&work_id, "close");
    assert_eq!(close_ev["actual_active_min"], 18);
    assert_eq!(close_ev["actual_subagent_min"], 6);
    assert_eq!(close_ev["actual_wait_min"], 12);
    assert_eq!(close_ev["machine_wait_min"], 4);
    assert_eq!(close_ev["blocked_wait_min"], 8);
    assert_eq!(close_ev["wait_split_status"], "split");
    assert_eq!(close_ev["tokens_in"], 45000);
    assert_eq!(close_ev["tokens_total"], 62000);
    assert_eq!(close_ev["attribution_method"], "direct");
    assert_eq!(close_ev["variance_reason"], "under_estimated");

    // Pre-seeded work whose for_repositories contains literal "none" refuses close with INPUT_INVALID.
    let bad_work = "01jbad00000000000000000001";
    shop.record(
        bad_work,
        1,
        &json!({
            "event": "open",
            "work_kind": "fix",
            "title": "Bad work",
            "targets": ["design#payment"],
            "deliverables": [{"row": "code", "performer": "ada"}],
            "for_repositories": ["none"]
        }),
    );
    shop.ok("ada", &["works", "claim", bad_work]);
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");
    shop.refused(
        "ada",
        &["works", "close", bad_work, "--delivered", &code],
        "INPUT_INVALID",
    );
}

#[test]
fn roadmap_tracking_07_works_align_and_board_off_roadmap_separation() {
    let shop = shop();
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1-core",
                "title": "Core",
                "order": 1,
                "links": {"items": ["design#login"]}
            },
            {
                "id": "m2-next",
                "title": "Next",
                "order": 2,
                "links": {"items": []}
            }
        ]),
    );

    // 1. Undescribed imported work held by ada can be aligned by another actor (bob) without hold/state conflict.
    let imported_id = "01jalign000000000000000001";
    shop.record(
        imported_id,
        1,
        &json!({
            "event": "import",
            "title": "Imported work held by ada",
            "opened_at": "2026-12-25T09:00:00Z",
            "for_repositories": []
        }),
    );
    shop.ok("ada", &["works", "claim", imported_id]);

    // Missing both --milestone and --off-roadmap refuses with INPUT_INVALID (ATIP constraint).
    let missing_out = shop.run("bob", &["works", "align", imported_id, "--json"]);
    let missing: Value = serde_json::from_slice(&missing_out.stdout).unwrap();
    assert_eq!(missing["ok"], false, "{missing:#}");
    assert_eq!(missing["error"]["code"], "INPUT_INVALID", "{missing:#}");
    // Passing both --milestone and --off-roadmap refuses with INPUT_CONFLICT (ATIP constraint).
    let conflict_out = shop.run(
        "bob",
        &[
            "works",
            "align",
            imported_id,
            "--milestone",
            "m2-next",
            "--off-roadmap",
            "maintenance",
            "--json",
        ],
    );
    let conflict: Value = serde_json::from_slice(&conflict_out.stdout).unwrap();
    assert_eq!(conflict["ok"], false, "{conflict:#}");
    assert_eq!(conflict["error"]["code"], "INPUT_INVALID", "{conflict:#}");
    // Unknown milestone refuses with MILESTONE_NOT_FOUND.
    shop.refused(
        "bob",
        &["works", "align", imported_id, "--milestone", "no-such"],
        "MILESTONE_NOT_FOUND",
    );

    // Bob aligns the work held by ada to m2-next.
    shop.ok(
        "bob",
        &["works", "align", imported_id, "--milestone", "m2-next"],
    );
    let got = shop.ok("ada", &["works", "get", imported_id]);
    assert_eq!(got["milestones"][0]["id"], "m2-next", "{got:#}");

    // Board milestones index reflects the aligned undescribed work immediately via work_milestone.
    let board_aligned = shop.ok("ada", &["board"]);
    let m2_aligned = board_aligned["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "m2-next")
        .unwrap();
    assert!(
        m2_aligned["workIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == imported_id),
        "m2-next must list aligned undescribed work in workIds: {m2_aligned:#}"
    );

    // 2. Re-aligning to --off-roadmap replaces prior direct binding and separates from unlinkedWorks on board.
    shop.ok(
        "bob",
        &[
            "works",
            "align",
            imported_id,
            "--off-roadmap",
            "CI maintenance outside release milestones",
        ],
    );
    let got_off = shop.ok("ada", &["works", "get", imported_id]);
    assert!(
        got_off["milestones"].is_null()
            || got_off["milestones"].as_array().is_some_and(Vec::is_empty),
        "{got_off:#}"
    );
    assert_eq!(
        got_off["offRoadmap"], "CI maintenance outside release milestones",
        "{got_off:#}"
    );

    // 3. Another already-described open work left unaligned stays in unlinkedWorks, while the off-roadmap work moves to offRoadmapWorks.
    let unaligned_id = shop.opened("ada", &["design#payment"]);
    let board = shop.ok("ada", &["board"]);
    assert_eq!(board["summary"]["unlinkedWorks"], 1, "{board:#}");
    assert_eq!(board["summary"]["offRoadmapWorks"], 1, "{board:#}");
    assert_eq!(board["unlinkedWorks"], json!([unaligned_id]), "{board:#}");
    assert_eq!(board["offRoadmapWorks"], json!([imported_id]), "{board:#}");
    let m2_after_off = board["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "m2-next")
        .unwrap();
    assert!(
        m2_after_off["workIds"]
            .as_array()
            .is_none_or(|ids| !ids.iter().any(|id| id == imported_id)),
        "m2-next must drop work after --off-roadmap: {m2_after_off:#}"
    );
    let imported_row = board["works"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == imported_id)
        .unwrap();
    assert_eq!(
        imported_row["offRoadmap"],
        "CI maintenance outside release milestones"
    );

    // 4. Already-described work held by ada can also be aligned by bob to m2-next.
    shop.ok(
        "bob",
        &["works", "align", &unaligned_id, "--milestone", "m2-next"],
    );
    let board_after = shop.ok("ada", &["board"]);
    assert_eq!(
        board_after["summary"]["unlinkedWorks"], 0,
        "{board_after:#}"
    );
    assert_eq!(
        board_after["summary"]["offRoadmapWorks"], 1,
        "{board_after:#}"
    );
    let m2_final = board_after["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "m2-next")
        .unwrap();
    assert!(
        m2_final["workIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == &unaligned_id),
        "m2-next must list newly aligned work in workIds: {m2_final:#}"
    );
}

#[test]
fn roadmap_tracking_08_cross_repo_for_repositories_links_and_require_milestone() {
    let mut server = Server::of(["acme/ops".to_string(), "acme/app".to_string()]);
    server.without_code = Some("acme/ops");
    let app = server.shop("acme/app");
    write(
        app.repo(),
        "canon.yaml",
        &format!("{SETTINGS}roadmap:\n  works: require\n"),
    );
    write_roadmap(
        app,
        json!([
            {
                "id": "m1-app",
                "title": "App release",
                "order": 1,
                "links": {
                    "items": [],
                    "chains": ["01jcross000000000000000001"]
                }
            }
        ]),
    );

    // 1. Imported work in acme/ops with for_repositories=["acme/app"] matched by acme/app roadmap links.chains.
    let chain_id = "01jcross000000000000000001";
    let ops = server.shop("acme/ops");
    let line = json!({
        "id": chain_id,
        "title": "Cross-repo chain linked by roadmap",
        "openedAt": "2026-12-25T09:00:00Z",
        "forRepositories": ["acme/app"],
        "lastNumber": 1
    });
    write(
        ops.repo(),
        ".home/cross-import.ndjson",
        &format!("{line}\n"),
    );
    let place = server.place("acme/ops", "importer");
    let imported = ops.on_server(
        &place,
        "importer",
        &["works-import", "--file", ".home/cross-import.ndjson"],
    );
    assert_eq!(imported["ok"], true, "{imported:#}");

    let app_board = server.run("acme/app", "bo", &["board"]);
    assert_eq!(app_board["ok"], true, "{app_board:#}");
    assert_eq!(
        app_board["data"]["summary"]["unlinkedWorks"], 0,
        "work in acme/ops listed in acme/app links.chains must be linked via for_repositories: {app_board:#}"
    );
    let chain_row = app_board["data"]["works"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == chain_id)
        .unwrap();
    assert_eq!(chain_row["milestones"][0]["id"], "m1-app", "{chain_row:#}");

    // 2. Opening a work in acme/ops with --for-repository acme/app (where acme/app has roadmap.works: require)
    // and an unprefixed item target (issues#1748) must enforce WORK_MILESTONE_REQUIRED unless --milestone or --off-roadmap is passed.
    let refused = server.run(
        "acme/ops",
        "ada",
        &[
            "works",
            "open",
            "issues#1748",
            "--for-repository",
            "acme/app",
        ],
    );
    assert_eq!(refused["ok"], false, "{refused:#}");
    assert_eq!(
        refused["error"]["code"], "WORK_MILESTONE_REQUIRED",
        "{refused:#}"
    );

    // Passing bare --milestone m1-app resolves against for_repositories=["acme/app"] and succeeds.
    let opened = server.run(
        "acme/ops",
        "ada",
        &[
            "works",
            "open",
            "issues#1748",
            "--for-repository",
            "acme/app",
            "--milestone",
            "m1-app",
        ],
    );
    assert_eq!(opened["ok"], true, "{opened:#}");
    let opened_id = opened["data"]["id"].as_str().unwrap();
    let got = server.run("acme/ops", "ada", &["works", "get", opened_id]);
    assert_eq!(got["data"]["milestones"][0]["id"], "m1-app", "{got:#}");

    // 3. Cross-repo works align on an undescribed work in acme/ops binds it into work_milestone so
    // acme/app's board.milestones and works list both surface it immediately.
    let align_id = "01jcross000000000000000002";
    let line2 = json!({
        "id": align_id,
        "title": "Cross-repo undescribed chain aligned via works align",
        "openedAt": "2026-12-25T09:05:00Z",
        "forRepositories": ["acme/app"],
        "lastNumber": 1
    });
    write(
        ops.repo(),
        ".home/cross-import-2.ndjson",
        &format!("{line2}\n"),
    );
    let imported2 = ops.on_server(
        &place,
        "importer",
        &["works-import", "--file", ".home/cross-import-2.ndjson"],
    );
    assert_eq!(imported2["ok"], true, "{imported2:#}");
    let aligned2 = server.run(
        "acme/ops",
        "ada",
        &["works", "align", align_id, "--milestone", "m1-app"],
    );
    assert_eq!(aligned2["ok"], true, "{aligned2:#}");
    let app_board2 = server.run("acme/app", "bo", &["board"]);
    assert_eq!(app_board2["ok"], true, "{app_board2:#}");
    let m1 = app_board2["data"]["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "m1-app")
        .unwrap();
    let expected_work_ref = format!("acme/ops:{align_id}");
    assert!(
        m1["workIds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == &expected_work_ref),
        "m1-app must list cross-repo aligned work in workIds: {m1:#}"
    );
    let app_list = server.run("acme/app", "bo", &["works", "list"]);
    assert_eq!(app_list["ok"], true, "{app_list:#}");
    assert!(
        app_list["data"]["works"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["id"] == align_id),
        "acme/app works list must include cross-repo aligned work: {app_list:#}"
    );
}
