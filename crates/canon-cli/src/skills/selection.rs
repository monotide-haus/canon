//! Which providers a command serves, and the `skills:` key of `canon.yaml` that records them.

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::disk::read_to_string;
use super::error::SkillsError;
use super::manifest::load_manifest;
use super::provider::ALL_PROVIDERS;
use super::provider::Provider;
use super::provider::ProviderOrigin;
use super::provider::ProviderSelection;

/// The provider names an option takes: `claude`, `codex`, `omp`, `pi`, in stable order (the `possibleValues` of `--harness`).
pub fn harness_option_names() -> Vec<&'static str> {
    ALL_PROVIDERS.into_iter().map(Provider::as_str).collect()
}

/// The providers `--harness` and `--no-harness` choose (`canon-0-38-provider-option`): `None` when neither is given, `Some` of an empty list for
/// `--no-harness`, else the names given, sorted, without duplicates (a name written twice is taken once). The argument stage admits only
/// the four names, so a name that is none of them is the caller's own error, not a value to take.
pub fn harness_flags(names: &[String], none: bool) -> Result<Option<Vec<Provider>>, SkillsError> {
    if none {
        return Ok(Some(Vec::new()));
    }
    if names.is_empty() {
        return Ok(None);
    }
    let mut providers = Vec::new();
    for name in names {
        providers.push(
            ALL_PROVIDERS
                .into_iter()
                .find(|provider| provider.descriptor().name == name)
                .ok_or_else(|| SkillsError::InvalidProvider(name.clone()))?,
        );
    }
    providers.sort();
    providers.dedup();
    Ok(Some(providers))
}

/// The providers whose marker directory (`.claude`, `.codex`, `.omp`,
/// `.pi`) exists in `target_dir`, in stable order. `.agents` is not a
/// marker: other tools use it too (0.17 D5).
pub fn detected_providers(target_dir: &Path) -> Vec<Provider> {
    ALL_PROVIDERS
        .into_iter()
        .filter(|provider| {
            provider
                .descriptor()
                .markers
                .iter()
                .any(|marker| target_dir.join(marker).is_dir())
        })
        .collect()
}

/// The shape a `skills:` section must have, for diagnostics.
const SKILLS_SECTION_SHAPE: &str =
    "`skills: { providers: [claude, codex, omp, pi] }`, any subset, `[]` for none";

/// Why `canon.yaml`'s `skills:` section cannot be read or rewritten.
#[derive(Debug, thiserror::Error)]
pub enum SkillsConfigError {
    /// `canon.yaml` is not YAML.
    #[error("canon.yaml is not valid YAML: {0}")]
    Yaml(#[source] serde_yaml::Error),
    /// `skills:` is not [`SKILLS_SECTION_SHAPE`].
    #[error("canon.yaml `skills:` section is malformed (expected {shape}): {0}", shape = SKILLS_SECTION_SHAPE)]
    Section(#[source] serde_yaml::Error),
    /// `skills.providers` names a harness canon does not ship for.
    #[error("canon.yaml `skills.providers` names `{0}`; expected any of claude, codex, omp, pi")]
    UnknownProvider(String),
    /// The rewritten section would not read back as the chosen providers.
    #[error(
        "could not rewrite the `skills:` section of canon.yaml safely; set it by hand to `skills: {{ providers: [{providers}] }}`"
    )]
    Unrewritable {
        /// The chosen providers, comma-separated.
        providers: String,
    },
}

fn configured_providers_in(text: &str) -> Result<Option<Vec<Provider>>, SkillsConfigError> {
    let doc: serde_yaml::Value = serde_yaml::from_str(text).map_err(SkillsConfigError::Yaml)?;
    let Some(section) = doc.get("skills") else {
        return Ok(None);
    };
    let raw: canon_model::files::canon_yaml::SkillsSection =
        serde_yaml::from_value(section.clone()).map_err(SkillsConfigError::Section)?;
    let mut providers = Vec::new();
    for name in &raw.providers {
        let provider = ALL_PROVIDERS
            .into_iter()
            .find(|provider| provider.as_str() == name)
            .ok_or_else(|| SkillsConfigError::UnknownProvider(name.clone()))?;
        providers.push(provider);
    }
    providers.sort();
    providers.dedup();
    Ok(Some(providers))
}

/// `skills.providers` from the `canon.yaml` at `canon_yaml`: `None` when
/// the file or its `skills:` key is absent. A present section that is not
/// [`SKILLS_SECTION_SHAPE`], or names an unknown provider, fails loud.
pub fn configured_providers(canon_yaml: &Path) -> Result<Option<Vec<Provider>>, SkillsConfigError> {
    let Ok(text) = fs::read_to_string(canon_yaml) else {
        return Ok(None);
    };
    configured_providers_in(&text)
}

/// The comment `canon init` and [`rewrite_skills_section`] put above a
/// `skills:` section.
pub const SKILLS_CONFIG_COMMENT: &str = "\
# Harnesses the canon skill is installed for: any of claude, codex, omp, pi
# (`[]` for none). `canon skills-install`, `canon skills-check` and `canon skills-doctor`
# follow this list; `canon skills-install --harness <name>` (once per name) or `--no-harness` rewrites it.
";

/// `skills:\n  providers: [claude, omp]\n`.
pub fn skills_config_block(providers: &[Provider]) -> String {
    format!(
        "skills:\n  providers: [{}]\n",
        providers
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// `text` with its top-level `skills:` section replaced by
/// [`skills_config_block`] (appended under [`SKILLS_CONFIG_COMMENT`] when
/// absent). Every other byte is kept, and the inserted lines end with the
/// file's own newline (`\r\n` when the file uses it, else `\n`). The
/// section is the `skills:` line and the indented lines after it; a blank
/// line belongs to it only when an indented line follows. The result is
/// refused unless it parses to exactly `providers` with every other key
/// unchanged.
pub(crate) fn rewrite_skills_section(
    text: &str,
    providers: &[Provider],
) -> Result<String, SkillsConfigError> {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let block = skills_config_block(providers).replace('\n', newline);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let rewritten = if let Some(start) = lines.iter().position(|line| line.starts_with("skills:")) {
        let mut end = start + 1;
        let mut cursor = start + 1;
        while let Some(line) = lines.get(cursor) {
            if line.trim().is_empty() {
                cursor += 1;
            } else if line.starts_with(' ') || line.starts_with('\t') {
                cursor += 1;
                end = cursor;
            } else {
                break;
            }
        }
        format!(
            "{}{block}{}",
            lines[..start].concat(),
            lines[end..].concat()
        )
    } else {
        let mut out = text.to_string();
        if !out.is_empty() {
            if !out.ends_with('\n') {
                out.push_str(newline);
            }
            out.push_str(newline);
        }
        out.push_str(&SKILLS_CONFIG_COMMENT.replace('\n', newline));
        out.push_str(&block);
        out
    };
    let refuse = || SkillsConfigError::Unrewritable {
        providers: providers
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    };
    let without_skills = |text: &str| -> Option<serde_yaml::Value> {
        let mut doc: serde_yaml::Value = serde_yaml::from_str(text).ok()?;
        if let Some(map) = doc.as_mapping_mut() {
            map.remove("skills");
        }
        Some(doc)
    };
    let rest_kept = matches!((without_skills(text), without_skills(&rewritten)), (Some(before), Some(after)) if before == after);
    if !rest_kept
        || configured_providers_in(&rewritten)
            .ok()
            .flatten()
            .as_deref()
            != Some(providers)
    {
        return Err(refuse());
    }
    Ok(rewritten)
}

/// The `canon.yaml` in `target_dir` and its text with `skills.providers`
/// set to `providers`; `None` when there is no `canon.yaml` or it already
/// holds exactly that list.
pub(crate) fn planned_config(
    target_dir: &Path,
    providers: &[Provider],
) -> Result<Option<(PathBuf, String)>, SkillsError> {
    let path = target_dir.join("canon.yaml");
    if !path.is_file() {
        return Ok(None);
    }
    let text = read_to_string(&path)?;
    if configured_providers_in(&text).ok().flatten().as_deref() == Some(providers) {
        return Ok(None);
    }
    let rewritten = rewrite_skills_section(&text, providers)?;
    Ok(Some((path, rewritten)))
}

/// The providers a skills command serves (0.17 D5), first match wins:
/// an explicit `--harness` or `--no-harness`; `canon.yaml`'s `skills.providers`; the
/// providers the install lock records (a repo set up before 0.17); the
/// marker directories present. Nothing undetected is ever added, so the
/// result may be empty.
pub fn select_providers(
    target_dir: &Path,
    flag: Option<&[Provider]>,
) -> Result<ProviderSelection, SkillsError> {
    if let Some(providers) = flag {
        return Ok(ProviderSelection {
            providers: providers.to_vec(),
            origin: ProviderOrigin::Flag,
        });
    }
    if let Some(providers) = configured_providers(&target_dir.join("canon.yaml"))? {
        return Ok(ProviderSelection {
            providers,
            origin: ProviderOrigin::Config,
        });
    }
    // A lock canon cannot parse leaves the choice to detection; `check`
    // and `doctor` still report the lock itself.
    if let Some(manifest) = load_manifest(target_dir).ok().flatten() {
        let mut providers = Vec::new();
        for name in &manifest.providers {
            providers.push(Provider::parse(name)?);
        }
        providers.sort();
        providers.dedup();
        return Ok(ProviderSelection {
            providers,
            origin: ProviderOrigin::Lock,
        });
    }
    Ok(ProviderSelection {
        providers: detected_providers(target_dir),
        origin: ProviderOrigin::Detected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skills_section_refusals_are_errors() {
        configured_providers_in("skills:\n  providers: [vim]\n").unwrap_err();
        configured_providers_in("skills: 3\n").unwrap_err();
        configured_providers_in("skills: [\n").unwrap_err();
        assert!(
            std::error::Error::source(&configured_providers_in("skills: 3\n").unwrap_err())
                .is_some()
        );
    }
}
