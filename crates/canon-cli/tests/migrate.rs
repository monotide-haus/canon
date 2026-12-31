//! `canon migrate` (0.17 D6) through the real binary, on repos laid out
//! the way canon 0.16 left them: the spec corpus under
//! `specs/features/kind=feature/`, no `skills:` key and a `.gitignore`
//! missing canon's newer lines.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/step.rs"]
mod step;
use std::path::Path;
use std::process::{Command, Output};

use canon_model::RecordKind;

/// `canon.yaml` as `canon init` 0.16 wrote it (comments trimmed).
const OLD_YAML: &str = "\
# canon.yaml -- scaffolded by `canon init` (s19 canon-init-scaffold).
tiers:
  local:
    backend: git
    root: .canon/ledger
  hot:
    backend: sqlite
    path: .canon/hot.db
routing:
  change: local
  subject: local
  scenario: local
  review: local
  divergence: local
  evidence: local
  finding: local
  strategy_item: local
  task: hot
  handoff: hot
  session: hot
  run: hot
  event: hot
  trajectory: local
specs:
  roots:
    - id: root
      root: specs
plans:
  sources: []
write:
  promote: auto
";

/// The same repo's `canon.yaml` without the removed placement keys: what the commands that build the 0.16 repo run under.
const SETUP_YAML: &str = "\
specs:
  roots:
    - id: root
      root: specs
plans:
  sources: []
write:
  promote: auto
";

const STORAGE: &str = "storage:\n  mode: local\n  attachments: git\n";

/// `yaml` as the storage step leaves it: everything before `specs:` (the 0.16 scaffold's comment, `tiers:` and `routing:`) becomes the `storage:` block.
fn storage_applied(yaml: &str) -> String {
    format!(
        "{STORAGE}{}",
        &yaml[yaml.find("specs:").expect("a specs section")..]
    )
}

const OLD_FEATURE: &str = "specs/features/kind=feature/area=cart/add.feature";
const NEW_FEATURE: &str = ".canon/specs/kind=feature/area=cart/add.feature";

const CART: &str = r#"Feature: cart add
  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}

  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}
  @subject:cart
  @case:happy
  @cart.add.01
  Scenario: Adding an item puts it in the cart
    When the shopper adds an item
    Then the cart holds that item
"#;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> String {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    text(&out)
}

/// `canon migrate` as an agent applies it: the bare run previews, then
/// `--commit --plan-digest` acts on that plan. A preview that refuses is
/// returned as it is.
fn commit(repo: &Path) -> Output {
    let preview = canon(repo, &["migrate"]);
    let stdout = String::from_utf8_lossy(&preview.stdout).into_owned();
    let Some(digest) = stdout
        .lines()
        .find_map(|line| line.strip_prefix("planDigest "))
        .and_then(|rest| rest.split(';').next())
    else {
        return preview;
    };
    canon(repo, &["migrate", "--commit", "--plan-digest", digest])
}

fn ok_commit(repo: &Path) -> String {
    let out = commit(repo);
    assert!(
        out.status.success(),
        "canon migrate --commit: {}",
        text(&out)
    );
    text(&out)
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git must be on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn write(repo: &Path, path: &str, body: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, body).unwrap();
}

fn read(repo: &Path, path: &str) -> String {
    std::fs::read_to_string(repo.join(path)).unwrap()
}

fn commit_all(repo: &Path, message: &str) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
    git(repo, &["rev-parse", "HEAD"])
}

/// A stored ledger record, written the way the ledger lays it out.
fn plant(repo: &Path, kind: RecordKind, record: serde_json::Value) {
    let path = repo
        .join(".canon/ledger")
        .join(canon_store::partition::expected_relative_path(kind, &record).unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// A git repo laid out as canon 0.16 left it: the cart scenario under
/// `specs/features/kind=feature/`, subject `cart`, a
/// `.gitignore` with only the hot-db line, and an install lock for
/// Claude and Codex. Everything committed.
fn old_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    write(repo, "canon.yaml", SETUP_YAML);
    write(repo, ".gitignore", ".canon/hot.db*\n");
    write(repo, OLD_FEATURE, CART);
    write(
        repo,
        ".canon/skills/.install-lock.json",
        r#"{"version":1,"source_hash":"x","providers":["codex","claude"],"files":{}}"#,
    );
    ok(
        repo,
        &[
            "subjects", "create", "--id", "cart", "--domain", "shop", "--title", "Cart",
        ],
    );
    write(repo, "canon.yaml", OLD_YAML);
    commit_all(repo, "a 0.16 repo");
    dir
}

/// Every file under `dir`, repo-relative, sorted.
fn files(repo: &Path, dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![repo.join(dir)];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path.strip_prefix(repo).unwrap().display().to_string());
            }
        }
    }
    out.sort();
    out
}

/// authoring.migrate.01: `--dry-run` prints the whole plan and writes
/// nothing; `canon migrate` then moves the corpus under `.canon/specs`
/// with `git mv`, records `former_roots`, `skills.providers` and the
/// missing gitignore lines, and rebuilds the index; a second run has
/// nothing to move.
#[test]
fn authoring_migrate_01_a_0_16_repo_moves_onto_the_0_17_layout() {
    let dir = old_repo();
    let repo = dir.path();
    let before: Vec<String> = files(repo, "")
        .into_iter()
        .filter(|f| !f.starts_with(".git/"))
        .collect();

    let dry = ok(repo, &["migrate"]);
    for token in [
        "specs/features/kind=feature -> .canon/specs/kind=feature",
        "skills.providers: [claude, codex]",
        ".canon/audit/",
        "canon migrate --commit --plan-digest=sha256:",
    ] {
        assert!(dry.contains(token), "missing {token:?} in:\n{dry}");
    }
    let after_dry: Vec<String> = files(repo, "")
        .into_iter()
        .filter(|f| !f.starts_with(".git/"))
        .collect();
    assert_eq!(after_dry, before, "--dry-run writes nothing");

    ok_commit(repo);

    assert_eq!(
        read(repo, NEW_FEATURE),
        CART,
        "the feature file moved byte for byte"
    );
    assert!(
        !repo.join("specs").exists(),
        "the emptied directory is gone"
    );
    let status = git(repo, &["status", "--porcelain"]);
    assert!(
        status.contains(&format!("R  {OLD_FEATURE} -> {NEW_FEATURE}")),
        "moved with git mv:\n{status}"
    );

    let yaml = read(repo, "canon.yaml");
    assert_eq!(
        yaml,
        migrated_yaml(),
        "every other byte of canon.yaml is kept"
    );
    let gitignore = read(repo, ".gitignore");
    assert!(
        !gitignore.lines().any(|l| l.trim() == ".canon/hot.db*"),
        "0.51 replaced the progress database's old line:\n{gitignore}"
    );
    for line in [
        ".canon/progress.db*",
        ".canon/audit/",
        ".canon/ledger/kind=scenario/",
        ".canon/archive/kind=scenario/",
        ".canon/scenario-index.lock",
        ".canon/artifact-store.lock",
        ".canon/repo-write.lock",
        ".canon/dashboard-snapshot/",
        ".canon/learn/",
    ] {
        assert_eq!(
            gitignore.lines().filter(|l| l.trim() == line).count(),
            1,
            "{line} once in:\n{gitignore}"
        );
    }

    let tree: Vec<String> = files(repo, "")
        .into_iter()
        .filter(|f| !f.starts_with(".git/") && !f.starts_with(".canon/ledger/kind=scenario/"))
        .collect();
    let again = commit(repo);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again));
    assert_eq!(
        read(repo, "canon.yaml"),
        yaml,
        "a second run changes nothing"
    );
    let tree_again: Vec<String> = files(repo, "")
        .into_iter()
        .filter(|f| !f.starts_with(".git/") && !f.starts_with(".canon/ledger/kind=scenario/"))
        .collect();
    assert_eq!(tree_again, tree, "a second run moves and writes no file");
    let gate = canon(repo, &["gate", "check"]);
    assert!(
        !text(&gate).contains("canon migrate"),
        "nothing is left on the old layout: {}",
        text(&gate)
    );
}

/// format.files.09 (F4, failure path): a command that is not exempt refuses a `canon.yaml` holding `tiers:` with
/// `CONFIG_INVALID` reason `STORAGE` and the hint to run `canon migrate`; `canon migrate` (exempt) previews and commits on
/// it, after which the file validates and the command runs.
#[test]
fn format_files_09_a_removed_placement_key_is_refused_with_its_own_reason_and_migrate_still_runs() {
    let dir = old_repo();
    let repo = dir.path();
    let out = canon(repo, &["status", "--json"]);
    let body: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        (
            out.status.code(),
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some(2), Some("CONFIG_INVALID"), Some("STORAGE")),
        "{body}"
    );
    assert!(body.to_string().contains("canon migrate"), "{body}");
    ok_commit(repo);
    ok(repo, &["status"]);
}

/// authoring.migrate.02: a root other than the repo-level `specs` stays
/// where it is and only drops its `features/` level; canon.yaml (CRLF,
/// comments) is left byte-identical, and a repo outside git is moved
/// with a plain rename.
#[test]
fn authoring_migrate_02_another_root_only_drops_its_features_level() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let yaml = "# a game repo\r\nspecs:\r\n  roots:\r\n    - id: game # the only root\r\n      root: game/specs\r\nplans:\r\n  sources: []\r\nskills:\r\n  providers: []\r\n";
    write(repo, "canon.yaml", yaml);
    write(
        repo,
        "game/specs/features/kind=feature/area=cart/add.feature",
        CART,
    );
    write(repo, "game/specs/README.md", "the game's specs\n");

    let moved = "game/specs/features/kind=feature/area=cart/add.feature";
    let inode = |path: &str| {
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(repo.join(path)).unwrap())
    };
    let before = inode(moved);
    ok_commit(repo);
    assert_eq!(
        read(repo, "game/specs/kind=feature/area=cart/add.feature"),
        CART
    );
    assert_eq!(
        inode("game/specs/kind=feature/area=cart/add.feature"),
        before,
        "a plain rename: the same file, not a copy"
    );
    assert!(
        !repo.join("game/specs/features").exists(),
        "the emptied features/ directory is removed"
    );
    assert_eq!(
        read(repo, "game/specs/README.md"),
        "the game's specs\n",
        "other files stay"
    );
    assert_eq!(
        read(repo, "canon.yaml"),
        yaml,
        "the root did not move, so canon.yaml is unchanged"
    );

    ok_commit(repo);
    assert_eq!(
        inode("game/specs/kind=feature/area=cart/add.feature"),
        before
    );
    assert_eq!(read(repo, "canon.yaml"), yaml);
}

/// authoring.migrate.03: uncommitted changes under a path it moves
/// refuse the whole migration, naming them; nothing is written.
#[test]
fn authoring_migrate_03_a_dirty_path_it_moves_is_refused() {
    let dir = old_repo();
    let repo = dir.path();
    write(
        repo,
        OLD_FEATURE,
        &format!("{CART}\n  # an edit in progress\n"),
    );
    write(
        repo,
        "specs/features/kind=feature/area=cart/new.feature",
        CART,
    );
    let yaml = read(repo, "canon.yaml");

    let out = commit(repo);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("canon: MIGRATION_CONFLICT"), "{err}");
    assert!(
        err.contains(&format!(" M {OLD_FEATURE}"))
            && err.contains("?? specs/features/kind=feature/area=cart/new.feature"),
        "{err}"
    );
    assert!(
        repo.join(OLD_FEATURE).is_file() && !repo.join(".canon/specs").exists(),
        "nothing moved"
    );
    assert_eq!(read(repo, "canon.yaml"), yaml);
    assert!(
        !repo.join(".canon/ledger/kind=scenario").exists(),
        "no index written"
    );
}

/// authoring.migrate.04: a destination that already exists refuses the
/// whole migration, naming both paths.
#[test]
fn authoring_migrate_04_an_existing_destination_is_refused() {
    let dir = old_repo();
    let repo = dir.path();
    write(
        repo,
        ".canon/specs/kind=feature/area=wish/save.feature",
        CART,
    );
    commit_all(repo, "a corpus already at the destination");

    let out = canon(repo, &["migrate"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(
        text(&out).contains("canon: MIGRATION_INVALID"),
        "{}",
        text(&out)
    );
    assert!(repo.join(OLD_FEATURE).is_file(), "nothing moved");
}

/// authoring.migrate.07: a review written before review pinning, pinned to
/// a commit from before the move, is pinned as current by `canon migrate`
/// after `specs` moves to `.canon/specs`: the lookup reads `former_roots` at
/// the pin, so the review is checked. Without `former_roots` (the same move
/// made by hand, nothing recording the old root) the same review could not be
/// checked.
#[test]
fn authoring_migrate_07_legacy_reviews_pinned_before_the_move_are_pinned_current() {
    // The 0.17 P1 layout at the old default root, as canon's own corpus was, with a legacy review pinned to it.
    let legacy_repo = || {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q"]);
        write(repo, "canon.yaml", &storage_applied(OLD_YAML));
        policy::put(
            repo,
            "lint:\n  rules:\n    review-missing: { level: error, options: { scope: all } }\n    open-blocker: { level: error, options: { scope: all } }\n    blocker-unverified: { level: error, options: { scope: all } }\n",
        );
        write(repo, "specs/kind=feature/area=cart/add.feature", CART);
        let pin = commit_all(repo, "cart add");
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                "cart.add.01",
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                "npm test",
                "--role",
                "implementer",
                "--actor",
                "impl-agent",
            ],
        );
        plant(
            repo,
            RecordKind::Review,
            serde_json::json!({
                "schema": 1, "kind": "review", "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
                "actor": {"agent_id": "reviewer-2", "role": "reviewer"}, "project_id": "root", "scenario_id": "cart.add.01",
                "reviewer": "reviewer-2", "pin": pin, "provenance_ref": {"upstream_ref": "docs/plan.md#review"},
            }),
        );
        commit_all(repo, "evidence and a legacy review");
        assert_eq!(
            canon(repo, &["gate", "check"]).status.code(),
            Some(1),
            "a review that predates 0.23 pinning does not count before the migration"
        );
        dir
    };

    let dir = legacy_repo();
    let repo = dir.path();
    ok_commit(repo);
    assert!(
        read(repo, "canon.yaml")
            .contains("      root: .canon/specs\n      former_roots: [specs]\n")
    );
    ok(repo, &["gate", "check"]);
}

/// authoring.migrate.08: a `canon.yaml` whose `specs.roots` it cannot
/// rewrite with every other byte kept (a flow-style list) is refused with
/// the edit to make by hand; nothing moves.
#[test]
fn authoring_migrate_08_a_canon_yaml_it_cannot_edit_safely_is_refused() {
    let dir = old_repo();
    let repo = dir.path();
    let yaml = OLD_YAML.replace(
        "specs:\n  roots:\n    - id: root\n      root: specs\n",
        "specs: { roots: [{ id: root, root: specs }] }\n",
    );
    write(repo, "canon.yaml", &yaml);
    commit_all(repo, "a flow-style specs section");

    let out = commit(repo);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(
        text(&out).contains("canon: CONFIG_INVALID"),
        "{}",
        text(&out)
    );
    assert!(repo.join(OLD_FEATURE).is_file());
    assert_eq!(read(repo, "canon.yaml"), yaml);
}

/// `canon.yaml` once the `old_repo()` migration is complete.
fn migrated_yaml() -> String {
    storage_applied(&OLD_YAML.replace(
        "      root: specs\n",
        "      root: .canon/specs\n      former_roots: [specs]\n",
    )) + "\n# Harnesses the canon skill is installed for: any of claude, codex, omp, pi\n# (`[]` for none). `canon skills-install`, `canon skills-check` and `canon skills-doctor`\n# follow this list; `canon skills-install --harness <name>` (once per name) or `--no-harness` rewrites it.\nskills:\n  providers: [claude, codex]\n"
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
}

/// A repo root that cannot take a new entry: `canon.yaml` is written through a temp file in it and renamed over it, so that write fails while the
/// moves into `.canon/` (and the in-place writes of files already there) still work. Restores the mode when dropped. `None`, saying so, for a user
/// who can write there anyway (root): the test that asked for it then does not run its failure half.
struct ReadOnlyRoot(std::path::PathBuf);

impl ReadOnlyRoot {
    fn new(repo: &Path) -> Option<Self> {
        set_mode(repo, 0o555);
        let probe = repo.join(".root-probe");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            set_mode(repo, 0o755);
            eprintln!("skipped: running as a user who can write a read-only directory (root)");
            return None;
        }
        Some(Self(repo.to_path_buf()))
    }
}

impl Drop for ReadOnlyRoot {
    fn drop(&mut self) {
        set_mode(&self.0, 0o755);
    }
}

/// authoring.migrate.09: canon.yaml is written whole or not at all. A run
/// whose canon.yaml write fails after the corpus moved
/// leaves canon.yaml byte-identical and exits 1 (it stopped after it had begun); the rerun sees the root
/// already at `.canon/specs` while canon.yaml still names `specs` and writes
/// the `root:`/`former_roots` edit.
#[test]
fn authoring_migrate_09_a_run_stopped_before_its_canon_yaml_write_is_finished_by_the_next() {
    let dir = old_repo();
    let repo = dir.path();
    // The repo root takes no new entry, so canon.yaml cannot be replaced (skipped as root).
    let Some(blocked) = ReadOnlyRoot::new(repo) else {
        return;
    };
    let out = commit(repo);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("canon: MIGRATION_INCOMPLETE"),
        "{}",
        text(&out)
    );
    assert_eq!(read(repo, "canon.yaml"), OLD_YAML, "never half-written");
    assert!(
        repo.join(NEW_FEATURE).is_file(),
        "the move happened before the write failed"
    );

    drop(blocked);
    ok_commit(repo);
    assert_eq!(read(repo, "canon.yaml"), migrated_yaml());
    ok_commit(repo);
    assert_eq!(read(repo, "canon.yaml"), migrated_yaml());
}

/// tier.durability.07 (F4 failure path, the canon.yaml half): canon.yaml is written through `canon_store::write_atomic`, so a repo root that takes
/// no new entry stops `migrate --commit` as `MIGRATION_INCOMPLETE` / `STOPPED` (exit 1) with canon.yaml as it was, and the next run finishes it.
/// The same wording of the promise as `authoring_migrate_09_…` and `atip_incomplete_10_…`, which keep their own scenarios. Skipped as root.
#[test]
fn tier_durability_07_a_canon_yaml_that_cannot_be_replaced_stops_the_migrate_incomplete_and_the_next_run_finishes()
 {
    let dir = old_repo();
    let repo = dir.path();
    let Some(blocked) = ReadOnlyRoot::new(repo) else {
        return;
    };
    let (out, body) = commit_json(repo, &[]);
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some("MIGRATION_INCOMPLETE"), Some("STOPPED")),
        "{body}"
    );
    assert_eq!(
        read(repo, "canon.yaml"),
        OLD_YAML,
        "canon.yaml is as it was, never half-written"
    );
    drop(blocked);
    let finished = commit(repo);
    assert_eq!(
        finished.status.code(),
        Some(0),
        "running it again finishes the rest: {}",
        text(&finished)
    );
    assert_eq!(read(repo, "canon.yaml"), migrated_yaml());
}

/// authoring.migrate.13 (#105, #107): a repo whose `.gitignore` holds the
/// block canon 0.25 wrote gets `.canon/dashboard-snapshot/` and
/// `.canon/learn/` from `canon migrate`, each under its comment once, every
/// other byte kept; a second run adds none.
#[test]
fn authoring_migrate_13_adds_the_derived_directory_lines_to_an_existing_block_once() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    let old = "target/\n# canon's read-access audit log\n.canon/hot.db*\n.canon/audit/\n.canon/ledger/kind=scenario/\n.canon/scenario-index.lock\n.canon/artifact-store.lock\nnode_modules/\n";
    write(repo, ".gitignore", old);
    commit_all(repo, "a 0.25 gitignore");

    ok(repo, &["migrate"]);
    assert_eq!(read(repo, ".gitignore"), old, "--dry-run writes nothing");

    ok_commit(repo);
    let gitignore = read(repo, ".gitignore");
    // 0.51 replaces the progress database's line in place
    let kept = old.replace(".canon/hot.db*", ".canon/progress.db*");
    assert!(
        gitignore.starts_with(&kept),
        "every other existing byte is kept: {gitignore}"
    );
    for line in [
        ".canon/archive/kind=scenario/",
        ".canon/dashboard-snapshot/",
        ".canon/learn/",
    ] {
        assert_eq!(
            gitignore.lines().filter(|l| l.trim() == line).count(),
            1,
            "{line} once in:\n{gitignore}"
        );
    }

    ok_commit(repo);
    assert_eq!(
        read(repo, ".gitignore"),
        gitignore,
        "a second run adds none"
    );
}

/// authoring.migrate.14 (review finding 12): a `.gitignore` that kept a
/// managed comment but lost its line gets only the line, directly under the
/// comment; no comment is written twice, and a second run changes nothing.
#[test]
fn authoring_migrate_14_a_kept_comment_gets_its_missing_line_and_no_second_comment() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    let full = read(repo, ".gitignore");
    let lost = full
        .replace(".canon/learn/\n", "")
        .replace(".canon/archive/kind=scenario/\n", "");
    assert_ne!(lost, full);
    write(repo, ".gitignore", &lost);
    commit_all(
        repo,
        "a gitignore that lost two lines and kept their comments",
    );

    ok_commit(repo);
    assert_eq!(
        read(repo, ".gitignore"),
        full,
        "the lines return under their own comments, byte for byte"
    );
    for comment in full.lines().filter(|line| line.starts_with('#')) {
        assert_eq!(
            read(repo, ".gitignore")
                .lines()
                .filter(|l| *l == comment)
                .count(),
            1,
            "{comment} once"
        );
    }

    ok_commit(repo);
    assert_eq!(
        read(repo, ".gitignore"),
        full,
        "a second run changes nothing"
    );
}

/// D6: the bare run previews (a digest, the effects, nothing written); the
/// commit needs the digest of the plan recomputed now, and a stale one writes
/// nothing; the 0.27 spelling is a usage error.
#[test]
fn migrate_previews_by_default_and_commits_only_the_previewed_plan() {
    let dir = old_repo();
    let repo = dir.path();
    let tree = || -> Vec<String> {
        files(repo, "")
            .into_iter()
            .filter(|f| !f.starts_with(".git/"))
            .collect()
    };
    let before = tree();

    let preview = canon(repo, &["migrate", "--json"]);
    assert_eq!(preview.status.code(), Some(0), "{}", text(&preview));
    let body: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(body["data"]["committed"], false, "{body}");
    assert!(
        body["data"]["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["action"] == "move"),
        "{body}"
    );
    let digest = body["data"]["planDigest"]
        .as_str()
        .expect("a preview carries a planDigest")
        .to_string();
    assert_eq!(
        serde_json::json!(step::argv(&body["meta"]["next"][0])),
        serde_json::json!([
            "migrate",
            "--commit",
            format!("--plan-digest={digest}"),
            "--json"
        ]),
        "{body}"
    );
    assert_eq!(tree(), before, "a preview writes nothing");

    let stale = canon(
        repo,
        &[
            "migrate",
            "--commit",
            "--plan-digest",
            &"0".repeat(64),
            "--json",
        ],
    );
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    let stale: serde_json::Value = serde_json::from_slice(&stale.stdout).unwrap();
    assert_eq!(stale["error"]["code"], "PLAN_STALE", "{stale}");
    assert_eq!(tree(), before, "a stale digest writes nothing");

    let committed = canon(
        repo,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    assert_eq!(committed.status.code(), Some(0), "{}", text(&committed));
    let committed: serde_json::Value = serde_json::from_slice(&committed.stdout).unwrap();
    assert_eq!(committed["data"]["committed"], true, "{committed}");
    assert!(
        repo.join(NEW_FEATURE).is_file() && !repo.join(OLD_FEATURE).exists(),
        "the plan moved the corpus"
    );

    for old in [&["--dry-run"][..], &["--commit"], &["--plan-digest", "abc"]] {
        let mut args = vec!["migrate"];
        args.extend_from_slice(old);
        assert_eq!(canon(repo, &args).status.code(), Some(2), "{old:?}");
    }
}

/// `canon migrate --commit --json` as `commit` applies it (the preview first, its digest second), with the extra environment `env`.
fn commit_json(repo: &Path, env: &[(&str, &str)]) -> (Output, serde_json::Value) {
    let preview = canon(repo, &["migrate"]);
    let stdout = String::from_utf8_lossy(&preview.stdout).into_owned();
    let digest = stdout
        .lines()
        .find_map(|line| line.strip_prefix("planDigest "))
        .and_then(|rest| rest.split(';').next())
        .unwrap_or_else(|| panic!("a plan digest: {}", text(&preview)))
        .to_string();
    let mut command = hermetic::canon();
    command
        .args(["migrate", "--commit", "--plan-digest", &digest, "--json"])
        .env("CANON_ACTOR", "canon")
        .current_dir(repo);
    for (key, value) in env {
        command.env(key, value);
    }
    let out = command.output().expect("spawn canon");
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("one JSON document ({e}): {}", text(&out)));
    (out, body)
}

/// atip.incomplete.10: `migrate` stopped after it began changing the repo is `MIGRATION_INCOMPLETE` (exit 1, not retryable) and its reason says where:
/// `STOPPED` while it moves (a temp file it cannot create), `PINS` while it pins the reviews (the debug seam `migrate-pins`, after the index was
/// rebuilt) and `INDEX` while it rebuilds the scenario index (a corpus the rebuild finds violations in, with the report in `data.index`). What it did
/// stays done, `meta.next` leads with `canon status`, and running it again finishes the rest.
#[test]
fn atip_incomplete_10_a_migrate_that_stopped_after_it_began_is_incomplete_with_the_reason_where_it_stopped()
 {
    // STOPPED: canon.yaml cannot be replaced (the repo root takes no new entry; skipped as root), after the corpus and the change moved (authoring.migrate.09).
    let dir = old_repo();
    let repo = dir.path();
    if let Some(blocked) = ReadOnlyRoot::new(repo) {
        let (out, body) = commit_json(repo, &[]);
        assert_eq!(out.status.code(), Some(1), "{body}");
        assert_eq!(
            (
                body["error"]["code"].as_str(),
                body["error"]["reason"].as_str(),
                body["error"]["retryable"].as_bool()
            ),
            (Some("MIGRATION_INCOMPLETE"), Some("STOPPED"), Some(false)),
            "{body}"
        );
        assert_eq!(
            serde_json::json!(step::argv(&body["meta"]["next"][0])),
            serde_json::json!(["status", "--json"]),
            "{body}"
        );
        assert!(repo.join(".canon/specs").is_dir(), "what moved stays moved");
        drop(blocked);
        let finished = commit(repo);
        assert_eq!(
            finished.status.code(),
            Some(0),
            "running it again finishes the rest: {}",
            text(&finished)
        );
    }

    // PINS: the reviews could not be pinned after the index was rebuilt (the seam).
    let other = old_repo();
    let repo = other.path();
    let (out, body) = commit_json(repo, &[("CANON_TEST_STOP_AT", "migrate-pins")]);
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some("MIGRATION_INCOMPLETE"), Some("PINS")),
        "{body}"
    );
    assert!(
        repo.join(".canon/specs").is_dir(),
        "the files moved and stay moved"
    );
    let finished = commit(repo);
    assert_eq!(
        finished.status.code(),
        Some(0),
        "running it again finishes the reviews: {}",
        text(&finished)
    );

    // INDEX: a corpus the index rebuild finds violations in, after the files moved.
    let third = old_repo();
    let repo = third.path();
    write(
        repo,
        "specs/features/kind=feature/area=cart/broken.feature",
        "Feature: cart broken\n\n  @cart.broken.01\n  Scenario: no provenance\n    Given a step\n",
    );
    commit_all(repo, "a corpus with a violation");
    let (out, body) = commit_json(repo, &[]);
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some("MIGRATION_INCOMPLETE"), Some("INDEX")),
        "{body}"
    );
    assert!(
        body["data"]["index"].is_object(),
        "the rebuild's report is in data.index: {body}"
    );
    assert!(
        repo.join(".canon/specs").is_dir(),
        "the files moved and stay moved"
    );
}

/// A repository of the current format holding one subject.
fn current_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    write(
        repo,
        "canon.yaml",
        &format!("{STORAGE}write:\n  promote: auto\n"),
    );
    write(repo, ".canon/format", "0.58\n");
    ok(
        repo,
        &[
            "subjects", "create", "--id", "cart", "--domain", "shop", "--title", "Cart",
        ],
    );
    dir
}

const CREATE_CHECKOUT: &[&str] = &[
    "subjects", "create", "--id", "checkout", "--domain", "shop", "--title", "Checkout",
];

#[test]
fn format_newer_01_a_read_a_write_the_gate_and_migrate_stop_at_it() {
    let dir = current_repo();
    let repo = dir.path();
    let records = files(repo, ".canon/ledger");
    // A newer version, text that is none, an empty file and bytes that are no text: none of them is a missing file.
    let markers: [&[u8]; 5] = [b"0.64\n", b"1.0\n", b"next\n", b"", b"\xff\xfe"];
    for marker in markers {
        std::fs::write(repo.join(".canon/format"), marker).unwrap();
        for args in [
            &["query", "--kind", "subject"][..],
            CREATE_CHECKOUT,
            &["gate", "check"],
            &["migrate"],
        ] {
            let out = canon(repo, &[args, &["--json"]].concat());
            let body: serde_json::Value = serde_json::from_slice(&out.stdout)
                .unwrap_or_else(|_| panic!("{marker:?} {args:?}: {}", text(&out)));
            assert!(!out.status.success(), "{marker:?} {args:?}: {body}");
            assert_eq!(
                body["error"]["code"], "MIGRATION_REQUIRED",
                "{marker:?} {args:?}: {body}"
            );
            assert!(
                text(&out).contains("upgrade canon"),
                "{marker:?} {args:?}: {}",
                text(&out)
            );
        }
        let kept = std::fs::read(repo.join(".canon/format")).unwrap();
        assert_eq!(kept, marker, "the marker is kept");
        assert_eq!(files(repo, ".canon/ledger"), records, "nothing was written");
    }
    // What needs no record still answers, and leaves the format as it is.
    write(repo, ".canon/format", "0.64\n");
    ok(repo, &["skills-install", "--harness", "claude"]);
    assert_eq!(read(repo, ".canon/format"), "0.64\n");
    ok(repo, &["schema", "query"]);
    ok(repo, &["context"]);
    // `canon init` in a folder below a repository writes into that folder, which the entry gate did not look at.
    write(repo, ".canon/format", "0.58\n");
    write(repo, "sub/.canon/format", "0.64\n");
    let out = canon(
        &repo.join("sub"),
        &["init", "--no-agents-md", "--no-policy", "--no-harness"],
    );
    assert!(!out.status.success(), "{}", text(&out));
    assert_eq!(read(repo, "sub/.canon/format"), "0.64\n");
}

#[test]
fn format_newer_02_the_current_an_older_and_a_missing_format_work_as_before() {
    let dir = current_repo();
    let repo = dir.path();
    for marker in [Some("0.58\n"), Some("0.9\n"), None] {
        match marker {
            Some(marker) => write(repo, ".canon/format", marker),
            None => std::fs::remove_file(repo.join(".canon/format")).unwrap(),
        }
        ok(repo, &["query", "--kind", "subject"]);
        let gate = canon(repo, &["gate", "check"]);
        assert_ne!(gate.status.code(), Some(2), "{marker:?}: {}", text(&gate));
    }
    ok(repo, CREATE_CHECKOUT);
}
