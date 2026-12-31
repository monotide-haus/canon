//! Which repository a command reads, and whether its `canon.yaml` is there and well formed.

use std::path::{Path, PathBuf};

use crate::cli_error::CliError;
#[cfg(doc)]
use crate::context::resolve_surface;

/// `--repo <dir>` root resolution (design D7, task 1.4): a bare `canon
/// context` (`--repo` omitted — clap's `default_value = "."`) or an
/// explicit `--repo .` resolves the PROJECT root — the nearest ancestor of
/// cwd carrying a `canon.yaml`, the identical repo-root marker `canon
/// fmt`/`canon gate` key off — so running `canon context` from any
/// subdirectory still reads the repo ROOT's `<repo>/.canon/policy.yaml`,
/// never a subdirectory's absence of one. Any OTHER explicit `--repo
/// <dir>` is used as-is (no walk), matching every other canon-cli root
/// argument (`canon format`'s `root`, `canon gate`'s `GateCtx::from_repo`).
/// No ancestor of cwd carries a `canon.yaml`? Falls back to cwd itself —
/// the exact prior "repo used as-is" behavior for a directory with no
/// canon state at all
/// (`resolve_surface_never_fails_on_a_repo_with_no_canon_state_at_all`).
/// A command that needs canon state does not run on that fallback: `main`
/// refuses it first ([`require_config`]).
///
/// Called by `main.rs`'s `run_context` BEFORE [`resolve_surface`] —
/// `resolve_surface` itself stays a pure "(already-resolved repo, opts) ->
/// surface" fold (its own doc below), so this is the ONE place the
/// ancestor walk happens, never duplicated per call site.
pub fn resolve_repo_root(repo: &Path) -> PathBuf {
    if repo != Path::new(".") {
        return repo.to_path_buf();
    }
    discover_repo_root()
}

/// The nearest ancestor of the current directory holding a `canon.yaml`,
/// else the current directory: what `--repo` means when it is absent (D5).
pub fn discover_repo_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.ancestors()
        .find(|dir| dir.join("canon.yaml").is_file())
        .map(Path::to_path_buf)
        .unwrap_or(cwd)
}

/// The commands with a `--repo` option that run without a `canon.yaml`
/// there, and why. Every other command that takes `--repo` needs canon
/// state and is refused by [`require_config`] when it finds none, instead of
/// grading an empty repo (`gate check` used to print `clean` for a
/// directory canon was never set up in).
pub const CONFIG_EXEMPT: &[(&str, &str)] = &[
    ("init", "creates canon.yaml"),
    (
        "migrate",
        "carries its own CONFIG_REQUIRED refusal, worded for the layout it moves",
    ),
    ("demo-init", "scaffolds a new repo, canon.yaml included"),
    (
        "demo-review",
        "refuses with DEMO_REQUIRED when `demo-init` has not run",
    ),
    (
        "works-backup",
        "copies the database of the works, which a canon server keeps outside every repository",
    ),
    (
        "context",
        "a capability query that never fails: without a canon.yaml it describes the built-in surface",
    ),
    (
        "regime-show",
        "reads no repo: it only builds a key from its arguments",
    ),
    (
        "adapter-validate",
        "reads one response file; the context-pack join runs only when a canon.yaml is found",
    ),
    (
        "adapter-authorize",
        "reads .canon/policy.yaml only; an absent policy is default denial",
    ),
    (
        "context-packs create",
        "a context pack is made from the git tree and never reads canon.yaml",
    ),
    (
        "context-packs get",
        "a context pack is made from the git tree and never reads canon.yaml",
    ),
    (
        "context-packs verify",
        "a context pack is made from the git tree and never reads canon.yaml",
    ),
    (
        "prompts create",
        "a prompt bundle is stored beside the git tree and never reads canon.yaml",
    ),
    (
        "prompts get",
        "a prompt bundle is stored beside the git tree and never reads canon.yaml",
    ),
    (
        "retrieve",
        "run by agent hooks in any directory: with no repo state it finds no guidance and prints none",
    ),
    (
        "runs create",
        "run by agent hooks in any directory: the run manifest and the learn store default to `.canon/`",
    ),
    (
        "runs end",
        "closes a run `runs create` opened, found by id under `.canon/`",
    ),
    (
        "strategies approval-payload",
        "the strategy store defaults to `.canon/learn`; canon.yaml only tunes it",
    ),
    (
        "strategies promote",
        "the strategy store defaults to `.canon/learn`; canon.yaml only tunes it",
    ),
    (
        "strategies rollback",
        "the strategy store defaults to `.canon/learn`; canon.yaml only tunes it",
    ),
    (
        "skills-install",
        "projects the guides into the directory; canon.yaml only records the harness choice",
    ),
    (
        "skills-check",
        "inspects the directory's install; canon.yaml only supplies the harness choice",
    ),
    (
        "skills-doctor",
        "inspects the directory's install; canon.yaml only supplies the harness choice",
    ),
    (
        "tasks done",
        "run by agent hooks and pre-commit scripts: it flips a plan row on evidence it finds and refuses otherwise",
    ),
    (
        "gate promote",
        "run by agent hooks and pre-commit scripts: with nothing staged it reports so",
    ),
    (
        "gate install-hooks",
        "installs hook seams into a repo that may not be set up yet",
    ),
    (
        "completion",
        "writes a shell script from the command tree: no repo state",
    ),
    (
        "dashboard",
        "serves a built app and a snapshot; its canon.yaml section is optional and a missing repo or app is refused with its own code",
    ),
];

/// Whether `command` (a canonical leaf path such as `gate check`) needs a
/// `canon.yaml` at its `--repo`.
pub fn needs_config(command: &str) -> bool {
    !CONFIG_EXEMPT.iter().any(|(exempt, _)| *exempt == command)
}

/// The repo root a command that needs canon state runs against, or the
/// `CONFIG_REQUIRED` refusal when no `canon.yaml` is there (`CONFIG_INVALID` when something that is no file, a directory, stands in its
/// place: a wrong path is the file's to fix, not a missing file). `repo` is `--repo`
/// as given (absent: the nearest ancestor of the current directory holding a
/// `canon.yaml`; present: that directory, no search).
pub fn require_config(repo: Option<&Path>) -> Result<PathBuf, CliError> {
    let root = match repo {
        Some(dir) if dir == Path::new(".") => {
            std::env::current_dir().unwrap_or_else(|_| dir.to_path_buf())
        }
        Some(dir) => dir.to_path_buf(),
        None => discover_repo_root(),
    };
    // The refusal points at `repo` only when the request gave it; a repository found by the search has no argument to blame.
    let at_repo = |refusal: CliError| {
        if crate::call::gave("repo") {
            refusal.field("/repo")
        } else {
            refusal
        }
    };
    match std::fs::metadata(root.join("canon.yaml")) {
        Ok(meta) if meta.is_file() => return Ok(root),
        Ok(_) => {
            return Err(at_repo(
                crate::cli_error::refused(
                    "CONFIG_INVALID",
                    format!("`{}` is not a file", root.join("canon.yaml").display()),
                )
                .reason("CANON_YAML"),
            )
            .hint(atip::Hint::text(format!(
                "replace it with {}{}, then run the command again",
                crate::served::place("the repository's canon.yaml file", "canon.yaml"),
                crate::served::or(" (`canon init` writes one)", "")
            ))));
        }
        Err(_) => {}
    }
    let searched = if repo.is_none() {
        format!("`{}` and its parent directories", root.display())
    } else {
        format!("`{}`", root.display())
    };
    Err(at_repo(crate::cli_error::refused("CONFIG_REQUIRED", format!("no canon.yaml in {searched}")))
        .hint(atip::Hint::text(format!("run `canon init` in the repository root to set canon up, or pass --repo <dir> naming a directory that holds canon.yaml (searched {searched})"))))
}

/// Top-level keys canon removed, which keep the handling they had before `canon.yaml` was validated (0.57): the
/// placement keys (`canon_store::storage::OLD_KEYS`) are refused by the readers that open storage, with the hint to run
/// `canon migrate`, while the commands that do not (`format`, `briefs check`, `policy get`, …) still run on a 0.16 file;
/// the old `ingest:` section is not read at all (`ingest.removal.06`). The schema never sees them.
const REMOVED_TOP_LEVEL_KEYS: [&str; 1] = ["ingest"];

/// The problems of the `canon.yaml` text `text` against `canon-yaml.schema.json` (0.57, #237), as the one line
/// `canon init-check` and the entry gate print, with the reason of the section the first one is in. `None` when it
/// conforms, or does not parse (each reader refuses that as it always has).
pub fn canon_yaml_problems(text: &str) -> Option<(&'static str, String)> {
    use crate::file_schema::{self, File};
    if let Some(message) = crate::migrate_storage::handoff_templates_in(text) {
        return Some(("CANON_YAML", message));
    }
    let mut yaml: serde_yaml::Value = serde_yaml::from_str(text).ok()?;
    if let serde_yaml::Value::Mapping(top) = &mut yaml {
        for key in canon_store::storage::OLD_KEYS
            .into_iter()
            .chain(REMOVED_TOP_LEVEL_KEYS)
        {
            top.remove(key);
        }
    }
    let violations = file_schema::yaml_value_violations(File::CanonYaml, yaml.clone());
    if let Some(first) = violations.first() {
        let reason = match first.top_key() {
            _ if first.is_unknown_top_level_key() => "CANON_YAML",
            Some("specs") => "SPECS",
            Some("storage" | "remote") => "STORAGE",
            Some("skills") => "SKILLS",
            Some("briefs") => "BRIEFS",
            Some("plans") => "PLANS",
            Some("artifacts") => "ARTIFACTS",
            _ => "CANON_YAML",
        };
        let mut message = format!(
            "canon.yaml breaks {}: {}",
            File::CanonYaml.schema(),
            file_schema::describe(&violations)
        );
        if violations
            .iter()
            .any(file_schema::Violation::is_unknown_top_level_key)
        {
            message.push_str(&format!(
                " (the keys of canon.yaml are {})",
                file_schema::top_level_keys(File::CanonYaml).join(", ")
            ));
        }
        return Some((reason, message));
    }
    if let Some(workflows) = yaml.get("workflows").filter(|v| !v.is_null())
        && let Ok(section) = serde_yaml::from_value::<
            canon_model::files::canon_yaml::WorkflowsSection,
        >(workflows.clone())
    {
        if let Err((pointer, msg)) = crate::workflow::define::validate_triggers(&section.triggers) {
            return Some(("CANON_YAML", format!("canon.yaml `{pointer}`: {msg}")));
        }
        if let Err((pointer, msg)) =
            crate::workflow::define::validate_min_versions(&section.min_versions)
        {
            return Some(("CANON_YAML", format!("canon.yaml `{pointer}`: {msg}")));
        }
    }
    None
}

/// The entry gate's check of a found `canon.yaml` (0.57): a removed `artifacts:` key keeps its own refusal,
/// then the whole file is validated against `canon-yaml.schema.json` and a violation is refused (`CONFIG_INVALID`, with
/// the reason of its section). An unreadable or unparseable file passes here: the readers refuse it as they always
/// have, and so do the removed top-level keys ([`REMOVED_TOP_LEVEL_KEYS`]).
pub fn validate_config(root: &Path) -> Result<(), CliError> {
    let path = root.join("canon.yaml");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    if let Some(key) = crate::artifact_ingest::removed_artifact_key(&text) {
        let error = crate::artifact_ingest::ArtifactIngestError::RemovedKey(key);
        return Err(
            crate::cli_error::refused("CONFIG_INVALID", error.to_string())
                .reason("ARTIFACTS")
                .hint(atip::Hint::text(format!(
                    "remove the key from the `artifacts:` section{}; nothing replaces it",
                    crate::served::within("canon.yaml")
                ))),
        );
    }
    if let Some(message) = crate::migrate_storage::handoff_templates_in(&text) {
        return Err(crate::cli_error::refused("CONFIG_INVALID", message)
            .reason("CANON_YAML")
            .hint(atip::Hint::text(if crate::served::served() {
                format!(
                    "whoever runs the server runs `canon-server migrate --repository <owner/name>`; or take the key out of {}",
                    crate::served::place("canon.yaml", "canon.yaml")
                )
            } else {
                "run `canon migrate` to preview the rewrite, then `canon migrate --commit --plan-digest <digest>`".to_string()
            })));
    }
    match canon_yaml_problems(&text) {
        Some((reason, message)) => Err(crate::cli_error::refused("CONFIG_INVALID", format!("`{}`: {message}", path.display()))
            .reason(reason)
            .hint(atip::Hint::text(format!("fix {} where the message points{}, then run the command again", crate::served::place("canon.yaml", "canon.yaml"), crate::served::or(" (`canon init-check` lists every problem; the schema is crates/canon-model/schemas/canon-yaml.schema.json)", ""))))),
        None => Ok(()),
    }
}

/// A served run's refusal, `CONFIG_INVALID`, of a setting that names a place outside the repository's folder or in git's own,
/// whatever the command: no reader or writer of a setting has to ask again. Nothing in local mode.
pub(crate) fn validate_places(root: &Path) -> Result<(), CliError> {
    if !crate::served::served() {
        return Ok(());
    }
    let Ok(text) = std::fs::read_to_string(root.join("canon.yaml")) else {
        return Ok(());
    };
    match crate::served::settings_leading_out(root, &text)
        .into_iter()
        .next()
    {
        Some(message) => Err(crate::cli_error::refused("CONFIG_INVALID", message)
            .reason("CANON_YAML")
            .hint(atip::Hint::text(format!(
                "fix the setting in {}, then run the command again",
                crate::served::place("canon.yaml", "canon.yaml")
            )))),
        None => Ok(()),
    }
}

/// The `canon.yaml` of `repo`, resolved through [`resolve_repo_root`].
pub fn resolve_canon_yaml(repo: &Path) -> PathBuf {
    resolve_repo_root(repo).join("canon.yaml")
}
