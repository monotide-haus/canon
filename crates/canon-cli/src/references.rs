//! Records that point at nothing committed (0.30 `record-links`).
//!
//! A finding names a change and a review, an evidence record a task and a
//! scenario, a subject its changes. Nothing used to say when the thing named
//! has no source: in canon's own ledger 184 findings pointed at a change with
//! no source left. `canon query` marks such a reference and counts it, and
//! `canon status` reports the count per kind of reference.
//!
//! # Only what is committed is a source
//! A reference resolves against sources every checkout of one commit shares:
//!
//! - **changes**: the directories of `.canon/changes`, the changes the
//!   configured plan sources declare, and committed ledger records of kind
//!   `change`;
//! - **tasks**: the tasks those plan sources declare;
//! - **scenarios**: the scenario ids of the spec corpus, and committed ledger
//!   records of kind `scenario`;
//! - **reviews**: the `review_id` of every committed review in the ledger or the
//!   archive.
//!
//! A ledger record counts when git would commit it: tracked, or not ignored
//! ([`visible_files`]). A derived record the repo's `.gitignore` leaves out
//! (the scenario and change records `canon inventory sync` and `canon ingest-plans`
//! write) exists on one machine and not on a fresh clone, so it is no
//! source, and two checkouts of one commit report the same references. Outside
//! git, every ledger file counts, and so it does on a server ([`canon_store::code_commit::records_ref`]): its folder
//! holds the only copy, and each file in it is part of the records' history.
//!
//! The reviews a 0.23 `canon migrate` re-pinned, and the pins of a review
//! written before 0.23, are not references and are never looked at. `canon
//! gate check` reads it only under `spec_coverage.disallow_dangling_references`.
//!
//! # Settled
//! A committed `finding_settlement` (0.62, `canon findings settle`) covers the references it names of one finding (its
//! key and identity): while nothing holds them they are counted as settled, not dangling; once one resolves again the
//! settlement has no effect on it.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use canon_model::{Finding, FindingSettlement, RawRecord, RecordKind, SettledTarget};
use canon_store::code_commit;
use canon_store::git::GitCall;
use canon_store::git_tier::{count_read, GitTier};
use schemars::JsonSchema;
use serde::{Deserialize as _, Serialize};
use serde_json::Value;

use crate::inventory::SyncCtx;

/// Why the sources could not be read, so no reference was checked.
#[derive(Debug, thiserror::Error)]
pub enum SourcesError {
    #[error("the plan sources cannot be read ({0})")]
    Plans(#[from] crate::plans::PlansError),
    #[error("the spec roots cannot be read ({0})")]
    Specs(#[from] crate::inventory::InventoryError),
}

/// The kind of thing a reference points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Change,
    Review,
    Task,
    Scenario,
}

impl Target {
    fn as_str(self) -> &'static str {
        match self {
            Target::Change => "change",
            Target::Review => "review",
            Target::Task => "task",
            Target::Scenario => "scenario",
        }
    }
}

/// One reference to a source nothing committed holds: the field it is in,
/// the kind of thing it names, and the id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Unresolved {
    pub field: &'static str,
    pub target: &'static str,
    pub id: String,
}

/// A missing reference of a finding that a committed settlement covers (0.62, `canon findings settle`): it is counted
/// apart from dangling ones, and only while the source stays missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Settled {
    pub field: &'static str,
    pub target: &'static str,
    pub id: String,
    /// Why it was settled, and who decided.
    pub reason: String,
    pub approver: String,
}

/// Whether `canon query --kind <kind>` and `canon status` check this kind's references.
pub fn is_checked(kind: RecordKind) -> bool {
    matches!(
        kind,
        RecordKind::Finding
            | RecordKind::Evidence
            | RecordKind::Subject
            | RecordKind::ChangeState
            | RecordKind::ScenarioState
    )
}

/// What is committed, as the module doc defines it, read once.
#[derive(Debug)]
pub struct Sources {
    changes: BTreeSet<String>,
    tasks: BTreeSet<String>,
    scenarios: BTreeSet<String>,
    /// Scenarios intentionally closed (`retired` or `superseded`) in committed `kind=scenario_state/`.
    closed_scenarios: BTreeMap<String, String>,
    /// The ids of the committed reviews, read the first time a review id is looked up.
    reviews: OnceCell<BTreeSet<String>>,
    /// The committed settlements, oldest first, read the first time a finding has a missing reference.
    settlements: OnceCell<Vec<FindingSettlement>>,
    ledger: CommittedLedger,
}

impl Sources {
    /// Read the sources of the repo rooted at `repo`.
    pub fn load(repo: &Path) -> Result<Self, SourcesError> {
        Self::load_told(repo, HashMap::new())
    }

    /// [`Self::load`] where `told` says what the change, scenario or review record in a file is named by: that file is not
    /// opened. How a scenario of such a file was closed is not told. A settlement it names is of a change nobody asks about.
    pub(crate) fn load_told(
        repo: &Path,
        told: HashMap<PathBuf, String>,
    ) -> Result<Self, SourcesError> {
        let sync = SyncCtx::from_repo(repo)?;
        let (mut changes, tasks) = crate::plans::declared_ids(repo)?;
        let mut scenarios = BTreeSet::new();
        for root in sync.spec_roots(None)? {
            scenarios.extend(
                crate::inventory::scan_feature_corpus(&root.root)
                    .into_iter()
                    .map(|(id, _, _)| id.to_string()),
            );
        }
        let ledger = CommittedLedger::of(repo, &sync.ledger_root, told);
        changes.extend(ledger.field(RecordKind::Change, "change_id"));
        scenarios.extend(ledger.field(RecordKind::Scenario, "scenario_id"));
        let closed_scenarios = ledger.pair_field(RecordKind::ScenarioState, "scenario_id", "state");
        Ok(Self {
            changes,
            tasks,
            scenarios,
            closed_scenarios,
            reviews: OnceCell::new(),
            settlements: OnceCell::new(),
            ledger,
        })
    }

    fn resolves(&self, target: Target, id: &str) -> bool {
        match target {
            Target::Change => self.changes.contains(id),
            Target::Task => self.tasks.contains(id),
            Target::Scenario => {
                self.scenarios.contains(id) || self.closed_scenarios.contains_key(id)
            }
            Target::Review => self
                .reviews
                .get_or_init(|| self.ledger.field(RecordKind::Review, "review_id"))
                .contains(id),
        }
    }

    /// Whether a committed source holds the change or the review `id`.
    pub fn holds(&self, target: SettledTarget, id: &str) -> bool {
        let target = match target {
            SettledTarget::Change => Target::Change,
            SettledTarget::Review => Target::Review,
        };
        self.resolves(target, id)
    }

    /// Retired/superseded scenario references in `body` (counted separately from dangling).
    pub fn retired_references(&self, kind: RecordKind, body: &Value) -> Vec<String> {
        if kind != RecordKind::Evidence {
            return Vec::new();
        }
        let Some(id) = body
            .get("scenario_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            return Vec::new();
        };
        if let Some(state) = self.closed_scenarios.get(id) {
            vec![state.clone()]
        } else {
            Vec::new()
        }
    }

    /// The references in `body`, a record of `kind`, that no source holds and no settlement covers, in field order.
    pub fn unresolved(&self, kind: RecordKind, body: &Value) -> Vec<Unresolved> {
        self.judged(kind, body)
            .into_iter()
            .filter(|(_, settlement)| settlement.is_none())
            .map(|(reference, _)| reference)
            .collect()
    }

    /// The references in `body` that no source holds and a settlement covers, in field order.
    pub fn settled(&self, kind: RecordKind, body: &Value) -> Vec<Settled> {
        self.judged(kind, body)
            .into_iter()
            .filter_map(|(reference, settlement)| {
                settlement.map(|settlement| Settled {
                    field: reference.field,
                    target: reference.target,
                    id: reference.id,
                    reason: settlement.reason.clone(),
                    approver: settlement.approver.clone(),
                })
            })
            .collect()
    }

    /// Each reference of `body` that no source holds, with the newest settlement that covers it. Only a finding's
    /// references can be settled: by a settlement of the same key and identity that names the reference.
    pub fn judged(
        &self,
        kind: RecordKind,
        body: &Value,
    ) -> Vec<(Unresolved, Option<&FindingSettlement>)> {
        let missing = self.missing(kind, body);
        let mut of_key: Vec<&FindingSettlement> = Vec::new();
        if kind == RecordKind::Finding && !missing.is_empty() {
            let text = |field: &str| body.get(field).and_then(Value::as_str);
            let number = |field: &str| body.get(field).and_then(Value::as_u64);
            of_key.extend(self.settlements().iter().filter(|settlement| {
                text("change_id") == Some(settlement.change_id.as_str())
                    && number("round") == Some(u64::from(settlement.round))
                    && number("seq") == Some(u64::from(settlement.seq))
            }));
        }
        let identity = (!of_key.is_empty())
            .then(|| Finding::from_body(body).ok())
            .flatten()
            .map(|finding| finding.identity_digest());
        missing
            .into_iter()
            .map(|reference| {
                let settlement = of_key.iter().rev().copied().find(|settlement| {
                    identity.as_deref() == Some(settlement.finding_identity.as_str())
                        && settlement.missing.iter().any(|named| {
                            named.id == reference.id && target_of(named.target) == reference.target
                        })
                });
                (reference, settlement)
            })
            .collect()
    }

    fn settlements(&self) -> &[FindingSettlement] {
        self.settlements.get_or_init(|| {
            let mut found: Vec<FindingSettlement> = Vec::new();
            self.ledger.each(RecordKind::FindingSettlement, |body| {
                found.extend(FindingSettlement::deserialize(body).ok());
            });
            found.sort_by_key(|settlement| settlement.envelope.at);
            found
        })
    }

    /// The first change or review record that cannot be listed or read: a finding's reference may resolve in it, so
    /// `canon findings settle` cannot call that reference missing.
    pub fn unreadable(&self) -> Option<String> {
        [RecordKind::Change, RecordKind::Review]
            .into_iter()
            .find_map(|kind| {
                self.ledger.roots.iter().find_map(|root| {
                    unreadable_under(&root.join(format!("kind={}", kind.as_str())))
                })
            })
    }

    fn missing(&self, kind: RecordKind, body: &Value) -> Vec<Unresolved> {
        let mut found = Vec::new();
        let mut check = |field: &'static str, target: Target, id: &str| {
            if !self.resolves(target, id) {
                found.push(Unresolved {
                    field,
                    target: target.as_str(),
                    id: id.to_string(),
                });
            }
        };
        let text = |field: &str| {
            body.get(field)
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
        };
        match kind {
            RecordKind::Finding => {
                if let Some(id) = text("change_id") {
                    check("change_id", Target::Change, id);
                }
                if let Some(id) = text("review_id") {
                    check("review_id", Target::Review, id);
                }
            }
            RecordKind::ChangeState => {
                if let Some(id) = text("change_id") {
                    check("change_id", Target::Change, id);
                }
            }
            RecordKind::Evidence => {
                if let Some(id) = text("task_id") {
                    check("task_id", Target::Task, id);
                }
                if let Some(id) = text("scenario_id") {
                    check("scenario_id", Target::Scenario, id);
                }
            }
            RecordKind::Subject => {
                for id in body
                    .get("change_ids")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    check("change_ids", Target::Change, id);
                }
            }
            RecordKind::ScenarioState => {
                for id in body
                    .get("superseded_by")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    check("superseded_by", Target::Scenario, id);
                }
            }
            _ => {}
        }
        found
    }
}

/// The ledger and the archive files git would commit.
#[derive(Debug)]
struct CommittedLedger {
    repo: PathBuf,
    /// The ledger root, then the archive root when the ledger has one.
    roots: Vec<PathBuf>,
    /// The repo-relative files git commits or would commit; `None` outside git
    /// (and for a root outside the repo), where every file counts.
    visible: Option<BTreeSet<PathBuf>>,
    /// [`Sources::load_told`]
    told: HashMap<PathBuf, String>,
}

impl CommittedLedger {
    fn of(repo: &Path, ledger_root: &Path, told: HashMap<PathBuf, String>) -> Self {
        let mut roots = vec![ledger_root.to_path_buf()];
        roots.extend(canon_store::archive::archive_root_of(ledger_root));
        let visible = visible_files(repo, &roots);
        Self {
            repo: repo.to_path_buf(),
            roots,
            visible,
            told,
        }
    }

    /// The files of every committed record of `kind`.
    fn files(&self, kind: RecordKind) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for root in &self.roots {
            json_files(&root.join(format!("kind={}", kind.as_str())), &mut files);
        }
        if let Some(visible) = &self.visible {
            files.retain(|file| visible.contains(file.strip_prefix(&self.repo).unwrap_or(file)));
        }
        files
    }

    /// Call `visit` with the record of `kind` in `file`, when it is one. A file this process has read as a record, and that has
    /// not changed since, is not opened again.
    fn visit(&self, kind: RecordKind, file: &Path, visit: impl FnOnce(&Value)) {
        if let Some(record) = GitTier::new(&self.roots[0]).remembered(kind, file) {
            visit(&record.0);
            return;
        }
        let Ok(bytes) = std::fs::read(file) else {
            return;
        };
        count_read(file, &bytes);
        if let Ok(body) = serde_json::from_slice::<Value>(&bytes) {
            visit(&body);
        }
    }

    /// Call `visit` with each record of `kind` in a file nothing is told of.
    fn each(&self, kind: RecordKind, mut visit: impl FnMut(&Value)) {
        for file in self.files(kind) {
            if !self.told.contains_key(&file) {
                self.visit(kind, &file, &mut visit);
            }
        }
    }

    /// The values of `field`, what a record of `kind` is named by, in every committed one.
    fn field(&self, kind: RecordKind, field: &str) -> BTreeSet<String> {
        let mut values = BTreeSet::new();
        for file in self.files(kind) {
            if let Some(id) = self.told.get(&file) {
                values.insert(id.clone());
                continue;
            }
            self.visit(kind, &file, |body| {
                values.extend(body.get(field).and_then(Value::as_str).map(str::to_string));
            });
        }
        values
    }

    /// Map `key_field -> val_field` across every committed record of `kind`.
    fn pair_field(
        &self,
        kind: RecordKind,
        key_field: &str,
        val_field: &str,
    ) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for file in self.files(kind) {
            if let Some(id) = self.told.get(&file) {
                map.insert(id.clone(), String::new());
                continue;
            }
            self.visit(kind, &file, |body| {
                let text = |field: &str| Some(body.get(field)?.as_str()?.to_string());
                map.extend(text(key_field).zip(text(val_field)));
            });
        }
        map
    }
}

/// The first directory under `dir` that cannot be listed or JSON file that cannot be read and parsed; a missing
/// directory holds nothing.
fn unreadable_under(dir: &Path) -> Option<String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => return Some(format!("{}: {error}", dir.display())),
    };
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(error) => return Some(format!("{}: {error}", dir.display())),
        };
        if path.is_dir() {
            if let Some(found) = unreadable_under(&path) {
                return Some(found);
            }
        } else if path.extension().is_some_and(|e| e == "json") {
            let read = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| {
                    serde_json::from_slice::<Value>(&bytes)
                        .map(drop)
                        .map_err(|e| e.to_string())
                });
            if let Err(error) = read {
                return Some(format!("{}: {error}", path.display()));
            }
        }
    }
    None
}

fn target_of(target: SettledTarget) -> &'static str {
    match target {
        SettledTarget::Change => Target::Change.as_str(),
        SettledTarget::Review => Target::Review.as_str(),
    }
}

/// Every `*.json` file under `dir`, any depth.
fn json_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => json_files(&path, out),
            Ok(kind) if kind.is_file() && path.extension().is_some_and(|e| e == "json") => {
                out.push(path);
            }
            _ => {}
        }
    }
}

/// The repo-relative files under `roots` that git tracks or would add
/// (`git ls-files --cached --others --exclude-standard`): a gitignored file is
/// not in the set. `None` when `repo` is not a git work tree, git cannot run,
/// a root lies outside the repo, or the records have a history of their own.
fn visible_files(repo: &Path, roots: &[PathBuf]) -> Option<BTreeSet<PathBuf>> {
    if code_commit::records_ref().is_some() {
        return None;
    }
    let specs: Vec<&Path> = roots
        .iter()
        .map(|root| root.strip_prefix(repo).ok())
        .collect::<Option<_>>()?;
    let output = GitCall::new(repo)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .args(specs)
        .tree_listing()
        .run()
        .ok()?;
    Some(
        output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| PathBuf::from(String::from_utf8_lossy(path).into_owned()))
            .collect(),
    )
}

/// References pointing at intentionally retired or superseded scenarios (kept out of `dangling`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetiredSummary {
    pub count: usize,
    pub by_state: BTreeMap<String, usize>,
}

impl RetiredSummary {
    fn add(&mut self, states: &[String]) {
        for state in states {
            *self.by_state.entry(state.clone()).or_insert(0) += 1;
        }
        self.count += states.len();
    }

    pub fn describe(&self) -> Option<String> {
        (self.count > 0).then(|| {
            self.by_state
                .iter()
                .map(|(state, count)| format!("{state} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        })
    }
}

/// How many references are unresolved, in all and per kind of reference
/// (`<record kind>.<field>`, e.g. `finding.change_id`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DanglingSummary {
    pub count: usize,
    pub by_reference: BTreeMap<String, usize>,
    /// Historical references whose scenarios were intentionally retired or superseded (omitted when zero).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredSummary>,
    /// Missing references a settlement covers (0.62, omitted when zero): not part of `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<SettledSummary>,
}

/// How many missing references are settled, in all and per kind of reference.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettledSummary {
    pub count: usize,
    pub by_reference: BTreeMap<String, usize>,
}

impl SettledSummary {
    /// `finding.change_id 3`.
    pub fn describe(&self) -> String {
        self.by_reference
            .iter()
            .map(|(reference, count)| format!("{reference} {count}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl DanglingSummary {
    fn add_settled(&mut self, kind: RecordKind, settled: &[Settled]) {
        if settled.is_empty() {
            return;
        }
        let summary = self.settled.get_or_insert_with(SettledSummary::default);
        for reference in settled {
            *summary
                .by_reference
                .entry(format!("{}.{}", kind.as_str(), reference.field))
                .or_insert(0) += 1;
        }
        summary.count += settled.len();
    }

    fn add(&mut self, kind: RecordKind, unresolved: &[Unresolved]) {
        for reference in unresolved {
            *self
                .by_reference
                .entry(format!("{}.{}", kind.as_str(), reference.field))
                .or_insert(0) += 1;
        }
        self.count += unresolved.len();
    }

    fn add_retired(&mut self, states: &[String]) {
        if states.is_empty() {
            return;
        }
        self.retired
            .get_or_insert_with(RetiredSummary::default)
            .add(states);
    }

    /// `finding.change_id 3, evidence.task_id 1`, or `None` when nothing dangles.
    pub fn describe(&self) -> Option<String> {
        (self.count > 0).then(|| {
            self.by_reference
                .iter()
                .map(|(reference, count)| format!("{reference} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        })
    }
}

/// The references of the records of one kind a query returned.
#[derive(Debug, Default)]
pub struct QueryScan {
    pub summary: DanglingSummary,
    /// The unresolved references of each record that has any, by the record's key.
    pub by_record: BTreeMap<String, Vec<Unresolved>>,
    /// The settled references of each record that has any.
    pub settled_by_record: BTreeMap<String, Vec<Settled>>,
}

impl QueryScan {
    /// Check `records` (all of kind `kind`), keyed by `key_of`.
    pub fn of(
        sources: &Sources,
        kind: RecordKind,
        records: &[RawRecord],
        key_of: impl Fn(&RawRecord) -> String,
    ) -> Self {
        let mut scan = Self::default();
        for raw in records {
            let retired = sources.retired_references(kind, &raw.0);
            scan.summary.add_retired(&retired);
            let settled = sources.settled(kind, &raw.0);
            if !settled.is_empty() {
                scan.summary.add_settled(kind, &settled);
                scan.settled_by_record.insert(key_of(raw), settled);
            }
            let unresolved = sources.unresolved(kind, &raw.0);
            if unresolved.is_empty() {
                continue;
            }
            scan.summary.add(kind, &unresolved);
            scan.by_record.insert(key_of(raw), unresolved);
        }
        scan
    }
}

/// The summary over records already read (`canon status` reads them typed): `records` are of `kind`.
/// A record that does not serialize holds no reference to check.
pub fn summarize<'a, T: Serialize + 'a>(
    sources: &Sources,
    kind: RecordKind,
    records: impl IntoIterator<Item = &'a T>,
    into: &mut DanglingSummary,
) {
    for body in records
        .into_iter()
        .filter_map(|record| serde_json::to_value(record).ok())
    {
        into.add_retired(&sources.retired_references(kind, &body));
        into.add_settled(kind, &sources.settled(kind, &body));
        into.add(kind, &sources.unresolved(kind, &body));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        GitCall::new(dir)
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn write(dir: &Path, relative: &str, text: &str) {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A repo with one change directory, one scenario in the spec corpus, a committed review and an
    /// ignored derived change record.
    fn repo() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        write(
            dir.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: root\n      root: .canon/specs\n",
        );
        write(
            dir.path(),
            ".canon/changes/kept-change/brief.md",
            "# Kept\n",
        );
        write(
            dir.path(),
            ".canon/specs/kind=feature/area=cart/add.feature",
            "Feature: cart add\n  # canon: {\"schema\":1,\"at\":\"2026-07-10T00:00:00Z\",\"actor\":{\"agent_id\":\"canon-fmt\"}}\n\n  @cart.add.01\n  Scenario: Add one\n  # canon: {\"schema\":1,\"at\":\"2026-07-10T00:00:00Z\",\"actor\":{\"agent_id\":\"canon-fmt\"}}\n    Given an empty cart\n",
        );
        write(
            dir.path(),
            ".canon/ledger/kind=review/root_scenario_cart.add.01_00000000.json",
            "{\"kind\":\"review\",\"review_id\":\"01J9ZXQ4M2K7V8R3T5W6Y0N1PA\"}",
        );
        write(
            dir.path(),
            ".canon/ledger/kind=change/derived-only_00000000.json",
            "{\"kind\":\"change\",\"change_id\":\"derived-only\"}",
        );
        write(
            dir.path(),
            ".gitignore",
            ".canon/ledger/*\n!.canon/ledger/kind=review/\n",
        );
        git(dir.path(), &["init", "-q", "-b", "main"]);
        git(dir.path(), &["add", "-A"]);
        dir
    }

    #[test]
    fn only_committed_sources_resolve_a_reference() {
        let dir = repo();
        let sources = Sources::load(dir.path()).unwrap();
        let finding = |change: &str, review: Option<&str>| {
            let mut body = serde_json::json!({ "change_id": change });
            if let Some(review) = review {
                body["review_id"] = Value::String(review.to_string());
            }
            sources.unresolved(RecordKind::Finding, &body)
        };
        assert!(
            finding("kept-change", Some("01J9ZXQ4M2K7V8R3T5W6Y0N1PA")).is_empty(),
            "a change directory and a committed review resolve"
        );
        assert_eq!(
            finding("derived-only", Some("01J9ZXQ4M2K7V8R3T5W6Y0N1PB")),
            vec![
                Unresolved {
                    field: "change_id",
                    target: "change",
                    id: "derived-only".into()
                },
                Unresolved {
                    field: "review_id",
                    target: "review",
                    id: "01J9ZXQ4M2K7V8R3T5W6Y0N1PB".into()
                },
            ],
            "a gitignored derived change record is no source, and an unknown review id dangles"
        );
        let evidence = sources.unresolved(
            RecordKind::Evidence,
            &serde_json::json!({ "task_id": "kept-change#1", "scenario_id": "cart.add.01" }),
        );
        assert_eq!(
            evidence,
            vec![Unresolved {
                field: "task_id",
                target: "task",
                id: "kept-change#1".into()
            }],
            "the scenario is in the corpus; the task has no tasks.md"
        );
        let subject = sources.unresolved(
            RecordKind::Subject,
            &serde_json::json!({ "change_ids": ["kept-change", "gone"] }),
        );
        assert_eq!(
            subject,
            vec![Unresolved {
                field: "change_ids",
                target: "change",
                id: "gone".into()
            }]
        );
        assert!(
            sources
                .unresolved(
                    RecordKind::Review,
                    &serde_json::json!({ "change_id": "gone" })
                )
                .is_empty(),
            "a review's own pins are not checked"
        );
    }

    #[test]
    fn an_untracked_review_that_git_would_add_counts_and_an_ignored_one_does_not() {
        let dir = repo();
        write(
            dir.path(),
            ".canon/ledger/kind=review/root_scenario_cart.add.01_11111111.json",
            "{\"kind\":\"review\",\"review_id\":\"01J9ZXQ4M2K7V8R3T5W6Y0N1PC\"}",
        );
        write(
            dir.path(),
            ".canon/ledger/kind=evidence/ignored.json",
            "{\"kind\":\"evidence\"}",
        );
        let sources = Sources::load(dir.path()).unwrap();
        assert!(sources.unresolved(RecordKind::Finding, &serde_json::json!({ "change_id": "kept-change", "review_id": "01J9ZXQ4M2K7V8R3T5W6Y0N1PC" })).is_empty());
    }

    #[test]
    fn the_summary_counts_per_kind_of_reference() {
        let dir = repo();
        let sources = Sources::load(dir.path()).unwrap();
        let mut summary = DanglingSummary::default();
        summarize(
            &sources,
            RecordKind::Finding,
            &[
                serde_json::json!({ "change_id": "a" }),
                serde_json::json!({ "change_id": "b" }),
                serde_json::json!({ "change_id": "kept-change" }),
            ],
            &mut summary,
        );
        summarize(
            &sources,
            RecordKind::Evidence,
            &[serde_json::json!({ "task_id": "a#1" })],
            &mut summary,
        );
        assert_eq!(summary.count, 3);
        assert_eq!(
            summary.by_reference,
            BTreeMap::from([
                ("evidence.task_id".to_string(), 1),
                ("finding.change_id".to_string(), 2)
            ])
        );
        assert_eq!(
            summary.describe().as_deref(),
            Some("evidence.task_id 1, finding.change_id 2")
        );
        assert_eq!(DanglingSummary::default().describe(), None);
    }
}
