//! `canon context-packs` — the handlers of the group.

use crate::cli::context_pack::{
    ContextPackAddArgs, ContextPackCommand, ContextPackShowArgs, ContextPackVerifyArgs,
};
use crate::cli_error::CliErrorExt as _;
use std::process::ExitCode;

pub fn run(cmd: ContextPackCommand) -> ExitCode {
    match cmd {
        ContextPackCommand::Add(args) => run_context_pack_add(args),
        ContextPackCommand::Show(ContextPackShowArgs { pack, repo, json }) => {
            run_context_pack_show(&repo, &pack, json)
        }
        ContextPackCommand::Verify(ContextPackVerifyArgs { pack, repo, json }) => {
            run_context_pack_verify(&repo, &pack, json)
        }
    }
}

fn run_context_pack_add(args: ContextPackAddArgs) -> ExitCode {
    let ContextPackAddArgs {
        manifest,
        repo,
        json,
        ..
    } = args;
    let repo = crate::context::resolve_repo_root(&repo);
    match crate::context_pack::create_from_manifest(&repo, &manifest) {
        Ok(pack) => {
            if json {
                crate::json_out::data("context-packs create", &pack);
            } else {
                say_unread(&pack);
                // Pasted into a response file, where the whole id is what stands.
                std::println!("{}", pack.id);
            }
            ExitCode::SUCCESS
        }
        Err(error) => ExitCode::from(
            error
                .to_cli_error()
                .emit("canon context-packs create", json),
        ),
    }
}

/// The text answer's lines for what git could not read of the uncommitted changes, on stderr: stdout stays the pack id.
fn say_unread(pack: &crate::context_pack::ContextPack) {
    for note in &pack.repo.unread {
        crate::human_err!("canon context-packs: git could not read {note}");
    }
}

fn run_context_pack_show(repo: &std::path::Path, id: &str, json: bool) -> ExitCode {
    if let Some(error) = crate::context_pack::pack_id_usage_error(id) {
        return ExitCode::from(error.emit("canon context-packs get", json));
    }
    let repo = crate::context::resolve_repo_root(repo);
    match crate::context_pack::show(&repo, id) {
        Ok(pack) => {
            if json {
                crate::json_out::data("context-packs get", &pack);
            } else {
                say_unread(&pack);
                // Pasted into a response file, where the whole id is what stands.
                std::println!("{}", pack.id);
            }
            ExitCode::SUCCESS
        }
        Err(error) => ExitCode::from(error.to_cli_error().emit("canon context-packs get", json)),
    }
}

fn run_context_pack_verify(repo: &std::path::Path, id: &str, json: bool) -> ExitCode {
    if let Some(error) = crate::context_pack::pack_id_usage_error(id) {
        return ExitCode::from(error.emit("canon context-packs verify", json));
    }
    let repo = crate::context::resolve_repo_root(repo);
    match crate::context_pack::verify(&repo, id) {
        Ok(()) => {
            if json {
                crate::json_out::data(
                    "context-packs verify",
                    &crate::context_pack::VerifyReport {
                        id: id.to_string(),
                        verified: true,
                    },
                );
            } else {
                println!("context pack {id} verified");
            }
            ExitCode::SUCCESS
        }
        // The check's negative answer: the pack was read and does not verify. `data` says so; a pack that cannot be read at all is a refusal.
        Err(error @ crate::context_pack::ContextPackError::Tampered { .. }) => {
            let failed = crate::cli_error::failed("CONTEXT_PACK_VERIFY_FAILED", error.to_string()).hint(atip::Hint::text("restore the pack from version control (`git checkout -- <path>`), or create a fresh pack with `canon context-packs create`"));
            ExitCode::from(failed.emit_with_data(
                "canon context-packs verify",
                json,
                &crate::context_pack::VerifyReport {
                    id: id.to_string(),
                    verified: false,
                },
            ))
        }
        Err(error) => ExitCode::from(
            error
                .to_cli_error()
                .emit("canon context-packs verify", json),
        ),
    }
}
