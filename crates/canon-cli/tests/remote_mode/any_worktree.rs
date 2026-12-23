//! `remote.any-worktree` (`canon-0-62-remote-any-worktree`): a record made in any worktree of a clone reaches the records
//! branch of the product branch it is about, and a write that loses a race is judged again when it has to be. Each test
//! is one scenario, against the local Forgejo of [`super`]. A race is made by `CANON_TEST_REMOTE_BEFORE_PUSH`, a shell
//! command a debug build runs between the judgement and the push, never by waiting.

use super::*;

const WORKFLOW: &str = "ship@1.0.0";
const WORKFLOW_TEXT: &str = "schema: workflow/1\nid: ship\nversion: 1.0.0\ntitle: Ship\nsteps:\n  - id: prepare\n    title: Prepare\n    requires: []\n    evidence: { required: false, kind: path }\n    next: [announce]\n  - id: announce\n    title: Announce\n    requires: []\n    evidence: { required: false, kind: path }\n    next: []\n";
const POLICY: &str = "spec_coverage:\n  require_evidence: true\n  require_review: {}\n";
const BRIEF: &str = "# Keep the cart\n\n## Intent\n\nKeep the cart\n\nVisitors lose their cart when they switch devices.\n\n## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n## User flow\n\n1. F1 The visitor signs in → sees the saved cart. ==**Only a valid sign-in opens a cart.**==\n\n## Step detail\n\n### F1 Sign in\n\nThe server reads the cart. ==**The password is never logged.**==\n\n## Acceptance\n\n- F1: the saved cart is there. ==**F1 is the happy path.**==\n\n## Questions and assumptions\n\nNone.\n\n## Out of scope\n\nSocial sign-in.\n";
const CHORE: &str = "---\nkind: chore\n---\n\n# Bump the client\n\n## Intent\n\nBump the client\n\nThe client is two versions behind.\n\n## Category\n\ndependency\n\n## Invariants\n\n- Nothing changes. ==**No behavior changes.**==\n\n## Checks\n\n- The suite runs again. ==**The suite is the check.**==\n\n## Out of scope\n\nNone.\n";

/// A product in remote mode with the subjects `cart` and `search`, a policy that wants evidence and reviews, and a
/// workflow of two independent steps. Worktree A (`product.work`) is on `feature`, one product commit ahead of main; B is
/// detached at that commit; C is on `elsewhere`, which has main's code only.
struct Team {
    product: Product,
    b: PathBuf,
    c: PathBuf,
}

fn ok(out: Output) -> Value {
    assert!(out.status.success(), "{}", text(&out));
    envelope(&out)
}

/// The records branch the answer names.
fn landed_on(answer: &Value) -> &str {
    answer["meta"]["x-canon"]["remote"]["branch"]
        .as_str()
        .unwrap_or_else(|| panic!("the answer names its records branch: {answer}"))
}

impl Team {
    fn new() -> Team {
        let product = Product::logged_in();
        let work = product.work.clone();
        let config = std::fs::read_to_string(work.join("canon.yaml")).expect("canon.yaml");
        for (file, body) in [
            (
                "canon.yaml",
                format!("{config}\nworkflows:\n  root: workflows\n"),
            ),
            ("workflows/ship/1.0.0.yaml", WORKFLOW_TEXT.to_string()),
            (".canon/policy.yaml", POLICY.to_string()),
            (
                FEATURE,
                FEATURE_TEXT.replace("  @cart.add", "  @subject:cart\n  @cart.add"),
            ),
        ] {
            let path = work.join(file);
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("directories");
            std::fs::write(path, body).expect("a product file");
        }
        for args in [
            &["workflows", "lock", "--json"][..],
            &["inventory", "sync", "--json"],
            &[
                "subjects", "create", "--id", "cart", "--domain", "shop", "--title", "Cart",
                "--json",
            ],
            &[
                "subjects", "create", "--id", "search", "--domain", "shop", "--title", "Search",
                "--json",
            ],
        ] {
            ok(product.canon(&work, args));
        }
        product.git(&work, &["add", "-A"]);
        product.git(&work, &["commit", "-q", "-m", "subjects and a workflow"]);
        product.git(&work, &["push", "-q", "origin", "main"]);
        product.enable();
        let moved = product.merge("canon/enable-remote");
        let landed = product.land(&moved, "ci-move");
        assert!(landed.status.success(), "{}", text(&landed));
        product.git(&work, &["checkout", "-q", "-b", "feature"]);
        let commit = product.product_change("cart.txt", "the saved cart");
        let b = product.home.path().join("b");
        let c = product.home.path().join("c");
        let (at_b, at_c) = (b.to_str().expect("UTF-8"), c.to_str().expect("UTF-8"));
        product.git(&work, &["worktree", "add", "-q", "--detach", at_b, &commit]);
        product.git(
            &work,
            &["worktree", "add", "-q", "-b", "elsewhere", at_c, "main"],
        );
        Team { product, b, c }
    }

    fn a(&self) -> &Path {
        &self.product.work
    }

    /// `canon <args> --json` in `dir` as `actor`, in that actor's own session.
    fn run(&self, dir: &Path, actor: &str, args: &[&str]) -> Output {
        self.run_with(dir, actor, args, &[])
    }

    fn run_with(&self, dir: &Path, actor: &str, args: &[&str], extra: &[(&str, String)]) -> Output {
        let mut env = vec![
            ("CANON_ACTOR".to_string(), actor.to_string()),
            ("CANON_SESSION".to_string(), format!("sess-{actor}")),
        ];
        env.extend(
            extra
                .iter()
                .map(|(name, value)| ((*name).to_string(), value.clone())),
        );
        let args: Vec<&str> = args.iter().copied().chain(["--json"]).collect();
        self.product.canon_in(dir, &args, &env, None)
    }

    /// `change` made in A under `subject`, its brief written by hand and published.
    fn change(&self, change: &str, subject: &str, kind: &str) {
        ok(self.run(
            self.a(),
            "planner",
            &[
                "changes",
                "create",
                "--id",
                change,
                "--subject",
                subject,
                "--title",
                "A change",
                "--change-kind",
                kind,
            ],
        ));
        let brief = if kind == "chore" { CHORE } else { BRIEF };
        std::fs::write(
            self.a().join(format!(".canon/changes/{change}/brief.md")),
            brief,
        )
        .expect("the brief");
        ok(self.run(self.a(), "planner", &["remote", "publish"]));
    }

    fn approve(&self, dir: &Path, change: &str) -> Output {
        self.run(
            dir,
            "human",
            &[
                "briefs",
                "approve",
                change,
                "--approver",
                "Journey",
                "--note",
                "go",
            ],
        )
    }

    fn review(&self, dir: &Path, scenarios: &[&str], more: &[&str]) -> Output {
        let mut args = vec!["reviews", "scenario"];
        args.extend(scenarios);
        args.extend([
            "--role",
            "reviewer",
            "--actor",
            "reviewer",
            "--original-spec-ref",
            "docs/prd.md",
        ]);
        args.extend(more);
        self.run(dir, "reviewer", &args)
    }

    fn step(&self, dir: &Path, actor: &str, change: &str, step: &str) -> Output {
        self.run(dir, actor, &step_args(change, step))
    }

    fn evidence(&self, dir: &Path, scenario: &str, reference: &str) -> Output {
        self.run(
            dir,
            "impl-agent",
            &[
                "evidence",
                "add",
                "--scenario",
                scenario,
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                reference,
                "--role",
                "implementer",
            ],
        )
    }

    fn tip(&self, branch: &str) -> Option<String> {
        self.product
            .remote
            .tip(OWNER, "widget", branch)
            .map(|(sha, _)| sha)
    }

    /// The workflow events of `change` on the records branch `branch`, by their number: `(seq, step)`.
    fn events(&self, branch: &str, change: &str) -> Vec<(u64, String)> {
        let records = self.product.records(branch);
        let mut events: Vec<(u64, String)> = self
            .record_bodies(&records, "kind=workflow_event")
            .into_iter()
            .filter(|body| body["change_id"] == change)
            .map(|body| {
                (
                    body["seq"].as_u64().expect("a number"),
                    body["step"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        events.sort();
        events
    }

    fn record_bodies(&self, records: &Path, kind: &str) -> Vec<Value> {
        self.product
            .git(records, &["ls-files", &format!("ledger/{kind}")])
            .lines()
            .map(|path| {
                let bytes = std::fs::read(records.join(path)).expect("a record");
                serde_json::from_slice(&bytes).expect("a record is JSON")
            })
            .collect()
    }

    /// A shell command that runs `canon <args>` in `dir` as `actor` the first time only, its answer kept in `<name>.out`.
    fn once(&self, name: &str, dir: &Path, actor: &str, args: &[&str]) -> (String, PathBuf) {
        let out = self.product.home.path().join(format!("{name}.out"));
        let words: Vec<String> = args.iter().map(|arg| format!("'{arg}'")).collect();
        let script = format!(
            "[ -e '{out}' ] || {{ cd '{dir}' && CANON_ACTOR={actor} CANON_SESSION=sess-{actor} '{canon}' {words} --json > '{out}' 2>&1; }}",
            out = out.display(),
            dir = dir.display(),
            canon = env!("CARGO_BIN_EXE_canon"),
            words = words.join(" "),
        );
        (script, out)
    }
}

/// The racing command's answer: it ran, and it succeeded.
fn raced(out: &Path) -> Value {
    let said = std::fs::read(out).expect("the race happened");
    let answer: Value = serde_json::from_slice(&said)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&said)));
    assert_eq!(answer["ok"], true, "{answer}");
    answer
}

fn step_args<'a>(change: &'a str, step: &'a str) -> Vec<&'a str> {
    vec![
        "workflows",
        "done",
        change,
        "--workflow",
        WORKFLOW,
        "--step",
        step,
    ]
}

const RACE: &str = "CANON_TEST_REMOTE_BEFORE_PUSH";

/// remote.any-worktree.01 (the brief's first acceptance line): implement in A, review in B with a detached HEAD, approve
/// in C. No product commit and no changed product file, and the gate in A passes: for a feature and for a chore.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_01_implement_in_a_review_in_b_approve_in_c_and_the_gate_in_a_passes() {
    let team = Team::new();
    let heads = |team: &Team| -> Vec<(String, String)> {
        [team.a(), &team.b, &team.c]
            .into_iter()
            .map(|dir| {
                (
                    team.product.git(dir, &["rev-parse", "HEAD"]),
                    team.product.git(dir, &["status", "--porcelain"]),
                )
            })
            .collect()
    };
    let before = heads(&team);
    let gate = |team: &Team| team.run(team.a(), "impl-agent", &["gate", "check"]);
    let to = |team: &Team, state: &str| {
        team.run(
            team.a(),
            "impl-agent",
            &["subjects", "move", "cart", "--to", state],
        )
    };
    // the pull of the move took the copy's files out of this folder; the first canon command brings them back
    ok(team.run(team.a(), "reader", &["status"]));
    // a subject ships when each flow step of its brief has a scenario and a failure case
    let spec = team.a().join(FEATURE);
    let tagged = std::fs::read_to_string(&spec)
        .expect("the spec")
        .replace(
            "  @cart.add.01",
            "  @flow:keep-cart.F1\n  @case:happy\n  @cart.add.01",
        )
        .replace(
            "  @cart.add.02",
            "  @flow:keep-cart.F1\n  @case:failure\n  @cart.add.02",
        );
    std::fs::write(&spec, tagged).expect("the flow tags");
    team.change("keep-cart", "cart", "feature");
    ok(team.run(team.a(), "planner", &["inventory", "sync"]));
    assert_eq!(
        landed_on(&ok(team.approve(&team.c, "keep-cart"))),
        "feature"
    );
    for state in ["specced", "building"] {
        assert_eq!(landed_on(&ok(to(&team, state))), "feature");
    }
    for scenario in ["cart.add.01", "cart.add.02"] {
        ok(team.evidence(team.a(), scenario, "cargo test cart"));
    }
    let unreviewed = to(&team, "verifying");
    assert!(!unreviewed.status.success(), "{}", text(&unreviewed));
    let reviewed = ok(team.review(&team.b, &["cart.add.01", "cart.add.02"], &[]));
    assert_eq!(landed_on(&reviewed), "feature");
    ok(to(&team, "verifying"));
    ok(gate(&team));

    team.change("bump-client", "cart", "chore");
    let unready = to(&team, "shipped");
    assert!(
        !unready.status.success() && text(&unready).contains("bump-client"),
        "the chore is what is missing: {}",
        text(&unready)
    );
    let review = team.run(
        &team.b,
        "reviewer",
        &[
            "reviews",
            "change",
            "bump-client",
            "--role",
            "reviewer",
            "--actor",
            "reviewer",
            "--original-spec-ref",
            "docs/prd.md",
        ],
    );
    assert_eq!(landed_on(&ok(review)), "feature");
    let approved = ok(team.approve(&team.c, "bump-client"));
    assert_eq!(landed_on(&approved), "feature");
    assert_eq!(landed_on(&ok(to(&team, "shipped"))), "feature");
    ok(gate(&team));
    assert_eq!(heads(&team), before, "no product commit, no changed file");
}

/// remote.any-worktree.02 (F1): with two branches that fit nothing is recorded, the refusal lists both and a next step
/// names each; naming one records there, and a branch nobody knows is refused.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_02_two_fitting_branches_are_listed_and_nothing_is_recorded() {
    let team = Team::new();
    ok(team.evidence(team.a(), "cart.add.01", "cargo test cart"));
    // the same code on a second branch, and no change that says which one is meant
    team.product.git(&team.b, &["branch", "twin", "HEAD"]);
    let before = (team.tip("feature"), team.tip("twin"));
    let refused = team.evidence(&team.b, "cart.add.02", "cargo test twice");
    assert_eq!(
        error_of(&refused),
        (
            2,
            "REMOTE_BRANCH_REQUIRED".into(),
            Some("SEVERAL_BRANCHES_FIT".into())
        ),
        "{}",
        text(&refused)
    );
    let answer = envelope(&refused);
    assert_eq!(
        answer["error"]["expected"],
        json!(["feature", "twin"]),
        "{answer}"
    );
    let named: Vec<&str> = answer["meta"]["next"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|step| step["arguments"]["branch"].as_str())
        .collect();
    assert_eq!(named, ["feature", "twin"], "{answer}");
    assert_eq!((team.tip("feature"), team.tip("twin")), before);
    assert_eq!(team.product.copy_status(&team.b), "");

    let unknown = team.review(&team.b, &["cart.add.01"], &["--branch", "featrue"]);
    assert_eq!(
        error_of(&unknown).2.as_deref(),
        Some("UNKNOWN_BRANCH"),
        "{}",
        text(&unknown)
    );
    let named = ok(team.review(&team.b, &["cart.add.01"], &["--branch", "feature"]));
    assert_eq!(landed_on(&named), "feature");
}

/// remote.any-worktree.03 (F1): a worktree without a named branch's commit cannot record a scenario review for it, and
/// the refusal names the commit to check out; `--rev` naming that commit is the branch's code, and is recorded.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_03_a_verdict_on_other_code_than_the_named_branchs_is_refused() {
    let team = Team::new();
    ok(team.evidence(team.a(), "cart.add.01", "cargo test cart"));
    // C stands on code of its own
    std::fs::write(team.c.join("other.txt"), "other code\n").expect("other code");
    team.product.git(&team.c, &["add", "other.txt"]);
    team.product
        .git(&team.c, &["commit", "-q", "-m", "other code"]);
    let before = team.tip("feature");
    let refused = team.review(&team.c, &["cart.add.01"], &["--branch", "feature"]);
    assert_eq!(
        error_of(&refused),
        (
            2,
            "REMOTE_BRANCH_DENIED".into(),
            Some("CODE_MISSING".into())
        ),
        "{}",
        text(&refused)
    );
    let commit = team.product.git(team.a(), &["rev-parse", "HEAD"]);
    assert!(text(&refused).contains(&commit), "{}", text(&refused));
    assert_eq!(team.tip("feature"), before);
    let given = ok(team.review(
        &team.c,
        &["cart.add.01"],
        &["--branch", "feature", "--rev", &commit],
    ));
    assert_eq!(landed_on(&given), "feature");
}

/// remote.any-worktree.04 (F1): a new change needs a checked-out or a named branch; in a local-mode repository `--branch`
/// is refused, never ignored.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_04_a_new_change_needs_a_checked_out_or_a_named_branch() {
    let team = Team::new();
    let create = [
        "changes",
        "create",
        "--id",
        "new-one",
        "--subject",
        "cart",
        "--title",
        "New",
    ];
    let refused = team.run(&team.b, "planner", &create);
    assert_eq!(
        error_of(&refused).1,
        "REMOTE_BRANCH_REQUIRED",
        "{}",
        text(&refused)
    );
    let named: Vec<&str> = create.into_iter().chain(["--branch", "feature"]).collect();
    assert_eq!(
        landed_on(&ok(team.run(&team.b, "planner", &named))),
        "feature"
    );

    let local = tempfile::tempdir().expect("a local-mode repository");
    team.product.git(local.path(), &["init", "-q"]);
    ok(team.run(local.path(), "planner", &["init", "--no-agents-md"]));
    let status = team.run(local.path(), "planner", &["status", "--branch", "feature"]);
    assert_eq!(
        error_of(&status).1,
        "REMOTE_MODE_REQUIRED",
        "{}",
        text(&status)
    );
}

/// remote.any-worktree.05 (F1): a command for another branch leaves the worktree's own records and its hand edits as they
/// were, and does not send them.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_05_working_for_another_branch_keeps_the_worktrees_own_records_and_hand_edits(
) {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    ok(team.evidence(&team.c, "cart.add.02", "its own record"));
    let copy = team.c.join(".canon");
    let spec = team.c.join(FEATURE);
    let edited = std::fs::read_to_string(&spec)
        .expect("the spec")
        .replace("that item\n", "that very item\n");
    std::fs::write(&spec, &edited).expect("a hand edit");
    let state = |team: &Team| {
        (
            team.product.git(&copy, &["rev-parse", "HEAD"]),
            team.product
                .git(&copy, &["symbolic-ref", "--short", "HEAD"]),
            team.product.copy_status(&team.c),
        )
    };
    let before = state(&team);
    assert_eq!(
        landed_on(&ok(team.approve(&team.c, "keep-cart"))),
        "feature"
    );
    assert_eq!(state(&team), before);
    assert_eq!(std::fs::read_to_string(&spec).expect("the spec"), edited);
    let sent = team.product.records("feature");
    assert!(
        !std::fs::read_to_string(sent.join(FEATURE.trim_start_matches(".canon/")))
            .expect("the spec on the server")
            .contains("very item"),
        "the hand edit was sent"
    );
}

/// remote.any-worktree.06 (F2): once B's review answers, `status` in A shows it; `status` in C names the branch and its
/// changes and no record, and `status --branch` there shows the records.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_06_a_review_is_seen_at_once_and_other_branches_are_named() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    ok(team.evidence(team.a(), "cart.add.01", "cargo test cart"));
    let missing = |dir: &Path, more: &[&str]| {
        let args: Vec<&str> = ["status"].iter().chain(more).copied().collect();
        let report = ok(team.run(dir, "reader", &args));
        let cart = report["data"]["subjects"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|subject| subject["id"] == "cart")
            .unwrap_or_else(|| panic!("the subject: {report}"))
            .clone();
        (cart, report["data"]["storage"].clone())
    };
    let (before, _) = missing(team.a(), &[]);
    ok(team.review(&team.b, &["cart.add.01"], &[]));
    let (after, storage) = missing(team.a(), &[]);
    assert_ne!(before, after, "A sees the review");
    assert_eq!(storage["recordsBranch"], "feature");
    assert!(storage.get("unmerged").is_none(), "{storage}");
    let (elsewhere, storage) = missing(&team.c, &[]);
    assert_eq!(
        storage["unmerged"],
        json!([{"branch": "feature", "changes": ["keep-cart"]}])
    );
    assert_ne!(elsewhere, after);
    assert_eq!(missing(&team.c, &["--branch", "feature"]).0, after);
}

/// remote.any-worktree.07 (F2 and F4): with the server down B's review fails and A shows none; what decides (the gate, a
/// ship, an approval, a step's preview, `briefs get`) refuses with a next step, and `status` answers with a warning.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_07_without_the_server_what_decides_refuses_and_status_warns() {
    let mut team = Team::new();
    team.change("keep-cart", "cart", "feature");
    ok(team.evidence(team.a(), "cart.add.01", "cargo test cart"));
    // B has a copy: the refusal is the write's own, not the making of the copy
    ok(team.run(&team.b, "reader", &["status"]));
    team.product.remote.stop_forgejo();
    let review = team.review(&team.b, &["cart.add.01"], &[]);
    assert_eq!(
        error_of(&review).1,
        "REMOTE_UNAVAILABLE",
        "{}",
        text(&review)
    );
    let mut preview = step_args("keep-cart", "prepare");
    preview.push("--dry-run");
    for args in [
        &["gate", "check"][..],
        &["subjects", "move", "cart", "--to", "shipped"],
        &[
            "briefs",
            "approve",
            "keep-cart",
            "--approver",
            "Journey",
            "--note",
            "go",
        ],
        &preview,
        &["briefs", "get", "keep-cart"],
    ] {
        let out = team.run(team.a(), "impl-agent", args);
        assert_eq!(
            error_of(&out).1,
            "REMOTE_UNAVAILABLE",
            "{args:?}: {}",
            text(&out)
        );
        assert_eq!(
            envelope(&out)["meta"]["next"][0]["operation"],
            "remote.check",
            "{}",
            text(&out)
        );
    }
    let status = ok(team.run(team.a(), "reader", &["status"]));
    let warned = status["meta"]["warnings"]
        .as_array()
        .is_some_and(|warnings| warnings.iter().any(|w| w["code"] == "REMOTE_STALE"));
    assert!(warned, "{status}");
    team.product.remote.start_forgejo();
    let records = team.product.records("feature");
    assert!(team.record_bodies(&records, "kind=review").is_empty());
}

/// remote.any-worktree.08 (F2): the push lands and its answer is lost: the result is reported unknown, never ok, and the
/// step recorded again is the same event, its number not repeated and no event added.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_08_a_step_repeated_after_a_lost_answer_adds_no_event() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    // git does the push and then ends as it does when the connection drops before the answer
    let bin = team.product.home.path().join("bin");
    std::fs::create_dir_all(&bin).expect("a directory");
    let git = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .expect("find git")
            .stdout,
    )
    .expect("UTF-8");
    let wrapper = bin.join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nfor word in \"$@\"; do\n  if [ \"$word\" = push ]; then\n    '{0}' \"$@\" >/dev/null 2>&1\n    echo 'fatal: the remote end hung up unexpectedly' >&2\n    exit 128\n  fi\ndone\nexec '{0}' \"$@\"\n",
            git.trim()
        ),
    )
    .expect("the wrapper");
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))
            .expect("executable");
    };
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let lost = team.run_with(
        team.a(),
        "impl-agent",
        &step_args("keep-cart", "prepare"),
        &[("PATH", path)],
    );
    assert_eq!(
        error_of(&lost),
        (
            1,
            "REMOTE_PUSH_INCOMPLETE".into(),
            Some("UNCONFIRMED".into())
        ),
        "{}",
        text(&lost)
    );
    assert_eq!(
        team.events("feature", "keep-cart"),
        [(1, "prepare".to_string())]
    );
    let again = ok(team.step(team.a(), "impl-agent", "keep-cart", "prepare"));
    assert_eq!(landed_on(&again), "feature");
    assert_eq!(
        team.events("feature", "keep-cart"),
        [(1, "prepare".to_string())],
        "{again}"
    );
}

/// remote.any-worktree.09 (F3): two sessions complete a step of one change at the same moment: both succeed, the numbers
/// differ, and the gate passes.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_09_two_steps_of_one_change_at_once_are_both_kept_with_their_own_numbers() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    ok(team.approve(team.a(), "keep-cart"));
    let (race, out) = team.once(
        "other-step",
        &team.b,
        "second",
        &step_args("keep-cart", "announce"),
    );
    let first = ok(team.run_with(
        team.a(),
        "first",
        &step_args("keep-cart", "prepare"),
        &[(RACE, race)],
    ));
    assert_eq!(raced(&out)["data"]["event"]["seq"], 1);
    assert_eq!(first["data"]["event"]["seq"], 2, "judged again: {first}");
    assert_eq!(
        team.events("feature", "keep-cart"),
        [(1, "announce".to_string()), (2, "prepare".to_string())]
    );
    for scenario in ["cart.add.01", "cart.add.02"] {
        ok(team.evidence(team.a(), scenario, "cargo test cart"));
    }
    ok(team.review(&team.b, &["cart.add.01", "cart.add.02"], &[]));
    ok(team.run(team.a(), "first", &["gate", "check"]));
}

/// remote.any-worktree.10 (F3): writes on two changes are sent again unjudged: the second push sends the very files of
/// the first.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_10_writes_on_two_changes_are_sent_again_unjudged() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    team.change("find-things", "search", "feature");
    let (race, out) = team.once(
        "other-change",
        &team.b,
        "second",
        &step_args("find-things", "prepare"),
    );
    let log = team.product.home.path().join("pushes.log");
    let race = format!(
        "git -C '{}' status --porcelain -uall >> '{log}'; echo -- >> '{log}'; {race}",
        team.a().join(".canon").display(),
        log = log.display(),
    );
    ok(team.run_with(
        team.a(),
        "first",
        &step_args("keep-cart", "prepare"),
        &[(RACE, race)],
    ));
    raced(&out);
    let said = std::fs::read_to_string(&log).expect("the pushes");
    let pushes: Vec<&str> = said.split("--\n").filter(|push| !push.is_empty()).collect();
    assert_eq!(pushes.len(), 2, "{said}");
    assert_eq!(pushes[0], pushes[1], "the same files go again");
    assert_eq!(team.events("feature", "keep-cart").len(), 1);
    assert_eq!(team.events("feature", "find-things").len(), 1);
}

/// remote.any-worktree.11 (F3): an approval whose change was dropped between its judgement and its push is judged again
/// and refused, and nothing of it is on the server or in the copy.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_11_an_approval_that_arrives_after_a_drop_is_refused() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    ok(team.approve(team.a(), "keep-cart"));
    // the approved brief changes, so an approval is due again
    let brief = team.a().join(".canon/changes/keep-cart/brief.md");
    let edited = std::fs::read_to_string(&brief)
        .expect("the brief")
        .replace("Social sign-in.", "Social sign-in and passkeys.");
    std::fs::write(&brief, edited).expect("an edit");
    ok(team.run(team.a(), "planner", &["remote", "publish"]));
    let (race, out) = team.once(
        "drop",
        &team.b,
        "human",
        &[
            "changes",
            "drop",
            "keep-cart",
            "--reason",
            "another design",
            "--ref",
            "https://example.com/42",
            "--approver",
            "Journey",
        ],
    );
    let refused = team.run_with(
        team.a(),
        "human",
        &[
            "briefs",
            "approve",
            "keep-cart",
            "--approver",
            "Journey",
            "--note",
            "go again",
        ],
        &[(RACE, race)],
    );
    let dropped = raced(&out);
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(
        envelope(&refused)["error"]["code"].is_string(),
        "{}",
        text(&refused)
    );
    assert_eq!(
        team.tip("feature").as_deref(),
        dropped["meta"]["x-canon"]["remote"]["commit"].as_str(),
        "the drop is the last record"
    );
    assert_eq!(team.product.copy_status(team.a()), "");
}

/// remote.any-worktree.12 (F3): after eight rejected pushes the command says to run again; nothing of it is on the server
/// or in the copy.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_12_eight_rejections_leave_nothing_on_the_server() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    let other = team.product.records("feature");
    let count = team.product.home.path().join("rejected.log");
    let race = format!(
        "cd '{}' && git pull -q --ff-only && git commit -q --allow-empty -m other && git push -q origin HEAD:feature && echo push >> '{}'",
        other.display(),
        count.display()
    );
    let refused = team.run_with(
        team.a(),
        "impl-agent",
        &step_args("keep-cart", "prepare"),
        &[(RACE, race)],
    );
    assert_eq!(
        error_of(&refused),
        (
            1,
            "REMOTE_PUSH_INCOMPLETE".into(),
            Some("RETRIES_EXHAUSTED".into())
        ),
        "{}",
        text(&refused)
    );
    let pushes = std::fs::read_to_string(&count).expect("the pushes");
    assert_eq!(pushes.lines().count(), 8);
    assert!(team.events("feature", "keep-cart").is_empty());
    assert_eq!(team.product.copy_status(team.a()), "");
}

/// remote.any-worktree.13 (F3): a batch is judged again as a whole: one commit, one answer, and numbers after the record
/// that arrived; a preview writes nothing.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_13_a_batch_is_judged_again_as_a_whole() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    let mut preview = step_args("keep-cart", "prepare");
    preview.push("--dry-run");
    let before = team.tip("feature");
    ok(team.run(&team.b, "impl-agent", &preview));
    assert_eq!(team.tip("feature"), before);

    let (race, out) = team.once(
        "arrived",
        &team.b,
        "second",
        &step_args("keep-cart", "announce"),
    );
    let batch = json!([
        {"change": "keep-cart", "workflow": WORKFLOW, "step": "prepare"},
        {"change": "keep-cart", "workflow": WORKFLOW, "step": "announce"},
    ]);
    let written = team.product.canon_in(
        team.a(),
        &["workflows", "done", "--input", "-", "--json"],
        &[
            ("CANON_SESSION".into(), "sess-first".into()),
            (RACE.into(), race),
        ],
        Some(&batch.to_string()),
    );
    let answer = ok(written);
    let arrived = raced(&out);
    let numbers: Vec<&Value> = answer["data"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| &item["data"]["event"]["seq"])
        .collect();
    assert_eq!(numbers, [2, 3], "{answer}");
    let records = team.product.records("feature");
    assert_eq!(
        team.product.git(&records, &["rev-parse", "HEAD^"]),
        arrived["meta"]["x-canon"]["remote"]["commit"]
            .as_str()
            .unwrap_or_default(),
        "the batch is one commit on the record that arrived"
    );
    assert_eq!(team.events("feature", "keep-cart").len(), 3);
}

/// remote.any-worktree.14 (F3): two approvals of one brief at the same moment leave one line of history: each approval
/// record names the one before it, and the brief has the text the last record says.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_14_two_approvals_at_once_leave_one_line_of_history() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    let (race, out) = team.once(
        "approval",
        &team.b,
        "human",
        &[
            "briefs",
            "approve",
            "keep-cart",
            "--approver",
            "Ana",
            "--note",
            "first",
        ],
    );
    ok(team.run_with(
        team.a(),
        "human",
        &[
            "briefs",
            "approve",
            "keep-cart",
            "--approver",
            "Journey",
            "--note",
            "second",
        ],
        &[(RACE, race)],
    ));
    raced(&out);
    let records = team.product.records("feature");
    let states = team.record_bodies(&records, "kind=change_state");
    let digests: Vec<&str> = states
        .iter()
        .filter_map(|state| state["digest"].as_str())
        .collect();
    let mut starts = 0;
    let mut superseded: Vec<&str> = Vec::new();
    for state in &states {
        match state["supersedes"].as_str() {
            None => starts += 1,
            Some(digest) => {
                assert!(digests.contains(&digest), "{state}");
                assert!(!superseded.contains(&digest), "the history split: {state}");
                superseded.push(digest);
            }
        }
    }
    assert_eq!((states.len(), starts), (2, 1), "{states:?}");
}

/// remote.any-worktree.15 (F3): `remote publish` refuses to send a file over someone else's newer change and names it,
/// whether the change was there before the command or arrived before its push.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_15_publish_never_overwrites_a_newer_change() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    let other = team.product.records("feature");
    let file = "changes/keep-cart/brief.md";
    let theirs = |text: &str| {
        format!(
            "cd '{}' && git pull -q --ff-only && echo '{text}' >> {file} && git commit -q -am '{text}' && git push -q origin HEAD:feature",
            other.display()
        )
    };
    let mine = team.a().join(".canon").join(file);
    let edit = |line: &str| {
        let text = std::fs::read_to_string(&mine).expect("the brief");
        std::fs::write(&mine, format!("{text}{line}\n")).expect("a hand edit");
    };
    edit("my line");
    let raced = team.run_with(
        team.a(),
        "planner",
        &["remote", "publish"],
        &[(RACE, theirs("their line"))],
    );
    let check = |out: &Output| {
        assert_eq!(error_of(out).1, "REMOTE_DRAFT_CONFLICT", "{}", text(out));
        assert!(text(out).contains(file), "{}", text(out));
        assert!(std::fs::read_to_string(&mine)
            .expect("the brief")
            .contains("my line"));
        let server = team.product.records("feature");
        let sent = std::fs::read_to_string(server.join(file)).expect("the brief");
        assert!(
            sent.contains("their line") && !sent.contains("my line"),
            "{sent}"
        );
    };
    check(&raced);
    check(&team.run(team.a(), "planner", &["remote", "publish"]));
}

/// remote.any-worktree.16 (F4): the gate never judges unmerged code against the default branch's records: a detached
/// commit no branch carries is refused, one a single branch carries is judged by that branch's records, and one main has
/// by main's.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_16_the_gate_refuses_a_detached_commit_no_branch_carries() {
    let team = Team::new();
    ok(team.evidence(team.a(), "cart.add.01", "cargo test cart"));
    let on = |dir: &Path| {
        let out = team.run(dir, "impl-agent", &["gate", "check"]);
        assert!(
            envelope(&out)["data"].is_object(),
            "the gate ran: {}",
            text(&out)
        );
        violations(&out)
    };
    assert_eq!(
        on(&team.b),
        on(team.a()),
        "B is judged by feature's records"
    );
    std::fs::write(team.b.join("loose.txt"), "no branch has this\n").expect("a file");
    team.product.git(&team.b, &["add", "loose.txt"]);
    team.product.git(&team.b, &["commit", "-q", "-m", "loose"]);
    let refused = team.run(&team.b, "impl-agent", &["gate", "check"]);
    assert_eq!(
        error_of(&refused),
        (
            2,
            "REMOTE_BRANCH_REQUIRED".into(),
            Some("NO_BRANCH_FITS".into())
        ),
        "{}",
        text(&refused)
    );
    team.product
        .git(&team.b, &["checkout", "-q", "--detach", "main"]);
    assert_eq!(on(&team.b), on(&team.c), "merged code reads main's records");
}

/// remote.any-worktree.17: the commit hook in blocking mode, run in the middle of a rebase where canon finds no branch,
/// only warns; outside a rebase the same refusal stops the commit.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_17_a_commit_hook_that_finds_no_branch_in_a_rebase_only_warns() {
    let team = Team::new();
    std::fs::write(team.b.join("loose.txt"), "no branch has this\n").expect("a file");
    team.product.git(&team.b, &["add", "loose.txt"]);
    team.product.git(&team.b, &["commit", "-q", "-m", "loose"]);
    let hook = || {
        let mut command = Command::new("sh");
        command
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../canon-gate/scripts/canon-gate-pre-commit.sh"),
            )
            .current_dir(&team.b);
        team.product.env(&mut command);
        crate::hermetic::scrub(&mut command);
        let bin = Path::new(env!("CARGO_BIN_EXE_canon"))
            .parent()
            .expect("the binary's directory");
        command
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env("CANON_GATE_ADVISORY", "0");
        command.output().expect("run the hook")
    };
    let outside = hook();
    assert!(!outside.status.success(), "{}", text(&outside));
    let state = team
        .product
        .git(&team.b, &["rev-parse", "--absolute-git-dir"]);
    std::fs::create_dir_all(Path::new(&state).join("rebase-merge")).expect("a rebase");
    let inside = hook();
    assert!(inside.status.success(), "{}", text(&inside));
    assert!(
        text(&inside).contains("REMOTE_BRANCH_REQUIRED"),
        "it warns: {}",
        text(&inside)
    );
}

/// remote.any-worktree.20 (F5): without the rule that protects every records branch `canon remote check` fails and names
/// it; with it back the check passes.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_20_remote_check_fails_without_the_rule_for_every_records_branch() {
    let team = Team::new();
    let failing = || {
        let report = ok(team.run(team.a(), "owner", &["remote", "check"]));
        let names: Vec<String> = report["data"]["checks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|check| check["ok"] == false)
            .filter_map(|check| check["name"].as_str().map(str::to_string))
            .collect();
        (names, report["data"]["ok"].clone())
    };
    assert_eq!(failing(), (vec![], json!(true)));
    let rule = lift_records_rule(&team.product.remote);
    assert_eq!(failing(), (vec!["protections".to_string()], json!(false)));
    restore_records_rule(&team.product.remote, &rule);
    assert_eq!(failing(), (vec![], json!(true)));
}

/// A shell command that kills the canon that runs it, as a harness timeout or a crash does.
const KILL: &str = "kill -9 $PPID";

/// remote.any-worktree.24 (F3 step 4): a write killed before its push is on the server only once it ran again: an approval,
/// a review and a workflow step each answer ok the second time with a push, and the server holds one record of each, the
/// step with number 1. Files a person had edited stay as they were.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_24_a_write_killed_before_its_push_is_recorded_once_when_it_runs_again() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    team.change("find-things", "search", "feature");
    ok(team.evidence(team.a(), "cart.add.01", "cargo test cart"));
    // hand edits: a new file beside the brief that is approved, and a change of another brief
    let copy = team.a().join(".canon");
    let notes = copy.join("changes/keep-cart/notes.md");
    let other = copy.join("changes/find-things/brief.md");
    std::fs::write(&notes, "my notes\n").expect("a hand edit");
    let edited = format!(
        "{}\nmy line\n",
        std::fs::read_to_string(&other).expect("the brief")
    );
    std::fs::write(&other, &edited).expect("a hand edit");
    let hand_edits = team.product.copy_status(team.a());

    let kill = [(RACE, KILL.to_string())];
    let approve = [
        "briefs",
        "approve",
        "keep-cart",
        "--approver",
        "Journey",
        "--note",
        "go",
    ];
    let review = [
        "reviews",
        "scenario",
        "cart.add.01",
        "--role",
        "reviewer",
        "--actor",
        "reviewer",
        "--original-spec-ref",
        "docs/prd.md",
    ];
    let step = step_args("keep-cart", "prepare");
    for (actor, args, kind) in [
        ("human", &approve[..], "change_state"),
        ("reviewer", &review[..], "review"),
        ("impl-agent", &*step, "workflow_event"),
    ] {
        let before = team.tip("feature");
        let killed = team.run_with(team.a(), actor, args, &kill);
        assert!(
            !killed.status.success() && killed.stdout.is_empty(),
            "{}",
            text(&killed)
        );
        assert_eq!(team.tip("feature"), before, "nothing was pushed");
        assert_ne!(
            team.product.copy_status(team.a()),
            hand_edits,
            "the kill left the files of `{kind}`"
        );
        if kind == "review" {
            let read = ok(team.run(team.a(), "reader", &["query", "--kind", "review"]));
            assert_eq!(read["data"]["records"], json!([]), "{read}");
            assert_eq!(read["meta"]["warnings"][0]["code"], "REMOTE_WRITE_UNDONE");
        }
        let again = ok(team.run(team.a(), actor, args));
        assert_eq!(
            again["meta"]["x-canon"]["remote"]["pushed"], true,
            "{again}"
        );
        assert_eq!(
            team.tip("feature").as_deref(),
            again["meta"]["x-canon"]["remote"]["commit"].as_str()
        );
        let records = team.product.records("feature");
        let held = team.record_bodies(&records, &format!("kind={kind}"));
        assert_eq!(held.len(), 1, "{held:?}");
        assert_eq!(team.product.copy_status(team.a()), hand_edits);
        assert_eq!(
            std::fs::read_to_string(&notes).expect("my notes"),
            "my notes\n"
        );
        assert_eq!(std::fs::read_to_string(&other).expect("the brief"), edited);
    }
    assert_eq!(
        team.events("feature", "keep-cart"),
        [(1, "prepare".to_string())]
    );
}

/// remote.any-worktree.25 (F2 step 3): a step killed after its push landed and before it answered: run again it answers with
/// the event the server holds, and adds none.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_25_a_step_killed_after_its_push_landed_is_not_recorded_twice() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    let step = step_args("keep-cart", "prepare");
    let killed = team.run_with(
        team.a(),
        "impl-agent",
        &step,
        &[("CANON_TEST_REMOTE_AFTER_PUSH", KILL.to_string())],
    );
    assert!(!killed.status.success(), "{}", text(&killed));
    let once = [(1, "prepare".to_string())];
    assert_eq!(team.events("feature", "keep-cart"), once);
    let again = ok(team.run(team.a(), "impl-agent", &step));
    assert_eq!(again["data"]["event"]["seq"], 1, "{again}");
    assert_eq!(team.events("feature", "keep-cart"), once);
    assert_eq!(team.product.copy_status(team.a()), "");
}

/// remote.any-worktree.30 (F3 step 4): the elements of a batch leave their idempotency receipts before the push. With the
/// batch killed there, one element run alone with its key is no replay of an answer nobody got: it is recorded, once.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_30_a_key_of_a_batch_killed_before_its_push_answers_only_once_it_landed() {
    let team = Team::new();
    team.change("keep-cart", "cart", "feature");
    team.change("find-things", "search", "feature");
    let element = |change: &str| json!({"changes": [change], "approver": "Journey", "note": "go", "idempotencyKey": format!("key-{change}")});
    let approve = |input: &Value, extra: &[(&str, &str)]| {
        let mut env = vec![
            ("CANON_ACTOR".to_string(), "human".to_string()),
            ("CANON_SESSION".to_string(), "sess-human".to_string()),
        ];
        env.extend(
            extra
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
        );
        team.product.canon_in(
            team.a(),
            &["briefs", "approve", "--input", "-", "--json"],
            &env,
            Some(&input.to_string()),
        )
    };
    let receipts = || {
        std::fs::read_dir(team.a().join(".canon/migrate/idempotency"))
            .into_iter()
            .flatten()
            .count()
    };
    let batch = json!([element("keep-cart"), element("find-things")]);
    let killed = approve(&batch, &[(RACE, KILL)]);
    assert!(!killed.status.success(), "{}", text(&killed));
    assert_eq!(receipts(), 2, "the kill left the elements' receipts");

    let approved = || -> Vec<Value> {
        team.record_bodies(&team.product.records("feature"), "kind=change_state")
            .into_iter()
            .map(|state| state["change_id"].clone())
            .collect()
    };
    assert!(approved().is_empty());
    let alone = ok(approve(&element("keep-cart"), &[]));
    assert_eq!(landed_on(&alone), "feature");
    assert_eq!(approved(), [json!("keep-cart")]);
    assert_eq!(receipts(), 1, "the other element's receipt went with it");
    // from here on the key answers for the record that landed
    let replayed = ok(approve(&element("keep-cart"), &[]));
    assert_eq!(replayed, alone);
    assert_eq!(approved(), [json!("keep-cart")]);
}

/// remote.any-worktree.18 (F1 Step 5): an approval from a worktree without the branch's code binds the branch's newest
/// commit, so a chore approved there asks for no evidence, as when it is approved in the branch's own worktree.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_18_an_approval_from_elsewhere_binds_the_branchs_newest_commit() {
    let team = Team::new();
    team.change("bump-client", "cart", "chore");
    let tree = |answer: &Value| {
        let brief = team
            .product
            .records("feature")
            .join("changes/bump-client/brief.md");
        std::fs::read_to_string(brief)
            .expect("the brief")
            .lines()
            .rfind(|line| line.starts_with("Approved: "))
            .and_then(|line| line.split("(code tree ").nth(1))
            .and_then(|rest| rest.split(')').next())
            .unwrap_or_else(|| panic!("an approval with its code tree: {answer}"))
            .to_string()
    };
    let from_c = tree(&ok(team.approve(&team.c, "bump-client")));
    let of = |dir: &Path| {
        canon_cli::git_rev::code_tree(dir, None)
            .expect("a code tree")
            .tree
    };
    assert_eq!(from_c, of(team.a()));
    assert_ne!(from_c, of(&team.c));
}
