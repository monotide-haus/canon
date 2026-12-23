//! `canon remote` end to end against a local Forgejo 17 and the canon server (F2 to F7 of `canon-0-51-remote-mode`): a
//! product repository whose `origin` is `https://github.com/acme/widget.git` (an `insteadOf` rule points git at a bare
//! repository in the temporary directory), moved to remote mode, written on its branches, landed by its CI, synced,
//! published, moved back and archived. Each test is one scenario of `remote.release051` (the name leads with its id).
//! The tests that run Forgejo are `#[ignore]`d in the default run; CI's remote step runs them with `--ignored` (see
//! `.github/workflows/test.yml`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "../../canon-server/tests/support/remote_env.rs"]
mod remote_env;

#[path = "remote_mode/any_worktree.rs"]
mod any_worktree;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use remote_env::{Job, Remote, ALICE, CI_ACCOUNT, LAND_ACCOUNT, OWNER};
use serde_json::{json, Value};
use tempfile::TempDir;

const PRODUCT: &str = "https://github.com/acme/widget.git";
const FEATURE: &str = ".canon/specs/kind=feature/area=cart/add.feature";
const FEATURE_TEXT: &str = "Feature: cart add\n  # canon: {\"schema\":1,\"at\":\"2026-12-01T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-12-01T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @cart.add.01\n  Scenario: Adding an item puts it in the cart\n    When the shopper adds an item\n    Then the cart holds that item\n\n  # canon: {\"schema\":1,\"at\":\"2026-12-01T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @cart.add.02\n  Scenario: Adding an item twice raises its quantity\n    When the shopper adds the same item twice\n    Then the cart holds that item with quantity two\n";

/// The `canon-server` binary next to `canon`: both are built for a run that names both packages.
fn server_bin() -> PathBuf {
    let canon = Path::new(env!("CARGO_BIN_EXE_canon"));
    let server = canon.with_file_name("canon-server");
    assert!(
        server.is_file(),
        "{} is not built: run these tests with `cargo test -p canon-server -p canon-cli`",
        server.display()
    );
    server
}

/// A product repository on its default branch, with its `origin` (a bare repository) and a home of its own (git's
/// settings, canon's credentials file), and the remote side.
struct Product {
    remote: Remote,
    home: TempDir,
    origin: PathBuf,
    work: PathBuf,
}

fn text(out: &Output) -> String {
    format!(
        "exit {:?}\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn envelope(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("not one JSON document ({e}): {}", text(out)))
}

fn error_of(out: &Output) -> (i32, String, Option<String>) {
    let document = envelope(out);
    (
        out.status.code().unwrap_or(-1),
        document["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        document["error"]["reason"].as_str().map(str::to_string),
    )
}

impl Product {
    fn new() -> Product {
        let remote = Remote::start(&server_bin());
        let home = tempfile::tempdir().expect("a home");
        let origin = home.path().join("origin.git");
        let work = home.path().join("widget");
        std::fs::write(
            home.path().join(".gitconfig"),
            format!(
                "[user]\n\tname = Dev\n\temail = dev@example.test\n[init]\n\tdefaultBranch = main\n[url \"file://{}\"]\n\tinsteadOf = {PRODUCT}\n[protocol \"file\"]\n\tallow = always\n",
                origin.display()
            ),
        )
        .expect("git settings");
        let product = Product {
            remote,
            home,
            origin,
            work,
        };
        product.git(
            product.home.path(),
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                product.origin.to_str().expect("UTF-8"),
            ],
        );
        product.git(product.home.path(), &["clone", "-q", PRODUCT, "widget"]);
        // the repository as `canon init` and a first evidence record leave it, committed and pushed
        let init = product.canon(&product.work, &["init", "--no-agents-md", "--no-policy"]);
        assert!(init.status.success(), "{}", text(&init));
        std::fs::create_dir_all(product.work.join(".canon/specs/kind=feature/area=cart"))
            .expect("specs");
        std::fs::write(product.work.join(FEATURE), FEATURE_TEXT).expect("the feature");
        let synced = product.canon(&product.work, &["inventory", "sync", "--json"]);
        assert!(synced.status.success(), "{}", text(&synced));
        let gitignore =
            std::fs::read_to_string(product.work.join(".gitignore")).unwrap_or_default();
        std::fs::write(
            product.work.join(".gitignore"),
            format!("target/\n{gitignore}"),
        )
        .expect(".gitignore with a line outside .canon/");
        // evidence names the commit it was taken at: the product is committed first
        product.git(&product.work, &["add", "-A"]);
        product.git(&product.work, &["commit", "-q", "-m", "the product"]);
        let added = product.evidence(&product.work, "cart.add.01", "cargo test cart_add");
        assert!(added.status.success(), "{}", text(&added));
        product.git(&product.work, &["add", "-A"]);
        product.git(&product.work, &["commit", "-q", "-m", "its records"]);
        product.git(&product.work, &["push", "-q", "origin", "main"]);
        product.git(&product.work, &["remote", "set-head", "origin", "main"]);
        product
    }

    fn env(&self, command: &mut Command) {
        let config = self.home.path().join("config");
        command
            .env("HOME", self.home.path())
            .env("XDG_CONFIG_HOME", &config)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0");
        for name in [
            "GITHUB_ACTIONS",
            "CI",
            "GITHUB_HEAD_REF",
            "GITHUB_REF_NAME",
            "GITHUB_REPOSITORY",
            "GITHUB_TOKEN",
            "GITHUB_API_URL",
            "ACTIONS_ID_TOKEN_REQUEST_URL",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
            "CANON_GATE_ADVISORY",
        ] {
            command.env_remove(name);
        }
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command.args(args).current_dir(dir);
        self.env(&mut command);
        let out = command.output().expect("run git");
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn canon_in(
        &self,
        dir: &Path,
        args: &[&str],
        extra: &[(String, String)],
        stdin: Option<&str>,
    ) -> Output {
        let mut command = hermetic::canon();
        command.args(args).current_dir(dir);
        self.env(&mut command);
        command.env("CANON_ACTOR", "impl-agent");
        for (name, value) in extra {
            command.env(name, value);
        }
        match stdin {
            Some(input) => {
                let mut child = command
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("start canon");
                child
                    .stdin
                    .take()
                    .expect("stdin")
                    .write_all(input.as_bytes())
                    .expect("write stdin");
                child.wait_with_output().expect("canon ends")
            }
            None => command.output().expect("run canon"),
        }
    }

    fn canon(&self, dir: &Path, args: &[&str]) -> Output {
        self.canon_in(dir, args, &[], None)
    }

    fn evidence(&self, dir: &Path, scenario: &str, reference: &str) -> Output {
        self.canon(
            dir,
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
                "--json",
            ],
        )
    }

    fn login(&self, token: &str) {
        let out = self.canon_in(
            &self.work,
            &[
                "remote",
                "login",
                "--url",
                &self.remote.server_url,
                "--token-stdin",
                "--json",
            ],
            &[],
            Some(token),
        );
        assert!(out.status.success(), "{}", text(&out));
    }

    /// `canon remote enable` previewed, then committed with the preview's digest: the committed answer.
    fn enable(&self) -> Value {
        let preview = self.canon(
            &self.work,
            &[
                "remote",
                "enable",
                "--url",
                &self.remote.server_url,
                "--json",
            ],
        );
        assert!(preview.status.success(), "{}", text(&preview));
        let digest = envelope(&preview)["data"]["planDigest"]
            .as_str()
            .expect("a planDigest")
            .to_string();
        let done = self.canon(
            &self.work,
            &[
                "remote",
                "enable",
                "--url",
                &self.remote.server_url,
                "--commit",
                "--plan-digest",
                &digest,
                "--json",
            ],
        );
        assert!(done.status.success(), "{}", text(&done));
        envelope(&done)
    }

    /// Merge `branch` into main the way a pull request's merge commit does, and push main.
    fn merge(&self, branch: &str) -> String {
        self.git(&self.work, &["checkout", "-q", "main"]);
        self.git(
            &self.work,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                &format!("Merge {branch}"),
                branch,
            ],
        );
        self.git(&self.work, &["push", "-q", "origin", "main"]);
        self.git(&self.work, &["rev-parse", "HEAD"])
    }

    /// A fresh clone of the product in a CI job's directory, its HEAD detached at `rev`.
    fn ci_clone(&self, name: &str, rev: &str) -> PathBuf {
        let dir = self.home.path().join(name);
        self.git(self.home.path(), &["clone", "-q", PRODUCT, name]);
        self.git(&dir, &["checkout", "-q", "--detach", rev]);
        dir
    }

    /// `(path, blob)` of every file of `rev` in the git repository at `dir`, under `prefix`, without the names in `skip`.
    fn listing(&self, dir: &Path, rev: &str, skip: &[&str]) -> Vec<String> {
        let mut lines: Vec<String> = self
            .git(dir, &["ls-tree", "-r", rev])
            .lines()
            .filter_map(|line| {
                line.split_once('\t').map(|(meta, path)| {
                    (
                        meta.split_whitespace()
                            .nth(2)
                            .unwrap_or_default()
                            .to_string(),
                        path.to_string(),
                    )
                })
            })
            .filter(|(_, path)| !skip.contains(&path.as_str()))
            .map(|(blob, path)| format!("{path} {blob}"))
            .collect();
        lines.sort();
        lines
    }

    /// A clone of the records repository as the instance admin, at `branch`.
    fn records(&self, branch: &str) -> PathBuf {
        let dir = self
            .home
            .path()
            .join(format!("records-{}", remote_env::free_port()));
        let url = format!(
            "{}/{OWNER}/widget.git",
            self.remote.forgejo_url.replacen(
                "http://",
                &format!(
                    "http://forgejo-admin:{}@",
                    std::fs::read_to_string(self.remote.dir.path().join("forgejo-admin.password"))
                        .expect("the admin password")
                        .trim()
                ),
                1
            )
        );
        self.git(
            self.home.path(),
            &[
                "clone",
                "-q",
                "--branch",
                branch,
                &url,
                dir.to_str().expect("UTF-8"),
            ],
        );
        dir
    }

    /// The variables of a CI job of `repository` (see [`remote_env::Github::job_env`]), with a settings directory of the
    /// job's own: a CI runner holds no developer's credentials, only what its `remote exchange` stores.
    fn job_env(
        &self,
        repository: &str,
        head_ref: Option<&str>,
        ref_name: &str,
    ) -> Vec<(String, String)> {
        let mut env = self.remote.github.job_env(repository, head_ref, ref_name);
        env.push((
            "XDG_CONFIG_HOME".into(),
            self.home
                .path()
                .join(format!("ci-config-{}", ref_name.replace('/', "-")))
                .display()
                .to_string(),
        ));
        env
    }

    /// The `info/refs` requests git made to the records repository: `(fetches, pushes)`.
    fn git_requests(&self) -> (usize, usize) {
        let lines = self.remote.git_requests(OWNER, "widget");
        (
            lines
                .iter()
                .filter(|line| line.contains("service=git-upload-pack"))
                .count(),
            lines
                .iter()
                .filter(|line| line.contains("service=git-receive-pack"))
                .count(),
        )
    }
}

/// The run variables `evidence add-all --from-ci` reads besides the job's, for a run on `sha`, and its JUnit report.
fn ci_run(dir: &Path, job: &[(String, String)], sha: &str) -> Vec<(String, String)> {
    std::fs::create_dir_all(dir.join("target/ci")).expect("the report directory");
    std::fs::write(dir.join("target/ci/junit.xml"), r#"<testsuite><testcase name="cart.add.01 adds"/><testcase name="cart.add.02 counts"/></testsuite>"#).expect("the report");
    let mut env = job.to_vec();
    for (name, value) in [
        ("GITHUB_RUN_ID", "7001"),
        ("GITHUB_RUN_ATTEMPT", "1"),
        ("GITHUB_SERVER_URL", "https://github.com"),
        ("GITHUB_SHA", sha),
        ("GITHUB_WORKFLOW", "test"),
        ("GITHUB_JOB", "test"),
    ] {
        env.push((name.to_string(), value.to_string()));
    }
    env
}

const ADD_ALL: [&str; 15] = [
    "evidence",
    "add-all",
    "--project",
    "root",
    "--class",
    "test-run",
    "--ref",
    "cargo test",
    "--role",
    "implementer",
    "--report",
    "junit:target/ci/junit.xml",
    "--from-ci",
    "--actor",
    "ci-bot",
];

fn trailer<'a>(message: &'a str, name: &str) -> Option<&'a str> {
    message
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}: ")))
}

impl Product {
    /// A product logged in as alice, an owner of `acme` (`read:user` for the Owners check, `write:repository` to write).
    fn logged_in() -> Product {
        let product = Product::new();
        let alice = product
            .remote
            .user_token(ALICE, &["read:user", "write:repository"]);
        product.login(&alice);
        product
    }

    /// A product moved to remote mode: enabled, the move merged and pushed, and landed (`import`) by its CI. The work
    /// folder is on main.
    fn in_remote_mode() -> (Product, String) {
        let product = Product::logged_in();
        product.enable();
        let moved = product.merge("canon/enable-remote");
        let landed = product.land(&moved, "ci-move");
        assert!(landed.status.success(), "{}", text(&landed));
        (product, moved)
    }

    /// The default branch's push job of `rev` in a fresh clone: `exchange`, then `land`, as the workflow orders them. The
    /// land's answer.
    fn land(&self, rev: &str, name: &str) -> Output {
        let ci = self.ci_clone(name, rev);
        let job = self.push_job();
        let exchanged = self.canon_in(
            &ci,
            &["remote", "exchange", "--from-ci", "--json"],
            &job,
            None,
        );
        assert!(exchanged.status.success(), "{}", text(&exchanged));
        assert_eq!(
            envelope(&exchanged)["data"]["account"],
            LAND_ACCOUNT,
            "{}",
            text(&exchanged)
        );
        self.canon_in(&ci, &["remote", "land", "--from-ci", "--json"], &job, None)
    }

    /// The job of a push to main, its identity token set on the stand-in.
    fn push_job(&self) -> Vec<(String, String)> {
        self.remote.github.set_job(Job {
            repository: "acme/widget".into(),
            git_ref: "refs/heads/main".into(),
            event_name: "push".into(),
            expires_in: 300,
            audience: None,
        });
        self.job_env("acme/widget", None, "main")
    }

    /// The job of pull request `number` from `head`, its identity token set on the stand-in.
    fn pull_job(&self, number: u32, head: &str) -> Vec<(String, String)> {
        self.remote.github.set_job(Job {
            repository: "acme/widget".into(),
            git_ref: format!("refs/pull/{number}/merge"),
            event_name: "pull_request".into(),
            expires_in: 300,
            audience: None,
        });
        self.job_env("acme/widget", Some(head), &format!("{number}/merge"))
    }

    /// A product commit on the current branch that changes `file` outside `.canon/`, pushed: its sha.
    fn product_change(&self, file: &str, message: &str) -> String {
        std::fs::write(self.work.join(file), format!("{message}\n")).expect("a product change");
        self.git(&self.work, &["add", file]);
        self.git(&self.work, &["commit", "-q", "-m", message]);
        let branch = self.git(&self.work, &["symbolic-ref", "--short", "HEAD"]);
        self.git(&self.work, &["push", "-q", "origin", &branch]);
        self.git(&self.work, &["rev-parse", "HEAD"])
    }

    /// Start `canon <args>` in `dir` without waiting for it.
    fn spawn(&self, dir: &Path, args: &[&str]) -> std::process::Child {
        let mut command = hermetic::canon();
        command
            .args(args)
            .current_dir(dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        self.env(&mut command);
        command.env("CANON_ACTOR", "impl-agent");
        command.spawn().expect("start canon")
    }

    /// The files of the records branch `branch` whose path holds `needle`.
    fn records_files(&self, branch: &str, needle: &str) -> Vec<String> {
        let records = self.records(branch);
        self.listing(&records, "HEAD", &[])
            .into_iter()
            .filter(|line| line.contains(needle))
            .collect()
    }

    /// One commit on the records branch `branch` pushed by `user` with `token` that adds `file`.
    fn push_records_commit(
        &self,
        user: &str,
        token: &str,
        branch: &str,
        file: &str,
        message: &str,
    ) -> Output {
        let dir = self
            .home
            .path()
            .join(format!("by-hand-{}", remote_env::free_port()));
        let url = self.remote.git_url(OWNER, "widget", user, token);
        self.git(
            self.home.path(),
            &[
                "clone",
                "-q",
                "--branch",
                branch,
                &url,
                dir.to_str().expect("UTF-8"),
            ],
        );
        std::fs::write(dir.join(file), format!("{message}\n")).expect("a file");
        self.git(&dir, &["add", file]);
        self.git(&dir, &["commit", "-q", "-m", message]);
        let mut command = Command::new("git");
        command
            .args(["push", "-q", "origin", &format!("HEAD:{branch}")])
            .current_dir(&dir);
        self.env(&mut command);
        command.output().expect("run git push")
    }

    /// The copy's status: empty when it is clean.
    fn copy_status(&self, dir: &Path) -> String {
        self.git(&dir.join(".canon"), &["status", "--porcelain"])
    }
}

/// Forgejo's path of the rule for every records branch (`**`).
const RECORDS_RULE: &str = "/branch_protections/%2A%2A";

/// Take the rule for every records branch away, as an administrator does to delete one: the rule as it was.
fn lift_records_rule(remote: &Remote) -> Value {
    let path = format!("/repos/{OWNER}/widget{RECORDS_RULE}");
    let (status, rule) = remote.admin("GET", &path, None);
    assert_eq!(status, 200, "{rule}");
    let (status, answer) = remote.admin("DELETE", &path, None);
    assert_eq!(status, 204, "{answer}");
    rule
}

fn restore_records_rule(remote: &Remote, rule: &Value) {
    let (status, answer) = remote.admin(
        "POST",
        &format!("/repos/{OWNER}/widget/branch_protections"),
        Some(rule),
    );
    assert_eq!(status, 201, "{answer}");
}

fn violations(out: &Output) -> Vec<Value> {
    let mut found = envelope(out)["data"]["violations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    found.sort_by_key(ToString::to_string);
    found
}

// ── F2: the move to remote mode ──

/// F2: the preview counts the tracked files and makes nothing; the commit fills the records repository file by file with
/// the product's `.canon/`, leaves the work tree clean and the repository in remote mode; after the move is merged the
/// enabling folder gets its deleted copy files back, and a fresh clone writes and runs the gate from acquiring the copy.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_07_enable_moves_the_records_file_by_file_and_a_fresh_clone_works_from_the_copy(
) {
    let product = Product::logged_in();
    let tracked = product
        .git(&product.work, &["ls-files", "--", ".canon"])
        .lines()
        .count();
    let gitignore_before = std::fs::read(product.work.join(".gitignore")).expect(".gitignore");
    let head = product.git(&product.work, &["rev-parse", "HEAD"]);

    let preview = product.canon(
        &product.work,
        &[
            "remote",
            "enable",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert!(preview.status.success(), "{}", text(&preview));
    assert_eq!(
        envelope(&preview)["data"]["files"],
        tracked,
        "{}",
        text(&preview)
    );
    assert!(
        product.remote.records_repo(OWNER, "widget").is_none(),
        "a preview makes nothing"
    );

    // the product's hooks refuse every commit (a commit-msg rule canon's subject does not meet): the move's commit is canon's own
    let hooks = product.work.join(".git/hooks");
    for hook in ["pre-commit", "commit-msg"] {
        std::fs::write(hooks.join(hook), "#!/bin/sh\nexit 1\n").expect("a hook");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(hooks.join(hook), std::fs::Permissions::from_mode(0o755))
                .expect("an executable hook");
        }
    }
    let enabled = product.enable();
    assert_eq!(
        enabled["data"]["branch"], "canon/enable-remote",
        "{enabled}"
    );
    for hook in ["pre-commit", "commit-msg"] {
        std::fs::remove_file(hooks.join(hook)).expect("the hook goes");
    }
    let records = product.records("main");
    assert_eq!(
        product.listing(&records, "HEAD", &["canon-layout.json", ".gitignore"]),
        product.listing(&product.work, &format!("{head}:.canon"), &[".gitignore"]),
        "the records repository holds the product's .canon/ file by file"
    );
    assert_eq!(
        product.git(&product.work, &["status", "--porcelain"]),
        "",
        "the move leaves the work tree clean"
    );
    let status = product.canon(&product.work, &["status", "--json"]);
    assert_eq!(
        envelope(&status)["data"]["storage"]["mode"],
        "remote",
        "{}",
        text(&status)
    );
    let enable_commit = product.git(&product.work, &["log", "-1", "--format=%B"]);
    assert_eq!(
        trailer(&enable_commit, "Canon-Op"),
        Some("enable"),
        "{enable_commit}"
    );
    assert_ne!(
        std::fs::read(product.work.join(".gitignore")).expect(".gitignore"),
        gitignore_before,
        "the enable branch rewrites .gitignore"
    );

    // the merge of the move deletes the tracked .canon/ files in this folder; the next command gives the copy them back
    product.merge("canon/enable-remote");
    let read = product.canon(&product.work, &["status", "--json"]);
    assert!(read.status.success(), "{}", text(&read));
    assert_eq!(
        product.copy_status(&product.work),
        "",
        "the copy is clean again"
    );
    let got = product.canon(&product.work, &["remote", "get", "--json"]);
    let got = envelope(&got);
    assert_eq!(
        (
            got["data"]["mode"].as_str(),
            got["data"]["url"].as_str(),
            got["data"]["recordsBranch"].as_str()
        ),
        (
            Some("remote"),
            Some(product.remote.server_url.as_str()),
            Some("main")
        ),
        "{got}"
    );

    // a clone made after the move: its first write makes the copy, and the gate reads it
    product.git(
        product.home.path(),
        &["clone", "-q", PRODUCT, "widget-fresh"],
    );
    let fresh = product.home.path().join("widget-fresh");
    product.git(&fresh, &["checkout", "-q", "-b", "fresh-work"]);
    let written = product.evidence(&fresh, "cart.add.02", "cargo test in a fresh clone");
    assert!(written.status.success(), "{}", text(&written));
    assert_eq!(
        envelope(&written)["meta"]["x-canon"]["remote"]["pushed"],
        true,
        "{}",
        text(&written)
    );
    let gate = product.canon(&fresh, &["gate", "check", "--json"]);
    assert!(gate.status.success(), "{}", text(&gate));
}

/// F2 refusals: a work tree that is not clean, a preview whose product HEAD moved, and a records repository that already
/// holds other records; each makes nothing.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_08_enable_refuses_a_dirty_tree_a_stale_plan_and_a_repository_with_records() {
    let product = Product::logged_in();
    std::fs::write(product.work.join("README.md"), "unsaved\n").expect("a dirty file");
    let dirty = product.canon(
        &product.work,
        &[
            "remote",
            "enable",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert_eq!(
        error_of(&dirty).1,
        "REMOTE_WORKTREE_CONFLICT",
        "{}",
        text(&dirty)
    );
    std::fs::remove_file(product.work.join("README.md")).expect("clean again");

    let stale = product.canon(
        &product.work,
        &[
            "remote",
            "enable",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    let stale_digest = envelope(&stale)["data"]["planDigest"]
        .as_str()
        .expect("a planDigest")
        .to_string();
    product.git(
        &product.work,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "a commit after the preview",
        ],
    );
    product.git(&product.work, &["push", "-q", "origin", "main"]);
    let refused = product.canon(
        &product.work,
        &[
            "remote",
            "enable",
            "--url",
            &product.remote.server_url,
            "--commit",
            "--plan-digest",
            &stale_digest,
            "--json",
        ],
    );
    assert_eq!(error_of(&refused).1, "PLAN_STALE", "{}", text(&refused));
    assert!(
        product.remote.records_repo(OWNER, "widget").is_none(),
        "a stale plan makes nothing"
    );

    // someone made the records repository and landed a commit on it: the move does not write over it
    let alice = product
        .remote
        .user_token(ALICE, &["read:user", "write:repository"]);
    let (status, made) = product.remote.call(
        "POST",
        "/tokens",
        &[("Forgejo-Token", &alice)],
        Some(&json!({"repository": "acme:widget", "defaultBranch": "main"})),
    );
    assert_eq!(status, 201, "{made}");
    let pushed = product.push_records_commit(
        LAND_ACCOUNT,
        made["data"]["token"].as_str().expect("a token"),
        "main",
        "other.md",
        "other records",
    );
    assert!(pushed.status.success(), "{}", text(&pushed));
    let tip = product.remote.tip(OWNER, "widget", "main").expect("main");
    let preview = product.canon(
        &product.work,
        &[
            "remote",
            "enable",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    let digest = envelope(&preview)["data"]["planDigest"]
        .as_str()
        .expect("a planDigest")
        .to_string();
    let conflict = product.canon(
        &product.work,
        &[
            "remote",
            "enable",
            "--url",
            &product.remote.server_url,
            "--commit",
            "--plan-digest",
            &digest,
            "--json",
        ],
    );
    assert_eq!(
        error_of(&conflict).1,
        "REPOSITORY_CONFLICT",
        "{}",
        text(&conflict)
    );
    assert_eq!(
        product.remote.tip(OWNER, "widget", "main").expect("main"),
        tip,
        "the records are untouched"
    );
    assert_eq!(
        product.git(&product.work, &["status", "--porcelain"]),
        "",
        "the product is untouched"
    );
    assert!(
        !product
            .git(&product.work, &["branch", "--list", "canon/enable-remote"])
            .contains("enable-remote"),
        "no move branch"
    );
}

/// F2: a move stopped after its push is run again: the server already holds the same enable commit, so the run pushes
/// nothing and finishes the same way.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_09_enable_run_again_after_its_push_goes_on_without_pushing() {
    let product = Product::logged_in();
    product.enable();
    let records_tip = product.remote.tip(OWNER, "widget", "main").expect("main");
    let listing = product.listing(&product.work, "canon/enable-remote", &[]);
    // the product as a run killed right after its push leaves it: no move branch, no copy
    product.git(&product.work, &["checkout", "-q", "main"]);
    product.git(
        &product.work,
        &["branch", "-q", "-D", "canon/enable-remote"],
    );
    std::fs::remove_dir_all(product.work.join(".canon/.git")).expect("drop the copy");
    product.git(&product.work, &["checkout", "-q", "--", "."]);
    // and none of the files the copy writes out (the records' `.gitignore` and layout file)
    product.git(&product.work, &["clean", "-q", "-f", "--", ".canon"]);
    let (_, pushes_before) = product.git_requests();
    let again = product.enable();
    assert_eq!(again["data"]["branch"], "canon/enable-remote", "{again}");
    assert_eq!(
        product.git_requests().1,
        pushes_before,
        "the second run pushes nothing"
    );
    assert_eq!(
        product.remote.tip(OWNER, "widget", "main").expect("main"),
        records_tip
    );
    assert_eq!(
        product.listing(&product.work, "canon/enable-remote", &[]),
        listing,
        "the same move"
    );
}

/// F2: a pull request merged in local mode between the move and its merge reaches the records through the `import` land
/// commit; a branch open across the move gets its records branch from `remote sync --adopt`, and `.canon/` leaves its index.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_10_local_merges_before_the_move_are_imported_and_an_open_branch_is_adopted() {
    let product = Product::logged_in();
    product.git(&product.work, &["checkout", "-q", "-b", "open"]);
    let open = product.evidence(&product.work, "cart.add.02", "work on an open branch");
    assert!(open.status.success(), "{}", text(&open));
    product.git(&product.work, &["add", "-A"]);
    product.git(
        &product.work,
        &["commit", "-q", "-m", "records of the open branch"],
    );
    let open_tip = product.git(&product.work, &["rev-parse", "HEAD"]);
    product.git(&product.work, &["checkout", "-q", "main"]);
    product.enable();

    // another clone, still in local mode, merges a record into main before the move is merged
    product.git(product.home.path(), &["clone", "-q", PRODUCT, "widget-2"]);
    let other = product.home.path().join("widget-2");
    let meanwhile = product.evidence(&other, "cart.add.01", "merged in local mode");
    assert!(meanwhile.status.success(), "{}", text(&meanwhile));
    product.git(&other, &["add", "-A"]);
    product.git(
        &other,
        &["commit", "-q", "-m", "a record merged in local mode"],
    );
    product.git(&other, &["push", "-q", "origin", "main"]);

    // the move's merge keeps no tracked .canon/ file
    product.git(&product.work, &["checkout", "-q", "main"]);
    product.git(
        &product.work,
        &["pull", "-q", "--ff-only", "origin", "main"],
    );
    let mut merge = Command::new("git");
    merge
        .args([
            "merge",
            "-q",
            "--no-ff",
            "--no-commit",
            "canon/enable-remote",
        ])
        .current_dir(&product.work);
    product.env(&mut merge);
    let _ = merge.output().expect("run git merge");
    product.git(
        &product.work,
        &["rm", "-r", "-q", "--cached", "--ignore-unmatch", ".canon"],
    );
    product.git(
        &product.work,
        &["commit", "-q", "-m", "Merge canon/enable-remote"],
    );
    product.git(&product.work, &["push", "-q", "origin", "main"]);
    let moved = product.git(&product.work, &["rev-parse", "HEAD"]);
    let landed = product.land(&moved, "ci-move");
    assert!(landed.status.success(), "{}", text(&landed));
    assert_eq!(
        envelope(&landed)["data"]["shape"],
        "import",
        "{}",
        text(&landed)
    );
    assert_eq!(
        product.records_files("main", "cart.add.01").len(),
        2,
        "the record merged in local mode is in the records"
    );

    // the open branch takes in main, the deletions win, and its records become its records branch
    product.git(&product.work, &["checkout", "-q", "open"]);
    let mut merge = Command::new("git");
    merge
        .args(["merge", "-q", "--no-edit", "main"])
        .current_dir(&product.work);
    product.env(&mut merge);
    let merged = merge.output().expect("run git merge");
    if !merged.status.success() {
        for path in product
            .git(&product.work, &["diff", "--name-only", "--diff-filter=U"])
            .lines()
        {
            product.git(&product.work, &["rm", "-q", "--cached", "--", path]);
        }
        product.git(&product.work, &["commit", "-q", "--no-edit"]);
    }
    let adopted = product.canon(
        &product.work,
        &["remote", "sync", "--adopt", &open_tip, "--json"],
    );
    assert!(adopted.status.success(), "{}", text(&adopted));
    assert!(
        product
            .remote
            .branches(OWNER, "widget")
            .contains(&"open".to_string()),
        "the records branch open"
    );
    assert_eq!(
        product.records_files("open", "cart.add.02").len(),
        1,
        "the open branch's record is on its records branch"
    );
    assert_eq!(
        product.git(&product.work, &["ls-files", "--", ".canon"]),
        "",
        ".canon/ left the product index"
    );
}

// ── F3: writes ──

/// F3: a write on a product branch is one commit with its trailers on the records branch of the same name, one fetch
/// and one push; the same write again is `unchanged`; a batch is one commit; two writers on one branch both land.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_11_a_write_is_one_commit_with_one_fetch_and_one_push_and_concurrent_writers_both_land(
) {
    let (product, _) = Product::in_remote_mode();
    product.git(&product.work, &["checkout", "-q", "-b", "feature"]);
    let default_tip = product
        .remote
        .tip(OWNER, "widget", "main")
        .expect("the default branch");
    let before = product.git_requests();
    let written = product.evidence(&product.work, "cart.add.02", "cargo test twice");
    assert!(written.status.success(), "{}", text(&written));
    let remote_meta = envelope(&written)["meta"]["x-canon"]["remote"].clone();
    assert_eq!(
        (
            remote_meta["branch"].as_str(),
            remote_meta["pushed"].as_bool()
        ),
        (Some("feature"), Some(true)),
        "{remote_meta}"
    );
    let (after_fetches, after_pushes) = product.git_requests();
    assert_eq!(
        (after_fetches - before.0, after_pushes - before.1),
        (1, 1),
        "one fetch and one push"
    );
    let (tip, message) = product
        .remote
        .tip(OWNER, "widget", "feature")
        .expect("the records branch feature");
    assert_eq!(Some(tip.as_str()), remote_meta["commit"].as_str());
    assert_eq!(trailer(&message, "Canon-Op"), Some("write"), "{message}");
    assert_eq!(
        trailer(&message, "Canon-Product-Ref"),
        Some("refs/heads/feature"),
        "{message}"
    );
    assert_eq!(
        trailer(&message, "Canon-Product-Rev"),
        Some(format!("git:{}", product.git(&product.work, &["rev-parse", "HEAD"])).as_str()),
        "{message}"
    );
    assert_eq!(trailer(&message, "Canon-Layout"), Some("1"), "{message}");
    assert_eq!(
        product.remote.tip(OWNER, "widget", "main").expect("main"),
        default_tip,
        "the default branch is untouched"
    );

    let again = product.evidence(&product.work, "cart.add.02", "cargo test twice");
    assert!(again.status.success(), "{}", text(&again));
    assert_eq!(
        envelope(&again)["meta"]["x-canon"]["remote"]["pushed"],
        false,
        "{}",
        text(&again)
    );
    assert_eq!(
        product
            .remote
            .tip(OWNER, "widget", "feature")
            .expect("feature")
            .0,
        tip
    );

    let batch = json!([
        {"scenario": "cart.add.01", "project": "root", "class": "test-run", "ref": "batch one", "role": "implementer"},
        {"scenario": "cart.add.02", "project": "root", "class": "test-run", "ref": "batch two", "role": "implementer"},
    ]);
    let batched = product.canon_in(
        &product.work,
        &["evidence", "add", "--input", "-", "--json"],
        &[],
        Some(&batch.to_string()),
    );
    assert!(batched.status.success(), "{}", text(&batched));
    let records = product.records("feature");
    assert_eq!(
        product.git(&records, &["rev-parse", "HEAD^"]),
        tip,
        "the two elements are one commit on top of the last write"
    );

    // a second folder on the same branch; both write at once and both records land
    product.git(&product.work, &["push", "-q", "origin", "feature"]);
    product.git(
        product.home.path(),
        &["clone", "-q", "--branch", "feature", PRODUCT, "widget-2"],
    );
    let other = product.home.path().join("widget-2");
    let before = product.records_files("feature", "cart.add.01").len();
    let first = product.spawn(
        &product.work,
        &[
            "evidence",
            "add",
            "--scenario",
            "cart.add.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "writer one",
            "--role",
            "implementer",
            "--json",
        ],
    );
    let second = product.spawn(
        &other,
        &[
            "evidence",
            "add",
            "--scenario",
            "cart.add.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "writer two",
            "--role",
            "implementer",
            "--json",
        ],
    );
    for child in [first, second] {
        let out = child.wait_with_output().expect("canon ends");
        assert!(out.status.success(), "{}", text(&out));
    }
    assert_eq!(
        product.records_files("feature", "cart.add.01").len(),
        before + 2,
        "both writers' records are on the branch"
    );
}

/// A batch whose work moved on the server meanwhile runs again as a whole, in a new process for its items.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn a_remote_batch_runs_again_when_the_server_moved() {
    let (product, _) = Product::in_remote_mode();
    product.git(&product.work, &["checkout", "-q", "-b", "feature"]);
    let written = product.evidence(&product.work, "cart.add.02", "first");
    assert!(written.status.success(), "{}", text(&written));
    product.git(&product.work, &["push", "-q", "origin", "feature"]);
    product.git(
        product.home.path(),
        &["clone", "-q", "--branch", "feature", PRODUCT, "widget-2"],
    );
    let other = product.home.path().join("widget-2");
    let once = product.home.path().join("once");
    let before = product.records_files("feature", "cart.add.01").len();
    // another writer lands between the batch's items and its push
    let script = format!(
        "if [ ! -e '{once}' ]; then : > '{once}'; cd '{other}' && '{canon}' evidence add --scenario cart.add.01 --project root --class test-run --ref theirs --role implementer --json; fi",
        once = once.display(),
        other = other.display(),
        canon = Path::new(hermetic::canon().get_program()).display(),
    );
    let batch = json!([
        {"scenario": "cart.add.01", "project": "root", "class": "test-run", "ref": "batch one", "role": "implementer"},
        {"scenario": "cart.add.02", "project": "root", "class": "test-run", "ref": "batch two", "role": "implementer"},
    ]);
    let batched = product.canon_in(
        &product.work,
        &["evidence", "add", "--input", "-", "--json"],
        &[("CANON_TEST_REMOTE_BEFORE_PUSH".to_string(), script)],
        Some(&batch.to_string()),
    );
    assert!(batched.status.success(), "{}", text(&batched));
    assert!(once.exists(), "the other writer ran");
    let answer = envelope(&batched);
    for item in answer["data"]["items"].as_array().expect("items") {
        assert_eq!(item["status"], "written", "{answer}");
    }
    assert_eq!(
        product.records_files("feature", "cart.add.01").len(),
        before + 2,
        "both writers' records are on the branch"
    );
}

/// F3 refusals: the default branch before any request; the records host down (the copy unchanged, the gate refused, the
/// pre-commit hook advisory only by choice); the operations remote mode does not do; a detached HEAD; a fetch refused
/// (`REMOTE_DENIED`), a push refused (`REMOTE_PUSH_FAILED`/`DENIED`), and no credential.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_12_writes_are_refused_on_the_default_branch_offline_detached_and_without_access(
) {
    let (mut product, _) = Product::in_remote_mode();
    let before = product.git_requests();
    let refused = product.evidence(&product.work, "cart.add.02", "cargo test twice");
    assert_eq!(
        error_of(&refused),
        (
            2,
            "REMOTE_BRANCH_DENIED".into(),
            Some("DEFAULT_BRANCH".into())
        ),
        "{}",
        text(&refused)
    );
    assert_eq!(product.git_requests(), before, "nothing reached the server");

    product.git(&product.work, &["checkout", "-q", "-b", "feature"]);
    let written = product.evidence(&product.work, "cart.add.02", "a first write");
    assert!(written.status.success(), "{}", text(&written));
    let copy_head = product.git(&product.work.join(".canon"), &["rev-parse", "HEAD"]);
    product.remote.stop_forgejo();
    let down = product.evidence(&product.work, "cart.add.01", "while the server is down");
    assert_eq!(error_of(&down).1, "REMOTE_UNAVAILABLE", "{}", text(&down));
    assert_eq!(
        product.git(&product.work.join(".canon"), &["rev-parse", "HEAD"]),
        copy_head
    );
    assert_eq!(
        product.copy_status(&product.work),
        "",
        "no file of the copy changed"
    );
    let gate = product.canon(&product.work, &["gate", "check", "--json"]);
    assert_eq!(error_of(&gate).1, "REMOTE_UNAVAILABLE", "{}", text(&gate));
    let hook = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../canon-gate/scripts/canon-gate-pre-commit.sh");
    let bin = Path::new(env!("CARGO_BIN_EXE_canon"))
        .parent()
        .expect("the binary's directory")
        .to_path_buf();
    for (advisory, passes) in [("1", true), ("0", false)] {
        let mut command = Command::new("sh");
        command.arg(&hook).current_dir(&product.work);
        product.env(&mut command);
        hermetic::scrub(&mut command);
        command
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env("CANON_GATE_ADVISORY", advisory);
        let out = command.output().expect("run the hook");
        assert_eq!(
            out.status.success(),
            passes,
            "CANON_GATE_ADVISORY={advisory}: {}",
            text(&out)
        );
        if !passes {
            assert!(text(&out).contains("REMOTE_UNAVAILABLE"), "{}", text(&out));
        }
    }
    product.remote.start_forgejo();

    for args in [
        &["migrate", "--json"][..],
        &[
            "purge",
            "--kind",
            "run",
            "--before",
            "2020-01-01T00:00:00Z",
            "--json",
        ][..],
        &["ledger", "compact", "--json"][..],
        &["artifacts", "prune", "--json"][..],
        &["migrate-revert", "--json"][..],
        &["ingest-records", "--watch", "--json"][..],
    ] {
        let out = product.canon(&product.work, args);
        assert_eq!(
            error_of(&out).1,
            "REMOTE_OPERATION_UNSUPPORTED",
            "{args:?}: {}",
            text(&out)
        );
    }
    assert_eq!(product.copy_status(&product.work), "");
    product.git(&product.work, &["checkout", "-q", "--detach", "feature"]);
    let detached = product.evidence(&product.work, "cart.add.01", "detached");
    assert_eq!(
        error_of(&detached).1,
        "REMOTE_BRANCH_REQUIRED",
        "{}",
        text(&detached)
    );
    product.git(&product.work, &["checkout", "-q", "feature"]);

    // canon.yaml naming another git host than the server's: refused before any git request, nothing sent to that host
    let decoy = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener for the other host");
    decoy.set_nonblocking(true).expect("non-blocking");
    let other = format!("http://{}", decoy.local_addr().expect("its address"));
    product.git(
        product.home.path(),
        &["clone", "-q", PRODUCT, "widget-other-host"],
    );
    let clone = product.home.path().join("widget-other-host");
    product.git(&clone, &["checkout", "-q", "-b", "other-host"]);
    let yaml = std::fs::read_to_string(clone.join("canon.yaml")).expect("canon.yaml");
    let url_line = format!("  url: {}\n", product.remote.server_url);
    assert!(yaml.contains(&url_line), "{yaml}");
    std::fs::write(
        clone.join("canon.yaml"),
        yaml.replace(&url_line, &format!("{url_line}  git: {other}\n")),
    )
    .expect("remote.git");
    let mismatch = product.evidence(
        &clone,
        "cart.add.01",
        "a remote.git the server does not name",
    );
    assert_eq!(
        error_of(&mismatch),
        (2, "CONFIG_INVALID".into(), Some("STORAGE".into())),
        "{}",
        text(&mismatch)
    );
    let refusal = envelope(&mismatch);
    let message = refusal["error"]["message"].as_str().unwrap_or_default();
    let server_git = product.git(
        &product.work.join(".canon"),
        &["config", "--get", "remote.origin.url"],
    );
    // a URL can carry a credential: neither is repeated (0.52, ATIP-0006@2.0 1.1)
    assert!(
        !message.contains(&other)
            && !message.contains(&server_git)
            && refusal["error"].get("received").is_none(),
        "no URL is named: {refusal}"
    );
    let next = &refusal["meta"]["next"][0];
    assert_eq!(next["operation"], "remote.check", "{refusal}");
    assert!(
        next["reason"]
            .as_str()
            .unwrap_or_default()
            .starts_with("remove `remote.git` from canon.yaml"),
        "{refusal}"
    );
    assert!(
        refusal["error"]["hint"]
            .to_string()
            .contains("remove `remote.git` from canon.yaml"),
        "{refusal}"
    );
    assert!(
        matches!(decoy.accept(), Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock),
        "a request reached the other host"
    );
    assert!(!clone.join(".canon/.git").exists(), "no copy was made");

    // the stored token deleted on Forgejo: the fetch is refused
    product.remote.revoke_tokens(ALICE);
    let denied = product.evidence(&product.work, "cart.add.01", "a token that is gone");
    assert_eq!(
        (error_of(&denied).0, error_of(&denied).1),
        (2, "REMOTE_DENIED".into()),
        "{}",
        text(&denied)
    );
    // a token that reads and does not write: the fetch works, the push is refused and not tried again
    let reader = product.remote.user_token(ALICE, &["read:repository"]);
    product.login(&reader);
    let (_, pushes) = product.git_requests();
    let read_only = product.evidence(&product.work, "cart.add.01", "a reader writes");
    assert_eq!(
        error_of(&read_only),
        (1, "REMOTE_PUSH_FAILED".into(), Some("DENIED".into())),
        "{}",
        text(&read_only)
    );
    assert_eq!(
        product.git_requests().1,
        pushes + 1,
        "one push, not retried"
    );
    // `remote check` says the same before any write: the push check fails, the others pass
    let checked = product.canon(&product.work, &["remote", "check", "--json"]);
    assert!(
        checked.status.success(),
        "a report, not a refusal: {}",
        text(&checked)
    );
    let report = envelope(&checked);
    assert_eq!(report["data"]["ok"], false, "{}", text(&checked));
    let failing: Vec<&str> = report["data"]["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|check| check["ok"] == false)
        .filter_map(|check| check["name"].as_str())
        .collect();
    assert_eq!(failing, ["push"], "{}", text(&checked));

    // a login is refused without a token on stdin or with a URL that names no server, and keeps what it kept
    let empty = product.canon_in(
        &product.work,
        &[
            "remote",
            "login",
            "--url",
            &product.remote.server_url,
            "--token-stdin",
            "--json",
        ],
        &[],
        Some(""),
    );
    assert_eq!(
        error_of(&empty),
        (2, "INPUT_INVALID".into(), Some("INVALID_VALUE".into())),
        "{}",
        text(&empty)
    );
    let no_server = product.canon_in(
        &product.work,
        &[
            "remote",
            "login",
            "--url",
            "canon.example.com",
            "--token-stdin",
            "--json",
        ],
        &[],
        Some(&reader),
    );
    assert_eq!(
        error_of(&no_server).1,
        "INPUT_INVALID",
        "{}",
        text(&no_server)
    );
    let logout = product.canon(
        &product.work,
        &["remote", "logout", "--url", "canon.example.com", "--json"],
    );
    assert_eq!(error_of(&logout).1, "INPUT_INVALID", "{}", text(&logout));
    // outside a CI job there is no identity to exchange
    let mut command = hermetic::canon();
    command
        .args(["remote", "exchange", "--from-ci", "--json"])
        .current_dir(&product.work);
    product.env(&mut command);
    command
        .env_remove("ACTIONS_ID_TOKEN_REQUEST_URL")
        .env_remove("ACTIONS_ID_TOKEN_REQUEST_TOKEN");
    let exchange = command.output().expect("run canon");
    assert_eq!(
        error_of(&exchange).1,
        "REMOTE_CREDENTIAL_REQUIRED",
        "{}",
        text(&exchange)
    );

    let out = product.canon(
        &product.work,
        &[
            "remote",
            "logout",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let no_credential = product.evidence(&product.work, "cart.add.01", "no credential");
    assert_eq!(
        error_of(&no_credential).1,
        "REMOTE_CREDENTIAL_REQUIRED",
        "{}",
        text(&no_credential)
    );
}

/// F3: `storage.mode: remote` without the `remote:` block is a configuration error, before any request.
#[test]
fn remote_release051_13_remote_mode_without_its_remote_block_is_config_invalid() {
    let dir = tempfile::tempdir().expect("a repository");
    let run = |args: &[&str]| {
        let mut command = hermetic::canon();
        command
            .args(args)
            .current_dir(dir.path())
            .env("CANON_ACTOR", "impl-agent")
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path().join("config"));
        command.output().expect("run canon")
    };
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.test"])
            .args(args)
            .current_dir(dir.path())
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    let init = run(&["init", "--no-agents-md", "--no-policy"]);
    assert!(init.status.success(), "{}", text(&init));
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    // canon.yaml with its `storage:` block saying `mode: remote`, and no `remote:` block
    let config = std::fs::read_to_string(dir.path().join("canon.yaml")).expect("canon.yaml");
    let mut kept = Vec::new();
    let mut in_storage = false;
    for line in config.lines() {
        if !line.starts_with(' ') && !line.is_empty() {
            in_storage = line.starts_with("storage:");
        }
        if !in_storage {
            kept.push(line);
        }
    }
    std::fs::write(
        dir.path().join("canon.yaml"),
        format!("{}\nstorage:\n  mode: remote\n", kept.join("\n")),
    )
    .expect("remote mode without remote:");
    for args in [
        &["status", "--json"][..],
        &[
            "evidence",
            "add",
            "--scenario",
            "cart.add.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "x",
            "--role",
            "implementer",
            "--json",
        ][..],
        &["remote", "get", "--json"][..],
    ] {
        let out = run(args);
        assert_eq!(
            error_of(&out).1,
            "CONFIG_INVALID",
            "{args:?}: {}",
            text(&out)
        );
    }
}

// ── F4: branches, sync, publish ──

/// F4: a branch's records stay on its records branch; `remote sync` takes in the default branch's new land commits once;
/// a file changed by hand is one `remote publish` commit, and a second publish has nothing to send.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_14_sync_takes_in_land_commits_once_and_publish_sends_a_hand_edit_once() {
    let (product, _) = Product::in_remote_mode();
    product.git(&product.work, &["checkout", "-q", "-b", "feature"]);
    let mine = product.evidence(&product.work, "cart.add.02", "mine");
    assert!(mine.status.success(), "{}", text(&mine));
    assert!(
        product.records_files("main", "cart.add.02").is_empty(),
        "the default branch does not hold the branch's records"
    );
    product.git(&product.work, &["checkout", "-q", "-b", "other", "main"]);
    let theirs = product.evidence(&product.work, "cart.add.01", "theirs");
    assert!(theirs.status.success(), "{}", text(&theirs));
    product.git(
        &product.work,
        &["commit", "-q", "--allow-empty", "-m", "other's change"],
    );
    let merged = product.merge("other");
    product.remote.github.set_pull(&merged, "other");
    let landed = product.land(&merged, "ci-other");
    assert!(landed.status.success(), "{}", text(&landed));

    product.git(&product.work, &["checkout", "-q", "feature"]);
    product.git(&product.work, &["merge", "-q", "--no-edit", "main"]);
    let synced = product.canon(&product.work, &["remote", "sync", "--json"]);
    assert!(synced.status.success(), "{}", text(&synced));
    assert_ne!(
        envelope(&synced)["data"]["unchanged"],
        true,
        "{}",
        text(&synced)
    );
    let (_, message) = product
        .remote
        .tip(OWNER, "widget", "feature")
        .expect("feature");
    assert_eq!(trailer(&message, "Canon-Op"), Some("sync"), "{message}");
    let again = product.canon(&product.work, &["remote", "sync", "--json"]);
    assert_eq!(
        envelope(&again)["data"]["unchanged"],
        true,
        "{}",
        text(&again)
    );

    std::fs::write(
        product.work.join(".canon/notes.md"),
        "a note written by hand\n",
    )
    .expect("a hand edit");
    let published = product.canon(&product.work, &["remote", "publish", "--json"]);
    assert!(published.status.success(), "{}", text(&published));
    let (_, message) = product
        .remote
        .tip(OWNER, "widget", "feature")
        .expect("feature");
    assert_eq!(trailer(&message, "Canon-Op"), Some("publish"), "{message}");
    let again = product.canon(&product.work, &["remote", "publish", "--json"]);
    assert_eq!(
        envelope(&again)["data"]["unchanged"],
        true,
        "{}",
        text(&again)
    );
}

/// F4 refusals: writes from the reserved product branches; a draft that a sync or a branch switch would overwrite stops
/// it, and the draft stays.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_15_reserved_branches_are_refused_and_a_draft_stops_the_update_that_would_overwrite_it(
) {
    let product = Product::logged_in();
    product.enable();
    let on_move = product.evidence(&product.work, "cart.add.01", "on the move's branch");
    assert_eq!(
        error_of(&on_move),
        (2, "REMOTE_BRANCH_DENIED".into(), Some("RESERVED".into())),
        "{}",
        text(&on_move)
    );
    let moved = product.merge("canon/enable-remote");
    let landed = product.land(&moved, "ci-move");
    assert!(landed.status.success(), "{}", text(&landed));
    product.git(&product.work, &["checkout", "-q", "-b", "progress/x"]);
    let reserved = product.evidence(&product.work, "cart.add.01", "reserved");
    assert_eq!(
        error_of(&reserved),
        (2, "REMOTE_BRANCH_DENIED".into(), Some("RESERVED".into())),
        "{}",
        text(&reserved)
    );

    product.git(&product.work, &["checkout", "-q", "-b", "feature", "main"]);
    std::fs::write(product.work.join(".canon/notes.md"), "mine\n").expect("a hand edit");
    let published = product.canon(&product.work, &["remote", "publish", "--json"]);
    assert!(published.status.success(), "{}", text(&published));
    product.git(&product.work, &["push", "-q", "origin", "feature"]);
    // another folder publishes its own version of the file
    product.git(
        product.home.path(),
        &["clone", "-q", "--branch", "feature", PRODUCT, "widget-2"],
    );
    let other = product.home.path().join("widget-2");
    let made = product.canon(&other, &["remote", "sync", "--json"]);
    assert!(made.status.success(), "{}", text(&made));
    std::fs::write(other.join(".canon/notes.md"), "their version\n").expect("their edit");
    let theirs = product.canon(&other, &["remote", "publish", "--json"]);
    assert!(theirs.status.success(), "{}", text(&theirs));
    std::fs::write(
        product.work.join(".canon/notes.md"),
        "my unpublished version\n",
    )
    .expect("my draft");
    let stopped = product.canon(&product.work, &["remote", "sync", "--json"]);
    assert_eq!(
        error_of(&stopped).1,
        "REMOTE_DRAFT_CONFLICT",
        "{}",
        text(&stopped)
    );
    assert_eq!(
        std::fs::read_to_string(product.work.join(".canon/notes.md")).expect("the draft"),
        "my unpublished version\n",
        "the draft is not overwritten"
    );
    // a switch to a branch whose records lack the file stops the same way
    product.git(
        &product.work,
        &["checkout", "-q", "-b", "elsewhere", "main"],
    );
    let switched = product.canon(&product.work, &["status", "--json"]);
    assert_eq!(
        error_of(&switched).1,
        "REMOTE_DRAFT_CONFLICT",
        "{}",
        text(&switched)
    );
    assert_eq!(
        std::fs::read_to_string(product.work.join(".canon/notes.md")).expect("the draft"),
        "my unpublished version\n"
    );
}

// ── F5: CI ──

/// F5: `remote exchange` gives the land account only to a push on the default branch; a pull request's CI reads and writes
/// the records of its head branch; a developer's gate does not ask for the land; the gate's verdict in remote mode is the
/// local one; the default branch's workflow (`exchange`, `land`, `gate check`) passes; `remote check` names its checks.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_16_ci_exchanges_by_the_rules_reads_its_branch_and_the_default_branch_workflow_passes(
) {
    let product = Product::logged_in();
    let local_gate = product.canon(&product.work, &["gate", "check", "--json"]);
    product.enable();
    let moved = product.merge("canon/enable-remote");
    // before the land, a developer's gate does not run remote_land
    let developer = product.canon(&product.work, &["gate", "check", "--json"]);
    assert_eq!(
        developer.status.success(),
        local_gate.status.success(),
        "{}",
        text(&developer)
    );
    assert_eq!(
        violations(&developer),
        violations(&local_gate),
        "the same records give the same verdict in both modes"
    );

    let ci = product.ci_clone("ci-main", &moved);
    let job = product.push_job();
    let exchanged = product.canon_in(
        &ci,
        &["remote", "exchange", "--from-ci", "--json"],
        &job,
        None,
    );
    assert!(
        exchanged.status.success(),
        "the first command of a fresh CI job: {}",
        text(&exchanged)
    );
    assert_eq!(
        envelope(&exchanged)["data"]["account"],
        LAND_ACCOUNT,
        "{}",
        text(&exchanged)
    );
    let landed = product.canon_in(&ci, &["remote", "land", "--from-ci", "--json"], &job, None);
    assert!(landed.status.success(), "{}", text(&landed));
    let gate = product.canon_in(&ci, &["gate", "check", "--from-ci", "--json"], &job, None);
    assert!(gate.status.success(), "{}", text(&gate));

    product.git(&product.work, &["checkout", "-q", "-b", "feature"]);
    let feature_tip = product.product_change("README.md", "a product change");
    let written = product.evidence(&product.work, "cart.add.02", "cargo test on the branch");
    assert!(written.status.success(), "{}", text(&written));
    let pr = product.ci_clone("ci-pr", &feature_tip);
    let pr_job = product.pull_job(1, "feature");
    let exchanged = product.canon_in(
        &pr,
        &["remote", "exchange", "--from-ci", "--json"],
        &pr_job,
        None,
    );
    assert_eq!(
        envelope(&exchanged)["data"]["account"],
        CI_ACCOUNT,
        "{}",
        text(&exchanged)
    );
    let (feature_records, _) = product
        .remote
        .tip(OWNER, "widget", "feature")
        .expect("the records branch feature");
    let gate = product.canon_in(
        &pr,
        &["gate", "check", "--from-ci", "--json"],
        &pr_job,
        None,
    );
    assert!(gate.status.success(), "{}", text(&gate));
    assert_eq!(envelope(&gate)["data"]["clean"], true, "{}", text(&gate));
    // the gate read the records of feature: the job's copy stands at that branch's tip, holding the branch's evidence
    let pr_copy = pr.join(".canon");
    assert_eq!(
        product.git(&pr_copy, &["rev-parse", "HEAD"]),
        feature_records,
        "the PR's gate reads the records branch feature"
    );
    assert_eq!(
        product.git(&pr_copy, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feature"
    );
    let mut args = ADD_ALL.to_vec();
    args.push("--json");
    let recorded = product.canon_in(&pr, &args, &ci_run(&pr, &pr_job, &feature_tip), None);
    assert!(recorded.status.success(), "{}", text(&recorded));
    assert_eq!(
        envelope(&recorded)["meta"]["x-canon"]["remote"]["branch"],
        "feature",
        "{}",
        text(&recorded)
    );
    let (tip, message) = product
        .remote
        .tip(OWNER, "widget", "feature")
        .expect("the records branch feature");
    assert_eq!(
        trailer(&message, "Canon-Product-Ref"),
        Some("refs/heads/feature"),
        "{message}"
    );
    assert_eq!(
        envelope(&recorded)["meta"]["x-canon"]["remote"]["commit"],
        tip.as_str()
    );

    let checked = product.canon(&product.work, &["remote", "check", "--json"]);
    assert!(checked.status.success(), "{}", text(&checked));
    let report = envelope(&checked);
    let names: Vec<&str> = report["data"]["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|check| check["name"].as_str())
        .collect();
    assert_eq!(
        names,
        ["server", "layout", "repository", "push", "protections"],
        "{}",
        text(&checked)
    );
    assert_eq!(
        report["data"]["ok"],
        true,
        "every check passes for a writer: {}",
        text(&checked)
    );
}

/// F5 refusals: the move's own pull request and the default branch's push write no CI evidence; without the land the
/// default branch's gate fails on `remote_land`; a tracked `.canon/` file fails `remote_tree`; a land commit whose tree
/// is not its shape's fails `remote_land_integrity`; the server down refuses the gate.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_17_the_gate_fails_each_remote_check_by_name_and_ci_writes_no_evidence_where_it_must_not(
) {
    let mut product = Product::logged_in();
    product.enable();
    product.git(
        &product.work,
        &["push", "-q", "origin", "canon/enable-remote"],
    );
    let enable_tip = product.git(&product.work, &["rev-parse", "canon/enable-remote"]);
    let move_pr = product.ci_clone("ci-move-pr", &enable_tip);
    let move_job = product.pull_job(2, "canon/enable-remote");
    let exchanged = product.canon_in(
        &move_pr,
        &["remote", "exchange", "--from-ci", "--json"],
        &move_job,
        None,
    );
    assert!(exchanged.status.success(), "{}", text(&exchanged));
    let mut args = ADD_ALL.to_vec();
    args.push("--json");
    let reserved = product.canon_in(
        &move_pr,
        &args,
        &ci_run(&move_pr, &move_job, &enable_tip),
        None,
    );
    assert_eq!(
        error_of(&reserved),
        (2, "REMOTE_BRANCH_DENIED".into(), Some("RESERVED".into())),
        "{}",
        text(&reserved)
    );

    let moved = product.merge("canon/enable-remote");
    let ci = product.ci_clone("ci-main", &moved);
    let job = product.push_job();
    let exchanged = product.canon_in(
        &ci,
        &["remote", "exchange", "--from-ci", "--json"],
        &job,
        None,
    );
    assert!(exchanged.status.success(), "{}", text(&exchanged));
    let early = product.canon_in(&ci, &["gate", "check", "--from-ci", "--json"], &job, None);
    assert!(!early.status.success(), "{}", text(&early));
    assert!(
        text(&early).contains("remote_land") || text(&early).contains("remote-land"),
        "{}",
        text(&early)
    );
    let landed = product.canon_in(&ci, &["remote", "land", "--from-ci", "--json"], &job, None);
    assert!(landed.status.success(), "{}", text(&landed));
    let denied = product.canon_in(&ci, &args, &ci_run(&ci, &job, &moved), None);
    assert_eq!(
        error_of(&denied),
        (
            2,
            "REMOTE_BRANCH_DENIED".into(),
            Some("DEFAULT_BRANCH".into())
        ),
        "{}",
        text(&denied)
    );

    // a product commit that tracks a file under .canon/, made in a clone without a copy
    product.git(
        product.home.path(),
        &["clone", "-q", PRODUCT, "stray-maker"],
    );
    let maker = product.home.path().join("stray-maker");
    std::fs::create_dir_all(maker.join(".canon")).expect(".canon/");
    std::fs::write(maker.join(".canon/stray.md"), "tracked by mistake\n").expect("a stray file");
    product.git(&maker, &["add", "-f", ".canon/stray.md"]);
    product.git(
        &maker,
        &["commit", "-q", "-m", "a tracked file under .canon/"],
    );
    product.git(&maker, &["push", "-q", "origin", "main"]);
    let stray = product.git(&maker, &["rev-parse", "HEAD"]);
    let ci = product.ci_clone("ci-stray", &stray);
    let gate = product.canon_in(&ci, &["gate", "check", "--json"], &job, None);
    assert!(
        !gate.status.success() && text(&gate).contains("remote-tree"),
        "{}",
        text(&gate)
    );
    product.git(&maker, &["rm", "-q", "--cached", ".canon/stray.md"]);
    product.git(&maker, &["commit", "-q", "-m", "untrack it"]);
    product.git(&maker, &["push", "-q", "origin", "main"]);
    let clean = product.git(&maker, &["rev-parse", "HEAD"]);

    // a land commit whose tree is not what its shape gives
    let identity = product.remote.github.identity(
        &Job {
            repository: "acme/widget".into(),
            git_ref: "refs/heads/main".into(),
            event_name: "push".into(),
            expires_in: 300,
            audience: None,
        },
        &product.remote.server_url,
    );
    let (status, made) = product.remote.call(
        "POST",
        "/tokens",
        &[("Authorization", &format!("Bearer {identity}"))],
        Some(&json!({"repository": "acme:widget"})),
    );
    assert_eq!(status, 201, "{made}");
    let message = format!("a forged land commit\n\nCanon-Product-Rev: git:{clean}\nCanon-Product-Ref: refs/heads/main\nCanon-Op: land\nCanon-Land: empty\nCanon-Layout: 1\n");
    let forged = product.push_records_commit(
        LAND_ACCOUNT,
        made["data"]["token"].as_str().expect("a token"),
        "main",
        "forged.md",
        &message,
    );
    assert!(forged.status.success(), "{}", text(&forged));
    let ci = product.ci_clone("ci-forged", &clean);
    let gate = product.canon_in(&ci, &["gate", "check", "--from-ci", "--json"], &job, None);
    assert!(
        !gate.status.success() && text(&gate).contains("remote-land-integrity"),
        "{}",
        text(&gate)
    );

    product.remote.stop_forgejo();
    let down = product.canon_in(&ci, &["gate", "check", "--from-ci", "--json"], &job, None);
    assert_eq!(
        error_of(&down).1,
        "REMOTE_UNAVAILABLE",
        "an old copy does not pass the gate: {}",
        text(&down)
    );
    product.remote.start_forgejo();
}

// ── F6: land ──

/// F6: each merged product commit gets one land commit with its trailers: a merge commit, a squash and a rebase merge
/// (`merge`), a direct push (`empty`), and the gate's integrity check passes on each; the same job again is `unchanged`.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_18_land_makes_one_land_commit_per_merged_commit_for_every_merge_style() {
    let (product, _) = Product::in_remote_mode();
    let branch_with_record = |name: &str, scenario: &str| {
        product.git(&product.work, &["checkout", "-q", "-b", name, "main"]);
        product.product_change(&format!("{name}.txt"), &format!("work of {name}"));
        let written = product.evidence(&product.work, scenario, &format!("cargo test on {name}"));
        assert!(written.status.success(), "{}", text(&written));
        product.git(&product.work, &["checkout", "-q", "main"]);
    };
    let land_and_gate = |rev: &str, name: &str| -> String {
        let landed = product.land(rev, name);
        assert!(landed.status.success(), "{}", text(&landed));
        let ci = product.home.path().join(name);
        let gate = product.canon_in(
            &ci,
            &["gate", "check", "--from-ci", "--json"],
            &product.push_job(),
            None,
        );
        assert!(gate.status.success(), "{}", text(&gate));
        let (_, message) = product.remote.tip(OWNER, "widget", "main").expect("main");
        assert_eq!(
            trailer(&message, "Canon-Product-Rev"),
            Some(format!("git:{rev}").as_str()),
            "{message}"
        );
        assert_eq!(trailer(&message, "Canon-Op"), Some("land"), "{message}");
        trailer(&message, "Canon-Land")
            .unwrap_or_default()
            .to_string()
    };

    let evidence_before = product.records_files("main", "kind=evidence/").len();
    branch_with_record("merged", "cart.add.02");
    let merged = product.merge("merged");
    product.remote.github.set_pull(&merged, "merged");
    assert_eq!(land_and_gate(&merged, "ci-merged"), "merge");

    branch_with_record("squashed", "cart.add.01");
    product.git(&product.work, &["merge", "-q", "--squash", "squashed"]);
    product.git(&product.work, &["commit", "-q", "-m", "squashed (#3)"]);
    product.git(&product.work, &["push", "-q", "origin", "main"]);
    let squashed = product.git(&product.work, &["rev-parse", "HEAD"]);
    product.remote.github.set_pull(&squashed, "squashed");
    assert_eq!(land_and_gate(&squashed, "ci-squashed"), "merge");

    branch_with_record("rebased", "cart.add.02");
    let commit = product.git(&product.work, &["rev-parse", "rebased"]);
    product.git(&product.work, &["cherry-pick", &commit]);
    product.git(&product.work, &["push", "-q", "origin", "main"]);
    let rebased = product.git(&product.work, &["rev-parse", "HEAD"]);
    product.remote.github.set_pull(&rebased, "rebased");
    assert_eq!(land_and_gate(&rebased, "ci-rebased"), "merge");
    assert_eq!(
        product.records_files("main", "kind=evidence/").len(),
        evidence_before + 3,
        "each merge brought its branch's record"
    );

    let direct = product.product_change("direct.txt", "a direct push");
    assert_eq!(land_and_gate(&direct, "ci-direct"), "empty");
    let again = product.land(&direct, "ci-direct-again");
    assert_eq!(
        envelope(&again)["data"]["unchanged"],
        true,
        "{}",
        text(&again)
    );
}

/// F6 refusals: a token that is not the land account's does not push the records default branch (`PROTECTED`, not
/// retried); a records merge that conflicts is `REMOTE_MERGE_FAILED` and the server's default branch stays.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_19_land_refuses_a_ci_account_and_a_conflicting_merge_leaves_the_default_branch(
) {
    let (product, _) = Product::in_remote_mode();
    let hand_edit = |name: &str, content: &str| {
        product.git(&product.work, &["checkout", "-q", "-b", name, "main"]);
        // a read first puts the copy on this branch's records, so the edit is made there
        let read = product.canon(&product.work, &["status", "--json"]);
        assert!(read.status.success(), "{}", text(&read));
        product.product_change(&format!("{name}.txt"), &format!("work of {name}"));
        std::fs::write(product.work.join(".canon/notes.md"), content).expect("a hand edit");
        let published = product.canon(&product.work, &["remote", "publish", "--json"]);
        assert!(published.status.success(), "{}", text(&published));
        product.git(&product.work, &["checkout", "-q", "main"]);
    };
    hand_edit("first", "the first version\n");
    hand_edit("second", "the second version\n");
    let first = product.merge("first");
    product.remote.github.set_pull(&first, "first");

    // the pull request job's credential (the CI account) does not write the records default branch
    let ci = product.ci_clone("ci-first-pr", &first);
    let pr_job = product.pull_job(4, "first");
    let exchanged = product.canon_in(
        &ci,
        &["remote", "exchange", "--from-ci", "--json"],
        &pr_job,
        None,
    );
    assert_eq!(
        envelope(&exchanged)["data"]["account"],
        CI_ACCOUNT,
        "{}",
        text(&exchanged)
    );
    let (_, pushes) = product.git_requests();
    let pushed = product.canon_in(
        &ci,
        &[
            "remote",
            "land",
            "--branch",
            "first",
            "--product-rev",
            &first,
            "--json",
        ],
        &pr_job,
        None,
    );
    assert_eq!(
        error_of(&pushed),
        (1, "REMOTE_PUSH_FAILED".into(), Some("PROTECTED".into())),
        "{}",
        text(&pushed)
    );
    assert_eq!(
        product.git_requests().1,
        pushes + 1,
        "a protected branch is not tried again"
    );

    let landed = product.land(&first, "ci-first");
    assert!(landed.status.success(), "{}", text(&landed));
    let second = product.merge("second");
    product.remote.github.set_pull(&second, "second");
    let tip = product.remote.tip(OWNER, "widget", "main").expect("main");
    let conflict = product.land(&second, "ci-second");
    assert_eq!(
        error_of(&conflict).1,
        "REMOTE_MERGE_FAILED",
        "{}",
        text(&conflict)
    );
    assert!(text(&conflict).contains("notes.md"), "{}", text(&conflict));
    assert_eq!(
        product.remote.tip(OWNER, "widget", "main").expect("main"),
        tip,
        "the server's default branch stays"
    );
}

// ── F7: back to local mode ──

/// F7: the move back leaves the product's `.canon/` and `.gitignore` as they were before the move and changes nothing on
/// the server; once it is merged `remote archive` makes the records repository read-only and does not delete it.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_20_disable_puts_the_records_back_byte_for_byte_and_archive_keeps_the_repository(
) {
    let product = Product::logged_in();
    let head = product.git(&product.work, &["rev-parse", "HEAD"]);
    let canon_before = product.listing(&product.work, &format!("{head}:.canon"), &[]);
    let gitignore_before = std::fs::read(product.work.join(".gitignore")).expect(".gitignore");
    product.enable();
    let moved = product.merge("canon/enable-remote");
    let landed = product.land(&moved, "ci-move");
    assert!(landed.status.success(), "{}", text(&landed));
    // the copy takes in the land commit first (`disable` refuses a copy behind the server)
    let synced = product.canon(&product.work, &["remote", "sync", "--json"]);
    assert!(synced.status.success(), "{}", text(&synced));

    let preview = product.canon(&product.work, &["remote", "disable", "--json"]);
    assert!(preview.status.success(), "{}", text(&preview));
    let digest = envelope(&preview)["data"]["planDigest"]
        .as_str()
        .expect("a planDigest")
        .to_string();
    let records_tip = product.remote.tip(OWNER, "widget", "main").expect("main");
    let done = product.canon(
        &product.work,
        &[
            "remote",
            "disable",
            "--commit",
            "--plan-digest",
            &digest,
            "--json",
        ],
    );
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(
        product.remote.tip(OWNER, "widget", "main").expect("main"),
        records_tip,
        "disable alone does not change the server"
    );
    let branch_head = product.git(&product.work, &["rev-parse", "HEAD"]);
    assert_eq!(
        product.listing(&product.work, &format!("{branch_head}:.canon"), &[]),
        canon_before,
        "the tracked .canon/ is back as it was before the move"
    );
    assert_eq!(
        std::fs::read(product.work.join(".gitignore")).expect(".gitignore"),
        gitignore_before,
        "the bytes of .gitignore are back"
    );

    product.merge("canon/disable-remote");
    let preview = product.canon(
        &product.work,
        &[
            "remote",
            "archive",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert!(preview.status.success(), "{}", text(&preview));
    let digest = envelope(&preview)["data"]["planDigest"]
        .as_str()
        .expect("a planDigest")
        .to_string();
    let archived = product.canon(
        &product.work,
        &[
            "remote",
            "archive",
            "--url",
            &product.remote.server_url,
            "--commit",
            "--plan-digest",
            &digest,
            "--json",
        ],
    );
    assert!(archived.status.success(), "{}", text(&archived));
    let repo = product
        .remote
        .records_repo(OWNER, "widget")
        .expect("archived, not deleted");
    assert_eq!(repo["archived"], true, "{repo}");
    // the repository is back in local mode: the credential for the server goes, once
    let logout = product.canon(
        &product.work,
        &[
            "remote",
            "logout",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert_eq!(
        envelope(&logout)["data"]["removed"],
        true,
        "{}",
        text(&logout)
    );
    let again = product.canon(
        &product.work,
        &[
            "remote",
            "logout",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert_eq!(
        envelope(&again)["data"]["removed"],
        false,
        "{}",
        text(&again)
    );
}

/// F7 refusals: a copy behind the server (`REMOTE_COPY_STALE`, nothing changed), a records branch ahead of the default
/// branch (`REMOTE_RECORDS_CONFLICT` naming it), an archive before the move back is merged (`REMOTE_MODE_CONFLICT`, and
/// remote mode goes on), and a repository the server does not have (`REPOSITORY_NOT_FOUND`).
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_21_disable_and_archive_refuse_a_stale_copy_open_records_an_unmerged_move_and_an_unknown_repository(
) {
    let (product, _) = Product::in_remote_mode();
    let status = product.canon(&product.work, &["status", "--json"]);
    assert!(status.status.success(), "{}", text(&status));
    // the server moves on while this folder's copy stays where it was
    let direct = product.product_change("direct.txt", "a direct push");
    let landed = product.land(&direct, "ci-direct");
    assert!(landed.status.success(), "{}", text(&landed));
    let product_head = product.git(&product.work, &["rev-parse", "HEAD"]);
    let stale = product.canon(&product.work, &["remote", "disable", "--json"]);
    assert_eq!(error_of(&stale).1, "REMOTE_COPY_STALE", "{}", text(&stale));
    assert_eq!(
        product.git(&product.work, &["rev-parse", "HEAD"]),
        product_head,
        "the product is unchanged"
    );
    let synced = product.canon(&product.work, &["remote", "sync", "--json"]);
    assert!(synced.status.success(), "{}", text(&synced));

    product.git(&product.work, &["checkout", "-q", "-b", "open-work"]);
    let written = product.evidence(
        &product.work,
        "cart.add.02",
        "on a branch that is not merged",
    );
    assert!(written.status.success(), "{}", text(&written));
    product.git(&product.work, &["checkout", "-q", "main"]);
    let conflict = product.canon(&product.work, &["remote", "disable", "--json"]);
    assert_eq!(
        error_of(&conflict).1,
        "REMOTE_RECORDS_CONFLICT",
        "{}",
        text(&conflict)
    );
    assert!(text(&conflict).contains("open-work"), "{}", text(&conflict));
    // a records branch is deleted by an administrator who lifts the rule and restores it (F5 of `canon-0-62-remote-any-worktree`)
    let rule = lift_records_rule(&product.remote);
    let (status, _) = product.remote.admin(
        "DELETE",
        &format!("/repos/{OWNER}/widget/branches/open-work"),
        None,
    );
    assert_eq!(status, 204);
    restore_records_rule(&product.remote, &rule);

    let synced = product.canon(&product.work, &["remote", "sync", "--json"]);
    assert!(synced.status.success(), "{}", text(&synced));
    let preview = product.canon(&product.work, &["remote", "disable", "--json"]);
    assert!(preview.status.success(), "{}", text(&preview));
    let digest = envelope(&preview)["data"]["planDigest"]
        .as_str()
        .expect("a planDigest")
        .to_string();
    let done = product.canon(
        &product.work,
        &[
            "remote",
            "disable",
            "--commit",
            "--plan-digest",
            &digest,
            "--json",
        ],
    );
    assert!(done.status.success(), "{}", text(&done));
    product.git(&product.work, &["checkout", "-q", "main"]);
    let early = product.canon(
        &product.work,
        &[
            "remote",
            "archive",
            "--url",
            &product.remote.server_url,
            "--json",
        ],
    );
    assert_eq!(
        error_of(&early).1,
        "REMOTE_MODE_CONFLICT",
        "{}",
        text(&early)
    );
    // remote mode goes on until the move back is merged
    product.git(&product.work, &["checkout", "-q", "-b", "still-remote"]);
    let written = product.evidence(&product.work, "cart.add.01", "after the disable branch");
    assert!(written.status.success(), "{}", text(&written));
    product.git(&product.work, &["checkout", "-q", "main"]);
    let next = product.product_change("next.txt", "another direct push");
    let landed = product.land(&next, "ci-next");
    assert!(landed.status.success(), "{}", text(&landed));

    // once the move back is merged, a repository the server does not have
    product.merge("canon/disable-remote");
    let missing = product.canon(
        &product.work,
        &[
            "remote",
            "archive",
            "--url",
            &product.remote.server_url,
            "--product",
            "github.com/acme/nothing",
            "--json",
        ],
    );
    let missing = match envelope(&missing)["data"]["planDigest"].as_str() {
        Some(digest) => product.canon(
            &product.work,
            &[
                "remote",
                "archive",
                "--url",
                &product.remote.server_url,
                "--product",
                "github.com/acme/nothing",
                "--commit",
                "--plan-digest",
                digest,
                "--json",
            ],
        ),
        None => missing,
    };
    assert_eq!(
        error_of(&missing).1,
        "REPOSITORY_NOT_FOUND",
        "{}",
        text(&missing)
    );
}

/// `remote.ci-jwt.07`: a token exchanged for a caller's own JWT, stored with `remote login`, runs a records write, and
/// with the land value a land.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_07_a_stored_token_runs_a_records_write_and_with_the_land_value_a_land() {
    let (mut product, _) = Product::in_remote_mode();
    let key = remote_env::SigningKey::es256("es-1");
    let issuer = remote_env::Issuer::start(&[&key]);
    product.remote.set_ci(&[
        "{kind: github-actions}".to_string(),
        remote_env::jwt_entry(remote_env::ISSUER, &issuer.jwks_url(), "ES256"),
    ]);
    // a caller's own settings directory holding nothing but the token `remote login` stores
    let caller = |name: &str, purpose: &str, account: &str| -> Vec<(String, String)> {
        let mut claims = remote_env::claims(OWNER);
        claims["purpose"] = json!(purpose);
        let bearer = format!("Bearer {}", key.sign(&claims));
        let (status, answer) = product.remote.call(
            "POST",
            "/tokens",
            &[("Authorization", &bearer)],
            Some(&json!({"repository": "acme:widget"})),
        );
        assert_eq!(status, 201, "{answer}");
        assert_eq!(answer["data"]["account"], account, "{answer}");
        let env = vec![(
            "XDG_CONFIG_HOME".to_string(),
            product.home.path().join(name).display().to_string(),
        )];
        let stored = product.canon_in(
            &product.work,
            &[
                "remote",
                "login",
                "--url",
                &product.remote.server_url,
                "--token-stdin",
                "--json",
            ],
            &env,
            answer["data"]["token"].as_str(),
        );
        assert!(stored.status.success(), "{}", text(&stored));
        env
    };

    let work = caller("unit-config", "work", CI_ACCOUNT);
    product.git(&product.work, &["checkout", "-q", "-b", "unit", "main"]);
    product.product_change("unit.txt", "work of the unit");
    let written = product.canon_in(
        &product.work,
        &[
            "evidence",
            "add",
            "--scenario",
            "cart.add.02",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test unit",
            "--role",
            "implementer",
            "--json",
        ],
        &work,
        None,
    );
    assert!(written.status.success(), "{}", text(&written));
    product.git(&product.work, &["checkout", "-q", "main"]);
    let merged = product.merge("unit");

    let lander = caller("merge-config", "merge", LAND_ACCOUNT);
    let ci = product.ci_clone("merge-unit", &merged);
    let landed = product.canon_in(
        &ci,
        &["remote", "land", "--branch", "unit", "--json"],
        &lander,
        None,
    );
    assert!(landed.status.success(), "{}", text(&landed));
    assert_eq!(
        envelope(&landed)["data"]["shape"],
        "merge",
        "{}",
        text(&landed)
    );
}
