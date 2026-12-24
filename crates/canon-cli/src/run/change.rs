//! `canon changes` — the handlers of the group.

use crate::change_state::{Call, Leaf};
use crate::cli::change::{ChangeCloseArgs, ChangeCommand, ChangeNewArgs, ChangeReopenArgs};
use std::process::ExitCode;

pub fn run(cmd: ChangeCommand) -> ExitCode {
    match cmd {
        ChangeCommand::New(ChangeNewArgs {
            slug,
            subject_id,
            change_kind,
            title,
            author,
            repo,
            json,
            ..
        }) => ExitCode::from(crate::change::run_new(
            &repo,
            &slug,
            &subject_id,
            change_kind,
            &title,
            (
                author.actor.unwrap_or_default().trim(),
                &crate::authors::session_of(author.session_id.as_ref()),
            ),
            json,
        )),
        ChangeCommand::Defer(args) => close(Leaf::Defer, &args),
        ChangeCommand::Drop(args) => close(Leaf::Drop, &args),
        ChangeCommand::Reopen(ChangeReopenArgs {
            change_id,
            reason,
            refs,
            approver,
            relayed_via,
            relay_ref,
            actor,
            repo,
            dry_run,
            json,
            ..
        }) => ExitCode::from(crate::change_state::run(
            &repo,
            Leaf::Reopen,
            &Call {
                change: &change_id,
                reason: &reason,
                refs: &refs,
                approver: &approver,
                relayed_via: relayed_via.as_deref(),
                relay_ref: relay_ref.as_deref(),
                actor: actor.as_deref(),
                dry_run: dry_run.dry_run,
                json,
            },
        )),
        ChangeCommand::Get(args) => ExitCode::from(crate::change_read::run_get(&args)),
        ChangeCommand::List(args) => ExitCode::from(crate::change_read::run_list(&args)),
        ChangeCommand::Link(args) => ExitCode::from(crate::links::run_link(&args)),
        ChangeCommand::Unlink(args) => ExitCode::from(crate::links::run_unlink(&args)),
    }
}

/// `canon changes defer` and `canon changes drop`: the same call with another state.
fn close(leaf: Leaf, args: &ChangeCloseArgs) -> ExitCode {
    let ChangeCloseArgs {
        change_id,
        reason,
        refs,
        approver,
        relayed_via,
        relay_ref,
        actor,
        repo,
        dry_run,
        json,
        ..
    } = args;
    ExitCode::from(crate::change_state::run(
        repo,
        leaf,
        &Call {
            change: change_id,
            reason,
            refs,
            approver,
            relayed_via: relayed_via.as_deref(),
            relay_ref: relay_ref.as_deref(),
            actor: actor.as_deref(),
            dry_run: dry_run.dry_run,
            json: *json,
        },
    ))
}
