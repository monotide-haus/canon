//! Integration tests for `canon 0.76.0` (`change: canon-0-76-roadmap-tracking`):
//! board CPM, empirical Bayes calibration, gate diff target checks, period delta/burnup/stale-asks/hot-sheet,
//! `canon graph audit`, kind registry, and honest degradation on unreadable/private sources.
//!
//! Tests named `roadmap_tracking_NN_…` prove scenarios `roadmap.tracking.06` through `roadmap.tracking.12`
//! (`.canon/specs/kind=feature/area=roadmap/tracking.feature`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use std::path::Path;

use canon_model::MilestoneEvent;
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use works_shop::{SETTINGS, Server, Shop, git, said, served, shop, write};

fn roadmap_settings(extra_roadmap_yaml: &str) -> String {
    format!(
        "{SETTINGS}roadmap:\n  path: spec/roadmap.json\n  require_present: true\n{extra_roadmap_yaml}"
    )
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

fn persist_milestone_event(repo: &Path, milestone_id: &str, at: &str, content: Value) {
    let mut ev = json!({
        "schema": 1,
        "kind": "milestone_event",
        "at": at,
        "actor": { "agent_id": "ada" },
        "authority": "unapproved-policy",
        "event_id": ulid::Ulid::new().to_string(),
        "milestone_id": milestone_id,
    });
    ev.as_object_mut()
        .unwrap()
        .extend(content.as_object().unwrap().clone());
    let parsed: MilestoneEvent = serde_json::from_value(ev).unwrap();
    canon_store::store::Store::new(repo, false)
        .persist(&parsed)
        .unwrap();
}

#[test]
fn roadmap_tracking_06_gate_diff_flags_unexplained_target_edit_and_board_flags_retroactive_target()
{
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));

    // Create and close a work so `m-done` finishes cleanly before a retroactive target is set.
    let done_work = shop.opened("ada", &["design#login", "--title", "Complete login"]);
    let closed_at = (Utc::now() - Duration::hours(6)).to_rfc3339();
    shop.record(
        &done_work,
        2,
        &json!({
            "at": closed_at,
            "event": "close",
            "results": [{ "row": "code", "file": "docs/design.md" }]
        }),
    );

    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-open",
                "title": "Upcoming Release",
                "order": 1,
                "target": "2027-01-15",
                "owner": "ada",
                "links": { "items": ["design#payment"] }
            },
            {
                "id": "m-done",
                "title": "Completed Login",
                "order": 2,
                "target": "2027-02-01",
                "owner": "ada",
                "links": { "works": [done_work] }
            }
        ]),
    );
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "base roadmap"]);
    let base = git(shop.repo(), &["rev-parse", "HEAD"]);

    // 1) Directly edit `m-open` target date WITHOUT writing a matching `milestone_event`.
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-open",
                "title": "Upcoming Release",
                "order": 1,
                "target": "2027-01-29",
                "owner": "ada",
                "links": { "items": ["design#payment"] }
            },
            {
                "id": "m-done",
                "title": "Completed Login",
                "order": 2,
                "target": "2027-02-01",
                "owner": "ada",
                "links": { "works": [done_work] }
            }
        ]),
    );
    git(shop.repo(), &["add", "spec/roadmap.json"]);
    git(shop.repo(), &["commit", "-qm", "direct target edit"]);

    let range = format!("{base}..HEAD");
    let fail_out = shop.run("cy", &["gate", "check", "--diff", &range, "--json"]);
    assert!(
        !fail_out.status.success(),
        "expected gate diff failure on unexplained target edit: {}",
        said(&fail_out)
    );
    let fail_json: Value = serde_json::from_slice(&fail_out.stdout).unwrap();
    let violations = fail_json["data"]["violations"].as_array().unwrap();
    assert!(
        violations.iter().any(|v| {
            v["reason"] == "MILESTONE_TARGET_UNEXPLAINED"
                && v["subject"] == "m-open"
                && v["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("MILESTONE_TARGET_UNEXPLAINED"))
        }),
        "expected MILESTONE_TARGET_UNEXPLAINED violation: {fail_json:#}"
    );

    // 2) Record a matching `target_slipped` event for `m-open`; gate diff must now pass.
    let now_str = Utc::now().to_rfc3339();
    persist_milestone_event(
        shop.repo(),
        "m-open",
        &now_str,
        json!({
            "event": "target_slipped",
            "from": "2027-01-15",
            "to": "2027-01-29",
            "reason": "dependency delayed"
        }),
    );

    // 3) Record a post-completion `target_set` event for `m-done` (after its close timestamp).
    let after_close = (Utc::now() - Duration::hours(1)).to_rfc3339();
    persist_milestone_event(
        shop.repo(),
        "m-done",
        &after_close,
        json!({
            "event": "target_set",
            "target": "2027-02-01",
            "reason": "backfilled target after completion"
        }),
    );

    let pass_out = shop.run("cy", &["gate", "check", "--diff", &range, "--json"]);
    assert!(
        pass_out.status.success(),
        "expected gate diff to pass with matching milestone_event: {}",
        said(&pass_out)
    );

    // 4) Board flags `m-done` as `retroactiveTarget: true` and never `onTime: true`,
    //    and reports `rescheduleCount: 1` on `m-open`.
    let board = shop.answer("cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let milestones = board["data"]["milestones"].as_array().unwrap();

    let m_done = milestones.iter().find(|m| m["id"] == "m-done").unwrap();
    assert_eq!(m_done["state"], "done", "{m_done:#}");
    assert_eq!(m_done["retroactiveTarget"], true, "{m_done:#}");
    assert_ne!(
        m_done.get("onTime"),
        Some(&json!(true)),
        "retroactive target must never report onTime: true: {m_done:#}"
    );
    assert!(
        m_done.get("onTime").is_none(),
        "retroactive target must omit onTime: {m_done:#}"
    );

    let m_open = milestones.iter().find(|m| m["id"] == "m-open").unwrap();
    assert_eq!(m_open["rescheduleCount"], 1, "{m_open:#}");
}

#[test]
fn roadmap_tracking_07_board_cpm_float_risk_root_blockers_and_works_calibrate_shrinkage() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));

    // Open a blocked work on `design#login` so `m1` has a concrete work blocker.
    let blocker_work = shop.opened("ada", &["design#login", "--title", "Login blocker"]);
    shop.ok(
        "ada",
        &["works", "wait", &blocker_work, "--on", "upstream review"],
    );

    let today = Utc::now().date_naive();
    let t_m1 = (today + Duration::days(5)).format("%Y-%m-%d").to_string();
    let t_m2 = (today + Duration::days(15)).format("%Y-%m-%d").to_string();
    let t_m3 = (today + Duration::days(8)).format("%Y-%m-%d").to_string();
    let t_m4 = (today + Duration::days(20)).format("%Y-%m-%d").to_string();

    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1",
                "title": "Foundation",
                "order": 1,
                "target": t_m1,
                "owner": "ada",
                "links": { "works": [blocker_work] }
            },
            {
                "id": "m2",
                "title": "Critical Branch",
                "order": 2,
                "target": t_m2,
                "owner": "ada",
                "dependsOn": ["m1"],
                "links": { "items": ["design#payment"] }
            },
            {
                "id": "m3",
                "title": "Slack Branch",
                "order": 3,
                "target": t_m3,
                "owner": "bo",
                "dependsOn": ["m1"],
                "links": { "items": ["design#lockout"] }
            },
            {
                "id": "m4",
                "title": "Launch",
                "order": 4,
                "target": t_m4,
                "owner": "ada",
                "dependsOn": ["m2", "m3"],
                "links": { "items": ["design#payment"] }
            }
        ]),
    );

    // Record 6 closed direct works with estimate_raw_min=100 and actual_active_min~45..55.
    for i in 0..6_u32 {
        let wid = format!("cal_direct_{i}");
        let active = if i % 2 == 0 { 45 } else { 55 };
        shop.record(
            &wid,
            1,
            &json!({
                "event": "open",
                "work_kind": "build",
                "title": format!("Calibrated build {i}"),
                "targets": ["design#login"],
                "estimate_raw_min": 100
            }),
        );
        shop.record(
            &wid,
            2,
            &json!({
                "event": "close",
                "results": [{ "row": "code", "file": "src/session.rs" }],
                "actual_active_min": active,
                "actual_wait_min": 10,
                "tokens_total": 15000,
                "attribution_method": "direct"
            }),
        );
    }

    let board = shop.answer("cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let milestones = board["data"]["milestones"].as_array().unwrap();
    let find_ms = |id: &str| milestones.iter().find(|m| m["id"] == id).unwrap();

    let m1 = find_ms("m1");
    let m2 = find_ms("m2");
    let m3 = find_ms("m3");
    let m4 = find_ms("m4");

    assert_eq!(m1["onCriticalPath"], true, "{m1:#}");
    assert_eq!(m1["totalFloatDays"], 0, "{m1:#}");
    assert_eq!(m2["onCriticalPath"], true, "{m2:#}");
    assert_eq!(m2["totalFloatDays"], 0, "{m2:#}");
    assert_eq!(m3["onCriticalPath"], false, "{m3:#}");
    assert_eq!(m3["totalFloatDays"], 7, "{m3:#}");
    assert_eq!(m3["freeFloatDays"], 7, "{m3:#}");
    assert_eq!(m4["onCriticalPath"], true, "{m4:#}");
    assert_eq!(m4["totalFloatDays"], 0, "{m4:#}");
    assert_eq!(m4["computedRisk"], "at_risk", "{m4:#}");
    assert!(
        m4["rootBlockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b == &json!(blocker_work)),
        "expected blocker work `{blocker_work}` propagated into m4.rootBlockers: {m4:#}"
    );

    // Run `canon works calibrate --json` and confirm smooth shrinkage from 0.10 toward ~0.50.
    let cal = shop.answer("cy", &["works", "calibrate"]);
    assert_eq!(cal["ok"], true, "{cal:#}");
    let classes = cal["data"]["classes"].as_array().unwrap();
    let build_cls = classes
        .iter()
        .find(|c| c["workKind"] == "build")
        .expect("build reference class");
    let sf = build_cls["scaleFactor"].as_f64().unwrap();
    assert!(
        sf > 0.10 && sf < 0.55,
        "expected Empirical Bayes scaleFactor shrunk between 0.10 and 0.55, got {sf}: {build_cls:#}"
    );
    assert_eq!(build_cls["status"], "calibrated", "{build_cls:#}");
    assert_eq!(build_cls["insufficientData"], false, "{build_cls:#}");
    assert_eq!(build_cls["directPairedCount"], 6, "{build_cls:#}");
}

#[test]
fn roadmap_tracking_08_works_calibrate_prior_tenth_prorata_isolation_and_no_cost_fields() {
    let shop = shop();

    // Closed direct work WITHOUT estimate_raw_min + prorated session rows WITH extreme ratio.
    shop.record(
        "w_direct_no_est",
        1,
        &json!({
            "event": "open",
            "work_kind": "fix",
            "title": "Direct without estimate",
            "targets": ["design#login"]
        }),
    );
    shop.record(
        "w_direct_no_est",
        2,
        &json!({
            "event": "close",
            "results": [{ "row": "code", "file": "src/session.rs" }],
            "actual_active_min": 20,
            "actual_wait_min": 5,
            "attribution_method": "direct"
        }),
    );

    for i in 0..4_u32 {
        let wid = format!("w_prorata_{i}");
        shop.record(
            &wid,
            1,
            &json!({
                "event": "open",
                "work_kind": "fix",
                "title": format!("Prorata row {i}"),
                "targets": ["design#login"],
                "estimate_raw_min": 10
            }),
        );
        shop.record(
            &wid,
            2,
            &json!({
                "event": "close",
                "results": [{ "row": "code", "file": "src/session.rs" }],
                "actual_active_min": 200,
                "actual_wait_min": 50,
                "attribution_method": "session_prorata"
            }),
        );
    }

    let cal = shop.answer("cy", &["works", "calibrate"]);
    assert_eq!(cal["ok"], true, "{cal:#}");
    let cls = cal["data"]["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["workKind"] == "fix")
        .unwrap();
    assert!(
        (cls["scaleFactor"].as_f64().unwrap() - 0.10).abs() < 1e-6,
        "{cls:#}"
    );
    assert_eq!(cls["status"], "default_tenth", "{cls:#}");
    assert_eq!(cls["insufficientData"], true, "{cls:#}");
    assert_eq!(cls["directPairedCount"], 0, "{cls:#}");
    assert_eq!(cls["prorataCount"], 4, "{cls:#}");

    // Also test `--actuals-tsv` with a `cost_usd` column that must be silently ignored.
    let tsv = "\
work_id\trepo\towner\twork_kind\tactive_min\twait_min\telapsed_min\ttokens_total\testimate_raw_min\tattribution_method\tcost_usd
w1\tacme/shop\tada\tbuild\t30\t10\t40\t12000\t100\tdirect\t2.50
w2\tacme/shop\tbo\tbuild\t300\t50\t350\t90000\t100\tsession_prorata\t15.00
";
    write(shop.repo(), ".home/actuals.tsv", tsv);
    let tsv_path = shop.repo().join(".home/actuals.tsv");
    let cal_tsv = shop.answer(
        "cy",
        &[
            "works",
            "calibrate",
            "--actuals-tsv",
            tsv_path.to_str().unwrap(),
        ],
    );
    assert_eq!(cal_tsv["ok"], true, "{cal_tsv:#}");
    let tsv_cls = &cal_tsv["data"]["classes"][0];
    assert_eq!(tsv_cls["status"], "low_confidence", "{tsv_cls:#}");
    assert_eq!(tsv_cls["insufficientData"], true, "{tsv_cls:#}");
    assert_eq!(tsv_cls["directPairedCount"], 1, "{tsv_cls:#}");
    assert_eq!(tsv_cls["prorataCount"], 1, "{tsv_cls:#}");

    let raw_json = cal_tsv.to_string().to_lowercase();
    for forbidden in ["cost_usd", "costusd", "dollar", "price"] {
        assert!(
            !raw_json.contains(forbidden),
            "calibration output must not emit monetary field `{forbidden}`: {raw_json}"
        );
    }
}

#[test]
fn roadmap_tracking_09_board_since_delta_burnup_stale_asks_hot_sheet_and_clean_graph_audit() {
    let shop = shop();
    write(
        shop.repo(),
        "canon.yaml",
        &roadmap_settings("  stale_ask_hours: 12\n"),
    );

    // 1) A work completed within the last 7 days.
    let done_id = shop.opened("ada", &["design#login", "--title", "Recent win"]);
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &done_id,
            "--delivered",
            "code=src/session.rs",
            "--what-changed",
            "Implemented session fix for login",
        ],
    );

    // 2) An open work with a stale unanswered ask (36 hours old) bound to `m1`.
    let stale_id = "w_stale_ask";
    let opened_old = (Utc::now() - Duration::hours(40)).to_rfc3339();
    let asked_old = (Utc::now() - Duration::hours(36)).to_rfc3339();
    shop.record(
        stale_id,
        1,
        &json!({
            "at": opened_old,
            "event": "open",
            "work_kind": "fix",
            "title": "Waiting on decision",
            "targets": ["design#payment"]
        }),
    );
    shop.record(
        stale_id,
        2,
        &json!({
            "at": asked_old,
            "event": "ask",
            "whom": "lead",
            "note": "Approve rollout window?"
        }),
    );

    write_roadmap(
        &shop,
        json!([
            {
                "id": "m1",
                "title": "Active Milestone",
                "order": 1,
                "owner": "ada",
                "target": "2027-02-15",
                "links": { "items": ["design#login", "design#payment"] }
            }
        ]),
    );

    // Record a milestone target slip inside the 7d window.
    let slip_at = (Utc::now() - Duration::hours(2)).to_rfc3339();
    persist_milestone_event(
        shop.repo(),
        "m1",
        &slip_at,
        json!({
            "event": "target_slipped",
            "from": "2027-02-01",
            "to": "2027-02-15",
            "reason": "extended QA window"
        }),
    );

    // Query `canon board --since 7d --json`.
    let board = shop.answer("cy", &["board", "--since", "7d"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let data = &board["data"];

    // Stale asks.
    let stale_asks = data["staleAsks"].as_array().unwrap();
    assert_eq!(stale_asks.len(), 1, "{stale_asks:#?}");
    assert_eq!(stale_asks[0]["workId"], stale_id);
    assert!(stale_asks[0]["ageHours"].as_u64().unwrap() >= 35);

    // Delta & burn-up.
    let delta = &data["delta"];
    assert!(
        delta["completedWorks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == &json!(done_id)),
        "expected {done_id} in delta.completedWorks: {delta:#}"
    );
    assert_eq!(
        delta["slippedMilestones"].as_array().unwrap().len(),
        1,
        "{delta:#}"
    );
    assert_eq!(delta["slippedMilestones"][0]["id"], "m1");
    assert!(
        delta["waitingOnOperator"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == &json!(stale_id)),
        "{delta:#}"
    );

    let burnup = &data["burnup"];
    assert_eq!(burnup["totalScope"], 2, "{burnup:#}");
    assert_eq!(burnup["completedInWindow"], 1, "{burnup:#}");
    assert_eq!(burnup["remaining"], 1, "{burnup:#}");

    // 3-line hot sheet.
    let hot = &data["hotSheet"];
    assert!(
        hot["completed"].as_str().is_some_and(|s| !s.is_empty()),
        "{hot:#}"
    );
    assert!(
        hot["atRiskOrBlocked"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "{hot:#}"
    );
    assert!(
        hot["needsDecision"].as_str().is_some_and(|s| !s.is_empty()),
        "{hot:#}"
    );

    // Clean `canon graph audit --json`.
    let audit = shop.answer("cy", &["graph", "audit"]);
    assert_eq!(audit["ok"], true, "{audit:#}");
    assert_eq!(audit["data"]["clean"], true, "{audit:#}");
}

#[test]
fn roadmap_tracking_10_graph_audit_flags_forward_gaps_backward_orphans_and_cycles() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));

    // 1) Open directive with no linked item or work (forward gap).
    shop.answer(
        "ada",
        &[
            "directives",
            "mark",
            "3001",
            "open",
            "--reason",
            "needs owner",
        ],
    );

    // 2) Open work outside any milestone without `--off-roadmap` (backward orphan).
    let orphan_id = shop.opened("ada", &["design#payment", "--title", "Orphan payment work"]);

    // 3) Milestone cycle (m-a -> m-b -> m-a) plus an empty milestone `m-empty` (forward gap).
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-a",
                "title": "Cycle A",
                "order": 1,
                "dependsOn": ["m-b"],
                "links": { "items": ["design#login"] }
            },
            {
                "id": "m-b",
                "title": "Cycle B",
                "order": 2,
                "dependsOn": ["m-a"],
                "links": { "items": ["design#lockout"] }
            },
            {
                "id": "m-empty",
                "title": "Empty Milestone",
                "order": 3,
                "links": {}
            }
        ]),
    );

    let audit = shop.answer("cy", &["graph", "audit"]);
    assert_eq!(audit["ok"], true, "{audit:#}");
    let data = &audit["data"];
    assert_eq!(data["clean"], false, "{data:#}");

    let gaps = data["forwardGaps"].as_array().unwrap();
    assert!(
        gaps.iter()
            .any(|g| g["kind"] == "directive" && g["id"] == "3001"),
        "expected unlinked directive 3001 in forwardGaps: {gaps:#?}"
    );
    assert!(
        gaps.iter()
            .any(|g| g["kind"] == "milestone" && g["id"] == "m-empty"),
        "expected empty milestone in forwardGaps: {gaps:#?}"
    );

    let orphans = data["backwardOrphans"].as_array().unwrap();
    assert!(
        orphans
            .iter()
            .any(|o| o["kind"] == "work" && o["id"] == orphan_id),
        "expected orphan work `{orphan_id}` in backwardOrphans: {orphans:#?}"
    );

    let cycles = data["cycles"].as_array().unwrap();
    assert!(
        cycles
            .iter()
            .any(|c| { c["domain"] == "milestone" && c["nodes"] == json!(["m-a", "m-b"]) }),
        "expected milestone cycle [m-a, m-b] in cycles: {cycles:#?}"
    );
}

#[test]
fn roadmap_tracking_11_closed_kind_registry_registers_milestone_event_and_preserves_owner() {
    let registry = canon_model::kind_registry::build_registry();
    let entry = registry
        .kinds
        .iter()
        .find(|k| k.id == "milestone_event")
        .expect("milestone_event must be registered in canon_model::kind_registry");
    assert_eq!(entry.name, "MilestoneEvent");
    assert!(
        !entry.owner.is_empty(),
        "milestone_event registry entry must preserve non-empty public owner field: {entry:#?}"
    );

    // Ensure the JSON wire representation still uses `owner`.
    let raw = serde_json::to_value(entry).unwrap();
    assert!(
        raw.get("owner")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty()),
        "serialized kind registry entry must preserve `owner`: {raw:#}"
    );
}

#[test]
fn roadmap_tracking_12_unreadable_cross_repo_and_hidden_private_work_degrade_honestly() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-local",
                "title": "Local Milestone",
                "order": 1,
                "dependsOn": ["acme/unreadable:m-remote"],
                "links": { "items": ["design#login"] }
            }
        ]),
    );

    // Writer opens a private work on `design#login`.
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
            "Top Secret Roadmap Item",
        ],
    );
    assert_eq!(opened["ok"], true, "{opened:#}");
    let private_id = opened["data"]["id"].as_str().unwrap().to_string();

    // Read-only caller queries `board` and `graph audit`.
    let reader = served(&shop, false);

    let board = shop.on_server(&reader, "cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    assert_eq!(board["data"]["uncountedPrivate"], 1, "{board:#}");
    assert!(
        !board["data"]
            .to_string()
            .to_lowercase()
            .contains("top secret roadmap item"),
        "private title leaked in board: {board:#}"
    );
    assert!(
        !board["data"]["works"].to_string().contains(&private_id),
        "private id leaked in board works: {board:#}"
    );

    let audit = shop.on_server(&reader, "cy", &["graph", "audit"]);
    assert_eq!(audit["ok"], true, "{audit:#}");
    let audit_data = &audit["data"];
    assert_eq!(
        audit_data["summary"]["uncountedPrivate"], 1,
        "{audit_data:#}"
    );
    assert!(
        audit_data["unknownSources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["name"] == "acme/unreadable:m-remote"),
        "expected unreadable cross-repo dependency in unknownSources: {audit_data:#}"
    );
    let audit_text = audit_data.to_string().to_lowercase();
    assert!(
        !audit_text.contains("top secret roadmap item"),
        "private title leaked in graph audit: {audit_data:#}"
    );
    assert!(
        !audit_text.contains(&private_id.to_lowercase()),
        "private id leaked in graph audit: {audit_data:#}"
    );
}

#[test]
fn works_blocked_counts_blocked_work_not_blocker() {
    let shop = shop();
    let blocker = shop.opened("ada", &["design#login", "--title", "Blocker work"]);
    let victim = shop.opened("bo", &["design#payment", "--title", "Blocked work"]);

    shop.ok("ada", &["works", "block", &blocker, "--on", &victim]);

    let board = shop.answer("cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let summary = &board["data"]["summary"];
    assert_eq!(summary["worksOpen"], 2, "{summary:#}");
    assert_eq!(
        summary["worksBlocked"], 1,
        "only the blocked work should be counted in worksBlocked, not the blocker: {summary:#}"
    );
}

#[test]
fn board_projects_latest_milestone_event_target_and_splits_pull_ins() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));
    // Roadmap keeps older targets on `m-slip`, `m-pull-legacy`, and `m-pull-native`, and no
    // target on `m-set` (simulating remote mode where `spec/roadmap.json` on main has not been
    // rewritten).
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-set",
                "title": "Unscheduled in git",
                "order": 1,
                "owner": "ada",
                "links": {"items": ["design#login"]}
            },
            {
                "id": "m-slip",
                "title": "Slipped in ledger",
                "order": 2,
                "owner": "ada",
                "target": "2027-02-01",
                "links": {"items": ["design#payment"]}
            },
            {
                "id": "m-pull-legacy",
                "title": "Pulled earlier in legacy ledger",
                "order": 3,
                "owner": "ada",
                "target": "2027-03-15",
                "links": {"items": ["design#search"]}
            },
            {
                "id": "m-pull-native",
                "title": "Pulled earlier with target_pulled_in",
                "order": 4,
                "owner": "ada",
                "target": "2027-04-10",
                "links": {"items": ["design#checkout"]}
            }
        ]),
    );

    let now = Utc::now();
    let t1 = (now - Duration::hours(4)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let t2 = (now - Duration::hours(3)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let t3 = (now - Duration::hours(2)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let t4 = (now - Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

    // 1) target_set without editing spec/roadmap.json -> board shows 2020-01-01 (and marks late).
    persist_milestone_event(
        shop.repo(),
        "m-set",
        &t1,
        json!({
            "event": "target_set",
            "target": "2020-01-01",
            "reason": "confirmed target in remote ledger"
        }),
    );
    // 2) true slip (to > from) -> overrides 2027-02-01 with 2027-02-20, counts in rescheduleCount & slippedMilestones.
    persist_milestone_event(
        shop.repo(),
        "m-slip",
        &t2,
        json!({
            "event": "target_slipped",
            "from": "2027-02-01",
            "to": "2027-02-20",
            "reason": "dependency moved"
        }),
    );
    // 3) legacy target_slipped recorded with to < from (pull-in) -> overrides 2027-03-15 with 2027-02-10,
    //    does NOT count in rescheduleCount or slippedMilestones, appears in pulledInMilestones.
    persist_milestone_event(
        shop.repo(),
        "m-pull-legacy",
        &t3,
        json!({
            "event": "target_slipped",
            "from": "2027-03-15",
            "to": "2027-02-10",
            "reason": "pulled forward (legacy)"
        }),
    );
    // 4) native target_pulled_in -> overrides 2027-04-10 with 2027-03-01,
    //    does NOT count in rescheduleCount or slippedMilestones, appears in pulledInMilestones.
    persist_milestone_event(
        shop.repo(),
        "m-pull-native",
        &t4,
        json!({
            "event": "target_pulled_in",
            "from": "2027-04-10",
            "to": "2027-03-01",
            "reason": "pulled forward (native)"
        }),
    );

    let board = shop.answer("cy", &["board", "--since", "7d"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let data = &board["data"];
    let milestones = data["milestones"].as_array().unwrap();
    let find = |id: &str| milestones.iter().find(|m| m["id"] == id).unwrap();

    let m_set = find("m-set");
    assert_eq!(m_set["target"], "2020-01-01", "{m_set:#}");
    assert_eq!(m_set["late"], true, "{m_set:#}");
    assert_eq!(m_set["rescheduleCount"], 0, "{m_set:#}");

    let m_slip = find("m-slip");
    assert_eq!(m_slip["target"], "2027-02-20", "{m_slip:#}");
    assert_eq!(m_slip["rescheduleCount"], 1, "{m_slip:#}");

    let m_pull_legacy = find("m-pull-legacy");
    assert_eq!(m_pull_legacy["target"], "2027-02-10", "{m_pull_legacy:#}");
    assert_eq!(m_pull_legacy["rescheduleCount"], 0, "{m_pull_legacy:#}");

    let m_pull_native = find("m-pull-native");
    assert_eq!(m_pull_native["target"], "2027-03-01", "{m_pull_native:#}");
    assert_eq!(m_pull_native["rescheduleCount"], 0, "{m_pull_native:#}");

    assert_eq!(data["summary"]["milestonesLate"], 1, "{data:#}");

    let delta = &data["delta"];
    let slipped = delta["slippedMilestones"].as_array().unwrap();
    assert_eq!(slipped.len(), 1, "{delta:#}");
    assert_eq!(slipped[0]["id"], "m-slip", "{delta:#}");

    let pulled = delta["pulledInMilestones"].as_array().unwrap();
    assert_eq!(pulled.len(), 2, "{delta:#}");
    assert_eq!(pulled[0]["id"], "m-pull-legacy", "{delta:#}");
    assert_eq!(pulled[0]["from"], "2027-03-15", "{delta:#}");
    assert_eq!(pulled[0]["to"], "2027-02-10", "{delta:#}");
    assert_eq!(pulled[1]["id"], "m-pull-native", "{delta:#}");
    assert_eq!(pulled[1]["from"], "2027-04-10", "{delta:#}");
    assert_eq!(pulled[1]["to"], "2027-03-01", "{delta:#}");
}

#[test]
fn board_work_projects_closed_by_receiver_and_results() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));
    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-ship",
                "title": "Ship",
                "order": 1,
                "target": "2027-02-01",
                "owner": "ada",
                "links": { "items": ["design#login", "design#payment"] }
            }
        ]),
    );
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "roadmap"]);

    // 1) Open work with no hand-over and no results -> omits receiver, closedBy, results.
    let open_id = shop.opened("ada", &["design#login", "--title", "Open login"]);

    // 2) Handed-over and closed work (closed by another actor `bo` with code + doc results).
    let closed_id = shop.opened("ada", &["design#payment", "--title", "Close payment"]);
    let now = Utc::now();
    let hand_at = (now - Duration::hours(2)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let close_at = (now - Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    shop.record(
        &closed_id,
        2,
        &json!({
            "at": hand_at,
            "actor": { "agent_id": "ada" },
            "event": "hand_over",
            "to": "bo",
            "brief": "finish payment"
        }),
    );
    shop.record(
        &closed_id,
        3,
        &json!({
            "at": close_at,
            "actor": { "agent_id": "bo" },
            "event": "close",
            "results": [
                { "row": "code", "reference": "acme/app#42" },
                { "row": "text", "file": "docs/payment.md" }
            ]
        }),
    );

    // 3) Imported already-closed work -> has receiver and results, but omits closedBy (importer != closer).
    let imported_id = "imp-1";
    shop.record(
        imported_id,
        1,
        &json!({
            "at": hand_at,
            "actor": { "agent_id": "importer" },
            "event": "import",
            "title": "Imported closed work",
            "opened_at": hand_at,
            "for_repositories": [],
            "receiver": "cy",
            "ended": {
                "at": close_at,
                "how": "closed",
                "results": ["acme/app#7"]
            }
        }),
    );

    let board = shop.answer("cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let works = board["data"]["works"].as_array().unwrap();
    let find = |id: &str| works.iter().find(|w| w["id"] == id).unwrap();

    let w_open = find(&open_id);
    assert!(w_open.get("receiver").is_none(), "{w_open:#}");
    assert!(w_open.get("closedBy").is_none(), "{w_open:#}");
    assert!(w_open.get("results").is_none(), "{w_open:#}");

    let w_closed = find(&closed_id);
    assert_eq!(w_closed["askedBy"], "ada", "{w_closed:#}");
    assert_eq!(w_closed["receiver"], "bo", "{w_closed:#}");
    assert_eq!(w_closed["closedBy"], "bo", "{w_closed:#}");
    assert_eq!(
        w_closed["results"],
        json!(["code: reference acme/app#42", "text: file docs/payment.md"]),
        "{w_closed:#}"
    );

    let w_imp = find(imported_id);
    assert_eq!(w_imp["receiver"], "cy", "{w_imp:#}");
    assert!(
        w_imp.get("closedBy").is_none(),
        "imported-closed work must omit closedBy: {w_imp:#}"
    );
    assert_eq!(w_imp["results"], json!(["acme/app#7"]), "{w_imp:#}");
}

#[test]
fn board_embeds_calibration_milestone_on_time_rollups_unestimated_open_and_item_done_at() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", &roadmap_settings(""));

    let now = Utc::now();
    let closed_at = (now - Duration::hours(2)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let future_target = (now + Duration::days(30)).format("%Y-%m-%d").to_string();

    // 1) Item-counted milestone (`m-item-done`) completed via a closed work targeting `design#login`.
    let w_login = shop.opened(
        "ada",
        &[
            "design#login",
            "--title",
            "Deliver login item",
            "--estimate-raw-min",
            "100",
        ],
    );
    shop.record(
        &w_login,
        2,
        &json!({
            "at": closed_at,
            "event": "close",
            "results": [{ "row": "code", "file": "src/session.rs" }],
            "actual_active_min": 20,
            "actual_wait_min": 5,
            "tokens_total": 12000,
            "attribution_method": "direct"
        }),
    );

    // 2) Second paired direct work so calibration transitions out of `default_tenth` into `low_confidence`.
    let because = format!("after:{w_login}");
    let w_second = shop.opened(
        "ada",
        &[
            "design#login",
            "--title",
            "Refine login item",
            "--estimate-raw-min",
            "100",
            "--because",
            &because,
        ],
    );
    shop.record(
        &w_second,
        2,
        &json!({
            "at": closed_at,
            "event": "close",
            "results": [{ "row": "code", "file": "src/session.rs" }],
            "actual_active_min": 30,
            "actual_wait_min": 10,
            "tokens_total": 18000,
            "attribution_method": "direct"
        }),
    );

    // 3) Unestimated open work: must increment `alerts.unestimatedOpen` without degrading board health.
    let _w_open_unest = shop.opened("ada", &["design#payment", "--title", "Open payment work"]);

    // 4) Work-counted milestone with retroactive target (excluded from judged on-time denominator).
    let w_retro = shop.opened("ada", &["design#lockout", "--title", "Retro work"]);
    shop.record(
        &w_retro,
        2,
        &json!({
            "at": closed_at,
            "event": "close",
            "results": [{ "row": "code", "file": "src/session.rs" }]
        }),
    );

    write_roadmap(
        &shop,
        json!([
            {
                "id": "m-item-done",
                "title": "Item-counted milestone",
                "order": 1,
                "target": future_target,
                "owner": "ada",
                "links": { "items": ["design#login"] }
            },
            {
                "id": "m-missing-target",
                "title": "Open without target",
                "order": 2,
                "owner": "ada",
                "links": { "items": ["design#payment"] }
            },
            {
                "id": "m-retro",
                "title": "Retroactive target milestone",
                "order": 3,
                "target": future_target,
                "owner": "ada",
                "links": { "works": [w_retro] }
            }
        ]),
    );
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "roadmap"]);

    let after_close = (now - Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    persist_milestone_event(
        shop.repo(),
        "m-retro",
        &after_close,
        json!({
            "event": "target_set",
            "target": future_target,
            "reason": "backfilled after completion"
        }),
    );

    let board = shop.answer("cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    let data = &board["data"];

    // Health stays `ok`: unestimated open work is informational only and never counted in `alerts.total`.
    assert_eq!(data["health"], "ok", "{data:#}");
    let summary = &data["summary"];
    assert_eq!(summary["alerts"]["total"], 0, "{summary:#}");
    assert_eq!(summary["alerts"]["unestimatedOpen"], 1, "{summary:#}");

    // Item-counted milestone has `doneAt` and `onTime: true`.
    let milestones = data["milestones"].as_array().unwrap();
    let m_item = milestones
        .iter()
        .find(|m| m["id"] == "m-item-done")
        .unwrap();
    assert_eq!(m_item["state"], "done", "{m_item:#}");
    assert!(
        m_item["doneAt"].is_string(),
        "expected item-counted doneAt: {m_item:#}"
    );
    assert_eq!(m_item["onTime"], true, "{m_item:#}");

    // Milestone on-time rollup counts only judged non-retroactive milestones.
    assert_eq!(summary["milestonesOnTime"], 1, "{summary:#}");
    assert_eq!(summary["milestonesOnTimeJudged"], 1, "{summary:#}");
    assert_eq!(summary["milestonesMissingTarget"], 1, "{summary:#}");
    assert_eq!(summary["milestonesRetroactiveTarget"], 1, "{summary:#}");

    // Calibration is embedded directly in `canon board` output.
    let cal = &data["calibration"];
    assert_eq!(cal["summary"]["directPairedRows"], 2, "{cal:#}");
    let build_class = cal["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["directPairedCount"] == 2)
        .unwrap();
    assert_eq!(build_class["status"], "low_confidence", "{build_class:#}");
    assert!(
        build_class["scaleFactor"].as_f64().unwrap() > 0.1,
        "expected shrinkage scaleFactor > prior 0.1: {build_class:#}"
    );
}

#[test]
fn works_calibrate_and_board_include_cross_repo_for_works_under_target_repo() {
    let mut server = Server::of(["acme/app".to_string(), "acme/ops".to_string()]);
    server.without_code = Some("acme/ops");
    write_roadmap(
        server.shop("acme/app"),
        json!([
            {
                "id": "m1-app",
                "title": "App Launch",
                "order": 1,
                "links": { "items": ["design#login"] }
            }
        ]),
    );

    // Open and close a paired direct work in `acme/ops` targeting `--for-repository acme/app`.
    let opened = server.run(
        "acme/ops",
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--for-repository",
            "acme/app",
            "--title",
            "Cross-repo calibration work",
            "--estimate-raw-min",
            "100",
        ],
    );
    assert_eq!(opened["ok"], true, "{opened:#}");
    let wid = opened["data"]["id"].as_str().unwrap().to_string();
    server.shop("acme/ops").record(
        &wid,
        2,
        &json!({
            "event": "close",
            "results": [{ "row": "code", "file": "src/session.rs" }],
            "actual_active_min": 40,
            "actual_wait_min": 5,
            "tokens_total": 20000,
            "attribution_method": "direct"
        }),
    );

    // Both `works calibrate` and `board` on `acme/app` attribute the cross-repo closed work to `acme/app`.
    let cal = server.run("acme/app", "cy", &["works", "calibrate"]);
    assert_eq!(cal["ok"], true, "{cal:#}");
    assert_eq!(cal["data"]["summary"]["directPairedRows"], 1, "{cal:#}");
    let classes = cal["data"]["classes"].as_array().unwrap();
    assert!(
        classes
            .iter()
            .any(|c| c["repository"] == "acme/app" && c["directPairedCount"] == 1),
        "expected cross-repo work normalized under acme/app: {cal:#}"
    );

    let board = server.run("acme/app", "cy", &["board"]);
    assert_eq!(board["ok"], true, "{board:#}");
    assert_eq!(
        board["data"]["calibration"]["summary"]["directPairedRows"], 1,
        "{board:#}"
    );
}
