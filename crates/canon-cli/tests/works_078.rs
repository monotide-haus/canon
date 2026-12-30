//! Integration tests for canon 0.78.0 Track B (`WorkStop` `WaitKind`, `--due` auto-settle,
//! `canon works settle-released`, `board` wait rollups) and Track C (`WorkClosing` narrative
//! closing reports, GAP-1..5, `canon works verify`, `canon works report`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use serde_json::{json, Value};
use works_shop::*;

#[test]
fn track_b_01_all_seven_wait_kinds_and_board_rollup() {
    let shop = shop();
    let other = shop.opened("bo", &["design#payment"]);
    let work = shop.opened("ada", &["design#login"]);

    // 1. work
    let w_work = shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "work",
            "--on",
            &other,
        ],
    );
    assert_eq!(w_work["event"].is_string(), true);

    // 2. release
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "release",
            "--on",
            "shop 1.2.0",
            "--ref",
            "acme/shop@1.2.0",
        ],
    );

    // 3. person
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "person",
            "--on",
            "security signoff",
        ],
    );

    // 4. window
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "window",
            "--on",
            "freeze",
            "--until",
            "2030-01-15T00:00:00Z",
            "--note",
            "year-end freeze",
        ],
    );

    // 5. deploy-window
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "deploy-window",
            "--on",
            "next train",
            "--until",
            "2030-02-01T00:00:00Z",
        ],
    );

    // 6. other (explicit requires --note)
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "other",
            "--on",
            "external vendor",
            "--note",
            "waiting on vendor DNS",
        ],
    );

    // 7. due (past timestamp -> appears in board overdueDue)
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "due",
            "--until",
            "2020-01-01T00:00:00Z",
        ],
    );

    let got = shop.ok("ada", &["works", "get", &work]);
    let waits = got["waits"].as_array().unwrap();
    assert_eq!(waits.len(), 7, "{got:#}");

    let board = shop.ok("ada", &["board"]);
    let by_kind = &board["summary"]["waitsByKind"];
    for kind in [
        "work",
        "release",
        "person",
        "window",
        "deployWindow",
        "due",
        "other",
    ] {
        assert_eq!(
            by_kind[kind],
            json!(1),
            "board summary.waitsByKind.{kind}: {board:#}"
        );
    }
    assert_eq!(board["summary"]["overdueDue"], json!(1), "{board:#}");
    let work_row = board["works"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == json!(work))
        .expect("work row on board");
    let overdue = work_row["overdue"].as_array().unwrap();
    assert_eq!(overdue.len(), 1, "{work_row:#}");
    assert_eq!(overdue[0]["waitKind"], json!("due"), "{work_row:#}");
}

#[test]
fn track_b_02_release_wait_settle_released_semver_and_idempotency() {
    let shop = shop();
    let w1 = shop.opened("ada", &["design#login"]);
    let w2 = shop.opened("bo", &["design#payment"]);
    let w3 = shop.opened("cy", &["design#lockout"]);

    // w1 waits on prerelease 1.2.0-rc.1 (should settle on 1.2.0)
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &w1,
            "--wait-kind",
            "release",
            "--on",
            "rc",
            "--ref",
            "acme/shop@1.2.0-rc.1",
        ],
    );
    // w2 waits on exact 1.2.0 (should settle on 1.2.0)
    shop.ok(
        "bo",
        &[
            "works",
            "wait",
            &w2,
            "--wait-kind",
            "release",
            "--on",
            "1.2.0",
            "--ref",
            "acme/shop@1.2.0",
        ],
    );
    // w3 waits on 1.3.0 (should NOT settle on 1.2.0)
    shop.ok(
        "cy",
        &[
            "works",
            "wait",
            &w3,
            "--wait-kind",
            "release",
            "--on",
            "1.3.0",
            "--ref",
            "acme/shop@1.3.0",
        ],
    );

    let first = shop.ok(
        "ada",
        &[
            "works",
            "settle-released",
            "--release-repo",
            "acme/shop",
            "--release-version",
            "1.2.0",
        ],
    );
    assert_eq!(first["settled"].as_array().unwrap().len(), 2, "{first:#}");
    let unblocked: Vec<&str> = first["unblocked"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|u| u["workId"].as_str())
        .collect();
    assert!(unblocked.contains(&w1.as_str()), "{first:#}");
    assert!(unblocked.contains(&w2.as_str()), "{first:#}");
    assert!(!unblocked.contains(&w3.as_str()), "{first:#}");

    // w3 still has its open wait.
    let w3_get = shop.ok("cy", &["works", "get", &w3]);
    let w3_open: Vec<&Value> = w3_get["waits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w.get("settled").is_none())
        .collect();
    assert_eq!(w3_open.len(), 1, "{w3_get:#}");

    // Second identical call is a no-op with data.unchanged: true.
    let second = shop.ok(
        "ada",
        &[
            "works",
            "settle-released",
            "--release-repo",
            "acme/shop",
            "--release-version",
            "1.2.0",
        ],
    );
    assert_eq!(second["unchanged"], json!(true), "{second:#}");
    assert_eq!(second["settled"], json!([]), "{second:#}");
}

#[test]
fn track_b_03_due_wait_auto_settles_on_new_due_and_prerequisite_wait() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);

    // Initial due wait
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "due",
            "--until",
            "2030-01-10T00:00:00Z",
        ],
    );
    assert_eq!(
        shop.ok("ada", &["works", "get", &work])["waits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Replacing due wait auto-settles previous due wait (still 1 open wait; make it overdue to test prerequisite auto-settle)
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "due",
            "--until",
            "2020-02-10T00:00:00Z",
        ],
    );
    let after_replace = shop.ok("ada", &["works", "get", &work]);
    let open_after_replace: Vec<&Value> = after_replace["waits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w.get("settled").is_none())
        .collect();
    assert_eq!(open_after_replace.len(), 1, "{after_replace:#}");
    assert_eq!(
        open_after_replace[0]["until"],
        json!("2020-02-10T00:00:00Z")
    );

    // Adding a prerequisite wait (person) auto-settles the overdue due wait (still 1 open wait: person)
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &work,
            "--wait-kind",
            "person",
            "--on",
            "owner review",
        ],
    );
    let after_prereq = shop.ok("ada", &["works", "get", &work]);
    let open_after_prereq: Vec<&Value> = after_prereq["waits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w.get("settled").is_none())
        .collect();
    assert_eq!(open_after_prereq.len(), 1, "{after_prereq:#}");
    assert_eq!(
        open_after_prereq[0]["waitKind"],
        json!("person"),
        "{after_prereq:#}"
    );
}

#[test]
fn track_b_04_wait_rejections_and_cycle_detection() {
    let shop = shop();
    let closed_work = shop.opened("bo", &["design#payment"]);
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    shop.ok(
        "bo",
        &[
            "works",
            "close",
            &closed_work,
            "--delivered",
            &format!("code={commit}"),
            "--what-changed",
            "Implemented payment module",
        ],
    );

    let a = shop.opened("ada", &["design#login"]);
    let b = shop.opened("cy", &["design#lockout"]);

    // 1. work wait on already-closed work -> WORK_STATE_CONFLICT
    shop.refused(
        "ada",
        &[
            "works",
            "wait",
            &a,
            "--wait-kind",
            "work",
            "--on",
            &closed_work,
        ],
        "WORK_STATE_CONFLICT",
    );

    // 2. release wait on already-tagged local version -> WORK_STATE_CONFLICT
    git(
        shop.repo(),
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/shop.git",
        ],
    );
    git(shop.repo(), &["tag", "v1.0.0"]);
    shop.refused(
        "ada",
        &[
            "works",
            "wait",
            &a,
            "--wait-kind",
            "release",
            "--on",
            "already released",
            "--ref",
            "acme/shop@1.0.0",
        ],
        "WORK_STATE_CONFLICT",
    );

    // 3. window without --until or --note -> INPUT_INVALID
    shop.refused(
        "ada",
        &[
            "works",
            "wait",
            &a,
            "--wait-kind",
            "window",
            "--on",
            "freeze",
            "--note",
            "missing until",
        ],
        "INPUT_INVALID",
    );
    shop.refused(
        "ada",
        &[
            "works",
            "wait",
            &a,
            "--wait-kind",
            "window",
            "--on",
            "freeze",
            "--until",
            "2030-01-01T00:00:00Z",
        ],
        "INPUT_INVALID",
    );

    // 4. explicit other without --note -> INPUT_INVALID
    shop.refused(
        "ada",
        &["works", "wait", &a, "--wait-kind", "other", "--on", "misc"],
        "INPUT_INVALID",
    );

    // 5. cycle detection via --ref
    shop.ok(
        "ada",
        &[
            "works",
            "wait",
            &a,
            "--wait-kind",
            "work",
            "--on",
            "waiting on b",
            "--ref",
            &b,
        ],
    );
    shop.refused(
        "cy",
        &[
            "works",
            "wait",
            &b,
            "--wait-kind",
            "work",
            "--on",
            "waiting on a",
            "--ref",
            &a,
        ],
        "DEPENDENCY_CYCLE_CONFLICT",
    );
}

#[test]
fn track_c_01_narrative_closing_rejects_bare_refs_and_allows_no_blocklist_prose() {
    let shop = shop();
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");

    let w1 = shop.opened("ada", &["design#login"]);
    // Missing both --what-changed and --no-change-reason -> WORK_RESULT_REQUIRED
    shop.refused(
        "ada",
        &["works", "close", &w1, "--delivered", &code],
        "WORK_RESULT_REQUIRED",
    );

    // Bare references are rejected structurally with WORK_RESULT_INVALID
    for bare in [
        "#42",
        "PR #42",
        "commit abcdef12",
        "abcdef1234",
        "https://github.com/acme/shop/pull/42",
        "docs/design.md",
    ] {
        shop.refused(
            "ada",
            &[
                "works",
                "close",
                &w1,
                "--delivered",
                &code,
                "--what-changed",
                bare,
            ],
            "WORK_RESULT_INVALID",
        );
    }

    // Free-form prose in --verified-at is rejected structurally (must be verifiable locator)
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &w1,
            "--delivered",
            &code,
            "--what-changed",
            "Added retry backoff to login client",
            "--verified-at",
            "checked locally on laptop",
        ],
        "WORK_RESULT_INVALID",
    );

    // NO word blocklist (dir_f59f15cdda4f): prose containing "추정" or "verified locally" is ACCEPTED
    // when structural rules are satisfied (omitting --verified-at classifies it as inferred).
    let closed = shop.ok(
        "ada",
        &[
            "works",
            "close",
            &w1,
            "--delivered",
            &code,
            "--what-changed",
            "Added retry backoff (verified locally, 추가 부하는 없는 것으로 추정)",
        ],
    );
    assert_eq!(closed["id"], json!(w1), "{closed:#}");

    // --no-change-reason works without --what-changed
    let w2 = shop.opened("bo", &["design#payment"]);
    let closed2 = shop.ok(
        "bo",
        &[
            "works",
            "close",
            &w2,
            "--delivered",
            &code,
            "--no-change-reason",
            "Already fixed by prior commit in main",
        ],
    );
    assert_eq!(closed2["id"], json!(w2), "{closed2:#}");
}

#[test]
fn track_c_02_verify_self_only_revalidation_and_report_hoisting() {
    let shop = shop();
    let base_commit = git(shop.repo(), &["rev-parse", "HEAD"]);

    // Advance HEAD so closing_rev != basis_rev (triggers stale_basis)
    write(shop.repo(), "src/later.rs", "pub fn later() {}\n");
    git(shop.repo(), &["add", "src/later.rs"]);
    git(shop.repo(), &["commit", "-qm", "advance head"]);
    let head_commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let head_code = format!("code={head_commit}");

    // Work 1: closed with verified_at on repo-test surface (non_live_only) at stale basis_rev
    let w1 = shop.opened("ada", &["design#login"]);
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &w1,
            "--delivered",
            &head_code,
            "--what-changed",
            "Added exponential retry backoff to login flow",
            "--verified-at",
            &base_commit,
            "--basis-rev",
            &base_commit,
            "--observation-surface",
            "repo-test",
            "--requested",
            "login-retry=done:Retry backoff active on 5xx responses",
            "--unmet",
            "deferred:live smoke check:0.79.0:waiting for staging cluster",
        ],
    );

    // Work 2: closed with user-live surface and no unmet items
    let w2 = shop.opened("bo", &["design#payment"]);
    shop.ok(
        "bo",
        &[
            "works",
            "close",
            &w2,
            "--delivered",
            &head_code,
            "--what-changed",
            "Enabled idempotent payment capture endpoint",
            "--verified-at",
            "https://staging.example.com/healthz",
            "--basis-rev",
            &head_commit,
            "--observation-surface",
            "user-live",
        ],
    );

    // Same actor/session verifies w1 -> code enforces self_only: true!
    let self_rev = shop.ok(
        "ada",
        &[
            "works",
            "verify",
            &w1,
            "--verdict",
            "confirmed",
            "--note",
            "Re-checked own work",
        ],
    );
    assert_eq!(self_rev["selfOnly"], json!(true), "{self_rev:#}");

    // Independent verifier ("cy") evicts w1 with callers_checked
    let indep_evict = shop.ok(
        "cy",
        &[
            "works",
            "verify",
            &w1,
            "--verdict",
            "evicted",
            "--note",
            "Caller in checkout-api still bypasses retry helper",
            "--callers-checked",
        ],
    );
    assert_eq!(indep_evict["selfOnly"], json!(false), "{indep_evict:#}");
    assert_eq!(
        indep_evict["callersChecked"],
        json!(true),
        "{indep_evict:#}"
    );

    // Author tries to confirm again in same session -> still self_only, must NOT clear independent eviction!
    shop.ok(
        "ada",
        &[
            "works",
            "verify",
            &w1,
            "--verdict",
            "confirmed",
            "--note",
            "Self-confirm after eviction",
        ],
    );

    // `works get` text output shows `[revalidated YYYY-MM-DD]`
    let get_text = String::from_utf8(shop.run("cy", &["works", "get", &w1]).stdout).unwrap();
    assert!(get_text.contains("[revalidated "), "{get_text}");

    // `canon works report --json` hoists attention items first (w1 has stale_basis + non_live_only + evicted_or_downgraded + open_or_missing_demands + self_only)
    let report = shop.ok("cy", &["works", "report"]);
    let attention = report["attention"].as_array().unwrap();
    let w1_entry = attention
        .iter()
        .find(|entry| entry["id"] == json!(w1))
        .expect("w1 hoisted into attention");
    let flags: Vec<&str> = w1_entry["flags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(flags.contains(&"non_live_only"), "{w1_entry:#}");
    assert!(flags.contains(&"stale_basis"), "{w1_entry:#}");
    assert!(flags.contains(&"evicted_or_downgraded"), "{w1_entry:#}");
    assert!(flags.contains(&"open_or_missing_demands"), "{w1_entry:#}");
    assert!(flags.contains(&"self_only"), "{w1_entry:#}");

    // Independent verifier confirms w2 on user-live -> w2 stays in verified.
    let w2_ver = shop.ok(
        "cy",
        &[
            "works",
            "verify",
            &w2,
            "--verdict",
            "confirmed",
            "--observation-surface",
            "user-live",
            "--verified-at",
            "https://staging.example.com/healthz",
            "--note",
            "Confirmed live payment capture",
            "--callers-checked",
        ],
    );
    assert_eq!(w2_ver["selfOnly"], json!(false), "{w2_ver:#}");
    assert_eq!(w2_ver["callersChecked"], json!(true), "{w2_ver:#}");
}

#[test]
fn track_c_03_directive_numbered_demands_and_terminal_states() {
    let shop = shop();
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");

    // Seed two numbered parts of directive 41 so coverage is required on close.
    shop.ok(
        "ada",
        &[
            "directives",
            "mark",
            "41/1",
            "settled",
            "--into",
            "design#login",
        ],
    );
    shop.ok(
        "ada",
        &[
            "directives",
            "mark",
            "41/2",
            "settled",
            "--into",
            "design#payment",
        ],
    );

    let work = shop.opened(
        "ada",
        &["design#login", "--directive", "41/1", "--directive", "41/2"],
    );

    // Omitting 41/2 is refused with WORK_RESULT_INVALID
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented part 1 only",
            "--requested",
            "41/1=done:Implemented login part",
        ],
        "WORK_RESULT_INVALID",
    );

    // Deferred without to/reason is refused
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented part 1 and deferred part 2",
            "--requested",
            "41/1=done:Implemented login part",
            "--requested",
            "41/2=deferred:later",
        ],
        "WORK_RESULT_INVALID",
    );

    // Covering both 41/1 (done) and 41/2 (deferred with to + reason) succeeds
    let closed = shop.ok(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented login directive part 1",
            "--verified-at",
            &commit,
            "--observation-surface",
            "repo-test",
            "--requested",
            "41/1=done:Implemented login part",
            "--requested",
            "41/2=deferred:Payment part deferred:0.79.0:depends on gateway rollout",
        ],
    );
    assert_eq!(closed["id"], json!(work), "{closed:#}");

    // `canon works report --directive 41` filters to directive 41 works
    let report = shop.ok("ada", &["works", "report", "--directive", "41"]);
    assert_eq!(report["summary"]["total"], json!(1), "{report:#}");
}
