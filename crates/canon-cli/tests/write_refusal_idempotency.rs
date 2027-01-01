//! T12 (0.28 D6, D7): refusals write nothing, idempotent writes are no-ops the
//! second time, and `--dry-run` refuses like the real run.
//!
//! - [`REFUSALS`]: one recipe per write/destructive leaf, a refusal the leaf
//!   itself decides after parsing (an id or file that does not exist, a
//!   precondition that is unmet, an invalid value the runtime checks). Run on
//!   a copy of the fixture it exits with the recipe's code, and the whole tree
//!   (`.git` and the derived record index excluded) and `git status --porcelain` are as they were. A table
//!   row is required for every write leaf of the spec;
//! - no refusal refreshes the scenario index (`canon-0-35-read-writes`): on the
//!   fixture, whose index is stale, every recipe leaves the index's own
//!   records as they were, and an accepted call is shown to refresh them;
//! - every write leaf that needs canon state, pointed at a directory without
//!   `canon.yaml`, exits 2 `CONFIG_REQUIRED` and writes nothing, in either
//!   directory;
//! - every leaf with `--dry-run`: its recipe plus `--dry-run` refuses with the
//!   same exit and `error.code` and writes nothing;
//! - every leaf declared `replay-safe` or `content-keyed` runs its example
//!   twice and the second run changes nothing (and, when the report says
//!   `unchanged`, says true; a replay-safe or content-keyed leaf must say `unchanged` (in `data`, or in `meta.x-canon` for a stored record), a destructive
//!   leaf's preview excepted); a `once` leaf refuses the second run. The state
//!   a leaf needs is built here; what cannot be built is listed in
//!   [`IDEMPOTENCY_NEEDS_STATE`] and checked to be honest. `appends` leaves
//!   (`demo review`, `dispatch begin`, `divergence accept|defer|resolve`) add
//!   a record per run by contract: there is nothing to hold them to.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::SystemTime;

use canon_cli::cli_error::all_codes;
use canon_cli::context::needs_config;
use canon_store::git_tier::FileStamp;
use harness::*;
use serde_json::Value;
use tempfile::TempDir;

/// What a recipe sets up in the copy of the fixture before it runs.
enum Setup {
    File(&'static str, &'static str),
    /// A directory where the leaf expects a file.
    Dir(&'static str),
    Remove(&'static str),
}

/// A recipe's command line, without `canon` and without `--json`. `@empty` is
/// a fresh empty directory and `@missing` a path that does not exist, both
/// outside the repo.
enum Argv {
    Lit(&'static [&'static str]),
    /// The leaf's first example (so the recipe follows the spec), then these.
    Example(&'static [&'static str]),
}

struct Row {
    leaf: &'static str,
    argv: Argv,
    setup: &'static [Setup],
    code: &'static str,
    exit: i32,
}

const fn lit(leaf: &'static str, argv: &'static [&'static str], code: &'static str) -> Row {
    Row {
        leaf,
        argv: Argv::Lit(argv),
        setup: &[],
        code,
        exit: 2,
    }
}

const fn example(leaf: &'static str, extra: &'static [&'static str], code: &'static str) -> Row {
    Row {
        leaf,
        argv: Argv::Example(extra),
        setup: &[],
        code,
        exit: 2,
    }
}

impl Row {
    const fn setup(mut self, setup: &'static [Setup]) -> Self {
        self.setup = setup;
        self
    }
}

/// A `canon.yaml` that does not parse: every leaf that reads the config refuses it.
const BROKEN_CONFIG: &[Setup] = &[Setup::File("canon.yaml", "storage: [\n")];
const HOOKS_JSON_IS_A_DIRECTORY: &[Setup] = &[Setup::Dir(".codex/hooks.json")];
const NO_POLICY: &[Setup] = &[Setup::Remove(".canon/policy.yaml")];
const FEATURE: &str = ".canon/specs/kind=feature/area=auth/login.feature";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Every write and destructive leaf with a refusal it decides itself. A
/// `USAGE` row would be a leaf with nothing else to refuse; there is none.
#[rustfmt::skip]
const REFUSALS: &[Row] = &[
    lit("artifacts prune", &["artifacts", "prune", "--commit", "--plan-digest", "bogus"], "PLAN_STALE"),
    lit("artifacts store", &["artifacts", "store"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("briefs approve", &["briefs", "approve", "no-such-change", "--approver", "alice", "--note", "ok"], "BRIEF_NOT_FOUND"),
    lit("briefs attribute", &["briefs", "attribute", "no-such-change", "--actor", "planner", "--session", "s1"], "BRIEF_NOT_FOUND"),
    lit("changes defer", &["changes", "defer", "no-such-change", "--reason", "later", "--ref", "chat", "--approver", "alice"], "CHANGE_NOT_FOUND"),
    lit("changes drop", &["changes", "drop", "no-such-change", "--reason", "never", "--ref", "chat", "--approver", "alice"], "CHANGE_NOT_FOUND"),
    lit("changes link", &["changes", "link", "no-such-change", "--url", "https://github.com/acme/widget/pull/57", "--actor", "impl-1", "--session", "s1"], "CHANGE_NOT_FOUND"),
    lit("changes unlink", &["changes", "unlink", "no-such-change", "--url", "https://github.com/acme/widget/pull/57", "--actor", "impl-1", "--session", "s1"], "CHANGE_NOT_FOUND"),
    lit("texts put", &["texts", "put", "canon.yaml", "--content", "storage: { mode: local }", "--expected", "none", "--actor", "impl-1", "--session", "s1"], "TEXT_CONFLICT"),
    lit("files put", &["files", "put", "receipt.json", "--parent", "no-such-change", "--file", "canon.yaml"], "CHANGE_NOT_FOUND"),
    lit("changes create", &["changes", "create", "--actor", "test-author", "--session", "test-author-session", "--id", "add-login", "--subject", "demo", "--title", "Again"], "CHANGE_EXISTS"),
    lit("changes reopen", &["changes", "reopen", "no-such-change", "--reason", "now", "--approver", "alice"], "CHANGE_NOT_FOUND"),
    lit("ci-runs add", &["ci-runs", "add", "--report", "junit:missing.xml"], "EVIDENCE_BINDING_NOT_FOUND"),
    lit("scenarios retire", &["scenarios", "retire", "no.such.01", "--reason", "never", "--approver", "alice"], "SCENARIO_NOT_FOUND"),
    lit("scenarios supersede", &["scenarios", "supersede", "no.such.01", "--by", "auth.login.01", "--reason", "replaced", "--approver", "alice"], "SCENARIO_NOT_FOUND"),
    lit("scenarios amend", &["scenarios", "amend", "no.such.01", "--reason", "corrected approver", "--approver", "alice"], "SCENARIO_NOT_FOUND"),
    lit("context-packs create", &["context-packs", "create", "--manifest", "missing.json"], "CONTEXT_INPUT_NOT_FOUND"),
    lit("dashboard", &["dashboard", "--repo", "@missing"], "REPO_INVALID"),
    lit("demo-init", &["demo-init", "--repo", "canon.yaml"], "WRITE_INVALID"),
    lit("demo-review", &["demo-review", "--repo", "@empty"], "DEMO_REQUIRED"),
    lit("runs create", &["runs", "create", "--regime", "implementer/my-repo/api/abcdef012345", "--role", "implementer", "--task", "add-login#1"], "TASK_NOT_FOUND"),
    lit("runs end", &["runs", "end", "01ARZ3NDEKTSV4RRFFQ69G5FAV", "--run-outcome", "succeeded"], "DISPATCH_RUN_NOT_FOUND"),
    // The divergence leaves and `review scenario` take the commit option under whichever name the spec gives it: their recipe is the spec's example plus a spec root that does not exist.
    example("divergences accept", &["--project", "nosuchroot"], "SPEC_ROOT_NOT_FOUND"),
    example("divergences add", &["--project", "nosuchroot"], "SPEC_ROOT_NOT_FOUND"),
    example("divergences defer", &["--project", "nosuchroot"], "SPEC_ROOT_NOT_FOUND"),
    example("divergences resolve", &["--project", "nosuchroot"], "SPEC_ROOT_NOT_FOUND"),
    lit("docs number", &["docs", "number", "no-such-design.md"], "FILE_NOT_FOUND"),
    lit("evidence add", &["evidence", "add", "--scenario", "auth.login.01", "--class", "test-run", "--ref", "npm test", "--role", "implementer", "--artifact", "missing.bin"], "EVIDENCE_BINDING_NOT_FOUND"),
    lit("evidence add-all", &["evidence", "add-all", "--report", "junit:missing.xml", "--role", "implementer"], "EVIDENCE_BINDING_NOT_FOUND"),
    lit("evidence audit", &["evidence", "audit", "auth.login.01", "--ref", "audit-report.json", "--evaluator", "eval-1", "--evaluator-version", "2.1", "--evaluator-digest", DIGEST, "--audit-result", "confirmed", "--role", "implementer", "--artifact", "missing.bin"], "EVIDENCE_BINDING_NOT_FOUND"),
    lit("export", &["export", "--kind", "evidence", "--output", "missing-dir/out.json"], "WRITE_INVALID"),
    lit("features create", &["features", "create", "--id", "auth.login", "--title", "Again"], "FEATURE_EXISTS"),
    lit("findings create", &["findings", "create", "--change", "add-login", "--round", "1", "--seq", "1", "--severity", "note", "--actor", "alice", "--summary", "Again"], "FINDING_EXISTS"),
    lit("findings close", &["findings", "close", "add-login_9_9", "--disposition", "rejected", "--as", "reviewer", "--reason", "no such finding"], "FINDING_NOT_FOUND"),
    // `.claude/settings.json` is written first: a refusal on the second file must leave the first alone.
    lit("gate install-hooks", &["gate", "install-hooks"], "HOOKS_FILE_CONFLICT").setup(HOOKS_JSON_IS_A_DIRECTORY),
    lit("gate promote", &["gate", "promote"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("ingest-plans", &["ingest-plans", "--repo", "@empty"], "CONFIG_REQUIRED"),
    lit("ingest-records", &["ingest-records", "--repo", "@empty"], "CONFIG_REQUIRED"),
    lit("init", &["init", "--language", "e", "--repo", "@empty"], "INPUT_INVALID"),
    lit("inventory sync", &["inventory", "sync"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("ledger compact", &["ledger", "compact", "--commit", "--plan-digest", "bogus"], "PLAN_STALE"),
    lit("migrate", &["migrate", "--commit", "--plan-digest", "bogus"], "PLAN_STALE"),
    lit("migrate-revert", &["migrate-revert", "--repo", "@empty"], "CONFIG_REQUIRED"),
    lit("plugins sync", &["plugins", "sync", "no-such-plugin"], "PLUGIN_REQUIRED"),
    lit("policy approve", &["policy", "approve", "--approver", "alice", "--note", "reviewed"], "POLICY_REQUIRED").setup(NO_POLICY),
    lit("prompts create", &["prompts", "create", "--id", "reviewer@v1", "--manifest", "missing.json"], "CONTEXT_INPUT_NOT_FOUND"),
    lit("purge", &["purge", "--kind", "run", "--before", "2020-01-01T00:00:00Z", "--commit", "--plan-digest", "bogus"], "PLAN_STALE"),
    lit("login", &["login", "--server", "canon.example.com", "--token-stdin"], "INPUT_INVALID"),
    lit("logout", &["logout", "--server", "canon.example.com"], "INPUT_INVALID"),
    lit("report build", &["report", "build"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("report snapshot", &["report", "snapshot", "snapshot-out"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    // The spec's example: the digest it names is not the brief's now.
    example("reviews brief", &[], "RELAY_DIGEST_STALE"),
    // The spec's example: `add-login` is a feature, and only a chore change is reviewed whole.
    example("reviews change", &[], "REVIEW_ARGUMENT_INVALID"),
    example("reviews scenario", &["--project", "nosuchroot"], "SPEC_ROOT_NOT_FOUND"),
    lit("reviews surface", &["reviews", "surface", "checkout-screen", "--subjects", "no-such", "--verdict", "pass", "--fidelity", "shown", "--actor", "rev-1", "--session", "s2"], "SUBJECT_NOT_FOUND"),
    lit("scenarios create", &["scenarios", "create", "--id", "auth.login.02", "--title", "Again", "--feature", FEATURE], "SCENARIO_TAG_EXISTS"),
    lit("skills-install", &["skills-install", "--skills-source", "no-such-dir"], "SKILLS_SOURCE_NOT_FOUND"),
    lit("strategies promote", &["strategies", "promote", "01ARZ3NDEKTSV4RRFFQ69G5FAV"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("strategies rollback", &["strategies", "rollback", "01ARZ3NDEKTSV4RRFFQ69G5FAV", "--reason", "regressed", "--actor", "alice", "--signature-file", "missing.sig", "--approval-at", "2030-01-01T00:00:00Z"], "STRATEGY_NOT_FOUND"),
    lit("subjects adopt", &["subjects", "adopt", "no-such", "--change", "add-login"], "SUBJECT_NOT_FOUND"),
    lit("subjects move", &["subjects", "move", "demo", "--to", "shipped"], "SUBJECT_CONFLICT"),
    lit("subjects create", &["subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Again"], "SUBJECT_EXISTS"),
    lit("subjects unadopt", &["subjects", "unadopt", "no-such", "--change", "add-login"], "SUBJECT_NOT_FOUND"),
    lit("tasks done", &["tasks", "done", "1", "--parent", "add-login"], "TASK_NOT_FOUND"),
    // workflows (0.58): the story's `delivery@1.0.0` has no version 9.9.9, `build` is not skippable, `ship` has no done to verify, and its scale no level `heavy`.
    lit("workflows lock", &["workflows", "lock"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("workflows done", &["workflows", "done", "add-login", "--workflow", "delivery@9.9.9", "--step", "build", "--actor", "impl-1", "--session", "s1"], "WORKFLOW_NOT_FOUND"),
    lit("workflows skip", &["workflows", "skip", "add-login", "--workflow", "delivery@1.0.0", "--step", "build", "--rationale", "later", "--actor", "impl-1", "--session", "s1"], "WORKFLOW_STEP_CONFLICT"),
    lit("workflows judge", &["workflows", "judge", "add-login", "--level", "heavy", "--answer", "touches-users=yes", "--answer", "files=4", "--actor", "planner-1", "--session", "s1"], "WORKFLOW_NOT_FOUND"),
    lit("workflows verify", &["workflows", "verify", "add-login", "--workflow", "delivery@1.0.0", "--step", "ship", "--result", "pass", "--actor", "rev-1", "--session", "s2"], "WORKFLOW_STEP_CONFLICT"),
    lit("workflows waive", &["workflows", "waive", "add-login", "--trigger", "no-such-trigger", "--workflow-role", "reviewer", "--rationale", "copy edit", "--actor", "rev-1", "--session", "s2"], "WORKFLOW_NOT_FOUND"),
    lit("workflows unwaive", &["workflows", "unwaive", "add-login", "--trigger", "no-such-trigger", "--rationale", "copy edit", "--actor", "rev-1", "--session", "s2"], "WORKFLOW_NOT_FOUND"),
    lit("workflows retire", &["workflows", "retire", "add-login", "--workflow", "delivery@1.0.0", "--successor", "delivery@9.9.9"], "WORKFLOW_NOT_FOUND"),
    lit("workflows close", &["workflows", "close", "add-login", "--workflow", "delivery@9.9.9", "--rationale", "historical"], "WORKFLOW_CLOSE_CONFLICT"),
    lit("findings settle", &["findings", "settle", "--missing-change", "no-such-change"], "FINDING_NOT_FOUND"),
    // canon works (0.64): a work that is not there; `open` has no item to be about, and what a server runs beside the calls meets a broken configuration and a folder that is missing.
    lit("works open", &["works", "open", "design#login", "--actor", "ada", "--session", "s1"], "ITEM_NOT_FOUND"),
    // the lines about items (0.68): nobody knows the item
    lit("items replace", &["items", "replace", "design#login", "--same", "design#sign-in", "--actor", "ada", "--session", "s1"], "ITEM_NOT_FOUND"),
    lit("items defer", &["items", "defer", "design#login", "--until", "2099-01-31", "--reason", "later", "--actor", "ada", "--session", "s1"], "ITEM_NOT_FOUND"),
    lit("items mark", &["items", "mark", "design#login", "note", "--reason", "why", "--actor", "ada", "--session", "s1"], "ITEM_NOT_FOUND"),
    // a line about a directive (0.68): the item it is settled into is not there
    lit("directives mark", &["directives", "mark", "41", "settled", "--into", "design#login", "--actor", "ada", "--session", "s1"], "ITEM_NOT_FOUND"),
    lit("directives migrate-links", &["directives", "migrate-links", "--file", "missing.json", "--actor", "ada", "--session", "s1"], "WORK_FILE_INVALID"),
    lit("directives register", &["directives", "register", "--id", "41", "--source-ref", "chat:msg-1", "--actor", "ada", "--session", "s1"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("works describe", &["works", "describe", "5ad569a6", "design#login", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works claim", &["works", "claim", "5ad569a6", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works take-over", &["works", "take-over", "5ad569a6", "--reason", "gone", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works save", &["works", "save", "5ad569a6", "--file", "canon.yaml", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works release", &["works", "release", "5ad569a6", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works hand", &["works", "hand", "5ad569a6", "--receiver", "bo", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works ask", &["works", "ask", "5ad569a6", "--whom", "bo", "--note", "which?", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works wait", &["works", "wait", "5ad569a6", "--on", "it", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works block", &["works", "block", "5ad569a6", "--on", "it", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works settle", &["works", "settle", "5ad569a6", "--note", "done", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works settle-released", &["works", "settle-released", "--release-repo", "acme/shop", "--release-version", "1.2.0", "--actor", "ada", "--session", "s1"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("works look", &["works", "look", "5ad569a6", "--verdict", "same", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works searched", &["works", "searched", "5ad569a6", "--closest", "code=src/session.rs", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works align", &["works", "align", "5ad569a6", "--off-roadmap", "maintenance", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works close", &["works", "close", "5ad569a6", "--delivered", "code=3f2a91bc", "--what-changed", "Added retry backoff", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works verify", &["works", "verify", "5ad569a6", "--verdict", "confirmed", "--note", "Checked live", "--actor", "bo", "--session", "s2"], "WORK_NOT_FOUND"),
    lit("works withdraw", &["works", "withdraw", "5ad569a6", "--reason", "gone", "--actor", "ada", "--session", "s1"], "WORK_NOT_FOUND"),
    lit("works-index", &["works-index"], "CONFIG_INVALID").setup(BROKEN_CONFIG),
    lit("works-import", &["works-import", "--file", "@missing/works.ndjson", "--actor", "ada", "--session", "s1"], "WORK_FILE_INVALID"),
    lit("works-backup", &["works-backup", "--output", "@missing/works.db"], "WRITE_INVALID"),
    // milestones events (0.76): the milestone does not exist in the fixture repository.
    lit("milestones reschedule", &["milestones", "reschedule", "no-such", "--target", "2027-02-15", "--reason", "delay", "--actor", "ada", "--session", "s1"], "MILESTONE_NOT_FOUND"),
    lit("milestones health", &["milestones", "health", "no-such", "--health", "at-risk", "--note", "queue", "--actor", "ada", "--session", "s1"], "MILESTONE_NOT_FOUND"),
];

/// Cases the checks catch that are not fixed: (leaf, check, what is wrong).
/// Each must still fail; a fix removes its entry.
const KNOWN_BUGS: &[(&str, &str, &str)] = &[];

/// Replay-safe, content-keyed or once leaves whose example cannot run to
/// success in the fixture, and the state they need.
const IDEMPOTENCY_NEEDS_STATE: &[(&str, &str)] = &[
    (
        "workflows retire",
        "a newer locked version of the workflow: the fixture has delivery@1.0.0 alone (WORKFLOW_NOT_FOUND)",
    ),
    (
        "workflows close",
        "a shipped or adopted change: the fixture's add-login is still active (WORKFLOW_CLOSE_CONFLICT)",
    ),
    (
        "directives migrate-links",
        "a JSON file of directive-to-work links at links.json (WORK_FILE_INVALID)",
    ),
    (
        "scenarios amend",
        "a retired or superseded scenario: the fixture keeps auth.login.01 active (SCENARIO_NOT_FOUND)",
    ),
    (
        "reviews brief",
        "the digest `canon brief show <change> --body` prints for the brief as it is now: the example's is a stale one (RELAY_DIGEST_STALE)",
    ),
    (
        "texts put",
        "the sha256 `texts get` answers for the text as it is now: the example's `none` is for a text that does not exist (TEXT_CONFLICT)",
    ),
    (
        "changes reopen",
        "a deferred change: the scratch repo's add-login was never closed, so the reopen is refused (CHANGE_CONFLICT, NOT_DEFERRED)",
    ),
    (
        "strategies rollback",
        "a human's signed approval: an ssh key pinned as an allowed signer in .canon/policy.yaml, and a signature over the rollback payload, which needs ssh-keygen",
    ),
];

/// Declared-idempotent leaves not run twice at all.
const IDEMPOTENCY_EXCLUDED: &[(&str, &str)] = &[(
    "dashboard",
    "binds a port and serves until the process is stopped",
)];

/// Paths a second run of a replay-safe leaf may rewrite, by the leaf's own declaration: (leaf, path prefix, why).
const IDEMPOTENCY_ALLOWED_DIFF: &[(&str, &str, &str)] =
    &[("export", ".canon/audit/", "one access-audit line per run")];

fn write_leaves() -> Vec<&'static Value> {
    leaves_with_effect(&["write", "destructive"])
}

fn error_codes(node: &Value) -> Vec<String> {
    strings(&node["errors"])
}

fn has_option(node: &Value, name: &str) -> bool {
    option(node, name).is_some()
}

/// A fixture whose index is up to date: the leaves that refresh it first then have nothing to write.
fn synced_fixture(home: &Path) -> TempDir {
    let base = fixture(home);
    ok(base.path(), home, &["inventory", "sync"]);
    ok(base.path(), home, &["works-index"]);
    base
}

/// A copy of a base, the recipe's setup applied, and a scratch directory next to it (`@empty`, `@missing`).
struct Trial {
    _guard: TempDir,
    repo: PathBuf,
    scratch: TempDir,
}

fn trial(base: &Path, setup: &[Setup]) -> Trial {
    let (guard, repo) = copy_of(base);
    for step in setup {
        match step {
            Setup::File(path, content) => {
                let target = repo.join(path);
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::write(target, content).unwrap();
            }
            Setup::Dir(path) => {
                let target = repo.join(path);
                let _ = std::fs::remove_file(&target);
                std::fs::create_dir_all(target).unwrap();
            }
            Setup::Remove(path) => {
                let target = repo.join(path);
                if target.is_dir() {
                    std::fs::remove_dir_all(target).unwrap();
                } else {
                    std::fs::remove_file(target).unwrap();
                }
            }
        }
    }
    age_records(&repo);
    let scratch = TempDir::new().unwrap();
    std::fs::create_dir(scratch.path().join("empty")).unwrap();
    Trial {
        _guard: guard,
        repo,
        scratch,
    }
}

/// Sets the record and `.feature` files of `repo` back past the settle time: a call that reads through the record index
/// then always writes it, however fast or slow the run is.
fn age_records(repo: &Path) {
    let past = SystemTime::now() - FileStamp::SETTLE * 2;
    for (path, content) in tree(repo) {
        let record = path.starts_with(".canon/ledger")
            || path.starts_with(".canon/archive")
            || path.extension().is_some_and(|e| e == "feature");
        if record && content.is_some() {
            let file = std::fs::File::options()
                .write(true)
                .open(repo.join(path))
                .unwrap();
            file.set_modified(past).unwrap();
        }
    }
}

struct Snap {
    repo: std::collections::BTreeMap<PathBuf, Option<Vec<u8>>>,
    scratch: std::collections::BTreeMap<PathBuf, Option<Vec<u8>>>,
    status: String,
    /// Every file under `.git` but its `index` (which git refreshes by itself) and its logs: a refusal that
    /// runs git plumbing must not leave an object, a ref or a pack behind (atip/1 8.2).
    git: std::collections::BTreeSet<String>,
}

/// The files under `repo/.git`, relative, without the index (refreshed by any `git status`) and `logs/`.
fn git_files(repo: &Path) -> std::collections::BTreeSet<String> {
    fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeSet<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if entry.file_type().unwrap().is_dir() {
                walk(root, &path, out);
            } else if relative != "index"
                && !relative.starts_with("logs/")
                && !relative.ends_with(".lock")
            {
                out.insert(relative);
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    let git_dir = repo.join(".git");
    walk(&git_dir, &git_dir, &mut out);
    out
}

fn snap(t: &Trial) -> Snap {
    Snap {
        repo: tree(&t.repo),
        scratch: tree(t.scratch.path()),
        status: git(&t.repo, &["status", "--porcelain"]),
        git: git_files(&t.repo),
    }
}

/// What differs between two snapshots, as readable lines.
fn differences(before: &Snap, after: &Snap) -> Vec<String> {
    let mut out: Vec<String> = changed(&before.repo, &after.repo)
        .iter()
        .map(|p| format!("repo/{}", p.display()))
        .collect();
    out.extend(
        changed(&before.scratch, &after.scratch)
            .iter()
            .map(|p| format!("scratch/{}", p.display())),
    );
    if before.status != after.status {
        out.push(format!(
            "git status: `{}` became `{}`",
            before.status.trim(),
            after.status.trim()
        ));
    }
    out.extend(
        after
            .git
            .difference(&before.git)
            .map(|f| format!(".git/{f} appeared")),
    );
    out.extend(
        before
            .git
            .difference(&after.git)
            .map(|f| format!(".git/{f} vanished")),
    );
    out
}

fn resolve(tokens: &[String], t: &Trial) -> Vec<String> {
    let empty = t.scratch.path().join("empty").display().to_string();
    let missing = t.scratch.path().join("missing").display().to_string();
    tokens
        .iter()
        .map(|token| {
            token
                .replace("@empty", &empty)
                .replace("@missing", &missing)
        })
        .collect()
}

fn recipe_argv(row: &Row) -> Vec<String> {
    match &row.argv {
        Argv::Lit(tokens) => strs(tokens),
        Argv::Example(extra) => {
            let mut argv = example_argv(leaf(row.leaf));
            assert_eq!(
                argv.pop().as_deref(),
                Some("--json"),
                "{} example",
                row.leaf
            );
            argv.extend(strs(extra));
            argv
        }
    }
}

fn error_code(document: &Value) -> String {
    document["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn parse(out: &Output) -> Option<Value> {
    serde_json::from_slice(&out.stdout).ok()
}

/// Runs `argv` (plus `--json`) in the trial's repo.
fn run(t: &Trial, home: &Path, argv: &[String], envs: &[(&str, &str)]) -> Output {
    let mut argv = resolve(argv, t);
    argv.push("--json".into());
    canon_in(&t.repo, home, &argv, envs)
}

/// Applies the known-bug entries of `check` to what the check found: an unlisted problem, or a listed bug that no longer shows, fails.
fn settle(check: &str, found: Vec<(String, String)>) {
    let known: Vec<&(&str, &str, &str)> =
        KNOWN_BUGS.iter().filter(|(_, c, _)| *c == check).collect();
    let mut unexpected = Vec::new();
    for (leaf, problem) in &found {
        if !known.iter().any(|(l, _, _)| l == leaf) {
            unexpected.push(format!("{leaf}: {problem}"));
        }
    }
    for (leaf, _, what) in &known {
        if !found.iter().any(|(l, _)| l == leaf) {
            unexpected.push(format!(
                "{leaf}: the known bug no longer shows ({what}); remove it from KNOWN_BUGS"
            ));
        }
    }
    assert!(unexpected.is_empty(), "{check}:\n{}", unexpected.join("\n"));
}

// ---------------------------------------------------------------------------
// The table.

#[test]
fn every_write_leaf_has_one_refusal_recipe_naming_a_code_it_lists() {
    let spec_leaves: BTreeSet<String> = write_leaves().iter().map(|n| path_of(n)).collect();
    let rows: Vec<&str> = REFUSALS.iter().map(|r| r.leaf).collect();
    let table: BTreeSet<String> = rows.iter().map(std::string::ToString::to_string).collect();
    assert_eq!(rows.len(), table.len(), "a leaf has two recipes: {rows:?}");
    assert_eq!(
        table, spec_leaves,
        "REFUSALS and the spec's write and destructive leaves differ (a new write leaf needs a row)"
    );

    let registry = all_codes();
    let mut problems = Vec::new();
    for row in REFUSALS {
        let node = leaf(row.leaf);
        let catalog = &canon_cli::spec::projection().catalog;
        let explicit = error_codes(node);
        let implied = atip::catalog::implied_codes(node, &catalog.full_arguments(node));
        if !explicit.iter().any(|code| code == row.code) && !implied.contains(&row.code) {
            problems.push(format!(
                "{}: the spec neither lists nor implies `{}`",
                row.leaf, row.code
            ));
        }
        match registry.iter().find(|info| info.code == row.code) {
            Some(info) if i32::from(exit_of(info)) == row.exit => {}
            Some(info) => problems.push(format!(
                "{}: `{}` exits {} in the registry, the row says {}",
                row.leaf,
                row.code,
                exit_of(info),
                row.exit
            )),
            None => problems.push(format!(
                "{}: `{}` is not a registered code",
                row.leaf, row.code
            )),
        }
        let argv = recipe_argv(row);
        let words: Vec<&str> = row.leaf.split(' ').collect();
        if argv
            .iter()
            .take(words.len())
            .map(String::as_str)
            .ne(words.iter().copied())
        {
            problems.push(format!(
                "{}: the recipe does not invoke it: {argv:?}",
                row.leaf
            ));
        }
        if argv.iter().any(|a| a == "--json") {
            problems.push(format!(
                "{}: the recipe carries --json, the test adds it",
                row.leaf
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// ---------------------------------------------------------------------------
// A refused write writes nothing.

#[test]
fn a_refused_write_leaves_the_tree_and_git_status_unchanged() {
    let home = TempDir::new().unwrap();
    let base = synced_fixture(home.path());
    let mut found = Vec::new();
    for row in REFUSALS {
        let t = trial(base.path(), row.setup);
        let mut before = snap(&t);
        let out = run(&t, home.path(), &recipe_argv(row), &[]);
        let mut after = snap(&t);
        let document = parse(&out);
        let code = document.as_ref().map_or_default(error_code);
        if out.status.code() != Some(row.exit)
            || code != row.code
            || document.as_ref().is_some_and(|d| d["ok"] != false)
        {
            found.push((
                row.leaf.to_string(),
                format!(
                    "exit {:?} `{code}`, expected {} `{}`: {}",
                    out.status.code(),
                    row.exit,
                    row.code,
                    String::from_utf8_lossy(&out.stdout)
                ),
            ));
            continue;
        }
        for snap in [&mut before, &mut after] {
            snap.repo.retain(|path, _| !records::is_derived_index(path));
        }
        let diff = differences(&before, &after);
        if !diff.is_empty() {
            found.push((
                row.leaf.to_string(),
                format!("refused with {} but wrote: {diff:?}", row.code),
            ));
        }
    }
    settle("refusal", found);
}

/// A read leaf's refusal: the leaf, its command line (no `canon`, no `--json`), and the code it refuses with.
const READ_REFUSALS: &[(&str, &[&str], &str)] = &[
    (
        "evidence approval-payload",
        &[
            "evidence",
            "approval-payload",
            "--project",
            "root",
            "--approver",
            "alice",
            "--approval-at",
            "2030-01-01T00:00:00Z",
        ],
        "EVIDENCE_REQUIRED",
    ),
    (
        "evidence approval-payload",
        &[
            "evidence",
            "approval-payload",
            "--scenario",
            "nosuch.scenario.01",
            "--project",
            "root",
            "--approver",
            "alice",
            "--approval-at",
            "2030-01-01T00:00:00Z",
        ],
        "SCENARIO_INDEX_REQUIRED",
    ),
    (
        "evidence approval-payload",
        &[
            "evidence",
            "approval-payload",
            "--scenario",
            "auth.login.01",
            "--approver",
            "alice",
            "--approval-at",
            "yesterday",
        ],
        "INPUT_INVALID",
    ),
    (
        "briefs get",
        &["briefs", "get", "no-such-change"],
        "BRIEF_NOT_FOUND",
    ),
    (
        "briefs check",
        &["briefs", "check", "no-such-change"],
        "BRIEF_NOT_FOUND",
    ),
    (
        "context-packs get",
        &[
            "context-packs",
            "get",
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        ],
        "CONTEXT_PACK_NOT_FOUND",
    ),
    (
        "context-packs verify",
        &[
            "context-packs",
            "verify",
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        ],
        "CONTEXT_PACK_NOT_FOUND",
    ),
    (
        "subjects get",
        &["subjects", "get", "no-such"],
        "SUBJECT_NOT_FOUND",
    ),
    ("trace", &["trace", "no-such_9_9"], "TRACE_NOT_FOUND"),
    ("search", &["search", ""], "INPUT_INVALID"),
    (
        "query",
        &["query", "--kind", "evidence", "--cursor", "zz"],
        "CURSOR_INVALID",
    ),
    (
        "retrieve",
        &["retrieve", "--for-role", "reviewer"],
        "INPUT_INVALID",
    ),
    ("status", &["status", "--fields", "nosuch"], "INPUT_INVALID"),
    (
        "gate check",
        &["gate", "check", "--repo", "@missing"],
        "CONFIG_REQUIRED",
    ),
    (
        "adapter-validate",
        &["adapter-validate", "--response", "missing.json"],
        "ADAPTER_FILE_NOT_FOUND",
    ),
];

/// A refusal of a leaf that only reads leaves the repository as it was, `.git` included: the code tree of the
/// working tree is computed in a scratch object directory, never in `.git/objects` (atip/1 8.2).
#[test]
fn atip_contract11_15_a_refused_read_leaves_the_tree_and_dot_git_as_they_were() {
    let home = TempDir::new().unwrap();
    let base = synced_fixture(home.path());
    let mut problems = Vec::new();
    for (leaf_path, argv, code) in READ_REFUSALS {
        let t = trial(base.path(), &[]);
        let before = snap(&t);
        let out = run(&t, home.path(), &strs(argv), &[]);
        let after = snap(&t);
        let document = parse(&out);
        let got = document.as_ref().map_or_default(error_code);
        if out.status.code() != Some(2) || got != *code {
            problems.push(format!(
                "{leaf_path} {argv:?}: exit {:?} `{got}`, expected 2 `{code}`: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout)
            ));
            continue;
        }
        let diff = differences(&before, &after);
        if !diff.is_empty() {
            problems.push(format!(
                "{leaf_path} {argv:?} refused with {code} but changed: {diff:?}"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The code tree is an id: the same working tree gives the same id with and without objects in `.git`, and
/// computing it adds nothing to `.git` (so `gate check`, which reads, does not grow `.git/objects`).
#[test]
fn atip_contract11_15_computing_the_code_tree_adds_nothing_to_dot_git_and_gives_the_same_id() {
    let home = TempDir::new().unwrap();
    let base = synced_fixture(home.path());
    let t = trial(base.path(), &[]);
    std::fs::write(t.repo.join("untracked-code.rs"), "fn main() {}\n").unwrap();
    let before = git_files(&t.repo);
    let first = canon_cli::git_rev::code_tree(&t.repo, None).expect("a code tree");
    let again = canon_cli::git_rev::code_tree(&t.repo, None).expect("a code tree");
    assert_eq!(first, again);
    assert!(first.dirty, "an untracked code file makes the tree dirty");
    assert_eq!(git_files(&t.repo), before, "the code tree wrote into .git");
    // Git itself names the same tree for the same files: stage them in a copy and ask.
    let want = {
        git(&t.repo, &["add", "-A", "--", "untracked-code.rs"]);
        git(&t.repo, &["write-tree"]).trim().to_string()
    };
    assert_ne!(
        want, first.tree,
        "the whole repo tree (docs, .canon) is not the code tree: a filter applies"
    );
    let at_head = canon_cli::git_rev::code_tree(&t.repo, Some("HEAD")).expect("a code tree");
    assert!(!at_head.dirty && at_head.tree != first.tree);
}

/// No leaf refreshes the scenario index before it refuses (spec 8.2, 12.2: a refused call writes nothing, and a declared cache
/// effect is no exception, `canon-0-35-read-writes`). On the fixture, whose index is stale, every recipe leaves the index as it was.
#[test]
fn a_refusal_never_refreshes_the_scenario_index() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    // the fixture's index is stale: a call that is accepted refreshes it (so that what follows is not vacuous)
    let t = trial(base.path(), &[]);
    let before = snap(&t);
    let accepted = run(
        &t,
        home.path(),
        &[
            "subjects".to_string(),
            "get".to_string(),
            "demo".to_string(),
            "--json".to_string(),
        ],
        &[],
    );
    assert_eq!(
        accepted.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&accepted.stdout)
    );
    let refreshed = changed(&before.repo, &snap(&t).repo);
    assert!(
        !refreshed.is_empty()
            && refreshed
                .iter()
                .all(|p| p.starts_with(".canon/ledger/kind=scenario")
                    || p.starts_with(".canon/archive/kind=scenario")),
        "the fixture's index is not stale any more: {refreshed:?}"
    );

    let mut found = Vec::new();
    for row in REFUSALS {
        let t = trial(base.path(), row.setup);
        let before = snap(&t);
        let _ = run(&t, home.path(), &recipe_argv(row), &[]);
        let after = snap(&t);
        let paths = changed(&before.repo, &after.repo);
        if paths.iter().any(|p| {
            p.starts_with(".canon/ledger/kind=scenario")
                || p.starts_with(".canon/archive/kind=scenario")
        }) {
            found.push((
                row.leaf.to_string(),
                format!(
                    "refreshed the scenario index and then refused {}: {paths:?}",
                    row.code
                ),
            ));
        }
    }
    settle("stale-index", found);
}

// ---------------------------------------------------------------------------
// The missing precondition.

#[test]
fn a_write_leaf_that_needs_canon_state_refuses_a_directory_without_a_config() {
    let home = TempDir::new().unwrap();
    let base = synced_fixture(home.path());
    let mut found = Vec::new();
    let mut checked = 0;
    for node in write_leaves() {
        let name = path_of(node);
        if !has_option(node, "repo") || !needs_config(&name) {
            continue;
        }
        checked += 1;
        let t = trial(base.path(), &[]);
        let empty = t.scratch.path().join("empty").display().to_string();
        let mut argv = example_argv(node);
        match argv.iter().position(|a| a == "--repo") {
            Some(at) if at + 1 < argv.len() => argv[at + 1] = empty,
            _ => argv.extend(["--repo".to_string(), empty]),
        }
        let before = snap(&t);
        let out = run(&t, home.path(), &argv, &[]);
        let after = snap(&t);
        let code = parse(&out).as_ref().map_or_default(error_code);
        if out.status.code() != Some(2) || code != "CONFIG_REQUIRED" {
            found.push((
                name,
                format!(
                    "exit {:?} `{code}`: {}",
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout)
                ),
            ));
            continue;
        }
        let diff = differences(&before, &after);
        if !diff.is_empty() {
            found.push((name, format!("refused CONFIG_REQUIRED but wrote: {diff:?}")));
        }
    }
    assert!(checked > 0, "only {checked} leaves were swept");
    settle("config-missing", found);
}

// ---------------------------------------------------------------------------
// --dry-run.

#[test]
fn a_dry_run_refuses_with_the_code_of_the_real_run_and_writes_nothing() {
    let home = TempDir::new().unwrap();
    let base = synced_fixture(home.path());
    let mut found = Vec::new();
    let mut checked = BTreeSet::new();
    for row in REFUSALS {
        if !has_option(leaf(row.leaf), "dryRun") {
            continue;
        }
        checked.insert(row.leaf.to_string());
        let t = trial(base.path(), row.setup);
        let before = snap(&t);
        let mut argv = recipe_argv(row);
        argv.push("--dry-run".into());
        let out = run(&t, home.path(), &argv, &[]);
        let after = snap(&t);
        let code = parse(&out).as_ref().map_or_default(error_code);
        if out.status.code() != Some(row.exit) || code != row.code {
            found.push((
                row.leaf.to_string(),
                format!(
                    "the dry run exits {:?} `{code}`, the real run {} `{}`: {}",
                    out.status.code(),
                    row.exit,
                    row.code,
                    String::from_utf8_lossy(&out.stdout)
                ),
            ));
            continue;
        }
        let diff = differences(&before, &after);
        if !diff.is_empty() {
            found.push((
                row.leaf.to_string(),
                format!("the dry run refused with {code} but wrote: {diff:?}"),
            ));
        }
    }
    let with_dry_run: BTreeSet<String> = leaves()
        .into_iter()
        .filter(|n| has_option(n, "dryRun"))
        .map(path_of)
        .collect();
    assert_eq!(
        checked, with_dry_run,
        "every leaf with --dry-run has a recipe"
    );
    assert!(!checked.is_empty(), "{checked:?}");
    settle("dry-run", found);
}

// ---------------------------------------------------------------------------
// Idempotency.

#[test]
fn an_idempotency_exception_names_a_declared_idempotent_leaf_that_cannot_run() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    let declared = declared_idempotent();
    for (name, state) in IDEMPOTENCY_NEEDS_STATE {
        assert!(
            declared.contains(*name),
            "`{name}` is not a replay-safe, content-keyed or once write leaf"
        );
        let c = case(name, base.path(), home.path());
        let out = run_case(&c, home.path());
        assert_ne!(
            out.status.code(),
            Some(0),
            "`{name}` now runs to success ({state}): remove it from IDEMPOTENCY_NEEDS_STATE"
        );
    }
    for (name, _) in IDEMPOTENCY_EXCLUDED {
        assert!(
            declared.contains(*name),
            "`{name}` is not a declared-idempotent write leaf"
        );
    }
    for (name, _, _) in IDEMPOTENCY_ALLOWED_DIFF {
        assert!(
            declared.contains(*name),
            "`{name}` is not a declared-idempotent write leaf"
        );
    }
}

/// The write leaves that declare `replay-safe`, `content-keyed` or `once`.
fn declared_idempotent() -> BTreeSet<String> {
    write_leaves()
        .into_iter()
        .filter(|n| {
            matches!(
                n["idempotency"].as_str(),
                Some("replay-safe" | "content-keyed" | "once")
            )
        })
        .map(path_of)
        .collect()
}

#[test]
fn a_declared_idempotent_write_leaf_is_a_no_op_the_second_time() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    let mut found = Vec::new();
    let mut ran = BTreeSet::new();
    let mut used_allowance = BTreeSet::new();
    for node in write_leaves() {
        let name = path_of(node);
        let kind = node["idempotency"].as_str().unwrap_or_default();
        if kind == "appends" {
            continue;
        }
        assert!(
            matches!(kind, "replay-safe" | "content-keyed" | "once"),
            "`{name}` declares `{kind}`"
        );
        if IDEMPOTENCY_NEEDS_STATE
            .iter()
            .chain(IDEMPOTENCY_EXCLUDED)
            .any(|(l, _)| *l == name)
        {
            continue;
        }
        let c = case(&name, base.path(), home.path());
        let first = run_case(&c, home.path());
        if first.status.code() != Some(0) {
            found.push((
                name,
                format!(
                    "the example does not run to success: exit {:?}: {}",
                    first.status.code(),
                    String::from_utf8_lossy(&first.stdout)
                ),
            ));
            continue;
        }
        ran.insert(name.clone());
        age_records(&c.dir);
        let after_first = tree(&c.dir);
        let second = run_case(&c, home.path());
        let mut diff: Vec<PathBuf> = changed(&after_first, &tree(&c.dir));
        // sqlite's own files (the db, its WAL and shared-memory index) change with every open and close of the progress store, whatever the rows say.
        diff.retain(|p| {
            !p.to_string_lossy().starts_with(".canon/progress.db") && !records::is_derived_index(p)
        });
        for (leaf_name, prefix, _) in IDEMPOTENCY_ALLOWED_DIFF {
            if *leaf_name == name {
                let before = diff.len();
                diff.retain(|p| !p.starts_with(prefix));
                if diff.len() != before {
                    used_allowance.insert(*leaf_name);
                }
            }
        }
        if kind == "once" {
            if second.status.code() != Some(2) {
                found.push((
                    name.clone(),
                    format!(
                        "a `once` leaf: the second run exits {:?}, not 2: {}",
                        second.status.code(),
                        String::from_utf8_lossy(&second.stdout)
                    ),
                ));
            }
        } else {
            if second.status.code() != Some(0) {
                found.push((
                    name,
                    format!(
                        "the second run exits {:?}: {}",
                        second.status.code(),
                        String::from_utf8_lossy(&second.stdout)
                    ),
                ));
                continue;
            }
            // A replay-safe or content-keyed leaf says its no-op: `unchanged` is true, in `data` (or in
            // `meta.x-canon` when the report is a stored record verbatim), never in `meta`. A destructive
            // leaf's example is its bare preview, which is a read of the plan and not a no-op: its
            // `--commit` repeat is held to `unchanged` by `contract_d5.rs`.
            let unchanged_of = |document: &Value| {
                document["data"]
                    .get("unchanged")
                    .or_else(|| document["meta"]["x-canon"].get("unchanged"))
                    .cloned()
            };
            match parse(&second) {
                _ if node["effect"] == "destructive" => {}
                Some(document) if unchanged_of(&document) == Some(Value::Bool(true)) => {}
                other => found.push((
                    name.clone(),
                    format!(
                        "a `{kind}` leaf: the second run does not report unchanged = true: {}",
                        other.map_or_default(|d| d.to_string())
                    ),
                )),
            }
            // `unchanged` is the report's own word for a no-op: when it is there it is true, and `meta` has none.
            if let Some(document) = parse(&second) {
                if document["meta"].get("unchanged").is_some() {
                    found.push((
                        name.clone(),
                        "the second run reports meta.unchanged: it moved into data".to_string(),
                    ));
                }
                if let Some(unchanged) = unchanged_of(&document)
                    && unchanged != true
                {
                    found.push((
                        name.clone(),
                        format!("the second run reports unchanged = {unchanged}"),
                    ));
                }
            }
        }
        if !diff.is_empty() {
            found.push((name, format!("the second run changed {diff:?}")));
        }
    }
    for (name, prefix, _) in IDEMPOTENCY_ALLOWED_DIFF {
        assert!(
            used_allowance.contains(name),
            "`{name}` no longer rewrites {prefix}: remove it from IDEMPOTENCY_ALLOWED_DIFF"
        );
    }
    let expected: BTreeSet<String> = declared_idempotent()
        .into_iter()
        .filter(|l| {
            !IDEMPOTENCY_NEEDS_STATE
                .iter()
                .chain(IDEMPOTENCY_EXCLUDED)
                .any(|(n, _)| *n == l)
        })
        .collect();
    settle("idempotency", found);
    assert_eq!(
        ran, expected,
        "every declared-idempotent write leaf not in the allowlists was run twice"
    );
}

/// The exit of a registry row: 2 when the code is a refusal, 1 when the command ran and stopped.
fn exit_of(info: &canon_cli::cli_error::CodeInfo) -> u8 {
    if info.refused {
        atip::EXIT_REFUSED
    } else {
        atip::EXIT_FAILED
    }
}
