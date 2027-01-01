//! The classified sites of this group (see `sites.rs`): evidence, reviews, divergences, findings, dispatch.

use super::sites::{Kind, Site, site};

pub const SITES: &[Site] = &[
    // ---------------------------------------------------------------------------------------- evidence.rs
    site(
        "evidence/mod.rs:fabricated:EVIDENCE_NOTE_INVALID#1",
        Kind::Undeclared(
            "a note that a fabrication-marker scan rejects is refused with exit 1 (gate-red wording), and the contract's validators carry an exit 2 code; ATIP feedback",
        ),
    ),
    // run_add: the checks of `evidence add` and `evidence audit`, in the order they run.
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "evidence add",
            argument: "class",
        },
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_INVALID#2",
        Kind::Domain {
            command: "evidence add",
            argument: "override-reason",
        },
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_INVALID#3",
        Kind::Unreachable(
            "clap's `parse_surface_ref` value parser refuses the same values first, with USAGE (the surface-ref domain and validator)",
        ),
    ),
    site(
        "evidence/args.rs:at:EVIDENCE_ARGUMENT_INVALID#1",
        Kind::Other(
            "the constructor of an argument refusal: each caller states its own check (`audit_of`, `check_all_scenarios_flags`, `approval_binding`)",
        ),
    ),
    site(
        "evidence/args.rs:required:EVIDENCE_ARGUMENT_REQUIRED#1",
        Kind::Other(
            "the constructor of an argument refusal that needs another argument: each caller states its own check",
        ),
    ),
    site(
        "evidence/args.rs:conflict:EVIDENCE_ARGUMENT_CONFLICT#1",
        Kind::Other(
            "the constructor of an argument refusal that contradicts another argument: each caller states its own check",
        ),
    ),
    site(
        "evidence/args.rs:subject_required:EVIDENCE_REQUIRED#1",
        Kind::Other(
            "the constructor of the refusal of a record with no task or scenario: the caller states the check",
        ),
    ),
    site(
        "evidence/argument_checks.rs:check_approval:EVIDENCE_APPROVAL_INVALID#1",
        Kind::Domain {
            command: "evidence add",
            argument: "approver",
        },
    ), // reason MALFORMED: the approver is one trimmed line, the role `human`, the time RFC 3339
    site(
        "evidence/argument_checks.rs:check_approval:EVIDENCE_APPROVAL_REQUIRED#1",
        Kind::Rule {
            command: "evidence add",
            rule: "requires",
            arguments: &["approver", "approval-role", "signature-file", "approval-at"],
        },
    ), // the four go together; the approver one is the rule's first
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#1",
        Kind::Precondition("reads the file system: the detached signature file must exist"),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_REQUIRED#1",
        Kind::Rule {
            command: "evidence add",
            rule: "requires",
            arguments: &["command-result", "summary"],
        },
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_INVALID#4",
        Kind::Domain {
            command: "evidence add",
            argument: "summary",
        },
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_REQUIRED#1",
        Kind::Rule {
            command: "evidence add",
            rule: "atLeastOne",
            arguments: &["task", "scenario"],
        },
    ),
    site(
        "evidence/mod.rs:run_add:INPUT_INVALID#1",
        Kind::Rule {
            command: "evidence add",
            rule: "forbids",
            arguments: &["validation", "verification"],
        },
    ),
    site(
        "evidence/mod.rs:run_add:INPUT_INVALID#2",
        Kind::Rule {
            command: "evidence add",
            rule: "forbids",
            arguments: &["validation", "report"],
        },
    ),
    site(
        "evidence/mod.rs:run_add:INPUT_INVALID#3",
        Kind::Unreachable("evidence add-all does not declare --validation in clap"),
    ),
    site(
        "evidence/mod.rs:run_add:INPUT_INVALID#4",
        Kind::Rule {
            command: "evidence add",
            rule: "requires",
            arguments: &["test-file", "report"],
        },
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_REQUIRED#2",
        Kind::Unreachable(
            "run/evidence.rs resolves `--project` (the only spec root when none is given, a refusal when there are several: a precondition) before `run_add`",
        ),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_ARGUMENT_REQUIRED#3",
        Kind::Rule {
            command: "evidence add",
            rule: "requires",
            arguments: &["report-case", "report"],
        },
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#2",
        Kind::Precondition("reads the file system: the detached signature file must be readable"),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#3",
        Kind::Precondition("reads .canon/policy.yaml: no pinned allowed_signers verifier"),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#4",
        Kind::Precondition("reads .canon/policy.yaml: the approval settings are malformed"),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#5",
        Kind::Precondition("verifies the signature against the policy's allowed_signers (exit 1)"),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#6",
        Kind::Precondition(
            "reads the signature file's bytes and validates Ed25519 DSSE meaning/format",
        ),
    ),
    site(
        "evidence/mod.rs:run_add:EVIDENCE_APPROVAL_INVALID#7",
        Kind::Precondition(
            "verifies Ed25519 DSSE signature against policy-pinned allowed-signers.json",
        ),
    ),
    site(
        "evidence/argument_checks.rs:check_artifact_scopes:EVIDENCE_ARGUMENT_CONFLICT#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &["artifact", "scenario"],
        },
    ),
    site(
        "evidence/argument_checks.rs:check_proof:EVIDENCE_ARGUMENT_REQUIRED#1",
        Kind::Rule {
            command: "evidence add",
            rule: "requires",
            arguments: &["proof", "environment"],
        },
    ),
    site(
        "evidence/argument_checks.rs:check_proof:EVIDENCE_ARGUMENT_INVALID#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &["environment"],
        },
    ),
    site(
        "evidence/argument_checks.rs:check_proof:EVIDENCE_ARGUMENT_INVALID#2",
        Kind::Validator {
            command: "evidence add",
            arguments: &["environment"],
        },
    ),
    site(
        "evidence/argument_checks.rs:check_proof:EVIDENCE_ARGUMENT_CONFLICT#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &["proof", "environment"],
        },
    ),
    site(
        "evidence/argument_checks.rs:validate_formal_check:EVIDENCE_ARGUMENT_CONFLICT#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &[
                "check-kind",
                "validation",
                "check-tool",
                "model-path",
                "check-property",
                "check-theorem",
                "check-samples",
                "check-max-steps",
                "check-seed",
                "check-bound",
                "check-axiom",
                "check-assumption",
                "check-replay-ref",
            ],
        },
    ),
    site(
        "evidence/argument_checks.rs:validate_formal_check:EVIDENCE_ARGUMENT_REQUIRED#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &[
                "check-kind",
                "check-tool",
                "model-path",
                "check-property",
                "check-theorem",
                "check-samples",
                "check-max-steps",
                "check-seed",
                "check-bound",
                "check-axiom",
                "check-assumption",
                "check-replay-ref",
            ],
        },
    ),
    site(
        "evidence/argument_checks.rs:validate_formal_check:EVIDENCE_ARGUMENT_INVALID#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &["model-path"],
        },
    ),
    site(
        "evidence/argument_checks.rs:check_audit:EVIDENCE_ARGUMENT_CONFLICT#1",
        Kind::Validator {
            command: "evidence audit",
            arguments: &["proof", "environment"],
        },
    ),
    site(
        "evidence/add_all.rs:run_add_all:EVIDENCE_ARGUMENT_INVALID#1",
        Kind::Unreachable(
            "the scenario ids come from the indexed scenarios of the spec root, which parsed as scenario ids when they were indexed",
        ),
    ),
    // ------------------------------------------------------------------------------------------ finding/
    site(
        "finding/add.rs:check_add:FINDING_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "findings create",
            argument: "round",
        },
    ),
    site(
        "finding/add.rs:check_add:FINDING_ARGUMENT_INVALID#2",
        Kind::Domain {
            command: "findings create",
            argument: "summary",
        },
    ),
    site(
        "finding/add.rs:check_add:FINDING_ARGUMENT_INVALID#3",
        Kind::Domain {
            command: "findings create",
            argument: "file-ref",
        },
    ),
    site(
        "finding/add.rs:check_add:FINDING_RESOLUTION_REV_CONFLICT#1",
        Kind::Rule {
            command: "findings create",
            rule: "forbids",
            arguments: &["disposition", "resolution-rev"],
        },
    ),
    site(
        "finding/add.rs:check_add:FINDING_ARGUMENT_INVALID#4",
        Kind::Rule {
            command: "findings create",
            rule: "atMostOne",
            arguments: &["introduced-rev", "introduced-unknown"],
        },
    ),
    site(
        "finding/add.rs:check_add:FINDING_INTRODUCED_REQUIRED#1",
        Kind::Validator {
            command: "findings create",
            arguments: &["severity", "introduced-rev", "introduced-unknown"],
        },
    ),
    site(
        "finding/add.rs:check_add:FINDING_ARGUMENT_INVALID#5",
        Kind::Validator {
            command: "findings create",
            arguments: &["escalation"],
        },
    ),
    site(
        "finding/add.rs:run_add:FINDING_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "reads .canon/policy.yaml: `--escalation` lifts only a round past the policy's `max_rounds` (ESCALATION_UNNEEDED)",
        ),
    ),
    site(
        "finding/add.rs:run_add:FINDING_ARGUMENT_INVALID#2",
        Kind::Precondition(
            "reads the rounds in the ledger: under a cap that started later, `--escalation` lifts only a round past the change's own limit (ESCALATION_UNNEEDED)",
        ),
    ),
    site(
        "finding/add.rs:run_add:FINDING_ARGUMENT_INVALID#3",
        Kind::Unreachable(
            "the natural key is built from the change id, round and seq, which the parser and the round/seq domain already hold to the key's grammar",
        ),
    ),
    site(
        "finding/citations.rs:resolve_file_quote:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the file at --rev from git or the working tree to quote the cited line range",
        ),
    ),
    site(
        "finding/citations.rs:resolve_record_pointer:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the target committed record from the repository to resolve the JSON Pointer",
        ),
    ),
    site(
        "finding/citations.rs:resolve_record_pointer:INPUT_INVALID#2",
        Kind::Precondition(
            "reads the target committed record's generation and JSON content to validate and resolve the pointer",
        ),
    ),
    site(
        "finding/close.rs:run_close_as:FINDING_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "findings close",
            argument: "id",
        },
    ),
    site(
        "finding/close.rs:closing_role:FINDING_ARGUMENT_INVALID#1",
        Kind::Precondition("reads the declared role (--as, CANON_ROLE): --role must name it"),
    ),
    site(
        "finding/close.rs:run_close_as:FINDING_RESOLUTION_REV_CONFLICT#1",
        Kind::Rule {
            command: "findings close",
            rule: "forbids",
            arguments: &["disposition", "resolution-rev"],
        },
    ),
    site(
        "finding/close.rs:run_close_as:FINDING_REASON_REQUIRED#1",
        Kind::Rule {
            command: "findings close",
            rule: "requires",
            arguments: &["disposition", "reason"],
        },
    ),
    site(
        "finding/close.rs:run_close_as:FINDING_REASON_REQUIRED#2",
        Kind::Domain {
            command: "findings close",
            argument: "reason",
        },
    ),
    site(
        "finding/close.rs:run_close_as:FINDING_REASON_REQUIRED#3",
        Kind::Domain {
            command: "findings close",
            argument: "reason",
        },
    ),
    // --------------------------------------------------------------------------------------- divergence.rs
    site(
        "divergence.rs:run_accept:DIVERGENCE_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "divergences accept",
            argument: "tracking",
        },
    ),
    site(
        "divergence.rs:not_reviewer:DIVERGENCE_DENIED#1",
        Kind::Validator {
            command: "divergences accept",
            arguments: &["role"],
        },
    ),
    site(
        "divergence.rs:run_accept:DIVERGENCE_ARGUMENT_INVALID#2",
        Kind::Precondition("reads the scenario index: a scenario the index does not know"),
    ),
    site(
        "divergence.rs:run_accept:DIVERGENCE_DENIED#1",
        Kind::Precondition(
            "reads the scenario's latest evidence and the actors and sessions that attested it",
        ),
    ),
    // ------------------------------------------------------------------------------------------ review.rs
    site(
        "review.rs:run_add:REVIEW_ARGUMENT_INVALID#1",
        Kind::Unreachable(
            "clap's `provenance` ArgGroup (exactly one of `--upstream-ref`, `--original-spec-ref`) refuses first; declared as the `exactlyOne` rule",
        ),
    ),
    site(
        "review.rs:run_add:REVIEW_ARGUMENT_INVALID#2",
        Kind::Unreachable(
            "clap's `provenance` ArgGroup refuses the pair first; declared as the `exactlyOne` rule",
        ),
    ),
    site(
        "review.rs:run_add:REVIEW_ARGUMENT_INVALID#3",
        Kind::Precondition(
            "reads the change's brief: a change-level review is for a chore whose brief is in the repository",
        ),
    ),
    site(
        "review_brief.rs:plan_digest_of:INPUT_INVALID#1",
        Kind::Validator {
            command: "reviews brief",
            arguments: &["digest"],
        },
    ),
    site(
        "short.rs:refuse:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the records under `.canon/`: a short number names one of them, and only one",
        ),
    ),
    site(
        "shown.rs:refuse:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the shown notes and the committed versions of the brief: a short `--digest` counts for one of those, and for only one",
        ),
    ),
    site(
        "review_brief.rs:noted_digest:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the notes in the git directory: with no `--digest`, the text `briefs get --body` showed stands, and without one the call asks for the digest",
        ),
    ),
    site(
        "review_brief.rs:run_brief:REVIEW_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "reads .canon/policy.yaml: `--escalation` lifts only a round past the policy's `max_rounds` (ESCALATION_UNNEEDED)",
        ),
    ),
    site(
        "review_brief.rs:check_escalation:REVIEW_ARGUMENT_INVALID#1",
        Kind::Validator {
            command: "reviews brief",
            arguments: &["escalation"],
        },
    ),
    site(
        "review_brief.rs:run_brief:REVIEW_ARGUMENT_INVALID#2",
        Kind::Precondition(
            "reads canon.yaml: `--project` defaults to the only spec root and is required when there are several",
        ),
    ),
    site(
        "review_brief.rs:run_brief:REVIEW_ARGUMENT_INVALID#3",
        Kind::Precondition(
            "reads the rounds in the ledger: under a cap that started later, `--escalation` lifts only a round past the change's own limit (ESCALATION_UNNEEDED)",
        ),
    ),
    site(
        "review_surface.rs:parse_surface_exceptions:INPUT_INVALID#1",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["except", "subjects"],
        },
    ),
    site(
        "review_surface.rs:parse_surface_exceptions:INPUT_INVALID#2",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["except", "subjects"],
        },
    ),
    site(
        "review_surface.rs:parse_surface_exceptions:INPUT_INVALID#3",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["except", "subjects"],
        },
    ),
    site(
        "review_surface.rs:parse_surface_exceptions:INPUT_INVALID#4",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["except", "subjects"],
        },
    ),
    site(
        "review_surface.rs:parse_surface_exceptions:INPUT_INVALID#5",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["except", "subjects"],
        },
    ),
    site(
        "review_surface.rs:validate_surface_inputs:INPUT_INVALID#1",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["verdict", "fidelity"],
        },
    ),
    site(
        "review_surface.rs:validate_surface_inputs:INPUT_INVALID#2",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["verdict", "fidelity", "note"],
        },
    ),
    site(
        "review_surface.rs:validate_surface_inputs:INPUT_INVALID#3",
        Kind::Validator {
            command: "reviews surface",
            arguments: &["verdict", "fidelity", "note"],
        },
    ),
    site(
        "review_surface.rs:run_surface:REVIEW_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "reads canon.yaml: `--project` defaults to the only spec root and is required when there are several",
        ),
    ),
    // ----------------------------------------------------------------------------------------- dispatch/error.rs
    site(
        "dispatch/error.rs:to_cli_error:DISPATCH_ROLE_CONFLICT#1",
        Kind::Validator {
            command: "runs create",
            arguments: &["role", "regime"],
        },
    ),
    site(
        "dispatch/error.rs:to_cli_error:DISPATCH_ARGUMENT_INVALID#1",
        Kind::Rule {
            command: "runs create",
            rule: "requires",
            arguments: &["skill-digest", "skill"],
        },
    ),
    // --------------------------------------------------------------------------------------------- run/
    site(
        "run/evidence.rs:project_for:EVIDENCE_ARGUMENT_REQUIRED#1",
        Kind::Precondition(
            "reads canon.yaml: `--project` defaults to the only spec root and is required when there are several",
        ),
    ),
    site(
        "evidence/argument_checks.rs:check_add:EVIDENCE_ARGUMENT_INVALID#1",
        Kind::Validator {
            command: "evidence add",
            arguments: &["class"],
        },
    ),
    site(
        "run/divergence.rs:project_for:DIVERGENCE_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "reads canon.yaml: `--project` defaults to the only spec root and is required when there are several",
        ),
    ),
    site(
        "run/divergence.rs:run_divergence_add:DIVERGENCE_ARGUMENT_INVALID#1",
        Kind::Rule {
            command: "divergences add",
            rule: "requires",
            arguments: &["state", "reason", "expiry"],
        },
    ),
    site(
        "run/review.rs:run_review:REVIEW_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "reads canon.yaml: `--project` defaults to the only spec root and is required when there are several",
        ),
    ),
    site(
        "run/mod.rs:record_role:INPUT_INVALID#1",
        Kind::Undeclared(
            "the role is the ambient `--as` / CANON_ROLE when `--role` is not given: a check of the environment, not of arguments",
        ),
    ),
    site(
        "workflow/approval_verifier.rs:check_waiver_approval:APPROVAL_INVALID#1",
        Kind::Precondition(
            "reads canon.yaml: trigger `require_approval_ref: true` requires `--approval-ref`",
        ),
    ),
    site(
        "workflow/approval_verifier.rs:check_waiver_approval:APPROVAL_INVALID#2",
        Kind::Precondition(
            "calls the configured approval verifier to verify `--approval-ref`",
        ),
    ),
];
