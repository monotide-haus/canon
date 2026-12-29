//! The list of stale evidence (0.70, `canon-0-70-stale-paths`, #130): of each scenario whose evidence the code moved
//! under, the changed paths, in `canon status` (per subject) and `canon gate check`. Both build their groups here, from
//! what the judgement read: [`StaleCell`] for the commits, [`Gap`] for an approved chore. Nothing here judges, so a
//! violation, a demand and an exit status are what they are without the list.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::rc::Rc;

use canon_gate::freshness::{latest_evidence, scenario_evidence};
use canon_gate::lint::{Level, RuleId};
use canon_gate::staleness::StaleCell;
use canon_gate::GateContext;
use canon_model::path_glob::Glob;
use canon_model::{Scenario, Sha, Subject, SubjectStatus};
use schemars::JsonSchema;
use serde::Serialize;

use crate::reverify::{CodeTreeMemo, Gap};
use crate::status::SubjectSummary;

/// How many changed paths a text names before it counts the rest.
const PATHS_SHOWN: usize = 3;

/// Why the evidence of a group is stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StaleCause {
    /// A surface the evidence declared changed.
    DeclaredSurface,
    /// More commits since the evidence than `max_commits_behind`.
    CommitsBehind,
    /// Latest default-branch `ci_run` failed, skipped, or omitted the bound test.
    CiRun,
    /// An approved chore asks for new evidence.
    Chore,
}

/// A scenario whose evidence is stale.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
pub struct StaleScenario {
    pub project: String,
    pub scenario: String,
}

/// The scenarios whose evidence is stale for one cause, commit, chore, scope and list of changed paths.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StaleEvidence {
    pub cause: StaleCause,
    pub scenarios: Vec<StaleScenario>,
    /// The commit the evidence names; absent when it names none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Every changed path, sorted; absent when they cannot be known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    /// The chore change that asks, for `chore`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// The `code_scopes` key of the scenarios, for a `chore` whose scope stands for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// For `commits_behind`: the commits since the evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits_behind: Option<u32>,
    /// For `commits_behind`: the ceiling they pass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_commits_behind: Option<u32>,
    /// `true` for a group the level of its rule lets pass.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub warn_only: bool,
    /// The level of the rule that calls the evidence stale.
    #[serde(skip)]
    pub level: Level,
    /// What lets the group pass, for the text of the list.
    #[serde(skip)]
    pub let_past: Option<String>,
}

type Paths = Option<Rc<Vec<String>>>;

/// What the scenarios of one group share.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key<'a> {
    cause: StaleCause,
    level: Level,
    change: Option<&'a str>,
    commit: Option<&'a str>,
    scope: Option<&'a str>,
    /// Commits behind and the ceiling.
    behind: Option<(u32, u32)>,
    paths: Paths,
}

/// What tells the code of a repository from the rest of its work tree.
struct NotCode {
    /// Where the repository is in its work tree: git names a path from the top of that tree.
    prefix: Vec<u8>,
    roots: Vec<String>,
    exclude: Vec<Glob>,
}

impl NotCode {
    /// `None` when git or the settings cannot be read.
    fn of(repo: &Path) -> Option<Self> {
        Some(Self {
            prefix: crate::git_rev::work_tree_prefix(repo).ok()?,
            roots: crate::git_rev::spec_root_prefixes(repo).ok()?,
            exclude: crate::code_scopes::compile(&crate::git_rev::code_exclude(repo).ok()?),
        })
    }

    /// Whether the file git names `path` is code. As in the code tree, what lies outside the repository's own directory is.
    fn is_code(&self, path: &str) -> bool {
        path.as_bytes()
            .strip_prefix(self.prefix.as_slice())
            .is_none_or(|own| crate::git_rev::is_code(own, &self.roots, &self.exclude))
    }
}

/// What builds the lists of one command. It reads nothing until a list has something in it.
pub(crate) struct Listing<'a> {
    repo: &'a Path,
    ctx: &'a GateContext,
    code_tree: &'a CodeTreeMemo,
    /// The declared scenarios by id.
    declared: OnceCell<HashMap<&'a str, Vec<&'a Scenario>>>,
    not_code: OnceCell<Option<NotCode>>,
    /// The code paths committed since each base commit.
    committed: RefCell<HashMap<Sha, Paths>>,
}

impl<'a> Listing<'a> {
    pub(crate) fn new(repo: &'a Path, ctx: &'a GateContext, code_tree: &'a CodeTreeMemo) -> Self {
        Self {
            repo,
            ctx,
            code_tree,
            declared: OnceCell::new(),
            not_code: OnceCell::new(),
            committed: RefCell::default(),
        }
    }

    fn declared(&self, id: &str) -> &[&'a Scenario] {
        self.declared
            .get_or_init(|| {
                let mut by_id: HashMap<&str, Vec<&Scenario>> = HashMap::new();
                for scenario in canon_gate::spec_coverage::latest_scenarios(self.ctx) {
                    by_id
                        .entry(scenario.scenario_id.as_str())
                        .or_default()
                        .push(scenario);
                }
                by_id
            })
            .get(id)
            .map_or(&[], Vec::as_slice)
    }

    /// The code among `paths`, those committed since `base`: without canon's records and `code.exclude`.
    fn committed(&self, base: &Sha, paths: Option<&[String]>) -> Paths {
        if let Some(known) = self.committed.borrow().get(base) {
            return known.clone();
        }
        let not_code = self.not_code.get_or_init(|| NotCode::of(self.repo));
        let code = paths.zip(not_code.as_ref()).map(|(paths, not_code)| {
            Rc::new(
                paths
                    .iter()
                    .filter(|path| not_code.is_code(path))
                    .cloned()
                    .collect(),
            )
        });
        self.committed
            .borrow_mut()
            .insert(base.clone(), code.clone());
        code
    }

    /// The groups of the `cells` whose scenario is of a subject `keep` takes, and of the chore `gaps`.
    pub(crate) fn groups<'k>(
        &'k self,
        cells: &'k [StaleCell],
        gaps: &[&'k Gap],
        keep: impl Fn(Option<&str>) -> bool,
    ) -> Vec<StaleEvidence> {
        let mut groups: BTreeMap<Key<'k>, BTreeSet<StaleScenario>> = BTreeMap::new();
        for cell in cells {
            let of_project = |scenario: &&&Scenario| {
                cell.project
                    .as_ref()
                    .is_none_or(|project| *project == scenario.project_id)
            };
            let mut owners: Vec<(&str, Option<&str>)> = self
                .declared(&cell.scenario)
                .iter()
                .filter(of_project)
                .map(|s| {
                    let subject = s.subject_id.as_ref().map(canon_model::SubjectId::as_str);
                    (s.project_id.as_str(), subject)
                })
                .collect();
            if owners.is_empty() {
                owners.extend(cell.project.as_ref().map(|p| (p.as_str(), None)));
            }
            owners.retain(|(_, subject)| keep(*subject));
            for (project, _) in owners {
                let scenario = StaleScenario {
                    project: project.to_string(),
                    scenario: cell.scenario.clone(),
                };
                let key = |cause, behind, paths| Key {
                    cause,
                    level: cell.level,
                    change: None,
                    commit: Some(cell.commit.as_str()),
                    scope: None,
                    behind,
                    paths,
                };
                if !cell.surface.is_empty() {
                    let paths = Some(Rc::new(cell.surface.clone()));
                    groups
                        .entry(key(StaleCause::DeclaredSurface, None, paths))
                        .or_default()
                        .insert(scenario.clone());
                }
                if let Some(behind) = &cell.behind {
                    let paths = self.committed(&cell.commit, behind.paths.as_deref());
                    let counts = Some((behind.commits, behind.max));
                    groups
                        .entry(key(StaleCause::CommitsBehind, counts, paths))
                        .or_default()
                        .insert(scenario.clone());
                }
                if cell.ci_run.is_some() {
                    groups
                        .entry(key(StaleCause::CiRun, None, None))
                        .or_default()
                        .insert(scenario);
                }
            }
        }
        for gap in gaps {
            let Some(change) = &gap.chore else { continue };
            for (project, id) in &gap.scenarios {
                let Some(scenario) = self
                    .declared(id)
                    .iter()
                    .find(|s| s.project_id.as_str() == project)
                else {
                    continue;
                };
                let evidence = scenario_evidence(self.ctx, scenario);
                let latest = latest_evidence(&evidence);
                let commit = latest
                    .and_then(|e| e.evidence_sha.as_ref())
                    .map(Sha::as_str);
                let hit = gap
                    .hits
                    .iter()
                    .find(|hit| hit.project == *project && hit.scenario == *id);
                let paths = match hit {
                    Some(hit) => Some(Rc::new(hit.paths.clone())),
                    None => latest.and_then(|e| {
                        self.code_tree.changed(
                            self.repo,
                            e.evidence_sha.as_ref()?.as_str(),
                            e.code_tree.as_deref()?,
                        )
                    }),
                };
                let key = Key {
                    cause: StaleCause::Chore,
                    level: gap.level,
                    change: Some(change.as_str()),
                    commit,
                    scope: hit.map(|hit| hit.key.as_str()),
                    behind: None,
                    paths,
                };
                groups.entry(key).or_default().insert(StaleScenario {
                    project: project.clone(),
                    scenario: id.clone(),
                });
            }
        }
        let let_past = |cause: StaleCause, level: Level| {
            (!level.blocks()).then(|| match cause {
                StaleCause::Chore => format!("{}: {level}", RuleId::EVIDENCE_REVERIFY),
                StaleCause::CiRun => format!("{}: {level}", RuleId::CI_RUN_STALE),
                _ => format!("{}: {level}", RuleId::EVIDENCE_STALE),
            })
        };
        let mut listed: Vec<StaleEvidence> = groups
            .into_iter()
            .map(|(key, scenarios)| StaleEvidence {
                cause: key.cause,
                scenarios: scenarios.into_iter().collect(),
                commit: key.commit.map(str::to_string),
                paths: key.paths.map(Rc::unwrap_or_clone),
                change: key.change.map(str::to_string),
                scope: key.scope.map(str::to_string),
                commits_behind: key.behind.map(|(commits, _)| commits),
                max_commits_behind: key.behind.map(|(_, max)| max),
                warn_only: !key.level.blocks(),
                level: key.level,
                let_past: let_past(key.cause, key.level),
            })
            .collect();
        // by what a reader sees, not by the commit ids
        listed.sort_by(|a, b| (a.cause, &a.scenarios).cmp(&(b.cause, &b.scenarios)));
        listed
    }
}

/// Gives each summary of `canon status` the list of its subject's stale evidence: the `cells` of its scenarios, and the
/// groups of the chore demand the report states of it.
pub(crate) fn attach(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    cells: &[StaleCell],
    summaries: &mut [(&Subject, SubjectSummary)],
) {
    let listing = Listing::new(repo, ctx, code_tree);
    for (subject, summary) in summaries {
        // a shipped subject states a chore demand only where its gate is red
        let shipped = if subject.status == SubjectStatus::Shipped && !summary.red.is_empty() {
            crate::reverify::chore_gaps(repo, ctx, code_tree, subject, subject.status)
        } else {
            Vec::new()
        };
        let gaps: Vec<&Gap> = summary.reverify.iter().chain(&shipped).collect();
        let id = subject.subject_id.as_str();
        let mut groups = listing.groups(cells, &gaps, |owner| owner == Some(id));
        groups.retain(|group| group.level >= Level::Warn);
        summary.stale_evidence = groups;
    }
}

/// The text of a list, each line led by `indent`; nothing for an empty one, nor for a group below `warn`. A commit is written whole: the print of the
/// text shows it short.
pub(crate) fn text(groups: &[StaleEvidence], indent: &str) -> String {
    let mut out = String::new();
    let groups: Vec<&StaleEvidence> = groups
        .iter()
        .filter(|group| group.level >= Level::Warn)
        .collect();
    if groups.is_empty() {
        return out;
    }
    let scenarios: BTreeSet<&StaleScenario> =
        groups.iter().flat_map(|group| &group.scenarios).collect();
    let _ = writeln!(
        out,
        "{indent}stale evidence: code moved under {} scenario(s)",
        scenarios.len()
    );
    for group in groups {
        let ids = group
            .scenarios
            .iter()
            .map(|s| s.scenario.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let _ = write!(out, "{indent}  {ids} — ");
        match group.cause {
            StaleCause::DeclaredSurface => out.push_str("declared surface"),
            StaleCause::CommitsBehind => {
                let _ = write!(
                    out,
                    "{} commits behind (max {})",
                    group.commits_behind.unwrap_or_default(),
                    group.max_commits_behind.unwrap_or_default()
                );
            }
            StaleCause::CiRun => out.push_str("latest default-branch ci_run"),
            StaleCause::Chore => {
                let _ = write!(out, "chore {}", group.change.as_deref().unwrap_or_default());
            }
        }
        if let Some(commit) = &group.commit {
            let _ = write!(out, ", since {commit}");
        }
        out.push_str(": ");
        match group.paths.as_deref() {
            None => out.push_str("changed paths unknown"),
            Some([]) => out.push_str("no code path changed"),
            Some(paths) => {
                out.push_str(&paths[..paths.len().min(PATHS_SHOWN)].join(", "));
                if paths.len() > PATHS_SHOWN {
                    let _ = write!(out, ", … {} more", paths.len() - PATHS_SHOWN);
                }
            }
        }
        if let Some(why) = &group.let_past {
            let _ = write!(out, " ({why})");
        }
        out.push('\n');
    }
    out
}
