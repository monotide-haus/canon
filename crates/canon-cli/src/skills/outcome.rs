//! What an install and a check answer.

use std::path::PathBuf;

use super::install::install_command;
use super::layout::SkillsLink;
use super::provider::Provider;
use super::provider::ProviderOrigin;
use super::CANON_VERSION;

/// A projected file the install lock lists and the bundle no longer ships
/// (0.25, #99).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orphan {
    pub provider: Provider,
    /// Where the file sits, under the target.
    pub path: PathBuf,
    /// `false` when its bytes still match the hash the lock recorded: install
    /// removes it. `true` when they differ (or it is not a regular file):
    /// install keeps it.
    pub modified: bool,
}

impl Orphan {
    /// What the install lock says about its bytes.
    pub fn reason(&self) -> &'static str {
        if self.modified {
            "its bytes differ from the install lock (or it is not a regular file)"
        } else {
            "its bytes still match the install lock"
        }
    }

    /// What to do about it by hand.
    pub fn by_hand(&self) -> String {
        format!(
            "remove it by hand with `rm {}` if you do not need it",
            self.path.display()
        )
    }

    /// What to do about it, as `check` and `doctor` say it.
    pub fn fix(&self, providers: &[Provider]) -> String {
        if self.modified {
            format!("`canon skills-install` keeps it; {}", self.by_hand())
        } else {
            format!("run `{}`, which removes it", install_command(providers))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalInstallReport {
    pub providers: Vec<Provider>,
    pub origin: ProviderOrigin,
    pub source_hash: String,
    pub changed: bool,
    /// The `canon.yaml` whose `skills.providers` an explicit `--harness`
    /// rewrote; `None` when it already held that list or does not exist.
    pub config_written: Option<PathBuf>,
    /// Files the previous lock listed and the new bundle no longer ships,
    /// whose bytes still matched the lock: removed.
    pub pruned: Vec<Orphan>,
    /// The same, whose bytes differed: kept.
    pub kept: Vec<Orphan>,
    /// The projected files whose bytes differ from the bundle (or are missing): what an install writes.
    pub rewritten: Vec<PathBuf>,
    /// Whether the install lock differs from the one this install writes.
    pub lock_changed: bool,
    /// The provider directories the projection was written to, each once ([`Layout::roots`](super::Layout::roots)).
    pub roots: Vec<Provider>,
    /// The selected providers' `skills` directories that link to another provider's.
    pub links: Vec<SkillsLink>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillStatus {
    pub provider: Provider,
    pub path: PathBuf,
    /// `ok`, `missing`, `stale` (real drift) or [`FORMATTER_REWRITTEN`].
    pub state: &'static str,
}

/// A projected file whose bytes differ from the bundle but whose
/// content does not: a formatter rewrote it (0.18, #25). It still
/// fails `check`; `doctor` names the ignore entry to add.
pub const FORMATTER_REWRITTEN: &str = "formatter-rewritten";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillsCheckOutcome {
    pub providers: Vec<Provider>,
    pub origin: ProviderOrigin,
    pub source_hash: String,
    pub statuses: Vec<SkillStatus>,
    pub manifest_ok: bool,
    /// Files the install lock lists that the bundle no longer ships.
    pub orphans: Vec<Orphan>,
    /// Lock keys inside a canon projection that are not plain relative
    /// paths; ignored, never acted on.
    pub invalid_entries: Vec<String>,
    /// Paths of a legacy `.codex/skills` canon projection still on disk.
    pub remnants: Vec<PathBuf>,
    /// Set when the install lock exists but was written by a canon other
    /// than this one.
    pub outdated: Option<OutdatedLock>,
    /// The provider directories the projection lives in, each once ([`Layout::roots`](super::Layout::roots)).
    pub roots: Vec<Provider>,
    /// The selected providers' `skills` directories that link to another provider's.
    pub links: Vec<SkillsLink>,
}

/// An install lock another canon wrote (0.16, #9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutdatedLock {
    /// The lock's path.
    pub path: PathBuf,
    /// The canon version the lock records; `None` for a lock written
    /// before 0.16, which records none.
    pub installed_by: Option<String>,
}

impl OutdatedLock {
    /// "installed by X, this canon is Y — run `canon skills-install …`".
    pub fn describe(&self, providers: &[Provider]) -> String {
        let by = match &self.installed_by {
            Some(version) => format!("canon {version}"),
            None => "an unknown canon version (the lock predates 0.16)".to_string(),
        };
        format!(
            "installed by {by}, this canon is {CANON_VERSION} — run `{}`",
            install_command(providers)
        )
    }
}
