//! Moving a repository's records in and out.
//!
//! **In** ([`import`]): the settings and records of one product commit become the first commit of the records' history, on
//! top of that product commit, and the commits the records name are fetched and pinned with it. git carries the files as the
//! objects they are, and each one on the disk is hashed again before the repository is there. With [`OldHost`] the records
//! come from the records repository of canon 0.51 to 0.62 instead, and only the settings from the product commit.
//! canon's scenario index is in no product commit, so canon builds it before the first commit is made: every command works
//! at once, and a rollback or a backup brings the index back with the records. Record files in the layout of an earlier
//! canon are moved before that commit too ([`crate::migrate`]).
//!
//! **Out** ([`export`]): the last commit's files as a plain folder for local mode, with the progress database.
//!
//! Nothing is changed where the records come from. Branches of the product with records the import does not take are named
//! in its answer.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::paths;
use serde_json::{Map, Value, json};

use crate::code::{self, Code, CredentialFiles, Credentials as _, FIRST_FETCH, Failed, Remote};
use crate::git::Git;
use crate::lfs;
use crate::run::{
    Acting, Caller, Code as Commits, Folder, Found, Invocation, Kind, Operations, Output, Placed,
    RECORDS_REF, Records, Repositories, Repository, StoreError, Writer,
};
use crate::store::{
    CANON_YAML, Entry, Note, Store, at, commit_tree, differing, entries, folder_tree, history,
    init, inside, is_left_out, record_places, records_tip, revision, unavailable,
};
use crate::works::Works;

/// The file at the top of an old records repository, and the only layout there is.
const OLD_LAYOUT_FILE: &str = "canon-layout.json";
const OLD_LAYOUT: u64 = 1;
/// Where the branches of an old records repository are while it is read.
const OLD_REFS: &str = "refs/canon/old/";

/// What an export leaves out besides: files the server's own runs add and canon never commits in local mode.
const SERVER_ONLY: [&str; 3] = [
    paths::MIGRATE_GITIGNORE,
    paths::SCENARIO_INDEX_GITIGNORE,
    paths::SCENARIO_ARCHIVE_GITIGNORE,
];

/// The settings of `canon.yaml` that name a folder whose files are no records, though canon reads or writes it where it
/// runs: a team's own plans, and what `learn` writes. A server has none of them.
const STAYS_IN_PRODUCT: [&str; 3] = [
    "plans.sources[].root",
    "learn.root",
    "learn.demotion.strategies_root",
];

/// The name the server's own work is recorded under.
const SERVER: &str = "canon-server";

/// Where the records come from.
#[derive(Debug)]
pub struct Request<'a> {
    /// The canon binary, which builds the scenario index; `canon` on PATH by default, as in the settings.
    pub canon: &'a Path,
    /// The product commit, a full sha; the tip of the default branch when absent.
    pub commit: Option<&'a str>,
    /// The old records repository, when the records are not in the product commit.
    pub records: Option<OldHost<'a>>,
}

impl Default for Request<'_> {
    fn default() -> Self {
        Request {
            canon: Path::new("canon"),
            commit: None,
            records: None,
        }
    }
}

/// A records repository of canon 0.51 to 0.62.
#[derive(Debug)]
pub struct OldHost<'a> {
    pub url: &'a str,
    pub credentials: Option<CredentialFiles>,
    /// Records branches the operator gives up on.
    pub leave: &'a [String],
}

fn invalid(what: &str, problem: impl Into<String>) -> StoreError {
    StoreError::Invalid {
        what: what.to_string(),
        problem: problem.into(),
    }
}

/// What an import takes.
struct Taken {
    files: Vec<Entry>,
    /// A line of the history entry for each branch that was left, `<branch> (<n> records, <m> files)`.
    left: Vec<String>,
}

/// Take the records of `request` into the store as `repository`: what was taken.
///
/// # Errors
/// [`StoreError::Exists`] when the store has the repository; [`StoreError::Invalid`] when the owner is not served, the
/// commit holds no records, branches of the old host would be left behind, or canon refuses to index the scenarios;
/// [`StoreError::Unavailable`] when a host gives no answer, canon does not run, or a file does not have the hash it had. The
/// store then has nothing of it.
pub fn import(
    store: &Store,
    code: &Code,
    repository: &Repository,
    request: &Request<'_>,
) -> Result<Value, StoreError> {
    if let Some(old) = &request.records {
        check_address(old.url)?;
    }
    if code.is_without(repository) {
        return Err(invalid(
            "repository",
            "has no code in the server's settings; `canon-server create` makes it",
        ));
    }
    if code.source(repository).is_none() {
        return Err(invalid(
            "repository",
            format!(
                "belongs to {}, which is not an owner in the server's settings",
                repository.owner()
            ),
        ));
    }
    // asked anew before each call to the host: the token of a GitHub App lives an hour, and an import may take longer
    let remote = || code.remote(repository);
    store.create(repository, |folder| {
        let commit = clone(folder, &remote, request.commit)?;
        let settings = text(folder, &format!("{commit}:{CANON_YAML}"))?
            .ok_or_else(|| invalid("commit", format!("{commit} has no canon.yaml")))?;
        let profile = format!("{commit}:{}", paths::PROJECT_FILE);
        // the files of a folder of that name would be imported, and no write could read the profile after
        let kind = Git::new(folder, ["cat-file", "-t", &profile]).answer()?;
        if kind.as_deref() == Some("tree") {
            return Err(invalid(paths::PROJECT_FILE, "is a folder, not a file"));
        }
        let profile = text(folder, &profile)?;
        let places = record_places(&settings, profile.as_deref())?;
        let mut taken = match &request.records {
            None => from_product(folder, &commit, &settings, &places)?,
            Some(old) => from_old_host(folder, &commit, &settings, &places, old)?,
        };
        let schemas = evidence_schemas(folder, &commit, &settings, &taken.files)?;
        taken.files.extend(schemas);
        let (files, dropped): (Vec<Entry>, Vec<Entry>) = taken
            .files
            .into_iter()
            .partition(|file| !is_left_out(&file.path));
        check(&files)?;
        let mut hosts = Vec::new();
        if let Some(old) = &request.records {
            hosts.push(old_host(old)?);
        }
        hosts.push(remote()?);
        check_out(folder, &files, &hosts)?;
        no_pointers(folder, &files)?;
        let (commits, missing) = bring_named(folder, &remote, &files)?;
        let left_in_product = left_in_product(folder, &commit, &settings, &places, &files)?;
        // the settings and the profile are those of the default branch, whatever another branch says
        let of_records: Vec<String> = places
            .into_iter()
            .filter(|place| place != CANON_YAML && place != paths::PROJECT_FILE)
            .collect();
        let others = other_branches(folder, &commit, &files, &of_records)?;
        let imported = Folder {
            path: folder,
            commit: &commit,
            history: RECORDS_REF,
        };
        let moved = crate::migrate::move_files(request.canon, &imported, None)?;
        index_scenarios(repository, request.canon, folder, &commit)?;
        save(folder, "import", &commit, &taken.left)?;
        store.publish_new(repository, folder)?;
        let mut report = json!({
            "repository": repository.to_string(),
            "commit": commit,
            "revision": revision(folder)?,
            "files": files.len(),
            "notTaken": dropped.into_iter().map(|file| file.path).collect::<Vec<_>>(),
            "leftBranches": taken.left,
            "leftInProduct": left_in_product,
            "commits": commits,
            "missingCommits": missing,
        });
        if let Some(effects) = moved.effects {
            report["migrated"] = json!(effects);
        }
        if !moved.warnings.is_empty() {
            report["warnings"] = json!(moved.warnings);
        }
        if let Some(warning) = warning(&others) {
            report["warning"] = json!(warning);
        }
        report["otherBranches"] = others.iter().map(OtherBranch::report).collect();
        Ok(report)
    })
}

/// Make `folder` a clone of `remote` without files, `HEAD` at the product commit: that commit.
fn clone(
    folder: &Path,
    remote: &dyn Fn() -> Result<Remote, Failed>,
    wanted: Option<&str>,
) -> Result<String, StoreError> {
    let first = remote()?;
    init(folder, &first.url)?;
    code::fetch_refs(folder, &first, true, FIRST_FETCH)?;
    if let Some(branch) = code::default_branch(folder, &remote()?, FIRST_FETCH)? {
        code::set_default_branch(folder, &branch)?;
    }
    let commit = match wanted {
        Some(sha) if code::is_full_sha(sha) => sha.to_string(),
        Some(sha) => {
            return Err(invalid(
                "commit",
                format!("{sha:?} is not a full commit id, 40 characters of 0-9 and a-f"),
            ));
        }
        None => code::tip(folder)?
            .ok_or_else(|| invalid("commit", "is needed: the code host names no default branch"))?,
    };
    if !code::pin(folder, &commit)?
        && code::bring_all(folder, remote, &[&commit], FIRST_FETCH)?.is_empty()
    {
        return Err(invalid(
            "commit",
            format!("{commit} is not on the code host"),
        ));
    }
    Git::new(folder, ["update-ref", "--no-deref", "HEAD", &commit]).run()?;
    Ok(commit)
}

/// The text of the object `name`, `None` when there is none.
fn text(folder: &Path, name: &str) -> Result<Option<String>, StoreError> {
    let kind = Git::new(folder, ["cat-file", "-t", name]).answer()?;
    if kind.as_deref() != Some("blob") {
        return Ok(None);
    }
    let bytes = Git::new(folder, ["cat-file", "blob", name]).run()?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_not_text| invalid(name, "is not text"))
}

/// Whether the settings are those of a repository whose records are elsewhere.
pub(crate) fn records_elsewhere(settings: &str) -> Result<bool, StoreError> {
    let settings: serde_yaml::Value = serde_yaml::from_str(settings)
        .map_err(|cause| invalid(CANON_YAML, format!("is not YAML: {cause}")))?;
    Ok(!settings["remote"].is_null() || settings["storage"]["mode"].as_str() == Some("remote"))
}

/// The folders of [`STAYS_IN_PRODUCT`] outside `places` that `commit` has files in which are not among the `taken`, so that
/// an import says what it leaves.
fn left_in_product(
    folder: &Path,
    commit: &str,
    settings: &str,
    places: &[String],
    taken: &[Entry],
) -> Result<Vec<Value>, StoreError> {
    let taken: HashSet<&str> = taken.iter().map(|file| file.path.as_str()).collect();
    let settings: serde_yaml::Value = serde_yaml::from_str(settings)
        .map_err(|cause| invalid(CANON_YAML, format!("is not YAML: {cause}")))?;
    let mut left = Vec::new();
    for (setting, value) in paths::named_places(&settings) {
        let Some(path) = inside(value).filter(|path| {
            STAYS_IN_PRODUCT.contains(&setting)
                && !places.iter().any(|place| path.starts_with(place))
        }) else {
            continue;
        };
        let path = path.to_string_lossy().into_owned();
        let files = entries(folder, commit, std::slice::from_ref(&path))?
            .iter()
            .filter(|file| !taken.contains(file.path.as_str()))
            .count();
        if files > 0 {
            left.push(json!({"setting": setting, "path": path, "files": files}));
        }
    }
    Ok(left)
}

fn from_product(
    folder: &Path,
    commit: &str,
    settings: &str,
    places: &[String],
) -> Result<Taken, StoreError> {
    if records_elsewhere(settings)? {
        return Err(invalid(
            "commit",
            format!(
                "{commit} is in remote mode, so its records are not in it; name the old records repository with --records, or a commit from before the move"
            ),
        ));
    }
    let files = entries(folder, commit, places)?;
    if !files
        .iter()
        .any(|file| Path::new(&file.path).starts_with(paths::CANON_DIR))
    {
        return Err(invalid("commit", format!("{commit} has no .canon/ folder")));
    }
    Ok(Taken {
        files,
        left: Vec::new(),
    })
}

/// The schema files that the workflow definitions among `files` name and that are not among them. canon locks their bytes
/// with the definition, so without them it refuses every workflow command. A name that leads nowhere is left to
/// `canon workflows check`, which says where it is.
fn evidence_schemas(
    folder: &Path,
    commit: &str,
    settings: &str,
    files: &[Entry],
) -> Result<Vec<Entry>, StoreError> {
    let settings: serde_yaml::Value = serde_yaml::from_str(settings)
        .map_err(|cause| invalid(CANON_YAML, format!("is not YAML: {cause}")))?;
    let Some(root) = settings["workflows"]["root"].as_str().and_then(inside) else {
        return Ok(Vec::new());
    };
    let mut named = BTreeSet::new();
    for file in files {
        let path = Path::new(&file.path);
        if !path.starts_with(&root) || path.extension().is_none_or(|end| end != "yaml") {
            continue;
        }
        let definition = text(folder, &file.blob)?
            .and_then(|text| serde_yaml::from_str::<serde_yaml::Value>(&text).ok())
            .unwrap_or_default();
        for step in definition["steps"].as_sequence().into_iter().flatten() {
            for evidence in [&step["evidence"], &step["verify"]["evidence"]] {
                if let Some(schema) = evidence["schema"].as_str().and_then(inside) {
                    named.insert(schema.to_string_lossy().into_owned());
                }
            }
        }
    }
    for file in files {
        named.remove(&file.path);
    }
    if named.is_empty() {
        return Ok(Vec::new());
    }
    entries(folder, commit, &named.into_iter().collect::<Vec<_>>())
}

/// The settings of a repository in the old remote mode, as the server keeps them: without `remote:`, and with
/// `storage.mode: local`. Every other line stays.
fn server_settings(settings: &str) -> Result<String, StoreError> {
    let mut out = String::with_capacity(settings.len());
    let mut section = "";
    for line in settings.split_inclusive('\n') {
        if !line.starts_with([' ', '\t', '#', '\n', '\r', '-']) {
            section = line.split(':').next().unwrap_or_default();
        }
        match section {
            "remote" => {}
            "storage" if line.trim_start().starts_with("mode:") => {
                out.push_str(&line.replacen("remote", "local", 1));
            }
            _ => out.push_str(line),
        }
    }
    if records_elsewhere(&out)? {
        return Err(invalid(
            CANON_YAML,
            "has a `remote:` or `storage:` section in a form this command does not rewrite; write each key on its own line",
        ));
    }
    Ok(out)
}

/// Refuse an address that is none, or that has a user name or secret in it: it would be on a command line and in errors.
fn check_address(url: &str) -> Result<(), StoreError> {
    let problem = match url.split_once("://") {
        None => "is not an address such as `https://git.example.com/acme/widget.git`",
        Some((_, rest)) if rest.split('/').next().unwrap_or_default().contains('@') => {
            "has a user name or a secret in it; give them as files, with --records-username-file and --records-token-file"
        }
        Some(_) => return Ok(()),
    };
    Err(invalid("records", problem))
}

fn from_old_host(
    folder: &Path,
    commit: &str,
    settings: &str,
    places: &[String],
    old: &OldHost<'_>,
) -> Result<Taken, StoreError> {
    let host = old_host(old)?;
    let branches = format!("+refs/heads/*:{OLD_REFS}*");
    let fetch = [
        "fetch",
        "-q",
        "--no-tags",
        "--no-write-fetch-head",
        old.url,
        &branches,
    ];
    code::ask(folder, &host, &fetch, FIRST_FETCH)?;
    let default = code::default_branch(folder, &host, FIRST_FETCH)?
        .ok_or_else(|| invalid("records", format!("{} has no default branch", old.url)))?;
    let landed = format!("{OLD_REFS}{default}");
    let layout = text(folder, &format!("{landed}:{OLD_LAYOUT_FILE}"))?
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|layout| layout["layout"].as_u64());
    if layout != Some(OLD_LAYOUT) {
        return Err(invalid(
            "records",
            format!("{} is not a records repository of canon", old.url),
        ));
    }
    let left = left_behind(folder, &default, old.leave)?;

    let mut files: Vec<Entry> = entries(folder, &landed, &[])?
        .into_iter()
        .filter(|file| ![OLD_LAYOUT_FILE, ".gitignore"].contains(&file.path.as_str()))
        .map(|file| Entry {
            path: format!("{}/{}", paths::CANON_DIR, file.path),
            ..file
        })
        .collect();
    let settings = server_settings(settings)?;
    let outside: Vec<String> = places
        .iter()
        .filter(|place| *place != CANON_YAML && *place != paths::CANON_DIR)
        .cloned()
        .collect();
    if !outside.is_empty() {
        files.extend(entries(folder, commit, &outside)?);
    }
    let blob = Git::new(folder, ["hash-object", "-w", "--stdin"])
        .stdin(settings)
        .text()?;
    files.push(Entry {
        mode: "100644".to_string(),
        blob,
        path: CANON_YAML.to_string(),
    });
    for name in old_refs(folder)? {
        Git::new(folder, ["update-ref", "-d", &format!("{OLD_REFS}{name}")]).run()?;
    }
    Ok(Taken { files, left })
}

fn old_host(old: &OldHost<'_>) -> Result<Remote, StoreError> {
    let credential = old
        .credentials
        .as_ref()
        .map(|files| files.credential(""))
        .transpose()
        .map_err(unavailable)?;
    Ok(Remote {
        url: old.url.to_string(),
        credential,
    })
}

/// The branches of the old records repository.
fn old_refs(folder: &Path) -> Result<Vec<String>, StoreError> {
    let refs = Git::new(folder, ["for-each-ref", "--format=%(refname)", OLD_REFS]).text()?;
    Ok(refs
        .lines()
        .filter_map(|name| name.strip_prefix(OLD_REFS))
        .map(str::to_string)
        .collect())
}

/// The branches that hold files the default branch does not have in the same bytes. Each must be named in `leave`, or the
/// import would lose them in silence.
fn left_behind(folder: &Path, default: &str, leave: &[String]) -> Result<Vec<String>, StoreError> {
    let branches = old_refs(folder)?;
    if let Some(unknown) = leave.iter().find(|name| !branches.contains(name)) {
        return Err(invalid(
            "leave",
            format!("names {unknown}, which is not a branch of the old records repository"),
        ));
    }
    let landed = format!("{OLD_REFS}{default}");
    let changed = |range: &[&str]| -> Result<Option<Vec<String>>, StoreError> {
        let mut args = vec![
            "diff",
            "--name-only",
            "--no-renames",
            "--diff-filter=AMT",
            "-z",
        ];
        args.extend(range);
        Ok(Git::new(folder, args)
            .answer()?
            .map(|names| names.split_terminator('\0').map(str::to_string).collect()))
    };
    let (mut left, mut refused) = (Vec::new(), Vec::new());
    for branch in &branches {
        // the progress branches of the old layout never held records
        if branch == default || branch == "progress" || branch.starts_with("progress/") {
            continue;
        }
        let tip = format!("{OLD_REFS}{branch}");
        let mut files = changed(&[&landed, &tip])?
            .ok_or_else(|| unavailable(format!("the records branch {branch} cannot be read")))?;
        // without a common commit every file of the branch counts
        if let Some(since) = changed(&[&format!("{landed}...{tip}")])? {
            files.retain(|file| since.contains(file));
        }
        if files.is_empty() {
            continue;
        }
        let records = files
            .iter()
            .filter(|file| file.starts_with("ledger/"))
            .count();
        let line = format!("{branch} ({records} records, {} files)", files.len());
        if leave.contains(branch) {
            left.push(line);
        } else {
            refused.push(line);
        }
    }
    if refused.is_empty() {
        Ok(left)
    } else {
        Err(invalid(
            "records",
            format!(
                "would leave records behind on branches that never landed: {}; land or drop them on the old host first, or give one up with --leave <branch>",
                refused.join(", ")
            ),
        ))
    }
}

/// A branch of the product with records the import did not take.
struct OtherBranch {
    name: String,
    files: usize,
    /// The changes whose folder or records are among the files, as far as the names of the files say.
    changes: BTreeSet<String>,
}

impl OtherBranch {
    fn report(&self) -> Value {
        json!({"branch": self.name, "files": self.files, "changes": self.changes})
    }
}

/// How many branches the warning names; the answer's `otherBranches` has them all.
const NAMED: usize = 5;

/// The one line that says what `others` hold, `None` when there are none.
fn warning(others: &[OtherBranch]) -> Option<String> {
    if others.is_empty() {
        return None;
    }
    let mut named: Vec<String> = others
        .iter()
        .take(NAMED)
        .map(|other| format!("{} ({} files)", other.name, other.files))
        .collect();
    if others.len() > NAMED {
        named.push(format!("{} more", others.len() - NAMED));
    }
    Some(format!(
        "records on other branches were not taken: {}; merge what you need and import anew before anybody writes to the server, because an import never adds to a repository the server has",
        named.join(", ")
    ))
}

/// The branches of the product, as fetched, that hold records which the import did not take: files at `places`, where the
/// records of this repository are (`.canon/`, and a spec or workflow root outside it).
///
/// A file counts by its path and its bytes. One that `commit` or a commit before it had does not count, so a branch that is
/// merely behind is not named; neither does a record that lies in the archive on one side and in the ledger on the other.
///
/// At most four git calls whatever the number of branches, and no file is read: trees are compared, equal folders by their
/// id alone, and the history of `commit` is walked only when a branch differs.
fn other_branches(
    folder: &Path,
    commit: &str,
    files: &[Entry],
    places: &[String],
) -> Result<Vec<OtherBranch>, StoreError> {
    let refs = Git::new(
        folder,
        [
            "for-each-ref",
            "--format=%(objectname) %(refname:lstrip=3)",
            "refs/remotes/origin",
        ],
    )
    .text()?;
    let branches: Vec<(&str, &str)> = refs
        .lines()
        .filter_map(|line| line.split_once(' '))
        // the pointer to the default branch, which is in the list itself
        .filter(|(_, name)| *name != "HEAD")
        .collect();
    let mut asked = String::new();
    for tip in std::iter::once(commit).chain(branches.iter().map(|(tip, _)| *tip)) {
        asked.push_str(&format!("{tip}^{{tree}}\n"));
    }
    let trees = Git::new(
        folder,
        ["cat-file", "--batch-check=%(objecttype) %(objectname)"],
    )
    .stdin(asked)
    .text()?;
    // one line for each question
    let mut trees = trees.lines().map(|line| line.strip_prefix("tree "));
    let taken = trees
        .next()
        .flatten()
        .ok_or_else(|| unavailable(format!("the commit {commit} cannot be read")))?;
    let held: Vec<(&str, &str)> = branches
        .iter()
        .zip(trees)
        .filter_map(|((_, name), tree)| Some((*name, tree?)))
        .filter(|(_, tree)| *tree != taken)
        .collect();
    if held.is_empty() {
        return Ok(Vec::new());
    }

    let pairs: BTreeSet<&str> = held.iter().map(|(_, tree)| *tree).collect();
    let pairs: String = pairs
        .into_iter()
        .map(|tree| format!("{taken} {tree}\n"))
        .collect();
    // the pathspec of both comparisons
    let of_records: Vec<&str> = std::iter::once("--")
        .chain(places.iter().map(String::as_str))
        .collect();
    let compare = ["diff-tree", "--stdin", "-r"];
    let differ = Git::new(
        folder,
        compare
            .into_iter()
            .chain(RAW)
            .chain(of_records.iter().copied()),
    )
    .env("GIT_LITERAL_PATHSPECS", "1")
    .stdin(pairs)
    .run()?;
    let differ = String::from_utf8_lossy(&differ);
    let mut of_tree: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
    let mut wanted: HashSet<(&str, String)> = HashSet::new();
    for file in changed(&differ) {
        if is_left_out(file.path) || SERVER_ONLY.iter().any(|dir| file.path.starts_with(dir)) {
            continue;
        }
        let version = (file.blob, place(file.path));
        wanted.insert(version.clone());
        of_tree.entry(file.tree).or_default().push(version);
    }
    for file in files {
        wanted.remove(&(file.blob.as_str(), place(&file.path)));
    }
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    // every version the history had; of a merge, what it brought into its first parent
    let walk = [
        "log",
        "--full-history",
        "--diff-merges=first-parent",
        "--format=",
    ];
    let which = std::iter::once(commit).chain(of_records.iter().copied());
    let history = Git::new(folder, walk.into_iter().chain(RAW).chain(which))
        .env("GIT_LITERAL_PATHSPECS", "1")
        .run()?;
    let history = String::from_utf8_lossy(&history);
    for file in changed(&history) {
        wanted.remove(&(file.blob, place(file.path)));
    }

    Ok(held
        .into_iter()
        .filter_map(|(name, tree)| {
            let files: Vec<&str> = of_tree
                .get(tree)?
                .iter()
                .filter(|version| wanted.contains(*version))
                .map(|(_, path)| path.as_str())
                .collect();
            (!files.is_empty()).then(|| OtherBranch {
                name: name.to_string(),
                files: files.len(),
                changes: files
                    .iter()
                    .filter_map(|path| path.strip_prefix(paths::CANON_DIR)?.strip_prefix('/'))
                    .filter_map(change_of)
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect())
}

/// How git is asked for the files that are new or have other bytes, for [`changed`].
const RAW: [&str; 5] = [
    "--raw",
    "--no-abbrev",
    "--no-renames",
    "--diff-filter=AMT",
    "-z",
];

/// One file of a comparison.
struct Changed<'a> {
    /// The second tree of the pair it was found in; empty in a history.
    tree: &'a str,
    blob: &'a str,
    path: &'a str,
}

/// What git says to [`RAW`]: `:<mode> <mode> <blob> <blob> <letter>`, NUL, the path, NUL. `diff-tree --stdin` puts a line with
/// the two trees before the files of each pair.
fn changed(said: &str) -> Vec<Changed<'_>> {
    let mut found = Vec::new();
    let mut tree = "";
    let mut parts = said.split('\0');
    while let Some(part) = parts.next() {
        for line in part.lines() {
            if let Some(facts) = line.strip_prefix(':') {
                found.push(Changed {
                    tree,
                    blob: facts.split(' ').nth(3).unwrap_or_default(),
                    path: parts.next().unwrap_or_default(),
                });
            } else if let Some((_, second)) = line.split_once(' ') {
                tree = second;
            }
        }
    }
    found
}

/// Where a file counts as lying: canon moves a record to the archive when a newer version takes its place, so both places
/// are one.
fn place(path: &str) -> String {
    match path.strip_prefix(".canon/archive/") {
        Some(record) => format!(".canon/ledger/{record}"),
        None => path.to_string(),
    }
}

/// The change that the name of a file below `.canon/` says, by the rule of [`canon_model::layout`].
fn change_of(path: &str) -> Option<&str> {
    if let Some(rest) = path.strip_prefix("changes/") {
        return rest.split_once('/').map(|(change, _)| change);
    }
    let (kind, name) = path.strip_prefix("ledger/kind=")?.split_once('/')?;
    // a review and a finding lie one folder deeper
    let name = name.rsplit('/').next()?;
    let mut parts = name.split('_');
    match kind {
        "change" | "change_state" | "finding" => parts.next(),
        // `<project>_change_<change>`; the other reviews name a scenario
        "review" => (parts.nth(1)? == "change").then(|| parts.next())?,
        _ => None,
    }
}

/// Only plain files whose names git can be given one per line.
pub(crate) fn check(files: &[Entry]) -> Result<(), StoreError> {
    match files
        .iter()
        .find(|file| !file.mode.starts_with("100") || file.path.contains('\n'))
    {
        Some(file) => Err(invalid(
            &file.path,
            "is not a plain file; a records folder holds no link and no submodule",
        )),
        None => Ok(()),
    }
}

/// Write `files` to the disk, those in git LFS from the first of `hosts` that has them, and compare every hash.
pub(crate) fn check_out(
    folder: &Path,
    files: &[Entry],
    hosts: &[Remote],
) -> Result<(), StoreError> {
    let mut index = String::new();
    for file in files {
        index.push_str(&format!("{} {}\t{}\0", file.mode, file.blob, file.path));
    }
    history(folder, &["update-index", "-z", "--index-info"])
        .stdin(index)
        .run()?;
    let tree = history(folder, &["write-tree"]).text()?;
    let mut missing = Ok(Vec::new());
    for host in hosts {
        missing = lfs::bring(folder, host, &tree, FIRST_FETCH);
        if missing.as_ref().is_ok_and(Vec::is_empty) {
            break;
        }
    }
    let missing = missing?;
    if !missing.is_empty() {
        return Err(invalid(
            "commit",
            format!(
                "names {} in git LFS that the git host does not have: {}; push them there with `git lfs push --all <remote>` from a checkout that has them, and import again",
                if missing.len() == 1 {
                    "a file"
                } else {
                    "files"
                },
                missing.join(", ")
            ),
        ));
    }
    history(folder, &["read-tree", "--reset", "-u", &tree]).run()?;
    unchanged(folder, folder, files)
}

/// The folder of a repository that is not in the store yet, for the one run of canon it needs before.
struct Unfinished {
    folder: PathBuf,
    commit: String,
}

impl Records for Unfinished {
    fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
        Ok(Vec::new())
    }

    fn read(
        &self,
        _repository: &Repository,
        commit: &str,
        run: &mut dyn FnMut(&Folder<'_>),
    ) -> Result<u64, StoreError> {
        run(&Folder {
            path: &self.folder,
            commit,
            history: RECORDS_REF,
        });
        Ok(0)
    }

    /// Nothing is taken back: a failure removes the whole folder.
    fn write(
        &self,
        _repository: &Repository,
        commit: &str,
        _writer: &Writer<'_>,
        _operation: &str,
        _files: &[Placed],
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError> {
        run(&Folder {
            path: &self.folder,
            commit,
            history: RECORDS_REF,
        });
        Ok(0)
    }
}

impl Commits for Unfinished {
    fn ensure(&self, _repository: &Repository, _sha: &str) -> Result<Found, StoreError> {
        Ok(Found::Found)
    }

    fn refresh(&self, _repository: &Repository) -> Result<(), StoreError> {
        Ok(())
    }

    fn tip(&self, _repository: &Repository) -> Result<Option<String>, StoreError> {
        Ok(Some(self.commit.clone()))
    }

    // nothing is fetched while a repository is moved in
    fn on_fetch(&self, _works: &Arc<Works>) {}
}

/// Build the scenario index with `canon inventory sync`, run as every operation of the server is.
pub(crate) fn index_scenarios(
    repository: &Repository,
    canon: &Path,
    folder: &Path,
    commit: &str,
) -> Result<(), StoreError> {
    let unfinished = Arc::new(Unfinished {
        folder: folder.to_path_buf(),
        commit: commit.to_string(),
    });
    let operations = Operations::new(
        Arc::<Unfinished>::clone(&unfinished),
        unfinished,
        canon.to_path_buf(),
        crate::VERSION,
    );
    let server = Caller {
        kind: Kind::Agent,
        name: SERVER.to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: true,
        ci: None,
    };
    let answer = operations
        .call(Invocation {
            repository,
            operation: "inventory.sync",
            input: Map::new(),
            commit: None,
            caller: &server,
            acting: Acting::Agent {
                actor: Some(SERVER),
                session: None,
                session_origin: None,
                role: Some("orchestrator"),
            },
            key: None,
            files: Vec::new(),
            output: Output::Text,
        })
        .map_err(|refusal| {
            unavailable(format!(
                "the scenario index cannot be built: {}",
                refusal.message()
            ))
        })?;
    if answer.run.exit == 0 {
        Ok(())
    } else {
        Err(invalid(
            "commit",
            format!(
                "`canon inventory sync` cannot index its scenarios: {}",
                answer.run.stderr.trim()
            ),
        ))
    }
}

/// Make the folder as it is the first commit of the history.
pub(crate) fn save(
    folder: &Path,
    operation: &str,
    commit: &str,
    left: &[String],
) -> Result<(), StoreError> {
    let tree = folder_tree(folder)?;
    let mut trailers = vec![("Canon-Operation", operation), ("Canon-Code", commit)];
    trailers.extend(
        left.iter()
            .map(|branch| ("Canon-Left-Branch", branch.as_str())),
    );
    let note = Note {
        subject: operation,
        writer: Writer {
            token: SERVER,
            actor: "",
            session: "",
            call: "",
        },
        trailers: &trailers,
    };
    commit_tree(folder, &tree, commit, 1, &note)
}

/// Refuse when a file of `files` below `dir` does not have its hash.
pub(crate) fn unchanged(folder: &Path, dir: &Path, files: &[Entry]) -> Result<(), StoreError> {
    let wrong = differing(folder, dir, files)?;
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(unavailable(format!(
            "{} of {} files do not have the bytes they had: {}",
            wrong.len(),
            files.len(),
            wrong.join(", ")
        )))
    }
}

/// Refuse stored evidence that is a pointer into git LFS while no attribute of the records says so: git would never put the
/// file in its place.
fn no_pointers(folder: &Path, files: &[Entry]) -> Result<(), StoreError> {
    for file in files
        .iter()
        .filter(|file| file.path.starts_with(paths::ARTIFACTS_SHA256_DIR))
    {
        let path = folder.join(&file.path);
        if lfs::is_pointer(&path)? {
            return Err(invalid(
                &file.path,
                "is a git LFS pointer, and `.canon/artifacts/.gitattributes` does not say that its folder is in git LFS; add the line `sha256/* filter=lfs diff=lfs merge=lfs -text` there, commit it, and import that commit",
            ));
        }
    }
    Ok(())
}

/// The commits `files` name, each with a file that names it. The flag: whether the field it stands in always holds a
/// commit; any other text with 40 hex characters may be a commit or something else.
fn named(folder: &Path, files: &[Entry]) -> Result<BTreeMap<String, (String, bool)>, StoreError> {
    fn note(found: &mut BTreeMap<String, (String, bool)>, text: &str, path: &str, sure: bool) {
        for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
            if code::is_full_sha(word) {
                let held = found
                    .entry(word.to_string())
                    .or_insert_with(|| (path.to_string(), sure));
                held.1 |= sure;
            }
        }
    }
    fn walk(found: &mut BTreeMap<String, (String, bool)>, value: &Value, key: &str, path: &str) {
        match value {
            Value::String(text) => {
                let sure =
                    key == "sha" || key.ends_with("_sha") || matches!(key, "pin" | "introduced_by");
                note(found, text, path, sure);
            }
            Value::Array(items) => {
                for item in items {
                    walk(found, item, key, path);
                }
            }
            Value::Object(fields) => {
                // the id of a code tree is computed and never an object of the product
                for (key, value) in fields.iter().filter(|(key, _)| !key.ends_with("code_tree")) {
                    walk(found, value, key, path);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
    let mut found = BTreeMap::new();
    for file in files {
        if file.path.starts_with(paths::ARTIFACTS_SHA256_DIR) {
            continue;
        }
        let path = folder.join(&file.path);
        let bytes = at("read", &path, fs::read(&path))?;
        if file.path.ends_with(".jsonl") {
            // an evidence file: a record on each line
            let lines = serde_json::Deserializer::from_slice(&bytes).into_iter::<Value>();
            for record in lines.map_while(Result::ok) {
                walk(&mut found, &record, "", &file.path);
            }
            continue;
        }
        match serde_json::from_slice(&bytes) {
            Ok(value) => walk(&mut found, &value, "", &file.path),
            // a brief, a feature file, a settings file
            Err(_) => note(
                &mut found,
                &String::from_utf8_lossy(&bytes),
                &file.path,
                false,
            ),
        }
    }
    Ok(found)
}

/// Fetch and pin the commits `files` name: how many there are now, and those the host does not have.
fn bring_named(
    folder: &Path,
    remote: &dyn Fn() -> Result<Remote, Failed>,
    files: &[Entry],
) -> Result<(usize, Vec<Value>), StoreError> {
    let named = named(folder, files)?;
    let names: Vec<&str> = named.keys().map(String::as_str).collect();
    let mut there = code::pin_all(folder, &names)?;
    let away: Vec<&str> = names
        .into_iter()
        .filter(|name| !there.contains(name))
        .collect();
    there.extend(code::bring_all(folder, remote, &away, FIRST_FETCH)?);
    let missing = named
        .iter()
        .filter(|(name, (_, sure))| *sure && !there.contains(name.as_str()))
        .map(|(name, (path, _))| json!({"commit": name, "namedBy": path}))
        .collect();
    Ok((there.len(), missing))
}

/// Write the records of `repository` to `out`, a folder that is not there or empty: what was written.
///
/// # Errors
/// [`StoreError::NotFound`]; [`StoreError::Invalid`] when `out` holds something; [`StoreError::Unavailable`] when a file
/// cannot be written or does not have its hash.
pub fn export(store: &Store, repository: &Repository, out: &Path) -> Result<Value, StoreError> {
    let folder = store.folder(repository)?;
    let out = at("resolve", out, std::path::absolute(out))?;
    at("make", &out, fs::create_dir_all(&out))?;
    if at("list", &out, fs::read_dir(&out))?.next().is_some() {
        return Err(invalid("out", format!("{} is not empty", out.display())));
    }
    let tip = records_tip(&folder)?;
    let files: Vec<Entry> = entries(&folder, &tip, &[])?
        .into_iter()
        .filter(|file| !SERVER_ONLY.iter().any(|dir| file.path.starts_with(dir)))
        .collect();
    let index = folder.join(format!(".git/canon-export-{}.index", std::process::id()));
    let mut names = String::new();
    for file in &files {
        names.push_str(&file.path);
        names.push('\0');
    }
    let prefix = format!("--prefix={}/", out.display());
    let written = Git::new(&folder, ["read-tree", &tip])
        .env("GIT_INDEX_FILE", &index)
        .run()
        .and_then(|_quiet| {
            Git::new(&folder, ["checkout-index", "-z", "--stdin", &prefix])
                .env("GIT_INDEX_FILE", &index)
                .stdin(names)
                .run()
        });
    // it is a cache of its own; one that stays is never read
    drop(fs::remove_file(&index));
    written?;
    unchanged(&folder, &out, &files)?;
    // the folder is for a checkout: git must not write other line ends into the evidence files
    let attributes = out.join(paths::RECORD_ATTRIBUTES_FILE);
    let held = if at("read", &attributes, attributes.try_exists())? {
        at("read", &attributes, fs::read_to_string(&attributes))?
    } else {
        String::new()
    };
    if let Some(text) = paths::with_record_attributes(&held) {
        at("write", &attributes, fs::write(&attributes, text))?;
    }
    let progress = store.exclusive(repository, |folder| {
        copy_progress(&folder.join(paths::CANON_DIR), &out.join(paths::CANON_DIR))
    })?;
    let mut missing = Vec::new();
    for (path, _) in lfs::of_tree(&folder, &tip)? {
        if lfs::is_pointer(&out.join(&path))? {
            missing.push(path);
        }
    }
    Ok(json!({
        "repository": repository.to_string(),
        "out": out.display().to_string(),
        "records": tip,
        "files": files.len(),
        "missingFiles": missing,
        "progress": progress,
    }))
}

/// Copy the progress database from one folder to another, with what SQLite keeps beside it: whether there is one. No canon
/// process may have it open.
pub(crate) fn copy_progress(from: &Path, to: &Path) -> Result<bool, StoreError> {
    let mut copied = false;
    for name in ["progress.db", "progress.db-wal", "progress.db-journal"] {
        let source = from.join(name);
        if at("read", &source, source.try_exists())? {
            at("copy", &source, fs::copy(&source, to.join(name)))?;
            copied = true;
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_in_the_address_of_the_old_host_is_refused_and_not_repeated() {
        check_address("https://git.example.com/acme/widget.git").unwrap();
        for url in [
            "https://reader:s3cret@git.example.com/a.git",
            "--upload-pack=x",
        ] {
            let refused = check_address(url).unwrap_err().to_string();
            assert!(!refused.contains("s3cret"), "{refused}");
        }
    }

    #[test]
    fn the_settings_of_the_old_remote_mode_lose_the_pointer_and_nothing_else() {
        let old = "# ours\nstorage:\n  mode: remote # was local\n  attachments: git\nremote:\n  url: https://canon.example.com\n  git: https://git.example.com\n\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\n";
        assert_eq!(
            server_settings(old).unwrap(),
            "# ours\nstorage:\n  mode: local # was local\n  attachments: git\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\n"
        );
        server_settings("storage: {mode: remote}\n").unwrap_err();
    }

    /// The worst shape: every record in one folder, and no two branches with the same one.
    #[test]
    fn a_hundred_branches_beside_eighty_thousand_records_are_compared_in_seconds() {
        const RECORDS: usize = 80_000;
        const BRANCHES: usize = 100;
        const COMMITS: usize = 2_000;
        let head = |branch: &str| {
            format!(
                "commit refs/remotes/origin/{branch}\ncommitter a <a@example.com> 0 +0000\ndata 0\n"
            )
        };
        let file = |path: &str, text: &str| {
            format!("M 100644 inline {path}\ndata {}\n{text}\n", text.len())
        };
        let record = |change: &str, n: usize| {
            file(
                &format!(".canon/ledger/kind=finding/{change}_1_{n}_{n:08x}.json"),
                &format!("{{\"seq\":{n}}}"),
            )
        };
        let mut stream = head("main");
        for n in 0..RECORDS {
            stream.push_str(&record("landed", n));
        }
        for n in 0..COMMITS {
            stream.push_str(&head("main"));
            stream.push_str(&file("src/lib.rs", &n.to_string()));
        }
        for n in 0..BRANCHES {
            stream.push_str(&head(&format!("work-{n:03}")));
            stream.push_str("from refs/remotes/origin/main\n");
            stream.push_str(&record(&format!("work-{n}"), n));
        }
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "https://git.example.com/acme/widget.git").unwrap();
        Git::new(dir.path(), ["fast-import", "--quiet"])
            .stdin(stream)
            .run()
            .unwrap();
        let commit = Git::new(dir.path(), ["rev-parse", "refs/remotes/origin/main"])
            .text()
            .unwrap();
        let files = entries(dir.path(), &commit, &[paths::CANON_DIR.to_string()]).unwrap();
        assert_eq!(files.len(), RECORDS);

        let start = std::time::Instant::now();
        let places = [paths::CANON_DIR.to_string()];
        let others = other_branches(dir.path(), &commit, &files, &places).unwrap();
        let took = start.elapsed();
        println!("{BRANCHES} branches beside {RECORDS} records and {COMMITS} commits: {took:?}");
        assert_eq!(others.len(), BRANCHES);
        assert_eq!(
            others[7].report(),
            json!({"branch": "work-007", "files": 1, "changes": ["work-7"]})
        );
        assert!(warning(&others).unwrap().contains("95 more"));
        assert!(took.as_secs() < 60, "{took:?}");
    }
}
