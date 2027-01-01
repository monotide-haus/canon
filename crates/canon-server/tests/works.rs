//! The works on a server, with the real `canon` binary: what canon is told, what stays out of the records, which repositories are
//! read again, and an opening whose server is killed. A test named `works_open_NN_…` proves the scenario `works.open.NN`
//! (`.canon/specs/kind=feature/area=works/`).
//!
//! canon runs behind a script that writes down what it was told and can hold a run at one point. It answers nothing itself.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use canon_model::works_place::WorksPlace;
use canon_server::code::{Code, Credential, Credentials, Source, Sources};
use canon_server::host::Host as RecordsHost;
use canon_server::import::{Request, import};
use canon_server::moving::{self, Brought};
use canon_server::run::{
    Acting, Answer, Caller, Code as _, Found, Invocation, Kind, Operations, Output, Placed,
    RECORDS_REF, Repositories, Repository,
};
use canon_server::store::Store;
use canon_server::{backup, works};
use fixture::{Fixture, REPOSITORY, canon_binary, finding, git};
use git_host::{Host, Push};
use serde_json::{Value, json};

const OTHER: &str = "acme/gadget";
/// A repository without code, on the servers whose test brings works in ([`World::bring_in`]).
const MOVED: &str = "acme/work";
/// The title of a private work.
const TITLE: &str = "the-hidden-title";
/// Who calls, unless a test says somebody else.
const ADA: (&str, &str) = ("ada-the-actor", "ada-the-session");
const BO: (&str, &str) = ("bo-the-actor", "bo-the-session");
const CY: (&str, &str) = ("cy-the-actor", "cy-the-session");
/// Somebody who only reads, and never held a work.
const DEE: (&str, &str) = ("dee-the-actor", "dee-the-session");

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

/// Two repositories on one server; the records of the first can live on a git host.
struct World {
    fixture: Fixture,
    host: Option<Host>,
    store: Arc<Store>,
    code: Arc<Code>,
    operations: Operations,
    tools: PathBuf,
}

fn named(name: &str) -> Repository {
    Repository::parse(name).unwrap()
}

/// The real binary behind the script. While the file `<tools>/hold-<command>` is there, a run of that command makes `reached`
/// and waits: an index and a backup before they begin, one save before it begins, an opening after it ended and before the server hears of it. `half` holds a
/// backup that wrote a part of its file.
fn behind_a_script(tools: &Path) -> PathBuf {
    let script = format!(
        r#"#!/bin/sh
cd_tools='{tools}'
[ -n "$CANON_WORKS" ] && printf '%s\t%s\n' "$1 $2" "$CANON_WORKS" >> "$cd_tools/told"
if [ "$1" = works-index ] && [ -e "$cd_tools/hold-index" ]; then
  touch "$cd_tools/reached"
  while [ -e "$cd_tools/hold-index" ]; do sleep 0.05; done
fi
if [ "$1" = works-backup ] && [ -e "$cd_tools/hold-backup" ]; then
  touch "$cd_tools/reached"
  while [ -e "$cd_tools/hold-backup" ]; do sleep 0.05; done
fi
if [ "$1 $2" = "works-backup --output" ] && [ -e "$cd_tools/hold-half" ]; then
  echo half > "$3"
  touch "$cd_tools/reached"
  while [ -e "$cd_tools/hold-half" ]; do sleep 0.05; done
  exit 1
fi
if [ "$1 $2" = "works save" ] && mv "$cd_tools/hold-save" "$cd_tools/held-save" 2>/dev/null; then
  touch "$cd_tools/reached"
  while [ -e "$cd_tools/held-save" ]; do sleep 0.05; done
fi
if [ "$1 $2" = "works open" ] && [ -e "$cd_tools/hold-open" ]; then
  '{real}' "$@"
  code=$?
  touch "$cd_tools/reached"
  while [ -e "$cd_tools/hold-open" ]; do sleep 0.05; done
  exit $code
fi
exec '{real}' "$@"
"#,
        tools = tools.display(),
        real = canon_binary().display(),
    );
    let place = tools.join("canon");
    fs::write(&place, script).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(&place, runs).unwrap();
    fs::write(tools.join("told"), "").unwrap();
    place
}

fn agent() -> Caller {
    Caller {
        kind: Kind::Agent,
        name: "host-a".to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: true,
        ci: None,
    }
}

fn reader() -> Caller {
    Caller {
        may_write: false,
        ..agent()
    }
}

/// A token for the first repository alone.
fn widget_alone() -> Caller {
    Caller {
        repositories: Repositories::Named(vec![REPOSITORY.to_string()]),
        ..agent()
    }
}

/// One call, by Ada's token and session until it says otherwise.
struct Call<'a> {
    repository: &'a str,
    caller: Caller,
    who: (&'a str, &'a str),
    key: Option<&'a str>,
    file: Option<&'a str>,
}

impl Default for Call<'_> {
    fn default() -> Self {
        Call {
            repository: REPOSITORY,
            caller: agent(),
            who: ADA,
            key: None,
            file: None,
        }
    }
}

impl World {
    fn new() -> World {
        World::with(false, true)
    }

    /// `hosted`: the records of the first repository live on a git host. `backed_up`: the settings name a backup folder.
    fn with(hosted: bool, backed_up: bool) -> World {
        World::over(Fixture::new(), hosted, backed_up)
    }

    /// The same over the repository `fixture` made.
    fn over(fixture: Fixture, hosted: bool, backed_up: bool) -> World {
        let of = |name: &str| fixture.hosts().join(format!("{name}.git"));
        let (from, to) = (of(REPOSITORY), of(OTHER));
        let (from, to) = (from.to_str().unwrap(), to.to_str().unwrap());
        git(&fixture.hosts(), &["clone", "-q", "--mirror", from, to]);
        let host = hosted.then(|| {
            let root = fixture.scratch("records");
            let bare = fixture.scratch("records/acme-widget.git");
            let init = ["init", "-q", "--bare", "--initial-branch=main", "."];
            git(&bare, &init);
            Host::start(root, |user, secret| (user, secret) == ("canon", "records"))
        });
        let records = host.as_ref().map(|host| {
            let url = format!("{}/{{owner}}-{{name}}.git", host.url);
            RecordsHost::new(&url, Some(Arc::new(Signed)), [named(REPOSITORY)])
        });
        let data = fixture.scratch("data");
        let store = Arc::new(Store::open(&data).unwrap().on_host(records));
        let source = Source {
            base: format!("file://{}", fixture.hosts().display()),
            credentials: None,
            proves_absence: true,
        };
        let sources: Sources = BTreeMap::from([("acme".to_string(), source)]);
        let code = Code::new(Arc::clone(&store), sources).without([named(MOVED)]);
        let code = Arc::new(code);
        let request = Request {
            canon: &canon_binary(),
            ..Request::default()
        };
        for name in [REPOSITORY, OTHER] {
            import(&store, &code, &named(name), &request).unwrap();
        }
        if hosted {
            store.tend(&code, &named(REPOSITORY)).unwrap();
        }
        let tools = fixture.scratch("tools");
        let backups = backed_up.then(|| fixture.scratch("backups"));
        let operations = Operations::new(
            Arc::<Store>::clone(&store),
            Arc::<Code>::clone(&code),
            behind_a_script(&tools),
            canon_server::VERSION,
        )
        .with_works(&data, backups.as_deref());
        World {
            fixture,
            host,
            store,
            code,
            operations,
            tools,
        }
    }

    /// canon's answer, a refusal of canon's included, or the server's own refusal.
    fn asked(&self, operation: &str, input: Value, call: Call<'_>) -> Result<Value, atip::Error> {
        let answer = self.asked_of(&self.operations, operation, input, call, Output::Json)?;
        Ok(serde_json::from_str(&answer.run.stdout).unwrap())
    }

    fn asked_of(
        &self,
        operations: &Operations,
        operation: &str,
        input: Value,
        call: Call<'_>,
        output: Output,
    ) -> Result<Answer, atip::Error> {
        let Value::Object(input) = input else {
            panic!("{input} is no object")
        };
        let files = call.file.map(|text| {
            let name = ["file", "rows"]
                .iter()
                .find_map(|argument| input.get(*argument)?.as_str())
                .unwrap();
            let source = self.fixture.scratch("sent").join(format!("{text:p}"));
            fs::write(&source, text).unwrap();
            Placed {
                path: name.to_string(),
                source,
            }
        });
        operations.call(Invocation {
            repository: &named(call.repository),
            operation,
            input,
            commit: None,
            caller: &call.caller,
            acting: Acting::Agent {
                actor: Some(call.who.0),
                session: Some(call.who.1),
                session_origin: None,
                role: Some("reviewer"),
            },
            key: call.key,
            files: files.into_iter().collect(),
            output,
        })
    }

    /// The data of a call that succeeds.
    fn ok(&self, operation: &str, input: Value, call: Call<'_>) -> Value {
        let answer = self.asked(operation, input, call).unwrap();
        assert_eq!(answer["ok"], true, "{operation}: {answer:#}");
        answer["data"].clone()
    }

    /// The error of a call canon refuses, as text and as its code.
    fn refused(&self, operation: &str, input: Value, call: Call<'_>, code: &str) -> String {
        let answer = self.asked(operation, input, call).unwrap();
        assert_eq!(answer["error"]["code"], code, "{operation}: {answer:#}");
        answer["error"].to_string()
    }

    fn open(&self, item: &str, key: &str) -> String {
        let call = Call {
            key: Some(key),
            ..Call::default()
        };
        id_of(&self.ok("works.open", json!({"items": [item]}), call))
    }

    /// The runs about works since the last look, each with what it was told.
    fn told(&self) -> Vec<(String, WorksPlace)> {
        let place = self.tools.join("told");
        let text = fs::read_to_string(&place).unwrap();
        fs::write(&place, "").unwrap();
        text.lines()
            .map(|line| {
                let (command, place) = line.split_once('\t').unwrap();
                (command.to_string(), serde_json::from_str(place).unwrap())
            })
            .collect()
    }

    /// Whether the other repository was read again since the last look.
    fn read_again(&self) -> bool {
        self.told()
            .iter()
            .any(|(command, place)| command.starts_with("works-index") && place.here == OTHER)
    }

    fn hold(&self, command: &str, holds: bool) {
        let place = self.tools.join(format!("hold-{command}"));
        if holds {
            fs::write(place, "").unwrap();
        } else {
            fs::remove_file(place).unwrap();
        }
    }

    fn until_held(&self) {
        let reached = self.tools.join("reached");
        until("a run is held", || reached.exists());
        fs::remove_file(reached).unwrap();
    }

    /// A backup to the folder `out`, as the server or an operator makes it.
    fn back_up_to(&self, out: &Path) -> Result<Value, canon_server::run::StoreError> {
        let private = works::private_below(&self.fixture.scratch("backups"));
        backup::backup(&self.store, &self.tools.join("canon"), Some(&private), out)
    }

    fn back_up(&self) {
        let out = self.fixture.scratch("backups");
        assert_eq!(self.back_up_to(&out).unwrap()["works"], true);
    }

    /// The file with the copy of the database.
    fn copy(&self) -> PathBuf {
        self.fixture.scratch("backups").join("works.db")
    }

    /// Deletes the database, once no run is on its way that would make a new one.
    fn lose_the_database(&self) {
        // a write has its repository read again behind the caller's back, and a search waits for that in every other one
        for repository in [REPOSITORY, OTHER] {
            let call = Call {
                repository,
                ..Call::default()
            };
            let found = self.ok("works.search", json!({"word": ["nothing"]}), call);
            assert!(!found.to_string().contains("in time"), "{found:#}");
        }
        for name in ["works.db", "works.db-wal", "works.db-shm"] {
            drop(fs::remove_file(self.fixture.scratch("data").join(name)));
        }
    }

    /// What the servers of [`World::serve`] logged as `event`, but for the token's.
    fn logged(&self, event: &str) -> Vec<Value> {
        let mut found = Vec::new();
        for log in fs::read_dir(self.fixture.scratch("log")).unwrap() {
            let text = fs::read_to_string(log.unwrap().path()).unwrap();
            let lines = text
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok());
            found.extend(lines.filter(|line: &Value| line["event"] == event));
        }
        found
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.store.folder(&named(name)).unwrap()
    }

    fn tip(&self) -> String {
        git(&self.folder(REPOSITORY), &["rev-parse", RECORDS_REF])
    }

    fn bare(&self) -> PathBuf {
        self.fixture.scratch("records/acme-widget.git")
    }

    /// Every file and every git object of the server, its git host and its backups that holds `text`, but for the database of the
    /// works and the folder of private ones. A bundle and a pack are read by git, since they are compressed.
    fn holding(&self, text: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for root in ["data", "records", "backups", "log"] {
            search(&self.fixture.scratch(root), text, &mut found);
        }
        found
    }
}

fn id_of(opened: &Value) -> String {
    opened["id"].as_str().unwrap().to_string()
}

fn until(what: &str, mut is: impl FnMut() -> bool) {
    let since = Instant::now();
    while !is() {
        assert!(since.elapsed() < Duration::from_secs(60), "until {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn holds(bytes: &[u8], text: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(text)
}

/// Whether an object of the git folder `dir` holds `text`, one that no ref reaches included.
fn in_an_object(dir: &Path, text: &str) -> bool {
    let mut git = Command::new("git")
        .current_dir(dir)
        .args(["cat-file", "--batch-all-objects", "--batch", "--unordered"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let count = Command::new("grep")
        .args(["-a", "-c", "-F", "-e", text])
        .stdin(git.stdout.take().unwrap())
        .output()
        .unwrap();
    assert!(
        git.wait().unwrap().success(),
        "git cat-file in {}",
        dir.display()
    );
    String::from_utf8(count.stdout).unwrap().trim() != "0"
}

fn search(folder: &Path, text: &str, found: &mut BTreeSet<String>) {
    let grep = Command::new("grep")
        .args(["-r", "-a", "-l", "-F"])
        .args(["--exclude=works.db*", "--exclude-dir=works-private"])
        .args(["-e", text])
        .arg(folder)
        .output()
        .unwrap();
    let files = String::from_utf8(grep.stdout).unwrap();
    found.extend(files.lines().map(str::to_string));
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let is_git = ["objects", "refs"]
            .iter()
            .all(|part| folder.join(part).is_dir());
        if is_git && in_an_object(&folder, text) {
            found.insert(format!("{} (an object)", folder.display()));
        }
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() && !path.is_symlink() && !is_git {
                folders.push(path);
            } else if path.extension().is_some_and(|end| end == "bundle") {
                let unpacked = tempfile::tempdir().unwrap();
                let (from, to) = (path.to_str().unwrap(), unpacked.path().join("all"));
                let clone = ["clone", "-q", "--mirror", from, to.to_str().unwrap()];
                git(unpacked.path(), &clone);
                if in_an_object(&to, text) {
                    found.insert(format!("{from} (an object)"));
                }
            }
        }
    }
}

#[test]
fn a_write_about_a_work_leaves_no_answer_and_no_name_beside_the_records_and_a_repeat_is_answered_again()
 {
    let world = World::new();
    let call = || Call {
        key: Some("k1"),
        ..Call::default()
    };
    let input = |title: &str| json!({"items": ["standing#tests"], "title": title});
    let first = world.ok("works.open", input("Tests"), call());
    let folder = world.folder(REPOSITORY);
    let message = git(&folder, &["log", "-1", "--format=%an %cn %B", RECORDS_REF]);
    assert!(message.contains("works.open"), "{message}");
    let changed = git(&folder, &["show", "--name-only", "--format=", RECORDS_REF]);
    let (records, receipts): (Vec<&str>, Vec<&str>) = changed
        .lines()
        .partition(|path| path.contains("/kind=work_event/"));
    assert_eq!((records.len(), receipts.len()), (1, 1), "{changed}");
    let receipt = fs::read_to_string(folder.join(receipts[0])).unwrap();
    for hidden in [ADA.0, ADA.1, "Tests", id_of(&first).as_str()] {
        assert!(!message.contains(hidden), "{message}");
        assert!(!receipt.contains(hidden), "{receipt}");
    }

    world.told();
    let tip = world.tip();
    let again = world.ok("works.open", input("Tests"), call());
    assert_eq!(
        (&again["id"], &again["hold"]),
        (&first["id"], &first["hold"])
    );
    assert_eq!(world.tip(), tip, "a repeat records nothing");
    let told = world.told();
    let (_, place) = told
        .iter()
        .find(|(command, _)| command == "works open")
        .unwrap();
    assert!(place.repeat);
    let refused = world.asked("works.open", input("another"), call());
    assert_eq!(refused.unwrap_err().code(), "IDEMPOTENCY_KEY_CONFLICT");
}

#[test]
fn works_hold_01_of_two_claims_at_once_one_holds() {
    let world = World::new();
    let input = json!({"items": ["standing#tests"], "noClaim": true});
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    let id = id_of(&world.ok("works.open", input, call));
    let claim = |who| {
        let call = Call {
            who,
            ..Call::default()
        };
        world.asked("works.claim", json!({"id": id}), call).unwrap()
    };
    let answers = std::thread::scope(|scope| {
        let both = [ADA, BO].map(|who| scope.spawn(move || (who, claim(who))));
        both.map(|one| one.join().unwrap())
    });
    let (won, lost): (Vec<_>, Vec<_>) = answers
        .into_iter()
        .partition(|(_, answer)| answer["ok"] == true);
    assert_eq!((won.len(), lost.len()), (1, 1), "{won:?} {lost:?}");
    let error = &lost[0].1["error"];
    assert_eq!(error["code"], "WORK_HOLD_CONFLICT", "{error:#}");
    assert!(error.to_string().contains(won[0].0.0), "{error:#}");
}

#[test]
fn works_hold_11_claims_and_drafts_make_no_record_and_take_the_right_to_write() {
    let world = World::new();
    let input = json!({"items": ["standing#tests"], "noClaim": true});
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    let id = id_of(&world.ok("works.open", input, call));
    let tip = world.tip();
    world.ok("works.claim", json!({"id": id}), Call::default());
    let save = |caller: Caller, text: &str| {
        let call = Call {
            caller,
            file: Some(text),
            key: Some("a key of a client"),
            ..Call::default()
        };
        world.asked("works.save", json!({"id": id, "file": "draft.md"}), call)
    };
    for number in 1..=10 {
        let saved = save(agent(), &format!("draft {number}")).unwrap();
        assert_eq!(saved["ok"], true, "{saved:#}");
    }
    let held = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(held["draft"]["text"], "draft 10");
    assert_eq!(save(reader(), "no").unwrap_err().code(), "OWNER_DENIED");
    world.ok("works.release", json!({"work": id}), Call::default());
    assert_eq!(world.tip(), tip);
    assert!(!world.folder(REPOSITORY).join("draft.md").exists());
}

/// The first of two saves of one session is held before it begins, so it is written last.
#[test]
fn a_save_holds_up_nobody_and_of_two_at_once_the_one_written_last_stands() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    let folder = world.folder(REPOSITORY);
    world.hold("save", true);
    let first = std::thread::scope(|scope| {
        let first = scope.spawn(|| save(&world, &id, "the first"));
        world.until_held();
        assert!(!folder.join("draft.md").exists());
        // the other calls end while it runs
        let second = save(&world, &id, "the second");
        assert_eq!(second["ok"], true, "{second:#}");
        let held = world.ok("works.get", json!({"id": id}), Call::default());
        assert_eq!(held["draft"]["text"], "the second");
        assert_eq!(held["draft"]["at"], second["data"]["at"]);
        fs::remove_file(world.tools.join("held-save")).unwrap();
        first.join().unwrap()
    });
    assert_eq!(first["ok"], true, "{first:#}");
    let held = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(held["draft"]["text"], "the first");
    assert_eq!(held["draft"]["at"], first["data"]["at"]);
}

/// A file of a save lies where it was uploaded, which is nobody's to know.
#[test]
fn a_refused_save_names_its_file_as_the_caller_does() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    let sent = world.fixture.scratch("sent");
    for (name, text, why) in [
        ("notes/draft.md", " ", "it is empty"),
        ("./draft.md", "\n", "it is empty"),
    ] {
        let call = Call {
            file: Some(text),
            ..Call::default()
        };
        let input = json!({"id": id, "file": name});
        let refusal = world.refused("works.save", input, call, "WORK_FILE_INVALID");
        assert!(refusal.contains(&format!("`{name}`: {why}")), "{refusal}");
        assert!(!refusal.contains(sent.to_str().unwrap()), "{refusal}");
    }
    // a file of the server that the call did not bring
    let database = world.fixture.scratch("data").join("works.db");
    let input = json!({"id": id, "file": database});
    let call = Call::default();
    let refused = world.asked("works.save", input, call).unwrap_err();
    assert_eq!(refused.code(), "INPUT_INVALID");
}

#[test]
fn works_hold_09_a_lost_database_is_read_again_from_the_records() {
    let world = World::new();
    let call = |key| Call {
        key: Some(key),
        ..Call::default()
    };
    let closed = world.open("standing#issues", "k1");
    let result = json!({"work": closed, "delivered": ["code=decision:issue-7"], "whatChanged": ["Implemented issue fix"]});
    world.ok("works.close", result, call("k2"));
    let id = world.open("standing#tests", "k3");
    let question = json!({"id": id, "whom": "dana", "note": "Which tests are slow?"});
    world.ok("works.ask", question, call("k4"));
    let hand = Call {
        file: Some("go on with the slow ones"),
        ..call("k5")
    };
    let to_bo = json!({"id": id, "receiver": BO.0, "file": "brief.md"});
    let handed = world.ok("works.hand", to_bo, hand);
    let shown = |world: &World| {
        [&id, &closed].map(|id| {
            let input = json!({"id": id, "events": true});
            world.ok("works.get", input, Call::default())
        })
    };
    let before = shown(&world);
    world.lose_the_database();
    let after = shown(&world);
    assert_eq!(after, before);
    let told = before[0].to_string();
    assert!(told.contains("Which tests are slow?"), "{told}");
    assert_eq!(before[1]["state"], "closed");
    let bo = Call {
        who: BO,
        ..Call::default()
    };
    let claimed = world.ok("works.claim", json!({"id": id}), bo);
    assert_eq!(
        claimed["hold"], handed["hold"],
        "one more than in the records"
    );
}

#[test]
fn works_hold_04_the_end_of_a_session_frees_what_it_holds() {
    let world = World::new();
    let mine = [
        world.open("standing#tests", "k1"),
        world.open("standing#issues", "k2"),
    ];
    let bo = || Call {
        who: BO,
        ..Call::default()
    };
    let input = json!({"items": ["standing#branches"]});
    let call = Call {
        key: Some("k3"),
        ..bo()
    };
    let other = id_of(&world.ok("works.open", input, call));
    world.ok("works.release", json!({}), Call::default());
    let claim = |id: &str| json!({"id": id});
    world.refused(
        "works.claim",
        claim(&other),
        Call::default(),
        "WORK_HOLD_CONFLICT",
    );
    for id in &mine {
        world.ok("works.claim", claim(id), bo());
    }
}

#[test]
fn works_hold_12_and_13_a_live_hold_is_taken_over_with_a_reason_alone() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    let bo = |key| Call {
        who: BO,
        key: Some(key),
        ..Call::default()
    };
    let held = |world: &World| world.ok("works.get", json!({"id": id}), Call::default());
    let (tip, before) = (world.tip(), held(&world)["holder"].clone());
    assert_eq!(before["actor"], ADA.0);
    let without = world.asked("works.take-over", json!({"id": id}), bo("k2"));
    assert!(!without.is_ok_and(|answer| answer["ok"] == true));
    assert_eq!((world.tip(), &held(&world)["holder"]), (tip, &before));

    let reason = "ada went home";
    let input = || json!({"id": id, "reason": reason});
    let taken = world.ok("works.take-over", input(), bo("k3"));
    assert!(
        taken["hold"].as_u64() > before["number"].as_u64(),
        "{taken:#}"
    );
    let tip = world.tip();
    let again = world.ok("works.take-over", input(), bo("k3"));
    assert_eq!((&again["hold"], world.tip()), (&taken["hold"], tip));
    let shown = json!({"id": id, "events": true});
    let record = world.ok("works.get", shown, bo("k4"))["record"].to_string();
    assert!(record.contains(reason), "{record}");

    // the former holder hears of it with his next answer, once, and saves nothing
    let told = || {
        let answer = world.asked("works.list", json!({}), Call::default());
        answer.unwrap()["meta"]["warnings"].to_string()
    };
    let first = told();
    assert!(first.contains(BO.0) && first.contains(reason), "{first}");
    assert!(!told().contains(reason));
    let late = Call {
        file: Some("too late"),
        ..Call::default()
    };
    let input = json!({"id": id, "file": "draft.md"});
    world.refused("works.save", input, late, "WORK_HOLD_STALE");
}

#[test]
fn another_repository_is_read_again_when_its_works_or_items_moved_and_not_for_a_review() {
    let world = World::new();
    // each opening is about another item, so none asks for an answer
    world.open("standing#branches", "k1");
    assert!(world.read_again());
    world.open("standing#issues", "k2");
    assert!(!world.read_again());

    let write = |operation: &str, input: Value| {
        let call = Call {
            repository: OTHER,
            key: Some(operation),
            ..Call::default()
        };
        world.ok(operation, input, call);
    };
    let noted = finding(2, 1, &world.fixture.reviewed);
    write("findings.create", noted);
    world.open("standing#tests", "k3");
    assert!(!world.read_again(), "no work and no item");

    write(
        "subjects.create",
        json!({"id": "sign-out", "domain": "auth", "title": "Sign out"}),
    );
    write(
        "changes.create",
        json!({"id": "sign-out-page", "subject": "sign-out", "title": "Sign out"}),
    );
    world.open("standing#releases", "k4");
    assert!(world.read_again(), "a new change may link sections");
}

#[test]
fn works_open_16_the_records_and_everything_beside_them_hold_nothing_of_a_private_work() {
    let world = World::new();
    let call = |key| Call {
        key: Some(key),
        ..Call::default()
    };
    let (target, performer) = ("standing#tests", "the-private-performer");
    let input = json!({
        "items": [target], "title": TITLE, "private": true, "directive": ["private-directive-7"], "workKind": "documentation",
        "deliver": [format!("text={performer}"), "review=none"], "closest": ["text=README.md"],
    });
    let id = id_of(&world.ok("works.open", input, call("k1")));
    let brief = "the private brief";
    let hand = Call {
        file: Some(brief),
        ..call("k2")
    };
    let to = json!({"id": id, "receiver": CY.0, "file": "brief.md"});
    world.ok("works.hand", to, hand);
    let cy = Call {
        who: CY,
        ..Call::default()
    };
    world.ok("works.claim", json!({"id": id}), cy);
    let reason = "the private reason";
    let take = json!({"id": id, "reason": reason});
    world.ok("works.take-over", take, call("k3"));
    let result = "ADR-999-private";
    let close = json!({"work": id, "delivered": [format!("text=decision:{result}")], "whatChanged": ["Documented private decision"]});
    world.ok("works.close", close, call("k4"));
    world.back_up();

    for hidden in [
        TITLE,
        target,
        performer,
        brief,
        CY.0,
        CY.1,
        reason,
        result,
        "private-directive-7",
        ADA.0,
        ADA.1,
    ] {
        assert_eq!(world.holding(hidden), BTreeSet::new(), "{hidden}");
    }
    assert!(
        !world.holding(&id).is_empty(),
        "the search finds what is there"
    );
    let events = world
        .folder(REPOSITORY)
        .join(format!(".canon/ledger/kind=work_event/work={id}"));
    let mut states = Vec::new();
    for file in fs::read_dir(events).unwrap() {
        let event: Value =
            serde_json::from_slice(&fs::read(file.unwrap().path()).unwrap()).unwrap();
        states.push((event["actor"]["agent_id"].clone(), event["state"].clone()));
    }
    states.sort_by_key(|(_, state)| state.to_string());
    let of = |state: &str| (json!("private"), json!(state));
    assert_eq!(states, [of("closed"), of("open"), of("open"), of("open")]);

    // the backup alone brings it back, to a server that has another folder for private works
    let empty = Store::open(&world.fixture.scratch("after")).unwrap();
    let anew = world.fixture.scratch("after-private");
    let (canon, backups) = (canon_binary(), world.fixture.scratch("backups"));
    let restore = || works::restore(&empty, &canon, Some(&anew), &backups).unwrap();
    assert!(restore());
    let db = world.fixture.scratch("after").join("works.db");
    assert!(holds(&fs::read(&db).unwrap(), TITLE));
    assert_eq!(fs::read_dir(&anew).unwrap().count(), 4);
    fs::write(&db, "newer").unwrap();
    assert!(!restore());
    assert_eq!(fs::read(&db).unwrap(), b"newer", "nothing is replaced");
}

#[test]
fn works_open_17_a_work_over_two_repositories_is_one_work() {
    let world = World::new();
    let there = format!("{OTHER}:standing#tests");
    let input = json!({
        "items": ["standing#tests", there], "workKind": "documentation", "title": "Tests in both",
        "deliver": ["text=ada", "review=bo"], "closest": ["text=README.md", "review=README.md"],
    });
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    let id = id_of(&world.ok("works.open", input, call));
    let from = |repository| Call {
        repository,
        key: Some("k2"),
        ..Call::default()
    };
    // the other repository's runs take the work from the database
    until("the work is read", || {
        let answer = world.asked("works.get", json!({"id": id}), from(OTHER));
        answer.unwrap()["ok"] == true
    });
    for repository in [REPOSITORY, OTHER] {
        let shown = world.ok("works.get", json!({"id": id}), from(repository));
        assert_eq!(shown["title"], "Tests in both", "{shown:#}");
        assert_eq!(shown["about"], json!(["standing#tests", there]));
        let delivers = shown["deliverables"].to_string();
        assert!(delivers.contains("ada") && delivers.contains("bo"));
        // its part: the work is found by the repository's own section
        let of_its_own = json!({"item": "standing#tests"});
        let found = world.ok("works.search", of_its_own, from(repository));
        assert_eq!(found["works"][0]["id"], json!(id), "{found:#}");
        let own = json!({"items": ["standing#tests"]});
        let refusal = world.refused("works.open", own, from(repository), "WORK_ANSWER_REQUIRED");
        assert!(refusal.contains(&id), "{refusal}");
    }
}

#[test]
fn works_open_18_two_openings_at_once_on_one_item_do_not_both_pass_unasked() {
    let world = World::new();
    let there = || {
        let input = json!({"items": [format!("{REPOSITORY}:standing#tests")]});
        let call = Call {
            repository: OTHER,
            who: BO,
            key: Some("k2"),
            ..Call::default()
        };
        (input, call)
    };
    let first = std::thread::scope(|scope| {
        world.hold("open", true);
        let first = scope.spawn(|| world.open("standing#tests", "k1"));
        world.until_held();
        world.hold("open", false);
        world.hold("index", true);
        // whether or not the first is recorded by now, nobody has read it
        let (input, call) = there();
        let refusal = world.refused("works.open", input, call, "WORK_OPEN_CONFLICT");
        assert!(refusal.contains("again"), "{refusal}");
        world.hold("index", false);
        first.join().unwrap()
    });
    // Nobody waits for the run that was held, since it lasted so long: until it has ended, the answer is again to come later.
    until("the first is there to be answered", || {
        let (input, call) = there();
        let answer = world.asked("works.open", input, call).unwrap();
        let error = &answer["error"];
        if error["code"] == "WORK_OPEN_CONFLICT" {
            return false;
        }
        assert_eq!(error["code"], "WORK_ANSWER_REQUIRED", "{answer:#}");
        assert!(error.to_string().contains(&first), "{answer:#}");
        true
    });
}

#[test]
fn works_open_20_a_server_without_a_backup_folder_refuses_a_private_work() {
    let world = World::with(false, false);
    let input = json!({"items": ["standing#tests"], "title": TITLE, "private": true});
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    world.refused("works.open", input, call, "WORK_PRIVATE_DENIED");
    assert_eq!(world.holding(TITLE), BTreeSet::new());
    for entry in fs::read_dir(world.fixture.scratch("data")).unwrap() {
        let path = entry.unwrap().path();
        assert!(!path.is_file() || !holds(&fs::read(&path).unwrap(), TITLE));
    }
}

#[test]
fn works_open_21_a_private_work_outlives_the_database() {
    let world = World::new();
    let input = json!({"items": ["standing#tests"], "title": TITLE, "private": true});
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    let id = id_of(&world.ok("works.open", input, call));
    world.lose_the_database();
    let shown = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(
        (&shown["title"], &shown["state"]),
        (&json!(TITLE), &json!("open"))
    );
    let only_reads = Call {
        caller: reader(),
        ..Call::default()
    };
    let shown = world.ok("works.get", json!({"id": id, "events": true}), only_reads);
    assert_eq!(shown["state"], "open");
    assert!(!shown.to_string().contains(TITLE), "{shown:#}");
}

#[test]
fn works_open_22_an_opening_says_which_repositories_were_not_compared() {
    let world = World::new();
    git(&world.folder(OTHER), &["update-ref", "-d", RECORDS_REF]);
    let call = |repository| Call {
        repository,
        key: Some("k1"),
        ..Call::default()
    };
    let input = || json!({"items": ["standing#tests"]});
    let opened = world.ok("works.open", input(), call(REPOSITORY));
    assert_eq!(opened["notCompared"][0]["repository"], OTHER, "{opened:#}");
    let shown = json!({"id": opened["id"], "events": true});
    let shown = world.ok("works.get", shown, Call::default());
    let recorded = shown["record"].to_string();
    assert!(recorded.contains(OTHER), "{recorded}");

    let refused = world.asked("works.open", input(), call(OTHER)).unwrap_err();
    assert_eq!(refused.code(), "UPSTREAM_UNAVAILABLE");
    let told = serde_json::to_value(&refused).unwrap();
    assert!(
        told["retryAfter"]
            .as_u64()
            .is_some_and(|seconds| seconds > 0),
        "{told:#}"
    );
}

/// Ada's hold on a new work about `item`, taken so often that its number is far above the one the records know.
fn held_often(world: &World, item: &str, key: &str) -> String {
    let id = world.open(item, key);
    for _ in 0..3 {
        world.ok("works.release", json!({"work": id}), Call::default());
        world.ok("works.claim", json!({"id": id}), Call::default());
    }
    id
}

fn save(world: &World, id: &str, text: &str) -> Value {
    let call = Call {
        file: Some(text),
        ..Call::default()
    };
    let input = json!({"id": id, "file": "draft.md"});
    world.asked("works.save", input, call).unwrap()
}

#[test]
fn a_server_without_a_database_takes_its_copy_back_and_the_records_win_over_it() {
    let world = World::with(true, true);
    let handed = held_often(&world, "standing#tests", "k1");
    let taken = held_often(&world, "standing#issues", "k2");
    let closed = held_often(&world, "standing#branches", "k3");
    let kept = held_often(&world, "standing#releases", "k4");
    for id in [&handed, &taken, &closed, &kept] {
        assert_eq!(save(&world, id, "as far as ada came")["ok"], true);
    }
    world.back_up();
    // times are compared by the second
    let copied = chrono::Utc::now().timestamp();
    until("the next second", || {
        chrono::Utc::now().timestamp() > copied
    });

    // the numbers begin again at what the records know, and the copy has higher ones
    world.lose_the_database();
    let by = |who, key| Call {
        who,
        key: Some(key),
        ..Call::default()
    };
    let to_bo = json!({"id": handed, "receiver": BO.0, "file": "brief.md"});
    let hand = Call {
        file: Some("go on"),
        ..by(ADA, "k5")
    };
    world.ok("works.hand", to_bo, hand);
    let take = json!({"id": taken, "reason": "ada went home"});
    world.ok("works.take-over", take, by(BO, "k6"));
    let result = json!({"work": closed, "delivered": ["code=decision:issue-7"], "whatChanged": ["Implemented issue fix"]});
    world.ok("works.close", result, by(ADA, "k7"));
    world.lose_the_database();
    drop(world.serve());

    let restored = world.logged("works-restored");
    assert_eq!(restored.len(), 1, "{restored:?}");
    assert_eq!(restored[0]["from"], json!(world.copy()));
    assert!(restored[0]["madeAt"].is_string(), "{restored:?}");
    let shown = |id: &str| world.ok("works.get", json!({"id": id}), Call::default());
    let refused = |id: &str| save(&world, id, "late")["error"]["code"].clone();
    let old = shown(&kept)["holder"]["number"].as_u64().unwrap();
    assert_eq!(old, 4);
    assert!(shown(&handed)["holder"].is_null(), "{:#}", shown(&handed));
    assert_eq!(refused(&handed), "WORK_HOLD_STALE");
    let claimed = world.ok("works.claim", json!({"id": handed}), by(BO, "k8"));
    assert!(claimed["hold"].as_u64() > Some(old), "{claimed:#}");
    let holder = shown(&taken)["holder"].clone();
    assert_eq!(holder["actor"], BO.0, "{holder:#}");
    assert!(holder["number"].as_u64() > Some(old), "{holder:#}");
    assert_eq!(refused(&taken), "WORK_HOLD_STALE");
    assert_eq!(shown(&closed)["state"], "closed");
    assert_eq!(refused(&closed), "WORK_STATE_CONFLICT");
    // what no record speaks against is back
    let back = shown(&kept);
    assert_eq!(back["holder"]["actor"], ADA.0);
    assert_eq!(back["draft"]["text"], "as far as ada came");
    assert_eq!(save(&world, &kept, "further")["ok"], true);
}

#[test]
fn a_copy_that_does_not_open_is_kept_and_named_and_the_server_starts_without_it() {
    let world = World::with(true, true);
    let id = world.open("standing#tests", "k1");
    world.back_up();
    let whole = fs::read(world.copy()).unwrap();
    let half = &whole[..whole.len() / 2];
    fs::write(world.copy(), half).unwrap();
    world.lose_the_database();
    drop(world.serve());
    assert!(world.logged("works-restored").is_empty());
    let kept: Vec<PathBuf> = fs::read_dir(world.fixture.scratch("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.display().to_string().contains("works.db.unread-"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(fs::read(&kept[0]).unwrap(), half);
    let said = json!(world.logged("problem")).to_string();
    assert!(said.contains(kept[0].to_str().unwrap()), "{said}");
    let shown = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(shown["state"], "open", "the records have the work");
}

#[test]
fn a_server_killed_while_it_copies_the_database_leaves_the_last_copy_whole() {
    let world = World::with(true, true);
    let id = held_often(&world, "standing#tests", "k1");
    world.back_up();
    let whole = fs::read(world.copy()).unwrap();
    world.hold("half", true);
    let server = world.serve();
    world.until_held();
    drop(server);
    assert_eq!(fs::read(world.copy()).unwrap(), whole);
    world.hold("half", false);

    let parts = || -> Vec<String> {
        ["data", "backups"]
            .iter()
            .flat_map(|folder| fs::read_dir(world.fixture.scratch(folder)).unwrap())
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("works.db@"))
            .collect()
    };
    // and what a copy to the backups leaves when it is cut off
    fs::write(world.fixture.scratch("backups").join("works.db@1-1"), "ha").unwrap();
    assert_eq!(parts().len(), 2, "{:?}", parts());
    world.lose_the_database();
    let server = world.serve();
    until("the backup is made", || !world.logged("backup").is_empty());
    drop(server);
    assert_eq!(parts(), Vec::<String>::new());
    let shown = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(shown["holder"]["number"], 4, "{shown:#}");
}

/// The steps of `docs/remote/060-backup.md` for a server whose database is damaged.
#[test]
fn a_damaged_database_is_replaced_by_the_copy_which_no_backup_touched() {
    let world = World::with(true, true);
    let id = world.open("standing#tests", "k1");
    assert_eq!(save(&world, &id, "as far as ada came")["ok"], true);
    world.back_up();
    let whole = fs::read(world.copy()).unwrap();
    let data = world.fixture.scratch("data");
    world.lose_the_database();
    fs::write(data.join("works.db"), "no database\n".repeat(400)).unwrap();
    world.refused("works.list", json!({}), Call::default(), "WORKS_DB_CORRUPT");
    let backups = world.fixture.scratch("backups");
    let failed = world.back_up_to(&backups).unwrap_err().to_string();
    assert!(failed.contains("the works"), "{failed}");
    assert_eq!(fs::read(world.copy()).unwrap(), whole);

    let steps = format!(
        "cd {}\ncp {} works.db.new\nrm -f works.db-wal works.db-shm\nmv works.db.new works.db\n",
        data.display(),
        world.copy().display()
    );
    let ran = Command::new("sh").args(["-euc", &steps]).status().unwrap();
    assert!(ran.success());
    drop(world.serve());
    let shown = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(shown["draft"]["text"], "as far as ada came", "{shown:#}");
}

#[test]
fn a_private_work_opened_during_a_backup_has_its_event_in_it() {
    let world = World::new();
    let open = |item: &str, key: &str| {
        let input = json!({"items": [item], "title": TITLE, "private": true});
        let call = Call {
            key: Some(key),
            ..Call::default()
        };
        world.ok("works.open", input, call);
    };
    open("standing#tests", "k1");
    let out = world.fixture.scratch("elsewhere");
    world.hold("backup", true);
    std::thread::scope(|scope| {
        let backup = scope.spawn(|| world.back_up_to(&out));
        world.until_held();
        open("standing#issues", "k2");
        world.hold("backup", false);
        backup.join().unwrap().unwrap();
    });
    let events = fs::read_dir(works::private_below(&out)).unwrap().count();
    assert_eq!(events, 2);
}

/// The lines of the one word that was searched, by repository.
fn lines(found: &Value) -> BTreeMap<String, Value> {
    let words = found["words"].as_array().unwrap();
    assert_eq!(words.len(), 1, "{found:#}");
    let lines = words[0]["repositories"].as_array().unwrap();
    lines
        .iter()
        .map(|line| {
            let name = line["repository"].as_str().unwrap();
            (name.to_string(), line.clone())
        })
        .collect()
}

#[test]
fn works_search_02_a_repository_that_cannot_be_read_has_a_line_that_says_so() {
    let world = World::new();
    let input = json!({"items": ["standing#tests"], "title": "Sweeping the tests"});
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    world.ok("works.open", input, call);
    let search = || {
        let found = world.ok(
            "works.search",
            json!({"word": ["sweeping"]}),
            Call::default(),
        );
        lines(&found)
    };
    let before = search();
    assert_eq!(before[REPOSITORY]["works"], 1, "{before:?}");
    assert_eq!(before[OTHER]["works"], 0, "{before:?}");
    git(&world.folder(OTHER), &["update-ref", "-d", RECORDS_REF]);
    let after = search();
    assert_eq!(after.len(), 2);
    assert_eq!(after[REPOSITORY], before[REPOSITORY]);
    assert!(after[OTHER]["notRead"].is_string(), "{after:?}");
    assert!(after[OTHER].get("works").is_none(), "{after:?}");
}

#[test]
fn works_search_04_a_repository_the_token_does_not_cover_is_counted_and_not_shown() {
    let world = World::new();
    let title = "Sweeping the tests";
    let input = json!({"items": ["standing#tests"], "title": title});
    let call = Call {
        repository: OTHER,
        key: Some("k1"),
        ..Call::default()
    };
    let id = id_of(&world.ok("works.open", input, call));
    let search = |caller| {
        let call = Call {
            caller,
            ..Call::default()
        };
        world.ok("works.search", json!({"word": ["sweeping"]}), call)
    };
    let all = search(agent());
    assert_eq!(lines(&all)[OTHER]["works"], 1, "{all:#}");
    let found = search(widget_alone());
    assert_eq!(lines(&found).into_keys().collect::<Vec<_>>(), [REPOSITORY]);
    assert_eq!(found["closedRepositories"], 1, "{found:#}");
    for hidden in [OTHER, title, id.as_str()] {
        assert!(!found.to_string().contains(hidden), "{hidden}: {found:#}");
    }
}

#[test]
fn a_run_is_told_which_repositories_the_token_covers_and_may_write() {
    let world = World::new();
    let covered = |caller: Caller| {
        let call = Call {
            caller,
            ..Call::default()
        };
        world.ok("works.list", json!({}), call);
        // a run that reads another repository for a later call may be told of meanwhile
        let mut told = world.told().into_iter();
        let (_, place) = told.find(|(command, _)| command == "works list").unwrap();
        assert_eq!(place.here, REPOSITORY);
        place
            .repositories
            .into_iter()
            .map(|held| (held.name, held.readable, held.writable))
            .collect::<Vec<_>>()
    };
    let of = |other: (bool, bool), own: (bool, bool)| {
        vec![
            (OTHER.to_string(), other.0, other.1),
            (REPOSITORY.to_string(), own.0, own.1),
        ]
    };
    assert_eq!(covered(widget_alone()), of((false, false), (true, true)));
    assert_eq!(covered(reader()), of((true, false), (true, false)));

    // of a repository the token does not cover an opening says that there is one
    let call = Call {
        caller: widget_alone(),
        key: Some("k1"),
        ..Call::default()
    };
    let opened = world.ok("works.open", json!({"items": ["standing#tests"]}), call);
    assert_eq!(opened["closedRepositories"], 1, "{opened:#}");
    assert!(!opened.to_string().contains(OTHER), "{opened:#}");
}

#[test]
fn a_list_of_items_is_told_of_the_works_and_waits_for_no_other_repository() {
    let world = World::new();
    let from_other = Call {
        repository: OTHER,
        ..Call::default()
    };
    world.ok("items.list", json!({}), from_other);
    let told = world.told();
    let runs: Vec<&str> = told.iter().map(|(command, _)| command.as_str()).collect();
    assert_eq!(runs, ["items list"]);
    assert_eq!(told[0].1.here, OTHER);
    assert_eq!(told[0].1.repositories.len(), 2);
}

/// What the list of items of `repository` says of the section `item`, once every repository was read.
fn state_of(world: &World, repository: &str, item: &str, caller: &Caller) -> Value {
    let mut listed = Value::Null;
    until("every repository was read", || {
        let call = Call {
            repository,
            caller: caller.clone(),
            ..Call::default()
        };
        listed = world.ok("items.list", json!({}), call);
        listed["notCompared"].is_null()
    });
    let items = listed["items"].as_array().unwrap();
    let item = items.iter().find(|held| held["id"] == item).unwrap();
    item["state"].clone()
}

#[test]
fn an_item_is_in_work_when_a_work_opened_in_another_repository_is_about_it() {
    let world = World::new();
    // reads every repository, as a server does at its start
    for repository in [REPOSITORY, OTHER] {
        let call = Call {
            repository,
            ..Call::default()
        };
        world.ok("works.search", json!({"word": ["nothing"]}), call);
    }
    let state = |item: &str| state_of(&world, OTHER, item, &agent());
    assert_eq!(state("standing#tests"), "open");
    let id = world.open(&format!("{OTHER}:standing#tests"), "k1");
    until("the work is read", || state("standing#tests") == "in_work");
    assert_eq!(state("standing#issues"), "open");
    let result = json!({"work": id, "delivered": ["code=decision:issue-7"], "whatChanged": ["Implemented issue fix"]});
    let call = Call {
        key: Some("k2"),
        ..Call::default()
    };
    world.ok("works.close", result, call);
    until("the closing is read", || state("standing#tests") == "built");
}

#[test]
fn a_line_about_an_item_is_recorded_once_and_counts_in_every_later_list() {
    let world = World::new();
    // reads every repository, as a server does at its start
    for repository in [REPOSITORY, OTHER] {
        let call = Call {
            repository,
            ..Call::default()
        };
        world.ok("works.search", json!({"word": ["nothing"]}), call);
    }
    let input =
        json!({"item": "standing#tests", "until": "2099-01-31", "reason": "after the release"});
    let defer = |caller: Caller, key| {
        let call = Call {
            caller,
            key: Some(key),
            ..Call::default()
        };
        world.asked("items.defer", input.clone(), call)
    };
    let first = defer(agent(), "k1").unwrap();
    assert_eq!(first["ok"], true, "{first:#}");
    let tip = world.tip();
    let again = defer(agent(), "k1").unwrap();
    assert_eq!(again["data"]["id"], first["data"]["id"], "{again:#}");
    assert_eq!(world.tip(), tip, "a repeat records nothing");
    assert_eq!(
        defer(reader(), "k2").unwrap_err().code(),
        "OWNER_DENIED",
        "whoever only reads says nothing of an item"
    );
    let state = |item| state_of(&world, REPOSITORY, item, &reader());
    assert_eq!(state("standing#tests"), "deferred");
    assert_eq!(state("standing#issues"), "open");
}

#[test]
fn a_token_that_only_reads_does_not_learn_what_a_private_work_is_about() {
    let world = World::new();
    let input = json!({"items": ["standing#tests"], "title": TITLE, "private": true});
    let call = Call {
        key: Some("k1"),
        ..Call::default()
    };
    world.ok(
        "works.search",
        json!({"word": ["nothing"]}),
        Call::default(),
    );
    world.ok("works.open", input, call);
    let state = |caller| state_of(&world, REPOSITORY, "standing#tests", &caller);
    assert_eq!(state(agent()), "in_work");
    assert_eq!(state(reader()), "open");
}

#[test]
fn a_call_of_any_operation_marks_its_session_as_seen_once() {
    let world = World::new();
    // nobody called yet: every repository is read, so that the calls below start no run but their own
    world.operations.works().unwrap().catch_up();
    world.told();
    world.ok("status", json!({}), Call::default());
    assert!(
        world.told().is_empty(),
        "no other operation is told of the works"
    );
    let seen = || {
        world.ok("works.list", json!({}), Call::default());
        let told = world.told().into_iter();
        told.flat_map(|(_, place)| place.seen).collect::<Vec<_>>()
    };
    let first = seen();
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].actor.as_str(), first[0].session.as_str()), ADA);
    assert!(seen().is_empty(), "at most once a minute");
}

#[test]
fn no_answer_says_where_the_server_keeps_the_works() {
    let world = World::new();
    let data = world.fixture.scratch("data");
    fs::write(data.join("works.db"), "no database\n".repeat(400)).unwrap();
    let refusal = world.refused("works.list", json!({}), Call::default(), "WORKS_DB_CORRUPT");
    assert!(refusal.contains("works.db"), "{refusal}");
    assert!(!refusal.contains(data.to_str().unwrap()), "{refusal}");
}

/// The real server in a process of its own, killed when this is dropped.
struct Served {
    child: Child,
    address: String,
    token: String,
}

impl Drop for Served {
    fn drop(&mut self) {
        // it may have been killed already
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl World {
    /// Starts the server and waits until it has read every repository.
    fn serve(&self) -> Served {
        let scratch = self.fixture.scratch("settings");
        let write = |name: &str, text: &str| {
            let path = scratch.join(name);
            fs::write(&path, text).unwrap();
            path.display().to_string()
        };
        let (user, secret) = (write("user", "canon"), write("secret", "records"));
        let settings = format!(
            "url: http://127.0.0.1:1\ndata: {data}\ncanon: {canon}\nbackup: {{dir: {backups}}}\n\
             owners: [{{name: acme, code: mirror}}]\n\
             mirror: {{url: \"http://127.0.0.1:9\", usernameFile: {user}, tokenFile: {secret}}}\n\
             records: {{url: \"{host}/{{owner}}-{{name}}.git\", usernameFile: {user}, tokenFile: {secret}, repositories: [{REPOSITORY}]}}\n",
            data = self.fixture.scratch("data").display(),
            canon = self.tools.join("canon").display(),
            backups = self.fixture.scratch("backups").display(),
            host = self.host.as_ref().unwrap().url,
        );
        let settings = write("server.yaml", &settings);
        let server = || Command::new(env!("CARGO_BIN_EXE_canon-server"));
        let logs = self.fixture.scratch("log");
        let log = logs.join(fs::read_dir(&logs).unwrap().count().to_string());
        let name = format!("host-{}", log.file_name().unwrap().display());
        let made = server()
            .args(["tokens", "create", "--repositories", "*", "--name", &name])
            .args(["--config", &settings])
            .output()
            .unwrap();
        let made: Value = serde_json::from_slice(&made.stdout).unwrap();
        let token = made["data"]["token"].as_str().unwrap().to_string();
        let child = server()
            .args(["serve", "--listen", "127.0.0.1:0", "--config", &settings])
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let said = |event: &str| -> Option<Value> {
            let text = fs::read_to_string(&log).unwrap();
            text.lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find(|line| line["event"] == event)
        };
        until("the server has read the works", || said("works").is_some());
        assert_eq!(said("works").unwrap()["notRead"], 0);
        let address = said("serve").unwrap()["listen"]
            .as_str()
            .unwrap()
            .to_string();
        Served {
            child,
            address,
            token,
        }
    }

    /// The events of works the git host holds, by their paths.
    fn on_the_host(&self) -> Vec<String> {
        let below = ".canon/ledger/kind=work_event/";
        let args = ["ls-tree", "-r", "--name-only", "refs/heads/main", below];
        git(&self.bare(), &args)
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Served {
    /// One call: the status and the answer, `None` when the server went away.
    fn post(
        &self,
        repository: &str,
        route: &str,
        input: &Value,
        key: &str,
    ) -> Option<(u16, Value)> {
        let mut socket = TcpStream::connect(&self.address).ok()?;
        let body = input.to_string();
        let request = format!(
            "POST /repos/{repository}/v2/{route} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAuthorization: Bearer {}\r\n\
             Canon-Role: implementer\r\nCanon-Actor: {}\r\nCanon-Session: {}\r\nIdempotency-Key: \"{key}\"\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.address,
            self.token,
            ADA.0,
            ADA.1,
            body.len()
        );
        socket.write_all(request.as_bytes()).ok()?;
        let mut answer = String::new();
        socket.read_to_string(&mut answer).ok()?;
        let (head, body) = answer.split_once("\r\n\r\n")?;
        let status = head.split(' ').nth(1)?.parse().ok()?;
        Some((status, serde_json::from_str(body).ok()?))
    }

    /// [`Served::post`], again while the server says that it cannot tell yet.
    fn settled(&self, repository: &str, route: &str, input: &Value, key: &str) -> (u16, Value) {
        let mut last = None;
        until("the server can tell", || {
            last = self.post(repository, route, input, key);
            last.as_ref().is_some_and(|(status, _)| *status < 500)
        });
        last.unwrap()
    }
}

/// What has not happened yet when the server is killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Killed {
    Commit,
    Index,
    Answer,
}

/// An opening of a private work whose server is killed at one point, and what is there after the next start.
fn an_opening_killed(point: Killed) {
    let world = World::with(true, true);
    let input = json!({"items": ["standing#tests"], "title": TITLE, "private": true});
    let server = world.serve();
    let host = world.host.as_ref().unwrap();
    match point {
        Killed::Commit => world.hold("open", true),
        Killed::Index => world.hold("index", true),
        Killed::Answer => {
            let mut next = host.manner.next.lock().unwrap();
            next.push_back(Push::AnswerHeld);
        }
    }
    let answered = std::thread::scope(|scope| {
        let call = scope.spawn(|| server.post(REPOSITORY, "works/open", &input, "k1"));
        match point {
            Killed::Answer => {
                until("the host has it", || !world.on_the_host().is_empty());
            }
            _ => world.until_held(),
        }
        let pid = server.child.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-9", &pid])
                .status()
                .unwrap()
                .success()
        );
        call.join().unwrap()
    });
    drop(server);
    match point {
        Killed::Commit => {
            assert_eq!(answered, None);
            assert_eq!(world.on_the_host(), Vec::<String>::new());
            world.hold("open", false);
        }
        Killed::Index => world.hold("index", false),
        Killed::Answer => {
            assert_eq!(answered, None);
            host.manner.release();
        }
    }

    let server = world.serve();
    let (status, first) = server.settled(REPOSITORY, "works/open", &input, "k1");
    assert_eq!(status, 200, "{point:?}: {first:#}");
    let (_, again) = server.settled(REPOSITORY, "works/open", &input, "k1");
    for member in ["id", "title", "hold"] {
        assert_eq!(first["data"][member], again["data"][member], "{point:?}");
    }
    if let Some((status, answer)) = answered {
        assert_eq!((status, &answer["data"]["id"]), (200, &first["data"]["id"]));
    }
    assert_eq!(world.on_the_host().len(), 1, "{point:?}: one event");
    let id = id_of(&first["data"]);
    assert!(world.on_the_host()[0].contains(&id), "{point:?}");
    // the other repository's openings know of it
    let there = json!({"items": [format!("{REPOSITORY}:standing#tests")]});
    let (_, refusal) = server.settled(OTHER, "works/open", &there, "k2");
    assert_eq!(
        refusal["error"]["code"], "WORK_ANSWER_REQUIRED",
        "{point:?}: {refusal:#}"
    );
    assert!(refusal.to_string().contains(&id), "{point:?}: {refusal:#}");

    let bundle = "acme/widget/repository.bundle";
    let bundle = world.fixture.scratch("backups").join(bundle);
    until("the server made a backup", || bundle.is_file());
    drop(server);
    let list = world.ok("works.list", json!({}), Call::default());
    let works = list["works"].as_array().unwrap();
    assert_eq!(works.len(), 1, "{point:?}: {list:#}");
    assert_eq!(works[0]["title"], TITLE, "{point:?}");
    assert_eq!(works[0]["holder"]["actor"], ADA.0, "{point:?}");
    assert_eq!(world.holding(TITLE), BTreeSet::new(), "{point:?}");
}

#[test]
fn works_open_19_an_opening_killed_before_its_commit_opens_once() {
    an_opening_killed(Killed::Commit);
}

#[test]
fn works_open_19_an_opening_killed_before_the_index_opens_once() {
    an_opening_killed(Killed::Index);
}

#[test]
fn works_open_19_an_opening_the_host_took_before_the_kill_opens_once() {
    an_opening_killed(Killed::Answer);
}

/// The state of the directive `number`, asked in the first repository.
fn directive(world: &World, number: &str, caller: Caller) -> Value {
    let call = Call {
        caller,
        ..Call::default()
    };
    world.ok("directives.get", json!({"id": number}), call)["directive"].clone()
}

fn settle(world: &World, number: &str, key: &str) -> Value {
    let input = json!({"directive": number, "mark": "settled", "into": ["standing#tests"]});
    let call = Call {
        repository: OTHER,
        key: Some(key),
        ..Call::default()
    };
    world.ok("directives.mark", input, call)
}

#[test]
fn directives_server_06_what_another_repository_settled_is_read_before_the_answer() {
    let world = World::new();
    assert_eq!(directive(&world, "41", agent())["state"], "open");
    let line = settle(&world, "41", "k1");
    let tip = world.tip();
    assert_eq!(settle(&world, "41", "k1")["id"], line["id"]);
    assert_eq!(world.tip(), tip, "a repeat records nothing");
    let settled = directive(&world, "41", agent());
    assert_eq!(settled["state"], "settled", "{settled:#}");
    assert_eq!(settled["into"][0]["repository"], OTHER);
    // a token for the first repository alone hears that another one names it, and not which
    let closed = directive(&world, "41", widget_alone());
    assert_eq!(
        (&closed["state"], &closed["closedRepositories"]),
        (&json!("unknown"), &json!(1))
    );
    assert!(!closed.to_string().contains(OTHER), "{closed:#}");

    let id = world.open(&format!("{OTHER}:standing#tests"), "k2");
    assert_eq!(directive(&world, "41", agent())["state"], "in_work");
    let result = json!({"work": id, "delivered": ["code=decision:issue-7"], "whatChanged": ["Implemented issue fix"]});
    let call = Call {
        key: Some("k3"),
        ..Call::default()
    };
    world.ok("works.close", result, call);
    let done = directive(&world, "41", agent());
    assert_eq!(done["state"], "done", "{done:#}");
}

#[test]
fn directives_server_07_only_a_repository_with_a_settled_line_is_read_again_after_a_record_of_another_kind()
 {
    let world = World::new();
    let subject = |id: &str| {
        let input = json!({"id": id, "domain": "dev", "title": "A subject"});
        let call = Call {
            repository: OTHER,
            key: Some(id),
            ..Call::default()
        };
        world.ok("subjects.create", input, call);
        directive(&world, "41", agent());
        world.read_again()
    };
    directive(&world, "41", agent());
    world.told();
    assert!(!subject("one"), "no line about a directive is there");
    let answered = json!({"directive": "41", "mark": "answered", "decision": "#12"});
    let call = Call {
        repository: OTHER,
        key: Some("k1"),
        ..Call::default()
    };
    world.ok("directives.mark", answered, call);
    directive(&world, "41", agent());
    world.told();
    assert!(!subject("two"), "no line settles one into an item");
    settle(&world, "42", "k2");
    directive(&world, "41", agent());
    world.told();
    assert!(
        subject("three"),
        "the state of the item can rest on the record"
    );
}

/// An opening by Bo in the other repository on an item of the first.
fn opened_across(world: &World) -> String {
    let input = json!({"items": [format!("{REPOSITORY}:standing#tests")]});
    let call = Call {
        repository: OTHER,
        who: BO,
        key: Some("across"),
        ..Call::default()
    };
    id_of(&world.ok("works.open", input, call))
}

fn from_other() -> Call<'static> {
    Call {
        repository: OTHER,
        who: BO,
        ..Call::default()
    }
}

#[test]
fn works_milestone_16_a_get_and_a_list_answer_while_another_repository_is_read() {
    let world = World::new();
    push_code(
        &world,
        &[(
            "spec/roadmap.json",
            roadmap_of(&[("first", "standing#tests")]),
        )],
    );
    let host = world.fixture.host().display().to_string();
    let fetched = "+refs/heads/*:refs/remotes/origin/*";
    git(&world.folder(REPOSITORY), &["fetch", "-q", &host, fetched]);

    // Cold start (before any index of OTHER succeeded): while the first index of OTHER is held,
    // AsHeld callers (`milestones.list`) honestly report `the server is reading it`.
    world.hold("index", true);
    let cold_first = world.ok("milestones.list", json!({}), Call::default());
    assert_eq!(
        cold_first["milestones"][0]["state"], "unknown",
        "cold milestones.list before first index must report unknown: {cold_first:#}"
    );
    world.until_held();
    let cold_reading = world.ok("milestones.list", json!({}), Call::default());
    assert_eq!(
        cold_reading["milestones"][0]["state"], "unknown",
        "{cold_reading:#}"
    );
    assert_eq!(
        cold_reading["milestones"][0]["notRead"],
        json!([{"name": OTHER, "reason": "the server is reading it"}]),
        "cold milestones.list during first index must report `the server is reading it`: {cold_reading:#}"
    );
    world.hold("index", false);
    world.operations.works().unwrap().catch_up();

    let settled = world.ok("milestones.list", json!({}), Call::default());
    assert_ne!(settled["milestones"][0]["state"], "unknown", "{settled:#}");
    assert!(settled["milestones"][0]["notRead"].is_null(), "{settled:#}");

    // Warm refresh of OTHER (after at least one index succeeded): while a write in OTHER triggers
    // a background re-index, `milestones.list` on REPOSITORY keeps serving the last committed
    // SQLite snapshot instead of flipping milestones to `state: "unknown"`.
    let work = opened_across(&world);
    world.operations.works().unwrap().catch_up();
    world.hold("index", true);
    world.ok(
        "works.open",
        json!({"items": ["standing#issues"]}),
        Call {
            repository: OTHER,
            who: BO,
            key: Some("warm-other"),
            ..Call::default()
        },
    );
    world.until_held();
    let warm_milestones = world.ok("milestones.list", json!({}), Call::default());
    assert_ne!(
        warm_milestones["milestones"][0]["state"], "unknown",
        "warm background re-index must not flip milestones to unknown: {warm_milestones:#}"
    );
    assert!(
        warm_milestones["milestones"][0]["notRead"].is_null(),
        "warm background re-index must not report notRead: {warm_milestones:#}"
    );
    world.hold("index", false);
    world.operations.works().unwrap().catch_up();

    // Warm refresh of REPOSITORY: `works.get` and `works.list` from OTHER also keep serving the
    // last committed SQLite snapshot while REPOSITORY re-indexes in the background.
    world.hold("index", true);
    world.open("standing#issues", "k2");
    world.until_held();
    let shown = world.ok("works.get", json!({"id": work}), from_other());
    assert!(
        shown["milestonesUnknown"].is_null(),
        "warm background re-index must keep serving the last indexed snapshot: {shown:#}"
    );
    let list = world.ok("works.list", json!({}), from_other());
    assert!(
        list["works"][0]["milestonesUnknown"].is_null(),
        "warm background re-index must keep serving the last indexed snapshot in list: {list:#}"
    );
    world.hold("index", false);
    world.operations.works().unwrap().catch_up();
}

#[test]
fn works_milestone_17_a_fetched_roadmap_is_seen_without_a_write() {
    let world = World::new();
    let work = opened_across(&world);
    let works = world.operations.works().unwrap();
    works.catch_up();
    let shown = world.ok("works.get", json!({"id": work}), from_other());
    assert_eq!(shown["milestones"], Value::Null, "{shown:#}");

    // the roadmap comes with a push of code, which the server fetches on its own
    push_code(
        &world,
        &[(
            "spec/roadmap.json",
            roadmap_of(&[("first", "standing#tests")]),
        )],
    );
    let host = world.fixture.host().display().to_string();
    let fetched = "+refs/heads/*:refs/remotes/origin/*";
    git(&world.folder(REPOSITORY), &["fetch", "-q", &host, fetched]);

    works.catch_up();
    until("the repository roadmap is read", || {
        let shown = world.ok("works.get", json!({"id": work}), from_other());
        shown["milestonesUnknown"].is_null()
    });
    let shown = world.ok("works.get", json!({"id": work}), from_other());
    assert_eq!(
        shown["milestones"],
        json!([{"repository": REPOSITORY, "id": "first", "title": "first"}]),
        "{shown:#}"
    );
}

#[test]
fn a_read_is_told_the_state_it_reads_which_a_write_and_a_fetch_change_and_a_writer_is_told_none() {
    let world = World::new();
    let first = world.open("standing#branches", "k1");
    let told_of = |command: &str| {
        let told = world.told();
        let (_, place) = told.iter().find(|(run, _)| run == command).unwrap();
        place.state.clone()
    };
    assert_eq!(told_of("works open"), None);
    // the state the list was told, and the works it names
    let list = || {
        world.told();
        let listed = world.ok("works.list", json!({}), Call::default());
        let works = listed["works"].as_array().unwrap().iter();
        let ids: BTreeSet<String> = works.map(id_of).collect();
        (told_of("works list").expect("a state"), ids)
    };
    let before = list();
    assert_eq!(before.1, BTreeSet::from([first.clone()]));
    assert_eq!(list(), before);

    let second = world.open("standing#issues", "k2");
    let written = list();
    assert_ne!(written.0, before.0);
    assert_eq!(written.1, BTreeSet::from([first, second]));

    push_code(&world, &[("notes.md", "more\n".to_string())]);
    world.code.refresh(&named(REPOSITORY)).unwrap();
    let fetched = list();
    assert_ne!(fetched.0, written.0);
    assert_eq!(fetched.1, written.1);
}

/// Commits `files` to the code of the first repository and pushes the commit to its code host.
fn push_code(world: &World, files: &[(&str, String)]) {
    let checkout = world.fixture.work();
    for (path, text) in files {
        let path = checkout.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    for (path, _) in files {
        git(&checkout, &["add", path]);
    }
    git(&checkout, &["commit", "-q", "-m", "more code"]);
    let host = world.fixture.host().display().to_string();
    git(&checkout, &["push", "-q", &host, "main"]);
}

/// A roadmap of one milestone for each `(id, item)`.
fn roadmap_of(milestones: &[(&str, &str)]) -> String {
    let milestones: Vec<Value> = milestones
        .iter()
        .enumerate()
        .map(|(n, (id, item))| {
            json!({"id": id, "title": id, "order": n + 1, "links": {"items": [item]}})
        })
        .collect();
    json!({"schemaVersion": 2, "milestones": milestones}).to_string()
}

/// Whether a list asked in the other repository names `work` under the milestone `id` of the first one.
fn is_listed_under(world: &World, work: &str, id: &str) -> bool {
    let input = json!({"milestone": [format!("{REPOSITORY}:{id}")]});
    let answer = world.asked("works.list", input, from_other()).unwrap();
    let works = answer["data"]["works"].as_array();
    works.is_some_and(|works| works.iter().any(|listed| listed["id"] == work))
}

/// Waits until a `works get` from the other repository has read everything.
fn until_judged(world: &World, work: &str) -> Value {
    let mut shown = Value::Null;
    until("every repository is read", || {
        shown = world.ok("works.get", json!({"id": work}), from_other());
        shown["milestonesUnknown"].is_null()
    });
    shown
}

#[test]
fn works_milestone_18_a_list_judges_by_the_roadmap_the_server_fetched() {
    let world = World::new();
    let work = opened_across(&world);
    until_judged(&world, &work);

    // the periodic fetch
    let first = roadmap_of(&[("first", "standing#tests")]);
    push_code(&world, &[("spec/roadmap.json", first)]);
    world.code.refresh(&named(REPOSITORY)).unwrap();
    until("the milestone of the fetched roadmap is listed", || {
        is_listed_under(&world, &work, "first")
    });

    // what a webhook and a named commit fetch: looking for a commit nobody has brings every branch
    let both = roadmap_of(&[("first", "standing#tests"), ("second", "standing#tests")]);
    push_code(&world, &[("spec/roadmap.json", both)]);
    let nobody = "0123456789".repeat(4);
    let found = world.code.ensure(&named(REPOSITORY), &nobody).unwrap();
    assert!(matches!(found, Found::NotThere), "{found:?}");
    until("the new milestone is listed", || {
        is_listed_under(&world, &work, "second")
    });
}

#[test]
fn works_milestone_19_a_repository_that_cannot_be_read_is_not_judged_by_what_was_read_before() {
    let world = World::new();
    let work = opened_across(&world);
    let first = roadmap_of(&[("first", "standing#tests")]);
    push_code(&world, &[("spec/roadmap.json", first)]);
    world.code.refresh(&named(REPOSITORY)).unwrap();
    let works = world.operations.works().unwrap();
    works.catch_up();
    assert_eq!(until_judged(&world, &work)["milestones"][0]["id"], "first");

    // its default branch is not there: nobody can say at which commit it is
    let head = "refs/remotes/origin/HEAD";
    git(
        &world.folder(REPOSITORY),
        &["symbolic-ref", "--delete", head],
    );
    works.catch_up();
    let shown = world.ok("works.get", json!({"id": work}), from_other());
    assert_eq!(shown["milestones"], Value::Null, "{shown:#}");
    assert_eq!(
        shown["milestonesUnknown"]["notRead"],
        json!([{"name": REPOSITORY, "reason": "its code was not fetched yet"}]),
        "{shown:#}"
    );
}

#[test]
fn works_milestone_21_a_superseded_scenario_is_seen_by_a_list_of_another_repository() {
    // a screen that lists the first scenario, and a milestone that counts the screen
    let world = World::over(
        Fixture::with(|work, reviewed| {
            fixture::records(work, reviewed);
            let settings = fs::read_to_string(work.join("canon.yaml")).unwrap();
            let source = "items:\n  sources:\n    - {id: screens, json: screens.json, list: /items, item: id, title: title, scenarios: scenarios}\n";
            fs::write(work.join("canon.yaml"), format!("{settings}{source}")).unwrap();
            let screen =
                json!({"id": "sign-in", "title": "Sign in", "scenarios": ["auth.sign-in.01"]});
            fs::write(
                work.join("screens.json"),
                json!({"items": [screen]}).to_string(),
            )
            .unwrap();
            fs::create_dir_all(work.join("spec")).unwrap();
            let roadmap = roadmap_of(&[("first", "screens#sign-in")]);
            fs::write(work.join("spec/roadmap.json"), roadmap).unwrap();
        }),
        false,
        true,
    );
    let second = format!("{REPOSITORY}:scenario#root/auth.sign-in.02");
    let call = Call {
        key: Some("second"),
        ..from_other()
    };
    let work = id_of(&world.ok("works.open", json!({"items": [second]}), call));
    world.operations.works().unwrap().catch_up();
    let shown = until_judged(&world, &work);
    assert_eq!(shown["milestones"], Value::Null, "{shown:#}");

    // the second stands in the place of the one the screen lists; no line about an item was ever written
    let decision = json!({"id": "auth.sign-in.01", "by": ["auth.sign-in.02"], "reason": "one case", "approver": "sam", "relayedVia": "chat", "relayRef": "chat:2", "ref": ["chat:2"], "actor": "plan"});
    world.ok("scenarios.supersede", decision, Call::default());
    until("the work is of the milestone", || {
        is_listed_under(&world, &work, "first")
    });
}

#[test]
fn works_open_31_a_token_that_only_reads_records_no_search() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    let input = json!({"id": id, "closest": ["code=README.md"]});
    let only_reads = Call {
        caller: reader(),
        ..Call::default()
    };
    let refused = world.asked("works.searched", input.clone(), only_reads);
    assert_eq!(refused.unwrap_err().code(), "OWNER_DENIED");
    let shown = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(
        shown["searchNotGiven"].as_array().map(Vec::len),
        Some(1),
        "{shown:#}"
    );
    world.ok("works.searched", input, Call::default());
    let shown = world.ok("works.get", json!({"id": id}), Call::default());
    assert_eq!(shown["searchNotGiven"], Value::Null, "{shown:#}");
}

const FORMS: [Output; 2] = [Output::Json, Output::Text];

impl World {
    /// Another server on the same data, which has just started and keeps no answer yet. Its runs are not written down.
    fn anew(&self) -> Operations {
        self.over_store(&self.store)
    }

    /// A server in another process: the one under test hears nothing of what it writes.
    fn elsewhere(&self) -> Operations {
        let store = Store::open(&self.fixture.scratch("data")).unwrap();
        self.over_store(&Arc::new(store))
    }

    fn over_store(&self, store: &Arc<Store>) -> Operations {
        let operations = Operations::new(
            Arc::<Store>::clone(store),
            Arc::<Code>::clone(&self.code),
            canon_binary(),
            canon_server::VERSION,
        )
        .with_works(
            &self.fixture.scratch("data"),
            Some(&self.fixture.scratch("backups")),
        );
        // a fetch is still said to the server under test
        self.code.on_fetch(self.operations.works().unwrap());
        operations
    }

    /// Brings the works `lines` in from another tool, into a third repository.
    fn bring_in(&self, lines: &[Value]) {
        let (canon, moved) = (canon_binary(), named(MOVED));
        moving::create(&self.store, &self.code, &canon, &moved, true).unwrap();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let file = self.fixture.scratch("sent").join("works.ndjson");
        fs::write(&file, text).unwrap();
        let brought =
            moving::import_works(&self.store, &self.code, &canon, &moved, &file, false).unwrap();
        assert!(matches!(brought, Brought::In(_)), "{brought:?}");
        moving::open(&self.store, &canon, &moved).unwrap();
    }

    /// Reads every repository and tells canon of every call, so that nothing but the next call starts a run.
    fn settle(&self) {
        self.operations.works().unwrap().catch_up();
        self.ok("works.list", json!({}), by(DEE));
        self.told();
    }

    /// What `operations` answers to `works get`: what is printed, byte for byte, and the revision and the commit the HTTP answer
    /// shows beside it. The whole of that answer is made of these.
    fn printed(&self, operations: &Operations, id: &str, call: Call<'_>, output: Output) -> Answer {
        let answer = self.asked_of(operations, "works.get", json!({"id": id}), call, output);
        let answer = answer.unwrap();
        assert_eq!(answer.run.exit, 0, "{answer:?}");
        answer
    }

    fn get(&self, id: &str, call: Call<'_>, output: Output) -> Answer {
        self.printed(&self.operations, id, call, output)
    }

    /// How many runs of canon there were since the last look.
    fn runs(&self) -> usize {
        self.told().len()
    }
}

fn by<'a>(who: (&'a str, &'a str)) -> Call<'a> {
    Call {
        who,
        ..Call::default()
    }
}

/// A work that another tool knew, held by `who` whose last call was `ago` seconds ago.
fn held_elsewhere(id: &str, who: (&str, &str), ago: i64) -> Value {
    let seen = chrono::Utc::now() - chrono::TimeDelta::seconds(ago);
    json!({
        "id": id, "title": format!("The work {id}"), "openedAt": "2026-11-01T10:00:00Z", "forRepositories": [REPOSITORY],
        "holder": {"actor": who.0, "session": who.1, "number": 3, "seenAt": seen.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)},
    })
}

#[test]
fn server_reads_01_a_read_that_nothing_changed_starts_no_canon_and_gives_the_same_bytes() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    world.settle();
    for output in FORMS {
        let first = world.get(&id, by(DEE), output);
        assert_eq!(world.runs(), 1, "{output:?}");
        assert_eq!(world.get(&id, by(DEE), output), first);
        // who has nothing to be told gets the answer another one asked for
        assert_eq!(world.get(&id, by(CY), output), first);
        assert_eq!(world.runs(), 0, "{output:?}");
        let new = world.anew();
        assert_eq!(world.printed(&new, &id, by(DEE), output), first);
    }
    // another question about the same work
    let events = || json!({"id": id, "events": true});
    let shown = world.ok("works.get", events(), by(DEE));
    assert_eq!(world.runs(), 1);
    assert_eq!(world.ok("works.get", events(), by(DEE)), shown);
    assert_eq!(world.runs(), 0);
    // what was written about something else leaves it
    world.open("standing#issues", "k2");
    let noted = finding(2, 1, &world.fixture.reviewed);
    let call = Call {
        key: Some("k3"),
        ..Call::default()
    };
    world.ok("findings.create", noted, call);
    world.settle();
    let kept = world.get(&id, by(DEE), Output::Json);
    assert_eq!(world.runs(), 0);
    let new = world.printed(&world.anew(), &id, by(DEE), Output::Json);
    assert_eq!(kept, new, "the revision is the present one");
}

/// Every operation of canon's list that writes about works.
fn writes_about_works() -> BTreeSet<String> {
    let spec = include_str!("../../../docs/cli/canon.cli.json");
    let spec: Value = serde_json::from_str(spec).unwrap();
    let answers = spec["answers"].as_array().unwrap();
    let tree = answers
        .iter()
        .find(|answer| answer["data"]["kind"] == "tree");
    tree.unwrap()["data"]["operations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|operation| operation["effect"] == "write")
        .map(|operation| operation["operation"].as_str().unwrap().to_string())
        .filter(|name| name.starts_with("works."))
        .collect()
}

/// Works of three repositories, read after each write about one of them.
struct Watched<'w> {
    world: &'w World,
    works: Vec<(&'w str, String)>,
    written: BTreeSet<String>,
    /// What was shown of each work the last time, but for the last call of its holder, and its `version` in the list.
    shown: BTreeMap<String, (Value, Value)>,
}

impl Watched<'_> {
    /// Calls `operation`, and compares what the server says of each work with what a new one says.
    fn after(&mut self, operation: &str, input: Value, call: Call<'_>) -> Value {
        let done = self.world.ok(operation, input, call);
        self.written.insert(operation.to_string());
        self.compare(operation);
        done
    }

    fn compare(&mut self, what: &str) {
        let world = self.world;
        // the new server knows of the last calls what the database does
        world.settle();
        let new = world.anew();
        new.works().unwrap().catch_up();
        let of = |repository| Call {
            repository,
            ..by(DEE)
        };
        let mut said = Vec::with_capacity(self.works.len());
        for (repository, id) in &self.works {
            let answer = world.get(id, of(repository), Output::Json);
            let should = world.printed(&new, id, of(repository), Output::Json);
            assert_eq!(answer, should, "{id} of {repository} after {what}");
            said.push(answer.run.stdout);
        }
        world.told();
        for (repository, id) in &self.works {
            world.get(id, of(repository), Output::Json);
            let runs: Vec<String> = world.told().into_iter().map(|(run, _)| run).collect();
            assert!(
                runs.is_empty(),
                "{runs:?} for {id} of {repository} after {what}"
            );
        }

        // the `version` of a work is another one when something else is shown of it, and else the same
        let rows: BTreeMap<String, Value> = [REPOSITORY, OTHER, MOVED]
            .into_iter()
            .flat_map(|repository| {
                let list = world.ok("works.list", json!({}), of(repository));
                let rows = list["works"].as_array().unwrap().clone();
                rows.into_iter().map(|row| (id_of(&row), row))
            })
            .collect();
        for ((repository, id), said) in self.works.iter().zip(said) {
            let mut shown: Value = serde_json::from_str(&said).unwrap();
            let mut shown = shown["data"].take();
            if let Some(holder) = shown["holder"].as_object_mut() {
                holder.remove("seen");
            }
            assert_eq!(
                rows[id]["draftAt"], shown["draft"]["at"],
                "{id} after {what}"
            );
            let version = rows[id]["version"].clone();
            assert!(version.is_string(), "{id} of {repository}");
            if let Some((before, had)) = self.shown.get(id) {
                let (is_shown, is_said) = (*before != shown, *had != version);
                assert_eq!(
                    is_said, is_shown,
                    "{id} of {repository} after {what}: {before:#} {shown:#}"
                );
            }
            self.shown.insert(id.clone(), (shown, version));
        }
    }
}

#[test]
fn server_reads_02_after_every_write_the_next_read_is_what_a_new_server_says() {
    let world = World::new();
    world.bring_in(&[held_elsewhere("w1", BO, 60)]);
    let id = world.open("standing#tests", "k1");
    let from_other = Call {
        repository: OTHER,
        key: Some("k2"),
        ..Call::default()
    };
    // about an item of the first repository, whose works are then said with it
    let input = json!({"items": [format!("{REPOSITORY}:standing#issues")]});
    let elsewhere = id_of(&world.ok("works.open", input, from_other));
    let mut watched = Watched {
        world: &world,
        works: vec![
            (REPOSITORY, id.clone()),
            (OTHER, elsewhere),
            (MOVED, "w1".to_string()),
        ],
        written: BTreeSet::new(),
        shown: BTreeMap::new(),
    };
    watched.compare("the beginning");
    let keyed = |who, key| Call {
        key: Some(key),
        ..by(who)
    };
    let with = |file, call| Call {
        file: Some(file),
        ..call
    };

    let separately = json!({"items": ["standing#tests"], "answer": [format!("separately:{id}")], "reason": "another part"});
    let second = id_of(&watched.after("works.open", separately, keyed(BO, "a1")));
    watched.works.push((REPOSITORY, second.clone()));
    let about = json!({"id": "w1", "items": [format!("{REPOSITORY}:standing#issues")], "answer": [format!("separately:{}", watched.works[1].1)], "reason": "the older one"});
    let call = Call {
        repository: MOVED,
        ..keyed(BO, "a2")
    };
    watched.after("works.describe", about, call);
    let search = json!({"id": second, "closest": ["code=src/lib.rs"]});
    watched.after("works.searched", search, keyed(BO, "a3"));
    let look = json!({"id": second, "verdict": "separate", "note": "I read both"});
    watched.after("works.look", look, keyed(CY, "a4"));
    let draft = json!({"id": id, "file": "draft.md"});
    watched.after("works.save", draft, with("as far as ada came", by(ADA)));
    let ask = json!({"id": id, "whom": "dana", "note": "Which tests are slow?"});
    watched.after("works.ask", ask, keyed(ADA, "a5"));
    let wait = json!({"id": id, "on": "the release", "until": "2099-01-31T00:00:00Z"});
    watched.after("works.wait", wait, keyed(ADA, "a6"));
    let block = json!({"id": id, "on": second});
    watched.after("works.block", block, keyed(ADA, "a7"));
    let shown = world.ok("works.get", json!({"id": id}), by(DEE));
    let question = shown["waits"][0]["event"].clone();
    assert!(question.is_string(), "{shown:#}");
    let settle = json!({"id": id, "event": question, "note": "the first"});
    watched.after("works.settle", settle, keyed(ADA, "a8"));
    watched.after("works.release", json!({"work": id}), by(ADA));
    watched.after("works.claim", json!({"id": id}), by(BO));
    let take = json!({"id": id, "reason": "bo went home"});
    watched.after("works.take-over", take, keyed(ADA, "a9"));
    let hand = json!({"id": id, "receiver": BO.0, "file": "brief.md"});
    watched.after("works.hand", hand, with("go on", keyed(ADA, "b1")));
    watched.after("works.claim", json!({"id": id}), by(BO));
    let align = json!({"id": id, "offRoadmap": "maintenance"});
    watched.after("works.align", align, keyed(BO, "b1a"));
    let result = json!({"work": id, "delivered": ["code=decision:issue-7"], "whatChanged": ["Implemented issue fix"]});
    watched.after("works.close", result, keyed(BO, "b2"));
    let verify = json!({"id": id, "verdict": "confirmed", "note": "Verified fix"});
    watched.after("works.verify", verify, keyed(ADA, "b2a"));
    let release = json!({"releaseRepo": "acme/shop", "releaseVersion": "1.0.0"});
    watched.after("works.settle-released", release, keyed(ADA, "b2b"));
    let withdraw = json!({"id": second, "reason": "the first did it"});
    watched.after("works.withdraw", withdraw, keyed(BO, "b3"));
    assert_eq!(watched.written, writes_about_works());

    // and a line about the item two of them are about
    let changed =
        json!({"item": "standing#issues", "mark": "changed", "decision": "decision:issue-8"});
    world.ok("items.mark", changed, keyed(CY, "b4"));
    watched.compare("items.mark");
}

#[test]
fn server_reads_03_a_kept_answer_about_a_private_work_goes_to_nobody_who_may_not_read_it() {
    let world = World::new();
    let private = |item: &str, key| {
        let input = json!({"items": [item], "title": TITLE, "private": true});
        let call = Call {
            key: Some(key),
            ..Call::default()
        };
        id_of(&world.ok("works.open", input, call))
    };
    let first = private("standing#tests", "k1");
    let second = private("standing#issues", "k2");
    assert_eq!(save(&world, &first, "a hidden draft")["ok"], true);
    let row = |caller: Caller| {
        let call = Call { caller, ..by(DEE) };
        let list = world.ok("works.list", json!({}), call);
        let mut rows = list["works"].as_array().unwrap().iter();
        rows.find(|row| row["id"] == *first).unwrap().clone()
    };
    assert!(row(agent())["draftAt"].is_string());
    assert!(row(reader()).get("draftAt").is_none());
    world.settle();
    let may_read = |id: &str, output| world.get(id, by(DEE), output).run.stdout;
    let only_reads = |id: &str, output| {
        let call = Call {
            caller: reader(),
            ..by(DEE)
        };
        world.get(id, call, output).run.stdout
    };
    let hides = |said: &str, item: &str| {
        for hidden in [TITLE, item, ADA.0] {
            assert!(!said.contains(hidden), "{said}");
        }
    };
    for output in FORMS {
        // the one who may read it comes first, and then last
        let shown = may_read(&first, output);
        assert!(shown.contains(TITLE), "{shown}");
        hides(&only_reads(&first, output), "standing#tests");
        hides(&only_reads(&second, output), "standing#issues");
        assert!(may_read(&second, output).contains(TITLE));
        world.told();
        assert_eq!(may_read(&first, output), shown);
        hides(&only_reads(&first, output), "standing#tests");
        assert_eq!(world.runs(), 0);
    }
}

#[test]
fn server_reads_04_the_last_call_of_a_holder_and_his_silence_are_those_of_this_second() {
    const DAY: i64 = 24 * 60 * 60;
    let world = World::new();
    // canon calls a session silent that did not call for a day
    let lines = [
        held_elsewhere("w1", BO, DAY - 40),
        held_elsewhere("w2", CY, 60 * 60),
    ];
    world.bring_in(&lines);
    world.settle();
    let moved = |who| Call {
        repository: MOVED,
        ..by(who)
    };
    let new = |id: &str, output| {
        let fresh = world.anew();
        fresh.works().unwrap().catch_up();
        world.printed(&fresh, id, moved(DEE), output)
    };
    let kept = |id: &str, output| world.get(id, moved(DEE), output);
    let is_silent = |said: &str| said.contains(r#""silent":true"#);

    let first = FORMS.map(|output| kept("w1", output));
    assert!(!is_silent(&first[0].run.stdout), "{first:?}");
    // each answer lies between two of a new server, so where those agree it is theirs
    let mut compared = [0, 0];
    let mut silent_form = [false; 2];
    until("the holder is silent", || {
        for (i, output) in FORMS.into_iter().enumerate() {
            let before_silent = is_silent(&new("w1", Output::Json).run.stdout);
            let before = new("w1", output);
            let said = kept("w1", output);
            if new("w1", output) == before {
                assert_eq!(said, before);
                compared[usize::from(before_silent)] += 1;
                if before_silent {
                    silent_form[i] = true;
                }
            }
        }
        silent_form.into_iter().all(|seen| seen)
    });
    assert!(compared[0] > 0, "{compared:?}");
    // one before he fell silent and one since, in each form
    assert_eq!(world.runs(), 4);

    let first = FORMS.map(|output| kept("w2", output));
    world.told();
    world.ok("status", json!({}), by(CY));
    let since = FORMS.map(|output| kept("w2", output));
    assert_eq!(world.runs(), 0);
    assert_ne!(since[0], first[0], "the new time is filled in");
    let holder = |said: &str| -> Value {
        let mut answer: Value = serde_json::from_str(said).unwrap();
        answer["data"]["holder"].take()
    };
    let (before, after) = (holder(&first[0].run.stdout), holder(&since[0].run.stdout));
    assert!(
        before["seen"].as_str() < after["seen"].as_str(),
        "{after:#}"
    );
    // canon hears of his call with the next run
    world.settle();
    for (output, since) in FORMS.into_iter().zip(since) {
        assert_eq!(new("w2", output), since);
    }

    // the silent one calls again
    world.ok("status", json!({}), by(BO));
    let said = kept("w1", Output::Json);
    assert!(!is_silent(&said.run.stdout), "{said:?}");
    world.settle();
    assert_eq!(new("w1", Output::Json), said);
}

#[test]
fn server_reads_05_a_session_is_told_what_waits_for_it_although_the_answer_is_kept() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    let taken = json!({"id": id, "reason": "ada went home"});
    let bo = Call {
        key: Some("k2"),
        ..by(BO)
    };
    world.ok("works.take-over", taken, bo);
    world.settle();
    let said = |who| world.get(&id, by(who), Output::Json).run.stdout;
    let of_dee = said(DEE);
    let told = |answer: &str, code: &str| {
        let answer: Value = serde_json::from_str(answer).unwrap();
        answer["meta"]["warnings"].to_string().contains(code)
    };
    assert!(!told(&of_dee, "WORK_TAKEN_OVER"), "{of_dee}");
    let of_ada = said(ADA);
    assert!(told(&of_ada, "WORK_TAKEN_OVER"), "{of_ada}");
    assert_eq!(said(ADA), of_dee, "it is said once");
    assert_eq!(said(DEE), of_dee);

    // an item of a work he holds means something else now
    said(BO);
    let changed =
        json!({"item": "standing#tests", "mark": "changed", "decision": "decision:issue-8"});
    let call = Call {
        key: Some("k3"),
        ..by(CY)
    };
    world.ok("items.mark", changed, call);
    let of_dee = said(DEE);
    assert!(!told(&of_dee, "WORK_ITEM_CHANGED"), "{of_dee}");
    let of_bo = said(BO);
    assert!(told(&of_bo, "WORK_ITEM_CHANGED"), "{of_bo}");
    // his own call may show in it
    let again = said(BO);
    assert_eq!(said(DEE), again, "it is said once");
}

#[test]
fn server_reads_06_a_branch_that_was_merged_ends_a_kept_answer() {
    // a server takes no branch: the work was opened in a checkout, before the repository moved
    let mut id = String::new();
    let fixture = Fixture::with(|work, reviewed| {
        fixture::records(work, reviewed);
        let input = json!({"items": ["standing#tests"], "branch": ["faster"]});
        let (code, opened) = fixture::canon(work, &[], "works.open", "implementer", ADA.0, &input);
        assert_eq!(code, 0, "{opened:#}");
        id = id_of(&opened["data"]);
    });
    let world = World::over(fixture, false, true);
    let fixture = &world.fixture;
    let tip = fixture.push_code(&fixture.main, "pub fn faster() {}\n", "refs/heads/faster");
    world.code.refresh(&named(REPOSITORY)).unwrap();
    world.settle();
    let shown = || world.get(&id, by(DEE), Output::Json).run.stdout;
    let before = shown();
    shown();
    assert_eq!(world.runs(), 1);

    let (work, host) = (fixture.work(), fixture.host().display().to_string());
    let merge = ["merge", "-q", "--no-ff", "-m", "faster", &tip];
    git(&work, &merge);
    git(&work, &["push", "-q", &host, "main"]);
    let merge = git(&work, &["rev-parse", "HEAD"]);
    world.code.refresh(&named(REPOSITORY)).unwrap();
    let after = shown();
    assert!(
        !before.contains(&merge) && after.contains(&merge),
        "{after}"
    );
    assert_eq!(shown(), after);
    world.settle();
    let new = world.anew();
    let new = world.printed(&new, &id, by(DEE), Output::Json);
    assert_eq!(new.run.stdout, after);
}

#[test]
fn server_reads_08_records_no_run_of_the_server_wrote_end_every_kept_answer() {
    let world = World::new();
    let taken = world.open("standing#tests", "k1");
    let other = world.open("standing#issues", "k2");
    world.settle();
    let said = |id: &str, who| world.get(id, by(who), Output::Json).run.stdout;
    // the server has seen both works, and Ada has been told all there is
    said(&taken, ADA);
    let before = said(&other, ADA);
    world.told();
    assert_eq!(said(&other, ADA), before);
    assert_eq!(world.runs(), 0);

    let Value::Object(input) = json!({"id": taken, "reason": "ada went home"}) else {
        unreachable!()
    };
    let answer = world.elsewhere().call(Invocation {
        repository: &named(REPOSITORY),
        operation: "works.take-over",
        input,
        commit: None,
        caller: &agent(),
        acting: Acting::Agent {
            actor: Some(BO.0),
            session: Some(BO.1),
            session_origin: None,
            role: Some("reviewer"),
        },
        key: Some("k3"),
        files: Vec::new(),
        output: Output::Json,
    });
    let run = answer.unwrap().run;
    assert_eq!(run.exit, 0, "{run:?}");
    let after = said(&other, ADA);
    assert!(after.contains("WORK_TAKEN_OVER"), "{after}");
    let kept = world.get(&taken, by(DEE), Output::Json);
    let new = world.printed(&world.anew(), &taken, by(DEE), Output::Json);
    assert_eq!(kept, new);
}

#[test]
fn server_reads_08_who_came_to_hold_a_work_in_another_process_is_told_too() {
    let world = World::new();
    let other = world.open("standing#tests", "k1");
    world.settle();
    let elsewhere = world.elsewhere();
    let there = |operation: &str, input: Value, who, key| {
        let call = Call {
            key: Some(key),
            ..by(who)
        };
        let answer = world.asked_of(&elsewhere, operation, input, call, Output::Json);
        let answer: Value = serde_json::from_str(&answer.unwrap().run.stdout).unwrap();
        assert_eq!(answer["ok"], true, "{operation}: {answer:#}");
        answer["data"].clone()
    };
    let opened = there(
        "works.open",
        json!({"items": ["standing#issues"]}),
        DEE,
        "k2",
    );
    let take = json!({"id": id_of(&opened), "reason": "dee went home"});
    there("works.take-over", take, BO, "k3");
    let said = |who| world.get(&other, by(who), Output::Json).run.stdout;
    said(BO);
    let of_dee = said(DEE);
    assert!(of_dee.contains("WORK_TAKEN_OVER"), "{of_dee}");
}

#[test]
fn server_reads_10_a_dry_run_and_a_refused_write_leave_the_kept_answers() {
    let world = World::new();
    let held = world.open("standing#tests", "k1");
    world.settle();
    let first = world.get(&held, by(DEE), Output::Json);
    let is_kept = |after: &str| {
        world.told();
        let again = world.get(&held, by(DEE), Output::Json);
        assert_eq!((again, world.runs()), (first.clone(), 0), "{after}");
    };
    is_kept("the first read");
    let dry =
        json!({"directive": "41", "mark": "nothing", "reason": "it is there", "dryRun": true});
    world.ok("directives.mark", dry, by(DEE));
    is_kept("a dry run");
    world.refused(
        "works.claim",
        json!({"id": held}),
        by(DEE),
        "WORK_HOLD_CONFLICT",
    );
    is_kept("a refusal");
}

#[test]
fn server_reads_11_an_approval_of_the_policy_ends_the_kept_answers() {
    let world = World::new();
    let id = world.open("standing#tests", "k1");
    world.settle();
    let shown = || world.get(&id, by(DEE), Output::Json).run.stdout;
    let before = shown();
    world.told();
    assert_eq!(shown(), before);
    assert_eq!(world.runs(), 0);

    // It writes `.canon/policy.approval.json`, by which the lint rules of the policy judge, and no record of an item or a work.
    let approval =
        json!({"approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:9"});
    let Value::Object(input) = approval else {
        unreachable!()
    };
    let answer = world.operations.call(Invocation {
        repository: &named(REPOSITORY),
        operation: "policy.approve",
        input,
        commit: None,
        caller: &agent(),
        acting: Acting::Agent {
            actor: Some("lead"),
            session: Some("lead-1"),
            session_origin: None,
            role: Some("orchestrator"),
        },
        key: Some("k2"),
        files: Vec::new(),
        output: Output::Json,
    });
    let run = answer.unwrap().run;
    assert_eq!(run.exit, 0, "{run:?}");
    world.told();
    shown();
    // the records moved, so the works may be read again beside the answer
    let asked = world.told();
    let asked = asked
        .iter()
        .filter(|(command, _)| !command.starts_with("works-index"));
    assert_eq!(asked.count(), 1);
}

#[test]
fn works_close_auto_enriches_actuals_from_clickhouse_and_fails_open() {
    let mut world = World::new();

    // Start a mock ClickHouse server that returns 1 direct row on first request and 500 on second.
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    let url = format!("http://{addr}");
    let pw_file = world.fixture.scratch("ch-password").join("password");
    fs::write(&pw_file, "secret-pw\n").unwrap();

    let handle = std::thread::spawn(move || {
        for i in 0..2 {
            let req = server.recv().unwrap();
            let resp = if i == 0 {
                let end_ms = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
                let body = format!(
                    "{{\"end_ms\":\"{end_ms}\",\"duration_ms\":\"120000\",\"input_tokens\":\"1000\",\"output_tokens\":\"200\",\"cache_read_tokens\":\"400\",\"cache_write_tokens\":\"100\"}}\n"
                );
                tiny_http::Response::from_string(body).with_status_code(200)
            } else {
                tiny_http::Response::from_string("clickhouse down").with_status_code(500)
            };
            let _ = req.respond(resp);
        }
    });

    let cfg = canon_server::config::ActualsConfig {
        clickhouse_url: url,
        username: "canon_actuals".to_string(),
        password_file: pw_file,
        table: "llm_usage.gateway_requests".to_string(),
        timeout_ms: 5_000,
    };
    let reader = Arc::new(canon_server::actuals::ActualsReader::new(cfg));
    world.operations = world.operations.with_actuals(reader);

    // 1) Open and close a work without caller-supplied actuals -> server enriches direct actuals.
    let id1 = world.open("standing#tests", "act-open-1");
    let closed1 = world.ok(
        "works.close",
        json!({
            "work": id1,
            "delivered": ["code=decision:actuals-1"],
            "whatChanged": ["Completed work 1"],
        }),
        by(ADA),
    );
    assert_eq!(closed1["id"], id1, "{closed1:#}");
    let got1 = world.ok("works.get", json!({"id": id1, "events": true}), by(ADA));
    let events1 = got1["record"].as_array().unwrap();
    let close_ev1 = events1
        .iter()
        .find(|e| e["event"] == "close")
        .expect("close event");
    assert_eq!(close_ev1["actual_active_min"], 2, "{close_ev1:#}");
    assert_eq!(close_ev1["actual_wait_min"], 0, "{close_ev1:#}");
    assert_eq!(close_ev1["tokens_in"], 500, "{close_ev1:#}");
    assert_eq!(close_ev1["tokens_total"], 1200, "{close_ev1:#}");
    assert_eq!(close_ev1["attribution_method"], "direct", "{close_ev1:#}");

    // 2) Second close hits HTTP 500 from ClickHouse -> must fail open and still close cleanly.
    let id2 = world.open("standing#issues", "act-open-2");
    let closed2 = world.ok(
        "works.close",
        json!({
            "work": id2,
            "delivered": ["code=decision:actuals-1"],
            "whatChanged": ["Completed work 2"],
        }),
        by(ADA),
    );
    assert_eq!(closed2["id"], id2, "{closed2:#}");
    let got2 = world.ok("works.get", json!({"id": id2}), by(ADA));
    assert_eq!(got2["state"], "closed", "{got2:#}");

    handle.join().unwrap();
}
