//! The code trees a read of one change asks for, kept in [`paths::CODE_TREE_FILE`] (#374). Each was computed by
//! [`crate::git_rev::code_tree`]: nothing here says what a code tree is.
//!
//! # A commit's
//! Kept by its id: a commit's tree never changes. What is not code, where the repository lies in its work tree and the
//! replace refs are what else it takes, and a change of any drops all that is kept.
//!
//! # The working tree's
//! Used again only while `git status` tells nothing of the code, `HEAD`'s tree and what git's settings and attribute files
//! say are those it was computed with, and every code file and `.gitattributes` has the state it had then, to the
//! nanosecond: `status` compares whole seconds, and says nothing of an entry marked assume-unchanged. It is not kept at
//! all with such a mark, a submodule, or a code file a `filter` rewrites, whose program is in none of these.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_model::path_glob::{Anchor, Glob};
use canon_model::paths;
use canon_store::code_commit;
use canon_store::git::GitCall;
use canon_store::git_tier::FileStamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::git_rev::{code_exclude, code_tree, is_code, spec_root_prefixes, INDEX_CONFIG};

/// What the file has to say of itself to be read: this canon, and this shape.
const MADE_BY: &str = concat!("canon ", env!("CARGO_PKG_VERSION"), " code 1");

#[derive(Debug, Default, Serialize, Deserialize)]
struct Held {
    made_by: String,
    /// The digest of [`Place`] and the settings that say what code is.
    settings: String,
    /// The code tree of each commit, by its id.
    commits: BTreeMap<String, String>,
    worktree: Option<Worktree>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Worktree {
    /// `HEAD`'s tree.
    head: String,
    /// The digest of git's settings and of the attribute files outside the work tree.
    config: String,
    /// The code files of `HEAD`, from the repository.
    paths: Vec<String>,
    /// The digest of their state and of the attribute files' beside them.
    state: String,
    tree: String,
}

/// Where the repository stands, asked of git in one call.
#[derive(Debug)]
struct Place {
    /// The repository as git names it from the top of the work tree: empty, or a directory with its `/`.
    prefix: String,
    head_tree: String,
    head: String,
    /// The clone's own attributes file.
    attributes: PathBuf,
    exclude: Vec<Glob>,
    roots: Vec<String>,
}

pub(crate) struct CodeTrees {
    repo: PathBuf,
    /// `None` where nothing may be kept: every tree is then computed, as a read of every change computes it.
    place: Option<Place>,
    held: Held,
    changed: bool,
}

/// What one git call wrote; `None` for one that did not succeed.
fn said(repo: &Path, args: &[&str], stdin: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut call = GitCall::new(repo)
        .args(INDEX_CONFIG)
        .args(args)
        .no_lazy_fetch()
        .tree_listing();
    if let Some(bytes) = stdin {
        call = call.stdin(bytes);
    }
    call.run().ok().map(|out| out.stdout)
}

fn feed(hash: &mut Sha256, part: &[u8]) {
    hash.update(part.len().to_le_bytes());
    hash.update(part);
}

fn hex(hash: Sha256) -> String {
    format!("{:x}", hash.finalize())
}

/// Adds the state of the file at `path` to `hash`; `false` for one changed too lately for its times to tell the next
/// change apart.
fn state_of(hash: &mut Sha256, path: &Path) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        hash.update([0]);
        return true;
    };
    hash.update([1]);
    hash.update(metadata.len().to_le_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        for part in [
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ] {
            hash.update(part.to_le_bytes());
        }
        for part in [metadata.ino(), u64::from(metadata.mode())] {
            hash.update(part.to_le_bytes());
        }
    }
    #[cfg(not(unix))]
    if let Ok(since) = metadata
        .modified()
        .map(|at| at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default())
    {
        hash.update(since.as_nanos().to_le_bytes());
    }
    metadata
        .modified()
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age >= FileStamp::SETTLE)
}

impl Place {
    fn of(repo: &Path) -> Option<(Place, String)> {
        let head = code_commit::head();
        let said = said(
            repo,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "info/attributes",
                "--show-prefix",
                &format!("{head}^{{tree}}"),
                &format!("{head}^{{commit}}"),
                // each replace ref's value, then its name, which is the commit it replaces
                "--glob=refs/replace/",
                "--symbolic-full-name",
                "--glob=refs/replace/",
            ],
            None,
        )?;
        let said = String::from_utf8(said).ok()?;
        let mut lines = said.lines();
        let attributes = PathBuf::from(lines.next()?);
        let prefix = lines.next()?.to_string();
        let head_tree = lines.next()?.to_string();
        let head = lines.next()?.to_string();
        let exclude = code_exclude(repo).ok()?;
        let roots = spec_root_prefixes(repo).ok()?;
        let mut hash = Sha256::new();
        for part in exclude
            .iter()
            .chain(&roots)
            .map(String::as_str)
            .chain([prefix.as_str()])
            .chain(lines)
        {
            feed(&mut hash, part.as_bytes());
        }
        let place = Place {
            prefix,
            head_tree,
            head,
            attributes,
            exclude: exclude
                .iter()
                .map(|glob| Glob::new(glob, Anchor::Anywhere))
                .collect(),
            roots,
        };
        Some((place, hex(hash)))
    }

    /// The digest of the settings of git that reach a file on its way into git, and of the attribute files that are in no
    /// work tree.
    fn config(&self, repo: &Path) -> Option<String> {
        let listed = said(repo, &["config", "--list", "-z"], None)?;
        let mut hash = Sha256::new();
        let mut named = None;
        for entry in listed.split(|&b| b == 0) {
            if entry.starts_with(b"core.") || entry.starts_with(b"filter.") {
                feed(&mut hash, entry);
            }
            if let Some(path) = entry.strip_prefix(b"core.attributesfile\n") {
                named = Some(String::from_utf8_lossy(path).into_owned());
            }
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let global = match named {
            Some(path) => match (path.strip_prefix("~/"), &home) {
                (Some(rest), Some(home)) => Some(home.join(rest)),
                _ => Some(repo.join(path)),
            },
            None => std::env::var_os("XDG_CONFIG_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.map(|home| home.join(".config")))
                .map(|dir| dir.join("git/attributes")),
        };
        for path in [
            Some(self.attributes.clone()),
            global,
            Some(PathBuf::from("/etc/gitattributes")),
        ]
        .into_iter()
        .flatten()
        {
            feed(&mut hash, &std::fs::read(path).unwrap_or_default());
        }
        Some(hex(hash))
    }

    /// Whether `git status` tells nothing of the code: nothing staged, changed or untracked.
    fn clean(&self, repo: &Path) -> bool {
        let others: Vec<String> = std::iter::once(paths::CANON_DIR)
            .chain(self.roots.iter().map(String::as_str))
            .map(|dir| format!(":(exclude,literal){dir}"))
            .collect();
        let mut args = vec![
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=none",
            "--",
            ".",
        ];
        args.extend(others.iter().map(String::as_str));
        said(repo, &args, None).is_some_and(|listed| {
            listed
                .split(|&b| b == 0)
                .filter(|record| !record.is_empty())
                .all(|record| {
                    // the fields before the path, by the kind of the record
                    let before = match record[0] {
                        b'1' => 8,
                        b'u' => 10,
                        b'?' => 1,
                        _ => return false,
                    };
                    record
                        .splitn(before + 1, |&b| b == b' ')
                        .nth(before)
                        .and_then(|path| path.strip_prefix(self.prefix.as_bytes()))
                        .is_some_and(|path| !is_code(path, &self.roots, &self.exclude))
                })
        })
    }

    /// The code files of the index; `None` when one of them may change without `status` or their state telling.
    fn files(&self, repo: &Path) -> Option<Vec<String>> {
        let listed = said(repo, &["ls-files", "-s", "-v", "-z", "--", "."], None)?;
        let mut files = Vec::new();
        for record in listed
            .split(|&b| b == 0)
            .filter(|record| !record.is_empty())
        {
            let tab = record.iter().position(|&b| b == b'\t')?;
            let path = &record[tab + 1..];
            if !is_code(path, &self.roots, &self.exclude) {
                continue;
            }
            // `H` is an entry with no mark; 160000 is a submodule
            if !record.starts_with(b"H ") || record[2..].starts_with(b"160000 ") {
                return None;
            }
            files.push(std::str::from_utf8(path).ok()?.to_string());
        }
        let asked: Vec<u8> = files
            .iter()
            .flat_map(|path| path.bytes().chain([0]))
            .collect();
        let answered = said(
            repo,
            &["check-attr", "-z", "--stdin", "filter"],
            Some(&asked),
        )?;
        let filtered = answered
            .split(|&b| b == 0)
            .skip(2)
            .step_by(3)
            .any(|value| value != b"unspecified" && value != b"unset");
        (!filtered).then_some(files)
    }

    /// The digest of the state of `files` and of every attributes file that reaches one of them, and whether all of them
    /// have been left alone long enough.
    fn state(&self, repo: &Path, files: &[String]) -> (String, bool) {
        let mut hash = Sha256::new();
        let mut settled = true;
        let mut dirs = BTreeSet::from([""]);
        for path in files {
            feed(&mut hash, path.as_bytes());
            settled &= state_of(&mut hash, &repo.join(path));
            let mut dir = path.as_str();
            while let Some((parent, _)) = dir.rsplit_once('/') {
                if !dirs.insert(parent) {
                    break;
                }
                dir = parent;
            }
        }
        for dir in dirs {
            settled &= state_of(&mut hash, &repo.join(dir).join(".gitattributes"));
        }
        for above in repo
            .ancestors()
            .skip(1)
            .take(self.prefix.matches('/').count())
        {
            settled &= state_of(&mut hash, &above.join(".gitattributes"));
        }
        (hex(hash), settled)
    }
}

/// The code tree of the working tree (`commit` is `None`) or of a commit, computed.
fn computed(repo: &Path, commit: Option<&str>) -> Option<String> {
    code_tree(repo, commit).ok().map(|code| code.tree)
}

impl CodeTrees {
    pub(crate) fn open(repo: &Path) -> CodeTrees {
        let (place, settings) = match Place::of(repo) {
            Some((place, settings)) => (Some(place), settings),
            None => (None, String::new()),
        };
        let held = canon_store::eio::read(repo.join(paths::CODE_TREE_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Held>(&bytes).ok())
            .filter(|held| held.made_by == MADE_BY && held.settings == settings)
            .unwrap_or_else(|| Held {
                made_by: MADE_BY.to_string(),
                settings,
                ..Held::default()
            });
        CodeTrees {
            repo: repo.to_path_buf(),
            place,
            held,
            changed: false,
        }
    }

    /// The code tree of commit `commit`; `None` when it cannot be computed.
    pub(crate) fn commit(&mut self, commit: &str) -> Option<String> {
        // only a full id says the same commit for ever
        let named = self.place.is_some()
            && commit.len() == 40
            && commit.bytes().all(|b| b.is_ascii_hexdigit());
        if let Some(tree) = named.then(|| self.held.commits.get(commit)).flatten() {
            return Some(tree.clone());
        }
        let tree = computed(&self.repo, Some(commit))?;
        if named {
            self.held.commits.insert(commit.to_string(), tree.clone());
            self.changed = true;
        }
        Some(tree)
    }

    /// The code tree of the working tree as it is now; `None` when it cannot be computed.
    pub(crate) fn worktree(&mut self) -> Option<String> {
        if let (Some(place), Some(_)) = (&self.place, code_commit::named()) {
            let head = place.head.clone();
            return self.commit(&head);
        }
        let repo = self.repo.as_path();
        let Some((place, config)) = self
            .place
            .as_ref()
            .and_then(|place| Some((place, place.config(repo)?)))
        else {
            return computed(repo, None);
        };
        if !place.clean(repo) {
            return computed(repo, None);
        }
        if let Some(kept) = self.held.worktree.as_ref().filter(|kept| {
            kept.head == place.head_tree
                && kept.config == config
                && kept.state == place.state(repo, &kept.paths).0
        }) {
            return Some(kept.tree.clone());
        }
        // what is kept is what stood before the tree was computed and still stands after
        let before = place.files(repo).and_then(|files| {
            let (state, settled) = place.state(repo, &files);
            settled.then_some((files, state))
        });
        let tree = computed(repo, None)?;
        if let Some((files, state)) = before {
            if place.clean(repo) && place.state(repo, &files).0 == state {
                self.held.worktree = Some(Worktree {
                    head: place.head_tree.clone(),
                    config,
                    paths: files,
                    state,
                    tree: tree.clone(),
                });
                self.changed = true;
            }
        }
        Some(tree)
    }

    /// Writes what was computed for the next call. What cannot be written is computed again.
    pub(crate) fn save(self) {
        if !self.changed {
            return;
        }
        let file = self.repo.join(paths::CODE_TREE_FILE);
        let (Some(dir), Ok(bytes)) = (file.parent(), serde_json::to_vec(&self.held)) else {
            return;
        };
        if crate::search::index::prepare_dir(dir).is_ok() {
            let _unwritten = canon_store::atomic::write_rebuildable(&file, &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    fn git(repo: &Path, args: &[&str]) -> String {
        let out = GitCall::new(repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{args:?}: {error}"));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Writes `text` with the time of an hour ago, so that the file counts as left alone.
    fn write(repo: &Path, path: &str, text: &str) {
        let file = repo.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        aged(
            &file,
            SystemTime::now() - std::time::Duration::from_secs(3600),
        );
    }

    fn aged(file: &Path, at: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    fn commit(repo: &Path) {
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", "x"]);
    }

    const YAML: &str = "code:\n  exclude: [\"canon.yaml\", \"notes/**\", \".gitignore\"]\n";

    /// A repository in the folder `app` of its work tree, with code inside and outside it, all committed.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().to_path_buf();
        git(&top, &["init", "-q", "-b", "main"]);
        let app = top.join("app");
        write(&app, "canon.yaml", YAML);
        write(&app, "src/a.rs", "1\n");
        write(&app, "src/b.rs", "1\n");
        write(&app, "notes/n.txt", "1\n");
        write(&top, "outside.rs", "1\n");
        commit(&top);
        (dir, app)
    }

    fn ask(app: &Path) -> (String, CodeTrees) {
        let mut trees = CodeTrees::open(app);
        let tree = trees.worktree().unwrap();
        (tree, trees)
    }

    const PLANTED: &str = "0000000000000000000000000000000000000000";

    /// Computes and keeps the tree, then puts [`PLANTED`] in its place: a later answer of it was taken from the file.
    fn kept(app: &Path) {
        let (tree, mut trees) = ask(app);
        assert_eq!(Some(tree), computed(app, None));
        trees
            .held
            .worktree
            .as_mut()
            .expect("a clean tree is kept")
            .tree = PLANTED.to_string();
        trees.changed = true;
        trees.save();
        assert_eq!(
            ask(app).0,
            PLANTED,
            "the kept tree is used while nothing changes"
        );
    }

    /// After `change`, the answer is the computed one.
    fn answers_as_computed_after(change: impl FnOnce(&Path)) {
        let (_dir, app) = repo();
        kept(&app);
        change(&app);
        assert_eq!(Some(ask(&app).0), computed(&app, None));
    }

    /// With `change` made before the first call, nothing is kept.
    fn keeps_nothing_after(change: impl FnOnce(&Path)) {
        let (_dir, app) = repo();
        change(&app);
        let (tree, trees) = ask(&app);
        assert_eq!(Some(tree), computed(&app, None));
        assert!(trees.held.worktree.is_none());
    }

    #[test]
    fn an_edited_file() {
        answers_as_computed_after(|app| write(app, "src/a.rs", "22\n"));
    }

    #[test]
    fn a_new_untracked_file() {
        answers_as_computed_after(|app| write(app, "src/new.rs", "1\n"));
    }

    #[test]
    fn a_deleted_file() {
        answers_as_computed_after(|app| std::fs::remove_file(app.join("src/b.rs")).unwrap());
    }

    #[test]
    fn a_staged_change() {
        keeps_nothing_after(|app| {
            write(app, "src/a.rs", "22\n");
            git(app, &["add", "src/a.rs"]);
        });
        answers_as_computed_after(|app| {
            write(app, "src/a.rs", "22\n");
            git(app, &["add", "src/a.rs"]);
        });
    }

    #[test]
    fn a_file_assumed_unchanged_and_edited() {
        answers_as_computed_after(|app| {
            git(app, &["update-index", "--assume-unchanged", "src/a.rs"]);
            write(app, "src/a.rs", "22\n");
            assert_eq!(
                git(app, &["status", "--porcelain"]),
                "",
                "git does not tell"
            );
        });
        keeps_nothing_after(|app| {
            git(app, &["update-index", "--assume-unchanged", "src/a.rs"]);
        });
        keeps_nothing_after(|app| {
            git(app, &["update-index", "--skip-worktree", "src/a.rs"]);
        });
    }

    #[test]
    fn another_head() {
        // a commit that changes code outside the repository's folder touches no file that `status` or the state reads
        answers_as_computed_after(|app| {
            let top = app.parent().unwrap();
            write(top, "outside.rs", "22\n");
            commit(top);
        });
    }

    #[test]
    fn a_changed_exclusion_list() {
        // `canon.yaml` is no code itself, so only the settings say that `src/b.rs` no longer is
        answers_as_computed_after(|app| {
            write(app, "canon.yaml", &YAML.replace("notes/**", "src/b.rs"));
        });
    }

    #[test]
    fn a_file_edited_within_the_second_and_left_at_its_size_and_time() {
        let (_dir, app) = repo();
        let file = app.join("src/a.rs");
        let time = std::fs::metadata(&file).unwrap().modified().unwrap();
        kept(&app);
        // `git status` compares whole seconds, so what the index notes and the edit have to fall in one
        for _ in 0..20 {
            write(&app, "src/a.rs", "1\n");
            aged(&file, time);
            git(&app, &["update-index", "--refresh"]);
            std::fs::write(&file, "2\n").unwrap();
            aged(&file, time);
            if git(&app, &["status", "--porcelain"]).is_empty() {
                assert_eq!(Some(ask(&app).0), computed(&app, None));
                return;
            }
        }
        panic!("git told of every such edit");
    }

    #[test]
    fn a_commit_keeps_its_tree() {
        let (_dir, app) = repo();
        let head = git(&app, &["rev-parse", "HEAD"]).trim().to_string();
        let mut trees = CodeTrees::open(&app);
        assert_eq!(trees.commit(&head), computed(&app, Some(&head)));
        trees.held.commits.insert(head.clone(), PLANTED.to_string());
        trees.save();
        assert_eq!(CodeTrees::open(&app).commit(&head).unwrap(), PLANTED);
        write(&app, "canon.yaml", &YAML.replace("notes/**", "src/b.rs"));
        assert_eq!(
            CodeTrees::open(&app).commit(&head),
            computed(&app, Some(&head))
        );
    }
}
