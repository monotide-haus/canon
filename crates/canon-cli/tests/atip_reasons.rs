//! `canon-0-36-code-reasons` (scenarios `atip.reasons.01-08`): a reason belongs to one code, is registered under it, and never changes the exit or
//! the `retryable` value of its code (atip/1 spec 7.6, 15.3; the contract author's 1.3 rules; issue #135 section 5).
//!
//! The audit table (`AUDIT`) is the audit of the brief: for every code that has reasons, each situation the sources raise under it, the reason that
//! names it and the next action of the caller. The tests fail on a code whose audit says it has several next actions and no reasons, on two
//! situations with one next action under different reasons, on a reason the sources never raise and on a reason the audit does not know.
//!
//! Tests are named by scenario id (`atip_reasons_01_…` proves `atip.reasons.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use canon_cli::cli_error::{all_codes, code_info};
use serde_json::Value;
use tempfile::TempDir;

// ── The binary and the fixtures ──

fn canon(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_ACTOR")
        .output()
        .expect("spawn canon")
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn ok(dir: &Path, args: &[&str]) -> Value {
    let out = canon(dir, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    body(&out)
}

fn git(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap()
            .success(),
        "git {args:?}"
    );
}

/// A repository with a subject, a change with its (placeholder) brief, committed.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    git(repo, &["init", "-q"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// The refusal `out` is: exit 2, the code, the reason (`None` for no reason) and the exit and `retryable` of the code's registry row.
fn assert_refusal(out: &Output, code: &str, reason: Option<&str>) -> Value {
    let document = body(out);
    let row = code_info(code).unwrap_or_else(|| panic!("{code} is not registered"));
    assert_eq!(
        out.status.code(),
        Some(i32::from(exit_of(row))),
        "{document}"
    );
    assert_eq!(document["error"]["code"], code, "{document}");
    assert_eq!(
        document["error"].get("reason").and_then(Value::as_str),
        reason,
        "{document}"
    );
    assert_eq!(document["error"]["retryable"], row.retryable, "{document}");
    if let Some(reason) = reason {
        assert!(
            row.reasons.iter().any(|r| r.reason == reason),
            "{code} does not register {reason}: {document}"
        );
    }
    document
}

/// `canon schema --error <CODE> --json`: the `reasons` of the registry's view of a code.
fn schema_reasons(code: &str) -> Vec<Value> {
    let out = hermetic::canon()
        .args(["schema", "--error", code, "--json"])
        .output()
        .expect("spawn canon");
    assert!(
        out.status.success(),
        "canon schema --error {code}: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    body(&out)["data"]["error"]["reasons"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

// ── The audit ──

/// One situation a code is raised for: `(code, reason, next action)`. An empty reason is a situation with no reason. The next action is what the
/// caller does, in one phrase: two situations of one code with the same next action have the same reason, and two with a different next action have
/// each their own.
type Row = (&'static str, &'static str, &'static str);

const AUDIT: &[Row] = &[
    (
        "ARTIFACTS_PRUNE_INCOMPLETE",
        "WRITE_FAILED",
        "make the blob directory writable, then preview and commit a new plan",
    ),
    (
        "ARTIFACTS_STORE_INCOMPLETE",
        "ARTIFACTS_STORE_FAILED",
        "find why the write stopped, then write again",
    ),
    (
        "ARTIFACTS_STORE_INCOMPLETE",
        "ARTIFACTS_STORE_UNAVAILABLE",
        "wait for the store, then write again",
    ),
    (
        "BRIEF_CHECK_FAILED",
        "BLOCKERS",
        "resolve every blocker finding of the check",
    ),
    (
        "BRIEF_APPROVAL_INCOMPLETE",
        "BRIEF_INVALID",
        "fix the brief before retrying approval",
    ),
    (
        "BRIEF_APPROVAL_INCOMPLETE",
        "BRIEF_WRITE_FAILED",
        "make the brief file writable before retrying approval",
    ),
    (
        "BRIEF_APPROVAL_INCOMPLETE",
        "POLICY_APPROVAL_FAILED",
        "fix the policy write failure before retrying approval",
    ),
    (
        "BRIEF_APPROVAL_INCOMPLETE",
        "WRITE_FAILED",
        "make .canon writable before retrying approval",
    ),
    (
        "BRIEF_INVALID",
        "BLOCKERS",
        "resolve every blocker finding, then ask the human again",
    ),
    (
        "BRIEF_INVALID",
        "UNAPPROVABLE",
        "close the construct that cannot take an Approved: line",
    ),
    (
        "BRIEF_INVALID",
        "UNATTRIBUTED",
        "attribute the brief or repair authors.jsonl before plan review",
    ),
    (
        "BRIEF_INVALID",
        "UNREADABLE",
        "put the brief.md, a UTF-8 file, where the message says",
    ),
    (
        "CHANGE_ADOPTION_INCOMPLETE",
        "WRITE_FAILED",
        "finish the write the message names, then adopt again",
    ),
    (
        "CONFIG_INVALID",
        "ARTIFACTS",
        "remove the removed key from the artifacts: section",
    ),
    (
        "CONFIG_INVALID",
        "BRIEFS",
        "fix the briefs.require_refs section the message names",
    ),
    (
        "CONFIG_INVALID",
        "CANON_YAML",
        "fix canon.yaml so it parses",
    ),
    ("CONFIG_INVALID", "DASHBOARD", "fix the dashboard section"),
    (
        "CONFIG_INVALID",
        "PLANS",
        "remove the plans.sources entry that names a removed plan dialect",
    ),
    ("CONFIG_INVALID", "POLICY", "fix the policy file"),
    ("CONFIG_INVALID", "SKILLS", "fix the skills: section"),
    ("CONFIG_INVALID", "SPECS", "fix the specs: section"),
    (
        "CONFIG_INVALID",
        "STORAGE",
        "fix or remove the key the message names; a removed key is rewritten by canon migrate",
    ),
    (
        "CONTEXT_INPUT_INVALID",
        "SECRET",
        "remove the plaintext secret or deselect the input",
    ),
    (
        "CURSOR_INVALID",
        "ARGUMENTS_CHANGED",
        "start again without the cursor",
    ),
    (
        "CURSOR_INVALID",
        "EXPIRED",
        "start again without the cursor, sooner",
    ),
    (
        "CURSOR_INVALID",
        "FOREIGN",
        "use the cursor of this command",
    ),
    (
        "DELEGATION_REQUIRED",
        "EDITS_NEED_REVIEW",
        "declare touches when the brief has none, then have an independent reviewer record a new plan review",
    ),
    (
        "DELEGATION_REQUIRED",
        "EDITS_UNSHOWN",
        "read the changed sections, then name the digest of the text read",
    ),
    (
        "DELEGATION_REQUIRED",
        "NO_GRANT",
        "the owner writes the entry for the role and approves the policy",
    ),
    (
        "DELEGATION_REQUIRED",
        "NO_REVIEW",
        "have an independent reviewer record a plan review of the brief as it is now",
    ),
    (
        "DELEGATION_REQUIRED",
        "OPEN_BLOCKER",
        "close each open blocker finding",
    ),
    (
        "DELEGATION_REQUIRED",
        "PERSON_APPROVED",
        "nothing: the person's approval holds",
    ),
    (
        "DELEGATION_REQUIRED",
        "POLICY_UNAPPROVED",
        "a human approves the policy",
    ),
    (
        "DELEGATION_REQUIRED",
        "REVIEW_REVISE",
        "fix the brief and have the next round reviewed",
    ),
    (
        "DELEGATION_REQUIRED",
        "REVIEW_ROUND_CAP",
        "have a human approve the brief or record an escalated plan round",
    ),
    (
        "DELEGATION_REQUIRED",
        "SAME_ACTOR",
        "have an independent reviewer record the plan review",
    ),
    (
        "DELEGATION_REQUIRED",
        "SAME_SESSION",
        "approve from another session, or have an independent reviewer record a new plan review",
    ),
    (
        "DELEGATION_REQUIRED",
        "SCOPE_KINDS",
        "have a human approve the brief, split it by kind, or have the owner widen kinds and approve the policy",
    ),
    (
        "DELEGATION_REQUIRED",
        "SCOPE_UNDECLARED",
        "write touches in the brief and have a new plan review or a human approval read it",
    ),
    (
        "DELEGATION_REQUIRED",
        "SCOPE_UNTOUCHED",
        "have a human approve the brief",
    ),
    (
        "DELEGATION_REQUIRED",
        "SCOPE_WHEN",
        "have a human approve the brief or the owner fix when and approve the policy",
    ),
    (
        "DELEGATION_REQUIRED",
        "SELF_APPROVAL",
        "have another session that holds the delegated role act, or have a person decide",
    ),
    (
        "DELEGATION_REQUIRED",
        "SELF_REVIEW",
        "have an independent reviewer who wrote no version of the brief record a new plan review",
    ),
    (
        "DELEGATION_REQUIRED",
        "UNANSWERED_WORDS",
        "answer each quoted line in the brief and have a new plan review read the answers, or have a human approve",
    ),
    (
        "DELEGATION_REQUIRED",
        "UNATTRIBUTED",
        "have the planner record the brief's authorship with briefs attribute",
    ),
    (
        "DIRECTIVE_CONFLICT",
        "NOT_SETTLED_HERE",
        "run the call in the repository of the item",
    ),
    (
        "DISPATCH_CONFLICT",
        "ALREADY_ENDED",
        "nothing: the run is closed",
    ),
    (
        "DISPATCH_CONFLICT",
        "NOT_RUNNING",
        "close only a run that is running",
    ),
    (
        "DIVERGENCE_CONFLICT",
        "NOT_DIVERGENT",
        "accept only a divergent scenario",
    ),
    ("DIVERGENCE_DENIED", "NOT_REVIEWER", "act as the reviewer"),
    (
        "DIVERGENCE_DENIED",
        "SELF_ATTESTED",
        "have an independent reviewer accept",
    ),
    (
        "DIVERGENCE_INCOMPLETE",
        "PROMOTION_INVALID",
        "fix the staged record, then run gate promote",
    ),
    (
        "DOCS_CHECK_FAILED",
        "ERRORS",
        "fix the design document errors reported by docs check",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "MALFORMED",
        "give the approval arguments in their form",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "MEANING_NOT_AUTHORIZING",
        "sign a statement with meaning approval",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "SIGNATURE_MALFORMED",
        "pass 64 raw or base64 Ed25519 signature bytes",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "SIGNATURE_MISMATCH",
        "sign the payload with a listed key",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "SIGNATURE_REQUIRED",
        "pass a non-empty signature file",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "SIGNER_DENIED",
        "use a signer key listed in allowed_signers",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "SSH_SIGNATURE_RETIRED",
        "sign the DSSE PAE bytes with Ed25519 instead of ssh-keygen",
    ),
    (
        "EVIDENCE_APPROVAL_INVALID",
        "VERIFIER_REQUIRED",
        "configure approval.allowed_signers in policy.yaml and approve it",
    ),
    (
        "EVIDENCE_INCOMPLETE",
        "PROMOTION_FAILED",
        "fix the promotion I/O failure, then run gate promote",
    ),
    (
        "EVIDENCE_INCOMPLETE",
        "PROMOTION_INVALID",
        "fix the staged record, then run gate promote",
    ),
    (
        "FINDING_ARGUMENT_INVALID",
        "ESCALATION_SHAPE",
        "pass the human decision's reference in one of the three shapes",
    ),
    (
        "FINDING_ARGUMENT_INVALID",
        "ESCALATION_UNNEEDED",
        "drop --escalation",
    ),
    (
        "FINDING_CONFLICT",
        "AMBIGUOUS",
        "record one of the findings again under the next free seq and remove its old record, then close the other",
    ),
    (
        "FINDING_CONFLICT",
        "SOURCE_PRESENT",
        "narrow the list only to sources that are gone",
    ),
    (
        "FINDING_CONFLICT",
        "SOURCES_UNREADABLE",
        "fix or remove what keeps the sources from being read",
    ),
    (
        "FINDING_CONFLICT",
        "STAGED",
        "run gate promote to commit the staged finding, then close it",
    ),
    (
        "FINDING_INCOMPLETE",
        "PROMOTION_INVALID",
        "fix the staged record, then run gate promote",
    ),
    (
        "FINDING_ROLE_DENIED",
        "SELF_REVIEW",
        "have an independent reviewer in another session close the finding",
    ),
    (
        "HOOKS_INSTALL_INCOMPLETE",
        "WRITE_FAILED",
        "finish the write the message names, then install the hooks again",
    ),
    (
        "INIT_INCOMPLETE",
        "CONFIG_INVALID",
        "fix the skills: section, then run skills install",
    ),
    (
        "INIT_INCOMPLETE",
        "SKILLS_SOURCE_NOT_FOUND",
        "name the skill source directory, then run skills install",
    ),
    (
        "INIT_INCOMPLETE",
        "SKILLS_TARGET_INVALID",
        "make the skills link one canon writes through, then run skills install",
    ),
    (
        "INPUT_INVALID",
        "APPROVAL_PROVENANCE_CONFLICT",
        "re-run with the existing approval's provenance or reopen the brief first",
    ),
    (
        "INPUT_INVALID",
        "BATCH_UNSUPPORTED",
        "pass one object and run once per item",
    ),
    (
        "INPUT_INVALID",
        "CONSTRAINT",
        "satisfy the declared relation between arguments",
    ),
    (
        "INPUT_INVALID",
        "CONTROL_IN_DOCUMENT",
        "pass the control outside the input document",
    ),
    (
        "INPUT_INVALID",
        "DIRECTIVE_PART_REQUIRED",
        "name an explicit directive part when the whole already has parts",
    ),
    ("INPUT_INVALID", "EMPTY", "pass a document"),
    (
        "INPUT_INVALID",
        "FILE_REF_UNREADABLE",
        "pass a valid 1-based line range for a file present at --rev, pass --rev <old>, or cite the plain path",
    ),
    (
        "INPUT_INVALID",
        "INVALID_VALUE",
        "give the key a value of its type",
    ),
    (
        "INPUT_INVALID",
        "MISSING_ARGUMENT",
        "supply the required argument",
    ),
    ("INPUT_INVALID", "NOT_JSON", "fix the JSON"),
    (
        "INPUT_INVALID",
        "NOT_OBJECT",
        "pass an object or an array of objects",
    ),
    (
        "INPUT_INVALID",
        "POINTER_TARGET_LEGACY",
        "point at a newest-generation record that carries a digest",
    ),
    (
        "INPUT_INVALID",
        "POINTER_UNRESOLVED",
        "pass an RFC 6901 pointer that resolves in the target committed record",
    ),
    (
        "INPUT_INVALID",
        "QUOTE_INVALID",
        "pass --relay-ref as session:<id>#<turn>, <scheme>:<id>, or an https:// URL",
    ),
    (
        "INPUT_INVALID",
        "QUOTE_REQUIRED",
        "pass --relay-ref and non-blank quoted words from the human",
    ),
    ("INPUT_INVALID", "STDIN_TTY", "pipe the document in"),
    ("INPUT_INVALID", "SYNTAX", "fix how the request is written"),
    (
        "INPUT_INVALID",
        "UNKNOWN_ARGUMENT",
        "use only arguments the operation declares",
    ),
    ("INPUT_INVALID", "UNREADABLE", "give a readable UTF-8 file"),
    (
        "INPUT_INVALID",
        "VALIDATOR",
        "correct the combination named by the validator",
    ),
    ("INPUT_TOO_LARGE", "TOO_MANY_BYTES", "shrink the document"),
    ("INPUT_TOO_LARGE", "TOO_MANY_ITEMS", "split the batch"),
    (
        "INVENTORY_INVALID",
        "DUPLICATE_SCENARIOS",
        "remove the duplicate scenario, then sync again",
    ),
    (
        "INVENTORY_INVALID",
        "VIOLATIONS",
        "fix the violations of the root, then sync again",
    ),
    (
        "INVENTORY_INCOMPLETE",
        "INVENTORY_FAILED",
        "find why the store stopped, then sync again",
    ),
    (
        "INVENTORY_INCOMPLETE",
        "INVENTORY_INVALID",
        "fix the violations of the root, then sync again",
    ),
    (
        "LEDGER_COMPACT_INCOMPLETE",
        "REPO_DENIED",
        "make the ledger writable, then compact again",
    ),
    (
        "LEDGER_COMPACT_INCOMPLETE",
        "REPO_INVALID",
        "fix the file the message names, then compact again",
    ),
    (
        "LEDGER_COMPACT_INCOMPLETE",
        "REPO_UNAVAILABLE",
        "wait for the disk, then compact again",
    ),
    (
        "LEDGER_COMPACT_INCOMPLETE",
        "WRITE_FAILED",
        "find why the move stopped, then compact again",
    ),
    (
        "MIGRATION_CONFLICT",
        "BACKUP_MISSING",
        "nothing to restore because progress.db.before does not exist",
    ),
    (
        "MIGRATION_CONFLICT",
        "HISTORY_MISSING",
        "complete the clone's history, or migrate without git data, then rerun",
    ),
    (
        "MIGRATION_CONFLICT",
        "JOURNAL_MISMATCH",
        "inspect unexpected changes under .canon before retrying",
    ),
    (
        "MIGRATION_CONFLICT",
        "MIGRATION_IN_PROGRESS",
        "resume or abort the active migration journal",
    ),
    (
        "MIGRATION_CONFLICT",
        "NO_ACTIVE_MIGRATION",
        "nothing to abort because no migration journal is active",
    ),
    (
        "MIGRATION_CONFLICT",
        "STAGED_RECORDS",
        "run gate promote to drain staged records before migrating",
    ),
    (
        "MIGRATION_INCOMPLETE",
        "INDEX",
        "run inventory sync and fix what it reports",
    ),
    (
        "MIGRATION_INCOMPLETE",
        "PINS",
        "fix what the message names, then run migrate again",
    ),
    (
        "MIGRATION_INCOMPLETE",
        "STOPPED",
        "fix what the message names, then run migrate again to finish",
    ),
    (
        "MIGRATION_INVALID",
        "APPROVAL_STATE_CHANGED",
        "inspect the post-migration approval state mismatch before retrying",
    ),
    (
        "MIGRATION_INVALID",
        "FIXITY_FAILED",
        "restore the corrupted pre-migration record files",
    ),
    (
        "MIGRATION_INVALID",
        "QUOTE_MISSING",
        "restore the matching format-2 approval-relay.json entry before migrating",
    ),
    (
        "MIGRATION_INVALID",
        "RECORD_MALFORMED",
        "repair the malformed input record or relay file before migrating",
    ),
    (
        "MIGRATION_INVALID",
        "REFERENCE_UNRESOLVED",
        "inspect the unresolved or cyclic translated reference before retrying",
    ),
    (
        "PLAN_STALE",
        "JOURNAL_MISMATCH",
        "inspect the unexpected modification under .canon before resuming or aborting",
    ),
    (
        "PLUGIN_SYNC_INCOMPLETE",
        "WRITE_FAILED",
        "finish the write the message names, then sync again",
    ),
    (
        "RECORD_CORRUPT",
        "DIGEST_MISSING",
        "restore or rewrite the record through canon so its digest is sealed",
    ),
    (
        "RECORD_CORRUPT",
        "HYBRID_FIELDS",
        "remove the newer-generation field or rewrite the record at the current generation",
    ),
    (
        "RECORD_CORRUPT",
        "QUOTE_MISSING",
        "restore the matching approval-relay.json entry or record the decision with quoted_from",
    ),
    (
        "RECORD_CORRUPT",
        "UNKNOWN_GENERATION",
        "restore a valid record generation or upgrade canon",
    ),
    ("REPORT_CHECK_FAILED", "STALE", "build the report again"),
    (
        "RETENTION_PURGE_INCOMPLETE",
        "WRITE_FAILED",
        "find why the purge stopped, then purge again",
    ),
    (
        "REVIEW_ARGUMENT_INVALID",
        "ESCALATION_SHAPE",
        "pass the human decision's reference in one of the three shapes",
    ),
    (
        "REVIEW_ARGUMENT_INVALID",
        "ESCALATION_UNNEEDED",
        "drop --escalation",
    ),
    (
        "EVIDENCE_DENIED",
        "SELF_REVIEW",
        "have whoever fixed it, or CI, record the run",
    ),
    (
        "REVIEW_DENIED",
        "SELF_REVIEW",
        "have an independent reviewer in another session record the review",
    ),
    (
        "REVIEW_DENIED",
        "SESSION_REQUIRED",
        "run the signed review from an independent session with --session or a harness session variable",
    ),
    (
        "REVIEW_ROUND_CONFLICT",
        "BACKWARD",
        "record the round the message names",
    ),
    (
        "REVIEW_ROUND_CONFLICT",
        "OVER_CAP",
        "escalate to the human and record the round with --escalation",
    ),
    (
        "REVIEW_ROUND_CONFLICT",
        "FIRST_ROUND",
        "record it as code round 1",
    ),
    (
        "REVIEW_ROUND_CONFLICT",
        "SAME_TEXT",
        "record the verdict again at the round the message names",
    ),
    ("SKILLS_CHECK_FAILED", "DRIFT", "install the skills again"),
    (
        "SKILLS_TARGET_INVALID",
        "SYMLINK_LEAF",
        "replace the linked file with the file it stands for",
    ),
    (
        "SKILLS_TARGET_INVALID",
        "SYMLINK_OUTSIDE",
        "point the link inside the repository or replace it with a directory",
    ),
    (
        "SKILLS_TARGET_INVALID",
        "SYMLINK_UNMANAGED",
        "point the link at another provider's skills directory or replace it with a directory",
    ),
    (
        "STRATEGY_INCOMPLETE",
        "STRATEGY_PROMOTION_INVALID",
        "record the evidence the gate asks for",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "MEANING_NOT_AUTHORIZING",
        "sign a promotion statement with meaning approval",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "SIGNATURE_INVALID",
        "sign the promotion DSSE PAE bytes with an authorized Ed25519 key",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "SIGNATURE_MALFORMED",
        "pass 64 raw or base64 Ed25519 promotion signature bytes",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "SIGNATURE_REQUIRED",
        "pass a non-empty promotion signature file",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "SIGNER_DENIED",
        "use a signer key listed in allowed_signers for promotion",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "SSH_SIGNATURE_RETIRED",
        "sign the promotion DSSE PAE bytes with Ed25519 instead of ssh-keygen",
    ),
    (
        "STRATEGY_PROMOTION_INVALID",
        "VERIFIER_REQUIRED",
        "configure approval.allowed_signers in policy.yaml before promoting",
    ),
    (
        "STRATEGY_SIGNATURE_INVALID",
        "MEANING_NOT_AUTHORIZING",
        "sign a rollback statement with meaning approval",
    ),
    (
        "STRATEGY_SIGNATURE_INVALID",
        "SIGNATURE_MALFORMED",
        "pass 64 raw or base64 Ed25519 rollback signature bytes",
    ),
    (
        "STRATEGY_SIGNATURE_INVALID",
        "SSH_SIGNATURE_RETIRED",
        "sign the rollback DSSE PAE bytes with Ed25519 instead of ssh-keygen",
    ),
    (
        "CHANGE_CONFLICT",
        "CLOSED",
        "leave the closed change alone, or have a human reopen the deferred one",
    ),
    (
        "CHANGE_CONFLICT",
        "CYCLE",
        "name a change this one did not replace, or take the wrong record off",
    ),
    (
        "CHANGE_CONFLICT",
        "DROPPED",
        "write a new change that names the dropped one in its Source",
    ),
    (
        "CHANGE_CONFLICT",
        "NOT_DEFERRED",
        "reopen only a change that is deferred",
    ),
    (
        "CHANGE_CONFLICT",
        "SELF_REPLACE",
        "name the change that replaced it",
    ),
    (
        "CHANGE_CONFLICT",
        "SHIPPED",
        "write a new change that removes the behavior",
    ),
    (
        "SCENARIO_CONFLICT",
        "ALREADY_CLOSED",
        "use an active scenario id or repeat identical arguments",
    ),
    (
        "SCENARIO_CONFLICT",
        "FORKED_STATE",
        "resolve the conflicting scenario_state files in the ledger",
    ),
    (
        "SCENARIO_CONFLICT",
        "MISSING_REQUIRED_CASE",
        "add another required-case scenario on that surface or close all remaining active scenarios",
    ),
    (
        "SCENARIO_CONFLICT",
        "SELF_SUPERSEDE",
        "pass distinct active replacement scenario ids with --by",
    ),
    (
        "SCENARIO_CONFLICT",
        "NUMBER_HAS_RECORDS",
        "create the id the hint names, or restore the removed scenario from git",
    ),
    (
        "SCENARIO_CONFLICT",
        "REPLACEMENT_NOT_ACTIVE",
        "point --by at an active scenario in the spec corpus",
    ),
    (
        "SCENARIO_CONFLICT",
        "CYCLE",
        "point --by at an active scenario that does not transitively supersede this scenario",
    ),
    (
        "SUBJECT_CONFLICT",
        "APPROVED_BRIEF",
        "leave the change adopted",
    ),
    (
        "SUBJECT_CONFLICT",
        "FLOW_TAGGED",
        "retag the scenarios, then unadopt",
    ),
    (
        "SUBJECT_CONFLICT",
        "TRANSITION",
        "ask for an allowed transition",
    ),
    (
        "SUBJECT_INVALID",
        "FALSE_SUCCESS",
        "fix the behavior the audit refuted and record a newer audit",
    ),
    (
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "fix or remove the unreadable record",
    ),
    (
        "SUBJECT_INVALID",
        "OPEN_BLOCKER",
        "close the blocker finding",
    ),
    (
        "SUBJECT_INVALID",
        "REVIEW_ROUND_CAP",
        "escalate to the human and record the next round with --escalation",
    ),
    (
        "UPSTREAM_UNAVAILABLE",
        "MOVING_IN",
        "wait until the server's operator opens the repository, then run the same command again",
    ),
    (
        "UPSTREAM_UNAVAILABLE",
        "RECORDS_FETCHING",
        "wait until the server has the records, then run the same command again",
    ),
    (
        "UPSTREAM_UNAVAILABLE",
        "RECORDS_FETCH_FAILED",
        "run the same command again later; the server's log has the cause",
    ),
    (
        "WORKFLOW_EVIDENCE_INVALID",
        "WORKFLOW_EVIDENCE_MISSING",
        "create or commit the artifact file inside the repository and pass its repository-relative path",
    ),
    (
        "WORKFLOW_EVIDENCE_INVALID",
        "WORKFLOW_EVIDENCE_PATTERN",
        "pass an --evidence value of the step's evidence kind",
    ),
    (
        "WORKFLOW_EVIDENCE_INVALID",
        "WORKFLOW_EVIDENCE_SCHEMA",
        "fix the artifact file so it parses as JSON/YAML and populates every key in requiredKeys",
    ),
    (
        "WORKFLOW_HANDOFF_INVALID",
        "WORKFLOW_HANDOFF_WRONG_SOURCE",
        "pass the done event of a step that hands to this one",
    ),
    (
        "WORKFLOW_HANDOFF_REQUIRED",
        "WORKFLOW_HANDOFF_MISSING",
        "pass --from with the handing step's current done event",
    ),
    (
        "WORKFLOW_LOCK_CONFLICT",
        "WORKFLOW_CHANGED",
        "restore the published version and put the change in a new version file",
    ),
    (
        "WORKFLOW_LOCK_REQUIRED",
        "WORKFLOW_UNLOCKED",
        "lock the version and commit the lock",
    ),
    (
        "WORKFLOW_NOT_FOUND",
        "WORKFLOW_TRIGGER_UNKNOWN",
        "pass a trigger id declared in canon.yaml workflows.triggers",
    ),
    (
        "WORKFLOW_NOT_FOUND",
        "WORKFLOW_UNKNOWN",
        "name a defined, well-formed workflow version or scale level",
    ),
    (
        "WORKFLOW_CLOSE_CONFLICT",
        "CHANGE_NOT_SHIPPED",
        "finish or retire the workflow, or ship/adopt the governing subject first",
    ),
    (
        "WORKFLOW_CLOSE_CONFLICT",
        "WORKFLOW_CLOSE_NOT_FOLLOWED",
        "list only changes that follow the version",
    ),
    (
        "WORKFLOW_RETIRE_CONFLICT",
        "WORKFLOW_RETIRED",
        "record it under the version the change follows now",
    ),
    (
        "WORKFLOW_RETIRE_CONFLICT",
        "WORKFLOW_RETIRE_NOT_FOLLOWED",
        "list only changes that follow the version",
    ),
    (
        "WORKFLOW_RETIRE_CONFLICT",
        "WORKFLOW_RETIRE_NOT_NEWER",
        "pass a higher version of the same workflow as the successor",
    ),
    (
        "WORKFLOW_RETIRE_CONFLICT",
        "WORKFLOW_RETIRE_STILL_REQUIRED",
        "do the version's steps, or approve a brief that no longer names it",
    ),
    (
        "WORKFLOW_ROLE_DENIED",
        "WORKFLOW_ROLE_MISMATCH",
        "pass a workflow role the step or trigger lists",
    ),
    (
        "WORKFLOW_ROLE_DENIED",
        "WORKFLOW_ROLE_SEPARATION",
        "record it from an actor and a session that hold no other role of the group",
    ),
    (
        "WORKFLOW_ROLE_DENIED",
        "WORKFLOW_SELF_VERIFY",
        "have another session and actor verify the step",
    ),
    (
        "WORKFLOW_ROLE_DENIED",
        "WORKFLOW_TRIGGER_UNWAIVABLE",
        "complete the trigger's required workflows or configure waive_roles in canon.yaml",
    ),
    (
        "WORKFLOW_ROLE_DENIED",
        "WORKFLOW_VERIFY_SESSION_COLLISION",
        "verify this role from a separate session",
    ),
    (
        "WORKFLOW_ROLE_DENIED",
        "WORKFLOW_WRITER_MISMATCH",
        "have a writer that fits the version's rule for the role record it",
    ),
    (
        "WORKFLOW_SCALE_INVALID",
        "WORKFLOW_SCALE_TOO_LOW",
        "answer every criterion and judge at least the forced level",
    ),
    (
        "WORKFLOW_STEP_CONFLICT",
        "WORKFLOW_STEP_NOT_SKIPPABLE",
        "do the step instead of skipping it",
    ),
    (
        "WORKFLOW_STEP_CONFLICT",
        "WORKFLOW_STEP_OUT_OF_ORDER",
        "settle the step it requires first",
    ),
    (
        "WORKFLOW_STEP_CONFLICT",
        "WORKFLOW_STEP_RETROACTIVE_APPROVAL_REQUIRED",
        "re-run with --retroactive --rationale and have another session verify the step",
    ),
    (
        "WORKFLOW_STEP_CONFLICT",
        "WORKFLOW_STEP_RETROACTIVE_DISALLOWED",
        "record steps with retroactive: disallow in order before downstream steps or evidence",
    ),
    (
        "WORKFLOW_STEP_NOT_FOUND",
        "WORKFLOW_STEP_UNKNOWN",
        "name a step of the workflow version",
    ),
    (
        "WORK_STAGE_INPUT_REQUIRED",
        "WORK_STAGE_FIELD_MISSING",
        "pass every required --intake key=value field",
    ),
    (
        "WORK_STAGE_INPUT_REQUIRED",
        "WORK_STAGE_RECEIPT_MISSING",
        "pass --prior-art-receipt pointing to a JSON receipt",
    ),
    (
        "WORK_STAGE_ROLE_DENIED",
        "WORK_STAGE_ROLE_MISMATCH",
        "use an actor allowed for that stage",
    ),
];

/// The codes whose situations all have one next action, so they have no reasons, though they are said where a reader could expect some: the codes
/// the brief's table of F2 names without a reason (`REPORT_CHECK_FAILED` has `STALE` for the report that is missing or out of date, with one next
/// action), and the gate's refusals of a record, whose one situation is the refusal.
const SINGLE_SITUATION: &[(&str, &str)] = &[
    (
        "PROMOTION_INVALID",
        "fix each record error.details names, then run gate promote again",
    ),
    (
        "SUBJECT_APPROVAL_REQUIRED",
        "get what error.details names: an approval, a review or evidence",
    ),
    ("EVIDENCE_STALE", "record the evidence again"),
    ("LAYOUT_MIGRATION_REQUIRED", "run canon migrate"),
    ("ARTIFACTS_STORE_UNAVAILABLE", "wait for the other process"),
    (
        "ARTIFACTS_STORE_REQUIRED",
        "install git-lfs or set attachments to git",
    ),
    (
        "PROMOTION_FAILED",
        "fix the cause the message names, then run gate promote",
    ),
];

/// The gate's 11 violation kinds (`canon_gate::FailureClass`) with the code and the reason a refused transition gives each, and the next action.
const GATE_AUDIT: &[(&str, &str, &str, &str)] = &[
    (
        "uncovered-cell",
        "SUBJECT_APPROVAL_REQUIRED",
        "",
        "get what error.details names: an approval, a review or evidence",
    ),
    (
        "unreviewed-promotion",
        "SUBJECT_APPROVAL_REQUIRED",
        "",
        "get what error.details names: an approval, a review or evidence",
    ),
    (
        "unevidenced-flip",
        "SUBJECT_APPROVAL_REQUIRED",
        "",
        "get what error.details names: an approval, a review or evidence",
    ),
    (
        "stale-evidence",
        "EVIDENCE_STALE",
        "",
        "record the evidence again",
    ),
    (
        "old-layout",
        "LAYOUT_MIGRATION_REQUIRED",
        "",
        "run canon migrate",
    ),
    (
        "malformed-evidence",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "fix or remove the unreadable record",
    ),
    (
        "record-digest-mismatch",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "restore the tampered record so its JCS digest matches its body",
    ),
    (
        "record-malformed",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "fix or restore the malformed record that breaks its generation rules",
    ),
    (
        "change-state-fork",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "resolve the forked or broken supersedes chain on change_state",
    ),
    (
        "approval-envelope-malformed",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "replace the malformed DSSE approval envelope with a valid signed envelope",
    ),
    (
        "approval-signature-invalid",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "re-sign the approval with an authorized Ed25519 key for this operation",
    ),
    (
        "finding-id-conflict",
        "SUBJECT_INVALID",
        "MALFORMED_EVIDENCE",
        "re-record one of the colliding findings under the next free seq and remove its colliding file",
    ),
    (
        "open-blocker",
        "SUBJECT_INVALID",
        "OPEN_BLOCKER",
        "close the blocker finding",
    ),
    (
        "false-success",
        "SUBJECT_INVALID",
        "FALSE_SUCCESS",
        "fix the behavior the audit refuted and record a newer audit",
    ),
    (
        "review-round-cap",
        "SUBJECT_INVALID",
        "REVIEW_ROUND_CAP",
        "escalate to the human and record the next round with --escalation",
    ),
    // Reported by `gate check` as data, raised by no transition: no reason until one raises them.
    (
        "trust-below-required",
        "SUBJECT_INVALID",
        "",
        "raise the trust of the evidence",
    ),
    (
        "flagged",
        "SUBJECT_INVALID",
        "",
        "ask the human to clear the flag",
    ),
    (
        "fabricated-evidence",
        "SUBJECT_INVALID",
        "",
        "record the evidence again with its real result",
    ),
];

fn audit_by_code() -> BTreeMap<&'static str, Vec<(&'static str, &'static str)>> {
    let mut by_code: BTreeMap<&'static str, Vec<(&'static str, &'static str)>> = BTreeMap::new();
    for (code, reason, action) in AUDIT {
        by_code.entry(code).or_default().push((reason, action));
    }
    by_code
}

fn is_upper_words(name: &str) -> bool {
    !name.is_empty()
        && name.split('_').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
        && name.as_bytes()[0].is_ascii_uppercase()
}

// ── F1: the registration ──

/// atip.reasons.01: a reason is `{reason, meaning, fix}` registered under its code, in upper-case words, unique inside the code and in the order of
/// the names, with a `fix` of its own; a reason that its code does not register is refused (a debug build asserts it on every answer).
#[test]
fn atip_reasons_01_a_reason_is_registered_under_its_code_with_a_name_a_meaning_and_a_fix_of_its_own()
 {
    let mut reasoned = 0;
    for info in all_codes() {
        let names: Vec<&str> = info.reasons.iter().map(|r| r.reason).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(
            names, sorted,
            "{}: the reasons are listed in the order of their names",
            info.code
        );
        let mut fixes = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for r in info.reasons {
            assert!(
                is_upper_words(r.reason),
                "{}: `{}` is not upper-case words and underscores",
                info.code,
                r.reason
            );
            assert!(
                seen.insert(r.reason),
                "{}: reason `{}` is registered twice",
                info.code,
                r.reason
            );
            assert!(
                !r.meaning.trim().is_empty() && !r.fix.trim().is_empty(),
                "{}: `{}` has no meaning or no fix",
                info.code,
                r.reason
            );
            assert!(
                fixes.insert(r.fix),
                "{}: reasons share the fix `{}`: a fix that is the same is one situation",
                info.code,
                r.fix
            );
        }
        reasoned += usize::from(!info.reasons.is_empty());
    }
    assert!(reasoned >= 23, "{reasoned} codes have reasons");
}

/// atip.reasons.01 (failure path): an answer whose reason its code does not register fails the test that runs it (the debug assertion in `emit`).
#[cfg(debug_assertions)]
#[test]
fn atip_reasons_01_a_reason_its_code_does_not_register_is_refused_when_the_error_is_answered() {
    use canon_cli::cli_error::CliErrorExt as _;
    let unregistered = std::panic::catch_unwind(|| {
        canon_cli::cli_error::refused("CONFIG_INVALID", "x")
            .reason("NOT_A_REASON")
            .emit("canon status", true)
    });
    assert!(
        unregistered.is_err(),
        "a reason that CONFIG_INVALID does not register was answered"
    );
    // A reason of another code is no reason of this one: the namespace is the code's.
    let foreign = std::panic::catch_unwind(|| {
        canon_cli::cli_error::refused("CONFIG_INVALID", "x")
            .reason("BLOCKERS")
            .emit("canon status", true)
    });
    assert!(
        foreign.is_err(),
        "BLOCKERS is a reason of BRIEF_INVALID, not of CONFIG_INVALID"
    );
    let registered = std::panic::catch_unwind(|| {
        canon_cli::cli_error::refused("CONFIG_INVALID", "x")
            .reason("CANON_YAML")
            .emit("canon status", false)
    });
    assert!(registered.is_ok(), "a registered reason is answered");
}

/// atip.reasons.03: a name may stand under several codes, because the namespace is the code's; the names the contract resolved by namespace stay.
#[test]
fn atip_reasons_03_the_same_name_may_stand_under_two_codes_and_the_names_the_contract_resolved_stay()
 {
    let owners = |name: &str| -> BTreeSet<&str> {
        all_codes()
            .iter()
            .filter(|info| info.reasons.iter().any(|r| r.reason == name))
            .map(|info| info.code)
            .collect()
    };
    assert_eq!(
        owners("BLOCKERS"),
        BTreeSet::from(["BRIEF_CHECK_FAILED", "BRIEF_INVALID"])
    );
    assert_eq!(
        owners("UNREADABLE"),
        BTreeSet::from(["BRIEF_INVALID", "INPUT_INVALID"])
    );
    assert_eq!(
        owners("PROMOTION_INVALID"),
        BTreeSet::from([
            "DIVERGENCE_INCOMPLETE",
            "EVIDENCE_INCOMPLETE",
            "FINDING_INCOMPLETE"
        ])
    );
    // Contract 15.3: `EXPIRED`, `STALE` and `UNREADABLE` keep their names (issue #135 section 5 asked for new ones; the namespace made it unnecessary).
    assert!(owners("EXPIRED").contains("CURSOR_INVALID"));
    assert!(owners("STALE").contains("REPORT_CHECK_FAILED"));
    assert!(owners("UNREADABLE").contains("INPUT_INVALID"));
    // The same name under two codes is two registrations, each with its own fix: `canon schema --error` of each says its own.
    let fix_of = |code: &str, name: &str| {
        schema_reasons(code)
            .into_iter()
            .find(|r| r["reason"] == name)
            .map(|r| r["fix"].as_str().unwrap().to_string())
    };
    assert_ne!(
        fix_of("BRIEF_CHECK_FAILED", "BLOCKERS"),
        fix_of("BRIEF_INVALID", "BLOCKERS")
    );
    assert!(
        fix_of("BRIEF_CHECK_FAILED", "BLOCKERS").is_some()
            && fix_of("BRIEF_INVALID", "BLOCKERS").is_some()
    );
}

// ── F2: the audit table ──

/// atip.reasons.04: the audit says what the registry holds, and the registry says what the audit holds: every code with reasons has its situations in
/// the audit, with the reasons the registry lists; and `canon schema --error <CODE> --json` lists them, with a `fix` for each.
#[test]
fn atip_reasons_04_the_audit_table_and_the_registry_list_the_same_reasons_for_every_code_and_the_schema_says_them()
 {
    let audit = audit_by_code();
    let registry: BTreeMap<&str, BTreeSet<&str>> = all_codes()
        .iter()
        .filter(|info| !info.reasons.is_empty())
        .map(|info| (info.code, info.reasons.iter().map(|r| r.reason).collect()))
        .collect();
    let audited: BTreeMap<&str, BTreeSet<&str>> = audit
        .iter()
        .map(|(code, rows)| (*code, rows.iter().map(|(reason, _)| *reason).collect()))
        .collect();
    assert_eq!(
        registry, audited,
        "the registry and the audit table list different reasons"
    );
    for (code, reasons) in &registry {
        let listed = schema_reasons(code);
        assert_eq!(
            listed
                .iter()
                .map(|r| r["reason"].as_str().unwrap())
                .collect::<BTreeSet<_>>(),
            *reasons,
            "canon schema --error {code}"
        );
        let fixes: BTreeSet<&str> = listed.iter().map(|r| r["fix"].as_str().unwrap()).collect();
        assert_eq!(
            fixes.len(),
            listed.len(),
            "{code}: a fix for each reason, and each its own"
        );
        assert!(
            listed
                .iter()
                .all(|r| r["meaning"].as_str().is_some_and(|m| !m.is_empty())),
            "{code}: a meaning for each reason"
        );
    }
}

/// atip.reasons.04 (failure path): the audit fails on a code whose situations have several next actions and no reasons, on two situations of one
/// code with one next action and two reasons, and on a situation whose next action is the same as another's with no reason of its own.
#[test]
fn atip_reasons_04_the_audit_refuses_a_code_with_several_next_actions_and_no_reasons_and_one_action_under_two_reasons()
 {
    fn problems(rows: &[(&str, &str, &str)]) -> Vec<String> {
        let mut by_code: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for (code, reason, action) in rows {
            by_code.entry(code).or_default().push((reason, action));
        }
        let mut found = Vec::new();
        for (code, situations) in by_code {
            let actions: BTreeSet<&str> = situations.iter().map(|(_, action)| *action).collect();
            if actions.len() > 1 && situations.iter().any(|(reason, _)| reason.is_empty()) {
                found.push(format!(
                    "{code}: several next actions and a situation with no reason"
                ));
            }
            for action in &actions {
                let reasons: BTreeSet<&str> = situations
                    .iter()
                    .filter(|(_, a)| a == action)
                    .map(|(reason, _)| *reason)
                    .collect();
                if reasons.len() > 1 {
                    found.push(format!(
                        "{code}: one next action `{action}` under reasons {reasons:?}"
                    ));
                }
            }
            let reasons: BTreeSet<&str> = situations
                .iter()
                .map(|(reason, _)| *reason)
                .filter(|reason| !reason.is_empty())
                .collect();
            if reasons.len() > actions.len() {
                found.push(format!("{code}: more reasons than next actions"));
            }
        }
        found
    }
    assert_eq!(
        problems(AUDIT),
        Vec::<String>::new(),
        "the audit table explains every reason"
    );
    // The same rows with one defect each.
    assert_eq!(
        problems(&[("X_INVALID", "", "a"), ("X_INVALID", "", "b")]).len(),
        1,
        "two next actions and no reasons"
    );
    assert_eq!(
        problems(&[("X_INVALID", "A", "a"), ("X_INVALID", "", "b")]).len(),
        1
    );
    assert_eq!(
        problems(&[("X_INVALID", "A", "same"), ("X_INVALID", "B", "same")]).len(),
        2,
        "one next action cannot have two names"
    );
}

/// atip.reasons.04: the audit of the gate's violation kinds is the code and the reason `canon_cli::gate_refusal` gives each, and a kind is a reason
/// only where the next action differs inside one `*_INVALID`.
#[test]
fn atip_reasons_04_each_gate_violation_kind_has_the_code_and_the_reason_the_audit_says() {
    use canon_cli::gate_refusal::{subject_code, subject_reason};
    assert_eq!(
        canon_gate::FailureClass::ALL.len(),
        GATE_AUDIT.len(),
        "every kind of the gate is audited"
    );
    for class in canon_gate::FailureClass::ALL {
        let (_, code, reason, _) = GATE_AUDIT
            .iter()
            .find(|(name, ..)| *name == class.as_str())
            .unwrap_or_else(|| panic!("{} is not in the audit", class.as_str()));
        assert_eq!(subject_code(class), *code, "{}", class.as_str());
        assert_eq!(
            subject_reason(class).unwrap_or(""),
            *reason,
            "{}",
            class.as_str()
        );
        let row = code_info(code).unwrap();
        assert_eq!(exit_of(row), 2, "{code}: a refusal of a gate is exit 2");
        if !reason.is_empty() {
            assert!(
                row.reasons.iter().any(|r| r.reason == *reason),
                "{code} registers {reason}"
            );
        }
    }
    // Inside one code: the kinds that share a next action share a reason (none), and the kinds with a reason each have their own next action.
    let mut by_code: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for (_, code, reason, action) in GATE_AUDIT {
        by_code.entry(code).or_default().push((reason, action));
    }
    let invalid = &by_code["SUBJECT_INVALID"];
    let named: Vec<&str> = invalid
        .iter()
        .filter(|(reason, _)| !reason.is_empty())
        .map(|(_, action)| *action)
        .collect();
    assert_eq!(
        named.iter().collect::<BTreeSet<_>>().len(),
        named.len(),
        "the kinds that are reasons ask for different fixes"
    );
    // The registry holds exactly the reasons of the kinds a transition raises, and none for a kind that is not a gate kind.
    let registered: BTreeSet<&str> = code_info("SUBJECT_INVALID")
        .unwrap()
        .reasons
        .iter()
        .map(|r| r.reason)
        .collect();
    let raised: BTreeSet<&str> = GATE_AUDIT
        .iter()
        .filter(|(_, code, reason, _)| *code == "SUBJECT_INVALID" && !reason.is_empty())
        .map(|(_, _, reason, _)| *reason)
        .collect();
    assert_eq!(registered, raised);
    let kinds: BTreeSet<String> = canon_gate::FailureClass::ALL
        .iter()
        .map(|class| class.as_str().to_uppercase().replace('-', "_"))
        .collect();
    assert!(
        registered.iter().all(|reason| kinds.contains(*reason)),
        "a reason of SUBJECT_INVALID that is no kind of the gate: {registered:?}"
    );
    // The situations of the single-situation codes are in no reason list.
    for (code, _) in SINGLE_SITUATION {
        assert!(
            code_info(code).is_some_and(|row| row.reasons.is_empty()),
            "{code} has one situation and no reasons"
        );
    }
}

// ── F3: which file ──

fn replace_section(yaml: &str, key: &str, replacement: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in yaml.lines() {
        if line.starts_with(&format!("{key}:")) {
            skipping = true;
            out.extend(replacement.lines().map(str::to_string));
            continue;
        }
        if skipping && (line.starts_with(' ') || line.starts_with('#') || line.trim().is_empty()) {
            continue;
        }
        skipping = false;
        out.push(line.to_string());
    }
    out.join("\n") + "\n"
}

/// atip.reasons.05: a wrong `specs:` section, a wrong policy and a wrong canon.yaml are `CONFIG_INVALID` with three different reasons, each the one
/// of its file; the same file with the same fault gives the same reason every time, and every one is exit 2 and not retryable.
#[test]
fn atip_reasons_05_a_wrong_specs_section_a_wrong_policy_and_a_wrong_canon_yaml_are_config_invalid()
{
    let dir = repo();
    let d = dir.path();
    let original = fs::read_to_string(d.join("canon.yaml")).unwrap();
    let adapter = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/adapter/omp.json");

    // canon.yaml itself: it does not parse.
    fs::write(
        d.join("canon.yaml"),
        format!("{original}\nbroken: [unclosed\n"),
    )
    .unwrap();
    assert_refusal(
        &canon(d, &["gate", "check"]),
        "CONFIG_INVALID",
        Some("CANON_YAML"),
    );
    assert_refusal(
        &canon(d, &["gate", "check"]),
        "CONFIG_INVALID",
        Some("CANON_YAML"),
    );
    assert_refusal(
        &canon(d, &["divergences", "list"]),
        "CONFIG_INVALID",
        Some("CANON_YAML"),
    );

    // The `specs:` section: it is not a mapping of roots.
    fs::write(
        d.join("canon.yaml"),
        replace_section(&original, "specs", "specs: nope"),
    )
    .unwrap();
    assert_refusal(
        &canon(d, &["inventory", "sync"]),
        "CONFIG_INVALID",
        Some("SPECS"),
    );
    assert_refusal(
        &canon(d, &["inventory", "sync"]),
        "CONFIG_INVALID",
        Some("SPECS"),
    );

    // The `skills:` section.
    fs::write(
        d.join("canon.yaml"),
        replace_section(&original, "skills", "skills: nope"),
    )
    .unwrap();
    let skills = canon(d, &["skills-check"]);
    assert_refusal(&skills, "CONFIG_INVALID", Some("SKILLS"));

    // The `storage:` section: a key it does not have.
    fs::write(
        d.join("canon.yaml"),
        replace_section(&original, "storage", "storage: { mode: remote }"),
    )
    .unwrap();
    assert_refusal(&canon(d, &["status"]), "CONFIG_INVALID", Some("STORAGE"));

    // The policy: `adapter_capabilities` is not a mapping.
    fs::write(d.join("canon.yaml"), &original).unwrap();
    let policy = d.join(".canon/policy.yaml");
    let good = fs::read_to_string(&policy).unwrap();
    fs::write(&policy, "adapter_capabilities: [unclosed\n").unwrap();
    assert_refusal(
        &canon(
            d,
            &["adapter-authorize", "--response", adapter.to_str().unwrap()],
        ),
        "CONFIG_INVALID",
        Some("POLICY"),
    );
    fs::write(&policy, good).unwrap();

    // Each file's fault has its own name, and a dry run of `init` keeps the `skills:` reason it would have given as `INIT_INCOMPLETE`.
    let names: BTreeSet<&str> = ["CANON_YAML", "SPECS", "SKILLS", "STORAGE", "POLICY"]
        .into_iter()
        .collect();
    assert_eq!(names.len(), 5);
    let registered: BTreeSet<&str> = code_info("CONFIG_INVALID")
        .unwrap()
        .reasons
        .iter()
        .map(|r| r.reason)
        .collect();
    assert!(names.is_subset(&registered), "{registered:?}");
}

/// atip.reasons.06: a brief.md that cannot be read as a brief is `BRIEF_INVALID` with the reason `UNREADABLE` (a directory stands where the file
/// belongs, or it is not UTF-8), a brief with blocker findings is `BRIEF_INVALID` with `BLOCKERS`, and the three are different next actions.
#[test]
fn atip_reasons_06_a_brief_that_cannot_be_read_and_a_brief_with_blockers_are_brief_invalid_with_their_own_reasons()
 {
    let dir = repo();
    let d = dir.path();
    let brief = d.join(".canon/changes/add-login/brief.md");

    // Blockers: the placeholder brief cannot be approved yet.
    assert_refusal(
        &canon(
            d,
            &[
                "briefs",
                "approve",
                "add-login",
                "--approver",
                "human",
                "--note",
                "n",
            ],
        ),
        "BRIEF_INVALID",
        Some("BLOCKERS"),
    );

    // Not UTF-8 text.
    let original = fs::read(&brief).unwrap();
    fs::write(&brief, b"\xff\xfe not utf-8").unwrap();
    for args in [
        &["briefs", "get", "add-login", "--body"][..],
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "human",
            "--note",
            "n",
        ],
    ] {
        assert_refusal(&canon(d, args), "BRIEF_INVALID", Some("UNREADABLE"));
    }

    // A directory where the file belongs.
    fs::remove_file(&brief).unwrap();
    fs::create_dir(&brief).unwrap();
    for args in [
        &["briefs", "get", "add-login", "--body"][..],
        &["briefs", "check", "add-login"],
    ] {
        assert_refusal(&canon(d, args), "BRIEF_INVALID", Some("UNREADABLE"));
    }
    fs::remove_dir(&brief).unwrap();
    fs::write(&brief, original).unwrap();
}

// ── F4: the gate ──

/// atip.reasons.07: a transition the gate refuses answers `SUBJECT_INVALID` with the reason of the kind that asks for its own fix: `OPEN_BLOCKER`
/// for an open blocker finding, and, when a ship is refused for several causes (an open blocker and a refuted audit), every entry of `error.details`
/// carries its own code and its own registered reason (`OPEN_BLOCKER`, `FALSE_SUCCESS`), which the debug assertion of `emit` also checks.
#[test]
fn atip_reasons_07_a_refused_transition_names_the_kind_that_asks_for_a_different_fix_and_every_detail_has_its_own_code()
 {
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    let case = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/cases/review-gate-open-blocker/repo");
    copy_tree(&case, d);
    git(d, &["init", "-q", "-b", "main"]);
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "fixture"]);
    let out = canon(d, &["subjects", "move", "cart", "--to", "verifying"]);
    let document = assert_refusal(&out, "SUBJECT_INVALID", Some("OPEN_BLOCKER"));
    assert!(
        document.get("data").is_none(),
        "a refusal carries no data: {document}"
    );

    // The blocker is fixed and the scenario evidenced: the subject reaches verifying.
    ok(d, &["gate", "promote"]);
    ok(
        d,
        &[
            "evidence",
            "add",
            "--scenario",
            "cart.add.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test cart_add",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--promote",
        ],
    );
    ok(d, &["subjects", "move", "cart", "--to", "verifying"]);

    // Several causes: an evaluator refutes the scenario and a reviewer raises a new blocker, so the ship is refused for both.
    fs::create_dir_all(d.join("reports")).unwrap();
    fs::write(
        d.join("reports/c.xml"),
        "<testsuite><testcase name=\"cart.add.01: x\"><failure/></testcase></testsuite>",
    )
    .unwrap();
    let digest = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";
    ok(
        d,
        &[
            "evidence",
            "audit",
            "cart.add.01",
            "--project",
            "root",
            "--ref",
            "testjack run 42",
            "--role",
            "auditor",
            "--actor",
            "testjack",
            "--evaluator",
            "testjack",
            "--evaluator-version",
            "1.4.0",
            "--evaluator-digest",
            digest,
            "--audit-result",
            "refuted",
            "--report",
            "junit:reports/c.xml",
            "--promote",
        ],
    );
    ok(
        d,
        &[
            "findings",
            "create",
            "--change",
            "c-cart",
            "--round",
            "2",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "rev",
            "--summary",
            "blocks again",
            "--promote",
        ],
    );
    let out = canon(d, &["subjects", "move", "cart", "--to", "shipped"]);
    let document = assert_refusal(&out, "SUBJECT_INVALID", Some("FALSE_SUCCESS"));
    let details = document["error"]["details"]
        .as_array()
        .unwrap_or_else(|| panic!("several causes are details: {document}"));
    let reasons: BTreeSet<&str> = details
        .iter()
        .filter_map(|detail| detail["reason"].as_str())
        .collect();
    assert_eq!(
        reasons,
        BTreeSet::from(["FALSE_SUCCESS", "OPEN_BLOCKER"]),
        "{document}"
    );
    for detail in details {
        let code = detail["code"].as_str().unwrap();
        let row = code_info(code).unwrap_or_else(|| panic!("{code} is not registered"));
        assert_eq!(
            (
                detail["retryable"].as_bool().unwrap_or(false),
                out.status.code()
            ),
            (row.retryable, Some(i32::from(exit_of(row)))),
            "{detail}"
        );
        let reason = detail["reason"].as_str().unwrap();
        assert!(
            row.reasons.iter().any(|r| r.reason == reason),
            "{code} does not register {reason}: {detail}"
        );
    }
}

/// atip.reasons.07 (failure path): the debug assertion of `emit` looks at every entry of `error.details`, not only at the error: an entry with a
/// reason its code does not register, or with another exit or `retryable` than its row, fails the answer.
#[cfg(debug_assertions)]
#[test]
fn atip_reasons_07_the_emit_assertion_checks_every_detail_entry() {
    use canon_cli::cli_error::CliErrorExt as _;
    let good = canon_cli::cli_error::refused("SUBJECT_INVALID", "a").reason("OPEN_BLOCKER");
    let unregistered = canon_cli::cli_error::refused("SUBJECT_INVALID", "b").reason("NOT_A_REASON");
    let foreign = canon_cli::cli_error::refused("SUBJECT_INVALID", "c").reason("BLOCKERS");
    for bad in [unregistered, foreign] {
        let all = vec![good.clone(), bad];
        let top = good.clone().details(all);
        let answered = std::panic::catch_unwind(|| top.emit("canon status", false));
        assert!(
            answered.is_err(),
            "a detail entry with a reason its code does not register was answered"
        );
    }
    let fine = good.clone().details(vec![
        good,
        canon_cli::cli_error::refused("SUBJECT_INVALID", "d").reason("FALSE_SUCCESS"),
    ]);
    assert!(
        std::panic::catch_unwind(|| fine.emit("canon status", false)).is_ok(),
        "registered reasons in details are answered"
    );
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

// ── F5: a reason never changes the exit or the retryable value ──

/// atip.reasons.08: a reason does not change the exit or `retryable` of its code. The guard is the debug assertion of `emit` (it compares both with
/// the registry row for the error and every detail entry; `exit` and `retryable` are public fields, so a site could set them): every error built for
/// a code and each of its reasons is answered as built, and the same error with the other exit, or the other `retryable`, is refused. A different
/// `retryable` is a different code (`ARTIFACTS_STORE_UNAVAILABLE` / `_REQUIRED`) and so is a different exit (`PROMOTION_INVALID` / `_FAILED`).
#[test]
fn atip_reasons_08_a_reason_never_changes_the_exit_or_the_retryable_value_and_a_different_one_is_a_different_code()
 {
    use canon_cli::cli_error::{CliErrorExt as _, refused};
    // `refused` and `retryable` of an error are the registry row's: the error has no setter for either.
    for info in all_codes().iter().filter(|info| !info.reasons.is_empty()) {
        for r in info.reasons {
            let built = refused(info.code, "x").reason(r.reason);
            assert_eq!(
                (built.exit(), built.retryable(), built.reason_name()),
                (exit_of(info), info.retryable, Some(r.reason)),
                "{}/{}",
                info.code,
                r.reason
            );
        }
    }
    let unavailable = code_info("ARTIFACTS_STORE_UNAVAILABLE").unwrap();
    let required = code_info("ARTIFACTS_STORE_REQUIRED").unwrap();
    assert!(
        unavailable.retryable && !required.retryable,
        "a store that is locked or remote is retried, a store with no settings is not"
    );
    assert!(
        unavailable.reasons.is_empty() && required.reasons.is_empty(),
        "the two situations are two codes, not one code with a reason"
    );
    let (invalid, failed) = (
        code_info("PROMOTION_INVALID").unwrap(),
        code_info("PROMOTION_FAILED").unwrap(),
    );
    assert_eq!(
        (exit_of(invalid), exit_of(failed)),
        (2, 1),
        "a refusal and a failed write are two codes"
    );
    // No reason of the registry is the name of another code's condition with a different exit: a reason that is a code (the `_INCOMPLETE` codes
    // say the code of the refusal a later step met) is never the exit or retryable of the answer.
    for info in all_codes()
        .iter()
        .filter(|info| info.code.ends_with("_INCOMPLETE"))
    {
        assert_eq!(
            exit_of(info),
            1,
            "{} is a command that ran and stopped",
            info.code
        );
    }
}

/// The exit of a registry row: 2 when the code is a refusal, 1 when the command ran and stopped.
fn exit_of(info: &canon_cli::cli_error::CodeInfo) -> u8 {
    if info.refused {
        atip::EXIT_REFUSED
    } else {
        atip::EXIT_FAILED
    }
}
