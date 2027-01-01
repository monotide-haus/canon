//! The store: what a write that failed or was cut off leaves (nothing), reads beside writes, the product's commits and the
//! secret that fetches them, and moving a repository in, out and back from a backup. Loopback and local files only.

#[path = "../../canon-cli/tests/support/before_0631.rs"]
mod before_0631;
#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::Duration;

use base64::Engine as _;
use canon_server::backup;
use canon_server::code::{
    Code, Credential, CredentialFiles, Credentials, Source, Sources, sources as sources_of,
};
use canon_server::config::Config;
use canon_server::import::{OldHost, Request, export, import};
use canon_server::migrate::{Approval, migrate};
use canon_server::run::{
    Code as _, Folder, Found, Placed, RECORDS_REF, Records as _, Repository, StoreError, Writer,
};
use canon_server::store::{Store, is_left_out};
use fixture::{
    CHANGE, Fixture, REPOSITORY, canon, canon_binary, canon_command, files, finding, git,
};
use git_host::Host;
use serde_json::{Value, json};

const WRITER: Writer<'static> = Writer {
    token: "host-a",
    actor: "rev",
    session: "rev-1",
    call: "",
};

fn widget() -> Repository {
    Repository::parse(REPOSITORY).unwrap()
}

/// The code of `acme` below `base`, read without signing in.
fn sources(base: &str, proves_absence: bool) -> Sources {
    let source = Source {
        base: base.to_string(),
        credentials: None,
        proves_absence,
    };
    BTreeMap::from([("acme".to_string(), source)])
}

fn local(fixture: &Fixture, proves_absence: bool) -> Sources {
    sources(
        &format!("file://{}", fixture.hosts().display()),
        proves_absence,
    )
}

static CANON: LazyLock<PathBuf> = LazyLock::new(canon_binary);

/// An import of the default branch's tip.
fn plain() -> Request<'static> {
    Request {
        canon: &CANON,
        ..Request::default()
    }
}

/// The fixture moved into a store of its own.
struct Moved {
    fixture: Arc<Fixture>,
    store: Arc<Store>,
    code: Code,
    report: Value,
}

fn moved() -> Moved {
    let fixture = Fixture::new();
    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let report = import(&store, &code, &widget(), &plain()).unwrap();
    Moved {
        fixture: Arc::new(fixture),
        store,
        code,
        report,
    }
}

/// `operation` in the folder as the server runs it.
fn run(
    folder: &Folder<'_>,
    operation: &str,
    role: &str,
    actor: &str,
    input: &Value,
) -> (i32, Value) {
    let env = [
        ("CANON_CODE_COMMIT", folder.commit),
        ("CANON_RECORDS_REF", folder.history),
    ];
    canon(folder.path, &env, operation, role, actor, input)
}

impl Moved {
    fn folder(&self) -> PathBuf {
        self.store.folder(&widget()).unwrap()
    }

    fn records(&self) -> BTreeMap<String, Vec<u8>> {
        files(&self.folder(), |path| !is_left_out(path))
    }

    /// The gate's exit code and what it found.
    fn gate(&self) -> (i32, Value, u64) {
        let mut answer = (0, Value::Null);
        let revision = self
            .store
            .read(&widget(), &self.fixture.main, &mut |folder| {
                answer = run(folder, "gate.check", "orchestrator", "lead", &json!({}));
            })
            .unwrap();
        let (code, answer) = answer;
        assert!(answer["error"].is_null() || code == 1, "{answer}");
        (code, answer["data"].clone(), revision)
    }

    /// One finding, written as the server writes it: the revision.
    fn note(&self, round: usize, seq: usize) -> u64 {
        let input = finding(round, seq, &self.fixture.reviewed);
        self.store
            .write(
                &widget(),
                &self.fixture.main,
                &WRITER,
                "findings.create",
                &[],
                &mut |folder| {
                    let (code, answer) = run(folder, "findings.create", "reviewer", "rev", &input);
                    assert_eq!(code, 0, "{answer}");
                    true
                },
            )
            .unwrap()
    }
}

/// canon's scenario index, which the import builds and no product commit has.
const SCENARIO_INDEX: &str = ".canon/ledger/kind=scenario/";

fn without_index(mut records: BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
    records.retain(|path, _| !path.starts_with(SCENARIO_INDEX));
    records
}

/// What a killed canon leaves: a half-written temporary file, a record it had written already, one it had removed.
fn half_a_write(folder: &Path) {
    let findings = folder.join(format!(".canon/ledger/kind=finding/change={CHANGE}"));
    fs::write(findings.join("new_2_1_0.json.tmp.77.18a"), "{\"schema\":").unwrap();
    fs::write(findings.join("new_2_2_0.json"), "{\"schema\":").unwrap();
    let record = fs::read_dir(&findings)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("sign-in")
        })
        .unwrap();
    fs::remove_file(record).unwrap();
    fs::remove_dir_all(folder.join(SCENARIO_INDEX)).unwrap();
    fs::write(folder.join("canon.yaml"), "specs: [").unwrap();
}

#[test]
fn server_store_02_a_failed_write_and_a_half_written_one_leave_nothing_and_the_next_gate_is_as_before()
 {
    let moved = moved();
    let (before, gate) = (moved.records(), moved.gate());
    let upload = moved.fixture.scratch("uploads").join("report");
    fs::write(&upload, "<testsuites/>").unwrap();
    let placed = [Placed {
        path: "target/out/junit.xml".into(),
        source: upload,
    }];
    let input = finding(2, 1, &moved.fixture.reviewed);
    let revision = moved
        .store
        .write(
            &widget(),
            &moved.fixture.main,
            &WRITER,
            "findings.create",
            &placed,
            &mut |folder| {
                assert!(folder.path.join("target/out/junit.xml").is_file());
                // the record is written, and then the run fails
                assert_eq!(
                    run(folder, "findings.create", "reviewer", "rev", &input).0,
                    0
                );
                half_a_write(folder.path);
                false
            },
        )
        .unwrap();
    assert_eq!(revision, gate.2);
    assert_eq!(moved.records(), before);
    assert!(!moved.folder().join("target").exists());
    assert_eq!(moved.gate(), gate);

    // the same write again: the key it used is free, the record is there once
    assert_eq!(moved.note(2, 1), gate.2 + 1);
}

#[test]
fn server_store_03_a_canon_killed_at_any_moment_leaves_nothing() {
    let moved = moved();
    let (before, gate) = (moved.records(), moved.gate());
    let mut cut_off = 0;
    for millis in [0, 5, 10, 20, 30, 45, 60, 80, 110, 150] {
        moved
            .store
            .write(
                &widget(),
                &moved.fixture.main,
                &WRITER,
                "findings.create",
                &[],
                &mut |folder| {
                    let mut canon =
                        canon_command(folder.path, "findings.create", "reviewer", "rev")
                            .spawn()
                            .unwrap();
                    let input = finding(2, 1, &moved.fixture.reviewed);
                    serde_json::to_writer(canon.stdin.take().unwrap(), &input).unwrap();
                    std::thread::sleep(Duration::from_millis(millis));
                    canon.kill().unwrap();
                    cut_off += i32::from(!canon.wait().unwrap().success());
                    false
                },
            )
            .unwrap();
        assert_eq!(moved.records(), before, "killed after {millis} ms");
    }
    assert!(cut_off > 0, "no canon was cut off");
    assert_eq!(moved.gate(), gate);
}

/// This test binary again, as another process that runs [`the_other_process`] in the part `part`.
fn other_process(part: &str, dir: &Path, env: &[(&str, &str)]) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["the_other_process", "--exact", "--nocapture"])
        .env("CANON_STORE_TEST_PART", part)
        .env("CANON_STORE_TEST_DIR", dir)
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

/// A `PATH` whose `git` runs `first`, lines of shell, before the real one.
fn with_git(fixture: &Fixture, first: &str) -> String {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let bin = fixture.scratch("bin");
    let script = format!("#!/bin/sh\n{first}\nexec '{}' \"$@\"\n", real.display());
    fs::write(bin.join("git"), script).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(bin.join("git"), runs).unwrap();
    format!("{}:{path}", bin.display())
}

/// The part a test needs a process of its own for; nothing when the suite runs it.
#[test]
fn the_other_process() {
    let Ok(part) = std::env::var("CANON_STORE_TEST_PART") else {
        return;
    };
    let dir = PathBuf::from(std::env::var_os("CANON_STORE_TEST_DIR").unwrap());
    let store = Arc::new(Store::open(&dir.join("data")).unwrap());
    match part.as_str() {
        "dies-in-a-write" => {
            let done = store.write(
                &widget(),
                "",
                &WRITER,
                "findings.create",
                &[],
                &mut |folder| {
                    half_a_write(folder.path);
                    std::process::abort()
                },
            );
            unreachable!("{done:?}");
        }
        "imports" => {
            let host = std::env::var("CANON_STORE_TEST_HOST").unwrap();
            let code = Code::new(Arc::clone(&store), sources(&host, false));
            let done = import(&store, &code, &widget(), &plain());
            unreachable!("{done:?}");
        }
        "fetches" => {
            let var = |name: &str| std::env::var(name).unwrap();
            let source = Source {
                base: var("CANON_STORE_TEST_HOST"),
                credentials: Some(Arc::new(CredentialFiles {
                    username: dir.join("username"),
                    secret: dir.join("secret"),
                })),
                proves_absence: false,
            };
            let code = Code::new(
                Arc::clone(&store),
                BTreeMap::from([("acme".to_string(), source)]),
            );
            println!(
                "import: {:?}",
                import(&store, &code, &widget(), &plain()).map_err(|e| e.to_string())
            );
            for sha in var("CANON_STORE_TEST_COMMITS").split(',') {
                println!("ensure: {:?}", code.ensure(&widget(), sha));
            }
            fs::write(dir.join("secret"), "wrong-secret-9f1c\n").unwrap();
            println!("refused: {:?}", code.ensure(&widget(), &"ab".repeat(20)));
            println!("refused: {:?}", code.refresh(&widget()));
        }
        other => panic!("{other} is no part"),
    }
}

#[test]
fn server_store_04_a_server_killed_in_a_write_starts_again_as_if_the_write_never_was() {
    let moved = moved();
    let (before, gate) = (moved.records(), moved.gate());
    let dir = moved.folder().ancestors().nth(4).unwrap().to_path_buf();
    let died = other_process("dies-in-a-write", &dir, &[]);
    assert!(!died.status.success());
    assert_ne!(moved.records(), before, "the write was under way");

    // a request that comes before any restart is not answered from the half-written folder either
    assert_eq!(moved.gate(), gate);
    assert_eq!(moved.records(), before);

    let died = other_process("dies-in-a-write", &dir, &[]);
    assert!(!died.status.success());
    let restarted = Store::open(&dir.join("data")).unwrap();
    assert_eq!(moved.records(), before);
    assert_eq!(restarted.repositories().unwrap(), [widget()]);
}

#[test]
fn server_store_05_sixty_reads_during_writes_all_succeed() {
    let moved = moved();
    let (code, found, first) = moved.gate();
    let judged =
        |found: &Value| ["verdict", "violations", "reasons"].map(|member| found[member].clone());
    let alone = judged(&found);
    assert!(found["violations"].is_array(), "{found}");
    let writing = AtomicBool::new(true);
    std::thread::scope(|scope| {
        let readers: Vec<_> = (0..6)
            .map(|_| {
                scope.spawn(|| {
                    let mut during = 0;
                    for _ in 0..10 {
                        during += u32::from(writing.load(Ordering::Relaxed));
                        let (now, found, _) = moved.gate();
                        assert_eq!((now, judged(&found)), (code, alone.clone()), "{found}");
                    }
                    during
                })
            })
            .collect();
        for seq in 1..=12 {
            assert_eq!(moved.note(2, seq), first + seq as u64);
        }
        writing.store(false, Ordering::Relaxed);
        let during: u32 = readers
            .into_iter()
            .map(|reader| reader.join().unwrap())
            .sum();
        assert!(during > 0, "no read ran beside a write");
    });
}

#[test]
fn server_store_01_a_write_is_one_commit_that_names_its_writer_and_leaves_no_file_out_in_silence() {
    let moved = moved();
    let start = moved.gate().2;
    let upload = moved.fixture.scratch("uploads").join("report");
    let scenario = "auth.sign-in.13".to_string();
    fs::write(&upload, fixture::junit(std::slice::from_ref(&scenario))).unwrap();
    let commit = moved.fixture.reviewed.clone();
    let steps = [
        (
            "scenarios.create",
            "planner",
            json!({"id": scenario, "title": "One more case", "subject": "sign-in", "case": "failure", "flow": "F1", "change": fixture::CHANGE}),
        ),
        (
            "evidence.add",
            "implementer",
            json!({"scenario": scenario, "rev": commit, "report": ["junit:out/junit.xml"], "ref": "ci:2"}),
        ),
        (
            "reviews.scenario",
            "reviewer",
            json!({"scenarios": [scenario], "rev": commit, "reviewOutcome": "signed", "originalSpecRef": "brief", "actor": "rev", "session": "rev-1"}),
        ),
        ("findings.create", "reviewer", finding(2, 1, &commit)),
        (
            "findings.close",
            "implementer",
            json!({"id": "sign-in-page_2_1", "disposition": "fixed", "resolutionRev": commit, "actor": "impl"}),
        ),
        (
            "changes.create",
            "planner",
            json!({"id": "next-page", "subject": "sign-in", "title": "The next page", "actor": "impl"}),
        ),
    ];
    for (at, (operation, role, input)) in steps.into_iter().enumerate() {
        let placed = [Placed {
            path: "out/junit.xml".into(),
            source: upload.clone(),
        }];
        let files = if operation == "evidence.add" {
            &placed[..]
        } else {
            &[]
        };
        let actor = if role == "reviewer" { "rev" } else { "impl" };
        let writer = Writer {
            token: "host-a",
            actor,
            session: "s-1",
            call: "",
        };
        let revision = moved
            .store
            .write(
                &widget(),
                &commit,
                &writer,
                operation,
                files,
                &mut |folder| {
                    let (code, answer) = run(folder, operation, role, actor, &input);
                    assert_eq!(code, 0, "{operation}: {answer}");
                    true
                },
            )
            .unwrap();
        assert_eq!(revision, start + at as u64 + 1, "{operation}");
    }
    // reads that keep something of their own
    for (operation, input) in [
        ("query", json!({"kind": "review"})),
        ("search", json!({"text": "page"})),
        ("status", json!({})),
    ] {
        moved
            .store
            .read(&widget(), &commit, &mut |folder| {
                let (code, answer) = run(folder, operation, "reviewer", "rev", &input);
                assert_eq!(code, 0, "{operation}: {answer}");
            })
            .unwrap();
    }

    let folder = moved.folder();
    let held: Vec<String> = git(&folder, &["ls-tree", "-r", "--name-only", RECORDS_REF])
        .lines()
        .map(str::to_string)
        .collect();
    let there = files(&folder, |_| true);
    let lost: Vec<&String> = there
        .keys()
        .filter(|path| !held.contains(path) && !is_left_out(path))
        .collect();
    assert!(
        lost.is_empty(),
        "neither in the history nor on the list of what is left out: {lost:?}"
    );
    assert!(!folder.join("out").exists());
    let last = git(
        &folder,
        &["log", "-1", "--format=%an|%cn|%s|%b", RECORDS_REF],
    );
    assert!(last.starts_with("impl|host-a|changes.create|"), "{last}");
    assert!(
        last.contains(&format!("Canon-Code: {commit}")) && last.contains("Canon-Session: s-1"),
        "{last}"
    );
    // the history stands on the product commit it was imported from
    git(
        &folder,
        &[
            "merge-base",
            "--is-ancestor",
            &moved.fixture.main,
            RECORDS_REF,
        ],
    );
}

#[test]
fn server_store_06_a_file_of_a_request_cannot_lie_among_the_records_or_outside_the_folder() {
    let moved = moved();
    let before = moved.records();
    let source = moved.fixture.scratch("uploads").join("file");
    fs::write(&source, "x").unwrap();
    for path in [
        "../out.xml",
        "/tmp/out.xml",
        "",
        "canon.yaml",
        ".canon/ledger/kind=review/x.json",
        ".git/hooks/pre-commit",
        "a/../../out.xml",
    ] {
        let placed = [
            Placed {
                path: "ok/first.xml".into(),
                source: source.clone(),
            },
            Placed {
                path: path.into(),
                source: source.clone(),
            },
        ];
        let refused = moved
            .store
            .write(
                &widget(),
                &moved.fixture.main,
                &WRITER,
                "evidence.add",
                &placed,
                &mut |_| panic!("the run must not start"),
            )
            .unwrap_err();
        assert!(
            matches!(refused, StoreError::Invalid { .. }),
            "{path}: {refused}"
        );
        assert_eq!(files(&moved.folder(), |path| !is_left_out(path)), before);
    }
}

#[test]
fn server_store_07_two_repositories_do_not_wait_for_each_other() {
    let moved = moved();
    let other = Repository::parse("acme/gadget").unwrap();
    let twin = moved.fixture.hosts().join("acme/gadget.git");
    let from = moved.fixture.host().display().to_string();
    git(
        &moved.fixture.hosts(),
        &[
            "clone",
            "-q",
            "--mirror",
            &from,
            &twin.display().to_string(),
        ],
    );
    import(&moved.store, &moved.code, &other, &plain()).unwrap();
    // each write waits until the other one runs too
    let (one, from_one) = mpsc::channel();
    let (two, from_two) = mpsc::channel();
    std::thread::scope(|scope| {
        for (repository, here, there) in [(widget(), one, from_two), (other, two, from_one)] {
            let moved = &moved;
            scope.spawn(move || {
                let mut met = false;
                moved
                    .store
                    .write(
                        &repository,
                        &moved.fixture.main,
                        &WRITER,
                        "test",
                        &[],
                        &mut |_| {
                            here.send(()).unwrap();
                            met = there.recv_timeout(Duration::from_secs(20)).is_ok();
                            false
                        },
                    )
                    .unwrap();
                assert!(met, "{repository} waited for the other repository");
            });
        }
    });
}

#[test]
fn server_store_24_a_write_that_was_committed_is_never_answered_as_not_written() {
    let moved = moved();
    let before = moved.gate().2;
    let input = finding(2, 1, &moved.fixture.reviewed);
    let mark = moved.folder().join(".git/canon-writing");
    let answered = moved.store.write(
        &widget(),
        &moved.fixture.main,
        &WRITER,
        "findings.create",
        &[],
        &mut |folder| {
            let (code, answer) = run(folder, "findings.create", "reviewer", "rev", &input);
            assert_eq!(code, 0, "{answer}");
            // the mark cannot be removed as a file any more, which is the step after the commit
            fs::remove_file(&mark).unwrap();
            fs::create_dir(&mark).unwrap();
            true
        },
    );
    assert_eq!(answered.unwrap(), before + 1);
    let last = ["log", "-1", "--format=%s", RECORDS_REF];
    assert_eq!(git(&moved.folder(), &last), "findings.create");
    fs::remove_dir(&mark).unwrap();
    assert_eq!(moved.gate().2, before + 1);
}

#[test]
fn server_store_17_two_writers_at_once_are_both_kept_and_the_second_is_judged_on_the_first() {
    let moved = moved();
    let start = moved.gate().2;
    // two writers for each finding, all at once; the writers of the first two findings differ in their text
    let writers = [
        (1, "one"),
        (1, "other"),
        (2, "one"),
        (2, "other"),
        (3, "same"),
        (3, "same"),
    ];
    let answers: Vec<(usize, &str, i32, Value)> = std::thread::scope(|scope| {
        let running: Vec<_> = writers
            .into_iter()
            .map(|(seq, text)| {
                let moved = &moved;
                scope.spawn(move || {
                    let mut input = finding(2, seq, &moved.fixture.reviewed);
                    input["summary"] = json!(text);
                    let mut answer = (0, Value::Null);
                    moved
                        .store
                        .write(
                            &widget(),
                            &moved.fixture.main,
                            &WRITER,
                            "findings.create",
                            &[],
                            &mut |folder| {
                                answer = run(folder, "findings.create", "reviewer", "rev", &input);
                                answer.0 == 0
                            },
                        )
                        .unwrap();
                    (seq, text, answer.0, answer.1)
                })
            })
            .collect();
        running
            .into_iter()
            .map(|writer| writer.join().unwrap())
            .collect()
    });
    let records = moved.records();
    for seq in [1, 2] {
        let pair: Vec<_> = answers.iter().filter(|answer| answer.0 == seq).collect();
        let (kept, refused): (Vec<_>, Vec<_>) = pair.into_iter().partition(|answer| answer.2 == 0);
        assert_eq!((kept.len(), refused.len()), (1, 1), "finding {seq}");
        // the second writer has read the record of the first
        assert_eq!(refused[0].3["error"]["code"], "FINDING_EXISTS");
        let held: Vec<Value> = records
            .iter()
            .filter(|(path, _)| path.contains(&format!("/sign-in-page_2_{seq}_")))
            .map(|(_, bytes)| serde_json::from_slice(bytes).unwrap())
            .collect();
        assert_eq!(held.len(), 1, "finding {seq}");
        assert_eq!(held[0]["summary"], kept[0].1);
    }
    // the same finding twice: both succeed, and the second is told that it is there already
    let unchanged = answers
        .iter()
        .filter(|answer| answer.0 == 3 && answer.2 == 0)
        .map(|answer| answer.3["data"]["unchanged"] == true)
        .collect::<Vec<_>>();
    assert_eq!(unchanged.len(), 2);
    assert_ne!(unchanged[0], unchanged[1]);
    // one commit for each record that was kept, none for a refusal or a repeat
    assert_eq!(moved.gate().2, start + 3);
}

// ── the product's commits ──

const USER: &str = "reader";
const SECRET: &str = "s3cr3t-of-the-mirror-77";

fn basic() -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("{USER}:{SECRET}"))
}

#[test]
fn server_store_08_a_commit_is_fetched_when_it_is_named_and_a_force_push_does_not_remove_it() {
    let moved = moved();
    let fixture = &moved.fixture;
    let folder = moved.folder();
    let known = |sha: &str| {
        Command::new("git")
            .current_dir(&folder)
            .args(["cat-file", "-e", sha])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert_eq!(
        moved.code.tip(&widget()).unwrap().as_deref(),
        Some(fixture.main.as_str())
    );
    let first = fixture.push_code(&fixture.main, "pub fn a() {}\n", "refs/pull/2/head");
    assert!(!known(&first));
    assert_eq!(moved.code.ensure(&widget(), &first).unwrap(), Found::Found);
    // the pull request is pushed over, and a commit no ref holds any more is still found by its name
    let second = fixture.push_code(&fixture.main, "pub fn b() {}\n", "refs/pull/2/head");
    fixture.push_code(&fixture.main, "pub fn c() {}\n", "refs/pull/2/head");
    assert_eq!(moved.code.ensure(&widget(), &second).unwrap(), Found::Found);
    git(&folder, &["reflog", "expire", "--expire=now", "--all"]);
    git(&folder, &["gc", "-q", "--prune=now"]);
    assert!(known(&first) && known(&second));

    let tip = fixture.push_code(&fixture.main, "pub fn d() {}\n", "refs/heads/main");
    moved.code.refresh(&widget()).unwrap();
    assert_eq!(
        moved.code.tip(&widget()).unwrap().as_deref(),
        Some(tip.as_str())
    );
}

#[test]
fn server_store_09_github_can_say_that_a_commit_does_not_exist_and_a_mirror_cannot() {
    let moved = moved();
    let nowhere = "ab".repeat(20);
    let Found::Unreachable(why) = moved.code.ensure(&widget(), &nowhere).unwrap() else {
        panic!("a mirror may lag")
    };
    assert!(why.contains("may lag"), "{why}");
    // which of the two a code host is follows from the settings
    let settings = "url: https://canon.example.com\ndata: /srv/canon\nowners: [{name: acme, code: github-app}, {name: widgets, code: mirror}]\ngithubApp:\n  appIdFile: /app-id\n  privateKeyFile: /key\n  webhookSecretFile: /secret\n  webhookPath: /webhooks/github\nmirror:\n  url: https://git.example.com\n  usernameFile: /user\n  tokenFile: /token\n";
    let named = sources_of(&Config::parse(settings, "server.yaml").unwrap(), None);
    assert!(named["acme"].proves_absence && !named["widgets"].proves_absence);

    let github = Code::new(Arc::clone(&moved.store), local(&moved.fixture, true));
    assert_eq!(github.ensure(&widget(), &nowhere).unwrap(), Found::NotThere);
    assert_eq!(github.ensure(&widget(), "main").unwrap(), Found::NotThere);
    // a tree is there and is no commit
    let tree = git(&moved.folder(), &["rev-parse", "HEAD^{tree}"]);
    assert_eq!(github.ensure(&widget(), &tree).unwrap(), Found::NotThere);
}

#[test]
fn server_store_10_with_the_mirror_down_a_new_commit_is_unreachable_and_a_known_one_is_found() {
    let moved = moved();
    let new = moved
        .fixture
        .push_code(&moved.fixture.main, "pub fn a() {}\n", "refs/heads/next");
    let closed = {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", port.local_addr().unwrap())
    };
    for proves_absence in [false, true] {
        let down = Code::new(Arc::clone(&moved.store), sources(&closed, proves_absence));
        assert!(matches!(
            down.ensure(&widget(), &new).unwrap(),
            Found::Unreachable(_)
        ));
        assert_eq!(
            down.ensure(&widget(), &moved.fixture.reviewed).unwrap(),
            Found::Found
        );
        assert!(matches!(
            down.refresh(&widget()),
            Err(StoreError::Unavailable(_))
        ));
    }
    assert_eq!(moved.code.ensure(&widget(), &new).unwrap(), Found::Found);
}

#[test]
fn server_store_11_the_secret_of_the_mirror_is_in_no_argument_address_setting_log_or_error() {
    let fixture = Fixture::new();
    let host = Host::start(fixture.hosts(), |user, secret| {
        user == USER && secret == SECRET
    });
    let dir = fixture.scratch("server");
    fs::write(dir.join("username"), format!("{USER}\n")).unwrap();
    fs::write(dir.join("secret"), format!("{SECRET}\n")).unwrap();
    let new = fixture.push_code(&fixture.main, "pub fn a() {}\n", "refs/pull/7/head");

    // a git that writes down each command line, its own and those of every process it starts
    let log = dir.join("git.log");
    let shown = log.display();
    let path = with_git(
        &fixture,
        &format!(
            "echo \"argv: $*\" >> '{shown}'; export GIT_TRACE='{shown}' GIT_TRACE_CURL='{shown}'"
        ),
    );
    let temp = fixture.scratch("temp");
    let ran = other_process(
        "fetches",
        &dir,
        &[
            ("PATH", &path),
            ("TMPDIR", temp.to_str().unwrap()),
            ("CANON_STORE_TEST_HOST", &host.url),
            ("CANON_STORE_TEST_COMMITS", &new),
        ],
    );
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr)
    );
    assert!(ran.status.success(), "{said}");
    assert!(said.contains("import: Ok"), "{said}");
    assert!(said.contains("ensure: Ok(Found)"), "{said}");
    assert_eq!(said.matches("refused: Ok(Unreachable").count(), 1, "{said}");
    assert_eq!(
        said.matches("refused: Err(Unavailable").count(),
        1,
        "{said}"
    );

    let logged = fs::read_to_string(&log).unwrap();
    assert!(
        logged.contains("argv: fetch") && logged.contains("remote-http"),
        "the log holds the command lines:\n{logged}"
    );
    let folder = dir.join("data").join("repos").join(REPOSITORY);
    let config = fs::read_to_string(folder.join(".git/config")).unwrap();
    for (kind, secret) in [
        ("the token", SECRET),
        ("its Basic form", &basic()),
        ("the wrong token", "wrong-secret-9f1c"),
    ] {
        for (place, text) in [
            ("the command lines", &logged),
            ("the answers and the log", &said),
            ("the settings", &config),
        ] {
            assert!(!text.contains(secret), "{place} hold {kind}");
        }
    }
    let left: Vec<_> = fs::read_dir(&temp)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "left in the temporary folder: {left:?}");
}

/// What a [`listener`] saw: the `Authorization` header of each request, empty for none.
type Seen = Arc<Mutex<Vec<String>>>;

/// An HTTP server that notes who signs in and answers with `answer`.
fn listener(
    answer: impl Fn(&str) -> tiny_http::Response<std::io::Empty> + Send + 'static,
) -> (Arc<tiny_http::Server>, String, Seen) {
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let url = format!("http://{}", server.server_addr().to_ip().unwrap());
    let seen = Seen::default();
    let (serving, noted) = (Arc::clone(&server), Arc::clone(&seen));
    std::thread::spawn(move || {
        for request in serving.incoming_requests() {
            let signed = request
                .headers()
                .iter()
                .find(|header| header.field.equiv("Authorization"))
                .map_or_else(String::new, |header| header.value.to_string());
            let response = answer(&signed);
            noted.lock().unwrap().push(signed);
            // the client may have gone
            drop(request.respond(response));
        }
    });
    (server, url, seen)
}

/// A GitHub App that always gives the same token.
#[derive(Debug)]
struct App;

impl Credentials for App {
    fn credential(&self, _owner: &str) -> Result<Credential, String> {
        Ok(Credential {
            username: USER.to_string(),
            secret: SECRET.to_string(),
        })
    }
}

#[test]
fn server_store_19_a_credential_goes_to_the_host_of_the_settings_and_not_where_it_redirects() {
    let moved = moved();
    let challenge = || {
        let header =
            tiny_http::Header::from_bytes("WWW-Authenticate", "Basic realm=\"git\"").unwrap();
        tiny_http::Response::empty(401).with_header(header)
    };
    let (elsewhere, other, asked) = listener(move |_| challenge());
    let target = format!("{other}/acme/widget.git/info/refs?service=git-upload-pack");
    let (host, url, signed) = listener(move |signed| {
        if signed.is_empty() {
            return challenge();
        }
        let to = tiny_http::Header::from_bytes("Location", target.as_str()).unwrap();
        tiny_http::Response::empty(302).with_header(to)
    });
    let settings = format!(
        "url: https://canon.example.com\ndata: /srv/canon\nowners: [{{name: acme, code: github-app}}]\ngithubApp:\n  gitUrl: {url}\n  appIdFile: /app-id\n  privateKeyFile: /key\n  webhookSecretFile: /secret\n  webhookPath: /webhooks/github\n"
    );
    let config = Config::parse(&settings, "server.yaml").unwrap();
    let code = Code::new(
        Arc::clone(&moved.store),
        sources_of(&config, Some(Arc::new(App))),
    );
    assert!(matches!(
        code.refresh(&widget()),
        Err(StoreError::Unavailable(_))
    ));
    for server in [host, elsewhere] {
        server.unblock();
    }
    assert!(
        signed
            .lock()
            .unwrap()
            .contains(&format!("Basic {}", basic()))
    );
    let asked = asked.lock().unwrap();
    assert!(!asked.is_empty(), "the redirect was followed");
    assert!(
        asked.iter().all(String::is_empty),
        "the redirect was sent an Authorization header"
    );
}

// ── in, out and back ──

/// The settings and records of the commit `commit` in the checkout `work`.
fn committed(work: &Path, commit: &str) -> BTreeMap<String, Vec<u8>> {
    let names = git(
        work,
        &[
            "ls-tree",
            "-r",
            "--name-only",
            commit,
            "--",
            "canon.yaml",
            ".canon",
        ],
    );
    names
        .lines()
        .map(|name| (name.to_string(), fs::read(work.join(name)).unwrap()))
        .collect()
}

#[test]
fn server_store_12_import_export_and_restore_give_the_same_bytes() {
    let moved = moved();
    let fixture = &moved.fixture;
    let records = committed(&fixture.work(), &fixture.main);
    assert!(
        (60..=80).contains(&records.len()),
        "about 70 files: {}",
        records.len()
    );
    assert_eq!(without_index(moved.records()), records);
    assert_eq!(moved.report["files"], records.len());
    assert_eq!(moved.report["revision"], 1);
    assert_eq!(moved.report["missingCommits"], json!([]));
    assert_eq!(moved.report["otherBranches"], json!([]));
    assert!(moved.report["warning"].is_null(), "{}", moved.report);
    // the commit the records name is not on main, and is there all the same
    git(&moved.folder(), &["cat-file", "-e", &fixture.reviewed]);

    let out = fixture.scratch("out");
    export(&moved.store, &widget(), &out).unwrap();
    assert_eq!(files(&out, |_| true), records);
    assert!(
        export(&moved.store, &widget(), &out).is_err(),
        "the folder is not empty"
    );

    // a write later: the backup has it, its history and the progress database, and needs no code host
    moved.note(2, 1);
    let (now, gate) = (moved.records(), moved.gate());
    let progress = |moved: &Moved| moved.folder().join(".canon/progress.db");
    fs::write(progress(&moved), "a database").unwrap();
    assert_ne!(now, records);
    let backups = fixture.scratch("backups");
    backup::backup(&moved.store, &CANON, None, &backups).unwrap();
    let empty = Arc::new(Store::open(&fixture.scratch("after")).unwrap());
    let report = backup::restore(&empty, &widget(), &backups).unwrap();
    assert_eq!(report["revision"], 2);
    let restored = Moved {
        code: Code::new(Arc::clone(&empty), Sources::new()),
        store: empty,
        fixture: Arc::clone(&moved.fixture),
        report,
    };
    assert_eq!(restored.records(), now);
    assert_eq!(fs::read(progress(&restored)).unwrap(), b"a database");
    fs::remove_file(progress(&restored)).unwrap();
    assert_eq!(restored.gate(), gate);
    assert_eq!(
        restored
            .code
            .ensure(&widget(), &restored.fixture.reviewed)
            .unwrap(),
        Found::Found
    );
    assert_eq!(
        restored.code.tip(&widget()).unwrap(),
        moved.code.tip(&widget()).unwrap()
    );
    assert_eq!(
        restored.note(2, 2),
        3,
        "the restored repository takes writes"
    );
}

#[test]
fn server_store_13_a_second_import_and_an_owner_not_in_the_settings_are_refused() {
    let moved = moved();
    moved.note(2, 1);
    let backups = moved.fixture.scratch("backups");
    backup::backup(&moved.store, &CANON, None, &backups).unwrap();
    let records = moved.records();

    let again = import(&moved.store, &moved.code, &widget(), &plain());
    assert!(matches!(again, Err(StoreError::Exists)), "{again:?}");
    let restored = backup::restore(&moved.store, &widget(), &backups);
    assert!(matches!(restored, Err(StoreError::Exists)), "{restored:?}");
    let stranger = Repository::parse("other/widget").unwrap();
    let refused = import(&moved.store, &moved.code, &stranger, &plain());
    assert!(
        matches!(refused, Err(StoreError::Invalid { .. })),
        "{refused:?}"
    );
    assert_eq!(moved.store.repositories().unwrap(), [widget()]);
    assert_eq!(moved.records(), records);
}

#[test]
fn an_import_whose_settings_name_a_place_outside_the_repository_is_refused() {
    for settings in [
        "learn:\n  root: ../other\n",
        "specs:\n  roots:\n    - id: app\n      root: /other\n",
        "workflows:\n  root: .git/other\n",
    ] {
        let fixture = Fixture::with(|work, _| {
            fs::create_dir_all(work.join(".canon")).unwrap();
            fs::write(work.join(".canon/kept"), "x").unwrap();
            fs::write(work.join("canon.yaml"), settings).unwrap();
        });
        let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
        let code = Code::new(Arc::clone(&store), local(&fixture, false));
        let refused = import(&store, &code, &widget(), &plain());
        assert!(
            matches!(refused, Err(StoreError::Invalid { .. })),
            "{settings}: {refused:?}"
        );
        assert!(store.repositories().unwrap().is_empty());
    }
}

#[test]
fn server_store_30_an_import_takes_no_link_among_the_records() {
    for (link, to) in [
        (".canon/learn", "../../other"),
        (".canon/specs/kind=feature/area=a/b.feature", "/other"),
        ("flows", ".canon"),
    ] {
        let fixture = Fixture::with(|work, _| {
            fs::create_dir_all(work.join(".canon")).unwrap();
            fs::write(work.join(".canon/kept"), "x").unwrap();
            fs::write(work.join("canon.yaml"), "workflows:\n  root: flows\n").unwrap();
            let link = work.join(link);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(to, link).unwrap();
        });
        let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
        let code = Code::new(Arc::clone(&store), local(&fixture, false));
        let refused = import(&store, &code, &widget(), &plain());
        assert!(
            matches!(&refused, Err(StoreError::Invalid { what, problem })
                if what == link && problem.contains("holds no link")),
            "{link}: {refused:?}"
        );
        assert!(store.repositories().unwrap().is_empty());
    }
}

#[test]
fn server_store_14_a_backup_never_replaces_one_whose_records_the_repository_does_not_have() {
    let moved = moved();
    moved.note(2, 1);
    let backups = moved.fixture.scratch("backups");
    let names = || {
        let mut names: Vec<String> = fs::read_dir(backups.join("acme"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    backup::backup(&moved.store, &CANON, None, &backups).unwrap();
    moved.note(2, 2);
    backup::backup(&moved.store, &CANON, None, &backups).unwrap();
    assert_eq!(names(), ["widget"], "a later state takes the place");

    // the data is lost and the repository imported anew: what was written since the first import is in the old backup only
    let fresh = Arc::new(Store::open(&moved.fixture.scratch("fresh")).unwrap());
    let code = Code::new(Arc::clone(&fresh), local(&moved.fixture, false));
    import(&fresh, &code, &widget(), &plain()).unwrap();
    backup::backup(&fresh, &CANON, None, &backups).unwrap();
    let names = names();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(
        names[0] == "widget" && names[1].starts_with("widget@"),
        "{names:?}"
    );
    // the new state took the place, and what was there lies beside it
    for (name, store) in names.iter().zip([&fresh, &moved.store]) {
        let folder = store.folder(&widget()).unwrap();
        let bundle = backups.join("acme").join(name).join("repository.bundle");
        let saved = git(
            &folder,
            &[
                "bundle",
                "list-heads",
                bundle.to_str().unwrap(),
                RECORDS_REF,
            ],
        );
        let tip = git(&folder, &["rev-parse", RECORDS_REF]);
        assert!(saved.starts_with(&tip), "{name}: {saved} is not {tip}");
    }
}

#[test]
fn an_import_refuses_stored_evidence_that_is_a_git_lfs_pointer() {
    let fixture = Fixture::new();
    let work = fixture.work();
    let name = "ef".repeat(32);
    let stored = work.join(".canon/artifacts/sha256").join(&name);
    fs::create_dir_all(stored.parent().unwrap()).unwrap();
    let pointer =
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{name}\nsize 12345\n");
    fs::write(&stored, pointer).unwrap();
    git(&work, &["add", "-f", ".canon/artifacts"]);
    git(&work, &["commit", "-q", "-m", "canon: stored in LFS"]);
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);

    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let refused = import(&store, &code, &widget(), &plain());
    let Err(StoreError::Invalid { what, problem }) = refused else {
        panic!("{refused:?}")
    };
    assert!(
        what.ends_with(&name) && problem.contains("git LFS pointer"),
        "{what}: {problem}"
    );
    assert!(store.repositories().unwrap().is_empty());
}

/// The records of the fixture as the old remote mode kept them: a repository whose top is `.canon/`, and the product with a
/// pointer in canon.yaml. The branch `later` has two findings that never landed, `landed` was merged.
fn old_host(fixture: &Fixture) -> (PathBuf, String) {
    let host = fixture.scratch("old-host");
    git(&host, &["init", "-q", "--initial-branch=main", "."]);
    let work = fixture.work();
    for (path, bytes) in committed(&work, &fixture.main) {
        if let Some(inside) = path.strip_prefix(".canon/") {
            let to = host.join(inside);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, bytes).unwrap();
        }
    }
    fs::write(host.join("canon-layout.json"), "{\"layout\": 1}\n").unwrap();
    let commit = |message: &str| {
        git(&host, &["add", "-A", "-f"]);
        git(&host, &["commit", "-q", "-m", message]);
    };
    commit("canon: enable");
    for (branch, count) in [("landed", 1), ("later", 2)] {
        git(&host, &["switch", "-q", "-c", branch, "main"]);
        for n in 1..=count {
            let record = host.join(format!(
                "ledger/kind=finding/change={branch}/{branch}_9_{n}.json"
            ));
            fs::create_dir_all(record.parent().unwrap()).unwrap();
            fs::write(record, "{}\n").unwrap();
        }
        commit("canon: write");
        git(&host, &["switch", "-q", "main"]);
    }
    git(
        &host,
        &["merge", "-q", "--no-ff", "-m", "canon: land", "landed"],
    );

    git(&work, &["rm", "-r", "-q", "--cached", ".canon"]);
    let settings = fs::read_to_string(work.join("canon.yaml")).unwrap();
    let remote = settings.replace("mode: local", "mode: remote");
    assert_ne!(remote, settings);
    fs::write(
        work.join("canon.yaml"),
        format!("{remote}remote:\n  url: https://canon.example.com\n"),
    )
    .unwrap();
    git(&work, &["add", "canon.yaml"]);
    git(&work, &["commit", "-q", "-m", "canon: remote mode"]);
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);
    (host, settings)
}

#[test]
fn server_store_15_an_import_from_the_old_git_host_names_the_branches_it_would_leave_behind() {
    let fixture = Fixture::new();
    let (host, settings) = old_host(&fixture);
    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let url = format!("file://{}", host.display());
    let take = |leave: &[String]| {
        let records = OldHost {
            url: &url,
            credentials: None,
            leave,
        };
        import(
            &store,
            &code,
            &widget(),
            &Request {
                canon: &CANON,
                commit: None,
                records: Some(records),
            },
        )
    };
    let from_product = import(&store, &code, &widget(), &plain()).unwrap_err();
    assert!(
        from_product.to_string().contains("--records"),
        "{from_product}"
    );
    let refused = take(&[]).unwrap_err().to_string();
    assert!(
        refused.contains("later (2 records, 2 files)") && !refused.contains("landed (1"),
        "{refused}"
    );
    assert!(take(&["latr".into()]).is_err(), "a misspelt branch");
    assert!(store.repositories().unwrap().is_empty());

    let report = take(&["later".into()]).unwrap();
    assert_eq!(
        report["leftBranches"],
        json!(["later (2 records, 2 files)"])
    );
    let folder = store.folder(&widget()).unwrap();
    let entry = git(&folder, &["log", "-1", "--format=%B", RECORDS_REF]);
    assert!(
        entry.contains("Canon-Left-Branch: later (2 records, 2 files)"),
        "{entry}"
    );
    let taken = files(&folder, |_| true);
    assert_eq!(taken["canon.yaml"], settings.as_bytes());
    let findings = |name: &str| taken.keys().any(|path| path.ends_with(&format!("/{name}")));
    assert!(findings("landed_9_1.json") && !findings("later_9_1.json"));
    assert!(!taken.contains_key(".canon/canon-layout.json"));
    assert_eq!(
        git(&folder, &["for-each-ref", "refs/canon/old"]),
        "",
        "nothing of the old host's branches stays"
    );
    // the old host is as it was
    assert_eq!(
        git(&host, &["branch", "--format=%(refname:short)"]),
        "landed\nlater\nmain"
    );
}

#[test]
fn server_store_16_an_import_brings_every_commit_the_records_name_and_lists_those_that_are_nowhere()
{
    let fixture = Fixture::new();
    let work = fixture.work();
    // a finding about a commit that was never pushed
    let lost = "cd".repeat(20);
    let finding = fs::read_dir(work.join(format!(".canon/ledger/kind=finding/change={CHANGE}")))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut record: Value = serde_json::from_slice(&fs::read(&finding).unwrap()).unwrap();
    record["reviewed_sha"] = json!(lost);
    fs::write(&finding, record.to_string()).unwrap();
    git(&work, &["commit", "-q", "-a", "-m", "canon: one more"]);
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);
    // the reviewed commit is on no branch and no pull request any more
    git(&fixture.host(), &["update-ref", "-d", "refs/pull/1/head"]);

    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let report = import(&store, &code, &widget(), &plain()).unwrap();
    let missing = report["missingCommits"].as_array().unwrap();
    assert_eq!(missing.len(), 1, "{report}");
    assert_eq!(missing[0]["commit"], json!(lost));
    let named_by = finding.strip_prefix(&work).unwrap().to_str().unwrap();
    assert_eq!(missing[0]["namedBy"], json!(named_by));
    git(
        &store.folder(&widget()).unwrap(),
        &[
            "rev-parse",
            "--verify",
            &format!("refs/canon/code/{}", fixture.reviewed),
        ],
    );
}

#[test]
fn server_store_23_an_import_names_the_branches_whose_records_it_did_not_take() {
    let fixture = Fixture::new();
    let work = fixture.work();
    let write = |path: &str, text: &str| {
        let path = work.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let commit = |message: &str| {
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", message]);
    };
    // the settings keep the workflows outside `.canon/`: their definitions are records all the same
    let settings = fs::read_to_string(work.join("canon.yaml")).unwrap();
    write(
        "canon.yaml",
        &format!("{settings}workflows:\n  root: flows\n"),
    );
    commit("canon: write");
    let record = format!(".canon/ledger/kind=finding/change={CHANGE}/{CHANGE}_8_1_0a1b2c3d.json");
    let archived = record.replace("ledger", "archive");

    // landed as a squash, and main went on: it moved the record to the archive and changed the brief
    let brief = format!(".canon/changes/{CHANGE}/brief.md");
    let text = fs::read_to_string(work.join(&brief)).unwrap();
    git(&work, &["switch", "-q", "-c", "squashed"]);
    write(&record, "{}\n");
    write(&brief, &format!("{text}\nA first remark.\n"));
    commit("canon: write");
    git(&work, &["switch", "-q", "main"]);
    // only behind, with work of its own on the code
    git(&work, &["switch", "-q", "-c", "behind"]);
    write("src/lib.rs", "pub fn other() {}\n");
    commit("code");
    git(&work, &["switch", "-q", "main"]);
    git(&work, &["merge", "-q", "--squash", "squashed"]);
    commit("canon: write (#2)");
    // never landed
    git(&work, &["switch", "-q", "-c", "later"]);
    write(".canon/changes/sign-out/brief.md", "# Signing out\n");
    write(
        ".canon/ledger/kind=review/area=-/root_change_sign-out_0a1b2c3d.json",
        "{}\n",
    );
    write(
        &format!(".canon/ledger/kind=finding/change={CHANGE}/{CHANGE}_9_1_0a1b2c3d.json"),
        "{}\n",
    );
    write("flows/later.yaml", "name: later\n");
    commit("canon: write");
    git(&work, &["switch", "-q", "main"]);
    fs::create_dir_all(work.join(&archived).parent().unwrap()).unwrap();
    fs::rename(work.join(&record), work.join(&archived)).unwrap();
    write(&brief, &text);
    commit("canon: write");
    let to = fixture.host().display().to_string();
    git(
        &work,
        &["push", "-q", &to, "main", "squashed", "behind", "later"],
    );
    let main = git(&work, &["rev-parse", "main"]);

    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let report = import(&store, &code, &widget(), &plain()).unwrap();
    assert_eq!(report["commit"], json!(main));
    assert_eq!(
        report["otherBranches"],
        json!([{"branch": "later", "files": 4, "changes": [CHANGE, "sign-out"]}])
    );
    let warning = report["warning"].as_str().unwrap();
    assert!(
        warning.contains("later (4 files)") && !warning.contains('\n'),
        "{warning}"
    );
}

#[test]
fn server_store_20_an_import_brings_the_scale_and_the_schemas_the_workflows_name() {
    let fixture = Fixture::new();
    let work = fixture.work();
    let settings = fs::read_to_string(work.join("canon.yaml")).unwrap();
    let outside = [
        (
            "canon.yaml",
            format!("{settings}\nworkflows:\n  root: process\n  scale: process-scale/1.0.0.yaml\n"),
        ),
        (
            "process/base/1.0.0.yaml",
            "schema: workflow/1\nid: base\nversion: 1.0.0\ntitle: Base\nsteps:\n  - {id: look, title: Look, evidence: \
             {required: false, kind: artifact, schema: process-schemas/look.json}, next: []}\n"
                .to_string(),
        ),
        (
            "process-scale/1.0.0.yaml",
            "schema: scale/1\nversion: 1.0.0\nlevels:\n  - id: full\n    title: Full\n    criteria:\n      \
             - {id: ui, text: Touches the page?, yes: true}\n    always: [base@1.0.0]\n    steps: all\n"
                .to_string(),
        ),
        (
            "process-schemas/look.json",
            "{\"type\": \"object\"}\n".to_string(),
        ),
    ];
    for (path, text) in &outside {
        let path = work.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let (code, answer) = canon(
        &work,
        &[],
        "workflows.lock",
        "orchestrator",
        "lead",
        &json!({}),
    );
    assert_eq!(code, 0, "{answer}");
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "canon: workflows"]);
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);
    let commit = git(&work, &["rev-parse", "HEAD"]);

    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    import(&store, &code, &widget(), &plain()).unwrap();
    let taken = files(&store.folder(&widget()).unwrap(), |_| true);
    for (path, text) in &outside {
        assert_eq!(taken[*path], text.as_bytes(), "{path}");
    }
    let judged = json!({"change": CHANGE, "level": "full", "answer": ["ui=yes"]});
    store
        .write(
            &widget(),
            &commit,
            &WRITER,
            "workflows.judge",
            &[],
            &mut |folder| {
                let (code, answer) =
                    run(folder, "workflows.judge", "orchestrator", "lead", &judged);
                assert_eq!(code, 0, "{answer}");
                true
            },
        )
        .unwrap();
}

#[test]
fn server_store_18_an_import_that_was_cut_off_can_run_again_and_holds_every_record() {
    let fixture = Fixture::new();
    let dir = fixture.scratch("server");
    // the server dies when the records are in git and none of them is on the disk yet
    let path = with_git(
        &fixture,
        "if [ \"$1\" = read-tree ]; then kill -9 $PPID; exit 1; fi",
    );
    let host = format!("file://{}", fixture.hosts().display());
    let died = other_process(
        "imports",
        &dir,
        &[("PATH", &path), ("CANON_STORE_TEST_HOST", &host)],
    );
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&died.status),
        Some(9)
    );

    let store = Arc::new(Store::open(&dir.join("data")).unwrap());
    assert!(store.repositories().unwrap().is_empty());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    import(&store, &code, &widget(), &plain()).unwrap();
    let taken = files(&store.folder(&widget()).unwrap(), |path| !is_left_out(path));
    assert_eq!(
        without_index(taken),
        committed(&fixture.work(), &fixture.main)
    );
}

/// Whether `evidence approval-payload`, which reads the scenario index and never builds it, answers in `store`.
fn signs(store: &Store, fixture: &Fixture) {
    let input = json!({
        "scenario": "auth.sign-in.01", "rev": fixture.reviewed, "surfaceRef": ["effect:sign-in"], "approver": "sam",
        "approvalAt": "2030-01-01T00:00:00Z", "fingerprint": format!("sha256:{}", "ab".repeat(32)),
    });
    store
        .read(&widget(), &fixture.main, &mut |folder| {
            let (code, answer) = run(
                folder,
                "evidence.approval-payload",
                "orchestrator",
                "lead",
                &input,
            );
            assert_eq!(code, 0, "{answer}");
        })
        .unwrap();
}

#[test]
fn server_store_21_an_imported_repository_needs_no_inventory_sync() {
    let moved = moved();
    let start = moved.gate().2;
    assert_eq!(start, 1, "the index is in the commit of the import");
    signs(&moved.store, &moved.fixture);

    // after the rollback of a write that broke off
    let revision = moved
        .store
        .write(
            &widget(),
            &moved.fixture.main,
            &WRITER,
            "findings.create",
            &[],
            &mut |folder| {
                half_a_write(folder.path);
                false
            },
        )
        .unwrap();
    assert_eq!(revision, start);
    signs(&moved.store, &moved.fixture);

    // on a server that has it from a backup
    let backups = moved.fixture.scratch("backups");
    backup::backup(&moved.store, &CANON, None, &backups).unwrap();
    let other = Store::open(&moved.fixture.scratch("after")).unwrap();
    backup::restore(&other, &widget(), &backups).unwrap();
    signs(&other, &moved.fixture);
}

#[test]
fn server_store_22_an_import_whose_scenarios_cannot_be_indexed_says_why_and_leaves_nothing() {
    let fixture = Fixture::new();
    let work = fixture.work();
    let feature = files(&work, |path| path.ends_with(".feature"))
        .into_keys()
        .next()
        .unwrap();
    let text = fs::read_to_string(work.join(&feature)).unwrap();
    fs::write(
        work.join(&feature),
        format!("{text}\n  Scenario: written by hand\n    Given a page\n"),
    )
    .unwrap();
    git(&work, &["commit", "-q", "-a", "-m", "a scenario by hand"]);
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);

    let data = fixture.scratch("data");
    let store = Arc::new(Store::open(&data).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let refused = import(&store, &code, &widget(), &plain()).unwrap_err();
    assert!(matches!(refused, StoreError::Invalid { .. }), "{refused:?}");
    let refused = refused.to_string();
    assert!(
        refused.contains("written by hand") && !refused.contains(&data.display().to_string()),
        "{refused}"
    );
    let no_canon = Request {
        canon: Path::new("/nowhere/canon"),
        commit: Some(&fixture.main),
        records: None,
    };
    let broken = import(&store, &code, &widget(), &no_canon).unwrap_err();
    assert!(matches!(broken, StoreError::Unavailable(_)), "{broken:?}");
    assert!(store.repositories().unwrap().is_empty());
    assert_eq!(fs::read_dir(data.join("new")).unwrap().count(), 0);

    // the commit before it is taken as if nothing had been
    let good = Request {
        commit: Some(&fixture.main),
        ..plain()
    };
    import(&store, &code, &widget(), &good).unwrap();
    signs(&store, &fixture);
}

fn digest8(bytes: &[u8]) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
    hash.as_ref()[..4]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// How many commits the records' history has.
fn commits(folder: &Path) -> usize {
    let count = git(
        folder,
        &["rev-list", "--first-parent", "--count", RECORDS_REF],
    );
    count.parse().unwrap()
}

#[test]
fn server_store_26_a_repository_of_an_older_canon_is_moved_in_one_commit() {
    let moved = moved();
    let folder = moved.folder();
    let canon = folder.join(".canon");
    let (held, gate) = (before_0631::digests(&canon), moved.gate());
    // the records as the server of canon 0.63.0 kept them, as one write
    moved
        .store
        .write(
            &widget(),
            &moved.fixture.main,
            &WRITER,
            "findings.create",
            &[],
            &mut |folder| {
                before_0631::take_apart(&folder.path.join(".canon"), digest8);
                true
            },
        )
        .unwrap();
    assert_eq!(before_0631::digests(&canon), held);

    let mut answer = (0, Value::Null);
    moved
        .store
        .read(&widget(), &moved.fixture.main, &mut |folder| {
            let served = [
                ("CANON_CODE_COMMIT", folder.commit),
                ("CANON_RECORDS_REF", folder.history),
                ("CANON_SERVED", "1"),
            ];
            answer = fixture::canon(
                folder.path,
                &served,
                "gate.check",
                "orchestrator",
                "lead",
                &json!({}),
            );
        })
        .unwrap();
    assert_eq!(answer.0, 2, "{}", answer.1);
    assert_eq!(answer.1["error"]["code"], "MIGRATION_REQUIRED");
    let hint = answer.1["error"]["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("canon-server migrate --repository"), "{hint}");

    let before = commits(&folder);
    let done = migrate(&moved.store, &CANON, &widget(), None).unwrap();
    assert_eq!(done["changed"], true, "{done}");
    assert_eq!(commits(&folder), before + 1, "one commit");
    assert_eq!(before_0631::digests(&canon), held);
    let (code, found, _) = moved.gate();
    assert_eq!((code, found), (gate.0, gate.1));
    assert!(
        !moved
            .records()
            .keys()
            .any(|path| path.starts_with(".canon/migrate/")),
        "what the move needed for itself is not kept"
    );

    let again = migrate(&moved.store, &CANON, &widget(), None).unwrap();
    assert_eq!(again["changed"], false, "{again}");
    assert_eq!(commits(&folder), before + 1);
    moved.note(2, 1);
}

#[test]
fn a_setting_canon_no_longer_reads_goes_in_the_commit_that_moves_the_records() {
    let moved = moved();
    let folder = moved.folder();
    let settings = folder.join("canon.yaml");
    let before = std::fs::read_to_string(&settings).unwrap();
    let (held, gate) = (before_0631::digests(&folder.join(".canon")), moved.gate());
    moved
        .store
        .write(
            &widget(),
            &moved.fixture.main,
            &WRITER,
            "texts.put",
            &[],
            &mut |folder| {
                before_0631::take_apart(&folder.path.join(".canon"), digest8);
                let old = format!("handoff_templates:\n- planning\n{before}");
                std::fs::write(folder.path.join("canon.yaml"), old).unwrap();
                true
            },
        )
        .unwrap();
    let count = commits(&folder);
    let done = migrate(&moved.store, &CANON, &widget(), None).unwrap();
    let effects = done["effects"].to_string();
    assert!(effects.contains("delete handoff_templates"), "{done}");
    assert_eq!(commits(&folder), count + 1, "one commit");
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
    assert_eq!(before_0631::digests(&folder.join(".canon")), held);
    let (code, found, _) = moved.gate();
    assert_eq!((code, found), (gate.0, gate.1));
    let again = migrate(&moved.store, &CANON, &widget(), None).unwrap();
    assert_eq!(again["changed"], false, "{again}");
}

/// The policy waits for a person while the records move, and moves in one commit with their answer.
#[test]
fn the_old_keys_of_a_policy_wait_for_the_answer_of_a_person_and_hold_nothing_up() {
    let moved = moved();
    let folder = moved.folder();
    let policy = folder.join(".canon/policy.yaml");
    let old = "reviews: { max_rounds: 3 } # three\n";
    moved
        .store
        .write(
            &widget(),
            &moved.fixture.main,
            &WRITER,
            "texts.put",
            &[],
            &mut |folder| {
                before_0631::take_apart(&folder.path.join(".canon"), digest8);
                fs::write(folder.path.join(".canon/policy.yaml"), old).unwrap();
                // a brief `canon migrate` of a checkout leaves in the old format holds the policy up in neither
                let brief = folder.path.join(".canon/changes/names/brief.md");
                fs::create_dir_all(brief.parent().unwrap()).unwrap();
                fs::write(
                    brief,
                    "---\ntouches: []\n---\n# Names\n\n<!-- canon:hint keep -->\n",
                )
                .unwrap();
                let _ = fs::remove_file(folder.path.join(".canon/policy.approval.json"));
                let _ = fs::remove_dir_all(
                    folder.path.join(".canon/ledger/kind=preservation_event"),
                );
                true
            },
        )
        .unwrap();
    let done = migrate(&moved.store, &CANON, &widget(), None).unwrap();
    assert_eq!(done["changed"], true, "the records move: {done}");
    let waits = &done["warnings"][0];
    assert_eq!(waits["code"], "POLICY_MIGRATION_WAITS", "{done}");
    let said = waits["message"].as_str().unwrap();
    assert!(
        said.contains("review-rounds: error (max_rounds: 3)"),
        "{said}"
    );
    assert!(said.contains("canon-server migrate --repository"), "{said}");
    assert_eq!(fs::read_to_string(&policy).unwrap(), old);

    let count = commits(&folder);
    let answer = Approval {
        approver: "Ada",
        note: "yes, move it",
        relayed_via: "chat",
        relay_ref: "chat:9",
    };
    let done = migrate(&moved.store, &CANON, &widget(), Some(&answer)).unwrap();
    assert_eq!(done["changed"], true, "{done}");
    assert_eq!(done["warnings"], json!([]), "{done}");
    assert_eq!(commits(&folder), count + 1, "one commit");
    let text = fs::read_to_string(&policy).unwrap();
    assert!(
        text.starts_with("# A rule under `lint`") && text.contains("\nlint:\n"),
        "{text}"
    );
    let held = fs::read(folder.join(".canon/policy.approval.json")).unwrap();
    let held: Value = serde_json::from_slice(&held).unwrap();
    assert_eq!(held["approved_by"], "Ada", "{held}");
    assert_eq!(held["note"], "yes, move it", "{held}");
    let relay = json!({"role": "orchestrator", "actor": "canon-server", "tool": "chat"});
    assert_eq!(held["relay"], relay, "{held}");
    assert_eq!(held["on_behalf_of"], "Ada", "{held}");
    assert_eq!(held["quoted_from"]["source"], "chat:9", "{held}");
    assert_eq!(held["quoted_from"]["via"], "chat", "{held}");
    assert_eq!(held["quoted_from"]["exact"], "yes, move it", "{held}");
    let again = migrate(&moved.store, &CANON, &widget(), Some(&answer)).unwrap();
    assert_eq!(again["changed"], false, "{again}");
}

#[test]
fn server_store_25_an_import_moves_the_records_of_an_older_canon_before_its_first_commit() {
    let fixture = Fixture::new();
    let work = fixture.work();
    let held = before_0631::digests(&work.join(".canon"));
    before_0631::take_apart(&work.join(".canon"), digest8);
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "records of canon 0.63.0"]);
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);

    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let report = import(&store, &code, &widget(), &plain()).unwrap();
    assert!(
        report["migrated"]
            .as_array()
            .is_some_and(|did| !did.is_empty()),
        "{report}"
    );
    assert_eq!(report["revision"], 1, "{report}");
    let folder = store.folder(&widget()).unwrap();
    assert_eq!(before_0631::digests(&folder.join(".canon")), held);
    assert_eq!(
        migrate(&store, &CANON, &widget(), None).unwrap()["changed"],
        false
    );
    // the commit the records name is not on main, and was found in them all the same
    git(&folder, &["cat-file", "-e", &fixture.reviewed]);
}

#[test]
fn server_store_27_an_import_brings_the_files_in_git_lfs_and_an_export_and_a_backup_hold_them() {
    let (video, shot) = (vec![7u8; 70_000], b"\x89PNG not a pointer".to_vec());
    let fixture = Fixture::in_lfs(&[("run.mp4", &video), ("shot.png", &shot)]);
    let records = committed(&fixture.work(), &fixture.main);
    let pointers = |folder: &Path, tree: &str| -> usize {
        let args = [
            "grep",
            "-l",
            "^version https://git-lfs",
            tree,
            "--",
            ".canon/artifacts",
        ];
        git(folder, &args).lines().count()
    };
    let expected = pointers(&fixture.work(), &fixture.main);
    assert!(expected >= 2, "the product's commit holds pointers");

    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let report = import(&store, &code, &widget(), &plain()).unwrap();
    let moved = Moved {
        fixture: Arc::new(fixture),
        store,
        code,
        report,
    };
    assert!(
        without_index(moved.records()) == records,
        "the files themselves"
    );
    assert!(records.values().any(|bytes| *bytes == video));
    assert_eq!(pointers(&moved.folder(), RECORDS_REF), expected);
    let gate = moved.gate();

    let out = moved.fixture.scratch("out");
    let report = export(&moved.store, &widget(), &out).unwrap();
    assert_eq!(report["missingFiles"], json!([]));
    assert_eq!(files(&out, |_| true), records);

    let backups = moved.fixture.scratch("backups");
    assert_eq!(
        backup::backup(&moved.store, &CANON, None, &backups).unwrap()["backups"][0]["newFiles"],
        expected
    );
    // the next one adds what is new and nothing else
    assert_eq!(
        backup::backup(&moved.store, &CANON, None, &backups).unwrap()["backups"][0]["newFiles"],
        0
    );
    let empty = Arc::new(Store::open(&moved.fixture.scratch("after")).unwrap());
    let report = backup::restore(&empty, &widget(), &backups).unwrap();
    assert_eq!(report["missingFiles"], json!([]));
    let restored = Moved {
        code: Code::new(Arc::clone(&empty), Sources::new()),
        store: empty,
        fixture: Arc::clone(&moved.fixture),
        report,
    };
    assert_eq!(restored.records(), moved.records());
    assert_eq!(restored.gate(), gate);
}

#[test]
fn server_store_29_two_backups_at_once_leave_whole_files_and_a_restore_checks_each() {
    let videos: Vec<Vec<u8>> = (1..=6u8).map(|n| vec![n; 4 << 20]).collect();
    let names: Vec<String> = (1..=6).map(|n| format!("run-{n}.mp4")).collect();
    let attached: Vec<(&str, &[u8])> = names
        .iter()
        .zip(&videos)
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let fixture = Fixture::in_lfs(&attached);
    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    import(&store, &code, &widget(), &plain()).unwrap();
    let backups = fixture.scratch("backups");
    let kept = backups.join("acme/widget@files");
    // one that was killed left this
    fs::create_dir_all(&kept).unwrap();
    fs::write(kept.join(".part-7-0"), b"cut").unwrap();

    // the hourly one and an operator's own
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| backup::backup(&store, &CANON, None, &backups).unwrap());
        }
    });
    let whole = |folder: &Path| {
        let held = files(folder, |_| true);
        assert!(held.len() > videos.len(), "{:?}", held.keys());
        for (name, bytes) in held {
            let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
            let hash: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            assert!(name.ends_with(&hash), "{name} is not whole");
        }
    };
    whole(&kept);

    // a file that was cut is written again by the next backup
    let held: Vec<PathBuf> = files(&kept, |_| true)
        .into_iter()
        .filter(|(_, bytes)| videos.contains(bytes))
        .map(|(name, _)| kept.join(name))
        .collect();
    fs::write(&held[0], b"cut").unwrap();
    backup::backup(&store, &CANON, None, &backups).unwrap();
    whole(&kept);

    // one of the right size and other bytes stops a restore, which leaves nothing
    fs::write(&held[1], vec![0u8; 4 << 20]).unwrap();
    let after = Store::open(&fixture.scratch("after")).unwrap();
    let refused = backup::restore(&after, &widget(), &backups).unwrap_err();
    let name = held[1].file_name().unwrap().to_str().unwrap();
    assert!(refused.to_string().contains(name), "{refused}");
    assert!(after.repositories().unwrap().is_empty());
}

#[test]
fn server_store_28_an_import_names_the_files_in_git_lfs_that_are_nowhere() {
    let (video, shot) = (vec![7u8; 70_000], vec![8u8; 9_000]);
    let fixture = Fixture::in_lfs(&[("run.mp4", &video), ("shot.png", &shot)]);
    let held = fixture.host().join("lfs/objects");
    let lost: Vec<String> = files(&held, |_| true)
        .into_iter()
        .filter(|(_, bytes)| *bytes == shot)
        .map(|(name, _)| name)
        .collect();
    let [lost] = lost.as_slice() else {
        panic!("one file: {lost:?}");
    };
    fs::remove_file(held.join(lost)).unwrap();
    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let refused = import(&store, &code, &widget(), &plain()).unwrap_err();
    let said = refused.to_string();
    assert!(matches!(refused, StoreError::Invalid { .. }), "{said}");
    let name = lost.rsplit('/').next().unwrap();
    assert!(
        said.contains(&format!(".canon/artifacts/sha256/{name}")),
        "{said}"
    );
    assert_eq!(said.matches("sha256/").count(), 1, "{said}");
    assert!(store.repositories().unwrap().is_empty());

    // back on the host, the same import runs
    fs::write(held.join(lost), &shot).unwrap();
    import(&store, &code, &widget(), &plain()).unwrap();
}

/// The records of the page with a vocabulary of their own in `dir`: the domains `auth` and `billing`.
fn vocabulary(work: &Path, dir: &str) {
    let plugin = work.join(dir).join("acme.vocab");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("plugin.yaml"),
        "id: acme.vocab\nversion: \"0.1.0\"\nkind: project\nexports:\n  enums: enums.yaml\n",
    )
    .unwrap();
    fs::write(
        plugin.join("enums.yaml"),
        "enums:\n  domain:\n    - auth\n    - billing\n",
    )
    .unwrap();
}

/// A field canon does not know, with a key twice in it.
const TWICE: &str = "x: {a: 1, a: 2}\n";

/// A `canon.project.yaml` that activates the vocabulary of [`vocabulary`].
const PROFILE: &str =
    "defaultProfile: default\nprofiles:\n  default:\n    plugins:\n      acme.vocab: true\n";

impl Moved {
    /// The fixture with `records` in place of the plain ones, imported.
    fn with(records: impl FnOnce(&Path, &str)) -> Moved {
        let fixture = Fixture::with(|work, reviewed| {
            fixture::records(work, reviewed);
            records(work, reviewed);
        });
        let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
        let code = Code::new(Arc::clone(&store), local(&fixture, false));
        let report = import(&store, &code, &widget(), &plain()).unwrap();
        Moved {
            fixture: Arc::new(fixture),
            store,
            code,
            report,
        }
    }

    /// A write of the planner's as the server runs it, committed when canon ends well: its answer.
    fn planned(&self, operation: &str, input: &Value) -> Value {
        let mut answer = Value::Null;
        self.store
            .write(
                &widget(),
                &self.fixture.main,
                &WRITER,
                operation,
                &[],
                &mut |folder| {
                    let env = [
                        ("CANON_CODE_COMMIT", folder.commit),
                        ("CANON_RECORDS_REF", folder.history),
                        ("CANON_SERVED", "1"),
                    ];
                    let (code, said) =
                        canon(folder.path, &env, operation, "planner", "plan", input);
                    answer = said;
                    code == 0
                },
            )
            .unwrap();
        answer
    }

    /// A write with a file of the request at `path`.
    fn place(&self, path: &str) -> Result<u64, StoreError> {
        let sent = self.fixture.scratch("sent").join("file");
        fs::write(&sent, "x").unwrap();
        let placed = [Placed {
            path: path.to_string(),
            source: sent,
        }];
        self.store.write(
            &widget(),
            &self.fixture.main,
            &WRITER,
            "evidence.add",
            &placed,
            &mut |_| true,
        )
    }

    /// The code `subjects.create` refuses a domain outside the vocabulary with; null when it takes it.
    fn foreign_domain(&self, id: &str) -> Value {
        let input = json!({"id": id, "domain": "nosuchteam", "title": "Elsewhere"});
        self.planned("subjects.create", &input)["error"]["code"].clone()
    }
}

#[test]
fn server_store_31_an_import_takes_the_vocabulary_profile_and_an_export_gives_it_back() {
    let moved = Moved::with(|work, _| {
        vocabulary(work, ".canon/vocab");
        fs::write(work.join("canon.project.yaml"), PROFILE).unwrap();
    });
    let fixture = &moved.fixture;
    let mut records = committed(&fixture.work(), &fixture.main);
    records.insert("canon.project.yaml".to_string(), PROFILE.into());
    assert_eq!(moved.report["files"], records.len(), "{}", moved.report);
    assert_eq!(moved.report["leftInProduct"], json!([]));
    assert_eq!(
        moved.foreign_domain("elsewhere"),
        "SUBJECT_ARGUMENT_INVALID"
    );

    let out = fixture.scratch("out");
    export(&moved.store, &widget(), &out).unwrap();
    assert_eq!(
        fs::read(out.join("canon.project.yaml")).unwrap(),
        PROFILE.as_bytes()
    );

    let refused = moved.place("canon.project.yaml");
    assert!(
        matches!(refused, Err(StoreError::Invalid { .. })),
        "{refused:?}"
    );
}

#[test]
fn server_store_32_a_vocabulary_folder_outside_canon_is_taken_and_a_plan_folder_is_named() {
    let profile = format!("vocabDir: docs/vocab\n{PROFILE}");
    let moved = Moved::with(|work, _| {
        vocabulary(work, "docs/vocab");
        fs::write(work.join("canon.project.yaml"), &profile).unwrap();
        fs::create_dir_all(work.join("docs/plans")).unwrap();
        fs::write(work.join("docs/plans/first.md"), "# The first plan\n").unwrap();
        let settings = work.join("canon.yaml");
        let mut yaml: serde_yaml::Value =
            serde_yaml::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
        yaml["plans"]["sources"] =
            serde_yaml::from_str("[{dialect: superpowers, root: docs}]").unwrap();
        fs::write(&settings, serde_yaml::to_string(&yaml).unwrap()).unwrap();
    });
    assert_eq!(
        moved.report["leftInProduct"],
        json!([{"setting": "plans.sources[].root", "path": "docs", "files": 1}])
    );
    assert!(
        moved
            .records()
            .contains_key("docs/vocab/acme.vocab/enums.yaml")
    );
    assert!(!moved.records().contains_key("docs/plans/first.md"));
    let fixture = &moved.fixture;
    let out = fixture.scratch("out");
    export(&moved.store, &widget(), &out).unwrap();
    for file in ["plugin.yaml", "enums.yaml"] {
        let path = format!("docs/vocab/acme.vocab/{file}");
        assert_eq!(
            fs::read(out.join(&path)).unwrap(),
            fs::read(fixture.work().join(&path)).unwrap(),
            "{path}"
        );
    }
    let refused = moved.place("docs/vocab/acme.vocab/more.yaml");
    assert!(
        matches!(refused, Err(StoreError::Invalid { .. })),
        "{refused:?}"
    );
    assert_eq!(
        moved.foreign_domain("elsewhere"),
        "SUBJECT_ARGUMENT_INVALID"
    );
}

#[test]
fn server_store_33_an_import_refuses_a_vocabulary_folder_outside_the_repository() {
    // whether the import of the records and `edit` is refused naming `what`, and nothing of it stays
    let refused = |what: &str, edit: &dyn Fn(&Path)| {
        let fixture = Fixture::with(|work, reviewed| {
            fixture::records(work, reviewed);
            edit(work);
        });
        let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
        let code = Code::new(Arc::clone(&store), local(&fixture, false));
        let answered = import(&store, &code, &widget(), &plain());
        assert!(
            matches!(&answered, Err(StoreError::Invalid { what: named, .. }) if named.contains(what)),
            "{what}: {answered:?}"
        );
        assert!(store.repositories().unwrap().is_empty());
    };
    let profile = |text: String| {
        move |work: &Path| fs::write(work.join("canon.project.yaml"), &text).unwrap()
    };
    for dir in ["../vocab", "/etc", ".", ".git/vocab"] {
        refused("vocabDir", &profile(format!("vocabDir: {dir}\n{PROFILE}")));
    }
    // canon reads this profile, though a key stands twice in a field it does not know
    refused(
        "vocabDir",
        &profile(format!("vocabDir: ../vocab\n{PROFILE}{TWICE}")),
    );
    // a link where the folder would be
    refused("tools/vocab", &|work| {
        fs::create_dir_all(work.join("tools")).unwrap();
        std::os::unix::fs::symlink("/etc", work.join("tools/vocab")).unwrap();
        profile(format!("vocabDir: tools/vocab\n{PROFILE}"))(work);
    });
    // a folder where the profile would be
    refused("canon.project.yaml", &|work| {
        fs::create_dir_all(work.join("canon.project.yaml")).unwrap();
        fs::write(work.join("canon.project.yaml/kept"), "x").unwrap();
    });
}

#[test]
fn server_store_34_a_repository_imported_without_its_profile_is_put_right_with_texts_put() {
    let moved = Moved::with(|work, _| vocabulary(work, ".canon/vocab"));
    assert_eq!(moved.foreign_domain("before"), Value::Null);
    let saved = moved.planned(
        "texts.put",
        &json!({"id": "canon.project.yaml", "expected": "none", "content": PROFILE}),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(moved.foreign_domain("after"), "SUBJECT_ARGUMENT_INVALID");
    let listed = moved.planned("texts.list", &json!({}));
    assert!(
        listed["data"]["texts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|text| text["path"] == "canon.project.yaml" && text["kind"] == "settings"),
        "{listed}"
    );
}

#[test]
fn server_store_35_a_profile_that_does_not_pass_the_check_is_refused_and_taken_back() {
    let moved = Moved::with(|work, _| vocabulary(work, ".canon/vocab"));
    let records = moved.records();
    let absent = PROFILE.replace("acme.vocab", "acme.other");
    let outside = |dir: &str| format!("vocabDir: {dir}\n{PROFILE}");
    for profile in [
        absent,
        "profiles: [\n".to_string(),
        outside("../../elsewhere"),
        outside("/etc"),
        outside("."),
        outside(".git/vocab"),
        outside("../../elsewhere") + TWICE,
        // no plugin is asked for, so nothing but the folder itself can be refused
        format!("defaultProfile: default\nvocabDir: ../../elsewhere\n{TWICE}"),
    ] {
        let refused = moved.planned(
            "texts.put",
            &json!({"id": "canon.project.yaml", "expected": "none", "content": profile}),
        );
        assert_eq!(
            refused["error"]["code"], "TEXT_INVALID",
            "{profile}: {refused}"
        );
        assert_eq!(moved.records(), records, "{profile}");
    }

    // however a profile came to stand there, a server's canon reads no folder outside the repository's
    let elsewhere = moved.fixture.scratch("elsewhere");
    vocabulary(&elsewhere, ".");
    let enums = elsewhere.join("acme.vocab/enums.yaml");
    fs::write(&enums, "enums:\n  domain:\n    - only-elsewhere\n").unwrap();
    let folder = moved.folder();
    std::os::unix::fs::symlink(&elsewhere, folder.join("linked")).unwrap();
    for dir in [elsewhere.to_str().unwrap(), "linked"] {
        fs::write(folder.join("canon.project.yaml"), outside(dir)).unwrap();
        let input = json!({"id": "probe", "domain": "nosuchteam", "title": "Probe"});
        let env = [("CANON_SERVED", "1")];
        let (_, answer) = canon(&folder, &env, "subjects.create", "planner", "plan", &input);
        assert!(
            !answer.to_string().contains("only-elsewhere"),
            "{dir}: {answer}"
        );
        drop(fs::remove_dir_all(
            folder.join(".canon/ledger/kind=subject"),
        ));
    }
}

#[test]
fn server_store_36_an_import_keeps_a_doubled_record_under_another_name_once_and_names_one_that_differs()
 {
    let mut names = Vec::new();
    let fixture = Fixture::with(|work, reviewed| {
        fixture::records(work, reviewed);
        let below = |dir: &str| {
            let found = files(&work.join(dir), |_| true);
            format!("{dir}/{}", found.keys().next().expect("a record"))
        };
        // a copy of the subject in the archive, and a finding under another name that nothing else holds
        let original = below(".canon/ledger/kind=subject");
        let copy = ".canon/archive/kind=subject/sign-in_00000000.json".to_string();
        fs::create_dir_all(work.join(".canon/archive/kind=subject")).unwrap();
        fs::copy(work.join(&original), work.join(&copy)).unwrap();
        let finding = below(".canon/ledger/kind=finding");
        let renamed = Path::new(&finding)
            .with_file_name("finding_00000000.json")
            .display()
            .to_string();
        fs::rename(work.join(&finding), work.join(&renamed)).unwrap();
        names = vec![original, copy, renamed];
    });
    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let report = import(&store, &code, &widget(), &plain()).unwrap();
    let [original, copy, renamed] = &*names else {
        panic!("{names:?}")
    };

    let taken = files(&store.folder(&widget()).unwrap(), |path| !is_left_out(path));
    assert!(taken.contains_key(original), "{report:#}");
    assert!(taken.contains_key(renamed), "{report:#}");
    assert!(!taken.contains_key(copy), "{report:#}");
    let effects = report["migrated"].as_array().expect("what was moved");
    assert!(
        effects.iter().any(|effect| {
            let effect = effect.as_str().unwrap_or_default();
            effect.contains("1 record(s) that stand in two places")
                && effect.contains(copy.as_str())
        }),
        "{report:#}"
    );
    let warnings = report["warnings"].as_array().expect("warnings");
    assert_eq!(warnings.len(), 1, "{report:#}");
    assert_eq!(warnings[0]["code"], "RECORD_MISNAMED", "{report:#}");
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains(renamed.as_str()),
        "{report:#}"
    );
}

#[test]
fn server_store_36_an_import_stops_at_a_renamed_evidence_file_and_says_how_to_put_it_right() {
    let name = "20261012T000000000Z_00000000.jsonl";
    let fixture = Fixture::with(|work, reviewed| {
        fixture::records(work, reviewed);
        let evidence = work.join(".canon/ledger/kind=evidence");
        let found = files(&evidence, |_| true);
        let file = evidence.join(found.keys().next().expect("an evidence file"));
        fs::rename(&file, file.with_file_name(name)).unwrap();
    });
    let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
    let code = Code::new(Arc::clone(&store), local(&fixture, false));
    let refused = import(&store, &code, &widget(), &plain())
        .unwrap_err()
        .to_string();
    for said in [
        "MIGRATION_INVALID",
        name,
        "restore the file in the product repository under its right name",
    ] {
        assert!(refused.contains(said), "{said}: {refused}");
    }
}
