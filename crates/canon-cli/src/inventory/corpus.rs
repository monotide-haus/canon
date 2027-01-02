//! The `.feature` corpus of a spec root: its scenarios, tags, steps digests and the memo of files already read.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_model::ids::SpecDigest;
use canon_model::{ProjectId, ScenarioId, ScenarioStep};

use super::roots::load_spec_roots_with_former;
use crate::migrate_legacy_pins::SpecSources;

/// Scan `root`'s `kind=feature/` corpus for every well-formed
/// `(scenario_id, title, source_digest)` triple the `.feature` files
/// there declare — the SAME walk [`sync_one_root`](super::sync::sync_one_root) performs to decide
/// what to materialize, factored out so a plugin overlay source (s16
/// P4, `canon_cli::plugin_sync::PortingOverlaySource`) can derive the
/// IDENTICAL `(project_id, scenario_id)` universe `canon inventory
/// sync` would index from the SAME root, without a second,
/// independently-maintained copy of this walk (`plugin_sync`'s own
/// module doc: "for every `(project_id, scenario_id)` `canon
/// inventory sync` would index").
pub fn scan_feature_corpus(root: &Path) -> Vec<(ScenarioId, String, SpecDigest)> {
    scan_feature_corpus_detailed(root)
        .into_iter()
        .map(|s| (s.scenario_id, s.title, s.source_digest))
        .collect()
}

/// The `.feature` files of the spec root at `root` that hold their `Feature:` line and no scenario yet
/// ([`canon_fmt::check::is_fresh_feature_stub`]), relative to it and in path order. They are left out of the scenario
/// index.
pub(crate) fn fresh_stubs(root: &Path) -> Vec<PathBuf> {
    let mut stubs: Vec<PathBuf> = canon_fmt::util::feature_files(root)
        .filter(|path| {
            feature_file_scan(path).is_some_and(|file| {
                // only a file with no scenario is read again
                file.scan.scenario_ids.is_empty()
                    && std::fs::read_to_string(path).is_ok_and(|text| {
                        canon_fmt::check::is_fresh_feature_stub(&text, &file.scan)
                    })
            })
        })
        .map(|path| canon_fmt::util::relative(root, &path))
        .collect();
    stubs.sort();
    stubs
}

/// One scanned `.feature` scenario before materialization: the paired
/// `(scenario_id, title, source_digest)` plus raw axis/namespace tags
/// the scan lexed for it (s36/s49).
#[derive(Debug, Clone)]
pub struct ScannedScenario {
    /// The `.feature` file the scenario was scanned from.
    pub path: PathBuf,
    pub scenario_id: ScenarioId,
    pub title: String,
    pub source_digest: SpecDigest,
    /// This scenario's own digest (0.15 D1); `None` only when the digest
    /// walk found no block for a tag the scan paired.
    pub scenario_digest: Option<SpecDigest>,
    pub steps_digest: Option<SpecDigest>,
    pub subject_tags: Vec<String>,
    pub lane_tags: Vec<String>,
    pub case_tags: Vec<String>,
    pub proof_tags: Vec<String>,
    pub unknown_namespace_tags: Vec<String>,
    /// The scenario's steps in source order (0.30); empty when the file has
    /// none for it or the Gherkin parser refused the file ([`Self::steps_error`]).
    pub steps: Vec<ScenarioStep>,
    /// Why the Gherkin parser refused the file, when it did: the sync says
    /// the steps are not indexed.
    pub steps_error: Option<String>,
}

/// The full walk both [`scan_feature_corpus`] and [`sync_one_root`](super::sync::sync_one_root)
/// derive from — one place that reads the `.feature` corpus, so the
/// scenario universe and the subject-tag pairing can never drift apart.
pub fn scan_feature_corpus_detailed(root: &Path) -> Vec<ScannedScenario> {
    let mut scanned = Vec::new();
    for path in canon_fmt::util::feature_files(root) {
        let Some(file) = feature_file_scan(&path) else {
            continue;
        };
        for candidate in &file.scan.scenarios {
            if let Ok(scenario_id) = ScenarioId::parse(&candidate.scenario_id) {
                scanned.push(ScannedScenario {
                    path: path.clone(),
                    scenario_id,
                    title: candidate.title.clone(),
                    source_digest: file.source_digest.clone(),
                    scenario_digest: file.scenario_digests.get(&candidate.scenario_id).cloned(),
                    steps_digest: file.steps_digests.get(&candidate.scenario_id).cloned(),
                    subject_tags: candidate.subject_tags.clone(),
                    lane_tags: candidate.lane_tags.clone(),
                    case_tags: candidate.case_tags.clone(),
                    proof_tags: candidate.proof_tags.clone(),
                    unknown_namespace_tags: candidate.unknown_namespace_tags.clone(),
                    steps: file
                        .steps
                        .as_ref()
                        .ok()
                        .and_then(|steps| steps.get(&candidate.scenario_id))
                        .cloned()
                        .unwrap_or_default(),
                    steps_error: file.steps.as_ref().err().map(ToString::to_string),
                });
            }
        }
    }
    scanned
}

/// One `.feature` file as the Gherkin scan reads it.
#[derive(Debug)]
pub struct FeatureFileScan {
    pub scan: canon_fmt::gherkin::FeatureScan,
    pub source_digest: SpecDigest,
    pub scenario_digests: BTreeMap<String, SpecDigest>,
    pub steps_digests: BTreeMap<String, SpecDigest>,
    /// The steps by scenario id, or why the Gherkin parser refused the file.
    pub steps: Result<BTreeMap<String, Vec<ScenarioStep>>, canon_fmt::steps::StepsError>,
}

/// What each `.feature` file scanned to, by path, while its size and
/// modification time are unchanged ([`canon_store::git_tier::FileStamp`]).
/// One command scans the corpus for the staleness check, the refresh,
/// the status, the gate and the brief's flow coverage; an unchanged file
/// is read and lexed once, and an edited or new one is read again.
static FEATURE_MEMO: std::sync::LazyLock<std::sync::Mutex<BTreeMap<PathBuf, MemoEntry>>> =
    std::sync::LazyLock::new(Default::default);

type MemoEntry = (
    canon_store::git_tier::FileStamp,
    std::sync::Arc<FeatureFileScan>,
);

/// The digest of the steps each scenario of spec root `project` has (0.68), by id: what evidence of it records. In the
/// files as they stand, or in the commit `at` names; the root's former places are read there too, for a commit from before
/// `canon migrate` moved it. A scenario that is not there has no entry. `None` where there is no text to read: no such root, or
/// one outside the repository, which no commit holds.
pub(crate) fn steps_digests(
    repo: &Path,
    project: &ProjectId,
    at: Option<&str>,
) -> Result<Option<BTreeMap<String, SpecDigest>>, crate::cli_error::CliError> {
    let roots = load_spec_roots_with_former(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    let Some((root, former)) = roots.into_iter().find(|(root, _)| &root.id == project) else {
        return Ok(None);
    };
    let Some(sha) = at else {
        return Ok(Some(
            scan_feature_corpus_detailed(&root.root)
                .into_iter()
                .filter_map(|scanned| {
                    Some((
                        scanned.scenario_id.as_str().to_string(),
                        scanned.steps_digest?,
                    ))
                })
                .collect(),
        ));
    };
    if root.root.strip_prefix(repo).is_err() {
        return Ok(None);
    }
    let unread = |error: String| {
        crate::read_cause::repo_error(format!(
            "the scenarios at commit {sha} cannot be read: {error}"
        ))
    };
    let mut objects = crate::cat_file::CatFile::spawn(repo).map_err(|e| unread(e.to_string()))?;
    let mut digests = BTreeMap::new();
    // where it is now comes last, so that it answers over a former place
    for dir in former.into_iter().chain([root.root]) {
        let Ok(dir) = dir.strip_prefix(repo) else {
            continue;
        };
        let dir = match dir.to_string_lossy().replace('\\', "/") {
            dir if dir.is_empty() => ".".to_string(),
            dir => dir,
        };
        let files = crate::migrate_legacy_pins::list_feature_files(repo, sha, &dir)
            .map_err(|e| unread(e.to_string()))?
            .ok_or_else(|| unread(format!("this clone lacks a tree of `{dir}`")))?;
        for file in files {
            let (_, bytes) = objects
                .read(&file)
                .map_err(|e| unread(e.to_string()))?
                .ok_or_else(|| unread(format!("this clone lacks a file of `{dir}`")))?;
            if let Ok(text) = std::str::from_utf8(&bytes) {
                digests.extend(canon_fmt::gherkin::feature_digests(text).steps);
            }
        }
    }
    Ok(Some(digests))
}

/// The scan of the `.feature` file at `path`; `None` when it cannot be
/// read or is not UTF-8 (the file holds no scenario).
pub fn feature_file_scan(path: &Path) -> Option<std::sync::Arc<FeatureFileScan>> {
    let stamp = std::fs::metadata(path)
        .ok()
        .and_then(|metadata| canon_store::git_tier::FileStamp::of(&metadata));
    if let Some(stamp) = stamp {
        let memo = FEATURE_MEMO
            .lock()
            .expect("feature-file memo lock poisoned");
        if let Some((_, file)) = memo.get(path).filter(|(seen, _)| *seen == stamp) {
            return Some(std::sync::Arc::clone(file));
        }
    }
    let bytes = canon_store::eio::read(path).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let digests = canon_fmt::gherkin::feature_digests(text);
    let file = std::sync::Arc::new(FeatureFileScan {
        scan: canon_fmt::gherkin::scan(text),
        source_digest: canon_fmt::gherkin::source_digest(&bytes),
        scenario_digests: digests.scenarios,
        steps_digests: digests.steps,
        steps: canon_fmt::steps::scenario_steps(text),
    });
    if let Some(stamp) = stamp {
        FEATURE_MEMO
            .lock()
            .expect("feature-file memo lock poisoned")
            .insert(path.to_path_buf(), (stamp, std::sync::Arc::clone(&file)));
    }
    Some(file)
}

/// Each scenario's current `.feature` file and the directories each spec
/// root's history lives under, relative to `repo`: the root now, then its
/// `former_roots` (where `canon migrate` moved it from). A root outside
/// the repo has no history to read and is left out, and so is a former
/// root outside it; an unusable `specs:` section leaves everything out,
/// so every pre-0.15 review stays unchecked (not pinned) rather than misjudged. Read
/// only by `canon migrate`'s review pinning ([`crate::migrate_pins`]).
pub(crate) fn spec_sources(repo: &Path) -> SpecSources {
    let mut sources = SpecSources::default();
    let Ok(roots) = load_spec_roots_with_former(&repo.join("canon.yaml")) else {
        return sources;
    };
    for (root, former) in roots {
        let Ok(relative) = root.root.strip_prefix(repo) else {
            continue;
        };
        let dirs = std::iter::once(relative.to_path_buf()).chain(
            former
                .iter()
                .filter_map(|dir| dir.strip_prefix(repo).ok().map(Path::to_path_buf)),
        );
        sources.roots.insert(root.id.clone(), dirs.collect());
        for scanned in scan_feature_corpus_detailed(&root.root) {
            if let Ok(file) = scanned.path.strip_prefix(repo) {
                sources
                    .files
                    .insert((root.id.clone(), scanned.scenario_id), file.to_path_buf());
            }
        }
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    use crate::inventory::sync::tests::write_clean_feature;

    /// A `.feature` file scanned twice in one process is read again when
    /// it changed, even under a settled timestamp.
    #[test]
    fn a_repeated_feature_scan_sees_an_edited_file() {
        let dir = TempDir::new().unwrap();
        write_clean_feature(dir.path(), "game", "art", "01", "First title");
        let path = dir.path().join("kind=feature/area=game/art.feature");
        let age = |secs: u64| {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(secs))
                .unwrap();
        };
        age(3600);
        let before = scan_feature_corpus_detailed(dir.path());
        assert_eq!(
            before.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
            ["First title"]
        );

        write_clean_feature(dir.path(), "game", "art", "01", "Other title");
        age(3595);
        let after = scan_feature_corpus_detailed(dir.path());
        assert_eq!(
            after.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
            ["Other title"]
        );
    }
}
