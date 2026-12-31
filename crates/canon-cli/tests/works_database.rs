//! The database of the works, over records written as canon writes them: it says what the records say, whatever became of the
//! file, and it compares a work that is about to open with those there are.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use canon_cli::works::compare::{
    Asked, Comparison, Covered, ItemRef, Shared, Target, compare, note_opening, target, works_with,
};
use canon_cli::works::db::Db;
use canon_cli::works::index::{Indexed, index};
use canon_cli::works::items::Items;
use canon_cli::works::record::refuse_ignored;
use canon_model::work_event::Deliverable;
use canon_model::{WorkEvent, paths};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use tempfile::TempDir;

const SHOP: &str = "acme/shop";
const SITE: &str = "acme/site";
const DESIGN: &str =
    "# Shop {#shop}\n\n## Login {#login}\n\n### Lockout {#lockout}\n\n## Payment {#payment}\n";
const SOURCES: &str = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\n    - {id: screens, json: docs/screens.json}\n";

fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

fn repository() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    write(dir.path(), "canon.yaml", SOURCES);
    write(dir.path(), "docs/design.md", DESIGN);
    write(dir.path(), "docs/screens.json", r#"[{"id": "home"}]"#);
    write(dir.path(), ".canon/format", paths::FORMAT_VERSION);
    dir
}

/// Records the event `number` of `work`.
fn record(repo: &Path, work: &str, number: u32, said: &Value) {
    let mut event = json!({
        "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"}, "authority": "unapproved-policy",
        "event_id": ulid::Ulid::new().to_string(), "work_id": work, "seq": number, "hold": 1
    });
    event
        .as_object_mut()
        .unwrap()
        .extend(said.as_object().unwrap().clone());
    let event: WorkEvent = serde_json::from_value(event).unwrap();
    canon_store::store::Store::new(repo, false)
        .persist(&event)
        .unwrap();
}

fn opening(title: &str, targets: &[&str], list: &[String]) -> Value {
    let list: Vec<Value> = list.iter().map(|id| json!({ "id": id })).collect();
    json!({"event": "open", "work_kind": "build", "title": title, "targets": targets, "list": list,
           "deliverables": [{"row": "code", "performer": "ada"}, {"row": "release"}]})
}

fn closing(commit: &str) -> Value {
    json!({"event": "close", "results": [{"row": "code", "commit": commit}], "rows": [{"id": "r1", "state": "done"}]})
}

fn rows(from: usize, to: usize) -> Vec<String> {
    (from..to).map(|n| format!("r{n}")).collect()
}

fn database(repo: &Path) -> Db {
    Db::open(&repo.join(canon_model::paths::WORKS_DB_FILE)).unwrap()
}

fn about(items: &[&str], list: &[String]) -> Asked {
    Asked {
        targets: items
            .iter()
            .map(|item| ItemRef::parse(item, SHOP))
            .collect(),
        list: list.iter().map(|row| ItemRef::of_row(row, SHOP)).collect(),
        deliverables: BTreeSet::from([Deliverable::Code, Deliverable::Release]),
    }
}

fn covered(name: &str, readable: bool) -> Covered {
    Covered {
        name: name.to_string(),
        readable,
        writable: readable,
        without_code: false,
        not_ready: None,
        path: None,
    }
}

fn compared(db: &Db, asked: &Asked) -> Comparison {
    compare(db.conn(), asked, &[covered(SHOP, true)]).unwrap()
}

/// Everything the database says of the works, without its own numbers and the times of the files.
fn said(db: &Db) -> Vec<String> {
    let mut lines = Vec::new();
    for query in [
        "SELECT name, items, indexed FROM repository",
        "SELECT source, reason FROM left_out",
        "SELECT id, title FROM item",
        "SELECT item, above FROM above",
        "SELECT folder.name, path, reason FROM broken JOIN folder ON folder.id = broken.folder",
        "SELECT folder.name, work.id, state, kind, title, opened_at, ended_at, highest_hold, listed FROM work JOIN folder ON folder.id = work.folder",
        "SELECT work.id, event.place, event.id, event.body FROM event JOIN work ON work.key = event.work",
        "SELECT work.id, what FROM said_twice JOIN work ON work.key = said_twice.work",
        "SELECT work.id, target.repository, item FROM target JOIN work ON work.key = target.work",
        "SELECT work.id, row.repository, row.id, version, row.state, proof FROM row JOIN work ON work.key = row.work",
        "SELECT work.id, row, performer FROM deliverable JOIN work ON work.key = deliverable.work",
        "SELECT work.id, event, row, place, value, current FROM result JOIN work ON work.key = result.work",
        "SELECT work.id, fts.title, fts.body FROM fts JOIN work ON work.key = fts.rowid",
    ] {
        let mut statement = db.conn().prepare(query).unwrap();
        let columns = statement.column_count();
        let mut found: Vec<String> = statement
            .query_map([], |row| {
                (0..columns)
                    .map(|column| row.get::<_, rusqlite::types::Value>(column))
                    .collect::<Result<Vec<_>, _>>()
            })
            .unwrap()
            .map(|row| format!("{query}: {:?}", row.unwrap()))
            .collect();
        found.sort();
        lines.extend(found);
    }
    lines
}

#[test]
fn a_database_that_is_gone_is_built_again_and_says_the_same() {
    let dir = repository();
    let repo = dir.path();
    let mut db = database(repo);
    record(
        repo,
        "w1",
        1,
        &opening("Sign in", &["design#login"], &rows(1, 4)),
    );
    index(&mut db, SHOP, repo, None).unwrap();
    record(repo, "w2", 1, &opening("Pay", &["design#payment"], &[]));
    index(&mut db, SHOP, repo, None).unwrap();
    record(repo, "w1", 2, &closing("3f2a91bc"));
    index(&mut db, SHOP, repo, None).unwrap();
    let before = said(&db);
    assert!(
        before.iter().any(|line| line.contains("closed")),
        "{before:#?}"
    );
    drop(db);

    for file in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(repo.join(format!("{}{file}", paths::WORKS_DB_FILE)));
    }
    let mut db = database(repo);
    index(&mut db, SHOP, repo, None).unwrap();
    assert_eq!(said(&db), before);
}

#[test]
fn only_the_work_that_changed_is_read_again() {
    let dir = repository();
    let repo = dir.path();
    for work in ["w1", "w2"] {
        record(repo, work, 1, &opening(work, &["design#login"], &[]));
    }
    // a file this young could be written again within one tick of its clock, so it is always read
    age(repo, &["w1", "w2"]);
    let mut db = database(repo);
    let read = |folders, items| Indexed { folders, items };
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(2, true));
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(0, false));
    record(repo, "w2", 2, &closing("3f2a91bc"));
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(1, false));
    std::fs::remove_dir_all(repo.join(".canon/ledger/kind=work_event/work=w1")).unwrap();
    // the young file of `w2` once more, and `w1`, which is gone
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(2, false));
    let found = compared(&db, &about(&["design#login"], &[]));
    assert_eq!(found.overlaps.len(), 1, "{found:?}");
}

/// Makes the files of the `works` a minute old.
fn age(repo: &Path, works: &[&str]) {
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for work in works {
        let folder = repo.join(format!(".canon/ledger/kind=work_event/work={work}"));
        for entry in std::fs::read_dir(folder).unwrap() {
            let file = std::fs::File::options()
                .append(true)
                .open(entry.unwrap().path());
            file.unwrap().set_modified(old).unwrap();
        }
    }
}

/// A volume that was just filled has no file that is older than the first read of it.
#[test]
fn works_indexed_while_their_files_were_young_are_told_by_their_times_once_those_are_old() {
    let dir = repository();
    let repo = dir.path();
    for work in ["w1", "w2"] {
        record(repo, work, 1, &opening(work, &["design#login"], &[]));
    }
    let mut db = database(repo);
    let read = |folders, items| Indexed { folders, items };
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(2, true));
    // time passes: nothing is written but the times the files are told by from then on
    age(repo, &["w1", "w2"]);
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(2, false));
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(0, false));
    // a settled file that is edited is read again all the same
    let folder = repo.join(".canon/ledger/kind=work_event/work=w1");
    let file = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap();
    std::fs::write(file.path(), "{").unwrap();
    assert_eq!(index(&mut db, SHOP, repo, None).unwrap(), read(1, false));
}

#[test]
fn two_clones_that_both_wrote_merge_and_read_alike() {
    let dir = repository();
    let origin = dir.path();
    record(origin, "w1", 1, &opening("Sign in", &["design#login"], &[]));
    git(origin, &["add", "-A"]);
    git(origin, &["commit", "-qm", "one"]);
    let clones = tempfile::tempdir().unwrap();
    let clone = |name: &str| {
        let to = clones.path().join(name);
        git(
            clones.path(),
            &["clone", "-q", origin.to_str().unwrap(), name],
        );
        to
    };
    let (a, b) = (clone("a"), clone("b"));
    for (clone, commit) in [(&a, "aaaa1111"), (&b, "bbbb2222")] {
        record(clone, "w1", 2, &closing(commit));
        git(clone, &["add", "-A"]);
        git(clone, &["commit", "-qm", commit]);
    }
    git(&a, &["fetch", "-q", b.to_str().unwrap(), "main:theirs"]);
    git(&b, &["fetch", "-q", a.to_str().unwrap(), "main:theirs"]);
    let read = |clone: &Path| {
        git(clone, &["merge", "-q", "--no-edit", "theirs"]);
        let mut db = database(clone);
        index(&mut db, SHOP, clone, None).unwrap();
        said(&db)
    };
    let merged = read(&a);
    assert_eq!(merged, read(&b));
    let all = merged.join("\n");
    assert!(
        all.contains("aaaa1111") && all.contains("bbbb2222"),
        "the results of both stay: {all}"
    );
    assert_eq!(all.matches("which counts").count(), 1, "{all}");
}

#[test]
fn a_record_that_does_not_read_hides_no_other() {
    let dir = repository();
    let repo = dir.path();
    record(repo, "w1", 1, &opening("Sign in", &["design#login"], &[]));
    record(
        repo,
        "w2",
        1,
        &opening("Sign in again", &["design#login"], &[]),
    );
    let folder = repo.join(".canon/ledger/kind=work_event/work=w2");
    let file = std::fs::read_dir(&folder)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let changed = std::fs::read_to_string(&file)
        .unwrap()
        .replace("again", "twice");
    std::fs::write(&file, changed).unwrap();
    write(
        repo,
        ".canon/ledger/kind=work_event/work=w3/w3_x_00000000.json",
        "{",
    );
    write(repo, ".canon/ledger/kind=work_event/stray.json", "{}");
    let mut db = database(repo);
    index(&mut db, SHOP, repo, None).unwrap();
    let found = compared(&db, &about(&["design#login"], &[]));
    let works: Vec<&str> = found
        .overlaps
        .iter()
        .map(|held| held.work.as_str())
        .collect();
    assert_eq!(works, ["w1"]);
    let named: Vec<_> = found
        .not_compared
        .iter()
        .map(|out| (out.repository.as_str(), out.work.as_deref()))
        .collect();
    assert_eq!(
        named,
        [
            (SHOP, Some("")),
            (SHOP, Some("work=w2")),
            (SHOP, Some("work=w3"))
        ],
        "each could be the one that overlaps"
    );
    assert!(
        found.not_compared[2]
            .reason
            .contains("work=w3/w3_x_00000000.json")
    );
    let closed = compare(
        db.conn(),
        &about(&["design#login"], &[]),
        &[covered(SHOP, false)],
    );
    let closed = closed.unwrap();
    assert!(closed.not_compared.is_empty());
    assert_eq!(closed.not_compared_there, 3);
    let broken: Vec<String> = db
        .conn()
        .prepare("SELECT path FROM broken ORDER BY path")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(broken.len(), 3, "{broken:?}");
    for part in ["/stray.json", "/work=w2/", "/work=w3/"] {
        assert!(broken.iter().any(|path| path.contains(part)), "{broken:?}");
    }
}

#[test]
fn half_of_the_shorter_list_asks_and_one_row_less_does_not() {
    let dir = repository();
    let repo = dir.path();
    record(
        repo,
        "w1",
        1,
        &opening("Branches", &["standing#branches"], &rows(0, 150)),
    );
    let mut db = database(repo);
    index(&mut db, SHOP, repo, None).unwrap();
    for (first, shared, asks) in [(75, 75, true), (76, 74, false)] {
        let found = compared(&db, &about(&["standing#issues"], &rows(first, first + 150)));
        assert_eq!(
            found.overlaps[0].shared,
            [Shared::Rows {
                rows: shared,
                of: 150
            }]
        );
        assert_eq!(found.overlaps[0].asks(), asks, "{shared} of 150");
    }
    // the shorter list counts, whichever it is
    let found = compared(&db, &about(&["standing#issues"], &rows(148, 152)));
    assert!(found.overlaps[0].asks());
    assert!(
        compared(&db, &about(&["standing#issues"], &rows(150, 300)))
            .overlaps
            .is_empty()
    );
}

#[test]
fn a_row_is_the_same_in_its_repository_and_everywhere_when_it_names_it() {
    let (shop, site) = (repository(), repository());
    let both = [covered(SHOP, true), covered(SITE, true)];
    for (theirs, ours, same) in [
        ("#12", "#12", false),
        ("main", "main", false),
        ("acme/shop#12", "acme/shop#12", true),
        ("acme/shop#12", "#12", true),
        ("acme/shop:design#login", "design#login", true),
        ("design#login", "design#login", false),
        ("https://example.org/a", "https://example.org/a", true),
        ("a/b/c:1", "a/b/c:1", false),
    ] {
        let work = ulid::Ulid::new().to_string();
        let said = opening("t", &["standing#records"], &[theirs.to_string()]);
        record(site.path(), &work, 1, &said);
        let mut db = Db::open(&shop.path().join(".canon/rows.db")).unwrap();
        index(&mut db, SHOP, shop.path(), None).unwrap();
        index(&mut db, SITE, site.path(), None).unwrap();
        let asked = about(&["standing#issues"], &[ours.to_string()]);
        let found = compare(db.conn(), &asked, &both).unwrap();
        assert_eq!(
            !found.overlaps.is_empty(),
            same,
            "{theirs} and {ours}: {found:?}"
        );

        let now = Utc::now();
        let their_list = Asked {
            list: BTreeSet::from([ItemRef::of_row(theirs, SITE)]),
            ..Asked::default()
        };
        assert_eq!(note(&mut db, SITE, "w1", &their_list, now), None);
        assert_eq!(
            note(&mut db, SHOP, "w2", &asked, now).is_some(),
            same,
            "{theirs}"
        );
        db.conn().execute("DELETE FROM opening", []).unwrap();
        std::fs::remove_dir_all(site.path().join(".canon/ledger")).unwrap();
    }
}

#[test]
fn the_same_item_asks_and_one_above_or_below_is_only_shown() {
    let dir = repository();
    let repo = dir.path();
    record(repo, "shop", 1, &opening("The shop", &["design#shop"], &[]));
    record(
        repo,
        "login",
        1,
        &opening("Sign in", &["design#login"], &[]),
    );
    record(repo, "login", 2, &closing("3f2a91bc"));
    record(
        repo,
        "lockout",
        1,
        &opening("Lock out", &["acme/shop:design#lockout"], &[]),
    );
    record(
        repo,
        "payment",
        1,
        &opening("Pay", &["design#payment"], &[]),
    );
    let mut db = database(repo);
    index(&mut db, SHOP, repo, None).unwrap();
    let found = compared(&db, &about(&["design#login"], &[]));
    let item = |name: &str| ItemRef::parse(name, SHOP);
    let shown: Vec<_> = found
        .overlaps
        .iter()
        .map(|held| {
            (
                held.work.as_str(),
                held.state.as_str(),
                held.asks(),
                held.shared.clone(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "login",
                "closed",
                true,
                vec![
                    Shared::Item(item("design#login")),
                    Shared::Deliverable("code".into())
                ]
            ),
            (
                "lockout",
                "open",
                false,
                vec![Shared::Below(item("design#lockout"))]
            ),
            (
                "shop",
                "open",
                false,
                vec![Shared::Above(item("design#shop"))]
            ),
        ]
    );
}

#[test]
fn a_source_that_does_not_read_is_named_and_the_others_are_compared() {
    let dir = repository();
    let repo = dir.path();
    write(repo, "docs/screens.json", "{");
    record(repo, "w1", 1, &opening("Sign in", &["design#login"], &[]));
    let mut db = database(repo);
    index(&mut db, SHOP, repo, None).unwrap();
    let kind = |item: &str| target(db.conn(), &ItemRef::parse(item, SHOP)).unwrap();
    assert_eq!(
        kind("design#login"),
        Target::Item {
            title: "Login".into()
        }
    );
    assert_eq!(kind("design#none"), Target::None);
    let Target::NotRead { reason } = kind("screens#home") else {
        panic!("the source is broken")
    };
    assert!(reason.contains("docs/screens.json"), "{reason}");
    let found = compared(&db, &about(&["design#login"], &[]));
    assert!(found.overlaps[0].asks());
    assert_eq!(found.not_compared.len(), 1);
    assert_eq!(found.not_compared[0].source.as_deref(), Some("screens"));

    write(repo, "docs/screens.json", r#"[{"id": "home"}]"#);
    index(&mut db, SHOP, repo, None).unwrap();
    assert!(
        compared(&db, &about(&["design#login"], &[]))
            .not_compared
            .is_empty()
    );
}

#[test]
fn a_parent_may_be_a_standing_subject_or_an_item_of_a_source_left_out() {
    let dir = repository();
    let repo = dir.path();
    let sources = format!("{SOURCES}    - {{id: parts, json: docs/parts.json, parent: above}}\n");
    write(repo, "canon.yaml", &sources);
    write(
        repo,
        "docs/parts.json",
        r#"[{"id": "a", "above": "standing#tests"}, {"id": "b", "above": "screens#home"}]"#,
    );
    let (items, left_out) = Items::read_apart(repo).unwrap();
    assert!(left_out.is_empty(), "{:?}", left_out[0].error.to_string());
    assert!(items.below("standing#tests").contains("parts#a"));

    write(repo, "docs/screens.json", "{");
    let (items, left_out) = Items::read_apart(repo).unwrap();
    let sources: Vec<&str> = left_out.iter().map(|held| held.source.as_str()).collect();
    assert_eq!(sources, ["screens"], "its parts can be read");
    assert!(items.items.iter().any(|item| item.id == "parts#b"));

    write(repo, "docs/screens.json", "[]");
    let (_, left_out) = Items::read_apart(repo).unwrap();
    assert_eq!(left_out[0].source, "parts", "`screens#home` is no item now");
}

#[test]
fn a_repository_the_caller_may_not_read_is_counted_and_never_named() {
    let (shop, site) = (repository(), repository());
    record(
        site.path(),
        "w1",
        1,
        &opening("Theirs", &["acme/shop:design#login"], &[]),
    );
    let mut db = database(shop.path());
    index(&mut db, SHOP, shop.path(), None).unwrap();
    index(&mut db, SITE, site.path(), None).unwrap();
    let asked = about(&["design#login"], &[]);
    let found = compare(
        db.conn(),
        &asked,
        &[covered(SHOP, true), covered(SITE, false)],
    )
    .unwrap();
    assert!(found.overlaps.is_empty() && found.not_compared.is_empty());
    assert_eq!((found.closed_repositories, found.overlap_there), (1, true));
    let found = compare(
        db.conn(),
        &asked,
        &[covered(SHOP, true), covered(SITE, true)],
    )
    .unwrap();
    assert_eq!(found.overlaps[0].repository, SITE);

    let unread = compare(db.conn(), &asked, &[covered("acme/new", true)]).unwrap();
    assert_eq!(unread.not_compared[0].repository, "acme/new");
}

/// Notes an opening of `work` as a run does, and says until when it has to wait if another one is on its way.
fn note(
    db: &mut Db,
    repository: &str,
    work: &str,
    asked: &Asked,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let tx = db.write().unwrap();
    let wait = note_opening(&tx, repository, work, asked, now).unwrap();
    tx.commit().unwrap();
    wait
}

#[test]
fn an_opening_on_its_way_keeps_a_rival_waiting_for_five_minutes_or_until_its_record_is_read() {
    let dir = repository();
    let repo = dir.path();
    let mut db = database(repo);
    let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
    let asked = about(&["design#login"], &[]);
    assert_eq!(note(&mut db, SHOP, "w1", &asked, now), None);
    assert_eq!(
        note(&mut db, SHOP, "w1", &asked, now),
        None,
        "its own second try"
    );
    let until = Some(now + Duration::minutes(5));
    assert_eq!(
        note(&mut db, SITE, "w2", &asked, now + Duration::minutes(4)),
        until
    );
    assert_eq!(
        note(&mut db, SITE, "w3", &about(&["design#payment"], &[]), now),
        None
    );

    // the run was killed after its commit: the next one reads the record, and the note is gone
    record(repo, "w1", 1, &opening("Sign in", &["design#login"], &[]));
    index(&mut db, SHOP, repo, None).unwrap();
    assert!(compared(&db, &asked).overlaps[0].asks());
    assert_eq!(note(&mut db, SITE, "w2", &asked, now), None);

    // killed before its commit: nothing but the note is there, and it ends by itself
    assert!(note(&mut db, SHOP, "w4", &asked, now + Duration::seconds(299)).is_some());
    assert_eq!(
        note(&mut db, SHOP, "w4", &asked, now + Duration::seconds(300)),
        None
    );
}

/// Started by the test below as a process of its own: opens the database and notes an opening of one and the same item.
#[test]
fn a_run_of_its_own() {
    let Ok(path) = std::env::var("WORKS_DATABASE") else {
        return;
    };
    let mut db = Db::open(Path::new(&path)).unwrap();
    let work = std::process::id().to_string();
    let wait = note(
        &mut db,
        SHOP,
        &work,
        &about(&["design#login"], &[]),
        Utc::now(),
    );
    println!("{}", if wait.is_none() { "NOTED" } else { "WAITS" });
}

#[test]
fn of_processes_that_open_one_new_database_at_once_one_notes_its_opening() {
    let dir = tempfile::tempdir().unwrap();
    let runs: Vec<_> = (0..8)
        .map(|_| {
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "a_run_of_its_own", "--nocapture"])
                .env("WORKS_DATABASE", dir.path().join("works.db"))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut noted = 0;
    for run in runs {
        let out = run.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(said.contains("NOTED") || said.contains("WAITS"), "{said}");
        noted += usize::from(said.contains("NOTED"));
    }
    assert_eq!(noted, 1);
}

#[test]
fn a_work_whose_events_git_ignores_is_refused_with_the_line_to_add() {
    let dir = repository();
    let repo = dir.path();
    refuse_ignored(repo, "w1").unwrap();
    write(
        repo,
        ".gitignore",
        "target/\n.canon/ledger/*\n!.canon/ledger/kind=review/\n",
    );
    let refusal = refuse_ignored(repo, "w1").unwrap_err();
    let said = format!("{refusal:?}");
    assert!(
        said.contains("!.canon/ledger/kind=work_event/") && said.contains("canon migrate"),
        "{said}"
    );
    write(
        repo,
        ".gitignore",
        ".canon/ledger/*\n!.canon/ledger/kind=work_event/\n",
    );
    refuse_ignored(repo, "w1").unwrap();

    // git is asked, not the text of one file
    write(repo, ".canon/.gitignore", "work=w1/\n");
    let said = format!("{:?}", refuse_ignored(repo, "w1").unwrap_err());
    assert!(said.contains(".canon/.gitignore"), "{said}");
    refuse_ignored(repo, "w2").unwrap();

    let no_git = tempfile::tempdir().unwrap();
    refuse_ignored(no_git.path(), "w1").unwrap();
}

#[test]
fn a_word_is_found_whatever_its_length_and_script() {
    let dir = repository();
    let repo = dir.path();
    record(
        repo,
        "w1",
        1,
        &opening("로그인 화면", &["design#login"], &[]),
    );
    record(
        repo,
        "w2",
        1,
        &opening("Pay 100%", &["design#payment"], &[]),
    );
    record(repo, "w2", 2, &json!({"event": "wait", "what": "the bank"}));
    let mut db = database(repo);
    index(&mut db, SHOP, repo, None).unwrap();
    let found = |word: &str| -> Vec<String> {
        let works = works_with(db.conn(), &[(SHOP, true)], &[word]).unwrap();
        works.into_iter().map(|work| work.id).collect()
    };
    assert_eq!(found("화면"), ["w1"]);
    assert_eq!(found("BANK"), ["w2"]);
    assert_eq!(found("0%"), ["w2"]);
    assert_eq!(
        found("%"),
        ["w2"],
        "a sign of the query language is a sign like any other"
    );
    assert!(found("a \"b").is_empty());
}
