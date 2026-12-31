//! The layout stage of `canon migrate` (0.63.1): from one file for each record to one evidence file for each command and folders for
//! reviews and findings. The one place that reads both layouts, also mixed in one tree.
//!
//! - **Evidence.** The records of one session, agent and code tree, with no more than [`GAP`] between two of them, become one
//!   file, their lines the canonical text of each record. A file goes to the archive when all its records are superseded.
//! - **Reviews and findings** move to their folder as one line of JSON. The record and its digest are the same; the text is
//!   not, so that git, merging a branch that archived one of them with a branch that moved it, sees two files and no rename.
//! - **Doubles.** A record that stands in two places is kept once, where the archive rule puts it. A file whose name is not the
//!   one its content makes goes when a file of the right name is byte-equal to it; otherwise it stays as it is and is named.
//!
//! What it does is a plan of files to write and files to remove for the journal of [`crate::migrate_058b`], which finishes or
//! takes back a run that was cut off. The records of the tree are compared, digest by digest, before the plan is done.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use canon_model::evidence_file::{self, is_summary};
use canon_model::{RawRecord, RecordKind, paths};
use canon_store::evidence_files;
use canon_store::git_tier::GitTier;
use canon_store::partition::{expected_relative_path, hive_object_key};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::cli_error::{CliError, refused};
use crate::safety::Effect;

/// The longest pause between two records of one command's file.
const GAP: Duration = Duration::minutes(10);

/// The kinds that lie elsewhere since 0.63.1.
const MOVED: [RecordKind; 3] = [
    RecordKind::Evidence,
    RecordKind::Review,
    RecordKind::Finding,
];

/// The ledger, its archive and staging: where a record can lie.
struct Roots {
    ledger: PathBuf,
    archive: Option<PathBuf>,
    staging: PathBuf,
}

impl Roots {
    fn of_ledger(ledger: &Path) -> Self {
        Self {
            ledger: ledger.to_path_buf(),
            archive: canon_store::archive::archive_root_of(ledger),
            staging: crate::gate::evidence_staging_dir(ledger),
        }
    }

    fn of(repo: &Path) -> Self {
        Self::of_ledger(&canon_gate::GateCtx::from_repo(repo).ledger_root)
    }

    fn all(&self) -> impl Iterator<Item = &Path> {
        self.archive
            .as_deref()
            .into_iter()
            .chain([self.ledger.as_path(), self.staging.as_path()])
    }
}

/// The files directly in the directory of a moved kind below `root`: one record each, as canon 0.30 to 0.63.0 wrote them.
fn old_files(root: &Path) -> Result<Vec<(RecordKind, PathBuf)>, CliError> {
    let mut found = Vec::new();
    for kind in MOVED {
        let dir = root.join(format!("kind={}", kind.as_str()));
        let entries = match canon_store::eio::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(unreadable(&dir, &e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| unreadable(&dir, &e))?;
            let path = entry.path();
            let is_dir = entry
                .file_type()
                .map_err(|e| unreadable(&path, &e))?
                .is_dir();
            if path.extension().is_some_and(|e| e == "json") && !is_dir {
                found.push((kind, path));
            }
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(found)
}

fn unreadable(path: &Path, e: &std::io::Error) -> CliError {
    crate::read_cause::repo_error(format!("cannot read `{}`: {e}", path.display()))
}

/// How many record files of `repo` are laid out as canon 0.30 to 0.63.0 wrote them, and the first of them; `None` for none. A file
/// named by canon 0.29 is not one: the gate reports it by itself, and the stage that renames moves it.
pub fn found(repo: &Path) -> Result<Option<(usize, String)>, CliError> {
    let mut count = 0;
    let mut first = None;
    for root in Roots::of(repo).all() {
        let mut files = old_files(root)?;
        files.retain(|(_, path)| !canon_store::partition::is_029_path(path));
        count += files.len();
        first = first.or_else(|| files.first().map(|(_, path)| relative(repo, path)));
    }
    Ok(first.map(|first| (count, first)))
}

/// The ledger at `ledger_root` in the layout its files have, for the stages of `canon migrate` that come before this one.
pub(crate) fn tier(ledger_root: &Path) -> GitTier {
    let before = Roots::of_ledger(ledger_root)
        .all()
        .any(|root| old_files(root).is_ok_and(|files| !files.is_empty()));
    if before {
        GitTier::before_0631(ledger_root)
    } else {
        GitTier::new(ledger_root)
    }
}

/// The refusal of every other command while such files are there.
pub fn refusal(count: usize, first: &str) -> CliError {
    refused(
        "MIGRATION_REQUIRED",
        format!("{count} record file(s) are laid out as before canon 0.63.1 (one file for each record), e.g. `{first}`; this canon keeps one evidence file for each command and folders for reviews and findings, and reads nothing else"),
    )
    .hint(atip::Hint::text(crate::served::or(
        "run `canon migrate`, then `canon migrate --commit --plan-digest <digest>`. On an open branch run it before you merge the main branch; after a conflict keep the evidence files of both sides and run it again",
        "whoever runs the server runs `canon-server migrate --repository <owner/name>`",
    )))
}

/// The line of `.canon/.gitattributes`, as a plan names it.
pub(crate) fn attributes_effect() -> Effect {
    Effect::path("write", paths::RECORD_ATTRIBUTES_FILE).detail(format!(
        "add {}: git leaves the bytes of evidence files as they are",
        paths::RECORD_ATTRIBUTES_LINE
    ))
}

/// What the stage writes and removes.
pub(crate) struct Planned {
    pub(crate) writes: Vec<(String, Vec<u8>)>,
    pub(crate) removals: Vec<String>,
    pub(crate) effects: Vec<Effect>,
    /// [`fingerprint`] of the tree, which must be the same after.
    pub(crate) records: String,
}

/// One evidence record as it lies.
struct Line {
    body: Value,
    at: DateTime<Utc>,
    archived: bool,
}

/// The record files whose name is not the one their content makes.
#[derive(Default)]
struct Misnamed {
    /// Those a file of the right name is byte-equal to, with the number of records in each: they go.
    copies: BTreeMap<PathBuf, usize>,
    /// Those of one record whose bytes no file of the right name has: they stay as they are. An evidence file of that sort
    /// is not one: it is refused like any other that is not the file its name says.
    left: BTreeSet<PathBuf>,
}

/// Whether `below`, a record file of `kind`, has the name its content makes; `None` when the content says none, which is
/// refused or reported as what it is.
fn as_named(kind: RecordKind, below: &Path, bytes: &[u8]) -> Option<bool> {
    if kind == RecordKind::Evidence
        && below
            .extension()
            .is_some_and(|e| e == evidence_file::EXTENSION)
    {
        return Some(evidence_file::is_as_named(below, bytes));
    }
    let json: Value = serde_json::from_slice(bytes).ok()?;
    if expected_relative_path(kind, &json).ok()? == below {
        return Some(true);
    }
    // directly in the folder of the kind, as before 0.63.1
    Some(hive_object_key(kind, &json, "json").ok()? == below)
}

/// The misnamed files of the ledger and its archive, and of staging: a record of staging is not in the ledger yet, so each side
/// is held to its own files.
fn misnamed(roots: &Roots) -> Result<Misnamed, CliError> {
    let mut misnamed = Misnamed::default();
    let committed: Vec<&Path> = std::iter::once(roots.ledger.as_path())
        .chain(roots.archive.as_deref())
        .collect();
    for side in [committed, vec![roots.staging.as_path()]] {
        let (mut right, mut wrong) = (Vec::new(), Vec::new());
        for root in side {
            for kind in RecordKind::ALL {
                let extensions: &[&str] = if kind == RecordKind::Evidence {
                    &["json", evidence_file::EXTENSION]
                } else {
                    &["json"]
                };
                let dir = root.join(format!("kind={}", kind.as_str()));
                for path in record_files(&dir, extensions)? {
                    let below = path.strip_prefix(root).unwrap_or(&path);
                    if canon_store::partition::is_029_path(below) {
                        continue;
                    }
                    let bytes = canon_store::eio::read(&path).map_err(|e| unreadable(&path, &e))?;
                    match as_named(kind, below, &bytes) {
                        Some(true) => right.push(path),
                        Some(false) => wrong.push((path, kind, bytes)),
                        None => {}
                    }
                }
            }
        }
        if wrong.is_empty() {
            continue;
        }
        let mut held = HashSet::with_capacity(right.len());
        for path in right {
            let bytes = canon_store::eio::read(&path).map_err(|e| unreadable(&path, &e))?;
            held.insert(Sha256::digest(bytes));
        }
        for (path, kind, bytes) in wrong {
            if !held.contains(&Sha256::digest(&bytes)) {
                if kind != RecordKind::Evidence {
                    misnamed.left.insert(path);
                }
                continue;
            }
            let records = if path
                .extension()
                .is_some_and(|e| e == evidence_file::EXTENSION)
            {
                bytes
                    .split(|b| *b == b'\n')
                    .filter(|l| !l.is_empty())
                    .count()
            } else {
                1
            };
            misnamed.copies.insert(path, records);
        }
    }
    Ok(misnamed)
}

/// The plan for `repo`, `None` when nothing is laid out as before and no record is doubled. Every misnamed file that stays is
/// said as a warning.
pub(crate) fn plan(repo: &Path) -> Result<Option<Planned>, CliError> {
    let roots = Roots::of(repo);
    let misnamed = misnamed(&roots)?;
    for path in &misnamed.left {
        crate::json_out::warn(
            "RECORD_MISNAMED",
            format!(
                "`{}` has a name that is not the one its content makes, and no file of the right name holds the same: it stays as it is, and `canon gate check` reports it",
                relative(repo, path)
            ),
        );
    }
    let records = fingerprint_of(repo, &roots, &misnamed)?;
    let mut writes: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    let mut removals: BTreeSet<PathBuf> = BTreeSet::new();
    let mut counts = Counts::default();

    for kind in [RecordKind::Review, RecordKind::Finding] {
        let ledger = OneFileRecords::below(kind, &roots.ledger)?;
        let archive = match &roots.archive {
            Some(root) => OneFileRecords::below(kind, root)?,
            None => OneFileRecords::default(),
        };
        // of a record on both sides the archive's copy is kept when the ledger holds what superseded it, else the ledger's
        let superseded = canon_store::archive::superseded(kind, &ledger.sound);
        let in_ledger: HashSet<String> = ledger
            .sound
            .iter()
            .filter(|(path, _)| !superseded.contains(path))
            .map(|(_, raw)| evidence_files::identity(&raw.0))
            .collect();
        let in_archive: HashSet<String> = archive
            .sound
            .iter()
            .map(|(_, raw)| evidence_files::identity(&raw.0))
            .filter(|identity| !in_ledger.contains(identity))
            .collect();
        let nowhere = HashSet::new();
        let staged = OneFileRecords::below(kind, &roots.staging)?;
        let sides = [
            (Some(roots.ledger.as_path()), ledger, &in_archive),
            (roots.archive.as_deref(), archive, &in_ledger),
            (Some(roots.staging.as_path()), staged, &nowhere),
        ];
        for (root, records, elsewhere) in sides {
            let Some(root) = root else { continue };
            let there: HashSet<PathBuf> =
                records.sound.iter().map(|(path, _)| path.clone()).collect();
            let place = |path: &Path, body: &Value| {
                canon_store::partition::expected_relative_path(kind, body)
                    .map_err(|violation| invalid(repo, &root.join(path), &violation.detail))
            };
            // a file canon refuses keeps its bytes: nothing is written over it, unless the same stand under their right name
            let refused: HashSet<PathBuf> = records
                .unsound
                .iter()
                .map(|(path, _)| path.clone())
                .filter(|path| !misnamed.copies.contains_key(&root.join(path)))
                .collect();
            let taken = |target: &Path, from: &Path| {
                let why = format!("`{}` moves to this name", relative(repo, &root.join(from)));
                invalid(repo, &root.join(target), &why)
            };
            for (path, raw) in &records.sound {
                let target = place(path, &raw.0)?;
                let double = elsewhere.contains(&evidence_files::identity(&raw.0));
                if target == *path && !double {
                    continue;
                }
                if !double && refused.contains(&target) {
                    return Err(taken(&target, path));
                }
                if double || there.contains(&target) {
                    counts.doubles += 1;
                } else {
                    counts.moved += 1;
                    let mut line = raw.0.to_string().into_bytes();
                    line.push(b'\n');
                    writes.insert(root.join(target), line);
                }
                removals.insert(root.join(path));
            }
            // a file the gate refuses keeps its bytes and its name, so the gate still refuses it
            for (path, bytes) in records.unsound {
                if !canon_store::partition::is_one_record_a_file(&path)
                    || misnamed.copies.contains_key(&root.join(&path))
                {
                    continue;
                }
                let body: Value = serde_json::from_slice(&bytes)
                    .map_err(|e| invalid(repo, &root.join(&path), &e.to_string()))?;
                let (Some(folder), Some(name)) = (
                    place(&path, &body)?.parent().map(Path::to_path_buf),
                    path.file_name(),
                ) else {
                    continue;
                };
                let target = folder.join(name);
                if refused.contains(&target) || there.contains(&target) {
                    return Err(taken(&target, &path));
                }
                counts.moved += 1;
                writes.insert(root.join(target), bytes);
                removals.insert(root.join(path));
            }
        }
    }

    plan_evidence(
        repo,
        &roots,
        &misnamed,
        &mut writes,
        &mut removals,
        &mut counts,
    )?;
    // a file that stays the same is neither written nor removed
    writes.retain(|path, _| !removals.remove(path));
    for (path, records) in &misnamed.copies {
        counts.doubles += records;
        counts.copies.push(relative(repo, path));
        if !writes.contains_key(path) {
            removals.insert(path.clone());
        }
    }
    if writes.is_empty() && removals.is_empty() {
        return Ok(None);
    }
    Ok(Some(Planned {
        effects: counts.effects(),
        writes: writes
            .into_iter()
            .map(|(path, bytes)| (relative(repo, &path), bytes))
            .collect(),
        removals: removals.iter().map(|path| relative(repo, path)).collect(),
        records,
    }))
}

#[derive(Default)]
struct Counts {
    /// Reviews and findings that change their folder.
    moved: usize,
    evidence_records: usize,
    evidence_files: usize,
    doubles: usize,
    /// The misnamed copies that go, as the plan names them.
    copies: Vec<String>,
}

impl Counts {
    fn effects(&self) -> Vec<Effect> {
        let mut effects = Vec::new();
        if self.evidence_records > 0 {
            effects.push(Effect::record("rewrite", "evidence").detail(format!(
                "{} record(s) into {} file(s), one for each command (`kind=evidence/month=<yyyy-mm>/`); every record and its digest stays as it is",
                self.evidence_records, self.evidence_files
            )));
        }
        if self.moved > 0 {
            effects.push(Effect::record("move", "reviews and findings").detail(format!(
                "{} file(s) into folders (`kind=review/area=<area>/`, `kind=finding/change=<change>/`)",
                self.moved
            )));
        }
        if self.doubles > 0 {
            let mut detail = format!(
                "{} record(s) that stand in two places are kept once",
                self.doubles
            );
            if !self.copies.is_empty() {
                detail.push_str("; removed for a name that is not that of their content, each equal to a file of the right name: ");
                detail.push_str(&self.copies.join(", "));
            }
            effects.push(Effect::record("delete", "doubled records").detail(detail));
        }
        effects
    }
}

fn plan_evidence(
    repo: &Path,
    roots: &Roots,
    misnamed: &Misnamed,
    writes: &mut BTreeMap<PathBuf, Vec<u8>>,
    removals: &mut BTreeSet<PathBuf>,
    counts: &mut Counts,
) -> Result<(), CliError> {
    let kind = RecordKind::Evidence;
    let mut committed: Vec<Line> = Vec::new();
    let mut staged: Vec<Line> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut seen_staged: HashSet<String> = HashSet::new();
    // the ledger first: of a record on both sides the archive rule below finds the place
    let ordered = [
        Some(roots.ledger.as_path()),
        roots.archive.as_deref(),
        Some(roots.staging.as_path()),
    ];
    for root in ordered.into_iter().flatten() {
        let is_staging = root == roots.staging;
        let archived = Some(root) == roots.archive.as_deref();
        // the files that are there stay as they are, less the records another file has too
        let now = GitTier::new(root);
        for path in now.evidence_paths().map_err(|e| store(&e))? {
            let absolute = root.join(&path);
            // a summary stays as it is, whether or not its original came back
            if canon_store::partition::is_one_record_a_file(&path)
                || is_summary(&path)
                || misnamed.copies.contains_key(&absolute)
            {
                continue;
            }
            let read = now.read_at(kind, &path).map_err(|e| store(&e))?;
            if let Some(violation) = read.violations.first() {
                return Err(invalid(repo, &absolute, &violation.detail));
            }
            let all = read.records.len();
            let held = if is_staging {
                &mut seen_staged
            } else {
                &mut seen
            };
            let fresh: Vec<Value> = read
                .records
                .into_iter()
                .map(|raw| raw.0)
                .filter(|body| held.insert(evidence_files::identity(body)))
                .collect();
            if fresh.len() == all {
                continue;
            }
            counts.doubles += all - fresh.len();
            removals.insert(absolute);
            if !fresh.is_empty() {
                let (path, bytes) = file_of(&fresh)?;
                writes.insert(root.join(path), bytes);
            }
        }
        let mut add = |body: Value, counts: &mut Counts| {
            let fresh = if is_staging {
                seen_staged.insert(evidence_files::identity(&body))
            } else {
                seen.insert(evidence_files::identity(&body))
            };
            if !fresh {
                counts.doubles += 1;
                return;
            }
            let at = canon_store::tier::raw_record_at(&RawRecord(body.clone()));
            let into = if is_staging {
                &mut staged
            } else {
                &mut committed
            };
            into.push(Line { body, at, archived });
        };
        for (_, path) in old_files(root)?
            .into_iter()
            .filter(|(found, path)| *found == kind && !misnamed.copies.contains_key(path))
        {
            add(read_evidence(repo, root, &path)?, counts);
            removals.insert(path);
        }
    }

    counts.evidence_records += committed.len() + staged.len();
    for file in groups(staged) {
        let (path, bytes) = file_of(&file)?;
        writes.insert(roots.staging.join(path), bytes);
        counts.evidence_files += 1;
    }

    // An archived record goes into a file of the ledger only while something there supersedes it: no answer may change.
    let mut alone: HashSet<usize> = HashSet::new();
    let in_force = loop {
        let judged: Vec<usize> = (0..committed.len())
            .filter(|index| !alone.contains(index))
            .collect();
        let bodies: Vec<&Value> = judged.iter().map(|index| &committed[*index].body).collect();
        let in_force: HashSet<usize> = evidence_files::in_force(&bodies)
            .map_err(|e| store(&e))?
            .into_iter()
            .map(|place| judged[place])
            .collect();
        let back: Vec<usize> = in_force
            .iter()
            .copied()
            .filter(|index| committed[*index].archived)
            .collect();
        if back.is_empty() {
            break in_force;
        }
        alone.extend(back);
    };
    let (mut apart, mut together) = (Vec::new(), Vec::new());
    let mut current: HashSet<String> = HashSet::with_capacity(in_force.len());
    for (index, line) in committed.into_iter().enumerate() {
        if in_force.contains(&index) || roots.archive.is_none() {
            current.insert(evidence_files::identity(&line.body));
        }
        if alone.contains(&index) {
            apart.push(line);
        } else {
            together.push(line);
        }
    }
    let archive = roots.archive.as_deref().unwrap_or(&roots.ledger);
    for file in groups(apart) {
        let (path, bytes) = file_of(&file)?;
        writes.insert(archive.join(path), bytes);
        counts.evidence_files += 1;
    }
    for file in groups(together) {
        let live = file
            .iter()
            .any(|body| current.contains(&evidence_files::identity(body)));
        let root = if live { &roots.ledger } else { archive };
        let (path, bytes) = file_of(&file)?;
        writes.insert(root.join(path), bytes);
        counts.evidence_files += 1;
    }
    Ok(())
}

/// The records that make one file each: those of one session, agent and code tree without a pause longer than [`GAP`].
fn groups(mut lines: Vec<Line>) -> Vec<Vec<Value>> {
    lines.sort_by_cached_key(|line| (line.at, evidence_files::identity(&line.body)));
    let mut files: Vec<Vec<Value>> = Vec::new();
    let mut open: BTreeMap<[String; 3], (usize, DateTime<Utc>)> = BTreeMap::new();
    for line in lines {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let actor = &line.body["actor"];
        let key = [
            text(&actor["session_id"]),
            text(&actor["agent_id"]),
            text(&line.body["code_tree"]),
        ];
        match open.get_mut(&key) {
            Some((file, last)) if line.at - *last <= GAP => {
                *last = line.at;
                files[*file].push(line.body);
            }
            _ => {
                open.insert(key, (files.len(), line.at));
                files.push(vec![line.body]);
            }
        }
    }
    files
}

fn file_of(records: &[Value]) -> Result<(PathBuf, Vec<u8>), CliError> {
    evidence_files::file_of(records)
        .map_err(|violation| refused("MIGRATION_INVALID", violation.detail))
}

/// What canon reads in `below`, a file of one record under `root`, in either layout.
fn read_file(
    kind: RecordKind,
    root: &Path,
    below: &Path,
) -> Result<canon_store::tier::TierReadResult, CliError> {
    let tier = if canon_store::partition::is_one_record_a_file(below) {
        GitTier::before_0631(root)
    } else {
        GitTier::new(root)
    };
    tier.read_at(kind, below).map_err(|e| store(&e))
}

/// The evidence record in `path`, a file of its own, held to its name and its digest.
fn read_evidence(repo: &Path, root: &Path, path: &Path) -> Result<Value, CliError> {
    let below = path.strip_prefix(root).unwrap_or(path);
    let mut read = read_file(RecordKind::Evidence, root, below)?;
    match (read.records.pop(), read.violations.first()) {
        (Some(raw), None) => Ok(raw.0),
        (_, violation) => Err(invalid(
            repo,
            path,
            violation.map_or("it holds no record", |violation| &violation.detail),
        )),
    }
}

/// The files of a kind that has one for each record, with their paths below a root.
#[derive(Default)]
struct OneFileRecords {
    sound: Vec<(PathBuf, RawRecord)>,
    /// The bytes of those canon refuses: a record of a shape it does not know, one changed by hand, one under a wrong name.
    unsound: Vec<(PathBuf, Vec<u8>)>,
}

impl OneFileRecords {
    fn below(kind: RecordKind, root: &Path) -> Result<Self, CliError> {
        let mut records = Self::default();
        for path in record_files(&root.join(format!("kind={}", kind.as_str())), &["json"])? {
            let below = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            let mut read = read_file(kind, root, &below)?;
            if let Some(raw) = read.records.pop().filter(|_| read.violations.is_empty()) {
                records.sound.push((below, raw));
            } else {
                let bytes = canon_store::eio::read(&path).map_err(|e| unreadable(&path, &e))?;
                records.unsound.push((below, bytes));
            }
        }
        Ok(records)
    }
}

/// Every file below `dir` with one of `extensions`, in path order.
fn record_files(dir: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>, CliError> {
    let mut files = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match canon_store::eio::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(unreadable(&folder, &e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| unreadable(&folder, &e))?;
            let path = entry.path();
            if entry
                .file_type()
                .map_err(|e| unreadable(&path, &e))?
                .is_dir()
            {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|e| extensions.iter().any(|wanted| e == *wanted))
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The digests of all evidence, review and finding records of `repo`, in either layout, each once, as one hash.
pub(crate) fn fingerprint(repo: &Path) -> Result<String, CliError> {
    let roots = Roots::of(repo);
    fingerprint_of(repo, &roots, &misnamed(&roots)?)
}

/// [`fingerprint`]: the misnamed copies the stage removes do not count, so it is the same before and after.
fn fingerprint_of(repo: &Path, roots: &Roots, misnamed: &Misnamed) -> Result<String, CliError> {
    let mut found: BTreeSet<(bool, &'static str, String)> = BTreeSet::new();
    for root in roots.all() {
        let staged = root == roots.staging;
        for path in record_files(&root.join("kind=evidence"), &["json"])? {
            if misnamed.copies.contains_key(&path) {
                continue;
            }
            let body = read_evidence(repo, root, &path)?;
            let identity = evidence_files::identity(&body);
            found.insert((staged, RecordKind::Evidence.as_str(), identity));
        }
        for kind in [RecordKind::Review, RecordKind::Finding] {
            let records = OneFileRecords::below(kind, root)?;
            found.extend(records.sound.iter().map(|(_, raw)| {
                let identity = evidence_files::identity(&raw.0);
                (staged, kind.as_str(), identity)
            }));
            let unsound = records.unsound.iter();
            found.extend(
                unsound
                    .filter(|(path, _)| !misnamed.copies.contains_key(&root.join(path)))
                    .map(|(_, bytes)| {
                        let bytes = canon_model::sha256_hex(bytes);
                        (staged, kind.as_str(), bytes)
                    }),
            );
        }
        let tier = GitTier::new(root);
        for path in tier.evidence_paths().map_err(|e| store(&e))? {
            let absolute = root.join(&path);
            if canon_store::partition::is_one_record_a_file(&path)
                || misnamed.copies.contains_key(&absolute)
            {
                continue;
            }
            let read = tier
                .read_at(RecordKind::Evidence, &path)
                .map_err(|e| store(&e))?;
            if let Some(violation) = read.violations.first() {
                return Err(invalid(repo, &absolute, &violation.detail));
            }
            found.extend(read.records.iter().map(|raw| {
                let identity = evidence_files::identity(&raw.0);
                (staged, RecordKind::Evidence.as_str(), identity)
            }));
        }
    }
    let mut hash = Sha256::new();
    for (staged, kind, digest) in found {
        hash.update(format!("{staged} {kind} {digest}\n"));
    }
    Ok(format!(
        "sha256:{}",
        canon_model::hex_lower(hash.finalize())
    ))
}

fn invalid(repo: &Path, path: &Path, why: &str) -> CliError {
    let path = relative(repo, path);
    refused(
        "MIGRATION_INVALID",
        format!("`{path}` does not read: {why}; nothing was changed"),
    )
    .reason("FIXITY_FAILED")
    .hint(atip::Hint::text(crate::served::or(
        &format!("restore the file from git history (`git log --oneline -- {path}`), or remove it when no version of it reads, then run `canon migrate` again"),
        &format!("restore the file in the product repository under its right name (from git history: `git log --oneline -- {path}`), or remove it, push, and import again"),
    )))
}

fn store(e: &canon_store::tier::StoreError) -> CliError {
    crate::read_cause::repo_error(format!("cannot read the records of the ledger: {e}"))
}

fn relative(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Whether `.canon/format` says the records have the format of 0.58 or a later one: then only their layout can be old.
pub(crate) fn records_are_current(marker: Option<&str>) -> bool {
    marker.is_some_and(|marker| marker == RECORDS_058 || marker == paths::FORMAT_VERSION)
}

/// What `.canon/format` said from 0.58 to 0.63.0.
pub(crate) const RECORDS_058: &str = "0.58";
