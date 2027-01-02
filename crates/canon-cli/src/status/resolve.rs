//! Building the report: reading the repository once and joining it into a [`StatusReport`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::review_gate::open_blockers;
use canon_gate::spec_coverage::{latest_scenarios, latest_subjects, subject_change_ids};
use canon_gate::{GateContext, GateCtx, PolicyResolution, latest_verdicts};
use canon_model::{ChangeId, ProjectId, Scenario, ScenarioId, Subject};
use canon_policy::SchemaRegistry;
use chrono::Utc;

use crate::inventory::{load_spec_roots, scan_feature_corpus};
use crate::json_out::Warning;
use crate::next::Scope;
use crate::role::Role;
use crate::status::assemble::{
    advisory_state, attach_replacements, audit_summary, code_warnings, dangling_references, finish,
    gate_findings, lint_standing, record_warnings,
};
use crate::status::report::{NextStep, StatusReport, StepActor, SubjectSummary};
use crate::status::steps::{StepInputs, awaits_brief, project_flag, subject_steps};
use crate::status::subjects::{Derived, Joins, rank, summarize};
use crate::status::totals::junit_index;
use crate::status::{DISPLAY_ORDER, NEXT_ORDER, policy_diagnosis, policy_step};

/// Build the report for an already-resolved repo root. The caller has
/// refreshed a stale scenario index (a writer that reports does, first);
/// `canon status` itself reads it in memory, as [`resolve_for_next`] does.
pub fn resolve(repo: &Path) -> StatusReport {
    resolve_with(repo, false, false, None, None)
}

/// The report behind the `next:` of a write that touched `scope` ([`crate::next`]). The write may have changed `.feature`
/// files and must not write the index, so the scenario index a refresh would leave is read in memory
/// ([`crate::inventory::overlay_stale_index`]) and the steps are those `canon status` gives after its own refresh. Only the
/// subjects the write joins to are summarised, and what only a status prints (warnings, audits, roadmap) is not worked out:
/// [`crate::next::scoped`] keeps the same steps of this report as of one that summarises every subject.
pub fn resolve_for_next(repo: &Path, scope: &Scope) -> StatusReport {
    // one that cannot be picked is answered from every record
    let ledger = || GateCtx::from_repo(repo).ledger_root;
    let picked = match scope {
        Scope::ChangeAlone(change) => ChangeId::parse(change)
            .ok()
            .and_then(|change| crate::record_scope::Scope::of_subjects(repo, &ledger(), &change)),
        Scope::Scenarios(ids) => ids
            .iter()
            .map(ScenarioId::parse)
            .collect::<Result<Vec<_>, _>>()
            .ok()
            .and_then(|ids| crate::record_scope::Scope::of_scenarios(repo, &ledger(), &ids)),
        _ => None,
    };
    let narrowed = picked.is_some() && matches!(scope, Scope::Scenarios(_));
    let report = resolve_with(repo, true, false, Some(scope), picked);
    // No scenario asked about has an owner: the steps of every subject are kept, and those take every record.
    if narrowed
        && scope
            .subjects(&report.change_subjects, &report.scenario_owner)
            .is_none()
    {
        return resolve_with(repo, true, false, Some(scope), None);
    }
    report
}

/// The report of `canon status` itself: it also checks the references of findings, evidence and subjects against the
/// committed sources ([`crate::references`]) and counts the plugin overlays that do not read, which the commands that only
/// need the next steps do not pay for: neither names a step.
pub(crate) fn resolve_for_status(repo: &Path) -> StatusReport {
    resolve_with(repo, true, true, None, None)
}

fn resolve_with(
    repo: &Path,
    pending_index: bool,
    whole: bool,
    next_of: Option<&Scope>,
    // the records the steps of `next_of` turn on, when they were picked: the scenario index is then current
    picked: Option<crate::record_scope::Scope>,
) -> StatusReport {
    // The report reads the repository and writes nothing.
    let _one_answer = crate::one_answer::hold();
    let registry = SchemaRegistry::load();
    let mut warnings = Vec::new();
    let mut next = Vec::new();

    if !repo.join("canon.yaml").is_file() {
        let message = if crate::served::served() {
            "no canon.yaml in the repository — canon is not set up in it; whoever runs the server sets it up".to_string()
        } else {
            format!(
                "no canon.yaml at {} — canon is not set up in this repo",
                repo.display()
            )
        };
        warnings.push(Warning::new("CONFIG_MISSING", message));
        next.push(NextStep {
            command: "canon init".into(),
            why: "set canon up here".into(),
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
        });
    }

    let loaded = match &picked {
        Some(picked) => GateContext::load_over(
            GateCtx::from_repo(repo),
            picked.records.clone(),
            &registry,
            Utc::now(),
        ),
        None => GateContext::load(GateCtx::from_repo(repo), &registry, Utc::now()),
    }
    .map_err(|e| e.to_string());
    let mut ctx = match loaded {
        Ok(ctx) => ctx,
        Err(e) => {
            // The ledger cannot be read, so nothing below can be counted.
            let policy = PolicyResolution::resolve(repo, &registry);
            warnings.extend(policy_diagnosis(&policy));
            warnings.extend(crate::policy_approval::advisory(repo));
            warnings.push(Warning::new(
                "LEDGER_UNREADABLE",
                format!("cannot read this repo's ledger: {e}"),
            ));
            next.push(NextStep {
                command: crate::served::or("canon init-check", "canon texts get canon.yaml").into(),
                why: format!(
                    "{} must load before anything can be counted",
                    crate::served::place("canon.yaml", "canon.yaml")
                ),
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
            });
            let mut report = finish(repo, &policy, warnings, Vec::new(), Vec::new(), None, next);
            report.examined = false;
            report.advisory_mode = whole
                .then(|| crate::advisory::mode(repo, Utc::now()))
                .and_then(|mode| crate::advisory::AdvisoryState::of(&mode));
            return report;
        }
    };

    if pending_index && picked.is_none() {
        crate::inventory::overlay_stale_index(&mut ctx);
    } else {
        crate::set_aside::attach(&mut ctx);
    }
    crate::brief_findings::attach(&mut ctx);
    let code_tree = crate::reverify::CodeTreeMemo::kept();
    let mode = whole.then(|| crate::advisory::mode(repo, ctx.now));
    let found = mode
        .as_ref()
        .and_then(|mode| gate_findings(repo, &mut ctx, &code_tree, mode));
    let advisory_mode = mode
        .as_ref()
        .and_then(|mode| advisory_state(&ctx, mode, found.as_deref()));
    if ctx.set_aside.history_unavailable() {
        warnings.push(Warning::new(
            "CHANGE_HISTORY_MISSING",
            crate::served::or(
                "git history is too short to read when a closed change's brief was first committed (a shallow clone), so the scenarios that change made stay required (reason `history_unavailable`); run `git fetch --unshallow` to read it",
                "the server's history is too short to read when a closed change's brief was first saved, so the scenarios that change made stay required (reason `history_unavailable`); whoever runs the server restores the history",
            )
            .to_string(),
        ));
    }
    // A write's `next:` prints no warning, so none is worked out for it.
    if next_of.is_none() {
        record_warnings(repo, &ctx, whole, &mut warnings);
    }

    let joins = Joins {
        verdicts: latest_verdicts(&ctx),
        blockers: open_blockers(&ctx),
    };
    let subjects = latest_subjects(&ctx);
    let adopted_with_waived_workflows = subjects
        .iter()
        .filter(|s| {
            s.status == canon_model::SubjectStatus::Adopted
                && s.status_override.as_ref().is_some_and(|o| {
                    o.to == canon_model::SubjectStatus::Adopted
                        && o.waived.iter().any(|w| w.subject.starts_with("workflow "))
                })
        })
        .count();
    let spec_roots = load_spec_roots(&repo.join("canon.yaml")).unwrap_or_default();
    let roots: Vec<ProjectId> = spec_roots.iter().map(|r| r.id.clone()).collect();
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let derived = Derived {
        code_tree,
        flow_changes: &flow_changes,
        workflows: crate::workflow::record::Workflows::lazy(repo, ctx.records(), &flow_changes),
        flow_scenarios: match picked.as_ref().and_then(|picked| picked.features.as_ref()) {
            Some(features) => crate::brief_check::FlowScenarios::made(
                repo,
                &ctx.scenario_states,
                crate::record_scope::flows(repo, &ctx.scenario_states, features),
            ),
            None => crate::brief_check::FlowScenarios::lazy(repo, &ctx.scenario_states),
        },
        junit_evidence: junit_index(&ctx),
        junit_totals: std::cell::RefCell::new(BTreeMap::new()),
        unreadable: std::cell::RefCell::new(BTreeSet::new()),
    };
    let stale_cells = if next_of.is_none() {
        code_warnings(repo, &ctx, &derived.code_tree, whole, &mut warnings)
    } else {
        Vec::new()
    };
    let scenarios = latest_scenarios(&ctx);
    // the numbers in use: of picked records only those of the joined subjects are held, so every scenario on record
    let taken: Vec<(&ProjectId, &ScenarioId)> = match picked
        .as_ref()
        .and_then(|picked| picked.on_record.as_deref())
    {
        Some(on_record) => on_record
            .iter()
            .filter(|s| !s.closed && !ctx.set_aside.is_set_aside(&s.project, &s.scenario))
            .map(|s| (&s.project, &s.scenario))
            .collect(),
        None => scenarios
            .iter()
            .map(|s| (&s.project_id, &s.scenario_id))
            .collect(),
    };
    let scenario_owner: BTreeMap<String, String> = scenarios
        .iter()
        .filter_map(|s| {
            Some((
                s.scenario_id.as_str().to_string(),
                s.subject_id.as_ref()?.as_str().to_string(),
            ))
        })
        .collect();
    let change_subjects = {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for subject in &subjects {
            for change in subject_change_ids(&ctx, subject) {
                map.entry(change.as_str().to_string())
                    .or_default()
                    .push(subject.subject_id.as_str().to_string());
            }
        }
        map
    };
    // A subject's summary is by far the dearest part, and the steps of one the write does not join to are dropped.
    let joined = next_of.and_then(|scope| scope.subjects(&change_subjects, &scenario_owner));
    let mut summaries: Vec<(&Subject, SubjectSummary)> = subjects
        .iter()
        .filter(|s| {
            joined
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| id == s.subject_id.as_str()))
        })
        .map(|s| (*s, summarize(&ctx, &joins, repo, &derived, s)))
        .collect();
    if !derived.unreadable.borrow().is_empty() {
        let names: Vec<String> = derived.unreadable.borrow().iter().cloned().collect();
        warnings.push(Warning::new("EVIDENCE_ARTIFACT_UNREADABLE", format!("{} JUnit artifact(s) bound to evidence cannot be read, so their tests are not in the subjects' `evidence` totals: {}", names.len(), names.join(", "))));
    }
    summaries.sort_by_key(|(s, _)| {
        (
            rank(&DISPLAY_ORDER, s.status),
            s.subject_id.as_str().to_string(),
        )
    });
    if next_of.is_none() {
        attach_replacements(repo, &ctx, &mut summaries, &mut warnings);
    }
    // only `canon status` itself prints the list
    if whole {
        crate::stale_list::attach(repo, &ctx, &derived.code_tree, &stale_cells, &mut summaries);
    }

    let lint = found.as_deref().filter(|_| ctx.policy.lint.is_section());
    let lint = lint.and_then(|found| {
        let told = summaries.iter().flat_map(|(_, summary)| &summary.told);
        let is_softened = matches!(mode, Some(crate::advisory::Mode::On(_)));
        lint_standing(found, told, is_softened)
    });

    let unowned: Vec<&Scenario> = scenarios
        .iter()
        .copied()
        .filter(|s| s.subject_id.is_none())
        .collect();
    let known: BTreeSet<&str> = subjects.iter().map(|s| s.subject_id.as_str()).collect();
    let mut dangling: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for scenario in &scenarios {
        if let Some(id) = scenario
            .subject_id
            .as_ref()
            .map(canon_model::SubjectId::as_str)
            .filter(|id| !known.contains(*id))
        {
            dangling
                .entry(id)
                .or_default()
                .push(scenario.scenario_id.as_str());
        }
    }
    let audits = next_of.is_none().then(|| audit_summary(&ctx)).flatten();

    // ── fail closed: .feature edits the index refresh could not take ──
    // The same decision `canon gate check` and the ship guard fail on:
    // every count below would describe specs the files no longer say, so
    // the step that unblocks it is the only step. A root still on the
    // pre-0.17 layout is never read: `canon migrate` moves it (0.17 D1).
    let unrefreshable = if picked.is_some() {
        Vec::new()
    } else {
        crate::inventory::unrefreshable_roots(repo, ctx.records())
    };
    if !unrefreshable.is_empty() {
        let quote = |roots: &[&crate::inventory::UnrefreshableRoot]| {
            roots
                .iter()
                .map(|root| format!("`{}`", root.id.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (old, stale): (Vec<_>, Vec<_>) = unrefreshable
            .iter()
            .partition(|root| root.pre_0_17.is_some());
        if scenarios.is_empty() {
            warnings.push(Warning::new(
                "LEDGER_NO_SCENARIOS",
                "the ledger holds no scenario records, so every subject reads as owning none",
            ));
        }
        if !old.is_empty() {
            let ids = quote(&old);
            warnings.push(Warning::new("LAYOUT_MIGRATION_REQUIRED", format!("spec root(s) {ids} are on the pre-0.17 layout (`features/kind=feature/`), which canon no longer reads, so `canon gate check` fails and no subject is suggested to move on")));
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
                command: "canon migrate".into(),
                why: format!("spec root(s) {ids} hold their .feature files under `features/kind=feature/`; `canon migrate` moves them to `kind=feature/` directly under the root"),
            });
        }
        if !stale.is_empty() {
            let ids = quote(&stale);
            let (violations, errors) = stale.iter().fold((0, 0), |(v, e), root| {
                (v + root.violations, e + root.sync_errors)
            });
            warnings.push(Warning::new("SCENARIO_INDEX_NOT_REFRESHED", format!("the scenario index for spec root(s) {ids} is stale and could not be refreshed, so `canon gate check` fails and no subject is suggested to move on")));
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
                command: "canon inventory sync".into(),
                why: format!(
                    "the .feature files under spec root(s) {ids} changed, but the automatic refresh could not index them ({violations} format violation(s), {errors} sync error(s)); this names each format violation or duplicate id to fix{}", crate::served::within(".canon/specs")
                ),
            });
        }
        let summaries = summaries.into_iter().map(|(_, summary)| summary).collect();
        let unowned = unowned
            .iter()
            .map(|s| s.scenario_id.as_str().to_string())
            .collect();
        let mut report = finish(
            repo,
            &ctx.policy,
            warnings,
            summaries,
            unowned,
            audits,
            next,
        );
        report.advisory_mode = advisory_mode;
        report.lint = lint;
        report.adopted_with_waived_workflows = adopted_with_waived_workflows;
        return report;
    }

    // ── next: global rules ──
    // Where nobody can tell what the rules ask, `canon gate check` refuses, so it blocks every subject: repair it first, and
    // suggest no status move.
    let policy_blocks = !ctx.policy.lint.problems().is_empty();
    if policy_blocks {
        next.push(policy_step(&ctx.policy));
    }
    for (id, tagged) in &dangling {
        warnings.push(Warning::new("SCENARIO_SUBJECT_UNKNOWN", format!("{} scenario(s) are tagged `@subject:{id}` but no subject `{id}` exists (first: {})", tagged.len(), tagged[0])));
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Planner),
            command: format!("canon subjects create --id {id} --domain <domain> --title \"<title>\" --actor <unit> --session <session>"),
            why: format!("{} scenario(s) are tagged @subject:{id}, which no subject record carries", tagged.len()),
        });
    }
    if subjects.is_empty() && dangling.is_empty() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Planner),
            command: "canon subjects create --id <id> --domain <domain> --title \"<title>\" --actor <unit> --session <session>".into(),
            why: "no subject exists yet; a subject is the unit status, review and shipping track".into(),
        });
    }

    // ── next: per-subject rules, closest to done first ──
    // `canon status` refreshes a stale scenario index before this runs
    // (module doc), so an empty index under a .feature corpus that holds
    // scenarios means the refresh refused: a format violation or a
    // duplicate id, which `canon inventory sync` names. Say that once
    // instead of one "owns no scenario" step per subject. But when the
    // .feature corpus itself holds no scenario, there is nothing to
    // index: the next step is writing features and scenarios, so each
    // subject gets its `scenarios create --id … --subject` step below.
    let corpus_has_scenarios = || {
        spec_roots
            .iter()
            .any(|root| !scan_feature_corpus(&root.root).is_empty())
    };
    let promote_manual = !matches!(
        crate::write_mode::configured_promote_mode(&repo.join("canon.yaml")),
        Ok(canon_model::files::canon_yaml::PromoteMode::Auto)
    );
    let mut owners: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    // picked records hold no scenario of other subjects, and a current index none only where the files hold none
    if picked.is_none() && scenarios.is_empty() && !subjects.is_empty() && corpus_has_scenarios() {
        warnings.push(Warning::new(
            "LEDGER_NO_SCENARIOS",
            "the ledger holds no scenario records, so every subject reads as owning none",
        ));
        next.push(NextStep {
            command: "canon inventory sync".into(),
            why: format!("the .feature files hold scenarios but the index holds none, so the automatic refresh could not index them; this names each format violation or duplicate id to fix{}", crate::served::within(".canon/specs")),
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
        });
    } else {
        // A subject waiting on its brief starts no work, so it asks for
        // no feature either.
        if scenarios.is_empty() && summaries.iter().any(|(_, summary)| !awaits_brief(summary)) {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!("canon features create --id <area>.<surface> --title \"<feature>\" --actor <unit> --session <session>{}", project_flag(&roots, None)),
                why: format!("no .feature file holds a scenario yet; write the features{}, then each subject's scenarios with `canon scenarios create --id … --subject <id>`", crate::served::or("", " with `canon features create`")),
            });
        }
        let mut by_priority: Vec<&(&Subject, SubjectSummary)> = summaries
            .iter()
            .filter(|(s, _)| NEXT_ORDER.contains(&s.status))
            .collect();
        by_priority.sort_by_key(|(s, _)| {
            (
                rank(&NEXT_ORDER, s.status),
                s.subject_id.as_str().to_string(),
            )
        });
        let inputs = StepInputs {
            ctx: &ctx,
            joins: &joins,
            all: &scenarios,
            taken: &taken,
            roots: &roots,
            policy_never_approved: matches!(
                crate::policy_approval::approval_state(repo),
                crate::policy_approval::ApprovalState::Unapproved
            ),
            ship: crate::subject::ShipReads {
                code_tree: &derived.code_tree,
                flow_changes: derived.flow_changes,
                workflows: &derived.workflows,
                flow_scenarios: &derived.flow_scenarios,
                unrefreshable: &std::cell::OnceCell::new(),
                stubs: &std::cell::OnceCell::new(),
            },
        };
        for (subject, summary) in by_priority {
            let start = next.len();
            subject_steps(
                &inputs,
                !policy_blocks,
                promote_manual,
                subject,
                summary,
                &mut next,
            );
            owners.push((start..next.len(), subject.subject_id.as_str().to_string()));
        }
    }

    if let Some(first) = unowned.first() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
            command: "canon status".into(),
            why: format!(
                "{} scenario(s) carry no @subject tag (first: {}); add `@subject:<id>` above each in its .feature file{}, then check again: status re-indexes the edited files itself",
                unowned.len(),
                first.scenario_id.as_str(),
                crate::served::within(".canon/specs")
            ),
        });
    }

    let summaries = summaries.into_iter().map(|(_, summary)| summary).collect();
    let unowned = unowned
        .iter()
        .map(|s| s.scenario_id.as_str().to_string())
        .collect();
    let dangling_references = if whole {
        dangling_references(repo, &ctx, &mut warnings)
    } else {
        None
    };
    let mut report = finish(
        repo,
        &ctx.policy,
        warnings,
        summaries,
        unowned,
        audits,
        next,
    );
    report.advisory_mode = advisory_mode;
    report.lint = lint;
    report.adopted_with_waived_workflows = adopted_with_waived_workflows;
    report.dangling_references = dangling_references;
    if next_of.is_none() {
        report.roadmap = crate::roadmap::status_summary(repo, &ctx);
    }
    for (range, id) in owners {
        for slot in &mut report.step_subjects[range] {
            *slot = Some(id.clone());
        }
    }
    report.scenario_owner = scenario_owner;
    report.change_subjects = change_subjects;
    report
}
