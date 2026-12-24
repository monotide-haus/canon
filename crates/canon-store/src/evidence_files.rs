//! Evidence files: one file for each command that recorded evidence, one record a line.
//!
//! `kind=evidence/month=<yyyy-mm>/<time of the oldest record>_<digest8 of the file>.jsonl`, the lines in the order of their time
//! and digest. A line is a record in canonical form, exactly the record a file of its own held before; what reads records
//! never sees the file. A file is not edited once it is written, so two branches never change the same one.
//!
//! # Which side a line is on
//! A file stays in the ledger while one of its lines is in force, so a ledger file also holds superseded lines. They count as
//! the archive's: a read of the ledger returns the lines in force, and a read of the archive the lines of the archive's files
//! and the superseded ones of the ledger's. A record that stands in two files (two branches moved it to the new layout, or a
//! crash came between two steps of a promotion) counts once. Below a root that has no archive (staging, a fixture) every line
//! counts, as every file does there.
//!
//! # What a read costs
//! [`EvidenceFold`] takes from each line the few fields the archive rule asks about and keeps where the current record of each
//! group stands, never a body. Only the lines in force are then parsed and checked whole. The checksum in a file's name covers
//! all its lines on every read: when it does not match, each line of that file is checked, and a changed one is refused before
//! it can pass for a superseded one. A line without a digest of its own (schema 1) has only that checksum to vouch for it and is
//! refused with it.
//!
//! # Summaries
//! Of a file a canon server moved to its store of old evidence the archive holds a summary ([`canon_model::evidence_file`]). Its
//! lines are read as archived records; a summary in the ledger is refused, since nothing there may be cut short.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};
pub use canon_model::evidence_file::{identity, EXTENSION};
use canon_model::evidence_file::{is_as_named, is_summary, place};
use canon_model::{paths, EvidenceRecord, FailureClass};
use chrono::{DateTime, Utc};
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::Value;

use crate::git_tier::FileStamp;
use crate::partition::content_digest;
use crate::tier::StoreError;

/// The fields of one evidence record the archive rule reads. A text that JSON has to escape is in none of them, so all are
/// borrowed from the line; a line that does not read this way is judged by the whole check instead.
#[derive(Debug, Deserialize)]
struct Head<'a> {
    at: DateTime<Utc>,
    schema: u32,
    #[serde(borrow)]
    actor: HeadActor<'a>,
    activity: Option<&'a str>,
    project_id: Option<&'a str>,
    task_id: Option<&'a str>,
    scenario_id: Option<&'a str>,
    run_id: Option<&'a str>,
    evidence_sha: Option<&'a str>,
    run_seq: Option<u64>,
    lifecycle: Option<&'a str>,
    flagged: Option<HeadFlag>,
    validation: Option<IgnoredAny>,
    audit: Option<IgnoredAny>,
    brief_override: Option<IgnoredAny>,
    approval: Option<IgnoredAny>,
}

#[derive(Debug, Deserialize)]
struct HeadActor<'a> {
    role: Option<&'a str>,
}

#[derive(Debug, Deserialize)]
struct HeadFlag {
    flagged: bool,
}

/// Whether a reader wants the record of a line, told by its bytes.
pub(crate) type Wanted<'a> = dyn Fn(&[u8]) -> bool + 'a;

/// Where a record stands: the file's place in the list of files, and the bytes of its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Place {
    pub(crate) file: u32,
    pub(crate) start: u32,
    pub(crate) end: u32,
}

/// What a group is of. Each is a fold some reader makes over the evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Of {
    /// `latest_verdicts`, staleness: the latest per (subject, role).
    Cell,
    /// Review pins: the latest per role among one project's records.
    ProjectCell,
    /// Risk tiers, the artifact check, evidence binding, coverage: the latest per (project, subject).
    Project,
    /// The latest per subject.
    Subject,
    /// `live_bindings_of` and the acceptance's `sha`: the latest record that carries an `evidence_sha`.
    Sha,
    /// Promotion's next `run_seq`: `1 + max(run_seq)` per (role, surface).
    Sequence,
}

/// Declared evidence, a validation and an audit never supersede each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Judgment {
    Declared,
    Validation,
    Audit,
}

/// A name of the records, by its number in [`Names`]; `NONE` where the record has none.
type Name = u32;
const NONE: Name = 0;

type Group = (Judgment, Of, Name, Name, Name);

#[derive(Debug, Default)]
struct Names(HashMap<Box<str>, Name>);

impl Names {
    fn of(&mut self, text: Option<&str>) -> Name {
        let Some(text) = text else { return NONE };
        if let Some(name) = self.0.get(text) {
            return *name;
        }
        let name = Name::try_from(self.0.len() + 1).expect("fewer names than bytes in the ledger");
        self.0.insert(text.into(), name);
        name
    }
}

/// The code and run a record is about, which an approval is bound to.
type Generation = (Name, Name, Name);

#[derive(Debug, Clone, Copy)]
struct Current {
    rank: (i128, u32),
    place: Place,
    generation: Generation,
}

#[derive(Debug)]
struct Approval {
    place: Place,
    groups: Vec<Group>,
    generation: Generation,
}

/// The archive rule over evidence, one record at a time. What it keeps is a number for each name and a place for each group.
#[derive(Debug, Default)]
pub(crate) struct EvidenceFold {
    names: Names,
    current: HashMap<Group, Current>,
    /// Records that stay whatever their groups say.
    pinned: Vec<Place>,
    approvals: Vec<Approval>,
}

impl EvidenceFold {
    /// Take in the record at `place`. Records come in path order: of two that are equal in everything the first stays.
    /// `typed_digest` gives the digest the gate breaks a tie of `at` and `schema` by, asked for on a tie alone.
    fn add(
        &mut self,
        head: &Head<'_>,
        place: Place,
        typed_digest: &mut dyn FnMut(Place) -> Result<String, StoreError>,
    ) -> Result<(), StoreError> {
        if head.task_id.is_none() && head.scenario_id.is_none() {
            // No cell identity: no fold groups it, so nothing supersedes it.
            self.pinned.push(place);
            return Ok(());
        }
        let judgment = if is_audit(head) {
            Judgment::Audit
        } else if head.validation.is_some() {
            Judgment::Validation
        } else {
            Judgment::Declared
        };
        let role = self.names.of(head.actor.role);
        let project = self.names.of(head.project_id);
        let generation = (
            project,
            self.names.of(head.evidence_sha),
            self.names.of(head.run_id),
        );
        let at = head.at.timestamp_nanos_opt().map_or_else(
            || i128::from(head.at.timestamp()) * 1_000_000_000,
            i128::from,
        );
        let latest = Current {
            rank: (at, head.schema),
            place,
            generation,
        };

        let task = head.task_id.map(|task| self.names.of(Some(task)));
        let scenario = head.scenario_id.map(|id| self.names.of(Some(id)));
        let mut approved = Vec::new();
        for subject in task.into_iter().chain(scenario) {
            let project_group = (judgment, Of::Project, project, subject, NONE);
            for group in [
                (judgment, Of::Cell, subject, role, NONE),
                (judgment, Of::ProjectCell, project, subject, role),
                project_group,
                (judgment, Of::Subject, subject, NONE, NONE),
            ] {
                self.offer(group, latest, Some(typed_digest))?;
            }
            approved.push(project_group);
        }
        if let (Some(scenario), Some(_)) = (scenario, head.evidence_sha) {
            let group = (judgment, Of::Sha, project, scenario, NONE);
            self.offer(group, latest, Some(typed_digest))?;
        }
        if let (Some(run_seq), Some(_)) = (head.run_seq, head.actor.role) {
            // `<area>.<surface>.<nn>`, or the change a task belongs to.
            let surface = head
                .scenario_id
                .and_then(|id| id.rsplit_once('.'))
                .map(|(surface, _)| surface.replace('.', "-"))
                .or_else(|| {
                    let task = head.task_id?;
                    Some(
                        task.split_once('#')
                            .map_or(task, |(change, _)| change)
                            .to_string(),
                    )
                });
            if let Some(surface) = surface {
                let surface = self.names.of(Some(&surface));
                let highest = Current {
                    rank: (i128::from(run_seq), 0),
                    ..latest
                };
                self.offer((judgment, Of::Sequence, role, surface, NONE), highest, None)?;
            }
        }
        if head.flagged.as_ref().is_some_and(|flag| flag.flagged)
            || head.lifecycle == Some("reviewed")
            || head.brief_override.is_some()
        {
            self.pinned.push(place);
        }
        if head.approval.is_some() && head.evidence_sha.is_some() {
            self.approvals.push(Approval {
                place,
                groups: approved,
                generation,
            });
        }
        Ok(())
    }

    fn offer(
        &mut self,
        group: Group,
        new: Current,
        tie: Option<&mut dyn FnMut(Place) -> Result<String, StoreError>>,
    ) -> Result<(), StoreError> {
        let Some(held) = self.current.get_mut(&group) else {
            self.current.insert(group, new);
            return Ok(());
        };
        let wins = match new.rank.cmp(&held.rank) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => match tie {
                Some(digest) => digest(new.place)? > digest(held.place)?,
                None => false,
            },
        };
        if wins {
            *held = new;
        }
        Ok(())
    }

    /// The places of the records in force, in path order: the current record of some group, the pinned ones, and an approval
    /// while the code and run it is bound to are the current ones.
    pub(crate) fn in_force(self) -> Vec<Place> {
        let approved = self.approvals.iter().filter(|approval| {
            approval.groups.iter().any(|group| {
                self.current
                    .get(group)
                    .is_some_and(|current| current.generation == approval.generation)
            })
        });
        let mut places: Vec<Place> = self
            .current
            .values()
            .map(|current| current.place)
            .chain(self.pinned.iter().copied())
            .chain(approved.map(|approval| approval.place))
            .collect();
        places.sort_unstable();
        places.dedup();
        places
    }
}

fn names_a_subject(json: &Value) -> bool {
    ["scenario_id", "task_id"]
        .iter()
        .any(|field| json[*field].is_string())
}

/// The head of a line that does not read as one, such as a line without a time: the newest of what it names.
fn unread_head(json: &Value) -> Head<'_> {
    Head {
        at: DateTime::<Utc>::MAX_UTC,
        schema: u32::MAX,
        actor: HeadActor {
            role: json["actor"]["role"].as_str(),
        },
        activity: json["activity"].as_str(),
        project_id: json["project_id"].as_str(),
        task_id: json["task_id"].as_str(),
        scenario_id: json["scenario_id"].as_str(),
        run_id: None,
        evidence_sha: json["evidence_sha"].as_str(),
        run_seq: None,
        lifecycle: None,
        flagged: None,
        validation: (!json["validation"].is_null()).then_some(IgnoredAny),
        audit: (!json["audit"].is_null()).then_some(IgnoredAny),
        brief_override: None,
        approval: None,
    }
}

fn is_audit(head: &Head<'_>) -> bool {
    if head.schema >= RecordKind::Evidence.schema_version() {
        head.activity == Some("audit")
    } else {
        head.audit.is_some()
    }
}

/// The digest the gate folds by: the typed record's, not the file's.
fn typed_digest(json: &Value) -> String {
    EvidenceRecord::deserialize(json)
        .ok()
        .and_then(|record| serde_json::to_value(record).ok())
        .map_or_else(String::new, |typed| content_digest(&typed))
}

/// Which of `bodies`, given in path order, are in force.
pub fn in_force(bodies: &[&Value]) -> Result<HashSet<usize>, StoreError> {
    let place = |index: usize| Place {
        file: u32::try_from(index).expect("fewer records than u32::MAX"),
        start: 0,
        end: 0,
    };
    let mut fold = EvidenceFold::default();
    for (index, json) in bodies.iter().enumerate() {
        // what the whole check would refuse is judged by nobody, and stays
        match (EvidenceRecord::deserialize(*json), Head::deserialize(*json)) {
            (Ok(_), Ok(head)) => fold.add(&head, place(index), &mut |at| {
                Ok(typed_digest(bodies[at.file as usize]))
            })?,
            _ => fold.pinned.push(place(index)),
        }
    }
    Ok(fold
        .in_force()
        .into_iter()
        .map(|place| place.file as usize)
        .collect())
}

/// The lines of a file, each with its place.
fn lines(file: u32, bytes: &[u8]) -> impl Iterator<Item = (Place, &[u8])> {
    let mut start = 0;
    bytes
        .split_inclusive(|byte| *byte == b'\n')
        .filter_map(move |line| {
            let from = start;
            start += line.len();
            let text = line.strip_suffix(b"\n").unwrap_or(line);
            let place = Place {
                file,
                start: u32::try_from(from).ok()?,
                end: u32::try_from(from + text.len()).ok()?,
            };
            Some((place, text))
        })
}

fn at_place(bytes: &[u8], place: Place) -> &[u8] {
    &bytes[place.start as usize..place.end as usize]
}

/// Whether the file would be [`is_as_named`] with LF for each CRLF. It is refused either way: this only says why.
fn has_other_line_ends(relative: &Path, bytes: &[u8]) -> bool {
    let mut plain = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        match line.strip_suffix(b"\r\n") {
            Some(text) => {
                plain.extend_from_slice(text);
                plain.push(b'\n');
            }
            None => plain.extend_from_slice(line),
        }
    }
    plain.len() < bytes.len() && is_as_named(relative, &plain)
}

/// What `.canon/.gitattributes` of `repo` has to hold ([`paths::with_record_attributes`]), whether it is there or not.
pub fn missing_attributes(repo: &Path) -> std::io::Result<Option<String>> {
    match crate::eio::read_to_string(repo.join(paths::RECORD_ATTRIBUTES_FILE)) {
        Ok(text) => Ok(paths::with_record_attributes(&text)),
        // a root that is no directory is refused by the write
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(paths::with_record_attributes(""))
        }
        Err(e) => Err(e),
    }
}

/// Make git leave the evidence files of `repo` as they are: whether the line had to be added.
pub fn ensure_attributes(repo: &Path) -> std::io::Result<bool> {
    let Some(text) = missing_attributes(repo)? else {
        return Ok(false);
    };
    crate::atomic::write_atomic(&repo.join(paths::RECORD_ATTRIBUTES_FILE), text.as_bytes())?;
    Ok(true)
}

/// An evidence file found by a walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EvidenceFile {
    pub(crate) absolute: PathBuf,
    pub(crate) relative: PathBuf,
    pub(crate) stamp: Option<FileStamp>,
}

/// A record and the file it stands in.
pub(crate) type Located = (PathBuf, Arc<RawRecord>);

/// The evidence files of one ledger, read: the lines in force, and what does not read.
#[derive(Debug)]
pub(crate) struct LedgerEvidence {
    pub(crate) files: Vec<EvidenceFile>,
    in_force: Vec<(Place, Arc<RawRecord>)>,
    pub(crate) violations: Vec<EvidenceViolation>,
    /// The files with a line, or as a whole, that does not read.
    damaged: HashSet<u32>,
}

impl LedgerEvidence {
    pub(crate) fn located(&self) -> impl Iterator<Item = Located> + '_ {
        self.in_force.iter().map(|(place, raw)| {
            let file = &self.files[place.file as usize];
            (file.relative.clone(), Arc::clone(raw))
        })
    }

    /// The files without a line in force; none while a line of the ledger does not read. That line supersedes the older ones as long
    /// as nobody mends it, so what it alone supersedes must stay where it is.
    pub(crate) fn superseded_files(&self) -> Vec<&EvidenceFile> {
        if !self.damaged.is_empty() {
            return Vec::new();
        }
        let held: HashSet<u32> = self.in_force.iter().map(|(place, _)| place.file).collect();
        (0..)
            .zip(&self.files)
            .filter(|(index, _)| !held.contains(index))
            .map(|(_, file)| file)
            .collect()
    }
}

/// The last reading of each ledger by this process. One command reads the evidence several times; while no file has changed it
/// gets the same reading, and after a write only the lines of new files are checked again.
static READINGS: LazyLock<Mutex<HashMap<PathBuf, Arc<LedgerEvidence>>>> =
    LazyLock::new(Default::default);

/// The evidence in force below `root`, of which `files` are the evidence files in path order.
pub(crate) fn read_ledger(
    root: &Path,
    files: Vec<EvidenceFile>,
) -> Result<Arc<LedgerEvidence>, StoreError> {
    let before = READINGS
        .lock()
        .expect("evidence readings lock poisoned")
        .get(root)
        .cloned();
    let settled = files.iter().all(|file| file.stamp.is_some());
    if let Some(before) = before
        .as_ref()
        .filter(|held| settled && held.files == files)
    {
        return Ok(Arc::clone(before));
    }
    let read = Arc::new(read_files(files, before.as_deref())?);
    READINGS
        .lock()
        .expect("evidence readings lock poisoned")
        .insert(root.to_path_buf(), Arc::clone(&read));
    Ok(read)
}

/// Which lines of `files` are in force among all their lines. `before` is an earlier reading: a line it checked, of a file that
/// has not changed, is not checked again.
fn read_files(
    files: Vec<EvidenceFile>,
    before: Option<&LedgerEvidence>,
) -> Result<LedgerEvidence, StoreError> {
    let mut violations = Vec::new();
    let mut damaged = HashSet::new();
    let mut fold = EvidenceFold::default();
    let mut broken: HashSet<Place> = HashSet::new();
    let mut bytes = Vec::new();
    for (index, file) in files.iter().enumerate() {
        crate::git_tier::read_counted_into(&file.absolute, &mut bytes)?;
        let index = u32::try_from(index).expect("fewer files than u32::MAX");
        // A line in a file that is not as named may have been changed so that it passes for a superseded one.
        let refused = if is_as_named(&file.relative, &bytes) {
            HashSet::new()
        } else {
            damaged.insert(index);
            refuse_changed(&file.relative, index, &bytes, &mut violations)
        };
        // checked once for the whole file, not once for each text in it
        let text = std::str::from_utf8(&bytes).ok();
        for (place, line) in lines(index, &bytes) {
            let head = match text {
                Some(text) => serde_json::from_str(&text[place.start as usize..place.end as usize]),
                None => serde_json::from_slice(line),
            };
            match head {
                Ok(head) => fold.add(&head, place, &mut |at| {
                    let other;
                    let held = if at.file == index {
                        &bytes
                    } else {
                        other = crate::eio::read(&files[at.file as usize].absolute)?;
                        &other
                    };
                    Ok(typed_digest(&serde_json::from_slice(at_place(held, at))?))
                })?,
                // The whole check says what is wrong with it. While it says what it is of, it is the newest of that: nobody can
                // tell that an older verdict still holds.
                Err(_) => match serde_json::from_slice::<Value>(line) {
                    Ok(json) if names_a_subject(&json) => {
                        fold.add(&unread_head(&json), place, &mut |_| Ok(String::new()))?;
                    }
                    _ => fold.pinned.push(place),
                },
            }
        }
        broken.extend(refused);
    }

    let known = before.map_or_default(|held| held.checked(&files));
    let mut places = fold.in_force();
    // A refused line that says what it is of was folded like any other: it is not in force, and no older verdict is in its place.
    places.retain(|place| !broken.contains(place));
    let mut in_force = Vec::with_capacity(places.len());
    let mut seen: HashSet<String> = HashSet::with_capacity(places.len());
    for of_file in places.chunk_by(|a, b| a.file == b.file) {
        let file = &files[of_file[0].file as usize];
        let missing: Vec<Place> = of_file
            .iter()
            .filter(|place| !known.contains_key(place))
            .copied()
            .collect();
        if !missing.is_empty() {
            crate::eio::read_into(&file.absolute, &mut bytes)?;
        }
        let mut checked = check_lines(&file.relative, &bytes, &missing);
        for place in of_file {
            let loaded = match known.get(place) {
                Some(raw) => Ok(Arc::clone(raw)),
                None => checked
                    .next()
                    .expect("every missing line was checked")
                    .map(Arc::new),
            };
            match loaded {
                Ok(raw) => {
                    if seen.insert(identity(&raw.0)) {
                        in_force.push((*place, raw));
                    }
                }
                Err(violation) => {
                    damaged.insert(place.file);
                    violations.push(violation);
                }
            }
        }
    }
    Ok(LedgerEvidence {
        files,
        in_force,
        violations,
        damaged,
    })
}

impl LedgerEvidence {
    /// The checked lines of the files that are still the same, by their place in `now`.
    fn checked(&self, now: &[EvidenceFile]) -> HashMap<Place, Arc<RawRecord>> {
        let same: HashMap<&Path, u32> = (0..)
            .zip(now)
            .filter(|(_, file)| file.stamp.is_some())
            .map(|(index, file)| (file.absolute.as_path(), index))
            .collect();
        self.in_force
            .iter()
            .filter_map(|(place, raw)| {
                let file = &self.files[place.file as usize];
                let index = *same.get(file.absolute.as_path())?;
                (now[index as usize].stamp == file.stamp).then(|| {
                    let place = Place {
                        file: index,
                        ..*place
                    };
                    (place, Arc::clone(raw))
                })
            })
            .collect()
    }
}

/// Whether the digest of the record vouches for its line in the file at `relative`: a record of schema 1 has none, and that of a
/// summary's line is the digest of the original.
fn vouches_for_itself(relative: &Path, json: &Value) -> bool {
    !is_summary(relative) && json.get("digest").is_some_and(Value::is_string)
}

/// Check every line of a file that is not as named: the places nothing may use, which are the changed lines and those without a
/// digest of their own. When no changed line accounts for it, or such a line is refused, the file is refused as a file too.
fn refuse_changed(
    relative: &Path,
    index: u32,
    bytes: &[u8],
    violations: &mut Vec<EvidenceViolation>,
) -> HashSet<Place> {
    let places: Vec<Place> = lines(index, bytes).map(|(place, _)| place).collect();
    let mut refused = HashSet::new();
    let mut unvouched = false;
    for (place, checked) in places.iter().zip(check_lines(relative, bytes, &places)) {
        match checked {
            Ok(raw) if vouches_for_itself(relative, &raw.0) => {}
            Ok(_) => {
                unvouched = true;
                refused.insert(*place);
            }
            Err(violation) => {
                refused.insert(*place);
                violations.push(violation);
            }
        }
    }
    if refused.is_empty() || unvouched {
        let why = if has_other_line_ends(relative, bytes) {
            format!(
                "git wrote its line ends as CRLF (`core.autocrlf`), and canon wrote LF: add the line `{}` to `{}`, commit that, then delete this file and take it from git again (`git checkout -- <file>`)",
                paths::RECORD_ATTRIBUTES_LINE,
                paths::RECORD_ATTRIBUTES_FILE
            )
        } else {
            "the file is not the one its name says: a line was changed, added, taken out or moved, or the file was renamed or put in another folder; restore it from git".to_string()
        };
        violations.push(EvidenceViolation::new(
            FailureClass::RecordDigestMismatch,
            relative.display().to_string(),
            why,
        ));
    }
    refused
}

/// The archive's side: every line of the archive's `files`, and the lines of the ledger that are not in force, each checked whole
/// and handed over once. `wanted` looks at the text of a line first; one it does not want is not parsed, and then an archive's
/// file is held to its checksum only for a line it alone vouches for. Returns what does not read. Nothing is kept but the digests.
pub(crate) fn each_archived(
    ledger: Option<&LedgerEvidence>,
    files: &[EvidenceFile],
    wanted: Option<&Wanted<'_>>,
    each: &mut dyn FnMut(&Path, RawRecord),
) -> Result<Vec<EvidenceViolation>, StoreError> {
    let mut violations = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut current: HashSet<Place> = HashSet::new();
    if let Some(ledger) = ledger {
        for (place, raw) in &ledger.in_force {
            current.insert(*place);
            seen.insert(identity(&raw.0));
        }
    }
    let ledger_files = ledger.map_or(&[][..], |ledger| &ledger.files);
    let mut bytes = Vec::new();
    for (index, file, archived) in (0..)
        .zip(ledger_files)
        .map(|(index, file)| (index, file, false))
        // of a record that stands in both, the original comes before its summary
        .chain(
            [false, true]
                .into_iter()
                .flat_map(|summary| {
                    files
                        .iter()
                        .filter(move |file| is_summary(&file.relative) == summary)
                })
                .map(|file| (u32::MAX, file, true)),
        )
    {
        crate::git_tier::read_counted_into(&file.absolute, &mut bytes)?;
        let changed = if archived {
            wanted.is_none() && !is_as_named(&file.relative, &bytes)
        } else {
            ledger.is_some_and(|ledger| ledger.damaged.contains(&index))
        };
        let refused = if changed {
            let mut found = Vec::new();
            let refused = refuse_changed(&file.relative, index, &bytes, &mut found);
            // the ledger's own reading says so of its files
            if archived {
                violations.extend(found);
            }
            refused
        } else {
            HashSet::new()
        };
        let places: Vec<Place> = lines(index, &bytes)
            .filter(|(place, line)| {
                (archived || !current.contains(place))
                    && !refused.contains(place)
                    && wanted.is_none_or(|wanted| wanted(line))
            })
            .map(|(place, _)| place)
            .collect();
        let mut as_named = wanted.is_none().then_some(true);
        for loaded in check_lines(&file.relative, &bytes, &places) {
            match loaded {
                Ok(raw) => {
                    let vouched = vouches_for_itself(&file.relative, &raw.0)
                        || *as_named.get_or_insert_with(|| is_as_named(&file.relative, &bytes));
                    if vouched && seen.insert(identity(&raw.0)) {
                        each(&file.relative, raw);
                    }
                }
                Err(violation) => violations.push(violation),
            }
        }
    }
    Ok(violations)
}

/// What a read of one record's canonical line would refuse.
pub(crate) fn check_record(relative: &Path, line: &[u8]) -> Result<RawRecord, EvidenceViolation> {
    check_line(relative, line, line)
}

/// Every line of one file checked whole: the records, and what does not read. For a root where every line counts.
pub(crate) fn read_whole(
    file: &EvidenceFile,
) -> Result<(Vec<RawRecord>, Vec<EvidenceViolation>), StoreError> {
    let mut bytes = Vec::new();
    crate::git_tier::read_counted_into(&file.absolute, &mut bytes)?;
    let mut violations = Vec::new();
    let refused = if is_as_named(&file.relative, &bytes) {
        HashSet::new()
    } else {
        refuse_changed(&file.relative, 0, &bytes, &mut violations)
    };
    let places: Vec<Place> = lines(0, &bytes)
        .map(|(place, _)| place)
        .filter(|place| !refused.contains(place))
        .collect();
    let mut records = Vec::with_capacity(places.len());
    for loaded in check_lines(&file.relative, &bytes, &places) {
        match loaded {
            Ok(raw) => records.push(raw),
            Err(violation) => violations.push(violation),
        }
    }
    Ok((records, violations))
}

/// Every line at `places` parsed and checked whole, in order.
fn check_lines<'a>(
    relative: &'a Path,
    bytes: &'a [u8],
    places: &'a [Place],
) -> impl Iterator<Item = Result<RawRecord, EvidenceViolation>> + 'a {
    places
        .iter()
        .map(move |place| check_line(relative, bytes, at_place(bytes, *place)))
}

fn check_line(relative: &Path, bytes: &[u8], line: &[u8]) -> Result<RawRecord, EvidenceViolation> {
    let checked = if is_summary(relative) {
        canon_model::evidence_file::check_summary(line)
    } else {
        canon_model::evidence_file::check(line)
    };
    checked.map_err(|violation| {
        let before = line.as_ptr() as usize - bytes.as_ptr() as usize;
        let number = 1 + memchr::memchr_iter(b'\n', &bytes[..before]).count();
        let detail = if violation.subject == "<candidate>" {
            violation.detail
        } else {
            format!("{}: {}", violation.subject, violation.detail)
        };
        EvidenceViolation::new(
            violation.class,
            format!("{}:{number}", relative.display()),
            detail,
        )
    })
}

/// Finds what a field of a record's line says without parsing the line: every string some object of it holds under that name, so
/// a caller gets more than the record's own field and never less.
#[derive(Debug)]
pub struct FieldText(memchr::memmem::Finder<'static>);

impl FieldText {
    pub fn new(field: &str) -> Self {
        Self(memchr::memmem::Finder::new(&format!("\"{field}\":\"")).into_owned())
    }

    pub fn values<'a>(&'a self, line: &'a [u8]) -> impl Iterator<Item = &'a str> + 'a {
        self.0.find_iter(line).filter_map(|at| {
            let rest = &line[at + self.0.needle().len()..];
            let end = memchr::memchr(b'"', rest)?;
            std::str::from_utf8(&rest[..end]).ok()
        })
    }
}

/// Where the archived records stand that name each scenario: made in one pass over the archive's side, which parses no line and
/// keeps no body. For a command that asks about one scenario after another.
#[derive(Debug)]
pub struct ScenarioLines {
    files: Vec<EvidenceFile>,
    places: HashMap<Box<str>, Vec<Place>>,
}

impl ScenarioLines {
    pub(crate) fn of(
        ledger: Option<&LedgerEvidence>,
        archived: Vec<EvidenceFile>,
    ) -> Result<Self, StoreError> {
        let current: HashSet<Place> = ledger
            .into_iter()
            .flat_map(|ledger| ledger.in_force.iter().map(|(place, _)| *place))
            .collect();
        let mut files = ledger.map_or_else(Vec::new, |ledger| ledger.files.clone());
        files.extend(archived);
        let field = FieldText::new("scenario_id");
        let mut places: HashMap<Box<str>, Vec<Place>> = HashMap::new();
        let mut bytes = Vec::new();
        for (index, file) in (0..).zip(&files) {
            crate::git_tier::read_counted_into(&file.absolute, &mut bytes)?;
            for (place, line) in lines(index, &bytes) {
                if current.contains(&place) {
                    continue;
                }
                for id in field.values(line) {
                    if let Some(held) = places.get_mut(id) {
                        held.push(place);
                    } else {
                        places.insert(id.into(), vec![place]);
                    }
                }
            }
        }
        Ok(Self { files, places })
    }

    /// The archived records whose text names `scenario`, checked whole; what does not read is left to the gate check.
    pub fn read(&self, scenario: &str) -> Result<Vec<RawRecord>, StoreError> {
        let mut found = Vec::new();
        let mut bytes = Vec::new();
        for of_file in self
            .places
            .get(scenario)
            .into_iter()
            .flat_map(|places| places.chunk_by(|a, b| a.file == b.file))
        {
            let file = &self.files[of_file[0].file as usize];
            crate::git_tier::read_counted_into(&file.absolute, &mut bytes)?;
            let mut as_named = None;
            found.extend(
                check_lines(&file.relative, &bytes, of_file)
                    .filter_map(Result::ok)
                    .filter(|raw| {
                        vouches_for_itself(&file.relative, &raw.0)
                            || *as_named.get_or_insert_with(|| is_as_named(&file.relative, &bytes))
                    }),
            );
        }
        Ok(found)
    }
}

/// The file one command's records make: its path below a tier root and its bytes. The same records make the same file, in
/// whatever order they come; a record given twice stands in it once.
pub fn file_of(records: &[Value]) -> Result<(PathBuf, Vec<u8>), EvidenceViolation> {
    let mut found: Vec<(DateTime<Utc>, String, String)> = Vec::with_capacity(records.len());
    for json in records {
        let at = json
            .get("at")
            .map(DateTime::<Utc>::deserialize)
            .transpose()
            .ok()
            .flatten()
            .ok_or_else(|| {
                EvidenceViolation::new(
                    FailureClass::Malformed,
                    "at",
                    "missing or not an RFC 3339 time",
                )
            })?;
        let line = serde_json::to_string(json).expect("a JSON value always serializes");
        found.push((at, identity(json), line));
    }
    found.sort_unstable();
    found.dedup();
    let Some((oldest, ..)) = found.first() else {
        return Err(EvidenceViolation::new(
            FailureClass::Malformed,
            "evidence",
            "an evidence file holds at least one record",
        ));
    };
    let oldest = *oldest;
    let mut bytes = Vec::with_capacity(found.iter().map(|(.., line)| line.len() + 1).sum());
    for (.., line) in &found {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
    }
    let folder = format!("kind={}", RecordKind::Evidence.as_str());
    Ok((PathBuf::from(folder).join(place(oldest, &bytes)), bytes))
}

#[cfg(test)]
mod tests {
    use canon_model::envelope::{Actor, Envelope};
    use canon_model::ids::{ProjectId, RoleId, ScenarioId};
    use canon_model::EvidenceVerdict;
    use chrono::{Duration, TimeZone};

    use super::*;
    use crate::git_tier::GitTier;
    use crate::tier::{RawWrite, StoredRecord, Tier, TierQuery};

    const EVIDENCE: RecordKind = RecordKind::Evidence;

    fn evidence(scenario: &str, seconds: i64) -> EvidenceRecord {
        let at = Utc.with_ymd_and_hms(2026, 3, 1, 12, 0, 0).unwrap() + Duration::seconds(seconds);
        EvidenceRecord::new(
            Envelope::new(
                1,
                EVIDENCE,
                at,
                Actor::new("agent-x", RoleId::parse("implementer").unwrap()),
            ),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("root").unwrap())
    }

    fn ledger(dir: &tempfile::TempDir) -> GitTier {
        GitTier::new(dir.path().join(".canon").join("ledger"))
    }

    /// Writes the records as one command does; the file they stand in.
    fn write(tier: &GitTier, records: &[EvidenceRecord]) -> PathBuf {
        let records: Vec<&dyn StoredRecord> = records
            .iter()
            .map(|record| record as &dyn StoredRecord)
            .collect();
        PathBuf::from(&tier.write_batch(&records).unwrap()[0].location)
    }

    fn scenarios(tier: &GitTier) -> Vec<String> {
        let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
        assert_eq!(read.violations, []);
        read.records
            .iter()
            .map(|raw| {
                let at = crate::tier::raw_record_at(raw).format("%S");
                format!("{}@{at}", raw.0["scenario_id"].as_str().unwrap())
            })
            .collect()
    }

    #[test]
    fn a_command_writes_one_file_that_does_not_depend_on_the_order_of_its_records() {
        let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (evidence("cart.add.01", 1), evidence("cart.add.02", 0));
        let path = write(&ledger(&one), &[a.clone(), b.clone()]);
        assert_eq!(path, write(&ledger(&other), &[b, a]));
        let name = path.to_str().unwrap();
        assert!(
            name.starts_with("kind=evidence/month=2026-03/20260301t120000000z_"),
            "{name}"
        );
        assert_eq!(
            scenarios(&ledger(&one)),
            ["cart.add.02@00", "cart.add.01@01"]
        );
    }

    #[test]
    fn a_file_moves_to_the_archive_when_its_last_line_is_superseded() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let archive = tier.archive_tier().unwrap();
        let first = write(
            &tier,
            &[evidence("cart.add.01", 0), evidence("cart.add.02", 0)],
        );
        let bytes = std::fs::read(tier.root().join(&first)).unwrap();

        write(&tier, &[evidence("cart.add.01", 5)]);
        assert_eq!(scenarios(&tier), ["cart.add.02@00", "cart.add.01@05"]);
        assert_eq!(
            scenarios(&archive),
            ["cart.add.01@00"],
            "a superseded line counts as archived where it lies"
        );
        assert_eq!(std::fs::read(tier.root().join(&first)).unwrap(), bytes);

        write(&tier, &[evidence("cart.add.02", 6)]);
        assert!(!tier.root().join(&first).exists());
        assert_eq!(std::fs::read(archive.root().join(&first)).unwrap(), bytes);
        let mut archived = scenarios(&archive);
        archived.sort_unstable();
        assert_eq!(archived, ["cart.add.01@00", "cart.add.02@00"]);
        assert_eq!(tier.read_history(EVIDENCE).unwrap().records.len(), 4);
    }

    #[test]
    fn a_record_in_two_files_counts_once_on_either_side() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let archive = tier.archive_tier().unwrap();
        let (old, shared) = (evidence("cart.add.01", 0), evidence("cart.add.02", 1));
        write(&tier, &[old.clone(), shared.clone()]);
        write(&tier, &[shared.clone(), evidence("cart.add.01", 9)]);
        // the archive holds a copy of a record in force, and of a superseded one
        write(&archive, &[old, shared]);
        assert_eq!(scenarios(&tier), ["cart.add.02@01", "cart.add.01@09"]);
        assert_eq!(scenarios(&archive), ["cart.add.01@00"]);
    }

    /// A record of today's schema, which carries its own digest.
    fn sealed(scenario: &str, seconds: i64) -> RawWrite {
        let mut json = serde_json::to_value(evidence(scenario, seconds)).unwrap();
        json["schema"] = EVIDENCE.schema_version().into();
        json["authority"] = "unapproved-policy".into();
        json["activity"] = "verification".into();
        let verdict = json.as_object_mut().unwrap().remove("verdict").unwrap();
        json["verification"] = verdict;
        RawWrite(RawRecord(json))
    }

    /// Bytes changed by hand, the line still valid JSON: refused by a plain read, whether the line was in force, was superseded,
    /// or is changed so that it no longer is what it was. A line without a digest of its own takes the file's other such lines
    /// with it, since nothing tells them apart.
    #[test]
    fn a_line_changed_by_hand_is_refused_on_every_read() {
        let changes = [
            ("12:00:00", "12:00:01"), // superseded, and stays so
            ("12:00:00", "12:00:09"), // superseded, and would be in force
            ("12:00:05", "11:00:05"), // in force, and would be superseded
            ("cart.add.02", "cart.add.03"),
        ];
        let lines = [("cart.add.01", 0), ("cart.add.01", 5), ("cart.add.02", 7)];
        for (from, to) in changes {
            for with_digest in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let tier = ledger(&dir);
                let records = lines.map(|(id, at)| {
                    if with_digest {
                        sealed(id, at)
                    } else {
                        RawWrite(RawRecord(serde_json::to_value(evidence(id, at)).unwrap()))
                    }
                });
                let records: Vec<&dyn StoredRecord> =
                    records.iter().map(|r| r as &dyn StoredRecord).collect();
                let path = PathBuf::from(&tier.write_batch(&records).unwrap()[0].location);
                assert_eq!(scenarios(&tier).len(), 2);
                let file = tier.root().join(&path);
                let text = std::fs::read_to_string(&file).unwrap();
                assert_eq!(text.matches(from).count(), 1, "{from}");
                std::fs::write(&file, text.replace(from, to)).unwrap();

                let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
                let [refused] = &*read.violations else {
                    panic!("{from} -> {to}: {:?}", read.violations);
                };
                assert_eq!(refused.class, FailureClass::RecordDigestMismatch);
                let named = path.display().to_string();
                if with_digest {
                    assert!(refused.subject.starts_with(&format!("{named}:")));
                    assert!(!read.records.is_empty(), "the other lines still count");
                } else {
                    assert_eq!(refused.subject, named);
                    assert!(read.records.is_empty());
                }
                let holds_change = |raw: &RawRecord| raw.0.to_string().contains(to);
                assert!(!read.records.iter().any(holds_change));
                let archived = tier.read_history(EVIDENCE).unwrap().records;
                assert!(!archived.iter().any(holds_change));
                tier.compact(false).unwrap();
                assert!(file.exists(), "a file that does not read stays");
            }
        }
    }

    /// No older verdict takes the place of a line that does not read, and the file with the older one stays until it is mended.
    #[test]
    fn a_broken_line_supersedes_in_the_reading_and_moves_nothing() {
        let write = |tier: &GitTier, records: &[RawWrite]| {
            let records: Vec<&dyn StoredRecord> =
                records.iter().map(|r| r as &dyn StoredRecord).collect();
            tier.root()
                .join(&tier.write_batch(&records).unwrap()[0].location)
        };
        let read = |tier: &GitTier| {
            let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
            let ids = read.records.iter().map(|raw| raw.0["scenario_id"].clone());
            let subjects = read.violations.into_iter().map(|v| v.subject);
            (ids.collect::<Vec<_>>(), subjects.collect::<Vec<_>>())
        };
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let older = write(&tier, &[sealed("cart.add.01", 0), sealed("cart.add.02", 0)]);
        let newer = write(&tier, &[sealed("cart.add.01", 5)]);
        let whole = std::fs::read_to_string(&newer).unwrap();
        let named = newer.strip_prefix(tier.root()).unwrap().display();
        let line = [format!("{named}:1")];

        std::fs::write(&newer, whole.replace("faithful", "divergent")).unwrap();
        assert_eq!(read(&tier), (vec!["cart.add.02".into()], line.to_vec()));
        assert_eq!(tier.read_history(EVIDENCE).unwrap().records.len(), 2);
        write(&tier, &[sealed("cart.add.02", 6)]);
        tier.compact(false).unwrap();
        assert!(
            older.exists(),
            "only the broken line supersedes cart.add.01"
        );

        // cut off: nothing says what it was of
        std::fs::write(&newer, &whole[..40]).unwrap();
        let both = vec!["cart.add.01".into(), "cart.add.02".into()];
        let (ids, violations) = read(&tier);
        assert_eq!(ids, both);
        assert!(violations.contains(&line[0]), "{violations:?}");

        std::fs::write(&newer, whole).unwrap();
        assert_eq!(read(&tier), (both, vec![]));
        tier.compact(false).unwrap();
        assert!(!older.exists(), "mended, the newer line supersedes it");
        assert_eq!(tier.read_history(EVIDENCE).unwrap().records.len(), 4);
    }

    /// A line that says what it is of and not when is the newest of it, for nobody can tell that an older verdict still holds.
    #[test]
    fn a_line_without_a_time_that_reads_takes_the_place_of_the_older_ones() {
        let changes: [fn(&str) -> String; 3] = [
            |line| line.replace("2026-03-01T12:00:05Z", "yesterday"),
            |line| line.replace("\"at\":\"2026-03-01T12:00:05Z\",", ""),
            |line| line.replace("\"schema\":", "\"schema\":-"),
        ];
        for change in changes {
            let dir = tempfile::tempdir().unwrap();
            let tier = ledger(&dir);
            let write = |records: &[RawWrite]| {
                let records: Vec<&dyn StoredRecord> =
                    records.iter().map(|r| r as &dyn StoredRecord).collect();
                tier.root()
                    .join(&tier.write_batch(&records).unwrap()[0].location)
            };
            let older = write(&[sealed("cart.add.01", 0), sealed("cart.add.02", 0)]);
            let newer = write(&[sealed("cart.add.01", 5)]);
            let whole = std::fs::read_to_string(&newer).unwrap();
            let broken = change(&whole);
            assert_ne!(broken, whole);
            std::fs::write(&newer, broken).unwrap();

            let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
            let ids: Vec<_> = read
                .records
                .iter()
                .map(|raw| &raw.0["scenario_id"])
                .collect();
            assert_eq!(ids, ["cart.add.02"]);
            let named = newer.strip_prefix(tier.root()).unwrap().display();
            assert_eq!(read.violations.len(), 1, "{:?}", read.violations);
            assert_eq!(read.violations[0].subject, format!("{named}:1"));
            tier.compact(false).unwrap();
            assert!(older.exists());
        }
    }

    #[test]
    fn a_file_with_other_line_ends_is_refused_with_the_line_that_prevents_it() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let path = write(
            &tier,
            &[evidence("cart.add.01", 0), evidence("cart.add.02", 5)],
        );
        let file = tier.root().join(path);
        let text = std::fs::read_to_string(&file).unwrap();
        let says = |bytes: &str| {
            std::fs::write(&file, bytes).unwrap();
            let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
            assert_eq!(read.violations.len(), 1, "{:?}", read.violations);
            assert_eq!(read.violations[0].class, FailureClass::RecordDigestMismatch);
            read.violations[0].detail.clone()
        };
        let other_ends = text.replace('\n', "\r\n");
        let said = says(&other_ends);
        assert!(
            said.contains(paths::RECORD_ATTRIBUTES_LINE)
                && said.contains(paths::RECORD_ATTRIBUTES_FILE),
            "{said}"
        );
        // changed as well: the line ends alone do not explain it
        let said = says(&other_ends.replace("cart.add.02", "cart.add.03"));
        assert!(said.contains("restore it from git"), "{said}");
    }

    /// Whole or broken: without a scenario there is nothing it could take the place of.
    #[test]
    fn a_line_that_names_no_scenario_supersedes_nothing() {
        let write = |tier: &GitTier, record: RawWrite| {
            tier.root()
                .join(&tier.write_batch(&[&record]).unwrap()[0].location)
        };
        let nameless = |seconds| {
            let mut record = sealed("cart.add.01", seconds).0;
            record.0.as_object_mut().unwrap().remove("scenario_id");
            record.0["run_id"] = "01j9z3q4w5e6r7t8y9v0p1a2sx".to_uppercase().into();
            RawWrite(record)
        };
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let older = write(&tier, sealed("cart.add.01", 0));
        write(&tier, nameless(5));
        write(&tier, nameless(6));
        assert_eq!(
            tier.read(&TierQuery::kind(EVIDENCE)).unwrap().records.len(),
            3
        );
        assert!(older.exists());

        // a newer line of the same scenario, of which the name was taken out by hand
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let other = tempfile::tempdir().unwrap();
        let newer = write(&ledger(&other), sealed("cart.add.01", 5));
        let older = write(&tier, sealed("cart.add.01", 0));
        let text = std::fs::read_to_string(&newer).unwrap();
        let named = newer.strip_prefix(ledger(&other).root()).unwrap();
        let broken = text.replace("\"scenario_id\":\"cart.add.01\",", "");
        assert_ne!(broken, text);
        std::fs::write(tier.root().join(named), broken).unwrap();
        let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
        assert_eq!(read.records.len(), 1);
        assert_eq!(read.records[0].0["scenario_id"], "cart.add.01");
        assert_eq!(read.violations.len(), 1, "{:?}", read.violations);
        assert_eq!(read.violations[0].subject, format!("{}:1", named.display()));
        tier.compact(false).unwrap();
        assert!(older.exists());
    }

    #[test]
    fn a_line_taken_out_of_a_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let path = write(
            &tier,
            &[evidence("cart.add.01", 0), evidence("cart.add.02", 5)],
        );
        let file = tier.root().join(&path);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.lines().next().unwrap().to_string() + "\n").unwrap();
        let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
        assert_eq!(read.violations.len(), 1);
        assert_eq!(read.violations[0].subject, path.display().to_string());
    }

    #[test]
    fn what_a_killed_write_left_is_no_evidence_file() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let path = write(&tier, &[evidence("cart.add.01", 0)]);
        let file = tier.root().join(&path);
        let beside = |end: &str| {
            let name = format!("{}{end}", file.file_name().unwrap().to_str().unwrap());
            std::fs::write(file.with_file_name(name), "{\"kind\":\"evi").unwrap();
        };
        beside(".tmp.4711.18f42a11ac46b0e5");
        assert_eq!(tier.evidence_paths().unwrap(), [path]);
        let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
        assert_eq!((read.records.len(), read.violations.len()), (1, 0));
        // any other name is a file canon did not write, and is reported
        beside(".bak");
        let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
        assert_eq!((read.records.len(), read.violations.len()), (1, 1));
    }

    #[test]
    fn a_batch_that_repeats_a_record_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let record = evidence("cart.add.01", 0);
        let refused = tier.write_batch(&[&record as &dyn StoredRecord, &record]);
        assert!(matches!(refused, Err(StoreError::DuplicatePath { .. })));
        assert_eq!(tier.evidence_paths().unwrap(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_file_of_one_record_from_an_earlier_canon_is_refused_with_the_migration() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let old = tier.root().join("kind=evidence");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("root_scenario_cart.add.01_0a1b2c3d.json"), "{}").unwrap();
        let read = tier.read(&TierQuery::kind(EVIDENCE)).unwrap();
        assert_eq!(read.records.len(), 0);
        assert_eq!(read.violations[0].class, FailureClass::OldLayout);
        assert!(read.violations[0].detail.contains("canon migrate"));
    }

    #[test]
    fn a_purge_takes_a_file_only_when_all_its_records_are_old_enough() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        let old = write(&tier, &[evidence("cart.add.01", 0)]);
        let across = write(
            &tier,
            &[evidence("cart.add.02", 0), evidence("cart.add.03", 9)],
        );
        let before = Utc.with_ymd_and_hms(2026, 3, 1, 12, 0, 5).unwrap();
        let count = tier.purge_before(EVIDENCE, before, false).unwrap();
        assert_eq!((count.matched, count.deleted), (1, 1));
        assert!(!tier.root().join(old).exists());
        assert!(tier.root().join(across).exists());
    }

    #[test]
    fn an_archived_record_is_found_by_the_scenario_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let tier = ledger(&dir);
        write(
            &tier,
            &[evidence("cart.add.01", 0), evidence("cart.add.02", 0)],
        );
        write(&tier, &[evidence("cart.add.01", 5)]);
        write(
            &tier,
            &[evidence("cart.add.01", 9), evidence("cart.add.02", 9)],
        );
        let lines = crate::snapshot::Snapshot::of(GitTier::new(tier.root()))
            .archived_scenario_lines()
            .unwrap()
            .unwrap();
        let of = |id: &str| lines.read(id).unwrap().len();
        assert_eq!(
            (of("cart.add.01"), of("cart.add.02"), of("cart.add.0")),
            (2, 1, 0)
        );
    }
}
