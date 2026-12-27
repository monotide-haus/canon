//! What a caller that keeps facts about the record files between calls tells a write of them, so that the write opens no
//! file for what is known already (#374). A record file is never edited, so what was said of it holds as long as it stands.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use canon_model::evidence::EvidenceViolation;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::evidence_files::{self, EvidenceFile, FileFacts, Wanted};
use crate::git_tier::{GitTier, SharedScanResult};
use crate::tier::StoreError;

/// The evidence files a caller knows, each by its path below its root: the ledger's line by line, the archive's by whom
/// their lines name. A file that is not among them is read.
#[derive(Debug)]
pub struct EvidenceOutline {
    pub ledger: HashMap<PathBuf, FileFacts>,
    /// Every evidence file of the archive, found out when a question first reaches them; `None` when they cannot be.
    pub archive: Lazy<Option<HashMap<PathBuf, ArchivedFacts>>>,
    /// Of each subject, the earliest archived version of its own record with a change, or of a change that names it;
    /// `None` when those records cannot be listed.
    pub adopted: Lazy<Option<HashMap<String, DateTime<Utc>>>>,
}

/// A part of the outline, worked out when first asked for.
pub type Lazy<T> = LazyLock<T, Box<dyn FnOnce() -> T + Send>>;

/// What an archived evidence file says that tells whether a question opens it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedFacts {
    /// The file is as named and every line of it reads; one that is not is always opened.
    sound: bool,
    /// Whom its lines name, each once.
    named: Vec<Line>,
}

/// The task, scenario and spec root some lines of a file name together.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Line {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scenario: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    /// The earliest of those that attest with no brief override; an audit attests nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unwaived: Option<DateTime<Utc>>,
}

impl ArchivedFacts {
    #[must_use]
    pub fn of(facts: &FileFacts) -> ArchivedFacts {
        type Names<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>);
        let mut named: BTreeMap<Names<'_>, Option<DateTime<Utc>>> = BTreeMap::new();
        for line in facts.lines() {
            let (task, scenario) = line.subjects();
            let held = named.entry((task, scenario, line.project())).or_default();
            *held = [*held, line.unwaived()].into_iter().flatten().min();
        }
        ArchivedFacts {
            sound: facts.is_sound(),
            named: named
                .into_iter()
                .map(|((task, scenario, project), unwaived)| Line {
                    task: task.map(str::to_string),
                    scenario: scenario.map(str::to_string),
                    project: project.map(str::to_string),
                    unwaived,
                })
                .collect(),
        }
    }

    fn may_hold(&self, wanted: &Named<'_>) -> bool {
        !self.sound
            || self
                .named
                .iter()
                .any(|line| wanted(line.task.as_deref(), line.scenario.as_deref()))
    }
}

impl EvidenceOutline {
    /// Whether a line of an evidence file attests `scenario` of spec root `project`, with no brief override, before
    /// `before`; `None` while a file does not read whole, which only a read of its lines may judge, or the archive is not
    /// known.
    #[must_use]
    pub fn attested_before(
        &self,
        project: &str,
        scenario: &str,
        before: DateTime<Utc>,
    ) -> Option<bool> {
        let archive = (*self.archive).as_ref()?;
        let sound = self.ledger.values().all(FileFacts::is_sound)
            && archive.values().all(|facts| facts.sound);
        sound.then(|| {
            let in_ledger = self.ledger.values().flat_map(FileFacts::lines).any(|line| {
                line.project() == Some(project)
                    && line.subjects().1 == Some(scenario)
                    && line.unwaived().is_some_and(|at| at < before)
            });
            in_ledger
                || archive.values().flat_map(|facts| &facts.named).any(|line| {
                    line.project.as_deref() == Some(project)
                        && line.scenario.as_deref() == Some(scenario)
                        && line.unwaived.is_some_and(|at| at < before)
                })
        })
    }
}

/// Whether a reader wants the lines that name this task and scenario.
pub type Named<'a> = dyn Fn(Option<&str>, Option<&str>) -> bool + 'a;

/// What a line in force says of the number its file of records takes next.
#[derive(Debug, Clone, Copy)]
pub struct Numbered<'a> {
    pub role: Option<&'a str>,
    pub task_id: Option<&'a str>,
    pub scenario_id: Option<&'a str>,
    pub run_seq: u64,
    /// The file the line stands in, below the ledger.
    pub path: &'a std::path::Path,
}

/// The ledger's evidence files, each with what is known of it.
type Known<'a> = Vec<(EvidenceFile, Cow<'a, FileFacts>)>;

impl GitTier {
    /// This tier, told what is known of its evidence files and of those of the archive beside it.
    #[must_use]
    pub fn with_outline(mut self, outline: Arc<EvidenceOutline>) -> Self {
        self.set_outline(outline);
        self
    }

    fn known<'a>(&self, outline: &'a EvidenceOutline) -> Result<Known<'a>, StoreError> {
        let mut known = Vec::new();
        for file in self.evidence_files()? {
            let facts = match outline.ledger.get(&file.relative) {
                Some(facts) => Cow::Borrowed(facts),
                None => Cow::Owned(
                    self.evidence_facts(&[file.relative.as_path()])?
                        .pop()
                        .expect("facts of the one file asked about"),
                ),
            };
            known.push((file, facts));
        }
        Ok(known)
    }

    /// The files of the ledger with no line in force, told by the outline; `None` without one, or while something of the
    /// ledger does not read, which only a read of every line may judge.
    pub(crate) fn superseded_by_outline(
        &self,
    ) -> Result<Option<(usize, Vec<EvidenceFile>)>, StoreError> {
        let Some(outline) = self.outline() else {
            return Ok(None);
        };
        let known = self.known(outline)?;
        if !known.iter().all(|(_, facts)| facts.is_sound()) {
            return Ok(None);
        }
        let facts: Vec<&FileFacts> = known.iter().map(|(_, facts)| facts.as_ref()).collect();
        let in_force = evidence_files::in_force_of(&facts)?;
        if !in_force.violations.is_empty() {
            return Ok(None);
        }
        let held: HashSet<usize> = in_force.lines.iter().map(|(file, _)| *file).collect();
        let files = known.len();
        let moving = known
            .into_iter()
            .enumerate()
            .filter(|(at, _)| !held.contains(at))
            .map(|(_, (file, _))| file)
            .collect();
        Ok(Some((files, moving)))
    }

    /// Hands `each` what every line in force of the ledger says of its number, without opening a file the outline knows.
    /// `None` without an outline; else whether everything of the ledger read.
    pub fn evidence_numbering(
        &self,
        mut each: impl FnMut(Numbered<'_>),
    ) -> Result<Option<bool>, StoreError> {
        let Some(outline) = self.outline() else {
            return Ok(None);
        };
        let known = self.known(outline)?;
        let facts: Vec<&FileFacts> = known.iter().map(|(_, facts)| facts.as_ref()).collect();
        let in_force = evidence_files::in_force_of(&facts)?;
        for (file, line) in &in_force.lines {
            let (task_id, scenario_id) = line.subjects();
            if let Some(run_seq) = line.run_seq() {
                each(Numbered {
                    role: line.role(),
                    task_id,
                    scenario_id,
                    run_seq,
                    path: &known[*file].0.relative,
                });
            }
        }
        Ok(Some(in_force.violations.is_empty()))
    }

    /// The history a write asks about some tasks and scenarios: without an outline [`Self::evidence_with`] of `line`; with
    /// one, the ledger's lines in force that `named` takes and the archive's lines that `line` takes, of the files that hold a line
    /// `named` takes. A record may be given twice.
    pub fn evidence_named(
        &self,
        named: &Named<'_>,
        line: &Wanted<'_>,
    ) -> Result<SharedScanResult, StoreError> {
        let Some(outline) = self.outline() else {
            return self.evidence_with(line);
        };
        let mut found = Vec::new();
        let mut violations: Vec<EvidenceViolation> = Vec::new();
        // of the ledger the lines in force, as a read of it gives: a superseded one it still holds counts for nothing
        let known = self.known(outline)?;
        let facts: Vec<&FileFacts> = known.iter().map(|(_, facts)| facts.as_ref()).collect();
        let mut wanted = evidence_files::in_force_of(&facts)?.lines;
        wanted.retain(|(_, line)| {
            let (task, scenario) = line.subjects();
            named(task, scenario)
        });
        wanted.sort_by_key(|(file, _)| *file);
        for of_file in wanted.chunk_by(|a, b| a.0 == b.0) {
            let relative = &known[of_file[0].0].0.relative;
            let lines: Vec<&evidence_files::LineFacts> =
                of_file.iter().map(|(_, line)| *line).collect();
            for loaded in self.evidence_lines(relative, &lines)? {
                match loaded {
                    Ok(raw) => found.push((relative.clone(), Arc::new(raw))),
                    Err(violation) => violations.push(violation),
                }
            }
        }
        if let Some(archive) = self.archive_tier() {
            let known = (*outline.archive).as_ref();
            let mut files = archive.evidence_files()?;
            files.retain(|file| {
                known
                    .and_then(|known| known.get(&file.relative))
                    .is_none_or(|facts| facts.may_hold(named))
            });
            violations.extend(evidence_files::each_archived(
                None,
                &files,
                Some(line),
                &mut |relative, raw| found.push((relative.to_path_buf(), Arc::new(raw))),
            )?);
        }
        Ok((found, violations))
    }
}
