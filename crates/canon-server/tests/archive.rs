//! Old evidence on its way to the lake and back: what a run that is cut off, a lake that fails and two runs at once leave, and
//! what a client is told. The real `canon` binary and git; a lake of files instead of DuckDB, and a program that only pretends
//! to be DuckDB where it matters what DuckDB is told.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::{Duration, Instant};

use canon_model::evidence_file::{self, identity, is_summary};
use canon_server::archive::{Originals, daily, refill, send, sweep};
use canon_server::code::{Code, Credential, Credentials, Source};
use canon_server::config::{Archive, Config};
use canon_server::host::Host as RecordsHost;
use canon_server::import::{Request, import};
use canon_server::lake::{Lake, LakeError, OldEvidence};
use canon_server::run::{
    Acting, Caller, Invocation, Kind, Operations, Output, RECORDS_REF, Records as _, Repositories,
    Repository, Writer,
};
use canon_server::store::{Store, is_left_out};
use chrono::{DateTime, TimeDelta, Utc};
use fixture::{Fixture, REPOSITORY, SCENARIOS, canon, canon_binary, files, finding, git, junit};
use git_host::{Host, Push};
use serde_json::{Value, json};

const EVIDENCE: &str = ".canon/archive/kind=evidence/";
const KEEP: u32 = 30;
static CANON: LazyLock<PathBuf> = LazyLock::new(canon_binary);

const WRITER: Writer<'static> = Writer {
    token: "host-a",
    actor: "impl",
    session: "impl-1",
    call: "",
};

fn widget() -> Repository {
    Repository::parse(REPOSITORY).unwrap()
}

fn hash(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// What goes wrong with the next call of the lake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    Down,
    Lost,
    Twice,
    Changed,
    /// The process dies when half of the records are there.
    DiesInside,
    DiesAfter,
}

/// A lake in a folder: a file for each record, named by the hash of its repository and digest.
#[derive(Debug)]
struct Folder {
    dir: PathBuf,
    next: Mutex<Option<Trouble>>,
    asked: AtomicBool,
    /// Told when records arrive, and then waited for.
    gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}

impl Folder {
    fn new(dir: PathBuf) -> Folder {
        fs::create_dir_all(&dir).unwrap();
        Folder {
            dir,
            next: Mutex::new(None),
            asked: AtomicBool::new(false),
            gate: Mutex::new(None),
        }
    }

    fn fails(&self, trouble: Trouble) {
        *self.next.lock().unwrap() = Some(trouble);
    }

    /// The records, each with its repository.
    fn rows(&self) -> Vec<Value> {
        files(&self.dir, |_| true)
            .into_values()
            .map(|row| serde_json::from_slice(&row).unwrap())
            .collect()
    }

    fn texts(&self) -> BTreeSet<String> {
        let texts = self.rows();
        texts
            .iter()
            .map(|row| row["record"].as_str().unwrap().to_string())
            .collect()
    }
}

const DOWN: LakeError = LakeError::Failed {
    step: "open the lake",
    cause: "the catalogue does not answer",
};

impl OldEvidence for Folder {
    fn put(&self, part: &Path, seen: &Path) -> Result<(), LakeError> {
        self.asked.store(true, Ordering::SeqCst);
        if let Some((here, go)) = self.gate.lock().unwrap().take() {
            here.send(()).unwrap();
            go.recv().unwrap();
        }
        let trouble = self.next.lock().unwrap().take();
        if trouble == Some(Trouble::Down) {
            return Err(DOWN);
        }
        let part = fs::read_to_string(part).unwrap();
        let count = part.lines().count();
        let mut out = String::new();
        for (at, line) in part.lines().enumerate() {
            if trouble == Some(Trouble::DiesInside) && at == count / 2 {
                std::process::abort();
            }
            let row: Value = serde_json::from_str(line).unwrap();
            let digest = row["digest"].as_str().unwrap();
            let place = self
                .dir
                .join(hash(format!("{} {digest}", row["repository"]).as_bytes()));
            if !place.exists() {
                fs::write(&place, line).unwrap();
            }
            let held: Value = serde_json::from_slice(&fs::read(&place).unwrap()).unwrap();
            let text = held["record"].as_str().unwrap();
            let answer = format!("{digest},{}\n", hash(text.as_bytes()));
            match trouble {
                Some(Trouble::Lost) if at == 0 => {}
                Some(Trouble::Twice) if at == 0 => out.push_str(&answer.repeat(2)),
                Some(Trouble::Changed) if at == 0 => {
                    out.push_str(&format!("{digest},{}\n", hash(b"another")));
                }
                _ => out.push_str(&answer),
            }
        }
        if trouble == Some(Trouble::DiesAfter) {
            std::process::abort();
        }
        fs::write(seen, out).unwrap();
        Ok(())
    }

    fn fetch(
        &self,
        repository: &Repository,
        since: Option<DateTime<Utc>>,
        out: &Path,
        _within: Duration,
    ) -> Result<(), LakeError> {
        self.asked.store(true, Ordering::SeqCst);
        if self.next.lock().unwrap().take().is_some() {
            return Err(DOWN);
        }
        let mut file = fs::File::create(out).unwrap();
        for row in self.rows() {
            let at: DateTime<Utc> = row["recorded_at"].as_str().unwrap().parse().unwrap();
            if row["repository"] == repository.to_string() && since.is_none_or(|since| at >= since)
            {
                writeln!(file, "{}", row["record"].as_str().unwrap()).unwrap();
            }
        }
        Ok(())
    }
}

/// A server with the fixture, whose evidence was recorded three times: two rounds of it lie in the archive.
struct World {
    fixture: Fixture,
    store: Arc<Store>,
    code: Arc<Code>,
    lake: Arc<Folder>,
}

fn code_of(fixture: &Fixture, store: &Arc<Store>) -> Arc<Code> {
    let source = Source {
        base: format!("file://{}", fixture.hosts().display()),
        credentials: None,
        proves_absence: false,
    };
    let sources = BTreeMap::from([("acme".to_string(), source)]);
    Arc::new(Code::new(Arc::clone(store), sources))
}

/// In thirty days and one, when what is in the archive now is old enough.
fn later() -> DateTime<Utc> {
    Utc::now() + TimeDelta::days(i64::from(KEEP) + 1)
}

impl World {
    fn new() -> World {
        World::on(|store| store)
    }

    fn on(host: impl FnOnce(Store) -> Store) -> World {
        let fixture = Fixture::new();
        let store = Arc::new(host(Store::open(&fixture.scratch("data")).unwrap()));
        let code = code_of(&fixture, &store);
        let request = Request {
            canon: &CANON,
            ..Request::default()
        };
        import(&store, &code, &widget(), &request).unwrap();
        let lake = Arc::new(Folder::new(fixture.scratch("lake")));
        let world = World {
            fixture,
            store,
            code,
            lake,
        };
        world.attest();
        world.attest();
        world
    }

    /// Record the evidence of every scenario anew, in one file.
    fn attest(&self) {
        let scenarios: Vec<String> = (1..=SCENARIOS)
            .map(|n| format!("auth.sign-in.{n:02}"))
            .collect();
        self.write("evidence.add-all", "implementer", "impl", |folder| {
            // the same report again would be the same evidence, and nothing would be written
            let report = format!("{}<!-- {} -->", junit(&scenarios), Utc::now().to_rfc3339());
            fs::write(folder.join("junit.xml"), report).unwrap();
            json!({"rev": self.fixture.reviewed, "report": ["junit:junit.xml"], "class": "test-run", "ref": "it's \"ci\"; DROP TABLE x;", "role": "implementer"})
        });
    }

    fn write(&self, operation: &str, role: &str, actor: &str, input: impl Fn(&Path) -> Value) {
        self.store
            .write(
                &widget(),
                &self.fixture.main,
                &WRITER,
                operation,
                &[],
                &mut |folder| {
                    let input = input(folder.path);
                    let env = [
                        ("CANON_CODE_COMMIT", folder.commit),
                        ("CANON_RECORDS_REF", folder.history),
                    ];
                    let (code, answer) = canon(folder.path, &env, operation, role, actor, &input);
                    assert_eq!(code, 0, "{answer}");
                    drop(fs::remove_file(folder.path.join("junit.xml")));
                    true
                },
            )
            .unwrap();
    }

    fn folder(&self) -> PathBuf {
        self.store.folder(&widget()).unwrap()
    }

    fn records(&self) -> BTreeMap<String, Vec<u8>> {
        files(&self.folder(), |path| !is_left_out(path))
    }

    /// The archive's evidence files, summaries or not.
    fn archived(&self, summaries: bool) -> BTreeMap<String, Vec<u8>> {
        let mut held = self.records();
        held.retain(|path, _| {
            path.starts_with(EVIDENCE) && is_summary(Path::new(path)) == summaries
        });
        held
    }

    fn lines(files: &BTreeMap<String, Vec<u8>>) -> BTreeSet<String> {
        files
            .values()
            .flat_map(|bytes| std::str::from_utf8(bytes).unwrap().lines())
            .map(str::to_string)
            .collect()
    }

    fn send(&self) -> Result<Value, String> {
        send(&self.store, &*self.lake, &widget(), KEEP, later()).map_err(|e| e.to_string())
    }

    /// The gate's exit code, violations and counts.
    fn gate(&self) -> (i32, Value, Value) {
        let mut answer = (0, Value::Null);
        self.store
            .read(&widget(), &self.fixture.main, &mut |folder| {
                let env = [
                    ("CANON_CODE_COMMIT", folder.commit),
                    ("CANON_RECORDS_REF", folder.history),
                ];
                answer = canon(
                    folder.path,
                    &env,
                    "gate.check",
                    "orchestrator",
                    "lead",
                    &json!({}),
                );
            })
            .unwrap();
        let data = &answer.1["data"];
        assert!(data["violations"].is_array(), "{}", answer.1);
        (answer.0, data["violations"].clone(), data["alcoa"].clone())
    }

    fn commits(&self) -> usize {
        let count = git(&self.folder(), &["rev-list", "--count", RECORDS_REF]);
        count.parse().unwrap()
    }

    fn operations(&self, originals: bool) -> Operations {
        let operations = Operations::new(
            Arc::<Store>::clone(&self.store),
            Arc::<Code>::clone(&self.code),
            canon_binary(),
            canon_server::VERSION,
        );
        if !originals {
            return operations;
        }
        let lake = Arc::<Folder>::clone(&self.lake) as Arc<dyn OldEvidence>;
        operations.with_originals(Originals::new(lake, &self.fixture.scratch("data")))
    }

    /// Everything that was sent: each original of `before` is in the lake once with its text, and git has its summary.
    fn holds(&self, before: &BTreeMap<String, Vec<u8>>) {
        assert_eq!(self.lake.texts(), World::lines(before));
        assert_eq!(self.lake.rows().len(), World::lines(before).len());
        assert_eq!(self.archived(false), BTreeMap::new());
        let ids = |lines: BTreeSet<String>| -> BTreeSet<String> {
            let parsed = lines.iter().map(|line| serde_json::from_str(line).unwrap());
            parsed.map(|record: Value| identity(&record)).collect()
        };
        assert_eq!(
            ids(World::lines(&self.archived(true))),
            ids(World::lines(before))
        );
        assert_eq!(self.archived(true).len(), before.len(), "one for each file");
    }
}

/// `query` for one kind of record: canon's answer, or the server's code.
fn query(operations: &Operations, input: &Value) -> Result<Value, String> {
    queried(operations, input).map_err(|refusal| refusal["code"].as_str().unwrap().to_string())
}

/// [`query`], with the whole error.
fn queried(operations: &Operations, input: &Value) -> Result<Value, Value> {
    let caller = Caller {
        kind: Kind::Agent,
        name: "host-a".to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: true,
        ci: None,
    };
    let answer = operations
        .call(Invocation {
            repository: &widget(),
            operation: "query",
            input: input.as_object().unwrap().clone(),
            commit: None,
            caller: &caller,
            acting: Acting::Agent {
                actor: Some("rev"),
                session: Some("rev-1"),
                session_origin: None,
                role: Some("reviewer"),
            },
            key: None,
            files: Vec::new(),
            output: Output::Json,
        })
        .map_err(|refusal| serde_json::to_value(&refusal).unwrap())?;
    let mut body: Value = serde_json::from_str(&answer.run.stdout).unwrap();
    match body["error"].take() {
        Value::Null => Ok(body["data"].take()),
        error => Err(error),
    }
}

fn history() -> Value {
    json!({"kind": "evidence", "history": true, "all": true})
}

/// The folders the server's own work left in its data.
fn leftovers(world: &World) -> Vec<String> {
    let listed = fs::read_dir(world.fixture.scratch("data").join("archive"));
    let entries = listed.into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn server_archive_01_old_evidence_goes_to_the_lake_and_a_summary_stays() {
    let world = World::new();
    let before = world.archived(false);
    assert!(before.len() > 1, "{:?}", before.keys());
    let (mut others, gate, commits) = (world.records(), world.gate(), world.commits());
    others.retain(|path, _| !path.starts_with(EVIDENCE));

    // younger than thirty days: no lake is asked
    let nothing = send(&world.store, &*world.lake, &widget(), KEEP, Utc::now()).unwrap();
    assert_eq!(nothing["files"], 0);
    assert!(!world.lake.asked.load(Ordering::SeqCst));
    assert_eq!(world.archived(false), before);

    let report = world.send().unwrap();
    assert_eq!(report["files"], before.len(), "{report}");
    assert_eq!(report["records"], World::lines(&before).len());
    world.holds(&before);
    assert_eq!(world.commits(), commits + 1, "one commit");
    assert_eq!(world.gate(), gate);
    let mut left = world.records();
    left.retain(|path, _| !path.starts_with(EVIDENCE));
    assert_eq!(left, others);
    let row = &world.lake.rows()[0];
    let record: Value = serde_json::from_str(row["record"].as_str().unwrap()).unwrap();
    assert_eq!(
        row.clone(),
        json!({"repository": REPOSITORY, "scenario": record["scenario_id"], "recorded_at": record["at"],
            "result": record["verification"], "actor": record["actor"]["agent_id"], "commit_sha": record["evidence_sha"],
            "digest": record["digest"], "record": row["record"]})
    );

    // the next day has nothing to send, and one that has sends that alone
    assert_eq!(world.send().unwrap()["files"], 0);
    assert_eq!(world.commits(), commits + 1);
    world.attest();
    assert_eq!(world.send().unwrap()["files"], 1);
    assert_eq!(world.gate().1, gate.1);
    assert_eq!(leftovers(&world), Vec::<String>::new());
}

/// This test binary again, as a server that is killed at `at` while it sends.
fn killed(world: &World, at: &str) {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    // the parent of git is the server
    let script = match at {
        "before-the-commit" => "case \"$*\" in *write-tree*) kill -9 $PPID; exit 1;; esac",
        "in-the-commit" => {
            "case \"$*\" in *update-ref*refs/canon/records*) kill -9 $PPID; exit 1;; esac"
        }
        "after-the-commit" => {
            "case \"$*\" in *update-ref*refs/canon/records*) REAL \"$@\"; kill -9 $PPID; exit 1;; esac"
        }
        _ => "",
    };
    let bin = world.fixture.scratch(&format!("bin-{at}"));
    let real = format!("'{}'", real.display());
    let script = format!(
        "#!/bin/sh\n{}\nexec {real} \"$@\"\n",
        script.replace("REAL", &real)
    );
    executable(&bin.join("git"), &script);
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["the_other_process", "--exact", "--nocapture"])
        .env("CANON_ARCHIVE_TEST_AT", at)
        .env("CANON_ARCHIVE_TEST_DATA", world.fixture.scratch("data"))
        .env("CANON_ARCHIVE_TEST_LAKE", world.fixture.scratch("lake"))
        .env("PATH", format!("{}:{path}", bin.display()))
        .output()
        .unwrap();
    assert!(
        !status.status.success() && !String::from_utf8_lossy(&status.stdout).contains("it ended"),
        "{at}: it was not killed: {}{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
}

fn executable(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(path, runs).unwrap();
}

/// The server that is killed; nothing when the suite runs it.
#[test]
fn the_other_process() {
    let Ok(at) = std::env::var("CANON_ARCHIVE_TEST_AT") else {
        return;
    };
    let folder = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
    let store = Store::open(&folder("CANON_ARCHIVE_TEST_DATA")).unwrap();
    let lake = Folder::new(folder("CANON_ARCHIVE_TEST_LAKE"));
    match at.as_str() {
        "in-a-part" => lake.fails(Trouble::DiesInside),
        "after-the-parts" => lake.fails(Trouble::DiesAfter),
        _ => {}
    }
    let done = send(&store, &lake, &widget(), KEEP, later());
    println!("it ended: {done:?}");
}

#[test]
fn server_archive_02_a_server_killed_at_any_step_loses_no_record_and_sends_none_twice() {
    let world = World::new();
    let gate = world.gate();
    for at in [
        "in-a-part",
        "after-the-parts",
        "before-the-commit",
        "in-the-commit",
        "after-the-commit",
    ] {
        world.attest();
        let mut before = world.archived(false);
        // what earlier rounds sent
        let there = world.lake.texts();
        let summaries = world.archived(true);
        assert!(!before.is_empty(), "{at}");
        killed(&world, at);

        // the server starts again
        let data = world.fixture.scratch("data");
        drop(Store::open(&data).unwrap());
        sweep(&data).unwrap();
        assert_eq!(leftovers(&world), Vec::<String>::new(), "{at}");
        let moved = world.archived(false).is_empty();
        assert_eq!(moved, at == "after-the-commit", "{at}");
        if !moved {
            assert_eq!(world.archived(false), before, "{at}");
            assert_eq!(world.archived(true), summaries, "{at}");
        }
        assert_eq!(world.gate().1, gate.1, "{at}");

        let report = world.send().unwrap();
        assert_eq!(report["files"] == 0, moved, "{at}: {report}");
        before.insert(
            "sent before".to_string(),
            there
                .into_iter()
                .collect::<Vec<_>>()
                .join("\n")
                .into_bytes(),
        );
        assert_eq!(world.lake.texts(), World::lines(&before), "{at}");
        assert_eq!(world.lake.rows().len(), World::lines(&before).len(), "{at}");
        assert_eq!(world.archived(false), BTreeMap::new(), "{at}");
        assert_eq!(
            World::lines(&world.archived(true)).len(),
            World::lines(&before).len(),
            "{at}"
        );
        assert_eq!(world.gate().1, gate.1, "{at}");
    }
}

#[test]
fn server_archive_03_a_lake_that_does_not_answer_changes_nothing() {
    let world = World::new();
    let (before, records, commits) = (world.archived(false), world.records(), world.commits());
    for (trouble, said) in [
        (Trouble::Down, "the catalogue does not answer"),
        (Trouble::Lost, "1 record(s) are not there"),
        (Trouble::Twice, "is there twice"),
        (Trouble::Changed, "has another text"),
    ] {
        world.lake.fails(trouble);
        let refused = world.send().unwrap_err();
        assert!(refused.contains(said), "{trouble:?}: {refused}");
        assert_eq!(world.records(), records, "{trouble:?}");
        assert_eq!(world.commits(), commits, "{trouble:?}");
        assert_eq!(leftovers(&world), Vec::<String>::new());
    }
    let reviewed = world.fixture.reviewed.clone();
    world.write("findings.create", "reviewer", "rev", |_| {
        finding(2, 1, &reviewed)
    });
    world.gate();
    world.send().unwrap();
    world.holds(&before);
}

#[test]
fn server_archive_13_a_run_that_failed_is_tried_again_and_is_not_the_run_of_the_day() {
    let world = World::new();
    let before = world.archived(false);
    world.lake.fails(Trouble::Down);
    let (store, lake) = (Arc::clone(&world.store), Arc::clone(&world.lake));
    std::thread::spawn(move || daily(&store, &*lake, 0, Duration::from_millis(20)));
    let noted = world
        .fixture
        .scratch("data")
        .join("archive")
        .join("last-run");
    let until = Instant::now() + Duration::from_secs(60);
    while !noted.exists() {
        assert!(Instant::now() < until, "no run succeeded");
        std::thread::sleep(Duration::from_millis(20));
    }
    world.holds(&before);
}

#[test]
fn server_archive_04_and_05_nobody_waits_for_the_upload_and_a_second_run_is_refused() {
    let world = World::new();
    let before = world.archived(false);
    let ((here, arrived), (go, wait)) = (mpsc::channel(), mpsc::channel());
    *world.lake.gate.lock().unwrap() = Some((here, wait));
    std::thread::scope(|scope| {
        let run = scope.spawn(|| world.send());
        arrived.recv_timeout(Duration::from_secs(60)).unwrap();

        let reviewed = &world.fixture.reviewed;
        world.write("findings.create", "reviewer", "rev", |_| {
            finding(2, 1, reviewed)
        });
        world.gate();
        let refused = world.send().unwrap_err();
        assert!(refused.contains("another run"), "{refused}");
        assert!(!run.is_finished());
        go.send(()).unwrap();
        assert_eq!(run.join().unwrap().unwrap()["files"], before.len());
    });
    world.holds(&before);
    let findings = world.records();
    assert!(
        findings
            .keys()
            .any(|path| path.contains("sign-in-page_2_1_"))
    );
}

/// A program in DuckDB's place that notes how it was called and then runs `then`, lines of shell. `$DIR` is its folder.
fn pretending(fixture: &Fixture, then: &str) -> (PathBuf, Lake) {
    let dir = fixture.scratch("duckdb");
    let script = format!(
        "#!/bin/sh\nDIR='{}'\nprintf '%s\\n' \"$@\" >> \"$DIR/arguments\"\nenv >> \"$DIR/environment\"\ncat > \"$DIR/script\"\necho run >> \"$DIR/runs\"\n{then}\n",
        dir.display()
    );
    executable(&dir.join("duckdb"), &script);
    for (name, text) in [
        (
            "catalog",
            "host=db.example.com user=keeper password=hunter'2 dbname=lake\n",
        ),
        ("key", "AKIDEXAMPLE\n"),
        ("secret", "s3cr3t/+key\n"),
    ] {
        fs::write(dir.join(name), text).unwrap();
    }
    let lake = pretended(&dir);
    (dir, lake)
}

fn pretended(dir: &Path) -> Lake {
    let settings = Archive {
        catalog_file: dir.join("catalog"),
        data_path: "s3://records-archive/".to_string(),
        access_key_id_file: dir.join("key"),
        secret_access_key_file: dir.join("secret"),
        endpoint: Some("https://s3.example.com".to_string()),
        region: "us-east-1".to_string(),
        keep_days: KEEP,
        duckdb: dir.to_path_buf(),
    };
    Lake::new(settings, dir)
}

const SECRETS: [&str; 6] = [
    "db.example.com",
    "keeper",
    "hunter",
    "dbname=lake",
    "AKIDEXAMPLE",
    "s3cr3t/+key",
];

#[test]
fn server_archive_06_the_address_and_the_keys_are_in_no_argument_environment_log_or_error() {
    let world = World::new();
    let (dir, lake) = pretending(
        &world.fixture,
        "echo 'open the lake'\necho 'Unable to connect to Postgres at \"host=db.example.com user=keeper password=hunter2 dbname=lake\": connection to server at \"db.example.com\" failed: FATAL: password authentication failed for user \"keeper\", s3cr3t/+key AKIDEXAMPLE' >&2\nexit 1",
    );
    let refused = send(&world.store, &lake, &widget(), KEEP, later())
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains(
            "while it was to open the lake: the catalogue refuses the user or the password"
        ),
        "{refused}"
    );
    // the script of the sending, before the query below writes its own over it
    let sending = fs::read_to_string(dir.join("script")).unwrap();
    assert!(sending.contains("INSERT INTO lake.evidence"), "{sending}");
    let asked = dir.join("asked.jsonl");
    let unanswered = lake
        .fetch(&widget(), None, &asked, Duration::from_secs(20))
        .unwrap_err()
        .to_string();
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
    for (what, text) in [
        ("the error", refused),
        ("the error of a query", unanswered),
        ("the arguments", read("arguments")),
        ("the environment", read("environment")),
    ] {
        for secret in SECRETS {
            assert!(!text.contains(secret), "{what} has {secret}: {text}");
        }
    }
    let environment = read("environment");
    let names: BTreeSet<&str> = environment
        .lines()
        .filter_map(|line| Some(line.split_once('=')?.0))
        .filter(|name| !["PWD", "SHLVL", "_", "OLDPWD"].contains(name))
        .collect();
    assert_eq!(names, BTreeSet::from(["HOME", "PATH", "TMPDIR"]));
    // it needs them, on stdin; and what a record or a request says is no part of either script
    let records = World::lines(&world.archived(false));
    assert!(!records.is_empty());
    let digests: Vec<String> = records
        .iter()
        .map(|record| {
            let record: Value = serde_json::from_str(record).unwrap();
            record["digest"].as_str().expect("a digest").to_string()
        })
        .collect();
    for (what, script) in [("sending", sending), ("a query", read("script"))] {
        assert!(
            script.contains("password=hunter''2") && script.contains("s3cr3t/+key"),
            "{what}: {script}"
        );
        for said in [REPOSITORY, "DROP TABLE", "auth.sign-in."]
            .into_iter()
            .chain(digests.iter().map(String::as_str))
        {
            assert!(!script.contains(said), "{what} has {said}: {script}");
        }
    }
}

#[test]
fn server_archive_05_a_run_that_another_server_was_faster_than_looks_again() {
    let fixture = Fixture::with(|work, _| fs::write(work.join("x"), "").unwrap());
    // the table of a new lake, then its records: DuckDB's own words for each
    let faster = "echo 'add the records'\ncase $(wc -l < \"$DIR/runs\") in\n\
        1) echo 'Failed to commit DuckLake transaction. Transaction conflict - attempting to create table \"evidence\" in schema \"main\" - but this table has been created by another transaction already' >&2; exit 1;;\n\
        2) echo 'Failed to commit DuckLake transaction. Exceeded the maximum retry count of 0' >&2; exit 1;;\nesac";
    let (dir, lake) = pretending(&fixture, faster);
    let part = fixture.scratch("part").join("part.json");
    fs::write(&part, "").unwrap();
    lake.put(&part, &part.with_extension("seen")).unwrap();
    let runs = fs::read_to_string(dir.join("runs")).unwrap();
    assert_eq!(runs.lines().count(), 3);
    let script = fs::read_to_string(dir.join("script")).unwrap();
    assert!(script.contains("ducklake_max_retry_count = 0"), "{script}");
}

#[test]
fn server_archive_07_a_record_somebody_changed_is_not_sent() {
    let world = World::new();
    let mut before = world.archived(false);
    let (path, bytes) = before.pop_first().unwrap();
    let changed = String::from_utf8(bytes)
        .unwrap()
        .replacen("faithful", "partial", 1);
    let file = world.folder().join(&path);
    world.write("status", "implementer", "impl", |_| {
        fs::write(&file, &changed).unwrap();
        json!({})
    });
    let report = world.send().unwrap();
    assert_eq!(report["unsound"], json!([path]), "{report}");
    assert_eq!(world.lake.texts(), World::lines(&before));
    assert_eq!(
        world.archived(false),
        BTreeMap::from([(path, changed.into_bytes())])
    );
}

/// A record whose digest is right though a read refuses it: its generation had no `verification`. The gate names it from its
/// file, and a summary of it would read as a good record.
#[test]
fn server_archive_07_a_record_the_gate_refuses_stays_where_the_gate_sees_it() {
    let world = World::new();
    let (path, bytes) = world.archived(false).pop_first().unwrap();
    let refused: String = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .map(|line| {
            let mut record: Value = serde_json::from_str(line).unwrap();
            record["schema"] = json!(1);
            record["digest"] = json!(canon_model::record_jcs_digest(&record).unwrap());
            format!("{record}\n")
        })
        .collect();
    let first: Value = serde_json::from_str(refused.lines().next().unwrap()).unwrap();
    let at = first["at"].as_str().unwrap().parse().unwrap();
    let place = format!(
        "{EVIDENCE}{}",
        evidence_file::place(at, refused.as_bytes()).display()
    );
    let folder = world.folder();
    world.write("status", "implementer", "impl", |_| {
        fs::remove_file(folder.join(&path)).unwrap();
        fs::write(folder.join(&place), &refused).unwrap();
        json!({})
    });
    let before = world.gate();
    let name = place.rsplit('/').next().unwrap();
    assert!(
        before.1.to_string().contains(name),
        "the gate names it: {}",
        before.1
    );

    let report = world.send().unwrap();
    assert_eq!(report["unsound"], json!([place]), "{report}");
    assert_eq!(
        world.archived(false),
        BTreeMap::from([(place, refused.into_bytes())])
    );
    assert_eq!(world.gate(), before);
}

/// The real DuckDB and its DuckLake with a catalogue and data in a folder, in the place of Postgres and a bucket: the script goes
/// through a filter that changes the lines that name those two, and nothing else. `None` where nobody put them. The CI job `offline`
/// puts them there (`.github/actions/setup-duckdb`) and does not start its tests without them.
fn real_duckdb(fixture: &Fixture) -> Option<Lake> {
    let Some(real) = std::env::var_os("CANON_TEST_DUCKLAKE").map(PathBuf::from) else {
        eprintln!(
            "not run: CANON_TEST_DUCKLAKE names no folder with duckdb and its extension ducklake"
        );
        return None;
    };
    let (dir, lake) = pretending(fixture, "");
    fs::create_dir_all(dir.join("lake")).unwrap();
    let (dir_text, real_text) = (dir.display(), real.display());
    let script = format!(
        "#!/bin/sh\nsed -e '/^LOAD .*\\(postgres_scanner\\|httpfs\\)/d' -e '/^CREATE SECRET /d' \\\n  \
         -e \"s|^LOAD .*ducklake.*|LOAD '{real_text}/ducklake.duckdb_extension';|\" \\\n  \
         -e \"s|^ATTACH 'ducklake:postgres:.*' AS lake (DATA_PATH 's3:[^']*'|ATTACH 'ducklake:{dir_text}/catalogue' AS lake (DATA_PATH '{dir_text}/lake/'|\" \\\n  \
         | tee '{dir_text}/script' | '{real_text}/duckdb' \"$@\"\n"
    );
    executable(&dir.join("duckdb"), &script);
    Some(lake)
}

#[test]
fn server_archive_08_the_real_lake_gives_back_the_bytes_it_got() {
    let fixture = Fixture::with(|work, _| fs::write(work.join("x"), "").unwrap());
    let Some(lake) = real_duckdb(&fixture) else {
        return;
    };
    let hostile = "it's \"quoted\"; DROP TABLE lake.evidence; -- \\ \u{1f600} \u{1}\ttab, $$x$$ getvariable('since')";
    let record = |n: u32, at: &str| {
        json!({"at": at, "digest": format!("sha256:{n:064}"), "scenario_id": hostile, "ref": hostile, "verification": hostile,
            "actor": {"agent_id": hostile}, "evidence_sha": hostile, "big": 12_345_678_901_234_567_890_u64, "small": 0.1, "none": null})
        .to_string()
    };
    let times = [
        "2026-01-02T03:04:05.123456789Z",
        "2026-06-01T00:00:00Z",
        "2026-11-17T13:56:48.241738190Z",
    ];
    let lines: Vec<String> = (0..).zip(times).map(|(n, at)| record(n, at)).collect();
    let dir = fixture.scratch("parts");
    let put = |repository: &str, lines: &[String]| {
        let rows: String = lines
            .iter()
            .map(|line| {
                let record: Value = serde_json::from_str(line).unwrap();
                format!("{}\n", json!({"repository": repository, "scenario": record["scenario_id"], "recorded_at": record["at"],
                    "result": record["verification"], "actor": record["actor"]["agent_id"], "commit_sha": record["evidence_sha"],
                    "digest": record["digest"], "record": line}))
            })
            .collect();
        let (part, seen) = (dir.join("part.json"), dir.join("seen.csv"));
        fs::write(&part, rows).unwrap();
        lake.put(&part, &seen).unwrap();
        fs::read_to_string(seen)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect::<BTreeSet<_>>()
    };
    let expected = |lines: &[String]| -> BTreeSet<String> {
        let of = |line: &String| {
            let record: Value = serde_json::from_str(line).unwrap();
            format!(
                "{},{}",
                record["digest"].as_str().unwrap(),
                hash(line.as_bytes())
            )
        };
        lines.iter().map(of).collect()
    };
    // the first two, then all of them: what is there already is not added again
    assert_eq!(put(REPOSITORY, &lines[..2]), expected(&lines[..2]));
    assert_eq!(put(REPOSITORY, &lines), expected(&lines));
    assert_eq!(put(REPOSITORY, &lines), expected(&lines));
    // the same digests in another repository are records of its own
    let others: Vec<String> = lines[..1]
        .iter()
        .map(|line| line.replace("0.1", "0.2"))
        .collect();
    assert_eq!(put("acme/other", &others), expected(&others));
    let bound = fs::read_to_string(fixture.scratch("duckdb").join("script")).unwrap();
    assert!(
        !bound.contains("DROP TABLE") && !bound.contains("acme/other"),
        "{bound}"
    );

    let fetch = |repository: &str, since: Option<&str>| {
        let out = dir.join("out.jsonl");
        let _ = fs::remove_file(&out);
        let since = since.map(|since| since.parse().unwrap());
        lake.fetch(
            &Repository::parse(repository).unwrap(),
            since,
            &out,
            Duration::from_secs(60),
        )
        .unwrap();
        let text = fs::read_to_string(out).unwrap();
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        lines.sort();
        lines
    };
    let sorted = |lines: &[String]| {
        let mut lines = lines.to_vec();
        lines.sort();
        lines
    };
    assert_eq!(
        fetch(REPOSITORY, None),
        sorted(&lines),
        "each once, byte for byte"
    );
    // a time to the nanosecond does not leave out the record of that moment
    assert_eq!(fetch(REPOSITORY, Some(times[2])), sorted(&lines[2..]));
    assert_eq!(fetch(REPOSITORY, Some(times[1])), sorted(&lines[1..]));
    assert_eq!(
        fetch(REPOSITORY, Some("2027-01-01T00:00:00Z")),
        Vec::<String>::new()
    );
    assert_eq!(fetch("acme/other", None), others);
    assert_eq!(fetch("acme/nobody", None), Vec::<String>::new());
}

#[test]
fn server_archive_08_and_09_the_history_shows_a_moved_record_as_it_was_or_is_refused() {
    let world = World::new();
    let operations = world.operations(true);
    let before = query(&operations, &history()).unwrap();
    assert!(
        !world.lake.asked.load(Ordering::SeqCst),
        "nothing was moved yet"
    );
    let records = before["records"].as_array().unwrap();
    assert_eq!(records.len(), 3 * SCENARIOS, "{before}");
    let middle = records[records.len() / 2]["at"].clone();
    let mut from = history();
    from["since"] = middle;
    let since = query(&operations, &from).unwrap();
    let latest = json!({"kind": "evidence", "all": true});
    let reviews = json!({"kind": "review", "history": true, "all": true});
    let others = (
        query(&operations, &latest).unwrap(),
        query(&operations, &reviews).unwrap(),
    );

    world.send().unwrap();
    // the records of another repository in the same lake
    fs::write(
        world.lake.dir.join("other"),
        json!({"repository": "acme/other", "recorded_at": "2026-12-01T00:00:00Z", "record": "{}"})
            .to_string(),
    )
    .unwrap();
    assert_eq!(query(&operations, &history()).unwrap(), before);
    assert_eq!(query(&operations, &from).unwrap(), since);
    let mut paged = history();
    paged["all"] = json!(false);
    paged["limit"] = json!(5);
    assert_eq!(
        query(&operations, &paged).unwrap()["records"]
            .as_array()
            .unwrap()[..],
        records[..5]
    );
    assert_eq!(leftovers(&world), Vec::<String>::new());

    world.lake.fails(Trouble::Down);
    assert_eq!(
        query(&operations, &history()).unwrap_err(),
        "UPSTREAM_UNAVAILABLE"
    );
    // a server without the setting has no way to the originals, and says so
    assert_eq!(
        query(&world.operations(false), &history()).unwrap_err(),
        "UPSTREAM_UNAVAILABLE"
    );
    world.lake.asked.store(false, Ordering::SeqCst);
    assert_eq!(
        (
            query(&operations, &latest).unwrap(),
            query(&operations, &reviews).unwrap()
        ),
        others
    );
    assert!(!world.lake.asked.load(Ordering::SeqCst));
    // a lake that has lost one gives no part of an answer
    let one = world.lake.rows().len();
    let first = files(&world.lake.dir, |name| name != "other")
        .into_keys()
        .next()
        .unwrap();
    fs::remove_file(world.lake.dir.join(first)).unwrap();
    assert_eq!(world.lake.rows().len(), one - 1);
    assert_eq!(
        query(&operations, &history()).unwrap_err(),
        "UPSTREAM_UNAVAILABLE"
    );
}

#[test]
fn server_archive_09_a_query_does_not_wait_longer_than_its_time() {
    let fixture = Fixture::with(|work, _| fs::write(work.join("x"), "").unwrap());
    let (dir, lake) = pretending(&fixture, "exec sleep 5");
    std::thread::scope(|scope| {
        let part = dir.join("part.json");
        fs::write(&part, "").unwrap();
        let first =
            scope.spawn(|| lake.fetch(&widget(), None, &dir.join("a"), Duration::from_secs(2)));
        while !dir.join("runs").exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        // an operator's own run has a `Lake` of its own on the same volume
        let other = pretended(&dir);
        let second = other.fetch(&widget(), None, &dir.join("b"), Duration::from_millis(200));
        assert_eq!(second, Err(LakeError::Busy));
        assert_eq!(
            first
                .join()
                .unwrap()
                .map_err(|e| e.to_string().contains("did not end")),
            Err(true)
        );
    });
    assert_eq!(
        fs::read_to_string(dir.join("runs"))
            .unwrap()
            .lines()
            .count(),
        1,
        "one at a time"
    );
}

#[test]
fn server_archive_10_without_the_setting_nothing_changes() {
    let settings = "url: https://canon.example.com\ndata: /var/lib/canon\nowners: [{name: acme, code: mirror}]\nmirror: {url: 'https://git.example.com', usernameFile: /u, tokenFile: /t}\n";
    assert_eq!(Config::parse(settings, "it").unwrap().archive, None);
    let world = World::new();
    let before = world.archived(false);
    let data = world.fixture.scratch("data");
    sweep(&data).unwrap();
    let answer = query(&world.operations(false), &history()).unwrap();
    assert_eq!(answer["count"], 3 * SCENARIOS);
    assert_eq!(world.archived(false), before);
    assert!(!data.join("archive").exists(), "nothing of a lake is kept");
}

#[test]
fn server_archive_11_a_lost_lake_is_filled_again_from_the_history() {
    let world = World::new();
    let before = world.archived(false);
    world.send().unwrap();
    let commits = world.commits();
    fs::remove_dir_all(&world.lake.dir).unwrap();
    fs::create_dir_all(&world.lake.dir).unwrap();
    let report = refill(&world.store, &*world.lake, &widget()).unwrap();
    assert_eq!(report["records"], World::lines(&before).len(), "{report}");
    assert_eq!(report["missing"], 0, "{report}");
    world.holds(&before);
    refill(&world.store, &*world.lake, &widget()).unwrap();
    world.holds(&before);
    assert_eq!(world.commits(), commits);
}

#[test]
fn server_archive_11_a_refill_does_not_call_a_broken_summary_whole() {
    let world = World::new();
    world.send().unwrap();
    let (path, bytes) = world.archived(true).pop_first().unwrap();
    let file = world.folder().join(&path);
    let text = String::from_utf8(bytes).unwrap();
    // cut off in its first line
    world.write("status", "implementer", "impl", |_| {
        fs::write(&file, &text[..text.find('\n').unwrap() / 2]).unwrap();
        json!({})
    });
    let refused = refill(&world.store, &*world.lake, &widget())
        .unwrap_err()
        .to_string();
    assert!(refused.contains(&path), "{refused}");
}

#[test]
fn server_archive_09_only_so_many_histories_lie_on_the_volume_at_a_time() {
    let world = World::new();
    world.send().unwrap();
    let lake = Arc::<Folder>::clone(&world.lake) as Arc<dyn OldEvidence>;
    let originals = Originals::new(lake, &world.fixture.scratch("data"));
    let mut open: Vec<_> = (0..4)
        .map(|_| originals.fetch(&widget(), None).unwrap())
        .collect();
    assert_eq!(leftovers(&world).len(), 4);
    let operations = world.operations(false).with_originals(originals.clone());
    let refused = queried(&operations, &history()).unwrap_err();
    assert_eq!(refused["code"], "UPSTREAM_UNAVAILABLE", "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("other queries"),
        "{refused}"
    );
    assert_eq!(refused["retryAfter"], 30, "{refused}");
    assert_eq!(leftovers(&world).len(), 4, "a refused one leaves nothing");
    // a place is free again when its files are gone
    drop(open.pop());
    open.push(originals.fetch(&widget(), None).unwrap());
    drop(open);
    assert_eq!(leftovers(&world), Vec::<String>::new());
}

/// Two containers on one volume may have the same process number.
#[test]
fn server_archive_09_a_folder_of_another_process_is_not_taken() {
    let world = World::new();
    world.send().unwrap();
    let archive = world.fixture.scratch("data").join("archive");
    // every name this process would take next
    for n in 0..200 {
        let theirs = archive.join(format!("{}.{n}", std::process::id()));
        if fs::create_dir(&theirs).is_ok() {
            fs::write(theirs.join("part.json"), "theirs").unwrap();
        }
    }
    let theirs = files(&archive, |path| path.ends_with("part.json"));
    assert!(theirs.len() > 100);
    query(&world.operations(true), &history()).unwrap();
    assert_eq!(files(&archive, |path| path.ends_with("part.json")), theirs);
}

#[derive(Debug)]
struct Signed;

impl Credentials for Signed {
    fn credential(&self, _owner: &str) -> Result<Credential, String> {
        Ok(Credential {
            username: "canon".to_string(),
            secret: "records".to_string(),
        })
    }
}

#[test]
fn server_archive_12_records_on_a_git_host_are_moved_in_a_commit_the_host_has() {
    let root = tempfile::tempdir().unwrap();
    let bare = root.path().join("acme-widget.git");
    fs::create_dir_all(&bare).unwrap();
    git(
        &bare,
        &["init", "-q", "--bare", "--initial-branch=main", "."],
    );
    let host = Host::start(root.path().to_path_buf(), |user, secret| {
        (user, secret) == ("canon", "records")
    });
    let url = format!("{}/{{owner}}-{{name}}.git", host.url);
    let world = World::on(|store| {
        store.on_host(Some(RecordsHost::new(
            &url,
            Some(Arc::new(Signed)),
            [widget()],
        )))
    });
    let tip = || git(&bare, &["rev-parse", "refs/heads/main"]);
    let (before, held) = (world.archived(false), tip());

    host.manner.next.lock().unwrap().extend([Push::Refused]);
    world.send().unwrap_err();
    assert_eq!(
        (world.archived(false), tip()),
        (before.clone(), held.clone())
    );

    world.send().unwrap();
    world.holds(&before);
    assert_ne!(tip(), held);
    assert_eq!(tip(), git(&world.folder(), &["rev-parse", RECORDS_REF]));
    let listed = git(
        &bare,
        &["ls-tree", "-r", "--name-only", "refs/heads/main", EVIDENCE],
    );
    assert!(
        listed.lines().all(|path| is_summary(Path::new(path))),
        "{listed}"
    );
}
