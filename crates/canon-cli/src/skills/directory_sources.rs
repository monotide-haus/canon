//! Sources without `SKILL.src.md`: discovery, their lock and their per-skill install.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::disk::content_hash;
use super::disk::read_to_string;
use super::disk::write_file;
use super::disk::write_file_under;
use super::error::SkillsError;
use super::layout::provider_skill_root;
use super::provider::Provider;
use super::DiscoveredSkill;
use super::InstallReport;
use super::InstalledSkill;
use super::Lock;
use super::LockEntry;

pub fn discover_skills(source_dir: &Path) -> Result<Vec<DiscoveredSkill>, SkillsError> {
    if !source_dir.is_dir() {
        return Err(SkillsError::SourceNotFound(source_dir.to_path_buf()));
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(source_dir).map_err(|source| SkillsError::Io {
        path: source_dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| SkillsError::Io {
            path: source_dir.to_path_buf(),
            source,
        })?;
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if entry.path().join("SKILL.md").is_file() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let skill_md_path = source_dir.join(&name).join("SKILL.md");
            Ok(DiscoveredSkill {
                name,
                content: read_to_string(&skill_md_path)?,
                skill_md_path,
            })
        })
        .collect()
}

fn load_lock(source_dir: &Path) -> Result<Lock, SkillsError> {
    let lock_path = source_dir.join(".install-lock.json");
    if !lock_path.is_file() {
        return Ok(Lock::default());
    }
    let raw = read_to_string(&lock_path)?;
    serde_json::from_str(&raw).map_err(|source| SkillsError::LockParse {
        path: lock_path,
        source,
    })
}

fn write_lock(source_dir: &Path, lock: &Lock) -> Result<(), SkillsError> {
    let mut json = serde_json::to_string_pretty(lock).expect("Lock serialization is infallible");
    json.push('\n');
    write_file(&source_dir.join(".install-lock.json"), &json)
}

pub(crate) fn install_legacy(
    source_dir: &Path,
    target_dir: &Path,
    dry_run: bool,
) -> Result<InstallReport, SkillsError> {
    let discovered = discover_skills(source_dir)?;
    let previous_lock = load_lock(source_dir)?;
    let mut new_skills = BTreeMap::new();
    let mut installed = Vec::with_capacity(discovered.len());
    for skill in &discovered {
        let hash = content_hash(skill.content.as_bytes());
        let (version, changed) = match previous_lock.skills.get(&skill.name) {
            Some(prev) if prev.content_hash == hash => (prev.version, false),
            Some(prev) => (prev.version + 1, true),
            None => (1, true),
        };
        new_skills.insert(
            skill.name.clone(),
            LockEntry {
                content_hash: hash,
                version,
            },
        );
        for provider in [Provider::Claude, Provider::Codex]
            .into_iter()
            .filter(|_| !dry_run)
        {
            write_file_under(
                target_dir,
                &provider_skill_root(target_dir, provider)
                    .join(&skill.name)
                    .join("SKILL.md"),
                &skill.content,
            )?;
        }
        installed.push(InstalledSkill {
            name: skill.name.clone(),
            version,
            changed,
        });
    }
    let lock = Lock { skills: new_skills };
    if !dry_run {
        write_lock(source_dir, &lock)?;
    }
    Ok(InstallReport { installed, lock })
}
