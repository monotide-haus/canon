//! `canon migrate [--commit --plan-digest D] [--repo <dir>]` (0.17 D6; preview and commit 0.28 D6): moves a repo set
//! up by canon 0.16 or earlier onto the 0.17 layout, in one idempotent
//! command. The bare run prints the plan and its `planDigest` and writes
//! nothing; `--commit --plan-digest` applies exactly that plan. A second run finds nothing to move.
//!
//! # What it moves and writes
//! - **Spec roots.** A root still holding `<root>/features/kind=feature/`
//!   has it moved to `<root>/kind=feature/` (`git mv` inside a git work
//!   tree, a rename otherwise). A root at the repo-level `specs` (the
//!   0.16 default, also what an absent `specs:` key or an entry without
//!   `root:` meant then) moves to `.canon/specs`, from either layout, and
//!   `canon.yaml` records where it was as `specs.roots[].former_roots`, so
//!   the pin migration (`crate::migrate_legacy_pins`) still finds a
//!   scenario at a commit from before the move. Any other root stays where
//!   it is and only drops its `features/` level; no former root is needed
//!   there, because the lookup lists every `.feature` file under the
//!   root's directory at the pin.
//! - **Skills.** `skills.providers` is written from the install lock when
//!   `canon.yaml` has no `skills:` key.
//! - **Storage.** The removed placement keys of `canon.yaml` (`tiers`, `routing`, `aging`, `artifact_store`) are deleted
//!   and `storage:` is written where `tiers:` was ([`crate::migrate_storage`]); what that drops from a Postgres or S3 setting
//!   is warned about (`STORAGE_ROWS_NOT_CARRIED`), and a setting whose records would be left where nothing reads them is refused.
//! - **Progress store** ([`crate::migrate_progress`], 0.51): the progress database moves from its pre-0.51 name to
//!   `.canon/progress.db` and canon's `.gitignore` line for it is replaced. It runs before every other step.
//! - **Retired kinds.** The files under `kind=session/` and `kind=event/` (ledger, archive, `_staging`) and the rows of those
//!   two kinds in `.canon/progress.db` are deleted ([`crate::migrate_retired`], 0.49): the preview lists each file and counts the
//!   rows per kind, the plan digest covers both, and a repo without them has nothing to do for this step.
//! - **Hooks, scripts, stubs and the `AGENTS.md` block** ([`crate::legacy`], 0.28 and 0.49): the hook commands of
//!   `.claude/settings.json` and `.codex/hooks.json` whose command word alone changed get the 0.49 spelling; a line a word
//!   change would not mend (`create` with its `--id`, `task done`, `finding close`, an operand-less `brief show`, `brief check`
//!   or `skills show`, a removed option) is listed and left; the skill stub and the retrieve hook script of a canon older than
//!   0.49 are installed again; the canon block of `AGENTS.md` is replaced between its markers (markers that are not one pair
//!   leave it and the preview says why). `status`, `gate check` and `context` name the old retrieve hook in a warning and put
//!   `migrate` first in `meta.next` until then.
//! - **Gitignore.** The canon `.gitignore` lines the repo lacks are added
//!   ([`crate::init::scaffold_gitignore`]), and with `attachments: lfs` the LFS filter line of `.canon/artifacts/.gitattributes`.
//! - **Evidence files.** The line of `.canon/.gitattributes` that keeps git from writing other line ends into them.
//! - **Policy** ([`crate::migrate_lint`], 0.73). The keys that set the lint rules before the `lint` section move into it. It is
//!   a plan of its own after the steps above, because a person approves it: the policy and its approval are written together.
//! - **Index.** The scenario index is rebuilt last with a full
//!   `canon inventory sync`, which rewrites any generation a reader would
//!   not (a pre-0.15 one without `scenario_digest`).
//!
//! # canon.yaml stays byte-identical elsewhere
//! Every edit is textual, the way `canon skills-install` edits `skills:`:
//! comments and line endings are kept, and the result is refused unless it
//! parses to exactly the intended change with every other key unchanged.
//!
//! # Refusals (exit `2`, nothing written)
//! A `canon.yaml` canon cannot read; uncommitted changes (untracked files
//! included) under a path it moves; a destination that already exists; a
//! `canon.yaml` edit it cannot make safely; a clone that leaves out the history
//! a review written before 0.15 can only be judged against (shallow, fetching
//! only some branches, or filtered; [`crate::migrate_pins`]). Every old review
//! is judged before the plan is printed, so a preview and a commit refuse alike.
//!
//! # A stopped run is finished by the next
//! `canon.yaml` is written atomically, after the moves. The next
//! run finishes what a stopped one left: a root already at `.canon/specs`
//! while `canon.yaml` names `specs` gets its config edit.
//!
//! # What it no longer does (0.54)
//! It does not read `plans:`. The 0.16 and 0.17 steps that moved the
//! change directories of a removed plan dialect, wrote pointer briefs
//! for their approvals and edited the `plans.sources` entry for them
//! are gone with that dialect; a repository that has not run `canon
//! migrate` since 0.16 migrates with 0.53 first.

mod apply;
mod command;
mod config_edit;
mod effects;
mod planning;
mod preview;
mod refusal;
mod work_tree;

pub use command::run;
pub(crate) use command::run_again;
pub(crate) use config_edit::newline_of;
pub(crate) use effects::storage_detail;
pub(crate) use refusal::stopped;

use schemars::JsonSchema;
use serde::Serialize;
use std::path::PathBuf;

use crate::json_out::Report;
use crate::migrate_pins;
use crate::safety;
use crate::skills::Provider;

/// The spec root 0.16 defaulted to, and the one that moves into `.canon/`.
const OLD_DEFAULT_ROOT: &str = "specs";

/// One spec root to move.
#[derive(Debug, Clone)]
struct RootMove {
    id: String,
    /// The directory moved: `<root>/features/kind=feature` or, for a root
    /// at `specs` already on the new layout, `specs/kind=feature`. `None`
    /// when an interrupted run already moved it and only the `canon.yaml`
    /// edit is left.
    from: Option<PathBuf>,
    /// `<new root>/kind=feature`.
    to: PathBuf,
    /// The `canon.yaml` edit it needs, if any.
    config: Option<RootConfigEdit>,
    /// Directories left behind that are removed when empty, innermost
    /// first (`<root>/features`, then `specs` when the root moved).
    emptied: Vec<PathBuf>,
}

/// How [`RootMove`] changes `specs.roots`.
#[derive(Debug, Clone)]
enum RootConfigEdit {
    /// Entry `index` names `root:` explicitly: set it to `new_root` and
    /// add `former` to its `former_roots`.
    Entry {
        index: usize,
        new_root: String,
        former: String,
        explicit_root: bool,
    },
    /// No `specs:` key: append one root, id `root`, at `new_root`.
    Section { new_root: String, former: String },
}

/// Everything one run would do ([`plan`](planning::plan)).
#[derive(Debug, Default)]
struct Plan {
    roots: Vec<RootMove>,
    /// The scaffold comment lines of an earlier `canon init` to bring to the current ones (0.52 #182), numbered as in the file.
    comments: Vec<crate::scaffold_comments::Rewrite>,
    providers: Option<Vec<Provider>>,
    gitignore: Vec<&'static str>,
    /// `attachments: lfs` and `.canon/artifacts/.gitattributes` lacks the filter line.
    lfs_attributes: bool,
    /// `.canon/.gitattributes` lacks the line for the evidence files.
    record_attributes: bool,
    /// Paths it moves, checked for uncommitted changes.
    moved_paths: Vec<PathBuf>,
    /// The hooks, scripts, skill stubs and `AGENTS.md` block of an earlier canon it rewrites (0.28 D9, 0.49 F6).
    legacy: crate::legacy::Plan,
}

impl Plan {
    fn changes_files(&self) -> bool {
        !self.roots.is_empty()
            || !self.comments.is_empty()
            || self.providers.is_some()
            || !self.gitignore.is_empty()
            || self.lfs_attributes
            || self.record_attributes
            || !self.legacy.is_empty()
    }
}

/// `canon migrate`'s `data`: the plan, the steps it printed and, once it
/// rebuilt the scenario index, how many records that wrote.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MigrateReport {
    /// What the run planned, did and noted, one line each.
    pub steps: Vec<String>,
    /// The old keys of `.canon/policy.yaml` as its `lint` section, when the plan is that move (0.73).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy: Option<crate::migrate_lint::PolicyMove>,
    /// Where `--commit` copied the files it rewrites or removes, repo-relative (`.canon/migrate-backup/<timestamp>`); absent when it copied none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_records_written: Option<usize>,
    /// The rebuild's own report when it found the corpus unclean (`MIGRATION_INCOMPLETE`, reason `INDEX`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::inventory::InventorySyncReport<'static>>")]
    pub index: Option<serde_json::Value>,
    /// Reviews written before 0.23 that the run leaves as they are, so they do not count: each with its scenario,
    /// reviewer, time and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_reviews: Vec<migrate_pins::LeftReview>,
    #[serde(flatten)]
    pub plan: safety::Preview,
}

impl Report for MigrateReport {
    /// 1.1: the plan is `atip::plan::Preview` (`planDigest` is `sha256:` and 64 hex digits). 1.2: `leftReviews`. 1.3: `policy`.
    /// 1.4: `index.roots[].leftOut`.
    const SCHEMA_VERSION: &'static str = "1.4";
}

/// `canon migrate [--commit --plan-digest D]` (module doc). The bare run
/// prints the plan and its `planDigest` and writes nothing; `--commit` applies
/// exactly that plan. Exit `0` previewed, migrated or nothing to do, `1`
/// migrated but the index rebuild found the corpus unclean, `2` refused or
/// failed.
/// Who approves a commit and in which words: the person in their own shell, or an agent recording the human's answer to a
/// plan that re-binds `Approved:` lines (0.32) or moves the policy (0.73).
#[derive(Debug, Default)]
pub struct RelayArgs {
    pub via: Option<String>,
    pub relay_ref: Option<String>,
    pub actor: Option<String>,
    pub approver: Option<String>,
    pub note: Option<String>,
}
