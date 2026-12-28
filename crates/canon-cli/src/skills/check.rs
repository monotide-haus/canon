//! `canon skills check`, and whether an installed projection is current.

use std::fs;
use std::path::Path;

use super::bundle::canonical_bundle;
use super::error::SkillsError;
use super::formatter::formatter_rewrote;
use super::layout::provider_bundle_root;
use super::layout::read_layout;
use super::legacy_codex::legacy_codex_remnants;
use super::manifest::load_manifest;
use super::manifest::manifest_for;
use super::manifest::manifest_path;
use super::manifest::project_path;
use super::orphans::find_orphans;
use super::orphans::invalid_projection_keys;
use super::outcome::OutdatedLock;
use super::outcome::SkillStatus;
use super::outcome::SkillsCheckOutcome;
use super::outcome::FORMATTER_REWRITTEN;
use super::provider::Provider;
use super::provider::ALL_PROVIDERS;
use super::selection::select_providers;
use super::CANON_VERSION;

/// The `(major, minor)` of a `X.Y.Z` canon version; `None` when it does not parse.
fn major_minor(version: &str) -> Option<(u64, u64)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

/// Whether `target_dir` holds a full skill projection from before the stub (0.27
/// and earlier, 0.28 D9): the install lock was written by an older canon than
/// 0.28 (or by one that recorded no version) and is not this binary's own, or
/// lists a `reference/**` file, while listing projected files at all; or there is no lock and a
/// provider's projection directory holds `reference/`. Cheap: reads the lock and at most four directories.
pub fn has_full_projection(target_dir: &Path) -> bool {
    match load_manifest(target_dir) {
        Ok(Some(lock)) => {
            let lists_reference = lock
                .files
                .keys()
                .chain(lock.retained_files.keys())
                .any(|key| key.contains("/skills/canon/reference/"));
            let older = lock.canon_version.as_deref() != Some(CANON_VERSION)
                && lock
                    .canon_version
                    .as_deref()
                    .is_none_or(|version| major_minor(version).is_some_and(|v| v < STUB_SINCE));
            // A lock that lists no file has no projection to replace.
            !lock.files.is_empty() && (lists_reference || older)
        }
        Ok(None) => ALL_PROVIDERS.into_iter().any(|provider| {
            provider_bundle_root(target_dir, provider)
                .join("reference")
                .is_dir()
        }),
        Err(_) => false,
    }
}

/// The first release whose installed `SKILL.md` is the stub.
const STUB_SINCE: (u64, u64) = (0, 28);

/// The first release whose installed stub and hook script speak atip/2 (0.49, `canon-0-49-atip-2`): a lock written by an
/// older canon, or by one that recorded no version, holds the stub and the retrieve hook script of the old spellings.
const ATIP2_SINCE: (u64, u64) = (0, 49);

/// Whether the install lock lists projected files and was written by a canon older than 0.49 (or by one that recorded
/// no version): `canon migrate` installs the stub again. The lock says only which canon wrote the files, so a caller
/// that must know whether the install would change anything asks the install's preview.
pub fn stub_outdated(target_dir: &Path) -> bool {
    match load_manifest(target_dir) {
        Ok(Some(lock)) => {
            !lock.files.is_empty()
                && lock
                    .canon_version
                    .as_deref()
                    .is_none_or(|version| major_minor(version).is_some_and(|v| v < ATIP2_SINCE))
        }
        _ => false,
    }
}

/// The repo-relative files the install lock lists as projected (`/`-separated), sorted; empty without a readable lock.
pub fn locked_files(target_dir: &Path) -> Vec<String> {
    match load_manifest(target_dir) {
        Ok(Some(lock)) => lock.files.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

pub fn check(
    source_dir: Option<&Path>,
    target_dir: &Path,
    providers: Option<&[Provider]>,
) -> Result<SkillsCheckOutcome, SkillsError> {
    let selection = select_providers(target_dir, providers)?;
    let selected = selection.providers;
    let files = canonical_bundle(source_dir)?;
    let layout = read_layout(target_dir, &selected);
    let expected = manifest_for(&files, &selected, &layout);
    let actual = load_manifest(target_dir)?;
    let mut statuses = Vec::new();
    for provider in &selected {
        for file in &files {
            let path = project_path(target_dir, layout.owner(*provider), &file.relative);
            let expected_bytes = file.bytes.as_slice();
            let state = match fs::read(&path) {
                _ if !path.is_file() => "missing",
                Ok(actual) if actual == expected_bytes => "ok",
                Ok(actual) if formatter_rewrote(&file.relative, &actual, expected_bytes) => {
                    FORMATTER_REWRITTEN
                }
                _ => "stale",
            };
            statuses.push(SkillStatus {
                provider: *provider,
                path,
                state,
            });
        }
    }
    let manifest_ok = match &actual {
        Some(actual) => actual.same_projection(&expected),
        // Nothing selected needs no lock.
        None => selected.is_empty(),
    };
    let orphans = find_orphans(target_dir, actual.as_ref(), &expected, &layout)
        .into_iter()
        .map(|found| found.orphan)
        .collect();
    let invalid_entries = invalid_projection_keys(actual.as_ref());
    let outdated = actual
        .filter(|actual| actual.canon_version != expected.canon_version)
        .map(|actual| OutdatedLock {
            path: manifest_path(target_dir),
            installed_by: actual.canon_version,
        });
    Ok(SkillsCheckOutcome {
        roots: layout.roots(),
        links: expected.links,
        providers: selected,
        origin: selection.origin,
        source_hash: expected.source_hash,
        statuses,
        manifest_ok,
        orphans,
        invalid_entries,
        remnants: legacy_codex_remnants(target_dir),
        outdated,
    })
}
