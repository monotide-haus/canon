//! The records that name a scenario, of the ledger and the archive, found through the index: what keeps a number taken once
//! no `.feature` file declares it (#467). Of the evidence only the files that name a wanted scenario are opened, and no
//! review or divergence the index already knows.

use std::path::{Path, PathBuf};

use canon_model::RecordKind;
use canon_store::git_tier::GitTier;

use super::{archived_evidence, hold, keys, sweep_evidence, sweep_kind, Facts, Index, ARCHIVE};
use crate::cli_error::CliError;

/// What one record says it is of.
pub(crate) struct Naming {
    pub(crate) kind: RecordKind,
    /// None for evidence written before records named a spec root.
    pub(crate) project: Option<String>,
    pub(crate) scenario: String,
}

/// Every evidence, review and divergence record of the ledger `ledger` of `repo` and of its archive whose scenario `wanted`
/// takes. A file that does not read names none here: the gate check refuses it.
///
/// # Errors
/// When the records cannot be listed or read.
pub(crate) fn naming(
    repo: &Path,
    ledger: &Path,
    wanted: &dyn Fn(&str) -> bool,
) -> Result<Vec<Naming>, CliError> {
    let unread = || {
        crate::read_cause::repo_error(format!(
            "the records under `{}` cannot be read, so whether a scenario number is free cannot be told",
            ledger.display()
        ))
    };
    // the index file is parsed once for all the sweeps
    let _held = hold();
    let tier = GitTier::new(ledger);
    let mut named = evidence(repo, ledger, &tier, wanted).ok_or_else(unread)?;
    let archive = tier.archive_tier();
    let sides = [(Some(&tier), "ledger"), (archive.as_ref(), ARCHIVE)];
    for (tier, side) in sides {
        let Some(tier) = tier else { continue };
        for kind in [RecordKind::Review, RecordKind::Divergence] {
            let mut index = Index::open(repo);
            let files = sweep_kind(&mut index, tier, side, kind).ok_or_else(unread)?;
            index.save_part(repo, &format!("{side}/kind={}/", kind.as_str()), &files);
            named.extend(files.iter().filter_map(keys).filter_map(|keys| {
                Some(Naming {
                    kind,
                    project: keys.project.clone(),
                    scenario: keys.scenario.clone().filter(|id| wanted(id))?,
                })
            }));
        }
    }
    Ok(named)
}

/// The evidence records among them: the lines in force, the superseded ones and the archive's.
fn evidence(
    repo: &Path,
    ledger: &Path,
    tier: &GitTier,
    wanted: &dyn Fn(&str) -> bool,
) -> Option<Vec<Naming>> {
    let mut index = Index::open(repo);
    let (files, _) = sweep_evidence(tier, &mut index)?;
    index.save_part(repo, "ledger/kind=evidence/", &files);
    let of_ledger: Vec<_> = files
        .iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Evidence(facts) => Some((file.path.as_path(), facts)),
            _ => None,
        })
        .collect();
    let archived = archived_evidence(repo, ledger)?;
    let mut of_archive: Vec<(&PathBuf, _)> = archived.iter().collect();
    of_archive.sort_unstable_by_key(|(path, _)| *path);
    let of_archive: Vec<_> = of_archive
        .into_iter()
        .map(|(path, facts)| (path.as_path(), facts))
        .collect();
    let read = tier
        .evidence_sides(&of_ledger, &of_archive, &|_, scenario| {
            scenario.is_some_and(wanted)
        })
        .ok()?;
    let records = read
        .ledger
        .0
        .iter()
        .map(|(_, raw)| raw)
        .chain(&read.archive.records);
    Some(
        records
            .filter_map(|raw| {
                Some(Naming {
                    kind: RecordKind::Evidence,
                    project: raw.0["project_id"].as_str().map(str::to_string),
                    scenario: raw.0["scenario_id"].as_str()?.to_string(),
                })
            })
            .collect(),
    )
}
