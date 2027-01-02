//! `canon gate` (S5 wave-2-part2): the trust-spine gate's CLI surface over
//! `canon-gate`'s library — `check` (the DISPATCHER, task 1.9, assembling
//! `canon_gate::check_set` over a repo's `GateContext`), `run_task`
//! (the evidence-gated checkbox flip behind `canon tasks done`),
//! `promote` (O13 staging→committed, task 2.2's `promote` wiring),
//! `install-hooks` (task 4.1's CLI wiring over `install_hooks` +
//! `PRE_COMMIT_SCRIPT`). Every subcommand that takes `--repo`
//! resolves it through [`crate::context::resolve_repo_root`] — the SAME
//! nearest-ancestor `canon.yaml` walk `canon context`/`canon format` use
//! (design D7) — so a gate subcommand run from a subdirectory reads the
//! repo ROOT's `<repo>/canon.yaml`/`<repo>/.canon/policy.yaml`, never a
//! subdirectory's absence of one; `canon_gate::GateCtx::from_repo`'s own
//! doc is explicit that it takes `repo` AS GIVEN, no walk — the walk
//! lives here, exactly once, mirroring `run_context`'s identical split.
//!
//! # `canon tasks done` is dialect-agnostic (s35 `gate-plan-dialect-seam`)
//! [`run_task`] no longer hardcodes one plan dialect's directory layout.
//! It resolves the task's plan document from canon's own `.canon/changes/`
//! and `canon.yaml`'s `plans.sources`
//! ([`crate::plans::load_plan_sources_from_config`]; an absent `plans:`
//! key names no external plan, as for every other command, #178). Each
//! source's dialect is looked up in
//! `canon_ingest::plan_registry`; the FIRST source whose
//! `PlanWriteBack::locate_task` finds the task's document wins, and the
//! flip (and the typed-atoms-file resolution) is delegated to THAT
//! dialect. No source locating it at all is a loud usage failure naming
//! the sources consulted. The pure evidence DECISION
//! (`canon_gate::gate_task`) and the document MUTATION
//! (`PlanWriteBack::flip_task`) are cleanly split: canon-gate never
//! reads/writes a plan document, and this module never encodes a
//! dialect's on-disk shape.
//!
//! # `canon tasks done`'s typed-evidence path (S10 part2, design.md D4)
//! [`run_task`] additionally consults the winning dialect's typed-atoms
//! file (`PlanWriteBack::typed_atoms_path`, e.g. canon's own
//! `.canon/changes/<change_id>/tasks.vocab.yaml`) — carrying
//! `{id, tag: "task", attrs}` typed atoms (`canon_vocab::atom::
//! AtomRecord`, S10 design.md D2) for whichever task_ids the change has
//! opted into the typed vocabulary. When `task_id` names such an atom,
//! the gate compiles it against a FRESH `canon_vocab::resolve_snapshot`
//! (never the authoring-time snapshot — design.md Risks: "policy is the
//! live source of truth ... at gate time, not authoring time"), reads
//! its validated `evidence: {kind, ref}`, and narrows the evidence slice
//! `canon_gate::gate_task` is handed to exactly the ledger records
//! carrying a matching `evidence: {kind, ref}` companion (this module's
//! own convention, mirroring `canon_gate::markers::evidence_note_of`/
//! `trust_ladder`/`evidence_sha`'s established "re-read the raw ledger
//! JSON for a companion key `EvidenceRecord`'s own strict `Deserialize`
//! silently drops" pattern) — and its `EvidenceNote` companions are
//! narrowed to that SAME matched set too ([`typed_path_evidence`]/
//! [`notes_of`], S10 part2 fix: a stale/wrong-kind record sharing
//! `task_id` can supply neither evidence nor a note to the typed flip).
//! No matching atom (the dialect has no typed-atoms convention, no such
//! file, or `task_id` absent from it) falls straight through to the
//! untyped free path — every non-`Divergent` `EvidenceRecord` for
//! `task_id`, kind-agnostic — additive, never a migration.
//!
//! # Exit-code contract (design decision 9's own two-way half + usage)
//! `0` clean, `1` gate-red (any violation/refusal/mismatch found), `2`
//! usage-or-infra failure (bad `--repo`, unreadable `tasks.md`, a
//! `canon-store`/`canon-gate` load error) — the third state
//! `crate::fmt`/`report.rs`'s own module docs name but never themselves
//! need to return, since a CLI subcommand is the first layer that can
//! actually distinguish "the gate ran and found problems" from "the gate
//! could not run at all". A typed atom that fails vocabulary validation,
//! or resolves evidence outside the policy-derived kind domain, is a
//! gate-red `1` (the same class of "the gate ran and found the task
//! isn't ready" outcome the free path's `unevidenced-flip` already is) —
//! never a usage failure, since the repo/CLI invocation itself is fine.
//!
//! # s42 (`close-the-open-loops`): the authoring half exists now
//! Until s42 the ONLY production writer of an `EvidenceRecord` was
//! `crate::demo`, so [`run_task`]'s `unevidenced-flip` refusal was
//! unsatisfiable outside the demo: this repo's plan corpus carried
//! hundreds of checked task boxes against exactly ONE committed
//! `EvidenceRecord`. [`crate::evidence`] is the
//! missing seam — it stages a record into [`evidence_staging_dir`],
//! [`run_promote`] commits it, and [`run_task`] then flips on it with
//! no `--force` anywhere in the path. Three pieces of THIS module are
//! shared with it rather than copied, so the author and the gate cannot
//! drift: [`evidence_staging_dir`] (one path literal), [`locate_task`]
//! (one plan-source resolution), and
//! [`typed_evidence_contract_for_task`] (one reading of a task's typed
//! `{kind, ref}` contract). The authoring command grades a refusal with
//! the SAME exit code this module's contract above assigns the same
//! condition — see [`TypedContractError`].
//!
//! [`locate_task`]: task::locate_task
//! [`typed_path_evidence`]: task::typed_path_evidence
//! [`notes_of`]: task::notes_of
//! [`TypedContractError`]: task::TypedContractError

use std::path::Path;

use canon_gate::GateCtx;

use crate::cli_error::CliError;

mod check;
mod collect;
mod hooks;
mod promote;
mod report;
mod stubs;
mod task;
mod text;

pub use check::{Answer, CheckAsked, Reads, check, parse_commit, run_check};
pub(crate) use collect::{Asked, collect_violations};
pub use hooks::{GateInstallHooksReport, run_install_hooks};
pub use promote::{GatePromoteReport, PromotedEntry, RefusedEntry, run_promote};
pub(crate) use promote::{
    StagedOutcome, evidence_staging_dir, promote_after_stage, promote_after_stage_into,
    try_promote, try_promote_into,
};
pub use report::{
    GateAddedAssumption, GateAdvisory, GateAdvisoryMode, GateAlcoaComplete, GateAlcoaOriginal,
    GateAlcoaSummary, GateAsked, GateCheckReport, GateLowered, GatePassedOver, GatePullRequest,
    GateRemovedProperty, GateTriggerClaim, GateViolation, GateWaivedRequirement,
};
pub(crate) use stubs::held_stubs;
pub(crate) use task::typed_evidence_contract_for_task;
pub use task::{TaskDoneReport, parse_task_number, run_task};

/// The gate context of the repo at `repo`, after `canon.yaml`'s `storage:` setting has been checked: a removed placement key or an
/// unusable setting refuses the command (`CONFIG_INVALID`/`STORAGE`) before it reads anything. A repo with no `canon.yaml` is the default.
pub(crate) fn checked_ctx(repo: &Path) -> Result<GateCtx, CliError> {
    let canon_yaml = repo.join("canon.yaml");
    if canon_yaml.exists() {
        crate::stores::read_storage(&canon_yaml)
            .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    }
    Ok(GateCtx::from_repo(repo))
}
