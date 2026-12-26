//! A generated product repository with about 70 record files, made with canon's own commands: the test data of the server.
//!
//! `acme/widget` lies as a bare repository below [`Fixture::hosts`], as on a code host. Its `main` ends in the commit that
//! holds `canon.yaml` and `.canon/`. The records name [`Fixture::reviewed`], a commit that is only on pull request 1,
//! because `main` got a squash of it: the usual state of a repository that moves to a server.

#![allow(dead_code, reason = "each test binary uses a part of this module")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

/// The repository of the fixture.
pub const REPOSITORY: &str = "acme/widget";
/// The change its records are about.
pub const CHANGE: &str = "sign-in-page";
/// How many scenarios, each with evidence and a review, and how many findings, each closed.
pub const SCENARIOS: usize = 12;
pub const FINDINGS: usize = 14;

const BRIEF: &str = "\
---
touches: []
---
# The sign-in page

## Intent

People open the page and cannot tell whether they are signed in.

## Desired outcome

A person signs in and sees their name.

## User flow

1. F1 A person types their name and password → the page checks them → the person sees their name.

## Step detail

### F1 Signing in

- A wrong password is refused with one sentence.
- An empty field keeps the button off.

## Acceptance

- F1: A right password shows the name. Failure: a wrong one shows the sentence and nothing else.

## Questions and assumptions

- Assumption: one account per person.

## Out of scope

Resetting a password.
";

#[derive(Debug)]
pub struct Fixture {
    dir: TempDir,
    /// The commit the reviews and the evidence name; only pull request 1 has it.
    pub reviewed: String,
    /// The tip of `main`, which holds the records.
    pub main: String,
}

impl Fixture {
    /// The repository, made anew.
    pub fn new() -> Fixture {
        Fixture::with(records)
    }

    /// The repository with the records `records` makes in its checkout, about the commit of pull request 1.
    pub fn with(records: impl FnOnce(&Path, &str)) -> Fixture {
        let dir = tempfile::tempdir().expect("a folder for the fixture");
        let work = dir.path().join("work");
        fs::create_dir_all(work.join("src")).expect("make the work tree");
        git(&work, &["init", "-q", "--initial-branch=main", "."]);
        let code = work.join("src/lib.rs");
        fs::write(&code, "pub fn sign_in() {}\n").expect("write code");
        commit(&work, "the first code");

        // the pull request and its squash: the same files in two commits, one of them not on main
        git(&work, &["switch", "-q", "-c", "page"]);
        fs::write(&code, "pub fn sign_in() -> bool {\n    true\n}\n").expect("write code");
        let reviewed = commit(&work, "the page");
        git(&work, &["switch", "-q", "main"]);
        git(&work, &["merge", "-q", "--squash", "page"]);
        commit(&work, "the page (#1)");
        git(&work, &["branch", "-q", "-D", "page"]);
        git(&work, &["update-ref", "refs/pull/1/head", &reviewed]);

        records(&work, &reviewed);
        let main = commit(&work, "canon: the records of the page");
        let host = dir.path().join("hosts").join(format!("{REPOSITORY}.git"));
        fs::create_dir_all(&host).expect("make the code host");
        git(
            &host,
            &["init", "-q", "--bare", "--initial-branch=main", "."],
        );
        let to = host.display().to_string();
        git(&work, &["push", "-q", &to, "main", "refs/pull/1/head"]);
        Fixture {
            dir,
            reviewed,
            main,
        }
    }

    /// The repository with `attachments: lfs` and the files `attached` bound to evidence of the first scenario, whose commit
    /// holds pointers. The code host has the files, beside the repository.
    pub fn in_lfs(attached: &[(&str, &[u8])]) -> Fixture {
        let fixture = Fixture::with(|work, reviewed| {
            for args in [
                ["config", "filter.lfs.clean", "git-lfs clean -- %f"],
                ["config", "filter.lfs.smudge", "git-lfs smudge -- %f"],
                ["config", "filter.lfs.required", "true"],
                // the hooks git-lfs puts there: the test gives the host the files itself
                ["config", "core.hooksPath", "/dev/null"],
            ] {
                git(work, &args);
            }
            records(work, reviewed);
            attach_in_lfs(work);
            if attached.is_empty() {
                return;
            }
            let scenario = "auth.sign-in.01";
            fs::write(work.join("junit.xml"), junit(&[scenario.to_string()])).expect("write it");
            for (name, bytes) in attached {
                fs::write(work.join(name), bytes).expect("write the file");
            }
            let names: Vec<&str> = attached.iter().map(|(name, _)| *name).collect();
            let evidence = json!({"scenario": scenario, "rev": reviewed, "report": ["junit:junit.xml"],
                "artifact": names, "ref": "ci:2"});
            let (code, answer) = canon(work, &[], "evidence.add", "implementer", "impl", &evidence);
            assert_eq!(code, 0, "{answer}");
            for name in names.into_iter().chain(["junit.xml"]) {
                fs::remove_file(work.join(name)).expect("remove what was bound");
            }
        });
        let held = fixture.work().join(".git/lfs/objects");
        if held.is_dir() {
            for (name, bytes) in files(&held, |_| true) {
                let place = fixture.host().join("lfs/objects").join(name);
                fs::create_dir_all(place.parent().expect("a folder")).expect("make it");
                fs::write(place, bytes).expect("give the host the file");
            }
        }
        fixture
    }

    /// The folder of the code host: `<owner>/<name>.git` below it.
    pub fn hosts(&self) -> PathBuf {
        self.dir.path().join("hosts")
    }

    /// The bare repository on the code host.
    pub fn host(&self) -> PathBuf {
        self.hosts().join(format!("{REPOSITORY}.git"))
    }

    /// The checkout the records were made in.
    pub fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// A folder for the test that uses the fixture.
    pub fn scratch(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::create_dir_all(&path).expect("make a folder");
        path
    }

    /// Commit a change of the code on top of `parent`, and put it on the code host as `name` (a full ref): its id.
    pub fn push_code(&self, parent: &str, text: &str, name: &str) -> String {
        let work = self.work();
        git(&work, &["switch", "-q", "--detach", parent]);
        fs::write(work.join("src/lib.rs"), text).expect("write code");
        let made = commit(&work, "more code");
        git(&work, &["switch", "-q", "main"]);
        let host = self.host().display().to_string();
        git(
            &work,
            &["push", "-q", "-f", &host, &format!("{made}:{name}")],
        );
        made
    }
}

/// `git <args>` in `dir`, with nothing of the host's configuration: its answer.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "someone")
        .env("GIT_AUTHOR_EMAIL", "someone@example.com")
        .env("GIT_COMMITTER_NAME", "someone")
        .env("GIT_COMMITTER_EMAIL", "someone@example.com")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Say in the settings of `work` that attached files go to git LFS.
pub fn attach_in_lfs(work: &Path) {
    let settings = work.join("canon.yaml");
    let text = fs::read_to_string(&settings).expect("read the settings");
    assert!(text.contains("attachments: git"), "{text}");
    fs::write(
        &settings,
        text.replace("attachments: git", "attachments: lfs"),
    )
    .expect("write the settings");
}

fn commit(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// The canon binary of this build, beside the server's.
pub fn canon_binary() -> PathBuf {
    let canon = Path::new(env!("CARGO_BIN_EXE_canon-server")).with_file_name("canon");
    assert!(
        canon.is_file(),
        "{} is not built: run the tests with `cargo nextest run --workspace`, or `cargo build -p canon-cli` first",
        canon.display()
    );
    canon
}

/// `canon <operation> --repo <repo> --input - --json` as `actor` in `role`, in the environment the server gives it: its exit
/// code and answer.
pub fn canon(
    repo: &Path,
    env: &[(&str, &str)],
    operation: &str,
    role: &str,
    actor: &str,
    input: &Value,
) -> (i32, Value) {
    let mut child = canon_command(repo, operation, role, actor)
        .envs(env.iter().copied())
        .spawn()
        .expect("start canon");
    serde_json::to_writer(child.stdin.take().expect("a pipe"), input).expect("send the input");
    let output = child.wait_with_output().expect("wait for canon");
    let answer = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!(
            "canon {operation} gave no JSON: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap_or(-1), answer)
}

/// The command of [`canon`], with its pipes open.
pub fn canon_command(repo: &Path, operation: &str, role: &str, actor: &str) -> Command {
    let mut command = Command::new(canon_binary());
    command
        // a report is named relative to the folder
        .current_dir(repo)
        .args(operation.split('.'))
        .arg("--repo")
        .arg(repo)
        .args(["--input", "-", "--json"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", std::env::temp_dir())
        .env("CANON_ROLE", role)
        .env("CANON_ACTOR", actor)
        .env("CANON_SESSION", format!("{actor}-1"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Every record of the page, made in `repo` as an agent team makes them, about the commit `reviewed`.
pub fn records(repo: &Path, reviewed: &str) {
    let run = |operation: &str, role: &str, actor: &str, input: Value| -> Value {
        let (code, answer) = canon(repo, &[], operation, role, actor, &input);
        assert_eq!(code, 0, "canon {operation} {input}: {answer}");
        answer
    };
    let init = json!({"policy": "standard", "noHarness": true, "noAgentsMd": true});
    run("init", "planner", "plan", init);
    let subject = json!({"id": "sign-in", "domain": "auth", "title": "Sign in"});
    run("subjects.create", "planner", "plan", subject);
    let change =
        json!({"id": CHANGE, "subject": "sign-in", "title": "The sign-in page", "actor": "plan"});
    run("changes.create", "planner", "plan", change);
    let brief = repo.join(format!(".canon/changes/{CHANGE}/brief.md"));
    fs::write(brief, BRIEF).expect("write the brief");
    let read = run("briefs.attribute", "planner", "plan", json!({"id": CHANGE}));
    let digest = read["data"]["digest"].as_str().expect("the brief's digest");
    let approval = json!({
        "changes": [CHANGE], "approver": "sam", "note": "yes, build it", "relayedVia": "chat", "relayRef": "chat:1",
        "digest": [format!("{CHANGE}={digest}")],
    });
    run("briefs.approve", "orchestrator", "lead", approval);

    let scenarios: Vec<String> = (1..=SCENARIOS)
        .map(|n| format!("auth.sign-in.{n:02}"))
        .collect();
    for (n, id) in scenarios.iter().enumerate() {
        let mut scenario = json!({"id": id, "title": format!("Case {} of signing in", n + 1), "subject": "sign-in", "flow": "F1", "change": CHANGE});
        if n > 0 {
            scenario["case"] = json!("failure");
        }
        run("scenarios.create", "planner", "plan", scenario);
    }
    for to in ["specced", "building"] {
        let step = json!({"id": "sign-in", "to": to});
        run("subjects.move", "orchestrator", "lead", step);
    }
    let report = repo.join("junit.xml");
    fs::write(&report, junit(&scenarios)).expect("write the test report");
    for id in &scenarios {
        let evidence =
            json!({"scenario": id, "rev": reviewed, "report": ["junit:junit.xml"], "ref": "ci:1"});
        run("evidence.add", "implementer", "impl", evidence);
    }
    fs::remove_file(&report).expect("remove the test report");
    let review = json!({
        "scenarios": scenarios, "rev": reviewed, "reviewOutcome": "signed", "originalSpecRef": "brief",
        "actor": "rev", "session": "rev-1",
    });
    run("reviews.scenario", "reviewer", "rev", review);
    for seq in 1..=FINDINGS {
        run(
            "findings.create",
            "reviewer",
            "rev",
            finding(1, seq, reviewed),
        );
        let fixed = json!({"id": format!("{CHANGE}_1_{seq}"), "disposition": "fixed", "resolutionRev": reviewed, "actor": "impl"});
        run("findings.close", "implementer", "impl", fixed);
    }
    run(
        "subjects.move",
        "orchestrator",
        "lead",
        json!({"id": "sign-in", "to": "verifying"}),
    );
}

/// The input of `findings.create` for a note nothing waits for.
pub fn finding(round: usize, seq: usize, commit: &str) -> Value {
    json!({
        "change": CHANGE, "round": round, "seq": seq, "severity": "note", "summary": format!("Note {seq} of round {round}"),
        "rev": commit, "actor": "rev", "session": "rev-1",
    })
}

/// A JUnit report with one passed test for each scenario.
pub fn junit(scenarios: &[String]) -> String {
    let cases: String = scenarios
        .iter()
        .map(|id| {
            let name = id.replace(['.', '-'], "_");
            format!("<testcase classname=\"page\" name=\"{name}\" time=\"0.1\"/>")
        })
        .collect();
    format!(
        "<testsuites><testsuite name=\"page\" tests=\"{}\" failures=\"0\">{cases}</testsuite></testsuites>\n",
        scenarios.len()
    )
}

/// Every file below `dir` that `keep` takes, by its path from `dir`; `.git` is left out.
pub fn files(dir: &Path, keep: impl Fn(&str) -> bool) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("list a folder") {
            let path = entry.expect("read a folder").path();
            let name = path
                .strip_prefix(dir)
                .expect("below the folder")
                .to_string_lossy()
                .into_owned();
            if name == ".git" {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if keep(&name) {
                found.insert(name, fs::read(&path).expect("read a file"));
            }
        }
    }
    found
}
