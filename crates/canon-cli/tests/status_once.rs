//! What one `canon status` works out once (`canon-0-62-2-status-cpu`, #374), counted by [`canon_cli::work_count`] on the
//! test's own thread; no test here looks at a clock.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::path::Path;

use canon_cli::next::{scoped, After, Scope};
use canon_cli::status::StatusReport;
use canon_cli::work_count::{self, Work};
use canon_store::git_tier::{reads_under, FileStamp};
use clap::Parser as _;
use serde_json::Value;
use tempfile::TempDir;

fn brief(title: &str) -> String {
    format!(
        "# {title}\n\n\
## Intent\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
    )
}

fn canon(repo: &Path, args: &[&str]) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", "impl-1")
        .env("CANON_SESSION", "s-impl")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary");
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(repo: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

fn scenario(repo: &Path, id: &str, tag: Option<&str>) {
    let mut args = vec![
        "scenarios",
        "create",
        "--id",
        id,
        "--title",
        id,
        "--subject",
        "shop",
    ];
    if let Some(change) = tag {
        args.extend(["--flow", "F1", "--change", change]);
    }
    canon(repo, &args);
}

/// Subject `shop` with the changes `cart-save` and `cart-share`, neither approved. A scenario is tagged with
/// `cart-share`, and one has no tag.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    canon(r, &["init", "--no-harness", "--no-agents-md"]);
    canon(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "Shop",
        ],
    );
    for id in ["cart-save", "cart-share"] {
        canon(
            r,
            &[
                "changes",
                "create",
                "--id",
                id,
                "--subject",
                "shop",
                "--title",
                id,
            ],
        );
        std::fs::write(brief_path(r, id), brief(id)).unwrap();
        canon(r, &["briefs", "attribute", id]);
    }
    scenario(r, "cart.share.01", Some("cart-share"));
    scenario(r, "cart.view.01", None);
    canon(r, &["inventory", "sync"]);
    dir
}

fn brief_path(repo: &Path, change: &str) -> std::path::PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn approve(repo: &Path, change: &str) {
    canon(
        repo,
        &[
            "briefs",
            "approve",
            change,
            "--approver",
            "Ana",
            "--note",
            "ok",
        ],
    );
}

/// The report of one status, and the work it took.
fn status(repo: &Path) -> (Value, Work) {
    let before = work_count::on_this_thread();
    let report = canon_cli::status::resolve_for_next(repo, &Scope::Repo);
    let done = work_count::on_this_thread().since(&before);
    (serde_json::to_value(report).unwrap(), done)
}

/// The brief of `change` in the report's one subject.
fn brief_of<'a>(report: &'a Value, change: &str) -> &'a Value {
    let briefs = report["subjects"][0]["briefs"].as_array().unwrap();
    briefs
        .iter()
        .find(|brief| brief["change"] == change)
        .unwrap_or_else(|| panic!("no {change} in {briefs:?}"))
}

/// Which briefs hold a scenario back is worked out for the subject, not for each of its scenarios, approved change or not.
#[test]
fn the_briefs_of_a_subject_are_read_once_however_many_scenarios_it_has() {
    let dir = repo();
    let r = dir.path();
    for approved in [false, true] {
        if approved {
            approve(r, "cart-save");
        }
        let (report, few) = status(r);
        let held = |report: &Value| brief_of(report, "cart-share")["heldScenarios"].as_u64();
        // An untagged scenario waits for the newest tagged change until some change is approved.
        let untagged = held(&report).unwrap() - 1;
        assert_eq!(untagged > 0, !approved, "{report}");
        for n in 0..4 {
            scenario(r, &format!("cart.more.{}{n}", u8::from(approved)), None);
        }
        let (report, many) = status(r);
        assert_eq!(
            held(&report).unwrap(),
            1 + if approved { 0 } else { untagged + 4 },
            "{report}"
        );
        assert_eq!(few, many, "approved: {approved}");
    }
}

/// `canon.yaml` is parsed once for all that a status asks of it about briefs.
#[test]
fn canon_yaml_is_parsed_once_for_the_briefs() {
    let dir = repo();
    approve(dir.path(), "cart-save");
    let (_, done) = status(dir.path());
    assert_eq!(done.configs, 1);
}

/// What a status holds ends with it: the next one in the same process, as in the dashboard, sees `canon.yaml` as it is now.
#[test]
fn the_next_status_reads_canon_yaml_again() {
    let dir = repo();
    let r = dir.path();
    let rules = |report: &Value| {
        brief_of(report, "cart-share")["findings"]["blockers"]
            .as_u64()
            .unwrap()
    };
    let config = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    let before = rules(&status(r).0);
    std::fs::write(
        r.join("canon.yaml"),
        format!(
            "{}\nbriefs:\n  require_refs:\n    imports: {{required: true}}\n",
            config.trim_end()
        ),
    )
    .unwrap();
    let (report, _) = status(r);
    assert!(rules(&report) > before, "{report}");
    std::fs::write(r.join("canon.yaml"), config).unwrap();
    assert_eq!(rules(&status(r).0), before);
}

/// Each approval is judged once, however many parts of a status ask about it.
#[test]
fn an_approval_is_judged_once() {
    let dir = repo();
    let r = dir.path();
    approve(r, "cart-save");
    approve(r, "cart-share");
    let (_, done) = status(r);
    assert_eq!(
        done.approvals.into_iter().collect::<Vec<_>>(),
        [("cart-save".to_string(), 1), ("cart-share".to_string(), 1)]
    );
}

/// The next status in the same process judges the brief, and the approval, that are there now.
#[test]
fn the_next_status_judges_the_brief_as_it_is_then() {
    let dir = repo();
    let r = dir.path();
    let says = |change: &str| brief_of(&status(r).0, change)["status"].clone();
    assert_eq!(says("cart-share"), "unapproved");
    approve(r, "cart-share");
    assert_eq!(says("cart-share"), "approved");
    let path = brief_path(r, "cart-share");
    let text = std::fs::read_to_string(&path).unwrap();
    // Out of scope is what a person's approval is asked again for (0.62.2).
    std::fs::write(
        &path,
        text.replace("Social sign-in.", "Social sign-in and SSO."),
    )
    .unwrap();
    assert_eq!(says("cart-share"), "changed");
    std::fs::write(&path, text).unwrap();
    assert_eq!(says("cart-share"), "approved");
}

/// Whether a draft that cites code shipped is asked for each such draft, of one read of the subjects' history.
#[test]
fn the_history_of_the_subjects_is_read_once() {
    let dir = repo();
    let r = dir.path();
    for change in ["cart-save", "cart-share"] {
        let path = brief_path(r, change);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            path,
            text.replace("lose their cart", "lose the `cart_items` rows"),
        )
        .unwrap();
    }
    let (_, done) = status(r);
    assert_eq!(done.subject_histories, 1);
}

/// Takes from every approval what 0.62 keeps of the text it read, as a record of 0.61 has none: such an approval is judged
/// by the sections `canon.yaml` requires now.
fn as_0_61_recorded(repo: &Path) {
    let kind = canon_model::RecordKind::ChangeState;
    let ledger = repo.join(".canon/ledger");
    for entry in std::fs::read_dir(ledger.join("kind=change_state")).unwrap() {
        let path = entry.unwrap().path();
        let mut record: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        record.as_object_mut().unwrap().remove("brief_read");
        canon_model::envelope_check::seal_record(kind, &mut record).unwrap();
        std::fs::remove_file(path).unwrap();
        let named = canon_store::partition::expected_relative_path(kind, &record).unwrap();
        std::fs::write(
            ledger.join(named),
            serde_json::to_vec_pretty(&record).unwrap(),
        )
        .unwrap();
    }
}

/// An attestation parses `canon.yaml` as often for a scenario that answers to two approved changes as for one.
#[test]
fn evidence_parses_canon_yaml_no_more_for_more_briefs() {
    let dir = repo();
    let r = dir.path();
    let add = |reference: &str| {
        let line = [
            "canon",
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "cart.view.01",
            "--class",
            "test-run",
            "--ref",
            reference,
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "s-impl",
            "--promote",
            "--json",
            "--repo",
            r.to_str().unwrap(),
        ];
        let cli = canon_cli::cli::Cli::try_parse_from(line).unwrap();
        let before = work_count::on_this_thread();
        assert_eq!(canon_cli::run::run(cli), std::process::ExitCode::SUCCESS);
        work_count::on_this_thread().since(&before)
    };
    approve(r, "cart-save");
    as_0_61_recorded(r);
    let one = add("first run");
    approve(r, "cart-share");
    as_0_61_recorded(r);
    let two = add("second run");
    assert_eq!((one.approvals.len(), two.approvals.len()), (1, 2));
    assert_eq!(two.configs, one.configs, "{one:?} {two:?}");
}

/// The whole answer of a write over `scope` (its steps, how many are left out, who waits) against the one a report of
/// every subject gives.
fn answers_as_every_subject(repo: &Path, every: &StatusReport, scope: &Scope) {
    let narrowed = canon_cli::next::after(repo, scope, false);
    let full = After::fixed(scoped(every, scope));
    assert!(!narrowed.steps.is_empty(), "{scope:?}");
    assert_eq!(
        serde_json::to_value(&narrowed.steps).unwrap(),
        serde_json::to_value(&full.steps).unwrap(),
        "{scope:?}"
    );
    assert_eq!(
        (narrowed.omitted, narrowed.waiting_on),
        (full.omitted, full.waiting_on),
        "{scope:?}"
    );
}

fn summarised(repo: &Path, scope: &Scope) -> Vec<String> {
    let report = canon_cli::status::resolve_for_next(repo, scope);
    report.subjects.into_iter().map(|s| s.id).collect()
}

/// A write's steps are worked out from the subjects it joins to: no other subject is summarised, and the answer is the one a
/// report of every subject gives, also when a report bound to evidence cannot be read.
#[test]
fn the_next_steps_of_a_write_come_from_its_own_subject() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "subjects", "create", "--id", "pay", "--domain", "dev", "--title", "Pay",
        ],
    );
    canon(
        r,
        &[
            "changes",
            "create",
            "--id",
            "pay-card",
            "--subject",
            "pay",
            "--title",
            "pay-card",
        ],
    );
    std::fs::write(brief_path(r, "pay-card"), brief("pay-card")).unwrap();
    canon(r, &["briefs", "attribute", "pay-card"]);
    canon(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "pay.card.01",
            "--title",
            "pay.card.01",
            "--subject",
            "pay",
        ],
    );
    canon(r, &["inventory", "sync"]);

    let cases = [
        (Scope::Subject("pay".into()), vec!["pay"]),
        (Scope::Change("pay-card".into()), vec!["pay"]),
        (Scope::Scenarios(vec!["pay.card.01".into()]), vec!["pay"]),
        // A scenario no subject owns: the steps of every subject.
        (
            Scope::Scenarios(vec!["none.such.01".into()]),
            vec!["pay", "shop"],
        ),
    ];
    let check = || {
        let every = canon_cli::status::resolve_for_next(r, &Scope::Repo);
        for (scope, subjects) in &cases {
            assert_eq!(&summarised(r, scope), subjects, "{scope:?}");
            answers_as_every_subject(r, &every, scope);
        }
    };
    check();

    approve(r, "pay-card");
    std::fs::create_dir(r.join("reports")).unwrap();
    std::fs::write(
        r.join("reports/junit.xml"),
        "<testsuite><testcase name=\"pay.card.01 takes the card\"/></testsuite>",
    )
    .unwrap();
    canon(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "pay.card.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--report",
            "junit:reports/junit.xml",
            "--promote",
        ],
    );
    std::fs::remove_file(r.join("reports/junit.xml")).unwrap();
    for entry in std::fs::read_dir(r.join(".canon/artifacts/sha256")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    check();
}

/// With no scenario at all the step that asks for features belongs to no subject: a narrowed answer leaves it out as a full
/// one does.
#[test]
fn the_next_steps_of_a_write_are_the_same_before_any_scenario() {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    canon(r, &["init", "--no-harness", "--no-agents-md"]);
    for id in ["pay", "shop"] {
        canon(
            r,
            &[
                "subjects", "create", "--id", id, "--domain", "dev", "--title", id,
            ],
        );
        canon(
            r,
            &[
                "changes",
                "create",
                "--id",
                &format!("{id}-first"),
                "--subject",
                id,
                "--title",
                id,
            ],
        );
    }
    let every = canon_cli::status::resolve_for_next(r, &Scope::Repo);
    for scope in [
        Scope::Subject("pay".into()),
        Scope::Change("shop-first".into()),
    ] {
        assert_eq!(summarised(r, &scope).len(), 1, "{scope:?}");
        answers_as_every_subject(r, &every, &scope);
    }
}

/// The ledger's reviews are loaded to judge the scenarios, and the check of references asks the same load for their ids.
#[test]
fn status_opens_each_review_record_once() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "reviews",
            "scenario",
            "cart.view.01",
            "--project",
            "root",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--role",
            "reviewer",
            "--original-spec-ref",
            "cart.feature",
        ],
    );
    let reviews = r.join(".canon/ledger/kind=review");
    let files = records::files_below(&reviews);
    assert!(!files.is_empty());
    // a reference to a review is what makes the check ask for their ids
    let review: Value = serde_json::from_slice(&std::fs::read(&files[0]).unwrap()).unwrap();
    canon(
        r,
        &[
            "findings",
            "create",
            "--change",
            "cart-save",
            "--review",
            review["review_id"].as_str().unwrap(),
            "--severity",
            "note",
            "--round",
            "1",
            "--seq",
            "1",
            "--summary",
            "s",
            "--actor",
            "rev-1",
        ],
    );
    // a file written in the last seconds is read again each time, whoever asks
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    for file in &files {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
    let before = reads_under(&reviews).files;
    let line = ["canon", "status", "--json", "--repo", r.to_str().unwrap()];
    let _exit = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
    assert_eq!(reads_under(&reviews).files - before, files.len());
}
