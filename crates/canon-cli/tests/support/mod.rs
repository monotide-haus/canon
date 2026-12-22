//! Shared fixture/process helpers for the `tier_age`/`query` integration
//! tests (S2 tasks 3.3/4.1) — a git-tier + local-filesystem-backed r2-tier
//! fixture repo (`R2Tier::local`, zero network, no credentials), records
//! planted directly via `canon-store`'s library (mirroring
//! `canon-store`'s own `registry::tests` fixtures), then exercised
//! through the actually-built `canon` binary (`env!("CARGO_BIN_EXE_canon")`),
//! never by calling `canon_cli`'s library functions in-process.
//!
//! Shared across multiple `tests/*.rs` binaries — each binary only calls
//! a subset of these helpers, so per-binary dead-code warnings are
//! expected and suppressed here rather than by padding every test file
//! with calls it doesn't otherwise need.
#![expect(
    dead_code,
    reason = "each test binary that includes this module uses a subset"
)]

use crate::hermetic;

use std::path::{Path, PathBuf};
use std::process::Output;

use canon_model::envelope::{Actor, Envelope, RecordActivity, RecordKind};
use canon_model::handoff::{DomainId, Handoff, HandoffBody, HandoffFields};
use canon_model::ids::{
    ChangeId, HandoffId, ProjectId, RoleId, RunId, ScenarioId, SpecDigest, TaskId,
};
use canon_model::records::{
    Change, ChangeStatus, ProvenanceRef, Review, Scenario, Task, TaskStatus, Trajectory,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::{Tier, WriteReceipt};
use chrono::{DateTime, Utc};
use sha2::Digest as _;

/// The `planDigest` a destructive leaf's human preview printed (its last line).
pub fn preview_digest(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("planDigest "))
        .and_then(|rest| rest.split(';').next())
        .map(str::to_string)
}

/// A tempdir-rooted fixture: `<root>/canon.yaml` (the default local
/// `storage:` setting), `<root>/.canon/ledger` (the git ledger) and
/// `<root>/.canon/progress.db` (`task`, `handoff` and `run` records).
pub struct Fixture {
    pub root: tempfile::TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("canon.yaml"),
            "storage:\n  mode: local\n  attachments: git\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.path().join(".canon")).unwrap();
        std::fs::write(
            root.path().join(canon_model::paths::FORMAT_FILE),
            format!("{}\n", canon_model::paths::FORMAT_VERSION),
        )
        .unwrap();
        Self { root }
    }

    pub fn canon_yaml_path(&self) -> PathBuf {
        self.root.path().join("canon.yaml")
    }

    pub fn git_root(&self) -> PathBuf {
        self.root.path().join(".canon/ledger")
    }

    /// Write a `Trajectory` record straight into the git tier via
    /// `canon-store`'s own library `Tier::write` — never through the
    /// CLI — so a test's fixture setup is independent of the CLI code
    /// under test.
    pub fn plant_trajectory_in_git(&self, at: DateTime<Utc>, reward: f64) -> RunId {
        let git = GitTier::new(self.git_root());
        let run_id = RunId::new();
        let record = Trajectory::new(
            Envelope::current(RecordKind::Trajectory, at, actor()),
            run_id,
            None,
            None,
            None,
            None,
            Some(reward),
        );
        git.write(&record).unwrap();
        run_id
    }

    /// Write a `Scenario` record straight into the git tier (mirrors
    /// `plant_trajectory_in_git`'s own "planted independently of the
    /// CLI under test" discipline) -- returns the [`WriteReceipt`] so a
    /// caller can locate the exact on-disk file
    /// (`self.git_root().join(receipt.location)`) for a byte-identical
    /// before/after comparison (s16 P3, tasks.md 3.4).
    pub fn plant_scenario_in_git(
        &self,
        project_id: &str,
        scenario_id: &str,
        title: &str,
        at: DateTime<Utc>,
    ) -> WriteReceipt {
        let git = GitTier::new(self.git_root());
        let record = Scenario::new(
            Envelope::current(RecordKind::Scenario, at, actor()),
            ProjectId::parse(project_id).unwrap(),
            ScenarioId::parse(scenario_id).unwrap(),
            title,
            "",
            SpecDigest::parse("a".repeat(64)).unwrap(),
        );
        git.write(&record).unwrap()
    }

    /// Write a `Review` attesting `scenario_id` at commit `pin` straight
    /// into the git tier, independently of the CLI under test.
    pub fn plant_review_in_git(
        &self,
        project_id: &str,
        scenario_id: &str,
        pin: &str,
        at: DateTime<Utc>,
    ) -> WriteReceipt {
        let git = GitTier::new(self.git_root());
        let record = Review::new(
            Envelope::current(RecordKind::Review, at, actor())
                .with_activity(RecordActivity::ScenarioReview),
            ProjectId::parse(project_id).unwrap(),
            ScenarioId::parse(scenario_id).unwrap(),
            "reviewer",
            pin,
            ProvenanceRef::UpstreamRef("routes/world.tsx#onPurchased".to_string()),
        );
        git.write(&record).unwrap()
    }

    /// Write a `Change` record straight into the git tier (s19
    /// `query-scope-filters` fixtures) -- mirrors `plant_scenario_in_git`'s
    /// own "planted independently of the CLI under test" discipline.
    pub fn plant_change_in_git(
        &self,
        change_id: &str,
        title: &str,
        status: ChangeStatus,
        at: DateTime<Utc>,
    ) -> WriteReceipt {
        let git = GitTier::new(self.git_root());
        let record = Change::new(
            Envelope::current(RecordKind::Change, at, actor()),
            ChangeId::parse(change_id).unwrap(),
            title,
            "",
            status,
        );
        git.write(&record).unwrap()
    }

    /// Write a `Task` record into `.canon/progress.db` through `canon-store`'s
    /// own `Store` (s19 `query-scope-filters` fixtures).
    pub fn plant_task(
        &self,
        task_id: &str,
        title: &str,
        status: TaskStatus,
        at: DateTime<Utc>,
    ) -> WriteReceipt {
        let record = Task::new(
            Envelope::current(RecordKind::Task, at, actor()),
            TaskId::parse(task_id).unwrap(),
            title,
            status,
            None,
        );
        canon_store::store::Store::new(self.root.path(), false)
            .persist(&record)
            .unwrap()
    }

    /// Write a `Handoff` record into `.canon/progress.db` through `canon-store`'s `Store` —
    /// `content_tag` varies the body so two writes at the SAME `id`
    /// produce distinct digests (a genuine second version, never a
    /// dedup no-op).
    pub fn plant_handoff(&self, id: &str, content_tag: &str, at: DateTime<Utc>) -> WriteReceipt {
        let body = HandoffBody {
            domain: DomainId::parse("기획").unwrap(),
            template_version: 1,
            fields: serde_json::json!({"tag": content_tag}),
        };
        let record = Handoff::new(HandoffFields {
            envelope: Envelope::current(RecordKind::Handoff, at, actor()),
            id: HandoffId::parse(id).unwrap(),
            chain_id: uuid::Uuid::new_v4(),
            parent_handoff_id: None,
            seq: 1,
            title: content_tag.to_string(),
            openspec_change_slug: None,
            body,
        });
        canon_store::store::Store::new(self.root.path(), false)
            .persist(&record)
            .unwrap()
    }

    /// Write `.canon/plugins/<id>/plugin.yaml` under this fixture's
    /// project root (`resolve_plugin_snapshot::PLUGINS_DIR_RELATIVE_PATH`,
    /// s16 P1) -- `yaml` is pasted verbatim, mirroring `Fixture::new`'s
    /// own "caller supplies exactly the YAML body" convention.
    pub fn write_plugin_manifest(&self, id: &str, yaml: &str) {
        let dir = self.root.path().join(".canon/plugins").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plugin.yaml"), yaml).unwrap();
    }

    pub fn git_file_count(&self) -> usize {
        count_files(&self.git_root())
    }

    /// Run the built `canon` binary against this fixture's repo (`--repo`
    /// names its root). `subcommand_args` is the full subcommand path plus any of
    /// its own flags (e.g. `["query", "--kind", "trajectory"]`); `--repo` is a
    /// per-subcommand option, so it is appended after the subcommand path, never before it.
    pub fn run_canon(&self, subcommand_args: &[&str]) -> Output {
        let mut args: Vec<String> = subcommand_args
            .iter()
            .map(std::string::ToString::to_string)
            .collect();
        args.push("--repo".to_string());
        args.push(self.root.path().display().to_string());
        hermetic::canon()
            .args(&args)
            .output()
            .expect("spawning the built `canon` binary")
    }
}

fn actor() -> Actor {
    Actor::new("test-agent", RoleId::parse("implementer").unwrap())
}

fn count_files(dir: &Path) -> usize {
    if !dir.exists() {
        return 0;
    }
    walkdir_count(dir)
}

fn walkdir_count(dir: &Path) -> usize {
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            count += walkdir_count(&entry.path());
        } else {
            count += 1;
        }
    }
    count
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Declares `project` as a spec root in `<repo>/canon.yaml` (its corpus
/// under `specs-<project>/`), once. `--project` must name a configured
/// root, so a fixture that writes under `project` declares it first. The
/// block goes at the end of the file, so declare roots after the rest of
/// the config is written.
pub fn declare_spec_root(repo: &Path, project: &str) {
    let path = repo.join("canon.yaml");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if text
        .lines()
        .any(|line| line.trim() == format!("- id: {project}"))
    {
        return;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if !text.lines().any(|line| line == "specs:") {
        text.push_str("specs:\n  roots:\n");
    }
    text.push_str(&format!(
        "    - id: {project}\n      root: specs-{project}\n"
    ));
    std::fs::write(path, text).unwrap();
}

const PROVENANCE: &str =
    r#"# canon: {"schema":1,"at":"2026-10-01T00:00:00Z","actor":{"agent_id":"canon"}}"#;

/// Declares `project` ([`declare_spec_root`]) and adds `scenario_id`
/// (`<area>.<surface>.<nn>`) to its corpus, owned by `subject` when given,
/// so the stale-index refresh a reader runs indexes it rather than
/// tombstoning a record seeded straight into the ledger.
pub fn declare_scenario(repo: &Path, project: &str, scenario_id: &str, subject: Option<&str>) {
    let tags: Vec<String> = subject
        .map(|s| format!("@subject:{s}"))
        .into_iter()
        .collect();
    declare_scenario_tagged(repo, project, scenario_id, &tags);
}

/// [`declare_scenario`] with any tags (`@subject:<id>`, `@case:happy`).
pub fn declare_scenario_tagged(repo: &Path, project: &str, scenario_id: &str, tags: &[String]) {
    declare_spec_root(repo, project);
    let mut parts = scenario_id.split('.');
    let (area, surface) = (parts.next().unwrap(), parts.next().unwrap());
    let dir = repo.join(format!("specs-{project}/kind=feature/area={area}"));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{surface}.feature"));
    let mut text = std::fs::read_to_string(&file)
        .unwrap_or_else(|_| format!("Feature: {area} {surface}\n  {PROVENANCE}\n"));
    let owner: String = tags.iter().map(|t| format!("  {t}\n")).collect();
    text.push_str(&format!("\n  {PROVENANCE}\n{owner}  @{scenario_id}\n  Scenario: {scenario_id} seeded\n    Given a step\n"));
    std::fs::write(file, text).unwrap();
}

/// Write a gen-3 `change_state` `approved` record matching `brief_text` (0.58b F4)
/// and ensure `.canon/format` (`0.58`) exists so tests with minimal hand-seeded briefs
/// read as approved without invoking `briefs check`.
pub fn seed_approved_change_state(repo: &Path, change: &str, brief_text: &str) {
    seed_approved_change_state_at(repo, change, brief_text, Utc::now());
}

/// [`seed_approved_change_state`] with an explicit timestamp `at`.
pub fn seed_approved_change_state_at(
    repo: &Path,
    change: &str,
    brief_text: &str,
    at: DateTime<Utc>,
) {
    let (digest, read) = canon_cli::brief_bind::bind(repo, brief_text).unwrap();
    seed_approval(repo, change, (digest, Some(read)), None, at);
}

/// [`seed_approved_change_state`] as canon 0.61 wrote it: the digest of the whole file without its `Approved:` line,
/// and nothing of what it read. `code_tree` is the tree the approval saw, when it recorded one.
pub fn seed_approval_of_061(
    repo: &Path,
    change: &str,
    brief_text: &str,
    code_tree: Option<String>,
) {
    let digest = whole_file_digest(brief_text);
    seed_approval(repo, change, (digest, None), code_tree, Utc::now());
}

/// The digest canon 0.61 and earlier recorded of the brief `text`.
pub fn whole_file_digest(text: &str) -> String {
    let body = canon_ingest::markdown::without_field(text, "Approved:");
    format!("sha256:{:x}", sha2::Sha256::digest(body.as_bytes()))
}

fn seed_approval(
    repo: &Path,
    change: &str,
    (digest, read): (String, Option<canon_model::files::brief::BriefRead>),
    code_tree: Option<String>,
    at: DateTime<Utc>,
) {
    let format_path = repo.join(canon_model::paths::FORMAT_FILE);
    if !format_path.exists() {
        if let Some(parent) = format_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            &format_path,
            format!("{}\n", canon_model::paths::FORMAT_VERSION),
        );
    }
    let ledger = GitTier::new(repo.join(".canon/ledger"));
    let existing = ledger
        .read(&canon_store::tier::TierQuery::kind(RecordKind::ChangeState))
        .map_or_default(|r| r.records);
    let supersedes = existing
        .iter()
        .filter_map(|raw| serde_json::from_value::<canon_model::ChangeState>(raw.0.clone()).ok())
        .filter(|cs| cs.change_id.as_str() == change)
        .max_by_key(|cs| cs.envelope.at)
        .and_then(|cs| cs.envelope.digest);
    let mut env = Envelope::current(
        RecordKind::ChangeState,
        at,
        Actor::new("Journey", RoleId::parse("human").unwrap()),
    );
    env.authority = Some("decision:direct".to_string());
    env.activity = Some(RecordActivity::Approval);
    let mut cs = canon_model::ChangeState::new(
        env,
        ChangeId::parse(change).unwrap(),
        canon_model::ChangeDecision::Approved,
        "go",
        Vec::new(),
        "Journey",
    );
    cs.brief_digest = Some(digest);
    cs.brief_read = read;
    cs.code_tree = code_tree;
    cs.words = Some("go".to_string());
    cs.meaning = Some(canon_model::ApprovalMeaning::Approval);
    cs.supersedes = supersedes;
    ledger.write(&cs).unwrap();
}
