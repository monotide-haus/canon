//! The scenarios of the spec roots as items, and those a row lists below it.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use canon_model::files::canon_yaml::ItemSource;
use canon_model::{paths, ProjectId, RecordKind, ScenarioId, ScenarioState};
use canon_store::snapshot::Snapshot;
use serde::Deserialize as _;

use super::reading::Reading;
use super::{invalid, Item, Source, SourceKind, SCENARIOS};
use crate::cli_error::CliError;

/// The scenarios a person retired or superseded, by the id of the item, each with what replaced it.
fn closed_scenarios(repo: &Path) -> Result<HashMap<String, Vec<String>>, CliError> {
    let records = Snapshot::new(&repo.join(paths::LEDGER_DIR));
    let read = records
        .ledger(RecordKind::ScenarioState)
        .map_err(|error| crate::read_cause::repo_error(error.to_string()))?;
    // one that does not read is the gate's to report
    let states = read
        .records
        .iter()
        .filter_map(|raw| ScenarioState::deserialize(&raw.0).ok());
    let id = |root: &ProjectId, scenario: &ScenarioId| {
        format!("{SCENARIOS}#{}/{}", root.as_str(), scenario.as_str())
    };
    Ok(states
        .map(|state| {
            let by = state.superseded_by.iter();
            let by = by.map(|by| id(&state.project_id, by)).collect();
            (id(&state.project_id, &state.scenario_id), by)
        })
        .collect())
}

impl Reading<'_> {
    /// Reads the scenarios of every spec root. `all` are the configured sources.
    pub(crate) fn scenarios(&mut self, all: &[ItemSource]) -> Result<(), CliError> {
        let repo = self.files.repo;
        let before = self.found.items.len();
        let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))
            .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
        let mut linked: HashMap<String, Vec<String>> = HashMap::new();
        let root_ids: Vec<String> = roots.iter().map(|root| root.id.to_string()).collect();
        for root in roots {
            let mut files: Vec<_> = canon_fmt::util::feature_files(&root.root).collect();
            files.sort();
            for file in files {
                let shown = file
                    .strip_prefix(repo)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                let scanned = crate::inventory::feature_file_scan(&file).ok_or_else(|| {
                    invalid(&shown, "the feature file cannot be read as UTF-8 text")
                })?;
                for scenario in &scanned.scan.scenarios {
                    let mut above: Vec<String> = Vec::new();
                    for flow in &scenario.flow_tags {
                        let Some((change, _)) = flow.split_once('.') else {
                            continue;
                        };
                        if !linked.contains_key(change) {
                            let (sections, old) = self.linked(change, all)?;
                            linked.insert(change.to_string(), sections);
                            if !old.is_empty() {
                                self.found.old_places.insert(change.to_string(), old);
                            }
                        }
                        for section in &linked[change] {
                            if !above.contains(section) {
                                above.push(section.clone());
                            }
                        }
                    }
                    let id = format!("{SCENARIOS}#{}/{}", root.id, scenario.scenario_id);
                    let mut changes: Vec<String> = Vec::new();
                    for flow in &scenario.flow_tags {
                        if let Some((change, _)) = flow.split_once('.') {
                            if !changes.iter().any(|held| held == change) {
                                changes.push(change.to_string());
                            }
                        }
                    }
                    self.found.changes.insert(id.clone(), changes);
                    self.found.items.push(Item {
                        id,
                        source: SCENARIOS.to_string(),
                        title: scenario.title.clone(),
                        above,
                        path: Some(shown.clone()),
                        line: None,
                        pointer: None,
                    });
                }
            }
        }
        if !self.found.rows.is_empty() {
            self.list_below_rows(&root_ids, before)?;
        }
        self.found.sources.push(Source {
            id: SCENARIOS.to_string(),
            kind: SourceKind::Scenarios,
            items: self.found.items.len() - before,
            headings_without_id: None,
            retired: None,
        });
        Ok(())
    }

    /// Puts the scenarios each row lists below it, and what stands in the place of a superseded one of those below it. The
    /// scenarios are the items from `before` on; `roots` are the ids of the spec roots.
    fn list_below_rows(&mut self, roots: &[String], before: usize) -> Result<(), CliError> {
        let closed = closed_scenarios(self.files.repo)?;
        let scenarios: HashMap<String, usize> = self.found.items[before..]
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), before + index))
            .collect();
        // those a brief already puts below a row
        let mut linked: HashMap<String, Vec<String>> = HashMap::new();
        for index in scenarios.values() {
            let scenario = &self.found.items[*index];
            for above in &scenario.above {
                if self.found.rows.contains_key(above) {
                    linked
                        .entry(above.clone())
                        .or_default()
                        .push(scenario.id.clone());
                }
            }
        }
        // by the id of the row, so that the order of `above` does not change between calls
        let mut ids: Vec<&String> = self.found.rows.keys().collect();
        ids.sort_unstable();
        let ids: Vec<String> = ids.into_iter().cloned().collect();
        let prefix = format!("{SCENARIOS}#");
        for id in ids {
            let Some(row) = self.found.rows.get_mut(&id) else {
                continue;
            };
            // each with what it was written as
            let mut open: Vec<(String, String)> = row
                .listed
                .iter()
                .map(|written| {
                    let full = match roots {
                        _ if written.starts_with(&prefix) => written.clone(),
                        [root] => format!("{prefix}{root}/{written}"),
                        _ => written.clone(),
                    };
                    (full, written.clone())
                })
                .collect();
            row.closed_listed = open
                .iter()
                .filter(|(full, _)| closed.contains_key(full))
                .map(|(full, _)| full.clone())
                .collect();
            let mut below = linked.remove(&id).unwrap_or_default();
            below.sort_unstable();
            open.extend(below.into_iter().map(|full| (full.clone(), full)));
            open.reverse();
            let mut seen = HashSet::new();
            while let Some((full, written)) = open.pop() {
                if !seen.insert(full.clone()) {
                    continue;
                }
                if let Some(by) = closed.get(&full) {
                    open.extend(by.iter().map(|by| (by.clone(), by.clone())));
                } else if let Some(index) = scenarios.get(&full) {
                    let above = &mut self.found.items[*index].above;
                    if !above.contains(&id) {
                        above.push(id.clone());
                    }
                } else {
                    row.unknown.push(written);
                }
            }
        }
        self.found.closed = closed;
        Ok(())
    }
}
