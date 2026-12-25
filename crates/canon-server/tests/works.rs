//! The works on a server: what canon is told, what stays out of the records, and which repositories are read again. A stand-in
//! takes the commands of the works, so that a test sees what it was told; every other call reaches the real `canon` binary.

#[path = "support/fixture.rs"]
mod fixture;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::works_place::WorksPlace;
use canon_server::code::{Code, Source, Sources};
use canon_server::import::{import, Request};
use canon_server::run::{
    Acting, Answer, Caller, Invocation, Kind, Operations, Output, Placed, Repositories, Repository,
    RECORDS_REF,
};
use canon_server::store::Store;
use canon_server::{backup, works};
use fixture::{canon_binary, finding, git, Fixture, REPOSITORY};
use serde_json::{json, Value};

const OTHER: &str = "acme/gadget";
/// What no file of the server but the database and the folder of private works may hold.
const TITLE: &str = "the-hidden-title";

struct World {
    fixture: Fixture,
    store: Arc<Store>,
    code: Arc<Code>,
    operations: Operations,
    told: PathBuf,
}

fn named(name: &str) -> Repository {
    Repository::parse(name).unwrap()
}

/// The stand-in: it writes down what it was told and does as little as the command needs.
fn stand_in(place: &Path, told: &Path) {
    let script = format!(
        r#"#!/bin/sh
case "$1" in
works|works-index|works-backup) ;;
*) exec '{real}' "$@" ;;
esac
input=; [ "$1" = works ] && input=$(cat)
printf '%s\t%s\n' "$1 $2" "$CANON_WORKS" >> '{told}'
db=$(printf '%s' "$CANON_WORKS" | sed 's/.*"db":"\([^"]*\)".*/\1/')
case "$1 $2" in
"works-index "*) case "$CANON_WORKS" in *'"here":"acme/gadget"'*) [ -e '{told}.broken' ] && exit 1 ;; esac ;;
"works-backup "*) cp "$db" "$3" ;;
"works open") case "$CANON_WORKS" in *'"repeat":true'*) ;; *)
  mkdir -p .canon/ledger/kind=work_event/work=w1
  echo '{{"event":"private"}}' > .canon/ledger/kind=work_event/work=w1/w1_1.json ;; esac ;;
"works save") [ -e draft.md ] || exit 1; echo "$input" >> "$db" ;;
"works get") printf '{{"ok":false,"error":{{"message":"`%s` is damaged"}}}}\n' "$db"; exit 2 ;;
esac
echo '{{"ok":true,"data":{{"title":"{TITLE}"}}}}'
"#,
        real = canon_binary().display(),
        told = told.display(),
    );
    // `works-backup --output <path>` has its path in the third place
    fs::write(place, script).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(place, runs).unwrap();
}

impl World {
    fn new() -> World {
        let fixture = Fixture::new();
        let host = |name: &str| fixture.hosts().join(format!("{name}.git"));
        let (from, to) = (host(REPOSITORY), host(OTHER));
        let clone = [
            "clone",
            "-q",
            "--mirror",
            from.to_str().unwrap(),
            to.to_str().unwrap(),
        ];
        git(&fixture.hosts(), &clone);
        let store = Arc::new(Store::open(&fixture.scratch("data")).unwrap());
        let source = Source {
            base: format!("file://{}", fixture.hosts().display()),
            credentials: None,
            proves_absence: true,
        };
        let sources: Sources = BTreeMap::from([("acme".to_string(), source)]);
        let code = Arc::new(Code::new(Arc::clone(&store), sources));
        let request = Request {
            canon: &canon_binary(),
            ..Request::default()
        };
        for name in [REPOSITORY, OTHER] {
            import(&store, &code, &named(name), &request).unwrap();
        }
        let tools = fixture.scratch("tools");
        fs::create_dir_all(&tools).unwrap();
        let (canon, told) = (tools.join("canon"), tools.join("told"));
        stand_in(&canon, &told);
        fs::write(&told, "").unwrap();
        let operations = Operations::new(
            Arc::<Store>::clone(&store),
            Arc::<Code>::clone(&code),
            canon,
            canon_server::VERSION,
        )
        .with_works(&fixture.scratch("data"), Some(&fixture.scratch("backups")));
        World {
            fixture,
            store,
            code,
            operations,
            told,
        }
    }

    fn call_as(
        &self,
        caller: &Caller,
        operation: &str,
        input: Value,
        key: Option<&str>,
        files: Vec<Placed>,
    ) -> Result<Answer, atip::Error> {
        let Value::Object(input) = input else {
            panic!("{input} is no object")
        };
        self.operations.call(Invocation {
            repository: &named(REPOSITORY),
            operation,
            input,
            commit: None,
            caller,
            acting: Acting::Agent {
                actor: Some("ada-the-actor"),
                session: Some("ada-the-session"),
                role: Some("implementer"),
            },
            key,
            files,
            output: Output::Json,
        })
    }

    fn call(&self, operation: &str, input: Value, key: Option<&str>) -> Answer {
        self.call_as(&agent(), operation, input, key, Vec::new())
            .unwrap()
    }

    /// The runs of the stand-in since the last look, each with what it was told.
    fn told(&self) -> Vec<(String, WorksPlace)> {
        let text = fs::read_to_string(&self.told).unwrap();
        fs::write(&self.told, "").unwrap();
        text.lines()
            .map(|line| {
                let (command, place) = line.split_once('\t').unwrap();
                (command.to_string(), serde_json::from_str(place).unwrap())
            })
            .collect()
    }

    /// The repositories that were read again since the last look.
    fn read_again(&self) -> Vec<String> {
        self.told()
            .into_iter()
            .filter(|(command, _)| command.starts_with("works-index"))
            .map(|(_, place)| place.here)
            .collect()
    }

    fn folder(&self) -> PathBuf {
        self.store.folder(&named(REPOSITORY)).unwrap()
    }

    fn tip(&self) -> String {
        git(&self.folder(), &["rev-parse", RECORDS_REF])
    }
}

fn agent() -> Caller {
    Caller {
        kind: Kind::Agent,
        name: "host-a".to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: true,
    }
}

/// Every file below `folder` that holds `text`.
fn holding(folder: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(holding(&path, text));
        } else if String::from_utf8_lossy(&fs::read(&path).unwrap_or_default()).contains(text) {
            found.push(path);
        }
    }
    found
}

#[test]
fn a_write_about_a_work_leaves_no_answer_and_no_name_in_the_records_and_a_repeat_is_answered_again()
{
    let world = World::new();
    let open = |title: &str| {
        let input = json!({"items": ["standing#tests"], "title": title});
        world.call_as(&agent(), "works.open", input, Some("k1"), Vec::new())
    };
    let first = open(TITLE).unwrap();
    assert!(first.run.stdout.contains(TITLE));
    let message = git(
        &world.folder(),
        &["log", "-1", "--format=%an %cn %B", RECORDS_REF],
    );
    assert!(message.contains("works.open"), "{message}");
    for hidden in ["ada-the-actor", "ada-the-session", TITLE] {
        assert!(!message.contains(hidden), "{message}");
        assert_eq!(holding(&world.folder(), hidden), Vec::<PathBuf>::new());
    }

    world.told();
    let tip = world.tip();
    let again = open(TITLE).unwrap();
    assert_eq!(again.run, first.run);
    assert_eq!(world.tip(), tip, "a repeat records nothing");
    let opened = |told: Vec<(String, WorksPlace)>| -> Vec<bool> {
        told.into_iter()
            .filter(|(command, _)| command == "works open")
            .map(|(_, place)| place.repeat)
            .collect()
    };
    assert_eq!(opened(world.told()), [true]);
    let refused = open("another").unwrap_err();
    assert_eq!(refused.code(), "IDEMPOTENCY_KEY_CONFLICT");
    assert_eq!(opened(world.told()), Vec::<bool>::new());
}

#[test]
fn works_hold_11_who_holds_a_work_makes_no_commit_and_takes_the_right_to_write() {
    let world = World::new();
    let tip = world.tip();
    let draft = world.fixture.scratch("sent").join("draft");
    fs::write(&draft, TITLE).unwrap();
    let save = |caller: &Caller| {
        let file = Placed {
            path: "draft.md".to_string(),
            source: draft.clone(),
        };
        let input = json!({"id": "w1", "file": "draft.md"});
        world.call_as(caller, "works.save", input, Some("k"), vec![file])
    };
    for _ in 0..3 {
        assert_eq!(save(&agent()).unwrap().run.exit, 0);
        assert_eq!(
            world
                .call("works.claim", json!({"id": "w1"}), Some("k"))
                .run
                .exit,
            0
        );
        assert_eq!(world.call("works.release", json!({}), None).run.exit, 0);
    }
    assert_eq!(world.tip(), tip);
    assert!(!world.folder().join("draft.md").exists());
    let reader = Caller {
        may_write: false,
        ..agent()
    };
    assert_eq!(save(&reader).unwrap_err().code(), "OWNER_DENIED");
}

#[test]
fn another_repository_is_read_again_when_its_works_or_items_moved_and_not_for_a_review() {
    let world = World::new();
    let search = || world.call("works.search", json!({"words": ["login"]}), None);
    search();
    assert_eq!(world.read_again(), [OTHER]);
    search();
    assert_eq!(world.read_again(), Vec::<String>::new());

    let write = |operation: &str, role: &str, input: Value| {
        let Value::Object(input) = input else {
            panic!("no object")
        };
        let answer = world
            .operations
            .call(Invocation {
                repository: &named(OTHER),
                operation,
                input,
                commit: None,
                caller: &agent(),
                acting: Acting::Agent {
                    actor: Some("rev"),
                    session: Some("rev-1"),
                    role: Some(role),
                },
                key: None,
                files: Vec::new(),
                output: Output::Json,
            })
            .unwrap();
        assert_eq!(answer.run.exit, 0, "{answer:?}");
    };
    let noted = finding(2, 1, &world.fixture.reviewed);
    write("findings.create", "reviewer", noted);
    search();
    assert_eq!(
        world.read_again(),
        Vec::<String>::new(),
        "no work and no item"
    );

    write(
        "subjects.create",
        "planner",
        json!({"id": "sign-out", "domain": "auth", "title": "Sign out"}),
    );
    write(
        "changes.create",
        "planner",
        json!({"id": "sign-out-page", "subject": "sign-out", "title": "Sign out", "actor": "rev"}),
    );
    search();
    assert_eq!(
        world.read_again(),
        [OTHER],
        "a new change may link sections"
    );
}

#[test]
fn works_search_02_a_repository_that_cannot_be_read_is_named_and_the_others_are_not() {
    let world = World::new();
    fs::write(format!("{}.broken", world.told.display()), "").unwrap();
    world.call("works.search", json!({"words": ["login"]}), None);
    let told = world.told();
    let (_, place) = told
        .iter()
        .find(|(command, _)| command == "works search")
        .unwrap();
    let states: Vec<(&str, bool)> = place
        .repositories
        .iter()
        .map(|held| (held.name.as_str(), held.not_ready.is_some()))
        .collect();
    assert_eq!(states, [(OTHER, true), (REPOSITORY, false)]);
}

#[test]
fn works_search_04_a_run_is_told_which_repositories_the_token_covers_and_may_write() {
    let world = World::new();
    let covered = |caller: &Caller| {
        world
            .call_as(caller, "works.list", json!({}), None, Vec::new())
            .unwrap();
        let (_, place) = world.told().pop().unwrap();
        assert_eq!(place.here, REPOSITORY);
        assert!(place
            .private
            .is_some_and(|path| path.ends_with("/works-private")));
        place
            .repositories
            .into_iter()
            .map(|held| (held.name, held.readable, held.writable))
            .collect::<Vec<_>>()
    };
    let widget_alone = Caller {
        repositories: Repositories::Named(vec![REPOSITORY.to_string()]),
        ..agent()
    };
    let of = |other: (bool, bool), own: (bool, bool)| {
        vec![
            (OTHER.to_string(), other.0, other.1),
            (REPOSITORY.to_string(), own.0, own.1),
        ]
    };
    assert_eq!(covered(&widget_alone), of((false, false), (true, true)));
    let reader = Caller {
        may_write: false,
        ..agent()
    };
    assert_eq!(covered(&reader), of((true, false), (true, false)));
}

#[test]
fn a_call_of_any_operation_marks_its_session_as_seen_once() {
    let world = World::new();
    world.call("status", json!({}), None);
    assert!(
        world.told().is_empty(),
        "no other operation is told of the works"
    );
    let seen = || {
        world.call("works.list", json!({}), None);
        let (_, place) = world.told().pop().unwrap();
        place.seen
    };
    let first = seen();
    assert_eq!(first.len(), 1);
    assert_eq!(
        (first[0].actor.as_str(), first[0].session.as_str()),
        ("ada-the-actor", "ada-the-session")
    );
    assert!(seen().is_empty(), "at most once a minute");
}

#[test]
fn no_answer_says_where_the_server_keeps_the_works() {
    let world = World::new();
    let answer = world.call("works.get", json!({"id": "w1"}), None);
    assert!(
        answer.run.stdout.contains("`works.db` is damaged"),
        "{answer:?}"
    );
}

#[test]
fn a_backup_copies_the_works_and_a_restore_replaces_none() {
    let world = World::new();
    let data = world.fixture.scratch("data");
    let private = works::private_below(&world.fixture.scratch("backups"));
    fs::write(data.join("works.db"), "the works").unwrap();
    fs::write(private.join("e1.json"), TITLE).unwrap();
    let out = world.fixture.scratch("elsewhere");
    let canon = world.told.with_file_name("canon");
    let report = backup::backup(&world.store, &canon, Some(&private), &out).unwrap();
    assert_eq!(report["works"], true);
    assert_eq!(fs::read(out.join("works.db")).unwrap(), b"the works");
    assert_eq!(
        holding(&out, TITLE),
        [out.join("works-private/e1.json")],
        "no bundle holds a private work"
    );

    let empty = Store::open(&world.fixture.scratch("after")).unwrap();
    let anew = world.fixture.scratch("after-private");
    assert!(works::restore(&empty, Some(&anew), &out).unwrap());
    let db = world.fixture.scratch("after").join("works.db");
    assert_eq!(fs::read(&db).unwrap(), b"the works");
    assert_eq!(fs::read_to_string(anew.join("e1.json")).unwrap(), TITLE);
    fs::write(&db, "newer").unwrap();
    assert!(!works::restore(&empty, Some(&anew), &out).unwrap());
    assert_eq!(fs::read(&db).unwrap(), b"newer");
    drop(world.code);
}
