//! Remote mode (0.51, brief `canon-0-51-remote-mode`): the records live in a records repository of a canon server's
//! Forgejo, and `.canon/` is its local copy.
//!
//! - [`credentials`]: the credentials canon keeps per server, in the user's configuration directory;
//! - [`server`]: the canon server's `atip/2` HTTP operations;
//! - [`choose`]: which product branch a command works for;
//! - [`copy`]: the local copy (`.canon/.git`): made on first use, fetched; [`access`] puts it on the branch's records;
//! - [`write`]: one records commit per write, pushed before the command answers; [`works`]: which work a record is about,
//!   so a rejected push is judged again only when it has to be;
//! - [`ops`]: the `remote` singleton's operations;
//! - [`land`], [`sync`], [`enable`]: the moves between the product repository and the records repository;
//! - [`checks`]: the three checks `gate check` adds in remote mode.
//!
//! This module resolves what every part needs: the settings, the product repository and branch, and which leaves are
//! record writes ([`CLASSES`]).

pub mod access;
pub mod checks;
pub mod choose;
pub mod copy;
pub mod credentials;
pub mod enable;
#[cfg(feature = "remote-fake")]
pub mod fake;
pub mod journal;
pub mod land;
pub mod ops;
pub mod server;
pub mod sync;
pub mod works;
pub mod write;

use std::path::{Path, PathBuf};

use canon_model::remote;
use canon_store::git::GitCall;
use canon_store::storage::RemoteConfig;

use crate::cli_error::{refused, CliError};

/// How a leaf whose effect is not `read` behaves in remote mode. Every such leaf of [`crate::schema::META`] is in
/// [`CLASSES`] (`tests/remote_classes.rs` fails on one that is not), so a new writer is judged when it is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Writes tracked records under `.canon/`: one records commit, pushed ([`write`]).
    Record,
    /// Writes only the local SQLite, the derived folders or a file outside the repository: unchanged by remote mode.
    Local,
    /// Rewrites or deletes `.canon/` as a whole: `REMOTE_OPERATION_UNSUPPORTED` in remote mode.
    Unsupported,
    /// Writes product files (`canon.yaml`, `.gitignore`, skill files), never records: unchanged by remote mode.
    Product,
    /// A `remote` operation: it does its own git and server work.
    Remote,
}

const RECORDS: &str = "appends or rewrites tracked records under .canon/";

/// Every leaf that writes, and its class in remote mode, with the reason.
pub const CLASSES: &[(&str, Class, &str)] = &[
    ("artifacts prune", Class::Unsupported, "deletes local blobs of .canon/ as a whole"),
    ("artifacts store", Class::Record, "writes blobs into the tracked artifact store"),
    ("briefs approve", Class::Record, RECORDS),
    ("briefs attribute", Class::Record, "appends an author record to the change's authors.jsonl, a record file under .canon/"),
    ("changes create", Class::Record, RECORDS),
    ("changes defer", Class::Record, RECORDS),
    ("changes drop", Class::Record, RECORDS),
    ("changes reopen", Class::Record, RECORDS),
    ("context-packs create", Class::Record, RECORDS),
    ("dashboard", Class::Local, "serves pages from the copy; the one brief a page approves is a records write it opens and seals itself (`dashboard_briefs::approve`)"),
    ("demo-init", Class::Local, "scaffolds a throwaway demo repository of its own"),
    ("demo-review", Class::Local, "writes into the throwaway demo repository"),
    ("divergences accept", Class::Record, RECORDS),
    ("divergences add", Class::Record, RECORDS),
    ("divergences defer", Class::Record, RECORDS),
    ("divergences resolve", Class::Record, RECORDS),
    ("evidence add", Class::Record, RECORDS),
    ("evidence add-all", Class::Record, RECORDS),
    ("evidence audit", Class::Record, RECORDS),
    ("export", Class::Local, "writes the --output file and the local access audit"),
    ("features create", Class::Record, RECORDS),
    ("findings close", Class::Record, RECORDS),
    ("findings create", Class::Record, RECORDS),
    ("findings settle", Class::Record, RECORDS),
    ("workflows lock", Class::Product, "appends to .canon/workflows.lock, committed with the definitions in the product repository"),
    ("workflows done", Class::Record, RECORDS),
    ("workflows skip", Class::Record, RECORDS),
    ("workflows judge", Class::Record, RECORDS),
    ("workflows verify", Class::Record, RECORDS),
    ("workflows waive", Class::Record, RECORDS),
    ("workflows retire", Class::Record, RECORDS),
    ("gate install-hooks", Class::Record, "writes the tracked .canon/pre-commit.sh (the git hook itself is the product's)"),
    ("gate promote", Class::Record, RECORDS),
    ("ingest-plans", Class::Record, RECORDS),
    ("ingest-records", Class::Record, RECORDS),
    ("init", Class::Product, "writes canon.yaml, .gitignore and the skill files"),
    ("inventory sync", Class::Local, "rewrites the derived scenario index, which the records repository ignores"),
    ("ledger compact", Class::Unsupported, "moves ledger files into the archive as a whole"),
    ("migrate", Class::Unsupported, "rewrites .canon/ as a whole; only its progress store step runs in remote mode"),
    ("migrate-revert", Class::Unsupported, "restores .canon/ as a whole"),
    ("plugins sync", Class::Record, RECORDS),
    ("policy approve", Class::Record, RECORDS),
    ("prompts create", Class::Record, RECORDS),
    ("purge", Class::Unsupported, "deletes records"),
    ("remote archive", Class::Remote, "asks the server to make the records repository read-only"),
    ("remote disable", Class::Remote, "moves the records back into the product repository"),
    ("remote enable", Class::Remote, "moves the records to the server"),
    ("remote exchange", Class::Remote, "stores a token the server made"),
    ("remote land", Class::Remote, "writes the land commit of the records default branch"),
    ("remote login", Class::Remote, "stores a credential"),
    ("remote logout", Class::Remote, "removes a credential"),
    ("remote publish", Class::Remote, "commits and pushes the drafts of the copy"),
    ("remote sync", Class::Remote, "makes and updates the records branch"),
    ("report build", Class::Local, "writes a derived report"),
    ("report snapshot", Class::Local, "writes the derived dashboard snapshot"),
    ("reviews brief", Class::Record, RECORDS),
    ("reviews change", Class::Record, RECORDS),
    ("reviews scenario", Class::Record, RECORDS),
    ("runs create", Class::Local, "writes a run to the local progress database"),
    ("runs end", Class::Local, "ends a run in the local progress database"),
    ("scenarios create", Class::Record, RECORDS),
    ("scenarios retire", Class::Record, RECORDS),
    ("scenarios supersede", Class::Record, RECORDS),
    ("skills-install", Class::Product, "writes the skill files of the product repository"),
    ("strategies promote", Class::Record, RECORDS),
    ("strategies rollback", Class::Record, RECORDS),
    ("subjects adopt", Class::Record, RECORDS),
    ("subjects create", Class::Record, RECORDS),
    ("subjects move", Class::Record, RECORDS),
    ("subjects unadopt", Class::Record, RECORDS),
    ("tasks done", Class::Record, "flips a task checkbox in a tracked plan file and records its evidence"),
];

/// The reads that take `--branch` beside `gate check`, which declares its own: `status`, and the one read someone decides on.
pub const NAMES_BRANCH: &[&str] = &["briefs get", "status"];

/// `root` with `--branch` on every records write and on the reads of [`NAMES_BRANCH`]: added where the command tree is made,
/// so a new writer takes it without declaring it. The branch is settled before the command runs ([`write::begin_for_call`]),
/// so no handler reads it.
pub fn with_branch_argument(root: clap::Command) -> clap::Command {
    fn walk(node: clap::Command, path: &str) -> clap::Command {
        let help = if class_of(path) == Some(Class::Record) {
            "In remote mode, the product branch whose records branch takes the record (default: the checked-out branch when it fits, else the only branch that has the change's unmerged records and, for a verdict on code, the judged commit)"
        } else if NAMES_BRANCH.contains(&path) {
            "In remote mode, the product branch whose records to read (default: the checked-out branch, else the only one that fits)"
        } else {
            return node.mut_subcommands(|sub| {
                let path = format!("{path} {}", sub.get_name())
                    .trim_start()
                    .to_string();
                walk(sub, &path)
            });
        };
        node.arg(
            clap::Arg::new("branch")
                .long("branch")
                .value_name("REF")
                .help(help),
        )
    }
    walk(root, "")
}

/// What the catalog adds to the `effectNote` of every records write.
pub const PUSH_NOTE: &str = "in remote mode (`storage.mode: remote`) the write is one records commit, pushed to the canon server's records repository before the command answers";

/// The class of the leaf `command`, `None` for a leaf that reads.
pub fn class_of(command: &str) -> Option<Class> {
    CLASSES
        .iter()
        .find(|(path, ..)| *path == command)
        .map(|(_, class, _)| *class)
}

/// The leaves of [`crate::schema::META`] whose effect is not `read` and that [`CLASSES`] does not judge.
pub fn unclassified() -> Vec<&'static str> {
    crate::schema::META
        .iter()
        .filter(|row| row.effect != crate::schema::Effect::Read && class_of(row.path).is_none())
        .map(|row| row.path)
        .collect()
}

/// The internal variable a records write sets for the children that make its files: the parent holds the write lock and the
/// one records commit, so a child writes its files and pushes nothing. Its value is what the child puts where the answer
/// names the commit ([`write::answer_mark`]), empty for an element of a batch.
pub const CHILD_ENV: &str = "CANON_REMOTE_CHILD";

/// Whether this process makes the files of a records write its parent sends.
pub fn child() -> bool {
    std::env::var_os(CHILD_ENV).is_some()
}

/// The remote settings of the repository rooted at `root`: `None` in local mode.
///
/// # Errors
/// What reading `canon.yaml` refuses with.
pub fn settings(root: &Path) -> Result<Option<RemoteConfig>, CliError> {
    let storage = crate::stores::read_storage(&root.join("canon.yaml"))
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    Ok(storage.remote)
}

/// The settings of a command that works only in remote mode.
///
/// # Errors
/// `REMOTE_MODE_REQUIRED` in local mode.
pub fn require(root: &Path) -> Result<RemoteConfig, CliError> {
    settings(root)?.ok_or_else(|| {
        refused(
            "REMOTE_MODE_REQUIRED",
            "this repository is in local mode: canon.yaml has no `storage.mode: remote`",
        )
    })
}

/// A product repository on GitHub: its owner and name, lowercased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Product {
    pub owner: String,
    pub name: String,
}

impl Product {
    /// The records repository's id in the server's operations, `<owner>:<name>`.
    pub fn id(&self) -> String {
        remote::repository_id(&self.owner, &self.name)
    }

    /// `<owner>/<name>`.
    pub fn path(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// The owner and name of a GitHub repository URL or `github.com/<owner>/<name>` (`https://`, `ssh://`, scp-like
/// `git@github.com:`, with or without `.git`).
pub fn parse_github(text: &str) -> Option<Product> {
    let text = text.trim();
    let rest = text
        .strip_prefix("https://github.com/")
        .or_else(|| text.strip_prefix("http://github.com/"))
        .or_else(|| text.strip_prefix("ssh://git@github.com/"))
        .or_else(|| text.strip_prefix("git@github.com:"))
        .or_else(|| text.strip_prefix("github.com/"))?;
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let (owner, name) = rest.split_once('/')?;
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(name)).then(|| Product {
        owner: owner.to_ascii_lowercase(),
        name: name.to_ascii_lowercase(),
    })
}

/// The URL of `origin` in the product repository at `root`, as configured, when it has one: the name of the repository, before an
/// `insteadOf` rule points git elsewhere (a mirror, ssh).
pub fn origin_url(root: &Path) -> Option<String> {
    GitCall::new(root)
        .args(["config", "--get", "remote.origin.url"])
        .run()
        .ok()
        .map(|output| output.stdout_trimmed())
        .filter(|url| !url.is_empty())
}

/// The product repository: `remote.product` when set (or `given`), else `origin`.
///
/// # Errors
/// `REMOTE_FORGE_UNSUPPORTED` when it is not a GitHub repository.
pub fn product(root: &Path, given: Option<&str>) -> Result<Product, CliError> {
    let named = given.map(str::to_string).or_else(|| origin_url(root));
    let Some(named) = named else {
        return Err(refused(
            "REMOTE_FORGE_UNSUPPORTED",
            "the product repository has no `origin` and canon.yaml no `remote.product`",
        ));
    };
    // The name is not repeated: an `origin` URL can carry a credential.
    parse_github(&named).ok_or_else(|| refused("REMOTE_FORGE_UNSUPPORTED", "the product repository (its `origin`, or canon.yaml `remote.product`) is not a github.com repository"))
}

/// The commit `rev` names in the product repository, a full sha.
pub fn product_rev(root: &Path, rev: &str) -> Option<String> {
    GitCall::new(root)
        .args([
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ])
        .run()
        .ok()
        .map(|output| output.stdout_trimmed())
        .filter(|sha| !sha.is_empty())
}

/// The branch HEAD points at in the product repository, `None` when it is detached.
pub fn current_branch(root: &Path) -> Option<String> {
    GitCall::new(root)
        .args(["symbolic-ref", "--quiet", "--short", "HEAD"])
        .run()
        .ok()
        .map(|output| output.stdout_trimmed())
        .filter(|branch| !branch.is_empty())
}

/// The branch a GitHub Actions job names: `GITHUB_HEAD_REF`, then `GITHUB_REF_NAME`.
pub fn ci_branch() -> Option<String> {
    ["GITHUB_HEAD_REF", "GITHUB_REF_NAME"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}

/// The product branch the call and the work tree name: `explicit` (`--branch`), the branch HEAD points at, and with
/// `--from-ci` on a detached HEAD the job's.
pub fn product_branch(root: &Path, explicit: Option<&str>, from_ci: bool) -> Option<String> {
    explicit
        .filter(|branch| !branch.is_empty())
        .map(str::to_string)
        .or_else(|| current_branch(root))
        .or_else(|| from_ci.then(ci_branch).flatten())
}

/// The refusal of a records write from `branch` when the product's default branch is `default`.
pub fn branch_refusal(branch: &str, default: &str) -> Option<CliError> {
    if remote::reserved_branch(branch) {
        return Some(refused("REMOTE_BRANCH_DENIED", format!("`{branch}` is a name remote mode reserves (`progress`, `progress/…`, `{}`, `{}`): canon writes no records from it", remote::ENABLE_BRANCH, remote::DISABLE_BRANCH)).reason("RESERVED"));
    }
    (branch == default).then(|| refused("REMOTE_BRANCH_DENIED", format!("`{branch}` is the product's default branch: its records change only by `canon remote land`")).reason("DEFAULT_BRANCH"))
}

/// The files the product tree at `root` tracks under `.canon/`.
pub fn tracked_canon_files(root: &Path) -> Vec<String> {
    GitCall::new(root)
        .args(["ls-files", "-z", "--", ".canon"])
        .tree_listing()
        .run()
        .map_or_default(|output| {
            output
                .stdout
                .split(|byte| *byte == 0)
                .filter(|name| !name.is_empty())
                .map(|name| String::from_utf8_lossy(name).into_owned())
                .collect()
        })
}

/// `REMOTE_TREE_CONFLICT` when the product tree at `root` still tracks files under `.canon/`.
pub fn tree_refusal(root: &Path) -> Option<CliError> {
    let tracked = tracked_canon_files(root);
    (!tracked.is_empty()).then(|| {
        refused("REMOTE_TREE_CONFLICT", format!("the checked-out product tree tracks {} file(s) under .canon/ (first: {})", tracked.len(), tracked[0]))
            .hint(atip::Hint::text("check out the default branch and pull it, or merge it into this branch and run `canon remote sync --adopt <the branch's last commit>`"))
    })
}

/// `.canon/` of the product repository at `root`: the local copy's work tree.
pub fn copy_dir(root: &Path) -> PathBuf {
    root.join(".canon")
}

/// `path` as git takes a repository to fetch from in another directory: absolute, so a relative `--repo` names the same
/// repository from inside the copy.
pub fn fetch_source(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

/// `STORAGE_MIGRATION_REQUIRED` (or `STORAGE_FILE_CONFLICT`) when the work folder still holds the progress database
/// under its earlier name: no copy is made or fetched past it, so `remote publish` never sends the old file.
pub fn progress_db_refusal(root: &Path) -> Option<CliError> {
    crate::progress_db::require_current(root).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_github_spelling_names_the_same_repository() {
        let widget = Some(Product {
            owner: "acme".into(),
            name: "widget".into(),
        });
        for url in [
            "https://github.com/Acme/Widget.git",
            "git@github.com:acme/widget.git",
            "ssh://git@github.com/acme/widget",
            "github.com/acme/widget",
            "https://github.com/acme/widget/",
        ] {
            assert_eq!(parse_github(url), widget, "{url}");
        }
        assert_eq!(parse_github("https://gitlab.com/acme/widget"), None);
    }
}
