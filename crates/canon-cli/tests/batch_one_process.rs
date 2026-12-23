//! A batch runs its items in one process (#374): how many processes run them and how often a record is read, and that the
//! answer is that of the items run one by one, also when another command writes between two, an item hits a bug, or a
//! process is killed. The tests look into a batch through variables only a debug build reads; no test here looks at a clock.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_store::git_tier::FileStamp;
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

/// One subject and one change.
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
    let items = [finding(1, "a"), finding(2, "b"), finding(3, "c")];
    for item in &items {
        let (code, body) = create(r, item, &[]);
        assert_eq!(code, Some(0), "{body}");
    }
    // as old as the records of a repository in use: a file written in the last seconds is read again each time
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    for file in files(r, "finding") {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
    let out = TempDir::new().unwrap();
    let counts = out.path().join("reads");
    let under = r.join(".canon/ledger/kind=finding");
    // each repeats a finding of the ledger, so nothing is written and every read is of a record the items share
    let (code, body) = create(
        r,
        &json!(items),
        &[
            ("CANON_TEST_READS_UNDER", under.to_str().unwrap()),
            ("CANON_TEST_READS_TO", counts.to_str().unwrap()),
        ],
    );
    assert_eq!(code, Some(0), "{body}");
    assert_eq!(statuses(&body), ["unchanged"; 3], "{body}");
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
        files(r, "finding").len(),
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
    // Before the second item the batch command, the parent of the process of the items, is killed. A killed process closes
    // its pipes only some time after the kill, so the hook holds the reading end of the items' stdout open for as long as
    // their process lives: what that process writes still goes through, and only what it gets from the batch command can
    // keep it from starting the item.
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
                r#"if [ -e "$MARK" ]; then echo $PPID > "$WORKER"; exec 9</proc/$PPID/fd/1; tail --pid=$PPID -f /dev/null >/dev/null 2>&1 & kill -9 "$(cut -d' ' -f4 /proc/$PPID/stat)"; else : > "$MARK"; fi"#,
            ),
            ("MARK", mark.to_str().unwrap()),
            ("WORKER", worker.to_str().unwrap()),
        ],
    );
    assert_eq!(run.status.code(), None, "the batch command was killed");
    wait_for_end(&worker);
    assert_eq!(files(r, "finding").len(), 1);
}

/// Wait for the process whose id `file` holds: the items' process outlives the batch command this test reaps.
#[cfg(target_os = "linux")]
fn wait_for_end(file: &Path) {
    let pid = std::fs::read_to_string(file).unwrap();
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
}

/// The temporary index a batch keeps is removed however the batch ends: done, at an item that fails, and with the batch
/// command killed between two items.
#[cfg(target_os = "linux")]
#[test]
fn the_index_of_a_batch_is_removed_however_it_ends() {
    let dir = repo();
    let r = dir.path();
    let (tmp, out) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let env = ("TMPDIR", tmp.path().to_str().unwrap());
    let indexes = |listing: &str| listing.matches("canon-index-").count();
    let left = || {
        std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| indexes(name) > 0)
            .collect::<Vec<_>>()
    };
    // done; then an item that fails, its key held with other words by the one before
    for (items, exit) in [
        (json!([finding(1, "a"), finding(2, "b")]), Some(0)),
        (json!([finding(3, "c"), finding(3, "other")]), Some(1)),
    ] {
        let (code, body) = create(r, &items, &[env]);
        assert_eq!(code, exit, "{body}");
        assert_eq!(left(), Vec::<String>::new(), "{body}");
    }

    // the batch command is killed, and gone before the items' process says anything more
    let mark = out.path().join("mark");
    let worker = out.path().join("worker");
    let held = out.path().join("held");
    let run = canon(
        r,
        &[
            "findings",
            "create",
            "--input",
            &json!([finding(4, "d"), finding(5, "e")]).to_string(),
        ],
        &[
            env,
            (
                "CANON_TEST_BATCH_ITEM",
                r#"if [ -e "$MARK" ]; then echo $PPID > "$WORKER"; ls "$TMPDIR" > "$HELD"; batch="$(cut -d' ' -f4 /proc/$PPID/stat)"; kill -9 "$batch"; while [ -e /proc/$batch/stat ] && ! grep -q ') Z ' /proc/$batch/stat; do :; done; else : > "$MARK"; fi"#,
            ),
            ("MARK", mark.to_str().unwrap()),
            ("WORKER", worker.to_str().unwrap()),
            ("HELD", held.to_str().unwrap()),
        ],
    );
    assert_eq!(run.status.code(), None, "the batch command was killed");
    wait_for_end(&worker);
    assert_eq!(
        indexes(&std::fs::read_to_string(&held).unwrap()),
        1,
        "the batch held its index when it was killed"
    );
    assert_eq!(left(), Vec::<String>::new());
}

/// What git is asked: a call seeds an index once and computes one code tree, and each further item of a batch asks for
/// `HEAD`, the attributes, and what `git add` then finds (#374).
#[cfg(unix)]
#[test]
fn a_batch_seeds_one_index_and_asks_git_little_for_each_further_item() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo();
    let r = dir.path();
    write_settled(r);
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "code"]);

    let out = TempDir::new().unwrap();
    let log = out.path().join("asked");
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let shim = out.path().join("git");
    let script = format!(
        "#!/bin/sh\n( while :; do case \"$1\" in -c) shift 2;; -*) shift;; *) break;; esac; done; echo \"$1\" >> '{}' )\nexec '{}' \"$@\"\n",
        log.display(),
        real.display()
    );
    std::fs::write(&shim, script).unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dirs = std::iter::once(out.path().to_path_buf()).chain(std::env::split_paths(&path));
    let path = std::env::join_paths(dirs).unwrap();
    let env = ("PATH", path.to_str().unwrap());
    let asked = |input: &Value| {
        std::fs::write(&log, "").unwrap();
        let (code, body) = create(r, input, &[env]);
        assert_eq!(code, Some(0), "{body}");
        std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect::<Vec<_>>()
    };

    let one = [
        "rev-parse",    // HEAD
        "rev-parse",    // where in the work tree
        "rev-parse",    // the object directory
        "rev-parse",    // the index
        "read-tree",    // the commit, over the index's stat
        "ls-files",     // the stat
        "ls-tree",      // every entry is there
        "check-attr",   // what converts
        "cat-file",     // the sizes
        "update-index", // what is not code is skipped
        "add",          // the working tree
        "ls-files",     // its entries
        "update-index", // those that are code
        "write-tree",
    ];
    assert_eq!(asked(&finding(1, "a")), one);
    let items: Vec<Value> = (2..7).map(|seq| finding(seq, "more")).collect();
    let further = ["rev-parse", "check-attr", "add", "ls-files"];
    let five: Vec<&str> = one
        .into_iter()
        .chain(std::iter::repeat_n(further, 4).flatten())
        .collect();
    assert_eq!(asked(&json!(items)), five);
}

/// A file an item's surroundings change while the batch runs, at the same size and modification time, is read by the next
/// item: it records what a call of its own records then. An item itself writes records alone, which are not code.
#[cfg(unix)]
#[test]
fn an_item_reads_a_file_changed_after_the_item_before_it() {
    let dir = repo();
    let r = dir.path();
    write_settled(r);
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "code"]);
    let out = TempDir::new().unwrap();
    let mark = out.path().join("mark");
    let (code, body) = create(
        r,
        &json!([finding(1, "a"), finding(2, "b")]),
        &[
            (
                "CANON_TEST_BATCH_ITEM",
                r#"if [ -e "$MARK" ]; then cp -p src/a.rs "$MARK.was"; printf '// b\n' > src/a.rs; touch -r "$MARK.was" src/a.rs; else : > "$MARK"; fi"#,
            ),
            ("MARK", mark.to_str().unwrap()),
        ],
    );
    assert_eq!(code, Some(0), "{body}");
    let (code, body) = create(r, &finding(3, "c"), &[]);
    assert_eq!(code, Some(0), "{body}");
    let mut read: Vec<(u64, Value, Value)> = files(r, "finding")
        .iter()
        .map(|file| {
            let body: Value =
                serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
            (
                body["seq"].as_u64().unwrap(),
                body["code_tree"].clone(),
                body["worktree_dirty"].clone(),
            )
        })
        .collect();
    read.sort_by_key(|(seq, ..)| *seq);
    assert_eq!(
        (&read[0].2, &read[1].2),
        (&json!(false), &json!(true)),
        "{read:?}"
    );
    assert_ne!(read[0].1, read[1].1, "{read:?}");
    assert_eq!(read[1].1, read[2].1, "as a call of its own: {read:?}");
}

/// A code file, and every file of the repository as old as one in use: git trusts its stat.
#[cfg(unix)]
fn write_settled(repo: &Path) {
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/a.rs"), "// a\n").unwrap();
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    let mut dirs = vec![repo.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                if entry.file_name() != ".git" {
                    dirs.push(entry.path());
                }
            } else {
                std::fs::File::options()
                    .write(true)
                    .open(entry.path())
                    .unwrap()
                    .set_modified(written)
                    .unwrap();
            }
        }
    }
}
