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
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use canon_server::backup::{backup, restore};
use canon_server::code::{Code, Credential, Credentials, Source};
use canon_server::host::{Host as RecordsHost, PINS_BRANCH, confirm, publish, replaced};
use canon_server::import::{Request, import};
use canon_server::run::{
    Acting, Answer, Caller, Folder, Invocation, Kind, Operations, Output, Placed, RECORDS_REF,
    Records as _, Repositories, Repository, StoreError, Writer,
};
use canon_server::store::{Store, is_left_out};
use fixture::{CHANGE, Fixture, REPOSITORY, canon, canon_binary, files, finding, git, junit};
use git_host::{Files, Host, Push, file_at};
use serde_json::{Value, json};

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
        self.server_on(data, hosted.then(|| self.records()))
    }

    fn server_on(&self, data: &str, records: Option<RecordsHost>) -> Server {
        Server::on(&self.fixture.scratch(data), records, &self.code_host())
    }

    /// The git host as the server's settings name it.
    fn records(&self) -> RecordsHost {
        records_at(&self.host.url)
    }

    fn code_host(&self) -> String {
        format!("file://{}", self.fixture.hosts().display())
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

    /// What `first` answers, whose push the host holds until `meanwhile` is over, and what that gave. `meanwhile` can ask
    /// whether the push is still on its way.
    fn while_pushed<T: Send, U>(
        &self,
        first: impl FnOnce() -> T + Send,
        meanwhile: impl FnOnce(&dyn Fn() -> bool) -> U,
    ) -> (T, U) {
        let manner = &self.host.manner;
        manner.next.lock().unwrap().push_front(Push::Held);
        let pushes = manner.pushes.load(Ordering::SeqCst);
        std::thread::scope(|scope| {
            let writing = scope.spawn(first);
            let on_its_way = || !writing.is_finished();
            while manner.pushes.load(Ordering::SeqCst) == pushes {
                assert!(on_its_way(), "answered before the push");
                std::thread::sleep(Duration::from_millis(5));
            }
            let got = meanwhile(&on_its_way);
            assert!(on_its_way(), "the push was not waited for");
            manner.release();
            (writing.join().unwrap(), got)
        })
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

fn records_at(url: &str) -> RecordsHost {
    let url = format!("{url}/{{owner}}-{{name}}.git");
    RecordsHost::new(&url, Some(Arc::new(Signed)), [widget()])
}

fn text(run: &canon_model::server::Run) -> Value {
    serde_json::from_str(&run.stdout).unwrap()
}

impl Server {
    /// A server that starts on the folder `data`.
    fn on(data: &Path, records: Option<RecordsHost>, code_host: &str) -> Server {
        let store = Arc::new(Store::open(data).unwrap().on_host(records));
        let source = Source {
            base: code_host.to_string(),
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

    /// [`Server::asked`], with the code alone of a refusal.
    fn call(
        &self,
        operation: &str,
        who: Who,
        input: &Value,
        key: Option<&str>,
        files: Vec<Placed>,
    ) -> Result<Answer, String> {
        self.asked(operation, who, input, key, files)
            .map_err(|refusal| refusal.code().to_string())
    }

    fn asked(
        &self,
        operation: &str,
        (role, actor, session): Who,
        input: &Value,
        key: Option<&str>,
        files: Vec<Placed>,
    ) -> Result<Answer, atip::Error> {
        let caller = Caller {
            kind: Kind::Agent,
            name: "host-a".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: true,
            ci: None,
        };
        let repository = widget();
        self.operations.call(Invocation {
            repository: &repository,
            operation,
            input: input.as_object().unwrap().clone(),
            commit: None,
            caller: &caller,
            acting: Acting::Agent {
                actor: Some(actor),
                session: Some(session),
                session_origin: None,
                role: Some(role),
            },
            key,
            files,
            output: Output::Json,
        })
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

/// One write, to be run in a thread of its own.
type Writing<'a> = Box<dyn FnOnce() -> Result<Answer, String> + Send + 'a>;

/// The answers of `writers`, who all stand in the line before an earlier push ends, so that they can go out together.
fn behind_a_push(
    world: &World,
    server: &Server,
    writers: Vec<Writing<'_>>,
) -> Vec<Result<Answer, String>> {
    std::thread::scope(|scope| {
        let (first, waiting) = world.while_pushed(
            || server.write(&world.note(90)),
            |on_its_way| {
                let mut waiting = Vec::new();
                for write in writers {
                    let running = scope.spawn(write);
                    while server.store.waiting(&widget()) == waiting.len() {
                        let may_come = on_its_way() && !running.is_finished();
                        assert!(may_come, "a writer did not wait for the push");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    waiting.push(running);
                }
                waiting
            },
        );
        first.unwrap();
        waiting
            .into_iter()
            .map(|running| running.join().unwrap())
            .collect()
    })
}

/// [`behind_a_push`] with a write for each of `inputs`.
fn together(world: &World, server: &Server, inputs: &[Value]) -> Vec<Result<Answer, String>> {
    let writers = inputs
        .iter()
        .map(|input| Box::new(move || server.write(input)) as Writing<'_>)
        .collect();
    behind_a_push(world, server, writers)
}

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
        drop(server);
        // on a slow machine the third write comes after the two seconds, and then rightly has a push of its own
        let server = world.server_on("data", Some(world.records().gathering(Duration::MAX)));
        let inputs = [world.note(1), world.note(2), world.note(3)];
        world.next(&[push]);
        let pushes = world.host.manner.pushes.load(Ordering::SeqCst);
        let answers = together(&world, &server, &inputs);
        let made = world.host.manner.pushes.load(Ordering::SeqCst) - pushes;
        assert_eq!(made, 2, "{push:?}: the held one, and one for all three");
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
    backup(&server.store, &canon_binary(), None, &out).unwrap();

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
fn server_host_37_an_import_onto_an_empty_volume_is_refused_while_the_host_has_the_records() {
    let (world, server) = World::imported();
    server.write(&world.note(1)).unwrap();
    let anew = world.server("anew");
    let refused = anew.import().unwrap_err();
    assert!(refused.to_string().contains("git host"), "{refused}");
    assert!(matches!(
        anew.store.folder(&widget()),
        Err(StoreError::Awaited)
    ));
}

#[test]
fn server_host_38_a_named_repository_the_host_has_nothing_of_is_unknown_and_imported_as_before() {
    let world = World::new();
    let server = world.server("data");
    // until the host was asked, it may have the records
    assert!(matches!(
        server.store.folder(&widget()),
        Err(StoreError::Awaited)
    ));
    server.look().unwrap();
    assert!(matches!(
        server.store.folder(&widget()),
        Err(StoreError::NotFound)
    ));
    server.import().unwrap();
    assert_eq!(world.tip(), server.tip());
}

#[test]
fn server_host_37_records_that_come_back_to_the_host_are_awaited_while_they_are_fetched() {
    let (world, _) = World::imported();
    let tip = world.tip();
    git(&world.bare, &["update-ref", "-d", MAIN]);
    let anew = world.server("anew");
    anew.look().unwrap();
    assert!(matches!(
        anew.store.folder(&widget()),
        Err(StoreError::NotFound)
    ));
    git(&world.bare, &["update-ref", MAIN, &tip]);

    let manner = &world.host.manner;
    manner.held_fetch.store(true, Ordering::SeqCst);
    let (while_fetched, looked) = std::thread::scope(|scope| {
        let looked = scope.spawn(|| anew.look().map_err(|why| why.to_string()));
        let since = std::time::Instant::now();
        while manner.held.load(Ordering::SeqCst) == 0
            && since.elapsed() < std::time::Duration::from_secs(60)
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let while_fetched = anew.store.folder(&widget()).map_err(|why| why.to_string());
        manner.held_fetch.store(false, Ordering::SeqCst);
        (while_fetched, looked.join().unwrap())
    });
    assert_eq!(manner.held.load(Ordering::SeqCst), 1, "the fetch was held");
    assert_eq!(while_fetched, Err(StoreError::Awaited.to_string()));
    looked.unwrap();
    anew.store.folder(&widget()).unwrap();
}

#[test]
fn server_host_38_what_a_failed_fetch_says_to_the_log_names_the_cause() {
    let (world, _) = World::imported();
    let anew = world.server("anew");
    world.down(true);
    let why = anew.look().unwrap_err().to_string();
    assert!(why.contains("the git host gave no answer"), "{why}");
}

/// This test binary again, as a server on the folder `data` that looks at the git host: its log can be read.
fn other_process(world: &World, data: &str) -> std::process::Command {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["the_other_process", "--exact", "--nocapture"])
        .env("CANON_HOST_TEST_DATA", world.fixture.scratch(data))
        .env("CANON_HOST_TEST_RECORDS", &world.host.url)
        .env("CANON_HOST_TEST_CODE", world.code_host());
    command
}

/// What the server of [`other_process`] logs and fails with, and whether its look ended well.
fn looked(server: &mut std::process::Command) -> (bool, String) {
    let ended = server.output().unwrap();
    let said = String::from_utf8(ended.stderr).unwrap();
    (ended.status.success(), said)
}

/// A `PATH` whose `program` runs `first`, lines of shell, before the real one, which is `$real`.
fn with_program(world: &World, program: &str, first: &str) -> String {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|real| real.is_file())
        .unwrap();
    let bin = world.fixture.scratch("bin");
    let script = format!(
        "#!/bin/sh\nreal='{}'\n{first}\nexec \"$real\" \"$@\"\n",
        real.display()
    );
    fs::write(bin.join(program), script).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(bin.join(program), runs).unwrap();
    format!("{}:{path}", bin.display())
}

/// This test binary again, as a server that fills its volume and is killed where its git does `at`, before or after that.
fn killed_in_a_fill(world: &World, data: &str, at: &str, after: bool) {
    let done = if after { "\"$real\" \"$@\"; " } else { "" };
    // the parent of git is the server
    let first = format!("case \"$*\" in '{at}') {done}kill -9 $PPID; exit 1;; esac");
    let ended = other_process(world, data)
        .env("PATH", with_program(world, "git", &first))
        .output()
        .unwrap();
    let signal = std::os::unix::process::ExitStatusExt::signal(&ended.status);
    assert_eq!(signal, Some(9), "{at}: {ended:?}");
}

/// The server of [`other_process`]; nothing when the suite runs it.
#[test]
fn the_other_process() {
    let Some(data) = std::env::var_os("CANON_HOST_TEST_DATA") else {
        return;
    };
    let url = |name: &str| std::env::var(name).unwrap();
    let server = Server::on(
        Path::new(&data),
        Some(records_at(&url("CANON_HOST_TEST_RECORDS"))),
        &url("CANON_HOST_TEST_CODE"),
    );
    if let Ok(attached) = std::env::var("CANON_HOST_TEST_ATTACHES") {
        let attached: Value = serde_json::from_str(&attached).unwrap();
        let files = attached["files"].as_array().unwrap().iter();
        let files = files
            .map(|file| Placed {
                path: file[0].as_str().unwrap().to_string(),
                source: file[1].as_str().unwrap().into(),
            })
            .collect();
        let key = attached["key"].as_str();
        let answer = server.asked("evidence.add", IMPLEMENTER, &attached["input"], key, files);
        panic!("{:?}", answer.map(|answer| answer.run.stdout));
    }
    server.look().unwrap();
}

#[test]
fn server_host_32_a_fill_that_was_cut_off_is_done_again_from_its_start() {
    let (world, server) = World::imported();
    server.write(&world.note(1)).unwrap();
    server.look().unwrap();
    let refs = |server: &Server| {
        let args = [
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/canon/code/",
        ];
        git(&server.folder(), &args)
    };
    let (records, held) = (server.records(), refs(&server));
    assert!(!held.is_empty());
    for (data, at, after) in [
        ("before-the-refs", "update-ref --stdin", false),
        ("before-the-flush", "pack-refs --all", false),
        ("after-the-flush", "pack-refs --all", true),
    ] {
        killed_in_a_fill(&world, data, at, after);
        let started = world.server(data);
        let place = started.store.folder(&widget());
        assert!(
            matches!(place, Err(StoreError::Awaited)),
            "{data}: {place:?}"
        );
        started.look().unwrap();
        assert_eq!(started.records(), records, "{data}");
        assert_eq!(started.tip(), world.tip(), "{data}");
        assert_eq!(refs(&started), held, "{data}");
    }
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
    let (written, ()) = world.while_pushed(
        || server.write(&world.note(1)),
        |_| {
            assert_eq!(server.told(), "");
            assert_eq!(server.records(), records);
        },
    );
    written.unwrap();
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
    // settings that name a place outside the repository come in no other way either, and no link does
    let bare = world.bare.display().to_string();
    for (name, edit) in [
        ("settings", outside as fn(&Path)),
        ("link", linked),
        ("profile", profiled),
    ] {
        let clone = world.fixture.scratch(name);
        git(&clone, &["clone", "-q", &bare, "."]);
        edit(&clone);
        git(&clone, &["add", "-A", "-f"]);
        git(&clone, &["commit", "-q", "-m", "by hand"]);
        git(&clone, &["push", "-q", &bare, &format!("HEAD:{MAIN}")]);
        assert!(server.look().is_err(), "{name}");
        assert!(unwritten(&server.write(&world.note(2))), "{name}");
        assert_eq!(
            (server.tip(), server.records()),
            (kept.clone(), records.clone()),
            "{name}"
        );
        git(&world.bare, &["update-ref", MAIN, &kept]);
    }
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

/// Put a link that leads out of `folder` among its records.
fn linked(folder: &Path) {
    std::os::unix::fs::symlink("/other", folder.join(".canon/learn")).unwrap();
}

/// Put a profile into `folder` whose vocabulary is outside it, and which canon reads though a key stands twice in a
/// field it does not know.
fn profiled(folder: &Path) {
    let text = "vocabDir: ../vocab\ndefaultProfile: default\nx: {a: 1, a: 2}\n";
    fs::write(folder.join("canon.project.yaml"), text).unwrap();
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
    for (at, push) in [Push::Refused, Push::AnswerLost(true), Push::Lost(true)]
        .into_iter()
        .flat_map(|push| [(0, push), (1, push)])
    {
        // the host as it was before the script, and a server that knows nothing else
        git(&world.bare, &["update-ref", MAIN, &start]);
        let server = world.server(&format!("data-{at}-{push:?}"));
        server.look().unwrap();
        let faults: Vec<Push> = std::iter::repeat_n(Push::Taken, at).chain([push]).collect();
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
    review_brief(&server, &digest, "rev", "approve");
    review_brief(&server, &digest, "rev", "revise");
    let kept = world.tip();
    git(&world.bare, &["update-ref", MAIN, &format!("{kept}~1")]);
    server.look().unwrap();
    (world, server, digest, kept)
}

fn review_brief(server: &Server, digest: &str, actor: &str, verdict: &str) {
    let input = json!({
        "change": DELEGATED, "round": 1, "verdict": verdict, "actor": actor, "digest": digest,
    });
    let key = format!("review-{actor}-{verdict}");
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
    review_brief(&server, &digest, "rev-2", "approve");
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
            let hold = |_: &dyn Fn() -> bool| fs::write(&lock, "").unwrap();
            world.while_pushed(|| server.write(&input), hold).0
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

// ── files in git LFS ──

const IMPLEMENTER: Who = ("implementer", "impl", "impl-2");
/// Where a record's files lie.
const FILES: &str = ".canon/artifacts/sha256";

fn sha256(bytes: &[u8]) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// `size` bytes that no compression makes small, another file for each `seed`.
fn film(seed: u8, size: usize) -> Vec<u8> {
    let mut state = u32::from(seed) + 1;
    std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state.to_le_bytes()[0]
    })
    .take(size)
    .collect()
}

impl World {
    /// The world of a repository with `attachments: lfs`, imported by a first server.
    fn in_lfs() -> (World, Server) {
        World::of(Fixture::in_lfs(&[])).import()
    }

    fn files(&self, files: Files) {
        *self.host.manner.files.lock().unwrap() = files;
    }

    /// Evidence for the scenario `n` with the files `attached`, each by its name.
    fn attach(
        &self,
        server: &Server,
        n: usize,
        attached: &[(&str, &[u8])],
    ) -> Result<Answer, String> {
        let (input, key, files) = self.evidence(n, attached);
        server.call("evidence.add", IMPLEMENTER, &input, Some(&key), files)
    }

    /// The input, the key and the files of [`World::attach`].
    fn evidence(&self, n: usize, attached: &[(&str, &[u8])]) -> (Value, String, Vec<Placed>) {
        let scenario = format!("auth.sign-in.{n:02}");
        let report = junit(std::slice::from_ref(&scenario));
        let sent = self.fixture.scratch(&format!("sent-{n}"));
        let place = |(name, bytes): (&str, &[u8])| {
            let source = sent.join(name);
            fs::write(&source, bytes).unwrap();
            Placed {
                path: format!("out/{name}"),
                source,
            }
        };
        let files = attached
            .iter()
            .copied()
            .chain([("junit.xml", report.as_bytes())])
            .map(place)
            .collect();
        let names: Vec<String> = attached
            .iter()
            .map(|(name, _)| format!("out/{name}"))
            .collect();
        let input = json!({"scenario": scenario, "rev": self.fixture.reviewed,
            "report": ["junit:out/junit.xml"], "artifact": names, "ref": "ci:7"});
        (input, format!("attach-{n}"), files)
    }

    /// How many records of the host name the file `sha256`.
    fn naming(&self, sha256: &str) -> usize {
        let args = [
            "grep",
            "-h",
            "-e",
            sha256,
            MAIN,
            "--",
            ".canon/ledger/kind=evidence",
        ];
        let found = std::process::Command::new("git")
            .current_dir(&self.bare)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&found.stdout).lines().count()
    }

    /// The file `sha256` in the host's file store.
    fn held(&self, sha256: &str) -> Option<Vec<u8>> {
        fs::read(file_at(&self.bare, sha256)).ok()
    }
}

impl Server {
    fn file(&self, sha256: &str) -> Option<Vec<u8>> {
        fs::read(self.folder().join(FILES).join(sha256)).ok()
    }

    /// What the gate finds.
    fn gate(&self) -> Value {
        let answer = self
            .call("gate.check", REVIEWER, &json!({}), None, Vec::new())
            .unwrap();
        text(&answer.run)["data"].clone()
    }
}

#[test]
fn server_host_23_an_attached_file_is_on_the_host_before_its_record() {
    let (world, server) = World::in_lfs();
    let (video, shot) = (film(1, 3 << 20), film(2, 40_000));
    let answer = world.attach(&server, 1, &[("run.mp4", &video), ("shot.png", &shot)]);
    let answer = answer.unwrap();
    assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
    for bytes in [&video, &shot] {
        let name = sha256(bytes);
        assert_eq!(world.held(&name).as_ref(), Some(bytes), "the host's file");
        assert_eq!(server.file(&name).as_ref(), Some(bytes), "the server's");
        assert_eq!(world.naming(&name), 1);
        let committed = git(&world.bare, &["show", &format!("{MAIN}:{FILES}/{name}")]);
        assert_eq!(
            committed,
            format!(
                "version https://git-lfs.github.com/spec/v1\noid sha256:{name}\nsize {}",
                bytes.len()
            )
        );
    }
    assert_eq!(world.tip(), server.tip());
    let (records, gate) = (server.records(), server.gate());
    // the repeat finds its answer
    let again = world.attach(&server, 1, &[("run.mp4", &video), ("shot.png", &shot)]);
    assert_eq!(again.unwrap().run, answer.run);
    drop(server);
    let restarted = world.server("data");
    restarted.write(&world.note(1)).unwrap();
    restarted.look().unwrap();
    assert_eq!(restarted.file(&sha256(&video)).as_ref(), Some(&video));
    assert_eq!(restarted.gate(), gate);
    assert_eq!(
        restarted.records().len(),
        records.len() + 2,
        "a finding and its receipt"
    );
}

#[test]
fn server_host_24_a_file_the_host_does_not_take_leaves_no_record_and_takes_no_other_write_along() {
    let (world, server) = World::in_lfs();
    let video = film(3, 200_000);
    let name = sha256(&video);
    let attach = || world.attach(&server, 2, &[("run.mp4", &video)]);
    let (before, records) = (world.tip(), server.records());
    for files in [Files::Refused, Files::Down] {
        world.files(files);
        let refused = attach();
        assert!(unwritten(&refused), "{files:?}: {refused:?}");
        assert_eq!(
            (world.tip(), server.tip()),
            (before.clone(), before.clone())
        );
        assert_eq!(server.records(), records, "{files:?}");
        assert_eq!((world.naming(&name), world.held(&name)), (0, None));
    }

    // between two others that share a push
    let note = |seq| -> Writing<'_> {
        let (world, server) = (&world, &server);
        Box::new(move || server.write(&world.note(seq)))
    };
    let writers = vec![note(1), note(2), Box::new(attach), note(3)];
    let mut answers = behind_a_push(&world, &server, writers);
    let refused = answers.remove(2);
    assert!(unwritten(&refused), "{refused:?}");
    for answer in answers {
        answer.unwrap();
    }
    assert_eq!(world.notes(), ["1", "2", "3", "90"]);
    assert_eq!((world.tip(), world.naming(&name)), (server.tip(), 0));

    world.files(Files::Taken);
    attach().unwrap();
    assert_eq!(world.held(&name).as_ref(), Some(&video));
    assert_eq!(world.naming(&name), 1);
}

#[test]
fn server_host_25_a_push_that_fails_after_its_file_leaves_no_record_and_the_repeat_is_there_once() {
    let (world, server) = World::in_lfs();
    let video = film(4, 90_000);
    let name = sha256(&video);
    let attach = |server: &Server| world.attach(server, 3, &[("run.mp4", &video)]);
    let before = world.tip();
    world.next(&[Push::Refused]);
    let refused = attach(&server);
    assert!(unwritten(&refused), "{refused:?}");
    assert_eq!((world.tip(), server.file(&name)), (before, None));
    assert!(
        world.held(&name).is_some(),
        "a file no record names is no harm"
    );
    // nobody knows what became of the next one, and the server is another one by then
    world.next(&[Push::Lost(true)]);
    let lost = attach(&server);
    assert!(unknown(&lost), "{lost:?}");
    drop(server);
    world.down(false);
    let restarted = world.server("data");
    attach(&restarted).unwrap();
    assert_eq!(world.naming(&name), 1);
    assert_eq!(restarted.file(&name).as_ref(), Some(&video));
    assert_eq!(world.tip(), restarted.tip());
}

#[test]
fn server_host_26_an_empty_volume_gets_the_attached_files_back() {
    let (world, server) = World::in_lfs();
    let (video, shot) = (film(5, 300_000), film(6, 20_000));
    world
        .attach(&server, 4, &[("run.mp4", &video), ("shot.png", &shot)])
        .unwrap();
    let anew = world.server("anew");
    anew.look().unwrap();
    assert_eq!(anew.tip(), server.tip());
    assert_eq!(anew.records(), server.records(), "the same files");
    assert_eq!(anew.gate(), server.gate());
    world.attach(&anew, 5, &[("run.mp4", &video)]).unwrap();
}

#[test]
fn server_host_27_a_file_the_host_lost_is_missing_until_publish_puts_it_right() {
    let (world, server) = World::in_lfs();
    let video = film(7, 60_000);
    let name = sha256(&video);
    world.attach(&server, 6, &[("run.mp4", &video)]).unwrap();
    let gate = server.gate();
    fs::remove_file(file_at(&world.bare, &name)).unwrap();

    let (well, log) = looked(&mut other_process(&world, "anew"));
    assert!(well, "{log}");
    let missing = log.lines().find(|line| line.contains("files-missing"));
    assert!(
        missing.is_some_and(|line| line.contains(&format!("{FILES}/{name}"))),
        "{log}"
    );
    let anew = world.server("anew");
    assert_eq!(anew.tip(), server.tip());
    let left = String::from_utf8(anew.file(&name).unwrap()).unwrap();
    assert!(left.starts_with("version https://git-lfs"), "{left}");
    let said = anew.gate().to_string();
    assert!(
        said.contains(&name[..8]) || said.contains("run.mp4"),
        "{said}"
    );
    let still = publish(&anew.store, &widget()).unwrap();
    assert_eq!(still["missingFiles"], json!([format!("{FILES}/{name}")]));

    // the server that has it, then the one that does not
    let sent = publish(&server.store, &widget()).unwrap();
    assert_eq!(sent["missingFiles"], json!([]));
    assert_eq!(world.held(&name).as_ref(), Some(&video));
    let fetched = publish(&anew.store, &widget()).unwrap();
    assert_eq!(fetched["missingFiles"], json!([]));
    assert_eq!(anew.file(&name).as_ref(), Some(&video));
    assert_eq!(anew.gate(), gate);
}

#[test]
fn server_host_31_a_file_that_only_failed_to_arrive_is_not_called_lost() {
    let (world, server) = World::in_lfs();
    let (video, shot) = (film(11, 60_000), film(12, 5_000));
    let (stuck, lost) = (sha256(&video), sha256(&shot));
    world
        .attach(&server, 6, &[("run.mp4", &video), ("shot.png", &shot)])
        .unwrap();
    fs::remove_file(file_at(&world.bare, &lost)).unwrap();
    *world.host.manner.stuck.lock().unwrap() = vec![stuck.clone()];

    // nothing is served that a second look would find whole
    let calls = world.fixture.scratch("calls").join("fetches");
    let first = format!("[ \"$1\" != fetch ] || echo fetch >> '{}'", calls.display());
    let path = with_program(&world, "git-lfs", &first);
    let (well, said) = looked(other_process(&world, "anew").env("PATH", path));
    assert!(!well, "{said}");
    let asked = fs::read_to_string(&calls).unwrap();
    assert_eq!(asked.lines().count(), 2, "{said}");
    assert!(said.contains("the git host gave no answer"), "{said}");
    assert!(said.contains(&stuck), "{said}");
    assert!(!said.contains("files-missing"), "{said}");
    assert!(!said.contains(&lost), "{said}");

    world.host.manner.stuck.lock().unwrap().clear();
    let (well, log) = looked(&mut other_process(&world, "anew"));
    assert!(well, "{log}");
    let missing = log.lines().find(|line| line.contains("files-missing"));
    assert!(
        missing.is_some_and(|line| line.contains(&lost) && !line.contains(&stuck)),
        "{log}"
    );
    let anew = world.server("anew");
    assert_eq!(anew.file(&stuck).as_ref(), Some(&video));
    let still = publish(&anew.store, &widget()).unwrap();
    assert_eq!(still["missingFiles"], json!([format!("{FILES}/{lost}")]));
}

#[test]
fn server_host_28_a_host_that_was_put_back_keeps_the_files_of_the_missing_writes() {
    let (world, server) = World::in_lfs();
    let video = film(8, 60_000);
    let name = sha256(&video);
    server.write(&world.note(1)).unwrap();
    let older = world.tip();
    world.attach(&server, 7, &[("run.mp4", &video)]).unwrap();
    let kept = world.tip();
    git(&world.bare, &["update-ref", MAIN, &older]);
    fs::remove_file(file_at(&world.bare, &name)).unwrap();
    server.look().unwrap();
    server.look().unwrap();
    assert_eq!(server.tip(), older);
    assert!(server.told().contains("1 write "), "{}", server.told());
    git(
        &world.bare,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/tags/replaced/{kept}"),
        ],
    );
    assert_eq!(world.held(&name).as_ref(), Some(&video));
}

#[test]
fn server_host_29_the_credential_reaches_the_file_store_of_the_settings_alone() {
    let fixture = Fixture::in_lfs(&[]);
    let elsewhere = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = format!("http://{}/lfs", elsewhere.server_addr().to_ip().unwrap());
    let work = fixture.work();
    let own = format!(
        "[lfs]\n\turl = {address}\n\tpushurl = {address}\n[remote \"origin\"]\n\tlfsurl = {address}\n"
    );
    fs::write(work.join(".lfsconfig"), own).unwrap();
    git(&work, &["add", ".lfsconfig"]);
    git(
        &work,
        &["commit", "-q", "-m", "a file store of the product"],
    );
    let to = fixture.host().display().to_string();
    git(&work, &["push", "-q", &to, "main"]);

    let (world, server) = World::of(fixture).import();
    let video = film(9, 50_000);
    world.attach(&server, 8, &[("run.mp4", &video)]).unwrap();
    assert!(world.held(&sha256(&video)).is_some());
    world.files(Files::Down);
    let refused = world.attach(&server, 9, &[("run.mp4", &film(10, 5_000))]);
    assert!(unwritten(&refused), "{refused:?}");
    let asked = elsewhere.try_recv().unwrap();
    assert!(asked.is_none(), "the product's own address was asked");

    // "canon:records" as a request carries it
    let signed = "Y2Fub246cmVjb3Jkcw";
    let secrets = [signed, "password=", "canon:records"];
    // what a server logs and answers when the file store takes a file, and when it does not
    for (n, manner, ends) in [
        (10_u8, Files::default(), "Ok("),
        (11, Files::Down, "UPSTREAM_UNAVAILABLE"),
    ] {
        world.files(manner);
        let video = film(n, 5_000);
        let (input, key, files) = world.evidence(n.into(), &[("run.mp4", &video)]);
        let files: Vec<_> = files
            .iter()
            .map(|file| (&file.path, &file.source))
            .collect();
        let attached = json!({"input": input, "key": key, "files": files});
        let ended = other_process(&world, "data")
            .env("CANON_HOST_TEST_ATTACHES", attached.to_string())
            .output()
            .unwrap();
        let said = String::from_utf8(ended.stderr).unwrap();
        assert!(said.contains(ends), "{said}");
        for secret in secrets {
            assert!(!said.contains(secret), "{secret}: {said}");
        }
    }
    let mut folders = vec![server.folder().join(".git")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let bytes = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            for secret in secrets {
                assert!(!bytes.contains(secret), "{} holds {secret}", path.display());
            }
        }
    }
}

#[test]
fn server_host_30_a_pointer_without_its_file_is_not_taken() {
    let (world, server) = World::in_lfs();
    let before = world.tip();
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 1234\n",
        "5".repeat(64)
    );
    let refused = world.attach(&server, 10, &[("shot.png", pointer.as_bytes())]);
    assert_eq!(refused.unwrap_err(), "INPUT_INVALID");
    assert_eq!((world.tip(), server.tip()), (before.clone(), before));
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.notes(), ["1"]);
}

/// A server that has run with `attachments: git` and evidence with the file `old`, and gets `attachments: lfs` as it runs.
fn switched_on(old: &[u8]) -> (World, Server) {
    let (world, server) = World::imported();
    world.attach(&server, 1, &[("old.mp4", old)]).unwrap();
    // git looks into a file again that is no older than its index, and it counts in seconds
    std::thread::sleep(Duration::from_millis(1100));
    server.attachments("lfs");
    (world, server)
}

/// Take the files of the host's records out of git LFS, as somebody does it by hand in a clone.
fn out_of_lfs(world: &World) {
    let clone = world.fixture.scratch("clone");
    let bare = world.bare.display().to_string();
    let store = format!("file://{bare}");
    let line = ".canon/artifacts/.gitattributes";
    git(&clone, &["clone", "-q", &bare, "."]);
    for args in [
        &["lfs", "install", "--local", "--skip-repo"][..],
        &["config", "lfs.url", &store],
        &["lfs", "pull"],
        &["rm", "-q", line],
        &["add", "--renormalize", FILES],
        &["commit", "-q", "-m", "the attached files lie in git again"],
        &["push", "-q", &bare, &format!("HEAD:{MAIN}")],
    ] {
        git(&clone, args);
    }
}

/// What a commit has of an attached file.
#[derive(Debug, PartialEq, Eq)]
enum Kept {
    Bytes,
    Pointer,
}

impl World {
    /// What the host's last commit has of the file `bytes`.
    fn committed(&self, bytes: &[u8]) -> Kept {
        let name = sha256(bytes);
        let blob = format!("{MAIN}:{FILES}/{name}");
        let size = git(&self.bare, &["cat-file", "-s", &blob]);
        if size == bytes.len().to_string() {
            return Kept::Bytes;
        }
        let text = git(&self.bare, &["cat-file", "blob", &blob]);
        assert!(text.contains(&format!("oid sha256:{name}")), "{text}");
        assert_eq!(self.held(&name).as_deref(), Some(bytes), "the host's file");
        Kept::Pointer
    }
}

impl Server {
    /// Save `canon.yaml` with `attachments: <to>`, as a client does.
    fn attachments(&self, to: &str) {
        let text = fs::read_to_string(self.folder().join("canon.yaml")).unwrap();
        let content: String = text
            .split_inclusive('\n')
            .map(|line| match line.split_once("attachments: ") {
                Some((before, _)) => format!("{before}attachments: {to}\n"),
                None => line.to_string(),
            })
            .collect();
        assert_ne!(content, text);
        let expected = sha256(text.as_bytes());
        let key = format!("attachments-{to}-{}", &self.tip()[..8]);
        let input = json!({"id": "canon.yaml", "content": content, "expected": expected});
        let answer = self
            .call("texts.put", PLANNER, &input, Some(&key), Vec::new())
            .unwrap();
        assert_eq!(answer.run.exit, 0, "{}", answer.run.stdout);
    }

    /// Whether the folder has each of `files` with its bytes.
    fn reads(&self, files: &[&[u8]]) -> bool {
        files
            .iter()
            .all(|bytes| self.file(&sha256(bytes)).as_deref() == Some(*bytes))
    }

    /// Whether the gate passes with nothing to say against a record.
    fn passes(&self) -> bool {
        let gate = self.gate();
        gate["verdict"] == "pass" && gate["violations"] == json!([])
    }

    /// The files git sees as changed since the last commit of the records.
    fn changed(&self) -> String {
        let output = std::process::Command::new("git")
            .current_dir(self.folder())
            .args(["diff", "--name-only", RECORDS_REF])
            .env("GIT_INDEX_FILE", ".git/canon-records.index")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
}

#[test]
fn server_host_33_a_running_server_puts_the_next_file_in_lfs_and_leaves_the_older_ones() {
    let (old, new) = (film(21, 70_000), film(22, 80_000));
    let (world, server) = World::imported();
    world.attach(&server, 1, &[("old.mp4", &old)]).unwrap();
    assert_eq!(world.committed(&old), Kept::Bytes);
    std::thread::sleep(Duration::from_millis(1100));
    let (before, gate) = (world.tip(), server.gate());

    server.attachments("lfs");
    assert_eq!(world.since(&before), ["texts.put"]);
    let settings = git(&world.bare, &["show", &format!("{MAIN}:canon.yaml")]);
    assert!(settings.contains("attachments: lfs"), "{settings}");
    assert_eq!(server.gate(), gate);

    world.attach(&server, 2, &[("new.mp4", &new)]).unwrap();
    assert_eq!(world.committed(&new), Kept::Pointer);
    // the same file once more, and a write without one
    world.attach(&server, 3, &[("old.mp4", &old)]).unwrap();
    server.write(&world.note(1)).unwrap();
    assert_eq!(world.committed(&old), Kept::Bytes);
    assert_eq!(world.held(&sha256(&old)), None);
    assert_eq!(server.changed(), "");
    assert!(server.reads(&[&old, &new]) && server.passes());
    assert_eq!(world.tip(), server.tip());
}

#[test]
fn server_host_34_files_from_before_and_after_the_switch_come_back_on_an_empty_volume() {
    let (old, new) = (film(23, 70_000), film(24, 80_000));
    let (world, server) = switched_on(&old);
    world.attach(&server, 2, &[("new.mp4", &new)]).unwrap();
    let out = world.fixture.scratch("backup");
    backup(&server.store, &canon_binary(), None, &out).unwrap();
    let restored = world.server_with("restored", false);
    let report = restore(&restored.store, &widget(), &out).unwrap();
    assert_eq!(report["missingFiles"], json!([]));
    let anew = world.server("anew");
    anew.look().unwrap();
    for other in [&restored, &anew] {
        assert_eq!(other.records(), server.records());
        assert_eq!(other.gate(), server.gate());
        assert!(other.reads(&[&old, &new]));
    }
}

#[test]
fn server_host_35_files_leave_lfs_with_a_commit_that_holds_them_and_not_with_the_setting() {
    let (old, new) = (film(25, 70_000), film(26, 80_000));
    let (world, server) = switched_on(&old);
    world.attach(&server, 2, &[("new.mp4", &new)]).unwrap();
    let gate = server.gate();
    server.attachments("git");
    assert_eq!(server.gate(), gate);
    let later = film(27, 60_000);
    world.attach(&server, 3, &[("later.mp4", &later)]).unwrap();
    assert_eq!(world.committed(&later), Kept::Pointer);
    assert!(server.reads(&[&old, &new, &later]) && server.passes());

    let gate = server.gate();
    out_of_lfs(&world);
    server.look().unwrap();
    assert_eq!(server.gate(), gate);
    let last = film(28, 50_000);
    world.attach(&server, 4, &[("last.mp4", &last)]).unwrap();
    let all: [&[u8]; 4] = [&old, &new, &later, &last];
    for bytes in all {
        assert_eq!(world.committed(bytes), Kept::Bytes);
    }
    assert_eq!(world.held(&sha256(&last)), None);
    assert_eq!((server.changed(), server.told()), Default::default());
    let anew = world.server("anew");
    anew.look().unwrap();
    for other in [&server, &anew] {
        assert!(other.reads(&all) && other.passes());
    }
}

#[test]
fn server_host_36_on_a_filled_or_copied_volume_a_write_takes_no_older_file_to_lfs() {
    let (old, new) = (film(29, 70_000), film(30, 80_000));
    let (world, server) = switched_on(&old);
    world.attach(&server, 2, &[("new.mp4", &new)]).unwrap();
    drop(server);
    let anew = world.server("anew");
    anew.look().unwrap();
    for copied in [false, true] {
        if copied {
            // git knows a file by its times and its place on the disk
            for bytes in [&old, &new] {
                let path = anew.folder().join(FILES).join(sha256(bytes));
                fs::remove_file(&path).unwrap();
                fs::write(&path, bytes).unwrap();
            }
        }
        std::thread::sleep(Duration::from_millis(1100));
        let before = world.tip();
        anew.write(&world.note(1 + usize::from(copied))).unwrap();
        let range = format!("{before}..{MAIN}");
        let written = git(&world.bare, &["diff", "--name-only", &range]);
        assert!(!written.contains(FILES), "copied {copied}: {written}");
        assert_eq!(world.committed(&old), Kept::Bytes);
        assert_eq!(world.committed(&new), Kept::Pointer);
        assert_eq!(anew.changed(), "", "copied {copied}");
        assert!(anew.reads(&[&old, &new]));
    }
}

#[test]
fn a_whole_repository_is_pushed_to_a_host_that_works_through_it_in_silence() {
    let (world, server) = World::imported();
    server.write(&world.note(1)).unwrap();
    let kept = world.tip();
    git(&world.bare, &["update-ref", "-d", MAIN]);
    server.look().unwrap_err();
    let manner = Arc::clone(&world.host.manner);
    manner.next.lock().unwrap().push_front(Push::Held);
    let working = std::thread::spawn(move || {
        // longer than a host that is asked for something may say nothing: 20 s, after the 5 s curl takes to see it
        std::thread::sleep(Duration::from_secs(30));
        manner.release();
    });
    publish(&server.store, &widget()).unwrap();
    working.join().unwrap();
    assert_eq!(world.tip(), kept);
}
