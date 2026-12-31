//! `canon items list` through the real binary. A test named `works_items_NN_…` proves the scenario `works.items.NN`
//! (`.canon/specs/kind=feature/area=works/items.feature`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use canon_cli::works::items::Items;
use serde_json::{Value, json};
use tempfile::TempDir;

const DESIGN: &str = "# Shop {#shop}\n\n## Login {#login}\n\n### Errors\n\n#### Lockout {#lockout}\n\n## Payment\n\n```md\n## Not a heading {#fenced}\n```\n";
const SOURCES: &str = "items:\n  sources:\n    - {id: design, headings: \"docs/**/*.md\"}\n    - {id: screens, json: docs/screens.json, list: /screens, item: id, title: name, parent: section}\n";
const SCREENS: &str = r#"{"screens": [
  {"id": "home", "name": "Home"},
  {"id": "sign-in", "name": "Sign in", "section": "design#login"},
  {"id": "code", "name": "Enter the code", "section": "sign-in"},
  {"id": 4, "name": "Settings", "section": null}
]}"#;

fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A repository whose settings hold `sources`, with the design, the screens and one scenario of the change `add-login`.
fn repo_with(sources: &str) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    write(
        repo,
        "canon.yaml",
        &format!("storage: {{ mode: local }}\n{sources}"),
    );
    write(repo, "docs/design.md", DESIGN);
    write(repo, "docs/screens.json", SCREENS);
    write(
        repo,
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\n  @flow:add-login.F1\n  @auth.login.01\n  Scenario: A valid sign-in opens a session\n    Given a visitor\n",
    );
    dir
}

fn command(repo: &Path, args: &[&str]) -> Command {
    let mut command = hermetic::canon();
    command
        .args(["items", "list", "--json"])
        .args(args)
        .env_remove("CANON_SERVED")
        .env_remove("CANON_CODE_COMMIT")
        .current_dir(repo);
    command
}

fn answer(mut command: Command) -> Value {
    let out = command.output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

fn listed(repo: &Path, args: &[&str]) -> Value {
    let answer = answer(command(repo, args));
    assert_eq!(answer["ok"], true, "{answer}");
    answer["data"].clone()
}

fn ids(data: &Value) -> Vec<&str> {
    let items = data["items"].as_array().unwrap().iter();
    items.map(|item| item["id"].as_str().unwrap()).collect()
}

fn item<'d>(data: &'d Value, id: &str) -> &'d Value {
    let mut items = data["items"].as_array().unwrap().iter();
    items
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("no {id} in {data}"))
}

/// The message of the refusal; it has `code`.
fn refused(repo: &Path, args: &[&str], code: &str) -> String {
    let answer = answer(command(repo, args));
    assert_eq!(answer["error"]["code"], code, "{answer}");
    answer["error"]["message"].as_str().unwrap().to_string()
}

#[test]
fn works_items_01_headings_with_an_id_are_items_and_the_others_are_counted() {
    let dir = repo_with(SOURCES);
    let repo = dir.path();
    let data = listed(repo, &[]);
    let ids = ids(&data);
    assert_eq!(
        ids[..8],
        [
            "design#shop",
            "design#login",
            "design#lockout",
            "screens#home",
            "screens#sign-in",
            "screens#code",
            "screens#4",
            "scenario#root/auth.login.01",
        ]
    );
    assert_eq!(
        ids.len(),
        18,
        "the ten standing subjects are the rest: {ids:?}"
    );
    assert_eq!(
        data["sources"][0],
        serde_json::json!({"id": "design", "kind": "headings", "items": 3, "headingsWithoutId": 2})
    );
    let login = item(&data, "design#login");
    assert_eq!(
        (&login["title"], &login["path"], &login["line"]),
        (&"Login".into(), &"docs/design.md".into(), &3.into())
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("docs/design.md")).unwrap(),
        DESIGN
    );
    let text = hermetic::canon()
        .args(["items", "list", "--source", "design"])
        .current_dir(repo)
        .output()
        .unwrap();
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("2 heading(s) of `design` have no id"),
        "{text}"
    );
}

#[test]
fn works_items_02_one_id_on_two_items_is_refused_with_both_places() {
    let dir = repo_with(SOURCES);
    write(dir.path(), "docs/more/other.md", "\n# Again {#login}\n");
    let message = refused(dir.path(), &[], "ITEM_SOURCE_INVALID");
    for part in ["design#login", "docs/design.md:3", "docs/more/other.md:2"] {
        assert!(message.contains(part), "{part}: {message}");
    }
}

#[test]
fn works_items_03_a_scenario_is_below_the_design_section_its_brief_links() {
    let dir = repo_with(SOURCES);
    let repo = dir.path();
    let brief = ".canon/changes/add-login/brief.md";
    write(
        repo,
        brief,
        "# Login\n\nSource: [Login](docs/design.md#login)\n\n## Intent\n\nLogin.\n",
    );
    let scenario = "scenario#root/auth.login.01";
    let below = listed(repo, &["--below", "design#login"]);
    assert!(ids(&below).contains(&scenario), "{below}");
    let above_all = listed(repo, &["--below", "design#shop", "--source", "scenario"]);
    assert_eq!(ids(&above_all), [scenario]);

    // a part without an id, by the name GitHub gives it: the scenario is below the item around that part
    write(
        repo,
        brief,
        "# Login\n\n## Intent\n\nLogin.\n\n## Materials\n\n- [Errors](../../../docs/design.md#errors)\n",
    );
    let data = listed(repo, &[]);
    assert_eq!(item(&data, scenario)["above"][0], "design#login");
}

#[test]
fn an_item_is_below_the_nearest_one_around_it() {
    let dir = repo_with(SOURCES);
    let data = listed(dir.path(), &[]);
    for (id, above) in [
        ("design#login", "design#shop"),
        ("design#lockout", "design#login"),
        ("screens#sign-in", "design#login"),
        ("screens#code", "screens#sign-in"),
    ] {
        assert_eq!(item(&data, id)["above"], serde_json::json!([above]), "{id}");
    }
    let below = listed(dir.path(), &["--below", "design#login"]);
    assert_eq!(
        ids(&below),
        ["design#lockout", "screens#sign-in", "screens#code"]
    );
    assert!(refused(dir.path(), &["--below", "design#gone"], "ITEM_NOT_FOUND").contains("gone"));
    refused(dir.path(), &["--source", "gone"], "ITEM_NOT_FOUND");
}

#[test]
fn a_wrong_source_is_refused_with_the_file_and_the_place() {
    let screens = |keys: &str| {
        format!("items:\n  sources:\n    - {{id: screens, json: docs/screens.json{keys}}}\n")
    };
    let list = ", list: /screens, title: name, parent: section";
    let cases: [(String, &str, &[&str]); 13] = [
        (
            screens(list),
            "{\"screens\": [",
            &["docs/screens.json", "line 1"],
        ),
        (
            screens(", list: /pages"),
            SCREENS,
            &["items.sources[0]`.list", "/pages"],
        ),
        (
            screens(list),
            r#"{"screens": [{"name": "Home"}]}"#,
            &["docs/screens.json /screens/0", "`id`"],
        ),
        (
            screens(list),
            r#"{"screens": [{"id": "a"}]}"#,
            &["/screens/0", "`name`"],
        ),
        (
            screens(list),
            r#"{"screens": [{"id": "a b", "name": "A"}]}"#,
            &["/screens/0", "`a b`"],
        ),
        (
            screens(list),
            r#"{"screens": [{"id": "a", "name": "A", "section": "gone"}]}"#,
            &["/screens/0", "screens#gone"],
        ),
        (
            screens(list),
            r#"{"screens": [{"id": "a", "name": "A", "section": "b"}, {"id": "b", "name": "B", "section": "a"}]}"#,
            &["/screens/0", "screens#a"],
        ),
        (
            screens(list),
            r#"{"screens": [{"id": "a", "name": "A"}, {"id": "a", "name": "B"}]}"#,
            &["/screens/0", "/screens/1"],
        ),
        (
            "items: {sources: [{id: s, json: docs/none.json}]}\n".into(),
            SCREENS,
            &["items.sources[0]`.json", "docs/none.json"],
        ),
        (
            "items: {sources: [{id: d, headings: \"none/*.md\"}]}\n".into(),
            SCREENS,
            &["items.sources[0]`.headings", "none/*.md"],
        ),
        (
            "items: {sources: [{id: d, headings: \"docs/*.md\", list: /a}]}\n".into(),
            SCREENS,
            &["items.sources[0]`.list"],
        ),
        (
            "items: {sources: [{id: d}]}\n".into(),
            SCREENS,
            &["items.sources[0]`", "`headings` or `json`"],
        ),
        (
            "items: {sources: [{id: standing, json: docs/screens.json}]}\n".into(),
            SCREENS,
            &["items.sources[0]`", "standing"],
        ),
    ];
    for (sources, json, parts) in cases {
        let dir = repo_with(&sources);
        write(dir.path(), "docs/screens.json", json);
        let message = refused(dir.path(), &[], "ITEM_SOURCE_INVALID");
        for part in parts {
            assert!(message.contains(part), "{sources}{json}: {part}: {message}");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_file_outside_the_repository_or_behind_a_link_is_refused() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "secret.json", r#"[{"id": "secret"}]"#);
    write(outside.path(), "secret.md", "# Secret {#secret}\n");
    let secret = outside.path().join("secret.json");
    for json in [
        "../secret.json",
        secret.to_str().unwrap(),
        "linked/secret.json",
        "docs/link.json",
        ".git/config",
    ] {
        let dir = repo_with(&format!("items: {{sources: [{{id: s, json: {json}}}]}}\n"));
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
        std::os::unix::fs::symlink(&secret, dir.path().join("docs/link.json")).unwrap();
        let message = refused(dir.path(), &[], "ITEM_SOURCE_INVALID");
        assert!(
            message.contains(json) && !message.contains("#secret"),
            "{message}"
        );
    }
    let dir = repo_with(SOURCES);
    std::os::unix::fs::symlink(
        outside.path().join("secret.md"),
        dir.path().join("docs/link.md"),
    )
    .unwrap();
    assert!(refused(dir.path(), &[], "ITEM_SOURCE_INVALID").contains("docs/link.md"));
}

/// A link the glob matches, or a folder behind one, is never read and never left out without a word, in a folder and on a server.
#[cfg(unix)]
#[test]
fn a_glob_follows_no_symbolic_link_and_says_which_one_is_on_its_way() {
    for (link, target, refused) in [
        ("docs/again.md", "design.md", true),
        ("docs/more", "../notes", true),
        ("docs/out", "../../elsewhere", true),
        ("docs/licence", "../LICENCE", false),
        ("other", "notes", false),
    ] {
        let dir = repo_with(SOURCES);
        let repo = dir.path();
        write(repo, "notes/a.md", "# Note {#note}\n");
        write(repo, "LICENCE", "free\n");
        std::fs::create_dir_all(repo.join("../elsewhere")).unwrap();
        std::os::unix::fs::symlink(target, repo.join(link)).unwrap();
        git(repo, &["add", "docs", "notes", "LICENCE", link]);
        git(repo, &["commit", "-qm", "links"]);
        let commit = git(repo, &["rev-parse", "HEAD"]);
        let mut served = command(repo, &[]);
        served
            .env("CANON_SERVED", "1")
            .env("CANON_CODE_COMMIT", commit);
        for answer in [answer(command(repo, &[])), answer(served)] {
            assert_eq!(answer["ok"], !refused, "{link}: {answer}");
            if refused {
                assert_eq!(answer["error"]["code"], "ITEM_SOURCE_INVALID");
                let message = answer["error"]["message"].as_str().unwrap();
                assert!(message.contains(link), "{message}");
            }
        }
    }
}

#[test]
fn a_heading_is_read_as_markdown_shows_it() {
    let dir = repo_with("items: {sources: [{id: d, headings: docs/design.md}]}\n");
    let repo = dir.path();
    let design = |text: &str| write(repo, "docs/design.md", text);
    design("\u{feff}# First {#first}\n\n<!-- once\n## Gone {#gone}\n-->\n\n## Last {#last}\n");
    let data = listed(repo, &["--source", "d"]);
    assert_eq!(ids(&data), ["d#first", "d#last"]);
    assert_eq!(data["sources"][0]["headingsWithoutId"], 0, "{data}");

    design("# First {#first}\n\n## Two {#a} {#b}\n");
    let message = refused(repo, &[], "ITEM_SOURCE_INVALID");
    for part in ["docs/design.md:3", "{#a}", "{#b}"] {
        assert!(message.contains(part), "{message}");
    }
}

/// On a server the files are those of the commit that is judged, and no file lies in the folder.
#[cfg(unix)]
#[test]
fn on_a_server_the_items_are_those_of_the_commit() {
    let dir = repo_with(SOURCES);
    let repo = dir.path();
    git(repo, &["add", "docs"]);
    git(repo, &["commit", "-qm", "design"]);
    let plain = git(repo, &["rev-parse", "HEAD"]);
    std::os::unix::fs::symlink("screens.json", repo.join("docs/link.json")).unwrap();
    std::os::unix::fs::symlink("design.md", repo.join("docs/link.md")).unwrap();
    git(repo, &["add", "docs"]);
    git(repo, &["commit", "-qm", "links"]);
    let linked = git(repo, &["rev-parse", "HEAD"]);
    std::fs::remove_dir_all(repo.join("docs")).unwrap();
    let at = |commit: &str| {
        let mut command = command(repo, &[]);
        command
            .env("CANON_SERVED", "1")
            .env("CANON_CODE_COMMIT", commit);
        answer(command)
    };
    let data = at(&plain);
    assert_eq!(ids(&data["data"]).len(), 18, "{data}");
    let refusal = at(&linked);
    assert_eq!(refusal["error"]["code"], "ITEM_SOURCE_INVALID", "{refusal}");
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("docs/link.md")
    );
    write(
        repo,
        "canon.yaml",
        "items: {sources: [{id: s, json: docs/link.json, list: /screens}]}\n",
    );
    let refusal = at(&linked);
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("docs/link.json")
    );
}

#[test]
fn the_handoff_templates_are_refused_until_canon_migrate_removes_them() {
    let dir = repo_with(&format!(
        "# templates\nhandoff_templates: [planning]\n{SOURCES}"
    ));
    let repo = dir.path();
    std::fs::remove_dir_all(repo.join(".canon")).unwrap();
    git(repo, &["add", "."]);
    git(repo, &["commit", "-qm", "start"]);
    let answer = answer(command(repo, &[]));
    assert_eq!(answer["error"]["code"], "CONFIG_INVALID", "{answer}");
    assert!(
        answer["error"]["message"]
            .as_str()
            .unwrap()
            .contains("`handoff_templates`")
    );
    assert!(
        answer["error"]["hint"]
            .to_string()
            .contains("canon migrate")
    );
    let migrate = |args: &[&str]| {
        let out = hermetic::canon()
            .args(["migrate", "--json"])
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
    };
    let plan = migrate(&[]);
    let digest = plan["data"]["planDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("{plan}"));
    assert!(
        plan.to_string()
            .contains("delete handoff_templates (lines 2-3)"),
        "{plan}"
    );
    let done = migrate(&["--commit", "--plan-digest", digest]);
    assert_eq!(done["ok"], true, "{done}");
    let text = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    assert!(
        !text.contains("templates") && text.contains(SOURCES),
        "{text}"
    );
}

const PER_FILE: &str =
    "items:\n  sources:\n    - {id: design, headings: \"docs/**/*.md\", ids: file}\n";
const STATES: &str = "items:\n  sources:\n    - {id: screens, json: docs/screens.json, list: /screens, title: name}\n    - {id: states, json: docs/screens.json, list: /screens/*/states}\n";
const WITH_STATES: &str = r#"{"screens": [
  {"id": "home", "name": "Home", "states": [{"id": "empty"}, {"id": "full"}]},
  {"id": "help", "name": "Help"},
  {"id": "code", "name": "Code", "states": [{"id": "wrong"}]}
]}"#;

#[test]
fn milestones_sources_01_with_ids_file_a_name_is_unique_in_its_file_only() {
    let dir = repo_with(PER_FILE);
    let repo = dir.path();
    write(
        repo,
        "docs/more/other.md",
        "# Again {#login}\n\n## Inner {#lockout}\n",
    );
    write(
        repo,
        ".canon/changes/add-login/brief.md",
        "# Login\n\nSource: [Login](docs/more/other.md#login)\n\n## Intent\n\nLogin.\n",
    );
    let data = listed(repo, &[]);
    assert_eq!(
        ids(&data)[..5],
        [
            "design#docs/design.md/shop",
            "design#docs/design.md/login",
            "design#docs/design.md/lockout",
            "design#docs/more/other.md/login",
            "design#docs/more/other.md/lockout",
        ]
    );
    // the brief links the section of one file, not the one of the same name in the other
    let scenario = "scenario#root/auth.login.01";
    assert_eq!(
        item(&data, scenario)["above"],
        json!(["design#docs/more/other.md/login"])
    );
    let below = listed(repo, &["--below", "design#docs/more/other.md/login"]);
    assert_eq!(ids(&below), ["design#docs/more/other.md/lockout", scenario]);

    write(repo, "docs/more/other.md", "# One {#a}\n\n## Two {#a}\n");
    let message = refused(repo, &[], "ITEM_SOURCE_INVALID");
    for part in [
        "design#docs/more/other.md/a",
        "docs/more/other.md:1",
        "docs/more/other.md:3",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
}

#[test]
fn milestones_sources_02_a_path_that_cannot_stand_in_an_id_is_refused_with_ids_file() {
    let dir = repo_with(PER_FILE);
    let repo = dir.path();
    write(repo, "docs/my notes.md", "# No id here\n");
    listed(repo, &[]);
    for path in ["docs/my notes.md", "docs/c#.md"] {
        write(repo, path, "\n# Note {#note}\n");
        let message = refused(repo, &[], "ITEM_SOURCE_INVALID");
        assert!(message.contains(&format!("{path}:2")), "{message}");
        std::fs::remove_file(repo.join(path)).unwrap();
    }
}

#[test]
fn milestones_sources_03_a_star_reads_the_list_inside_every_entry_and_puts_it_below_its_row() {
    let dir = repo_with(STATES);
    let repo = dir.path();
    write(repo, "docs/screens.json", WITH_STATES);
    let data = listed(repo, &[]);
    assert_eq!(
        ids(&data)[..6],
        [
            "screens#home",
            "screens#help",
            "screens#code",
            "states#empty",
            "states#full",
            "states#wrong",
        ]
    );
    assert_eq!(
        item(&data, "states#wrong")["above"],
        json!(["screens#code"])
    );
    assert_eq!(item(&data, "states#full")["pointer"], "/screens/0/states/1");
    let below = listed(repo, &["--below", "screens#home"]);
    assert_eq!(ids(&below), ["states#empty", "states#full"]);

    // the rows are no source of their own: nothing is above
    write(
        repo,
        "canon.yaml",
        "items: {sources: [{id: states, json: docs/screens.json, list: /screens/*/states}]}\n",
    );
    let data = listed(repo, &[]);
    assert_eq!(item(&data, "states#empty")["above"], json!([]));
    // a star first, over a file that is a list
    write(
        repo,
        "docs/screens.json",
        r#"[[{"id": "a"}], [{"id": "b"}]]"#,
    );
    write(
        repo,
        "canon.yaml",
        "items: {sources: [{id: s, json: docs/screens.json, list: /*}]}\n",
    );
    assert_eq!(ids(&listed(repo, &["--source", "s"])), ["s#a", "s#b"]);
}

#[test]
fn milestones_sources_04_a_list_with_a_star_that_cannot_be_read_is_refused_with_the_place() {
    let source =
        |keys: &str| format!("items: {{sources: [{{id: s, json: docs/screens.json, {keys}}}]}}\n");
    let inner = "list: /screens/*/states";
    let cases: [(&str, &str, &[&str]); 6] = [
        (
            "list: /screens/*/states/*/more",
            WITH_STATES,
            &["items.sources[0]`.list", "two `*`"],
        ),
        (
            "list: /screens/*/states, parent: of",
            WITH_STATES,
            &["items.sources[0]`.parent"],
        ),
        (
            inner,
            r#"{"screens": [{"states": [{"id": "a"}]}, {"states": [{"id": "a"}]}]}"#,
            &["/screens/0/states/0", "/screens/1/states/0"],
        ),
        (
            inner,
            r#"{"screens": [{"states": {"id": "a"}}]}"#,
            &["docs/screens.json /screens/0/states", "no list"],
        ),
        (
            "list: /screens/*/staets",
            WITH_STATES,
            &["items.sources[0]`.list", "/staets"],
        ),
        (
            "list: /pages/*/states",
            WITH_STATES,
            &["items.sources[0]`.list", "`/pages`"],
        ),
    ];
    for (keys, json, parts) in cases {
        let dir = repo_with(&source(keys));
        write(dir.path(), "docs/screens.json", json);
        let message = refused(dir.path(), &[], "ITEM_SOURCE_INVALID");
        for part in parts {
            assert!(message.contains(part), "{keys} {json}: {part}: {message}");
        }
    }
}

fn marks(marks: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
    marks
        .iter()
        .map(|(id, to)| {
            let to = to.iter().map(|to| format!("s#{to}")).collect();
            (format!("s#{id}"), to)
        })
        .collect()
}

#[test]
fn milestones_sources_05_retired_ids_are_counted_and_say_where_they_went() {
    let dir = repo_with(
        "items: {sources: [{id: s, json: docs/screens.json, list: /screens/*/states, retired: [gone, moved]}]}\n",
    );
    let repo = dir.path();
    write(
        repo,
        "docs/screens.json",
        r#"{"screens": [
  {"states": [{"id": "a"}, {"id": "b"}],
   "gone": ["x1", {"id": "x2", "to": "a"}, {"id": "x3", "reason": "not wanted"}],
   "moved": {"y1": "a", "y2": ["a", "b"], "y3": "It was removed.", "y4": {"movedTo": "s#b"}, "y5": "y1",
             "y6": {"newId": ["a", "nothing"]}, "y7": "y7", "y8": "other#a", "two words": "a"}},
  {"states": [], "gone": null}
], "gone": ["x1", {"id": "z", "to": "b"}]}"#,
    );
    let read = Items::read(repo).unwrap();
    assert_eq!(
        read.retired,
        marks(&[
            ("x1", &[]),
            ("x2", &["a"]),
            ("x3", &[]),
            ("y1", &["a"]),
            ("y2", &["a", "b"]),
            ("y3", &[]),
            ("y4", &["b"]),
            ("y5", &["y1"]),
            ("y6", &["a", "nothing"]),
            ("y7", &[]),
            ("y8", &[]),
            ("z", &["b"]),
        ])
    );
    let data = listed(repo, &["--source", "s"]);
    assert_eq!(ids(&data), ["s#a", "s#b"]);
    assert_eq!(
        data["sources"][0],
        json!({"id": "s", "kind": "json", "items": 2, "retired": 12})
    );
    let text = hermetic::canon()
        .args(["items", "list", "--source", "s"])
        .current_dir(repo)
        .output()
        .unwrap();
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("`s` has 12 retired id(s)"), "{text}");

    // one name, at the top of the file, without a star
    write(
        repo,
        "canon.yaml",
        "items: {sources: [{id: s, json: docs/screens.json, list: /screens, item: key, retired: old}]}\n",
    );
    write(
        repo,
        "docs/screens.json",
        r#"{"screens": [{"key": "a", "old": ["ignored"]}], "old": [{"key": "b", "to": "a"}]}"#,
    );
    assert_eq!(Items::read(repo).unwrap().retired, marks(&[("b", &["a"])]));
}

#[test]
fn milestones_sources_06_retired_ids_that_cannot_be_read_are_refused_with_the_place() {
    let cases: [(&str, &[&str]); 4] = [
        (
            r#"{"screens": [], "old": "a"}"#,
            &["docs/screens.json, `old`", "neither a list nor an object"],
        ),
        (
            r#"{"screens": [], "old": 4}"#,
            &["docs/screens.json, `old`"],
        ),
        (r#"{"screens": [], "old": ["a", true]}"#, &["`old` entry 1"]),
        (
            r#"{"screens": [], "old": [{"to": "a"}]}"#,
            &["`old` entry 0", "`id`"],
        ),
    ];
    for (json, parts) in cases {
        let dir = repo_with(
            "items: {sources: [{id: s, json: docs/screens.json, list: /screens, retired: old}]}\n",
        );
        write(dir.path(), "docs/screens.json", json);
        let message = refused(dir.path(), &[], "ITEM_SOURCE_INVALID");
        for part in parts {
            assert!(message.contains(part), "{json}: {part}: {message}");
        }
    }
    for (sources, part) in [
        (
            "{id: d, headings: \"docs/*.md\", retired: old}",
            "items.sources[0]`.retired",
        ),
        (
            "{id: s, json: docs/screens.json, list: /screens, ids: file}",
            "items.sources[0]`.ids",
        ),
    ] {
        let dir = repo_with(&format!("items: {{sources: [{sources}]}}\n"));
        let message = refused(dir.path(), &[], "ITEM_SOURCE_INVALID");
        assert!(message.contains(part), "{message}");
    }
    let dir = repo_with("items: {sources: [{id: d, headings: \"docs/*.md\", ids: all}]}\n");
    refused(dir.path(), &[], "CONFIG_INVALID");
}

#[test]
fn milestones_sources_07_the_items_of_a_commit_are_read_with_its_own_settings() {
    let dir = repo_with("");
    let repo = dir.path();
    std::fs::remove_file(repo.join("canon.yaml")).unwrap();
    git(repo, &["add", "docs"]);
    git(repo, &["commit", "-qm", "no settings"]);
    let unset = git(repo, &["rev-parse", "HEAD"]);
    write(
        repo,
        "canon.yaml",
        &format!(
            "{PER_FILE}    - {{id: states, json: docs/screens.json, list: /screens/*/states, retired: old}}\n"
        ),
    );
    write(
        repo,
        "docs/screens.json",
        r#"{"screens": [{"states": [{"id": "empty"}], "old": ["blank"]}]}"#,
    );
    git(repo, &["add", "canon.yaml", "docs"]);
    git(repo, &["commit", "-qm", "items"]);
    let commit = git(repo, &["rev-parse", "HEAD"]);
    write(
        repo,
        "canon.yaml",
        "items: {sources: [{id: now, headings: docs/design.md}]}\n",
    );
    std::fs::remove_file(repo.join("docs/screens.json")).unwrap();

    let own = |items: &Items| {
        items
            .items
            .iter()
            .map(|item| item.id.clone())
            .filter(|id| !id.starts_with("scenario#") && !id.starts_with("standing#"))
            .collect::<Vec<_>>()
    };
    let (then, left_out) = Items::read_apart_at(repo, &commit).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert_eq!(
        own(&then),
        [
            "design#docs/design.md/shop",
            "design#docs/design.md/login",
            "design#docs/design.md/lockout",
            "states#empty",
        ]
    );
    assert_eq!(then.retired.keys().collect::<Vec<_>>(), ["states#blank"]);
    let (now, _) = Items::read_apart_at(repo, "HEAD").unwrap();
    assert_eq!(own(&now), own(&then));
    assert_eq!(
        own(&Items::read(repo).unwrap()),
        ["now#shop", "now#login", "now#lockout"]
    );
    // a commit without settings names no source, whatever today's settings say
    let (before, _) = Items::read_apart_at(repo, &unset).unwrap();
    assert_eq!(own(&before), Vec::<String>::new());
}
