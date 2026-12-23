//! The local copy of the records: `.canon/` with its own `.canon/.git`, a full clone of the records repository (no
//! `--depth`: land, sync, the start point and the gate read merge bases and first-parent history).
//!
//! A remote-mode command makes the copy when `.canon/.git` is missing (a fresh clone of the product, CI, another work
//! tree), puts it on the records branch of the product branch, and gives back a tracked file the work tree lost: a
//! pull of the move to remote mode deletes the files the product stopped tracking, and those are no drafts. A file the
//! user changed in the copy (a draft) stays as it is; an update that would change one stops with
//! `REMOTE_DRAFT_CONFLICT` before it changes anything.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use canon_store::git::{GitCall, GitError};

use super::credentials::Entry;
use crate::cli_error::{refused, CliError};

/// How long a read waits for the fetch before it answers from the copy as it is.
pub const READ_FETCH: Duration = Duration::from_secs(2);

/// The file under `.canon/.git` that holds when the copy was last fetched, RFC 3339.
const FETCHED_AT: &str = "canon-fetched-at";

/// Why a fetch did not bring the server's branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetch {
    /// No answer, or no answer in time.
    Unavailable(String),
    /// 401 or 403.
    Denied(String),
}

impl Fetch {
    /// The refusal of a command that needs the server's branches. `url` is never repeated, git's own words included: a URL can
    /// carry a credential.
    pub fn error(&self, url: &str) -> CliError {
        match self {
            Fetch::Unavailable(why) => {
                crate::json_out::prepend_next(crate::status::NextStep {
                    command: "canon remote check".to_string(),
                    why: "see whether the canon server and its git host answer again".to_string(),
                    actor: crate::status::StepActor::Agent,
                    role: None,
                });
                refused(
                    "REMOTE_UNAVAILABLE",
                    format!(
                        "the records repository did not answer the fetch: {}",
                        why.replace(url, "<records repository>")
                    ),
                )
                .hint(atip::Hint::text(
                    "nothing was decided or written; run the command again once the server answers",
                ))
            }
            Fetch::Denied(why) => refused(
                "REMOTE_DENIED",
                format!(
                    "the records repository refused the fetch: {}",
                    why.replace(url, "<records repository>")
                ),
            ),
        }
    }
}

/// Whether git's `stderr` says the server refused the login: the HTTP status 401 or 403 as git and curl word it, or git's
/// own words. The bare numbers say nothing: a port, a path or a commit id can hold them.
pub fn refused_login(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    [
        "returned error: 401",
        "returned error: 403",
        "rpc failed; http 401",
        "rpc failed; http 403",
        "authentication failed",
        "could not read username",
        "could not read password",
        "permission denied",
        "access denied",
    ]
    .iter()
    .any(|said| lower.contains(said))
}

/// One path of `git status` in the copy, relative to `.canon/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub path: String,
    /// The two status letters (`??`, ` M`, ` D`, …).
    pub status: String,
}

/// The local copy of the product repository at `root`.
#[derive(Debug, Clone)]
pub struct Copy {
    pub root: PathBuf,
    pub dir: PathBuf,
    config: Vec<(String, String)>,
}

/// The names of the NUL-separated output `bytes`.
pub fn names(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
}

impl Copy {
    /// Whether the product repository at `root` has a copy.
    pub fn exists(root: &Path) -> bool {
        root.join(".canon/.git").is_dir()
    }

    /// The copy of `root`, sending `credential` to the records repository its `origin` names.
    pub fn new(root: &Path, credential: Option<&Entry>) -> Copy {
        let origin = GitCall::new(&super::copy_dir(root))
            .args(["config", "--get", "remote.origin.url"])
            .run()
            .ok()
            .map(|output| output.stdout_trimmed())
            .filter(|url| !url.is_empty() && Copy::exists(root));
        Copy::with_origin(root, credential, origin.as_deref())
    }

    /// The copy of `root`, sending `credential` to `origin` only (none: nothing is sent).
    fn with_origin(root: &Path, credential: Option<&Entry>, origin: Option<&str>) -> Copy {
        let mut config = match (credential, origin) {
            (Some(credential), Some(origin)) => credential.git_config(origin),
            _ => Vec::new(),
        };
        let identity = |key: &str, fallback: &str| {
            GitCall::new(root)
                .args(["config", "--get", key])
                .run()
                .ok()
                .map(|output| output.stdout_trimmed())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| fallback.to_string())
        };
        config.push(("user.name".into(), identity("user.name", "canon")));
        config.push((
            "user.email".into(),
            identity("user.email", "canon@localhost"),
        ));
        // absolute: a scratch index and a fetch from the copy name it from other directories than the work folder
        let dir = super::copy_dir(root);
        let dir = std::path::absolute(&dir).unwrap_or(dir);
        Copy {
            root: root.to_path_buf(),
            dir,
            config,
        }
    }

    /// A git call in the copy, with the credential and the identity in its environment.
    pub fn git(&self) -> GitCall<'_> {
        GitCall::new(&self.dir).env_config(&self.config)
    }

    /// The first line git answered, trimmed.
    pub fn text(&self, args: &[&str]) -> Result<String, GitError> {
        self.git()
            .args(args)
            .run()
            .map(|output| output.stdout_trimmed())
    }

    /// The commit `rev` names in the copy.
    pub fn rev(&self, rev: &str) -> Option<String> {
        self.text(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ])
        .ok()
        .filter(|sha| !sha.is_empty())
    }

    /// The tree of the commit `rev`.
    pub fn tree(&self, rev: &str) -> Option<String> {
        self.text(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{tree}}"),
        ])
        .ok()
        .filter(|sha| !sha.is_empty())
    }

    /// The copy's `origin` URL.
    pub fn origin(&self) -> Option<String> {
        self.text(&["remote", "get-url", "origin"])
            .ok()
            .filter(|url| !url.is_empty())
    }

    /// The records repository's default branch, as the copy was made with it.
    pub fn default_branch(&self) -> Option<String> {
        self.text(&[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ])
        .ok()
        .and_then(|name| name.strip_prefix("origin/").map(str::to_string))
    }

    /// The tip of `branch` on the server, as the last fetch saw it.
    pub fn remote_tip(&self, branch: &str) -> Option<String> {
        self.rev(&format!("refs/remotes/origin/{branch}"))
    }

    /// The branch the copy has checked out.
    pub fn branch(&self) -> Option<String> {
        self.text(&["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
            .filter(|name| !name.is_empty())
    }

    /// The commit the copy has checked out.
    pub fn head(&self) -> Option<String> {
        self.rev("HEAD")
    }

    /// The branches on the server, as the last fetch saw them: (name, tip).
    pub fn remote_branches(&self) -> Vec<(String, String)> {
        self.text(&[
            "for-each-ref",
            "--format=%(refname:strip=3) %(objectname)",
            "refs/remotes/origin",
        ])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            line.split_once(' ')
                .map(|(name, sha)| (name.to_string(), sha.to_string()))
        })
        .filter(|(name, _)| name != "HEAD")
        .collect()
    }

    /// When the copy was last fetched, RFC 3339.
    pub fn fetched_at(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join(".git").join(FETCHED_AT))
            .ok()
            .map(|text| text.trim().to_string())
    }

    /// Fetch every branch of the server within `limit`, and note the time; `origin/HEAD` stays as [`Copy::make`] set it.
    ///
    /// # Errors
    /// [`Fetch`] when the server did not answer or refused.
    pub fn fetch(&self, limit: Option<Duration>) -> Result<(), Fetch> {
        self.fetch_unnoted(limit)?;
        let _ = std::fs::write(
            self.dir.join(".git").join(FETCHED_AT),
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        );
        Ok(())
    }

    /// Fetch every branch of the server within `limit`, writing nothing but the branches that moved: what a preview
    /// fetches before it plans (ATIP-0041: a preview changes nothing).
    ///
    /// # Errors
    /// [`Fetch`] when the server did not answer or refused.
    pub fn fetch_unnoted(&self, limit: Option<Duration>) -> Result<(), Fetch> {
        let call = self.git().args([
            "fetch",
            "--prune",
            "--quiet",
            "--no-write-fetch-head",
            "origin",
        ]);
        let call = match limit {
            Some(limit) => call.within(limit),
            None => call,
        };
        match call.run() {
            Ok(_) => Ok(()),
            Err(error) if error.is_exit() && refused_login(&error.stderr_text()) => {
                Err(Fetch::Denied(error.stderr_text()))
            }
            Err(error) => Err(Fetch::Unavailable(error.to_string())),
        }
    }

    /// Make the copy of `root` from `url`: a full clone into `.canon/`, whose files stay where they are. A file already
    /// under `.canon/` at a path the records branch holds with other bytes is `REMOTE_WORKTREE_CONFLICT`, and nothing is
    /// left behind.
    ///
    /// # Errors
    /// `REMOTE_UNAVAILABLE`, `REMOTE_DENIED`, `REMOTE_WORKTREE_CONFLICT`, `WRITE_FAILED`.
    pub fn make(root: &Path, url: &str, credential: Option<&Entry>) -> Result<Copy, CliError> {
        let copy = Copy::with_origin(root, credential, Some(url));
        std::fs::create_dir_all(&copy.dir).map_err(|e| {
            crate::cli_error::failed(
                "WRITE_FAILED",
                format!("cannot make {}: {e}", copy.dir.display()),
            )
        })?;
        let undo = |copy: &Copy| {
            let _ = std::fs::remove_dir_all(copy.dir.join(".git"));
        };
        let made = (|| {
            copy.text(&["init", "--quiet"]).map_err(|e| {
                crate::cli_error::failed("WRITE_FAILED", format!("cannot make the copy: {e}"))
            })?;
            copy.text(&["remote", "add", "origin", url]).map_err(|e| {
                crate::cli_error::failed("WRITE_FAILED", format!("cannot make the copy: {e}"))
            })?;
            copy.fetch(None).map_err(|failure| failure.error(url))?;
            // the records default branch is named once, by the move, and never changes: asked once, not on every fetch,
            // so that a write is one fetch and one push
            copy.text(&["remote", "set-head", "origin", "--auto"])
                .map_err(|e| {
                    crate::cli_error::failed(
                        "WRITE_FAILED",
                        format!("cannot read the records repository's default branch: {e}"),
                    )
                })?;
            Ok::<(), CliError>(())
        })();
        if let Err(error) = made {
            undo(&copy);
            return Err(error);
        }
        Ok(copy)
    }

    /// The paths `rev` holds, relative to `.canon/`.
    pub fn files(&self, rev: &str) -> Vec<String> {
        self.git()
            .args(["ls-tree", "-r", "-z", "--name-only", rev])
            .tree_listing()
            .run()
            .map_or_default(|output| names(&output.stdout))
    }

    /// Put a copy with nothing checked out on `branch` at `target`: a file already in the work tree at a path `target`
    /// holds must have the same bytes.
    ///
    /// # Errors
    /// `REMOTE_WORKTREE_CONFLICT` naming the files that differ.
    pub fn check_out_first(&self, branch: &str, target: &str) -> Result<(), CliError> {
        let mut differ = Vec::new();
        for path in self.files(target) {
            let file = self.dir.join(&path);
            if !file.is_file() {
                continue;
            }
            let held = self.text(&["hash-object", "--", &path]).unwrap_or_default();
            let wanted = self
                .text(&["rev-parse", &format!("{target}:{path}")])
                .unwrap_or_default();
            if held != wanted {
                differ.push(path);
            }
        }
        if !differ.is_empty() {
            let _ = std::fs::remove_dir_all(self.dir.join(".git"));
            return Err(refused("REMOTE_WORKTREE_CONFLICT", format!("{} file(s) under .canon/ differ from the records repository, so the copy was not made: {}", differ.len(), differ.iter().take(10).cloned().collect::<Vec<_>>().join(", "))));
        }
        self.point(branch, target)?;
        self.git()
            .args(["read-tree", "--reset", "-u", target])
            .run()
            .map_err(|e| {
                crate::cli_error::failed("WRITE_FAILED", format!("cannot check out the copy: {e}"))
            })?;
        Ok(())
    }

    /// `HEAD` on `branch`, and `branch` at `target`, without touching the index or the work tree.
    pub(super) fn point(&self, branch: &str, target: &str) -> Result<(), CliError> {
        let failed = |e: GitError| {
            crate::cli_error::failed(
                "WRITE_FAILED",
                format!("cannot move the copy to {branch}: {e}"),
            )
        };
        self.git()
            .args(["update-ref", &format!("refs/heads/{branch}"), target])
            .run()
            .map_err(failed)?;
        self.git()
            .args(["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])
            .run()
            .map_err(failed)?;
        Ok(())
    }

    /// What `git status` lists in the copy: the drafts (and, after a write, what the write made).
    ///
    /// # Errors
    /// `REPO_UNAVAILABLE` when git cannot read the copy.
    pub fn drafts(&self) -> Result<Vec<Draft>, CliError> {
        let output = self
            .git()
            .args([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--no-renames",
                "--ignore-submodules=none",
            ])
            .tree_listing()
            .run()
            .map_err(|e| {
                refused(
                    "REPO_UNAVAILABLE",
                    format!("cannot read the copy's status: {e}"),
                )
            })?;
        Ok(names(&output.stdout)
            .into_iter()
            .filter(|entry| entry.len() > 3)
            .map(|entry| Draft {
                status: entry[..2].to_string(),
                path: entry[3..].to_string(),
            })
            .collect())
    }

    /// Give back the tracked files the work tree lost (not staged as deletions): the pull of the move to remote mode
    /// deletes them, and they are no drafts.
    pub fn restore_deleted(&self) {
        let lost = self
            .git()
            .args(["ls-files", "-d", "-z"])
            .tree_listing()
            .run()
            .map_or_default(|output| names(&output.stdout));
        if lost.is_empty() {
            return;
        }
        let mut args = vec!["checkout-index", "-f", "--"];
        args.extend(lost.iter().map(String::as_str));
        let _ = self.git().args(args).run();
    }

    /// The paths that differ between the commits `from` and `to`.
    ///
    /// # Errors
    /// `REPO_UNAVAILABLE` when git cannot tell: never an empty list, which would say that nothing differs.
    pub fn changed(&self, from: &str, to: &str) -> Result<Vec<String>, CliError> {
        self.git()
            .args(["diff", "--name-only", "-z", "--no-renames", from, to])
            .tree_listing()
            .run()
            .map(|output| names(&output.stdout))
            .map_err(|e| {
                refused(
                    "REPO_UNAVAILABLE",
                    format!("cannot compare two commits of the copy: {e}"),
                )
            })
    }

    /// Move the copy to `branch` at `target`, keeping every draft as it is.
    ///
    /// # Errors
    /// `REMOTE_DRAFT_CONFLICT` naming the drafts the move would change, before anything changed; `WRITE_FAILED`.
    pub fn switch(&self, branch: &str, target: &str) -> Result<(), CliError> {
        let Some(head) = self.head() else {
            return self.check_out_first(branch, target);
        };
        if head == target {
            return if self.branch().as_deref() == Some(branch) {
                Ok(())
            } else {
                self.point(branch, target)
            };
        }
        let changed = self.changed(&head, target)?;
        let drafts = self.drafts()?;
        // a draft that already has the bytes `target` gives its path is not overwritten: it is staged, and the update keeps it
        let (same, overlap): (Vec<String>, Vec<String>) = drafts
            .iter()
            .filter(|draft| changed.contains(&draft.path))
            .map(|draft| draft.path.clone())
            .partition(|path| self.holds(target, path));
        if !overlap.is_empty() {
            return Err(draft_conflict(&overlap));
        }
        if !same.is_empty() {
            let mut args = vec!["update-index", "--add", "--"];
            args.extend(same.iter().map(String::as_str));
            self.git().args(args).run().map_err(|e| {
                crate::cli_error::failed("WRITE_FAILED", format!("cannot update the copy: {e}"))
            })?;
        }
        // a write sets the index from its commit without the files' stat data; read-tree trusts only fresh stat data
        let _ = self.git().args(["update-index", "-q", "--refresh"]).run();
        self.git()
            .args(["read-tree", "-m", "-u", &head, target])
            .run()
            .map_err(|e| {
                crate::cli_error::failed("WRITE_FAILED", format!("cannot update the copy: {e}"))
            })?;
        self.point(branch, target)
    }

    /// Whether the work-tree file at `path` has the bytes `rev` gives that path.
    fn holds(&self, rev: &str, path: &str) -> bool {
        let wanted = self
            .text(&["rev-parse", "--verify", "--quiet", &format!("{rev}:{path}")])
            .ok()
            .filter(|sha| !sha.is_empty());
        let file = self.dir.join(path);
        let have = file
            .is_file()
            .then(|| self.text(&["hash-object", "--", path]).ok())
            .flatten();
        wanted.is_some() && wanted == have
    }

    /// The bytes of the work-tree files at `paths` (`None` for a missing file).
    pub fn contents(&self, paths: &[String]) -> BTreeMap<String, Option<Vec<u8>>> {
        paths
            .iter()
            .map(|path| (path.clone(), std::fs::read(self.dir.join(path)).ok()))
            .collect()
    }
}

/// `REMOTE_DRAFT_CONFLICT` for the drafts `paths`.
pub fn draft_conflict(paths: &[String]) -> CliError {
    refused(
        "REMOTE_DRAFT_CONFLICT",
        format!(
            "{} draft(s) in .canon/ would be changed by the update: {}",
            paths.len(),
            paths
                .iter()
                .take(10)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )
    .hint(atip::Hint::text(
        "send the drafts with `canon remote publish`, or undo them, then run the command again",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// remote.any-worktree.21 (`#382`): a server that is down is not a refused login because its port or path holds 401 or 403.
    #[test]
    fn remote_any_worktree_21_only_an_http_status_or_gits_words_say_the_login_was_refused() {
        for down in [
            "fatal: unable to access 'http://127.0.0.1:40175/acme/widget.git/': Failed to connect to 127.0.0.1 port 40175 after 0 ms: Could not connect to server",
            "fatal: unable to access 'https://git.example.com:8403/team-401/widget.git/': The requested URL returned error: 502",
            "error: RPC failed; curl 52 Empty reply from server\nsend-pack: unexpected disconnect while reading sideband packet 403",
        ] {
            assert!(!refused_login(down), "{down}");
        }
        for refused in [
            "fatal: unable to access 'https://git.example.com/acme/widget.git/': The requested URL returned error: 403",
            "error: RPC failed; HTTP 401 curl 22 The requested URL returned error: 401",
            "fatal: Authentication failed for 'http://127.0.0.1:3000/acme/widget.git/'",
            "fatal: could not read Username for 'http://127.0.0.1:3000': terminal prompts disabled",
        ] {
            assert!(refused_login(refused), "{refused}");
        }
    }

    /// remote.any-worktree.23 (`#382`): git's real words for a closed port whose number holds 401 or 403: the fetch says the
    /// server is out of reach and the push says its result is unknown, neither that the login was refused.
    #[test]
    fn remote_any_worktree_23_a_closed_port_with_401_in_its_number_is_not_a_refused_login() {
        let dir = tempfile::tempdir().expect("a repository");
        let copy = Copy::new(dir.path(), None);
        std::fs::create_dir_all(&copy.dir).expect("the copy's folder");
        let git = |args: &[&str]| {
            GitCall::new(&copy.dir)
                .args(args)
                .run()
                .unwrap_or_else(|error| panic!("git {args:?}: {error}"));
        };
        git(&["init", "-q", "-b", "main"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.test",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "records",
        ]);
        git(&["remote", "add", "origin", "http://127.0.0.1/"]);
        for ports in [40100..=40199_u16, 40300..=40399] {
            // a port that can be bound is one nothing listens on once the listener is dropped
            let port = ports
                .into_iter()
                .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port)).is_ok())
                .expect("a free port");
            let url = format!("http://127.0.0.1:{port}/acme/widget.git");
            git(&["remote", "set-url", "origin", &url]);
            let said = |said: &str| said.contains(&port.to_string());
            assert!(
                matches!(&copy.fetch(None), Err(Fetch::Unavailable(why)) if said(why)),
                "a fetch from {url}"
            );
            let pushed = crate::remote::write::push(&copy, "HEAD", "feature");
            assert!(
                matches!(&pushed, crate::remote::write::Pushed::Unconfirmed(why) if said(why)),
                "a push to {url}: {pushed:?}"
            );
        }
    }
}
