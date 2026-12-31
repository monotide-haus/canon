//! Running `canon gate install-hooks`: merging the hook entry into the agent settings files and writing the pre-commit script.

use std::path::Path;

use canon_gate::{HookEntry, InstallOutcome, PRE_COMMIT_SCRIPT, install_hooks};
use canon_model::paths;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;

/// `canon gate install-hooks`: whether the hooks changed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateInstallHooksReport {
    /// True when `--dry-run` previewed the install without writing.
    pub dry_run: bool,
    /// True when an agent hook file (`.claude/settings.json` or `.codex/hooks.json`) changed or, under `--dry-run`, would change; it says nothing of the pre-commit script or of any git hook.
    pub installed: bool,
    /// True when the pre-commit script was written or, under `--dry-run`, would be; no git hook is installed either way.
    pub pre_commit_script_written: bool,
}

impl crate::reports::Report for GateInstallHooksReport {}

/// `canon gate install-hooks [--repo] [--event] [--matcher] [--command]
/// [--timeout]` (task 4.1's CLI wiring, design decision 8): idempotent,
/// diff-only merge of one hook-seam entry into BOTH
/// `<repo>/.claude/settings.json` and `<repo>/.codex/hooks.json` via
/// `canon_gate::install_hooks` — pure `serde_json::Value` merge logic,
/// this function only owns the file I/O around it. When neither file
/// carries ANY existing `canon gate`-invoking command (checked BEFORE
/// this call's own edit), also emits the generic
/// `canon-gate-pre-commit.sh` (`PRE_COMMIT_SCRIPT`, task 4.2) into
/// `<repo>/.canon/scripts/`, matching spec.md's "a non-donor repo gets a generic
/// pre-commit script" scenario.
pub fn run_install_hooks(
    repo: &Path,
    event: &str,
    matcher: Option<&str>,
    command: &str,
    timeout: u32,
    dry_run: bool,
    json: bool,
) -> u8 {
    let repo = resolve_repo_root(repo);
    if !repo.is_dir() {
        let what = if repo.exists() {
            "is not a directory"
        } else {
            "does not exist"
        };
        return crate::cli_error::refused("HOOKS_REPO_INVALID", format!("`{}` {what}", repo.display())).hint(atip::Hint::text("pass --repo <dir> naming an existing directory (a git checkout whose hooks you want installed), then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
    }
    let entry = HookEntry::new(event, matcher.map(str::to_string), command, timeout);

    let claude_path = repo.join(".claude").join("settings.json");
    let codex_path = repo.join(".codex").join("hooks.json");

    let already_has_canon_gate_command =
        any_canon_gate_command(&read_json_or_default(&claude_path))
            || any_canon_gate_command(&read_json_or_default(&codex_path));
    let script_path = repo.join(paths::PRE_COMMIT_SCRIPT);
    let writes_script = !already_has_canon_gate_command && !script_path.exists();

    // Every target is checked before the first is written: a refusal on a later one leaves the earlier ones as they were.
    for path in [&claude_path, &codex_path] {
        match install_into(path, &entry, true) {
            Ok(InstallOutcome::Installed) => {
                if let Err(e) = crate::write_mode::check_writable(path) {
                    return crate::write_mode::unwritable(path, &e)
                        .emit("canon gate install-hooks", json);
                }
            }
            Ok(_) => {}
            Err(e) => {
                let code = crate::read_cause::hooks_file_code(&e);
                return crate::cli_error::refused(code, e.to_string()).hint(atip::Hint::text("check that the hook file under .claude / .codex is a readable JSON file and that its directory can be created, then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
            }
        }
    }
    if writes_script
        && let Err(e) = crate::write_mode::check_creatable(&script_path, true)
            .and_then(|()| crate::write_mode::check_writable(&script_path))
    {
        return crate::write_mode::unwritable(&script_path, &e)
            .emit("canon gate install-hooks", json);
    }

    // One write that fails and left nothing written is the I/O category's `WRITE_FAILED`; the second file failing after the first was
    // written is the install stopping part-way, `HOOKS_INSTALL_INCOMPLETE`, and the first file stays.
    let claude_outcome = match install_into(&claude_path, &entry, dry_run) {
        Ok(o) => o,
        Err(e) => {
            return crate::cli_error::refused("WRITE_FAILED", e.to_string()).hint(atip::Hint::text("check that this is a git checkout whose hooks directory is writable, then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
        }
    };
    let codex_result = match crate::incomplete::injected_stop("hooks-second-file") {
        Some(stop) if !dry_run => Err(stop.to_string()),
        _ => install_into(&codex_path, &entry, dry_run).map_err(|e| e.to_string()),
    };
    let codex_outcome = match codex_result {
        Ok(o) => o,
        Err(e) if !dry_run && matches!(claude_outcome, InstallOutcome::Installed) => {
            crate::incomplete::read_status(&format!(
                "read what the install wrote before it stopped: {} is installed, {} is not",
                claude_path.display(),
                codex_path.display()
            ));
            return crate::cli_error::failed("HOOKS_INSTALL_INCOMPLETE", format!("installed the hook in {}, but could not write {}: {e}", claude_path.display(), codex_path.display()))
                .reason("WRITE_FAILED").hint(atip::Hint::text("the first hook file stays installed; check that the other hook file and its directory are writable, then run `canon gate install-hooks` again"))
                .emit("canon gate install-hooks", json);
        }
        Err(e) => {
            return crate::cli_error::refused("WRITE_FAILED", e).hint(atip::Hint::text("check that this is a git checkout whose hooks directory is writable, then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
        }
    };

    let mut script_written = false;
    if writes_script {
        if !dry_run {
            // `hooks-script` (a debug build's test seam, `incomplete::injected_stop`): the write of the pre-commit script fails.
            let written = match crate::incomplete::injected_stop("hooks-script") {
                Some(stop) => Err(stop),
                None => write_pre_commit_script(&script_path),
            };
            if let Err(e) = written {
                let message = format!("failed to write {}: {e}", script_path.display());
                // Both hook files were written (or were already there): a script that fails now stops the install part-way.
                if matches!(claude_outcome, InstallOutcome::Installed)
                    || matches!(codex_outcome, InstallOutcome::Installed)
                {
                    crate::incomplete::read_status(
                        "read what the install wrote before it stopped: the hook files are installed, the pre-commit script is not",
                    );
                    return crate::cli_error::failed("HOOKS_INSTALL_INCOMPLETE", message)
                        .reason("WRITE_FAILED").hint(atip::Hint::text("the hook files stay installed; check that the path of the script is writable and the disk has room, then run `canon gate install-hooks` again"))
                        .emit("canon gate install-hooks", json);
                }
                return crate::cli_error::refused("WRITE_FAILED", message).hint(atip::Hint::text("check that the path is writable and the disk has room, then run the command again")).emit("canon gate install-hooks", json);
            }
        }
        script_written = true;
    }

    let changed = !matches!(
        (claude_outcome, codex_outcome),
        (InstallOutcome::Unchanged, InstallOutcome::Unchanged)
    );
    let hook_files = format!("{} and {}", claude_path.display(), codex_path.display());
    if changed {
        crate::say!(
            json,
            "canon gate install-hooks: {} the agent hook in {hook_files}",
            if dry_run {
                "would install"
            } else {
                "installed"
            }
        );
    } else {
        crate::say!(
            json,
            "canon gate install-hooks: no diff, nothing written to {hook_files}"
        );
    }
    if script_written {
        crate::say!(
            json,
            "canon gate install-hooks: {} the pre-commit script {}",
            if dry_run { "would write" } else { "wrote" },
            script_path.display()
        );
    } else {
        crate::say!(
            json,
            "canon gate install-hooks: the pre-commit script {} is not written here (a canon gate hook or the script already exists)",
            script_path.display()
        );
    }
    crate::say!(
        json,
        "canon gate install-hooks: no git hook was installed; copy the script to .git/hooks/pre-commit or call it from a hook runner"
    );
    if !changed && !script_written {
        crate::json_out::mark_unchanged();
    }
    if json {
        crate::json_out::data(
            "gate install-hooks",
            &GateInstallHooksReport {
                dry_run,
                installed: changed,
                pre_commit_script_written: script_written,
            },
        );
    }
    0
}

fn read_json_or_default(path: &Path) -> serde_json::Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn any_canon_gate_command(settings: &serde_json::Value) -> bool {
    let Some(events) = settings.get("hooks").and_then(serde_json::Value::as_object) else {
        return false;
    };
    events
        .values()
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(|group| group.get("hooks"))
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .any(|hook| {
            hook.get("command")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|c| c.starts_with("canon gate"))
        })
}

/// The settings of an existing hook file, `{}` when there is none (or its text is not JSON, which the install replaces); a file the system will not
/// read is the error, so it is told as what it is (`HOOKS_FILE_DENIED`, `HOOKS_FILE_UNAVAILABLE`) before anything is written.
fn read_hook_settings(path: &Path) -> std::io::Result<serde_json::Value> {
    match canon_store::eio::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({}))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::json!({})),
        Err(e) => Err(e),
    }
}

fn install_into(path: &Path, entry: &HookEntry, dry_run: bool) -> std::io::Result<InstallOutcome> {
    let mut settings = read_hook_settings(path)?;
    let outcome = install_hooks(&mut settings, entry);
    if dry_run && matches!(outcome, InstallOutcome::Installed) {
        crate::write_mode::check_creatable(path, true)?;
    }
    if matches!(outcome, InstallOutcome::Installed) && !dry_run {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            format!(
                "{}\n",
                serde_json::to_string_pretty(&settings).expect("hook settings always serialize")
            ),
        )?;
    }
    Ok(outcome)
}

fn write_pre_commit_script(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, PRE_COMMIT_SCRIPT)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(path, perms)?;
    };
    Ok(())
}
