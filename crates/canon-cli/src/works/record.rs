//! Writing the events of a work.

use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::{layout, paths};
use canon_store::git::{GitCall, GitError};

/// Why the events of a work cannot be written: nobody else would ever see them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{why}")]
pub struct Ignored {
    why: String,
    /// What to do about it.
    pub hint: String,
}

/// Refuses a write to the work `work` when git would ignore its events. A server commits what is in its folder whatever a rule
/// says, and outside git nothing is ignored.
///
/// # Errors
/// Git ignores them, or cannot say.
pub fn refuse_ignored(repo: &Path, work: &str) -> Result<(), Ignored> {
    if crate::served::served() {
        return Ok(());
    }
    let event = format!(
        "{}/kind={}/{}/event.json",
        paths::LEDGER_DIR,
        RecordKind::WorkEvent.as_str(),
        layout::work_folder(work)
    );
    let answer = match GitCall::new(repo)
        .args(["check-ignore", "-v", "-z", "--stdin"])
        .stdin(event.as_bytes())
        .run()
    {
        Ok(answer) => answer,
        // no rule meets it
        Err(GitError::Exit { code: Some(1), .. }) => return Ok(()),
        Err(GitError::Exit { stderr, .. })
            if String::from_utf8_lossy(&stderr).contains("not a git repository") =>
        {
            return Ok(())
        }
        Err(error) => {
            return Err(Ignored {
                why: format!("git cannot say whether it ignores the events of the works: {error}"),
                hint: "make `git status` work in this folder, then run this again".to_string(),
            })
        }
    };
    // <file>, <line>, <pattern>, <path>; the pattern is the rule that decides, which may be one that brings the path back
    let said = String::from_utf8_lossy(&answer.stdout);
    let mut said = said.split('\0');
    let (file, line, pattern) = (said.next(), said.next(), said.next());
    let (Some(file), Some(line), Some(pattern)) = (file, line, pattern) else {
        return Ok(());
    };
    if pattern.starts_with('!') {
        return Ok(());
    }
    let hint = if pattern == paths::LEDGER_IGNORED {
        format!(
            "add the line `{}` to `.gitignore` below that one, or let `canon migrate` do it, then run this again",
            paths::WORK_EVENTS_KEPT
        )
    } else {
        format!("take the rule `{pattern}` out of `{file}`, or let it leave `{}/` alone, then run this again", paths::LEDGER_DIR)
    };
    Err(Ignored {
        why: format!("git ignores the events of the works by the rule `{pattern}` (`{file}` line {line}), so nobody else would see this one"),
        hint,
    })
}
