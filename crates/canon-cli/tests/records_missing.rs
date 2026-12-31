//! 0.63 `canon-0-63-1-records-host` through the real binary: what canon says and stops when the git host of a server's
//! records was put back and writes answered as done are missing. The tests make what the server leaves: the folder on the
//! host's state, `refs/canon/replaced/<commit>` on the server's last commit before, and `refs/canon/confirmed/<commit>`
//! once its operator settled it.
//!
//! Each test is named by the scenario it proves (`.canon/specs/kind=feature/area=server/missing.feature`).

use std::path::Path;
use std::process::{Command, Output};

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
mod support;

use canon_model::{
    Actor, Change, ChangeId, ChangeStatus, Envelope, Finding, FindingSeverity, PlanReview,
    PlanVerdict, ProjectId, ProvenanceRef, RecordActivity, RecordKind, Review, ReviewId, RoleId,
    Subject, SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::{StoredRecord, Tier};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use tempfile::TempDir;

const CART: &str = "add-cart";
const SHOP: &str = "add-shop";
const PULL_57: &str = "https://github.com/acme/app/pull/57";
const PULL_58: &str = "https://github.com/acme/app/pull/58";

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(repo)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
    text(&out.stdout).trim().to_string()
}

/// `canon <args>` in `repo`, as a server runs it when `served`.
fn canon(repo: &Path, served: bool, args: &[&str]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", "canon")
        .env("CANON_SESSION", "sess-server")
        .env_remove("CANON_CODE_COMMIT")
        .env_remove("CANON_RECORDS_REF")
        .env_remove("CANON_SERVED")
        .current_dir(repo);
    if served {
        command.env("CANON_SERVED", "1");
    }
    command.output().expect("spawn canon")
}

/// The records are made as a repository makes them, without a server.
fn ok(repo: &Path, args: &[&str]) {
    let out = canon(repo, false, args);
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

/// The exit status and the document of `canon <args> --json` on the server.
fn json_of(repo: &Path, args: &[&str]) -> (Option<i32>, Value) {
    answer(repo, true, args)
}

fn answer(repo: &Path, served: bool, args: &[&str]) -> (Option<i32>, Value) {
    let out = canon(repo, served, &[args, &["--json"]].concat());
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {}", text(&out.stderr)));
    (out.status.code(), body)
}

/// `data` of `canon records missing`.
fn missing(repo: &Path) -> Value {
    let (exit, body) = json_of(repo, &["records", "missing"]);
    assert_eq!(exit, Some(0), "{body}");
    body["data"].clone()
}

/// The exit status, the verdict and the whole answer of the gate of a pull request.
fn gate_of(repo: &Path, pull_request: &str) -> (Option<i32>, String, Value) {
    let (exit, body) = json_of(repo, &["gate", "check", "--pull-request", pull_request]);
    let verdict = body["data"]["verdict"].as_str().unwrap_or("absent");
    (exit, verdict.to_string(), body.clone())
}

fn envelope(kind: RecordKind, actor: &str, role: &str) -> Envelope {
    let actor = Actor::new(actor, RoleId::parse(role).unwrap());
    Envelope::current(kind, Utc::now(), actor)
}

fn put(repo: &Path, record: &dyn StoredRecord) {
    GitTier::new(repo.join(".canon/ledger"))
        .write(record)
        .unwrap();
}

/// A review of the brief of `change`.
fn review(repo: &Path, change: &str, verdict: PlanVerdict) {
    let review = Review::for_plan(
        envelope(RecordKind::Review, "rev-1", "reviewer").with_activity(RecordActivity::PlanReview),
        ProjectId::parse("root").unwrap(),
        ChangeId::parse(change).unwrap(),
        "rev-1",
        "a".repeat(40),
        ProvenanceRef::OriginalSpecRef(format!(".canon/changes/{change}/brief.md")),
        PlanReview {
            round: 1,
            verdict,
            digest: format!("sha256:{}", "0".repeat(64)),
            escalation: None,
        },
    )
    .with_review_id(ReviewId::new());
    put(repo, &review);
}

fn blocker(repo: &Path, change: &str, seq: u32, summary: &str) {
    let finding = Finding::new(
        envelope(RecordKind::Finding, "rev-1", "reviewer"),
        ChangeId::parse(change).unwrap(),
        1,
        seq,
        FindingSeverity::Blocker,
        "rev-1",
        summary,
    );
    put(repo, &finding);
}

fn head(repo: &Path) -> String {
    git(repo, &["rev-parse", "HEAD"])
}

/// The folder as it is as one write of the server.
fn save(repo: &Path, operation: &str) -> String {
    git(repo, &["add", "-A"]);
    let trailers = format!("Canon-Operation: {operation}\nCanon-Actor: rev-1");
    git(repo, &["commit", "-q", "-m", operation, "-m", &trailers]);
    head(repo)
}

/// The git host is put back to `to`: the server keeps its last commit and puts the folder on the host's.
fn put_back(repo: &Path, to: &str) -> String {
    let kept = head(repo);
    let writes = git(repo, &["rev-list", "--count", &format!("{to}..{kept}")]);
    let facts = format!(r#"{{"writes":{writes},"at":"2026-12-25T10:41:07Z","by":"{to}"}}"#);
    tag(repo, &kept, &facts);
    git(repo, &["reset", "-q", "--hard", to]);
    git(repo, &["clean", "-q", "-fd", "--", ".canon"]);
    kept
}

/// `refs/canon/replaced/<commit>` with `message`.
fn tag(repo: &Path, commit: &str, message: &str) {
    git(repo, &["tag", "-f", "-a", "-m", message, "kept", commit]);
    let object = git(repo, &["rev-parse", "refs/tags/kept"]);
    git(repo, &["tag", "-d", "kept"]);
    let name = format!("refs/canon/replaced/{commit}");
    git(repo, &["update-ref", &name, &object]);
}

fn confirm(repo: &Path, kept: &str) {
    let name = format!("refs/canon/confirmed/{kept}");
    git(repo, &["update-ref", &name, kept]);
}

/// Two approved changes, `add-cart` linked to pull request 57 when `linked` and `add-shop` to 58, and the commit the host
/// is put back to.
fn world(linked: bool) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    ok(r, &["init", "--repo", ".", "--no-policy"]);
    for (change, subject) in [(CART, "cart"), (SHOP, "shop")] {
        let change_id = ChangeId::parse(change).unwrap();
        put(
            r,
            &Change::new(
                envelope(RecordKind::Change, "p-1", "planner"),
                change_id.clone(),
                "Seeded",
                "why",
                ChangeStatus::InProgress,
            ),
        );
        let subject = Subject::new(
            envelope(RecordKind::Subject, "p-1", "implementer"),
            SubjectId::parse(subject).unwrap(),
            "Seeded",
            "s",
            "dev",
            SubjectStatus::Building,
            RoleId::parse("implementer").unwrap(),
        );
        put(r, &subject.with_change_ids(vec![change_id]));
        let brief = "## Why\n\nSeeded.\n\nApproved: Journey 2026-10-12 — \"go\"\n";
        let path = r.join(format!(".canon/changes/{change}/brief.md"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, brief).unwrap();
        support::seed_approved_change_state_at(
            r,
            change,
            brief,
            Utc::now() - Duration::seconds(60),
        );
    }
    ok(r, &["changes", "link", SHOP, "--url", PULL_58]);
    if linked {
        ok(r, &["changes", "link", CART, "--url", PULL_57]);
    }
    let before = save(r, "changes.link");
    (dir, before)
}

/// The `field` of each row.
fn each<'v>(rows: &'v Value, field: &str) -> Vec<&'v str> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row[field].as_str().unwrap_or("none"))
        .collect()
}

#[test]
fn server_missing_01_the_list_names_each_missing_write_and_marks_what_could_stop_a_change() {
    let (dir, before) = world(true);
    let r = dir.path();
    review(r, CART, PlanVerdict::Revise);
    let first = save(r, "reviews.brief");
    review(r, SHOP, PlanVerdict::Approve);
    blocker(r, CART, 1, "the total is wrong");
    let second = save(r, "findings.create");
    let kept = put_back(r, &before);

    let data = missing(r);
    assert_eq!(
        data["kept"],
        json!([{"commit": kept, "at": "2026-12-25T10:41:07Z", "writes": 2}])
    );
    assert_eq!(each(&data["writes"], "commit"), [&first, &second]);
    assert_eq!(
        each(&data["writes"], "operation"),
        ["reviews.brief", "findings.create"]
    );
    assert_eq!(data["writes"][0]["actor"], "rev-1");
    let refused = &data["writes"][0]["records"][0];
    assert_eq!(refused["mark"], "refusedReview", "{data}");
    assert_eq!(refused["changes"], json!([CART]));
    assert_eq!(refused["subject"], "brief of add-cart");
    assert_eq!(refused["summary"], "revise");
    let mut marks = each(&data["writes"][1]["records"], "mark");
    marks.sort_unstable();
    assert_eq!(
        marks,
        ["blockingFinding", "none"],
        "an approval is no obstacle"
    );
    assert_eq!(
        each(&data["open"], "mark"),
        ["refusedReview", "blockingFinding"]
    );
    assert_eq!(each(&data["open"], "kept"), [&kept, &kept]);
    assert_eq!(
        data["stopped"],
        json!({"every": false, "changes": [CART, SHOP]})
    );

    let said = text(&canon(r, true, &["records", "missing"]).stdout);
    for part in ["[refused review]", "the total is wrong", &kept[..8]] {
        assert!(said.contains(part), "{part}: {said}");
    }
}

#[test]
fn server_missing_02_only_a_newer_record_of_the_same_kind_closes_an_open_one() {
    let (dir, before) = world(true);
    let r = dir.path();
    review(r, CART, PlanVerdict::Revise);
    blocker(r, CART, 1, "the total is wrong");
    save(r, "reviews.brief");
    put_back(r, &before);
    let open = |r: &Path| {
        let data = missing(r);
        let mut marks: Vec<String> = each(&data["open"], "mark")
            .into_iter()
            .map(String::from)
            .collect();
        marks.sort_unstable();
        marks
    };
    assert_eq!(open(r), ["blockingFinding", "refusedReview"]);

    // A finding and a review, but of something else, the first under the number that is free again.
    blocker(r, CART, 1, "a button has no label");
    review(r, SHOP, PlanVerdict::Approve);
    assert_eq!(open(r), ["blockingFinding", "refusedReview"]);

    review(r, CART, PlanVerdict::Approve);
    assert_eq!(open(r), ["blockingFinding"]);
    blocker(r, CART, 2, "the total is wrong");
    assert_eq!(open(r), [""; 0]);
}

/// Neither the list nor the gate reads a broken note as "nothing is missing".
#[test]
fn server_missing_03_a_note_that_cannot_be_read_fails_the_list_and_the_gate() {
    let (dir, before) = world(true);
    let r = dir.path();
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    let kept = put_back(r, &before);
    for broken in [
        "not what the server writes".to_string(),
        r#"{"writes":1,"at":"2026-12-25T10:41:07Z","by":"main"}"#.to_string(),
        format!(
            r#"{{"writes":1,"at":"2026-12-25T10:41:07Z","by":"{}"}}"#,
            "ab".repeat(20)
        ),
    ] {
        tag(r, &kept, &broken);
        let (exit, list) = json_of(r, &["records", "missing"]);
        assert_ne!(exit, Some(0), "{broken}: {list}");
        assert_eq!(list["data"]["open"], Value::Null, "{list}");
        let (exit, verdict, body) = gate_of(r, "58");
        assert_eq!(
            (exit, verdict.as_str()),
            (Some(1), "unverifiable"),
            "{broken}: {body}"
        );
    }
}

#[test]
fn server_missing_04_the_gate_stops_the_touched_change_and_judges_another_as_usual() {
    let (dir, before) = world(true);
    let r = dir.path();
    assert_eq!(gate_of(r, "57").1, "pass", "{}", gate_of(r, "57").2);
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    let kept = put_back(r, &before);

    let (exit, verdict, body) = gate_of(r, "57");
    assert_eq!(
        (exit, verdict.as_str()),
        (Some(1), "unverifiable"),
        "{body}"
    );
    assert_eq!(body["error"]["code"], "UNVERIFIABLE");
    assert_eq!(body["data"]["clean"], false);
    let reasons = body["data"]["reasons"].as_array().unwrap();
    assert_eq!(reasons.len(), 1, "{body}");
    let why = reasons[0].as_str().unwrap();
    for part in [
        "the git host was put back",
        "`add-cart`",
        "the server's operator ends this",
        "`canon records missing`",
    ] {
        assert!(why.contains(part), "{part}: {why}");
    }

    let (exit, verdict, body) = gate_of(r, "58");
    assert_eq!((exit, verdict.as_str()), (Some(0), "pass"), "{body}");
    assert_eq!(body["data"]["recordsMissing"]["kept"][0]["commit"], kept);

    // A check of the whole repository covers the touched change too.
    let (exit, whole) = json_of(r, &["gate", "check"]);
    assert_eq!(exit, Some(1), "{whole}");
    assert_eq!(whole["data"]["unverifiable"], true, "{whole}");

    confirm(r, &kept);
    assert_eq!(gate_of(r, "57").1, "pass");
}

#[test]
fn server_missing_05_a_missing_change_of_the_policy_stops_every_change() {
    let (dir, before) = world(true);
    let r = dir.path();
    policy::put(
        r,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );
    save(r, "texts.put");
    put_back(r, &before);

    for pull_request in ["57", "58"] {
        let (exit, verdict, body) = gate_of(r, pull_request);
        assert_eq!(
            (exit, verdict.as_str()),
            (Some(1), "unverifiable"),
            "{body}"
        );
    }
    let data = missing(r);
    assert_eq!(data["stopped"]["every"], true, "{data}");
    assert_eq!(data["writes"][0]["records"][0]["mark"], "rulesEdit");
    assert_eq!(data["open"], json!([]), "no newer record can stand for it");
}

/// Without the missing link the pull request has no change, and `none` lets it through.
#[test]
fn server_missing_06_a_link_that_only_a_missing_write_holds_still_stops_its_pull_request() {
    let (dir, before) = world(false);
    let r = dir.path();
    let (exit, verdict, body) = gate_of(r, "57");
    assert_eq!((exit, verdict.as_str()), (Some(0), "none"), "{body}");
    ok(r, &["changes", "link", CART, "--url", PULL_57]);
    save(r, "changes.link");
    let kept = put_back(r, &before);
    assert!(!r.join(".canon/changes/add-cart/links.json").exists());

    for asked in ["57", "acme/app#57"] {
        let (exit, verdict, body) = gate_of(r, asked);
        assert_eq!(
            (exit, verdict.as_str()),
            (Some(1), "unverifiable"),
            "{body}"
        );
        assert_eq!(body["data"]["pullRequest"]["changes"], json!([CART]));
    }
    let (_, elsewhere, body) = gate_of(r, "other/app#57");
    assert_eq!(elsewhere, "none", "{body}");

    confirm(r, &kept);
    assert_eq!(gate_of(r, "57").1, "none");
}

#[test]
fn server_missing_07_the_reads_say_how_many_and_where_until_the_operator_has_settled_it() {
    let (dir, before) = world(true);
    let r = dir.path();
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    let kept = put_back(r, &before);
    let reads = [
        &["status"][..],
        &["changes", "get", SHOP],
        &["changes", "list"],
    ];
    for args in reads {
        let (_, body) = json_of(r, args);
        let told = &body["data"]["recordsMissing"];
        assert_eq!(told["writes"], 2, "{args:?}: {body}");
        assert_eq!(told["kept"][0]["commit"], kept, "{args:?}: {body}");
        // To a person the server says it itself, beside the answer.
        assert!(!text(&canon(r, true, args).stderr).contains("answered as done"));
    }

    confirm(r, &kept);
    for args in reads {
        let (_, body) = json_of(r, args);
        assert_eq!(
            body["data"]["recordsMissing"],
            Value::Null,
            "{args:?}: {body}"
        );
    }
    assert_eq!(missing(r)["writes"], json!([]));
}

#[test]
fn server_missing_08_where_nothing_is_missing_no_answer_speaks_of_it() {
    let (dir, _) = world(true);
    let r = dir.path();
    assert_eq!(
        missing(r),
        json!({"kept": [], "writes": [], "open": [], "stopped": {"every": false, "changes": []}})
    );
    for args in [
        &["status"][..],
        &["changes", "get", CART],
        &["gate", "check"],
    ] {
        let (_, body) = json_of(r, args);
        assert!(!body.to_string().contains("recordsMissing"), "{body}");
    }
    assert_eq!(gate_of(r, "57").1, "pass");
}

#[test]
fn server_missing_08_tags_of_that_name_say_and_stop_nothing_where_no_server_is() {
    let (dir, before) = world(true);
    let r = dir.path();
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    let kept = put_back(r, &before);
    assert_eq!(gate_of(r, "57").1, "unverifiable", "on a server they count");

    let answers = || {
        [
            &["status"][..],
            &["gate", "check"],
            &["gate", "check", "--pull-request", "57"],
        ]
        .map(|args| {
            let (exit, body) = answer(r, false, args);
            (exit, body["data"].clone())
        })
    };
    // the first run makes what canon derives from the records
    answers();
    let with = answers();
    git(
        r,
        &["update-ref", "-d", &format!("refs/canon/replaced/{kept}")],
    );
    assert_eq!(with, answers());
    assert_eq!(with[2].1["verdict"], "pass", "{}", with[2].1);
}

#[test]
fn server_missing_09_each_time_the_host_was_put_back_is_settled_on_its_own() {
    let (dir, before) = world(true);
    let r = dir.path();
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    let first = put_back(r, &before);
    blocker(r, SHOP, 1, "the shop is closed");
    save(r, "findings.create");
    let second = put_back(r, &before);
    assert_eq!(missing(r)["kept"].as_array().unwrap().len(), 2);

    confirm(r, &first);
    let data = missing(r);
    assert_eq!(each(&data["kept"], "commit"), [&second]);
    assert_eq!(each(&data["open"], "kept"), [&second]);
    assert_eq!(gate_of(r, "57").1, "pass");
    assert_eq!(gate_of(r, "58").1, "unverifiable");
}

/// What a dropped change still had open holds nobody back, and a change whose drop is missing is open again.
#[test]
fn server_missing_10_a_closed_change_holds_nothing_back_and_a_missing_drop_does() {
    let (dir, before) = world(true);
    let r = dir.path();
    // The command, not a planted record: a drop closes a change only when it follows the approval it takes away.
    let drop_it = |change: &str| {
        ok(
            r,
            &[
                "changes",
                "drop",
                change,
                "--reason",
                "not wanted",
                "--ref",
                "https://example.com/1",
                "--approver",
                "Ana",
            ],
        );
    };
    drop_it(SHOP);
    save(r, "changes.drop");
    review(r, CART, PlanVerdict::Revise);
    save(r, "reviews.brief");
    put_back(r, &before);
    let data = missing(r);
    assert_eq!(
        each(&data["open"], "mark"),
        ["withdrawnApproval", "refusedReview"],
        "{data}"
    );

    drop_it(CART);
    let data = missing(r);
    assert_eq!(each(&data["open"], "mark"), ["withdrawnApproval"], "{data}");
    drop_it(SHOP);
    assert_eq!(missing(r)["open"], json!([]));
}
