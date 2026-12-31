//! The records a canon server answered as done and no longer has, because the git host that holds them was put back to an
//! older state (`canon records missing`), and what they stop: a change they touched cannot be judged
//! ([`Missing::stops`]).
//!
//! The server keeps its own last commit under two refs, and canon reads nothing else to know that records are missing:
//!
//! - `refs/canon/replaced/<commit>`, an annotated tag on that commit. Its message is one line of JSON: how many writes
//!   it holds that the host does not (`writes`), when that was noticed (`at`) and the commit of the host (`by`).
//! - `refs/canon/confirmed/<commit>`, once the server's operator settled it. The tag beside it then says nothing more.
//!
//! The missing writes are the commits of `<commit>` that are not in `by` and carry a `Canon-Operation` trailer. Only a run of
//! a server looks for the tags ([`kept`]): without an unsettled one that costs one ref lookup, and elsewhere nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::GateContext;
use canon_gate::spec_coverage::{adopted_change_ids, latest_scenarios, latest_subjects};
use canon_model::evidence_file::{identity, is_summary};
use canon_model::{ChangeId, Finding, FindingDisposition, FindingSeverity, RecordKind, paths};
use canon_policy::SchemaRegistry;
use canon_store::code_commit;
use canon_store::git::GitCall;
use chrono::{DateTime, SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::brief_check::FlowChangesIndex;
use crate::cat_file::CatFile;
use crate::cli::records::RecordsMissingArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::json_out::Report;

const REPLACED: &str = "refs/canon/replaced/";
const CONFIRMED: &str = "refs/canon/confirmed/";

/// What canon writes under `.canon/` that is no record: receipts, stored bytes, what it derives, and the log that
/// accompanies a write of a text or a link.
const NO_RECORD: [&str; 9] = [
    ".canon/artifacts/",
    ".canon/audit/",
    ".canon/dashboard-snapshot/",
    ".canon/index/",
    ".canon/ingest/",
    ".canon/learn/",
    ".canon/migrate/",
    ".canon/migrate-backup/",
    ".canon/writes.jsonl",
];

/// The rules under `.canon/`: the policy, its approval, the workflow definitions, the vocabulary and the overlays. A
/// settings file outside it (`canon.yaml`, a workflow folder) is one as well.
const RULES: [&str; 5] = [
    paths::POLICY_FILE,
    paths::POLICY_APPROVAL_FILE,
    paths::VOCAB_DIR,
    paths::PLUGINS_DIR,
    ".canon/workflows",
];

/// One commit the server keeps because the git host does not have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    /// The commit, by its full id: what the server's operator confirms.
    pub commit: String,
    /// When the server noticed that the host was put back.
    pub at: String,
    /// How many writes answered as done it holds that the current records do not.
    pub writes: u64,
    /// The commit of the host that was taken instead.
    #[serde(skip)]
    #[schemars(skip)]
    by: String,
}

/// That records are missing, as every read says it: how many writes and where the server keeps them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordsMissing {
    pub writes: u64,
    pub kept: Vec<Kept>,
}

impl RecordsMissing {
    /// The sentence a person reads.
    pub fn line(&self) -> String {
        let one = self.writes == 1;
        let times: Vec<String> = self.kept.iter().map(|kept| minute(&kept.at)).collect();
        format!(
            "{} {} answered as done {} not in the current records: the git host was put back at {}. The server keeps {} as {}; \"canon records missing\" lists them, and the server's operator ends this",
            self.writes,
            if one { "write" } else { "writes" },
            if one { "is" } else { "are" },
            times.join(" and "),
            if one { "it" } else { "them" },
            self.places(),
        )
    }

    /// The commits, short.
    fn places(&self) -> String {
        let short: Vec<&str> = self.kept.iter().map(|kept| short(&kept.commit)).collect();
        short.join(" and ")
    }
}

fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

/// `2026-12-25 10:41 UTC`, or `at` as it is when it is no time.
fn minute(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map_or_else(
        |_| at.to_string(),
        |time| {
            time.with_timezone(&Utc)
                .format("%Y-%m-%d %H:%M UTC")
                .to_string()
        },
    )
}

fn unread(why: impl std::fmt::Display) -> CliError {
    crate::read_cause::repo_error(format!(
        "whether records are missing since the git host was put back cannot be read: {why}"
    ))
}

/// The commits the server keeps that its operator has not settled; `None` when there is none, and in every repository that no
/// server runs canon in, whatever tags it has.
///
/// # Errors
/// When a server's refs cannot be read. A tag that does not say what it holds is such an error too: it is never read as
/// "nothing is missing".
pub(crate) fn kept(repo: &Path) -> Result<Option<RecordsMissing>, CliError> {
    #[derive(Deserialize)]
    struct Facts {
        writes: u64,
        at: String,
        by: String,
    }
    if !crate::served::served() {
        return Ok(None);
    }
    let listed = GitCall::new(repo)
        .args([
            "for-each-ref",
            "--format=%(refname)%09%(contents:subject)",
            REPLACED,
            CONFIRMED,
        ])
        .run()
        .map_err(unread)?
        .stdout;
    if listed.is_empty() {
        return Ok(None);
    }
    let listed = String::from_utf8_lossy(&listed);
    let settled: BTreeSet<&str> = listed
        .lines()
        .filter_map(|line| line.split('\t').next()?.strip_prefix(CONFIRMED))
        .collect();
    let mut kept = Vec::new();
    for line in listed.lines() {
        let (name, facts) = line.split_once('\t').unwrap_or((line, ""));
        let Some(commit) = name
            .strip_prefix(REPLACED)
            .filter(|commit| !settled.contains(commit))
        else {
            continue;
        };
        let facts: Facts = serde_json::from_str(facts)
            .map_err(|e| unread(format!("the tag `{name}` does not say what it holds: {e}")))?;
        let (Some(commit), Some(by)) = (
            code_commit::commit_id(commit),
            code_commit::commit_id(&facts.by),
        ) else {
            return Err(unread(format!("the tag `{name}` names no commit")));
        };
        kept.push(Kept {
            commit,
            at: facts.at,
            writes: facts.writes,
            by,
        });
    }
    kept.sort_by(|a, b| (&a.at, &a.commit).cmp(&(&b.at, &b.commit)));
    Ok((!kept.is_empty()).then(|| RecordsMissing {
        writes: kept.iter().map(|kept| kept.writes).sum(),
        kept,
    }))
}

/// [`kept`] for a read that goes on whatever it says: refs that cannot be read are a warning.
pub(crate) fn told(repo: &Path) -> Option<RecordsMissing> {
    kept(repo).unwrap_or_else(|error| {
        crate::json_out::warn("LEDGER_RECORDS_UNREADABLE", error.message().to_string());
        None
    })
}

/// Why a missing record is marked: it could have stopped a change, or it changed the rules changes are judged by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Mark {
    /// A review that did not sign, or that asked for a revision of the brief.
    RefusedReview,
    /// An open blocker.
    BlockingFinding,
    /// A decision that took a change's approval away: deferred, dropped or reopened.
    WithdrawnApproval,
    /// Evidence, a divergence or the verification of a workflow step that says the behavior is not there.
    FailingEvidence,
    /// An edit of the policy or the settings.
    RulesEdit,
}

impl Mark {
    const fn words(self) -> &'static str {
        match self {
            Self::RefusedReview => "refused review",
            Self::BlockingFinding => "blocking finding",
            Self::WithdrawnApproval => "withdrawn approval",
            Self::FailingEvidence => "failing evidence",
            Self::RulesEdit => "edit of the rules",
        }
    }
}

/// One missing record.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingRecord {
    /// The record's full id, its key and digest; for a text, a file or a setting its path.
    pub id: String,
    /// The kind of the record (`review`, `finding`, …), else `brief`, `links`, `file`, `scenarios`, `settings` or `other`.
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
    /// The changes it touched, which the gate does not judge until the server's operator settled it. Empty for a record
    /// that belongs to no change: then every change is stopped.
    pub changes: Vec<ChangeId>,
    /// What it is about: `scenario cart.add.01`, `brief of add-cart`, `finding 1.2 of add-cart`.
    pub subject: String,
    /// What it said, in its writer's words where it has some.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The write took the record away instead of adding it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// The missing write it came with.
    pub commit: String,
    /// The commit the server keeps that write in ([`Kept::commit`]).
    pub kept: String,
}

/// One missing write: a call that was answered as done.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingWrite {
    pub commit: String,
    pub kept: String,
    /// The operation, `reviews.scenario`.
    pub operation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub at: String,
    /// What it wrote. Empty for a call that left only its receipt.
    pub records: Vec<MissingRecord>,
}

/// The changes the gate does not judge.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stopped {
    /// A missing record belongs to no change, so every change is stopped.
    pub every: bool,
    pub changes: BTreeSet<ChangeId>,
}

/// `canon records missing`: the records that were answered as done and are not in the current records.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingReport {
    /// The commits the server keeps and its operator has not settled.
    pub kept: Vec<Kept>,
    /// The missing writes, oldest first.
    pub writes: Vec<MissingWrite>,
    /// The marked records of changes that are still open and that have no newer one of their kind: the same finding, or a
    /// review of the same subject. The server's operator can settle a commit once no record here names it as `kept`. An
    /// edit of the rules is of no change and is never here.
    pub open: Vec<MissingRecord>,
    pub stopped: Stopped,
}

impl Report for MissingReport {}

/// A link of a change to a pull request, a branch or a commit that only a missing write holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MissingLink {
    pub change: ChangeId,
    pub url: String,
}

/// Everything the missing writes hold.
#[derive(Debug)]
pub(crate) struct Missing {
    pub told: RecordsMissing,
    pub report: MissingReport,
    pub links: Vec<MissingLink>,
}

impl Missing {
    /// Whether a check of `judged` (`None`: of the whole repository) can give no verdict.
    pub(crate) fn stops(&self, judged: Option<&[ChangeId]>) -> bool {
        let stopped = &self.report.stopped;
        match judged {
            None => stopped.every || !stopped.changes.is_empty(),
            Some(judged) => judged
                .iter()
                .any(|change| stopped.every || stopped.changes.contains(change)),
        }
    }

    /// The one line that says why the gate gives no verdict on `judged`, who ends it, and what shows the list.
    pub(crate) fn reason(&self, judged: Option<&[ChangeId]>) -> String {
        let stopped = &self.report.stopped;
        let what = if stopped.every {
            "one of them belongs to no change, so no change can be judged".to_string()
        } else {
            let names: Vec<String> = stopped
                .changes
                .iter()
                .filter(|change| judged.is_none_or(|judged| judged.contains(change)))
                .map(|change| format!("`{change}`"))
                .collect();
            format!("they touched {}, which cannot be judged", names.join(", "))
        };
        format!(
            "records are missing since the git host was put back ({} write(s), kept as {}): {what}; the server's operator ends this, not the author of a change; `canon records missing` lists them",
            self.told.writes,
            self.told.places(),
        )
    }
}

// ---------------------------------------------------------------------------------------------- the missing commits

/// One file a missing write changed: its path, and its blob before and after.
struct Touched {
    path: String,
    old: Option<String>,
    new: Option<String>,
}

/// The missing writes of `kept`, oldest first, without what they wrote.
fn writes_of(repo: &Path, kept: &Kept) -> Result<Vec<MissingWrite>, CliError> {
    let trailer = |key: &str| format!("%(trailers:key={key},valueonly,separator=%x2C)");
    let format = format!(
        "--format=%H%x1f{}%x1f{}%x1f{}%x1f%cI%x1e",
        trailer("Canon-Operation"),
        trailer("Canon-Actor"),
        trailer("Canon-Session")
    );
    let without = format!("^{}", kept.by);
    let out = GitCall::new(repo)
        .args([
            "log",
            "--reverse",
            "--topo-order",
            "--grep=^Canon-Operation: ",
            &format,
            &kept.commit,
            &without,
            "--",
        ])
        .run()
        .map_err(unread)?;
    let some = |text: &str| (!text.is_empty()).then(|| text.to_string());
    Ok(String::from_utf8_lossy(&out.stdout)
        .split('\x1e')
        .map(str::trim_start)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let mut parts = entry.split('\x1f');
            let mut next = || parts.next().unwrap_or_default();
            MissingWrite {
                commit: next().to_string(),
                kept: kept.commit.clone(),
                operation: next().to_string(),
                actor: some(next()),
                session: some(next()),
                at: utc(next()),
                records: Vec::new(),
            }
        })
        .collect())
}

/// `at` in UTC to the second, as it is when it is no time.
fn utc(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map_or_else(
        |_| at.to_string(),
        |time| {
            time.with_timezone(&Utc)
                .to_rfc3339_opts(SecondsFormat::Secs, true)
        },
    )
}

/// What each of `writes` changed, by its commit.
fn touched_by(
    repo: &Path,
    writes: &[MissingWrite],
) -> Result<BTreeMap<String, Vec<Touched>>, CliError> {
    let mut asked = String::new();
    for write in writes {
        asked.push_str(&write.commit);
        asked.push('\n');
    }
    let out = GitCall::new(repo)
        .args([
            "diff-tree",
            "--stdin",
            "-m",
            "-r",
            "-z",
            "--raw",
            "--no-abbrev",
            "--no-renames",
        ])
        .stdin(asked.as_bytes())
        .tree_listing()
        .run()
        .map_err(unread)?;
    let mut found: BTreeMap<String, Vec<Touched>> = BTreeMap::new();
    let mut current = String::new();
    let text = String::from_utf8_lossy(&out.stdout);
    let mut fields = text.split_terminator('\0');
    while let Some(field) = fields.next() {
        // `:<mode> <mode> <blob> <blob> <status>` with the path after it, else the commit the next ones are of
        let Some(facts) = field.strip_prefix(':') else {
            current = field.trim().to_string();
            continue;
        };
        let blobs: Vec<&str> = facts.split(' ').collect();
        let blob = |at: usize| {
            blobs
                .get(at)
                .filter(|blob| blob.bytes().any(|b| b != b'0'))
                .map(ToString::to_string)
        };
        let touched = Touched {
            path: fields.next().unwrap_or_default().to_string(),
            old: blob(2),
            new: blob(3),
        };
        found.entry(current.clone()).or_default().push(touched);
    }
    Ok(found)
}

/// The kind and the file name without its ending of the ledger or archive file at `path`; `None` for any other file.
fn record_at(path: &str) -> Option<(&str, &str)> {
    let below = path
        .strip_prefix(".canon/ledger/")
        .or_else(|| path.strip_prefix(".canon/archive/"))?;
    let kind = below
        .split('/')
        .find_map(|part| part.strip_prefix("kind="))?;
    let name = below.rsplit('/').next()?;
    let stem = name
        .strip_suffix(".json")
        .or_else(|| name.strip_suffix(".jsonl"))?;
    Some((kind, stem))
}

/// The records in `text`, the file at `path` named `stem`, each with its id. An evidence file has one on each line, whose id is
/// the name the record has by itself. A record that does not read is null: it names no change, so it stops every one.
fn records_of(path: &str, stem: &str, text: &str) -> Vec<(String, Value)> {
    if !path.ends_with(".jsonl") {
        let body = serde_json::from_str(text).unwrap_or(Value::Null);
        return vec![(stem.to_string(), body)];
    }
    text.lines()
        .enumerate()
        .map(|(at, line)| {
            let body = serde_json::from_str(line).unwrap_or(Value::Null);
            let id = canon_store::partition::resolve_name(RecordKind::Evidence, &body)
                .map_or_else(|_| format!("{stem}:{}", at + 1), |name| name.stem());
            (id, body)
        })
        .collect()
}

/// The names of the record files `commit` holds, in the ledger or the archive.
fn records_in(repo: &Path, commit: &str) -> Result<BTreeSet<String>, CliError> {
    let out = GitCall::new(repo)
        .args([
            "ls-tree",
            "-r",
            "-z",
            "--name-only",
            "--full-tree",
            commit,
            "--",
            ".canon/ledger/",
            ".canon/archive/",
        ])
        .tree_listing()
        .run()
        .map_err(unread)?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .split_terminator('\0')
        .filter_map(record_at)
        .map(|(_, stem)| stem.to_string())
        .collect())
}

/// The objects of the repository, read through one process.
struct Objects(CatFile);

impl Objects {
    /// The bytes `name` (a blob, or `<commit>:<path>`) names; `None` when git has none.
    fn find(&mut self, name: &str) -> Result<Option<Vec<u8>>, CliError> {
        Ok(self.0.read(name).map_err(unread)?.map(|(_, bytes)| bytes))
    }

    /// The text of `blob`, empty for no blob.
    fn text(&mut self, blob: Option<&String>) -> Result<String, CliError> {
        let Some(blob) = blob else {
            return Ok(String::new());
        };
        let bytes = self
            .find(blob)?
            .ok_or_else(|| unread(format!("git does not have the object {blob}")))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

// ---------------------------------------------------------------------------------------------- what a file was

/// A scenario as a feature text has it: its digest, the changes its `@flow:` tags name and its subjects.
#[derive(Debug, PartialEq, Eq)]
struct Tagged {
    digest: Option<String>,
    changes: BTreeSet<ChangeId>,
    subjects: BTreeSet<String>,
}

fn scenarios_of(text: &str) -> BTreeMap<String, Tagged> {
    let digests = canon_fmt::gherkin::scenario_digests(text);
    canon_fmt::gherkin::scan(text)
        .scenarios
        .into_iter()
        .map(|scenario| {
            let tagged = Tagged {
                digest: digests.get(&scenario.scenario_id).map(ToString::to_string),
                changes: scenario
                    .flow_tags
                    .iter()
                    .filter_map(|tag| ChangeId::parse(tag.rsplit_once('.')?.0).ok())
                    .collect(),
                subjects: scenario.subject_tags.into_iter().collect(),
            };
            (scenario.scenario_id, tagged)
        })
        .collect()
}

/// What a missing write did to one file.
enum What {
    Record {
        kind: String,
        body: Value,
        removed: bool,
    },
    /// A file of a change's directory.
    Beside {
        kind: &'static str,
        change: ChangeId,
    },
    /// The scenarios of a feature text that were added, removed or changed.
    Scenarios(BTreeSet<String>),
    Rules,
    Other,
}

struct Found {
    /// The write, by its place among all of them.
    write: usize,
    id: String,
    what: What,
}

/// The change whose directory holds `path`, and the kind of the file.
fn beside(path: &str) -> Option<(ChangeId, &'static str)> {
    let below = path.strip_prefix(paths::CHANGES_DIR)?.strip_prefix('/')?;
    let below = below.strip_prefix("archive/").unwrap_or(below);
    let (change, file) = below.split_once('/')?;
    let kind = match file {
        "brief.md" => "brief",
        crate::links::FILE => "links",
        _ => "file",
    };
    Some((ChangeId::parse(change).ok()?, kind))
}

fn is_rule(path: &str) -> bool {
    !path.starts_with(".canon/")
        || RULES.iter().any(|rule| {
            path.strip_prefix(rule.trim_end_matches('/'))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// What the missing writes say of scenarios and subjects, beside what the current records say.
#[derive(Default)]
struct Said {
    /// The changes and subjects of a scenario, by its id.
    scenarios: BTreeMap<String, (BTreeSet<ChangeId>, BTreeSet<String>)>,
    /// The changes of a subject.
    subjects: BTreeMap<String, BTreeSet<ChangeId>>,
}

/// Which changes a record belongs to.
struct Owners<'a> {
    repo: &'a Path,
    ctx: &'a GateContext,
    flows: FlowChangesIndex,
    said: Said,
}

impl Owners<'_> {
    fn of_subject(&self, subject: &str) -> BTreeSet<ChangeId> {
        let mut changes = self.said.subjects.get(subject).cloned().unwrap_or_default();
        for held in latest_subjects(self.ctx) {
            if held.subject_id.as_str() == subject {
                changes.extend(adopted_change_ids(self.ctx, held));
            }
        }
        changes
    }

    /// The changes whose flow steps `scenario` covers, now or in a missing write; without such a tag the changes of its
    /// subjects. A scenario several changes share is of all of them.
    fn of_scenario(&self, scenario: &str) -> BTreeSet<ChangeId> {
        let (mut changes, mut subjects) = self
            .said
            .scenarios
            .get(scenario)
            .cloned()
            .unwrap_or_default();
        for held in latest_scenarios(self.ctx) {
            if held.scenario_id.as_str() != scenario {
                continue;
            }
            changes.extend(
                self.flows
                    .changes_of(self.repo, &held.project_id, &held.scenario_id)
                    .iter()
                    .cloned(),
            );
            subjects.extend(held.subject_id.iter().map(|id| id.as_str().to_string()));
        }
        if changes.is_empty() {
            changes.extend(subjects.iter().flat_map(|id| self.of_subject(id)));
        }
        changes
    }

    fn of_record(&self, body: &Value) -> BTreeSet<ChangeId> {
        let text = |name: &str| body[name].as_str();
        let mut changes: BTreeSet<ChangeId> = [
            text("change_id"),
            text("task_id").and_then(|task| Some(task.split_once('#')?.0)),
        ]
        .into_iter()
        .flatten()
        .filter_map(|change| ChangeId::parse(change).ok())
        .collect();
        if let Some(scenario) = text("scenario_id") {
            changes.extend(self.of_scenario(scenario));
        }
        if let Some(subject) = text("subject_id") {
            changes.extend(self.of_subject(subject));
        }
        changes
    }
}

/// The changes a subject record names.
fn adopted(body: &Value) -> impl Iterator<Item = ChangeId> + '_ {
    body["change_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|change| ChangeId::parse(change.as_str()?).ok())
}

// ---------------------------------------------------------------------------------------------- what a record says

fn text<'v>(body: &'v Value, name: &str) -> &'v str {
    body[name].as_str().unwrap_or_default()
}

/// The verdicts of an evidence record that say the behavior is not there.
fn fails(body: &Value) -> bool {
    ["verdict", "verification", "validation"]
        .iter()
        .any(|name| body[*name] == "divergent")
        || body["audit"]["result"] == "refuted"
        || !body["flagged"].is_null()
}

fn mark_of(kind: &str, body: &Value) -> Option<Mark> {
    match kind {
        "review" => {
            let refused = match body["plan"]["verdict"].as_str() {
                Some(verdict) => verdict != "approve",
                None => body["outcome"]
                    .as_str()
                    .is_some_and(|outcome| outcome != "signed"),
            };
            refused.then_some(Mark::RefusedReview)
        }
        "finding" => Finding::from_body(body)
            .is_ok_and(|finding| {
                finding.severity == FindingSeverity::Blocker
                    && finding.disposition() == FindingDisposition::Open
            })
            .then_some(Mark::BlockingFinding),
        "change_state" => (body["state"] != "approved").then_some(Mark::WithdrawnApproval),
        "evidence" => fails(body).then_some(Mark::FailingEvidence),
        "divergence" => matches!(text(body, "status"), "open" | "still_divergent")
            .then_some(Mark::FailingEvidence),
        "workflow_event" => (body["event"] == "verify" && body["verdict"] == "fail")
            .then_some(Mark::FailingEvidence),
        _ => None,
    }
}

/// What a record of `kind` is about, and what it said.
fn told_of(kind: &str, body: &Value, id: &str) -> (String, Option<String>) {
    let text = |name: &str| text(body, name);
    let said = |words: &str| (!words.is_empty()).then(|| words.to_string());
    let about = ["scenario_id", "task_id", "change_id", "subject_id"]
        .into_iter()
        .find(|name| body[*name].is_string())
        .map_or_else(
            || id.to_string(),
            |name| format!("{} {}", name.trim_end_matches("_id"), text(name)),
        );
    match kind {
        "review" => match body["plan"]["verdict"].as_str() {
            Some(verdict) => (format!("brief of {}", text("change_id")), said(verdict)),
            None => (about, said(body["outcome"].as_str().unwrap_or("signed"))),
        },
        "finding" => (
            format!(
                "finding {}.{} of {}",
                body["round"],
                body["seq"],
                text("change_id")
            ),
            said(text("summary")),
        ),
        "change_state" => (
            about,
            said(&format!("{}: {}", text("state"), text("reason"))),
        ),
        "workflow_event" => (
            format!(
                "step {} {} of {}",
                text("workflow"),
                text("step"),
                text("change_id")
            ),
            said(text("event")),
        ),
        "divergence" => (about, said(text("detail"))),
        "evidence" => (about, fails(body).then(|| "divergent".to_string())),
        _ => (about, None),
    }
}

/// What makes a later record one of the kind of a marked one, so that the marked one no longer has to be written again:
/// the same finding (its change, severity and words: a number is given anew once its finding is gone), a review of the
/// same subject, a decision that takes the approval of the same change away, evidence of the same key and role, the
/// verification of the same step.
///
/// `lost`: the later record is a missing one itself, so this is how the matter stood before the host was put back. There
/// a review speaks for its reviewer alone, and an approval ends a withdrawal.
fn kin(kind: &str, body: &Value, lost: bool) -> Option<String> {
    let text = |name: &str| text(body, name);
    let key = match kind {
        "review" => json!([
            text("project_id"),
            text("scenario_id"),
            text("change_id"),
            body["plan"].is_object(),
            if lost { text("reviewer") } else { "" }
        ]),
        "finding" => json!([text("change_id"), text("severity"), text("summary").trim()]),
        "change_state" if lost || body["state"] != "approved" => json!([text("change_id")]),
        "evidence" => json!([
            text("project_id"),
            text("task_id"),
            text("scenario_id"),
            // A run is new each time: it names what the evidence is about only when nothing else does.
            if body["task_id"].is_null() && body["scenario_id"].is_null() {
                text("run_id")
            } else {
                ""
            },
            body["actor"]["role"]
        ]),
        "divergence" => json!([text("project_id"), text("scenario_id")]),
        "workflow_event" if body["event"] == "verify" => {
            json!([text("change_id"), text("workflow"), text("step")])
        }
        _ => return None,
    };
    Some(key.to_string())
}

fn written_at(body: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text(body, "at"))
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// Whether the current records hold a newer one of the kind of the missing record `body`, or that record itself.
fn written_again(ctx: &GateContext, kind: &str, body: &Value) -> Result<bool, CliError> {
    let Some(kind) = RecordKind::ALL
        .into_iter()
        .find(|known| known.as_str() == kind)
    else {
        return Ok(false);
    };
    let wanted = kin(kind.as_str(), body, false);
    let at = written_at(body);
    let held = ctx.records().history(kind).map_err(unread)?;
    Ok(held.flat_map(|side| &side.records).any(|held| {
        held.0 == *body
            || (kind == RecordKind::Evidence && identity(&held.0) == identity(body))
            || (wanted.is_some()
                && written_at(&held.0) > at
                && kin(kind.as_str(), &held.0, false) == wanted)
    }))
}

// ---------------------------------------------------------------------------------------------- reading them

/// What the missing writes hold and which changes they stop; `None` when nothing is missing.
///
/// # Errors
/// When the server keeps such writes and they cannot be read. Nothing can then be judged as passing.
pub(crate) fn read(repo: &Path) -> Result<Option<Missing>, CliError> {
    match kept(repo)? {
        None => Ok(None),
        Some(told) => read_kept(repo, told).map(Some),
    }
}

fn read_kept(repo: &Path, told: RecordsMissing) -> Result<Missing, CliError> {
    let mut ctx = GateContext::load(
        crate::gate::checked_ctx(repo)?,
        &SchemaRegistry::load(),
        Utc::now(),
    )
    .map_err(unread)?;
    crate::inventory::overlay_stale_index(&mut ctx);
    let mut objects = Objects(CatFile::spawn(repo).map_err(unread)?);
    let mut writes = Vec::new();
    let mut found = Vec::new();
    let mut links = Vec::new();
    let mut said = Said::default();
    for kept in &told.kept {
        let first = writes.len();
        writes.extend(writes_of(repo, kept)?);
        gather(
            repo,
            kept,
            &writes,
            first,
            &mut objects,
            &mut said,
            &mut found,
        )?;
        links.extend(links_of(kept, &found, first, &mut objects)?);
    }
    let owners = Owners {
        repo,
        ctx: &ctx,
        flows: FlowChangesIndex::lazy(),
        said,
    };
    let records = described(&owners, &writes, &found);
    let mut stopped = Stopped::default();
    for record in &records {
        stopped.every |= record.changes.is_empty();
        stopped.changes.extend(record.changes.iter().cloned());
    }
    let open = still_open(repo, &ctx, &found, &records)?;
    for (found, record) in found.iter().zip(records) {
        writes[found.write].records.push(record);
    }
    Ok(Missing {
        report: MissingReport {
            kept: told.kept.clone(),
            writes,
            open,
            stopped,
        },
        told,
        links,
    })
}

/// What each write from `first` on did, file by file, into `found`; what they say of scenarios and subjects into `said`.
fn gather(
    repo: &Path,
    kept: &Kept,
    writes: &[MissingWrite],
    first: usize,
    objects: &mut Objects,
    said: &mut Said,
    found: &mut Vec<Found>,
) -> Result<(), CliError> {
    let mut touched = touched_by(repo, &writes[first..])?;
    // A record that only moved to the archive is on both sides under one name.
    let before = records_in(repo, &kept.by)?;
    let after = records_in(repo, &kept.commit)?;
    let mut seen = BTreeSet::new();
    for (write, one) in writes.iter().enumerate().skip(first) {
        let files = touched.remove(&one.commit).unwrap_or_default();
        // `canon migrate` takes a record out of one file and puts it into another
        let mut placed = BTreeSet::new();
        // the move of old evidence leaves a summary, which stands for its original and is no record of its own
        let mut summed = BTreeSet::new();
        for file in files.iter().filter(|file| file.path.ends_with(".jsonl")) {
            if let (Some(blob), Some((_, stem))) = (&file.new, record_at(&file.path)) {
                let records = records_of(&file.path, stem, &objects.text(Some(blob))?);
                if is_summary(Path::new(&file.path)) {
                    summed.extend(records.iter().map(|(_, body)| identity(body)));
                } else {
                    placed.extend(records.into_iter().map(|(id, _)| id));
                }
            }
        }
        for file in files {
            let path = file.path.as_str();
            if let Some((kind, stem)) = record_at(path) {
                let removed = file.new.is_none();
                let moved = if removed {
                    after.contains(stem) || !before.contains(stem)
                } else {
                    file.old.is_none() && before.contains(stem)
                };
                // The scenario index is derived from the feature texts.
                if kind == RecordKind::Scenario.as_str() || moved || is_summary(Path::new(path)) {
                    continue;
                }
                let blob = file.new.as_ref().or(file.old.as_ref());
                for (id, body) in records_of(path, stem, &objects.text(blob)?) {
                    let elsewhere = if removed {
                        placed.contains(&id) || summed.contains(&identity(&body))
                    } else {
                        id != stem && before.contains(&id)
                    };
                    if elsewhere || !seen.insert(id.clone()) {
                        continue;
                    }
                    if kind == RecordKind::Subject.as_str() {
                        said.subjects
                            .entry(text(&body, "subject_id").to_string())
                            .or_default()
                            .extend(adopted(&body));
                    }
                    let what = What::Record {
                        kind: kind.to_string(),
                        body,
                        removed,
                    };
                    found.push(Found { write, id, what });
                }
                continue;
            }
            let id = path.to_string();
            let what = if NO_RECORD.iter().any(|dir| path.starts_with(dir)) {
                continue;
            } else if let Some((change, kind)) = beside(path) {
                What::Beside { kind, change }
            } else if path.ends_with(".feature") {
                let old = scenarios_of(&objects.text(file.old.as_ref())?);
                let new = scenarios_of(&objects.text(file.new.as_ref())?);
                let ids: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
                let differ: BTreeSet<String> = ids
                    .iter()
                    .filter(|id| old.get(**id) != new.get(**id))
                    .map(ToString::to_string)
                    .collect();
                for (id, tagged) in old.iter().chain(&new) {
                    let (changes, subjects) = said.scenarios.entry(id.clone()).or_default();
                    changes.extend(tagged.changes.iter().cloned());
                    subjects.extend(tagged.subjects.iter().cloned());
                }
                What::Scenarios(if differ.is_empty() {
                    ids.into_iter().cloned().collect()
                } else {
                    differ
                })
            } else if is_rule(path) {
                What::Rules
            } else {
                What::Other
            };
            found.push(Found { write, id, what });
        }
    }
    Ok(())
}

/// The links the kept commit has and the state of the host that was taken had not, of the changes whose links a missing
/// write changed. A link that both had, and that somebody took off since, is not missing.
fn links_of(
    kept: &Kept,
    found: &[Found],
    first: usize,
    objects: &mut Objects,
) -> Result<Vec<MissingLink>, CliError> {
    let files: BTreeMap<&str, &ChangeId> = found
        .iter()
        .filter(|found| found.write >= first)
        .filter_map(|found| match &found.what {
            What::Beside {
                kind: "links",
                change,
            } => Some((found.id.as_str(), change)),
            _ => None,
        })
        .collect();
    let mut links = Vec::new();
    for (path, change) in files {
        let mut urls = |commit: &str| -> Result<Vec<String>, CliError> {
            match objects.find(&format!("{commit}:{path}"))? {
                Some(bytes) => {
                    crate::links::urls(&bytes).map_err(|e| unread(format!("{path}: {e}")))
                }
                None => Ok(Vec::new()),
            }
        };
        let had = urls(&kept.by)?;
        links.extend(
            urls(&kept.commit)?
                .into_iter()
                .filter(|url| !had.contains(url))
                .map(|url| MissingLink {
                    change: change.clone(),
                    url,
                }),
        );
    }
    Ok(links)
}

/// `found` as the report has it, each with the changes it belongs to.
fn described(owners: &Owners<'_>, writes: &[MissingWrite], found: &[Found]) -> Vec<MissingRecord> {
    let witness = |found: &Found| matches!(&found.what, What::Record { kind, .. } if kind == RecordKind::PreservationEvent.as_str());
    let changes_of = |found: &Found| -> BTreeSet<ChangeId> {
        match &found.what {
            What::Record { body, .. } => owners.of_record(body),
            What::Beside { change, .. } => BTreeSet::from([change.clone()]),
            What::Scenarios(ids) => ids.iter().flat_map(|id| owners.of_scenario(id)).collect(),
            What::Rules | What::Other => BTreeSet::new(),
        }
    };
    // The record of an operation itself names no change: it is of what the operation wrote.
    let mut of_write: BTreeMap<usize, BTreeSet<ChangeId>> = BTreeMap::new();
    if found.iter().any(witness) {
        for one in found {
            of_write
                .entry(one.write)
                .or_default()
                .extend(changes_of(one));
        }
    }
    found
        .iter()
        .map(|found| {
            let changes = if witness(found) {
                of_write.get(&found.write).cloned().unwrap_or_default()
            } else {
                changes_of(found)
            };
            let write = &writes[found.write];
            let mut record = MissingRecord {
                id: found.id.clone(),
                kind: "other".to_string(),
                mark: None,
                changes: changes.into_iter().collect(),
                subject: found.id.clone(),
                summary: None,
                removed: false,
                commit: write.commit.clone(),
                kept: write.kept.clone(),
            };
            match &found.what {
                What::Record {
                    kind,
                    body,
                    removed,
                } => {
                    record.kind.clone_from(kind);
                    record.mark = mark_of(kind, body).filter(|_| !removed);
                    (record.subject, record.summary) = told_of(kind, body, &found.id);
                    record.removed = *removed;
                }
                What::Beside { kind, change } => {
                    record.kind = (*kind).to_string();
                    record.subject = format!("{kind} of {change}");
                }
                What::Scenarios(ids) => {
                    record.kind = "scenarios".to_string();
                    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                    record.subject = format!("scenarios {}", ids.join(", "));
                }
                What::Rules => {
                    record.kind = "settings".to_string();
                    record.mark = Some(Mark::RulesEdit);
                }
                What::Other => {}
            }
            record
        })
        .collect()
}

/// The marked ones of `records`, which are `found` in the same order, that hold the operator's confirmation back
/// ([`MissingReport::open`]).
fn still_open(
    repo: &Path,
    ctx: &GateContext,
    found: &[Found],
    records: &[MissingRecord],
) -> Result<Vec<MissingRecord>, CliError> {
    let marked: Vec<(usize, &MissingRecord)> = records
        .iter()
        .enumerate()
        .filter(|(_, record)| record.mark.is_some_and(|mark| mark != Mark::RulesEdit))
        .collect();
    let named: BTreeSet<ChangeId> = marked
        .iter()
        .flat_map(|(_, record)| record.changes.iter().cloned())
        .collect();
    let shipped = crate::change_state::shipped_among(repo, ctx, &named);
    let mut open = Vec::new();
    for (at, record) in marked {
        let still = record
            .changes
            .iter()
            .any(|change| !ctx.set_aside.is_closed(change) && !shipped.contains(change));
        let What::Record { kind, body, .. } = &found[at].what else {
            continue;
        };
        let wanted = kin(kind, body, true);
        let overtaken = || {
            found.iter().any(|later| match &later.what {
                What::Record {
                    kind: other,
                    body: later,
                    removed: false,
                } => {
                    other == kind
                        && written_at(later) > written_at(body)
                        && kin(other, later, true) == wanted
                }
                _ => false,
            })
        };
        if still && !overtaken() && !written_again(ctx, kind, body)? {
            open.push(record.clone());
        }
    }
    Ok(open)
}

// ---------------------------------------------------------------------------------------------- the command

fn human(missing: &Missing) -> String {
    let line = |record: &MissingRecord| {
        let changes = if record.changes.is_empty() {
            "no change, so every one is stopped".to_string()
        } else {
            let names: Vec<&str> = record.changes.iter().map(ChangeId::as_str).collect();
            names.join(", ")
        };
        format!(
            "{}{}{}: {}{} ({changes})\n",
            record
                .mark
                .map_or_default(|mark| format!("[{}] ", mark.words())),
            if record.removed { "removed " } else { "" },
            record.kind,
            record.subject,
            record
                .summary
                .as_ref()
                .map_or_default(|said| format!(": {said}")),
        )
    };
    let mut out = format!("{}\n", missing.told.line());
    for write in &missing.report.writes {
        out.push_str(&format!(
            "\n{}  {}  {}{}\n",
            short(&write.commit),
            write.at,
            write.operation,
            write
                .actor
                .as_ref()
                .map_or_default(|actor| format!(" by {actor}")),
        ));
        for record in &write.records {
            out.push_str(&format!("  {}", line(record)));
        }
    }
    let open = &missing.report.open;
    if open.is_empty() {
        out.push_str("\nno marked record of an open change waits to be written again\n");
    } else {
        out.push_str(&format!(
            "\n{} marked record(s) of open changes to write again before the server's operator can end this:\n",
            open.len()
        ));
        for record in open {
            out.push_str(&format!("  {}  {}", short(&record.commit), line(record)));
        }
    }
    out
}

pub(crate) fn run(args: &RecordsMissingArgs) -> u8 {
    let repo = crate::context::resolve_repo_root(&args.repo);
    match read(&repo) {
        Ok(missing) if args.json => {
            let report = missing.map_or_default(|missing| missing.report);
            crate::json_out::data("records missing", &report);
            0
        }
        Ok(Some(missing)) => {
            print!("{}", human(&missing));
            0
        }
        Ok(None) => {
            println!("canon records missing: no record is missing");
            0
        }
        Err(error) => error.emit("canon records missing", args.json),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_record_is_of_the_kind_only_when_it_is_the_same_finding() {
        let finding = |seq: u32, severity: &str, summary: &str| json!({"change_id": "add-cart", "round": 1, "seq": seq, "severity": severity, "summary": summary});
        let lost = kin(
            "finding",
            &finding(1, "blocker", "the total is wrong"),
            false,
        );
        let same = finding(4, "blocker", "the total is wrong ");
        assert_eq!(kin("finding", &same, false), lost, "the number is free");
        for other in [
            finding(1, "blocker", "a typo"),
            finding(1, "note", "the total is wrong"),
        ] {
            assert_ne!(kin("finding", &other, false), lost, "{other}");
        }
    }

    #[test]
    fn a_later_review_is_of_the_kind_only_when_it_is_of_the_same_subject() {
        let review = |change: &str, brief: bool| {
            let mut review = json!({"project_id": "root", "change_id": change, "reviewer": "a"});
            if brief {
                review["plan"] = json!({"verdict": "revise"});
            }
            review
        };
        let lost = kin("review", &review("add-cart", true), false);
        assert_eq!(kin("review", &review("add-cart", true), false), lost);
        assert_ne!(kin("review", &review("add-cart", false), false), lost);
        assert_ne!(kin("review", &review("add-shop", true), false), lost);
    }

    #[test]
    fn an_approval_does_not_stand_for_the_withdrawal_that_is_missing() {
        let state = |state: &str| json!({"change_id": "add-cart", "state": state});
        assert_eq!(kin("change_state", &state("approved"), false), None);
        assert!(kin("change_state", &state("dropped"), false).is_some());
        assert_eq!(
            kin("change_state", &state("approved"), true),
            kin("change_state", &state("reopened"), true),
            "before the host was put back the later decision held"
        );
    }

    #[test]
    fn the_rules_are_the_policy_the_settings_and_what_lies_outside_canon_s_folder() {
        for rule in [
            "canon.yaml",
            ".canon/policy.yaml",
            ".canon/policy.approval.json",
            ".canon/workflows/delivery/1.0.0.yaml",
            "workflows/delivery/1.0.0.yaml",
        ] {
            assert!(is_rule(rule), "{rule}");
        }
        for other in [".canon/strategies/a.md", ".canon/policy.yaml.bak"] {
            assert!(!is_rule(other), "{other}");
        }
    }

    #[test]
    fn the_sentence_counts_one_write_and_several() {
        let kept = |commit: &str, writes| Kept {
            commit: commit.repeat(40),
            at: "2026-12-25T10:41:07Z".to_string(),
            writes,
            by: String::new(),
        };
        let one = RecordsMissing {
            writes: 1,
            kept: vec![kept("a", 1)],
        };
        assert_eq!(
            one.line(),
            "1 write answered as done is not in the current records: the git host was put back at 2026-12-25 10:41 UTC. The server keeps it as aaaaaaaa; \"canon records missing\" lists them, and the server's operator ends this"
        );
        let several = RecordsMissing {
            writes: 3,
            kept: vec![kept("a", 1), kept("b", 2)],
        };
        assert!(
            several.line().starts_with("3 writes")
                && several.line().contains("aaaaaaaa and bbbbbbbb"),
            "{}",
            several.line()
        );
    }
}
