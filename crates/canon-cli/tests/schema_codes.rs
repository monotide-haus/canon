//! Audit Canon's error sites against the errors declared or implied by each operation.
//!
//! - every registered code literal in a source file is attributed to the
//!   command named by the `emit("canon <command>", …)` call that follows it
//!   (within [`EMIT_WINDOW`] logical lines: a statement or item, however rustfmt wrapped it);
//! - a code with no such call (a helper that builds the error for its caller)
//!   goes to the commands in [`FILE_DEFAULTS`] for its file;
//! - transport codes shared by operations are checked through the ATIP catalog's implied codes.
//!
//! Every error site the scan identifies must be visible to consumers. A helper
//! can be reached by a caller outside the scanner's view; the scan never prunes the declared codes.
//!
//! The scan runs once per process (the four tests share it) and reads the command documents in this process: `canon schema <command>` is not
//! started (0.42 `canon-0-42-test-cost`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use canon_cli::cli_error::all_codes;
use canon_cli::schema::META;

/// How many logical lines after a code literal's own its `emit("canon …")` may sit (see [`logical_lines`]).
const EMIT_WINDOW: usize = 6;

/// Files that are not error sites: the registry and the generated table, and
/// `context/config.rs`, whose one code (`CONFIG_REQUIRED`, built by `require_config`)
/// is emitted by `run::entry` for every command that needs canon state (see
/// [`needs_config_leaves`]); `input.rs`, whose INPUT_* codes `derive` attributes to every
/// leaf that takes `--input`.
const IGNORED: &[&str] = &[
    "cli_error/mod.rs",
    "cli_error/codes.rs",
    "cli_error/reasons.rs",
    "schema_codes.rs",
    "context/config.rs",
    "input.rs",
    "old_layout.rs",
    "read_cause.rs",
];

/// The helpers that choose a code by the cause of a failure (`read_cause.rs`, `artifacts::store_code`): a call of one is a site of every code
/// the helper can answer, attributed to the command whose `emit("canon …")` follows it like a literal code is. `read_cause.rs` itself builds
/// the codes and is not an error site.
const HELPER_SITES: &[(&str, &[&str])] = &[
    (
        "read_cause::config_error(",
        &["CONFIG_DENIED", "CONFIG_INVALID", "CONFIG_UNAVAILABLE"],
    ),
    (
        "read_cause::repo_error(",
        &["REPO_DENIED", "REPO_INVALID", "REPO_UNAVAILABLE"],
    ),
    (
        "read_cause::store_cli_error(",
        &[
            "CONFIG_DENIED",
            "CONFIG_INVALID",
            "CONFIG_UNAVAILABLE",
            "REPO_DENIED",
            "REPO_INVALID",
            "REPO_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::storage_error(",
        &["CONFIG_DENIED", "CONFIG_INVALID", "CONFIG_UNAVAILABLE"],
    ),
    (
        "read_cause::repo_io_error(",
        &["REPO_DENIED", "REPO_INVALID", "REPO_UNAVAILABLE"],
    ),
    (
        "read_cause::brief_code(",
        &[
            "BRIEF_DENIED",
            "BRIEF_INVALID",
            "BRIEF_NOT_FOUND",
            "BRIEF_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::brief_read_error(",
        &[
            "BRIEF_DENIED",
            "BRIEF_INVALID",
            "BRIEF_NOT_FOUND",
            "BRIEF_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::spec_root_dir_code(",
        &[
            "SPEC_ROOT_DENIED",
            "SPEC_ROOT_INVALID",
            "SPEC_ROOT_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::write_code_of_text(",
        &["WRITE_DENIED", "WRITE_INVALID"],
    ),
    (
        "read_cause::signature_code(",
        &[
            "STRATEGY_SIGNATURE_DENIED",
            "STRATEGY_SIGNATURE_INVALID",
            "STRATEGY_SIGNATURE_NOT_FOUND",
            "STRATEGY_SIGNATURE_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::plan_corpus_code(",
        &[
            "PLAN_CORPUS_DENIED",
            "PLAN_CORPUS_INVALID",
            "PLAN_CORPUS_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::plan_corpus_code_of_text(",
        &[
            "PLAN_CORPUS_DENIED",
            "PLAN_CORPUS_INVALID",
            "PLAN_CORPUS_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::hooks_file_code(",
        &[
            "HOOKS_FILE_CONFLICT",
            "HOOKS_FILE_DENIED",
            "HOOKS_FILE_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::policy_code(",
        &["POLICY_DENIED", "POLICY_INVALID", "POLICY_UNAVAILABLE"],
    ),
    (
        "read_cause::policy_approval_code_of_text(",
        &[
            "POLICY_APPROVAL_CORRUPT",
            "POLICY_APPROVAL_DENIED",
            "POLICY_APPROVAL_UNAVAILABLE",
        ],
    ),
    (
        "read_cause::migration_code_of_text(",
        &[
            "MIGRATION_DENIED",
            "MIGRATION_INVALID",
            "MIGRATION_UNAVAILABLE",
        ],
    ),
    ("artifacts::store_refusal(", ARTIFACT_STORE_CODES),
    ("artifacts::store_error(", ARTIFACT_STORE_CODES),
    ("artifacts::evidence_store_code(", ARTIFACT_STORE_CODES),
];

/// What `artifacts::store_code` answers for a store that cannot be used before anything is written.
const ARTIFACT_STORE_CODES: &[&str] = &[
    "ARTIFACTS_DIGEST_INVALID",
    "ARTIFACTS_STORE_DENIED",
    "ARTIFACTS_STORE_INVALID",
    "ARTIFACTS_STORE_REQUIRED",
    "ARTIFACTS_STORE_UNAVAILABLE",
    "CONFIG_DENIED",
    "CONFIG_INVALID",
    "CONFIG_UNAVAILABLE",
];

/// The functions whose caller emits the codes they answer, though no `emit("canon …")` sits beside the call (`error.to_cli_error()` is a call
/// the scan cannot follow): the marker of the call, the codes it can answer, and the commands that make it. A code a command can emit is
/// listed by `canon schema <command>` whether the scan reads it as a literal or through one of these.
const CALL_SITES: &[(&str, &[&str], &[&str])] = &[
    // `dispatch::validate_task_binding` admits a `--task` against the plan corpus; `DispatchError::to_cli_error` gives its codes.
    // `check_replacing`: the refusal of a replacement, which `changes link` alone records.
    (
        "refused(\"CHANGE_CONFLICT\", why)",
        &["CHANGE_CONFLICT"],
        &["changes link"],
    ),
    // `works/stops.rs`: `works block` and `works wait` check dependency cycles; `works ask` does not.
    (
        "refused(\"DEPENDENCY_CYCLE_CONFLICT\",",
        &["DEPENDENCY_CYCLE_CONFLICT"],
        &["works wait", "works block"],
    ),
    // `directives/list.rs`: single-id `directives get` refuses unregistered ids; batch `directives list` reports them in `notFound`.
    (
        "refused(\"DIRECTIVE_NOT_FOUND\",",
        &["DIRECTIVE_NOT_FOUND"],
        &["directives get"],
    ),
    (
        "dispatch::validate_task_binding(",
        &[
            "TASK_NOT_FOUND",
            "PLAN_SOURCES_REQUIRED",
            "PLAN_CORPUS_DENIED",
            "PLAN_CORPUS_INVALID",
            "PLAN_CORPUS_UNAVAILABLE",
            "CONFIG_DENIED",
            "CONFIG_INVALID",
        ],
        &["evidence add", "evidence approval-payload"],
    ),
    // `PlansError::cli_error`: the refusal for a canon.yaml the plan corpus could not read, for the commands that read the corpus and do not go
    // through `validate_task_binding`.
    (
        "Self::PlanConfig { error, .. } => error.code",
        &["PLAN_CORPUS_UNAVAILABLE", "CONFIG_DENIED", "CONFIG_INVALID"],
        &["runs create"],
    ),
    (
        "|plans_err| match plans_err.cli_error()",
        &["PLAN_CORPUS_UNAVAILABLE", "CONFIG_DENIED", "CONFIG_INVALID"],
        &["tasks done"],
    ),
    (
        "err.cli_error().expect(",
        &["PLAN_CORPUS_UNAVAILABLE", "CONFIG_DENIED", "CONFIG_INVALID"],
        &["ingest-plans"],
    ),
    // `query_failure`: a read of the ledger the system failed, before the query had anything to leave half done.
    (
        "read_cause::unavailable_before_work(",
        &["REPO_UNAVAILABLE"],
        &["query"],
    ),
    // `query_failure`: a store that cannot be read is refused as the repository, the same way every read of the repository is.
    (
        "return crate::read_cause::repo_error(message);",
        &["REPO_DENIED", "REPO_INVALID", "REPO_UNAVAILABLE"],
        &["query"],
    ),
    // `query_error`: a directory of the store the system would not list is refused as the repository too.
    (
        "StoreError::Scan { .. }) => { crate::read_cause::repo_error(store.to_string())",
        &["REPO_DENIED", "REPO_INVALID", "REPO_UNAVAILABLE"],
        &["query"],
    ),
    // `query_error`: a query whose store could not be opened (a removed placement key, an unreadable canon.yaml) answers the store refusal.
    (
        "QueryError::Open(open) => crate::read_cause::store_cli_error(open)",
        &[
            "CONFIG_DENIED",
            "CONFIG_INVALID",
            "CONFIG_UNAVAILABLE",
            "REPO_DENIED",
            "REPO_INVALID",
            "REPO_UNAVAILABLE",
        ],
        &["query"],
    ),
    // `gate::checked_ctx`: every command that builds the gate context first checks canon.yaml's `storage:` setting.
    (
        "crate::stores::read_storage(&canon_yaml).map_err(|e| crate::read_cause::store_cli_error(&e))?",
        &[
            "CONFIG_DENIED",
            "CONFIG_INVALID",
            "CONFIG_UNAVAILABLE",
            "REPO_DENIED",
            "REPO_INVALID",
            "REPO_UNAVAILABLE",
        ],
        &[
            "gate check",
            "gate promote",
            "tasks done",
            "divergences",
            "findings",
            "ledger compact",
        ],
    ),
    (
        "scenario_state::closed_refusal(",
        &["SCENARIO_CONFLICT"],
        &["scenarios create", "evidence add"],
    ),
    // `change_state::closed_refusal`: a deferred or dropped change takes no approval and no new flow-tagged scenario (`CHANGE_CONFLICT`, reason `CLOSED`).
    (
        "change_state::closed_refusal(",
        &["CHANGE_CONFLICT"],
        &["briefs approve", "scenarios create", "dashboard"],
    ),
];

/// Whether the logical line `line` calls a helper that can answer `code`.
fn helper_answers(line: &str, code: &str) -> bool {
    HELPERS
        .iter()
        .any(|(marker, codes)| line.contains(marker.as_str()) && codes.contains(&code))
        || CALLS
            .iter()
            .any(|(marker, codes, _)| line.contains(marker.as_str()) && codes.contains(&code))
}

/// Codes registered ahead of the commands that emit them.
const AWAITING_WIRING: &[&str] = &[];

/// For each source file, the command prefixes that get a code the file builds
/// without an `emit("canon …")` next to it: helpers, `to_cli_error`
/// conversions and constants emitted by the caller. A prefix names a command
/// or a group (`brief` is `brief approve` and `brief check`).
const FILE_DEFAULTS: &[(&str, &[&str])] = &[
    ("remote/away.rs", &["works save"]),
    // `levels`: the refusal of a policy in which the level of a lint rule cannot be told, made through `Tolerance::judge`.
    (
        "advisory.rs",
        &[
            "briefs approve",
            "briefs check",
            "briefs get",
            "evidence add",
            "evidence add-all",
            "evidence audit",
            "findings close",
            "findings create",
            "reviews brief",
            "reviews change",
            "reviews scenario",
            "reviews surface",
            "scenarios retire",
            "scenarios supersede",
            "scenarios amend",
            "subjects move",
            "tasks done",
            "workflows done",
            "workflows skip",
            "workflows verify",
        ],
    ),
    // `store_error`: the refusal of a store that cannot be opened or attached, emitted by both commands.
    ("artifacts.rs", &["artifacts verify"]),
    // `emit(CMD, …)` takes the command from a constant the scan cannot read: every code of the file is the command's.
    ("artifacts_prune.rs", &["artifacts prune"]),
    // `check_arguments` is both commands' refusal, and `run_attribute` emits under `command`, a local the scan cannot read.
    ("authors.rs", &["briefs attribute", "changes create"]),
    // `CHANGED_CODE`, picked by `evidence add`'s brief refusal.
    ("brief/mod.rs", &["evidence add", "evidence audit"]),
    ("brief_approve/mod.rs", &["briefs approve"]),
    ("brief_approve/approve.rs", &["briefs approve"]),
    ("brief_approve/check.rs", &["briefs approve"]),
    ("brief_approve/command.rs", &["briefs approve"]),
    ("brief_approve/write.rs", &["briefs approve"]),
    // the policy's `briefs` section, read by what says or judges a brief's asked lines
    (
        "brief_words.rs",
        &["briefs approve", "briefs check", "reviews brief"],
    ),
    // `write_failed` and `not_found`: the writers of a change's own files.
    (
        "change_read.rs",
        &["changes link", "changes unlink", "files put"],
    ),
    // `required_now`: the refusal of a `canon.yaml` that cannot be read or parsed, made through `bind` and `Judge::new`. A
    // caller that only words it (`status`, `migrate`, the gate) gives no code.
    (
        "brief_bind.rs",
        &[
            "briefs approve",
            "briefs attribute",
            "briefs check",
            "briefs get",
            "changes create",
            "dashboard",
            "reviews brief",
            "reviews change",
        ],
    ),
    // `check` is shared by `brief check` and `brief approve`.
    (
        "brief_check/load.rs",
        &["briefs check", "briefs approve", "briefs get"],
    ),
    (
        "brief_check/commands.rs",
        &["briefs check", "briefs approve", "briefs get"],
    ),
    // `RequireRefs::load`: the refusal of a `briefs.require_refs` that does not read, emitted by `check`'s callers.
    (
        "brief_refs/setting.rs",
        &["briefs check", "briefs approve", "briefs get"],
    ),
    ("change.rs", &["changes create"]),
    // The three decisions share one file: `CHANGE_CONFLICT`, `CHANGE_NOT_FOUND` and the refusals of a repo the file cannot read.
    (
        "change_state.rs",
        &["changes defer", "changes drop", "changes reopen"],
    ),
    (
        "scenario_state.rs",
        &["scenarios retire", "scenarios supersede", "scenarios amend"],
    ),
    // `missing`: `CI_ENV_REQUIRED`, built here and emitted by `evidence add-all --from-ci` and `ci-runs add --from-ci`.
    ("ci_env.rs", &["evidence add-all", "ci-runs add"]),
    ("ci_runs/mod.rs", &["ci-runs add"]),
    // `unverifiable_error`: the failure of a check that examined nothing, emitted by each check.
    ("coverage.rs", &["gate check", "format", "status"]),
    ("context_pack.rs", &["context-packs", "prompts"]),
    // The server's refusals (`to_cli_error`, the request guards) and the briefs page's.
    ("dashboard.rs", &["dashboard"]),
    ("dashboard_briefs.rs", &["dashboard"]),
    ("demo.rs", &["demo-init", "demo-review"]),
    // `Unmet::error`, emitted by `brief approve --delegated`.
    (
        "decision.rs",
        &["findings settle", "workflows retire", "workflows close"],
    ),
    (
        "delegation/check.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "delegation/evaluate.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "delegation/mod.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "delegation/scope.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "delegation/standing.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "delegation/steps.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "delegation/unmet.rs",
        &[
            "briefs approve",
            "findings settle",
            "workflows retire",
            "workflows close",
        ],
    ),
    (
        "directives/mod.rs",
        &[
            "directives register",
            "directives list",
            "directives get",
            "directives mark",
            "directives migrate-links",
            "works list",
            "works open",
            "works describe",
        ],
    ),
    ("directives/register.rs", &["directives register"]),
    ("directives/list.rs", &["directives list", "directives get"]),
    ("directives/mark.rs", &["directives mark"]),
    ("directives/migrate_links.rs", &["directives migrate-links"]),
    (
        "directives/note.rs",
        &[
            "directives list",
            "directives get",
            "directives mark",
            "directives migrate-links",
            "works-index",
        ],
    ),
    (
        "directives/read.rs",
        &[
            "directives list",
            "directives get",
            "directives mark",
            "directives migrate-links",
        ],
    ),
    ("dispatch/error.rs", &["runs create", "runs end"]),
    ("dispatch/sources.rs", &["runs create", "runs end"]),
    ("divergence.rs", &["divergences"]),
    ("evidence/mod.rs", &["evidence add", "evidence audit"]),
    ("evidence/add_all.rs", &["evidence add", "evidence audit"]),
    (
        "evidence/approval_payload.rs",
        &["evidence add", "evidence audit"],
    ),
    ("evidence/args.rs", &["evidence add", "evidence audit"]),
    (
        "evidence/argument_checks.rs",
        &["evidence add", "evidence audit"],
    ),
    ("evidence/briefs.rs", &["evidence add", "evidence audit"]),
    ("evidence/own_looks.rs", &["evidence add", "evidence audit"]),
    ("evidence/store.rs", &["evidence add", "evidence audit"]),
    ("finding/add.rs", &["findings create", "findings close"]),
    (
        "finding/citations.rs",
        &["findings create", "findings close"],
    ),
    ("finding/close.rs", &["findings create", "findings close"]),
    ("finding/list.rs", &["findings create", "findings close"]),
    ("files.rs", &["files put"]),
    ("finding_settle.rs", &["findings settle"]),
    // A record that does not read: the writers of links, and `changes list` through the pull request it asks about.
    ("links.rs", &["changes link", "changes unlink"]),
    // Records a server keeps that cannot be read: the list itself, and the gate, which then gives no verdict.
    ("missing.rs", &["records missing", "gate check"]),
    // `gate check --diff` and `items replace --moved` compare the items of a range.
    ("items/gone.rs", &["gate check", "items replace"]),
    (
        "items/lines.rs",
        &["items list", "items replace", "items defer", "items mark"],
    ),
    (
        "items/say.rs",
        &[
            "items replace",
            "items defer",
            "items mark",
            "directives mark",
            "directives migrate-links",
            "directives register",
        ],
    ),
    ("items/replace.rs", &["items replace"]),
    ("items/defer.rs", &["items defer"]),
    ("items/mark.rs", &["items mark"]),
    (
        "works/items/files.rs",
        &["items list", "items replace", "items defer", "items mark"],
    ),
    (
        "works/items/load.rs",
        &["items list", "items replace", "items defer", "items mark"],
    ),
    (
        "works/items/mod.rs",
        &["items list", "items replace", "items defer", "items mark"],
    ),
    (
        "works/items/scenarios.rs",
        &["items list", "items replace", "items defer", "items mark"],
    ),
    (
        "works/act.rs",
        &[
            "works take-over",
            "works hand",
            "works ask",
            "works wait",
            "works block",
            "works settle",
            "works settle-released",
            "works look",
            "works close",
            "works verify",
            "works withdraw",
            "works searched",
            "works align",
        ],
    ),
    (
        "works/arguments.rs",
        &[
            "works open",
            "works describe",
            "works searched",
            "works align",
        ],
    ),
    ("works/align.rs", &["works align"]),
    (
        "works/check_dispatch.rs",
        &["works check-dispatch", "works check-directive"],
    ),
    ("works/claim.rs", &["works claim"]),
    ("works/close.rs", &["works close"]),
    ("works/close_workflow.rs", &["works close"]),
    ("works/decision_verifier.rs", &["works close"]),
    ("works/closing_report.rs", &["works close", "works verify"]),
    ("works/closing_query.rs", &["works report"]),
    ("works/describe.rs", &["works describe"]),
    (
        "works/described.rs",
        &["works hand", "works close", "works searched"],
    ),
    (
        "works/directive_guard.rs",
        &[
            "works open",
            "works describe",
            "works check-dispatch",
            "works check-directive",
        ],
    ),
    ("works/hand.rs", &["works hand"]),
    ("works/look.rs", &["works look"]),
    ("works/search.rs", &["works search"]),
    ("works/searched.rs", &["works searched"]),
    ("works/settle.rs", &["works settle"]),
    ("works/settle_released.rs", &["works settle-released"]),
    ("works/stage_receipt.rs", &["works hand", "works close"]),
    (
        "works/stages.rs",
        &[
            "works open",
            "works describe",
            "works claim",
            "works hand",
            "works take-over",
            "works check-dispatch",
        ],
    ),
    (
        "works/stops.rs",
        &["works ask", "works wait", "works block"],
    ),
    ("works/take_over.rs", &["works take-over"]),
    ("works/verify.rs", &["works verify"]),
    ("works/withdraw.rs", &["works withdraw"]),
    (
        "works/found.rs",
        &[
            "items mark",
            "works describe",
            "works get",
            "works check-dispatch",
            "works claim",
            "works take-over",
            "works save",
            "works release",
            "works hand",
            "works ask",
            "works wait",
            "works block",
            "works settle",
            "works settle-released",
            "works look",
            "works close",
            "works verify",
            "works withdraw",
            "works searched",
            "works align",
        ],
    ),
    (
        "works/lines.rs",
        &[
            "works open",
            "works describe",
            "works save",
            "works hand",
            "works close",
        ],
    ),
    ("works/import.rs", &["works-import"]),
    ("works/target.rs", &["works open", "works describe"]),
    ("works/list.rs", &["works list"]),
    ("works/machine.rs", &["works-backup"]),
    ("works/directive_parts.rs", &["works open", "works close"]),
    (
        "works/directive_verifier.rs",
        &["works open", "works describe"],
    ),
    (
        "works/work_order.rs",
        &["works open", "works describe", "works hand"],
    ),
    ("works/open.rs", &["works open", "works describe"]),
    (
        "works/open_state.rs",
        &[
            "works describe",
            "works claim",
            "works take-over",
            "works save",
            "works hand",
            "works ask",
            "works wait",
            "works block",
            "works close",
            "works withdraw",
            "works searched",
            "works align",
        ],
    ),
    (
        "works/own.rs",
        &["works save", "works release", "works hand", "works close"],
    ),
    (
        "works/record.rs",
        &[
            "directives mark",
            "directives migrate-links",
            "directives register",
            "items replace",
            "items defer",
            "items mark",
            "works open",
            "works describe",
            "works-import",
            "works take-over",
            "works hand",
            "works ask",
            "works wait",
            "works block",
            "works settle",
            "works settle-released",
            "works look",
            "works close",
            "works verify",
            "works withdraw",
            "works searched",
            "works align",
        ],
    ),
    (
        "works/place.rs",
        &["works", "works-index", "works-import", "works-backup"],
    ),
    // the command writes the draft of its own hold; a bug is all it can meet besides
    ("works/save.rs", &["works save"]),
    // The layout stage's own refusals; `refusal` is the admission check's, which `derive` gives to every leaf it can stop.
    ("migrate_layout.rs", &["migrate"]),
    ("migrate_lint.rs", &["migrate"]),
    ("write_log.rs", &["changes link", "changes unlink"]),
    ("texts.rs", &["texts put"]),
    // `COMMIT_REQUIRED`: `git_rev::bind` refuses the leaves that take a commit option (`--rev`, `--resolution-rev`, `--introduced-rev`).
    (
        "git_rev/mod.rs",
        &[
            "reviews scenario",
            "reviews change",
            "divergences add",
            "divergences resolve",
            "divergences defer",
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
            "findings create",
            "findings close",
        ],
    ),
    (
        "git_rev/files.rs",
        &[
            "reviews scenario",
            "reviews change",
            "divergences add",
            "divergences resolve",
            "divergences defer",
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
            "findings create",
            "findings close",
        ],
    ),
    ("gate_diff.rs", &["gate check"]),
    // The typed-atom errors `canon evidence add` reports with `task done`'s grading;
    // `promote_after_stage`'s command comes from its caller.
    ("gate/mod.rs", &[]),
    ("gate/check.rs", &["gate check"]),
    (
        "gate/task.rs",
        &[
            "tasks done",
            "evidence add",
            "evidence audit",
            "gate promote",
        ],
    ),
    (
        "gate/promote.rs",
        &[
            "tasks done",
            "evidence add",
            "evidence audit",
            "gate promote",
        ],
    ),
    ("gate/hooks.rs", &[]),
    // The codes a gate's refusals take (`subject_code`, `refused_promotion`): `subject move` and the promotions.
    (
        "gate_refusal.rs",
        &[
            "subjects move",
            "gate promote",
            "evidence add",
            "evidence audit",
        ],
    ),
    ("init.rs", &["init"]),
    // `require_spec_root`: the refusal of a `--project` no configured spec root carries, made by every write command that takes one.
    (
        "inventory/corpus.rs",
        &[
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
            "reviews scenario",
            "reviews change",
            "divergences add",
            "divergences resolve",
            "divergences defer",
            "divergences accept",
            "scenarios create",
        ],
    ),
    (
        "inventory/refresh.rs",
        &[
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
            "reviews scenario",
            "reviews change",
            "divergences add",
            "divergences resolve",
            "divergences defer",
            "divergences accept",
            "scenarios create",
        ],
    ),
    (
        "inventory/roots.rs",
        &[
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
            "reviews scenario",
            "reviews change",
            "divergences add",
            "divergences resolve",
            "divergences defer",
            "divergences accept",
            "scenarios create",
        ],
    ),
    ("learn/mod.rs", &["strategies"]),
    ("learn/approval_payload.rs", &["strategies"]),
    ("learn/rollback.rs", &["strategies"]),
    ("ledger.rs", &["ledger compact"]),
    ("migrate_058b/abort.rs", &["migrate"]),
    ("migrate_058b/admission.rs", &["migrate"]),
    ("migrate_058b/approved_lines.rs", &["migrate"]),
    ("migrate_058b/build/approvals.rs", &["migrate"]),
    ("migrate_058b/build/mod.rs", &["migrate"]),
    ("migrate_058b/build/progress_rows.rs", &["migrate"]),
    ("migrate_058b/build/records.rs", &["migrate"]),
    ("migrate_058b/build/references.rs", &["migrate"]),
    ("migrate_058b/build/strategies.rs", &["migrate"]),
    ("migrate_058b/command.rs", &["migrate"]),
    ("migrate_058b/digests.rs", &["migrate"]),
    ("migrate_058b/dispatch.rs", &["migrate"]),
    ("migrate_058b/execute.rs", &["migrate"]),
    ("migrate_058b/files.rs", &["migrate"]),
    ("migrate_058b/format_marker.rs", &["migrate"]),
    ("migrate_058b/git_state.rs", &["migrate"]),
    ("migrate_058b/journal.rs", &["migrate"]),
    ("migrate_058b/plan.rs", &["migrate"]),
    ("migrate_058b/restore_progress.rs", &["migrate"]),
    ("migrate_058b/unmigrated.rs", &["migrate"]),
    (
        "idempotency.rs",
        &[
            "policy approve",
            "briefs approve",
            "evidence add",
            "strategies promote",
            "strategies rollback",
        ],
    ),
    (
        "op_journal.rs",
        &[
            "policy approve",
            "briefs approve",
            "evidence add",
            "strategies promote",
            "strategies rollback",
            "gate promote",
        ],
    ),
    // `relay::authorize`: the refusals of a relayed approval, made for the human-only leaf that calls it.
    (
        "relay.rs",
        &[
            "briefs approve",
            "policy approve",
            "divergences accept",
            "migrate",
            "changes defer",
            "changes drop",
            "changes reopen",
            "scenarios retire",
            "scenarios supersede",
            "scenarios amend",
        ],
    ),
    // Every code is next to its emit.
    ("main.rs", &[]),
    ("run/mod.rs", &[]),
    ("run/entry.rs", &[]),
    // `project_for`: `--project` is required when several spec roots exist, for each of these.
    (
        "run/divergence.rs",
        &[
            "divergences add",
            "divergences resolve",
            "divergences defer",
            "divergences accept",
        ],
    ),
    (
        "run/evidence.rs",
        &[
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
        ],
    ),
    (
        "run/review.rs",
        &[
            "reviews scenario",
            "reviews change",
            "reviews brief",
            "reviews surface",
        ],
    ),
    // `denied_with_delegation`: the `ACTOR_DENIED` of `brief approve` with the delegated call first.
    ("run/brief.rs", &["briefs approve"]),
    // `PlansError::cli_error`: the store refusal of the commands that read the plan corpus.
    (
        "plans.rs",
        &[
            "runs create",
            "evidence add",
            "evidence approval-payload",
            "tasks done",
            "ingest-plans",
        ],
    ),
    // `ReportConfigError::to_cli_error`: the refusal `canon report` and `canon dashboard` print.
    (
        "report.rs",
        &[
            "report build",
            "report check",
            "report snapshot",
            "dashboard",
        ],
    ),
    ("run/top.rs", &[]),
    ("run/adapter.rs", &[]),
    ("run/context_pack.rs", &[]),
    ("run/ingest.rs", &[]),
    ("run/inventory.rs", &["inventory sync"]),
    // `refusal_code`: the code a refused response file or policy takes, emitted by both commands.
    ("adapter.rs", &["adapter-validate", "adapter-authorize"]),
    ("run/plugin.rs", &["plugins sync"]),
    (
        "run/skills.rs",
        &["skills-install", "skills-check", "skills-doctor"],
    ),
    ("migrate/apply.rs", &["migrate"]),
    ("migrate/command.rs", &["migrate"]),
    ("migrate/planning.rs", &["migrate"]),
    ("migrate/refusal.rs", &["migrate"]),
    ("migrate_briefs.rs", &["migrate"]),
    ("migrate_storage.rs", &["migrate"]),
    // the progress database step (0.51): its plan refuses through a `corrupt` closure and `read_cause`.
    ("migrate_progress.rs", &["migrate"]),
    // the refusals of the progress database's earlier name (0.51): the commands that open the progress database by name, and
    // the move that renames it (any other command that meets the old name on its way answers the same refusal instead).
    (
        "progress_db.rs",
        &[
            "query",
            "search",
            "report",
            "init-check",
            "migrate",
            "migrate-revert",
        ],
    ),
    // `refusal` builds the error for the command that judges the brief.
    (
        "old_briefs.rs",
        &[
            "evidence add",
            "evidence audit",
            "subjects move",
            "subjects adopt",
            "scenarios create",
            "reviews change",
        ],
    ),
    // `run_revert` builds the revert's refusals with its own `refused` closure.
    ("migrate_names/reverting.rs", &["migrate"]),
    ("policy_approval.rs", &["briefs approve", "policy approve"]),
    (
        "paging.rs",
        &["query", "findings list", "divergences list", "export"],
    ),
    // `ScopeError::to_cli_error`, emitted by `query`.
    ("docs_check.rs", &["docs check"]),
    ("docs_number.rs", &["docs number"]),
    ("query.rs", &["query"]),
    ("retention.rs", &["export", "purge"]),
    ("review_brief.rs", &["reviews brief"]),
    ("review_surface.rs", &["reviews surface"]),
    (
        "review.rs",
        &[
            "reviews scenario",
            "reviews change",
            "reviews brief",
            "reviews surface",
        ],
    ),
    // The review round cap (0.61): its refusals are built here and emitted by both round-taking commands.
    ("round_cap.rs", &["reviews brief", "findings create"]),
    // Every code is next to its `human("canon selftest")`.
    // `open_index` builds the refusals of the index for both leaves; every other code is next to its emit.
    ("search/mod.rs", &["search", "trace"]),
    (
        "safety.rs",
        &["purge", "artifacts prune", "migrate", "ledger compact"],
    ),
    // `Refused::error`: the refusal of the repository write lock, made for every leaf that holds it (`write_lock::POLICY`), and for the dashboard's approval.
    (
        "write_lock.rs",
        &[
            "artifacts prune",
            "artifacts store",
            "briefs approve",
            "changes defer",
            "changes drop",
            "changes create",
            "changes reopen",
            "context-packs create",
            "dashboard",
            "runs create",
            "runs end",
            "divergences accept",
            "divergences add",
            "divergences defer",
            "divergences resolve",
            "evidence add",
            "evidence audit",
            "features create",
            "findings create",
            "findings close",
            "gate install-hooks",
            "gate promote",
            "ingest-plans",
            "ingest-records",
            "init",
            "inventory sync",
            "ledger compact",
            "migrate",
            "plugins sync",
            "policy approve",
            "prompts create",
            "purge",
            "reviews brief",
            "reviews change",
            "reviews scenario",
            "reviews surface",
            "scenarios create",
            "scenarios retire",
            "scenarios supersede",
            "scenarios amend",
            "skills-install",
            "strategies promote",
            "strategies rollback",
            "subjects adopt",
            "subjects move",
            "subjects create",
            "subjects unadopt",
            "tasks done",
        ],
    ),
    ("selftest.rs", &[]),
    // The shared scenario validation (`Planner`) builds its errors for its caller, `scenario new`.
    ("scaffold.rs", &["scenarios create"]),
    // The schema operation is owned by atip.
    ("schema.rs", &[]),
    ("status/mod.rs", &["status"]),
    ("subject/adoption.rs", &["subjects"]),
    ("subject/create.rs", &["subjects"]),
    ("subject/ship.rs", &["subjects"]),
    ("subject/show.rs", &["subjects"]),
    ("subject/transition.rs", &["subjects"]),
    // `unavailable`: the up-front refusal of a target that cannot be written, made by every command that checks it before its first write.
    (
        "write_mode.rs",
        &[
            "changes create",
            "changes defer",
            "changes drop",
            "changes reopen",
            "features create",
            "scenarios create",
            "scenarios retire",
            "scenarios supersede",
            "scenarios amend",
            "demo-init",
            "demo-review",
            "divergences",
            "evidence add",
            "evidence audit",
            "findings",
            "tasks done",
            "gate install-hooks",
            "init",
            "migrate",
            "artifacts prune",
            "briefs approve",
            "policy approve",
            "export",
            "reviews scenario",
            "reviews change",
        ],
    ),
    // 0.58: the workflow module. `define` resolves a version and step and `record` checks a tag, for every command that
    // names one (the `workflows` leaves, the tagged writers and the brief's frontmatter through `briefs check`); `commands`
    // (`check`, `show`, `status`) and `write` (`lock` and the event leaves) are the group's handlers, which emit under
    // a constant the scan cannot read.
    (
        "workflow/define/config.rs",
        &[
            "workflows",
            "evidence add",
            "evidence add-all",
            "reviews",
            "findings create",
            "findings close",
            "briefs check",
            "briefs approve",
            "briefs get",
        ],
    ),
    (
        "workflow/define/lock.rs",
        &[
            "workflows",
            "evidence add",
            "evidence add-all",
            "reviews",
            "findings create",
            "findings close",
            "briefs check",
            "briefs approve",
            "briefs get",
        ],
    ),
    (
        "workflow/define/resolve.rs",
        &[
            "workflows",
            "evidence add",
            "evidence add-all",
            "reviews",
            "findings create",
            "findings close",
            "briefs check",
            "briefs approve",
            "briefs get",
        ],
    ),
    (
        "workflow/record.rs",
        &[
            "workflows",
            "evidence add",
            "evidence add-all",
            "reviews",
            "findings create",
            "findings close",
            "briefs check",
            "briefs approve",
            "briefs get",
        ],
    ),
    (
        "workflow/artifact.rs",
        &["workflows done", "workflows verify"],
    ),
    (
        "workflow/commands/check.rs",
        &["workflows check", "workflows get", "workflows status"],
    ),
    (
        "workflow/commands/violations.rs",
        &["workflows check", "workflows get", "workflows status"],
    ),
    ("workflow/approval_verifier.rs", &["workflows waive"]),
    ("workflow/retroactive.rs", &["workflows done"]),
    ("workflow/retire.rs", &["workflows retire"]),
    ("workflow/close.rs", &["workflows close"]),
    ("workflow/roles.rs", &["workflows done", "workflows verify"]),
    ("workflow/judgement.rs", &["workflows judge"]),
    (
        "workflow/write.rs",
        &[
            "workflows lock",
            "workflows done",
            "workflows skip",
            "workflows judge",
            "workflows verify",
            "workflows waive",
            "workflows unwaive",
        ],
    ),
    ("roadmap/mod.rs", &["roadmap check"]),
    ("roadmap/status_check.rs", &["roadmap check"]),
    (
        "roadmap/milestones.rs",
        &["milestones list", "milestones get", "milestones health"],
    ),
    (
        "roadmap/membership.rs",
        &["works list", "works open", "works describe", "works align"],
    ),
    (
        "roadmap/events.rs",
        &["milestones reschedule", "milestones health"],
    ),
    ("roadmap/calibration.rs", &["works calibrate"]),
    ("board/delta.rs", &["board"]),
    ("board/helpers.rs", &["board"]),
    ("board/mod.rs", &["board"]),
    ("board/portfolio.rs", &["board"]),
    ("graph_audit.rs", &["graph audit"]),
];

/// An `emit(&format!("canon <prefix> {verb}"), …)` shared by several commands:
/// the commands that reach it.
const TEMPLATED: &[(&str, &[&str])] =
    &[("divergences", &["divergences resolve", "divergences defer"])];

/// A code spliced into a command's own JSON document (`to_json()`), with no
/// `emit` to name its command (or a helper whose caller emits it for one
/// command only): the command that prints it.
const SPLICED: &[(&str, &str)] = &[
    // `remote/away.rs` reads it in the answer to an opening. `works describe` answers it too and lists it, which one row cannot say
    ("WORK_OPEN_CONFLICT", "works open"),
    // `works describe` runs through the handler of `works open` and has not the arguments these are about; a work that was brought in
    // says itself which repositories it is for.
    ("WORK_PRIVATE_DENIED", "works open"),
    ("WORK_REPOSITORY_REQUIRED", "works open"),
    ("WORK_SEARCH_REQUIRED", "works open"),
    ("WORK_TRIAL_REQUIRED", "works open"),
    // `works/stops.rs`: `works block` alone validates `--on` against known works.
    ("BLOCK_TARGET_NOT_FOUND", "works block"),
    ("INGEST_SOURCE_INVALID", "ingest-plans"),
    ("SCENARIO_NOT_FOUND", "findings create"),
    ("SCENARIO_INDEX_REQUIRED", "evidence approval-payload"),
    ("POLICY_APPROVAL_CORRUPT", "subjects move"),
    ("POLICY_APPROVAL_DENIED", "subjects move"),
    ("POLICY_APPROVAL_UNAVAILABLE", "subjects move"),
    ("QUERY_FAILED", "query"),
    ("TASK_EVIDENCE_REQUIRED", "tasks done"),
];

/// Codes every command can emit, whatever its sources say: a `--json` usage
/// error, and the refusal of an unknown `CANON_ROLE` before any command runs.
/// Files whose `.emit(command, …)` takes the command from the caller, and the
/// leaves that caller is: `run_report` serves the three `report` leaves.
// `open_index` takes the command of the leaf that calls it.
const CALLER_LEAVES: &[(&str, &[&str])] = &[
    (
        "run/top.rs",
        &["report build", "report check", "report snapshot"],
    ),
    ("search/mod.rs", &["search", "trace"]),
    // `write_mode::refuse_unwritable`: the up-front refusal of a target that cannot be written, made for the command that checks it.
    (
        "write_mode.rs",
        &[
            "changes create",
            "changes defer",
            "changes drop",
            "changes reopen",
            "features create",
            "scenarios create",
            "scenarios retire",
            "scenarios supersede",
            "scenarios amend",
            "demo-init",
            "demo-review",
            "divergences add",
            "divergences accept",
            "evidence add",
            "evidence audit",
            "findings create",
            "findings close",
            "tasks done",
            "gate install-hooks",
            "init",
            "migrate",
            "artifacts prune",
            "briefs approve",
            "policy approve",
            "export",
            "reviews scenario",
            "reviews change",
        ],
    ),
];

/// The leaves that record a human's decision and refuse every agent role.
const HUMAN_ONLY_LEAVES: &[&str] = &[
    "briefs approve",
    "policy approve",
    "divergences accept",
    "migrate",
    "changes defer",
    "changes drop",
    "changes reopen",
    "scenarios retire",
    "scenarios supersede",
    "scenarios amend",
];

/// A code on one of these lines is a warning (`meta.warnings`), not an error a command ends with: it is
/// in the registry but belongs to no command's error list.
const WARNING_SITES: &[&str] = &[
    "warn_err!(",
    "json_out::warn(",
    "warn_at(",
    "Warning::new(",
    "warnings.push((",
    "warning(",
];

/// A [`CALL_SITES`] row with its marker squashed: the marker, the codes the call can answer, the commands that make it.
type CallSite = (String, &'static [&'static str], &'static [&'static str]);

/// The markers above as [`Logical::text`] reads source: without whitespace outside string literals.
static HELPERS: LazyLock<Vec<(String, &'static [&'static str])>> = LazyLock::new(|| {
    HELPER_SITES
        .iter()
        .map(|(marker, codes)| (squash(marker), *codes))
        .collect()
});
static CALLS: LazyLock<Vec<CallSite>> = LazyLock::new(|| {
    CALL_SITES
        .iter()
        .map(|(marker, codes, commands)| (squash(marker), *codes, *commands))
        .collect()
});
static WARNINGS: LazyLock<Vec<String>> =
    LazyLock::new(|| WARNING_SITES.iter().map(|marker| squash(marker)).collect());

/// Codes of the parse: the operation is wrong or missing. The parse can fail before any leaf is known.
const PARSER_CODES: &[&str] = &["OPERATION_NOT_FOUND", "OPERATION_REQUIRED"];

/// One code the contract requires even without authentication, and `skills.get`'s crate-owned error.
const CRATE_CODES: &[&str] = &["AUTHENTICATION_REQUIRED", "SKILL_NOT_FOUND"];

const GLOBAL: &[&str] = &["INTERNAL", "INPUT_INVALID", "ROLE_INVALID"];

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// One logical line of a source file: a statement, item or match arm as a reader sees it, whatever way rustfmt wrapped it.
struct Logical {
    /// Its first physical line, 1-based.
    line: usize,
    /// That physical line as written, indent included: `fn` items are found by it.
    head: String,
    /// Its text without whitespace outside string literals and without a trailing comma before a closing bracket, so a wrapped call
    /// reads as its one-line form.
    text: String,
}

/// `text` as [`Logical::text`] reads it.
fn squash(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            out.push(c);
        } else if c == '\'' && chars.get(i + 1) == Some(&'"') && chars.get(i + 2) == Some(&'\'') {
            out.extend(&chars[i..i + 3]);
            i += 2;
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if !c.is_whitespace() {
            out.push(c);
        }
        i += 1;
    }
    for closer in [")", "]", "}"] {
        out = out.replace(&format!(",{closer}"), closer);
    }
    out
}

/// Whether the line that follows continues the unit before it: a wrapped method chain, a wrapped operator, or a value that
/// starts on the line after `=` or `=>`.
fn continues(unit: &str, following: &str) -> bool {
    let following = following.trim_start();
    let before = unit.trim_end();
    ["&&", "||", "==", "!=", "+"]
        .iter()
        .any(|op| following.starts_with(op))
        || (following.starts_with('.') && !following.starts_with(".."))
        || following.starts_with('?')
        || before.ends_with('=')
        || before.ends_with("=>")
}

/// A file's non-test, non-comment code as logical lines. A physical line ends a logical line unless a parenthesis or bracket is
/// open, or the next line continues it ([`continues`]); lines of closing brackets only are dropped, and a line that opens a block
/// (`… {`) is joined to the next. rustfmt moves none of those boundaries: wrapping a call, chain or match arm changes the physical
/// lines a statement takes and no logical line, so what the scan attributes does not depend on the width rustfmt wraps at.
fn logical_lines(file: &Path) -> Vec<Logical> {
    let text = fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
    let live: Vec<char> = text
        .split("#[cfg(test)]")
        .next()
        .expect("split yields one piece")
        .chars()
        .collect();
    let mut units: Vec<Logical> = Vec::new();
    let mut raw = String::new();
    let (mut line, mut unit_line, mut depth, mut i) = (1, 1, 0_i32, 0);
    let mut finish = |raw: &mut String, unit_line: usize| {
        let unit = std::mem::take(raw);
        let squashed = squash(&unit);
        if squashed.chars().all(|c| "}])\\;,".contains(c)) {
            return;
        }
        match units.last_mut() {
            Some(open) if open.text.ends_with('{') => open.text.push_str(&squashed),
            _ => units.push(Logical {
                line: unit_line,
                head: unit.lines().next().unwrap_or_default().to_string(),
                text: squashed,
            }),
        }
    };
    while i < live.len() {
        let c = live[i];
        let next = live.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < live.len() && live[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i < live.len() && !(live[i] == '*' && live.get(i + 1) == Some(&'/')) {
                line += usize::from(live[i] == '\n');
                i += 1;
            }
            i += 2;
            continue;
        }
        if !c.is_whitespace() && raw.trim().is_empty() {
            unit_line = line;
        }
        // a string literal, raw or not: copied whole, its newlines and brackets are not the code's
        let raw_hashes = (c == 'r' && i.checked_sub(1).is_none_or(|p| !is_word(live[p])))
            .then(|| {
                let hashes = live[i + 1..].iter().take_while(|&&h| h == '#').count();
                (live.get(i + 1 + hashes) == Some(&'"')).then_some(hashes)
            })
            .flatten();
        if c == '"' || raw_hashes.is_some() {
            let hashes = raw_hashes.unwrap_or(0);
            let mut end = i + 1 + if raw_hashes.is_some() { hashes + 1 } else { 0 };
            while end < live.len() {
                if raw_hashes.is_none() && live[end] == '\\' {
                    end += 2;
                    continue;
                }
                if live[end] == '"'
                    && live[end + 1..].iter().take_while(|&&h| h == '#').count() >= hashes
                {
                    end += 1 + hashes;
                    break;
                }
                end += 1;
            }
            let end = end.min(live.len());
            raw.extend(&live[i..end]);
            line += live[i..end].iter().filter(|&&n| n == '\n').count();
            i = end;
            continue;
        }
        if c == '\'' {
            // a character literal (`'x'`, `'\n'`) is copied whole; a lifetime is a lone quote
            let end = match (next, live.get(i + 2).copied()) {
                (Some('\\'), _) => live[i + 2..]
                    .iter()
                    .position(|&q| q == '\'')
                    .map(|p| i + 3 + p),
                (Some(_), Some('\'')) => Some(i + 3),
                _ => None,
            };
            if let Some(end) = end {
                raw.extend(&live[i..end]);
                i = end;
                continue;
            }
        }
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ => {}
        }
        if c == '\n' {
            line += 1;
            let rest: String = live[i + 1..].iter().take(400).collect();
            let following = rest
                .lines()
                .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//"))
                .unwrap_or_default();
            if depth > 0 || (!raw.trim().is_empty() && continues(&raw, following)) {
                raw.push(c);
            } else {
                finish(&mut raw, unit_line);
            }
        } else {
            raw.push(c);
        }
        i += 1;
    }
    finish(&mut raw, unit_line);
    units
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The logical lines in which the emit of the code on `lines[from]` is looked for: up to [`EMIT_WINDOW`] lines after it, and not past
/// the start of the next function (a code is emitted by the function that builds it or by its caller, never by the function written next).
fn emit_window(lines: &[Logical], from: usize) -> &[Logical] {
    let end = (from + 1 + EMIT_WINDOW).min(lines.len());
    let stop = (from + 1..end)
        .find(|&j| {
            let signature = lines[j].head.split('(').next().unwrap_or_default();
            signature.split_whitespace().any(|word| word == "fn")
        })
        .unwrap_or(end);
    &lines[from..stop]
}

/// The command a line's `emit("canon <command> …"` or
/// `emit(&format!("canon <command> {verb}"` names, as the words before the
/// first flag or placeholder; a placeholder is flagged by a trailing `{`.
/// `Some("")` is the bare `canon` (usage), and `Some("<caller>")` an emit whose
/// command the caller passes.
fn emitted_command(line: &str) -> Option<String> {
    if line.contains(".emit(command,") {
        return Some("<caller>".to_string());
    }
    let start = [
        "emit(\"canon",
        "emit(&format!(\"canon",
        "emit_with_data(\"canon",
        "emit_with_data_and_meta(\"canon",
        "human(\"canon",
    ]
    .iter()
    .find_map(|p| line.find(p))?;
    let rest = &line[start..];
    let quoted = &rest[rest.find("\"canon")? + 1..];
    let text = &quoted[..quoted.find('"')?];
    let words: Vec<&str> = text
        .split(' ')
        .skip(1)
        .take_while(|w| !w.starts_with('-') && !w.starts_with('{'))
        .collect();
    let templated = text.contains('{');
    Some(format!(
        "{}{}",
        words.join(" "),
        if templated { " {" } else { "" }
    ))
}

/// Whether `canon schema <leaf>` lists `code`, or the catalog implies it for the leaf (`INPUT_*` of a leaf that takes input).
fn declares(leaf: &str, code: &str) -> bool {
    let catalog = &canon_cli::spec::projection().catalog;
    catalog
        .operation(&canon_cli::spec::op_id(leaf))
        .is_some_and(|operation| {
            operation["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|listed| listed == code)
                || atip::catalog::implied_codes(operation, &catalog.full_arguments(operation))
                    .contains(&code)
        })
}

fn leaves_under(prefix: &str) -> Vec<&'static str> {
    let found: Vec<&'static str> = META
        .iter()
        .map(|m| m.path)
        .filter(|p| *p == prefix || p.starts_with(&format!("{prefix} ")))
        .collect();
    assert!(!found.is_empty(), "`{prefix}` names no command");
    found
}

/// The leaves `run::entry` refuses with `CONFIG_REQUIRED` when no `canon.yaml` is
/// found: those with a `--repo` option that are not in
/// `canon_cli::context::CONFIG_EXEMPT`. A leaf's options come from its command document, read in this process
/// (`canon schema <command>` prints the same document: `atip_schemadoc_13` holds its bytes to the file's), so a new `--repo` option is picked up by itself.
fn needs_config_leaves() -> Vec<&'static str> {
    // `--repo` is the shared argument of the tree: an operation names it (a string) unless it defines its own.
    let catalog = &canon_cli::spec::projection().catalog;
    let with_repo: BTreeSet<String> = catalog
        .operations
        .iter()
        .filter(|(_, doc)| {
            doc["arguments"]
                .as_array()
                .expect("arguments")
                .iter()
                .any(|a| a == "repo" || a["name"] == "repo")
        })
        .map(|(id, _)| canon_cli::spec::path_of(id))
        .collect();
    META.iter()
        .map(|m| m.path)
        .filter(|path| canon_cli::context::needs_config(path))
        .filter(|path| with_repo.contains(*path))
        .collect()
}

type Table = BTreeMap<&'static str, BTreeSet<&'static str>>;

/// The table, derived once per process.
fn derive() -> &'static Table {
    &derive_with_warnings().0
}

static DERIVED: LazyLock<(Table, BTreeSet<&'static str>)> = LazyLock::new(scan);

/// The table, and the codes that appear at a warning site, derived once per process.
fn derive_with_warnings() -> &'static (Table, BTreeSet<&'static str>) {
    &DERIVED
}

fn scan() -> (Table, BTreeSet<&'static str>) {
    let mut warned: BTreeSet<&'static str> = BTreeSet::new();
    let mut table: Table = META
        .iter()
        .map(|m| (m.path, GLOBAL.iter().copied().collect()))
        .collect();
    let codes: Vec<&'static str> = all_codes()
        .iter()
        .map(|info| info.code)
        .chain(
            canon_cli::cli_error::all_warnings()
                .iter()
                .map(|info| info.code),
        )
        .filter(|c| !GLOBAL.contains(c))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let needles: Vec<String> = codes.iter().map(|c| format!("\"{c}\"")).collect();
    let defaults: BTreeMap<&str, &[&str]> = FILE_DEFAULTS.iter().copied().collect();
    let mut problems = Vec::new();
    let mut files: Vec<PathBuf> = [
        "",
        "run",
        "search",
        "remote",
        "workflow",
        "workflow/commands",
        "workflow/define",
        "dispatch",
        "inventory",
        "works",
        "works/items",
        "finding",
        "subject",
        "delegation",
        "items",
        "roadmap",
        "directives",
        "evidence",
        "ci_runs",
        "evidence_attach",
        "artifact_ingest",
        "learn",
        "gate",
        "status",
        "git_rev",
        "context",
        "brief_check",
        "brief_approve",
        "brief",
        "brief_refs",
        "migrate_058b",
        "migrate_058b/build",
        "migrate",
        "migrate_names",
        "skills",
    ]
    .iter()
    .flat_map(|dir| {
        fs::read_dir(src_dir().join(dir))
            .expect("read src")
            .map(|e| e.expect("dir entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
            .collect::<Vec<_>>()
    })
    .collect();
    files.sort();
    let mut promoters = BTreeSet::new();
    for file in files {
        let name = file
            .strip_prefix(src_dir())
            .expect("under src")
            .to_str()
            .expect("utf-8 name")
            .to_string();
        if IGNORED.contains(&name.as_str()) {
            continue;
        }
        let lines = logical_lines(&file);
        // `gate::promote_after_stage(command, incomplete, …)` emits `PROMOTION_FAILED` and the `<SUBJECT>_INCOMPLETE` code it is given under
        // the command its caller passes.
        let promote = squash("promote_after_stage(\"canon ");
        for line in &lines {
            if let Some(i) = line.text.find(&promote) {
                let rest = &line.text[i + "promote_after_stage(\"".len()..];
                let end = rest.find('"').expect("closing quote");
                let incomplete = rest[end + 1..]
                    .trim_start_matches(",\"")
                    .split('"')
                    .next()
                    .expect("the incomplete code literal")
                    .to_string();
                promoters.insert((
                    rest[..end].trim_start_matches("canon ").to_string(),
                    incomplete,
                ));
            }
        }
        let mut file_has_codes = false;
        let mut function = "";
        for (i, unit) in lines.iter().enumerate() {
            let line = unit.text.as_str();
            if let Some((name, _)) =
                ["fn ", "pub fn ", "pub(crate) fn "]
                    .iter()
                    .find_map(|prefix| {
                        unit.head
                            .strip_prefix(prefix)
                            .and_then(|head| head.split_once('('))
                    })
            {
                function = name;
            }
            let warning_site = WARNINGS.iter().any(|marker| line.contains(marker.as_str()));
            let maybe_helper = HELPERS
                .iter()
                .any(|(marker, _)| line.contains(marker.as_str()))
                || CALLS
                    .iter()
                    .any(|(marker, _, _)| line.contains(marker.as_str()));
            for code in codes
                .iter()
                .zip(&needles)
                .filter(|&(c, needle)| {
                    line.contains(needle.as_str()) || (maybe_helper && helper_answers(line, c))
                })
                .map(|(c, _)| c)
            {
                if warning_site {
                    warned.insert(code);
                    continue;
                }
                if PARSER_CODES.contains(code) || CRATE_CODES.contains(code) {
                    continue;
                }
                // The `_INCOMPLETE` code a `promote_after_stage("canon …", code, …)` call is given is the call's command's, added below with the promoters.
                if line.contains(&promote) {
                    continue;
                }
                file_has_codes = true;
                if name == "evidence/add_all.rs"
                    && matches!(function, "run_add_all" | "land_batch_inner")
                {
                    table
                        .get_mut("evidence add-all")
                        .expect("declared operation")
                        .insert(code);
                    continue;
                }
                // A call of a function that answers codes for the command its caller is: the commands the table names, whatever the file's defaults are.
                if let Some((_, _, commands)) = CALLS.iter().find(|(marker, codes, _)| {
                    line.contains(marker.as_str()) && codes.contains(code)
                }) {
                    for target in commands.iter().flat_map(|command| leaves_under(command)) {
                        table.get_mut(target).expect("leaf has a row").insert(code);
                    }
                    continue;
                }
                let window = emit_window(&lines, i);
                let spliced = SPLICED
                    .iter()
                    .find(|(c, _)| c == code)
                    .map(|(_, command)| command.to_string());
                let targets: Vec<&'static str> = match window
                    .iter()
                    .find_map(|l| emitted_command(&l.text))
                    .or(spliced)
                {
                    // Bare `canon` is usage, every command has it; a caller-supplied
                    // command is covered by the `promote_after_stage` rule below.
                    Some(command)
                        if command == "<caller>"
                            && CALLER_LEAVES.iter().any(|(file, _)| *file == name) =>
                    {
                        CALLER_LEAVES
                            .iter()
                            .filter(|(file, _)| *file == name)
                            .flat_map(|(_, leaves)| leaves.iter().copied())
                            .collect()
                    }
                    Some(command) if command.is_empty() || command == "<caller>" => continue,
                    Some(command) => match command.strip_suffix(" {") {
                        Some(prefix) => {
                            let verbs = TEMPLATED.iter().find(|(p, _)| *p == prefix).unwrap_or_else(|| panic!("{name}:{}: templated emit under `{prefix}` needs a TEMPLATED entry", unit.line));
                            verbs.1.iter().flat_map(|c| leaves_under(c)).collect()
                        }
                        None => leaves_under(&command),
                    },
                    // canon as a client (0.63): the refusals are built in helpers that every command shares which may work on a server
                    // (`remote::client::codes_of`), some of them also `login` and `logout`; a code goes to those that declare it, and
                    // one none of them declares is attributed to no command
                    None if name.starts_with("remote/")
                        && !defaults.contains_key(name.as_str()) =>
                    {
                        META.iter()
                            .map(|m| m.path)
                            .filter(|leaf| {
                                (matches!(*leaf, "login" | "logout")
                                    || canon_cli::remote::client::codes_of(leaf).contains(code))
                                    && declares(leaf, code)
                            })
                            .collect()
                    }
                    None => {
                        if let Some(prefixes) = defaults.get(name.as_str()) {
                            prefixes.iter().flat_map(|p| leaves_under(p)).collect()
                        } else {
                            problems.push(format!("{name}:{}: `{code}` has no `emit(\"canon …\")` within {EMIT_WINDOW} logical lines and the file has no FILE_DEFAULTS entry", unit.line));
                            continue;
                        }
                    }
                };
                if targets.is_empty() {
                    problems.push(format!(
                        "{name}:{}: `{code}` is attributed to no command",
                        unit.line
                    ));
                }
                for target in targets {
                    table.get_mut(target).expect("leaf has a row").insert(code);
                }
            }
        }
        if file_has_codes && !defaults.contains_key(name.as_str()) && !name.starts_with("remote/") {
            problems.push(format!("{name} builds error codes but has no FILE_DEFAULTS entry (use an empty list when every code sits next to its emit)"));
        }
    }
    for leaf in needs_config_leaves() {
        table
            .get_mut(leaf)
            .expect("leaf has a row")
            .insert("CONFIG_REQUIRED");
    }
    // `--input` (`input.rs`, run by `main` before the command): every INPUT_* code is possible on every
    // leaf that takes the option, and a batch is refused only where it is unsupported.
    for leaf in META
        .iter()
        .filter(|m| m.effect != canon_cli::schema::Effect::Read)
    {
        for info in all_codes().iter().filter(|c| c.code.starts_with("INPUT_")) {
            table
                .get_mut(leaf.path)
                .expect("leaf has a row")
                .insert(info.code);
        }
        // `BATCH_INCOMPLETE` (`input.rs`): a batch that stops during execution, on every leaf that takes one.
        if canon_cli::input::batch_supported(leaf.path) {
            table
                .get_mut(leaf.path)
                .expect("leaf has a row")
                .insert("BATCH_INCOMPLETE");
        }
    }
    // What a command can answer because it may work on a canon server (`remote::client::answer`, run by `main`).
    for leaf in META {
        table
            .get_mut(leaf.path)
            .expect("leaf has a row")
            .extend(canon_cli::remote::client::codes_of(leaf.path));
    }
    // `LAYOUT_MIGRATION_REQUIRED` (`old_layout::refuse_write`, run by `main` before the command): every leaf that writes records.
    for leaf in META
        .iter()
        .filter(|m| canon_cli::old_layout::refuses_in_old_layout(m.path))
    {
        table
            .get_mut(leaf.path)
            .expect("leaf has a row")
            .insert("LAYOUT_MIGRATION_REQUIRED");
    }
    // `MIGRATION_REQUIRED` / `MIGRATION_CONFLICT` (`migrate_058b::refuse_if_unmigrated`, run by `main` before gated commands).
    for leaf in META
        .iter()
        .filter(|m| canon_cli::migrate_058b::refuses_in_unmigrated_repo(m.path))
    {
        let row = table.get_mut(leaf.path).expect("leaf has a row");
        row.insert("MIGRATION_REQUIRED");
        row.insert("MIGRATION_CONFLICT");
    }
    // The human-only refusal (`run::human_only`) is emitted for its caller's leaf.
    for leaf in HUMAN_ONLY_LEAVES {
        table
            .get_mut(leaf)
            .expect("leaf has a row")
            .insert("ACTOR_DENIED");
    }
    for (command, incomplete) in promoters {
        for leaf in leaves_under(&command) {
            table
                .get_mut(leaf)
                .expect("leaf has a row")
                .insert("PROMOTION_FAILED");
            // The same call stops after the record it staged when the gate then refuses it: the subject's `_INCOMPLETE` code (`promote_after_stage`).
            let code = all_codes()
                .iter()
                .find(|info| info.code == incomplete)
                .unwrap_or_else(|| panic!("`{incomplete}` is no registered code"))
                .code;
            table.get_mut(leaf).expect("leaf has a row").insert(code);
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    (table, warned)
}

#[test]
fn the_schema_describes_the_codes_the_sources_emit() {
    let catalog = &canon_cli::spec::projection().catalog;
    for (path, codes) in derive() {
        let operation = catalog
            .operation(&canon_cli::spec::op_id(path))
            .expect("a declared operation");
        let implied = atip::catalog::implied_codes(operation, &catalog.full_arguments(operation));
        let listed: BTreeSet<&str> = operation["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .chain(implied)
            .collect();
        let missing: Vec<_> = codes.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "`canon schema {path}`: emitted error codes not declared or implied: {missing:?}"
        );
    }
}

#[test]
fn every_registered_code_is_emitted_by_some_command() {
    let (table, warned) = derive_with_warnings();
    let catalog = &canon_cli::spec::projection().catalog;
    let implied = catalog.operations.values().flat_map(|operation| {
        atip::catalog::implied_codes(operation, &catalog.full_arguments(operation))
    });
    let emitted: BTreeSet<&str> = table.values().flatten().copied().chain(implied).collect();
    let orphans: Vec<&str> = all_codes()
        .iter()
        .map(|info| info.code)
        .filter(|c| {
            !emitted.contains(c)
                && !PARSER_CODES.contains(c)
                && !CRATE_CODES.contains(c)
                && !AWAITING_WIRING.contains(c)
        })
        .collect();
    assert!(
        orphans.is_empty(),
        "registered as an error but attributed to no command: {orphans:?}"
    );
    let _ = warned;
}

/// A code said only as a warning is in the warning registry and not in the error registry; one said both ways is in
/// both, with the same `meaning` (spec 7.5.3); every code of the warning registry is said as a warning somewhere.
#[test]
fn atip_contract11_07_warning_only_codes_are_in_the_warning_registry_and_dual_codes_in_both_with_one_meaning()
 {
    let (table, warned) = derive_with_warnings();
    let emitted: BTreeSet<&str> = table.values().flatten().copied().collect();
    let errors: BTreeSet<&str> = all_codes().iter().map(|info| info.code).collect();
    let warnings: BTreeSet<&str> = canon_cli::cli_error::all_warnings()
        .iter()
        .map(|info| info.code)
        .collect();
    for code in warned {
        assert!(
            warnings.contains(code),
            "`{code}` is said as a warning and is not in the warning registry"
        );
        if emitted.contains(code) {
            let (error, warning) = (
                canon_cli::cli_error::code_info(code).expect("an emitted code is registered"),
                canon_cli::cli_error::warning_info(code).expect("a warned code is registered"),
            );
            assert_eq!(
                error.meaning, warning.meaning,
                "`{code}` is both an error and a warning: the two registries must say the same thing"
            );
        } else {
            assert!(
                !errors.contains(code),
                "`{code}` is only ever a warning and must leave the error registry"
            );
        }
    }
    let unsaid: Vec<&&str> = warnings
        .iter()
        .filter(|code| !warned.contains(*code))
        .collect();
    assert!(
        unsaid.is_empty(),
        "in the warning registry but said as a warning nowhere: {unsaid:?}"
    );
}

/// A code the sources name for one command only is listed under that command's leaves and no other (a file default must not spread it).
#[test]
fn a_spliced_code_is_listed_under_its_own_command_only() {
    let table = derive();
    for (code, command) in SPLICED {
        let listed: BTreeSet<&str> = table
            .iter()
            .filter(|(_, codes)| codes.contains(code))
            .map(|(path, _)| *path)
            .collect();
        let expected: BTreeSet<&str> = leaves_under(command).into_iter().collect();
        assert_eq!(
            listed, expected,
            "`{code}` must be listed under `{command}` only"
        );
    }
}
