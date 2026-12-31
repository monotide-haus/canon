//! `canon plugins` — the handlers of the group.

use crate::cli::plugin::{PluginCommand, PluginSyncArgs};
use crate::cli_error::CliErrorExt as _;
use std::process::ExitCode;

pub fn run(cmd: PluginCommand) -> ExitCode {
    match cmd {
        PluginCommand::Sync(PluginSyncArgs {
            plugin_id,
            repo,
            spec_root,
            dry_run,
            json,
            ..
        }) => run_plugin_sync(
            &repo,
            &plugin_id,
            spec_root.as_deref(),
            dry_run.dry_run,
            json,
        ),
    }
}

/// `canon plugins sync <plugin-id> [--spec-root <dir>]` (s16 P4,
/// `crate::plugin_sync::run_sync`'s own doc): `2` on a resolution
/// error (unresolved plugin id, no registered `OverlaySource`, or a
/// `specs:` config fault — mirrors `canon inventory sync`'s own
/// refused-invocation exit code), `1` when a write attempt itself
/// failed for some candidate (`outcome.is_clean()` false), `0`
/// otherwise (including the common zero-new-writes idempotent re-sync
/// case).
fn run_plugin_sync(
    repo: &std::path::Path,
    plugin_id: &str,
    spec_root: Option<&std::path::Path>,
    dry_run: bool,
    json: bool,
) -> ExitCode {
    match crate::plugin_sync::run_sync(repo, plugin_id, spec_root, dry_run) {
        Ok(outcome) => {
            crate::say_raw!(json, "{}", crate::plugin_sync::format_human(&outcome));
            let data = crate::plugin_sync::format_json(&outcome);
            if outcome.is_clean() {
                if json {
                    crate::json_out::data("plugins sync", &data);
                }
                ExitCode::SUCCESS
            } else {
                let errors: Vec<&str> = outcome
                    .roots
                    .iter()
                    .flat_map(|root| root.errors.iter().map(String::as_str))
                    .collect();
                let first_error = errors.first().copied().unwrap_or_default().to_string();
                if dry_run {
                    // A preview writes nothing: what it could not check is a repository read that failed, a refusal, which carries no `data` (the errors are in its message).
                    let error = crate::read_cause::repo_error(format!("{} (preview: {} error(s) in all)", first_error, errors.len())).hint(atip::Hint::text("fix what the message names, then run `canon plugins sync --dry-run` again; nothing was written"));
                    return ExitCode::from(error.emit("canon plugins sync", json));
                }
                let error = if outcome.total_written() == 0 {
                    // The writes were tried and none landed: one failure of the work that kept nothing.
                    crate::cli_error::failed("WRITE_FAILED", first_error).hint(atip::Hint::text("data.roots names each error; nothing was written, so run `canon plugins sync` again once they are fixed"))
                } else {
                    // Some candidates were written and others were not: stopped part-way, what was written stays.
                    crate::incomplete::read_status(
                        "read what `plugins sync` wrote before it stopped: the candidates it wrote stay, `data.roots` names each one it could not write",
                    );
                    crate::cli_error::failed(
                        "PLUGIN_SYNC_INCOMPLETE",
                        "some candidates could not be written",
                    )
                    .reason("WRITE_FAILED")
                    .hint(atip::Hint::text(
                        "data.roots names each error; the candidates that were written stay",
                    ))
                };
                ExitCode::from(error.emit_with_data("canon plugins sync", json, &data))
            }
        }
        Err(err) => {
            let error = match &err {
                // `run_sync` reads the config and the spec roots and takes no scenario-index lock and writes no index, so no other variant can come
                // from it; one that did would be a canon bug, not a lock to wait for.
                crate::plugin_sync::PluginSyncError::Inventory(
                    crate::inventory::InventoryError::Store(_) | crate::inventory::InventoryError::Stopped { .. } | crate::inventory::InventoryError::Locked(_) | crate::inventory::InventoryError::Unavailable(_),
                ) => unreachable!("`plugins sync` takes no scenario-index lock and writes no index: {err}"),
                crate::plugin_sync::PluginSyncError::Unavailable(error) => error.clone(),
                crate::plugin_sync::PluginSyncError::Inventory(crate::inventory::InventoryError::Config(_)) => crate::cli_error::refused("CONFIG_INVALID", err.to_string()).reason("SPECS").hint(atip::Hint::text(format!("fix the `specs:` section of {}, then run `canon plugins sync` again", crate::served::place("canon.yaml", "canon.yaml")))),
                crate::plugin_sync::PluginSyncError::Inventory(crate::inventory::InventoryError::Storage(open)) => crate::read_cause::store_cli_error(open),
                crate::plugin_sync::PluginSyncError::UnknownSource(_) | crate::plugin_sync::PluginSyncError::UnresolvedPlugin(_) | crate::plugin_sync::PluginSyncError::NoOverlay(_) => crate::cli_error::refused("PLUGIN_REQUIRED", err.to_string()).hint(atip::Hint::text(crate::served::or("check that the plugin is installed under `.canon/plugins/` and declares an overlay, then run `canon plugins sync` again", "whoever runs the server installs the plugin, with the overlay it declares; then run `canon plugins sync` again"))),
            };
            ExitCode::from(error.emit("canon plugins sync", json))
        }
    }
}
