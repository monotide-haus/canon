//! 0.52 F4 (#181): `skills-install`, `canon init` and `canon migrate` write through a provider's `skills` directory that links to
//! another provider's, once, and refuse every other link on the way with `SKILLS_TARGET_INVALID` before anything is written.
//! Against the built binary; machine values only.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

const LOCK: &str = ".canon/skills/.install-lock.json";

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = canon(repo, args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "canon {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    body(&out)
}

fn lock(repo: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(repo.join(LOCK)).expect("the install lock"))
        .expect("JSON")
}

fn keys(lock: &Value, member: &str) -> Vec<String> {
    lock[member]
        .as_object()
        .map_or_default(|files| files.keys().cloned().collect())
}

/// Every path under `dir`, without following a link: a link as its target, a file as its bytes.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        for entry in fs::read_dir(&at).into_iter().flatten().flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let shown = if meta.file_type().is_symlink() {
                format!("-> {}", fs::read_link(&path).unwrap().display())
            } else if meta.is_dir() {
                stack.push(path.clone());
                "dir".to_string()
            } else {
                String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned()
            };
            out.insert(path.strip_prefix(dir).unwrap().to_path_buf(), shown);
        }
    }
    out
}

/// A repository whose `canon.yaml` selects `providers`, with `.claude/skills -> ../.agents/skills` when `linked`.
fn repo(providers: &str, linked: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("canon.yaml"),
        format!("skills:\n  providers: [{providers}]\n"),
    )
    .unwrap();
    for provider in [".claude", ".agents/skills", ".omp"] {
        fs::create_dir_all(root.join(provider)).unwrap();
    }
    if linked {
        symlink("../.agents/skills", root.join(".claude/skills")).unwrap();
    }
    dir
}

fn the_link() -> Value {
    json!([{ "provider": "claude", "path": ".claude/skills", "target": ".agents/skills" }])
}

/// skills.release052.13: through `.claude/skills -> ../.agents/skills`, with `[claude, omp]` selected, the install writes one copy
/// under the real path, records the link, is clean to `skills-check`, and a second install writes nothing.
#[test]
fn skills_release052_13_an_install_through_a_provider_link_writes_one_copy_and_records_the_link() {
    let dir = repo("claude, omp", true);
    let root = dir.path();
    let installed = ok(root, &["skills-install", "--json"]);
    assert_eq!(installed["data"]["links"], the_link(), "{installed}");
    assert!(root.join(".agents/skills/canon/SKILL.md").is_file());
    assert!(root.join(".omp/skills/canon/SKILL.md").is_file());
    assert!(
        fs::symlink_metadata(root.join(".claude/skills"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "the link stays a link"
    );
    let written = lock(root);
    assert_eq!(written["providers"], json!(["claude", "omp"]));
    assert_eq!(written["links"], the_link());
    let files = keys(&written, "files");
    assert!(
        files
            .iter()
            .all(|key| key.starts_with(".agents/skills/canon/")
                || key.starts_with(".omp/skills/canon/")),
        "{files:?}"
    );
    assert!(
        files
            .iter()
            .any(|key| key.starts_with(".agents/skills/canon/")),
        "{files:?}"
    );
    assert!(written.get("retained_files").is_none(), "{written}");
    let check = ok(root, &["skills-check", "--json"]);
    assert_eq!(
        (check["data"]["clean"].as_bool(), &check["data"]["links"]),
        (Some(true), &the_link()),
        "{check}"
    );

    let before = snapshot(root);
    let again = ok(root, &["skills-install", "--json"]);
    assert_eq!(again["data"]["changed"], false, "{again}");
    assert_eq!(snapshot(root), before, "the second install writes nothing");
}

/// skills.release052.13: `[claude, codex]` through the link is one copy for both; a layout without a link writes the 0.51 lock (no
/// `links` member); `canon init` installs through the link, and `canon migrate` installs the stub again through it.
#[test]
fn skills_release052_13_both_providers_of_one_directory_init_and_migrate_go_through_the_link() {
    let dir = repo("claude, codex", true);
    let root = dir.path();
    ok(root, &["skills-install", "--json"]);
    let written = lock(root);
    assert_eq!(
        (&written["providers"], &written["links"]),
        (&json!(["claude", "codex"]), &the_link())
    );
    assert!(
        keys(&written, "files")
            .iter()
            .all(|key| key.starts_with(".agents/skills/canon/")),
        "{written}"
    );

    let plain = repo("claude, omp", false);
    ok(plain.path(), &["skills-install", "--json"]);
    let text = fs::read_to_string(plain.path().join(LOCK)).unwrap();
    assert!(!text.contains("\"links\""), "{text}");
    assert!(
        keys(&lock(plain.path()), "files")
            .iter()
            .any(|key| key.starts_with(".claude/skills/canon/"))
    );

    let init = tempfile::tempdir().unwrap();
    let root = init.path();
    for provider in [".claude", ".agents/skills", ".omp"] {
        fs::create_dir_all(root.join(provider)).unwrap();
    }
    symlink("../.agents/skills", root.join(".claude/skills")).unwrap();
    ok(
        root,
        &[
            "init",
            "--repo",
            ".",
            "--harness",
            "claude",
            "--harness",
            "omp",
            "--no-agents-md",
            "--no-policy",
            "--json",
        ],
    );
    assert!(root.join(".agents/skills/canon/SKILL.md").is_file());
    assert_eq!(lock(root)["links"], the_link());

    // A lock an older canon wrote makes `canon migrate` install the stub again; the link carries it.
    let mut older = lock(root);
    older["canon_version"] = json!("0.48.0");
    fs::write(
        root.join(LOCK),
        serde_json::to_string_pretty(&older).unwrap(),
    )
    .unwrap();
    let preview = ok(root, &["migrate", "--json"]);
    let digest = preview["data"]["planDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("a plan to commit: {preview}"))
        .to_string();
    ok(
        root,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    let migrated = lock(root);
    assert_eq!(
        (
            &migrated["links"],
            migrated["canon_version"] == env!("CARGO_PKG_VERSION")
        ),
        (&the_link(), true),
        "{migrated}"
    );
}

/// skills.release052.13: once the link is replaced by a directory, the install writes `.claude/skills/canon/`, keeps the files of the
/// directory it wrote through, and the lock keeps them as `retained_files`.
#[test]
fn skills_release052_13_a_link_replaced_by_a_directory_keeps_what_was_written_through_it() {
    let dir = repo("claude, omp", true);
    let root = dir.path();
    ok(root, &["skills-install", "--json"]);
    let through: Vec<String> = keys(&lock(root), "files")
        .into_iter()
        .filter(|key| key.starts_with(".agents/"))
        .collect();
    fs::remove_file(root.join(".claude/skills")).unwrap();
    fs::create_dir(root.join(".claude/skills")).unwrap();
    let check = canon(root, &["skills-check", "--json"]);
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(body(&check)["data"]["manifestOk"], false);
    let installed = ok(root, &["skills-install", "--json"]);
    assert!(installed["data"].get("links").is_none(), "{installed}");
    assert!(root.join(".claude/skills/canon/SKILL.md").is_file());
    for key in &through {
        assert!(root.join(key).is_file(), "{key} is kept");
    }
    let written = lock(root);
    assert_eq!(keys(&written, "retained_files"), through, "{written}");
    assert!(written.get("links").is_none(), "{written}");
}

/// The refusal of a call: `(exit, code, reason, refused)`.
fn refusal(out: &Output) -> (Option<i32>, String, String, bool) {
    let body = body(out);
    let text = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (
        out.status.code(),
        text("code"),
        text("reason"),
        body["error"]["refused"] == true,
    )
}

fn target_invalid(reason: &str) -> (Option<i32>, String, String, bool) {
    (Some(2), "SKILLS_TARGET_INVALID".into(), reason.into(), true)
}

/// skills.release052.14: a link at a projected file or at the install lock, a link out of the repository and a link to a
/// directory that is no provider's `skills` are `SKILLS_TARGET_INVALID` with their reason, and nothing is written.
#[test]
fn skills_release052_14_every_other_link_is_refused_before_anything_is_written() {
    let leaf = repo("claude", false);
    fs::create_dir_all(leaf.path().join(".claude/skills/canon")).unwrap();
    fs::write(leaf.path().join("elsewhere.md"), "mine\n").unwrap();
    symlink(
        "../../../elsewhere.md",
        leaf.path().join(".claude/skills/canon/SKILL.md"),
    )
    .unwrap();

    let outside = repo("claude", false);
    let away = tempfile::tempdir().unwrap();
    symlink(away.path(), outside.path().join(".claude/skills")).unwrap();

    let unmanaged = repo("claude", false);
    fs::create_dir_all(unmanaged.path().join("docs/skills")).unwrap();
    symlink("../docs/skills", unmanaged.path().join(".claude/skills")).unwrap();

    // The lock a link stands for is judged as a link, before it is read: a target that is no lock is not `SKILLS_FAILED`.
    let lock_link = repo("claude", false);
    fs::create_dir_all(lock_link.path().join(".canon/skills")).unwrap();
    fs::write(lock_link.path().join("notes.txt"), "not a lock\n").unwrap();
    symlink("../../notes.txt", lock_link.path().join(LOCK)).unwrap();

    for (dir, reason) in [
        (&leaf, "SYMLINK_LEAF"),
        (&lock_link, "SYMLINK_LEAF"),
        (&outside, "SYMLINK_OUTSIDE"),
        (&unmanaged, "SYMLINK_UNMANAGED"),
    ] {
        let before = snapshot(dir.path());
        let away_before = snapshot(away.path());
        assert_eq!(
            refusal(&canon(dir.path(), &["skills-install", "--json"])),
            target_invalid(reason)
        );
        assert_eq!(snapshot(dir.path()), before, "{reason}: nothing is written");
        assert_eq!(
            snapshot(away.path()),
            away_before,
            "{reason}: nothing is written outside"
        );
    }
}

/// skills.release052.14: `canon init` refuses the same link in its preview (exit 2) and, having written `canon.yaml`, is
/// `INIT_INCOMPLETE` with the reason `SKILLS_TARGET_INVALID`; `canon migrate` refuses it while it plans and writes nothing.
#[test]
fn skills_release052_14_init_and_migrate_refuse_the_link_with_the_new_code() {
    let fresh = || {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".claude")).unwrap();
        fs::create_dir_all(dir.path().join("docs/skills")).unwrap();
        symlink("../docs/skills", dir.path().join(".claude/skills")).unwrap();
        dir
    };
    let init = [
        "init",
        "--repo",
        ".",
        "--harness",
        "claude",
        "--no-agents-md",
        "--no-policy",
        "--json",
    ];
    let preview = fresh();
    let before = snapshot(preview.path());
    let dry: Vec<&str> = init.iter().copied().chain(["--dry-run"]).collect();
    assert_eq!(
        refusal(&canon(preview.path(), &dry)),
        target_invalid("SYMLINK_UNMANAGED")
    );
    assert_eq!(snapshot(preview.path()), before);

    let written = fresh();
    let out = canon(written.path(), &init);
    assert_eq!(
        refusal(&out),
        (
            Some(1),
            "INIT_INCOMPLETE".into(),
            "SKILLS_TARGET_INVALID".into(),
            false
        )
    );
    assert!(written.path().join("canon.yaml").is_file());

    // `canon migrate` installs the stub again for a lock an older canon wrote, and meets the link while it plans.
    let migrate = tempfile::tempdir().unwrap();
    let root = migrate.path();
    fs::create_dir_all(root.join(".claude")).unwrap();
    ok(
        root,
        &[
            "init",
            "--repo",
            ".",
            "--harness",
            "claude",
            "--no-agents-md",
            "--no-policy",
            "--json",
        ],
    );
    let mut older = lock(root);
    older["canon_version"] = json!("0.48.0");
    fs::write(
        root.join(LOCK),
        serde_json::to_string_pretty(&older).unwrap(),
    )
    .unwrap();
    fs::rename(root.join(".claude/skills"), root.join("docs-skills")).unwrap();
    symlink("../docs-skills", root.join(".claude/skills")).unwrap();
    let before = snapshot(root);
    assert_eq!(
        refusal(&canon(root, &["migrate", "--json"])),
        target_invalid("SYMLINK_UNMANAGED")
    );
    assert_eq!(snapshot(root), before);
}
