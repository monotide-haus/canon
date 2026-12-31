//! `canon migrate` and the 0.29 ledger layout (feature `ledger.migrate`,
//! scenarios 01-15; change `canon-0-30-ledger-naming`) through the real binary.
//!
//! Every test runs on its own copy of `tests/fixtures/ledger-0.29`: a repo tree
//! built by the 0.29 binary (project `root`, subject `demo`, changes `add-login`
//! and `tidy`, scenarios `auth.login.01..04`, 34 record files named by the 0.29
//! rule, three pre-0.23 reviews, a sqlite `.canon/hot.db`), stored without `.git`
//! and with its ignore file as `gitignore`. The copy gets a git repo and one commit.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::RowRekey;
use serde_json::{Value, json};
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// The fixture and the repo copies.

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ledger-0.29")
}

fn fixture_bytes(relative: &str) -> Vec<u8> {
    fs::read(fixture_dir().join(relative))
        .unwrap_or_else(|e| panic!("fixture file `{relative}`: {e}"))
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn files_under(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            files_under(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// The 0.29-named record files of the fixture, as repo-relative `/` paths: every `.json`
/// under a `kind=` directory of the ledger, its staging area and the archive.
fn fixture_record_files() -> Vec<String> {
    let root = fixture_dir();
    let mut all = Vec::new();
    files_under(&root.join(".canon/ledger"), &mut all);
    files_under(&root.join(".canon/archive"), &mut all);
    let mut out: Vec<String> = all
        .iter()
        .map(|p| {
            p.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .filter(|p| p.ends_with(".json") && p.contains("/kind="))
        .collect();
    out.sort();
    out
}

/// The fixture's record files per kind directory of the committed ledger (`evidence_record`
/// spelled `evidence`): what `query --kind <k> --all` must count after the move.
fn fixture_ledger_counts() -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for path in fixture_record_files() {
        let Some(rest) = path.strip_prefix(".canon/ledger/kind=") else {
            continue;
        };
        let kind = rest.split('/').next().unwrap();
        let kind = if kind == "evidence_record" {
            "evidence"
        } else {
            kind
        };
        *counts.entry(kind.to_string()).or_insert(0) += 1;
    }
    counts
}

type Snapshot = BTreeMap<PathBuf, Vec<u8>>;

/// A repo copy: the work tree, the `HOME` every spawn gets, and an optional local object store.
struct Repo {
    dir: TempDir,
    home: TempDir,
}

impl Repo {
    /// The 0.29 fixture, in a git repo with one commit.
    fn old() -> Self {
        let dir = TempDir::new().unwrap();
        copy_tree(&fixture_dir(), dir.path());
        fs::rename(dir.path().join("gitignore"), dir.path().join(".gitignore")).unwrap();
        let repo = Self {
            dir,
            home: TempDir::new().unwrap(),
        };
        repo.git(&["init", "-q"]);
        repo.commit_all("fixture");
        repo
    }

    /// An empty git repo.
    fn empty() -> Self {
        let repo = Self {
            dir: TempDir::new().unwrap(),
            home: TempDir::new().unwrap(),
        };
        repo.git(&["init", "-q"]);
        repo
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git_command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .args(["-c", "gc.auto=0", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.path())
            .env("HOME", self.home.path())
            .env("GIT_AUTHOR_NAME", "ln-tests")
            .env("GIT_AUTHOR_EMAIL", "ln-tests@example.com")
            .env("GIT_COMMITTER_NAME", "ln-tests")
            .env("GIT_COMMITTER_EMAIL", "ln-tests@example.com");
        command
    }

    fn git(&self, args: &[&str]) -> String {
        let out = self.git_command(args).output().expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn git_exit(&self, args: &[&str]) -> Option<i32> {
        self.git_command(args)
            .output()
            .expect("spawn git")
            .status
            .code()
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    fn status(&self) -> Vec<String> {
        self.git(&["status", "--porcelain"])
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = hermetic::canon();
        command
            .args(args)
            .current_dir(self.path())
            .env_remove("CANON_ROLE")
            .env("CANON_ACTOR", "ln-tests")
            .env("HOME", self.home.path());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("spawn canon binary")
    }

    /// `canon <args> --json`: the document on stdout and the process output.
    fn json(&self, args: &[&str]) -> (Value, Output) {
        let mut all = args.to_vec();
        all.push("--json");
        let out = self.run(&all);
        let doc = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "`canon {all:?}` printed no JSON document ({e}):\nstdout: {}\nstderr: {}",
                text(&out.stdout),
                text(&out.stderr)
            )
        });
        (doc, out)
    }

    /// Every file under the repo (`.git` excluded), `.canon/migrate-backup` too unless `skip_backup`.
    fn snapshot(&self, skip_backup: bool) -> Snapshot {
        let mut files = Vec::new();
        files_under(self.path(), &mut files);
        files
            .into_iter()
            .map(|p| p.strip_prefix(self.path()).unwrap().to_path_buf())
            .filter(|p| {
                !p.starts_with(".git") && (!skip_backup || !p.starts_with(".canon/migrate-backup"))
            })
            .map(|p| {
                let bytes = fs::read(self.path().join(&p)).unwrap();
                (p, bytes)
            })
            .collect()
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path().join(relative))
            .unwrap_or_else(|e| panic!("`{relative}`: {e}"))
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// The preview: the `canon migrate --json` document, which must be `ok` and write nothing itself.
    fn preview(&self) -> Value {
        let (doc, out) = self.json(&["migrate"]);
        assert!(
            out.status.success() && doc["ok"] == true,
            "the preview failed: {doc}"
        );
        assert_eq!(
            doc["data"]["committed"], false,
            "a bare run must not commit: {doc}"
        );
        doc
    }

    fn plan_digest(&self) -> String {
        self.preview()["data"]["planDigest"]
            .as_str()
            .expect("the preview prints a planDigest")
            .to_string()
    }

    /// The preview, then `--commit --plan-digest` with its digest; returns the commit's document.
    fn migrate(&self) -> Value {
        let digest = self.plan_digest();
        let (doc, out) = self.json(&["migrate", "--commit", "--plan-digest", &digest]);
        assert!(
            out.status.success() && doc["ok"] == true && doc["data"]["committed"] == true,
            "the commit failed: {doc}\n{}",
            text(&out.stderr)
        );
        doc
    }

    /// Moves the old keys of the policy into `lint`, as the person who approves the plan: until then no rule is graded.
    fn move_policy(&self) {
        for _ in 0..4 {
            self.commit_all("before the policy");
            let (preview, _) = self.json(&["migrate"]);
            let digest = preview["data"]["planDigest"]
                .as_str()
                .unwrap_or_else(|| panic!("no plan: {preview}"));
            let (doc, out) = self.json(&[
                "migrate",
                "--commit",
                "--plan-digest",
                digest,
                "--approver",
                "owner",
            ]);
            assert!(
                out.status.success() && doc["ok"] == true,
                "the policy did not move: {doc}\n{}",
                text(&out.stderr)
            );
            if preview["data"]["policy"].is_object() {
                return;
            }
        }
        panic!("the policy was never planned");
    }

    /// Runs the 0.58b format cutover pass after the 0.29 -> 0.30 structural migration pass.
    fn migrate_058b(&self) {
        // Temporarily stash `_staging` (the 0.29 fixture holds one staged divergence that
        // `ledger_migrate_06b` expects not to be promoted into committed counts).
        let staging = self.path().join(".canon/ledger/_staging");
        let stashed = self.path().join(".canon/_test_staging_stash");
        let had_staging = staging.exists();
        if had_staging {
            fs::rename(&staging, &stashed).unwrap();
        }
        self.commit_all("pass1");
        let (preview, out) = self.json(&["migrate"]);
        assert!(
            out.status.success() && preview["ok"] == true,
            "0.58b preview failed: {preview}"
        );
        if let Some(digest) = preview["data"]["planDigest"].as_str() {
            let (doc, out) = self.json(&["migrate", "--commit", "--plan-digest", digest]);
            assert!(
                out.status.success() && doc["ok"] == true,
                "0.58b commit failed: {doc}\n{}",
                text(&out.stderr)
            );
            // the records have format 0.58 now; the third run lays out their files
            self.commit_all("pass2");
            let (preview, _) = self.json(&["migrate"]);
            if let Some(digest) = preview["data"]["planDigest"].as_str() {
                let (doc, out) = self.json(&["migrate", "--commit", "--plan-digest", digest]);
                assert!(
                    out.status.success() && doc["ok"] == true,
                    "the layout stage failed: {doc}\n{}",
                    text(&out.stderr)
                );
            }
        }
        if had_staging {
            fs::rename(&stashed, &staging).unwrap();
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn combined(out: &Output) -> String {
    format!("{}{}", text(&out.stdout), text(&out.stderr))
}

fn sha256_hex(bytes: &[u8]) -> String {
    canon_model::sha256_hex(bytes)
}

/// The record's canonical form: compact, object keys sorted at every depth.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let members: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical(&map[k])
                    )
                })
                .collect();
            format!("{{{}}}", members.join(","))
        }
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        other => other.to_string(),
    }
}

/// The 0.30 digest of a record body: the first 8 hex of the sha256 of its canonical form.
fn digest8(body: &Value) -> String {
    sha256_hex(canonical(body).as_bytes())[..8].to_string()
}

fn changed(before: &Snapshot, after: &Snapshot) -> Vec<PathBuf> {
    // The repository write lock file (0.35) is local process state, made by the first commit and never restored: no part of the tree a revert gives back.
    before
        .keys()
        .chain(after.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|p| before.get(*p) != after.get(*p) && !p.ends_with("repo-write.lock"))
        .cloned()
        .collect()
}

fn is_sqlite_sidecar(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n == "hot.db-wal" || n == "hot.db-shm")
}

/// The tree is what `before` says, the sqlite file included. The `-wal`/`-shm` sidecars of the
/// sqlite file are left out here; `ledger_migrate_04b` pins them on their own.
fn assert_unchanged(before: &Snapshot, repo: &Repo, what: &str) {
    let after = repo.snapshot(false);
    let paths: Vec<PathBuf> = changed(before, &after)
        .into_iter()
        .filter(|p| !is_sqlite_sidecar(p))
        .collect();
    assert!(paths.is_empty(), "{what} changed the tree: {paths:?}");
}

/// Strict: every file, the sqlite sidecars too.
fn assert_unchanged_strictly(before: &Snapshot, repo: &Repo, what: &str) {
    let paths = changed(before, &repo.snapshot(false));
    assert!(paths.is_empty(), "{what} changed the tree: {paths:?}");
}

fn warnings(doc: &Value) -> Vec<String> {
    doc["meta"]["warnings"].as_array().map_or_default(|a| {
        a.iter()
            .filter_map(|w| w["message"].as_str().map(str::to_string))
            .collect()
    })
}

fn steps(doc: &Value) -> Vec<String> {
    doc["data"]["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|s| s.as_str().expect("a step is a string").to_string())
        .collect()
}

fn effects(doc: &Value) -> Vec<&Value> {
    doc["data"]["effects"]
        .as_array()
        .expect("effects")
        .iter()
        .collect()
}

fn effects_of<'a>(doc: &'a Value, action: &str) -> Vec<&'a Value> {
    effects(doc)
        .into_iter()
        .filter(|e| e["action"] == action)
        .collect()
}

fn violations(doc: &Value) -> Vec<(String, String)> {
    doc["data"]["violations"]
        .as_array()
        .expect("violations")
        .iter()
        .map(|v| {
            (
                v["class"].as_str().unwrap().to_string(),
                v["subject"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// A write the 0.29 layout refuses: not `ok`, not a success exit, code `LAYOUT_MIGRATION_REQUIRED`, the hint names `canon migrate`.
fn assert_old_layout_refusal(repo: &Repo, args: &[&str]) {
    let (doc, out) = repo.json(args);
    assert!(
        !out.status.success(),
        "`canon {args:?}` exited 0 in a 0.29 repo: {doc}"
    );
    assert_eq!(doc["ok"], false, "`canon {args:?}`: {doc}");
    assert_eq!(
        doc["error"]["code"], "LAYOUT_MIGRATION_REQUIRED",
        "`canon {args:?}`: {doc}"
    );
    let hint = doc["error"]["hint"]["text"].as_str().unwrap_or_default();
    assert!(
        hint.contains("canon migrate"),
        "`canon {args:?}` hint does not name `canon migrate`: {hint}"
    );
}

const EVIDENCE_ADD: [&str; 16] = [
    "evidence",
    "add",
    "--scenario",
    "auth.login.01",
    "--project",
    "root",
    "--actor",
    "a",
    "--role",
    "implementer",
    "--class",
    "test-run",
    "--ref",
    "r",
    "--verification",
    "faithful",
];

fn evidence_add(repo: &Repo) -> (Value, Output) {
    let mut args = EVIDENCE_ADD.to_vec();
    args.extend(["--summary", "s", "--override-reason", "x"]);
    repo.json(&args)
}

/// The migrated review file (by scenario id) as a JSON value, and its path.
fn review_of(repo: &Repo, scenario: &str) -> (PathBuf, Value) {
    let mut files = Vec::new();
    files_under(&repo.path().join(".canon/ledger/kind=review"), &mut files);
    let mut found: Vec<(PathBuf, Value)> = files
        .into_iter()
        .filter_map(|p| {
            let value: Value = serde_json::from_slice(&fs::read(&p).ok()?).ok()?;
            (value["scenario_id"] == scenario).then_some((p, value))
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "exactly one review file of {scenario}: {found:?}"
    );
    found.remove(0)
}

fn evidence_files(repo: &Repo, root: &str) -> Vec<(String, Value)> {
    records::record_files(&repo.path().join(root).join("kind=evidence"))
        .into_iter()
        .flat_map(|file| {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            records::records_in(&file)
                .into_iter()
                .map(move |body| (name.clone(), body))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// ledger.migrate.01

/// ledger.migrate.01 -- Then: `canon status`, `canon gate check` and `canon context` each
/// succeed in reading with no config error and warn that the layout is 0.29; `canon migrate
/// --json` is the first next step; no old-named file counts toward any verdict.
#[test]
fn ledger_migrate_01_read_commands_warn_and_point_at_migrate() {
    let repo = Repo::old();
    // In 0.58b, the admission gate refuses `status` and `gate check` on pre-0.58b repos with
    // MIGRATION_REQUIRED (never a CONFIG error) and points at `canon migrate`. `context` is
    // always allowed and warns about 0.29.
    for args in [vec!["status"], vec!["gate", "check"]] {
        let (doc, out) = repo.json(&args);
        assert_eq!(out.status.code(), Some(2), "`canon {args:?}` exit: {doc}");
        assert_eq!(doc["ok"], false, "`canon {args:?}`: {doc}");
        assert_eq!(
            doc["error"]["code"], "MIGRATION_REQUIRED",
            "`canon {args:?}`: {doc}"
        );
        let hint = doc["error"]["hint"]["text"].as_str().unwrap_or_default();
        assert!(
            hint.contains("canon migrate"),
            "`canon {args:?}` hint does not name `canon migrate`: {doc}"
        );
    }
    let (ctx_doc, ctx_out) = repo.json(&["context"]);
    assert_eq!(
        ctx_out.status.code(),
        Some(0),
        "`canon context` exit: {ctx_doc}"
    );
    assert_eq!(ctx_doc["ok"], true, "`canon context`: {ctx_doc}");
    assert!(
        warnings(&ctx_doc)
            .into_iter()
            .any(|w| w.contains("0.29") && w.contains("canon migrate")),
        "`canon context` does not warn about 0.29: {:?}",
        warnings(&ctx_doc)
    );
    for args in [["status"].as_slice(), ["gate", "check"].as_slice()] {
        let out = repo.run(args);
        let all = combined(&out);
        assert!(
            all.contains("MIGRATION_REQUIRED") && all.contains("canon migrate"),
            "`canon {args:?}` does not refuse with MIGRATION_REQUIRED: {all}"
        );
        assert!(
            !all.contains("CONFIG"),
            "`canon {args:?}` fails on configuration: {all}"
        );
    }
}

/// ledger.migrate.01 -- Then: no old-named file counts toward any verdict (in 0.58b, the admission
/// gate refuses `gate check` and `status` with `MIGRATION_REQUIRED` before reading pre-0.58b files).
#[test]
fn ledger_migrate_01b_no_old_named_file_counts_toward_a_verdict() {
    let repo = Repo::old();
    let (gate, out) = repo.json(&["gate", "check"]);
    assert_eq!(out.status.code(), Some(2), "{gate}");
    assert_eq!(gate["error"]["code"], "MIGRATION_REQUIRED", "{gate}");
    let (status, out) = repo.json(&["status"]);
    assert_eq!(out.status.code(), Some(2), "{status}");
    assert_eq!(status["error"]["code"], "MIGRATION_REQUIRED", "{status}");
}

// ---------------------------------------------------------------------------
// ledger.migrate.02

/// ledger.migrate.02 -- Then: `canon evidence add` is refused LAYOUT_MIGRATION_REQUIRED with the `canon migrate`
/// hint and the tree is byte-identical afterwards; no file in the new name appears beside the old ones.
#[test]
fn ledger_migrate_02_evidence_add_is_refused_and_writes_nothing() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    assert_old_layout_refusal(
        &repo,
        &EVIDENCE_ADD
            .iter()
            .copied()
            .chain(["--summary", "s", "--override-reason", "x"])
            .collect::<Vec<_>>(),
    );
    assert_unchanged(&before, &repo, "the refused `canon evidence add`");
    let after = repo.snapshot(false);
    assert!(
        after
            .keys()
            .all(|p| !p.to_string_lossy().contains("kind=evidence/")),
        "a file in the new name appeared: {:?}",
        after
            .keys()
            .filter(|p| p.to_string_lossy().contains("kind=evidence/"))
            .collect::<Vec<_>>()
    );
}

/// ledger.migrate.02 -- Then: refused with the same hint in the human form too.
#[test]
fn ledger_migrate_02b_the_human_refusal_names_the_code_and_the_hint() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    let mut args = EVIDENCE_ADD.to_vec();
    args.extend(["--summary", "s", "--override-reason", "x"]);
    let out = repo.run(&args);
    assert!(!out.status.success());
    let all = combined(&out);
    assert!(
        all.contains("LAYOUT_MIGRATION_REQUIRED") && all.contains("canon migrate"),
        "{all}"
    );
    assert_unchanged(&before, &repo, "the refused `canon evidence add`");
}

// ---------------------------------------------------------------------------
// ledger.migrate.03

/// ledger.migrate.03 -- Then: in a 0.30 ledger with one 0.29-named file, `canon gate check`
/// reports exactly that file as `old-layout` with the hint `canon migrate`; the 0.30 records
/// are not reported and the old file counts toward no verdict.
#[test]
fn ledger_migrate_03_one_old_named_file_is_reported_alone() {
    let repo = Repo::old();
    repo.migrate();
    repo.migrate_058b();
    repo.commit_all("migrated");
    let (clean, _) = repo.json(&["gate", "check"]);
    let baseline = violations(&clean);
    assert!(
        baseline.iter().all(|(class, _)| class != "old-layout"),
        "the migrated repo still reports old-layout files: {baseline:?}"
    );
    let findings_before =
        repo.json(&["query", "--kind", "finding", "--all"]).0["data"]["count"].clone();

    // One finding, copied under its 0.29 name, with a body that differs from the migrated one.
    let dir = repo.path().join(".canon/ledger/kind=finding");
    let source = records::record_files(&dir)
        .into_iter()
        .find(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("add-login_2_3_")
        })
        .expect("the migrated finding of round 2");
    let mut body: Value = serde_json::from_slice(&fs::read(source).unwrap()).unwrap();
    body["seq"] = json!(4);
    body["summary"] = json!("a finding only the 0.29 name holds");
    if body.get("digest").is_some() {
        body["digest"] = json!(canon_model::jcs::record_jcs_digest(&body).unwrap());
    }
    let old_name = "kind=finding/add-login__0002__0004__abcdef012345.json";
    repo.write(
        &format!(".canon/ledger/{old_name}"),
        &serde_json::to_string_pretty(&body).unwrap(),
    );

    let (gate, _) = repo.json(&["gate", "check"]);
    let found = violations(&gate);
    let old: Vec<_> = found
        .iter()
        .filter(|(class, _)| class == "old-layout")
        .collect();
    assert_eq!(
        old.len(),
        1,
        "exactly one old-layout violation expected: {found:?}"
    );
    assert_eq!(
        old[0].1, old_name,
        "the violation names another file: {found:?}"
    );
    let violation = gate["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["class"] == "old-layout")
        .unwrap();
    assert!(
        violation["message"]
            .as_str()
            .unwrap()
            .contains("canon migrate"),
        "the hint is missing: {violation}"
    );
    let rest: Vec<_> = found
        .iter()
        .filter(|(class, _)| class != "old-layout")
        .cloned()
        .collect();
    assert_eq!(
        rest, baseline,
        "the 0.30 records are reported, or a verdict moved"
    );
    assert_eq!(
        gate["meta"]["coverage"], clean["meta"]["coverage"],
        "the old file counts toward the coverage"
    );
    let findings_after =
        repo.json(&["query", "--kind", "finding", "--all"]).0["data"]["count"].clone();
    assert_eq!(
        findings_after, findings_before,
        "the old-named finding is counted"
    );
}

// ---------------------------------------------------------------------------
// ledger.migrate.04

/// ledger.migrate.04 -- Then: the bare preview lists the files to move (ledger, archive,
/// staging, overlay), the evidence bodies to rewrite with old key, digest and body hash, the
/// gitignore lines and the sqlite rows, with a plan digest; the working
/// tree, the sqlite file and canon.yaml are byte-identical afterwards.
#[test]
fn ledger_migrate_04_preview_lists_everything_and_writes_nothing() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    let doc = repo.preview();
    assert_unchanged(&before, &repo, "the preview");

    let digest = doc["data"]["planDigest"].as_str().unwrap();
    assert!(
        digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())),
        "planDigest: {digest}"
    );
    assert_eq!(
        repo.plan_digest(),
        digest,
        "the plan digest is not stable between two previews"
    );

    // Every 0.29-named record file moves, and the evidence ones say what they were.
    let moves: BTreeMap<String, String> = effects_of(&doc, "move")
        .into_iter()
        .map(|e| {
            (
                e["path"].as_str().unwrap().to_string(),
                e["detail"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let files = fixture_record_files();
    assert!(!files.is_empty(), "the fixture changed: {files:?}");
    for file in &files {
        assert!(
            moves.contains_key(file),
            "the preview does not list `{file}`; it lists {:?}",
            moves.keys().collect::<Vec<_>>()
        );
    }
    for (kind, label) in [
        ("kind=evidence_record", "evidence"),
        ("_staging/kind=divergence", "staged"),
        ("kind=porting.coverage", "overlay"),
        ("archive/kind=", "archive"),
    ] {
        assert!(
            moves.keys().any(|p| p.contains(kind)),
            "no {label} file in the preview"
        );
    }
    for file in files
        .iter()
        .filter(|f| f.contains("/kind=evidence_record/"))
    {
        let stem = Path::new(file)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let (key, digest12) = stem.split_once("__").unwrap();
        let hash = sha256_hex(&fixture_bytes(file));
        let want = format!("was key {key}, digest {digest12}, body sha256:{hash}");
        assert!(
            moves[file].contains(&want),
            "`{file}`: expected `{want}` in `{}`",
            moves[file]
        );
        assert!(
            moves[file].contains("`evidence`"),
            "`{file}`: the kind value change is not said: {}",
            moves[file]
        );
    }

    // The sqlite rows, canon.yaml, the gitignore.
    let rows: Vec<String> = effects_of(&doc, "rekey")
        .into_iter()
        .map(|e| e["record"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(rows.len(), 4, "{rows:?}");
    // the rows are re-keyed in the progress database after 0.51's first step moved it to `.canon/progress.db`
    for prefix in [
        "sqlite:progress.db:evidence_record:auth.login.04:",
        "sqlite:progress.db:run:01M5WJNYSXW7ZM26Q8ZJTF70C1:",
        "sqlite:progress.db:task:add-login#1:",
        "sqlite:progress.db:task:add-login#2:",
    ] {
        assert!(
            rows.iter().any(|r| r.starts_with(prefix)),
            "no row `{prefix}…` in {rows:?}"
        );
    }
    let rewrites: Vec<String> = effects_of(&doc, "rewrite")
        .into_iter()
        .map(|e| e["path"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(rewrites.contains(&".gitignore".to_string()), "{rewrites:?}");
    let all_steps = steps(&doc).join("\n");
    assert!(
        all_steps.contains("kind=evidence_record") && all_steps.contains("kind=evidence`"),
        "the gitignore line is not named: {all_steps}"
    );
    let ignore = effects_of(&doc, "rewrite")
        .into_iter()
        .find(|e| {
            e["path"] == ".gitignore"
                && e["detail"]
                    .as_str()
                    .is_some_and(|d| d.contains("kind=evidence_record"))
        })
        .expect("a .gitignore effect for the negation");
    assert!(
        ignore["detail"]
            .as_str()
            .unwrap()
            .contains("kind=evidence`"),
        "{ignore}"
    );

    // The human form ends with the digest and the way to act.
    let human = repo.run(&["migrate"]);
    assert!(human.status.success());
    let out = text(&human.stdout);
    let last = out.trim_end().lines().last().unwrap();
    assert_eq!(
        last,
        format!(
            "planDigest {digest}; nothing written. To act: canon migrate --commit --plan-digest={digest}"
        ),
        "{out}"
    );
    assert_unchanged(&before, &repo, "the human preview");
}

/// ledger.migrate.04 -- Then: the working tree is byte-identical afterwards, with no file
/// added beside the sqlite file (its `-wal`/`-shm` sidecars) by the preview or by a refused run.
#[test]
fn ledger_migrate_04b_preview_and_refusals_leave_no_sqlite_sidecar_files() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    repo.preview();
    assert_unchanged_strictly(&before, &repo, "the preview");
    let (doc, out) = repo.json(&["migrate", "--commit", "--plan-digest", &"a".repeat(64)]);
    assert!(!out.status.success(), "{doc}");
    assert_unchanged_strictly(&before, &repo, "the refused commit");
}

// ---------------------------------------------------------------------------
// ledger.migrate.05

fn assert_refused_naming(repo: &Repo, file: &str) {
    let before = repo.snapshot(false);
    let (doc, out) = repo.json(&["migrate"]);
    assert!(
        !out.status.success() && doc["ok"] == false,
        "the preview is not refused: {doc}"
    );
    assert!(
        doc["error"]["message"].as_str().unwrap().contains(file),
        "the refusal does not name `{file}`: {doc}"
    );
    assert_unchanged(&before, repo, "the refused preview");
    let (doc, out) = repo.json(&["migrate", "--commit", "--plan-digest", &"a".repeat(64)]);
    assert!(
        !out.status.success() && doc["ok"] == false,
        "the commit is not refused: {doc}"
    );
    assert!(
        doc["error"]["message"].as_str().unwrap().contains(file),
        "the commit's refusal does not name `{file}`: {doc}"
    );
    assert_unchanged(&before, repo, "the refused commit");
}

/// ledger.migrate.05 -- Then: a staged body that a committed record names as its `staging_id`
/// (an interrupted promote) is refused naming the staged file, and nothing is written.
#[test]
fn ledger_migrate_05_an_interrupted_promote_in_staging_refuses_the_plan() {
    let repo = Repo::old();
    let staged = ".canon/ledger/_staging/kind=divergence/area=auth/root__auth.login.02__0000000000__000002__f4af29d00335.json";
    let committed = ".canon/ledger/kind=divergence/area=auth/root__auth.login.01__0000000001__000001__f6895287e78a.json";
    // The staged file's name ends in the digest of its body; the committed divergence now names it.
    let mut body: Value = serde_json::from_str(&repo.read(committed)).unwrap();
    body["staging_id"] = json!("f4af29d00335");
    repo.write(
        committed,
        &format!("{}\n", serde_json::to_string_pretty(&body).unwrap()),
    );
    repo.commit_all("a promote that stopped halfway");
    assert_refused_naming(&repo, staged);
}

/// ledger.migrate.05 -- Then: an untracked file under a moved directory refuses the plan,
/// naming it, and nothing is written.
#[test]
fn ledger_migrate_05b_an_untracked_file_under_a_moved_directory_refuses_the_plan() {
    let repo = Repo::old();
    repo.write(".canon/ledger/kind=finding/stray.json", "{}\n");
    assert_refused_naming(&repo, ".canon/ledger/kind=finding/stray.json");
}

/// ledger.migrate.05 -- Then: a modified tracked file under a moved directory refuses the plan,
/// naming it, and nothing is written.
#[test]
fn ledger_migrate_05c_a_modified_tracked_file_under_a_moved_directory_refuses_the_plan() {
    let repo = Repo::old();
    let file = ".canon/ledger/kind=finding/add-login__0010__0001__52fa6e3ae5ae.json";
    let edited = format!("{}\n", repo.read(file));
    repo.write(file, &edited);
    assert_refused_naming(&repo, file);
}

// ---------------------------------------------------------------------------
// ledger.migrate.06

/// ledger.migrate.06 -- Then: committing the previewed plan moves the files with git, evidence
/// bodies carry `kind: evidence` and their recomputed digests and the
/// gitignore negation follows.
#[test]
fn ledger_migrate_06_commit_renames_with_git_and_rewrites_evidence_canon_yaml_and_gitignore() {
    let repo = Repo::old();
    let preview = repo.preview();
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let tracked: BTreeSet<String> = repo
        .git(&["ls-files"])
        .lines()
        .map(str::to_string)
        .collect();
    let (doc, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
    assert!(out.status.success() && doc["ok"] == true, "{doc}");
    assert_eq!(doc["data"]["planDigest"], digest.as_str());

    // Moved with git: every planned move of a tracked file is a rename in the index; an ignored file just moves.
    let status = repo.status();
    for effect in effects_of(&preview, "move") {
        let (from, to) = (
            effect["path"].as_str().unwrap(),
            effect["detail"]
                .as_str()
                .unwrap()
                .strip_prefix("to ")
                .unwrap()
                .split(';')
                .next()
                .unwrap(),
        );
        assert!(!repo.path().join(from).exists(), "`{from}` is still there");
        if tracked.contains(from) {
            let line = status
                .iter()
                .find(|l| l.contains(&format!("{from} -> {to}")));
            assert!(
                line.is_some_and(|l| l.starts_with('R')),
                "`{from}` -> `{to}` is no git rename; status:\n{}",
                status.join("\n")
            );
        } else if !from.contains("kind=scenario/") {
            // A derived scenario record is skipped: the index refresh the migrate runs first writes the 0.30 steps onto it, which supersedes it (0.30 `record-links`).
            assert!(
                repo.path().join(to).is_file(),
                "the untracked `{from}` did not arrive at `{to}`"
            );
        }
    }
    assert!(
        !repo
            .path()
            .join(".canon/ledger/kind=evidence_record")
            .exists()
            || fs::read_dir(repo.path().join(".canon/ledger/kind=evidence_record"))
                .unwrap()
                .next()
                .is_none(),
        "files are left under kind=evidence_record"
    );

    // Evidence bodies: kind `evidence`, and the 8-hex digest in the name is the body's.
    for root in [".canon/ledger", ".canon/archive"] {
        let found = evidence_files(&repo, root);
        assert_eq!(
            found.len(),
            if root == ".canon/ledger" { 6 } else { 2 },
            "{root}: {found:?}"
        );
        for (name, body) in found {
            assert_eq!(body["kind"], "evidence", "{root}/{name}");
            let stem = name.strip_suffix(".json").unwrap();
            assert_eq!(
                stem.rsplit_once('_').unwrap().1,
                digest8(&body),
                "{root}/{name}: the digest in the name is not the body's"
            );
            assert!(
                !stem.contains("__"),
                "{root}/{name}: still named by the 0.29 rule"
            );
        }
    }
    let ignore = repo.read(".gitignore");
    assert!(
        ignore.lines().any(|l| l == "!.canon/ledger/kind=evidence/")
            && !ignore.contains("evidence_record"),
        ".gitignore:\n{ignore}"
    );
}

/// ledger.migrate.06 -- Then: gate check, status and query give the same judgements and records
/// as before, apart from names, the kind name and the order of records sharing an `at`.
#[test]
fn ledger_migrate_06b_judgements_and_records_are_what_0_29_gave() {
    let repo = Repo::old();
    repo.migrate();
    repo.migrate_058b();
    repo.move_policy();

    let (gate, _) = repo.json(&["gate", "check"]);
    let found: BTreeSet<_> = violations(&gate).into_iter().collect();
    let expected: BTreeSet<_> = [
        ("uncovered-cell", "auth.login.01"),
        ("uncovered-cell", "auth.login"),
    ]
    .into_iter()
    .map(|(c, s)| (c.to_string(), s.to_string()))
    .collect();
    assert_eq!(found, expected, "the 0.29 gate said exactly these");
    let open_divergence = gate["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["subject"] == "auth.login.01")
        .unwrap();
    assert!(
        open_divergence["class"] == "uncovered-cell",
        "{open_divergence}"
    );
    let coverage = &gate["meta"]["coverage"];
    assert_eq!(
        (
            coverage["changes"].clone(),
            coverage["evidence"].clone(),
            coverage["scenarios"].clone(),
            coverage["subjects"].clone()
        ),
        (json!(2), json!(6), json!(4), json!(1)),
        "{coverage}"
    );
    assert!(
        warnings(&gate).iter().all(|w| !w.contains("0.29")),
        "the migrated repo still warns: {:?}",
        warnings(&gate)
    );

    let (status, out) = repo.json(&["status"]);
    assert!(out.status.success(), "{status}");
    let subjects = status["data"]["subjects"].as_array().unwrap();
    assert_eq!(subjects.len(), 1, "{subjects:?}");
    assert_eq!(
        (subjects[0]["id"].as_str(), subjects[0]["status"].as_str()),
        (Some("demo"), Some("proposed"))
    );
    let unowned: Vec<&str> = status["data"]["unowned"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    assert_eq!(
        unowned,
        [
            "auth.login.01",
            "auth.login.02",
            "auth.login.03",
            "auth.login.04"
        ]
    );

    // `query` counts what the fixture's files per kind say.
    for (kind, count) in fixture_ledger_counts() {
        if kind == "porting.coverage" {
            continue; // an overlay kind: no `query --kind`
        }
        let (query, out) = repo.json(&["query", "--kind", &kind, "--all"]);
        assert!(out.status.success(), "query {kind}: {query}");
        assert_eq!(query["data"]["count"], count, "query --kind {kind}");
        assert_eq!(
            query["data"]["records"].as_array().map(Vec::len),
            Some(count),
            "query --kind {kind}"
        );
    }
    // The order, kind by kind, against what 0.29 gave: the kinds it folded (key-ordered map) by their joined key, the
    // others (evidence, review, divergence, ...) by `at`. The fixture's `at` order differs from its name order for evidence
    // and review, and `at` ties only among scenarios (key-ordered), so the two orders cannot be confused.
    const KEY_ORDERED: [&str; 4] = ["change", "finding", "scenario", "subject"];
    let identity = |v: &Value| -> String {
        [
            "subject_id",
            "change_id",
            "scenario_id",
            "staging_id",
            "round",
            "seq",
        ]
        .iter()
        .filter_map(|f| v.get(*f))
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("/")
    };
    for kind in fixture_ledger_counts()
        .into_keys()
        .filter(|k| k != "porting.coverage")
    {
        let dir = if kind == "evidence" {
            "evidence_record"
        } else {
            kind.as_str()
        };
        let mut files: Vec<(String, chrono::DateTime<chrono::Utc>, String)> =
            fixture_record_files()
                .into_iter()
                .filter_map(|p| {
                    p.strip_prefix(&format!(".canon/ledger/kind={dir}/"))
                        .map(str::to_string)
                })
                .map(|name| {
                    let body: Value = serde_json::from_slice(&fixture_bytes(&format!(
                        ".canon/ledger/kind={dir}/{name}"
                    )))
                    .unwrap();
                    let at = body
                        .get("at")
                        .or_else(|| body["envelope"].get("at"))
                        .and_then(Value::as_str)
                        .unwrap()
                        .parse()
                        .unwrap();
                    let file = name.rsplit('/').next().unwrap();
                    let key = file.rsplit_once("__").unwrap().0.to_string();
                    (key, at, identity(&body))
                })
                .collect();
        if KEY_ORDERED.contains(&kind.as_str()) {
            files.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        } else {
            files.sort_by_key(|f| f.1);
        }
        let expected: Vec<String> = files.into_iter().map(|f| f.2).collect();
        let (query, _) = repo.json(&["query", "--kind", &kind, "--all"]);
        let got: Vec<String> = query["data"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(&identity)
            .collect();
        assert_eq!(
            got, expected,
            "`query --kind {kind}` order differs from 0.29's"
        );
    }
    let (evidence, _) = repo.json(&["query", "--kind", "evidence", "--all"]);
    let kinds: BTreeSet<&str> = evidence["data"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, BTreeSet::from(["evidence"]));
}

/// ledger.migrate.06 -- Then: the second run reports nothing to move.
#[test]
fn ledger_migrate_06c_a_second_run_has_nothing_to_move() {
    let repo = Repo::old();
    repo.migrate();
    let (doc, out) = repo.json(&["migrate"]);
    assert!(out.status.success() && doc["ok"] == true, "{doc}");
    assert!(
        effects_of(&doc, "move").is_empty(),
        "the second preview still moves files: {:?}",
        effects_of(&doc, "move")
    );
    assert!(
        effects_of(&doc, "rekey").is_empty(),
        "the second preview still re-keys rows"
    );
}

// ---------------------------------------------------------------------------
// ledger.migrate.07 and .13

fn pin_evidence_of_file(path: &str) -> Value {
    let value: Value = serde_json::from_slice(&fixture_bytes(path)).unwrap();
    value["pins"]["evidence"].clone()
}

/// ledger.migrate.07 -- Then: pre-0.23 reviews that pin evidence by 0.29 key and digest are
/// judged from the plan's record of the old world: the current one (02) is rewritten with 0.23
/// pins and counted; the stale one (03) stays and is still reported, as is the pre-0.15 one whose
/// commit is not here (04); the outcome line says "1 were pinned to evidence records".
#[test]
fn ledger_migrate_07_pre_0_23_reviews_keep_their_standing() {
    let repo = Repo::old();
    // The fixture: 02 pins the digest of its latest evidence, 03 an older one.
    assert_eq!(
        pin_evidence_of_file(
            ".canon/ledger/kind=review/area=auth/root__auth.login.02__1111111111111111111111111111111111111111__1c4b26b9031c.json"
        ),
        json!([{"key": "auth.login.02", "digest": "f778690a0216"}])
    );
    assert_eq!(
        pin_evidence_of_file(
            ".canon/ledger/kind=review/area=auth/root__auth.login.03__2222222222222222222222222222222222222222__d5d475c40d64.json"
        ),
        json!([{"key": "auth.login.03", "digest": "0d75c144dd76"}])
    );

    repo.migrate();

    // 02 (current): pinned to what its evidence says, no longer by key and digest.
    let (_, current) = review_of(&repo, "auth.login.02");
    assert!(
        current["pins"]["checks"].is_array(),
        "review 02 has no 0.23 pins: {current}"
    );
    assert!(
        current["pins"].get("evidence").is_none(),
        "review 02 still pins by key and digest: {current}"
    );
    // 03 (stale): left as it was, and the gate still reports it, alone.
    let (path, stale) = review_of(&repo, "auth.login.03");
    assert_eq!(
        fs::read(&path).unwrap(),
        fixture_bytes(
            ".canon/ledger/kind=review/area=auth/root__auth.login.03__2222222222222222222222222222222222222222__d5d475c40d64.json"
        ),
        "review 03 was rewritten"
    );
    assert_eq!(
        stale["pins"]["evidence"],
        json!([{"key": "auth.login.03", "digest": "0d75c144dd76"}])
    );
    // The 0.23-pinned and the change reviews are untouched by pass 1.
    let (path, _) = review_of(&repo, "auth.login.01");
    assert_eq!(
        fs::read(path).unwrap(),
        fixture_bytes(
            ".canon/ledger/kind=review/area=auth/root__auth.login.01__78c4ae0b565453a98ac671ab231ac18ea07db208__83a30eec3002.json"
        )
    );
    repo.migrate_058b();
    repo.move_policy();
    let (gate, _) = repo.json(&["gate", "check"]);
    let advisory = gate["data"]["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "unmigrated_review")
        .expect("the stale review is still reported");
    let message = advisory["message"].as_str().unwrap();
    assert!(
        message.contains("auth.login.03")
            && message.contains("auth.login.04")
            && !message.contains("auth.login.02"),
        "{message}"
    );
}

/// ledger.migrate.13 -- Then: the stale pre-0.23 review is left as it is and still stale, and
/// so is the one that cannot be checked (its commit is not in the repository); the run lists both.
#[test]
fn ledger_migrate_13_stale_and_uncheckable_reviews_are_left_and_listed() {
    let repo = Repo::old();
    let done = repo.migrate();
    let left = done["data"]["leftReviews"]
        .as_array()
        .expect("the run lists the reviews it leaves");
    let reason_of = |id: &str| {
        left.iter()
            .find(|r| r["scenarioId"] == id)
            .and_then(|r| r["reason"].as_str())
    };
    assert_eq!(reason_of("auth.login.04"), Some("cannot-check"), "{done}");
    assert!(reason_of("auth.login.03").is_some(), "{done}");
    // 04: pre-0.15, no pins at all, its commit is not here. 03: stale. Both byte-identical after pass 1.
    for (id, fixture) in [
        (
            "auth.login.04",
            ".canon/ledger/kind=review/area=auth/root__auth.login.04__3333333333333333333333333333333333333333__ed582aaa9491.json",
        ),
        (
            "auth.login.03",
            ".canon/ledger/kind=review/area=auth/root__auth.login.03__2222222222222222222222222222222222222222__d5d475c40d64.json",
        ),
    ] {
        let (path, _) = review_of(&repo, id);
        assert_eq!(
            fs::read(path).unwrap(),
            fixture_bytes(fixture),
            "{id} was rewritten"
        );
    }
    repo.migrate_058b();
    repo.move_policy();
    let (gate, _) = repo.json(&["gate", "check"]);
    let advisory = gate["data"]["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "unmigrated_review")
        .expect("the left reviews are reported");
    let message = advisory["message"].as_str().unwrap();
    assert!(
        message.contains("auth.login.03") && message.contains("auth.login.04"),
        "{advisory}"
    );
}

// ---------------------------------------------------------------------------
// ledger.migrate.08

/// ledger.migrate.08 -- Then: `migrate --commit` with a digest that is not the preview's is
/// refused PLAN_STALE and the tree, the sqlite file and the config are unchanged.
#[test]
fn ledger_migrate_08_another_digest_is_refused_plan_changed() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    for wrong in ["a".repeat(64), "0".repeat(64)] {
        let (doc, out) = repo.json(&["migrate", "--commit", "--plan-digest", &wrong]);
        assert!(!out.status.success() && doc["ok"] == false, "{doc}");
        assert_eq!(doc["error"]["code"], "PLAN_STALE", "{doc}");
        assert_unchanged(&before, &repo, "the refused commit");
    }
    assert_eq!(
        repo.snapshot(false).get(Path::new(".canon/hot.db")),
        before.get(Path::new(".canon/hot.db"))
    );
    assert_eq!(
        repo.snapshot(false).get(Path::new("canon.yaml")),
        before.get(Path::new("canon.yaml"))
    );
    assert!(repo.status().is_empty(), "git status: {:?}", repo.status());
}

// ---------------------------------------------------------------------------
// ledger.migrate.09

/// ledger.migrate.09 -- Then: after the move is reverted from its backup the tree and the sqlite
/// file are byte-identical to before the migration, and the git index is restored.
#[test]
fn ledger_migrate_09_revert_restores_the_tree_the_sqlite_file_and_the_index() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    repo.migrate();
    assert_ne!(repo.snapshot(true), before, "the migration changed nothing");

    // The preview writes nothing; the revert acts on its digest.
    let migrated = repo.snapshot(false);
    let (preview, out) = repo.json(&["migrate-revert"]);
    assert!(
        out.status.success() && preview["ok"] == true && preview["data"]["committed"] == false,
        "{preview}"
    );
    assert_unchanged(&migrated, &repo, "the revert preview");
    let digest = preview["data"]["planDigest"]
        .as_str()
        .expect("the revert preview prints a planDigest")
        .to_string();
    let (done, out) = repo.json(&["migrate-revert", "--commit", "--plan-digest", &digest]);
    assert!(
        out.status.success() && done["ok"] == true && done["data"]["committed"] == true,
        "{done}"
    );

    let after = repo.snapshot(true);
    assert_eq!(
        changed(&before, &after),
        Vec::<PathBuf>::new(),
        "the tree differs from before the migration"
    );
    assert_eq!(
        after.get(Path::new(".canon/hot.db")),
        before.get(Path::new(".canon/hot.db")),
        "the sqlite file differs"
    );
    // The backup the migration made is left over but ignored (git shows nothing); the index is what it was.
    // The repository write lock file (0.35) is local process state the first commit made in this 0.29 repo, whose restored `.gitignore` has no line for it.
    assert_eq!(
        repo.status()
            .into_iter()
            .filter(|line| !line.ends_with(".canon/repo-write.lock"))
            .collect::<Vec<_>>(),
        Vec::<String>::new(),
        "git status after the revert"
    );
    assert!(
        repo.path().join(".canon/migrate-backup").is_dir(),
        "the revert removed the backup"
    );
    // And the repo reads as pre-0.58b / 0.29 again.
    let (gate, out) = repo.json(&["gate", "check"]);
    assert_eq!(out.status.code(), Some(2), "{gate}");
    assert_eq!(gate["error"]["code"], "MIGRATION_REQUIRED", "{gate}");
}

/// ledger.migrate.09 -- Then: `--backup <DIR>` names the backup to restore; a revert with no
/// backup is refused and writes nothing.
#[test]
fn ledger_migrate_09b_revert_from_a_named_backup_and_without_one() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    let (doc, out) = repo.json(&["migrate-revert"]);
    assert!(
        !out.status.success() && doc["ok"] == false,
        "a revert with nothing to restore is not refused: {doc}"
    );
    assert_unchanged(&before, &repo, "the refused revert");

    let done = repo.migrate();
    let backup = done["data"]["backupDir"]
        .as_str()
        .expect("the commit names its backup directory")
        .to_string();
    let (preview, out) = repo.json(&["migrate-revert", "--backup", &backup]);
    assert!(out.status.success() && preview["ok"] == true, "{preview}");
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let (done, out) = repo.json(&[
        "migrate-revert",
        "--backup",
        &backup,
        "--commit",
        "--plan-digest",
        &digest,
    ]);
    assert!(out.status.success() && done["ok"] == true, "{done}");
    assert_eq!(
        changed(&before, &repo.snapshot(true)),
        Vec::<PathBuf>::new()
    );
}

// ---------------------------------------------------------------------------
// ledger.migrate.10

/// ledger.migrate.10 -- Then: each sqlite row has its 0.30 key and its kind spelled `evidence`
/// (an 8-hex digest, the body's), the run's and the tasks' ids are the 0.30 ones.
#[test]
fn ledger_migrate_10_sqlite_rows_take_their_0_30_keys() {
    let repo = Repo::old();
    let preview = repo.preview();
    let planned: Vec<String> = effects_of(&preview, "rekey")
        .into_iter()
        .map(|e| {
            format!(
                "{} {}",
                e["record"].as_str().unwrap(),
                e["detail"].as_str().unwrap()
            )
        })
        .collect();
    repo.migrate();

    let rows = SqliteTier::connect_for_read(&repo.path().join(".canon/progress.db"))
        .unwrap()
        .all_rows()
        .unwrap();
    let keys: BTreeSet<(String, String)> = rows
        .iter()
        .map(|r| (r.kind.clone(), r.id.clone()))
        .collect();
    let expected: BTreeSet<(String, String)> = [
        ("evidence", "root_scenario_auth.login.04"),
        ("run", "01m5wjnysxw7zm26q8zjtf70c1"),
        ("task", "add-login+231"),
        ("task", "add-login+232"),
    ]
    .into_iter()
    .map(|(k, i)| (k.to_string(), i.to_string()))
    .collect();
    assert_eq!(
        keys, expected,
        "the rows after the move; the plan said {planned:?}"
    );
    for row in &rows {
        assert_eq!(
            row.digest.len(),
            8,
            "{}:{} keeps a 12-hex digest",
            row.kind,
            row.id
        );
        assert_eq!(
            row.digest,
            digest8(&row.body),
            "{}:{}: the digest is not the body's",
            row.kind,
            row.id
        );
        assert!(
            planned
                .iter()
                .any(|p| p.ends_with(&format!("to {}:{}:{}", row.kind, row.id, row.digest))),
            "{}:{}:{} is not the key the preview named: {planned:?}",
            row.kind,
            row.id,
            row.digest
        );
    }
    let evidence = rows.iter().find(|r| r.kind == "evidence").unwrap();
    assert_eq!(evidence.body["kind"], "evidence");
}

/// Another row takes `target` with other JSON: the `add-login#2` task row is moved there.
fn hold_key_with_other_json(repo: &Repo, target: (String, String, String)) {
    let tier = SqliteTier::connect(&repo.path().join(".canon/hot.db")).unwrap();
    let task = tier
        .all_rows()
        .unwrap()
        .into_iter()
        .find(|r| r.kind == "task" && r.id == "add-login#2")
        .unwrap();
    tier.rekey(&[RowRekey {
        from: (task.kind, task.id, task.digest),
        to: target,
        body: json!({"kind": "evidence", "held": "by another row"}),
    }])
    .unwrap();
    tier.checkpoint().unwrap();
}

/// ledger.migrate.10 -- Then: a plan's key that another row holds with other JSON refuses the
/// whole run: nothing changes (tree and sqlite file byte-identical), also for a commit with the
/// digest the earlier preview printed.
#[test]
fn ledger_migrate_10b_a_row_holding_a_planned_key_with_other_json_refuses_the_run() {
    let repo = Repo::old();
    let stale = repo.plan_digest();
    let preview = repo.preview();
    let planned = effects_of(&preview, "rekey")
        .into_iter()
        .find(|e| {
            e["record"]
                .as_str()
                .is_some_and(|r| r.starts_with("sqlite:progress.db:evidence_record:auth.login.04:"))
        })
        .expect("the evidence row's re-key");
    let target: Vec<&str> = planned["detail"]
        .as_str()
        .unwrap()
        .strip_prefix("to ")
        .unwrap()
        .split(':')
        .collect();
    let target = (
        target[0].to_string(),
        target[1].to_string(),
        target[2].to_string(),
    );
    hold_key_with_other_json(&repo, target);
    let before = repo.snapshot(false);
    let (doc, out) = repo.json(&["migrate"]);
    assert!(
        !out.status.success() && doc["ok"] == false,
        "the preview is not refused: {doc}"
    );
    assert_unchanged(&before, &repo, "the refused preview");
    let (doc, out) = repo.json(&["migrate", "--commit", "--plan-digest", &stale]);
    assert!(
        !out.status.success() && doc["ok"] == false,
        "the commit is not refused: {doc}"
    );
    assert_unchanged(&before, &repo, "the refused commit");
    assert!(repo.status().is_empty(), "git status: {:?}", repo.status());
}

// ---------------------------------------------------------------------------
// ledger.migrate.11

/// ledger.migrate.11 -- Then: after the move, evidence recorded by `canon evidence add` lands in
/// `kind=evidence/`, the file is not ignored and `git status` lists it.
#[test]
fn ledger_migrate_11_evidence_written_after_the_move_shows_up_in_git_status() {
    let repo = Repo::old();
    repo.migrate();
    repo.migrate_058b();
    repo.commit_all("migrated");
    let (doc, out) = evidence_add(&repo);
    assert!(out.status.success() && doc["ok"] == true, "{doc}");
    let committed = doc["data"]["records"][0]["committed"]
        .as_str()
        .expect("the committed path")
        .to_string();
    let name = committed
        .strip_prefix("kind=evidence/month=")
        .unwrap_or_else(|| panic!("the record is not under kind=evidence/: {committed}"));
    let stem = name.strip_suffix(".jsonl").unwrap();
    let (_, digest) = stem.rsplit_once('_').unwrap();
    assert_eq!(digest.len(), 8, "{committed}");

    let path = format!(".canon/ledger/{committed}");
    assert!(repo.path().join(&path).is_file());
    assert_eq!(
        repo.git_exit(&["check-ignore", "-q", &path]),
        Some(1),
        "`git check-ignore` says {path} is ignored"
    );
    // each file, not the month's new folder alone
    let status = repo.git(&["status", "--porcelain", "--untracked-files=all"]);
    let status: Vec<&str> = status.lines().collect();
    assert!(
        status.contains(&format!("?? {path}").as_str()),
        "`git status --porcelain` does not list {path}:\n{}",
        status.join("\n")
    );
    let body: Value = serde_json::from_str(&repo.read(&path)).unwrap();
    assert_eq!(body["kind"], "evidence");
    assert_eq!(body["scenario_id"], "auth.login.01");
    let bytes = fs::read(repo.path().join(&path)).unwrap();
    assert_eq!(digest, &canon_model::sha256_hex(&bytes)[..8]);
}

// ---------------------------------------------------------------------------
// ledger.migrate.12

/// ledger.migrate.12 -- Then: canon itself never writes the 0.29 key: not `canon init`, not
/// `canon migrate`, not `canon evidence add` on a migrated repo.
#[test]
fn ledger_migrate_12b_canon_never_writes_the_old_key() {
    // `canon init` in an empty repo.
    let fresh = Repo::empty();
    let (doc, out) = fresh.json(&["init"]);
    assert!(out.status.success() && doc["ok"] == true, "{doc}");
    for (path, bytes) in fresh.snapshot(false) {
        assert!(
            !text(&bytes).contains("evidence_record"),
            "`canon init` wrote `evidence_record` into {}",
            path.display()
        );
    }

    // `canon migrate` and then `canon evidence add` on the fixture.
    let repo = Repo::old();
    repo.migrate();
    repo.migrate_058b();
    repo.commit_all("migrated");
    let (add, out) = evidence_add(&repo);
    assert!(out.status.success() && add["ok"] == true, "{add}");
    for file in ["canon.yaml", ".gitignore"] {
        assert!(
            !repo.read(file).contains("evidence_record"),
            "{file} names `evidence_record` after migrate and evidence add:\n{}",
            repo.read(file)
        );
    }
    let new_evidence = add["data"]["records"][0]["committed"].as_str().unwrap();
    assert!(
        !repo
            .read(&format!(".canon/ledger/{new_evidence}"))
            .contains("evidence_record")
    );
}

// ---------------------------------------------------------------------------
// ledger.migrate.14 / .15

/// ledger.migrate.14 -- Then: `canon scenario new` and `canon feature new` are each refused
/// LAYOUT_MIGRATION_REQUIRED with the `canon migrate` hint and write no file.
#[test]
fn ledger_migrate_14_scenario_and_feature_authoring_is_refused() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    assert_old_layout_refusal(
        &repo,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.05",
            "--title",
            "A fifth login",
        ],
    );
    assert_unchanged(&before, &repo, "the refused `canon scenario new`");
    assert_old_layout_refusal(
        &repo,
        &[
            "features",
            "create",
            "--id",
            "auth.signup",
            "--title",
            "Sign up",
        ],
    );
    assert_unchanged(&before, &repo, "the refused `canon feature new`");
    assert!(repo.status().is_empty(), "git status: {:?}", repo.status());
}

/// ledger.migrate.15 -- Then: `canon divergence add` and `canon gate promote` are each refused
/// LAYOUT_MIGRATION_REQUIRED with the `canon migrate` hint and stage or commit nothing.
#[test]
fn ledger_migrate_15_divergence_writes_and_promotion_are_refused() {
    let repo = Repo::old();
    let before = repo.snapshot(false);
    assert_old_layout_refusal(
        &repo,
        &[
            "divergences",
            "add",
            "auth.login.01",
            "--actor",
            "r",
            "--role",
            "reviewer",
        ],
    );
    assert_unchanged(&before, &repo, "the refused `canon divergence add`");
    assert_old_layout_refusal(&repo, &["gate", "promote"]);
    assert_unchanged(&before, &repo, "the refused `canon gate promote`");
    // The staged divergence is still staged, the committed one untouched.
    assert!(repo.path().join(".canon/ledger/_staging/kind=divergence/area=auth/root__auth.login.02__0000000000__000002__f4af29d00335.json").is_file());
    assert!(repo.status().is_empty(), "git status: {:?}", repo.status());
}

/// authoring.migrate.22 (the 0.29 fixture) -- one `canon migrate --commit` renames the ledger and rewrites the 0.30
/// briefs: no comment is left, the unapproved briefs stay unapproved, and the review of the `tidy` chore, pinned to the
/// old brief digest, is a new version pinned to the new one.
#[test]
fn ledger_migrate_16_one_run_renames_the_ledger_and_rewrites_the_briefs() {
    let repo = Repo::old();
    let old_tidy = repo.read(".canon/changes/tidy/brief.md");
    assert!(
        old_tidy.contains("<!-- canon:kind chore -->")
            && repo
                .read(".canon/changes/add-login/brief.md")
                .contains("canon:section")
    );
    repo.migrate();
    for change in ["add-login", "tidy"] {
        let text = repo.read(&format!(".canon/changes/{change}/brief.md"));
        assert!(
            !text.contains("<!--") && canon_ingest::brief::parse(&text).old_format.is_none(),
            "{change}: {text}"
        );
    }
    assert!(
        repo.read(".canon/changes/tidy/brief.md")
            .starts_with("---\nkind: chore\n---\n\n# ")
    );
    // 0.62: the new pin is of the rewrite's contract; the old one was of the whole file.
    let new_digest = canon_model::SpecDigest::of(
        canon_ingest::contract::canonical(&canon_ingest::contract::contract(
            &repo.read(".canon/changes/tidy/brief.md"),
            &[],
        ))
        .as_bytes(),
    );
    let old_digest = canon_model::SpecDigest::of(
        canon_ingest::markdown::without_field(&old_tidy, "Approved:").as_bytes(),
    );
    let reviews = repo
        .snapshot(true)
        .into_iter()
        .filter(|(p, _)| {
            p.starts_with(".canon/ledger/kind=review")
                && p.to_string_lossy().contains("change_tidy")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        reviews.len(),
        1,
        "one version of the chore review in the ledger: {:?}",
        reviews.iter().map(|r| &r.0).collect::<Vec<_>>()
    );
    let body = String::from_utf8_lossy(&reviews[0].1).to_string();
    assert!(
        body.contains(new_digest.as_str()) && !body.contains(old_digest.as_str()),
        "{body}"
    );
    assert!(
        repo.snapshot(true)
            .keys()
            .any(|p| p.starts_with(".canon/archive/kind=review")
                && p.to_string_lossy().contains("change_tidy")),
        "the old version is archived"
    );
    let (again, _) = repo.json(&["migrate"]);
    assert!(
        effects_of(&again, "rewrite")
            .iter()
            .all(|e| !e["path"].as_str().is_some_and(|p| p.ends_with("brief.md"))),
        "a second run has no brief to rewrite: {:?}",
        effects_of(&again, "rewrite")
    );
}
