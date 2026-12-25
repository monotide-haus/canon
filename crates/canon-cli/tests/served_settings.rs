//! A served run reads the settings of `canon.yaml` only inside the repository's folder, links followed, and never in git's
//! own folder. A folder on the caller's machine reads them as before.

#![cfg(unix)]

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(PathBuf, Vec<u8>)>;

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// `canon <args> --json` in `repo`, as a server runs it when `served`.
fn canon(repo: &Path, served: bool, args: &[&str]) -> Value {
    let mut command = hermetic::canon();
    command
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_ACTOR")
        .env_remove("CANON_TOKEN_NAME")
        .env_remove("CANON_CODE_COMMIT")
        .env_remove("CANON_RECORDS_REF")
        .env_remove("CANON_SERVED");
    if served {
        command.env("CANON_SERVED", "1");
    }
    let out = command.output().expect("spawn canon");
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|problem| panic!("{args:?}: not JSON ({problem}): {}", said(&out)))
}

fn repository(at: &Path) {
    std::fs::create_dir(at).expect("make the folder");
    let init = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(at)
        .output()
        .expect("spawn git");
    assert!(init.status.success(), "{}", said(&init));
    let init = hermetic::canon()
        .args(["init", "--no-harness", "--no-agents-md"])
        .current_dir(at)
        .output()
        .expect("spawn canon");
    assert!(init.status.success(), "{}", said(&init));
}

/// Two repositories beside each other, `mine` with links that lead to `other`, to git's own folder and to nothing.
fn two() -> (TempDir, PathBuf, PathBuf) {
    let dir = TempDir::new().expect("a folder");
    let (mine, other) = (dir.path().join("mine"), dir.path().join("other"));
    repository(&mine);
    repository(&other);
    let made = canon(
        &other,
        false,
        &["features", "create", "--id", "a.b", "--title", "theirs"],
    );
    assert_eq!(made["ok"], true, "{made}");
    for (to, name) in [
        ("../other", "link"),
        (".git", "git-link"),
        ("../nothing", "open-link"),
    ] {
        std::os::unix::fs::symlink(to, mine.join(name)).expect("make the link");
    }
    (dir, mine, other)
}

fn files(dir: &Path) -> Files {
    fn walk(dir: &Path, found: &mut Files) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("list")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, found);
            } else {
                let bytes = std::fs::read(&path).expect("read");
                found.push((path, bytes));
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, &mut found);
    found
}

/// server.front.29
#[test]
fn server_front_29_a_served_run_refuses_a_setting_that_leads_out_of_the_repository() {
    let (_dir, mine, other) = two();
    let kept = files(&other);
    let absolute = other.join(".canon").display().to_string();
    let settings = [
        (
            "specs.roots[].root",
            "specs:\n  roots:\n    - id: app\n      root: VALUE\n",
        ),
        (
            "specs.roots[].former_roots",
            "specs:\n  roots:\n    - id: app\n      former_roots: [VALUE]\n",
        ),
        ("roadmap.path", "roadmap:\n  path: VALUE\n"),
        ("roadmap.status_path", "roadmap:\n  status_path: VALUE\n"),
        (
            "plans.sources[].root",
            "plans:\n  sources:\n    - dialect: any\n      root: VALUE\n",
        ),
        (
            "briefs.require_refs.modules.map",
            "briefs:\n  require_refs:\n    modules:\n      map: VALUE#modules\n",
        ),
        ("workflows.root", "workflows:\n  root: VALUE\n"),
        ("workflows.scale", "workflows:\n  scale: VALUE\n"),
        ("learn.root", "learn:\n  root: VALUE\n"),
        (
            "learn.demotion.strategies_root",
            "learn:\n  demotion:\n    strategies_root: VALUE\n",
        ),
    ];
    let calls: [&[&str]; 7] = [
        &["status"],
        &["texts", "list"],
        &["gate", "check"],
        &["features", "create", "--id", "a.c", "--title", "t"],
        &["scenarios", "create", "--id", "a.b.01", "--title", "t"],
        &["purge", "--kind", "trajectory", "--before", "2030-01-01"],
        &["strategies", "promote", "01ARZ3NDEKTSV4RRFFQ69G5FAV"],
    ];
    for value in [
        "../other/.canon",
        absolute.as_str(),
        ".git/x",
        "link/.canon",
        "git-link/x",
        "open-link",
    ] {
        for (setting, text) in settings {
            std::fs::write(mine.join("canon.yaml"), text.replace("VALUE", value))
                .expect("write canon.yaml");
            for call in calls {
                let answered = canon(&mine, true, call);
                assert_eq!(
                    answered["error"]["code"], "CONFIG_INVALID",
                    "{setting}: {value}: {call:?}: {answered}"
                );
                let message = answered["error"]["message"].as_str().expect("a message");
                assert!(
                    message.contains(&format!("`{setting}: {value}`")),
                    "{message}"
                );
            }
        }
    }
    assert_eq!(files(&other), kept, "the other repository is as it was");
}

#[test]
fn a_folder_on_the_callers_machine_reads_such_a_setting_as_before() {
    let (_dir, mine, _other) = two();
    std::fs::write(
        mine.join("canon.yaml"),
        "specs:\n  roots:\n    - id: app\n      root: ../other/.canon/specs\n",
    )
    .expect("write canon.yaml");
    let answered = canon(&mine, false, &["texts", "list"]);
    assert_eq!(answered["ok"], true, "{answered}");
}

#[test]
fn a_served_canon_yaml_is_repaired_through_texts_and_takes_no_new_value_of_that_kind() {
    let (_dir, mine, other) = two();
    let kept = files(&other);
    std::fs::write(
        mine.join("canon.yaml"),
        "learn:\n  root: ../other/.canon/learn\n",
    )
    .expect("write canon.yaml");
    let read = canon(&mine, true, &["texts", "get", "canon.yaml"]);
    let digest = read["data"]["sha256"].as_str().expect("the digest");
    let put = |content: &str, digest: &str| {
        canon(
            &mine,
            true,
            &[
                "texts",
                "put",
                "canon.yaml",
                "--content",
                content,
                "--expected",
                digest,
                "--actor",
                "planner",
                "--session",
                "planner",
            ],
        )
    };
    let mended = put("learn:\n  root: .canon/learn\n", digest);
    assert_eq!(mended["ok"], true, "{mended}");
    let status = canon(&mine, true, &["status"]);
    assert_eq!(status["ok"], true, "{status}");

    let digest = mended["data"]["sha256"].as_str().expect("the digest");
    let before = std::fs::read(mine.join("canon.yaml")).expect("read canon.yaml");
    let refused = put("learn:\n  root: ../other/.canon/learn\n", digest);
    assert_eq!(refused["error"]["code"], "TEXT_INVALID", "{refused}");
    assert_eq!(
        std::fs::read(mine.join("canon.yaml")).expect("read canon.yaml"),
        before
    );
    assert_eq!(files(&other), kept, "the other repository is as it was");
}

/// Whatever is wrong in `canon.yaml`, its caller can read it and save it whole, and nothing else runs until it is right.
#[test]
fn a_canon_yaml_that_breaks_its_schema_is_read_and_repaired_through_texts() {
    let (_dir, mine, _other) = two();
    let whole = std::fs::read_to_string(mine.join("canon.yaml")).expect("read canon.yaml");
    for broken in [
        format!("handoff_templates: [planning]\n{whole}"),
        format!("no_such_key: 1\n{whole}"),
    ] {
        for served in [true, false] {
            std::fs::write(mine.join("canon.yaml"), &broken).expect("write canon.yaml");
            let refused = canon(&mine, served, &["status"]);
            assert_eq!(refused["error"]["code"], "CONFIG_INVALID", "{refused}");
            if served {
                let hint = refused["error"]["hint"].to_string();
                assert!(
                    hint.contains("canon texts get canon.yaml")
                        && hint.contains("canon texts put canon.yaml"),
                    "{hint}"
                );
            }
            let read = canon(&mine, served, &["texts", "get", "canon.yaml"]);
            assert_eq!(read["data"]["body"], broken, "{read}");
            let put = |content: &str| {
                let digest = read["data"]["sha256"].as_str().expect("the digest");
                let call = ["texts", "put", "canon.yaml", "--content", content];
                let author = ["--actor", "planner", "--session", "planner"];
                canon(
                    &mine,
                    served,
                    &[&call[..], &["--expected", digest], &author[..]].concat(),
                )
            };
            for still in [
                format!("{broken}# saved\n"),
                format!("another_key: 1\n{whole}"),
            ] {
                let refused = put(&still);
                assert_eq!(refused["error"]["code"], "TEXT_INVALID", "{refused}");
            }
            let mended = put(&whole);
            assert_eq!(mended["ok"], true, "{mended}");
            let status = canon(&mine, served, &["status"]);
            assert_eq!(status["ok"], true, "{status}");
        }
    }
}
