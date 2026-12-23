//! How often one command walks each record kind of the ledger (#364, #336).
//!
//! A walk stats every file of the kind, so a command whose walks grow with the number of changes or subjects takes minutes on a
//! large ledger. The commands run in this process, on the test's own thread, and the walks are counted by
//! [`canon_store::git_tier::scans_on_this_thread`]; no test here looks at a clock.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser as _;
use tempfile::TempDir;

const DELIVERY: &str = "schema: workflow/1
id: delivery
version: 1.0.0
title: Delivery
roles:
  planner: {actor: \"impl-.*\"}
separate:
  - [planner, builder]
steps:
  - id: plan
    title: Plan
    role: planner
    evidence: {required: false, kind: path}
    next: [build]
  - id: build
    title: Build
    role: builder
    evidence: {required: false, kind: path}
    next: []
";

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

fn git(repo: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

/// `canon <args> --json` in its own process, for the fixture.
fn setup(repo: &Path, args: &[&str]) {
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

/// Two subjects with four changes: approved ones, and one that is tagged but not approved, so its subject's untagged scenarios
/// are asked about one by one. Workflows are configured, with an event and a tagged finding.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    setup(r, &["init", "--no-harness", "--no-agents-md"]);
    let config = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    std::fs::write(
        r.join("canon.yaml"),
        format!("{}\nworkflows:\n  root: workflows\n", config.trim_end()),
    )
    .unwrap();
    std::fs::create_dir_all(r.join("workflows/delivery")).unwrap();
    std::fs::write(r.join("workflows/delivery/1.0.0.yaml"), DELIVERY).unwrap();
    setup(r, &["workflows", "lock"]);
    for id in ["shop", "account"] {
        setup(
            r,
            &[
                "subjects", "create", "--id", id, "--domain", "dev", "--title", id,
            ],
        );
    }
    for (id, subject) in [
        ("cart-save", "shop"),
        ("cart-merge", "shop"),
        ("cart-share", "shop"),
        ("sign-in", "account"),
    ] {
        setup(
            r,
            &[
                "changes",
                "create",
                "--id",
                id,
                "--subject",
                subject,
                "--title",
                id,
            ],
        );
        let path = r.join(format!(".canon/changes/{id}/brief.md"));
        std::fs::write(path, brief(id)).unwrap();
        setup(r, &["briefs", "attribute", id]);
    }
    for (id, subject, change) in [
        ("cart.save.01", "shop", Some("cart-save")),
        ("cart.share.01", "shop", Some("cart-share")),
        ("cart.view.01", "shop", None),
        ("cart.view.02", "shop", None),
        ("account.open.01", "account", Some("sign-in")),
    ] {
        let mut args = vec![
            "scenarios",
            "create",
            "--id",
            id,
            "--title",
            id,
            "--subject",
            subject,
        ];
        if let Some(change) = change {
            args.extend(["--flow", "F1", "--change", change]);
        }
        setup(r, &args);
    }
    setup(r, &["inventory", "sync"]);
    for id in ["cart-save", "cart-merge", "sign-in"] {
        setup(
            r,
            &["briefs", "approve", id, "--approver", "Ana", "--note", "ok"],
        );
    }
    setup(
        r,
        &[
            "workflows",
            "done",
            "cart-save",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "plan",
            "--workflow-role",
            "planner",
        ],
    );
    setup(
        r,
        &[
            "findings",
            "create",
            "--change",
            "cart-save",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--summary",
            "a note",
            "--actor",
            "impl-1",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "plan",
        ],
    );
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// The walks `canon <args>` makes, by `<root>/kind=<kind>` (`ledger/kind=review`).
fn walks(repo: &Path, args: &[&str]) -> BTreeMap<String, usize> {
    let (code, made) = run(repo, args);
    assert_eq!(code, ExitCode::SUCCESS, "canon {args:?}");
    made
}

/// [`walks`] with the exit code, for a command whose answer may be a refusal.
fn run(repo: &Path, args: &[&str]) -> (ExitCode, BTreeMap<String, usize>) {
    let mut line = vec!["canon"];
    line.extend_from_slice(args);
    let root = repo.to_str().unwrap();
    line.extend(["--json", "--repo", root]);
    let cli = canon_cli::cli::Cli::try_parse_from(line).unwrap();
    let before = canon_store::git_tier::scans_on_this_thread();
    let code = canon_cli::run::run(cli);
    let made = canon_store::git_tier::scans_on_this_thread()
        .into_iter()
        .filter_map(|(dir, count)| {
            let made = count - before.get(&dir).copied().unwrap_or(0);
            let name = dir.strip_prefix(repo.join(".canon")).ok()?;
            (made > 0).then(|| (name.to_string_lossy().replace('\\', "/"), made))
        })
        .collect();
    (code, made)
}

/// The kinds of `walks` walked more than `limit` times.
fn over(walks: &BTreeMap<String, usize>, limit: usize) -> Vec<(&str, usize)> {
    walks
        .iter()
        .filter(|(_, count)| **count > limit)
        .map(|(kind, count)| (kind.as_str(), *count))
        .collect()
}

/// `briefs attribute` writes no record, so the whole command stands on one state of the ledger: one walk per kind, however many
/// changes and subjects the next steps judge.
#[test]
fn attributing_a_brief_walks_each_kind_once() {
    let dir = repo();
    let made = walks(
        dir.path(),
        &[
            "briefs",
            "attribute",
            "cart-save",
            "--actor",
            "impl-1",
            "--session",
            "s-impl",
        ],
    );
    assert_eq!(over(&made, 1), [], "{made:?}");
    for kind in [
        "evidence",
        "review",
        "finding",
        "change_state",
        "workflow_event",
    ] {
        assert_eq!(made.get(&format!("ledger/kind={kind}")), Some(&1), "{kind}");
    }
}

/// A read of the whole repository stands on one state too.
#[test]
fn status_and_the_gate_walk_each_kind_once() {
    let dir = repo();
    let made = walks(dir.path(), &["status"]);
    assert_eq!(over(&made, 1), [], "status: {made:?}");
    // The fixture's scenarios have no evidence, so the gate may fail: its walks are what counts here.
    let (_, made) = run(dir.path(), &["gate", "check"]);
    assert_eq!(over(&made, 1), [], "gate check: {made:?}");
}

/// A draft that cites code is judged on its approval records first and then on whether it shipped: both stand on one read.
#[test]
fn checking_a_draft_that_cites_code_walks_each_kind_once() {
    let dir = repo();
    let path = dir.path().join(".canon/changes/cart-share/brief.md");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        path,
        text.replace("lose their cart", "lose the `cart_items` rows"),
    )
    .unwrap();
    let (code, made) = run(dir.path(), &["briefs", "check", "cart-share"]);
    assert_ne!(code, ExitCode::SUCCESS, "the citation blocks the draft");
    assert_eq!(over(&made, 1), [], "{made:?}");
    // The ship question was asked: it reads the subjects.
    for kind in ["change_state", "subject"] {
        assert_eq!(made.get(&format!("ledger/kind={kind}")), Some(&1), "{kind}");
    }
}
