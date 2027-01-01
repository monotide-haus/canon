//! A repository with a design and the agents that work in it, and a server of several: what the tests of `canon works` share.
#![allow(dead_code, reason = "each test that takes this file uses a part of it")]

use std::path::Path;
use std::process::{Command, Output, Stdio};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, Subject, SubjectId, SubjectStatus, WorkEvent,
    paths,
};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::hermetic;

pub const DESIGN: &str =
    "# Shop {#shop}\n\n## Login {#login}\n\n### Lockout {#lockout}\n\n## Payment {#payment}\n";
pub const SETTINGS: &str =
    "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\n";

/// A repository with a design, and the agents that work in it.
pub struct Shop(pub TempDir);

pub fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

pub fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

pub fn shop() -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "canon.yaml", SETTINGS);
    write(repo, "docs/design.md", DESIGN);
    write(repo, "src/session.rs", "fn session() {}\n");
    write(repo, ".canon/format", paths::FORMAT_VERSION);
    write(
        repo,
        ".gitignore",
        &format!("{}\n.canon/repo-write.lock\n", paths::WORKS_DB_GITIGNORE),
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "one"]);
    Shop(dir)
}

impl Shop {
    pub fn repo(&self) -> &Path {
        self.0.path()
    }

    pub fn command(&self, who: &str, args: &[&str]) -> Command {
        let mut command = hermetic::canon();
        command
            .args(args)
            .current_dir(self.repo())
            .env("HOME", self.repo().join(".home"))
            .env("CANON_ACTOR", who)
            .env("CANON_SESSION", format!("session-of-{who}"))
            .stdin(Stdio::null());
        command
    }

    pub fn run(&self, who: &str, args: &[&str]) -> Output {
        self.command(who, args).output().unwrap()
    }

    /// What a call that succeeds answers with `--json`.
    pub fn ok(&self, who: &str, args: &[&str]) -> Value {
        self.answer(who, args)["data"].clone()
    }

    /// The whole answer of a call that succeeds.
    pub fn answer(&self, who: &str, args: &[&str]) -> Value {
        let out = self.run(who, &[args, &["--json"]].concat());
        assert!(out.status.success(), "canon {args:?}: {}", said(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// The error of a call that is refused, which records nothing.
    pub fn refused(&self, who: &str, args: &[&str], code: &str) -> Value {
        let before = self.records();
        let out = self.run(who, &[args, &["--json"]].concat());
        assert_eq!(out.status.code(), Some(2), "canon {args:?}: {}", said(&out));
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["error"]["code"], code, "canon {args:?}: {answer:#}");
        assert_eq!(self.records(), before, "a refusal records nothing");
        assert!(
            answer["error"]["hint"]["text"]
                .as_str()
                .is_some_and(|hint| !hint.is_empty()),
            "a refusal says what to type next: {answer:#}"
        );
        answer["error"].clone()
    }

    /// Every record of a work, by its path.
    pub fn records(&self) -> Vec<(String, Value)> {
        let root = self.repo().join(paths::LEDGER_DIR).join("kind=work_event");
        let mut found = Vec::new();
        for folder in std::fs::read_dir(root).into_iter().flatten() {
            for file in std::fs::read_dir(folder.unwrap().path()).unwrap() {
                let file = file.unwrap().path();
                let record = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                found.push((file.display().to_string(), record));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    /// The one event of `work` that is a `name`.
    pub fn event(&self, work: &str, name: &str) -> Value {
        let mut found: Vec<Value> = self
            .records()
            .into_iter()
            .map(|(_, record)| record)
            .filter(|record| record["work_id"] == work && record["event"] == name)
            .collect();
        assert_eq!(found.len(), 1, "{found:#?}");
        found.remove(0)
    }

    pub fn opened(&self, who: &str, args: &[&str]) -> String {
        let report = self.ok(who, &[&["works", "open"], args].concat());
        report["id"].as_str().unwrap().to_string()
    }

    /// Records an event another canon wrote.
    pub fn record(&self, work: &str, seq: u32, said: &Value) {
        let mut event = json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"},
            "authority": "unapproved-policy", "event_id": ulid::Ulid::new().to_string(), "work_id": work, "seq": seq
        });
        event
            .as_object_mut()
            .unwrap()
            .extend(said.as_object().unwrap().clone());
        let event: WorkEvent = serde_json::from_value(event).unwrap();
        canon_store::store::Store::new(self.repo(), false)
            .persist(&event)
            .unwrap();
    }

    /// Writes a list of rows and gives its path.
    pub fn list(&self, name: &str, rows: impl IntoIterator<Item = String>) -> String {
        let path = format!(".home/{name}");
        let text: Vec<String> = rows.into_iter().collect();
        write(self.repo(), &path, &text.join("\n"));
        path
    }

    pub fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.repo().join(paths::WORKS_DB_FILE)).unwrap()
    }

    /// Lets the last call of every session be `hours` ago.
    pub fn silence(&self, hours: i64) {
        // the hold of an opening is read from its record by the next call
        self.ok("nobody", &["works-index"]);
        self.database()
            .execute("UPDATE hold SET seen = seen - ?1 * 3600", [hours])
            .unwrap();
    }
}

pub fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A documentation work that names all it has to.
pub const PAGE: [&str; 7] = [
    "--work-kind",
    "documentation",
    "--deliver=text=ada",
    "--deliver=review=bo",
    "--closest=text=docs/design.md",
    "--looked=review=works",
    "--words=review=login",
];

pub const BUILD: [&str; 8] = [
    "--work-kind",
    "build",
    "--deliver=text=none",
    "--deliver=code=ada",
    "--deliver=measurement=none",
    "--deliver=review=none",
    "--deliver=release=none",
    "--deliver=tests=none",
];

pub fn served(shop: &Shop, writable: bool) -> Value {
    let root = shop.repo().join(".home/server");
    json!({
        "db": root.join("works.db"), "here": "acme/shop", "private": root.join("private"),
        "repositories": [{"name": "acme/shop", "readable": true, "writable": writable}]
    })
}

impl Shop {
    pub fn on_server(&self, place: &Value, who: &str, args: &[&str]) -> Value {
        let out = self
            .command(who, &[args, &["--json"]].concat())
            .env("CANON_WORKS", place.to_string())
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", said(&out)))
    }
}

/// Repositories of one server, by name, that share its database. `closed` is one the caller may not read, and `broken` one the
/// server could not read.
pub struct Server {
    pub shops: Vec<(String, Shop)>,
    pub db: TempDir,
    pub closed: Option<&'static str>,
    pub broken: Option<&'static str>,
    /// A repository `bo` and `cy` may read and not write in.
    pub read_only: Option<&'static str>,
    /// Whether it has a folder for private works.
    pub private: bool,
    /// A repository of records alone.
    pub without_code: Option<&'static str>,
}

impl Server {
    pub fn of(names: impl IntoIterator<Item = String>) -> Server {
        Server {
            shops: names.into_iter().map(|name| (name, shop())).collect(),
            db: tempfile::tempdir().unwrap(),
            closed: None,
            broken: None,
            read_only: None,
            private: false,
            without_code: None,
        }
    }

    pub fn shop(&self, name: &str) -> &Shop {
        &self.shops.iter().find(|(held, _)| held == name).unwrap().1
    }

    /// Runs a call in `name`, after the server read every repository.
    pub fn run(&self, name: &str, who: &str, args: &[&str]) -> Value {
        for (here, shop) in &self.shops {
            let indexed = shop.on_server(&self.place(here, who), who, &["works-index"]);
            assert_eq!(indexed["ok"], true, "{indexed}");
        }
        self.shop(name).on_server(&self.place(name, who), who, args)
    }

    pub fn place(&self, here: &str, who: &str) -> Value {
        let repositories: Vec<Value> = self
            .shops
            .iter()
            .map(|(name, shop)| {
                let open = self.closed != Some(name);
                let mut held = json!({"name": name, "readable": open, "writable": open && (who == "ada" || self.read_only != Some(name))});
                if open {
                    held["path"] = json!(shop.repo().to_string_lossy().into_owned());
                }
                if self.broken == Some(name) {
                    held["notReady"] = json!("its host did not answer");
                }
                if self.without_code == Some(name) {
                    held["withoutCode"] = json!(true);
                }
                held
            })
            .collect();
        let mut place = json!({"db": self.db.path().join("works.db"), "here": here, "repositories": repositories});
        if self.private {
            place["private"] = json!(self.db.path().join("private"));
        }
        place
    }
}

impl Shop {
    /// What each element of a batch answers.
    pub fn batch(&self, who: &str, command: &str, elements: &Value) -> Vec<Value> {
        write(self.repo(), ".home/batch.json", &elements.to_string());
        let words: Vec<&str> = command.split(' ').collect();
        let answer = self.ok(who, &[&*words, &["--input", ".home/batch.json"]].concat());
        let items = answer["items"].as_array().unwrap();
        assert_eq!(items.len(), elements.as_array().unwrap().len(), "{answer}");
        items.iter().map(|item| item["data"].clone()).collect()
    }
}

/// Writes `record` as canon wrote it at `at`.
pub fn envelope(kind: RecordKind, at: &str, who: &str, role: &str) -> Envelope {
    let actor = Actor::new(who, RoleId::parse(role).unwrap());
    Envelope::current(kind, at.parse().unwrap(), actor)
}

/// Records the review of the scenario `id` by another than whoever evidenced it.
pub fn review(shop: &Shop, id: &str) {
    shop.ok(
        "rev",
        &[
            "reviews",
            "scenario",
            id,
            "--actor",
            "rev",
            "--project",
            "root",
            "--original-spec-ref",
            "docs/design.md",
            "--role",
            "reviewer",
        ],
    );
}

/// Ships the change `add-login`.
pub fn ship(shop: &Shop) {
    ship_at(shop, "2026-12-04T00:00:00Z");
}

/// [`ship`] at the time `shipped`.
pub fn ship_at(shop: &Shop, shipped: &str) {
    ship_changes_at(shop, &["add-login"], shipped);
}

/// Ships the subject `shop`, which holds `changes`.
pub fn ship_changes(shop: &Shop, changes: &[&str]) {
    ship_changes_at(shop, changes, "2026-12-04T00:00:00Z");
}

fn ship_changes_at(shop: &Shop, changes: &[&str], shipped: &str) {
    for (status, at) in [
        (SubjectStatus::Building, "2026-12-01T00:00:00Z"),
        (SubjectStatus::Shipped, shipped),
    ] {
        let subject = Subject::new(
            envelope(RecordKind::Subject, at, "canon", "implementer"),
            SubjectId::parse("shop").unwrap(),
            "Shop",
            "s",
            "dev",
            status,
            RoleId::parse("implementer").unwrap(),
        );
        let changes = changes
            .iter()
            .map(|change| ChangeId::parse(*change).unwrap());
        let subject = subject.with_change_ids(changes.collect());
        canon_store::store::Store::new(shop.repo(), false)
            .persist(&subject)
            .unwrap();
    }
}
