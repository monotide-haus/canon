//! Records that live on a git host: a write is answered when the host has it, and whatever happens to a push, its answer or the
//! host, no record is lost in silence and none is written twice. The real `canon` binary and git's own HTTP server on
//! loopback.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use canon_server::backup::{backup, restore};
use canon_server::code::{Code, Credential, Credentials, Source};
use canon_server::host::{confirm, publish, replaced, Host as RecordsHost, PINS_BRANCH};
use canon_server::import::{import, Request};
use canon_server::run::{
    Acting, Answer, Caller, Folder, Invocation, Kind, Operations, Output, Placed, Records as _,
    Repositories, Repository, StoreError, Writer, RECORDS_REF,
};
use canon_server::store::{is_left_out, Store};
use fixture::{canon, canon_binary, files, finding, git, Fixture, CHANGE, REPOSITORY};
use git_host::{Host, Push};
use serde_json::{json, Value};

const MAIN: &str = "refs/heads/main";

const WRITER: Writer<'static> = Writer {
    token: "host-a",
    actor: "rev",
    session: "rev-1",
    call: "",
};

/// Who calls: the role, the actor and the session.
type Who = (&'static str, &'static str, &'static str);

const PLANNER: Who = ("planner", "plan", "plan-1");
const REVIEWER: Who = ("reviewer", "rev", "rev-1");
const APPROVER: Who = ("orchestrator", "lead", "lead-2");

fn widget() -> Repository {
    Repository::parse(REPOSITORY).unwrap()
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

/// The fixture and a git host with an empty repository for its records.
struct World {
    fixture: Fixture,
    host: Host,
    bare: PathBuf,
}

/// One server over the data folder `data` of the world.
struct Server {
    store: Arc<Store>,
    code: Arc<Code>,
    operations: Operations,
}

fn empty(bare: &Path) {
    fs::create_dir_all(bare).unwrap();
    git(
        bare,
        &["init", "-q", "--bare", "--initial-branch=main", "."],
    );
}

impl World {
    fn new() -> World {
        World::of(Fixture::new())
    }

    fn of(fixture: Fixture) -> World {
        let root = fixture.scratch("records");
        let bare = root.join("acme-widget.git");
        empty(&bare);
        let host = Host::start(root, |user, secret| (user, secret) == ("canon", "records"));
        World {
            fixture,
            host,
            bare,
        }
    }

    /// A server that starts on `data`.
    fn server(&self, data: &str) -> Server {
        self.server_with(data, true)
    }

    /// [`World::server`], with the git host in its settings or without.
    fn server_with(&self, data: &str, hosted: bool) -> Server {
        let url = format!("{}/{{owner}}-{{name}}.git", self.host.url);
        let records = RecordsHost::new(&url, Some(Arc::new(Signed)), [widget()]);
        let store = Store::open(&self.fixture.scratch(data)).unwrap();
        let store = Arc::new(store.on_host(hosted.then_some(records)));
        let source = Source {
            base: format!("file://{}", self.fixture.hosts().display()),
            credentials: None,
            proves_absence: false,
        };
        let sources = BTreeMap::from([("acme".to_string(), source)]);
        let code = Arc::new(Code::new(Arc::clone(&store), sources));
        let operations = Operations::new(
            Arc::<Store>::clone(&store),
            Arc::<Code>::clone(&code),
            canon_binary(),
            canon_server::VERSION,
        );
        Server {
            store,
            code,
            operations,
        }
    }

    /// The world with the fixture imported by a first server.
    fn imported() -> (World, Server) {
        World::new().import()
    }

    fn import(self) -> (World, Server) {
        let world = self;
        let server = world.server("data");
        server.import().unwrap();
        assert_eq!(world.tip(), server.tip(), "the import is on the host");
        server.look().unwrap();
        (world, server)
    }

    /// The host's branch.
    fn tip(&self) -> String {
        git(&self.bare, &["rev-parse", MAIN])
    }

    fn next(&self, pushes: &[Push]) {
        self.host.manner.next.lock().unwrap().extend(pushes);
    }

    fn down(&self, down: bool) {
        self.host.manner.down.store(down, Ordering::SeqCst);
    }

    fn note(&self, seq: usize) -> Value {
        finding(2, seq, &self.fixture.reviewed)
    }

    /// How often the host's records hold each finding of round 2, by the names of their files.
    fn notes(&self) -> Vec<String> {
        let args = [
            "ls-tree",
            "-r",
            "--name-only",
            MAIN,
            ".canon/ledger/kind=finding/",
        ];
        git(&self.bare, &args)
            .lines()
            .filter_map(|path| path.split_once(&format!("{CHANGE}_2_")))
            .map(|(_, rest)| rest.split('_').next().unwrap_or_default().to_string())
            .collect()
    }

    /// The operations of the host's commits after `from`, first to last.
    fn since(&self, from: &str) -> Vec<String> {
        let range = format!("{from}..{MAIN}");
        git(&self.bare, &["log", "--reverse", "--format=%s", &range])
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn text(run: &canon_model::server::Run) -> Value {
    serde_json::from_str(&run.stdout).unwrap()
}

impl Server {
    fn folder(&self) -> PathBuf {
        self.store.folder(&widget()).unwrap()
    }

    fn tip(&self) -> String {
        git(&self.folder(), &["rev-parse", RECORDS_REF])
    }

    fn records(&self) -> BTreeMap<String, Vec<u8>> {
        files(&self.folder(), |path| !is_left_out(path))
    }

    fn import(&self) -> Result<Value, StoreError> {
        let request = Request {
            canon: &canon_binary(),
            ..Request::default()
        };
        import(&self.store, &self.code, &widget(), &request)
    }

    fn confirm(&self, commit: &str) -> Result<(), StoreError> {
        confirm(&self.store, &self.operations, &widget(), commit, "ops")
    }

    fn look(&self) -> Result<(), StoreError> {
        self.store.tend(&self.code, &widget())
    }

    fn call(
        &self,
        operation: &str,
        (role, actor, session): Who,
        input: &Value,
        key: Option<&str>,
        files: Vec<Placed>,
    ) -> Result<Answer, String> {
        let caller = Caller {
            kind: Kind::Agent,
            name: "host-a".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: true,
        };
        let repository = widget();
        self.operations
            .call(Invocation {
                repository: &repository,
                operation,
                input: input.as_object().unwrap().clone(),
                commit: None,
                caller: &caller,
                acting: Acting::Agent {
                    actor: Some(actor),
                    session: Some(session),
                    role: Some(role),
                },
                key,
                files,
                output: Output::Json,
            })
            .map_err(|refusal| refusal.code().to_string())
    }

    /// One finding as a client writes it, whose key is made of the request: canon's answer, or the server's code.
    fn write(&self, input: &Value) -> Result<Answer, String> {
        let words = input["summary"].as_str().unwrap_or_default().len();
        let key = format!("finding-{}-{words}", input["seq"]);
        self.call("findings.create", REVIEWER, input, Some(&key), Vec::new())
    }

    /// What a read says about the records beside its answer, empty when nothing.
    fn told(&self) -> String {
        let answer = self
            .call("status", REVIEWER, &json!({}), None, Vec::new())
            .unwrap();
        text(&answer.run)["meta"]["x-canon"]["note"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

fn unwritten(answer: &Result<Answer, String>) -> bool {
    answer.as_ref().err().map(String::as_str) == Some("UPSTREAM_UNAVAILABLE")
}

fn unknown(answer: &Result<Answer, String>) -> bool {
    answer.as_ref().err().map(String::as_str) == Some("WRITE_CONFIRMATION_TIMEOUT")
}

/// The writes `inputs` that all wait while an earlier push is on its way, so that they go out together: their answers.
fn together(world: &World, server: &Server, inputs: &[Value]) -> Vec<Result<Answer, String>> {
    std::thread::scope(|scope| {
        let first = scope.spawn(|| server.write(&world.note(90)));
        let pushes = world.host.manner.pushes.load(Ordering::SeqCst);
        let begun = Instant::now();
        while world.host.manner.pushes.load(Ordering::SeqCst) == pushes {
            assert!(begun.elapsed() < Duration::from_secs(30), "no push came");
            std::thread::sleep(Duration::from_millis(10));
        }
        let waiting: Vec<_> = inputs
            .iter()
            .map(|input| {
                let running = scope.spawn(move || server.write(input));
                std::thread::sleep(Duration::from_millis(100));
                running
            })
            .collect();
        first.join().unwrap().unwrap();
        waiting
            .into_iter()
            .map(|running| running.join().unwrap())
            .collect()
    })
}

/// Long enough for [`together`] to line its writers up.
const HOLD: Push = Push::Slow(3000);

#[test]
fn server_host_01_a_write_is_answered_when_the_host_has_it_and_a_repeat_adds_nothing() {
    let (world, server) = World::imported();
    let before = world.tip();
    let answer = server.write(&world.note(1)).unwrap();
    assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
    assert_eq!(world.tip(), server.tip());
    assert_eq!(world.since(&before), ["findings.create"]);
    assert_eq!(server.told(), "");
    let kept = world.tip();
    assert_eq!(server.write(&world.note(1)).unwrap().run, answer.run);
    assert_eq!(world.tip(), kept);

    let keyless = server.call(
        "findings.create",
        REVIEWER,
        &world.note(2),
        None,
        Vec::new(),
    );
    assert_eq!(keyless.unwrap_err(), "INPUT_INVALID");
    assert_eq!(world.tip(), kept);
}

#[test]
fn server_host_02_a_push_the_host_refuses_leaves_nothing_and_the_repeat_is_recorded_once() {
    let (world, server) = World::imported();
    let (before, records) = (world.tip(), server.records());
    world.next(&[Push::Refused]);
    let refused = server.write(&world.note(1));
    assert!(unwritten(&refused), "{refused:?}");
    assert_eq!((world.tip(), server.tip()), (before.clone(), before));
    assert_eq!(server.records(), records);
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.notes(), ["1"]);
    assert_eq!(world.tip(), server.tip());
}

#[test]
fn server_host_03_a_write_nobody_confirmed_is_there_once_after_a_restart_and_a_repeat() {
    for push in [Push::AnswerLost(true), Push::Lost(true)] {
        let (world, server) = World::imported();
        let records = server.records();
        world.next(&[push]);
        let first = server.write(&world.note(1));
        assert!(unknown(&first), "{push:?}: {first:?}");
        // the same command is not told that nothing was written, another one is
        let same = server.write(&world.note(1));
        assert!(unknown(&same), "{push:?}: {same:?}");
        let other = server.write(&world.note(2));
        assert!(unwritten(&other), "{push:?}: {other:?}");
        assert_eq!(server.records(), records, "reads see what is confirmed");
        assert!(
            server.told().contains("has not answered"),
            "{}",
            server.told()
        );
        drop(server);

        let restarted = world.server("data");
        let still = restarted.write(&world.note(1));
        assert!(unknown(&still), "{push:?}: {still:?}");
        world.down(false);
        let answer = restarted.write(&world.note(1)).unwrap();
        assert_eq!(answer.run.exit, 0, "{push:?}: {}", answer.run.stdout);
        assert_eq!(world.notes(), ["1"], "{push:?}");
        assert_eq!(world.tip(), restarted.tip());
        assert_eq!(restarted.told(), "");
    }
}

#[test]
fn server_host_04_a_push_that_comes_after_nothing_was_written_is_refused() {
    let (world, server) = World::imported();
    let before = world.tip();
    world.next(&[Push::Lost(false)]);
    let lost = server.write(&world.note(1));
    assert!(unwritten(&lost), "{lost:?}");
    let shut_out = git(
        &world.bare,
        &[
            "log",
            "-1",
            "--format=%(trailers:key=Canon-Shut-Out,valueonly)",
            MAIN,
        ],
    );
    assert_ne!(world.tip(), before);

    let tip = world.tip();
    let late = std::process::Command::new("git")
        .current_dir(server.folder())
        .args(["push", "-q", "--atomic"])
        .arg(format!("--force-with-lease={MAIN}:{before}"))
        .arg(&world.bare)
        .arg(format!("{}:{MAIN}", shut_out.trim()))
        .output()
        .unwrap();
    assert!(!late.status.success(), "the late push was taken");
    assert_eq!(world.tip(), tip);
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.notes(), ["1"]);

    // the answer alone is lost: the host is asked and says that it has the record
    world.next(&[Push::AnswerLost(false)]);
    server.write(&world.note(2)).unwrap();
    assert_eq!(world.notes(), ["1", "2"]);
}

#[test]
fn server_host_05_ten_writes_at_once_are_ten_commits_and_share_a_push() {
    let (world, server) = World::imported();
    let before = world.tip();
    world.next(&[HOLD]);
    let pushes = world.host.manner.pushes.load(Ordering::SeqCst);
    let inputs: Vec<Value> = (1..=10).map(|seq| world.note(seq)).collect();
    let answers = together(&world, &server, &inputs);
    let revisions: BTreeSet<u64> = answers
        .iter()
        .map(|answer| answer.as_ref().unwrap().revision)
        .collect();
    assert_eq!(revisions.len(), 10, "each write has a commit of its own");
    assert_eq!(world.since(&before).len(), 11);
    assert_eq!(world.notes().len(), 11);
    assert_eq!(world.tip(), server.tip());
    // ten pushes would be one for each; a slow machine needs more than one, because nobody waits for long
    let shared = world.host.manner.pushes.load(Ordering::SeqCst) - pushes - 1;
    assert!(shared < 10, "{shared} pushes for ten writes");
}

#[test]
fn server_host_06_a_write_that_canon_refuses_between_two_others_takes_none_of_them_along() {
    let (world, server) = World::imported();
    server.write(&world.note(2)).unwrap();
    let mut wrong = world.note(2);
    wrong["summary"] = json!("another text under the same number");
    world.next(&[HOLD]);
    let answers = together(&world, &server, &[world.note(1), wrong, world.note(3)]);
    let exits: Vec<u8> = answers
        .iter()
        .map(|answer| answer.as_ref().unwrap().run.exit)
        .collect();
    assert!(exits[0] == 0 && exits[1] != 0 && exits[2] == 0, "{exits:?}");
    let refused = text(&answers[1].as_ref().unwrap().run);
    assert_eq!(refused["error"]["code"], "FINDING_EXISTS");
    assert_eq!(world.notes(), ["1", "2", "3", "90"]);
    assert_eq!(world.tip(), server.tip());
}

#[test]
fn server_host_07_a_shared_push_has_one_outcome_and_the_repeats_make_each_record_once() {
    for push in [Push::Refused, Push::AnswerLost(true), Push::Lost(true)] {
        let (world, server) = World::imported();
        let inputs = [world.note(1), world.note(2), world.note(3)];
        world.next(&[HOLD, push]);
        let answers = together(&world, &server, &inputs);
        let expected = if push == Push::Refused {
            unwritten
        } else {
            unknown
        };
        assert!(answers.iter().all(expected), "{push:?}: {answers:?}");
        drop(server);

        world.down(false);
        let restarted = world.server("data");
        for input in &inputs {
            let answer = restarted.write(input).unwrap();
            assert_eq!(answer.run.exit, 0, "{push:?}: {}", answer.run.stdout);
        }
        assert_eq!(world.notes(), ["1", "2", "3", "90"], "{push:?}");
        assert_eq!(world.tip(), restarted.tip());
    }
}

#[test]
fn server_host_08_a_host_that_was_put_back_wins_and_every_answer_says_so_until_it_is_confirmed() {
    let (world, server) = World::imported();
    let kept = {
        for seq in 1..=3 {
            server.write(&world.note(seq)).unwrap();
        }
        world.tip()
    };
    git(&world.bare, &["update-ref", MAIN, &format!("{kept}~2")]);
    server.look().unwrap();
    assert_eq!(server.tip(), world.tip());
    assert!(server.told().contains("2 writes"), "{}", server.told());

    // over a restart, and in the answer of a write
    let restarted = world.server("data");
    restarted.look().unwrap();
    let answer = restarted.write(&world.note(2)).unwrap();
    let note = text(&answer.run)["meta"]["x-canon"]["note"].to_string();
    assert!(note.contains(&kept[..8]), "{note}");
    let report = replaced(&restarted.store, &widget()).unwrap();
    assert_eq!(report["replaced"][0]["kept"], kept.as_str());
    assert_eq!(report["replaced"][0]["writes"].as_array().unwrap().len(), 2);

    // a mirror of the host carries branches and tags alone
    restarted.look().unwrap();
    let names = git(&world.bare, &["for-each-ref", "--format=%(refname)"]);
    let replaced_there = format!("refs/tags/replaced/{kept}");
    assert_eq!(
        names.lines().collect::<Vec<_>>(),
        [MAIN, PINS_BRANCH, replaced_there.as_str()]
    );
    // the commits are on the host too, so a server on an empty volume says it as well
    restarted.look().unwrap();
    let other = world.server("other");
    other.look().unwrap();
    assert!(other.told().contains("2 writes"), "{}", other.told());

    restarted.confirm(&kept[..12]).unwrap();
    assert_eq!(restarted.told(), "");
    assert_eq!(
        git(&restarted.folder(), &["cat-file", "-t", &kept]),
        "commit"
    );

    // left behind once more after it was confirmed: that confirmation says nothing about it, on an empty volume neither
    restarted.look().unwrap();
    git(&world.bare, &["update-ref", MAIN, &kept]);
    restarted.look().unwrap();
    git(&world.bare, &["update-ref", MAIN, &format!("{kept}~2")]);
    restarted.look().unwrap();
    assert!(
        restarted.told().contains("2 writes"),
        "{}",
        restarted.told()
    );
    let third = world.server("third");
    third.look().unwrap();
    assert!(third.told().contains("2 writes"), "{}", third.told());
}

#[test]
fn server_host_09_an_emptied_branch_is_neither_taken_nor_filled_until_the_operator_says_so() {
    let (world, server) = World::imported();
    server.write(&world.note(1)).unwrap();
    let (kept, records) = (world.tip(), server.records());
    git(&world.bare, &["update-ref", "-d", MAIN]);
    let unseen = server.write(&world.note(3));
    assert!(unwritten(&unseen), "before the server looked: {unseen:?}");
    server.look().unwrap_err();
    let refused = server.write(&world.note(2));
    assert!(unwritten(&refused), "{refused:?}");
    assert_eq!(server.records(), records);
    assert!(
        server.told().contains("has lost its branch"),
        "{}",
        server.told()
    );
    assert_eq!(git(&world.bare, &["for-each-ref", MAIN]), "");

    publish(&server.store, &widget()).unwrap();
    assert_eq!(world.tip(), kept);
    server.write(&world.note(2)).unwrap();
    assert_eq!(world.notes(), ["1", "2"]);
    assert_eq!(server.told(), "");
}

#[test]
fn server_host_10_an_empty_volume_is_filled_from_the_host_with_every_answered_write() {
    let (world, server) = World::imported();
    server.write(&world.note(1)).unwrap();
    server.look().unwrap();
    let records = server.records();
    let out = world.fixture.scratch("backup");
    backup(&server.store, &out).unwrap();

    let anew = world.server("anew");
    let early = anew.write(&world.note(2));
    assert!(unwritten(&early), "{early:?}");
    // a backup may be older than the host
    let refused = restore(&anew.store, &widget(), &out).unwrap_err();
    assert!(matches!(refused, StoreError::Invalid { .. }), "{refused}");
    anew.look().unwrap();
    assert_eq!(anew.records(), records);
    assert_eq!(anew.tip(), world.tip());
    // the commit of the pull request that no branch holds came along
    let pin = format!("refs/canon/code/{}", world.fixture.reviewed);
    git(&anew.folder(), &["rev-parse", "--verify", &pin]);
    anew.write(&world.note(2)).unwrap();
    assert_eq!(world.notes(), ["1", "2"]);
}

#[test]
fn server_host_11_with_the_host_down_reads_answer_and_no_write_is_taken() {
    let (world, server) = World::imported();
    let answered = server.write(&world.note(9)).unwrap();
    let records = server.records();
    world.down(true);
    let restarted = world.server("data");
    assert_eq!(restarted.write(&world.note(9)).unwrap().run, answered.run);
    let mut ran = false;
    restarted
        .store
        .try_out(&widget(), "", &WRITER, "status", &[], &mut |_| ran = true)
        .unwrap();
    assert!(ran, "a run that keeps nothing asked the host");
    let refused = server.write(&world.note(1));
    assert!(unwritten(&refused), "{refused:?}");
    assert!(
        server.told().contains("has not answered"),
        "{}",
        server.told()
    );
    assert_eq!(server.records(), records);
    world.down(false);
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.notes(), ["1", "9"]);
    assert_eq!(server.told(), "");
}

#[test]
fn server_host_12_records_of_another_history_are_not_taken() {
    let (world, server) = World::imported();
    let (records, tip) = (server.records(), server.tip());
    let stranger = world.fixture.scratch("stranger");
    git(&stranger, &["init", "-q", "--initial-branch=main", "."]);
    git(
        &stranger,
        &["commit", "-q", "--allow-empty", "-m", "something else"],
    );
    git(
        &stranger,
        &[
            "push",
            "-q",
            "-f",
            &world.bare.display().to_string(),
            "main",
        ],
    );
    let foreign = world.tip();
    server.look().unwrap_err();
    let refused = server.write(&world.note(1));
    assert!(unwritten(&refused), "{refused:?}");
    assert_eq!((server.records(), server.tip()), (records, tip));
    assert_eq!(world.tip(), foreign, "nothing is pushed over it");
}

#[test]
fn server_host_13_a_file_under_another_temporary_name_is_the_same_write() {
    let (world, server) = World::imported();
    let source = world.fixture.scratch("uploads").join("ab".repeat(32));
    fs::write(&source, "the picture").unwrap();
    let put = |path: &str| {
        let input = json!({"id": "page.txt", "parent": CHANGE, "file": path});
        let placed = Placed {
            path: path.to_string(),
            source: source.clone(),
        };
        server.call("files.put", PLANNER, &input, Some("put-1"), vec![placed])
    };
    let before = world.tip();
    let first = put("uploads/abababab/tmp.1").unwrap();
    assert_eq!(first.run.exit, 0, "{}", first.run.stdout);
    assert_eq!(put("uploads/abababab/tmp.2").unwrap().run, first.run);
    assert_eq!(world.since(&before), ["files.put"]);
}

#[test]
fn server_host_14_a_read_does_not_wait_for_a_push_and_answers_without_its_record() {
    let (world, server) = World::imported();
    let records = server.records();
    world.next(&[HOLD]);
    let pushes = world.host.manner.pushes.load(Ordering::SeqCst);
    std::thread::scope(|scope| {
        let writing = scope.spawn(|| server.write(&world.note(1)));
        while world.host.manner.pushes.load(Ordering::SeqCst) == pushes {
            assert!(!writing.is_finished(), "answered before the push");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(server.told(), "");
        assert_eq!(server.records(), records);
        assert!(!writing.is_finished(), "the read waited for the push");
        writing.join().unwrap().unwrap();
    });
    assert_ne!(server.records(), records);
}

#[test]
fn server_host_15_a_repository_served_before_the_setting_goes_to_the_host_without_an_import() {
    let world = World::new();
    let before = world.server_with("data", false);
    before.import().unwrap();
    before.write(&world.note(1)).unwrap();
    let tip = before.tip();
    assert_eq!(git(&world.bare, &["for-each-ref"]), "");
    drop(before);

    let server = world.server("data");
    assert!(server.told().contains("does not have"), "{}", server.told());
    server.look().unwrap();
    assert_eq!((world.tip(), server.tip()), (tip.clone(), tip));
    assert_eq!(server.told(), "");
    server.write(&world.note(2)).unwrap();
    assert_eq!(world.notes(), ["1", "2"]);

    // a host that does not take an import's push: the server has nothing of it
    let other = World::new();
    let server = other.server("data");
    other.next(&[Push::Refused]);
    server.import().unwrap_err();
    assert_eq!(server.store.repositories().unwrap(), []);
    assert_eq!(git(&other.bare, &["for-each-ref"]), "");
}

#[test]
fn server_host_16_a_commit_pushed_by_hand_is_taken_when_it_holds_records() {
    let (world, server) = World::imported();
    let push = |tree: &str| {
        let made = git(
            &world.bare,
            &["commit-tree", tree, "-p", MAIN, "-m", "by hand"],
        );
        git(&world.bare, &["update-ref", MAIN, &made]);
        made
    };
    let good = push(&format!("{MAIN}^{{tree}}"));
    server.look().unwrap();
    assert_eq!(server.tip(), good);
    assert_eq!(server.told(), "", "nothing was left behind");
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.since(&good), ["findings.create"]);

    // between the last look and a write: the write is refused, and its repeat stands on that commit
    let between = push(&format!("{MAIN}^{{tree}}"));
    let refused = server.write(&world.note(3));
    assert!(unwritten(&refused), "{refused:?}");
    server.write(&world.note(3)).unwrap();
    git(
        &world.bare,
        &["merge-base", "--is-ancestor", &between, MAIN],
    );
    assert_eq!(world.notes(), ["1", "3"]);

    let (kept, records) = (server.tip(), server.records());
    // settings that name a place outside the repository come in no other way either
    let clone = world.fixture.scratch("by-hand");
    let bare = world.bare.display().to_string();
    git(&clone, &["clone", "-q", &bare, "."]);
    outside(&clone);
    git(&clone, &["commit", "-q", "-a", "-m", "by hand"]);
    git(&clone, &["push", "-q", &bare, &format!("HEAD:{MAIN}")]);
    server.look().unwrap_err();
    assert!(unwritten(&server.write(&world.note(2))));
    assert_eq!((server.tip(), server.records()), (kept.clone(), records));
    git(&world.bare, &["update-ref", MAIN, &kept]);
    server.look().unwrap();
    server.write(&world.note(2)).unwrap();
    assert_eq!(world.notes(), ["1", "2", "3"]);

    let (kept, records) = (server.tip(), server.records());
    let empty = git(
        &world.bare,
        &["hash-object", "-t", "tree", "-w", "/dev/null"],
    );
    let bad = push(&empty);
    server.look().unwrap_err();
    assert!(unwritten(&server.write(&world.note(4))));
    assert_eq!((server.tip(), server.records()), (kept.clone(), records));
    assert_eq!(world.tip(), bad);
    git(&world.bare, &["update-ref", MAIN, &kept]);
    server.look().unwrap();
    server.write(&world.note(4)).unwrap();
    assert_eq!(world.notes(), ["1", "2", "3", "4"]);
}

/// Make the settings in `folder` name a place outside it.
fn outside(folder: &Path) {
    let settings = folder.join("canon.yaml");
    let text = fs::read_to_string(&settings).unwrap();
    fs::write(
        &settings,
        format!("roadmap: {{path: ../roadmap.json}}\n{text}"),
    )
    .unwrap();
}

#[test]
fn a_write_that_leaves_settings_naming_a_place_outside_the_repository_does_not_go_to_the_host() {
    let (world, server) = World::imported();
    let (kept, records) = (server.tip(), server.records());
    let pushes = world.host.manner.pushes.load(Ordering::SeqCst);
    let refused = server.store.write(
        &widget(),
        &world.fixture.main,
        &WRITER,
        "texts.put",
        &[],
        &mut |folder| {
            outside(folder.path);
            true
        },
    );
    assert!(
        matches!(refused, Err(StoreError::Invalid { .. })),
        "{refused:?}"
    );
    assert_eq!(world.host.manner.pushes.load(Ordering::SeqCst), pushes);
    assert_eq!((server.tip(), server.records()), (kept.clone(), records));
    assert_eq!(world.tip(), kept);
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.notes(), ["1"]);
}

/// A change whose brief waits for a delegated approval.
const DELEGATED: &str = "sign-out-page";

/// The fixture whose approved policy lets the orchestrator approve a brief after a clean plan review, and a change with a
/// brief that nobody reviewed.
fn delegating() -> Fixture {
    let fixture = Fixture::new();
    let work = fixture.work();
    let run = |operation: &str, role: &str, actor: &str, input: Value| {
        let (code, answer) = canon(&work, &[], operation, role, actor, &input);
        assert_eq!(code, 0, "canon {operation} {input}: {answer}");
    };
    let brief = |change: &str| work.join(format!(".canon/changes/{change}/brief.md"));
    let text: String = fs::read_to_string(brief(CHANGE))
        .unwrap()
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("Approved:"))
        .collect();
    let subject = json!({"id": "sign-out", "domain": "auth", "title": "Sign out"});
    run("subjects.create", "planner", "plan", subject);
    let made =
        json!({"id": DELEGATED, "subject": "sign-out", "title": "Sign out", "actor": "plan"});
    run("changes.create", "planner", "plan", made);
    fs::write(brief(DELEGATED), text).unwrap();
    run(
        "briefs.attribute",
        "planner",
        "plan",
        json!({"id": DELEGATED}),
    );
    let policy = work.join(".canon/policy.yaml");
    let entry = "\ndelegation:\n  - approver: sam\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";
    let text = fs::read_to_string(&policy).unwrap() + entry;
    fs::write(&policy, text).unwrap();
    let approval =
        json!({"approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:9"});
    run("policy.approve", "orchestrator", "lead", approval);
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "canon: a delegation"]);
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
    fixture
}

/// The script of the brief: it puts its reasons, from a new temporary file on each run, and approves. A run stops at the
/// first command that fails and begins anew.
#[test]
fn server_host_17_a_script_run_again_from_its_start_makes_one_file_and_one_approval() {
    let (world, server) = World::of(delegating()).import();
    let get = json!({"id": DELEGATED, "body": true});
    let shown = server
        .call("briefs.get", APPROVER, &get, None, Vec::new())
        .unwrap();
    let digest = text(&shown.run)["data"]["digest"].clone();
    let digest = format!("{DELEGATED}={}", digest.as_str().unwrap());
    let review = json!({
        "change": DELEGATED, "round": 1, "verdict": "approve", "actor": "rev", "digest": digest,
    });
    let reviewed = server
        .call(
            "reviews.brief",
            REVIEWER,
            &review,
            Some("review-1"),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(reviewed.run.exit, 0, "{}", reviewed.run.stdout);
    let start = world.tip();
    let source = world.fixture.scratch("uploads").join("cd".repeat(32));
    fs::write(&source, "the reasons").unwrap();

    let mut runs = 0;
    let mut script = |server: &Server| -> Result<(), String> {
        runs += 1;
        let path = format!("uploads/cdcdcdcd/reasons.{runs}");
        let put = json!({"id": "reasons.txt", "parent": DELEGATED, "file": path});
        let placed = Placed {
            path,
            source: source.clone(),
        };
        let approve = json!({"changes": [DELEGATED], "delegated": true, "digest": [digest]});
        for (operation, input, key, files) in [
            ("files.put", put, "put-1", vec![placed]),
            ("briefs.approve", approve, "approve-1", Vec::new()),
        ] {
            let answer = server.call(operation, APPROVER, &input, Some(key), files)?;
            assert_eq!(answer.run.exit, 0, "{operation}: {}", answer.run.stdout);
        }
        Ok(())
    };
    let good = Push::Slow(0);
    for (at, push) in [Push::Refused, Push::AnswerLost(true), Push::Lost(true)]
        .into_iter()
        .flat_map(|push| [(0, push), (1, push)])
    {
        // the host as it was before the script, and a server that knows nothing else
        git(&world.bare, &["update-ref", MAIN, &start]);
        let server = world.server(&format!("data-{at}-{push:?}"));
        server.look().unwrap();
        let faults: Vec<Push> = std::iter::repeat_n(good, at).chain([push]).collect();
        world.next(&faults);
        let failed = script(&server).unwrap_err();
        let expected = if push == Push::Refused {
            "UPSTREAM_UNAVAILABLE"
        } else {
            "WRITE_CONFIRMATION_TIMEOUT"
        };
        assert_eq!(failed, expected, "{push:?} at write {at}");
        world.down(false);
        script(&server).unwrap();
        script(&server).unwrap();
        let made: Vec<String> = world
            .since(&start)
            .into_iter()
            .filter(|operation| operation.contains('.'))
            .collect();
        assert_eq!(
            made,
            ["files.put", "briefs.approve"],
            "{push:?} at write {at}"
        );
        assert_eq!(world.tip(), server.tip());
    }
}

#[test]
fn server_host_18_three_thousand_held_commits_are_one_branch_on_the_host() {
    const MANY: usize = 3000;
    let world = World::new();
    let before = world.server_with("data", false);
    before.import().unwrap();
    let folder = before.folder();
    drop(before);
    let made: String = (0..MANY)
        .map(|at| {
            format!(
                "commit refs/heads/many\ncommitter a <a@example.com> {} +0000\ndata 1\nx\n\n",
                1_700_000_000 + at
            )
        })
        .collect();
    fed(&folder, &["fast-import", "--quiet"], &made);
    let commits = git(&folder, &["rev-list", "refs/heads/many"]);
    let pins: String = commits
        .lines()
        .map(|sha| format!("create refs/canon/code/{sha} {sha}\n"))
        .collect();
    fed(&folder, &["update-ref", "--stdin"], &pins);
    git(&folder, &["update-ref", "-d", "refs/heads/many"]);

    let server = world.server("data");
    let begun = Instant::now();
    server.look().unwrap();
    println!("first push with {MANY} held commits: {:?}", begun.elapsed());
    let names = git(&world.bare, &["for-each-ref", "--format=%(refname)"]);
    assert_eq!(names.lines().collect::<Vec<_>>(), [MAIN, PINS_BRANCH]);
    let begun = Instant::now();
    server.write(&world.note(1)).unwrap();
    println!("a write that holds nothing new: {:?}", begun.elapsed());

    let chain = git(&world.bare, &["rev-parse", PINS_BRANCH]);
    let one_more = world
        .fixture
        .push_code("main", "pub fn more() {}\n", "refs/heads/more");
    let mut input = world.note(2);
    input["rev"] = json!(one_more);
    let begun = Instant::now();
    server.write(&input).unwrap();
    println!("a write that holds one more commit: {:?}", begun.elapsed());
    let held = |server: &Server| {
        let args = [
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/canon/code/",
        ];
        git(&server.folder(), &args)
    };
    let all = held(&server);
    assert!(all.lines().count() > MANY, "{}", all.lines().count());
    git(
        &world.bare,
        &["merge-base", "--is-ancestor", &chain, PINS_BRANCH],
    );
    git(
        &world.bare,
        &["merge-base", "--is-ancestor", &one_more, PINS_BRANCH],
    );
    let begun = Instant::now();
    assert_eq!(server.told(), "");
    println!("status: {:?}", begun.elapsed());

    let anew = world.server("anew");
    let begun = Instant::now();
    anew.look().unwrap();
    println!("an empty volume filled: {:?}", begun.elapsed());
    assert!(held(&anew) == all, "not the same held commits");
}

/// `git <args>` in `dir` with `input`.
fn fed(dir: &Path, args: &[&str], input: &str) {
    let mut child = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), input.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success(), "git {args:?}");
}

#[test]
fn server_host_19_a_commit_that_only_a_bundle_has_is_handed_over_and_held_like_any_other() {
    let (world, server) = World::imported();
    let work = world.fixture.work();
    let tree = "main^{tree}";
    let lost = git(
        &work,
        &["commit-tree", tree, "-p", "main", "-m", "on no host"],
    );
    git(&work, &["update-ref", "refs/heads/old", &lost]);
    let bundle = world.fixture.scratch("share").join("old.bundle");
    let bundle = bundle.display().to_string();
    git(
        &work,
        &["bundle", "create", "-q", &bundle, "refs/heads/old"],
    );
    let mut input = world.note(1);
    input["rev"] = json!(lost);
    let unknown_commit = server.write(&input);
    assert!(unwritten(&unknown_commit), "{unknown_commit:?}");

    // what the operator's page says
    let folder = server.folder();
    git(&folder, &["fetch", &bundle, "+refs/*:refs/canon/bundle/*"]);
    git(
        &folder,
        &["update-ref", &format!("refs/canon/code/{lost}"), &lost],
    );
    let brought = git(
        &folder,
        &[
            "for-each-ref",
            "--format=delete %(refname)",
            "refs/canon/bundle/",
        ],
    );
    fed(&folder, &["update-ref", "--stdin"], &format!("{brought}\n"));

    server.look().unwrap();
    git(
        &world.bare,
        &["merge-base", "--is-ancestor", &lost, PINS_BRANCH],
    );
    let answer = server.write(&input).unwrap();
    assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
    let anew = world.server("anew");
    anew.look().unwrap();
    git(
        &anew.folder(),
        &["rev-parse", "--verify", &format!("refs/canon/code/{lost}")],
    );
}

#[test]
fn server_host_20_the_operator_cannot_end_it_while_a_refusing_review_is_missing() {
    let (world, server) = World::of(delegating()).import();
    let get = json!({"id": DELEGATED, "body": true});
    let shown = server
        .call("briefs.get", REVIEWER, &get, None, Vec::new())
        .unwrap();
    let digest = text(&shown.run)["data"]["digest"].clone();
    let digest = format!("{DELEGATED}={}", digest.as_str().unwrap());
    let refuse = |round: usize| {
        let input = json!({
            "change": DELEGATED, "round": round, "verdict": "revise", "actor": "rev", "digest": digest,
        });
        let key = format!("review-{round}");
        let answer = server
            .call("reviews.brief", REVIEWER, &input, Some(&key), Vec::new())
            .unwrap();
        assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
    };
    refuse(1);
    let kept = world.tip();
    // a record's id is its file's name
    let args = ["show", "--format=", "--name-only", &kept];
    let review = git(&world.bare, &args)
        .lines()
        .filter(|path| path.contains("/kind=review/"))
        .map(|path| {
            Path::new(path)
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()
                .to_string()
        })
        .collect::<Vec<_>>();
    assert_eq!(review.len(), 1, "{review:?}");
    git(&world.bare, &["update-ref", MAIN, &format!("{kept}~1")]);
    server.look().unwrap();

    let refused = server.confirm(&kept).unwrap_err().to_string();
    assert!(refused.contains(&review[0]), "{refused}");
    assert!(server.told().contains("1 write"), "{}", server.told());
    refuse(2);
    server.confirm(&kept).unwrap();
    assert_eq!(server.told(), "");
}

/// The world of [`delegating`] after a clean review of the brief and a later one that refuses it, which the git host lost when
/// it was put back; the brief's digest as a call names it, and the commit the server keeps.
fn refusal_lost() -> (World, Server, String, String) {
    let (world, server) = World::of(delegating()).import();
    let get = json!({"id": DELEGATED, "body": true});
    let shown = server
        .call("briefs.get", REVIEWER, &get, None, Vec::new())
        .unwrap();
    let digest = text(&shown.run)["data"]["digest"].clone();
    let digest = format!("{DELEGATED}={}", digest.as_str().unwrap());
    review_brief(&server, &digest, 1, "approve");
    review_brief(&server, &digest, 2, "revise");
    let kept = world.tip();
    git(&world.bare, &["update-ref", MAIN, &format!("{kept}~1")]);
    server.look().unwrap();
    (world, server, digest, kept)
}

fn review_brief(server: &Server, digest: &str, round: usize, verdict: &str) {
    let input = json!({
        "change": DELEGATED, "round": round, "verdict": verdict, "actor": "rev", "digest": digest,
    });
    let key = format!("review-{round}-{verdict}");
    let answer = server
        .call("reviews.brief", REVIEWER, &input, Some(&key), Vec::new())
        .unwrap();
    assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
}

#[test]
fn server_host_20_a_delegated_approval_waits_until_the_operator_has_settled_the_missing_records() {
    let (_world, server, digest, kept) = refusal_lost();
    let approve = |key: &str| {
        let input = json!({"changes": [DELEGATED], "delegated": true, "digest": [digest]});
        server
            .call("briefs.approve", APPROVER, &input, Some(key), Vec::new())
            .unwrap()
            .run
    };
    let waits = |key: &str| {
        let run = approve(key);
        assert_ne!(run.exit, 0, "{}", run.stdout);
        assert_eq!(text(&run)["error"]["code"], "RECORD_CORRUPT");
        assert!(
            run.stdout.contains("canon records missing"),
            "{}",
            run.stdout
        );
    };
    waits("approve-1");
    review_brief(&server, &digest, 2, "approve");
    waits("approve-2");
    server.confirm(&kept).unwrap();
    let run = approve("approve-3");
    assert_eq!(run.exit, 0, "{}", run.stdout);
}

#[test]
fn server_host_20_a_persons_own_approval_does_not_wait_for_missing_records() {
    let (_world, server, digest, _) = refusal_lost();
    let input = json!({
        "changes": [DELEGATED], "approver": "sam", "note": "yes, build it", "relayedVia": "chat", "relayRef": "chat:3",
        "digest": [digest],
    });
    let answer = server
        .call(
            "briefs.approve",
            APPROVER,
            &input,
            Some("relayed-1"),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
}

#[test]
fn server_host_21_a_repeat_beside_its_first_attempt_is_not_told_that_nothing_was_written() {
    let (world, server) = World::imported();
    let writer = Writer {
        call: "call-1",
        ..WRITER
    };
    let write = |run: &mut dyn FnMut(&Folder<'_>) -> bool| {
        server.store.write(
            &widget(),
            &world.fixture.main,
            &writer,
            "files.put",
            &[],
            run,
        )
    };
    let write = &write;
    let file = format!(".canon/changes/{CHANGE}/note.txt");
    let (begin, begun) = std::sync::mpsc::channel();
    let (first, repeat) = std::thread::scope(|scope| {
        let repeat = scope.spawn(move || {
            begun.recv().unwrap();
            write(&mut |folder| {
                // git cannot read the folder into a commit now
                fs::write(folder.path.join(".git/canon-records.index.lock"), "").unwrap();
                true
            })
        });
        let path = &file;
        // it owns `begin`, so the repeat does not wait for ever when this one never runs
        let first = write(&mut move |folder| {
            fs::write(folder.path.join(path), "a note").unwrap();
            begin.send(()).unwrap();
            // the repeat stands in the line by then, so this commit waits for it before it is pushed
            std::thread::sleep(Duration::from_secs(1));
            true
        });
        (first, repeat.join().unwrap())
    });
    assert!(first.is_ok(), "{first:?}");
    assert!(
        matches!(repeat, Err(StoreError::Unconfirmed(_))),
        "{repeat:?}"
    );
    assert_eq!(world.tip(), server.tip());
    git(&world.bare, &["cat-file", "-e", &format!("{MAIN}:{file}")]);
}

#[test]
fn server_host_21_whatever_step_fails_no_answer_says_that_a_record_is_not_there_when_it_is() {
    let (world, server) = World::imported();
    // a ref that git cannot move: the commit put aside, then after the push the held commits and the records
    for (seq, name) in [(1, "unsettled"), (2, "pins"), (3, "records")] {
        let code = format!("pub fn step_{seq}() {{}}\n");
        let commit = world
            .fixture
            .push_code("main", &code, &format!("refs/heads/step-{seq}"));
        let mut input = world.note(seq);
        input["rev"] = json!(commit);
        let lock = server.folder().join(format!(".git/refs/canon/{name}.lock"));
        fs::create_dir_all(lock.parent().unwrap()).unwrap();
        let answer = if name == "records" {
            // a write removes this one by itself before it pushes: it comes while the push is on its way
            world.next(&[Push::Slow(1000)]);
            let pushes = world.host.manner.pushes.load(Ordering::SeqCst);
            std::thread::scope(|scope| {
                let writing = scope.spawn(|| server.write(&input));
                while world.host.manner.pushes.load(Ordering::SeqCst) == pushes {
                    assert!(!writing.is_finished(), "answered before the push");
                    std::thread::sleep(Duration::from_millis(10));
                }
                fs::write(&lock, "").unwrap();
                writing.join().unwrap()
            })
        } else {
            fs::write(&lock, "").unwrap();
            server.write(&input)
        };
        let there = world.notes().contains(&seq.to_string());
        assert_eq!(there, name != "unsettled", "{name}");
        if there {
            assert!(unknown(&answer), "{name}: {answer:?}");
        } else {
            assert!(unwritten(&answer), "{name}: {answer:?}");
        }
        // as a git that was killed long ago leaves it: the next look removes it; the others go with the next write
        if name == "pins" {
            let long_ago = std::time::SystemTime::now() - Duration::from_hours(1);
            let file = fs::File::options().write(true).open(&lock).unwrap();
            file.set_modified(long_ago).unwrap();
            server.look().unwrap();
            assert!(!lock.exists(), "{name}");
        }
        let repeated = server.write(&input).unwrap();
        assert_eq!(repeated.run.exit, 0, "{name}: {}", repeated.run.stdout);
        assert_eq!(world.tip(), server.tip(), "{name}");
    }
    // the push fails and the host cannot be asked afterwards: after a refusal of its own, and before it said anything
    for (seq, refuses) in [(4, true), (5, false)] {
        if refuses {
            world.next(&[Push::RefusedThenDown]);
        } else {
            world.host.manner.shuts.store(true, Ordering::SeqCst);
        }
        let input = world.note(seq);
        for time in ["first", "repeated while the host is down"] {
            let answer = server.write(&input);
            assert!(unknown(&answer), "{refuses}, {time}: {answer:?}");
        }
        world.down(false);
        server.write(&input).unwrap();
        assert_eq!(world.tip(), server.tip());
    }
    assert_eq!(world.notes(), ["1", "2", "3", "4", "5"]);
}

#[test]
fn server_host_22_the_operators_command_beside_the_live_server_takes_no_write_away() {
    let (world, server) = World::imported();
    let beside = world.server("data");
    world.next(&[HOLD]);
    let inputs = [world.note(1), world.note(2), world.note(3), world.note(4)];
    let done = std::sync::atomic::AtomicBool::new(false);
    let answers = std::thread::scope(|scope| {
        let commands = scope.spawn(|| {
            let mut ran = 0;
            while !done.load(Ordering::SeqCst) {
                publish(&beside.store, &widget()).unwrap();
                ran += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            ran
        });
        let answers = together(&world, &server, &inputs);
        done.store(true, Ordering::SeqCst);
        assert!(commands.join().unwrap() > 0);
        answers
    });
    for answer in &answers {
        assert_eq!(answer.as_ref().unwrap().run.exit, 0);
    }
    assert_eq!(world.notes(), ["1", "2", "3", "4", "90"]);
    assert_eq!(world.tip(), server.tip());
}
