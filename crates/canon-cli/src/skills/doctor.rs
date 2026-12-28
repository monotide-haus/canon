//! `canon skills doctor`.

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::check::check;
use super::claims::competing_skills;
use super::error::SkillsError;
use super::formatter::owned_paths_lines;
use super::formatter::projection_glob;
use super::install::install_command;
use super::layout::provider_bundle_root;
use super::layout::provider_skill_root;
use super::layout::read_layout;
use super::legacy_codex::LEGACY_CODEX_SKILLS;
use super::manifest::manifest_path;
use super::outcome::FORMATTER_REWRITTEN;
use super::provider::Provider;
use super::provider::ProviderOrigin;
use super::provider::ALL_PROVIDERS;
use super::provider::CHOOSE_PROVIDERS;
use super::selection::select_providers;

/// The canon projection directories (`<root>/skills/canon`) present for a
/// provider outside `selected` that no selected provider reaches through a
/// link ([`Layout`](super::Layout)), with that provider. Canon no longer updates them;
/// `doctor` names them, `check` ignores them.
pub fn stray_projections(target_dir: &Path, selected: &[Provider]) -> Vec<(Provider, PathBuf)> {
    let layout = read_layout(target_dir, selected);
    ALL_PROVIDERS
        .into_iter()
        .filter(|provider| !selected.contains(provider) && !layout.reached(*provider))
        .map(|provider| (provider, provider_bundle_root(target_dir, provider)))
        .filter(|(_, dir)| fs::symlink_metadata(dir).is_ok())
        .collect()
}

pub fn doctor(
    source_dir: Option<&Path>,
    target_dir: &Path,
    providers: Option<&[Provider]>,
) -> Result<Vec<String>, SkillsError> {
    let selection = select_providers(target_dir, providers)?;
    let mut lines = vec![match selection.origin {
        ProviderOrigin::Flag => format!("providers: {}", selection.names()),
        _ => format!(
            "providers: {} ({})",
            selection.names(),
            selection.describe()
        ),
    }];
    if selection.providers.is_empty() && selection.origin == ProviderOrigin::Detected {
        lines.push(format!(
            "no-providers: no canon skill is installed; {CHOOSE_PROVIDERS}"
        ));
    }
    let selected = selection.providers.clone();
    let mut advisories: Vec<String> = stray_projections(target_dir, &selected)
        .into_iter()
        .map(|(provider, dir)| {
            let mut with = selected.clone();
            with.push(provider);
            with.sort();
            format!(
                "stray: {} — {} is not a selected harness ({}), so canon no longer updates it; remove it with `rm -r {}`, or select it with `{}`",
                dir.display(),
                provider.as_str(),
                selection.describe(),
                dir.display(),
                install_command(&with)
            )
        })
        .collect();
    advisories.extend(competing_skills(target_dir).into_iter().map(|skill| {
        format!(
            "competing-skill: {} (description claims: {}) — if an agent picks `{}` for build work, canon's loop will not run",
            skill.path.display(),
            skill.claims.join(", "),
            skill.name
        )
    }));
    let lines_before_report = lines.len();
    let report = match check(source_dir, target_dir, providers) {
        Ok(report) => report,
        Err(SkillsError::ManifestParse { path, source }) => {
            lines.push(format!("manifest-error: {} ({source})", path.display()));
            lines.extend(advisories);
            return Ok(lines);
        }
        Err(err) => return Err(err),
    };
    for status in report.statuses {
        if status.state == FORMATTER_REWRITTEN {
            lines.push(format!(
                "{FORMATTER_REWRITTEN}: {} ({}) — the same content as canon's projection after whitespace and format normalization, so a formatter rewrote it; add `{}` to that formatter's ignore list, then restore it with `{}`",
                status.path.display(),
                status.provider.as_str(),
                projection_glob(status.provider),
                install_command(&report.providers)
            ));
        } else if status.state != "ok" {
            lines.push(format!(
                "{}: {} ({})",
                status.state,
                status.path.display(),
                status.provider.as_str()
            ));
        }
    }
    if !report.manifest_ok {
        lines.push(format!("stale: {}", manifest_path(target_dir).display()));
    }
    for orphan in &report.orphans {
        lines.push(format!(
            "orphan: {} ({}) — the install lock lists it, but this canon's bundle no longer ships it; {}; {}",
            orphan.path.display(),
            orphan.provider.as_str(),
            orphan.reason(),
            orphan.fix(&report.providers)
        ));
    }
    for key in &report.invalid_entries {
        lines.push(format!(
            "invalid-lock-entry: {key:?} in {} is not a plain relative path inside a canon projection, so canon ignores it; `{}` rewrites the lock without it",
            manifest_path(target_dir).display(),
            install_command(&report.providers)
        ));
    }
    if let Some(outdated) = &report.outdated {
        lines.push(format!(
            "outdated: {} {}",
            outdated.path.display(),
            outdated.describe(&report.providers)
        ));
    }
    for remnant in &report.remnants {
        lines.push(format!(
            "legacy-remnant: {} (codex reads .agents/skills, never .codex/skills; fix: `{}`, which removes what canon's install lock proves it wrote; remove anything it keeps by hand)",
            remnant.display(),
            install_command(&report.providers)
        ));
    }
    let roots = ALL_PROVIDERS
        .into_iter()
        .map(|provider| provider_skill_root(target_dir, provider))
        .chain([target_dir.join(LEGACY_CODEX_SKILLS)]);
    for root in roots {
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("canon-") {
                    lines.push(format!("legacy-remnant: {}", entry.path().display()));
                }
            }
        }
    }
    if target_dir.join("canon.yaml").is_file() {
        if let Some(gap) = crate::init::gitignore_gap(target_dir) {
            lines.push(format!("gitignore: {gap}"));
        }
    }
    if lines.len() == lines_before_report
        && !lines.iter().any(|line| line.starts_with("no-providers:"))
    {
        lines.push("status: healthy".into());
    }
    lines.extend(advisories);
    lines.extend(owned_paths_lines(&report.roots));
    Ok(lines)
}
