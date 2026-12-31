//! Why `canon runs` refuses, and the CLI error each refusal answers.

use crate::cli_error::CliError;
use crate::context_pack::ContextPackError;

#[derive(Debug, thiserror::Error)]
pub enum DispatchError {
    /// `--role` disagrees with `--regime`'s own leading segment — the
    /// same caller-contract check `canon retrieve` makes (design
    /// decision 1: regime_key already embeds role as its first segment).
    #[error(
        "--role `{role}` does not match --regime `{regime_key}`'s own leading role segment `{regime_role}` — pass the SAME role to both"
    )]
    RoleRegimeMismatch {
        role: String,
        regime_key: String,
        regime_role: String,
    },

    /// A digest without a declared skill cannot identify an input.
    #[error("--skill-digest requires --skill — declare the skill id, or omit the digest")]
    SkillDigestWithoutId,

    /// A directory the run is written into cannot be written, known before
    /// anything was changed (`WRITE_DENIED` or `WRITE_INVALID`).
    #[error("{}", .0.message())]
    Unavailable(CliError),

    /// The dispatch record could not be written to the side-channel.
    #[error(transparent)]
    Io(#[from] std::io::Error),

    /// The `Run` manifest could not be serialized (should never happen —
    /// `Run` is always `Serialize`).
    #[error("serializing the dispatch Run manifest: {0}")]
    Serialize(String),

    /// The reproducible context snapshot could not be created. This is
    /// surfaced before the run id, manifest, or tier record is written.
    #[error(transparent)]
    ContextPack(#[from] ContextPackError),

    /// `--task <id>` (s40 task 1.2) names a task no configured plan
    /// source carries. Raised BEFORE the mint and the write:
    /// persisting a dangling `Run.task_id` would assert exactly the
    /// relationship s40 exists to stop asserting without data.
    #[error(
        "--task `{task_id}` names no task in this repo's plan corpus (consulted: {consulted}) — fix the id, or dispatch without --task rather than record a dangling binding"
    )]
    TaskNotFound { task_id: String, consulted: String },

    /// `--task` was given by a repo that configures no plan corpus at
    /// all. DISTINCT from [`DispatchError::TaskNotFound`] on purpose:
    /// "your id is wrong" and "there is nowhere for any id to be right"
    /// are different operator problems with different fixes, and
    /// collapsing them would send the caller hunting for a typo in a
    /// repo that has no plan sources to typo against.
    #[error(
        "--task `{task_id}` cannot be resolved: this repo configures no plan sources (no `.canon/changes` and no `plans.sources` entries in canon.yaml), so no plan corpus exists for a task id to live in — write the change with `canon changes create`, list your external plans under `plans.sources`, or dispatch without --task"
    )]
    NoPlanSources { task_id: String },

    /// The plan corpus could not be CONSULTED at all — a malformed
    /// `canon.yaml` `plans:` section, which `crate::plans` already
    /// fails loud on. Never collapsed into "task not found": a
    /// configuration that cannot be read has not answered the question
    /// either way. An individual unreadable/broken document INSIDE a
    /// readable source is not this: the adapter names it in
    /// `PlanParseOutcome::malformed` and the scan continues
    /// ([`validate_task_binding`](super::begin::validate_task_binding)).
    #[error("resolving --task `{task_id}` against the plan corpus: {detail}")]
    PlanCorpus { task_id: String, detail: String },

    /// canon.yaml, where the plan corpus is configured, could not be read ([`crate::plans::PlansError::CanonYamlRead`]): the refusal is the
    /// plan corpus's own for every command that reads it (`PLAN_CORPUS_UNAVAILABLE`, `CONFIG_DENIED` or `CONFIG_INVALID` by the cause).
    #[error("resolving --task `{task_id}` against the plan corpus: {}", .error.message())]
    PlanConfig { task_id: String, error: CliError },

    /// `canon runs end <id>` found no manifest for `<id>`.
    /// Names the id AND the path consulted, so the usual cause — a run
    /// begun against a DIFFERENT repo root — is readable straight off
    /// the error.
    #[error(
        "run `{run_id}` has no dispatch manifest at {path} — only a run begun by `canon runs create` on this repo can be ended"
    )]
    NoSuchRun { run_id: String, path: String },

    /// `canon runs end` on a run that already carries `ended_at`.
    /// A LOUD failure, never a silent overwrite: `ended_at` and the
    /// terminal status are PROVENANCE — the observed close of a real
    /// run — so re-closing would rewrite that history in place, with a
    /// different status at a later instant, leaving no trace that the
    /// first close ever happened.
    #[error(
        "run `{run_id}` already ended at {ended_at} with status `{status}` — ended_at is provenance and re-closing would silently rewrite it; remove the manifest deliberately if the first close was wrong"
    )]
    AlreadyEnded {
        run_id: String,
        ended_at: String,
        status: &'static str,
    },

    /// `canon runs end` on a manifest that is not in the ONE
    /// closeable lifecycle state ([`end`](super::end::end)'s transition predicate:
    /// `Running` with no `ended_at`). Distinct from
    /// [`DispatchError::AlreadyEnded`], which reports a close that
    /// genuinely happened and is dated: this reports a manifest whose
    /// recorded state cannot be the origin of the requested
    /// transition at all — a `pending` run that was never dispatched
    /// live, or a hand-edited manifest carrying a TERMINAL status with
    /// no `ended_at` to prove when it closed. Collapsing the two would
    /// let an internally inconsistent manifest be silently stamped
    /// with a fresh timestamp and a possibly different status, which
    /// is precisely the provenance rewrite `AlreadyEnded` exists to
    /// refuse.
    #[error(
        "run `{run_id}` records status `{status}`, which is not a run this command can close — `runs end` performs exactly one transition, `running` (with no ended_at) -> a terminal status; repair or remove the manifest deliberately"
    )]
    NotRunning {
        run_id: String,
        status: &'static str,
    },

    /// The manifest at `<run_id>.json` names a DIFFERENT `run_id`
    /// inside. The filename is the side-channel's only index, so a
    /// disagreement means the close would stamp a terminal status onto
    /// a run the operator did not name — a copied or hand-renamed
    /// manifest, never something to guess through.
    #[error(
        "the dispatch manifest at {path} records run_id `{found}` but is filed under `{expected}` — the filename is this side-channel's only index, so closing it would stamp a terminal status onto a run you did not name"
    )]
    RunIdMismatch {
        path: String,
        expected: String,
        found: String,
    },

    /// Another `canon runs end` holds this run's close lock. NOT a
    /// usage error (exit `1`): the invocation is perfectly well-formed and
    /// the correct response is to retry once the other close finishes. The
    /// lock is the OS's ([`EndLock`](super::end::EndLock)), so a holder that died has already
    /// let go of it and never produces this.
    #[error("run `{run_id}` is being closed by another process — retry once it finishes")]
    EndInProgress { run_id: String },

    /// The manifest exists but does not deserialize as a `Run`: state canon wrote that is broken (`DISPATCH_MANIFEST_CORRUPT`).
    #[error("the dispatch manifest at {path} is not a readable Run record: {detail}")]
    Unreadable { path: String, detail: String },

    /// The manifest exists but the system refuses this user the read (`DISPATCH_MANIFEST_DENIED`).
    #[error("the dispatch manifest at {path} cannot be read: {detail}")]
    Denied { path: String, detail: String },

    /// The manifest exists but the system failed the read in a way a repeat can pass (`EIO`; `DISPATCH_MANIFEST_UNAVAILABLE`).
    #[error("the dispatch manifest at {path} cannot be read right now: {detail}")]
    ManifestUnavailable { path: String, detail: String },

    /// `canon.yaml`'s `storage:` setting cannot be used, or it still holds a removed placement key; nothing was written.
    #[error("{0}")]
    Open(crate::stores::StoreCliError),

    /// The run record could not be written to `.canon/progress.db`; the manifest written before it stays.
    #[error("the run record could not be written: {0}")]
    Store(canon_store::tier::StoreError),
}

impl DispatchError {
    /// Which exit class this error is: `2` when the INVOCATION is
    /// fixable (bad flags, a bad id, a corpus that cannot answer), `1`
    /// when the invocation was fine and the machine failed under it.
    /// The split the rest of canon-cli uses, kept in ONE exhaustive
    /// match so a variant added later has to declare its class here
    /// rather than silently inherit `1` from a catch-all arm in a
    /// wrapper.
    /// `pub(crate)` since s42 (`close-the-open-loops`): `canon evidence
    /// add` admits its `--task` through this module's own
    /// `validate_task_binding`, so it surfaces `DispatchError` and must
    /// classify it by the SAME exhaustive match rather than restating
    /// the split in a second wrapper that a later variant could drift
    /// from.
    pub(crate) fn is_usage(&self) -> bool {
        match self {
            Self::RoleRegimeMismatch { .. }
            | Self::SkillDigestWithoutId
            | Self::Unavailable(_)
            | Self::TaskNotFound { .. }
            | Self::NoPlanSources { .. }
            | Self::PlanCorpus { .. }
            | Self::PlanConfig { .. }
            | Self::NoSuchRun { .. }
            | Self::AlreadyEnded { .. }
            | Self::NotRunning { .. }
            | Self::RunIdMismatch { .. }
            | Self::Unreadable { .. }
            | Self::Denied { .. }
            | Self::ManifestUnavailable { .. }
            | Self::Open(_)
            | Self::ContextPack(
                ContextPackError::UnsafePath(_)
                | ContextPackError::MissingInput(_)
                | ContextPackError::SecretDetected { .. }
                | ContextPackError::PromptBundle { .. },
            ) => true,
            Self::ContextPack(_) => false,
            // A concurrent close and a filesystem failure are both
            // "the invocation was fine, the machine was busy or
            // broken" — exit `1`, retryable, never a flag to fix.
            Self::EndInProgress { .. } | Self::Io(_) | Self::Serialize(_) | Self::Store(_) => false,
        }
    }

    /// The shared error contract for this failure (0.20 D3): a stable code
    /// per variant, exit `2` for a usage error and `1` for an operational
    /// one, and `retryable` where another process holds the close.
    pub(crate) fn to_cli_error(&self) -> CliError {
        if let Self::Open(error) = self {
            return crate::read_cause::store_cli_error(error);
        }
        let code = match self {
            Self::Open(_) => unreachable!("answered above"),
            Self::Store(_) => "WRITE_FAILED",
            Self::RoleRegimeMismatch { .. } => "DISPATCH_ROLE_CONFLICT",
            Self::SkillDigestWithoutId => "DISPATCH_ARGUMENT_INVALID",
            Self::Io(_) => "WRITE_FAILED",
            Self::Serialize(_) => "SERIALIZE_FAILED",
            Self::Unavailable(inner) => inner.code(),
            Self::ContextPack(inner) => inner.to_cli_error().code(),
            Self::TaskNotFound { .. } => "TASK_NOT_FOUND",
            Self::NoPlanSources { .. } => "PLAN_SOURCES_REQUIRED",
            Self::PlanCorpus { detail, .. } => crate::read_cause::plan_corpus_code_of_text(detail),
            Self::PlanConfig { error, .. } => error.code(),
            Self::NoSuchRun { .. } => "DISPATCH_RUN_NOT_FOUND",
            Self::AlreadyEnded { .. } | Self::NotRunning { .. } => "DISPATCH_CONFLICT",
            Self::RunIdMismatch { .. } => "DISPATCH_MANIFEST_CORRUPT",
            Self::EndInProgress { .. } => "DISPATCH_RUN_UNAVAILABLE",
            Self::Unreadable { .. } => "DISPATCH_MANIFEST_CORRUPT",
            Self::Denied { .. } => "DISPATCH_MANIFEST_DENIED",
            Self::ManifestUnavailable { .. } => "DISPATCH_MANIFEST_UNAVAILABLE",
        };
        let hint = match self {
            Self::RoleRegimeMismatch { .. } => "pass --role equal to the leading segment of --regime (`canon regime-show` prints a regime key)".to_string(),
            Self::SkillDigestWithoutId => "pass --skill <id> with --skill-digest, or drop the digest".to_string(),
            Self::Io(_) => "check that the repository's .canon directory is writable, then run the command again".to_string(),
            Self::Serialize(_) => "this is a canon bug: report it together with the command line that produced it".to_string(),
            Self::Unavailable(error) => crate::cli_error::hint_text(error).unwrap_or_default().to_string(),
            Self::ContextPack(inner) => crate::cli_error::hint_text(&inner.to_cli_error()).unwrap_or_default().to_string(),
            Self::TaskNotFound { .. } => "task ids look like <change_id>#<n>; open the change's plan document to find the right number".to_string(),
            Self::NoPlanSources { .. } => "write the change's plan document, then run `canon ingest-plans` so --task can resolve against it".to_string(),
            Self::PlanCorpus { detail, .. } if crate::read_cause::of_text(detail) == crate::read_cause::Cause::Unavailable => "the system failed the read of the plan document in a way a repeat can pass: wait a moment, then run the command again".to_string(),
            Self::PlanCorpus { .. } => "fix the plan document the message names, then run the command again".to_string(),
            Self::PlanConfig { error, .. } => crate::cli_error::hint_text(error).unwrap_or_default().to_string(),
            Self::NoSuchRun { .. } => "pass the run id `canon runs create` printed for this repository".to_string(),
            Self::AlreadyEnded { .. } => "the run is closed; start a new one with `canon runs create`".to_string(),
            Self::NotRunning { .. } => "only a run in the running state can be ended; start a new one with `canon runs create`".to_string(),
            Self::RunIdMismatch { .. } => "the manifest under .canon was edited or misplaced: restore it from version control, or start a new run with `canon runs create`".to_string(),
            Self::EndInProgress { .. } => "another process is closing this run; wait a moment, then run `canon runs end` again".to_string(),
            Self::Unreadable { .. } => "restore the manifest from version control, or start a new run with `canon runs create`".to_string(),
            Self::Denied { .. } => "make the manifest readable by this user, then run the command again".to_string(),
            Self::ManifestUnavailable { .. } => "the system failed the read in a way a repeat can pass: wait a moment, then run the command again".to_string(),
            Self::Open(_) => String::new(),
            Self::Store(_) => "check that `.canon/progress.db` can be opened and written, then run the command again".to_string(),
        };
        let mut error = if self.is_usage() {
            crate::cli_error::refused(code, self.to_string()).hint(atip::Hint::text(hint))
        } else {
            crate::cli_error::failed(code, self.to_string()).hint(atip::Hint::text(hint))
        };
        if let Self::RoleRegimeMismatch { regime_role, .. } = self {
            error = error.field("/role").expected([regime_role.clone()]);
        }
        // The refusal of the plan sources the command read keeps what it expected (the plan dialects that remain).
        if let Self::PlanConfig { error: inner, .. } = self {
            error = error.expected(inner.expected_values().iter().cloned());
        }
        if matches!(self, Self::SkillDigestWithoutId) {
            error = error.field("/skill");
        }
        match self {
            Self::AlreadyEnded { .. } => error = error.reason("ALREADY_ENDED"),
            Self::NotRunning { .. } => error = error.reason("NOT_RUNNING"),
            Self::PlanConfig { error: inner, .. } => {
                if let Some(reason) = inner.reason_name() {
                    error = error.reason(reason);
                }
            }
            _ => {}
        }
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_error::CliErrorExt as _;

    /// atip.codestored.11: a manifest or plan document the system fails to read in a way a repeat can pass is `*_UNAVAILABLE`, exit 2 and
    /// retryable; a refused read keeps its `*_DENIED`.
    #[test]
    fn atip_codestored_11_a_manifest_or_plan_document_the_system_fails_to_read_is_unavailable() {
        let eio = std::io::Error::from_raw_os_error(5);
        let path = "run.json".to_string();
        let unavailable = DispatchError::ManifestUnavailable {
            path: path.clone(),
            detail: eio.to_string(),
        }
        .to_cli_error();
        assert_eq!(
            (
                unavailable.code(),
                unavailable.exit(),
                unavailable.retryable()
            ),
            ("DISPATCH_MANIFEST_UNAVAILABLE", 2, true)
        );
        let denied = DispatchError::Denied {
            path,
            detail: std::io::Error::from_raw_os_error(13).to_string(),
        }
        .to_cli_error();
        assert_eq!(
            (denied.code(), denied.exit(), denied.retryable()),
            ("DISPATCH_MANIFEST_DENIED", 2, false)
        );
        for (detail, code, retryable) in [
            (eio.to_string(), "PLAN_CORPUS_UNAVAILABLE", true),
            (
                std::io::Error::from_raw_os_error(13).to_string(),
                "PLAN_CORPUS_DENIED",
                false,
            ),
            (
                "the plan has no table".to_string(),
                "PLAN_CORPUS_INVALID",
                false,
            ),
        ] {
            let error = DispatchError::PlanCorpus {
                task_id: "c1#1".to_string(),
                detail,
            }
            .to_cli_error();
            assert_eq!(
                (error.code(), error.exit(), error.retryable()),
                (code, 2, retryable)
            );
        }
    }
}
