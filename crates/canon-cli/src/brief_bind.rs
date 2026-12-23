//! A brief bound to the repository it sits in (0.62): the sections `canon.yaml` requires now, the digest and record
//! every writer stores, and the judgement of a recorded digest, with the committed versions a record of 0.61 may
//! need. The contract itself is [`canon_ingest::contract`]; this module reads the repository for it.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use canon_ingest::contract::{self, Standing, Version};
use canon_model::files::brief::{BriefRead, TouchEntry};
use canon_model::{paths, ChangeId};
use canon_store::git::GitCall;

use crate::cli_error::CliError;

/// The section titles `repo`'s `canon.yaml` requires of a brief now; none without the file.
pub fn required_now(repo: &Path) -> Result<Vec<String>, CliError> {
    let path = repo.join("canon.yaml");
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(crate::read_cause::config_error(format!(
                "cannot read `{}`: {e}",
                path.display()
            )))
        }
    };
    let doc: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| crate::read_cause::config_error(format!("canon.yaml does not parse: {e}")))?;
    Ok(contract::required_sections(&doc))
}

/// The digest of the brief `text` in `repo` and what a record keeps beside it: what every writer stores and what
/// `canon briefs get --body` prints.
pub fn bind(repo: &Path, text: &str) -> Result<(String, BriefRead), CliError> {
    let read = contract::read_of(text, &required_now(repo)?);
    Ok((contract::digest(&read.contract), read))
}

/// Why a record of 0.61 cannot say which sections changed, and what brings its text back.
pub fn unrecoverable(shallow: bool) -> &'static str {
    if shallow {
        "the reviewed text cannot be recovered: this is a shallow clone, so fetch the history (`git fetch --unshallow`)"
    } else {
        "the reviewed text cannot be recovered: no committed version holds it, so fetch the history that does, or record the approval or review anew"
    }
}

/// The committed versions of one change's brief, newest first.
#[derive(Debug)]
struct History {
    versions: Vec<Version>,
    shallow: bool,
}

/// One history per change, however many readers judge it: a command asks for the same brief once per scenario it
/// holds, and each read is three git processes.
static HISTORIES: Mutex<BTreeMap<(PathBuf, ChangeId), Arc<History>>> = Mutex::new(BTreeMap::new());

/// Drops the histories read so far. The dashboard outlives a `git fetch`, so it calls this before each page.
pub fn forget_histories() {
    HISTORIES
        .lock()
        .expect("brief history lock poisoned")
        .clear();
}

/// The judge of one change's recorded digests.
#[derive(Debug)]
pub struct Judge {
    repo: PathBuf,
    change: ChangeId,
    required: Vec<String>,
    history: OnceCell<Arc<History>>,
}

impl Judge {
    pub fn new(repo: &Path, change: &ChangeId) -> Result<Judge, CliError> {
        Ok(Self::with_required(repo, change, required_now(repo)?))
    }

    /// [`Self::new`] for a caller that already holds the sections `canon.yaml` requires, or whose record carries the
    /// ones it was judged by.
    pub(crate) fn with_required(repo: &Path, change: &ChangeId, required: Vec<String>) -> Judge {
        Judge {
            repo: repo.to_path_buf(),
            change: change.clone(),
            required,
            history: OnceCell::new(),
        }
    }

    /// Whether the record holding `recorded`, and `read` when it has one, still stands for the brief `text`. Git is
    /// asked only for a whole-file digest the brief no longer matches.
    pub fn standing(&self, recorded: &str, read: Option<&BriefRead>, text: &str) -> Standing {
        contract::standing(recorded, read, text, &self.required, || {
            self.history().versions.as_slice()
        })
    }

    /// The `touches` the record holding `recorded` read, whether or not it still stands: what a delegation and a
    /// workflow trigger hold a later brief to. The outer `None` is a record of 0.61 whose text is gone, so what it
    /// read is unknown; `Some(None)` is a text read that had no `touches` key.
    #[expect(
        clippy::option_option,
        reason = "an unknown list and a brief without the key are different answers"
    )]
    pub(crate) fn touches_read(
        &self,
        recorded: &str,
        read: Option<&BriefRead>,
        text: &str,
    ) -> Option<Option<Vec<TouchEntry>>> {
        if let Some(read) = read {
            return Some(read.touches.clone());
        }
        let matching = self.whole_file(recorded, text)?;
        Some(contract::touches_of(&canon_ingest::brief::parse(matching)))
    }

    /// The `workflow` frontmatter key the record holding `recorded` read, as [`Self::touches_read`] answers for
    /// `touches`: the outer `None` is a record of 0.61 whose text is gone, `Some(None)` a text read that named none.
    #[expect(
        clippy::option_option,
        reason = "an unknown tag and a brief without the key are different answers"
    )]
    pub(crate) fn workflow_read(
        &self,
        recorded: &str,
        read: Option<&BriefRead>,
        text: &str,
    ) -> Option<Option<String>> {
        if let Some(read) = read {
            return Some(read.workflow.clone());
        }
        let matching = self.whole_file(recorded, text)?;
        Some(contract::workflow_of(&canon_ingest::brief::parse(matching)))
    }

    /// The text a record of 0.61 read, which it binds whole: `text` or a committed version of it.
    fn whole_file<'a>(&'a self, recorded: &str, text: &'a str) -> Option<&'a str> {
        if contract::matches_whole_file(text, recorded) {
            return Some(text);
        }
        self.history()
            .versions
            .iter()
            .find(|version| contract::matches_whole_file(&version.text, recorded))
            .map(|version| version.text.as_str())
    }

    /// Whether the repository's history is cut short, which is why a version may be missing.
    pub fn shallow(&self) -> bool {
        self.history().shallow
    }

    fn history(&self) -> &History {
        self.history
            .get_or_init(|| history_of(&self.repo, &self.change))
    }
}

fn history_of(repo: &Path, change: &ChangeId) -> Arc<History> {
    let key = (repo.to_path_buf(), change.clone());
    if let Some(known) = HISTORIES
        .lock()
        .expect("brief history lock poisoned")
        .get(&key)
    {
        return Arc::clone(known);
    }
    let read = Arc::new(History {
        // A git that answers nothing leaves a record unrecoverable, which the refusal says.
        versions: versions_of(repo, change).unwrap_or_default(),
        shallow: GitCall::new(repo)
            .args(["rev-parse", "--is-shallow-repository"])
            .run()
            .is_ok_and(|out| out.stdout_trimmed() == "true"),
    });
    HISTORIES
        .lock()
        .expect("brief history lock poisoned")
        .insert(key, Arc::clone(&read));
    read
}

/// Every committed text of `change`'s brief on any ref, live or archived, each with the sections the `canon.yaml` of
/// its commit requires. `None` when git cannot say.
fn versions_of(repo: &Path, change: &ChangeId) -> Option<Vec<Version>> {
    let live = format!("{}/{change}/brief.md", paths::CHANGES_DIR);
    let archived = format!("{}/archive/{change}/brief.md", paths::CHANGES_DIR);
    let log = GitCall::new(repo)
        .args([
            "log",
            "--all",
            "--full-history",
            "--no-show-signature",
            "--format=%H",
            "--",
            &live,
            &archived,
        ])
        .run()
        .ok()?;
    let commits = String::from_utf8_lossy(&log.stdout);
    let mut wanted = String::new();
    let mut count = 0usize;
    for commit in commits.lines() {
        // `./` reads the path from `repo`, which need not be the top of the work tree.
        for path in ["canon.yaml", &live, &archived] {
            wanted.push_str(commit);
            wanted.push_str(":./");
            wanted.push_str(path);
            wanted.push('\n');
        }
        count += 1;
    }
    if count == 0 {
        return Some(Vec::new());
    }
    let batch = GitCall::new(repo)
        .args(["cat-file", "--batch"])
        .stdin(wanted.as_bytes())
        .tree_listing()
        .run()
        .ok()?;
    let mut rest = batch.stdout.as_slice();
    let mut seen: BTreeSet<&[u8]> = BTreeSet::new();
    let mut versions = Vec::new();
    for _ in 0..count {
        let config = next_object(&mut rest)?;
        let briefs = [next_object(&mut rest)?, next_object(&mut rest)?];
        let mut required = None;
        for bytes in briefs.into_iter().flatten() {
            if !seen.insert(bytes) {
                continue;
            }
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            let required = required.get_or_insert_with(|| {
                config
                    .and_then(|bytes| serde_yaml::from_slice::<serde_yaml::Value>(bytes).ok())
                    .map_or_default(|doc| contract::required_sections(&doc))
            });
            versions.push(Version {
                text: text.to_string(),
                required: required.clone(),
            });
        }
    }
    Some(versions)
}

/// The next answer of a `cat-file --batch`: the object's bytes, or `None` inside for a name git does not have. The
/// outer `None` is output that is not a batch's.
#[expect(
    clippy::option_option,
    reason = "a missing object and unreadable output are different answers"
)]
fn next_object<'a>(rest: &mut &'a [u8]) -> Option<Option<&'a [u8]>> {
    let end = rest.iter().position(|byte| *byte == b'\n')?;
    let header = std::str::from_utf8(&rest[..end]).ok()?;
    *rest = &rest[end + 1..];
    if header.ends_with(" missing") || header.ends_with(" ambiguous") {
        return Some(None);
    }
    let size: usize = header.rsplit(' ').next()?.parse().ok()?;
    let bytes = rest.get(..size)?;
    *rest = rest.get(size + 1..)?;
    Some(Some(bytes))
}
