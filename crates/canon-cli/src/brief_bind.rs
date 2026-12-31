//! A brief bound to the repository it sits in (0.62): the sections `canon.yaml` requires now, the digest and record
//! every writer stores, and the judgement of a recorded digest, with the committed versions a record of 0.61 may
//! need ([`crate::brief_history`]). The contract itself is [`canon_ingest::contract`]; this module reads the repository
//! for it.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use canon_ingest::contract::{self, Standing};
use canon_model::ChangeId;
use canon_model::files::brief::{BriefRead, TouchEntry};

use crate::brief_history;
use crate::cli_error::CliError;
use crate::one_answer;

/// The section titles `repo`'s `canon.yaml` requires of a brief now; none without the file.
pub fn required_now(repo: &Path) -> Result<Vec<String>, CliError> {
    if let Some(doc) = one_answer::config(repo) {
        return Ok(contract::required_sections(&doc));
    }
    let path = repo.join("canon.yaml");
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(crate::read_cause::config_error(format!(
                "cannot read `{}`: {e}",
                path.display()
            )));
        }
    };
    let doc = one_answer::parse_config(&text)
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

/// The judge of one change's recorded digests.
#[derive(Debug)]
pub struct Judge {
    repo: PathBuf,
    change: ChangeId,
    required: Vec<String>,
}

impl Judge {
    /// The repository whose brief is judged.
    pub(crate) fn repo(&self) -> &Path {
        &self.repo
    }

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
        }
    }

    /// Whether the record holding `recorded`, and `read` when it has one, still stands for the brief `text`. Git is
    /// asked only for a whole-file digest the brief no longer matches.
    pub fn standing(&self, recorded: &str, read: Option<&BriefRead>, text: &str) -> Standing {
        contract::standing(recorded, read, text, &self.required, || {
            brief_history::version(&self.repo, &self.change, recorded)
        })
    }

    /// The sections required of the brief when the record holding `recorded` read it, which say what of `text` it read;
    /// `None` when it no longer stands for `text`.
    pub(crate) fn reviewed_sections(
        &self,
        recorded: &str,
        read: Option<&BriefRead>,
        text: &str,
    ) -> Option<Vec<String>> {
        if !matches!(self.standing(recorded, read, text), Standing::Stands { .. }) {
            return None;
        }
        if let Some(read) = read {
            return Some(read.required.clone());
        }
        // a file that is unchanged as a whole was read whole, whatever was required then
        if contract::matches_whole_file(text, recorded) {
            return Some(self.required.clone());
        }
        Some(
            brief_history::version(&self.repo, &self.change, recorded)
                .map_or_else(|| self.required.clone(), |version| version.required.clone()),
        )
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
        Some(contract::touches_of(&canon_ingest::brief::parse(&matching)))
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
        Some(contract::workflow_of(&canon_ingest::brief::parse(
            &matching,
        )))
    }

    /// The text a record of 0.61 read, which it binds whole: `text` or a committed version of it.
    fn whole_file<'a>(&self, recorded: &str, text: &'a str) -> Option<Cow<'a, str>> {
        if contract::matches_whole_file(text, recorded) {
            return Some(Cow::Borrowed(text));
        }
        brief_history::version(&self.repo, &self.change, recorded)
            .map(|version| Cow::Owned(version.text.clone()))
    }

    /// Whether the repository's history is cut short, which is why a version may be missing.
    pub fn shallow(&self) -> bool {
        brief_history::shallow(&self.repo)
    }

    /// Whether a text said to be [`Standing::Unrecoverable`] may be there all the same: git could not read the history.
    pub(crate) fn unread(&self) -> bool {
        brief_history::unread(&self.repo, &self.change)
    }
}
