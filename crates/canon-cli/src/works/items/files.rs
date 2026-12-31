//! The files the sources are read from: the working tree's, or those of a commit.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use canon_model::{path_glob, paths};
use canon_store::code_commit;
use canon_store::git::GitCall;

use super::invalid;
use crate::brief_refs::{glob_matches, normalize};
use crate::cat_file::CatFile;
use crate::cli_error::CliError;

/// The text of the file at `path` in `commit`.
pub(crate) fn blob(repo: &Path, commit: &str, path: &str) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind};
    let file = GitCall::new(repo)
        .args(["cat-file", "blob", &format!("{commit}:./{path}")])
        .run()
        .map_err(|error| {
            let kind = if error.is_exit() {
                ErrorKind::NotFound
            } else {
                ErrorKind::Other
            };
            Error::new(kind, error)
        })?;
    utf8(file.stdout)
}

fn utf8(bytes: Vec<u8>) -> std::io::Result<String> {
    String::from_utf8(bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Whether a glob can match a file below the folder `folder`.
fn enters(glob: &str, folder: &str) -> bool {
    let mut parts = folder.split('/');
    for wanted in glob.trim_start_matches("./").split('/') {
        match parts.next() {
            Some(part) if wanted != "**" => {
                if !path_glob::matches_rooted(wanted, part) {
                    return false;
                }
            }
            _ => return true,
        }
    }
    false
}

/// The files the sources are read from: the working tree's, or on a server those of the commit that is judged; or those of
/// any commit.
pub(crate) struct Files<'r> {
    pub(crate) repo: &'r Path,
    /// The commit that was asked for, and its files.
    at: Option<(&'r str, Vec<String>)>,
    /// The symbolic links of the commit; `None` for a working tree, where the file system says it.
    links: Option<HashSet<String>>,
    /// The process that reads the files of `at`.
    objects: Option<RefCell<CatFile>>,
}

impl<'r> Files<'r> {
    /// The files of `commit`.
    pub(crate) fn of_commit(repo: &'r Path, commit: &'r str) -> Result<Files<'r>, CliError> {
        let listed = GitCall::new(repo)
            .args(["ls-tree", "-r", "-z", commit])
            .tree_listing()
            .run()
            .map_err(|error| {
                crate::git_rev::no_commit(format!(
                    "git cannot list the files of the commit {commit}: {error}"
                ))
            })?;
        let (mut files, mut links) = (Vec::new(), HashSet::new());
        for entry in String::from_utf8_lossy(&listed.stdout).split('\0') {
            let Some((entry, path)) = entry.split_once('\t') else {
                continue;
            };
            if entry.starts_with("120000 ") {
                links.insert(path.to_string());
            }
            files.push(path.to_string());
        }
        Ok(Files {
            repo,
            at: Some((commit, files)),
            links: Some(links),
            objects: CatFile::spawn(repo).ok().map(RefCell::new),
        })
    }

    pub(crate) fn text(&self, path: &str) -> std::io::Result<String> {
        let Some((commit, _)) = &self.at else {
            return crate::git_rev::read_text(self.repo, path);
        };
        if let Some(objects) = &self.objects {
            let read = objects.borrow_mut().read(&format!("{commit}:./{path}"))?;
            if let Some((_, bytes)) = read.filter(|(kind, _)| kind == "blob") {
                return utf8(bytes);
            }
        }
        // what the batch does not have here, git may still fetch
        blob(self.repo, commit, path)
    }

    pub(crate) fn new(repo: &'r Path) -> Result<Files<'r>, CliError> {
        let links = match (code_commit::named(), code_commit::links(repo)) {
            (None, _) => None,
            (Some(_), Some(links)) => Some(links.into_iter().collect()),
            (Some(commit), None) => {
                return Err(crate::read_cause::repo_error(format!(
                    "git cannot list the files of the commit {commit}"
                )));
            }
        };
        Ok(Files {
            repo,
            at: None,
            links,
            objects: None,
        })
    }

    /// The files `glob` matches, sorted. The records under `.canon/` hold no items of this kind.
    pub(crate) fn matching(&self, glob: &str, place: &str) -> Result<Vec<String>, CliError> {
        let files = match &self.at {
            Some((_, files)) => Some(files.clone()),
            None => crate::git_rev::worktree_files(self.repo),
        };
        let Some(files) = files else {
            return Err(invalid(
                place,
                "git cannot list the files of the repository, so nothing can match",
            ));
        };
        let records = format!("{}/", paths::CANON_DIR);
        let mut matched: BTreeSet<String> = BTreeSet::new();
        for file in files.iter().filter(|file| !file.starts_with(&records)) {
            let matches = glob_matches(glob, file);
            if (matches || enters(glob, file)) && self.is_link(file) {
                if matches || self.leads_to_a_folder(file, &files) {
                    return Err(invalid(
                        place,
                        format!(
                            "`{file}` is a symbolic link on the way of `{glob}`, and canon follows none: name the files it leads to by their own path"
                        ),
                    ));
                }
            } else if matches {
                matched.insert(file.clone());
            }
        }
        if matched.is_empty() {
            return Err(invalid(
                place,
                format!("`{glob}` matches no file of the repository"),
            ));
        }
        Ok(matched.into_iter().collect())
    }

    /// Whether `path` itself is a symbolic link.
    fn is_link(&self, path: &str) -> bool {
        match &self.links {
            Some(links) => links.contains(path),
            None => std::fs::symlink_metadata(self.repo.join(path))
                .is_ok_and(|metadata| metadata.is_symlink()),
        }
    }

    /// Whether a symbolic link is on the way to `path`.
    fn through_a_link(&self, path: &str) -> bool {
        path.match_indices('/')
            .map(|(at, _)| &path[..at])
            .chain([path])
            .any(|part| self.is_link(part))
    }

    /// Whether the symbolic link `link` leads to a folder, or out of the repository, where a commit cannot say what there is.
    /// `files` are those of the repository.
    fn leads_to_a_folder(&self, link: &str, files: &[String]) -> bool {
        if self.links.is_none() {
            return self.repo.join(link).is_dir();
        }
        let Ok(target) = self.text(link) else {
            return true;
        };
        let beside = link.rsplit_once('/').map_or("", |(folder, _)| folder);
        match normalize(&format!("{beside}/{target}")).filter(|_| !target.starts_with('/')) {
            Some(to) => files.iter().any(|file| {
                to.is_empty()
                    || file
                        .strip_prefix(&to)
                        .is_some_and(|rest| rest.starts_with('/'))
            }),
            None => true,
        }
    }

    pub(crate) fn read(&self, path: &str, place: &str) -> Result<String, CliError> {
        if !crate::texts::contained(self.repo, path) || self.through_a_link(path) {
            return Err(invalid(
                place,
                format!(
                    "`{path}` is not a plain path to a file of the repository: it leaves it, or a symbolic link is on the way"
                ),
            ));
        }
        self.text(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => invalid(place, format!("`{path}` does not exist")),
            std::io::ErrorKind::InvalidData => {
                invalid(place, format!("`{path}` is not UTF-8 text"))
            }
            std::io::ErrorKind::IsADirectory => invalid(place, format!("`{path}` is a directory")),
            _ => crate::change_read::read_failed(path, &e),
        })
    }
}
