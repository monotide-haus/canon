//! Where each provider's projection lives, symlinked provider directories included.

use serde::Deserialize;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::error::SkillsError;
use super::provider::ALL_PROVIDERS;
use super::provider::Provider;

pub(crate) fn provider_skill_root(target_dir: &Path, provider: Provider) -> PathBuf {
    target_dir.join(provider.descriptor().root).join("skills")
}

/// `<target_dir>/<root>/skills/canon`: where `provider`'s projection lives.
pub fn provider_bundle_root(target_dir: &Path, provider: Provider) -> PathBuf {
    provider_skill_root(target_dir, provider).join("canon")
}

/// A selected provider's `skills` directory that is a link to another provider's (0.52 #181), as the install lock and the
/// reports of `skills-install` and `skills-check` record it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct SkillsLink {
    /// The selected provider whose `skills` directory is the link.
    pub provider: String,
    /// The link, repo-relative (`.claude/skills`).
    pub path: String,
    /// The provider `skills` directory it resolves to, repo-relative (`.agents/skills`).
    pub target: String,
}

/// Where the selected providers' projections land (0.52 #181): each selected provider reaches its own `skills` directory, or
/// the one of another provider its `skills` directory links to. Install, check, doctor, the owned paths, the lock's `files`
/// and `retained_files` and the orphans all read this one answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    /// `(selected, owner)`: the provider whose `skills` directory the selected one's resolves to, itself without a link.
    pub(crate) reach: Vec<(Provider, Provider)>,
    pub(crate) links: Vec<SkillsLink>,
}

impl Layout {
    /// The provider directories the projection is written to, each once, in the order of the selection.
    pub fn roots(&self) -> Vec<Provider> {
        self.pairs().into_iter().map(|(_, owner)| owner).collect()
    }

    /// `(selected, owner)` for each owner once: the first selected provider that reaches it.
    pub(crate) fn pairs(&self) -> Vec<(Provider, Provider)> {
        let mut pairs: Vec<(Provider, Provider)> = Vec::with_capacity(self.reach.len());
        for &(provider, owner) in &self.reach {
            if !pairs.iter().any(|(_, seen)| *seen == owner) {
                pairs.push((provider, owner));
            }
        }
        pairs
    }

    /// The provider directory `provider`'s projection lands in.
    pub(crate) fn owner(&self, provider: Provider) -> Provider {
        self.reach
            .iter()
            .find(|(selected, _)| *selected == provider)
            .map_or(provider, |(_, owner)| *owner)
    }

    /// Whether a selected provider's projection lands in `provider`'s directory.
    pub(crate) fn reached(&self, provider: Provider) -> bool {
        self.reach.iter().any(|(_, owner)| *owner == provider)
    }
}

/// `SKILLS_TARGET_INVALID` with `reason` and the message.
fn target_invalid(reason: &'static str, message: String) -> SkillsError {
    SkillsError::TargetInvalid { reason, message }
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

/// The provider whose `skills` directory `provider`'s resolves to in `target_dir` (`real_repo` is the repository's real
/// path, resolved once), and the link when it is one. The one layout canon accepts: the provider root (`.claude`) is a
/// directory, its `skills` is a link whose real path is, inside the repository, the `skills` directory of another of the
/// four providers, and that path's components are directories (one link, one step). Anything else on the way is refused.
fn resolve_provider(
    target_dir: &Path,
    real_repo: &mut Option<PathBuf>,
    provider: Provider,
) -> Result<(Provider, Option<SkillsLink>), SkillsError> {
    let root = provider.descriptor().root;
    if is_symlink(&target_dir.join(root)) {
        return Err(target_invalid(
            "SYMLINK_UNMANAGED",
            format!(
                "{root} is a symlink; canon accepts a link only at `{root}/skills`, to the skills directory of another provider"
            ),
        ));
    }
    let skills = target_dir.join(root).join("skills");
    if !is_symlink(&skills) {
        return Ok((provider, None));
    }
    let link = format!("{root}/skills");
    let real_repo = match real_repo {
        Some(real) => real,
        None => real_repo.insert(fs::canonicalize(target_dir).map_err(|e| {
            target_invalid(
                "SYMLINK_OUTSIDE",
                format!("{link} is a symlink and the repository's real path cannot be read: {e}"),
            )
        })?),
    };
    let real = fs::canonicalize(&skills).map_err(|e| {
        target_invalid(
            "SYMLINK_OUTSIDE",
            format!("{link} is a symlink that does not resolve (broken, or a loop): {e}"),
        )
    })?;
    if !real.starts_with(&*real_repo) {
        return Err(target_invalid(
            "SYMLINK_OUTSIDE",
            format!(
                "{link} is a symlink to {}, outside the repository",
                real.display()
            ),
        ));
    }
    let owner = ALL_PROVIDERS
        .into_iter()
        .filter(|other| *other != provider)
        .find(|other| real == real_repo.join(other.descriptor().root).join("skills"))
        .ok_or_else(|| target_invalid("SYMLINK_UNMANAGED", format!("{link} is a symlink to {}, which is not the skills directory of another provider", real.strip_prefix(&*real_repo).unwrap_or(&real).display())))?;
    let target_root = owner.descriptor().root;
    if is_symlink(&target_dir.join(target_root))
        || is_symlink(&target_dir.join(target_root).join("skills"))
    {
        return Err(target_invalid(
            "SYMLINK_UNMANAGED",
            format!(
                "{link} links to {target_root}/skills through another symlink; canon follows one link, one step"
            ),
        ));
    }
    Ok((
        owner,
        Some(SkillsLink {
            provider: provider.as_str().to_string(),
            path: link,
            target: format!("{target_root}/skills"),
        }),
    ))
}

/// The [`Layout`] of `selected` in `target_dir`, refusing (`SKILLS_TARGET_INVALID`) a repository directory that is a
/// symlink and every link [`resolve_provider`] does not accept. What an install writes through.
pub fn resolve_layout(target_dir: &Path, selected: &[Provider]) -> Result<Layout, SkillsError> {
    if is_symlink(target_dir) {
        return Err(target_invalid(
            "SYMLINK_UNMANAGED",
            "the repository directory is a symlink; canon writes into a real directory".to_string(),
        ));
    }
    let mut real_repo = None;
    let mut layout = Layout::default();
    for &provider in selected {
        let (owner, link) = resolve_provider(target_dir, &mut real_repo, provider)?;
        layout.reach.push((provider, owner));
        layout.links.extend(link);
    }
    Ok(layout)
}

/// [`resolve_layout`] for a reader (`skills-check`, `skills-doctor`): a provider whose link canon does not accept reads its
/// own directory, as 0.51 did.
pub(crate) fn read_layout(target_dir: &Path, selected: &[Provider]) -> Layout {
    let mut real_repo = None;
    let mut layout = Layout::default();
    for &provider in selected {
        let (owner, link) =
            resolve_provider(target_dir, &mut real_repo, provider).unwrap_or((provider, None));
        layout.reach.push((provider, owner));
        layout.links.extend(link);
    }
    layout
}
