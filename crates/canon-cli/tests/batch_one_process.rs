//! A batch runs its items in one process (#374): how many processes run them and how often a record is read, and that the
//! answer is that of the items run one by one, also when another command writes between two, an item hits a bug, or a
//! process is killed. The tests look into a batch through variables only a debug build reads; no test here looks at a clock.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, Envelope, EvidenceRecord, EvidenceVerdict, ProjectId, RecordActivity, RecordKind,
    RoleId, ScenarioId,
};
use canon_store::git_tier::{FileStamp, GitTier};
use canon_store::tier::Tier as _;
use chrono::Utc;
use serde_json::{json, Value};
use tempfile::TempDir;

const CHANGE: &str = "cart-save";

fn canon(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .env("CANON_ACTOR", "rev-1")
        .env("CANON_SESSION", "s-rev")
        .envs(env.iter().copied())
        .output()
        .expect("spawn canon binary")
}

fn setup(repo: &Path, args: &[&str]) {
    let out = canon(repo, args, &[]);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

/// One subject, one change and the evidence of three scenarios, each file as old as one of a repository in use: a file
/// written in the last seconds ([`FileStamp::SETTLE`]) is read again each time.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    setup(r, &["init", "--no-harness", "--no-agents-md"]);
    setup(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "shop",
        ],
    );
    setup(
        r,
        &[
            "changes",
            "create",
            "--id",
            CHANGE,
            "--subject",
            "shop",
            "--title",
            "Save a cart",
        ],
    );
    let ledger = GitTier::new(r.join(".canon/ledger"));
    for scenario in ["cart.save.01", "cart.save.02", "cart.save.03"] {
        let record = EvidenceRecord::new(
            Envelope::current(
                RecordKind::Evidence,
                Utc::now(),
                Actor::new("impl-1", RoleId::parse("implementer").unwrap()),
            )
            .with_activity(RecordActivity::Verification),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("demo").unwrap());
        ledger.write(&record).unwrap();
    }
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    for file in files(r, "evidence") {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
    dir
}

/// The ledger's record files of `kind`.
fn files(repo: &Path, kind: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(repo.join(".canon/ledger").join(format!("kind={kind}")))
    else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

/// A finding of round 1. An item of a batch names its actor itself: `CANON_ACTOR` fills none in.
fn finding(seq: u32, summary: &str) -> Value {
    json!({"change": CHANGE, "severity": "note", "round": 1, "seq": seq, "summary": summary, "actor": "rev-1"})
}

/// The exit and the document of `canon findings create --input <input>`.
fn create(repo: &Path, input: &Value, env: &[(&str, &str)]) -> (Option<i32>, Value) {
    let out = canon(
        repo,
        &["findings", "create", "--input", &input.to_string()],
        env,
    );
    let body = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), body)
}

/// What became of each element: its status, and the code and reason of its error.
fn outcomes(body: &Value) -> Vec<(String, Value, Value)> {
    body["data"]["items"]
        .as_array()
        .unwrap_or_else(|| panic!("a batch answers with items: {body}"))
        .iter()
        .map(|item| {
            (
                item["status"].as_str().unwrap().to_string(),
                item["error"]["code"].clone(),
                item["error"]["reason"].clone(),
            )
        })
        .collect()
}

fn statuses(body: &Value) -> Vec<String> {
    outcomes(body)
        .into_iter()
        .map(|(status, ..)| status)
        .collect()
}

/// [`outcomes`] of `items` run one call each, the first failure stopping the run.
fn one_by_one(repo: &Path, items: &[Value]) -> Vec<(String, Value, Value)> {
    let mut failed = false;
    items
        .iter()
        .map(|item| {
            if failed {
                return ("skipped".to_string(), Value::Null, Value::Null);
            }
            let (code, body) = create(repo, item, &[]);
            failed = code != Some(0);
            let status = if failed {
                "failed"
            } else if body["data"]["unchanged"] == true
                || body["meta"]["x-canon"]["unchanged"] == true
            {
                "unchanged"
            } else {
                "written"
            };
            (
                status.to_string(),
                body["error"]["code"].clone(),
                body["error"]["reason"].clone(),
            )
        })
        .collect()
}

/// Who wrote each finding of the ledger, by the finding's number.
fn writers(repo: &Path) -> Vec<(u64, Value)> {
    let mut writers: Vec<(u64, Value)> = files(repo, "finding")
        .iter()
        .map(|file| {
            let body: Value =
                serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
            (body["seq"].as_u64().unwrap(), body["actor"].clone())
        })
        .collect();
    writers.sort_by_key(|(seq, _)| *seq);
    writers
}

#[test]
fn a_batch_starts_one_process_and_reads_each_record_once() {
    let dir = repo();
    let r = dir.path();
    let out = TempDir::new().unwrap();
    let counts = out.path().join("reads");
    let under = r.join(".canon/ledger/kind=evidence");
    let items = json!([finding(1, "a"), finding(2, "b"), finding(3, "c")]);
    let (code, body) = create(
        r,
        &items,
        &[
            ("CANON_TEST_READS_UNDER", under.to_str().unwrap()),
            ("CANON_TEST_READS_TO", counts.to_str().unwrap()),
        ],
    );
    assert_eq!(code, Some(0), "{body}");
    assert_eq!(statuses(&body), ["written", "written", "written"], "{body}");
    let reads: Vec<usize> = std::fs::read_to_string(&counts)
        .unwrap()
        .lines()
        .map(|line| line.split_once(' ').unwrap().1.parse().unwrap())
        .collect();
    assert_eq!(
        reads.len(),
        2,
        "the batch command and one process for all of its items: {reads:?}"
    );
    assert_eq!(
        reads.iter().sum::<usize>(),
        files(r, "evidence").len(),
        "each record once, however many items: {reads:?}"
    );
}

#[test]
fn a_batch_answers_as_its_items_run_one_by_one() {
    let (alone, batched) = (repo(), repo());
    // the second repeats the first, the fourth holds its key with other words, the last is never reached
    let items = [
        finding(1, "a"),
        finding(1, "a"),
        finding(2, "b"),
        finding(1, "other"),
        finding(3, "c"),
    ];
    for run in ["first", "again"] {
        let (code, body) = create(batched.path(), &json!(items), &[]);
        assert_eq!(code, Some(1), "{run}: {body}");
        assert_eq!(body["error"]["code"], "BATCH_INCOMPLETE", "{run}: {body}");
        assert_eq!(body["error"]["field"], "/3", "{run}: {body}");
        assert_eq!(
            outcomes(&body),
            one_by_one(alone.path(), &items),
            "{run}: {body}"
        );
        assert_eq!(
            files(batched.path(), "finding").len(),
            files(alone.path(), "finding").len(),
            "{run}"
        );
    }
}

#[test]
fn nothing_an_item_was_given_carries_into_the_next() {
    let (alone, batched) = (repo(), repo());
    let mut first = finding(1, "a");
    first["as"] = json!("orchestrator");
    first["actor"] = json!("rev-a");
    let items = [first, finding(2, "b")];
    let (code, body) = create(batched.path(), &json!(items), &[]);
    assert_eq!(code, Some(0), "{body}");
    assert_eq!(outcomes(&body), one_by_one(alone.path(), &items), "{body}");
    assert_eq!(writers(batched.path()), writers(alone.path()));
    let written = writers(batched.path());
    assert_ne!(written[0].1, written[1].1, "{written:?}");
}

#[cfg(unix)]
#[test]
fn an_item_sees_what_another_command_wrote_before_it() {
    let dir = repo();
    let r = dir.path();
    let out = TempDir::new().unwrap();
    let mark = out.path().join("mark");
    let program = hermetic::canon().get_program().to_owned();
    // before the second item, another command takes the finding's number
    let (code, body) = create(
        r,
        &json!([finding(1, "a"), finding(2, "mine")]),
        &[
            (
                "CANON_TEST_BATCH_ITEM",
                r#"if [ -e "$MARK" ]; then "$PROGRAM" findings create --change cart-save --severity note --round 1 --seq 2 --summary theirs --actor other --json; else : > "$MARK"; fi"#,
            ),
            ("MARK", mark.to_str().unwrap()),
            ("PROGRAM", program.to_str().unwrap()),
        ],
    );
    assert_eq!(code, Some(1), "{body}");
    assert_eq!(statuses(&body), ["written", "failed"], "{body}");
    assert_eq!(files(r, "finding").len(), 2);
}

#[cfg(unix)]
#[test]
fn a_killed_process_and_a_bug_in_an_item_are_answered_as_before() {
    let items = json!([finding(1, "a"), finding(2, "boom"), finding(3, "c")]);
    let out = TempDir::new().unwrap();
    let mark = out.path().join("mark");
    // the process of the items is killed before it answers the second
    let killed = [
        (
            "CANON_TEST_BATCH_ITEM",
            r#"if [ -e "$MARK" ]; then kill -9 $PPID; else : > "$MARK"; fi"#,
        ),
        ("MARK", mark.to_str().unwrap()),
    ];
    let bug = [("CANON_TEST_PANIC_ARG", "--summary=boom")];
    for (env, said) in [
        (&killed[..], "ended with exit -1"),
        (&bug[..], "canon hit a bug"),
    ] {
        let dir = repo();
        let (code, body) = create(dir.path(), &items, env);
        assert_eq!(code, Some(1), "{body}");
        assert_eq!(body["error"]["code"], "BATCH_INCOMPLETE", "{body}");
        assert_eq!(statuses(&body), ["written", "failed", "skipped"], "{body}");
        let error = &body["data"]["items"][1]["error"];
        assert_eq!(error["code"], "INTERNAL", "{body}");
        assert!(error["message"].as_str().unwrap().contains(said), "{body}");
        assert_eq!(files(dir.path(), "finding").len(), 1);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_killed_batch_command_starts_no_further_item() {
    let dir = repo();
    let r = dir.path();
    let out = TempDir::new().unwrap();
    let mark = out.path().join("mark");
    let worker = out.path().join("worker");
    // before the second item the batch command, the parent of the process of the items, is killed
    let run = canon(
        r,
        &[
            "findings",
            "create",
            "--input",
            &json!([finding(1, "a"), finding(2, "b")]).to_string(),
        ],
        &[
            (
                "CANON_TEST_BATCH_ITEM",
                r#"if [ -e "$MARK" ]; then echo $PPID > "$WORKER"; kill -9 "$(cut -d' ' -f4 /proc/$PPID/stat)"; else : > "$MARK"; fi"#,
            ),
            ("MARK", mark.to_str().unwrap()),
            ("WORKER", worker.to_str().unwrap()),
        ],
    );
    assert_eq!(run.status.code(), None, "the batch command was killed");
    let pid = std::fs::read_to_string(&worker).unwrap();
    let process = Path::new("/proc").join(pid.trim()).join("stat");
    // gone, or dead and not yet reaped
    let ended = || {
        std::fs::read_to_string(&process)
            .ok()
            .is_none_or(|stat| stat.contains(") Z "))
    };
    for _ in 0..600 {
        if ended() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(ended(), "the process of the items is still running");
    assert_eq!(files(r, "finding").len(), 1);
}
