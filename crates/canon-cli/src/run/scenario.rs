//! `canon scenarios` — the handlers of the group.

use crate::cli::scenario::{
    ScenarioAmendArgs, ScenarioCommand, ScenarioNewArgs, ScenarioRetireArgs, ScenarioSupersedeArgs,
};
use chrono::{Timelike, Utc};
use std::process::ExitCode;

pub fn run(cmd: ScenarioCommand) -> ExitCode {
    match cmd {
        ScenarioCommand::New(ScenarioNewArgs {
            tag,
            title,
            subject_id,
            lane,
            case,
            proof,
            flow,
            change_id,
            actor_id,
            session,
            feature,
            project_id,
            repo,
            json,
            ..
        }) => {
            let at = Utc::now()
                .with_nanosecond(0)
                .expect("0 is a valid nanosecond");
            let actor = crate::role::attributed(&actor_id, None, session.session_id.as_ref());
            let spec = crate::scaffold::ScenarioSpec {
                tag,
                title,
                subject: subject_id,
                lane,
                case,
                proof,
                flow,
                change: change_id,
                feature,
                project: project_id,
            };
            ExitCode::from(crate::scaffold::run_scenario_new(
                &repo, &spec, &actor, at, json,
            ))
        }
        ScenarioCommand::Retire(ScenarioRetireArgs {
            scenario_id,
            reason,
            refs,
            approver,
            project_id,
            relayed_via,
            relay_ref,
            actor,
            session,
            repo,
            dry_run,
            json,
        }) => ExitCode::from(crate::scenario_state::run(
            &repo,
            crate::scenario_state::Leaf::Retire,
            &crate::scenario_state::Call {
                scenario: &scenario_id,
                project: project_id.as_ref(),
                by: &[],
                reason: &reason,
                refs: &refs,
                approver: &approver,
                relayed_via: relayed_via.as_deref(),
                relay_ref: relay_ref.as_deref(),
                actor: actor.as_deref(),
                session: session.session_id.as_ref(),
                dry_run: dry_run.dry_run,
                json,
            },
        )),
        ScenarioCommand::Supersede(ScenarioSupersedeArgs {
            scenario_id,
            by,
            reason,
            refs,
            approver,
            project_id,
            relayed_via,
            relay_ref,
            actor,
            session,
            repo,
            dry_run,
            json,
        }) => ExitCode::from(crate::scenario_state::run(
            &repo,
            crate::scenario_state::Leaf::Supersede,
            &crate::scenario_state::Call {
                scenario: &scenario_id,
                project: project_id.as_ref(),
                by: &by,
                reason: &reason,
                refs: &refs,
                approver: &approver,
                relayed_via: relayed_via.as_deref(),
                relay_ref: relay_ref.as_deref(),
                actor: actor.as_deref(),
                session: session.session_id.as_ref(),
                dry_run: dry_run.dry_run,
                json,
            },
        )),
        ScenarioCommand::Amend(ScenarioAmendArgs {
            scenario_id,
            reason,
            refs,
            approver,
            project_id,
            relayed_via,
            relay_ref,
            actor,
            session,
            repo,
            dry_run,
            json,
        }) => ExitCode::from(crate::scenario_state::run_amend(
            &repo,
            &crate::scenario_state::AmendCall {
                scenario: &scenario_id,
                project: project_id.as_ref(),
                reason: &reason,
                refs: &refs,
                approver: &approver,
                relayed_via: relayed_via.as_deref(),
                relay_ref: relay_ref.as_deref(),
                actor: actor.as_deref(),
                session: session.session_id.as_ref(),
                dry_run: dry_run.dry_run,
                json,
            },
        )),
    }
}
