//! The one read of a change (`changes get`, `changes list`) and the list of briefs (`briefs list`).
//!
//! Every part says [`PartState::Present`], [`PartState::Missing`] (looked, none there) or [`PartState::Unreadable`] (there,
//! and cannot be read); an unreadable part makes `complete` false, so a caller asks again and does not judge.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_gate::staleness::Standing;
use canon_gate::GateContext;
use canon_model::layout::{split_stem, unescape};
use canon_model::{
    paths, ChangeDecision, ChangeId, EvidenceRecord, EvidenceVerdict, EvidenceViolation, Finding,
    FindingDisposition, FindingSeverity, RawRecord, RecordKind, Review,
};
use canon_store::code_commit;
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize as _, Serialize};
use serde_json::{json, Value};

use crate::brief_approve::sha256_hex;
use crate::brief_check::FlowScenarios;
use crate::cli::brief::BriefListArgs;
use crate::cli::change::{ChangeGetArgs, ChangeListArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::code_kept::CodeTrees;
use crate::context::resolve_repo_root;
use crate::dashboard_briefs::BriefFinding;
use crate::files::FileEntry;
use crate::json_out::{LedgerRecord, Report};
use crate::links::{Link, NotCounted, Replacement};
use crate::record_scope::{Evidence, Features, Scope};

/// Whether a part of a change could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PartState {
    Present,
    Missing,
    Unreadable,
}

/// A part that is a list.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Part<T> {
    pub state: PartState,
    pub items: Vec<T>,
}

/// The brief of a change.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefPart {
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The sha256 of the file's bytes: what `texts put --expected` takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// What an approval binds (`sha256:<hex>`): what `briefs approve --digest` takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The findings that stop an approval.
    pub blockers: Vec<BriefFinding>,
    /// The body's sections, in brief order, as `briefs check` reads them.
    pub sections: Vec<crate::brief_check::BriefSection>,
}

/// Where the approval of a change's brief stands.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalPart {
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Who recorded a human's answer for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<canon_model::ApprovalRelay>,
    /// Whether the approval is of the brief as it is now.
    pub current: bool,
}

/// Whether evidence or a review still holds for the commit asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Freshness {
    Current,
    Stale,
    Unknown,
}

/// One ledger record of a change: a review, a finding or evidence.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordItem {
    /// The record's full id: what it is about and the start of its digest.
    pub id: String,
    /// The length of the text the ledger holds it as: its file, and for evidence its line.
    pub bytes: u64,
    /// The sha256 of that text.
    pub sha256: String,
    /// The commit the record was made on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freshness: Option<Freshness>,
    /// The record as the ledger holds it.
    pub record: LedgerRecord,
}

/// A whole change.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeView {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub status: BriefStatus,
    /// False when any part is unreadable.
    pub complete: bool,
    /// One line per part that is there and cannot be read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<String>,
    pub links: Part<Link>,
    /// The changes that replaced this one, as agents recorded them (`changes link --replaced-by`). No verdict turns on it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced_by: Vec<Replacement>,
    /// The changes this one replaced.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<Replacement>,
    pub brief: BriefPart,
    pub approval: ApprovalPart,
    pub reviews: Part<RecordItem>,
    pub findings: Part<RecordItem>,
    pub evidence: Part<RecordItem>,
    pub files: Part<FileEntry>,
    /// The settings, texts and links written since the brief's approval.
    pub moved_since_approval: Vec<crate::write_log::Write>,
    /// The writes answered as done, of any change, that are missing since the git host of a server's records was put back
    /// (0.63). `changes get` alone fills it; absent when none is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_missing: Option<crate::missing::RecordsMissing>,
}

impl Report for ChangeView {}

/// The `changes list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeListReport {
    /// False when any change is incomplete.
    pub complete: bool,
    pub changes: Vec<ChangeView>,
    /// The links with the asked pull request's number that are of another repository.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_counted: Vec<NotCounted>,
    /// The writes answered as done that are missing since the git host of a server's records was put back (0.63);
    /// absent when none is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_missing: Option<crate::missing::RecordsMissing>,
}

impl Report for ChangeListReport {}

/// Where a brief stands, as the list shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BriefStatus {
    /// Waits for the human's approval.
    Waiting,
    Approved,
    /// Edited since its approval.
    Edited,
    Deferred,
    Dropped,
    /// The change has no brief.
    Missing,
    Unreadable,
}

/// One row of `briefs list`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefRow {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub status: BriefStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_digest: Option<String>,
    pub open_findings: u64,
    /// The open ones that are blockers.
    pub open_blockers: u64,
    /// The open ones that should be fixed.
    pub open_should_fix: u64,
}

/// The `briefs list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefListReport {
    /// False when a record or a brief is there and cannot be read.
    pub complete: bool,
    pub briefs: Vec<BriefRow>,
}

impl Report for BriefListReport {}

/// Lets the commit `--rev` names stand for the working tree and `HEAD`, for a command before it reads any code; refused
/// (`INPUT_INVALID`) when the environment names another one.
pub(crate) fn name_commit(rev: Option<&str>) -> Result<(), CliError> {
    match rev.map(code_commit::name) {
        Some(Err(other)) => Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!(
                "--rev names another commit than {}, which names {other}",
                code_commit::CODE_COMMIT_ENV
            ),
        )
        .field("/rev")
        .hint(atip::Hint::text(
            "name the same commit in both, or in one of them",
        ))),
        _ => Ok(()),
    }
}

/// A read the system refused: `REPO_DENIED`, `REPO_UNAVAILABLE` or `REPO_INVALID`, never an empty answer.
pub(crate) fn read_failed(path: &str, error: &std::io::Error) -> CliError {
    crate::read_cause::repo_error_of(
        crate::read_cause::of_io(error),
        format!("cannot read `{path}`: {error}"),
    )
}

pub(crate) fn write_failed(path: &str, error: &std::io::Error) -> CliError {
    crate::cli_error::failed("WRITE_FAILED", format!("cannot write `{path}`: {error}")).hint(
        atip::Hint::text(crate::served::operators(
            "check that the repository is writable and has space, then run the command again",
        )),
    )
}

/// The directory of `change`; `CHANGE_NOT_FOUND` when there is none.
pub(crate) fn change_dir(repo: &Path, change: &ChangeId) -> Result<PathBuf, CliError> {
    let relative = format!("{}/{}", paths::CHANGES_DIR, change.as_str());
    let dir = repo.join(&relative);
    match std::fs::metadata(&dir) {
        Ok(meta) if meta.is_dir() => Ok(dir),
        Ok(_) => Err(not_found(change)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(not_found(change)),
        Err(e) => Err(read_failed(&relative, &e)),
    }
}

fn not_found(change: &ChangeId) -> CliError {
    crate::cli_error::refused("CHANGE_NOT_FOUND", format!("there is no change `{change}`"))
        .field("/id")
        .hint(atip::Hint::text("run `canon briefs list` for the changes"))
}

/// Every change of the repository that has a directory, sorted.
pub(crate) fn change_ids(repo: &Path) -> Result<Vec<ChangeId>, CliError> {
    let entries = match canon_store::eio::read_dir(repo.join(paths::CHANGES_DIR)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read_failed(paths::CHANGES_DIR, &e)),
    };
    let mut slugs = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|e| read_failed(paths::CHANGES_DIR, &e))?;
        if entry.path().is_dir() && entry.file_name() != "archive" {
            slugs.extend(entry.file_name().into_string().ok());
        }
    }
    Ok(slugs
        .iter()
        .filter_map(|slug| ChangeId::parse(slug).ok())
        .collect())
}

/// One ledger record that reads.
struct Stored<T> {
    id: String,
    bytes: u64,
    sha256: String,
    record: T,
    body: Value,
}

impl<T> Stored<T> {
    fn item(&self, commit: Option<&str>, freshness: Option<Freshness>) -> RecordItem {
        RecordItem {
            id: self.id.clone(),
            bytes: self.bytes,
            sha256: self.sha256.clone(),
            commit: commit.map(str::to_string),
            freshness,
            record: LedgerRecord(self.body.clone()),
        }
    }
}

/// The records of one kind: those that read, and the names of the files (for evidence `<file>:<line>`) that do not.
struct Kind<T> {
    records: Vec<Stored<T>>,
    damaged: Vec<String>,
    /// The directory is there and cannot be listed.
    closed: Option<String>,
}

/// The `.json` files in `dir` and in the folders directly below it; none when it is missing.
fn record_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let entries = match canon_store::eio::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            record_files(&path, out)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            out.push(path);
        }
    }
    Ok(())
}

impl<T> Kind<T> {
    /// Nothing loaded yet.
    fn none() -> Kind<T> {
        Kind {
            records: Vec::new(),
            damaged: Vec::new(),
            closed: None,
        }
    }

    /// The record files of `kind` whose name `may` lets by, in order; a folder that does not list closes the kind.
    fn files(&mut self, ledger: &Path, kind: &str, may: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
        let mut files = Vec::new();
        if let Err(e) = record_files(&ledger.join(format!("kind={kind}")), &mut files) {
            self.closed = Some(format!("kind={kind}: {e}"));
        }
        files.retain(|file| {
            file.file_name()
                .and_then(|name| name.to_str())
                .is_none_or(may)
        });
        files.sort();
        files
    }

    /// The files of `kind` that do not read, among those whose name `may` lets by, which alone are opened; no record is held.
    fn damaged_only(
        ledger: &GateContext,
        kind: RecordKind,
        may: &dyn Fn(&str) -> bool,
        reads: impl Fn(&Value) -> bool,
    ) -> Kind<T> {
        let root = &ledger.ctx.ledger_root;
        let mut found = Kind::none();
        let files = found.files(root, kind.as_str(), may);
        let named: Vec<&Path> = files
            .iter()
            .filter_map(|file| file.strip_prefix(root).ok())
            .collect();
        let sound = ledger.records().ledger_tier().read_files(kind, &named);
        let mut sound = sound.unwrap_or_default().into_iter();
        for file in files {
            let sound = sound.next().and_then(Result::ok);
            let Some(id) = file.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let read = match sound {
                Some(raw) => reads(&raw.0),
                None => canon_store::git_tier::read_counted(&file)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                    .is_some_and(|body| reads(&body)),
            };
            if !read {
                found.damaged.push(format!("{id}.json"));
            }
        }
        found
    }

    /// The evidence of `ledger` that does not read; no record is held.
    fn damaged_evidence(ledger: &GateContext, reads: impl Fn(&Value) -> bool) -> Kind<T> {
        let mut found = Kind::none();
        let kind = RecordKind::Evidence;
        match ledger.records().ledger_evidence_located() {
            Ok((records, violations)) => {
                found
                    .damaged
                    .extend(violations.into_iter().map(|violation| violation.subject));
                found.damaged.extend(
                    records
                        .into_iter()
                        .filter(|(_, raw)| {
                            canon_store::partition::resolve_name(kind, &raw.0).is_err()
                                || !reads(&raw.0)
                        })
                        .map(|(path, _)| path.display().to_string()),
                );
            }
            Err(e) => found.closed = Some(format!("kind={}: {e}", kind.as_str())),
        }
        found
    }

    /// Every file of `kind`, or those of `picked` ([`Scope`]), which hold the records asked about.
    fn load(
        ledger: &Path,
        kind: &str,
        picked: Option<Vec<PathBuf>>,
        may: &dyn Fn(&str) -> bool,
        parse: impl Fn(&Value) -> Option<T>,
    ) -> Kind<T> {
        let mut found = Kind {
            records: Vec::new(),
            damaged: Vec::new(),
            closed: None,
        };
        let files = picked.unwrap_or_else(|| found.files(ledger, kind, may));
        for file in files {
            let Some(id) = file.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let read = canon_store::git_tier::read_counted(&file)
                .ok()
                .and_then(|bytes| {
                    let body: Value = serde_json::from_slice(&bytes).ok()?;
                    let record = parse(&body)?;
                    Some(Stored {
                        id: id.to_string(),
                        bytes: bytes.len() as u64,
                        sha256: sha256_hex(&bytes),
                        record,
                        body,
                    })
                });
            match read {
                Some(stored) => found.records.push(stored),
                None => found.damaged.push(format!("{id}.json")),
            }
        }
        found
    }

    /// Evidence in force, each record under the name its content gives it: its file holds others too. `picked` is that of
    /// one change ([`Scope`]).
    fn load_evidence(
        ledger: &Path,
        picked: Option<Evidence>,
        parse: impl Fn(&Value) -> Option<T>,
    ) -> Kind<T> {
        let mut found = Kind {
            records: Vec::new(),
            damaged: Vec::new(),
            closed: None,
        };
        let kind = RecordKind::Evidence;
        let read = match picked {
            Some(picked) => Ok(picked),
            None => GitTier::new(ledger).read_located(kind),
        };
        match read {
            Ok((records, violations)) => found.take_evidence(records, violations, parse),
            Err(e) => found.closed = Some(format!("kind={}: {e}", kind.as_str())),
        }
        found
    }

    fn take_evidence(
        &mut self,
        records: Vec<(PathBuf, Arc<RawRecord>)>,
        violations: Vec<EvidenceViolation>,
        parse: impl Fn(&Value) -> Option<T>,
    ) {
        let kind = RecordKind::Evidence;
        self.damaged
            .extend(violations.into_iter().map(|violation| violation.subject));
        for (path, raw) in records {
            let name = canon_store::partition::resolve_name(kind, &raw.0).ok();
            match name.zip(parse(&raw.0)) {
                Some((name, record)) => {
                    let line = raw.0.to_string();
                    self.records.push(Stored {
                        id: name.stem(),
                        bytes: line.len() as u64,
                        sha256: sha256_hex(line.as_bytes()),
                        record,
                        body: raw.0.clone(),
                    });
                }
                None => self.damaged.push(path.display().to_string()),
            }
        }
        self.records.sort_by(|a, b| a.id.cmp(&b.id));
    }

    /// The files of this kind that do not read and may belong to the change `owns` answers for.
    fn damaged_for(&self, owns: &Owner<'_>) -> Vec<String> {
        self.closed
            .iter()
            .cloned()
            .chain(
                self.damaged
                    .iter()
                    .filter(|name| owns.may_own(name))
                    .cloned(),
            )
            .collect()
    }
}

/// The ids of the scenarios tagged with a flow step of a change.
fn tagged_ids(flows: &crate::brief_check::FlowIndex) -> BTreeSet<String> {
    flows
        .values()
        .flatten()
        .map(|scenario| scenario.id.as_str().to_string())
        .collect()
}

/// Whose records are being read: a change and the scenarios tagged with its flow steps.
struct Owner<'a> {
    change: &'a ChangeId,
    scenarios: BTreeSet<String>,
}

impl Owner<'_> {
    fn task(&self, task: &str) -> bool {
        task.split_once('#')
            .is_some_and(|(change, _)| change == self.change.as_str())
    }

    /// Whether the record file `name` can be this change's: a name that says another owner is left out, and one that
    /// says nothing is counted, so a damaged record is never read as absent.
    fn may_own(&self, name: &str) -> bool {
        let Some(stem) = name.strip_suffix(".json") else {
            // a line of an evidence file
            return true;
        };
        let key = split_stem(stem).map_or(stem, |(key, _)| key);
        let parts: Vec<String> = key
            .split('_')
            .map(|part| unescape(part).unwrap_or_else(|| part.to_string()))
            .collect();
        match parts.as_slice() {
            // A finding: `<change>_<round>_<seq>`.
            [change, round, seq] if round.parse::<u32>().is_ok() && seq.parse::<u32>().is_ok() => {
                change == self.change.as_str()
            }
            [_, axis, id, ..] => match axis.as_str() {
                "change" => id == self.change.as_str(),
                "scenario" => self.scenarios.contains(id),
                "task" => self.task(id),
                "run" => false,
                _ => true,
            },
            _ => true,
        }
    }
}

/// How fresh a record is for the commit asked about.
struct Freshly {
    /// The code tree of the commit asked about.
    now: Option<String>,
    trees: BTreeMap<String, Option<String>>,
    /// The trees kept between calls; `None` when freshness is not asked for at all.
    kept: Option<CodeTrees>,
}

impl Freshly {
    fn tree_of(&mut self, commit: &str) -> Option<&str> {
        let kept = self.kept.as_mut()?;
        self.trees
            .entry(commit.to_string())
            .or_insert_with(|| kept.commit(commit))
            .as_deref()
    }

    fn save(self) {
        if let Some(kept) = self.kept {
            kept.save();
        }
    }

    /// By the code alone: the record saw the code asked about, or other code.
    fn of(&mut self, commit: Option<&str>, tree: Option<&str>) -> Freshness {
        let Some(now) = self.now.clone() else {
            return Freshness::Unknown;
        };
        let seen = match tree {
            Some(tree) => Some(tree.to_string()),
            None => commit.and_then(|commit| self.tree_of(commit).map(str::to_string)),
        };
        match seen {
            Some(seen) if seen == now => Freshness::Current,
            Some(_) => Freshness::Stale,
            None => Freshness::Unknown,
        }
    }

    /// Evidence that passes is judged as the gate judges it: other code need not make it stale when its declared surface
    /// stands.
    fn of_evidence(&mut self, ledger: &GateContext, record: &EvidenceRecord) -> Freshness {
        if self.kept.is_none() {
            return Freshness::Unknown;
        }
        let commit = record.evidence_sha.as_ref().map(canon_model::Sha::as_str);
        let by_code = self.of(commit, record.code_tree.as_deref());
        if (by_code == Freshness::Current && !ledger.ci_run_staleness_active())
            || commit.is_none()
            || record.verification_verdict() != Some(EvidenceVerdict::Faithful)
        {
            return by_code;
        }
        match ledger.standing_alone(record, self.now.as_deref()) {
            Standing::Current => Freshness::Current,
            Standing::Stale => Freshness::Stale,
            Standing::Unknown => Freshness::Unknown,
        }
    }
}

/// The ledger a [`Reader`] asks: its own load, or the one its caller holds.
enum Ledger<'a> {
    Own(Box<GateContext>),
    Lent(&'a GateContext),
}

impl std::ops::Deref for Ledger<'_> {
    type Target = GateContext;

    fn deref(&self) -> &GateContext {
        match self {
            Ledger::Own(ledger) => ledger,
            Ledger::Lent(ledger) => ledger,
        }
    }
}

/// What one call reads of the repository, once for all the changes it answers for.
struct Reader<'a> {
    repo: &'a Path,
    ledger: Ledger<'a>,
    reviews: Kind<Review>,
    findings: Kind<Finding>,
    evidence: Kind<EvidenceRecord>,
    states: Kind<()>,
    freshly: Freshly,
    /// The `.feature` scans [`Scope`] took, for a read of one change.
    features: Option<Features>,
}

impl<'a> Reader<'a> {
    /// Reads what a view of every change takes, or with `one` what the view of that change takes.
    fn open(repo: &'a Path, one: Option<&ChangeId>) -> Result<Reader<'a>, CliError> {
        let ctx = crate::gate::checked_ctx(repo)?;
        let root = ctx.ledger_root.clone();
        let registry = canon_policy::SchemaRegistry::load();
        let scope = match one {
            Some(change) => Scope::of(repo, &root, change),
            None => Scope::whole(&root),
        };
        let ledger = GateContext::load_over(ctx, scope.records, &registry, Utc::now())
            .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
        // The working tree, or the commit that stands for it ([`name_commit`]).
        let mut kept = CodeTrees::open(repo);
        let now = kept.worktree();
        let mut reader = Reader {
            repo,
            ledger: Ledger::Own(Box::new(ledger)),
            reviews: Kind::none(),
            findings: Kind::none(),
            evidence: Kind::load_evidence(&root, scope.evidence, |body| {
                EvidenceRecord::deserialize(body).ok()
            }),
            states: Kind::none(),
            features: scope.features,
            freshly: Freshly {
                now,
                trees: BTreeMap::new(),
                kept: Some(kept),
            },
        };
        reader.load_kinds(scope.reviews, scope.findings, scope.states);
        Ok(reader)
    }

    /// A reader of what does not read, over the `ledger` its caller holds: no record is judged and no code tree built.
    /// [`view_all`] looks at the reviews, findings and decisions, once the scenarios of the changes are known.
    fn of_unreadable(repo: &'a Path, ledger: &'a GateContext) -> Reader<'a> {
        Reader {
            repo,
            ledger: Ledger::Lent(ledger),
            reviews: Kind::none(),
            findings: Kind::none(),
            evidence: Kind::damaged_evidence(ledger, |body| {
                EvidenceRecord::deserialize(body).is_ok()
            }),
            states: Kind::none(),
            features: None,
            freshly: Freshly {
                now: None,
                trees: BTreeMap::new(),
                kept: None,
            },
        }
    }

    /// The reviews, findings and decisions: the files picked, else every one.
    fn load_kinds(
        &mut self,
        reviews: Option<Vec<PathBuf>>,
        findings: Option<Vec<PathBuf>>,
        states: Option<Vec<PathBuf>>,
    ) {
        let root = self.ledger.ctx.ledger_root.clone();
        let may = |_: &str| true;
        self.reviews = Kind::load(&root, "review", reviews, &may, |body| {
            Review::deserialize(body).ok()
        });
        self.findings = Kind::load(&root, "finding", findings, &may, |body| {
            Finding::from_body(body).ok()
        });
        self.states = Kind::load(&root, "change_state", states, &may, |body| {
            canon_model::ChangeState::deserialize(body).ok().map(|_| ())
        });
    }

    /// [`Self::load_kinds`] for [`Self::of_unreadable`]: the files whose name `may` lets by that do not read.
    fn look_for_damage(&mut self, may: &dyn Fn(&str) -> bool) {
        let ledger: &GateContext = &self.ledger;
        let reviews = Kind::damaged_only(ledger, RecordKind::Review, may, |body| {
            Review::deserialize(body).is_ok()
        });
        let findings = Kind::damaged_only(ledger, RecordKind::Finding, may, |body| {
            Finding::from_body(body).is_ok()
        });
        let states = Kind::damaged_only(ledger, RecordKind::ChangeState, may, |body| {
            canon_model::ChangeState::deserialize(body).is_ok()
        });
        (self.reviews, self.findings, self.states) = (reviews, findings, states);
    }

    /// The findings of `change`, each at its latest version, by round and seq.
    fn findings_of(&self, change: &ChangeId) -> Vec<&Stored<Finding>> {
        let mut latest: BTreeMap<(u32, u32, String), &Stored<Finding>> = BTreeMap::new();
        for stored in &self.findings.records {
            let finding = &stored.record;
            if &finding.change_id != change {
                continue;
            }
            let key = (finding.round, finding.seq, finding.identity_key());
            let held = latest.entry(key).or_insert(stored);
            let version = |f: &Stored<Finding>| (f.record.envelope.at, f.record.envelope.schema);
            if version(stored) > version(held) {
                *held = stored;
            }
        }
        latest.into_values().collect()
    }

    fn status(&self, change: &ChangeId, approval: Option<&crate::brief::Approval>) -> BriefStatus {
        let state = crate::change_state::current_state(&self.ledger.change_states, change);
        match (state.map(|state| state.state), approval) {
            (Some(ChangeDecision::Deferred), _) => BriefStatus::Deferred,
            (Some(ChangeDecision::Dropped), _) => BriefStatus::Dropped,
            (_, Some(approval)) if approval.approved() => BriefStatus::Approved,
            (_, Some(crate::brief::Approval::Changed { .. })) => BriefStatus::Edited,
            (_, Some(_)) => BriefStatus::Waiting,
            (_, None) => BriefStatus::Missing,
        }
    }

    /// The brief's text, `None` when there is none. `Err` says why the one that is there does not read.
    fn text(&self, change: &ChangeId) -> Result<Option<(PathBuf, String)>, String> {
        let file = self
            .repo
            .join(paths::CHANGES_DIR)
            .join(change.as_str())
            .join("brief.md");
        match canon_store::eio::read_to_string(&file) {
            Ok(text) => Ok(Some((file, text))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}/{change}/brief.md: {e}", paths::CHANGES_DIR)),
        }
    }

    fn brief(
        &self,
        change: &ChangeId,
        text: Option<(PathBuf, String)>,
        scenarios: &FlowScenarios<'_>,
        lines: &mut Vec<String>,
    ) -> BriefPart {
        let mut part = BriefPart {
            state: PartState::Missing,
            bytes: None,
            sha256: None,
            approval_digest: None,
            body: None,
            blockers: Vec::new(),
            sections: Vec::new(),
        };
        let Some((file, text)) = text else {
            return part;
        };
        part.state = PartState::Present;
        part.bytes = Some(text.len() as u64);
        part.sha256 = Some(sha256_hex(text.as_bytes()));
        let judged = crate::brief_bind::bind(self.repo, &text).and_then(|(digest, _)| {
            let checked = crate::brief_check::check_text(
                self.repo,
                change.clone(),
                &file,
                &text,
                Some(&self.ledger),
                Some(scenarios),
            )?;
            Ok((digest, checked))
        });
        match judged {
            Ok((digest, checked)) => {
                part.approval_digest = Some(digest);
                part.blockers =
                    crate::brief_approve::approval_blockers(&checked.evaluation.findings)
                        .into_iter()
                        .map(|f| BriefFinding {
                            level: f.level,
                            fixed: f.fixed,
                            rule: f.rule.clone(),
                            line: f.line,
                            message: f.excerpt.clone(),
                            hint: f.hint.clone(),
                            section: f.section.clone(),
                            blocks_approval: true,
                        })
                        .collect();
                part.sections = crate::brief_check::parse_sections(&text);
            }
            Err(e) => {
                part.state = PartState::Unreadable;
                lines.push(format!(
                    "brief: {}/{change}/brief.md: {}",
                    paths::CHANGES_DIR,
                    e.message()
                ));
            }
        }
        part.body = Some(text);
        part
    }

    fn approval(
        &self,
        change: &ChangeId,
        approval: Option<&crate::brief::Approval>,
        owner: &Owner<'_>,
        lines: &mut Vec<String>,
    ) -> ApprovalPart {
        let head = crate::change_state::approved_head(&self.ledger.change_states, change);
        let damaged: Vec<String> = self
            .states
            .closed
            .iter()
            .cloned()
            .chain(
                self.states
                    .damaged
                    .iter()
                    // A change-state file is named `<change>_<digest>`.
                    .filter(|name| {
                        name.strip_suffix(".json")
                            .and_then(split_stem)
                            .is_none_or(|(key, _)| key == owner.change.as_str())
                    })
                    .cloned(),
            )
            .collect();
        let given = approval.is_some_and(|a| !matches!(a, crate::brief::Approval::Missing));
        let state = if !damaged.is_empty() {
            PartState::Unreadable
        } else if head.is_some() || given {
            PartState::Present
        } else {
            PartState::Missing
        };
        lines.extend(damaged.into_iter().map(|file| format!("approval: {file}")));
        ApprovalPart {
            state,
            approver: head.as_ref().map(|head| head.approver.clone()),
            at: head.as_ref().map(|head| head.envelope.at.to_rfc3339()),
            digest: head.as_ref().and_then(|head| head.brief_digest.clone()),
            relay: head.and_then(|head| head.relay),
            current: approval.is_some_and(crate::brief::Approval::covers_text),
        }
    }

    fn view(&mut self, change: &ChangeId, scenarios: &FlowScenarios<'_>) -> ChangeView {
        let mut lines = Vec::new();
        let owner = Owner {
            change,
            scenarios: match scenarios.of(change) {
                Ok(flows) => tagged_ids(flows),
                Err(e) => {
                    lines.push(format!("evidence: the feature files do not read: {e}"));
                    BTreeSet::new()
                }
            },
        };
        let (text, unread) = match self.text(change) {
            Ok(text) => (text, None),
            Err(why) => (None, Some(why)),
        };
        let approval = text.as_ref().map(|(_, text)| {
            crate::brief::approval_in(self.repo, &self.ledger.change_states, change, text)
        });
        let title = text
            .as_ref()
            .and_then(|(_, text)| crate::brief_approve::brief_title(text));
        let mut brief = self.brief(change, text, scenarios, &mut lines);
        if let Some(why) = unread {
            brief.state = PartState::Unreadable;
            lines.push(format!("brief: {why}"));
        }
        let status = if brief.state == PartState::Unreadable {
            BriefStatus::Unreadable
        } else {
            self.status(change, approval.as_ref())
        };
        let approval = self.approval(change, approval.as_ref(), &owner, &mut lines);

        let mut reviews = Vec::new();
        for stored in &self.reviews.records {
            let review = &stored.record;
            let named = review.change_id.as_ref() == Some(change);
            let scenario = review
                .scenario_id
                .as_ref()
                .is_some_and(|id| owner.scenarios.contains(id.as_str()));
            if named || scenario {
                let commit = Some(review.pin.as_str()).filter(|pin| !pin.is_empty());
                let freshness = self.freshly.of(commit, review.code_tree.as_deref());
                reviews.push(stored.item(commit, Some(freshness)));
            }
        }
        let mut findings = Vec::new();
        let current: Vec<(RecordItem, Option<String>)> = self
            .findings_of(change)
            .into_iter()
            .map(|stored| {
                let commit = stored
                    .record
                    .reviewed_sha
                    .as_ref()
                    .map(|sha| sha.as_str().to_string());
                (stored.item(commit.as_deref(), None), commit)
            })
            .collect();
        for (mut item, commit) in current {
            item.freshness = Some(self.freshly.of(commit.as_deref(), None));
            findings.push(item);
        }
        let mut evidence = Vec::new();
        for stored in &self.evidence.records {
            let record = &stored.record;
            let task = record
                .task_id
                .as_ref()
                .is_some_and(|task| owner.task(task.as_str()));
            let scenario = record
                .scenario_id
                .as_ref()
                .is_some_and(|id| owner.scenarios.contains(id.as_str()));
            if task || scenario {
                let commit = record.evidence_sha.as_ref().map(canon_model::Sha::as_str);
                let freshness = self.freshly.of_evidence(&self.ledger, record);
                evidence.push(stored.item(commit, Some(freshness)));
            }
        }
        let reviews = part(
            "reviews",
            reviews,
            self.reviews.damaged_for(&owner),
            &mut lines,
        );
        let findings = part(
            "findings",
            findings,
            self.findings.damaged_for(&owner),
            &mut lines,
        );
        let evidence = part(
            "evidence",
            evidence,
            self.evidence.damaged_for(&owner),
            &mut lines,
        );

        let files = match crate::files::entries(self.repo, change) {
            Ok(files) => {
                let damaged = files
                    .iter()
                    .filter(|file| file.state == PartState::Unreadable)
                    .map(|file| file.path.clone())
                    .collect();
                part("files", files, damaged, &mut lines)
            }
            Err(why) => part("files", Vec::new(), vec![why], &mut lines),
        };
        let (links, replaced_by) = match crate::links::load(self.repo, change.as_str()) {
            Ok(held) => (
                part("links", held.links, Vec::new(), &mut lines),
                held.replaced_by,
            ),
            Err(why) => (part("links", Vec::new(), vec![why], &mut lines), Vec::new()),
        };
        let moved_since_approval =
            crate::write_log::since_approval(self.repo, change, &self.ledger.change_states)
                .unwrap_or_else(|e| {
                    lines.push(format!("movedSinceApproval: {}", e.message()));
                    Vec::new()
                });
        ChangeView {
            id: change.as_str().to_string(),
            change: change.as_str().to_string(),
            title,
            status,
            complete: lines.is_empty(),
            unreadable: lines,
            links,
            replaced_by,
            replaces: Vec::new(),
            brief,
            approval,
            reviews,
            findings,
            evidence,
            files,
            moved_since_approval,
            records_missing: None,
        }
    }

    fn row(&self, change: &ChangeId) -> (BriefRow, bool) {
        let text = self.text(change);
        let head = crate::change_state::approved_head(&self.ledger.change_states, change);
        let (status, title, digest, complete) = match &text {
            Ok(text) => {
                let approval = text.as_ref().map(|(_, text)| {
                    crate::brief::approval_in(self.repo, &self.ledger.change_states, change, text)
                });
                (
                    self.status(change, approval.as_ref()),
                    text.as_ref()
                        .and_then(|(_, text)| crate::brief_approve::brief_title(text)),
                    text.as_ref()
                        .and_then(|(_, text)| crate::brief_bind::bind(self.repo, text).ok())
                        .map(|(digest, _)| digest),
                    true,
                )
            }
            Err(_) => (BriefStatus::Unreadable, None, None, false),
        };
        let (mut open_findings, mut open_blockers, mut open_should_fix) = (0, 0, 0);
        for stored in self.findings_of(change) {
            if stored.record.disposition() != FindingDisposition::Open {
                continue;
            }
            open_findings += 1;
            match stored.record.severity {
                FindingSeverity::Blocker => open_blockers += 1,
                FindingSeverity::ShouldFix => open_should_fix += 1,
                FindingSeverity::Note => {}
            }
        }
        let row = BriefRow {
            id: change.as_str().to_string(),
            change: change.as_str().to_string(),
            title,
            status,
            approver: head.as_ref().map(|head| head.approver.clone()),
            at: head.map(|head| head.envelope.at.to_rfc3339()),
            approval_digest: digest,
            open_findings,
            open_blockers,
            open_should_fix,
        };
        (row, complete)
    }
}

/// A list part: unreadable when anything of it is, else missing when empty.
fn part<T>(name: &str, items: Vec<T>, damaged: Vec<String>, lines: &mut Vec<String>) -> Part<T> {
    let state = if !damaged.is_empty() {
        PartState::Unreadable
    } else if items.is_empty() {
        PartState::Missing
    } else {
        PartState::Present
    };
    lines.extend(damaged.into_iter().map(|why| format!("{name}: {why}")));
    Part { state, items }
}

/// One line per part of `changes` that is there and cannot be read, ``change `<id>`: `` first, a change that is not found
/// being such a part; empty when all of them read. They are asked of `ledger`, the one load of the caller, and a ledger that
/// did not load is the one line.
pub fn unreadable(
    repo: &Path,
    changes: &[ChangeId],
    ledger: Result<&GateContext, &CliError>,
) -> Vec<String> {
    let line = |change: &str, part: &str| format!("change `{change}`: {part}");
    let mut lines = Vec::new();
    let mut there = Vec::with_capacity(changes.len());
    for change in changes {
        match change_dir(repo, change) {
            Ok(_) => there.push(change.clone()),
            Err(e) => lines.push(line(change.as_str(), e.message())),
        }
    }
    if there.is_empty() {
        return lines;
    }
    let views = ledger
        .map_err(|e| e.message().to_string())
        .and_then(|ledger| {
            view_all(&mut Reader::of_unreadable(repo, ledger), &there)
                .map_err(|e| e.message().to_string())
        });
    match views {
        Ok(views) => lines.extend(views.iter().flat_map(|view| {
            view.unreadable
                .iter()
                .map(move |part| line(&view.change, part))
        })),
        Err(why) => lines.push(why),
    }
    lines
}

/// The number of writes on record: the commits of the ref that holds the history of `.canon/`, when a server names one.
fn revision(repo: &Path) -> Option<u64> {
    let reference = code_commit::records_ref()?;
    let counted = GitCall::new(repo)
        .args(["rev-list", "--count", reference, "--"])
        .run()
        .ok()?;
    String::from_utf8(counted.stdout).ok()?.trim().parse().ok()
}

/// `meta.x-canon`: the revision of the records, where a server keeps them, and the commit freshness was judged for.
/// Outside `data` no member is null (ATIP-0001 1.4): what there is none of is left out.
fn about(repo: &Path) -> Value {
    let mut about = json!({});
    if let Some(revision) = revision(repo) {
        about["revision"] = json!(revision);
    }
    if let Ok(commit) = crate::git_rev::resolve_rev(repo, crate::git_rev::DEFAULT_REV) {
        about["commit"] = json!(commit);
    }
    json!({ "x-canon": about })
}

/// The views of `changes`, and the ledger reading they share.
fn views(repo: &Path, changes: &[ChangeId]) -> Result<Vec<ChangeView>, CliError> {
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let mut reader = Reader::open(repo, None)?;
    let views = view_all(&mut reader, changes)?;
    reader.freshly.save();
    Ok(views)
}

/// The view of `change` alone, from the records it turns on (#374).
fn view_one(repo: &Path, change: &ChangeId) -> Result<Vec<ChangeView>, CliError> {
    let mut reader = Reader::open(repo, Some(change))?;
    let views = view_all(&mut reader, std::slice::from_ref(change))?;
    reader.freshly.save();
    Ok(views)
}

fn view_all(reader: &mut Reader<'_>, changes: &[ChangeId]) -> Result<Vec<ChangeView>, CliError> {
    let repo = reader.repo;
    // the reader is borrowed by each view, so the flow index holds these on its own
    let states = reader.ledger.scenario_states.clone();
    let scenarios = match reader.features.take() {
        Some(features) => FlowScenarios::made(
            repo,
            &states,
            crate::record_scope::flows(repo, &states, &features),
        ),
        None => FlowScenarios::lazy(repo, &states),
    };
    // only what does not read is asked for: a record whose name says another owner is never reported, so never opened
    if matches!(reader.ledger, Ledger::Lent(_)) {
        let owners: Vec<Owner<'_>> = changes
            .iter()
            .map(|change| Owner {
                change,
                scenarios: scenarios.of(change).map_or_default(tagged_ids),
            })
            .collect();
        reader.look_for_damage(&|name| owners.iter().any(|owner| owner.may_own(name)));
    }
    let replacements = crate::links::replacements(repo)?;
    Ok(changes
        .iter()
        .map(|change| {
            let mut view = reader.view(change, &scenarios);
            view.replaces = crate::links::replaced_of(&replacements, change);
            view
        })
        .collect())
}

fn human(view: &ChangeView) {
    println!(
        "{}  {}{}",
        view.change,
        word(view.status),
        if view.complete { "" } else { "  (incomplete)" }
    );
    println!(
        "  reviews {}, findings {}, evidence {}, files {}, links {}",
        view.reviews.items.len(),
        view.findings.items.len(),
        view.evidence.items.len(),
        view.files.items.len(),
        view.links.items.len()
    );
    // a commit a server filled in reads apart from one the reviewer named
    for (kind, items) in [
        ("review", &view.reviews.items),
        ("finding", &view.findings.items),
    ] {
        for item in items {
            if item.record.0["commit_defaulted"] == true {
                println!(
                    "  {kind} by {} on {} (defaulted)",
                    item.record.0["reviewer"].as_str().unwrap_or_default(),
                    item.commit
                        .as_deref()
                        .and_then(|commit| commit.get(..8))
                        .unwrap_or_default()
                );
            }
        }
    }
    for one in &view.replaced_by {
        println!(
            "  replaced by {}, recorded by {}: {}",
            one.change, one.actor, one.reason
        );
    }
    for one in &view.replaces {
        println!(
            "  replaces {}, recorded by {}: {}",
            one.change, one.actor, one.reason
        );
    }
    for line in &view.unreadable {
        println!("  unreadable: {line}");
    }
    for write in &view.moved_since_approval {
        println!(
            "  moved since approval: {} by {}",
            write.target, write.actor
        );
    }
}

fn word(status: BriefStatus) -> &'static str {
    match status {
        BriefStatus::Waiting => "waiting",
        BriefStatus::Approved => "approved",
        BriefStatus::Edited => "edited",
        BriefStatus::Deferred => "deferred",
        BriefStatus::Dropped => "dropped",
        BriefStatus::Missing => "missing",
        BriefStatus::Unreadable => "unreadable",
    }
}

pub(crate) fn run_get(args: &ChangeGetArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    let view = name_commit(args.rev.as_deref())
        .and_then(|()| change_dir(&repo, &args.change_id))
        .and_then(|_| view_one(&repo, &args.change_id));
    match view.map(|views| views.into_iter().next()) {
        Ok(Some(mut view)) => {
            view.records_missing = crate::missing::told(&repo);
            if args.json {
                crate::json_out::data_with_meta("changes get", &view, about(&repo));
            } else {
                human(&view);
            }
            0
        }
        Ok(None) => not_found(&args.change_id).emit("canon changes get", args.json),
        Err(e) => e.emit("canon changes get", args.json),
    }
}

pub(crate) fn run_list(args: &ChangeListArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    let listed = name_commit(args.rev.as_deref())
        .and_then(|()| match &args.pull_request {
            Some(asked) => crate::links::for_pull_request(&repo, asked, &[])
                .map(|linked| (linked.changes, linked.not_counted)),
            None => change_ids(&repo).map(|changes| (changes, Vec::new())),
        })
        .and_then(|(changes, not_counted)| {
            let (changes, page) = crate::paging::paginate(
                "changes list",
                changes,
                |change| change.as_str().to_string(),
                &args.page.page(),
            )?;
            Ok((views(&repo, &changes)?, page, not_counted))
        });
    match listed {
        Ok((changes, page, not_counted)) => {
            let records_missing = crate::missing::told(&repo);
            if args.json {
                let mut meta = about(&repo);
                meta["page"] = json!(page);
                let report = ChangeListReport {
                    complete: changes.iter().all(|change| change.complete),
                    changes,
                    not_counted,
                    records_missing,
                };
                crate::json_out::data_with_meta("changes list", &report, meta);
            } else {
                for view in &changes {
                    human(view);
                }
                for link in &not_counted {
                    println!(
                        "not counted, another repository: {} {}",
                        link.change, link.url
                    );
                }
                if let Some(line) = page.human_line() {
                    println!("{line}");
                }
            }
            0
        }
        Err(e) => e.emit("canon changes list", args.json),
    }
}

pub(crate) fn run_briefs(args: &BriefListArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    let listed = change_ids(&repo)
        .map(|changes| {
            changes
                .into_iter()
                .filter(|change| {
                    repo.join(paths::CHANGES_DIR)
                        .join(change.as_str())
                        .join("brief.md")
                        .exists()
                })
                .collect::<Vec<_>>()
        })
        .and_then(|changes| {
            crate::paging::paginate(
                "briefs list",
                changes,
                |change| change.as_str().to_string(),
                &args.page.page(),
            )
        })
        .and_then(|(changes, page)| {
            let reader = Reader::open(&repo, None)?;
            let mut complete =
                reader.findings.damaged.is_empty() && reader.states.damaged.is_empty();
            let briefs = changes
                .iter()
                .map(|change| {
                    let (row, read) = reader.row(change);
                    complete &= read;
                    row
                })
                .collect();
            reader.freshly.save();
            Ok((BriefListReport { complete, briefs }, page))
        });
    match listed {
        Ok((report, page)) => {
            if args.json {
                crate::json_out::data_with_meta("briefs list", &report, page.to_json());
            } else {
                for row in &report.briefs {
                    println!(
                        "{}  {}  open findings {}  {}",
                        row.change,
                        word(row.status),
                        row.open_findings,
                        row.title.as_deref().unwrap_or_default()
                    );
                }
                if let Some(line) = page.human_line() {
                    println!("{line}");
                }
            }
            0
        }
        Err(e) => e.emit("canon briefs list", args.json),
    }
}
