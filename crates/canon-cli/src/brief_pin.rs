//! Judges a pinned design citation, `path@commit#anchor` (0.62, `briefs.require_refs.design.pin: default-branch`,
//! [`crate::brief_refs`]): the commit is on the remote default branch as this clone records it, and holds the cited
//! file and anchor. The checked-out copy is never read.
//!
//! canon contacts no server: every call here is local, and a partial clone is never made to fetch.

use std::cell::OnceCell;
use std::path::Path;

use canon_store::git::GitCall;

use crate::brief_refs::anchors_of;

/// One citation of a pinned design file, to be judged.
pub(crate) struct Pin<'a> {
    /// The citation as the brief writes it.
    pub written: &'a str,
    /// The file it names, relative to the repository root.
    pub path: &'a str,
    /// What follows `@`; `None` for a citation that names no commit.
    pub rev: Option<&'a str>,
    /// The anchor, `%XX` decoded.
    pub fragment: Option<&'a str>,
    pub anchor_required: bool,
}

/// Where the clone says the default branch of `origin` is.
enum Recorded {
    NoRemote,
    NoDefault,
    /// `name` is `origin/<branch>`, `tip` the commit it was at when last fetched.
    Branch {
        name: String,
        tip: String,
    },
}

struct Upstream {
    shallow: bool,
    recorded: Recorded,
}

/// What a commit holds of a citation.
enum Held {
    Yes,
    NoFile,
    /// An anchor is required and the citation names none.
    Unanchored,
    NoAnchor,
    /// A partial clone without the objects to say.
    Unfetched,
}

/// Judges pins in one clone; what `origin` records is read once, for the first citation.
pub(crate) struct PinJudge<'a> {
    repo: &'a Path,
    upstream: OnceCell<Upstream>,
}

impl<'a> PinJudge<'a> {
    pub(crate) fn new(repo: &'a Path) -> Self {
        Self {
            repo,
            upstream: OnceCell::new(),
        }
    }

    /// Why `pin` is refused, with what to do about it; `None` when it holds. A call of git that gets no answer
    /// refuses too.
    pub(crate) fn refusal(&self, pin: &Pin<'_>) -> Option<String> {
        self.judge(pin).unwrap_or_else(|unanswered| {
            Some(format!(
                "`{}` cannot be judged, git did not answer: {unanswered}; run the command again",
                pin.written
            ))
        })
    }

    /// Stdout of `git <args>`: `None` when git ran and said no, `Err` when the call got no answer.
    fn git_bytes(&self, args: &[&str], stdin: Option<&[u8]>) -> Result<Option<Vec<u8>>, String> {
        let mut call = GitCall::new(self.repo).args(args).no_lazy_fetch();
        if let Some(bytes) = stdin {
            call = call.stdin(bytes);
        }
        match call.run() {
            Ok(out) => Ok(Some(out.stdout)),
            Err(e) if e.is_exit() => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    /// [`Self::git_bytes`] as trimmed text.
    fn git(&self, args: &[&str]) -> Result<Option<String>, String> {
        Ok(self
            .git_bytes(args, None)?
            .map(|out| String::from_utf8_lossy(&out).trim().to_string()))
    }

    fn upstream(&self) -> Result<&Upstream, String> {
        if let Some(upstream) = self.upstream.get() {
            return Ok(upstream);
        }
        let shallow = self
            .git(&["rev-parse", "--is-shallow-repository"])?
            .is_some_and(|answer| answer == "true");
        let recorded = self.recorded()?;
        Ok(self.upstream.get_or_init(|| Upstream { shallow, recorded }))
    }

    fn recorded(&self) -> Result<Recorded, String> {
        if self.git(&["remote", "get-url", "origin"])?.is_none() {
            return Ok(Recorded::NoRemote);
        }
        let Some(head) = self.git(&["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])? else {
            return Ok(Recorded::NoDefault);
        };
        let Some(tip) =
            self.git(&["rev-parse", "--verify", "-q", &format!("{head}^{{commit}}")])?
        else {
            return Ok(Recorded::NoDefault);
        };
        let name = head
            .strip_prefix("refs/remotes/")
            .unwrap_or(&head)
            .to_string();
        Ok(Recorded::Branch { name, tip })
    }

    /// The commits whose id starts with `rev`. A ref of that name is not one: nothing is looked up by name.
    fn commits(&self, rev: &str) -> Result<Vec<String>, String> {
        let Some(found) = self.git_bytes(&["rev-parse", &format!("--disambiguate={rev}")], None)?
        else {
            return Ok(Vec::new());
        };
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let typed = self
            .git_bytes(&["cat-file", "--batch-check"], Some(&found))?
            .unwrap_or_default();
        Ok(String::from_utf8_lossy(&typed)
            .lines()
            .filter_map(|line| {
                let (id, rest) = line.split_once(' ')?;
                rest.starts_with("commit ").then(|| id.to_string())
            })
            .collect())
    }

    fn held(&self, commit: &str, pin: &Pin<'_>) -> Result<Held, String> {
        let Some(entry) = self.git(&["ls-tree", commit, "--", pin.path])? else {
            return Ok(Held::Unfetched);
        };
        // `<mode> <type> <id>\t<path>`: a file's mode starts `100`.
        let mut fields = entry.split_whitespace();
        let (Some(mode), Some(_), Some(blob)) = (fields.next(), fields.next(), fields.next())
        else {
            return Ok(Held::NoFile);
        };
        if !mode.starts_with("100") {
            return Ok(Held::NoFile);
        }
        if !pin.anchor_required {
            return Ok(Held::Yes);
        }
        let Some(anchor) = pin.fragment.filter(|anchor| !anchor.is_empty()) else {
            return Ok(Held::Unanchored);
        };
        let Some(text) = self.git_bytes(&["cat-file", "blob", blob], None)? else {
            return Ok(Held::Unfetched);
        };
        let found = anchors_of(&String::from_utf8_lossy(&text))
            .iter()
            .any(|(id, _)| id == anchor);
        Ok(if found { Held::Yes } else { Held::NoAnchor })
    }

    fn judge(&self, pin: &Pin<'_>) -> Result<Option<String>, String> {
        let upstream = self.upstream()?;
        let written = pin.written;
        let unpinned = if pin.rev.is_none() {
            " (it names no commit either: write it `path@commit#anchor`)"
        } else {
            ""
        };
        let (name, tip) = match &upstream.recorded {
            Recorded::NoRemote => {
                return Ok(Some(format!(
                    "`{written}` cannot be judged: this clone has no `origin` remote{unpinned}; run `git remote add origin <url>`, then {}; or remove `pin` from `briefs.require_refs`",
                    refresh(upstream.shallow)
                )));
            }
            Recorded::NoDefault => {
                return Ok(Some(format!(
                    "`{written}` cannot be judged: this clone records no default branch of `origin`{unpinned}; {}",
                    refresh(upstream.shallow)
                )));
            }
            Recorded::Branch { name, tip } => (name, tip),
        };
        let shallow = |rev: &str| {
            format!(
                "`{written}`: this shallow clone cannot show that `{rev}` is on `{name}`; {}",
                refresh(true)
            )
        };
        let Some(rev) = pin.rev else {
            return Ok(Some(format!(
                "`{written}` names no commit; cite the design as `{name}` holds it, `path@commit#anchor`{}",
                self.at_tip(name, tip, pin)?
            )));
        };
        if !is_commit_id(rev) {
            return Ok(Some(format!(
                "`{written}`: `{rev}` is not a commit id of at least 7 lowercase hex characters (a branch or tag name moves, so it is refused); write the commit of `{name}`{}",
                self.at_tip(name, tip, pin)?
            )));
        }
        let commits = self.commits(rev)?;
        let commit = match commits.as_slice() {
            [commit] => commit,
            [] if upstream.shallow => return Ok(Some(shallow(rev))),
            [] => {
                return Ok(Some(format!(
                    "`{written}`: commit `{rev}` is not found, judged against `{name}` as last fetched; first run `git fetch origin`; if it is still not found, {}; if it is unmerged design, merge it first and cite the merged commit{}",
                    refresh(false),
                    self.at_tip(name, tip, pin)?
                )));
            }
            _ => {
                return Ok(Some(format!(
                    "`{written}`: `{rev}` matches several commits, so it names none to find on `{name}`; write more characters of the commit id"
                )));
            }
        };
        if self
            .git(&["merge-base", "--is-ancestor", commit, tip])?
            .is_none()
        {
            if upstream.shallow {
                return Ok(Some(shallow(rev)));
            }
            return Ok(Some(format!(
                "`{written}`: commit `{rev}` is not on `{name}` as last fetched; first run `git fetch origin`, which is all a design merged since then needs; if it is still not there, {}, or merge the design and cite the merged commit (a squash merge leaves the branch commit behind){}",
                refresh(false),
                self.at_tip(name, tip, pin)?
            )));
        }
        let problem = match self.held(commit, pin)? {
            Held::Yes => return Ok(None),
            Held::Unanchored => format!(
                "`{written}` carries no `#anchor`; name the part of `{}` this change builds, as it is at `{rev}` on `{name}`",
                pin.path
            ),
            Held::NoFile => format!(
                "`{written}`: `{}` is not a file at `{rev}` (judged against `{name}`); cite a commit that holds it",
                pin.path
            ),
            Held::NoAnchor => format!(
                "`{written}`: the anchor `#{}` is not in `{}` at `{rev}` (judged against `{name}`); cite a commit that holds it",
                pin.fragment.unwrap_or_default(),
                pin.path
            ),
            Held::Unfetched => {
                let prefix = self
                    .git(&["rev-parse", "--show-prefix"])?
                    .unwrap_or_default();
                return Ok(Some(format!(
                    "`{written}`: this filtered clone does not hold that version of `{}`, so it cannot be judged against `{name}`; fetch it with `git cat-file -p '{rev}:{prefix}{}'`",
                    pin.path, pin.path
                )));
            }
        };
        Ok(Some(format!("{problem}{}", self.at_tip(name, tip, pin)?)))
    }

    /// The citation pinned to the tip of the default branch, when the tip holds the cited file and anchor; else empty.
    fn at_tip(&self, name: &str, tip: &str, pin: &Pin<'_>) -> Result<String, String> {
        if !matches!(self.held(tip, pin)?, Held::Yes) {
            return Ok(String::new());
        }
        let Some(short) = self.git(&["rev-parse", "--short=8", tip])? else {
            return Ok(String::new());
        };
        let (target, fragment) = match pin.written.find('#') {
            Some(at) => pin.written.split_at(at),
            None => (pin.written, ""),
        };
        let path = match pin.rev {
            Some(_) => target.rsplit_once('@').map_or(target, |(path, _)| path),
            None => target,
        };
        Ok(format!(
            "; `{name}` holds it now as `{path}@{short}{fragment}`"
        ))
    }
}

/// The commands that bring a clone up to what `origin` holds, default branch included.
fn refresh(shallow: bool) -> String {
    let unshallow = if shallow { " --unshallow" } else { "" };
    format!(
        "refresh this clone with `git remote set-branches origin '*'`, `git fetch origin{unshallow}` and `git remote set-head origin --auto`"
    )
}

/// Seven to sixty-four lowercase hex characters.
pub(crate) fn is_commit_id(rev: &str) -> bool {
    (7..=64).contains(&rev.len()) && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
