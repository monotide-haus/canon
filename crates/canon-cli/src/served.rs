//! What a message says differently when a canon server runs the call. Its caller has no folder: a text that tells them to
//! write a file there names the calls that do it instead, and no next step proposes a command that needs a folder. In a
//! folder every function here gives back what the message said before.

use std::borrow::Cow;
use std::path::Path;

use canon_gate::staleness::Unresolvable;
use canon_model::paths;
use canon_model::server::serves;

/// Whether a canon server runs this call: it says so on every call, a person's and its own included. The token's name
/// (`CANON_TOKEN_NAME`) does not: it says who writes, and only an agent has one.
pub(crate) fn served() -> bool {
    std::env::var_os("CANON_SERVED").is_some()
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

/// Whether the caller can run `command` where they are: a server's caller is offered no command line it does not serve.
pub(crate) fn runs(command: &str) -> bool {
    if !served() {
        return true;
    }
    let mut words = command
        .strip_prefix("canon ")
        .unwrap_or(command)
        .split_whitespace();
    let first = words.next().unwrap_or_default();
    serves(first)
        && words
            .next()
            .is_none_or(|second| serves(&format!("{first}.{second}")))
}

/// What `canon status` and the gate say of evidence whose base commit could not be read: a server's caller has no clone
/// to deepen.
pub(crate) fn unresolvable(cells: &Unresolvable) -> String {
    if !served() || !cells.shallow {
        return cells.message();
    }
    let whole = Unresolvable {
        shallow: false,
        ..cells.clone()
    };
    format!(
        "{} Whoever runs the server restores the history.",
        whole.message()
    )
}

/// A sentence of canon's gate, fixes and crates in a server's words. They are written for a folder: where one sends its
/// reader to git, a checkout, `canon migrate` or a record file, a server's caller is told what to do, or who can.
pub(crate) fn gate_said(line: String) -> String {
    if !served() {
        return line;
    }
    // No replacement holds what it replaces, so a sentence reads the same said twice.
    [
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
    ]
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

/// What a risk advisory says of `subject`: a server's caller has no `brief.md` and repairs no operation.
pub(crate) fn risk_detail(rule: &str, subject: &str, detail: String) -> String {
    if !served() {
        return detail;
    }
    match rule {
        "approval-line-missing" => format!("approved change `{subject}` has no matching `Approved:` display line in its brief (`canon briefs get {subject} --body` reads it)"),
        _ if detail.contains(".canon/") => format!("operation `{subject}` has no promoted preservation_event; whoever runs the server repairs it"),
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

/// `text`, which says where a human approves a brief: on a server that is its web page, not a dashboard of one's own.
pub(crate) fn approval_page(text: String) -> String {
    if served() {
        text.replace("on `canon dashboard`", "on the server's web page")
    } else {
        text
    }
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
