//! Rows of the commands that record: evidence, reviews, divergences, findings, dispatch.

use super::{Rule, Validator};
use atip::domain::Domain;

use super::{
    ANSWER_RELAYED, CALENDAR, CALENDAR_DATE_TIME, DomainRow, LINE_TEXT, NOT_BLANK, ONE_LINE,
    ROLE_DESCRIPTION, SESSION_ID, SHA256_HEX, Scope, TRIMMED_ONE_LINE, Tables, VIA_DESCRIPTION,
};

/// A risk surface that is not empty, is trimmed and carries no `\n`, `\r` or NUL (the shape every `--surface-ref` has; the
/// `effect:` form and the path rules are the validator's).
const SURFACE_REF: &str = concat!(
    "^",
    not_white_space!(),
    "([^\\n\\r\u{0}]*",
    not_white_space!(),
    ")?$"
);
/// A `--report` is `<junit|cucumber|swift-testing>:<path>` with a path.
const REPORT: &str = "^(junit|cucumber|swift-testing):[^\u{0}]+$";
/// A `--prompt-bundle` is `NAME@VERSION`: a name and a version, neither empty, the version without a second `@`.
const PROMPT_BUNDLE: &str = "^[^@]+@[^@]+$";
/// A runtime label (`--reviewer-provider`, `--reviewer-model`, `--reviewer-harness`): not empty, trimmed, no control character.
const RUNTIME_LABEL: &str = SESSION_ID;

/// `--proof live` records the run on the real server or device and names it.
const PROOF_LIVE_NEEDS_ENVIRONMENT: &str = "`--proof live` needs `--environment`: one line naming the host or device and the build the run was on.";
/// `--environment` is one non-blank line.
const ENVIRONMENT_ONE_LINE: &str = "`--environment` is one non-blank line (no line break), the host or device and the build the run was on.";
/// Only a `live` record names an environment.
const ENVIRONMENT_LIVE_ONLY: &str = "`--environment` belongs to `--proof live` only; a `package` (the default) or `stack` record takes none.";
/// An audit re-checks one scenario and proves no level.
const AUDIT_PROVES_NO_LEVEL: &str = "`evidence audit` takes neither `--proof` nor `--environment`: an audit re-checks one scenario and proves no level; record where a run happened with `evidence add --proof`.";

/// The message the commands that take `--approver` give for a partial approval.
const APPROVAL_TOGETHER: &str = "The four approval options (`--approver`, `--approval-role`, `--signature-file`, `--approval-at`) go together: giving one needs the other three.";

pub(crate) static TABLES: Tables = Tables {
    rules: &[
        ("divergences accept", &[Rule::requires("approver", &["relayed-via"]), Rule::requires("note", &["relayed-via"]), Rule::requires("relay-ref", &["relayed-via"])]),
        ("divergences add", &[Rule::requires_in("state", &["deferred"], &["reason", "expiry"]).code("DIVERGENCE_ARGUMENT_INVALID").help("A deferred divergence records why it is deferred and when the deferral lapses.")]),
        (
            "evidence add",
            &[
                Rule::at_least_one(&["class", "report"]),
                Rule::at_least_one(&["ref", "report"]),
                Rule::at_least_one(&["task", "scenario"]).code("EVIDENCE_REQUIRED").help("A record needs a coverage subject: a task or a scenario (one record per scenario of a report is `evidence add-all`)."),
                Rule::forbids("validation", &["verification", "report"]).help("A validation record carries no --verification and no --report; use --artifact to bind files."),
                Rule::requires("report-case", &["report"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("--report-case names a case of a --report."),
                Rule::requires("test-file", &["report"]).help("--test-file names the source test file of a --report."),
                Rule::requires("command-result", &["summary"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("The captured output backs a --summary."),
                Rule::requires_in("proof", &["live"], &["environment"]).code("EVIDENCE_ARGUMENT_REQUIRED").help(PROOF_LIVE_NEEDS_ENVIRONMENT),
                Rule::requires("check-samples", &["check-kind"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("--check-samples requires `--check-kind simulation`."),
                Rule::requires("check-max-steps", &["check-kind"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("--check-max-steps requires `--check-kind simulation`."),
                Rule::requires("approver", &["approval-role", "signature-file", "approval-at"]).code("EVIDENCE_APPROVAL_REQUIRED").help(APPROVAL_TOGETHER),
                Rule::requires("approval-role", &["approver", "signature-file", "approval-at"]).code("EVIDENCE_APPROVAL_REQUIRED").help(APPROVAL_TOGETHER),
                Rule::requires("signature-file", &["approver", "approval-role", "approval-at"]).code("EVIDENCE_APPROVAL_REQUIRED").help(APPROVAL_TOGETHER),
                Rule::requires("approval-at", &["approver", "approval-role", "signature-file"]).code("EVIDENCE_APPROVAL_REQUIRED").help(APPROVAL_TOGETHER),
            ],
        ),
        (
            "ci-runs add",
            &[Rule::forbids("from-ci", &["rev"])
                .code("EVIDENCE_ARGUMENT_CONFLICT")
                .help("--from-ci records the CI commit (GITHUB_SHA) and forbids --rev.")],
        ),
        (
            "evidence add-all",
            &[
                Rule::requires("from-ci", &["ref"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("--from-ci records the whole suite: it needs an explicit --ref, the command line that ran it."),
                Rule::forbids("from-ci", &["rev", "verification"])
                    .code("EVIDENCE_ARGUMENT_CONFLICT")
                    .help("--from-ci records the work tree the tests ran in and the verdicts of the report's own cases."),
                Rule::requires("command-result", &["summary"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("The captured output backs a --summary."),
                Rule::requires_in("proof", &["live"], &["environment"]).code("EVIDENCE_ARGUMENT_REQUIRED").help(PROOF_LIVE_NEEDS_ENVIRONMENT),
            ],
        ),
        (
            "evidence audit",
            &[
                Rule::requires("report-case", &["report"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("--report-case names a case of a --report."),
                Rule::requires("command-result", &["summary"]).code("EVIDENCE_ARGUMENT_REQUIRED").help("The captured output backs a --summary."),
            ],
        ),
        ("evidence approval-payload", &[Rule::at_least_one(&["task", "scenario"]).code("EVIDENCE_REQUIRED").help("An approval is for a task or a scenario.")]),
        (
            "findings create",
            &[
                Rule::at_most_one(&["introduced-rev", "introduced-unknown"]).code("FINDING_ARGUMENT_INVALID").help("A finding names the commit that introduced the defect or says it is not known, never both."),
                Rule::requires("resolution-rev", &["disposition"]).code("FINDING_RESOLUTION_REV_CONFLICT").help("Only a `fixed` finding was closed by a commit."),
                Rule::forbids_in("disposition", &["open", "rejected", "deferred"], &["resolution-rev"]).code("FINDING_RESOLUTION_REV_CONFLICT").help("Only a `fixed` finding was closed by a commit."),
            ],
        ),
        (
            "findings close",
            &[
                Rule::requires_in("disposition", &["rejected", "deferred"], &["reason"]).code("FINDING_REASON_REQUIRED").help("A rejected or deferred finding records why."),
                Rule::forbids_in("disposition", &["rejected", "deferred"], &["resolution-rev"]).code("FINDING_RESOLUTION_REV_CONFLICT").help("Only a `fixed` finding was closed by a commit."),
            ],
        ),
        ("runs create", &[Rule::requires("skill-digest", &["skill"]).code("DISPATCH_ARGUMENT_INVALID").help("A skill digest is the digest of a named skill.")]),
        (
            "workflows done",
            &[
                Rule::requires("retroactive", &["rationale"]).help("Recording a step retroactively requires --rationale explaining why."),
                Rule::requires("rationale", &["retroactive"]).help("--rationale on `workflows done` is only allowed with --retroactive."),
            ],
        ),
    ],
    validators: &[
        (
            "divergences add",
            &[Validator {
                arguments: &["expiry"],
                code: "INPUT_INVALID",
                description: CALENDAR,
                rejects: &["canon divergences add auth.login.01 --actor alice --role reviewer --expiry 2026-02-30"],
            }],
        ),
        (
            "divergences defer",
            &[Validator {
                arguments: &["expiry"],
                code: "INPUT_INVALID",
                description: CALENDAR,
                rejects: &["canon divergences defer auth.login.01 --actor alice --reason \"waiting on the vendor\" --expiry 2026-02-30 --role reviewer"],
            }],
        ),
        (
            "divergences accept",
            &[
                Validator {
                    arguments: &["expiry"],
                    code: "INPUT_INVALID",
                    description: CALENDAR,
                    rejects: &["canon divergences accept auth.login.01 --actor alice --reason \"the engine drops the event\" --tracking https://example.com/engine/issues/118 --expiry 2026-02-30 --role reviewer"],
                },
                Validator {
                    arguments: &["role"],
                    code: "DIVERGENCE_DENIED",
                    description: "`--role`, when given, names the reviewer step: only a reviewer step accepts a divergence (a role that is only declared with `--as` is judged after the repository is read).",
                    rejects: &["canon divergences accept auth.login.01 --actor alice --reason \"the engine drops the event\" --tracking https://example.com/engine/issues/118 --role implementer"],
                },
                Validator {
                    arguments: &["relayed-via", "as"],
                    code: "INPUT_INVALID",
                    description: ROLE_DESCRIPTION,
                    rejects: &["canon divergences accept auth.login.01 --actor alice --reason \"the engine drops the event\" --tracking https://example.com/engine/issues/118 --role reviewer --relayed-via ask --approver alice --note ok"],
                },
                Validator {
                    arguments: &["relayed-via"],
                    code: "INPUT_INVALID",
                    description: VIA_DESCRIPTION,
                    rejects: &["canon divergences accept auth.login.01 --actor alice --reason \"the engine drops the event\" --tracking https://example.com/engine/issues/118 --role reviewer --relayed-via \"a b\" --as implementer --approver alice --note ok"],
                },
                Validator {
                    arguments: &["relayed-via", "approver", "note"],
                    code: "INPUT_INVALID",
                    description: ANSWER_RELAYED,
                    rejects: &["canon divergences accept auth.login.01 --actor alice --reason \"the engine drops the event\" --tracking https://example.com/engine/issues/118 --role reviewer --relayed-via ask --as implementer --approver alice --note \" \""],
                },
            ],
        ),
        (
            "divergences list",
            &[Validator { arguments: &["as-of"], code: "INPUT_INVALID", description: CALENDAR, rejects: &["canon divergences list --as-of 2026-02-30"] }],
        ),
        (
            "evidence add",
            &[
                Validator {
                    arguments: &["approval-at"],
                    code: "INPUT_INVALID",
                    description: CALENDAR_DATE_TIME,
                    rejects: &["canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --approver alice --approval-role human --signature-file approval.sig --approval-at 2026-02-30T10:00:00Z"],
                },
                Validator {
                    arguments: &["surface-ref"],
                    code: "INPUT_INVALID",
                    description: "A risk surface is `effect:<kebab-slug>` (lowercase letters and digits in hyphen-separated parts) or a repository-relative path: not absolute and with no `..` component.",
                    rejects: &[
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --surface-ref /etc/passwd",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --surface-ref ../outside",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --surface-ref effect:Bad",
                    ],
                },
                Validator {
                    arguments: &["class"],
                    code: "EVIDENCE_ARGUMENT_INVALID",
                    description: "`--class audit` is refused: an external evaluator's re-audit is `canon evidence audit`.",
                    rejects: &["canon evidence add --scenario auth.login.01 --class audit --ref \"npm test\" --role implementer"],
                },
                Validator {
                    arguments: &["artifact", "scenario"],
                    code: "EVIDENCE_ARGUMENT_CONFLICT",
                    description: "An `--artifact` binds to one record: a scoped `--artifact <scenario-id>=<path>` must name the record's own `--scenario`. The part before the first `=` is a scope only when it is shaped like a scenario id.",
                    rejects: &["canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --artifact auth.login.02=shot.png"],
                },
                Validator {
                    arguments: &["environment"],
                    code: "EVIDENCE_ARGUMENT_INVALID",
                    description: ENVIRONMENT_ONE_LINE,
                    rejects: &["canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --proof live --environment \" \""],
                },
                Validator {
                    arguments: &["proof", "environment"],
                    code: "EVIDENCE_ARGUMENT_CONFLICT",
                    description: ENVIRONMENT_LIVE_ONLY,
                    rejects: &["canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --proof stack --environment \"gift-amd64b\"", "canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer --environment \"gift-amd64b\""],
                },
                Validator {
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
                    code: "EVIDENCE_ARGUMENT_CONFLICT",
                    description: "A formal check applies to verification evidence (not `--validation`), `--check-kind test` takes no formal options, and each formal kind accepts only its own option family.",
                    rejects: &[
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --validation faithful --check-kind test",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind test --check-tool quint",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind simulation --check-tool quint --model-path specs/m.qnt --check-property inv --check-theorem thm",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"apalache check\" --role implementer --check-kind model-check --check-tool apalache --model-path specs/m.qnt --check-property inv --check-samples 10",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"lake build\" --role implementer --check-kind proof --check-tool lean4 --model-path proofs/m.lean --check-theorem thm --check-property inv",
                    ],
                },
                Validator {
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
                    code: "EVIDENCE_ARGUMENT_REQUIRED",
                    description: "Formal check options require `--check-kind`; `simulation` and `model-check` require `--check-tool`, `--model-path` and `--check-property`; `proof` requires `--check-tool`, `--model-path` and `--check-theorem`.",
                    rejects: &[
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-tool quint",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind simulation --model-path specs/m.qnt --check-property inv",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind simulation --check-tool quint --check-property inv",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"apalache check\" --role implementer --check-kind model-check --check-tool apalache --model-path specs/m.qnt",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"lake build\" --role implementer --check-kind proof --check-tool lean4 --model-path proofs/m.lean",
                    ],
                },
                Validator {
                    arguments: &["model-path"],
                    code: "EVIDENCE_ARGUMENT_INVALID",
                    description: "`--model-path` must be a normalized repository-relative `/`-separated path inside the repository (no leading `/`, `.` or `..` segments, or backslashes).",
                    rejects: &[
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind simulation --check-tool quint --model-path ../outside.qnt --check-property inv",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind simulation --check-tool quint --model-path /etc/passwd --check-property inv",
                        "canon evidence add --scenario auth.login.01 --class test-run --ref \"quint run\" --role implementer --check-kind simulation --check-tool quint --model-path specs/./m.qnt --check-property inv",
                    ],
                },
            ],
        ),
        (
            "evidence add-all",
            &[
                Validator {
                    arguments: &["artifact"],
                    code: "EVIDENCE_ARGUMENT_CONFLICT",
                    description: "An `--artifact` binds to one record, so every `--artifact` of a batch is scoped, `<scenario-id>=<path>` (a bare path would bind to every record of the batch). The part before the first `=` is a scope only when it is shaped like a scenario id.",
                    rejects: &["canon evidence add-all --report junit:report.xml --role implementer --artifact shot.png"],
                },
                Validator {
                    arguments: &["environment"],
                    code: "EVIDENCE_ARGUMENT_INVALID",
                    description: ENVIRONMENT_ONE_LINE,
                    rejects: &["canon evidence add-all --report junit:report.xml --role implementer --proof live --environment \" \""],
                },
                Validator {
                    arguments: &["proof", "environment"],
                    code: "EVIDENCE_ARGUMENT_CONFLICT",
                    description: ENVIRONMENT_LIVE_ONLY,
                    rejects: &["canon evidence add-all --report junit:report.xml --role implementer --proof stack --environment \"gift-amd64b\"", "canon evidence add-all --report junit:report.xml --role implementer --environment \"gift-amd64b\""],
                },
            ],
        ),
        (
            "evidence audit",
            &[
                Validator {
                arguments: &["artifact", "scenario"],
                code: "EVIDENCE_ARGUMENT_CONFLICT",
                description: "An `--artifact` binds to one record: a scoped `--artifact <scenario-id>=<path>` must name the audited scenario. The part before the first `=` is a scope only when it is shaped like a scenario id.",
                rejects: &["canon evidence audit auth.login.01 --ref audit-report.json --evaluator eval-1 --evaluator-version 2.1 --evaluator-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --audit-result confirmed --role implementer --artifact auth.login.02=shot.png"],
            },
                Validator {
                    arguments: &["proof", "environment"],
                    code: "EVIDENCE_ARGUMENT_CONFLICT",
                    description: AUDIT_PROVES_NO_LEVEL,
                    rejects: &["canon evidence audit auth.login.01 --ref audit-report.json --evaluator eval-1 --evaluator-version 2.1 --evaluator-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --audit-result confirmed --role implementer --proof live", "canon evidence audit auth.login.01 --ref audit-report.json --evaluator eval-1 --evaluator-version 2.1 --evaluator-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --audit-result confirmed --role implementer --environment \"gift-amd64b\""],
                },
            ],
        ),
        (
            "evidence approval-payload",
            &[
                Validator {
                    arguments: &["approval-at"],
                    code: "INPUT_INVALID",
                    description: CALENDAR_DATE_TIME,
                    rejects: &["canon evidence approval-payload --scenario auth.login.01 --project root --approver alice --approval-at 2026-02-30T10:00:00Z"],
                },
                Validator {
                    arguments: &["surface-ref"],
                    code: "INPUT_INVALID",
                    description: "A risk surface is `effect:<kebab-slug>` (lowercase letters and digits in hyphen-separated parts) or a repository-relative path: not absolute and with no `..` component.",
                    rejects: &[
                        "canon evidence approval-payload --scenario auth.login.01 --project root --approver alice --approval-at 2030-01-01T00:00:00Z --surface-ref /etc/passwd",
                        "canon evidence approval-payload --scenario auth.login.01 --project root --approver alice --approval-at 2030-01-01T00:00:00Z --surface-ref ../outside",
                        "canon evidence approval-payload --scenario auth.login.01 --project root --approver alice --approval-at 2030-01-01T00:00:00Z --surface-ref effect:Bad",
                    ],
                },
            ],
        ),
        (
            "findings create",
            &[
                Validator {
                    arguments: &["severity", "introduced-rev", "introduced-unknown"],
                    code: "FINDING_INTRODUCED_REQUIRED",
                    description: "A new `blocker` or `should-fix` finding needs `--introduced-rev` (the commit that introduced the defect) or `--introduced-unknown` (it is not known); a `note` needs neither.",
                    rejects: &["canon findings create --change add-login --round 1 --seq 2 --severity blocker --actor alice --summary \"Token is logged\""],
                },
                Validator {
                    arguments: &["introduced-rev"],
                    code: "INPUT_INVALID",
                    description: "`--introduced-rev` names the commit that introduced the defect: the value `self` is refused (to record a defect found in one's own work, set `--actor`).",
                    rejects: &["canon findings create --change add-login --round 1 --seq 2 --severity note --actor alice --summary \"Token is logged\" --introduced-rev self"],
                },
                Validator {
                    arguments: &["escalation"],
                    code: "FINDING_ARGUMENT_INVALID",
                    description: "`--escalation` names the human's decision an over-cap round rests on: one line, the decision ticket `GT-<number>` (`gt-` is recorded as `GT-`), `MEM-<id>` or an `https://` URL (reason `ESCALATION_SHAPE`); whether it lifts the round reads the policy's `max_rounds` (`ESCALATION_UNNEEDED`).",
                    rejects: &["canon findings create --change add-login --round 4 --seq 1 --severity note --actor alice --summary \"Token is logged\" --escalation x", "canon findings create --change add-login --round 4 --seq 1 --severity note --actor alice --summary \"Token is logged\" --escalation \"guillotine#\""],
                },
            ],
        ),
        (
            "reviews surface",
            &[
                Validator {
                    arguments: &["verdict", "fidelity"],
                    code: "INPUT_INVALID",
                    description: "`--verdict pass` cannot be paired with `--fidelity not-shown`: a surface that was not shown cannot pass review.",
                    rejects: &["canon reviews surface login --subjects alpha --verdict pass --fidelity not-shown --actor alice --note \"could not launch\""],
                },
                Validator {
                    arguments: &["verdict", "fidelity", "note"],
                    code: "INPUT_INVALID",
                    description: "`--note` is one non-blank line and is required when `--verdict` is `reject` or `--fidelity` is not `shown`.",
                    rejects: &[
                        "canon reviews surface login --subjects alpha --verdict reject --fidelity shown --actor alice",
                        "canon reviews surface login --subjects alpha --verdict pass --fidelity partly --actor alice",
                        "canon reviews surface login --subjects alpha --verdict pass --fidelity shown --actor alice --note \" \"",
                    ],
                },
                Validator {
                    arguments: &["except", "subjects"],
                    code: "INPUT_INVALID",
                    description: "Each `--except` entry is `<subject-id>=<pass|reject>` naming a subject present in `--subjects` at most once.",
                    rejects: &[
                        "canon reviews surface login --subjects alpha --verdict pass --fidelity shown --actor alice --except bad",
                        "canon reviews surface login --subjects alpha --verdict pass --fidelity shown --actor alice --except beta=reject",
                    ],
                },
            ],
        ),
        (
            "runs create",
            &[Validator {
                arguments: &["role", "regime"],
                code: "DISPATCH_ROLE_CONFLICT",
                description: "`--role` must equal the first segment of `--regime` (`<role>/<repo>/<area>/<hash>`).",
                rejects: &["canon runs create --regime implementer/my-repo/api/abcdef012345 --role reviewer"],
            }],
        ),
    ],
    domains: &[
        // evidence add / audit: the checks run_add makes on the strings it records.
        DomainRow::new(Scope::Arguments(&["evidence add", "evidence add-all"], "class"), Domain::matching(NOT_BLANK)).inside(&["test-run", " a "]).outside(&["", " ", "\t"]),
        DomainRow::new(Scope::Arguments(&["evidence add", "evidence add-all", "evidence audit"], "ref"), Domain::matching(NOT_BLANK)).inside(&["npm test", " a "]).outside(&["", " ", "\t"]),
        DomainRow::new(Scope::Arguments(&["evidence audit"], "evaluator"), Domain::matching(TRIMMED_ONE_LINE)).inside(&["eval-1", "a b"]).outside(&["", " a", "a ", "a\nb"]),
        DomainRow::new(Scope::Arguments(&["evidence audit"], "evaluator-version"), Domain::matching(TRIMMED_ONE_LINE)).inside(&["2.1", "a b"]).outside(&["", " 1", "1 ", "1\n2"]),
        DomainRow::new(Scope::Arguments(&["evidence audit"], "evaluator-digest"), Domain::matching(SHA256_HEX))
            .inside(&["0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"])
            .outside(&["", "0123456789abcdef", "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0"]),
        DomainRow::new(Scope::Arguments(&["evidence add", "evidence add-all", "evidence approval-payload"], "surface-ref"), Domain::matching(SURFACE_REF)).inside(&["src/lib.rs", "effect:payments", "a b"]).outside(&["", " a", "a ", "a\nb", "a\rb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-tool"), Domain::matching(LINE_TEXT)).inside(&["quint", " lean4 "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-property"), Domain::matching(LINE_TEXT)).inside(&["noDoubleSpend", " inv "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-theorem"), Domain::matching(LINE_TEXT)).inside(&["Safety.holds", " thm "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-seed"), Domain::matching(LINE_TEXT)).inside(&["0x1a2b", " 42 "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-bound"), Domain::matching(LINE_TEXT)).inside(&["depth=10", " k=5 "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-axiom"), Domain::matching(LINE_TEXT)).inside(&["propext", " Quot.sound "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-assumption"), Domain::matching(LINE_TEXT)).inside(&["clock-skew<1s", " bounded-retries "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-replay-ref"), Domain::matching(LINE_TEXT)).inside(&["tests/replay.rs#case1", " ref "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-samples"), Domain::at_least(1)),
        DomainRow::new(Scope::Arguments(&["evidence add"], "check-max-steps"), Domain::at_least(1)),
        DomainRow::new(Scope::Arguments(&["ci-runs add", "evidence add", "evidence add-all", "evidence audit"], "report"), Domain::matching(REPORT)).inside(&["junit:r.xml", "cucumber:r.json", "swift-testing:e.jsonl", "junit:a:b"]).outside(&["r.xml", "junit:", "mocha:r.xml", ":r.xml", "JUnit:r.xml"]),
        // review: the runtime labels clap's value parser reads.
        DomainRow::new(Scope::Arguments(&["reviews surface"], "surface"), Domain::matching(super::KEBAB)).inside(&["login", "checkout-sheet"]).outside(&["", "Login", "-a", "a--b", "a_b"]),
        DomainRow::new(Scope::Arguments(&["reviews scenario", "reviews change", "reviews brief", "reviews surface"], "reviewer-provider"), Domain::matching(RUNTIME_LABEL)).inside(&["anthropic", "a b"]).outside(&["", " a", "a ", "a\tb", "a\nb"]),
        DomainRow::new(Scope::Arguments(&["reviews scenario", "reviews change", "reviews brief", "reviews surface"], "reviewer-model"), Domain::matching(RUNTIME_LABEL)).inside(&["claude-sonnet-5", "a b"]).outside(&["", " a", "a ", "a\tb", "a\nb"]),
        DomainRow::new(Scope::Arguments(&["reviews scenario", "reviews change", "reviews brief", "reviews surface"], "reviewer-harness"), Domain::matching(RUNTIME_LABEL)).inside(&["omp", "a b"]).outside(&["", " a", "a ", "a\tb", "a\nb"]),
        // divergences accept.
        DomainRow::new(Scope::Arguments(&["divergences accept"], "tracking"), Domain::matching(NOT_BLANK)).inside(&["https://example.com/issues/1", " a "]).outside(&["", " ", "\t"]),
        // findings create / close.
        DomainRow::new(Scope::Arguments(&["findings create"], "round"), Domain::at_least(1)),
        DomainRow::new(Scope::Arguments(&["findings create"], "seq"), Domain::at_least(1)),
        DomainRow::new(Scope::Arguments(&["findings create"], "file-ref"), Domain::matching(ONE_LINE)).inside(&["src/main.rs:120-134", ""]).outside(&["a\nb", "a\u{85}b"]),
        DomainRow::new(Scope::Arguments(&["findings create"], "repro-cmd"), Domain::matching(LINE_TEXT)).inside(&["cargo test -p canon-model", " cmd "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["findings create"], "observed"), Domain::matching(LINE_TEXT)).inside(&["exit 101: failed", " obs "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["findings create"], "expected-outcome"), Domain::matching(LINE_TEXT)).inside(&["exit 0: passed", " exp "]).outside(&["", " ", "\t", "a\nb", "a\tb"]),
        DomainRow::new(Scope::Arguments(&["findings create"], "introduced-rev"), Domain::matching(NOT_BLANK)).inside(&["HEAD~1", " a "]).outside(&["", " ", "\t"]),
        // runs create.
        DomainRow::new(Scope::Arguments(&["runs create"], "prompt-bundle"), Domain::matching(PROMPT_BUNDLE)).inside(&["bundle@1", "a@b.c"]).outside(&["bundle", "@1", "bundle@", "a@b@c", ""]),
        // workflows skip / done --retroactive / waive / unwaive / retire / close: a rationale is non-blank.
        DomainRow::new(Scope::Arguments(&["workflows done", "workflows skip", "workflows waive", "workflows unwaive", "workflows retire", "workflows close"], "rationale"), Domain::matching(NOT_BLANK)).inside(&["no UI in this change", " a "]).outside(&["", " ", "\t"]),
    ],
};
