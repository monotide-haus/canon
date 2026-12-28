//! Canon skill materialization.
//!
//! The guide lives in the binary (0.28 D10, [`crate::guide`]): `canon skills
//! get` prints it. What `install` projects is a short stub `SKILL.md`
//! (frontmatter from `SKILL.src.md`, a body that carries the canon version and
//! points at `canon skills get canon`) plus the `scripts/**` sidecar, as one
//! directory-shaped `canon` skill (`<root>/skills/canon/`) for Claude
//! (`.claude`), Codex (`.agents`), OMP (`.omp`), and Pi (`.pi`). `reference/**`
//! is never projected; a 0.27 projection's reference files are orphans the lock
//! lists, pruned when their bytes still match it ([`find_orphans`](orphans::find_orphans)). The source
//! is the text embedded in the binary; `--skills-source` or
//! `CANON_SKILLS_SOURCE` names a developer override directory
//! ([`resolve_source`]). Directory-shaped sources without `SKILL.src.md`
//! (notably `canon/skills-dev`) retain the legacy per-skill materializer.
//!
//! Canon 0.13.0 and earlier projected Codex to a flattened
//! `.codex/skills/canon.md` plus `.codex/skills/canon/**`, a directory Codex
//! never reads. Install removes exactly the files of that legacy projection
//! whose bytes still match the hash canon's own install lock recorded for
//! them; `check` and `doctor` report whatever remains as a remnant.
//!
//! The install lock (`.canon/skills/.install-lock.json`) records the canon
//! version that wrote it and, when the source is in a git checkout, that
//! checkout's `HEAD` (0.16, #9). `check` and `doctor` name a lock written by
//! another canon, or by a canon before 0.16 that recorded no version, and
//! give the install command that rewrites it. `doctor` also lists other
//! skills in the provider skill roots whose description claims build work
//! (#10, [`build_claims`](claims::build_claims)); it only reports them.
//!
//! Which providers `install`, `check` and `doctor` serve (0.17 D5,
//! [`select_providers`]): an explicit `--harness` or `--no-harness`, else `canon.yaml`'s
//! `skills: { providers: [...] }`, else the providers the install lock
//! records (a repo from before 0.17), else the harnesses whose marker
//! directory (`.claude`, `.codex`, `.omp`, `.pi`) exists. Nothing is ever
//! added by default: with no marker, nothing is selected and the commands
//! say how to choose. `install --harness` also rewrites
//! `skills.providers` in an existing `canon.yaml`. `doctor` names a canon
//! projection directory left behind for a provider that is not selected.
//!
//! Formatters (0.18, #25): `install` and `doctor` print the globs of every
//! path canon writes ([`owned_path_globs`]) for a formatter's or linter's
//! ignore list. A projected file whose bytes differ but whose content
//! matches after normalizing only what formatters change is
//! [`FORMATTER_REWRITTEN`], not `stale`, and `doctor` names the ignore
//! entry that keeps the formatter off it.

mod bundle;
mod check;
mod claims;
mod directory_sources;
mod disk;
mod doctor;
mod error;
mod formatter;
mod install;
mod layout;
mod legacy_codex;
mod manifest;
mod orphans;
mod outcome;
mod provider;
mod report;
mod selection;

pub use bundle::resolve_source;
pub use check::{check, has_full_projection, locked_files, stub_outdated};
pub use claims::{competing_skills, CompetingSkill, BUILD_OBJECTS, BUILD_VERBS};
pub use directory_sources::discover_skills;
pub use disk::content_hash;
pub use doctor::{doctor, stray_projections};
pub use error::SkillsError;
pub use formatter::{owned_path_globs, owned_paths_lines, projection_glob};
pub use install::{install, install_canonical, install_command};
pub use layout::{provider_bundle_root, resolve_layout, Layout, SkillsLink};
pub use outcome::{
    CanonicalInstallReport, Orphan, OutdatedLock, SkillStatus, SkillsCheckOutcome,
    FORMATTER_REWRITTEN,
};
pub use provider::{
    harness_flags_text, provider_names, Provider, ProviderOrigin, ProviderSelection, ALL_PROVIDERS,
    CHOOSE_PROVIDERS,
};
pub use report::{
    BundleInstall, GuideCanon, GuideItem, GuideListReport, GuideReport, InstalledSkillEntry,
    KeptEntry, LegacyInstall, OrphanEntry, OutdatedEntry, PrunedEntry, SkillFileStatus,
    SkillsCheckReport, SkillsDoctorReport, SkillsInstallReport,
};
pub(crate) use selection::rewrite_skills_section;
pub use selection::{
    configured_providers, detected_providers, harness_flags, harness_option_names,
    select_providers, skills_config_block, SkillsConfigError, SKILLS_CONFIG_COMMENT,
};

use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const CANONICAL_SOURCE_ENV: &str = "CANON_SKILLS_SOURCE";

#[derive(Debug, Clone)]
pub struct DiscoveredSkill {
    pub name: String,
    pub skill_md_path: PathBuf,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockEntry {
    #[serde(rename = "contentHash")]
    pub content_hash: String,
    pub version: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lock {
    pub skills: BTreeMap<String, LockEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledSkill {
    pub name: String,
    pub version: u64,
    pub changed: bool,
}

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub installed: Vec<InstalledSkill>,
    pub lock: Lock,
}

/// The version of this canon, recorded in every install lock it writes.
pub const CANON_VERSION: &str = env!("CARGO_PKG_VERSION");
