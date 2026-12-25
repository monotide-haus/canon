//! What a message says differently when a canon server runs the call. Its caller has no folder: a text that tells them to
//! write a file there names the calls that do it instead, and no next step proposes a command that needs a folder. In a
//! folder every function here gives back what the message said before.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use canon_gate::staleness::Unresolvable;
use canon_model::paths;
use canon_model::server::serves;

use crate::remote::client::answers_anywhere;

/// Whether a canon server runs this call: it says so on every call, a person's and its own included. The token's name
/// (`CANON_TOKEN_NAME`) does not: it says who writes, and only an agent has one.
pub(crate) fn served() -> bool {
    std::env::var_os("CANON_SERVED").is_some()
}

/// Whether this call is a signed-on person's click on the server's web page: a server runs it and no token signed in.
pub(crate) fn by_click() -> bool {
    served() && std::env::var_os("CANON_TOKEN_NAME").is_none()
}

/// Whether this run may open `file`, a canonical path in `repo`, for what it binds. In a folder, any file of it; on a
/// server, one the call brought (`CANON_REQUEST_FILES`). A file of the code is read from its commit, not opened here.
pub(crate) fn may_open(repo: &Path, file: &Path) -> bool {
    if !served() {
        return true;
    }
    files_of_the_call().values().any(|lies| {
        repo.join(lies)
            .canonicalize()
            .is_ok_and(|lies| lies == file)
    })
}

/// The files the call brought, by the name the caller gave each, and where they lie: in the folder under that name, or
/// elsewhere for a call that has no turn of its own in the folder ([`canon_model::server::keeps_no_record`]).
fn files_of_the_call() -> BTreeMap<String, PathBuf> {
    let sent = std::env::var("CANON_REQUEST_FILES").unwrap_or_default();
    serde_json::from_str(&sent).unwrap_or_default()
}

/// Where the file lies that the caller names `path`. In a folder that is `path`.
///
/// # Errors
/// On a server, for a file the call did not bring.
pub(crate) fn brought(repo: &Path, path: &Path) -> std::io::Result<PathBuf> {
    let elsewhere = files_of_the_call()
        .into_iter()
        .find(|(sent, lies)| lies.is_absolute() && repo.join(sent) == repo.join(path));
    match elsewhere {
        Some((_, lies)) if served() => Ok(lies),
        _ => sent(repo, path).map(|()| path.to_path_buf()),
    }
}

/// That this run may open `path`, a file its caller names for the call alone: the bytes are read, and no path is kept.
///
/// # Errors
/// On a server, for a file the call did not bring ([`may_open`]).
pub(crate) fn sent(repo: &Path, path: &Path) -> std::io::Result<()> {
    if served() && !may_open(&repo.canonicalize()?, &path.canonicalize()?) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "not a file of this call",
        ));
    }
    Ok(())
}

/// Whether this run may read `file`, a canonical path in `repo` that a record or a workflow names: on a server, no file of git's
/// own folder.
pub(crate) fn may_read(repo: &Path, file: &Path) -> bool {
    !served() || !file.strip_prefix(repo).is_ok_and(paths::names_git_folder)
}

/// Whether this run may take `file`, a canonical path in `repo`, as the receipt of a workflow step: what it may open, and what an
/// earlier call left for later ones, beside a change (`canon files put`) or in the artifact store.
pub(crate) fn may_cite(repo: &Path, file: &Path) -> bool {
    may_open(repo, file)
        || [paths::CHANGES_DIR, paths::ARTIFACTS_SHA256_DIR]
            .iter()
            .any(|kept| file.starts_with(repo.join(kept)))
}

/// Whether `value`, a path relative to the folder `repo`, is refused as a place of a served run: outside the folder or in
/// git's own, links followed as far as it exists. A link that leads to nothing is refused too.
pub(crate) fn leads_out(repo: &Path, value: impl AsRef<Path>) -> bool {
    let Ok(repo) = repo.canonicalize() else {
        return true;
    };
    let mut at = repo.clone();
    for part in value.as_ref().components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                at.pop();
            }
            Component::RootDir | Component::Prefix(_) => at = PathBuf::from(part.as_os_str()),
            Component::Normal(name) => {
                at.push(name);
                if at.symlink_metadata().is_ok_and(|meta| meta.is_symlink()) {
                    // a link that leads nowhere is refused
                    let Ok(followed) = at.canonicalize() else {
                        return true;
                    };
                    at = followed;
                }
            }
        }
    }
    at.strip_prefix(&repo).map_or(true, paths::names_git_folder)
}

/// The settings of `canon.yaml`, the file's `text`, that name a place outside the repository's folder `repo` or in git's
/// own, each said with its value. A file that does not parse is said too: its settings cannot be judged.
pub(crate) fn settings_leading_out(repo: &Path, text: &str) -> Vec<String> {
    let settings: serde_yaml::Value = match serde_yaml::from_str(text) {
        Ok(settings) => settings,
        Err(problem) => return vec![format!("canon.yaml is not YAML: {problem}")],
    };
    paths::named_places(&settings)
        .into_iter()
        .filter(|(_, value)| leads_out(repo, value))
        .map(|(setting, value)| {
            format!("canon.yaml `{setting}: {value}` is not a place inside the repository")
        })
        .collect()
}

/// Whether the server filled in the commit of this call: it names none (`rev` is as canon defaults it), and a server
/// takes from its caller a full commit id alone.
pub(crate) fn filled_commit(rev: &str) -> bool {
    served() && rev == crate::git_rev::DEFAULT_REV
}

/// `local` in a folder, `remote` on a server.
pub(crate) fn or<'a>(local: &'a str, remote: &'a str) -> &'a str {
    if served() {
        remote
    } else {
        local
    }
}

/// Whether the caller can run `command` where they are: a server's caller is offered what the server serves and what the
/// client answers on their own machine, and no other command line.
pub(crate) fn runs(command: &str) -> bool {
    if !served() {
        return true;
    }
    let mut words = command
        .strip_prefix("canon ")
        .unwrap_or(command)
        .split_whitespace();
    let first = words.next().unwrap_or_default();
    let second = words.next().map(|second| format!("{first}.{second}"));
    answers_anywhere(first)
        || second.as_deref().is_some_and(answers_anywhere)
        || (serves(first) && second.as_deref().is_none_or(serves))
}

/// What `canon status` and the gate say of evidence whose base commit could not be read: a server's caller has no clone
/// to deepen.
pub(crate) fn unresolvable(cells: &Unresolvable) -> String {
    // `--json` names every cell, a text the first of them
    let every = atip::json_mode();
    if !served() || !cells.shallow {
        return cells.message(every);
    }
    let whole = Unresolvable {
        shallow: false,
        ..cells.clone()
    };
    format!(
        "{} Whoever runs the server restores the history.",
        whole.message(every)
    )
}

/// What `canon-gate` and `canon-fmt` write for a folder, and what a server says of it: those crates cannot know which of
/// the two runs them. No replacement holds what it replaces, so a sentence reads the same said twice. A test holds each
/// sentence to its crate.
const GATE_SAID: &[(&str, &str)] = &[
    (
        "`canon migrate` rewrites it only if it can show the review is still current; otherwise review",
        "review",
    ),
    (
        ": `canon migrate` rewrites it only if it can show the review is still current",
        "",
    ),
    (" commits behind HEAD", " commits behind the commit judged"),
    ("the .feature file's", "the feature text's"),
    (
        "is verified against the working tree only",
        "is not in the artifact store",
    ),
    (
        "git did not give the code tree now",
        "the server could not read the code of the commit",
    ),
    (
        "run canon inside the git work tree and check `git status` works there",
        "whoever runs the server checks its repository",
    ),
    (
        "says its work tree differed from HEAD",
        "says its files differed from its commit",
    ),
    ("from a clean checkout", "from a CI job with nothing uncommitted"),
    (
        "git gave no answer about commit",
        "the server could not read commit",
    ),
    (
        "resolve the fork in `.canon/ledger/kind=scenario_state/`",
        "whoever runs the server resolves the fork",
    ),
    (
        "remove the cyclic record in `.canon/ledger/kind=scenario_state/`",
        "whoever runs the server removes the cyclic record",
    ),
    ("so fix or restore it", "so whoever runs the server restores it"),
    (
        "fix or remove the record",
        "whoever runs the server repairs the record",
    ),
    (
        "and remove its colliding record file",
        "and have whoever runs the server remove its colliding record",
    ),
    (
        "fix it or remove it —",
        "fix it or remove it in the policy (`canon texts put .canon~policy.yaml`) —",
    ),
    (
        "fix the tag (",
        "fix the tag in its feature text (`canon texts put`) (",
    ),
    (
        "copy the one from git history, or from a sibling scenario in the same file",
        "copy the one of a sibling scenario in the same text",
    ),
    (
        "and `canon migrate` moves `features/kind=feature/` there",
        "and whoever runs the server moves `features/kind=feature/` there",
    ),
];

/// A sentence of canon's gate and formatter in a server's words: where one sends its reader to git, a checkout,
/// `canon migrate` or a record file, a server's caller is told what to do, or who can.
pub(crate) fn gate_said(line: String) -> String {
    if !served() {
        return line;
    }
    GATE_SAID
        .iter()
        .fold(line, |line, (here, there)| line.replace(here, there))
}

/// The violations of a gate in a server's words ([`gate_said`]).
pub(crate) fn violations(found: &mut [canon_gate::Violation]) {
    if served() {
        for violation in found {
            violation.detail = gate_said(std::mem::take(&mut violation.detail));
        }
    }
}

/// [`canon_fmt::check`] of the corpus under `root`, what it finds in a server's words ([`gate_said`]).
pub(crate) fn fmt_check(root: &Path) -> canon_fmt::FmtReport {
    let mut report = canon_fmt::check(root);
    if served() {
        for violation in &mut report.violations {
            violation.detail = gate_said(std::mem::take(&mut violation.detail));
        }
    }
    report
}

/// The rule of `canon-gate`'s risk advisory that names `brief.md`, and the folder its other one names; held by a test.
const APPROVAL_LINE_RULE: &str = "approval-line-missing";
const OPS_WITNESS: &str = ".canon/migrate/ops/";

/// What a risk advisory says of `subject`: a server's caller has no `brief.md` and repairs no operation.
pub(crate) fn risk_detail(rule: &str, subject: &str, detail: String) -> String {
    if !served() {
        return detail;
    }
    match rule {
        APPROVAL_LINE_RULE => format!("approved change `{subject}` has no matching `Approved:` display line in its brief (`canon briefs get {subject} --body` reads it)"),
        _ if detail.contains(OPS_WITNESS) => format!("operation `{subject}` has no promoted preservation_event; whoever runs the server repairs it"),
        _ => detail,
    }
}

/// How a message names what it tells someone to change at `path`: `local`, as it reads in a folder; on a server, the
/// calls that change it.
pub(crate) fn place<'a>(local: &'a str, path: &str) -> Cow<'a, str> {
    if served() {
        Cow::Owned(how_to_edit(path))
    } else {
        Cow::Borrowed(local)
    }
}

/// How a result line names what was written: `local`, its path in a folder; on a server, what `remote` calls it.
pub(crate) fn named(local: &str, remote: impl FnOnce() -> String) -> Cow<'_, str> {
    if served() {
        Cow::Owned(remote())
    } else {
        Cow::Borrowed(local)
    }
}

/// How a result line names the text at `path` under `repo`: the path in a folder, its id on a server.
pub(crate) fn text_at<'a>(repo: &Path, path: &'a Path) -> Cow<'a, str> {
    if !served() {
        return path.to_string_lossy();
    }
    path.strip_prefix(repo)
        .unwrap_or(path)
        .to_str()
        .and_then(|rel| crate::texts::id_of(rel).ok())
        .map_or(Cow::Borrowed("the text"), |id| {
            Cow::Owned(format!("the text `{id}`"))
        })
}

/// What a result line says of the record written at `path`: the path in a folder; on a server, only that it is recorded.
pub(crate) fn wrote(path: &str) -> String {
    if served() {
        "recorded".to_string()
    } else {
        format!("wrote {path}")
    }
}

/// Where a human approves a brief without an agent: on a server that is its web page, not a dashboard of one's own.
pub(crate) fn approval_place() -> &'static str {
    or("on `canon dashboard`", "on the server's web page")
}

/// A hint that asks for a hand on the server's files: a caller has none of them, so it is for whoever runs the server.
pub(crate) fn operators(hint: &str) -> Cow<'_, str> {
    named(hint, || format!("tell whoever runs the server: {hint}"))
}

/// ` in <what to change>`, for a sentence that names no file in a folder; empty there.
pub(crate) fn within(path: &str) -> Cow<'static, str> {
    if served() {
        Cow::Owned(format!(" in {}", how_to_edit(path)))
    } else {
        Cow::Borrowed("")
    }
}

/// [`within`] the brief of `change`.
pub(crate) fn in_brief(change: &str) -> Cow<'static, str> {
    if served() {
        within(&format!("{}/{change}/brief.md", paths::CHANGES_DIR))
    } else {
        Cow::Borrowed("")
    }
}

/// How a caller of a server changes `path`: a text is read and saved whole, a file beside a brief is put, and anything
/// else under `.canon/` is the server's own. A directory stands for one of the texts in it.
fn how_to_edit(path: &str) -> String {
    let beside = path
        .strip_prefix(paths::CHANGES_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.split_once('/'))
        .filter(|(_, name)| *name != "brief.md");
    let kept = beside.is_some_and(|(_, name)| crate::files::OWN.contains(&name))
        || [".canon/ledger", ".canon/index", ".canon/artifacts"]
            .iter()
            .any(|dir| path.starts_with(dir));
    if kept {
        return "a record the server keeps (whoever runs the server repairs it)".to_string();
    }
    if let Some((change, name)) = beside {
        let id = crate::texts::id_of(name).unwrap_or_else(|_| "<name>".to_string());
        return format!("the file `{name}` of change `{change}` (`canon files put {id} --parent {change} --file <your file>`)");
    }
    let id = Path::new(path)
        .extension()
        .and_then(|_| crate::texts::id_of(path).ok());
    match id {
        Some(id) => format!("the text `{id}` (read it with `canon texts get {id}`, save it with `canon texts put {id} --content <text> --expected <sha256>`)"),
        None => "the text (`canon texts list` names its id; read it with `canon texts get <id>`, save it with `canon texts put <id> --content <text> --expected <sha256>`)".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{APPROVAL_LINE_RULE, GATE_SAID, OPS_WITNESS};
    use std::path::Path;

    /// The source under `dir` without its comments and unit tests, a string literal continued over lines joined.
    fn written(dir: &Path, into: &mut String) {
        for entry in std::fs::read_dir(dir).expect("a source folder") {
            let path = entry.expect("a source entry").path();
            if path.is_dir() {
                written(&path, into);
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("a source file");
            let code = source.split("\n#[cfg(test)]").next().unwrap_or_default();
            let mut continued = false;
            for line in code.lines() {
                let line = if continued { line.trim_start() } else { line };
                if line.trim_start().starts_with("//") {
                    continue;
                }
                continued = line.ends_with('\\');
                into.push_str(line.strip_suffix('\\').unwrap_or(line));
                if !continued {
                    into.push('\n');
                }
            }
        }
    }

    /// A server's wording of what another crate writes is found by the sentence itself: a change at the source that this
    /// module does not follow turns this red.
    #[test]
    fn every_replaced_sentence_is_still_written_by_its_crate() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut sources = String::new();
        for name in ["canon-gate", "canon-fmt"] {
            written(&crates.join(name).join("src"), &mut sources);
        }
        let held = GATE_SAID
            .iter()
            .map(|(here, _)| *here)
            .chain([APPROVAL_LINE_RULE, OPS_WITNESS]);
        for here in held {
            assert!(sources.contains(here), "no crate writes {here:?} any more");
        }
    }
}
