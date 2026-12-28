//! Files an earlier projection wrote that this one does not: finding and pruning them.

use std::fs;
use std::path::Path;

use super::disk::content_hash;
use super::error::SkillsError;
use super::layout::Layout;
use super::legacy_codex::legacy_fs;
use super::legacy_codex::remove_proven;
use super::manifest::CanonicalManifest;
use super::outcome::Orphan;
use super::provider::Provider;
use super::provider::ALL_PROVIDERS;

/// `<root>/skills/canon`, the directory `provider`'s projection lives in, as
/// a lock key prefix.
pub(crate) fn projection_key_root(provider: Provider) -> String {
    format!("{}/skills/canon", provider.descriptor().root)
}

/// Whether `key`, from the install lock, names a file inside the canon
/// projection `root`. Keys come from a file in the target repository, so
/// anything but plain path components is refused.
pub(crate) fn is_projection_key(root: &str, key: &str) -> bool {
    key.strip_prefix(root)
        .is_some_and(|rest| rest.starts_with('/'))
        && key
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
        && Path::new(key)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

/// Lock keys inside a provider's canon projection directory that are not
/// plain relative paths (empty, `.` or `..` segments, a trailing `/`):
/// ignored everywhere, named by `doctor`, dropped when install rewrites the lock.
pub(crate) fn invalid_projection_keys(previous: Option<&CanonicalManifest>) -> Vec<String> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    let roots: Vec<String> = ALL_PROVIDERS.into_iter().map(projection_key_root).collect();
    previous
        .files
        .keys()
        .chain(previous.retained_files.keys())
        .filter(|key| {
            roots.iter().any(|root| {
                key.strip_prefix(root.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
        })
        .filter(|key| !roots.iter().any(|root| is_projection_key(root, key)))
        .cloned()
        .collect()
}

/// An [`Orphan`] with the lock key and recorded hash it came from.
pub(crate) struct FoundOrphan<'m> {
    pub(crate) orphan: Orphan,
    pub(crate) key: &'m str,
    pub(crate) hash: &'m str,
}

/// The files of the canon projections `layout` writes that `previous`
/// lists, `expected` (the lock a fresh install would write) does not, and
/// that exist on disk, each with the selected provider that reaches it. A
/// directory no selected provider reaches and a file the lock never listed
/// are never named. A file whose bytes still match the lock's hash is
/// unmodified; a changed, replaced or symlinked one is `modified`.
pub(crate) fn find_orphans<'m>(
    target_dir: &Path,
    previous: Option<&'m CanonicalManifest>,
    expected: &CanonicalManifest,
    layout: &Layout,
) -> Vec<FoundOrphan<'m>> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (provider, owner) in layout.pairs() {
        let root = projection_key_root(owner);
        for (key, hash) in previous.files.iter().chain(&previous.retained_files) {
            if !is_projection_key(&root, key) || expected.files.contains_key(key) {
                continue;
            }
            let path = target_dir.join(key);
            if fs::symlink_metadata(&path).is_err() {
                continue;
            }
            let modified =
                legacy_fs::read(target_dir, key).is_none_or(|bytes| content_hash(&bytes) != *hash);
            found.push(FoundOrphan {
                orphan: Orphan {
                    provider,
                    path,
                    modified,
                },
                key,
                hash,
            });
        }
    }
    found
}

/// Removes the unmodified orphans, then the directories that leaves empty
/// inside each canon projection. Returns `(pruned, kept)`; a file that
/// changed between detection and removal moves to `kept`.
pub(crate) fn prune_orphans(
    target_dir: &Path,
    found: Vec<FoundOrphan<'_>>,
    layout: &Layout,
) -> Result<(Vec<Orphan>, Vec<Orphan>), SkillsError> {
    let mut pruned = Vec::new();
    let mut kept = Vec::new();
    for (provider, owner) in layout.pairs() {
        let (mine, _): (Vec<_>, Vec<_>) = found.iter().partition(|f| f.orphan.provider == provider);
        let removals: Vec<(&str, &str)> = mine
            .iter()
            .filter(|f| !f.orphan.modified)
            .map(|f| (f.key, f.hash))
            .collect();
        let removed = remove_proven(target_dir, &removals, &projection_key_root(owner))?;
        for found in mine {
            if removed.contains(&found.key) {
                pruned.push(found.orphan.clone());
            } else {
                kept.push(Orphan {
                    modified: true,
                    ..found.orphan.clone()
                });
            }
        }
    }
    Ok((pruned, kept))
}

/// What [`prune_orphans`] would return, without removing anything: the
/// unmodified orphans prune, the modified ones are kept.
pub(crate) fn preview_prune(found: Vec<FoundOrphan<'_>>) -> (Vec<Orphan>, Vec<Orphan>) {
    found
        .into_iter()
        .map(|f| f.orphan)
        .partition(|orphan| !orphan.modified)
}
