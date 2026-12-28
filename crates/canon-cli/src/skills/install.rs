//! `canon skills install`.

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::bundle::canonical_bundle;
use super::directory_sources::install_legacy;
use super::disk::reject_symlink_path;
use super::disk::reject_symlink_path_under;
use super::disk::write_bytes_under;
use super::disk::write_file;
use super::disk::write_file_under;
use super::error::SkillsError;
use super::layout::resolve_layout;
use super::legacy_codex::legacy_codex_removals;
use super::legacy_codex::remove_proven;
use super::manifest::load_manifest;
use super::manifest::manifest_for;
use super::manifest::manifest_path;
use super::manifest::project_path;
use super::manifest::source_commit;
use super::orphans::find_orphans;
use super::orphans::is_projection_key;
use super::orphans::preview_prune;
use super::orphans::projection_key_root;
use super::orphans::prune_orphans;
use super::outcome::CanonicalInstallReport;
use super::provider::harness_flags_text;
use super::provider::Provider;
use super::provider::ProviderOrigin;
use super::provider::ALL_PROVIDERS;
use super::selection::planned_config;
use super::selection::select_providers;
use super::InstallReport;
use super::InstalledSkill;
use super::Lock;
use super::LockEntry;

/// The install command for `providers`: what rewrites an outdated lock or
/// migrates a legacy Codex projection.
pub fn install_command(providers: &[Provider]) -> String {
    format!("canon skills-install {}", harness_flags_text(providers))
}

/// Projects the canonical bundle for the [`select_providers`] selection
/// and records it in the install lock. Files the previous lock lists for a
/// selected provider that the bundle no longer ships are pruned when their
/// bytes still match the lock's hash and kept (and reported) otherwise
/// (0.25, #99); see [`find_orphans`]. An explicit `providers` also
/// rewrites `skills.providers` in `<target_dir>/canon.yaml` when that file
/// exists, after the projection is written. With nothing selected and no
/// install lock, nothing at all is written.
pub fn install_canonical(
    source_dir: Option<&Path>,
    target_dir: &Path,
    providers: Option<&[Provider]>,
    dry_run: bool,
) -> Result<CanonicalInstallReport, SkillsError> {
    let selection = select_providers(target_dir, providers)?;
    let selected = selection.providers;
    // Every link on the way is judged before anything is read or written (0.52 #181).
    let layout = resolve_layout(target_dir, &selected)?;
    let files = canonical_bundle(source_dir)?;
    let config = match selection.origin {
        ProviderOrigin::Flag => planned_config(target_dir, &selected)?,
        _ => None,
    };
    if let Some((path, _)) = &config {
        reject_symlink_path(path)?;
    }
    let mut manifest = manifest_for(&files, &selected, &layout);
    // The lock is judged before it is read: a link there is the leaf link `SYMLINK_LEAF`, never a lock that fails to parse.
    reject_symlink_path_under(target_dir, &manifest_path(target_dir))?;
    let previous = load_manifest(target_dir)?;
    if let Some(previous) = &previous {
        // A directory a selected provider reaches through a link holds `files`, whichever provider it belongs to.
        let unselected_roots: Vec<String> = ALL_PROVIDERS
            .into_iter()
            .filter(|p| !layout.reached(*p))
            .map(projection_key_root)
            .collect();
        manifest.retained_files = previous
            .files
            .iter()
            .chain(&previous.retained_files)
            .filter(|(key, _)| {
                unselected_roots
                    .iter()
                    .any(|root| is_projection_key(root, key))
            })
            .map(|(key, hash)| (key.clone(), hash.clone()))
            .collect();
    }
    let mut writes: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for root in layout.roots() {
        for file in &files {
            writes.push((
                project_path(target_dir, root, &file.relative),
                file.bytes.clone(),
            ));
        }
    }
    for (path, _) in &writes {
        reject_symlink_path_under(target_dir, path)?;
    }
    let removals = legacy_codex_removals(target_dir, previous.as_ref());
    let orphans = find_orphans(target_dir, previous.as_ref(), &manifest, &layout);
    let lock_current = match &previous {
        Some(previous) => {
            previous.same_projection(&manifest)
                && previous.retained_files == manifest.retained_files
                && previous.canon_version == manifest.canon_version
        }
        // Nothing selected and nothing recorded: there is nothing to lock.
        None => selected.is_empty(),
    };
    let rewritten: Vec<PathBuf> = writes
        .iter()
        .filter(|(path, bytes)| fs::read(path).ok().as_deref() != Some(bytes.as_slice()))
        .map(|(path, _)| path.clone())
        .collect();
    let changed = !lock_current || !removals.is_empty() || !rewritten.is_empty();
    let (mut pruned, mut kept) = (Vec::new(), Vec::new());
    if changed && dry_run {
        (pruned, kept) = preview_prune(orphans);
    } else if changed {
        // Every file the install rewrites, its directory, and the lock and config it writes must take the change before the first write.
        let mut targets: Vec<PathBuf> = vec![manifest_path(target_dir)];
        targets.extend(rewritten.iter().cloned());
        targets.extend(config.iter().map(|(path, _)| path.clone()));
        for target in targets {
            let directory = target
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf);
            for path in std::iter::once(target).chain(directory) {
                crate::write_mode::check_writable(&path).map_err(|cause| {
                    SkillsError::Unavailable(crate::write_mode::unwritable(&path, &cause))
                })?;
            }
        }
        for (path, bytes) in writes {
            write_bytes_under(target_dir, &path, &bytes)?;
        }
        remove_proven(target_dir, &removals, ".codex")?;
        (pruned, kept) = prune_orphans(target_dir, orphans, &layout)?;
        manifest.source_commit = source_commit(source_dir);
        let mut json =
            serde_json::to_string_pretty(&manifest).expect("manifest serialization is infallible");
        json.push('\n');
        write_file_under(target_dir, &manifest_path(target_dir), &json)?;
    }
    let config_written = match config {
        Some((path, text)) => {
            if !dry_run {
                write_file(&path, &text)?;
            }
            Some(path)
        }
        None => None,
    };
    Ok(CanonicalInstallReport {
        roots: layout.roots(),
        links: manifest.links,
        providers: selected,
        origin: selection.origin,
        source_hash: manifest.source_hash,
        changed,
        config_written,
        pruned,
        kept,
        rewritten,
        lock_changed: !lock_current,
    })
}

pub fn install(
    source_dir: &Path,
    target_dir: &Path,
    dry_run: bool,
) -> Result<InstallReport, SkillsError> {
    if source_dir.join("SKILL.src.md").is_file() {
        let report = install_canonical(Some(source_dir), target_dir, None, dry_run)?;
        let mut lock = Lock::default();
        lock.skills.insert(
            "canon".into(),
            LockEntry {
                content_hash: report.source_hash,
                version: 1,
            },
        );
        return Ok(InstallReport {
            installed: vec![InstalledSkill {
                name: "canon".into(),
                version: 1,
                changed: report.changed,
            }],
            lock,
        });
    }
    install_legacy(source_dir, target_dir, dry_run)
}
