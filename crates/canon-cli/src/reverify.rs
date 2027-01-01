//! Re-verification before shipping (0.22 D2, #72, #77): one freshness
//! rule, [`canon_gate::review_gate::scenarios_without_evidence_after`],
//! with two triggers. A subject cannot ship while one of its evidenced
//! scenarios has no evidence recorded after a trigger:
//!
//! - a blocker finding closed `fixed` (trigger: when it was closed `fixed`); that
//!   half lives in the gate's `review-missing` rule
//!   ([`canon_gate::review_gate::FixedBlocker::waits`]) and keeps blocking
//!   under `open-blocker`. One that a brief review raised can wait for a
//!   brief review instead ([`brief_waits`], [`crate::brief_findings`]), and one
//!   closed since 0.68 also waits for a look at its fix ([`look_waits`]);
//! - an approved chore change on the subject (trigger: its approval time,
//!   [`crate::brief::approved_at`]); this half needs the change's
//!   `brief.md`, so it is read here, from the repo.
//!
//! A chore approval asks only where the code changed (0.28 D11, #116): a
//! scenario whose latest evidence was recorded on the current code tree
//! (`git_rev::code_tree`) needs no new evidence, so a docs-only chore needs
//! its change-level review alone.
//!
//! A chore whose approval recorded the code tree (0.37,
//! [`crate::brief::approval_tree`]) asks for no evidence at all while that
//! tree is the current code tree: the chore changed no code since the human
//! approved it, whatever tree each scenario's latest evidence is on. The
//! change-level review is still asked, and it must be of that code
//! ([`canon_gate::review_gate::change_review_gap`]'s `on_tree`): a review that
//! saw other code (the same brief approved again over code that came after
//! the review) does not count. An approval with no recorded tree
//! (written before 0.37, or with no git commit) keeps the rule above.
//!
//! A scenario with a code scope (0.38, [`crate::code_scopes`], the policy's
//! `code_scopes`) asks nothing of the chore when no path that differs between
//! the code tree of its latest evidence and the code tree now lies in the scope
//! ([`crate::git_rev::TreeDiffer`]); a path that does asks for it, and the
//! refusal names the path. No scope, no recorded tree and an old tree that
//! cannot be had keep the rule above: the exemption stands only when the
//! difference was computed.
//!
//! New evidence stales a pinned review, so the re-review follows with no
//! rule of its own. Every refusal names the scenarios and leads with ONE batch
//! command, [`canon_gate::remedy::batch_commands`]: `canon evidence add-all
//! --report junit:a.xml --report junit:b.xml --role
//! implementer`, built from the report paths bound to the subject's latest
//! evidence.

use std::path::Path;

use canon_gate::asked::{at_target, covers};
use canon_gate::freshness::{
    latest_evidence, scenario_evidence, scenarios_without_evidence_after_on_code,
};
use canon_gate::lint::{At, Level, RuleId, Settings};
use canon_gate::remedy::{
    batch_commands, brief_review_step, is_reverify, is_scoped_reverify, look_step, reverify_remedy,
    reverify_scenarios, scoped_reverify_remedy,
};
use canon_gate::review_gate::{
    BriefStep, FixedBlocker, Look, Waits, change_review_gap, waiting_blockers, wants_distinct_actor,
};
use canon_gate::spec_coverage::subject_change_ids;
use canon_gate::{FailureClass, GateContext, Violation};
use canon_ingest::contract::Standing;
use canon_model::files::brief::Kind;
use canon_model::{ChangeId, Review, Scenario, Subject, SubjectStatus};
use chrono::{DateTime, SecondsFormat, Utc};

use crate::brief_bind::Judge;

/// What a re-verification gap waits on.
#[derive(Debug, Clone)]
pub struct Gap {
    /// `blocker finding <change>#<round>.<seq> closed fixed` or
    /// `chore change <slug> approved`.
    pub trigger: String,
    pub since: DateTime<Utc>,
    /// The `(project_id, scenario_id)` pairs with no evidence after `since`.
    pub scenarios: Vec<(String, String)>,
    /// The finding names its scenarios (0.24.1, #87), so only `scenarios`
    /// need evidence, one `canon evidence add --scenario` each; the
    /// rest of the suite is not asked for.
    pub scoped: bool,
    /// The batch command(s) that clear a whole-suite gap: one `canon evidence
    /// add `evidence add-all` --report …` (one per spec root when the repo has
    /// several), built from the reports the scenarios' latest evidence bound.
    /// Empty when that evidence bound no report, and for a scoped gap.
    pub commands: Vec<String>,
    /// The chore change whose approval triggered the gap, when it is a chore.
    pub chore: Option<ChangeId>,
    /// The scoped scenarios among `scenarios` and the changed paths that put each in
    /// the gap (0.38 code scopes).
    pub hits: Vec<ScopeHit>,
    /// The `code_scopes` key of each scenario the chore does not ask for by scope.
    pub exempt: Vec<String>,
    /// The level of the rule that asks for the evidence.
    pub level: Level,
    remedy: String,
}

impl Gap {
    fn pairs(&self) -> Vec<(&str, &str)> {
        self.scenarios
            .iter()
            .map(|(project, id)| (project.as_str(), id.as_str()))
            .collect()
    }

    /// The gap of `scenarios` after `trigger`, with its commands built from `ctx`.
    fn new(
        repo: &Path,
        ctx: &GateContext,
        trigger: String,
        since: DateTime<Utc>,
        scenarios: Vec<(String, String)>,
        scoped: bool,
        chore: Option<ChangeId>,
    ) -> Self {
        let pairs: Vec<(&str, &str)> = scenarios
            .iter()
            .map(|(project, id)| (project.as_str(), id.as_str()))
            .collect();
        let multi_root = multi_root(repo);
        let (commands, remedy) = if scoped {
            (Vec::new(), scoped_reverify_remedy(&pairs))
        } else {
            (
                batch_commands(ctx, &pairs, multi_root),
                reverify_remedy(ctx, &pairs, multi_root),
            )
        };
        Gap {
            trigger,
            since,
            scenarios,
            scoped,
            commands,
            chore,
            hits: Vec::new(),
            exempt: Vec::new(),
            level: Level::Error,
            remedy,
        }
    }

    /// The `canon evidence add` step this gap names: the batch for the
    /// whole suite, the per-scenario command for a scoped finding.
    pub fn remedy(&self) -> &str {
        &self.remedy
    }

    /// The `canon status` steps for this gap: the batch command(s) for the
    /// whole suite; for a scoped finding, the first scenario's own command
    /// (`evidence add` takes one scenario; the next follows once it is
    /// evidenced).
    pub fn commands(&self) -> Vec<String> {
        if let Some((project, id)) = self.scoped.then(|| self.scenarios.first()).flatten() {
            return vec![format!(
                "canon evidence add --project {project} --scenario {id} --report <junit|cucumber|swift-testing>:<path> --role implementer"
            )];
        }
        if self.commands.is_empty() {
            return vec![format!(
                "canon evidence add-all --project {} --report <junit|cucumber|swift-testing>:<path> --role implementer",
                self.project()
            )];
        }
        self.commands.clone()
    }

    /// `N evidenced scenario(s) (a, b, c, … k more)`.
    pub fn scenario_list(&self) -> String {
        reverify_scenarios(&self.pairs())
    }

    /// The project to pass to `--project`.
    pub fn project(&self) -> &str {
        self.scenarios
            .first()
            .map_or("<root>", |(project, _)| project.as_str())
    }

    /// The step's text for `subject` in `canon status`.
    pub fn why(&self, subject: &str) -> String {
        format!(
            "{subject}: {} (since {}) and {} evidenced scenario(s) ({}) have no evidence recorded after it{}; the ship guard refuses until each does. {}; a review stays current while the scenario's verdict and checks are unchanged",
            self.trigger,
            self.since.to_rfc3339_opts(SecondsFormat::Secs, true),
            self.scenarios.len(),
            self.scenario_list(),
            self.scope_note(),
            if self.scoped {
                "The finding names these scenarios, so evidence for each of them alone is enough"
            } else {
                "Run the whole suite again; a scenario last evidenced on the code as it stands needs nothing"
            }
        )
    }

    /// What the code scopes say about this gap (0.38): the changed paths in scope that
    /// ask for each scoped scenario, and how many scenarios the scopes let go. Each
    /// part starts with `; `; empty when no scope played a part.
    pub fn scope_note(&self) -> String {
        let mut note = String::new();
        // Scenarios with the same scope and the same changed paths are one group.
        let mut groups: Vec<(&str, &[String], Vec<&str>)> = Vec::new();
        for hit in &self.hits {
            match groups
                .iter_mut()
                .find(|(key, paths, _)| *key == hit.key && *paths == hit.paths.as_slice())
            {
                Some((_, _, scenarios)) => scenarios.push(&hit.scenario),
                None => groups.push((&hit.key, &hit.paths, vec![&hit.scenario])),
            }
        }
        for (key, paths, scenarios) in groups {
            let shown = scenarios
                .iter()
                .take(3)
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let scenarios = match scenarios.len().saturating_sub(3) {
                0 => shown,
                more => format!("{shown}, … {more} more"),
            };
            let first = paths
                .iter()
                .take(PATHS_SHOWN)
                .map(|p| format!("`{p}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let more = match paths.len().saturating_sub(PATHS_SHOWN) {
                0 => String::new(),
                more => format!(", … {more} more"),
            };
            note.push_str(&format!(
                "; {scenarios} changed in scope `{key}`: {} path(s) ({first}{more})",
                paths.len()
            ));
        }
        if !self.exempt.is_empty() {
            let mut keys = self.exempt.clone();
            keys.sort();
            keys.dedup();
            note.push_str(&format!("; {} scenario(s) need nothing from this chore: no path in their code scope ({}) changed since their evidence", self.exempt.len(), keys.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")));
        }
        note
    }
}

/// An approved chore or fix change of a subject.
struct ChoreApproval {
    change: ChangeId,
    kind: Kind,
    /// When it was approved.
    at: DateTime<Utc>,
    /// Its brief as it reads now.
    text: String,
    /// The code tree the approval recorded (0.37); `None` for an approval
    /// from before 0.37 or one written with no git commit.
    tree: Option<String>,
}

impl ChoreApproval {
    /// Whether the approval saw the code as it is now (0.37): then the change
    /// touched no code since, so it asks for no evidence. An approval that
    /// recorded no tree, or a work tree whose tree cannot be computed, is
    /// never that: the time rule stands.
    fn saw(&self, current: Option<&str>) -> bool {
        matches!((self.tree.as_deref(), current), (Some(then), Some(now)) if then == now)
    }
}

/// The approved chore and fix changes among `subject`'s adopted changes, each with
/// its approval time, the code tree the approval recorded and its brief as
/// it reads now. A change whose brief is not approved (or whose
/// approval line carries no readable time) triggers nothing.
fn chore_approvals(repo: &Path, ctx: &GateContext, subject: &Subject) -> Vec<ChoreApproval> {
    subject_change_ids(ctx, subject)
        .into_iter()
        .filter_map(|change| {
            let text = std::fs::read_to_string(crate::brief::canon_brief(repo, &change)?).ok()?;
            let kind = canon_ingest::brief::parse(&text).kind;
            if !matches!(kind, Kind::Chore | Kind::Fix)
                || !crate::brief::approval_in(repo, &ctx.change_states, &change, &text).approved()
            {
                return None;
            }
            let head = crate::change_state::approved_head(&ctx.change_states, &change)?;
            Some(ChoreApproval {
                change,
                kind,
                at: head.envelope.at,
                text,
                tree: head.code_tree,
            })
        })
        .collect()
}

/// What `canon status` and `canon gate check` warn about the policy's code scopes (0.38 F5): a
/// pattern that matches no file of the code tree, a key that matches no scenario, a key that
/// is not a map of lists. Nothing for a policy that declares no scope. Never a refusal.
pub fn scope_warnings(repo: &Path, ctx: &GateContext, code_tree: &CodeTreeMemo) -> Vec<String> {
    let scopes = crate::code_scopes::CodeScopes::read(repo);
    if !scopes.declares() {
        return Vec::new();
    }
    let files = code_tree.files(repo);
    scopes.warnings(
        files,
        canon_gate::spec_coverage::latest_scenarios(ctx)
            .into_iter()
            .map(|s| &s.scenario_id),
    )
}

/// The paths that changed between an evidence record's code tree and now, when that is known.
type Changed = Option<std::rc::Rc<Vec<String>>>;

/// The changed paths a refusal names for one scope before it counts the rest.
const PATHS_SHOWN: usize = 3;

/// The code tree as it is now, computed at most once per command and only
/// when a subject with an approved chore needs it (`git add -A` over the
/// work tree is the cost). Errors (no git work tree) read as `None`, the
/// same as [`crate::git_rev::code_tree`] failing for the time-rule-only case.
/// It holds the working tree's code in a scratch object directory, so the tree
/// id and a code scope's comparisons of an evidence record's code with it
/// (0.38) come from the one reading of the work tree.
#[derive(Debug)]
pub struct CodeTreeMemo {
    /// Whether the tree id alone is taken from the trees kept between calls ([`crate::git_rev::kept_worktree_tree`]).
    kept: bool,
    /// That id, while nothing has asked for more.
    tree: std::cell::OnceCell<Option<String>>,
    differ: std::cell::OnceCell<Option<crate::git_rev::TreeDiffer>>,
    changed: std::cell::RefCell<std::collections::HashMap<(String, String), Changed>>,
    files: std::cell::OnceCell<Option<Vec<String>>>,
    live: std::cell::RefCell<std::collections::HashMap<String, bool>>,
}

impl CodeTreeMemo {
    /// A memo that computes the tree on first use.
    pub fn lazy() -> Self {
        Self {
            kept: false,
            tree: std::cell::OnceCell::new(),
            differ: std::cell::OnceCell::new(),
            changed: std::cell::RefCell::default(),
            files: std::cell::OnceCell::new(),
            live: std::cell::RefCell::default(),
        }
    }

    /// [`Self::lazy`] for `canon status`, the steps after a write and the gate check, whose tree id comes from the kept
    /// ones.
    pub fn kept() -> Self {
        Self {
            kept: true,
            ..Self::lazy()
        }
    }

    /// The code tree now, had on first use.
    pub fn get(&self, repo: &Path) -> Option<&str> {
        if self.kept && self.differ.get().is_none() {
            let taken = self
                .tree
                .get_or_init(|| crate::git_rev::kept_worktree_tree(repo));
            if let Some(tree) = taken {
                return Some(tree);
            }
        }
        // what has to be computed is computed once, for the files too
        self.differ(repo).map(crate::git_rev::TreeDiffer::tree)
    }

    fn differ(&self, repo: &Path) -> Option<&crate::git_rev::TreeDiffer> {
        self.differ
            .get_or_init(|| crate::git_rev::TreeDiffer::new(repo).ok())
            .as_ref()
    }

    /// The paths that changed between the code tree `recorded` of commit `sha` and the
    /// working tree's; `None` when that cannot be known ([`crate::git_rev::TreeDiffer::changed_since`]).
    pub(crate) fn changed(
        &self,
        repo: &Path,
        sha: &str,
        recorded: &str,
    ) -> Option<std::rc::Rc<Vec<String>>> {
        let key = (sha.to_string(), recorded.to_string());
        if let Some(known) = self.changed.borrow().get(&key) {
            return known.clone();
        }
        let found = self
            .differ(repo)
            .and_then(|differ| differ.changed_since(sha, recorded))
            .map(std::rc::Rc::new);
        self.changed.borrow_mut().insert(key, found.clone());
        found
    }

    /// The files of the working tree's code, for the checks of the scope declarations.
    pub fn files(&self, repo: &Path) -> Option<&[String]> {
        self.files
            .get_or_init(|| {
                self.differ(repo)
                    .and_then(crate::git_rev::TreeDiffer::files)
            })
            .as_deref()
    }

    /// Whether the scope `key` stands: one of its patterns matches a file of the code tree
    /// ([`crate::code_scopes::live`]).
    fn key_live(&self, repo: &Path, key: &str, patterns: &[String]) -> bool {
        if let Some(known) = self.live.borrow().get(key) {
            return *known;
        }
        let live = crate::code_scopes::live(patterns, self.files(repo));
        self.live.borrow_mut().insert(key.to_string(), live);
        live
    }
}

/// Whether `change` is an approved chore whose approval recorded the code tree
/// that is the current code tree (0.37): `canon status` says so on the chore's
/// line. The tree is computed only for an approval that recorded one.
pub fn tree_unchanged(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    change: &ChangeId,
) -> bool {
    let Some(text) =
        crate::brief::canon_brief(repo, change).and_then(|path| std::fs::read_to_string(path).ok())
    else {
        return false;
    };
    if !(crate::brief_check::is_chore(&text) || crate::brief_check::is_fix(&text))
        || !crate::brief::approval_in(repo, &ctx.change_states, change, &text).approved()
    {
        return false;
    }
    let Some(head) = crate::change_state::approved_head(&ctx.change_states, change) else {
        return false;
    };
    let Some(recorded) = head.code_tree.as_deref() else {
        return false;
    };
    code_tree.get(repo) == Some(recorded)
}

/// Every unmet chore trigger of `subject`, at the level of `evidence-reverify` for a subject at `target`: one that is there is
/// judged by when the chore was approved, a move there by the policy in force. A chore whose approval recorded
/// the code tree that is the current one (0.37) triggers nothing: the code is
/// as the approval saw it, whatever tree the scenarios' evidence is on.
pub fn chore_gaps(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
    target: SubjectStatus,
) -> Vec<Gap> {
    let rule = RuleId::EVIDENCE_REVERIFY;
    if ctx.policy.lint.now(rule).level == Level::Off {
        return Vec::new();
    }
    judged(repo, ctx, code_tree, subject)
        .into_iter()
        .filter_map(|judged| {
            let mut gap = judged.gap?;
            gap.level = ctx.lint(
                rule,
                || at_target(subject, target, || gap.since),
                judged.change.as_str(),
                |_| true,
            )?;
            Some(gap)
        })
        .collect()
}

/// A scenario a chore asks evidence for although it is scoped (0.38): paths that
/// changed since its latest evidence lie in its scope.
#[derive(Debug, Clone)]
pub struct ScopeHit {
    pub project: String,
    pub scenario: String,
    /// The `code_scopes` key the scenario's scope came from.
    pub key: String,
    /// The changed paths in the scope, sorted.
    pub paths: Vec<String>,
}

/// What a chore or fix asks of one subject, and what it does not ask for by code scope.
struct Judged {
    change: ChangeId,
    kind: Kind,
    gap: Option<Gap>,
    /// The `code_scopes` key of each scenario the chore or fix does not ask for by scope.
    exempt: Vec<String>,
}

/// How one scenario fares against its code scope.
enum Scoped {
    /// No scope, or no diff could be had: the 0.37 rule stands.
    Unscoped,
    /// No path in the scope changed since the latest evidence.
    Exempt(String),
    /// A path in the scope changed.
    Changed(ScopeHit),
}

fn scoped(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    scopes: &crate::code_scopes::CodeScopes,
    scenario: &Scenario,
) -> Scoped {
    let Some((key, patterns)) = scopes.of(&scenario.scenario_id) else {
        return Scoped::Unscoped;
    };
    // A key none of whose patterns matches a file of the code tree declares no scope (fail closed: a misspelt pattern never exempts).
    if !code_tree.key_live(repo, key, patterns) {
        return Scoped::Unscoped;
    }
    let evidence = scenario_evidence(ctx, scenario);
    let Some(latest) = latest_evidence(&evidence) else {
        return Scoped::Unscoped;
    };
    let (Some(sha), Some(tree)) = (latest.evidence_sha.as_ref(), latest.code_tree.as_deref())
    else {
        return Scoped::Unscoped;
    };
    let Some(changed) = code_tree.changed(repo, sha.as_str(), tree) else {
        return Scoped::Unscoped;
    };
    let globs = crate::code_scopes::compile(patterns);
    let inside: Vec<String> = changed
        .iter()
        .filter(|path| globs.iter().any(|glob| glob.matches(path)))
        .cloned()
        .collect();
    if inside.is_empty() {
        Scoped::Exempt(key.to_string())
    } else {
        Scoped::Changed(ScopeHit {
            project: scenario.project_id.as_str().to_string(),
            scenario: scenario.scenario_id.as_str().to_string(),
            key: key.to_string(),
            paths: inside,
        })
    }
}

/// The one rule behind [`chore_gaps`] and [`chore_exemptions`] (0.38): the 0.37
/// set of scenarios a chore asks evidence for, less each scenario with a code
/// scope whose paths changed since its latest evidence lie all outside it.
fn judged(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
) -> Vec<Judged> {
    let approvals = chore_approvals(repo, ctx, subject);
    if approvals.is_empty() {
        return Vec::new();
    }
    // The code as it is now (D11): a scenario last evidenced on it needs nothing.
    // No git work tree means nothing to compare, and the time rule stands.
    let current = code_tree.get(repo);
    let scopes = crate::code_scopes::CodeScopes::read(repo);
    approvals
        .into_iter()
        .filter(|approval| !approval.saw(current))
        .map(
            |ChoreApproval {
                 change,
                 kind,
                 at: since,
                 ..
             }| {
                let mut needed: Vec<(String, String)> = Vec::new();
                let mut hits = Vec::new();
                let mut exempt = Vec::new();
                for scenario in scenarios_without_evidence_after_on_code(
                    ctx,
                    &subject.subject_id,
                    since,
                    current,
                ) {
                    match scoped(repo, ctx, code_tree, &scopes, scenario) {
                        Scoped::Exempt(key) => exempt.push(key),
                        Scoped::Changed(hit) => {
                            hits.push(hit);
                            needed.push((
                                scenario.project_id.as_str().to_string(),
                                scenario.scenario_id.as_str().to_string(),
                            ));
                        }
                        Scoped::Unscoped => needed.push((
                            scenario.project_id.as_str().to_string(),
                            scenario.scenario_id.as_str().to_string(),
                        )),
                    }
                }
                let gap = (!needed.is_empty()).then(|| {
                    let mut gap = Gap::new(
                        repo,
                        ctx,
                        format!("{} change `{}` approved", kind.as_str(), change.as_str()),
                        since,
                        needed,
                        false,
                        Some(change.clone()),
                    );
                    gap.hits = hits;
                    gap.exempt.clone_from(&exempt);
                    gap
                });
                Judged {
                    change,
                    kind,
                    gap,
                    exempt,
                }
            },
        )
        .collect()
}

/// The scenarios an approved chore or fix of `subject` does not ask evidence for by code scope (0.38),
/// per change: its kind, how many scenarios, and by which `code_scopes` keys, sorted. `canon status` says it on the
/// change's line and `canon gate check` as an advisory.
pub fn chore_exemptions(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
) -> Vec<(ChangeId, Kind, usize, Vec<String>)> {
    judged(repo, ctx, code_tree, subject)
        .into_iter()
        .filter(|j| !j.exempt.is_empty())
        .map(|j| {
            let mut keys = j.exempt.clone();
            keys.sort();
            keys.dedup();
            (j.change, j.kind, j.exempt.len(), keys)
        })
        .collect()
}

/// Whether `canon.yaml` configures several spec roots, which makes
/// `--project` required on the commands the hints name.
fn multi_root(repo: &Path) -> bool {
    crate::inventory::load_spec_roots(&repo.join("canon.yaml")).is_ok_and(|roots| roots.len() > 1)
}

/// Whether the brief pin of a chore's sign-off stands for the brief `text`
/// (0.62): its contract is the one the review read. When not, what changed,
/// or why a 0.61 pin's text cannot be had.
fn pin_stands(judge: &Judge, review: &Review, text: &str) -> Result<(), String> {
    let Some(pins) = &review.pins else {
        return Err("it pins no brief".to_string());
    };
    match judge.standing(
        pins.scenario_digest.as_str(),
        review.brief_read.as_ref(),
        text,
    ) {
        Standing::Stands { .. } => Ok(()),
        Standing::Changed(changes) => Err(format!("its brief changed since the review: {changes}")),
        Standing::Unrecoverable => Err(format!(
            "its brief changed since the review, and {}",
            crate::brief_bind::unrecoverable(judge.shallow())
        )),
    }
}

/// The approved chore changes of `subject` that lack a qualifying
/// change-level review (0.23 D5), each with why, where that holds its ship: for `canon status`.
pub fn chore_review_gaps(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
) -> Vec<(ChangeId, String)> {
    unreviewed_chores(repo, ctx, code_tree, subject, subject.status)
        .into_iter()
        .filter(|(.., level)| level.blocks())
        .map(|(change, _, why, _)| (change, why))
        .collect()
}

/// The approved chore and fix changes that lack a change-level review, each with its kind, why and the level of
/// `review-missing`; `target` as in [`chore_gaps`]. Only where the scope of the rule holds `shipped`: a repo with no
/// review policy asks no one to review. A change that asks for no evidence because its approval saw the current code
/// tree (0.37) needs a review of that code ([`change_review_gap`]'s `on_tree`).
fn unreviewed_chores(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
    target: SubjectStatus,
) -> Vec<(ChangeId, Kind, String, Level)> {
    let rule = RuleId::REVIEW_MISSING;
    let asked = |settings: &Settings| covers(settings, rule, Some(SubjectStatus::Shipped));
    let now = ctx.policy.lint.settings_at(At::Now);
    if now.rule(rule).level == Level::Off || !asked(now) {
        return Vec::new();
    }
    let distinct = wants_distinct_actor(now, rule);
    let approvals = chore_approvals(repo, ctx, subject);
    // Computed only for an approval that recorded a tree.
    let current = approvals
        .iter()
        .any(|approval| approval.tree.is_some())
        .then(|| code_tree.get(repo))
        .flatten();
    approvals
        .into_iter()
        .filter(|approval| !reviewed_scenario_by_scenario_since(ctx, subject, approval.at))
        .filter_map(|approval| {
            let on_tree = if approval.saw(current) {
                approval.tree.as_deref()
            } else {
                None
            };
            let judge = Judge::new(repo, &approval.change);
            let stands = |review: &Review| -> Result<(), String> {
                let judge = judge.as_ref().map_err(|e| e.message().to_string())?;
                pin_stands(judge, review, &approval.text)
            };
            let gap = |distinct_actor| {
                change_review_gap(
                    ctx,
                    subject,
                    &approval.change,
                    &stands,
                    distinct_actor,
                    on_tree,
                )
            };
            let why = gap(distinct)?;
            let level = ctx.lint(
                rule,
                || at_target(subject, target, || approval.at),
                approval.change.as_str(),
                |settings| {
                    let wanted = wants_distinct_actor(settings, rule);
                    asked(settings) && (wanted == distinct || gap(wanted).is_some())
                },
            )?;
            Some((approval.change.clone(), approval.kind, why, level))
        })
        .collect()
}

/// Whether every evidenced scenario of `subject` carries a current, signed
/// review recorded after `since` and after the scenario's latest evidence:
/// a reviewer looked at each scenario as the chore left it, which covers at
/// least what one change-level review would. That is how a chore was
/// reviewed before 0.23, so a repo upgraded with such a chore shipped
/// stays green; the per-scenario reviews' own independence and currency
/// are the scenario rule's.
fn reviewed_scenario_by_scenario_since(
    ctx: &GateContext,
    subject: &Subject,
    since: DateTime<Utc>,
) -> bool {
    let reviews = canon_gate::review_gate::current_reviews(ctx);
    let evidenced: Vec<_> = canon_gate::spec_coverage::subject_scenarios(ctx, &subject.subject_id)
        .into_iter()
        .filter_map(|scenario| {
            let latest = canon_gate::freshness::scenario_evidence(ctx, scenario)
                .into_iter()
                .map(|e| e.envelope.at)
                .max()?;
            Some((scenario, latest))
        })
        .collect();
    !evidenced.is_empty()
        && evidenced.iter().all(|(scenario, latest_evidence)| {
            reviews.iter().any(|review| {
                review.outcome.is_signed()
                    && review.project_id == scenario.project_id
                    && review.scenario_id.as_ref() == Some(&scenario.scenario_id)
                    && review.envelope.at >= since
                    && review.envelope.at >= *latest_evidence
            })
        })
}

/// Every unmet trigger of `subject` that asks for evidence and holds its ship, for `canon
/// status`: the chore triggers and the fixed blockers on its changes that wait for evidence (the ones
/// that wait for a brief review are [`brief_waits`]). `target` as in [`chore_gaps`].
pub fn gaps(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
    target: SubjectStatus,
) -> Vec<Gap> {
    let mut gaps = chore_gaps(repo, ctx, code_tree, subject, target);
    gaps.retain(|gap| gap.level.blocks());
    for (fixed, waits) in waiting(ctx, subject) {
        if let Waits::Evidence(unmet, _) = waits {
            gaps.push(Gap::new(
                repo,
                ctx,
                format!("blocker finding {} was closed fixed", fixed.id()),
                fixed.closed,
                unmet
                    .into_iter()
                    .map(|(project, id)| (project.to_string(), id.to_string()))
                    .collect(),
                fixed.is_scoped(),
                None,
            ));
        }
    }
    gaps
}

/// A blocker closed `fixed` that waits for a brief review, for `canon status`.
#[derive(Debug, Clone)]
pub struct BriefWait {
    /// `<change>#<round>.<seq>`, as `canon gate check` names it.
    pub finding: String,
    pub step: BriefStep,
}

/// The blockers on `subject`'s changes that wait for a brief review.
pub fn brief_waits(ctx: &GateContext, subject: &Subject) -> Vec<BriefWait> {
    waiting(ctx, subject)
        .into_iter()
        .filter_map(|(fixed, waits)| match waits {
            Waits::BriefReview(step) => Some(BriefWait {
                finding: fixed.id(),
                step,
            }),
            Waits::Evidence(..) | Waits::Look(_) => None,
        })
        .collect()
}

/// The blockers closed `fixed` on `subject`'s changes that still wait and that `blocker-unverified` holds back at `error`.
fn waiting<'c>(ctx: &'c GateContext, subject: &Subject) -> Vec<(FixedBlocker<'c>, Waits<'c>)> {
    let rule = RuleId::BLOCKER_UNVERIFIED;
    let now = ctx.policy.lint.settings_at(At::Now);
    if !now.rule(rule).level.blocks() {
        return Vec::new();
    }
    let distinct = wants_distinct_actor(now, rule);
    let mut waiting = waiting_blockers(ctx, subject, distinct);
    waiting.retain(|(fixed, _)| {
        ctx.lint(
            rule,
            || At::Record(fixed.closed),
            &fixed.id(),
            |settings| {
                let wanted = wants_distinct_actor(settings, rule);
                wanted == distinct || fixed.waits(ctx, &[&subject.subject_id], wanted).is_some()
            },
        )
        .is_some_and(Level::blocks)
    });
    waiting
}

/// A blocker closed `fixed` whose fix nobody else looked at yet, for `canon status`.
#[derive(Debug, Clone)]
pub struct LookWait {
    /// `<change>#<round>.<seq>`, as `canon gate check` names it.
    pub finding: String,
    pub look: Look,
}

/// The blockers on `subject`'s changes that wait for a look at their fix, whether or not they wait for evidence too.
pub fn look_waits(ctx: &GateContext, subject: &Subject) -> Vec<LookWait> {
    waiting(ctx, subject)
        .into_iter()
        .filter_map(|(fixed, waits)| match waits {
            Waits::Look(look) | Waits::Evidence(_, Some(look)) => Some(LookWait {
                finding: fixed.id(),
                look,
            }),
            Waits::Evidence(_, None) | Waits::BriefReview(_) => None,
        })
        .collect()
}

/// The brief review steps `violations` name, each once: what a refused
/// `canon subjects move` hints for the blockers that wait for one.
pub fn brief_review_hints<'a>(violations: impl IntoIterator<Item = &'a Violation>) -> Vec<String> {
    each_once(violations, brief_review_step)
}

/// The looks `violations` name, each once, for the same refusal.
pub fn look_hints<'a>(violations: impl IntoIterator<Item = &'a Violation>) -> Vec<String> {
    each_once(violations, look_step)
}

fn each_once<'a>(
    violations: impl IntoIterator<Item = &'a Violation>,
    step_of: impl Fn(&'a Violation) -> Option<&'a str>,
) -> Vec<String> {
    let mut hints: Vec<String> = Vec::new();
    for step in violations.into_iter().filter_map(step_of) {
        if !hints.iter().any(|known| known == step) {
            hints.push(step.to_string());
        }
    }
    hints
}

/// The `verifying → shipped` violations of the chore trigger: one
/// `uncovered-cell` per unapproved-by-evidence chore, naming `subject`.
pub fn chore_violations(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
) -> Vec<Violation> {
    violations_by_chore(repo, ctx, code_tree, subject, SubjectStatus::Shipped)
        .0
        .into_iter()
        .map(|(_, violation)| violation)
        .collect()
}

/// [`chore_violations`], each with the chore change that asks for it, and the gaps of [`chore_gaps`] behind those
/// that ask for evidence. `target` as there.
pub fn violations_by_chore(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
    target: SubjectStatus,
) -> (Vec<(Option<ChangeId>, Violation)>, Vec<Gap>) {
    let reviews = unreviewed_chores(repo, ctx, code_tree, subject, target)
        .into_iter()
        .map(|(change, kind, why, level)| {
            let violation = Violation::new(
                FailureClass::UnreviewedPromotion,
                subject.subject_id.as_str(),
                format!(
                    "{} change `{}` approved: {why}; {}",
                    kind.as_str(),
                    change.as_str(),
                    change_review_remedy(kind, &change)
                ),
            )
            .lint(RuleId::REVIEW_MISSING, level);
            (Some(change), violation)
        });
    let gaps = chore_gaps(repo, ctx, code_tree, subject, target);
    let violations = gaps
        .iter()
        .map(|gap| {
            let violation = Violation::new(
                FailureClass::UncoveredCell,
                subject.subject_id.as_str(),
                format!(
                    "{} {}: {} evidenced scenario(s) ({}) have no evidence recorded after the approval{}; {}",
                    gap.trigger,
                    gap.since.to_rfc3339_opts(SecondsFormat::Secs, true),
                    gap.scenarios.len(),
                    gap.scenario_list(),
                    gap.scope_note(),
                    gap.remedy()
                ),
            )
            .lint(RuleId::EVIDENCE_REVERIFY, gap.level);
            (gap.chore.clone(), violation)
        })
        .chain(reviews)
        .collect();
    (violations, gaps)
}

/// The `canon reviews change` step a chore's review gap names.
pub fn chore_review_remedy(change: &ChangeId) -> String {
    change_review_remedy(Kind::Chore, change)
}

fn change_review_remedy(kind: Kind, change: &ChangeId) -> String {
    format!(
        "have a reviewer record one review of the {}: `canon reviews change {} --project <root> --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<brief>\"`",
        kind.as_str(),
        change.as_str()
    )
}

/// The hint a refusal carries when any of `violations` is a
/// re-verification one: the batch command (built from `subject`'s real
/// report paths, [`Gap::commands`]) and what follows it, or, when every such
/// refusal is for a finding that names its scenarios, the per-scenario
/// command.
pub fn hint(
    repo: &Path,
    ctx: Option<&GateContext>,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
    violations: &[&Violation],
) -> Option<String> {
    let reverify: Vec<&&Violation> = violations.iter().filter(|v| is_reverify(v)).collect();
    if reverify.is_empty() {
        return None;
    }
    if reverify.iter().all(|v| is_scoped_reverify(v)) {
        return Some("record evidence again for the scenarios named, one command each (`canon evidence add --project <root> --scenario <id> --report <junit|cucumber|swift-testing>:<path> --role implementer`); the rest of the suite needs nothing; reviews stay current while a scenario's verdict and checks are unchanged, then ship".to_string());
    }
    let commands = ctx.map_or_default(|ctx| batch_commands_of(repo, ctx, code_tree, subject));
    let how = match commands.as_slice() {
        [] => "record the suite again for the scenarios named with `canon evidence add-all` and a --report for each test report of the suite".to_string(),
        [one] => format!("record the suite again for the scenarios named: `{one}`"),
        many => format!("record the suite again for the scenarios named, once per spec root: {}", many.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join("; ")),
    };
    let review = chore_review_commands(repo, ctx, subject)
        .first()
        .map_or_else(String::new, |(kind, change)| {
            format!(
                "; a {} also needs its change-level review (`canon reviews change {change}`)",
                kind.as_str()
            )
        });
    Some(format!(
        "{how}; reviews stay current while a scenario's verdict and checks are unchanged{review}, then ship"
    ))
}

/// The batch commands of every whole-suite gap of `subject`, each once.
pub fn batch_commands_of(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &CodeTreeMemo,
    subject: &Subject,
) -> Vec<String> {
    let mut commands: Vec<String> = Vec::new();
    for gap in gaps(repo, ctx, code_tree, subject, SubjectStatus::Shipped)
        .into_iter()
        .filter(|g| !g.scoped)
    {
        for command in gap.commands {
            if !commands.contains(&command) {
                commands.push(command);
            }
        }
    }
    commands
}

/// The chore and fix changes of `subject` whose approval is on record, by kind and slug.
fn chore_review_commands(
    repo: &Path,
    ctx: Option<&GateContext>,
    subject: &Subject,
) -> Vec<(Kind, String)> {
    ctx.map_or_default(|ctx| {
        chore_approvals(repo, ctx, subject)
            .into_iter()
            .map(|approval| (approval.kind, approval.change.as_str().to_string()))
            .collect()
    })
}
