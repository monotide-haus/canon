//! What the records of the ledger and the archive say of a scenario number, found through the index: what keeps it taken
//! once no `.feature` file declares it (#467). Of the evidence only the files that name the number are opened, and of the
//! others of its surface only the archived ones, once records name it. No review or divergence the index knows is opened.

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::{ProjectId, RecordKind, ScenarioId};
use canon_store::git_tier::GitTier;
use canon_store::outline::ArchivedFacts;

use super::{
    keys, sweep_archived_evidence, sweep_evidence, sweep_kind, Bodies, Facts, Index, ARCHIVE,
};
use crate::cli_error::CliError;
use crate::scenario_state::of_root;

/// The records of one spec root around a scenario number.
#[derive(Default)]
pub(crate) struct Numbers {
    /// The kind of each evidence, review and divergence record that names the scenario.
    pub(crate) records: Vec<RecordKind>,
    /// The scenarios of its surface that records name; empty while none names it.
    pub(crate) taken: BTreeSet<String>,
}

/// What the ledger `ledger` of `repo` and its archive say of `scenario` in spec root `project`; evidence written before
/// records named a spec root is of every root. A file that does not read names nothing here: the gate check refuses it.
///
/// # Errors
/// When the records cannot be listed or read.
pub(crate) fn numbers(
    repo: &Path,
    ledger: &Path,
    project: &ProjectId,
    scenario: &ScenarioId,
) -> Result<Numbers, CliError> {
    read(repo, ledger, project.as_str(), scenario.as_str()).ok_or_else(|| {
        crate::read_cause::repo_error(format!(
            "the records under `{}` cannot be read, so whether a scenario number is free cannot be told",
            ledger.display()
        ))
    })
}

fn read(repo: &Path, ledger: &Path, project: &str, scenario: &str) -> Option<Numbers> {
    // one index for every sweep, written once
    let mut index = Index::open(repo);
    let tier = GitTier::new(ledger);
    let archive = tier.archive_tier()?;
    let (of_ledger, _) = sweep_evidence(&tier, &mut index)?;
    let of_archive = sweep_archived_evidence(&archive, &mut index)?;
    let mut others = Vec::new();
    for (tier, side) in [(&tier, "ledger"), (&archive, ARCHIVE)] {
        for kind in [RecordKind::Review, RecordKind::Divergence] {
            others.push((
                kind,
                sweep_kind(&mut index, tier, side, kind, Bodies::Kept)?,
            ));
        }
    }

    let lines: Vec<_> = of_ledger
        .iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Evidence(facts) => Some((file.path.as_path(), facts)),
            _ => None,
        })
        .collect();
    let archived: Vec<(&Path, &ArchivedFacts)> = of_archive
        .iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Archived(facts) => Some((file.path.as_path(), facts)),
            _ => None,
        })
        .collect();
    let of_project = |named: Option<&str>| of_root(named, project);
    // the reviews and divergences of the spec root, and the scenario each names
    let decided = || {
        others.iter().flat_map(|(kind, files)| {
            files.iter().filter_map(keys).filter_map(|keys| {
                let id = keys.scenario.as_deref()?;
                of_project(keys.project.as_deref()).then_some((*kind, id))
            })
        })
    };

    let read = tier
        .evidence_sides(&lines, &archived, &|_, id| id == Some(scenario))
        .ok()?;
    let attested = read
        .ledger
        .0
        .iter()
        .map(|(_, raw)| raw)
        .chain(&read.archive.records)
        .filter(|raw| of_project(raw.0["project_id"].as_str()))
        .map(|_| RecordKind::Evidence);
    let mut numbers = Numbers {
        records: attested
            .chain(
                decided()
                    .filter(|(_, id)| *id == scenario)
                    .map(|(kind, _)| kind),
            )
            .collect(),
        taken: BTreeSet::new(),
    };

    if !numbers.records.is_empty() {
        let surface = scenario.rfind('.').map_or(scenario, |at| &scenario[..=at]);
        let on_surface = |id: Option<&str>| id.is_some_and(|id| id.starts_with(surface));
        // the ledger's lines say it themselves; only the archived files of the surface are opened
        let older = tier
            .evidence_sides(&[], &archived, &|_, id| on_surface(id))
            .ok()?;
        numbers.taken = lines
            .iter()
            .flat_map(|(_, facts)| facts.lines())
            .filter(|line| of_project(line.project()))
            .filter_map(|line| line.subjects().1)
            .chain(
                older
                    .archive
                    .records
                    .iter()
                    .filter(|raw| of_project(raw.0["project_id"].as_str()))
                    .filter_map(|raw| raw.0["scenario_id"].as_str()),
            )
            .chain(decided().map(|(_, id)| id))
            .filter(|id| id.starts_with(surface))
            .map(str::to_string)
            .collect();
    }

    let swept: Vec<_> = of_ledger
        .into_iter()
        .chain(of_archive)
        .chain(others.into_iter().flat_map(|(_, files)| files))
        .collect();
    let prefixes = [
        "ledger/kind=evidence/",
        "ledger/kind=review/",
        "ledger/kind=divergence/",
        "archive/kind=evidence/",
        "archive/kind=review/",
        "archive/kind=divergence/",
    ];
    // what is still held of the swept kinds stands for a file that is gone
    for prefix in prefixes {
        index.forget(prefix);
    }
    index.save_part(repo, prefixes[0], &swept);
    Some(numbers)
}
