//! Reading a change's brief from the repository and judging it: its phase, approval, sections and the callers' refusals.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_gate::lint::{Level, LintPolicy, RuleId};
use canon_gate::policy::PolicyResolution;
use canon_gate::{FailureClass, GateContext, GateCtx, Violation};
use canon_ingest::markdown::field;
use canon_model::{paths, ChangeId, SubjectId, SubjectStatus};
use canon_store::snapshot::Snapshot;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advisory::Tolerance;
use crate::brief_check::flow::{flow_scenarios_among, FlowError, FlowScenarios};
use crate::brief_check::prose::strip_list_marker;
use crate::brief_check::structure::{excerpt, leading_flow_id, sections};
use crate::brief_check::{
    evaluate_with_approval, is_chore, Counts, Evaluation, Finding, RepoRules, UNATTRIBUTED_RULE,
};
use crate::brief_refs::Refs;
use crate::brief_words::Words;
use crate::cli_error::CliError;
use crate::language::{Language, Resolved};
use crate::record_scope;

// ───────────────────────────── loading ─────────────────────────────

/// The phase the flow-coverage rules need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// The brief is not approved yet, or no adopting subject is
    /// `building` yet: its scenarios are not due.
    Shaping,
    /// The brief carries an approval and an adopting subject is
    /// `building`, `verifying` or `shipped`.
    Building,
    /// The ledger could not be read, so the phase is not known and the
    /// coverage rules are skipped.
    Unknown,
}

/// The phase of `change`, whose brief reads `text`; `ledger` is the one loaded for it, `None` when it cannot be read.
/// Scenarios are written after the human approves the scope (0.19 D3), so an unapproved brief is `Shaping` even when
/// its subject is already past `building`: a new change on a shipped subject is not judged on scenarios that cannot
/// exist yet (dogfood eval 7).
fn phase_of(ledger: Option<&GateContext>, change: &ChangeId, text: &str) -> Phase {
    use canon_gate::spec_coverage::change_subjects;
    if field(text, "Approved:").is_none() {
        return Phase::Shaping;
    }
    let Some(ctx) = ledger else {
        return Phase::Unknown;
    };
    let building = change_subjects(ctx, change).iter().any(|s| {
        matches!(
            s.status,
            SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
        )
    });
    if building {
        Phase::Building
    } else {
        Phase::Shaping
    }
}

/// Whether `change` shipped among the records of `ctx`, as the round cap reads it.
fn change_shipped(repo: &Path, ctx: &GateContext, change: &ChangeId) -> bool {
    crate::change_state::shipped_among(repo, ctx, &BTreeSet::from([change.clone()]))
        .contains(change)
}

/// The ledger of `repo`, loaded into `ledger` when first asked for, over `records` as far as they have been read;
/// `None` when it cannot be read.
fn ledger_in<'a>(
    repo: &Path,
    ledger: &'a std::cell::OnceCell<Option<GateContext>>,
    records: &Snapshot,
) -> Option<&'a GateContext> {
    ledger
        .get_or_init(|| {
            GateContext::load_over(
                GateCtx::from_repo(repo),
                records.clone(),
                &canon_policy::SchemaRegistry::load(),
                chrono::Utc::now(),
            )
            .ok()
        })
        .as_ref()
}

/// A brief read from disk and judged.
#[derive(Debug)]
pub struct Checked {
    pub change: ChangeId,
    /// The brief, relative to the repo root.
    pub brief: String,
    /// The language the brief was judged in ([`crate::language::for_brief`]),
    /// where it came from, and the note when a configured language
    /// disagrees with the text.
    pub language: Language,
    pub language_source: crate::language::Source,
    pub language_note: Option<String>,
    pub phase: Phase,
    pub evaluation: Evaluation,
    /// The head of the change's `change_state` chain when it is `approved`, among the records the brief was judged against.
    pub approved_head: Option<canon_model::ChangeState>,
    /// The ledger this check loaded: for a brief that carries an `Approved:` line (its phase needs the subjects) or a
    /// draft whose change may have shipped, unless the caller held one; `None` otherwise, or when it cannot be read.
    pub ledger: Option<GateContext>,
}

impl Checked {
    /// The resolution, as [`crate::language::for_brief`] returned it.
    pub fn resolved(&self) -> Resolved {
        Resolved {
            language: self.language.clone(),
            source: self.language_source,
            note: self.language_note.clone(),
        }
    }
}

pub(crate) fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The change to check: `requested`, or the repo's only live change.
pub(crate) fn resolve_change(
    repo: &Path,
    requested: Option<&ChangeId>,
) -> Result<(ChangeId, PathBuf), CliError> {
    if let Some(change) = requested {
        return crate::brief::canon_brief(repo, change)
            .map(|path| (change.clone(), path))
            .ok_or_else(|| {
                let at = format!("{}/{}/brief.md", paths::CHANGES_DIR, change.as_str());
                // Something stands where the brief belongs but it is no file (a directory), or the system refuses the path (a change directory this user may not enter): the person's to fix, not a missing brief.
                match std::fs::metadata(repo.join(&at)) {
                    Ok(_) => crate::cli_error::failed("BRIEF_INVALID", format!("`{at}` is not a file")).reason("UNREADABLE").hint(atip::Hint::text(format!("replace it with {}, a UTF-8 text file, then run the command again", crate::served::place("the change's brief.md", &at)))),
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => crate::read_cause::brief_read_error(&e, format!("cannot read `{at}`: {e}")).hint(atip::Hint::text(crate::served::operators("make the change directory and its brief.md readable by this user, then run the command again"))),
                    Err(_) => crate::cli_error::failed("BRIEF_NOT_FOUND", format!("no brief at {at}")).hint(atip::Hint::text("check the slug against the changes directory, or create the change with `canon changes create --id <slug> --subject <id> --title <title>`")),
                }
            });
    }
    let dir = repo.join(paths::CHANGES_DIR);
    let mut live: Vec<(ChangeId, PathBuf)> = std::fs::read_dir(&dir)
        .map_or_default(|entries| entries.filter_map(Result::ok).collect::<Vec<_>>())
        .into_iter()
        .filter(|e| e.file_name() != "archive" && e.path().join("brief.md").is_file())
        .filter_map(|e| {
            Some((
                ChangeId::parse(e.file_name().to_str()?).ok()?,
                e.path().join("brief.md"),
            ))
        })
        .collect();
    live.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    match live.len() {
        0 => Err(crate::cli_error::failed("BRIEF_REQUIRED", format!("no brief under {}/; write one with `canon changes create`", paths::CHANGES_DIR)).hint(atip::Hint::text("create one with `canon changes create --id <slug> --subject <id> --title <title>`; it scaffolds brief.md"))),
        1 => Ok(live.remove(0)),
        _ => Err(crate::cli_error::failed(
            "CHANGE_REQUIRED",
            format!("{} live changes have a brief ({}); pass the change id as the operand", live.len(), live.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>().join(", ")),
        ).hint(atip::Hint::text("pass the change id of one of the listed changes as the operand"))),
    }
}

/// The refusal of a brief check whose flow lookup could not answer, by what is wrong: a `specs:` section that is malformed is the config's
/// (`CONFIG_INVALID`, reason `SPECS`, as `canon inventory sync` says it), a canon.yaml the system refuses or that does not parse is
/// `CONFIG_DENIED`, `CONFIG_UNAVAILABLE` or `CONFIG_INVALID`, a spec root directory on disk that cannot be read is `SPEC_ROOT_DENIED`,
/// `SPEC_ROOT_UNAVAILABLE` or `SPEC_ROOT_INVALID`, and the ledger is the repository's.
fn flow_refusal(error: &FlowError) -> CliError {
    use crate::inventory::InventoryError;
    let (message, hint) = (
        format!("cannot read the scenarios the flow steps point at: {error}"),
        format!(
            "fix {}{}, then run the command again",
            crate::served::place("canon.yaml", "canon.yaml"),
            crate::served::or(" (`canon init-check` reports what is wrong)", "")
        ),
    );
    match error {
        FlowError::SpecRoots(InventoryError::Config(_)) => crate::cli_error::refused("CONFIG_INVALID", message).reason("SPECS").hint(atip::Hint::text(format!("fix the `specs:` section of {}{}, then run the command again", crate::served::place("canon.yaml", "canon.yaml"), crate::served::or(" (`canon init-check` reports what is wrong)", "")))),
        FlowError::SpecRoots(InventoryError::Storage(open)) => crate::read_cause::store_cli_error(open),
        FlowError::SpecRootDir { source, .. } => crate::cli_error::refused(crate::read_cause::spec_root_dir_code(source), message).hint(atip::Hint::text(format!("make the spec root directory a readable directory (`specs.roots` in {} names it), then run the command again", crate::served::place("canon.yaml", "canon.yaml")))),
        FlowError::SpecRoots(_) | FlowError::Ledger(_) => crate::read_cause::repo_error(message),
        _ => crate::cli_error::refused("REPO_INVALID", message).hint(atip::Hint::text(hint)),
    }
}

/// Reads and judges the brief of `requested` (or the only live change).
pub fn check(repo: &Path, requested: Option<&ChangeId>) -> Result<Checked, CliError> {
    check_for(repo, requested, &mut Tolerance::levels_only(repo))
}

/// [`check`] for who reads a brief or approves it: a word list of the policy that does not read asks about nothing. It holds
/// up no person, and a delegated approval reads the list itself ([`crate::delegation::BriefFacts::read`]). With the text
/// judged: what stands on the answer is of that text, not of a later read.
pub fn check_to_read(
    repo: &Path,
    requested: Option<&ChangeId>,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, String), CliError> {
    let words = Words::read(repo).unwrap_or_default();
    check_file(repo, requested, &words, tolerance)
}

/// [`check`] for a write that stands on the brief: advisory mode may let it past what the workflow keys of the frontmatter
/// miss.
pub fn check_for(
    repo: &Path,
    requested: Option<&ChangeId>,
    tolerance: &mut Tolerance<'_>,
) -> Result<Checked, CliError> {
    check_file(repo, requested, &Words::read(repo)?, tolerance).map(|(checked, _)| checked)
}

fn check_file(
    repo: &Path,
    requested: Option<&ChangeId>,
    words: &Words,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, String), CliError> {
    let (change, path) = resolve_change(repo, requested)?;
    let text = read_brief(repo, &path)?;
    let checked = judge_text(
        repo,
        change,
        (&path, &text),
        words,
        (None, None),
        &whole_of(repo),
        None,
        tolerance,
        true,
    )?;
    Ok((checked, text))
}

/// [`check_file`] on the records the change turns on (#374), and those records. `lint` is for who only shows the brief: with
/// `None` a policy in which no level can be told is refused.
pub(crate) fn check_one(
    repo: &Path,
    requested: Option<&ChangeId>,
    words: &Words,
    lint: Option<&LintPolicy>,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, record_scope::Scope), CliError> {
    let (change, path) = resolve_change(repo, requested)?;
    let text = read_brief(repo, &path)?;
    let scope = record_scope::Scope::of(repo, &GateCtx::from_repo(repo).ledger_root, &change);
    let checked = judge_text(
        repo,
        change,
        (&path, &text),
        words,
        (None, None),
        &scope,
        lint,
        tolerance,
        true,
    )?;
    Ok((checked, scope))
}

/// [`check_for`] on the records the change turns on (#374), for a plan review, and those records.
pub(crate) fn check_change_for(
    repo: &Path,
    change: &ChangeId,
    tolerance: &mut Tolerance<'_>,
) -> Result<(Checked, record_scope::Scope), CliError> {
    check_one(repo, Some(change), &Words::read(repo)?, None, tolerance)
}

fn read_brief(repo: &Path, path: &Path) -> Result<String, CliError> {
    canon_store::eio::read_to_string(path).map_err(|e| {
        crate::read_cause::brief_read_error(&e, format!("cannot read `{}`: {e}", rel(repo, path)))
            .hint(atip::Hint::text(crate::served::operators(
                "check that brief.md is a readable UTF-8 file, then run the command again",
            )))
    })
}

/// Every record of `repo`, none read yet.
fn whole_of(repo: &Path) -> record_scope::Scope {
    record_scope::Scope::whole(&GateCtx::from_repo(repo).ledger_root)
}

/// Judges `text`, the brief of `change` read from `path`: [`check`] for a
/// caller that has already read the file and must judge those same bytes.
/// `held` is a ledger the caller loaded before; it then answers every question
/// about records, and [`Checked::ledger`] stays `None`. `scanned` is the caller's
/// flow index, over that ledger's `scenario_state` records. The word list is read as [`check_to_read`] reads it, and an entry
/// of the `lint` section that is wrong leaves its rule at the default: the gate reports it.
pub fn check_text(
    repo: &Path,
    change: ChangeId,
    path: &Path,
    text: &str,
    held: Option<&GateContext>,
    scanned: Option<&FlowScenarios<'_>>,
) -> Result<Checked, CliError> {
    let resolved;
    let lint = if let Some(ctx) = held {
        &ctx.policy.lint
    } else {
        resolved = lint_of(repo);
        &resolved
    };
    judge_text(
        repo,
        change,
        (path, text),
        &Words::read(repo).unwrap_or_default(),
        (held, scanned),
        &whole_of(repo),
        Some(lint),
        &mut Tolerance::levels_only(repo),
        false,
    )
}

/// The lint rules of the policy under `repo` for who only shows a brief.
pub(crate) fn lint_of(repo: &Path) -> LintPolicy {
    PolicyResolution::resolve(repo, &canon_policy::SchemaRegistry::load()).lint
}

#[expect(
    clippy::too_many_arguments,
    reason = "one brief, judged in one place: what a caller holds, what it may let pass, and how"
)]
fn judge_text(
    repo: &Path,
    change: ChangeId,
    (path, text): (&Path, &str),
    words: &Words,
    (held, scanned): (Option<&GateContext>, Option<&FlowScenarios<'_>>),
    scope: &record_scope::Scope,
    lint: Option<&LintPolicy>,
    tolerance: &mut Tolerance<'_>,
    check_paths: bool,
) -> Result<Checked, CliError> {
    let resolved = crate::language::for_brief(repo, text)
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    let records = held.map_or(&scope.records, GateContext::records);
    // The phase of a brief that carries an `Approved:` line needs the subjects: without a `held` ledger one is loaded for
    // it, once, and what follows is answered from the records it holds.
    let ledger = std::cell::OnceCell::new();
    let loaded =
        held.or_else(|| field(text, "Approved:").and_then(|_| ledger_in(repo, &ledger, records)));
    let phase = phase_of(loaded, &change, text);
    let walked_flows;
    let flows = match (phase, loaded) {
        (Phase::Building, Some(ctx)) if !is_chore(text) => Some(if let Some(scanned) = scanned {
            scanned.of(&change).map_err(flow_refusal)?
        } else {
            walked_flows = match &scope.features {
                Some(features) => record_scope::flows(repo, &ctx.scenario_states, features)
                    .map(|mut by_change| by_change.remove(change.as_str()).unwrap_or_default()),
                None => flow_scenarios_among(repo, &ctx.scenario_states, &change),
            }
            .map_err(|e| flow_refusal(&e))?;
            &walked_flows
        }),
        _ => None,
    };
    // 0.58b F4: authoritative approval comes solely from `change_state` `approved` records
    // (`brief::approval_in`), never from a hand-added `Approved:` display line alone. Without a ledger at hand they are
    // read alone, and a draft that then has to be asked whether it shipped loads the ledger over that read.
    let read;
    let states: &[canon_model::ChangeState] = if let Some(ctx) = loaded {
        &ctx.change_states
    } else {
        read = crate::change_state::states_in(records);
        &read
    };
    let approval = crate::brief::approval_in(repo, states, &change, text);
    let approved_head = crate::change_state::approved_head(states, &change);
    let refs = Refs::load(repo, path, approval.covers_text())?.map(|refs| {
        let refs = refs.with_approval(approved_head.as_ref());
        if check_paths {
            refs.with_path_check()
        } else {
            refs
        }
    });
    let mut evaluation = evaluate_with_approval(
        text,
        RepoRules {
            language: &resolved,
            words,
            lint: match lint {
                Some(lint) => lint,
                None => tolerance.levels()?,
            },
            approved_at: approved_head.as_ref().map(|head| head.envelope.at),
        },
        flows,
        refs.as_ref(),
        Some(approval),
        false,
        &|| {
            loaded
                .or_else(|| ledger_in(repo, &ledger, records))
                .is_some_and(|ctx| change_shipped(repo, ctx, &change))
        },
    );
    // 0.58: the brief's `workflow:`/`step:` keys, checked like the tag of any record (F3, F6).
    if !evaluation.legacy && !evaluation.old_format {
        crate::workflow::commands::check_brief_tag(
            repo,
            records,
            &change,
            text,
            evaluation.approved,
            tolerance,
        )?;
        if let Some(finding) = unattributed_finding(repo, &change, text, evaluation.approved)? {
            evaluation.findings.insert(0, finding);
        }
    }
    Ok(Checked {
        change,
        brief: rel(repo, path),
        language: resolved.language,
        language_source: resolved.source,
        language_note: resolved.note,
        phase,
        evaluation,
        approved_head,
        ledger: ledger.into_inner().flatten(),
    })
}

/// One flow step of a brief: its id (`F1`), its text with the list marker
/// dropped, and its line.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FlowStep {
    pub id: String,
    pub text: String,
    pub line: usize,
}

/// One section of a brief as a reader shows it: found by its English
/// heading, with that heading and the body lines after it. Fenced code and
/// HTML comments are not part of a body, as in every other reading of the
/// brief.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefSection {
    pub key: String,
    pub role: &'static str,
    /// The heading's text, `#` marks dropped.
    pub heading: Option<String>,
    /// The heading's line in the file.
    pub line: usize,
    /// The body lines, a blank line between paragraphs.
    pub body: Vec<String>,
    /// The steps of the `flow` section; empty for any other.
    pub steps: Vec<FlowStep>,
}

/// The sections of `text`, in brief order: what [`evaluate`](crate::brief_check::evaluate) reads, so the
/// page and the checker cannot disagree about where a section starts.
pub fn parse_sections(text: &str) -> Vec<BriefSection> {
    let brief = canon_ingest::brief::parse(text);
    sections(&brief)
        .iter()
        .map(|section| {
            let mut heading = None;
            let mut body: Vec<String> = Vec::new();
            for line in &section.lines {
                let trimmed = line.text.trim();
                if heading.is_none() && trimmed.starts_with('#') {
                    heading = Some(trimmed.trim_start_matches('#').trim().to_string());
                    continue;
                }
                if trimmed.is_empty() && body.last().is_none_or(std::string::String::is_empty) {
                    continue;
                }
                body.push(line.text.trim_end().to_string());
            }
            while body.last().is_some_and(std::string::String::is_empty) {
                body.pop();
            }
            let mut steps: Vec<FlowStep> = Vec::new();
            if section.key == "flow" {
                for line in section.body() {
                    if line.text.trim_start().starts_with('<') {
                        continue;
                    }
                    let text = strip_list_marker(&line.text).trim().to_string();
                    match leading_flow_id(&line.text) {
                        Some(id) => steps.push(FlowStep {
                            id,
                            text,
                            line: line.no,
                        }),
                        None => {
                            if let Some(last) = steps.last_mut() {
                                last.text.push(' ');
                                last.text.push_str(&text);
                            }
                        }
                    }
                }
            }
            BriefSection {
                key: section.key.clone(),
                role: section.role.as_str(),
                heading,
                line: section.marker_line,
                body,
                steps,
            }
        })
        .collect()
}

/// The blocker findings the ship guard refuses on, for `change`'s brief:
/// empty when it has no canon brief, or a legacy one, or when the
/// scenarios the flow rules read cannot be (the guard's own
/// spec-root check names that).
/// `ctx` is the command's ledger and `flows` its flow scenarios.
pub fn guard_blockers(
    repo: &Path,
    ctx: &GateContext,
    flows: &FlowScenarios<'_>,
    change: &ChangeId,
) -> Vec<Finding> {
    let mut findings = guard_findings(repo, ctx, flows, change);
    findings.retain(|f| f.level.blocks());
    findings
}

/// What the ship guard says of the briefs of `judged`, the changes `subject` answers for: per brief one violation for each
/// rule it breaks, with the rule and its level ([`Violation::rule`], [`Violation::level`]), whatever the level. An approved
/// brief is judged by what was approved when it was approved. A rule that takes no level gives a violation without one
/// where it blocks, and none where it only tells. Nothing for a change without a canon brief, or for a legacy brief.
/// `ctx` is the command's ledger and `flows` its flow scenarios.
pub fn ship_violations(
    repo: &Path,
    ctx: &GateContext,
    flows: &FlowScenarios<'_>,
    subject: &SubjectId,
    judged: &[ChangeId],
) -> Vec<Violation> {
    let mut out = Vec::new();
    for change in judged {
        let findings = guard_findings(repo, ctx, flows, change);
        // The findings of each rule, in the order the brief breaks them.
        let mut broken: Vec<(&str, Vec<&Finding>)> = Vec::new();
        for finding in &findings {
            match broken.iter_mut().find(|(rule, _)| *rule == finding.rule) {
                Some((_, found)) => found.push(finding),
                None => broken.push((&finding.rule, vec![finding])),
            }
        }
        let which = if judged.len() == 1 {
            "the brief".to_string()
        } else {
            format!("the brief of `{}`", change.as_str())
        };
        out.extend(broken.into_iter().filter_map(|(name, found)| {
            // Every finding of a rule in one brief has one level.
            let level = found[0].level;
            let lint = RuleId::parse(name).map(|rule| (rule, level));
            if lint.is_none() && !level.blocks() {
                return None;
            }
            let listed = found
                .iter()
                .map(|f| {
                    let section = f.section.as_deref().unwrap_or("-");
                    format!("{} [{section}] line {}", f.rule, f.line)
                })
                .collect::<Vec<_>>()
                .join("; ");
            let kind = if level.blocks() {
                "blocker finding(s)"
            } else {
                "finding(s)"
            };
            let violation = Violation::new(
                FailureClass::UnreviewedPromotion,
                subject.as_str(),
                format!(
                    "verifying → shipped: {which} has {} {kind}: {listed}; `canon briefs check` shows them",
                    found.len()
                ),
            )
            .with_command(format!("canon briefs check {}", change.as_str()));
            Some(match lint {
                Some((rule, level)) => violation.lint(rule, level),
                None => violation,
            })
        }));
    }
    out
}

/// The findings of `change`'s brief as the ship guard reads it.
fn guard_findings(
    repo: &Path,
    ctx: &GateContext,
    flows: &FlowScenarios<'_>,
    change: &ChangeId,
) -> Vec<Finding> {
    let Some(path) = crate::brief::canon_brief(repo, change) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let language = crate::language::for_brief(repo, &text)
        .unwrap_or_else(|_| crate::language::resolve(None, &crate::language::Tally::default()));
    let approval = crate::brief::approval_in(repo, &ctx.change_states, change, &text);
    let flows = flows.of(change).ok();
    let refs = refs_soft(repo, &path, approval.approved());
    evaluate_with_approval(
        &text,
        // The word rules take no level and hold no ship.
        RepoRules {
            language: &language,
            words: &Words::default(),
            lint: &ctx.policy.lint,
            approved_at: approved_at(&ctx.change_states, change),
        },
        flows,
        refs.as_ref(),
        Some(approval),
        true,
        &|| change_shipped(repo, ctx, change),
    )
    .findings
}

/// When the approval at the head of `change` among `states` was given.
fn approved_at(
    states: &[canon_model::ChangeState],
    change: &ChangeId,
) -> Option<chrono::DateTime<chrono::Utc>> {
    crate::change_state::approved_head(states, change).map(|head| head.envelope.at)
}

/// The `briefs.require_refs` setting for a caller that cannot refuse (the ship guard, `canon status`): a setting that cannot be read
/// checks nothing here, and `canon briefs check` and `canon briefs approve` refuse it with `CONFIG_INVALID`.
fn refs_soft(repo: &Path, path: &Path, approved: bool) -> Option<Refs> {
    Refs::load(repo, path, approved).ok().flatten()
}

/// The finding counts `canon status` shows for `change`'s brief, with the
/// advisory rule ids found (the one with the most findings first, ties by
/// rule id: what the planner's polish step names). `None` for a legacy
/// brief (read as before, nothing shown) or no brief.
/// `ctx` is the command's ledger and `flows` its flow scenarios.
pub fn status_report(
    repo: &Path,
    ctx: &GateContext,
    flows: &FlowScenarios<'_>,
    change: &ChangeId,
    building: bool,
) -> Option<(Counts, Vec<String>)> {
    let path = crate::brief::canon_brief(repo, change)?;
    let text = std::fs::read_to_string(&path).ok()?;
    let language = crate::language::for_brief(repo, &text).ok()?;
    let approval = crate::brief::approval_in(repo, &ctx.change_states, change, &text);
    let flows = if building && approval.approved() {
        flows.of(change).ok()
    } else {
        None
    };
    let refs = refs_soft(repo, &path, approval.approved()).map(|refs| {
        refs.with_approval(crate::change_state::approved_head(&ctx.change_states, change).as_ref())
    });
    let mut evaluation = evaluate_with_approval(
        &text,
        RepoRules {
            language: &language,
            words: &Words::read(repo).unwrap_or_default(),
            lint: &ctx.policy.lint,
            approved_at: approved_at(&ctx.change_states, change),
        },
        flows,
        refs.as_ref(),
        Some(approval),
        true,
        &|| change_shipped(repo, ctx, change),
    );
    if evaluation.legacy || evaluation.old_format {
        return None;
    }
    if let Ok(Some(finding)) = unattributed_finding(repo, change, &text, evaluation.approved) {
        evaluation.findings.insert(0, finding);
    }
    let mut per_rule: BTreeMap<&str, usize> = BTreeMap::new();
    for f in evaluation
        .findings
        .iter()
        .filter(|f| f.level == Level::Warn)
    {
        *per_rule.entry(f.rule.as_str()).or_default() += 1;
    }
    let mut rules: Vec<(&str, usize)> = per_rule.into_iter().collect();
    rules.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    // `info` is said where the brief is checked, not here.
    let counts = Counts {
        info: 0,
        ..evaluation.counts()
    };
    Some((
        counts,
        rules
            .into_iter()
            .map(|(rule, _)| rule.to_string())
            .collect(),
    ))
}

/// Emits `brief.unattributed` on an unapproved brief in a repo with `delegation:` when `authors.jsonl` is unreadable,
/// corrupt, or carries no record that stands for the brief.
fn unattributed_finding(
    repo: &Path,
    change: &ChangeId,
    text: &str,
    approved: bool,
) -> Result<Option<Finding>, CliError> {
    if approved || !crate::delegation::read(repo).declares() {
        return Ok(None);
    }
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    let Some(issue) = crate::authors::check_attribution(repo, change, &judge, text) else {
        return Ok(None);
    };
    let (digest, _) = crate::brief_bind::bind(repo, text)?;
    Ok(Some(Finding {
        rule: UNATTRIBUTED_RULE.to_string(),
        level: Level::Error,
        fixed: true,
        section: None,
        line: 1,
        excerpt: excerpt(&issue.message(change, &digest)),
        matched: None,
        hint: issue.hint(change),
    }))
}
