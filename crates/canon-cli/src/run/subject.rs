//! `canon subjects` — the handlers of the group.

use crate::cli::subject::{
    SubjectAdoptArgs, SubjectCommand, SubjectMoveArgs, SubjectNewArgs, SubjectShowArgs,
    SubjectUnadoptArgs,
};
use std::process::ExitCode;

pub fn run(cmd: SubjectCommand) -> ExitCode {
    match cmd {
        SubjectCommand::New(SubjectNewArgs {
            subject,
            domain,
            title,
            summary,
            owner_role,
            actor_id,
            session,
            repo,
            json,
            ..
        }) => ExitCode::from(crate::subject::run_new(
            &repo,
            &crate::subject::NewSubject {
                subject_id: &subject,
                domain: &domain,
                title: &title,
                summary: summary.as_deref().unwrap_or_default(),
                owner_role: &owner_role,
            },
            crate::subject::Actor {
                id: &actor_id,
                session: session.session_id.as_ref(),
            },
            json,
        )),
        SubjectCommand::Adopt(SubjectAdoptArgs {
            change_id,
            subject_id,
            repo,
            dry_run,
            json,
            ..
        }) => ExitCode::from(crate::subject::run_adopt(
            &repo,
            &change_id,
            &subject_id,
            dry_run.dry_run,
            json,
        )),
        SubjectCommand::Unadopt(SubjectUnadoptArgs {
            change_id,
            subject_id,
            repo,
            dry_run,
            json,
            ..
        }) => ExitCode::from(crate::subject::run_unadopt(
            &repo,
            &change_id,
            &subject_id,
            dry_run.dry_run,
            json,
        )),
        SubjectCommand::Show(SubjectShowArgs {
            subject,
            repo,
            json,
        }) => ExitCode::from(crate::subject::run_show(&repo, &subject, json)),
        SubjectCommand::Move(SubjectMoveArgs {
            subject,
            to,
            override_reason,
            reason,
            pir_days,
            change_id,
            actor_id,
            session,
            repo,
            json,
            ..
        }) => ExitCode::from(crate::subject::run_move(
            &repo,
            &subject,
            to,
            override_reason.as_deref(),
            reason.as_deref(),
            pir_days,
            change_id.as_ref(),
            crate::subject::Actor {
                id: &actor_id,
                session: session.session_id.as_ref(),
            },
            json,
        )),
    }
}
