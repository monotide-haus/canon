//! The one error contract every `canon` command speaks (0.20 D3, 0.28 D3).
//!
//! A refusal or an operational failure is a [`CliError`], the `atip` crate's error (ATIP-0002 1.1): a stable
//! SCREAMING_SNAKE `code` (the thing a caller branches on), a `message`, whether the command `refused` before it
//! started, whether a retry can succeed, and the optional `reason`, `field` (a JSON Pointer into the input
//! document), `expected`, `received`, `suggestions`, `hint` (an object, ATIP-0021 2.1) and `details`. The error
//! value, its builder, the redaction of `received`, the row type [`CodeInfo`] and the exit constants are the
//! crate's; this module keeps canon's side of the contract: the table of rows ([`all_codes`]), the constructors
//! that read it ([`refused`], [`failed`]) and the rendering that needs canon's envelope ([`CliErrorExt`]).
//!
//! `refused` and `retryable` are not chosen at the site that builds the error: they come from the code's row in
//! the registry ([`all_codes`]), and a row's `refused` and `retryable` come from the condition its name ends in
//! (ATIP-0002 2.2), so one code has one exit everywhere. Nothing overrides it at a call site: a situation that
//! needs another exit needs another code. [`CliErrorExt::emit`] is the single rendering path:
//!
//! - text mode, on stderr: `canon: <CODE>: <message>`, then indented `field:`, `expected:`, `suggestions:` and
//!   `hint:` lines for the members the error has;
//! - JSON mode, on stdout and nothing on stderr: the failure envelope `{"ok":false,"error":{…},"meta":{…}}`
//!   ([`crate::json_out`]); a member with no value is absent.
//!
//! Exit codes (ATIP-0011 1.1): `0` ok; `1` the command ran and its answer is negative or incomplete
//! (`refused: false`: a finding, a failed check, a failure after the work began, an internal error,
//! [`EXIT_FAILED`]); `2` the command refused to run (`refused: true`: an argument the input breaks,
//! `CONFIG_REQUIRED`, an id or file that does not exist, unreadable input, a target that cannot be written,
//! [`EXIT_REFUSED`]).
//!
//! [`all_codes`] is the registry of every code with its meaning, `refused`, retryability and `verdict`, and the
//! reasons registered under it; a test keeps it in step with the codes the sources construct. [`all_warnings`] is
//! the registry of the codes said as warnings (`meta.warnings`); a code that is both is in both, with the same
//! meaning (spec 7.5.3).
//!
//! The methods of [`CliErrorExt`] are called as methods of [`CliError`]; a file that renders an error imports the
//! trait (`CliErrorExt as _` when it does not name it).

use serde_json::Value;

pub use atip::{CodeInfo, Condition, EXIT_FAILED, EXIT_REFUSED, Hint, ReasonInfo, WarningInfo};

/// canon's error is the `atip` crate's error object.
pub use atip::Error as CliError;

use crate::json_out::Report;

/// The row of `code` in canon's registry. Every code a site builds is registered (`tests/cli_error.rs` keeps the
/// table in step with the sources), so a code that is not is a bug in canon.
fn row(code: &'static str) -> &'static CodeInfo {
    code_info(code).unwrap_or_else(|| panic!("error code {code} is not in cli_error::all_codes()"))
}

/// The command was understood and declined: an error of `code`, whose row says it is a refusal. The two names
/// [`refused`] and [`failed`] say what the site means; the row decides `refused` and `retryable`.
pub fn refused(code: &'static str, message: impl Into<String>) -> CliError {
    CliError::new(row(code), message)
}

/// The command could not do its work: an error of `code`, `refused` and `retryable` from its row.
pub fn failed(code: &'static str, message: impl Into<String>) -> CliError {
    CliError::new(row(code), message)
}

/// `error` with another message: every other member kept (the crate's error has no setter for the message, which a
/// site states once).
pub fn with_message(error: &CliError, message: impl Into<String>) -> CliError {
    let mut renewed = CliError::new(row(error.code()), message)
        .expected(error.expected_values().iter().cloned())
        .suggestions(error.suggested().iter().cloned())
        .details(error.detail_errors().to_vec());
    if let Some(reason) = error.reason_name() {
        renewed = renewed.reason(reason);
    }
    if let Some(field) = error.field_pointer() {
        renewed = renewed.field(field);
    }
    if let Some(received) = error.received_value() {
        renewed = renewed.received(received.clone());
    }
    if let Some(hint) = error.hint_value() {
        renewed = renewed.hint(hint.clone());
    }
    for (name, value) in error.extensions().into_iter().flatten() {
        renewed = renewed.extension(name.clone(), value.clone());
    }
    renewed
}

/// The prose of `error`'s hint, when it has one.
pub fn hint_text(error: &CliError) -> Option<&str> {
    error.hint_value().and_then(|hint| hint.text.as_deref())
}

/// Schema of the same ATIP error object when it appears inside a report.
pub(crate) fn error_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"$ref": format!("{}error.schema.json", atip::schema::ID_BASE)})
}

/// The renderings of a [`CliError`] that print canon's envelope.
pub trait CliErrorExt {
    /// The error as the envelope carries it: `field` a pointer into the input document, for the error and each of its
    /// `details`. `suggestions` are the site's: the close matches are worked out where the refusal is built, from the value,
    /// which is then dropped (ATIP-0006@2.0 1.1).
    fn body(&self) -> CliError;

    /// The failure envelope for `command`, as a value: for a caller that
    /// answers over a socket instead of stdout.
    fn envelope(&self, command: &str) -> Value;

    /// The text-mode rendering: `canon: <CODE>: <message>` and the member lines (see the module docs).
    fn human_text(&self) -> String;

    /// Renders the error (see the module docs) and returns the exit code.
    fn emit(&self, command: &str, json: bool) -> u8;

    /// [`CliErrorExt::emit`] for a failure that also has a report worth reading,
    /// such as the violations a failed gate found. The caller has already
    /// printed that report in its human form, so human mode adds nothing: the
    /// exit code is the whole signal there. In JSON mode the one document
    /// carries `error` (the branch point), `data` (the report) and `meta`.
    fn emit_with_data<R: Report>(&self, command: &str, json: bool, data: &R) -> u8;

    /// [`CliErrorExt::emit_with_data`] with extra `meta` keys beside `command`
    /// (`coverage`, …).
    fn emit_with_data_and_meta<R: Report>(
        &self,
        command: &str,
        json: bool,
        data: &R,
        extra_meta: Value,
    ) -> u8;

    /// The exit status of the error (ATIP-0011 1.1): 2 for a refusal, 1 for a failure after the command started.
    fn exit(&self) -> u8;
}

impl CliErrorExt for CliError {
    fn body(&self) -> CliError {
        let mut error = self.clone();
        if let Some(field) = self.field_pointer() {
            error = error.field(crate::input::field_for_body(field).into_owned());
        }
        if !self.detail_errors().is_empty() {
            error = error.details(self.detail_errors().iter().map(CliErrorExt::body).collect());
        }
        error
    }

    fn envelope(&self, command: &str) -> Value {
        crate::json_out::failure_value::<crate::json_out::NoData>(command, self, None)
    }

    fn human_text(&self) -> String {
        self.body().human(crate::json_out::TOOL)
    }

    fn emit(&self, command: &str, json: bool) -> u8 {
        // A command that met the progress database's pre-0.51 name refuses with that, whatever error it built from it.
        if let Some(refusal) = crate::progress_db::outranks(self) {
            return refusal.emit(command, json);
        }
        debug_assert_answerable(self);
        if json {
            crate::json_out::print_failure::<crate::json_out::NoData>(command, self, None);
        } else {
            eprintln!("{}", with_usage_hint(self, command).human_text());
        }
        CliErrorExt::exit(self)
    }

    fn emit_with_data<R: Report>(&self, command: &str, json: bool, data: &R) -> u8 {
        self.emit_with_data_and_meta(command, json, data, Value::Null)
    }

    fn emit_with_data_and_meta<R: Report>(
        &self,
        command: &str,
        json: bool,
        data: &R,
        extra_meta: Value,
    ) -> u8 {
        if let Some(refusal) = crate::progress_db::outranks(self) {
            return refusal.emit(command, json);
        }
        debug_assert_answerable(self);
        // A refusal changed nothing and carries no `data` (ATIP-0002 1.3). Every test that runs the debug binary observes this.
        debug_assert!(
            !self.refused(),
            "{} is a refusal: it carries no data",
            self.code()
        );
        if json {
            crate::json_out::print_failure_with_meta(command, self, Some(data), extra_meta);
        }
        CliErrorExt::exit(self)
    }

    fn exit(&self) -> u8 {
        self.outcome().exit()
    }
}

/// A clap value parser for an argument that takes one of a closed set of
/// words. clap then knows the set: a bad value is refused with
/// `possible values`, `canon schema` lists them as `possibleValues`, and the
/// `--json` refusal carries them as `expected`.
pub fn closed_set<T, E>(
    values: impl Into<clap::builder::PossibleValuesParser>,
    parse: fn(&str) -> Result<T, E>,
) -> impl clap::builder::TypedValueParser<Value = T>
where
    T: Clone + Send + Sync + 'static,
    E: Into<Box<dyn std::error::Error + Send + Sync + 'static>> + 'static,
{
    use clap::builder::TypedValueParser;
    clap::builder::PossibleValuesParser::new(values).try_map(move |word: String| parse(&word))
}

/// The reserved codes (spec 7.2.1) a command has because of a feature it offers (spec 10.13 rule 4): `--input`,
/// a batch `--input`, `--commit`, and `--cursor`. The command document lists them in its `errors`.
pub mod feature_codes {
    /// A command that takes `--input`.
    pub const INPUT: [&str; 3] = ["INPUT_INVALID", "INPUT_CONFLICT", "INPUT_TOO_LARGE"];
    /// A command whose `--input` takes an array or NDJSON.
    pub const BATCH: &str = "BATCH_INCOMPLETE";
    /// A command that takes `--commit`.
    pub const COMMIT: &str = "PLAN_STALE";
    /// A command that takes `--cursor`.
    pub const CURSOR: &str = "CURSOR_INVALID";
}

/// An `INPUT_INVALID` that cannot name the argument at fault (no `field`, or the document as a whole) and has no
/// hint gets one pointing at the command's schema: `canon schema <command> --json` for the command that was run, or
/// `canon schema --json` when no command resolved (ATIP-0002 1.1). Any other error is returned as it is.
pub fn with_usage_hint<'a>(error: &'a CliError, command: &str) -> std::borrow::Cow<'a, CliError> {
    if error.code() != "INPUT_INVALID"
        || error.hint_value().is_some()
        || error.field_pointer().is_some_and(|field| !field.is_empty())
    {
        return std::borrow::Cow::Borrowed(error);
    }
    let id = crate::json_out::command_id(command);
    let hint = if id.is_empty() {
        "canon schema --json".to_string()
    } else {
        format!("canon schema {} --json", crate::spec::op_id(&id))
    };
    std::borrow::Cow::Owned(error.clone().hint(Hint::text(hint)))
}

/// A debug build's check of what an error answers, for the error and for every entry of its `error.details` (each is a code of its own, spec
/// 7.2.2): the code is registered, its `refused` and `retryable` are the registry row's (a reason never changes either, ATIP-0002 6), and a
/// reason is one the code registers.
fn debug_assert_answerable(error: &CliError) {
    if !cfg!(debug_assertions) {
        return;
    }
    for each in std::iter::once(error).chain(error.detail_errors()) {
        debug_assert!(
            is_registered(each.code()),
            "error code {} is not in cli_error::all_codes()",
            each.code()
        );
        debug_assert!(
            code_info(each.code()).is_some_and(
                |info| info.refused == each.refused() && info.retryable == each.retryable()
            ),
            "{} answers refused {} and retryable {}, not its registry row's: a reason never changes either",
            each.code(),
            each.refused(),
            each.retryable()
        );
        debug_assert!(
            each.reason_name()
                .is_none_or(|reason| code_info(each.code())
                    .is_some_and(|info| info.find_reason(reason).is_some())),
            "reason {:?} is not registered under {} in cli_error::all_codes()",
            each.reason_name(),
            each.code()
        );
    }
}

fn is_registered(code: &str) -> bool {
    code_info(code).is_some()
}

/// The warning registry row of `code`, if it has one (spec 7.5.2).
pub fn warning_info(code: &str) -> Option<&'static WarningInfo> {
    atip::find_warning(WARNINGS, code)
}

/// Every warning code, sorted by code. A code that is also an error is in [`all_codes`] too, with the same meaning.
pub fn all_warnings() -> &'static [WarningInfo] {
    WARNINGS
}

/// The registry row of `code`, if it has one.
pub fn code_info(code: &str) -> Option<&'static CodeInfo> {
    atip::find_code(CODES, code)
}

/// Every error code a command can emit, with its meaning, exit and
/// retryability, sorted by code. A code appears once; `tests/cli_error.rs`
/// keeps this in step with the codes the sources construct.
pub fn all_codes() -> &'static [CodeInfo] {
    CODES
}

const APPROVAL_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MALFORMED",
        meaning: "the approval arguments are not well formed (a blank or multi-line approver, a role that is not human, a timestamp that is not RFC 3339): raised from the arguments alone, before any state is read",
        fix: "Give the approver as one trimmed line, `--approval-role human` and an RFC 3339 `--approval-at`.",
    },
    ReasonInfo {
        reason: "MEANING_NOT_AUTHORIZING",
        meaning: "the signed approval statement carries a `meaning` other than `approval`, which does not authorize the action",
        fix: "Sign a statement whose `meaning` is `approval`, then record the approval again.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MALFORMED",
        meaning: "the signature input is neither 64 raw Ed25519 bytes nor standard base64 decoding to 64 bytes",
        fix: "Pass 64 raw Ed25519 signature bytes or standard base64 encoding of 64 bytes produced over the DSSE PAE bytes.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MISMATCH",
        meaning: "the Ed25519 signature does not verify over the DSSE PAE bytes for the authorized signer key",
        fix: "Sign the exact DSSE PAE bytes `canon evidence approval-payload` prints with a key the policy's `allowed_signers` lists, and pass that signature file.",
    },
    ReasonInfo {
        reason: "SIGNATURE_REQUIRED",
        meaning: "the signature input file is empty",
        fix: "Sign the DSSE PAE bytes and pass the non-empty signature file.",
    },
    ReasonInfo {
        reason: "SIGNER_DENIED",
        meaning: "the signer principal or SPKI DER key fingerprint is not listed in `approval.allowed_signers`",
        fix: "Use a signer principal and Ed25519 key listed in `.canon/policy.yaml`'s `approval.allowed_signers` JSON file.",
    },
    ReasonInfo {
        reason: "SSH_SIGNATURE_RETIRED",
        meaning: "an armored SSH signature (`BEGIN SSH SIGNATURE`) was supplied; SSHSIG signatures are retired in canon 0.58b",
        fix: "Sign the DSSE PAE bytes from `canon evidence approval-payload` with an Ed25519 key (for example `openssl pkeyutl -sign -rawin`).",
    },
    ReasonInfo {
        reason: "VERIFIER_REQUIRED",
        meaning: "no policy-pinned `approval.allowed_signers` file is configured in `.canon/policy.yaml`",
        fix: "Set `approval: { allowed_signers: <path> }` in `.canon/policy.yaml` pointing to a JSON signer list (`allowed-signers.schema.json`) and approve the policy.",
    },
];

const STRATEGY_PROMOTION_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MEANING_NOT_AUTHORIZING",
        meaning: "the promotion approval carries a `meaning` other than `approval`",
        fix: "Sign a promotion statement with `meaning: approval`.",
    },
    ReasonInfo {
        reason: "SIGNATURE_INVALID",
        meaning: "the Ed25519 signature over the strategy promotion DSSE PAE bytes failed verification",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload` with an authorized Ed25519 key.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MALFORMED",
        meaning: "the signature input is neither 64 raw Ed25519 bytes nor standard base64 decoding to 64 bytes",
        fix: "Supply 64 raw Ed25519 bytes or standard base64 encoding of 64 bytes.",
    },
    ReasonInfo {
        reason: "SIGNATURE_REQUIRED",
        meaning: "the promotion approval carries no signature bytes",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload` and supply the signature.",
    },
    ReasonInfo {
        reason: "SIGNER_DENIED",
        meaning: "the approver principal or SPKI DER key fingerprint is not listed in `approval.allowed_signers`",
        fix: "Sign with an Ed25519 key listed in `.canon/policy.yaml`'s `approval.allowed_signers` JSON file.",
    },
    ReasonInfo {
        reason: "SSH_SIGNATURE_RETIRED",
        meaning: "an armored SSH signature was supplied; SSHSIG signatures are retired in canon 0.58b",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload` with an Ed25519 key.",
    },
    ReasonInfo {
        reason: "VERIFIER_REQUIRED",
        meaning: "no policy-pinned `approval.allowed_signers` verifier is configured in `.canon/policy.yaml`",
        fix: "Set `approval: { allowed_signers: <path> }` in `.canon/policy.yaml` and approve the policy.",
    },
];

const STRATEGY_SIGNATURE_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MEANING_NOT_AUTHORIZING",
        meaning: "the rollback approval carries a `meaning` other than `approval`",
        fix: "Sign a rollback statement with `meaning: approval`.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MALFORMED",
        meaning: "the rollback signature input is neither 64 raw Ed25519 bytes nor standard base64 decoding to 64 bytes",
        fix: "Supply 64 raw Ed25519 bytes or standard base64 encoding of 64 bytes.",
    },
    ReasonInfo {
        reason: "SSH_SIGNATURE_RETIRED",
        meaning: "an armored SSH signature was supplied; SSHSIG signatures are retired in canon 0.58b",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload --rollback` with an Ed25519 key.",
    },
];

const DIRECTIVE_CONFLICT_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "NOT_SETTLED_HERE",
    meaning: "an item of `--into` is of another repository, and a line settles a directive only into items of the repository it is written in",
    fix: "Run the call of the hint in the repository of the item; what is settled in several repositories counts together.",
}];

const MIGRATION_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BACKUP_MISSING",
        meaning: "no pre-migration progress backup exists at `.canon/migrate/progress.db.before` (or its manifest is missing)",
        fix: "Nothing to restore: `.canon/migrate/progress.db.before` was never created or was already pruned.",
    },
    ReasonInfo {
        reason: "HISTORY_MISSING",
        meaning: "a review written before canon 0.15 can only be judged against history this clone leaves out (a shallow clone, one that fetches only some branches, or a filtered one); nothing was written",
        fix: "Run the git commands the message lists, or clone afresh in full, then run `canon migrate` again; the hint says what to do when no remote can complete the history.",
    },
    ReasonInfo {
        reason: "JOURNAL_MISMATCH",
        meaning: "an unfinished operation journal under `.canon/migrate/ops/` found bytes matching neither its recorded before-state nor its recorded after-state; nothing was written",
        fix: "Inspect the unexpected modification under `.canon/` named in the error before retrying.",
    },
    ReasonInfo {
        reason: "MIGRATION_IN_PROGRESS",
        meaning: "an unfinished migration journal exists at `.canon/migrate/journal.json`",
        fix: "Resume with `canon migrate --commit --plan-digest <digest>` or roll back with `canon migrate --abort`.",
    },
    ReasonInfo {
        reason: "NO_ACTIVE_MIGRATION",
        meaning: "no active migration journal exists at `.canon/migrate/journal.json` to abort",
        fix: "Nothing to abort: no migration is currently in progress.",
    },
    ReasonInfo {
        reason: "STAGED_RECORDS",
        meaning: "records remain in `.canon/ledger/_staging/`",
        fix: "Run `canon gate promote` to drain staged records before running `canon migrate --commit`.",
    },
];

const MIGRATION_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "APPROVAL_STATE_CHANGED",
        meaning: "post-migration approval, review, or acceptance state diverged from the pre-migration baseline; migration rolled back",
        fix: "Inspect the differing change state reported in the message before retrying.",
    },
    ReasonInfo {
        reason: "FIXITY_FAILED",
        meaning: "one or more pre-migration files failed digest verification; nothing was written",
        fix: "Restore the corrupted file(s) named in the error before running `canon migrate`.",
    },
    ReasonInfo {
        reason: "QUOTE_MISSING",
        meaning: "a 0.58a relayed `Approved:` line has no matching well-formed format-2 entry in `approval-relay.json`; nothing was written",
        fix: "Restore the matching `approval-relay.json` entry before running `canon migrate`.",
    },
    ReasonInfo {
        reason: "RECORD_MALFORMED",
        meaning: "an input record or `approval-relay.json` file breaks its schema; nothing was written",
        fix: "Repair the malformed file named in the error before running `canon migrate`.",
    },
    ReasonInfo {
        reason: "REFERENCE_UNRESOLVED",
        meaning: "a translated reference target could not be resolved, was ambiguous, or formed a cycle; migration rolled back",
        fix: "Inspect the unresolved reference named in the error before retrying.",
    },
];

const PLAN_STALE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "JOURNAL_MISMATCH",
    meaning: "an unfinished migration or operation journal found bytes or SQLite rows matching neither its recorded before-state nor its recorded after-state (or a modified non-owned tracked file under `.canon/`); nothing was written",
    fix: "Inspect the unexpected modification under `.canon/` named in the error before resuming or aborting.",
}];
const INPUT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "APPROVAL_PROVENANCE_CONFLICT",
        meaning: "the brief already carries a matching relayed approval whose `approval-relay.json` provenance differs from the new `--relay-ref` or quote",
        fix: "Keep the existing approval provenance, or reopen/edit the brief before recording a new human approval.",
    },
    ReasonInfo {
        reason: "BATCH_UNSUPPORTED",
        meaning: "the document is an array or NDJSON and the command takes one object",
        fix: "Pass one JSON object and run the command once per item.",
    },
    ReasonInfo {
        reason: "CONSTRAINT",
        meaning: "the arguments break a rule between arguments the command declares (one of a set required, two that exclude each other, one that needs another) and the rule names no code of its own",
        fix: "Give the arguments the rule asks for; `canon schema <command> --json` lists the command's constraints.",
    },
    ReasonInfo {
        reason: "CONTROL_IN_DOCUMENT",
        meaning: "a document key names an argument that only the command line can set",
        fix: "Drop the key and pass the flag on the command line.",
    },
    ReasonInfo {
        reason: "DIRECTIVE_PART_REQUIRED",
        meaning: "a bare directive number was passed to `works open`, while numbered parts of that directive already exist in the repository database",
        fix: "Name the specific directive part (for example `--directive <id>/1`) listed in `error.expected`.",
    },
    ReasonInfo {
        reason: "EMPTY",
        meaning: "the `--input` value or its source holds no JSON",
        fix: "Pass inline JSON, a file path, or `-` with a document on stdin.",
    },
    ReasonInfo {
        reason: "FILE_REF_UNREADABLE",
        meaning: "a ranged `--file-ref` (`path:L` or `path:start-end`) names a file missing at the reviewed revision or a line range out of bounds",
        fix: "Pass a valid line range at `--rev` (or cite the plain path without line numbers for a missing or deleted file).",
    },
    ReasonInfo {
        reason: "INVALID_VALUE",
        meaning: "a value has the wrong type, is outside its closed set or its domain, or is null",
        fix: "Give the argument a value of the type and domain `canon schema <command> --json` lists, or omit it.",
    },
    ReasonInfo {
        reason: "MISSING_ARGUMENT",
        meaning: "a required argument is absent",
        fix: "Give the argument `field` names.",
    },
    ReasonInfo {
        reason: "NOT_JSON",
        meaning: "the source is not JSON, nor NDJSON where a file or stdin allows it",
        fix: "Fix the JSON, or put one object per line in a file and pass its path.",
    },
    ReasonInfo {
        reason: "NOT_OBJECT",
        meaning: "the document, or an item of a batch, is JSON but not an object",
        fix: "Pass an object, or an array of objects.",
    },
    ReasonInfo {
        reason: "POINTER_TARGET_LEGACY",
        meaning: "`--pointer` names an older-generation record that carries no JCS `digest`",
        fix: "Point `--pointer` at a newest-generation committed record that carries a `digest`.",
    },
    ReasonInfo {
        reason: "POINTER_UNRESOLVED",
        meaning: "`--pointer` names a record path or RFC 6901 JSON Pointer that does not resolve to a committed record member",
        fix: "Pass `<committed-record-path>#<json-pointer>` pointing at an existing member of a committed record.",
    },
    ReasonInfo {
        reason: "QUOTE_INVALID",
        meaning: "`--relay-ref` does not match the decision source grammar (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>`, or an `https://` URL)",
        fix: "Pass a valid `--relay-ref` source (`GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>`, or `https://...`).",
    },
    ReasonInfo {
        reason: "QUOTE_REQUIRED",
        meaning: "a relayed decision (`--relayed-via`) is missing `--relay-ref` or has blank quoted words (`--note` / `--reason`)",
        fix: "Pass `--relay-ref <source>` and the human's verbatim non-blank words.",
    },
    ReasonInfo {
        reason: "STDIN_TTY",
        meaning: "`--input -` reads stdin and stdin is a terminal",
        fix: "Pipe the document in, or pass it inline or as a file.",
    },
    ReasonInfo {
        reason: "SYNTAX",
        meaning: "the command line does not parse: an unexpected operand, a flag given twice or without its value, `--input` given twice or without a value, or `--input -` beside another option that reads stdin",
        fix: "Correct the command line; `canon schema <command> --json` lists the command's arguments.",
    },
    ReasonInfo {
        reason: "UNKNOWN_ARGUMENT",
        meaning: "an option on the command line or a key of the document is not an argument of the command",
        fix: "Use only the arguments `canon schema <command> --json` lists.",
    },
    ReasonInfo {
        reason: "UNREADABLE",
        meaning: "the file named by `--input` cannot be read, or is not UTF-8 text",
        fix: "Give a readable UTF-8 file, or pass the document inline.",
    },
    ReasonInfo {
        reason: "VALIDATOR",
        meaning: "the arguments break a check of the command that reads several arguments together (a validator), and the check names no code of its own",
        fix: "Correct the arguments `field` and the message name; `canon schema <command> --json` lists the command's validators.",
    },
];

const RECORD_CORRUPT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "DIGEST_MISSING",
        meaning: "a newest-generation closed-kind record is missing its required JCS `digest` field",
        fix: "Restore or rewrite the record through canon so its `digest` is sealed.",
    },
    ReasonInfo {
        reason: "HYBRID_FIELDS",
        meaning: "an older-generation record carries a field introduced by a newer format generation",
        fix: "Remove the newer-generation field or rewrite the record at the current generation.",
    },
    ReasonInfo {
        reason: "QUOTE_MISSING",
        meaning: "a format-2 relayed approval or newest-generation relayed decision has `on_behalf_of` (or a 0.58a relayed `Approved:` line) without a matching well-formed `quoted_from` entry",
        fix: "Restore the matching `approval-relay.json` entry or record the decision with a valid `quoted_from`.",
    },
    ReasonInfo {
        reason: "UNKNOWN_GENERATION",
        meaning: "a record declares a schema generation that canon never defined for its kind",
        fix: "Restore a valid record generation or upgrade to a canon release that defines it.",
    },
];

const INPUT_TOO_LARGE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "TOO_MANY_BYTES",
        meaning: "the `--input` source is over 8 MiB",
        fix: "Shrink the document, or split a batch into several runs.",
    },
    ReasonInfo {
        reason: "TOO_MANY_ITEMS",
        meaning: "a batch is over 10000 items",
        fix: "Split the batch into several runs, each under the limit.",
    },
];

/// The reasons registered under each `<SUBJECT>_INCOMPLETE` code that stops after an earlier step made its effects (spec 8.3.2, 7.6): a
/// reason is the code of the refusal a later step met, or, for a stop that has no refusal to name, what stopped the work. Each code keeps its
/// own list, in the sort order of the names, and registers only a reason the sources can meet at that code (`canon-0-36-codes-incomplete`).
const ARTIFACTS_PRUNE_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon artifacts prune --commit` deleted some blobs, then a later local blob could not be removed; what it deleted stays deleted, no blob a record binds was touched (`data` says what was deleted)",
    fix: "Read what was done (`canon artifacts verify`), make `.canon/artifacts/sha256` writable, then preview and commit a new plan.",
}];

const ARTIFACTS_STORE_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ARTIFACTS_STORE_FAILED",
        meaning: "`canon artifacts store` stored some blobs, then the write of a later blob failed; the stored blobs stay",
        fix: "Read what was stored (`canon artifacts verify`), check that the artifact store is writable and has space, then run the same command again to store the rest.",
    },
    ReasonInfo {
        reason: "ARTIFACTS_STORE_UNAVAILABLE",
        meaning: "`canon artifacts store` stored some blobs, then the check of a later blob in the store failed; the stored blobs stay",
        fix: "Read what was stored (`canon artifacts verify`), wait for the store to answer, then run the same command again to store the rest.",
    },
];

const CHANGE_ADOPTION_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "the adoption or unlink wrote its first record, then the write of the second failed, so the subject and the change disagree about their link",
    fix: "Run the repair command named in the hint to finish the link between the change and its subject.",
}];

const HOOKS_INSTALL_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon gate install-hooks` wrote a hook file (or the first two), then the write of the next file, or of the pre-commit script, failed; what it wrote stays",
    fix: "Read what was written (`canon status`), check that the path the message names is writable, then run `canon gate install-hooks` again.",
}];

const LEDGER_COMPACT_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "REPO_DENIED",
        meaning: "`canon ledger compact --commit` moved some versions, then a later kind of the ledger could not be read because this user may not read it; what moved stays in the archive",
        fix: "Read what was done (`canon status`), make the ledger directory the message names readable, then preview again with `canon ledger compact`.",
    },
    ReasonInfo {
        reason: "REPO_INVALID",
        meaning: "`canon ledger compact --commit` moved some versions, then a later kind of the ledger could not be read (a path that is no directory); what moved stays in the archive",
        fix: "Read what was done (`canon status`), fix what the message names, then preview again with `canon ledger compact`.",
    },
    ReasonInfo {
        reason: "REPO_UNAVAILABLE",
        meaning: "`canon ledger compact --commit` moved some versions, then the system failed a read of the ledger in a way a repeat can pass; what moved stays in the archive",
        fix: "Read what was done (`canon status`), wait a moment, then preview again with `canon ledger compact`.",
    },
    ReasonInfo {
        reason: "WRITE_FAILED",
        meaning: "`canon ledger compact --commit` moved some versions, then a later move into the archive failed; what moved stays in the archive",
        fix: "Read what was done (`canon status`), fix the file-system problem the message names, then preview again with `canon ledger compact`.",
    },
];

const PLUGIN_SYNC_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon plugins sync` wrote some overlay records, then could not write others (`data.roots` names each error); the written ones stay",
    fix: "Read what was done (`canon status`, `data.roots`), fix each error `data.roots` lists, then run `canon plugins sync` again.",
}];

const RETENTION_PURGE_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon purge --commit` deleted some records, then a later deletion failed (`data` names the counts); what was deleted stays deleted",
    fix: "Read what was done (`canon status`), fix the file-system problem the message names, then preview again with `canon purge` and commit its new plan.",
}];

const DIVERGENCE_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "PROMOTION_INVALID",
    meaning: "`canon divergences add` staged the divergence record and the gate then refused to promote it, so the record stays staged and was not committed",
    fix: "Read what was done (`canon status`), fix the record the message names, then run `canon gate promote`; the refused record is still staged, so do not add it again.",
}];

const BRIEF_APPROVAL_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BRIEF_INVALID",
        meaning: "the named brief could not take an approval line",
        fix: "Correct the brief before retrying the approval.",
    },
    ReasonInfo {
        reason: "BRIEF_WRITE_FAILED",
        meaning: "the named brief could not be written",
        fix: "Make the brief writable before retrying the approval.",
    },
    ReasonInfo {
        reason: "POLICY_APPROVAL_FAILED",
        meaning: "the policy approval could not be recorded",
        fix: "Fix the policy write failure before retrying the approval.",
    },
    ReasonInfo {
        reason: "WRITE_FAILED",
        meaning: "an approval record or operation journal step could not be written",
        fix: "Check that `.canon/` is writable and retry the approval.",
    },
];

const EVIDENCE_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "PROMOTION_FAILED",
        meaning: "`canon evidence add-all` could not finish promoting staged evidence; earlier promotions remain committed",
        fix: "Follow the first `meta.next` step, fix the promotion error, then run `canon gate promote`; do not add the evidence again.",
    },
    ReasonInfo {
        reason: "PROMOTION_INVALID",
        meaning: "the gate refused to promote staged evidence; with `canon evidence add-all`, records promoted before the refusal are already committed",
        fix: "Follow the first `meta.next` step, fix the named record, then run `canon gate promote`; do not add the evidence again.",
    },
];

const FINDING_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "PROMOTION_INVALID",
    meaning: "`canon findings create` or `canon findings close` staged the finding record and the gate then refused to promote it, so the record stays staged and was not committed",
    fix: "Read what was done (`canon status`), fix the record the message names, then run `canon gate promote`; the refused record is still staged, so do not add it again.",
}];

const FINDING_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "AMBIGUOUS",
        meaning: "the id `<change>_<round>_<seq>` names two or more different findings (two reviewers recorded one id in separate checkouts), so a close of it would move one of them, not necessarily the one meant",
        fix: "Record one of the findings again under the next free seq (`canon findings create`, the message names the seq) and remove its old record file, then close the other.",
    },
    ReasonInfo {
        reason: "SOURCES_UNREADABLE",
        meaning: "`findings settle` cannot read the sources a finding's reference may resolve in (the plan sources, the spec roots, or a change or review record), so it calls no reference missing; nothing was written",
        fix: "Fix or remove what the message names, then run the command again.",
    },
    ReasonInfo {
        reason: "SOURCE_PRESENT",
        meaning: "`findings settle` was narrowed with `--missing-change` or `--missing-review` to a change or review that still exists; nothing was written",
        fix: "Name only sources that are gone; `canon findings settle` without the filter lists them.",
    },
    ReasonInfo {
        reason: "STAGED",
        meaning: "the finding `canon findings close` names is still staged, never committed, so there is no recorded disposition to move",
        fix: "Run `canon gate promote` to commit the staged finding, then close it.",
    },
];

const INIT_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "CONFIG_INVALID",
        meaning: "`canon init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because the `skills:` section of canon.yaml is malformed (the reason of the refusal `canon skills-install` makes before it starts)",
        fix: "Read what init wrote (`canon status`), make the `skills:` section of canon.yaml a mapping whose `providers` is a list of claude, codex, omp, pi (`[]` for none), then run `canon skills-install`; do not run `canon init` again.",
    },
    ReasonInfo {
        reason: "SKILLS_SOURCE_NOT_FOUND",
        meaning: "`canon init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because the skill source (the directory CANON_SKILLS_SOURCE names) does not exist or holds no SKILL.src.md",
        fix: "Read what init wrote (`canon status`), point CANON_SKILLS_SOURCE at a directory that holds a SKILL.src.md or unset it, then run `canon skills-install`; do not run `canon init` again.",
    },
    ReasonInfo {
        reason: "SKILLS_TARGET_INVALID",
        meaning: "`canon init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because a link on the way to a projection is not the one layout canon accepts (the refusal `canon skills-install` makes before it writes)",
        fix: "Read what init wrote (`canon status`), make each provider's `skills` directory a directory or a link to another provider's `skills` directory inside the repository, then run `canon skills-install`; do not run `canon init` again.",
    },
];

const SKILLS_TARGET_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "SYMLINK_LEAF",
        meaning: "a projected file or a directory under `<provider>/skills/canon`, the install lock or canon.yaml is a symlink",
        fix: "Replace the symlink with the file or directory it stands for, then run the command again.",
    },
    ReasonInfo {
        reason: "SYMLINK_OUTSIDE",
        meaning: "a provider's `skills` directory is a symlink that resolves outside the repository or does not resolve (broken, or a loop)",
        fix: "Point the link at another provider's `skills` directory inside the repository, or replace it with a directory, then run the command again.",
    },
    ReasonInfo {
        reason: "SYMLINK_UNMANAGED",
        meaning: "a link canon does not write through: a provider's `skills` directory links inside the repository to a directory that is no other provider's `skills` directory, the provider directory or the link's target path holds a symlink, or the repository directory is one",
        fix: "Point the link at another provider's `skills` directory (`.claude/skills`, `.agents/skills`, `.omp/skills`, `.pi/skills`), which is a plain directory, or replace it with a directory, then run the command again.",
    },
];

const INVENTORY_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "INVENTORY_FAILED",
        meaning: "`inventory sync` indexed some spec roots, then the record store failed while it indexed a later one; the records of the earlier roots stay",
        fix: "Read what was done (`canon status`), fix what the message names, then run `canon inventory sync` again.",
    },
    ReasonInfo {
        reason: "INVENTORY_INVALID",
        meaning: "`inventory sync` indexed some spec roots, then left a root unindexed because its corpus has format violations or declares a scenario twice (`data.roots` says per root and names each violation)",
        fix: "Read what was done (`canon status`, `data.roots`), fix the violations the root names, then run `canon inventory sync` again.",
    },
];

const INVENTORY_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "DUPLICATE_SCENARIOS",
        meaning: "a spec root declares the same scenario twice and the sync indexed nothing (`error.details` names each duplicate by root); nothing was written",
        fix: "Remove the duplicate scenario the detail names, then run `canon inventory sync` again.",
    },
    ReasonInfo {
        reason: "VIOLATIONS",
        meaning: "a spec root's corpus has format violations and the sync indexed nothing (`error.details` names each one by root); nothing was written",
        fix: "Fix the violations `error.details` names (`canon format` repairs what it can), then run `canon inventory sync` again.",
    },
];

const MIGRATION_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "INDEX",
        meaning: "`canon migrate` moved the files, then the scenario index could not be rebuilt or its rebuild found problems; what moved stays moved",
        fix: "Read what was done (`canon status`), run `canon inventory sync` and fix what it reports, then run `canon migrate` again.",
    },
    ReasonInfo {
        reason: "PINS",
        meaning: "`canon migrate` moved the files and rebuilt the index, then the reviews could not be pinned to what their evidence says; what moved stays moved",
        fix: "Read what was done (`canon status`), fix what the message names, then run `canon migrate` again; it finishes the reviews.",
    },
    ReasonInfo {
        reason: "STOPPED",
        meaning: "`canon migrate` (or `canon migrate-revert`) stopped part-way, after it had begun changing the repo; what it changed stays changed and the originals are in `.canon/migrate-backup/`",
        fix: "Read what was done (`canon status`), fix what the message names, then run `canon migrate` again; it finishes the rest.",
    },
];

const STRATEGY_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "STRATEGY_PROMOTION_INVALID",
    meaning: "`canon strategies promote` demoted an active strategy because a contradicting trajectory turned it off, and then the promotion gate blocked the promotion, so the strategy stays demoted",
    fix: "Read what was done (`canon status`, `canon strategies promote <id> --dry-run`), then record the evidence the gate asks for (`canon ingest-records`).",
}];

const WORKFLOW_LOCK_REQUIRED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_UNLOCKED",
    meaning: "a workflow or scale version has no line in `.canon/workflows.lock`",
    fix: "Run `canon workflows lock` to record the version's digest, then commit `.canon/workflows.lock` with the definition.",
}];
const WORKFLOW_LOCK_CONFLICT_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_CHANGED",
    meaning: "a workflow or scale version file, or a schema file a version names in `evidence.schema`, has bytes other than the digest `.canon/workflows.lock` holds for them: a published version was edited in place",
    fix: "Restore the file from git (`git checkout -- <file>`) and put the change in a new version file (a new rule in a new schema file it names), then run `canon workflows lock`.",
}];
const WORKFLOW_NOT_FOUND_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_TRIGGER_UNKNOWN",
        meaning: "`--trigger` names no trigger id declared in canon.yaml `workflows.triggers` (`workflows unwaive` also takes one a waiver of the change names)",
        fix: "Pass one of the trigger ids listed in canon.yaml `workflows.triggers`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_UNKNOWN",
        meaning: "`--workflow` names no workflow version under `workflows.root` (or none is configured), or the version does not pass `canon workflows check`",
        fix: "Pass one of the `<id>@<version>` values the hint lists, or fix the definition in a new version (`canon workflows check`).",
    },
];
const WORKFLOW_STEP_NOT_FOUND_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_STEP_UNKNOWN",
    meaning: "`--step` names no step of the version's effective definition",
    fix: "Pass one of the step ids the hint lists.",
}];
const WORKFLOW_RETIRE_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_RETIRED",
        meaning: "`workflows done`, `skip` or `verify`, or a tag of evidence, a review or a finding, names a version the change retired; nothing was written",
        fix: "Record it under the version the change follows now (`canon workflows status <change>` shows it).",
    },
    ReasonInfo {
        reason: "WORKFLOW_RETIRE_NOT_FOLLOWED",
        meaning: "a listed change does not follow the version `--workflow` names, or has retired it already (a retirement is final)",
        fix: "List only changes whose events, tagged records or brief name the version (`canon workflows status <change>`).",
    },
    ReasonInfo {
        reason: "WORKFLOW_RETIRE_NOT_NEWER",
        meaning: "`--successor` is not a higher version of the same workflow id as `--workflow`",
        fix: "Pass --successor <id>@<version> with the same id and a higher version; leaving a workflow for another one is not a retirement.",
    },
    ReasonInfo {
        reason: "WORKFLOW_RETIRE_STILL_REQUIRED",
        meaning: "the change's scale level, an unwaived trigger that matches the paths its brief touches, or the brief's `workflow` tag asks for the version; the message says which",
        fix: "Do the version's steps; the brief's `workflow` tag changes only with a new brief approval.",
    },
];

const WORKFLOW_STEP_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_STEP_NOT_SKIPPABLE",
        meaning: "`workflows skip` named a selected step whose definition says `skippable: false`",
        fix: "Do the step and record it with `canon workflows done`, or skip only a step the definition marks skippable.",
    },
    ReasonInfo {
        reason: "WORKFLOW_STEP_OUT_OF_ORDER",
        meaning: "a `done` or `skip` event, or a tag, names a step while a step it `requires` is still pending in the same change, or a `verify` names a step with no `done` to verify",
        fix: "Settle the step the message names first (`canon workflows done` or `canon workflows skip`), then run the command again.",
    },
];
const WORKFLOW_EVIDENCE_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_EVIDENCE_MISSING",
        meaning: "the `artifact` path does not exist, is not a regular file, or resolves outside the repository root",
        fix: "Create or commit the artifact file inside the repository and pass its repository-relative path.",
    },
    ReasonInfo {
        reason: "WORKFLOW_EVIDENCE_PATTERN",
        meaning: "the `--evidence` value does not fit the step's evidence kind, or a step whose evidence is required got none",
        fix: "Pass an --evidence value of the step's kind (`canon workflows get <id>@<version>` names it).",
    },
    ReasonInfo {
        reason: "WORKFLOW_EVIDENCE_SCHEMA",
        meaning: "the `artifact` file failed JSON/YAML parsing, missed a required non-empty key from `requiredKeys`, or does not match the JSON Schema `evidence.schema` names",
        fix: "Fix the artifact file so it parses as JSON/YAML, populates every key in `requiredKeys` and matches the schema at the places the message names.",
    },
];
const WORKFLOW_SCALE_INVALID_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_SCALE_TOO_LOW",
    meaning: "the judged level is below the heaviest level the answers force, or the answers miss a criterion, name no criterion or give a value outside its type",
    fix: "Answer every criterion (yes/no or a number) and judge at least the level the message names.",
}];
const WORKFLOW_ROLE_DENIED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_ROLE_MISMATCH",
        meaning: "`--workflow-role` is missing or outside the step's `role` list (`workflows done`), its `verify.role` list (`workflows verify`), or the trigger's `waive_roles` list (`workflows waive`)",
        fix: "Pass --workflow-role with one of the names the step or trigger lists.",
    },
    ReasonInfo {
        reason: "WORKFLOW_ROLE_SEPARATION",
        meaning: "the writer's actor or session already holds, in a record that settles a step of the change now, another role of a `separate` group that holds the named `--workflow-role`",
        fix: "Have an actor and a session that hold no other role of the group run the command the message shows.",
    },
    ReasonInfo {
        reason: "WORKFLOW_SELF_VERIFY",
        meaning: "the verification comes from the session or the actor that recorded the step's latest `done`, and the step's verification is independent",
        fix: "Have another session and actor with the verifier role run `canon workflows verify`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_TRIGGER_UNWAIVABLE",
        meaning: "the trigger declares an empty `waive_roles` list and cannot be waived",
        fix: "Complete every workflow listed in the trigger's `require_workflows`, or configure `waive_roles` in canon.yaml.",
    },
    ReasonInfo {
        reason: "WORKFLOW_VERIFY_SESSION_COLLISION",
        meaning: "under `verify.mode: all` with `independent: true`, another role already recorded a passing verification from the same session",
        fix: "Have a separate session with the verifier role run `canon workflows verify`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_WRITER_MISMATCH",
        meaning: "the writer's canon role or actor id does not fit the rule the workflow version, or one it extends, has for the named `--workflow-role` under `roles`",
        fix: "Have a writer the rule allows run the command the message shows, with its own --as, --actor and --session.",
    },
];
const WORKFLOW_HANDOFF_REQUIRED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_HANDOFF_MISSING",
    meaning: "the first `done` in a change of a step that receives a handoff has no `--from`",
    fix: "Pass --from with the handing step's current `done` event (`canon workflows status <change>` prints it).",
}];
const WORKFLOW_HANDOFF_INVALID_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_HANDOFF_WRONG_SOURCE",
    meaning: "`--from` names no `done` event of a step that hands to this step, or the step receives no handoff",
    fix: "Pass the `done` event of a step whose `handsTo` names this step, or drop --from for a step that receives no handoff.",
}];
const WORK_STAGE_INPUT_REQUIRED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORK_STAGE_FIELD_MISSING",
        meaning: "a required `--intake <key>=<value>` field declared by the matched `workflows.work_stages` profile (or `requester`/`order` under `require_order`) is absent",
        fix: "Pass `--intake <key>=<value>` for every field the message names.",
    },
    ReasonInfo {
        reason: "WORK_STAGE_RECEIPT_MISSING",
        meaning: "the matched `workflows.work_stages` profile requires `--prior-art-receipt <path>` and none was given",
        fix: "Generate a JSON prior-art receipt and pass its path with `--prior-art-receipt <path>`.",
    },
];
const WORK_STAGE_ROLE_DENIED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORK_STAGE_ROLE_MISMATCH",
    meaning: "the assigned stage owner, claiming/receiving actor, or order requester does not match the stage's `allowed_actors`, workflow `roles.<role>.actor`, or non-self-order constraint",
    fix: "Assign, claim, hand over, or order using an actor allowed for that stage (`canon works check-dispatch <id> --receiver <actor>`).",
}];
const BRIEF_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "BLOCKERS",
    meaning: "`briefs check` found blocker findings; data.findings names each",
    fix: "Resolve every blocker finding in data.findings, then run `canon briefs check` again.",
}];

const DOCS_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "ERRORS",
    meaning: "`docs check` found error-level findings; data.files names each",
    fix: "Resolve every error finding in data.files, then run `canon docs check` again.",
}];

const BRIEF_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BLOCKERS",
        meaning: "the brief has blocker findings, so the human cannot approve it yet",
        fix: "Resolve every blocker finding (`canon briefs check` lists them), then ask the human to approve again.",
    },
    ReasonInfo {
        reason: "UNAPPROVABLE",
        meaning: "the brief's text cannot take an `Approved:` line (for example an open code fence)",
        fix: "Close the open code fence or other construct in the brief text so an `Approved:` line can be added, then approve again.",
    },
    ReasonInfo {
        reason: "UNATTRIBUTED",
        meaning: "no author record of the change carries the brief's current digest (it was edited without `canon briefs attribute`), or `authors.jsonl` is unreadable or has a line that does not parse",
        fix: "The planner who wrote the brief runs `canon briefs attribute <change> --actor <planner id> --session <its session>`, or repairs the unreadable or corrupt `authors.jsonl`, before a plan review is recorded.",
    },
    ReasonInfo {
        reason: "UNREADABLE",
        meaning: "brief.md cannot be read as the brief: a directory stands where the file belongs, or the file is not UTF-8 text",
        fix: "Put the change's brief.md, a UTF-8 text file, where the message says, then run the command again.",
    },
];

const DELEGATION_REQUIRED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "EDITS_NEED_REVIEW",
        meaning: "the role's entry has `review_holds: later-edits`, and the edits made since the latest plan review need a new one: `touches` lists a value that review did not read, or is or was missing; the message names each",
        fix: "Write `touches` in the brief's frontmatter when it has none, then an independent reviewer reads the brief and records a new plan review (`canon reviews brief <change> --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`).",
    },
    ReasonInfo {
        reason: "EDITS_UNSHOWN",
        meaning: "the brief changed since the plan review the approval rests on (`review_holds: later-edits`), and the call named no digest of the text it approves; the message names the review, the text it read, the sections changed since and the `--digest` to pass",
        fix: "Read the sections the message names (`canon briefs get <change> --body`), then run the call again with `--digest <change>=<digest>`; when an edit spends money, needs a person's hands or changes what the reviewer agreed to, have an independent reviewer record a new plan review instead.",
    },
    ReasonInfo {
        reason: "NO_GRANT",
        meaning: "the declared role (--as or CANON_ROLE) holds no valid entry for the act in `delegation:` of .canon/policy.yaml (`brief-approve`, `finding-settle` or `workflow-retire`): no entry, an entry for another act only, or an invalid entry (a key missing or unknown, an act or condition this release does not know or the act does not take, more than one act, a `to` that is no canon role, a blank `approver`, or two entries for the same role and act)",
        fix: "The owner writes the entry for your role and approves the policy (`canon policy approve`); until then a person decides, or you relay their answer. `canon status` names invalid entries (DELEGATION_INVALID).",
    },
    ReasonInfo {
        reason: "NO_REVIEW",
        meaning: "no plan review (`canon reviews brief`) is bound to the brief as it is now; after an edit, a review of the older text does not count, unless the role's entry has `review_holds: later-edits` and the review was recorded by canon 0.62 or later",
        fix: "An independent reviewer reads `canon briefs get <change> --body` and records `canon reviews brief <change> --actor <reviewer id> --round <n> --verdict approve|revise`.",
    },
    ReasonInfo {
        reason: "OPEN_BLOCKER",
        meaning: "a finding of any plan review of the change, of this text of the brief or an older one (any reviewer's), is still an open `blocker` (its latest version is not `fixed` or `rejected`; `deferred` counts as open, and so does one that waits in staging for `canon gate promote`); or, under `review_holds: later-edits`, one was closed as `fixed` after the latest plan review and the brief changed since that review, so no reviewer has read the fix; each `error.details[].message` names the finding as `<change>_<round>_<seq>`",
        fix: "Fix and close each blocker finding (`canon findings close`; a staged one after `canon gate promote`), or have the reviewer close it as rejected with a reason, then run the call again. For one closed as fixed since the review, an independent reviewer records a new plan review first.",
    },
    ReasonInfo {
        reason: "PERSON_APPROVED",
        meaning: "a person approved the brief, in their own name or through an agent that relayed their answer, and that approval holds for the brief as it is: a delegated approval would take its place; the message names the person and the time, and the `workflow` of the brief when it changed since",
        fix: "Nothing: the brief is approved, so go on with the change. A changed `workflow` counts only once a person approves again. Only a person replaces their answer (`canon briefs approve <change> --approver <name> --note <words>`).",
    },
    ReasonInfo {
        reason: "POLICY_UNAPPROVED",
        meaning: "the policy is not the approved one (never approved, or edited after its approval), so its `delegation:` gives no authority",
        fix: "A human reads `delegation:` and runs `canon policy approve --approver <human>`; `canon briefs approve` never approves a changed `delegation:` itself.",
    },
    ReasonInfo {
        reason: "REVIEW_REVISE",
        meaning: "the latest plan review of the brief (by round, then by the time it was recorded) says revise",
        fix: "Fix the brief for each blocker finding, close the findings (`canon findings close`), run `canon briefs check`, then have an independent reviewer record the next round; stop and report to the owner when round 3 still leaves P0 or P1 findings.",
    },
    ReasonInfo {
        reason: "SAME_ACTOR",
        meaning: "the reviewer of the latest plan review is the actor approving (`--actor`)",
        fix: "Have an independent reviewer, another actor in another session, record the plan review.",
    },
    ReasonInfo {
        reason: "SAME_SESSION",
        meaning: "the latest plan review of the brief was recorded in the approving session (`--session`), whatever the actor names, or names no session, so the two cannot be compared",
        fix: "Approve from another session, or have an independent reviewer in another session record a new plan review, which records its session.",
    },
    ReasonInfo {
        reason: "SCOPE_KINDS",
        meaning: "the brief's kind (`feature`, or `chore` from `kind: chore` in its frontmatter) is not in the `kinds` of the role's entry",
        fix: "A human approves the brief (`canon briefs approve --approver <name> --note <words>`), or split the change into briefs of the kinds the entry takes, or the owner edits `kinds` of the entry and approves the policy again (`canon policy approve`).",
    },
    ReasonInfo {
        reason: "SCOPE_UNDECLARED",
        meaning: "the role's entry has `untouched` and the brief declares no `touches` in its frontmatter (no key declares nothing, and `touches: []` declares none of the four), or its approval or approving plan review read none and `[]` was added since",
        fix: "Write `touches` in the brief's frontmatter, a list of `deletion`, `contact`, `hands`, `money` (`[]` for none). `touches` is outside the contract, so a plan review stands, but one that read no `touches` does not take the declaration: an independent reviewer records a new plan review. Once the brief has been approved, only a new approval takes it, so a human approves it (`canon briefs approve --approver <name> --note <words>`).",
    },
    ReasonInfo {
        reason: "SCOPE_UNTOUCHED",
        meaning: "the brief's `touches` holds at least one value that the `untouched` of the role's entry keeps out of the delegation, or the scope a person approved (User flow, Out of scope or the kind) changed since",
        fix: "A human approves the brief (`canon briefs approve --approver <name> --note <words>`): it declares something the delegation leaves to a human, or changes the scope a human approved (restoring that text clears it too).",
    },
    ReasonInfo {
        reason: "SCOPE_WHEN",
        meaning: "the `when` of the role's entry is false for the brief's latest `Change` record, or it gave an error, a value that is not a bool, ran past its time limit, or the ledger holds no `Change` record of the brief",
        fix: "A human approves the brief, or the owner edits `when` of the entry (it reads `record.change_id` and `record.subject_ids`) and approves the policy again (`canon policy approve`).",
    },
    ReasonInfo {
        reason: "SELF_APPROVAL",
        meaning: "the approving actor (`--actor`) or session (`--session`) matches an author record of the change (`.canon/changes/<slug>/authors.jsonl`, written by `canon changes create` and `canon briefs attribute`): whoever wrote any version of the brief cannot approve it under a delegation; the message names the record. For `workflows retire --delegated`, the actor or session recorded a step or a tagged record of the retired version in a listed change; for `findings settle --delegated`, it wrote a version of a listed finding",
        fix: "Have another session that holds the delegated role act, with an actor and a session that did none of the work, or have a person decide.",
    },
    ReasonInfo {
        reason: "SELF_REVIEW",
        meaning: "the latest plan review the approval rests on is by an author of the brief: its reviewer actor or its session matches an author record of the change (`authors.jsonl`); the message names the review and the record. `canon briefs get` and `canon status` show it too, since it does not depend on the caller",
        fix: "An independent reviewer, whose actor and session wrote no version of the brief, records a new plan review (`canon reviews brief <change> --actor <reviewer id> --session <its session> --round <n> --verdict approve`).",
    },
    ReasonInfo {
        reason: "UNANSWERED_WORDS",
        meaning: "the entry has `untouched` and `touches` names paths with no risk kind (`brief.no-kind`) without a `waive` answer the latest clean plan review read",
        fix: "Answer `brief.no-kind` in the brief's frontmatter (a `waive` entry with `rule: brief.no-kind`, `section: brief`, and `reason`, or add the risk kind in `touches`, which leaves the brief to a person), then another session records a new plan review and the call runs again; or a person approves with `--approver`.",
    },
    ReasonInfo {
        reason: "UNATTRIBUTED",
        meaning: "no author record of the change carries the brief's current digest (it was edited without `canon briefs attribute`, or the change was created before 0.56 and has no record), or a line of `authors.jsonl` does not parse (a merge conflict, a truncated write) so an author may be lost; the message names the line",
        fix: "The planner who wrote the brief runs `canon briefs attribute <change> --actor <planner id> --session <its session>`; the brief's text does not change, so a plan review bound to it stays valid. For a line that does not parse, fix or remove it in the file: `canon briefs attribute` cannot repair it.",
    },
];

const CONTEXT_INPUT_INVALID_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "SECRET",
    meaning: "a selected context input contains plaintext secret material",
    fix: "Remove the plaintext secret from the selected input or deselect it, then build the pack again.",
}];

const CONFIG_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ARTIFACTS",
        meaning: "the `artifacts:` section of canon.yaml holds a key canon removed (`openspec_root`, removed in 0.54.0): a removed key is refused, never read as absent",
        fix: "Remove the key from the `artifacts:` section; nothing replaces it.",
    },
    ReasonInfo {
        reason: "BRIEFS",
        meaning: "the `briefs.require_refs` section of canon.yaml is present but unusable: a key canon does not read, an empty `design.paths`, a flag that is not true or false, a `design.pin` other than `default-branch`, or a `modules.map` whose file, anchor or fenced `yaml` block is not there; the message names the key and nothing was checked",
        fix: "Fix or remove the key the message names (`design`: `paths`, `anchor` and `pin`; `modules`: `map`, `<file>#<anchor>`; `imports`: `required`), then run the command again.",
    },
    ReasonInfo {
        reason: "CANON_YAML",
        meaning: "canon.yaml itself is present but unusable: it does not parse, is not a mapping, is no file, breaks `canon-yaml.schema.json` in a section no other reason of this code names, or holds a key canon does not read (0.57)",
        fix: "Fix canon.yaml where the message points (`canon init-check` lists every problem), then run the command again.",
    },
    ReasonInfo {
        reason: "DASHBOARD",
        meaning: "the `learn:` section of canon.yaml, which the dashboard reads, is present but unusable",
        fix: "Fix the `learn:` section of canon.yaml (`canon init-check` reports what is wrong), then start the dashboard again.",
    },
    ReasonInfo {
        reason: "PLANS",
        meaning: "a `plans.sources` entry of canon.yaml names a plan dialect canon removed (`openspec`, removed in 0.54.0); `error.expected` lists the dialects that remain",
        fix: "Remove that entry from `plans.sources` and keep the directory it names as history; canon reads nothing under it.",
    },
    ReasonInfo {
        reason: "POLICY",
        meaning: "`.canon/policy.yaml` is present but unusable: its `adapter_capabilities` section, or the `approval.allowed_signers` setting a `strategies rollback` reads (or the allowed-signers file it names), is malformed; or, for `reviews brief` and `findings create`, the file does not parse or its `reviews` section is malformed (the message names the section), so canon cannot read the review round cap; or, for `policy approve` (and `briefs approve` when it approves the policy), a `delegation:` entry for `finding-settle` or `workflow-retire` asks for a key or a `requires` its act does not take",
        fix: "Fix the policy file the message names, then run the command again.",
    },
    ReasonInfo {
        reason: "SKILLS",
        meaning: "the `skills:` section of canon.yaml is present but malformed",
        fix: "Make the `skills:` section a mapping whose `providers` is a list of claude, codex, omp, pi (`[]` for none), or pass --harness once for each harness or --no-harness.",
    },
    ReasonInfo {
        reason: "SPECS",
        meaning: "the `specs:` section of canon.yaml is present but malformed",
        fix: "Fix the `specs:` section the message names, then run the command again.",
    },
    ReasonInfo {
        reason: "STORAGE",
        meaning: "the `storage:` section of canon.yaml is unusable (a key it does not have, a `mode` other than `local`, an `attachments` other than `git` or `lfs`), its `remote:` block is no pointer to a repository of a canon server (`url` and `repository`, nothing else), or canon.yaml still holds a key of the removed per-kind storage settings (`tiers`, `routing`, `aging`, `artifact_store`); the message names the key, the error has no `field`, and nothing was written",
        fix: "Fix or remove the key the message names; for a removed key run `canon migrate` to preview the rewrite, then `canon migrate --commit --plan-digest <digest>`.",
    },
];

const SKILLS_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "DRIFT",
    meaning: "`skills-check` found an installed skill missing, stale, a legacy remnant, an orphan the bundle no longer ships, or written by another canon version",
    fix: "Run `canon skills-install` to refresh the installed skills.",
}];

const DISPATCH_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ALREADY_ENDED",
        meaning: "the dispatch run was already ended; ending it again would rewrite the provenance of its end",
        fix: "Nothing to do: the run is closed; start a new run with `canon runs create` if more work is needed.",
    },
    ReasonInfo {
        reason: "NOT_RUNNING",
        meaning: "the run's recorded status is not running, so it cannot be ended",
        fix: "Close only runs whose recorded status is running; inspect the manifest for the run's status.",
    },
];

const DIVERGENCE_CONFLICT_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "NOT_DIVERGENT",
    meaning: "the scenario's latest evidence is not divergent (or there is none), so there is no gap to accept",
    fix: "Accept only a scenario whose latest evidence is divergent; `canon divergences list` shows candidates.",
}];

const DIVERGENCE_DENIED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "NOT_REVIEWER",
        meaning: "the step is not a reviewer's: only a reviewer step accepts a divergence",
        fix: "Pass --role reviewer (or declare --as reviewer).",
    },
    ReasonInfo {
        reason: "SELF_ATTESTED",
        meaning: "the accepting actor or session attested the evidence itself",
        fix: "Have an independent reviewer, in a session that did not attest the evidence, accept the divergence.",
    },
];

const CHANGE_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "CLOSED",
        meaning: "the change is already deferred or dropped: a repeat of the same decision is `unchanged`, any other `changes defer`, `changes drop`, `briefs approve` or `scenarios create --flow --change` is refused and nothing is written",
        fix: "Leave the closed change alone; a human reopens a deferred change with `canon changes reopen`, and a dropped change is replaced by a new change (`canon changes create`, naming the dropped one in its `Source:`).",
    },
    ReasonInfo {
        reason: "CYCLE",
        meaning: "the change named by `changes link --replaced-by` was itself replaced by this one, directly or through others; nothing was written",
        fix: "Name a change this one did not replace, or take the wrong record off with `canon changes unlink <change> --replaced-by <change>`.",
    },
    ReasonInfo {
        reason: "DROPPED",
        meaning: "the change was dropped, which is final: `canon changes reopen` does not bring it back",
        fix: "Write a new change with `canon changes create` and name the dropped change in its `Source:`.",
    },
    ReasonInfo {
        reason: "NOT_DEFERRED",
        meaning: "`canon changes reopen` was asked for a change that is not deferred (it was never closed, or it was reopened already)",
        fix: "Reopen only a change `canon query --kind change_state --status deferred` lists.",
    },
    ReasonInfo {
        reason: "SELF_REPLACE",
        meaning: "`changes link --replaced-by` named the change itself; nothing was written",
        fix: "Name the change that replaced it.",
    },
    ReasonInfo {
        reason: "SHIPPED",
        meaning: "the change already shipped (a subject moved to shipped with it on its change list after its brief was approved), or canon cannot read the move or approval history to rule that out, so it cannot be deferred or dropped",
        fix: "Write a new change that removes the behavior (`canon changes create`, naming this change in its `Source:`); a shipped change is not closed. On a shallow clone, fetch the full history (`git fetch --unshallow`) and run the command again.",
    },
];

const SUBJECT_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "APPROVED_BRIEF",
        meaning: "the change carries an approved brief, which is the subject's approved scope, so it stays adopted",
        fix: "Leave the change adopted, unadopt only a change nobody approved, or, to take an approved change out of the plan, have a human decide with `canon changes defer` or `canon changes drop`.",
    },
    ReasonInfo {
        reason: "FLOW_TAGGED",
        meaning: "a scenario the subject owns is tagged `@flow:<change>.*`, so unadopting the change would make it fall back to an older approval",
        fix: "Remove or retag the `@flow:<change>.*` tags on those scenarios first, then unadopt again.",
    },
    ReasonInfo {
        reason: "TRANSITION",
        meaning: "the status change is not an allowed transition",
        fix: "Check the subject's status with `canon subjects get` and request an allowed transition.",
    },
];

const SUBJECT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "FALSE_SUCCESS",
        meaning: "a scenario the transition rests on has a latest audit that is `refuted`: an external evaluator found its declared success false, and a `faithful` verdict does not override it",
        fix: "Fix the behavior the audit refuted, re-attest it, record the evaluator's new audit (`canon evidence audit <SCENARIO_ID>`), then run `canon subjects move` again.",
    },
    ReasonInfo {
        reason: "MALFORMED_EVIDENCE",
        meaning: "a record the gate reads to judge the transition does not parse or lacks a required field, so it counts as no evidence and the gate fails closed",
        fix: "Fix or remove the record `error.details` names, then run `canon subjects move` again.",
    },
    ReasonInfo {
        reason: "OPEN_BLOCKER",
        meaning: "an open `blocker` finding sits on a change the subject adopts, and the review policy blocks the transition on open findings",
        fix: "Close the blocker finding (`canon findings close`) once it is fixed, then run `canon subjects move` again.",
    },
    ReasonInfo {
        reason: "REVIEW_ROUND_CAP",
        meaning: "a change the subject answers for holds a review round past the policy's `max_rounds` that no escalated record covers (`review-round-cap`); a status override does not waive it",
        fix: "Escalate the open blockers to the human, record the next round of that stage with `--escalation <ref>` naming the decision (`canon reviews brief` or `canon findings create`), then run `canon subjects move` again.",
    },
];

const UPSTREAM_UNAVAILABLE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MOVING_IN",
        meaning: "the repository is closed while its records are brought in: nothing is read or written",
        fix: "Wait until the server's operator opens it, then run the same command again.",
    },
    ReasonInfo {
        reason: "RECORDS_FETCHING",
        meaning: "the canon server is fetching the records of the repository from the git host: nothing is read or written until all of them are there",
        fix: "Wait a moment, then run the same command again.",
    },
    ReasonInfo {
        reason: "RECORDS_FETCH_FAILED",
        meaning: "the canon server could not fetch the records of the repository from the git host and tries again by itself: nothing is read or written",
        fix: "Run the same command again later; whoever runs the server finds the cause in its log.",
    },
];

const REPORT_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "STALE",
    meaning: "`report check` found the report missing or out of date",
    fix: "Run `canon report build` or `canon report snapshot` to refresh the report.",
}];

const REVIEW_ARGUMENT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ESCALATION_SHAPE",
        meaning: "`reviews brief --escalation` is blank, more than one line, or none of `GT-<number>`, `MEM-<id>`, an `https://` URL and the `guillotine#<digits>` an older record holds; nothing was written",
        fix: "Pass the reference of the human's decision in one of the three shapes.",
    },
    ReasonInfo {
        reason: "ESCALATION_UNNEEDED",
        meaning: "`reviews brief --escalation` was given for a round within the policy's `max_rounds`, or the policy sets no cap: an escalation is recorded only when it lifts a round past the cap; nothing was written",
        fix: "Drop --escalation and run the command again.",
    },
];

const FINDING_ARGUMENT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ESCALATION_SHAPE",
        meaning: "`findings create --escalation` is blank, more than one line, or none of `GT-<number>`, `MEM-<id>`, an `https://` URL and the `guillotine#<digits>` an older record holds; nothing was written",
        fix: "Pass the reference of the human's decision in one of the three shapes.",
    },
    ReasonInfo {
        reason: "ESCALATION_UNNEEDED",
        meaning: "`findings create --escalation` was given for a round within the policy's `max_rounds`, or the policy sets no cap: an escalation is recorded only when it lifts a round past the cap; nothing was written",
        fix: "Drop --escalation and run the command again.",
    },
];

const REVIEW_ROUND_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BACKWARD",
        meaning: "the round is lower than the highest round already recorded for the change in its stage (plan reviews and plan-stage findings, or code-stage findings, staged ones included), or a plan review repeats the highest plan round for a brief digest no plan review of that round bound; an escalation does not lift it",
        fix: "Record the round the message names: the highest one again (a finding, or a plan review of a digest already reviewed at it) or the next one.",
    },
    ReasonInfo {
        reason: "OVER_CAP",
        meaning: "the round is past the policy's `max_rounds` for its stage and the call names no escalation; the team rule sends the open blockers to the human after the last round",
        fix: "Escalate to the human, then record the round again with `--escalation <ref>` naming the decision (`GT-<number>`, `MEM-<id>` or an `https://` URL).",
    },
];

const FINDING_ROLE_DENIED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "SELF_REVIEW",
    meaning: "the session recorded evidence of what the blocker is about and another session raised the blocker, so it would drop the objection to its own work, whatever role it declares; the finding stays open",
    fix: "Have an independent reviewer close it from its own session (`--as reviewer --session <the reviewer's session>`), or close it as `fixed` if you fixed it.",
}];

const EVIDENCE_DENIED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "SELF_REVIEW",
    meaning: "the recorder, by actor or session, is on record as having looked at the fix of a blocker that still waits for its first evidence of this scenario since it was closed; that evidence would make them the author of what they read; nothing was written",
    fix: "Whoever fixed it, or CI, records this run; after that the same recorder may record evidence of the scenario. A recorder that wrote the fix has another session look at it.",
}];

const REVIEW_DENIED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "SELF_REVIEW",
        meaning: "the reviewing session matches a session that attested the target evidence or authored the target change's brief; nothing was written",
        fix: "Have an independent reviewer in a separate session run `canon reviews scenario` or `canon reviews change` (clear inherited harness session variables if starting a separate session).",
    },
    ReasonInfo {
        reason: "SESSION_REQUIRED",
        meaning: "a signed `reviews scenario` or `reviews change` was invoked without a session (`--session`, `CANON_SESSION`, or a harness session variable); nothing was written",
        fix: "Run from an independent session and pass `--session <your session id>`, set `CANON_SESSION`, or run under a harness that sets `PI_SESSION_ID`, `CLAUDE_SESSION_ID`, or `ANTIGRAVITY_CONVERSATION_ID`.",
    },
];
const CODES: &[CodeInfo] = &[
    CodeInfo::of("ACTOR_DENIED", Condition::Denied, "this leaf records a human's decision (`briefs approve`, `policy approve`, `divergences accept`, `changes defer`, `changes drop`, `changes reopen`, a `migrate --commit` that re-binds `Approved:` lines), so an agent role (planner, implementer, reviewer, orchestrator declared with --as or CANON_ROLE) is refused unless it relays the human's explicit answer with --relayed-via, and a repo whose canon.yaml says `approval: { relay: deny }` refuses that too", "Show the human what they approve (`canon briefs get <change> --body` for a brief), ask with the harness question tool, and only on their explicit approval run the call again with --relayed-via <tool>, --actor, --approver and --note (a brief approval then takes the text `briefs get --body` showed; `changes defer`, `changes drop` and `changes reopen` take --reason, the human's words, in place of --note). Where canon.yaml says `approval: { relay: deny }`, the human runs the call in their own shell (or on the dashboard for a brief). Never remove your role (`env -u CANON_ROLE`, dropping --as) to run it yourself.", &[]),
    CodeInfo::of("ADAPTER_AUTHORIZATION_FAILED", Condition::Failed, "`adapter-authorize` read the response and its answer is that execution is not authorized: the check's negative answer, its result in data", "Have the adapter return a response that authorizes execution, or do not run the command through this adapter.", &[]).verdict(),
    CodeInfo::of("ADAPTER_FILE_DENIED", Condition::Denied, "the adapter response file exists but this user may not read it", "Make the --response file readable by this user, then run the command again.", &[]),
    CodeInfo::of("ADAPTER_FILE_INVALID", Condition::Invalid, "the adapter response file cannot be used as a response: it is not a file or not UTF-8 text, or (for `adapter-authorize`) it breaks a rule of the response envelope", "Run `canon adapter-validate --response <file>` to see which rule the response breaks, fix the response, then run the command again.", &[]),
    CodeInfo::of("ADAPTER_FILE_NOT_FOUND", Condition::NotFound, "the adapter response file does not exist", "Pass --response naming an existing response file.", &[]),
    CodeInfo::of("ADAPTER_FILE_UNAVAILABLE", Condition::Unavailable, "the adapter response file exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("ADAPTER_VALIDATION_FAILED", Condition::Failed, "`adapter-validate` read the response and it breaks a rule of the envelope: the check's negative answer", "Fix the response envelope the message names, then run `canon adapter-validate` again.", &[]).verdict(),
    CodeInfo::of("APPROVAL_INVALID", Condition::Invalid, "the human's answer an approval records is blank or not one line: `briefs approve` got an empty or multi-line --approver or --note, `policy approve` got a blank --approver, or `changes defer`, `changes drop` or `changes reopen` got a blank or multi-line --approver, or `workflows retire --commit` or `findings settle --commit` names no --approver", "Pass the human's own answer, each one non-empty line: --approver and --note to `canon briefs approve`, --approver to `canon policy approve`, --approver and --reason to `canon changes defer|drop|reopen`.", &[]),
    CodeInfo::of("ARTIFACTS_DIGEST_INVALID", Condition::Invalid, "a digest an artifact record carries is not 64 lowercase hex characters, so no path was built and nothing was stored", "A recorded digest must be 64 lowercase hex characters; fix or re-create the record, then run the command again.", &[]),
    CodeInfo::of("ARTIFACTS_PRUNE_INCOMPLETE", Condition::Incomplete, "`artifacts prune --commit` deleted some blobs and then stopped, because a later local blob could not be removed; what it deleted stays deleted and no blob a record binds was touched (`data` says what was deleted, the reason says what stopped it)", "Read what was done first (the first `meta.next` step), deal with what the reason names, then preview and commit a new plan; the same `--commit --plan-digest` is refused as `PLAN_STALE`.", ARTIFACTS_PRUNE_INCOMPLETE_REASONS),
    CodeInfo::of("ARTIFACTS_STORE_DENIED", Condition::Denied, "the local artifact store directory (`.canon/artifacts` or `.canon/artifacts/sha256`) exists but this user may not read or enter it; nothing was written or moved", "Make `.canon/artifacts/sha256` and the directory above it readable and writable by this user, then run the command again.", &[]),
    CodeInfo::of_retryable("ARTIFACTS_STORE_FAILED", Condition::Failed, true, "writing a blob to the artifact store failed and nothing it wrote was kept: a record or batch that bound the file was rolled back, or no blob had been stored yet", "Check that the artifact store is writable and has space, then run the command again.", &[]),
    CodeInfo::of_retryable("ARTIFACTS_STORE_INCOMPLETE", Condition::Incomplete, true, "`artifacts store` stored some blobs and then a later write or check of the store failed; the stored blobs stay and a repeat of the same call stores the rest; the reason is the code of the step that failed", "Read what was stored first (the first `meta.next` step), check that the artifact store is writable and reachable and has space, then run the same command again to store the rest.", ARTIFACTS_STORE_INCOMPLETE_REASONS),
    CodeInfo::of("ARTIFACTS_STORE_INVALID", Condition::Invalid, "the local artifact store directory (`.canon/artifacts/sha256`) is not a real directory: a symlink, a regular file or a path that is no directory stands there, so writing through it could land outside the store; nothing was written", "Replace `.canon/artifacts/sha256` with a real directory, then run the command again.", &[]),
    CodeInfo::of("ARTIFACTS_STORE_REQUIRED", Condition::Required, "canon.yaml says `attachments: lfs` and git-lfs is not usable: `git lfs version` fails or `git config filter.lfs.clean` has no value; nothing was written, and waiting does not help", "Install git-lfs and run `git lfs install`, or set `attachments: git` in the `storage:` section of canon.yaml, then run the command again.", &[]),
    CodeInfo::of("ARTIFACTS_STORE_UNAVAILABLE", Condition::Unavailable, "the artifact store could not be opened before any blob was written: another canon process holds the store lock, or the system failed the open in a way a repeat can pass; nothing was written", "Wait for the other canon process, then run the command again.", &[]),
    CodeInfo::of("ARTIFACTS_VERIFY_FAILED", Condition::Failed, "a bound file is missing from the artifact store or altered; data.problems names each", "Restore or re-store each file listed in data.problems, then run `canon artifacts verify` again.", &[]).verdict(),
    CodeInfo::core("AUTHENTICATION_REQUIRED", "the canon server did not accept the token canon sent, or canon keeps none for it (HTTP 401); nothing was written. A command on the files here takes no token and never answers this code", "Keep a token for the server with `canon login --server <URL> --token-stdin`, then run the command again.", &[]),
    CodeInfo::core("BATCH_INCOMPLETE", "an `--input` batch stopped during execution: an item failed after preflight; `field` identifies its index, `data.items` gives the items' statuses and the failure, and later items were skipped", "Read `data.items` to see which items were written, fix the failed item, then run the batch again; items already written are reported `unchanged`.", &[]),
    CodeInfo::of("BLOCK_TARGET_NOT_FOUND", Condition::NotFound, "`works block --on` names a work id that does not exist in this repository; nothing was recorded", "`canon works list` shows the works there are; pass an existing work id to `--on`.", &[]),
    CodeInfo::of("BRIEF_APPROVAL_INCOMPLETE", Condition::Incomplete, "`briefs approve` stopped while approving several changes; `data.approvals` records each change's outcome, and `reason` names the error that stopped it", "Read the first `meta.next` step, fix the failed approval, then retry; previously written approvals are reported `unchanged`.", BRIEF_APPROVAL_INCOMPLETE_REASONS),
    CodeInfo::of("BRIEF_APPROVAL_REQUIRED", Condition::Required, "an attestation was refused because the subject's brief has no human approval; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Have the human approve the subject's brief with `canon briefs approve` before attesting.", &[]),
    CodeInfo::of("BRIEF_APPROVAL_STALE", Condition::Stale, "an approved brief was edited after its approval and the approval is void: the scope a person approved changed (User flow, Out of scope or the kind of the brief), or the brief was marked, after a delegated approval, as touching a risk the delegation keeps for a person; any other edit leaves the approval standing (the warning BRIEF_APPROVAL_CARRIED), and an edit of Materials or the title is none; under advisory mode the refusal is a warning with this code", "Read the changed sections in the refusal or `canon briefs get <change>`, then restore their text, or have the human review the brief and run `canon briefs approve` again.", &[]),
    CodeInfo::of("BRIEF_CHECK_FAILED", Condition::Failed, "`briefs check` ran and its answer is that the brief fails the check", "Resolve every blocker finding in data.findings, then run `canon briefs check` again.", BRIEF_CHECK_FAILED_REASONS).verdict(),
    CodeInfo::of("BRIEF_DENIED", Condition::Denied, "the brief file exists but this user may not read it", "Make brief.md readable by this user, then run the command again.", &[]),
    CodeInfo::of("BRIEF_INVALID", Condition::Invalid, "the brief cannot be used as it stands: a path that is no file or text that is not UTF-8 stands where brief.md belongs, it has blocker findings, or its text cannot take an `Approved:` line; findings of a rule the policy keeps at `warn` are a warning with this code, and the brief is approved", "Make brief.md a UTF-8 text file, resolve the blocker findings (`canon briefs check` lists them) or close the open code fence in the brief text, then run the command again.", BRIEF_INVALID_REASONS),
    CodeInfo::of("BRIEF_MIGRATION_REQUIRED", Condition::Required, "a command that writes and judges a change brief was refused because that brief is in the format canon 0.30 and earlier wrote (`canon:` comments or shipped Korean headings); nothing was written", "Run `canon migrate --json` to preview the rewrite; the human runs `canon migrate --commit --plan-digest <digest>` when the plan re-binds an `Approved:` line.", &[]),
    CodeInfo::of("BRIEF_NOT_FOUND", Condition::NotFound, "the named change has no brief", "Pass the id of a change that has a brief; `canon status` lists the changes.", &[]),
    CodeInfo::of("BRIEF_PAGE_STALE", Condition::Stale, "a person's own approval (on a page, or `briefs approve --digest`) names a brief that differs from the copy the person read; nothing was recorded", "Read the brief as it is now (reload the page), then approve it again.", &[]),
    CodeInfo::of("BRIEF_REQUIRED", Condition::Required, "no live change has a brief", "Run `canon changes create` to create a change with a brief.", &[]),
    CodeInfo::of("BRIEF_UNAVAILABLE", Condition::Unavailable, "the brief file exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("BRIEF_WRITE_FAILED", Condition::Failed, "the brief file could not be written", "Check that the brief file and its directory are writable, then run the command again.", &[]),
    CodeInfo::of("CANON_TIMEOUT", Condition::Timeout, "the canon server stopped a command that did not answer in the time one call gets; nothing of it was kept", "Run the same command again; tell whoever runs the server if it times out again.", &[]),
    CodeInfo::of("CHANGE_ADOPTION_INCOMPLETE", Condition::Incomplete, "an adoption or unlink stopped between its two records, after the first was written, so the subject and the change disagree about their link; the hint names the command that finishes it", "Run the repair command named in the hint to finish the link between the change and its subject.", CHANGE_ADOPTION_INCOMPLETE_REASONS),
    CodeInfo::of("CHANGE_ARGUMENT_INVALID", Condition::Invalid, "a `change` argument is wrong: `changes create` could not build a brief from its arguments, or `changes defer`, `changes drop` or `changes reopen` was given a blank or multi-line `--reason` or `--ref`", "Correct the arguments to `canon changes create`, `canon changes defer`, `canon changes drop` or `canon changes reopen` (`canon schema changes` lists them): `--reason` and each `--ref` are one non-blank line.", &[]),
    CodeInfo::of("CHANGE_CONFLICT", Condition::Conflict, "the change's state does not allow the call: it already shipped, it is already deferred or dropped, it was dropped (final), or it is not deferred, or `changes link --replaced-by` names the change itself or one it replaced; nothing was written (the reason, `SHIPPED`, `CLOSED`, `DROPPED`, `NOT_DEFERRED`, `SELF_REPLACE` or `CYCLE`, names which)", "Read the reason: a shipped change is not closed (write a new change that removes the behavior), a closed change is reopened by a human with `canon changes reopen` (a dropped one is replaced by a new change), only a deferred change reopens, and a replacement names another change that this one did not replace.", CHANGE_CONFLICT_REASONS),
    CodeInfo::of("CHANGE_EXISTS", Condition::Exists, "a change (or its archive) already uses that slug", "Choose a different slug for the new change, or work on the existing one.", &[]),
    CodeInfo::of("CHANGE_NOT_FOUND", Condition::NotFound, "the named change has no record", "Pass the id of a change that exists; `canon ingest-plans` imports a change from its plan document, then `canon subjects adopt` links it to its subject.", &[]),
    CodeInfo::of("CHANGE_REQUIRED", Condition::Required, "several live changes have a brief; pass the change id as the operand", "Pass the id of the change you mean as the operand.", &[]),
    CodeInfo::of("CI_ENV_REQUIRED", Condition::Required, "`evidence add-all --from-ci` or `ci-runs add --from-ci` found no GitHub Actions environment: `GITHUB_ACTIONS` is not `true`, or `GITHUB_RUN_ID`, `GITHUB_RUN_ATTEMPT` (a whole number), `GITHUB_SERVER_URL`, `GITHUB_REPOSITORY` or `GITHUB_SHA` is empty; the message names every missing or invalid variable", "Run the command in a GitHub Actions job that sets the variables the message names; outside CI, drop `--from-ci` (the record then names no CI run).", &[]),
    CodeInfo::of("CI_RUN_PR_CONFLICT", Condition::Conflict, "`ci-runs add --from-ci` was invoked on a pull-request event (`GITHUB_EVENT_NAME` is `pull_request` or `pull_request_target`); partial pull-request runs are not recorded as full default-branch CI runs", "Run `canon ci-runs add --from-ci` from the default-branch push or scheduled full-suite workflow, not from a pull-request workflow.", &[]),
    CodeInfo::of("CI_WORKTREE_CONFLICT", Condition::Conflict, "`evidence add-all --from-ci` or `ci-runs add --from-ci` found that the work tree's code differs from `HEAD`'s, so the record's code tree would be no commit's (the usual cause is a report file `.gitignore` does not hide)", "Write the report to a gitignored directory or under `.canon/`, or list it in `code.exclude`, and run the command again on a clean checkout.", &[]),
    CodeInfo::of("COMMIT_NOT_FOUND", Condition::NotFound, "the canon server cannot get the commit the command names from the product repository; nothing was written", "Push the commit to the product repository, or correct it, then run the command again.", &[]),
    CodeInfo::of("COMMIT_REQUIRED", Condition::Required, "a command needed a commit and the directory is not a git work tree or has no commits", "Run the command inside a git work tree that has at least one commit.", &[]),
    CodeInfo::of("CONFIG_CHECK_FAILED", Condition::Failed, "`init-check` ran and a present canon.yaml section fails its loader", "Fix each section `data.sections` marks FAIL, then run `canon init-check` again.", &[]).verdict(),
    CodeInfo::of("CONFIG_DENIED", Condition::Denied, "canon.yaml or a policy file exists but this user may not read it", "Make the file the error names readable by this user, then run the command again.", &[]),
    CodeInfo::of("CONFIG_EXISTS", Condition::Exists, "canon.yaml already exists and there is nothing else to refresh; `demo-init` refuses any directory that holds one", "Nothing to do: canon.yaml already exists; run `canon init-check` to verify it, or `canon demo-init` in a directory without one.", &[]),
    CodeInfo::of("CONFIG_INVALID", Condition::Invalid, "canon.yaml or a policy file a person edits is present but unusable: it does not parse, it is a directory, or a section of it is malformed (the reason, when there is one, names which); a file this user may not read is CONFIG_DENIED", "Fix canon.yaml (`canon init-check` names the problem), or the section the reason names (`DASHBOARD`: the dashboard section of canon.yaml; `POLICY`: the adapter policy in .canon/policy.yaml; `SPECS`: the `specs:` section; `PLANS`: a removed plan dialect in `plans.sources`; `ARTIFACTS`: a removed key of the `artifacts:` section; `BRIEFS`: the key the message names in the `briefs.require_refs` section; `SKILLS`: the `skills:` section; `STORAGE`: the key the message names in the `storage:` section, or a removed key, which `canon migrate` rewrites), then run the command again.", CONFIG_INVALID_REASONS),
    CodeInfo::of("CONFIG_REQUIRED", Condition::Required, "canon.yaml does not exist", "Run `canon init` or pass --repo <DIR> to a directory holding canon.yaml.", &[]),
    CodeInfo::of("CONFIG_UNAVAILABLE", Condition::Unavailable, "canon.yaml or a policy file exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("CONTEXT_GIT_REQUIRED", Condition::Required, "a context pack needs a git identity that is not available", "Run the command inside a git checkout with a resolvable HEAD and git on the PATH.", &[]),
    CodeInfo::of("CONTEXT_INPUT_INVALID", Condition::Invalid, "a selected context input cannot go into the pack", "Remove the plaintext secret from the selected input or deselect it, then build the pack again.", CONTEXT_INPUT_INVALID_REASONS),
    CodeInfo::of("CONTEXT_INPUT_NOT_FOUND", Condition::NotFound, "a selected context input does not exist", "Create the selected context input or drop it from the selection.", &[]),
    CodeInfo::of("CONTEXT_MANIFEST_INVALID", Condition::Invalid, "the context input manifest has an unsupported version", "Rewrite the context input manifest with a supported version.", &[]),
    CodeInfo::of("CONTEXT_OBJECT_CONFLICT", Condition::Conflict, "an immutable context object already holds different bytes", "Do not overwrite the immutable context object; build a new pack from the current inputs.", &[]),
    CodeInfo::of("CONTEXT_PACK_CORRUPT", Condition::Corrupt, "a context pack that a command other than `context-packs verify` reads is stale or was changed after it was created", "Discard the stale or altered pack and build a new one with `canon context-packs create`. `canon context-packs verify` answers the same condition as a check result with CONTEXT_PACK_VERIFY_FAILED (exit 1).", &[]),
    CodeInfo::of("CONTEXT_PACK_NOT_FOUND", Condition::NotFound, "no context pack with that well-formed id (a malformed id is INPUT_INVALID)", "Pass the id of an existing context pack; `canon context list` shows them.", &[]),
    CodeInfo::of("CONTEXT_PACK_VERIFY_FAILED", Condition::Failed, "`context-packs verify` read the pack and its answer is that the pack does not verify: it is stale or was changed after it was created", "Discard the stale or altered pack and build a new one with `canon context-packs create`. Every other command that reads the pack refuses the same condition with CONTEXT_PACK_CORRUPT (exit 2).", &[]).verdict(),
    CodeInfo::of("CONTEXT_PATH_INVALID", Condition::Invalid, "a selected path is absolute, leaves the repository, or contains a symlink", "Select only repository-relative paths that stay inside the repository and contain no symlink.", &[]),
    CodeInfo::core("CURSOR_INVALID", "`--cursor` is not one this listing issued, was issued for other arguments, or points after a record that is gone; `reason` says which", "Restart the listing without --cursor and page with the cursor it returns.", &atip::cursor::CURSOR_INVALID_REASONS),
    CodeInfo::of("DASHBOARD_FAILED", Condition::Failed, "the dashboard could not start for a reason that is not one of the other DASHBOARD_ codes (an I/O failure)", "Read the I/O error in the message, fix its cause, then start the dashboard again.", &[]),
    CodeInfo::of("DASHBOARD_PORT_UNAVAILABLE", Condition::Unavailable, "the dashboard's port is already bound by another process", "Stop the process holding the port or choose another port, then start the dashboard again.", &[]),
    CodeInfo::of("DASHBOARD_REQUEST_DENIED", Condition::Denied, "a dashboard request came with a Host or Origin that is not the bound address, so it was refused before anything was read", "Open the dashboard at the exact address it is bound to.", &[]),
    CodeInfo::of("DASHBOARD_REQUEST_INVALID", Condition::Invalid, "a dashboard request was not the one the briefs page sends: wrong method, content type, length or body", "Send requests only through the briefs page the dashboard serves.", &[]),
    CodeInfo::of("DASHBOARD_UNSUPPORTED", Condition::Unsupported, "this canon binary embeds no dashboard app and the repo holds no build of canon's own", "Use a canon binary that embeds the dashboard app, or build the dashboard into the repo.", &[]),
    CodeInfo::of("DELEGATION_REQUIRED", Condition::Required, "`workflows retire --delegated` or `findings settle --delegated` found no usable entry (`NO_GRANT`, `POLICY_UNAPPROVED`, a scope reason, `SELF_APPROVAL`) and wrote nothing; or `briefs approve --delegated` found a condition of the policy's delegation not met, so it approved nothing and wrote nothing: `reason` names the first condition not met, in the order the role's entry, the entry's scope (the brief's kind, its declared `touches`, the entry's `when`), the approved policy, a plan review bound to the brief now, that review's verdict, its reviewer against the approving actor, and its open blocker findings", "Meet the condition the reason names (`canon briefs get <change>` says where each entry stands), then run the call again; with no entry for your role, or a brief outside the entry's scope, a human approves the brief, or you relay their answer.", DELEGATION_REQUIRED_REASONS),
    CodeInfo::of("DEMO_REQUIRED", Condition::Required, "`demo-review` ran before `demo-init`", "Run `canon demo-init` before `canon demo-review`.", &[]),
    CodeInfo::of("DEPENDENCY_CYCLE_CONFLICT", Condition::Conflict, "recording this dependency edge would introduce a dependency cycle across works; nothing was recorded", "Inspect the cycle named in the error and settle or remove one of the blocking or waiting edges before retrying.", &[]),
    CodeInfo::of("DIRECTIVE_CONFLICT", Condition::Conflict, "the line cannot be written in this repository; the reason says why; nothing was recorded", "Read the hint: it has the call to make, and the repository to make it in.", DIRECTIVE_CONFLICT_REASONS),
    CodeInfo::of("DIRECTIVE_PART_REQUIRED", Condition::Required, "the parent directive already has numbered sub-parts on record, so opening a work against the bare parent id is refused; nothing was recorded", "Name the specific numbered sub-part (`<id>/<part>`) in `--directive` instead of the bare parent directive.", &[]),
    CodeInfo::of("DISPATCH_ARGUMENT_INVALID", Condition::Invalid, "a dispatch flag combination is invalid", "Remove the conflicting dispatch flags; see `canon schema` for the command's options.", &[]),
    CodeInfo::of("DISPATCH_CONFLICT", Condition::Conflict, "the dispatch run is in a state that cannot take this command: it was already ended, or it is not running", "Start a new run with `canon runs create` if more work is needed.", DISPATCH_CONFLICT_REASONS),
    CodeInfo::of("DISPATCH_MANIFEST_CORRUPT", Condition::Corrupt, "a dispatch manifest canon wrote is not a readable run record (it is not UTF-8 text, it is a directory, or it does not parse), or its run id differs from its file name; the same manifest is a warning when a command only lists runs", "Restore the dispatch manifest as a readable run record, or rename it to match its run id, then run the command again.", &[]),
    CodeInfo::of("DISPATCH_MANIFEST_DENIED", Condition::Denied, "a dispatch manifest exists but this user may not read it", "Make the manifest the error names readable by this user, then run the command again.", &[]),
    CodeInfo::of("DISPATCH_MANIFEST_UNAVAILABLE", Condition::Unavailable, "a dispatch manifest exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("DISPATCH_ROLE_CONFLICT", Condition::Conflict, "--role does not match the --regime's role", "Pass a --role that matches the --regime's role, or change the --regime.", &[]),
    CodeInfo::of("DISPATCH_RUN_NOT_FOUND", Condition::NotFound, "no dispatch manifest for that run id", "Pass the id of an existing dispatch run.", &[]),
    CodeInfo::of("DISPATCH_RUN_UNAVAILABLE", Condition::Unavailable, "another process is closing the run; retry", "Wait a moment and run `canon runs end` again.", &[]),
    CodeInfo::of("DIVERGENCE_ARGUMENT_INVALID", Condition::Invalid, "a divergence flag value is invalid", "Correct the divergence flag value; see `canon schema` for the command's options.", &[]),
    CodeInfo::of("DIVERGENCE_CONFLICT", Condition::Conflict, "the evidence is not divergent, so there is no gap to accept", "Accept only divergent evidence; `canon divergences list` shows candidates.", DIVERGENCE_CONFLICT_REASONS),
    CodeInfo::of("DIVERGENCE_DENIED", Condition::Denied, "this actor may not accept the divergence: the step is not a reviewer's, or the actor or session attested the evidence itself", "Have an independent reviewer, in a session that did not attest the evidence, accept the divergence.", DIVERGENCE_DENIED_REASONS),
    CodeInfo::of("DIVERGENCE_INCOMPLETE", Condition::Incomplete, "`divergences add` staged the divergence record and then the gate refused to promote it; the record stays staged and was not committed; `reason` is the gate's refusal", "Read what was done first (the first `meta.next` step), fix the record the message names, then run `canon gate promote`; do not add the divergence again.", DIVERGENCE_INCOMPLETE_REASONS),
    CodeInfo::of("DIVERGENCE_INVALID", Condition::Invalid, "a divergence candidate breaks a rule of the gate; nothing was written", "Resolve the gate rule the error names, then run `canon gate promote --kind divergence` again.", &[]),
    CodeInfo::of("DOCS_CHECK_FAILED", Condition::Failed, "`docs check` ran and its answer is that one or more design documents fail the check; the result is in data", "Resolve every error finding in data.files, then run `canon docs check` again.", DOCS_CHECK_FAILED_REASONS).verdict(),
    CodeInfo::of("EVIDENCE_APPROVAL_INVALID", Condition::Invalid, "the human approval attached to an attestation is malformed or fails verification", "Attach a well-formed human approval that verifies against the brief.", APPROVAL_INVALID_REASONS),
    CodeInfo::of("EVIDENCE_APPROVAL_REQUIRED", Condition::Required, "an attestation that needs a human approval was given none, or only part of the four approval options", "Pass `--approver`, `--approval-role human`, `--signature-file` and `--approval-at` together.", &[]),
    CodeInfo::of("EVIDENCE_ARGUMENT_CONFLICT", Condition::Conflict, "two `evidence add` arguments contradict each other: one forbids the other", "Drop one of the arguments the error names; `canon schema evidence.add` lists the combinations.", &[]),
    CodeInfo::of("EVIDENCE_ARGUMENT_INVALID", Condition::Invalid, "an `evidence add` argument value is empty, malformed or outside its form", "Correct the argument the error names; `canon schema evidence.add` lists the accepted forms.", &[]),
    CodeInfo::of("EVIDENCE_ARGUMENT_REQUIRED", Condition::Required, "an `evidence add` argument that another needs, or one of a set that needs at least one, is missing", "Pass the argument the error names; `canon schema evidence.add` lists the arguments.", &[]),
    CodeInfo::of("EVIDENCE_BINDING_DENIED", Condition::Denied, "a --report or --file to bind lies outside the repository, or this user may not read it", "Copy the file anywhere under the repository (or make it readable) and bind that path.", &[]),
    CodeInfo::of("EVIDENCE_BINDING_INVALID", Condition::Invalid, "a --report or --file to bind cannot be bound: it is not a file, is too large, is not the report format named, or names no case", "Pass a file the binding rules in the error accept; `canon schema evidence.add` lists the options and their limits.", &[]),
    CodeInfo::of("EVIDENCE_BINDING_NOT_FOUND", Condition::NotFound, "a --report or --file to bind does not exist", "Pass a --report or --file that exists inside the repository.", &[]),
    CodeInfo::of("EVIDENCE_BINDING_STALE", Condition::Stale, "a bound file changed after it was bound, so its bytes no longer match the digest taken first", "Bind the file again so the digest is taken from its current bytes.", &[]),
    CodeInfo::of("EVIDENCE_BINDING_UNAVAILABLE", Condition::Unavailable, "a --report or --file to bind exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call); nothing was bound", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("EVIDENCE_CONTRACT_CONFLICT", Condition::Conflict, "the record's kind and ref differ from the task's typed evidence contract", "Record evidence whose kind and ref match the task's typed evidence contract.", &[]),
    CodeInfo::of("EVIDENCE_DENIED", Condition::Denied, "the evidence was refused because its recorder may not be the one to record it: the reason says why; nothing was written", "Have somebody else, or CI, record the run, as the reason says.", EVIDENCE_DENIED_REASONS),
    CodeInfo::of("EVIDENCE_INCOMPLETE", Condition::Incomplete, "promotion stopped after evidence was staged; `evidence add-all` leaves earlier promotions committed and the remaining records staged, and `reason` names the error that stopped promotion", "Follow the first `meta.next` step, fix the named record or promotion error, then run `canon gate promote` to finish; do not add the evidence again.", EVIDENCE_INCOMPLETE_REASONS),
    CodeInfo::of("EVIDENCE_NOTE_INVALID", Condition::Invalid, "the note carries a fabrication marker or an unsupported verified claim", "Rewrite the note to state only what was actually run, without fabrication markers or unsupported verified claims.", &[]),
    CodeInfo::of("EVIDENCE_REPORT_CONFLICT", Condition::Conflict, "the bound report contradicts the verdict", "Re-run the check so the report supports the verdict, or change the verdict to match the report.", &[]),
    CodeInfo::of("EVIDENCE_REQUIRED", Condition::Required, "an approval or attestation names neither a task nor a scenario, so there is no evidence subject", "Pass --task, --scenario, or both.", &[]),
    CodeInfo::of("EVIDENCE_STALE", Condition::Stale, "the evidence a review or an approval rests on is out of date: the spec, the code or the report changed since it was recorded; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it; `reviews scenario` warns with it that the review it records is of a scenario whose newest evidence is of other steps", "Record the evidence again (`canon evidence add`), then run the command again.", &[]),
    CodeInfo::of("FEATURE_EXISTS", Condition::Exists, "the feature file already exists", "Choose a different feature path or edit the existing file.", &[]),
    CodeInfo::of("FEATURE_PATH_INVALID", Condition::Invalid, "the feature path is under no configured specs.roots entry", "Place the feature under a specs.roots entry in canon.yaml, or add a root that covers it.", &[]),
    CodeInfo::of("FILE_CONFLICT", Condition::Conflict, "the file of a change is not the one `--expected` names: it moved since it was read, or one was expected to be new and is there; nothing was written", "Read the change's files again (`canon files list --parent <change>`), then write with the sha256 it answers.", &[]),
    CodeInfo::of("FILE_INVALID", Condition::Invalid, "a file cannot be held by a change: its name is one canon writes itself or leaves the change's folder, or it is over 25 MiB; nothing was written", "Give the file a plain name beside the brief (`/` written `~`) that canon does not write itself, at most 25 MiB.", &[]),
    CodeInfo::of("FILE_NOT_FOUND", Condition::NotFound, "no file of that name beside the change's brief, or the file `--file` names does not exist; nothing was written", "`canon files list --parent <change>` lists the files a change holds; pass `--file` a path that exists.", &[]),
    CodeInfo::of("FINDING_ARGUMENT_INVALID", Condition::Invalid, "a `finding` argument is empty, malformed or out of range, or `findings create --escalation` is malformed or lifts nothing (the reason names which)", "Correct the `canon findings` argument that is empty, malformed or out of range; for `--escalation`, read the reason.", FINDING_ARGUMENT_INVALID_REASONS),
    CodeInfo::of("FINDING_CONFLICT", Condition::Conflict, "`findings close` cannot move the finding its id names: the finding is still staged and cannot be closed until committed (reason `STAGED`), or the id names two or more different findings (reason `AMBIGUOUS`); or `findings settle` wrote nothing: a named source still exists (`SOURCE_PRESENT`) or the sources cannot be read (`SOURCES_UNREADABLE`)", "Read the reason: commit the staged finding and close it; for an ambiguous id record one of the findings again under the next free seq and remove its old record; for `findings settle`, fix what the reason names and preview again.", FINDING_CONFLICT_REASONS),
    CodeInfo::of("FINDING_EXISTS", Condition::Exists, "a finding already holds that change, round and seq", "Choose an unused seq for that change and round.", &[]),
    CodeInfo::of("FINDING_INCOMPLETE", Condition::Incomplete, "`findings create` or `findings close` staged the finding record and then the gate refused to promote it; the record stays staged and was not committed; `reason` is the gate's refusal", "Read what was done first (the first `meta.next` step), fix the record the message names, then run `canon gate promote`; do not add the finding again.", FINDING_INCOMPLETE_REASONS),
    CodeInfo::of("FINDING_INTRODUCED_REQUIRED", Condition::Required, "a new blocker or should-fix finding names no introducing commit and does not say it is unknown", "Pass --introduced-rev <rev> when the introducing commit was established, or --introduced-unknown when it was not; a note needs neither.", &[]),
    CodeInfo::of("FINDING_NOT_FOUND", Condition::NotFound, "no committed finding at that change, round and seq, or, for `findings settle`, none refers to a missing source `--missing-change` or `--missing-review` names", "Pass the change, round and seq of a committed finding; `canon findings list` shows them. `canon findings settle` without a filter lists the findings with a missing source.", &[]),
    CodeInfo::of("FINDING_REASON_REQUIRED", Condition::Required, "closing a finding as rejected or deferred, and `findings settle --commit`, need a one-line --reason", "Pass a one-line, non-blank --reason.", &[]),
    CodeInfo::of("FINDING_RESOLUTION_REV_CONFLICT", Condition::Conflict, "--resolution-rev was given with a disposition other than fixed", "Drop --resolution-rev, or close the finding as fixed.", &[]),
    CodeInfo::of("FINDING_REVIEW_NOT_FOUND", Condition::NotFound, "--review names no review in the ledger or the archive", "Pass the review id that `canon reviews scenario`, `canon reviews change` or `canon reviews brief` printed; `canon query --kind review` shows the ids.", &[]),
    CodeInfo::of("FINDING_ROLE_DENIED", Condition::Denied, "`findings close` was asked for `rejected` or `deferred` by a call that declares no role, or one other than `reviewer` (--as, CANON_ROLE or --role), or by the session that recorded evidence of what another session's blocker is about (the reason says so); overturning a finding is the reviewer's, nothing was written and the finding stays open", "Leave the finding to a reviewer, who closes it with `--as reviewer` from its own session; close it as `fixed` if you fixed it.", FINDING_ROLE_DENIED_REASONS),
    CodeInfo::of("FORMAT_CHECK_FAILED", Condition::Failed, "`format` found spec-corpus violations; data.violations names each", "Fix each violation listed in data.violations, then run `canon format` again.", &[]).verdict(),
    CodeInfo::of("GATE_CHECK_FAILED", Condition::Failed, "the evidence gate found violations; data.violations names each", "Fix each violation listed in data.violations, then run the gate again.", &[]).verdict(),
    CodeInfo::of("GATE_DIFF_INVALID", Condition::Invalid, "`--diff` of `gate check` or `items replace` received an invalid git revision range, or git could not read it in this repository; nothing was checked or written", "Pass a valid git revision range (such as `origin/main..HEAD` or `<base>..<head>`) inside a git repository.", &[]),
    CodeInfo::of("HOOKS_FILE_CONFLICT", Condition::Conflict, "a hook file under `.claude` or `.codex`, or the directory it needs, conflicts with what the install must write there; nothing was written", "Move aside whatever occupies the hook path (a directory where the file belongs, a file where its directory belongs), then run the install again.", &[]),
    CodeInfo::of("HOOKS_FILE_DENIED", Condition::Denied, "a hook file under `.claude` or `.codex` cannot be read or created by this user; nothing was written", "Make the hook files and their directories readable and writable by this user, then run the install again.", &[]),
    CodeInfo::of("HOOKS_FILE_UNAVAILABLE", Condition::Unavailable, "a hook file under `.claude` or `.codex` exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call); nothing was written", "Wait a moment, then run the install again.", &[]),
    CodeInfo::of("HOOKS_INSTALL_INCOMPLETE", Condition::Incomplete, "`gate install-hooks` wrote a hook file and then could not write the next file or the pre-commit script; what it wrote stays", "Read what was written first (the first `meta.next` step), check that the path the message names is writable, then run `canon gate install-hooks` again.", HOOKS_INSTALL_INCOMPLETE_REASONS),
    CodeInfo::of("HOOKS_REPO_INVALID", Condition::Invalid, "--repo of `gate install-hooks` is not an existing directory; nothing was written", "Pass --repo naming an existing directory.", &[]),
    CodeInfo::core("IDEMPOTENCY_KEY_CONFLICT", "the `--idempotency-key` was already recorded for a different payload; nothing was written", "Reuse the key only for the identical request, or choose a fresh `--idempotency-key` for a different payload.", &[]),
    CodeInfo::of("INGEST_FAILED", Condition::Failed, "an ingest command failed", "Read the error message, fix the named source or input, then run the ingest again.", &[]),
    CodeInfo::of("INGEST_SOURCE_INVALID", Condition::Invalid, "an `ingest-plans` source was malformed and persisted nothing; check its root", "Fix the malformed plan source under its configured root, then run `canon ingest-plans` again.", &[]),
    CodeInfo::of("INIT_AGENTS_MD_CONFLICT", Condition::Conflict, "AGENTS.md cannot take the canon block without overwriting content", "Move or merge the conflicting AGENTS.md content by hand, then run `canon init` again.", &[]),
    CodeInfo::of("INIT_INCOMPLETE", Condition::Incomplete, "`init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because `canon skills-install` refuses what it was given; what init wrote stays; `reason` is that refusal", "Read what init wrote first (the first `meta.next` step), act on the fix of the reason, then run `canon skills-install`; do not run `canon init` again.", INIT_INCOMPLETE_REASONS),
    CodeInfo::core("INPUT_CONFLICT", "a flag on the command line and the same key in `--input` disagree", "Give the value once: drop the flag or the key, or make the two equal.", &[]),
    CodeInfo::core("INPUT_INVALID", "the input breaks the command's arguments: the command line does not parse, an option is unknown, a required argument is missing, a value is of the wrong type or outside its set or domain, the arguments break a constraint or a validator of the command, or `--input` cannot be read or framed (empty, not JSON or NDJSON, not an object, a file or stdin that cannot be read, stdin a terminal, an array on a command that takes one object); `field` is the JSON Pointer of the argument at fault (`\"\"` the document as a whole) and `reason` says which", "Correct the argument `field` names (`canon schema <command> --json` lists the arguments, `expected` the valid values when there is a closed set), or pass one JSON object, a JSON array, or a file or `-` with one object per line.", INPUT_INVALID_REASONS),
    CodeInfo::core("INPUT_TOO_LARGE", "the `--input` document is over 8 MiB or a batch is over 10000 elements", "Split the batch into several runs, each under the limit.", INPUT_TOO_LARGE_REASONS),
    CodeInfo::core("INTERNAL", "a bug in canon: a panic or a state canon did not expect; nothing about the command line is at fault", "Report it at https://github.com/monotide-haus/canon/issues with the command line and this error; it cannot be fixed from the command line.", &[]),
    CodeInfo::of("INVENTORY_FAILED", Condition::Failed, "the scenario index could not be built: the record store failed while `inventory sync` was reading or writing records", "Fix the store problem the error names, then run `canon inventory sync` again.", &[]),
    CodeInfo::of("INVENTORY_INCOMPLETE", Condition::Incomplete, "`inventory sync` indexed some spec roots and then stopped on one (violations, duplicate scenarios, or a store failure); the records of the roots before it stay and `data.roots` names each result; the reason says which stopped it", "Read what was done first (the first `meta.next` step and `data.roots`), fix what the reason names, then run `canon inventory sync` again.", INVENTORY_INCOMPLETE_REASONS),
    CodeInfo::of("INVENTORY_INDEX_UNAVAILABLE", Condition::Unavailable, "`inventory sync` could not take the scenario-index lock because another canon process holds it; nothing was written", "Wait for the other canon process, then run `canon inventory sync` again.", &[]),
    CodeInfo::of("INVENTORY_INVALID", Condition::Invalid, "`inventory sync` (or its preview) indexed nothing because a spec root has format violations or declares a scenario twice; nothing was written and `error.details` names each violation and duplicate by root; a sync that indexed an earlier root first is INVENTORY_INCOMPLETE", "Fix each violation `error.details` names (`canon format` repairs what it can), then run `canon inventory sync` again.", INVENTORY_INVALID_REASONS),
    CodeInfo::of("ITEM_DATE_INVALID", Condition::Invalid, "the day `--until` names is past, so the item would not be put off; nothing was recorded", "Name today or a later day (UTC).", &[]),
    CodeInfo::of("ITEM_LINE_CONFLICT", Condition::Conflict, "the lines about items contradict what the call says: a new item leads back to the old one, an item would take its own place, or a dropped item is put off or noted; nothing was recorded", "Read the message: it names the line to write first, `canon items replace <item> --same <item>` for an item that came back.", &[]),
    CodeInfo::of("ITEM_NOT_FOUND", Condition::NotFound, "no item or no source of items has the id that was given", "`canon items list` shows the items and their sources; pass one of those ids.", &[]),
    CodeInfo::of("ITEM_SOURCE_INVALID", Condition::Invalid, "a source of items cannot be read as canon.yaml configures it: a glob that matches no file, a file that is not there, leaves the repository or lies behind a symbolic link, JSON without the list or a member, an id on two items, or a parent that is no item; the message names the file and the place", "Fix the file, or the entry of `items.sources` in canon.yaml, the message names.", &[]),
    CodeInfo::of("LAYOUT_MIGRATION_REQUIRED", Condition::Required, "the spec root uses a pre-0.17 layout, or a command that writes records was refused in a repo whose ledger is laid out by canon 0.29; nothing was written; `canon migrate` moves it", "Run `canon migrate` to preview the move, then apply it as the preview says.", &[]),
    CodeInfo::of("LEDGER_ARCHIVE_INVALID", Condition::Invalid, "`ledger compact` found no archive: the ledger root is not a directory named `ledger`", "Point --ledger-root at a directory named `ledger`, or rename the ledger directory so it has an archive.", &[]),
    CodeInfo::of("LEDGER_COMPACT_INCOMPLETE", Condition::Incomplete, "a compaction moved some superseded versions to the archive and then stopped, on a read of the ledger or a move that failed: what moved stays moved; the reason is the code of the step that failed", "Read what was done first (the first `meta.next` step), fix the problem the error names, then preview with `canon ledger compact` and move the rest with `--commit --plan-digest <PLAN_DIGEST>` (the same digest is stale now).", LEDGER_COMPACT_INCOMPLETE_REASONS),
    CodeInfo::of("MIGRATION_CONFLICT", Condition::Conflict, "`migrate` refused because paths it moves have uncommitted changes, staged records or an unfinished migration journal, or because the clone lacks the history an old review is judged against", "Commit or stash uncommitted changes, drain staged records with `canon gate promote`, resume or abort the in-progress migration journal, or complete the clone's history.", MIGRATION_CONFLICT_REASONS),
    CodeInfo::of("MIGRATION_DENIED", Condition::Denied, "`migrate` cannot use the scratch directory its preview needs, so it cannot judge the renamed ledger; nothing was written", "Make the system temporary directory writable by this user, then run `canon migrate` again.", &[]),
    CodeInfo::of("MIGRATION_INCOMPLETE", Condition::Incomplete, "`migrate` stopped after it had begun changing the repo; what it changed stays changed; the reason says where it stopped (`STOPPED` while moving, `INDEX` while rebuilding the scenario index, `PINS` while pinning the reviews)", "Read what was done first (the first `meta.next` step), act on the fix of the reason, then run `canon migrate` again to finish the rest.", MIGRATION_INCOMPLETE_REASONS),
    CodeInfo::of("MIGRATION_INVALID", Condition::Invalid, "`migrate` cannot move the repository: its layout, fixity check, approval fold, or reference map failed; nothing was written or changes were rolled back", "Fix the problem the error names, then run `canon migrate` again.", MIGRATION_INVALID_REASONS),
    CodeInfo::of("MIGRATION_REQUIRED", Condition::Required, "this repository holds unmigrated pre-0.58b records, legacy `Approved:` lines, `approval-relay.json`, or retired SSH approvals, or `.canon/format` names a format newer than this canon reads; ordinary commands are refused until the migration completes or canon is upgraded", "For older records preview with `canon migrate --json` and commit with `canon migrate --commit --plan-digest <digest>`; for a newer format upgrade canon.", &[]),
    CodeInfo::of("MIGRATION_UNAVAILABLE", Condition::Unavailable, "`migrate` could not read or write the files of its preview because the system failed the call in a way a repeat can pass (an I/O error, an interrupted or timed-out call); nothing was written", "Wait a moment, then run `canon migrate` again.", &[]),
    CodeInfo::of("MILESTONE_NOT_FOUND", Condition::NotFound, "no milestone of the roadmap has the id that was given", "`canon milestones list` shows the milestones; pass one of those ids.", &[]),
    CodeInfo::core("OPERATION_NOT_FOUND", "a command word is not in canon's command tree, or `canon schema` was given a path canon does not have; `expected` lists the valid words at that position", "Run one of the commands `expected` lists; `canon schema` lists every command path.", &[]),
    CodeInfo::core("OPERATION_REQUIRED", "the bare tool or a command group was run without a command; `expected` lists the commands of that level", "Run one of the commands `expected` lists; `canon schema` lists every command.", &[]),
    CodeInfo::of("OWNER_DENIED", Condition::Denied, "the canon server accepted the token, and it is not for repositories of that owner; nothing was written", "Use a token for that owner, or ask whoever runs the server for one.", &[]),
    CodeInfo::of("PLAN_CORPUS_DENIED", Condition::Denied, "a plan document the plan sources name exists but this user may not read it", "Make the plan document the error names readable by this user, then run the command again.", &[]),
    CodeInfo::of("PLAN_CORPUS_INVALID", Condition::Invalid, "a plan document the plan sources name cannot be used to resolve the task: it is not a file or not UTF-8 text", "Fix the plan sources configured in canon.yaml so every document is a readable text file.", &[]),
    CodeInfo::of("PLAN_CORPUS_UNAVAILABLE", Condition::Unavailable, "a plan document the plan sources name exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("PLAN_DOCUMENT_INVALID", Condition::Invalid, "the plan document has no row for the task, so there is nothing to flip; the plan document is a file people edit", "Restore the task's row in its plan document, then run `canon tasks done` again.", &[]),
    CodeInfo::of("PLAN_SOURCES_REQUIRED", Condition::Required, "the repository configures no plan sources", "Configure plan sources in canon.yaml, then run the command again.", &[]),
    CodeInfo::core("PLAN_STALE", "the plan recomputed under `--commit` no longer has the `--plan-digest` the preview printed, or a journal's disk/SQLite state no longer matches before/after fingerprints; nothing was written", "Run the command again without --commit to preview the new plan, then act with `--commit --plan-digest <PLAN_DIGEST>`.", PLAN_STALE_REASONS),
    CodeInfo::of("PLUGIN_REQUIRED", Condition::Required, "`plugins sync` needs a plugin that is installed under `.canon/plugins/`, has an overlay source registered for it and declares an overlay; one of these is missing and nothing was written (a candidate that cannot be written is PLUGIN_SYNC_INCOMPLETE)", "Install the plugin and check that it declares an overlay, then run `canon plugins sync` again.", &[]),
    CodeInfo::of("PLUGIN_SYNC_INCOMPLETE", Condition::Incomplete, "`plugins sync` wrote some candidates and could not write others; the ones it wrote stay and data.roots names each error", "Read what was done first (the first `meta.next` step and `data.roots`), fix each error listed in data.roots, then run `canon plugins sync` again.", PLUGIN_SYNC_INCOMPLETE_REASONS),
    CodeInfo::of("POLICY_APPROVAL_CORRUPT", Condition::Corrupt, "`.canon/policy.approval.json` cannot be parsed, so the policy in force cannot be checked against its approval; shipping or reopening a subject, or approving a brief, is refused with nothing written, and `--override-reason` does not waive it", "Restore or repair `.canon/policy.approval.json` (git keeps it), or have the human run `canon policy approve` again, then ship, reopen or approve the brief again.", &[]),
    CodeInfo::of("POLICY_APPROVAL_DENIED", Condition::Denied, "`.canon/policy.approval.json` exists but this user may not read it, so the policy in force cannot be checked against its approval; shipping or reopening a subject, or approving a brief, is refused with nothing written, and `--override-reason` does not waive it", "Make `.canon/policy.approval.json` readable by this user (or restore it from git), then ship, reopen or approve the brief again.", &[]),
    CodeInfo::of("POLICY_APPROVAL_FAILED", Condition::Failed, "the policy approval could not be written: the write of `.canon/policy.approval.json` failed", "Check that .canon is writable, then have the human run `canon policy approve` again.", &[]),
    CodeInfo::of("POLICY_APPROVAL_STALE", Condition::Stale, "`.canon/policy.yaml` differs from the bytes a human approved; shipping or reopening a subject refuses until it is re-approved or restored, and `--override-reason` does not waive it", "Restore `.canon/policy.yaml` to the approved bytes, or have the human run `canon policy approve` again.", &[]),
    CodeInfo::of("POLICY_APPROVAL_UNAVAILABLE", Condition::Unavailable, "`.canon/policy.approval.json` exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call), so the policy in force cannot be checked against its approval; shipping or reopening a subject, or approving a brief, is refused with nothing written, and `--override-reason` does not waive it", "Wait a moment, then ship, reopen or approve the brief again.", &[]),
    CodeInfo::of("POLICY_DENIED", Condition::Denied, "`policy approve` found `.canon/policy.yaml` but this user may not read it; nothing was written", "Make `.canon/policy.yaml` readable by this user, then have the human run `canon policy approve` again.", &[]),
    CodeInfo::of("POLICY_INVALID", Condition::Invalid, "`policy approve` found a policy file that is no policy, or a path that is no file, where `.canon/policy.yaml` belongs; nothing was written. A policy file this user may not read is POLICY_DENIED", "Make `.canon/policy.yaml` a valid policy file, then have the human run `canon policy approve` again.", &[]),
    CodeInfo::of("POLICY_REQUIRED", Condition::Required, "`policy approve` found no policy file to approve; nothing was written", "Write a policy with `canon init`, then have the human run `canon policy approve` again.", &[]),
    CodeInfo::of("POLICY_UNAVAILABLE", Condition::Unavailable, "`policy approve` found `.canon/policy.yaml` but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call); nothing was written", "Wait a moment, then have the human run `canon policy approve` again.", &[]),
    CodeInfo::of("PROMOTION_FAILED", Condition::Failed, "a staged record was written but promoting it to the ledger failed; nothing reached the ledger and the record stays staged, where `gate promote` takes it", "Fix the ledger problem the error names, then run `canon gate promote` again.", &[]),
    CodeInfo::of("PROMOTION_INVALID", Condition::Invalid, "`gate promote` refused one or more staged records, which stay staged; error.details names each when there are several", "Fix each record error.details names (the error itself when it names one), then run `canon gate promote` again.", &[]),
    CodeInfo::of("PROMPT_BUNDLE_INVALID", Condition::Invalid, "a prompt bundle is invalid", "Fix the prompt bundle so it parses and matches its schema.", &[]),
    CodeInfo::of("QUERY_ARGUMENT_INVALID", Condition::Invalid, "a query flag is invalid for this kind", "Remove the flag that does not apply to this kind; see `canon schema` for its options.", &[]),
    CodeInfo::of("QUERY_FAILED", Condition::Failed, "the query could not read the ledger", "Check that the ledger is readable, then run the query again.", &[]),
    CodeInfo::of("RECORD_CORRUPT", Condition::Corrupt, "a stored record or approval sidecar violates its format generation rules (unknown generation, hybrid fields, missing digest, missing quote, or schema violation); nothing was written", "Inspect the file named in the error and restore a well-formed record or sidecar.", RECORD_CORRUPT_REASONS),
    CodeInfo::of("RELAY_DIGEST_STALE", Condition::Stale, "a brief approval or plan review names a digest, or takes the noted one of the text shown, that is not the brief's digest now, so the human (relayed approval) or the approver or reviewer (delegated approval, plan review) read a different brief than the one on disk; nothing was recorded", "Run `canon briefs get <change> --body` again and read the brief as it is; a relayed approval puts it in front of the human and asks again. Run the call again: a relayed approval and a plan review without `--digest` take the text just shown, and one that names a digest names the one just printed.", &[]),
    CodeInfo::of("REMOTE_CALL_DENIED", Condition::Denied, "what stands in front of the canon server refused the call, or a newer canon server did, with a code this canon has no name for; the message gives that code and its words, the hint what it says to do", "Do what the hint says, or ask whoever runs the server.", &[]),
    CodeInfo::of("REMOTE_COPY_CONFLICT", Condition::Conflict, "the folder holds the local copy of the records that the remote mode before 0.63 made, and records in it may never have reached a server; nothing was sent and nothing in the copy was touched", "Push what only the copy has to the old git host, bring the records in from there with `canon-server import`, move the folder's `.canon/` away, then run the command again.", &[]),
    CodeInfo::of("REMOTE_CREDENTIALS_INVALID", Condition::Invalid, "the file in which canon keeps its tokens for canon servers cannot be read, or the file `CANON_TOKEN_FILE` names holds no token that may be sent to the server; nothing was sent", "Make the file the message names readable, or remove it and keep the tokens again with `canon login`. A token file is named by an absolute path and holds one identity token made for the server.", &[]),
    CodeInfo::of("REMOTE_FILE_TOO_LARGE", Condition::TooLarge, "a file the command names is larger than the canon server, or what stands in front of it, takes; nothing was recorded", "Name a smaller file, have whoever runs the server raise the limit, or keep the bytes elsewhere and record a reference to them.", &[]),
    CodeInfo::of("REMOTE_OPERATION_UNSUPPORTED", Condition::Unsupported, "the canon server does not run this command: it works on the files or the store of one machine", "Run it in a folder in local mode; `canon status` shows what the server holds.", &[]),
    CodeInfo::of("REMOTE_SERVER_UNSUPPORTED", Condition::Unsupported, "what answered is no canon server of the surface version this canon speaks", "Install the canon version the server runs, or correct the server address, then run the command again.", &[]),
    CodeInfo::of("REMOTE_SETTINGS_REQUIRED", Condition::Required, "the command needs a canon server and a repository on it, and one of the two is not named; nothing was sent", "Set `--server` and `--repository`, or `CANON_SERVER` and `CANON_REPOSITORY`, or a `remote:` block with `url` and `repository` in canon.yaml.", &[]),
    CodeInfo::of("REMOTE_UNAVAILABLE", Condition::Unavailable, "the canon server did not answer; the message says whether the request was sent", "Run the same command again once the server answers: a write it already recorded is answered, not repeated.", &[]),
    CodeInfo::of("REPORT_CHECK_FAILED", Condition::Failed, "`report check` ran and its answer is that the report is not what it should be; the result is in data", "Read data, then run `canon report build` or `canon report snapshot` to refresh the report.", REPORT_CHECK_FAILED_REASONS).verdict(),
    CodeInfo::of("REPORT_FAILED", Condition::Failed, "the report could not be built or checked", "Read the error message, fix its cause, then run `canon report build` or `canon report check` again.", &[]),
    CodeInfo::of("REPOSITORY_NOT_FOUND", Condition::NotFound, "the canon server has no repository of that name; nothing was written", "Correct the name; whoever runs the server adds a repository with `canon-server import`, and brings one back that a lost volume took with `canon-server restore`.", &[]),
    CodeInfo::of("REPO_DENIED", Condition::Denied, "the repository or its ledger exists but this user may not read it", "Make the repository directory the error names readable by this user, or pass --repo <path> for another root.", &[]),
    CodeInfo::of("REPO_INVALID", Condition::Invalid, "the path given as the repository is not a repository canon can read (it is missing or not a directory)", "Check that --repo points at a directory that holds canon.yaml, then run the command again.", &[]),
    CodeInfo::of("REPO_LOCK_UNAVAILABLE", Condition::Unavailable, "another canon process held the repository write lock for the whole wait, so this command, which writes or commits, started nothing", "A canon command that writes or commits is still running in this repository: run the same command again in a moment.", &[]),
    CodeInfo::of("REPO_UNAVAILABLE", Condition::Unavailable, "the repository or its ledger exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("RETENTION_EXPORT_DENIED", Condition::Denied, "the export asked for sensitive records (`--include-sensitive`) and the policy does not allow them; nothing was written", "Ask the human to set `query.allow_sensitive` in the policy, or export without --include-sensitive.", &[]),
    CodeInfo::of("RETENTION_EXPORT_FAILED", Condition::Failed, "the export failed once it started writing: the output file or the access audit line could not be written", "Check that the export destination is writable and has space, then run the export again.", &[]),
    CodeInfo::of("RETENTION_PURGE_INCOMPLETE", Condition::Incomplete, "the purge stopped after it deleted some records: what was deleted stays deleted (`data` names the counts)", "Read what was done first (the first `meta.next` step), fix the file-system problem the error names, then preview with `canon purge` and act with `--commit --plan-digest <PLAN_DIGEST>`.", RETENTION_PURGE_INCOMPLETE_REASONS),
    CodeInfo::of("RETENTION_STORE_CORRUPT", Condition::Corrupt, "a parquet file of `.canon/learn` that `purge` or `export --kind trajectory` reads does not decode (a file canon wrote is damaged); nothing was deleted or written", "Restore the damaged file the error names from a copy, or remove it, then run the command again.", &[]),
    CodeInfo::of("RETENTION_STORE_DENIED", Condition::Denied, "a file the stores of a purge or export need (canon.yaml, a ledger directory, `.canon/progress.db`) exists but this user may not read it; nothing was deleted or written", "Make the file the error names readable by this user, then run the command again.", &[]),
    CodeInfo::of("RETENTION_STORE_INVALID", Condition::Invalid, "the stores cannot be used for a purge or export: the policy or the learn retention config is malformed, or a path they name is missing or no directory; nothing was deleted or written", "Fix the policy or path the error names, then run the command again.", &[]),
    CodeInfo::of("RETENTION_STORE_UNAVAILABLE", Condition::Unavailable, "the store a purge or export reads (`.canon/progress.db`) does not open or answer (a SQL error), or the system failed the read of a file in a way a repeat can pass; nothing was deleted or written", "Check that `.canon/progress.db` opens and no other process holds it, then run the command again.", &[]),
    CodeInfo::of("RETRIEVE_INVALID", Condition::Invalid, "`retrieve` could not start: the domain/subject cannot be turned into a regime key (the scope flags that conflict, are missing or disagree with --role are `INPUT_INVALID`); a store outage is not an error here, it serves empty guidance (exit 0)", "Check --domain and --subject (`canon regime-show` prints a valid key) and that the repo directory has a usable name, then run the retrieval again.", &[]),
    CodeInfo::of("REVIEW_ARGUMENT_INVALID", Condition::Invalid, "a `reviews scenario`, `reviews change` or `reviews brief` argument is missing or contradicts another, or `reviews brief --escalation` is malformed or lifts nothing (the reason names which)", "Add the missing `canon reviews` argument or drop the one that contradicts another; for `--escalation`, read the reason.", REVIEW_ARGUMENT_INVALID_REASONS),
    CodeInfo::of("REVIEW_ARTIFACT_DENIED", Condition::Denied, "a review artifact lies outside the repository, or this user may not read it", "Copy the file anywhere under the repository (or make it readable) and bind that path.", &[]),
    CodeInfo::of("REVIEW_ARTIFACT_INVALID", Condition::Invalid, "a review artifact cannot be bound: it is not a file or is over the size limit", "Bind a file the rules in the error accept; `canon schema reviews.scenario` lists the artifact options and their limits.", &[]),
    CodeInfo::of("REVIEW_ARTIFACT_NOT_FOUND", Condition::NotFound, "a review artifact does not exist", "Bind an artifact that exists inside the repository.", &[]),
    CodeInfo::of("REVIEW_ARTIFACT_STALE", Condition::Stale, "a review artifact changed after it was bound, so its bytes no longer match the digest taken first", "Bind the file again so the digest is taken from its current bytes.", &[]),
    CodeInfo::of("REVIEW_ARTIFACT_UNAVAILABLE", Condition::Unavailable, "a review artifact exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call); nothing was bound", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("REVIEW_DENIED", Condition::Denied, "the signed review was refused because the reviewer has no session or shares a session with the target evidence or change author; nothing was written", "Have an independent reviewer in its own separate session record the review.", REVIEW_DENIED_REASONS),
    CodeInfo::of("REVIEW_ROUND_CONFLICT", Condition::Conflict, "`reviews brief` or `findings create` names a round the policy's review round cap (`review-rounds`) refuses: past the cap with no escalation, or lower than a round already recorded in the stage; nothing was written (the reason, `OVER_CAP` or `BACKWARD`, names which); under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Read the reason: past the cap, escalate to the human and record the round with --escalation; backward, record the round the message names.", REVIEW_ROUND_CONFLICT_REASONS),
    CodeInfo::of("ROADMAP_CHECK_FAILED", Condition::Failed, "`roadmap check` ran and its answer is that the roadmap or the status file does not hold; data.violations names each", "Fix each violation listed in data.violations, then run `canon roadmap check` again.", &[]).verdict(),
    CodeInfo::of("ROADMAP_INVALID", Condition::Invalid, "the roadmap file is there and does not read as a roadmap of schema version 2", "`canon roadmap check` says what is wrong; fix the file.", &[]),
    CodeInfo::of("ROADMAP_UNAVAILABLE", Condition::Unavailable, "`works list --milestone` names a milestone of a roadmap that was not read, so nobody can say which works are its; the message names the repository and why", "Run the command again once the roadmap can be read; `canon works list --milestone unknown` shows the works nobody can say it of.", &[]),
    CodeInfo::of("ROLE_INVALID", Condition::Invalid, "`CANON_ROLE` holds a value that is not a role (planner, implementer, reviewer, orchestrator)", "Set CANON_ROLE to planner, implementer, reviewer or orchestrator, or unset it.", &[]),
    CodeInfo::of("SCAFFOLD_ARGUMENT_INVALID", Condition::Invalid, "a scaffold argument is invalid", "Correct the scaffold argument named in the error.", &[]),
    CodeInfo::of("SCENARIO_CONFLICT", Condition::Conflict, "the scenario's lifecycle state or surface coverage does not allow the call: it is already retired/superseded, has a forked scenario_state, would leave an active surface missing a required case, supersedes itself, names a closed replacement, creates a supersession cycle, or a new scenario asks for a number that records name; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Inspect the reason (`ALREADY_CLOSED`, `CYCLE`, `FORKED_STATE`, `MISSING_REQUIRED_CASE`, `NUMBER_HAS_RECORDS`, `REPLACEMENT_NOT_ACTIVE`, `SELF_SUPERSEDE`) and adjust the target or replacement scenario ids.", &[
        ReasonInfo { reason: "ALREADY_CLOSED", meaning: "the scenario is already retired or superseded in `.canon/ledger/kind=scenario_state/`", fix: "Use an active scenario id or pass the identical decision arguments for an idempotent repeat." },
        ReasonInfo { reason: "CYCLE", meaning: "superseding this scenario by the requested replacement(s) creates a cycle", fix: "Point `--by` at an active scenario that does not transitively supersede this scenario." },
        ReasonInfo { reason: "FORKED_STATE", meaning: "two or more conflicting `scenario_state` records exist for the same `(project_id, scenario_id)`", fix: "Resolve the conflicting duplicate in `.canon/ledger/kind=scenario_state/` before writing another decision." },
        ReasonInfo { reason: "MISSING_REQUIRED_CASE", meaning: "closing this scenario would leave its feature surface with active scenarios and no required case (such as `@case:failure`)", fix: "Add another required-case scenario on that surface first, or close the remaining active scenarios on that surface." },
        ReasonInfo { reason: "NUMBER_HAS_RECORDS", meaning: "`scenarios create`: no `.feature` file declares the id, yet evidence, reviews, audits or divergences of the spec root name it, and a new scenario would count them as its own", fix: "Create the id the hint names, or restore the removed scenario's part of the file from git." },
        ReasonInfo { reason: "REPLACEMENT_NOT_ACTIVE", meaning: "a `--by` replacement scenario is already retired or superseded", fix: "Point `--by` at an active scenario declared in the spec corpus." },
        ReasonInfo { reason: "SELF_SUPERSEDE", meaning: "`--by` named the same scenario id being superseded", fix: "Pass one or more distinct active replacement scenario ids with `--by`." },
    ]),
    CodeInfo::of("SCENARIO_INDEX_REQUIRED", Condition::Required, "an evidence or review call names a scenario that the scenario index does not hold; no record was written", "Run `canon inventory sync` so the scenario is indexed, or pass the id of a scenario the spec root declares.", &[]),
    CodeInfo::of("SCENARIO_NOT_FOUND", Condition::NotFound, "--scenario names a scenario the index does not know", "Pass a --scenario that the scenario index knows; run `canon inventory sync` if the scenario is new.", &[]),
    CodeInfo::of("SCENARIO_TAG_EXISTS", Condition::Exists, "the scenario tag already exists", "Choose a tag that is not already used, or edit the existing scenario.", &[]),
    CodeInfo::of("SEARCH_INDEX_FAILED", Condition::Failed, "`search` or `trace` could not read the records the index is built from, or could not build or read the index", "Fix or restore what the message names (an unreadable store, a record file), then run the command again; the index is derived, so deleting `.canon/index` is always safe.", &[]),
    CodeInfo::of("SELFTEST_FAILED", Condition::Failed, "a selftest suite or fixture did not match its expected result", "Read the failing suite or fixture in the output and fix the behavior it checks.", &[]).verdict(),
    CodeInfo::of("SERIALIZE_FAILED", Condition::Failed, "the result could not be serialized", "Report this canon bug with the command you ran; it cannot be fixed from the command line.", &[]),
    CodeInfo::of("SKILLS_ARGUMENT_INVALID", Condition::Invalid, "the install lock names a harness canon does not know", "Run `canon skills-install` with --harness once for each of claude, codex, omp, pi (or --no-harness), which writes the lock again.", &[]),
    CodeInfo::of("SKILLS_CHECK_FAILED", Condition::Failed, "`skills-check` ran and its answer is that the installed skills differ from the bundle", "Run `canon skills-install` to refresh the installed skills.", SKILLS_CHECK_FAILED_REASONS).verdict(),
    CodeInfo::of("SKILLS_FAILED", Condition::Failed, "a skills command failed", "Read the error message, fix its cause, then run the skills command again.", &[]),
    CodeInfo::of("SKILLS_SOURCE_NOT_FOUND", Condition::NotFound, "the `--skills-source` directory does not exist or holds no SKILL.src.md", "Point --skills-source at a directory that holds SKILL.src.md, or drop it to use the text built into canon.", &[]),
    CodeInfo::of("SKILLS_TARGET_INVALID", Condition::Invalid, "a link on the way to a skill projection is not the one layout canon writes through (a provider's `skills` directory linking to another provider's inside the repository); nothing was written", "Make the link one canon accepts or replace it with a directory, then run the command again; `reason` says which link.", SKILLS_TARGET_INVALID_REASONS),
    CodeInfo::of("SKILL_NOT_FOUND", Condition::NotFound, "no guide has that name; `expected` lists the guides", "Name one of the guides `expected` lists; `canon skills get` without a name prints the main guide.", &[]),
    CodeInfo::of("SPEC_ROOT_DENIED", Condition::Denied, "a spec root directory of canon.yaml exists but this user may not read it, so a brief's flow steps cannot be matched to scenarios", "Make the spec root directory the error names readable by this user, then run the command again.", &[]),
    CodeInfo::of("SPEC_ROOT_INVALID", Condition::Invalid, "a spec root directory of canon.yaml is no directory (a file stands there), so a brief's flow steps cannot be matched to scenarios", "Make the spec root path a directory, or fix `specs.roots` in canon.yaml, then run the command again.", &[]),
    CodeInfo::of("SPEC_ROOT_NOT_FOUND", Condition::NotFound, "`--project` names no spec root configured in canon.yaml, so nothing was written", "Pass a --project that names a spec root configured in canon.yaml.", &[]),
    CodeInfo::of("SPEC_ROOT_REQUIRED", Condition::Required, "no single spec root could be chosen; pass --project", "Pass --project with the id of the spec root to use.", &[]),
    CodeInfo::of("SPEC_ROOT_UNAVAILABLE", Condition::Unavailable, "a spec root directory of canon.yaml exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("STORAGE_CORRUPT", Condition::Corrupt, "the progress database `canon migrate` would move is not a SQLite database (or a directory stands at its path); nothing was moved", "Move the file out of `.canon/` (it holds no records canon can read), then run `canon migrate` again.", &[]),
    CodeInfo::of("STORAGE_FILE_CONFLICT", Condition::Conflict, "the work tree holds the progress database under both its 0.51 name `.canon/progress.db` and its earlier name; nothing was opened or written, and the message names both", "Keep one: move the other out of `.canon/`, then run `canon migrate`.", &[]),
    CodeInfo::of("STORAGE_MIGRATION_REQUIRED", Condition::Required, "the progress database of this work tree still has its name from before canon 0.51; canon reads only `.canon/progress.db`, so nothing was opened or created", "Run `canon migrate` to preview the move, then `canon migrate --commit --plan-digest <digest>`, in every work folder of the repository.", &[]),
    CodeInfo::of("STORAGE_UNAVAILABLE", Condition::Unavailable, "`canon migrate` could not take the progress database for itself: another connection holds it open; nothing was moved", "Stop the other canon process (or the program that holds the file), then run `canon migrate` again.", &[]),
    CodeInfo::of("STRATEGY_ARGUMENT_INVALID", Condition::Invalid, "a `strategy` flag value is invalid", "Correct the `canon strategies` flag value; see `canon schema` for the command's options.", &[]),
    CodeInfo::of("STRATEGY_DEMOTION_FAILED", Condition::Failed, "promotion is blocked and the demotion a contradicting trajectory triggered also failed; the strategy is still active", "Run `canon strategies rollback` on the still-active strategy, then retry the promotion.", &[]),
    CodeInfo::of("STRATEGY_EVALUATION_INVALID", Condition::Invalid, "the promotion evaluation does not fit the candidate strategy", "Supply an evaluation file that fits the candidate strategy, then run `canon strategies promote` again.", &[]),
    CodeInfo::of("STRATEGY_FILE_INVALID", Condition::Invalid, "a `strategy` evaluation or approval file is invalid", "Fix the evaluation or approval file so it parses and matches its schema.", &[]),
    CodeInfo::of("STRATEGY_INCOMPLETE", Condition::Incomplete, "`strategies promote` demoted an active strategy that a contradicting trajectory turned off, and then the promotion gate blocked it; the strategy stays demoted; `reason` is the gate's refusal", "Read what was done first (the first `meta.next` step), then record the evidence the gate asks for (`canon ingest-records`).", STRATEGY_INCOMPLETE_REASONS),
    CodeInfo::of("STRATEGY_NOT_FOUND", Condition::NotFound, "no strategy with that id; `strategies rollback` and `strategies approval-payload` look the id up first", "Pass the id of an existing strategy.", &[]),
    CodeInfo::of("STRATEGY_PROMOTION_FAILED", Condition::Failed, "the strategy could not be promoted: its record or file could not be read or written, and nothing of the promotion was kept", "Read the error message, fix its cause, then run `canon strategies promote` again.", &[]),
    CodeInfo::of("STRATEGY_PROMOTION_INVALID", Condition::Invalid, "the promotion gate or DSSE approval check blocks this strategy; nothing was written", "Resolve what the promotion gate or DSSE signature check reports for this strategy, then run `canon strategies promote` again.", STRATEGY_PROMOTION_INVALID_REASONS),
    CodeInfo::of("STRATEGY_ROLLBACK_FAILED", Condition::Failed, "the strategy exists and its signature verified, but the rollback could not be recorded", "Read the error message, fix its cause, then run `canon strategies rollback` again.", &[]),
    CodeInfo::of("STRATEGY_SIGNATURE_DENIED", Condition::Denied, "the detached signature file exists but this user may not read it", "Make the --signature file readable by this user, then run the command again.", &[]),
    CodeInfo::of("STRATEGY_SIGNATURE_INVALID", Condition::Invalid, "the Ed25519 DSSE signature of a strategy rollback is malformed, retired SSH, non-authorizing, or fails verification; nothing was recorded", "Sign the DSSE PAE bytes from `canon strategies approval-payload --rollback` with an authorized Ed25519 key, then run `canon strategies rollback` again.", STRATEGY_SIGNATURE_INVALID_REASONS),
    CodeInfo::of("STRATEGY_SIGNATURE_NOT_FOUND", Condition::NotFound, "the detached signature file does not exist", "Pass --signature naming an existing detached signature file.", &[]),
    CodeInfo::of("STRATEGY_SIGNATURE_REQUIRED", Condition::Required, "the --signature-file of a `strategies rollback` is empty, so there is no signature to check; nothing was recorded", "Sign the rollback's DSSE PAE bytes with the actor's Ed25519 key and pass the signature file, then run `canon strategies rollback` again.", &[]),
    CodeInfo::of("STRATEGY_SIGNATURE_UNAVAILABLE", Condition::Unavailable, "the detached signature file exists but the system failed the read in a way a repeat can pass (an I/O error, an interrupted or timed-out call)", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("STRATEGY_SIGNER_DENIED", Condition::Denied, "the --actor of a `strategies rollback` is not listed in the policy's allowed_signers file, so it may not sign a rollback; nothing was recorded", "Pass an --actor the allowed_signers file lists, or have the human add the actor's key to it and approve the policy (`canon policy approve`), then run `canon strategies rollback` again.", &[]),
    CodeInfo::of("STRATEGY_VERIFIER_REQUIRED", Condition::Required, "`.canon/policy.yaml` names no `approval.allowed_signers` verifier, so a `strategies rollback` cannot be checked; nothing was recorded", "Set `approval: { allowed_signers: <path> }` in .canon/policy.yaml and have the human approve it with `canon policy approve`, then run `canon strategies rollback` again.", &[]),
    CodeInfo::of("SUBJECT_APPROVAL_REQUIRED", Condition::Required, "the status transition needs an approval, a review or evidence the subject does not have; error.details names each cause when there are several, and nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Get what error.details names (a human's approval of the brief, an independent review, evidence for the scenario), then run `canon subjects move` again.", &[]),
    CodeInfo::of("SUBJECT_ARGUMENT_INVALID", Condition::Invalid, "a `subject` argument is malformed", "Correct the malformed `canon subjects` argument.", &[]),
    CodeInfo::of("SUBJECT_CONFLICT", Condition::Conflict, "the requested change conflicts with the subject's state: a status transition that is not allowed, an unadopt of an approved or flow-tagged change", "Check the subject with `canon subjects get` and request what its state allows.", SUBJECT_CONFLICT_REASONS),
    CodeInfo::of("SUBJECT_EXISTS", Condition::Exists, "a subject with that id already exists", "Choose a different subject id, or use the existing subject (`canon subjects get`).", &[]),
    CodeInfo::of("SUBJECT_INVALID", Condition::Invalid, "the status transition breaks a rule of the gate that is not a missing approval, review or evidence; error.details names each cause when there are several; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Fix each cause error.details names (the error itself when it names one), then run `canon subjects move` again.", SUBJECT_INVALID_REASONS),
    CodeInfo::of("SUBJECT_NOT_FOUND", Condition::NotFound, "no subject with that id", "Pass the id of an existing subject; `canon status` lists the subjects.", &[]),
    CodeInfo::of("SUBJECT_REASON_REQUIRED", Condition::Required, "reopening a shipped subject needs --reason", "Pass --reason when reopening a shipped subject with `canon subjects move`.", &[]),
    CodeInfo::of("TASK_EVIDENCE_INVALID", Condition::Invalid, "the evidence or typed atom for the task is invalid", "Correct the task's evidence or typed atom named in the error, then run `canon tasks done` again.", &[]),
    CodeInfo::of("TASK_EVIDENCE_REQUIRED", Condition::Required, "`tasks done` refused to flip the task: its evidence does not support it; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Attach the evidence the task requires, then run `canon tasks done` again.", &[]),
    CodeInfo::of("TASK_NOT_FOUND", Condition::NotFound, "the task id names no task in the plan corpus", "Pass a task id that exists in the plan corpus.", &[]),
    CodeInfo::of("TASK_UNSUPPORTED", Condition::Unsupported, "the plan dialect cannot flip this task", "Mark the task done by hand in the plan document; this plan dialect cannot be flipped by canon.", &[]),
    CodeInfo::of("TEXT_CONFLICT", Condition::Conflict, "the text moved since it was read: `--expected` is not its sha256 now; the message names the sha256, the writer and the time; nothing was saved", "Read the text again (`canon texts get <id>`), redo the change on it, then save with the sha256 that read answers.", &[]),
    CodeInfo::of("TEXT_INVALID", Condition::Invalid, "the text does not pass canon's check of its kind, or changes a published workflow version or a schema it names; it was taken back and nothing was saved", "Fix what the message names and save again; publish a workflow change as a new version file, and a new rule in a new schema file it names.", &[]),
    CodeInfo::of("TEXT_NOT_FOUND", Condition::NotFound, "the id names no text of the repository: not a brief, feature file, workflow definition, evidence schema below `.canon/schemas/` or settings file, or one that does not exist yet", "`canon texts list` lists the ids; a new text is saved with `--expected none` under the id of its path.", &[]),
    CodeInfo::of("TRACE_CONFLICT", Condition::Conflict, "the sha prefix `trace` was given is the start of more than one commit", "Pass more characters of the commit sha; `expected` lists the candidates.", &[]),
    CodeInfo::of("TRACE_NOT_FOUND", Condition::NotFound, "no record says the id `trace` was given", "Pass the key of a finding (`canon query --kind finding`), a review id a review printed, or enough characters of a commit sha to name one commit.", &[]),
    CodeInfo::of("TRAJECTORY_NOT_FOUND", Condition::NotFound, "the contradicting trajectory does not exist", "Pass the id of a trajectory that exists, or omit the contradicting trajectory.", &[]),
    CodeInfo::of("TYPED_ATOMS_INVALID", Condition::Invalid, "the typed-atoms file for the change does not parse", "Fix the change's typed-atoms file so it parses.", &[]),
    CodeInfo::core("UNVERIFIABLE", "a check examined nothing, so it cannot report clean: data.unverifiable is true and meta.coverage says what was looked at", "Widen the check so it examines something; meta.coverage says what was looked at.", &[]),
    CodeInfo::of("UPLOAD_NOT_FOUND", Condition::NotFound, "the canon server lost a file of the command between its upload and the call, twice; nothing was recorded", "Run the same command again.", &[]),
    CodeInfo::of("UPSTREAM_UNAVAILABLE", Condition::Unavailable, "the canon server could not reach the product repository, its own store or the originals of old evidence; nothing was written", "Wait a moment, then run the same command again.", UPSTREAM_UNAVAILABLE_REASONS),
    CodeInfo::of("WORKFLOW_CHECK_FAILED", Condition::Failed, "`workflows check` (or `workflows lock`) ran and its answer is that a definition is not well formed: a schema violation, an id or version that does not match its path, a duplicate step id, a `next` or `requires` that names no step, a self-loop, an unreachable step, a step from which no terminal step is reachable, an evidence kind with no pattern, or a composition (`extends`), scale or `handsTo` problem; `data.problems` names each with its file and JSON Pointer", "Fix each problem `data.problems` names, then run `canon workflows check` again.", &[]).verdict(),
    CodeInfo::of("WORKFLOW_EVIDENCE_INVALID", Condition::Invalid, "`workflows done` got no `--evidence` for a step whose evidence is required, or a value that does not fit the step's evidence kind (`path`: a relative path without `..`; `command`: a non-empty command line; `review`: a review id; `record`: a scenario, finding or workflow event id; another kind: the regular expression `canon.yaml` `workflows.patterns.<kind>` declares); reason `WORKFLOW_EVIDENCE_PATTERN`; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Pass an --evidence value of the step's kind (`canon workflows get <id>@<version>` names it), then run the command again.", WORKFLOW_EVIDENCE_INVALID_REASONS),
    CodeInfo::of("WORKFLOW_HANDOFF_INVALID", Condition::Invalid, "`--from` names no `done` event of a step that hands to this step, or the step receives no handoff (reason `WORKFLOW_HANDOFF_WRONG_SOURCE`); nothing was written", "Pass --from with the `done` event of a step whose `handsTo` names this step, or drop --from for a step that receives no handoff.", WORKFLOW_HANDOFF_INVALID_REASONS),
    CodeInfo::of("WORKFLOW_HANDOFF_REQUIRED", Condition::Required, "the first `done` in a change of a step that receives a handoff (another workflow's step names it in `handsTo`) has no `--from` (reason `WORKFLOW_HANDOFF_MISSING`); nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Pass --from <event-id>: the handing step's current `done` event (`canon workflows status <change>` prints it).", WORKFLOW_HANDOFF_REQUIRED_REASONS),
    CodeInfo::of("WORKFLOW_HANDOFF_STALE", Condition::Stale, "`--from` names a `done` of the handing step that no longer settles it: the step was reopened, done again later, or failed verification; nothing was written", "Pass --from with the handing step's current `done` event (`canon workflows status <change>` of the handing change prints it).", &[]),
    CodeInfo::of("WORKFLOW_LOCK_CONFLICT", Condition::Conflict, "a workflow or scale version file's bytes, or those of a schema file a version names, differ from the digest `.canon/workflows.lock` holds for them (reason `WORKFLOW_CHANGED`): `canon workflows check` and every command naming the version refuse it, and nothing was written", "Restore the file from git (`git checkout -- <file>`) and put the change in a new version file, then run `canon workflows lock` for the new version.", WORKFLOW_LOCK_CONFLICT_REASONS),
    CodeInfo::of("WORKFLOW_LOCK_REQUIRED", Condition::Required, "a workflow or scale version has no line in `.canon/workflows.lock` (reason `WORKFLOW_UNLOCKED`): `canon workflows check` and every command naming the version refuse it, and nothing was written", "Run `canon workflows lock` to record the version's digest, then commit `.canon/workflows.lock` with the definition.", WORKFLOW_LOCK_REQUIRED_REASONS),
    CodeInfo::of("WORKFLOW_NOT_FOUND", Condition::NotFound, "`--workflow` (or `workflows get`) names no workflow version under `workflows.root`, the repository configures no `workflows.root` or scale file, a scale level does not exist, or the version does not pass `canon workflows check` (reason `WORKFLOW_UNKNOWN`); the hint lists what is defined; nothing was written", "Pass one of the values the hint lists, or fix the definition in a new version (`canon workflows check`).", WORKFLOW_NOT_FOUND_REASONS),
    CodeInfo::of("WORKFLOW_REQUIRED", Condition::Required, "`canon.yaml` sets `workflows.required: true` and the record names no `--workflow` and `--step`; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Pass --workflow <id>@<version> and --step <step-id> (`canon workflows status <change>` shows the change's steps), then run the command again.", &[]),
    CodeInfo::of("WORKFLOW_RETIRE_CONFLICT", Condition::Conflict, "`workflows retire` wrote nothing for any change: the successor is not a higher version of the same workflow, a change does not follow the version or has retired it, a scale level, a trigger or the brief still asks for it; or a record names a version its change retired; `reason` says which", "Read the reason and the message, which names the change.", WORKFLOW_RETIRE_CONFLICT_REASONS),
    CodeInfo::of("WORKFLOW_ROLE_DENIED", Condition::Denied, "`workflows done` or `workflows verify` names no `--workflow-role`, or one outside the step's `role` or `verify.role` list (reason `WORKFLOW_ROLE_MISMATCH`), or a verification comes from the session or actor that recorded the step done (reason `WORKFLOW_SELF_VERIFY`), or the writer does not fit the version's rule for the role it names (reason `WORKFLOW_WRITER_MISMATCH`) or already holds a role the version keeps apart from it (reason `WORKFLOW_ROLE_SEPARATION`); nothing was written", "Read the reason: pass --workflow-role with one of the names the step lists, have another session and actor with the verifier role run `canon workflows verify`, or have a writer the version's `roles` and `separate` allow run the command the message shows.", WORKFLOW_ROLE_DENIED_REASONS),
    CodeInfo::of("WORKFLOW_SCALE_INVALID", Condition::Invalid, "`workflows judge` named a level below the heaviest level its answers force, or its answers miss a criterion, name no criterion or give a value outside a criterion's type (reason `WORKFLOW_SCALE_TOO_LOW`); the message names the criteria; nothing was written", "Answer every criterion (`yes`/`no` or a number) and judge at least the level the message names.", WORKFLOW_SCALE_INVALID_REASONS),
    CodeInfo::of("WORKFLOW_SCALE_REQUIRED", Condition::Required, "the repository has a scale file and `workflows.required: true`, and the change's workflow event or tag comes before any `canon workflows judge` of the change; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Judge the change first: `canon workflows judge <change> --level <id> --answer <criterion>=<value>` (one `--answer` per criterion).", &[]),
    CodeInfo::of("WORKFLOW_STEP_CONFLICT", Condition::Conflict, "the change's progress does not allow the event or tag: a step it `requires` is still pending (reason `WORKFLOW_STEP_OUT_OF_ORDER`, also a `verify` of a step with no `done`), or `workflows skip` named a selected step that is not skippable (reason `WORKFLOW_STEP_NOT_SKIPPABLE`); the message names the step; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it", "Read the reason: settle the pending step the message names first, or record the step done instead of skipping it.", WORKFLOW_STEP_CONFLICT_REASONS),
    CodeInfo::of("WORKFLOW_STEP_NOT_FOUND", Condition::NotFound, "`--step` names no step of the workflow version's effective definition (reason `WORKFLOW_STEP_UNKNOWN`); the hint lists the defined step ids; nothing was written", "Pass one of the step ids the hint lists.", WORKFLOW_STEP_NOT_FOUND_REASONS),
    CodeInfo::of("WORKS_DB_CORRUPT", Condition::Corrupt, "the file of the works database is damaged or no database; nothing was written", "Delete the file the message names: the records bring back every work. Who holds a work and the drafts saved in it are lost with it.", &[]),
    CodeInfo::of("WORKS_DB_UNAVAILABLE", Condition::Unavailable, "the database of the works could not be used: another run writes it, or the system failed the read or the write; nothing was recorded", "Wait a moment, then run the command again.", &[]),
    CodeInfo::of("WORKS_IMPORT_FAILED", Condition::Failed, "`works-import` read the file and its answer is that a line cannot be brought in: a field that is missing, unknown or malformed, an id that is taken, or a work that is there and says something else; data.problems names each, and nothing was recorded", "Mend each line `data.problems` names where the file is made, then run `canon works-import` again.", &[]).verdict(),
    CodeInfo::of("WORK_ANSWER_INVALID", Condition::Invalid, "an `--answer` or `--because` names no work of that state, or says something the command does not know, or a separate work has no `--reason`; nothing was recorded", "Name a work the refusal or `canon works search` shows, as `--answer <answer>:<work>` or `--because <reason>:<work>`.", &[]),
    CodeInfo::of("WORK_ANSWER_REQUIRED", Condition::Required, "an open or a withdrawn work is about the same thing, by its item or by half of the shorter list; `error.details` names each with who holds it and what is shared; nothing was recorded", "Open the works it names, then run the command again with one `--answer <answer>:<work>` for each, or go on with one of them (`canon works claim <id>`).", &[]),
    CodeInfo::of("WORK_BRIEF_REQUIRED", Condition::Required, "a work is handed over without a brief and none was saved; nothing was recorded", "Write what the next holder has to know into a file and pass it with `--file`.", &[]),
    CodeInfo::of("WORK_DELIVERABLE_REQUIRED", Condition::Required, "the kind of the work needs a deliverable nobody was named for; the message names each missing row; nothing was recorded", "Pass `--deliver <row>=<actor>` for each row the message names, or `--deliver <row>=none` for one the work does not need.", &[]),
    CodeInfo::of("WORK_DESCRIPTION_REQUIRED", Condition::Required, "the work came from another tool, and nothing says what it is about and delivers; nothing was recorded", "Say it with `canon works describe <id> <item>`, then run the command again.", &[]),
    CodeInfo::of("WORK_EVENT_NOT_FOUND", Condition::NotFound, "the work has no question, wait, block or separate answer that still stands, or none with the id that was given; nothing was recorded", "`canon works get <id>` shows what stands; pass its id with `--event`.", &[]),
    CodeInfo::of("WORK_FILE_INVALID", Condition::Invalid, "a file given with `--file` or `--rows` cannot be used: it is not there, is no UTF-8 text, is too large, or has a line that is no row; nothing was recorded", "Fix the file or the line the message names, then run the command again.", &[]),
    CodeInfo::of("WORK_HOLD_CONFLICT", Condition::Conflict, "another session holds the work; the message names it; nothing was written", "Work on something else, ask the holder to hand it over, or take it with `canon works take-over <id> --reason <why>`.", &[]),
    CodeInfo::of("WORK_HOLD_REQUIRED", Condition::Required, "this actor and session do not hold the work, or hold none or several when no work is named; nothing was written", "Claim the work with `canon works claim <id>`, or name one of the works the message lists.", &[]),
    CodeInfo::of("WORK_HOLD_STALE", Condition::Stale, "the hold this call names ended: somebody else holds the work now, or it was handed over; nothing was written, and what the new holder saved is unchanged", "Read `canon works get <id>`, keep your draft, and give it to the holder the message names.", &[]),
    CodeInfo::of("WORK_MILESTONE_REQUIRED", Condition::Required, "a repository whose items the work is about has `roadmap.works: require`, and no milestone of a roadmap names the work or counts one of its items; nothing was recorded", "Name an item that a milestone counts, or add `--off-roadmap <why>`.", &[]),
    CodeInfo::of("WORK_NOT_FOUND", Condition::NotFound, "no work has the id that was given", "`canon works list` shows the works; pass one of those ids.", &[]),
    CodeInfo::of("WORK_OPEN_CONFLICT", Condition::Conflict, "another work on the same thing is being opened at this moment; nothing was recorded", "Run the same command again after the time the error gives: by then the other work is there to be answered.", &[]),
    CodeInfo::of("WORK_PERFORMER_CONFLICT", Condition::Conflict, "a deliverable names two performers; the message names the row; nothing was recorded", "Name one performer for the row, or open a second work for the other.", &[]),
    CodeInfo::of("WORK_PERFORMER_REQUIRED", Condition::Required, "a deliverable names nobody; the message names the row; nothing was recorded", "Pass `--deliver <row>=<actor>`, or `--deliver <row>=none` when the work does not need the row.", &[]),
    CodeInfo::of("WORK_PRIVATE_DENIED", Condition::Denied, "a private work needs a canon server that keeps a backup folder, and there is none here; nothing was recorded", "Open the work without `--private`, or on a server whose settings name a backup folder.", &[]),
    CodeInfo::of("WORK_RECORD_CONFLICT", Condition::Conflict, "git would ignore the record, so nobody else would see it; nothing was recorded", "Change the rule of `.gitignore` the message names, or run `canon migrate`, then run the command again.", &[]),
    CodeInfo::of("WORK_REOPEN_REASON_REQUIRED", Condition::Required, "an item of the work has a finished result; `error.details` names it with the place to open it; nothing was recorded", "Open the result. If it does not do, pass why with `--because <reason>:<work>`: `after`, `omitted`, `wrong`, `changed` or `conflicts`.", &[]),
    CodeInfo::of("WORK_REPOSITORY_REQUIRED", Condition::Required, "the repository has records and no code, and nothing says which repository the work is for; nothing was recorded", "Pass `--for-repository <owner/name>`, once for each, or `--for-repository none` for a work of no repository.", &[]),
    CodeInfo::of("WORK_RESULT_INVALID", Condition::Invalid, "a `--delivered` or `--passed` names no row of the work, or a commit, file or work that is not there; nothing was recorded", "Pass `--delivered <row>=<commit>`, `<row>=<file>`, `<row>=evidence:<id>` or `<row>=decision:<reference>` with something that can be opened.", &[]),
    CodeInfo::of("WORK_RESULT_REQUIRED", Condition::Required, "a deliverable of the work has no result and was passed to no other work; the message names each; nothing was recorded", "Pass `--delivered <row>=<result>` for each row the message names, or `--passed <row>=<work>`.", &[]),
    CodeInfo::of("WORK_ROWS_REQUIRED", Condition::Required, "a row of the list has no state, or is done without a proof; the message names each; nothing was recorded", "Give each row the message names a state, and each done one a proof, in the file of `--rows`.", &[]),
    CodeInfo::of("WORK_SEARCH_REQUIRED", Condition::Required, "for a deliverable nothing says what exists already: neither the closest thing, nor where and by which words nothing was found; the message names each row; nothing was recorded", "Look with `canon works search`, then pass `--closest <row>=<place>`, or `--looked <row>=<place>` and `--words <row>=<words>`.", &[]),
    CodeInfo::of("WORK_SELF_LOOK_DENIED", Condition::Denied, "the author of a separate work cannot be the one who says that it is rightly separate; nothing was recorded", "Have another agent run `canon works look <id> --verdict <verdict>`.", &[]),
    CodeInfo::of("WORK_STAGE_INPUT_REQUIRED", Condition::Required, "the matched `workflows.work_stages` profile requires `--intake <key>=<value>` fields or `--prior-art-receipt <path>` that were not provided; nothing was recorded", "Pass the missing `--intake <key>=<value>` fields or `--prior-art-receipt <path>` and run the command again.", WORK_STAGE_INPUT_REQUIRED_REASONS),
    CodeInfo::of("WORK_STAGE_REQUIRED", Condition::Required, "`canon.yaml` configures `workflows.work_stages` or `workflows.require_surface: true`, and `--surface` or one or more required `--stage-owner <stage>=<actor>` assignments were omitted; nothing was recorded", "Pass `--surface <none|profile>` and `--stage-owner <stage>=<actor>` for every required stage.", &[]),
    CodeInfo::of("WORK_STAGE_ROLE_DENIED", Condition::Denied, "an actor assigned to, claiming, receiving, or ordering a staged work does not match the stage's allowed role or actor rule (reason `WORK_STAGE_ROLE_MISMATCH`); nothing was recorded", "Use an actor allowed for that stage, pass `--no-claim` when opening on behalf of another stage owner, or inspect `canon works check-dispatch <id> --receiver <actor>`.", WORK_STAGE_ROLE_DENIED_REASONS),
    CodeInfo::of("WORK_STATE_CONFLICT", Condition::Conflict, "the work is closed or withdrawn, or, for a take-over, nobody holds it; nothing was written", "`canon works get <id>` shows its state; open a new work, or claim one that nobody holds.", &[]),
    CodeInfo::of("WORK_TRIAL_REQUIRED", Condition::Required, "something may already do a deliverable, and what it gave on the same input is not said; the message names the row; nothing was recorded", "Try it on the same input, then pass `--tried <row>=<input>` and `--gave <row>=<outcome>`.", &[]),
    CodeInfo::of("WRITE_CONFIRMATION_TIMEOUT", Condition::Timeout, "the canon server sent the write to the git host that keeps its records and got no answer: it may or may not be recorded", "Run the same command again: a record that did arrive is not written twice.", &[]),
    CodeInfo::of("WRITE_DENIED", Condition::Denied, "a target the command writes is read-only or this user may not write it, known before anything was changed; nothing was written", "Make the target writable (its permissions, a read-only mount), then run the command again.", &[]),
    CodeInfo::of("WRITE_FAILED", Condition::Failed, "a write began and failed: a file or ledger record could not be written after the command started changing things; what an earlier step wrote stays, and the message says which", "Check that the target path is writable and has space, then run the command again.", &[]),
    CodeInfo::of("WRITE_INVALID", Condition::Invalid, "a target the command writes cannot be a target: its directory is missing or is not a directory, known before anything was changed; nothing was written", "Create the missing directory or name a directory that exists, then run the command again.", &[]),
    CodeInfo::of("WRITE_UNAVAILABLE", Condition::Unavailable, "a write on the canon server stopped part-way and the server took back all of it", "Run the same command again.", &[]),
];

/// Every code canon says as a warning (`meta.warnings`), sorted by code (spec 7.5.2). A code that is also an error
/// ([`all_codes`]) is in both, with the same meaning (7.5.3).
const WARNINGS: &[WarningInfo] = &[
    WarningInfo {
        code: "BRIEF_ADOPTION_UNAPPROVED",
        meaning: "a change was adopted into a building, verifying or shipped subject while its brief is not approved; the subject's existing scenarios keep accepting evidence, but scenarios tagged for the change wait for the approval",
        fix: "Have the human approve the brief with `canon briefs approve`, or take the adoption back with `canon subjects unadopt`.",
    },
    WarningInfo {
        code: "BRIEF_APPROVAL_CARRIED",
        meaning: "an approved brief was edited after its approval and the approval holds: the command goes on, the message names the changed sections and the record it writes keeps them; an edit of Materials or the title is none of this",
        fix: "Nothing has to be done. Run `canon briefs approve` again to bind the approval to the text as it is now, or restore the text.",
    },
    WarningInfo {
        code: "BRIEF_APPROVAL_REQUIRED",
        meaning: "an attestation was refused because the subject's brief has no human approval; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Have the human answer the brief with `canon briefs approve`; the evidence stands and names the missing approval.",
    },
    WarningInfo {
        code: "BRIEF_APPROVAL_STALE",
        meaning: "an approved brief was edited after its approval and the approval is void: the scope a person approved changed (User flow, Out of scope or the kind of the brief), or the brief was marked, after a delegated approval, as touching a risk the delegation keeps for a person; any other edit leaves the approval standing (the warning BRIEF_APPROVAL_CARRIED), and an edit of Materials or the title is none; under advisory mode the refusal is a warning with this code",
        fix: "Read the changed sections in the warning or `canon briefs get <change>`, then restore their text, or have the human review the brief and run `canon briefs approve` again.",
    },
    WarningInfo {
        code: "BRIEF_APPROVED_OVER_REVIEW",
        meaning: "a brief was approved under a delegation that takes the approver's own reading (`requires: approver-reading`) while the latest plan review of the brief says revise or a blocker finding of one is open; the approval stands and the finding stays open",
        fix: "Close the finding with `canon findings close` once it is dealt with, or fix the brief, which then needs a new approval.",
    },
    WarningInfo {
        code: "BRIEF_CITATION_REVIEWED",
        meaning: "a brief that names code was approved because its standing approving plan review read this text: the `prose.code-citation` findings and the waiver of that rule are said as warnings and block no approval",
        fix: "Nothing to do: the brief is approved as it was reviewed. At the next edit of its contract, take the names out or list them on the `User names:` line.",
    },
    WarningInfo {
        code: "BRIEF_DESIGN_PATH_UNMATCHED",
        meaning: "a brief was approved, or checked for an approval, while a design path of `briefs.require_refs` matches no tracked file, so no link can name a design file through it",
        fix: "Fix the path in canon.yaml (braces are not expanded: write each alternative as its own path), or add the file it names to git.",
    },
    WarningInfo {
        code: "BRIEF_DRAFT_PENDING",
        meaning: "a subject transition ran while a change of the subject is a pending draft (never approved, not a chore, no scenario tagged for it), so the transition does not judge that change",
        fix: "Tag a scenario for the draft change or have the human approve its brief if it belongs to this transition; otherwise ignore the note.",
    },
    WarningInfo {
        code: "BRIEF_EDITED_SINCE_REVIEW",
        meaning: "`briefs get --body` shows a brief that changed since the plan review a delegated approval of it would rest on (`review_holds: later-edits` in the policy); the message names the review, the sections changed since and the digest the approval names",
        fix: "Read the sections named, then approve with `canon briefs approve <change> --delegated --digest <change>=<digest>`, or have an independent reviewer record a new plan review.",
    },
    WarningInfo {
        code: "BRIEF_INVALID",
        meaning: "the brief cannot be used as it stands: a path that is no file or text that is not UTF-8 stands where brief.md belongs, it has blocker findings, or its text cannot take an `Approved:` line; findings of a rule the policy keeps at `warn` are a warning with this code, and the brief is approved",
        fix: "Nothing has to be done for the approval. `canon briefs check <change>` shows the findings; fix them at the next edit of the brief, or waive one with its reason.",
    },
    WarningInfo {
        code: "BRIEF_OVERRIDE_ON_RECORD",
        meaning: "an evidence record was attested while its brief was not approved, under `--override-reason`; the waiver stays on the record",
        fix: "Have the human approve the brief with `canon briefs approve`, then attest the evidence again.",
    },
    WarningInfo {
        code: "BRIEF_REPLACED_UNRECORDED",
        meaning: "a line of the brief's `Decisions this replaces` does not read `<record>: <the answer then>`: `briefs get` and `briefs approve` show it to whoever reviews and approves, and the approval record keeps it. It blocks nothing",
        fix: "Write the line as the reference of the decision, a colon and what was answered then.",
    },
    WarningInfo {
        code: "BRIEF_SAVED_WITH_BLOCKERS",
        meaning: "`texts put` saved a brief that has blockers of `canon briefs check`: it is a draft until they are fixed",
        fix: "Run `canon briefs check <change>`, fix each blocker and save the brief again.",
    },
    WarningInfo {
        code: "BRIEF_SCENARIO_SKIPPED",
        meaning: "a batch (`canon evidence add-all`) did not record a scenario because a brief it answers to is not approved, changed after its approval, or is in the 0.30 format; `canon gate check` still counts the scenario as without evidence",
        fix: "Have the human answer the brief (`canon briefs approve`, or `canon migrate` for a brief in the 0.30 format), then run the same batch again.",
    },
    WarningInfo {
        code: "BRIEF_UNAPPROVED_NOT_ENFORCED",
        meaning: "a subject moved past a brief that is not approved but cannot be enforced (the change has no brief canon reads, or the `plans:` section is unreadable)",
        fix: "Give the change a brief with `canon changes create`, or fix the `plans:` section of canon.yaml, then have the human approve the brief.",
    },
    WarningInfo {
        code: "CHANGE_HISTORY_MISSING",
        meaning: "git history is too short to read when a closed change's brief was first committed (a shallow clone), so the scenarios that change made stay required",
        fix: "Fetch the full history (`git fetch --unshallow`), then run the command again.",
    },
    WarningInfo {
        code: "CHANGE_RECORDS_KEPT",
        meaning: "a change was deferred or dropped while evidence, review or finding records exist for the change or for the scenarios only it made; none was removed and `canon query` still lists them (the warning counts them by kind)",
        fix: "Nothing to do: the records stay as history. `canon changes reopen` brings a deferred change and its scenarios back as requirements.",
    },
    WarningInfo {
        code: "CODE_SCOPES_UNMATCHED",
        meaning: "a `code_scopes` key matches no scenario; or a pattern of it matches no file of the code tree, and when none of a key's patterns does the key declares no scope and its scenarios follow the rule without scopes; or the key is malformed (not a map of non-empty lists of non-empty patterns; an empty list is malformed) and no scenario has a scope",
        fix: "Correct the key or the pattern in `.canon/policy.yaml` (matching is byte-exact), then have the human run `canon policy approve` again.",
    },
    WarningInfo {
        code: "CONFIG_MISSING",
        meaning: "canon.yaml does not exist",
        fix: "Run `canon init` or pass --repo <DIR> to a directory holding canon.yaml.",
    },
    WarningInfo {
        code: "DASHBOARD_SNAPSHOT_UNAVAILABLE",
        meaning: "the dashboard started without a readable panels snapshot, so its panels page shows the reason instead of panels",
        fix: "Run `canon report snapshot` for the repo, or pass a readable --snapshot directory, then start the dashboard again.",
    },
    WarningInfo {
        code: "DELEGATION_INVALID",
        meaning: "an entry of `delegation:` in .canon/policy.yaml gives no authority (a key missing or unknown, an act or condition this release does not know or the act does not take, more than one act, a `to` that is no canon role, a blank or multi-line `approver`, or two entries for one role and act), or the key is not a list; the message names the entry's position in the list, from 0",
        fix: "Correct the entry in `.canon/policy.yaml`, then have the human approve the policy with `canon policy approve`; `canon init-check` confirms.",
    },
    WarningInfo {
        code: "DIRECTIVE_ITEMS_UNCHECKED",
        meaning: "`directives mark` recorded that a directive is settled into items, and could not tell whether one of them was built before that line",
        fix: "Run `canon directives get <number>`: an item that shows `builtSince: false` and is built was built before the line.",
    },
    WarningInfo {
        code: "DISPATCH_DIFF_RECORDS_UNAVAILABLE",
        meaning: "`runs diff` could not read the task or run records of the store, so that side of the diff is empty",
        fix: "Fix the store the message names, then run `canon runs diff` again.",
    },
    WarningInfo {
        code: "DISPATCH_MANIFEST_MISMATCH",
        meaning: "the manifest's run id differs from its file name",
        fix: "Rename the manifest to match its run id, or correct the run id inside it.",
    },
    WarningInfo {
        code: "DISPATCH_MANIFEST_UNREADABLE",
        meaning: "the dispatch manifest is not a readable run record",
        fix: "Restore the dispatch manifest as a readable run record.",
    },
    WarningInfo {
        code: "DISPATCH_RUN_COPIES_DIVERGE",
        meaning: "a run's stored copy and its dispatch manifest differ; the stored copy is used",
        fix: "Run `canon runs end` to bring the two copies back together.",
    },
    WarningInfo {
        code: "EVIDENCE_ARTIFACT_UNREADABLE",
        meaning: "a JUnit artifact bound to a subject's evidence cannot be read (or is no JUnit report), so its tests are not in the subject's `evidence` totals",
        fix: "Restore the artifact (`canon artifacts store`, or the file at its recorded path) or record the evidence again with `canon evidence add --report junit:<path>`.",
    },
    WarningInfo {
        code: "EVIDENCE_SCENARIO_SKIPPED",
        meaning: "a batch (`canon evidence add-all`) did not record a scenario because its recorder looked at the fix of a blocker that waits for the first evidence of it since the close; the others are recorded",
        fix: "Whoever fixed it, or CI, records that scenario; after that the same recorder may record it too.",
    },
    WarningInfo {
        code: "EVIDENCE_STALE",
        meaning: "the evidence a review or an approval rests on is out of date: the spec, the code or the report changed since it was recorded; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it; `reviews scenario` warns with it that the review it records is of a scenario whose newest evidence is of other steps",
        fix: "Record the evidence again (`canon evidence add`); after the mode ends `canon gate check` fails on the subject until it is there.",
    },
    WarningInfo {
        code: "LAYOUT_MIGRATION_REQUIRED",
        meaning: "the spec root uses a pre-0.17 layout, or a command that writes records was refused in a repo whose ledger is laid out by canon 0.29; nothing was written; `canon migrate` moves it",
        fix: "Run `canon migrate` to move the spec root to the current layout.",
    },
    WarningInfo {
        code: "LEDGER_NO_SCENARIOS",
        meaning: "the ledger holds no scenario records, so every subject reads as owning none",
        fix: "Run `canon inventory sync` to index the scenarios the .feature files hold.",
    },
    WarningInfo {
        code: "LEDGER_RECORDS_UNREADABLE",
        meaning: "ledger record files could not be read and are not counted",
        fix: "Run `canon gate check` to name the unreadable records, then repair or rename them.",
    },
    WarningInfo {
        code: "LEDGER_ROLLBACK_NOT_RESTORED",
        meaning: "a batch write was rolled back but the archived versions its records had replaced were not put back",
        fix: "Copy the archived versions back from the archive beside the ledger.",
    },
    WarningInfo {
        code: "LEDGER_UNREADABLE",
        meaning: "the repo's ledger could not be read, so nothing could be counted",
        fix: "Run `canon init-check` to see what is wrong in canon.yaml, fix it, then run the command again.",
    },
    WarningInfo {
        code: "LEGACY_GUIDE_STALE",
        meaning: "the installed canon skill files are the 0.27 guide and name commands later versions removed",
        fix: "Do not follow the old skill files; run `canon migrate --json`, then read `canon skills get canon`.",
    },
    WarningInfo {
        code: "LEGACY_STATE_FOUND",
        meaning: "the repo still has canon-managed files from before 0.49 that migration can update or report",
        fix: "Run `canon migrate --json` to preview the upgrade, then apply it as the preview says.",
    },
    WarningInfo {
        code: "OLD_BRIEF_FORMAT_FOUND",
        meaning: "a read command found briefs in the format canon 0.30 and earlier wrote; the commands that write and judge them are refused until they are rewritten",
        fix: "Run `canon migrate --json` to preview the rewrite, then apply it as the preview says.",
    },
    WarningInfo {
        code: "OLD_LAYOUT_FOUND",
        meaning: "a read command found a ledger laid out by canon 0.29, so the records named by the old rule are not counted and writes are refused",
        fix: "Run `canon migrate --json` to preview the move, then `canon migrate --commit --plan-digest <digest>`.",
    },
    WarningInfo {
        code: "OVERRIDE_REASON_UNUSED",
        meaning: "`--override-reason` was given but nothing was refused, so no override was recorded",
        fix: "Drop --override-reason; the command needed no override.",
    },
    WarningInfo {
        code: "OVERRIDE_RECORDED",
        meaning: "a refusal was waived under `--override-reason` and the waiver is recorded; a gap that appears later is not covered",
        fix: "Have the human review the recorded waiver and close the gap it names.",
    },
    WarningInfo {
        code: "OVERRIDE_REFUSAL_WAIVED",
        meaning: "a refusal was waived under `--override-reason`",
        fix: "Close the gap the waived refusal names, so the waiver is no longer needed.",
    },
    WarningInfo {
        code: "POLICY_APPROVAL_UNREADABLE",
        meaning: "`.canon/policy.approval.json` cannot be read, so the policy in force cannot be checked against its approval; shipping or reopening a subject is refused as a closed gate (exit 2), and `--override-reason` does not waive it",
        fix: "Restore or repair `.canon/policy.approval.json`, or have the human run `canon policy approve` again.",
    },
    WarningInfo {
        code: "POLICY_CHANGED_SINCE_APPROVAL",
        meaning: "`.canon/policy.yaml` differs from the bytes a human approved; shipping or reopening a subject refuses until it is re-approved or restored, and `--override-reason` does not waive it",
        fix: "Restore `.canon/policy.yaml` to the approved bytes, or have the human run `canon policy approve` again.",
    },
    WarningInfo {
        code: "POLICY_MIGRATION_WAITS",
        meaning: "a repository on a server has a policy with keys that moved into its `lint` section; a person has to approve the move, and everything else of the migration is done without it",
        fix: "Whoever runs the server shows the person the rules in the message and, with their answer, runs `canon-server migrate --repository <owner/name> --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source>`.",
    },
    WarningInfo {
        code: "POLICY_MISSING",
        meaning: "`.canon/policy.yaml` does not exist, so the gate requires no evidence, failure cases or review",
        fix: "Write `.canon/policy.yaml` with a `lint` section and have the human approve it; `canon skills get canon-policy` lists the rules.",
    },
    WarningInfo {
        code: "POLICY_NOT_APPROVED",
        meaning: "`.canon/policy.yaml` has no approval record",
        fix: "Have a human review the policy and run `canon policy approve --approver <who>`.",
    },
    WarningInfo {
        code: "POLICY_SPEC_COVERAGE_ABSENT",
        meaning: "the policy has no `lint` section, so the gate requires no evidence, failure cases or review",
        fix: "Add a `lint` section to `.canon/policy.yaml`, with `evidence-missing`, `case-missing` and `review-missing` for these three, and have the human approve it.",
    },
    WarningInfo {
        code: "POLICY_SPEC_COVERAGE_INVALID",
        meaning: "what the policy asks of the lint rules cannot be told, because an entry of `lint` is wrong or a key it replaced in 0.73 is left, so the gate refuses and the review guard cannot read whether review is required",
        fix: "Run `canon gate check`, which names the entry; run `canon migrate` for a key that moved.",
    },
    WarningInfo {
        code: "POLICY_UNREADABLE",
        meaning: "`.canon/policy.yaml` cannot be read and falls back to defaults, so the gate requires no evidence, failure cases or review",
        fix: "Fix `.canon/policy.yaml` so it parses, then have the human approve it.",
    },
    WarningInfo {
        code: "QUERY_PLUGIN_DIAGNOSTIC",
        meaning: "a `query --plugin` projection reported a diagnostic; the records are listed without that projection where it failed",
        fix: "Read the diagnostic in the message and fix the plugin or the record it names.",
    },
    WarningInfo {
        code: "RECORD_MISNAMED",
        meaning: "a file of one record has a name that is not the one its content makes and no file of the right name holds the same; `canon migrate` leaves it and `canon gate check` reports it",
        fix: "Restore the file under its name from git history (`git log --follow -- <file>`), or remove it when the record is not wanted.",
    },
    WarningInfo {
        code: "REFERENCES_UNCHECKED",
        meaning: "the sources that records refer to could not be read, so references to missing sources were not checked",
        fix: "Make the sources readable (the message names the cause), then run the command again.",
    },
    WarningInfo {
        code: "REPORT_COPY_NAMES_MACHINE",
        meaning: "a `--report` file that is stored without the `hostname` attribute of its suites is bound as an `--artifact` too, whose copy is stored as it is and names the machine",
        fix: "Leave out the --artifact for that file, or keep it when the name may be published.",
    },
    WarningInfo {
        code: "RETRIEVE_REGIME_FELL_BACK",
        meaning: "`retrieve` served guidance from a regime derived by fallback instead of the one asked for",
        fix: "Pass the regime that holds the guidance you want with --regime, or record guidance under the requested regime.",
    },
    WarningInfo {
        code: "REVIEW_FIX_ABSENT",
        meaning: "a signed review is the look at the fix of a blocker closed `fixed`, and the reviewed commit does not contain the commit the close names; the review is recorded and counts",
        fix: "Check that what you read has the fix; if it did not, review the commit that has it (`canon reviews scenario <SCENARIO_ID> --rev <commit>`).",
    },
    WarningInfo {
        code: "REVIEW_RECORDS_UNMIGRATED",
        meaning: "scenarios have a review that predates review pinning and does not count",
        fix: "Run `canon migrate`, which rewrites such a review only if it can show the review is still current; otherwise record a new one (`canon reviews scenario`).",
    },
    WarningInfo {
        code: "REVIEW_ROUND_CONFLICT",
        meaning: "`reviews brief` or `findings create` names a round the policy's review round cap (`review-rounds`) refuses: past the cap with no escalation, or lower than a round already recorded in the stage; nothing was written (the reason, `OVER_CAP` or `BACKWARD`, names which); under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Send the open findings to the human and record the next round with --escalation; after the mode ends `canon gate check` fails on the round.",
    },
    WarningInfo {
        code: "ROLE_UNKNOWN_RECORDED",
        meaning: "`--as` or `--role` names a role that is not a known role or one the policy names; the command runs and records the value as given",
        fix: "Pass planner, implementer, reviewer, orchestrator or a role the policy names.",
    },
    WarningInfo {
        code: "SCENARIO_CONFLICT",
        meaning: "the scenario's lifecycle state or surface coverage does not allow the call: it is already retired/superseded, has a forked scenario_state, would leave an active surface missing a required case, supersedes itself, names a closed replacement, creates a supersession cycle, or a new scenario asks for a number that records name; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Add a scenario of the case the message names to the feature surface; after the mode ends `canon gate check` asks for it where the policy requires the case.",
    },
    WarningInfo {
        code: "SCENARIO_INDEX_CHECK_FAILED",
        meaning: "whether the scenario index is stale could not be checked",
        fix: "Run `canon inventory sync` and read the error it names.",
    },
    WarningInfo {
        code: "SCENARIO_INDEX_NOT_REFRESHED",
        meaning: "the scenario index is stale and could not be refreshed, so graded answers may describe specs the files no longer say",
        fix: "Run `canon inventory sync`; it names each format violation, duplicate id or lock problem to fix.",
    },
    WarningInfo {
        code: "SCENARIO_INDEX_REFRESHED",
        meaning: "a read command refreshed a stale scenario index from changed .feature files and reports what it wrote",
        fix: "Run `canon inventory sync` to list any tag diagnostics the refresh found.",
    },
    WarningInfo {
        code: "SCENARIO_STATE_GITIGNORED",
        meaning: "a `scenario_state` record was written under `.canon/ledger/kind=scenario_state/`, which the repository's `.gitignore` currently ignores",
        fix: "Add `!.canon/ledger/kind=scenario_state/` to `.gitignore` so the lifecycle decision is committed.",
    },
    WarningInfo {
        code: "SCENARIO_SUBJECT_UNKNOWN",
        meaning: "scenarios are tagged `@subject:<id>` but no subject with that id exists",
        fix: "Create the subject with `canon subjects create`, or correct the `@subject` tag.",
    },
    WarningInfo {
        code: "SEARCH_GITIGNORE_MISSING",
        meaning: "the repo's .gitignore lacks the line of the search index directory",
        fix: "Run `canon init` or `canon migrate` to add the line to .gitignore.",
    },
    WarningInfo {
        code: "SEARCH_INDEX_IN_MEMORY",
        meaning: "the search index file could not be written or deleted, so the index was built in memory for this run",
        fix: "Make `.canon/index` writable, then run the command again.",
    },
    WarningInfo {
        code: "SEARCH_INDEX_REBUILT",
        meaning: "the search index file was not a usable database, so it was deleted and rebuilt",
        fix: "Nothing to do; if it recurs, check the disk and permissions of `.canon/index`.",
    },
    WarningInfo {
        code: "STALENESS_UNRESOLVABLE",
        meaning: "some (subject, role) cells of passing evidence could not be checked for staleness against their base commit: it is not in this repository (`base_missing`: a shallow clone, a pruned commit), it is not an ancestor of HEAD (`base_not_ancestor`), or git did not answer (`git_unavailable`); the message counts the cells of each reason and names each with its subject, record and commit (a text names the first three and how many more). `canon gate check` says the same as its `staleness_unresolvable` advisory; verdicts and exit statuses are unchanged. `evidence-stale: off` in `.canon/policy.yaml` asks git nothing, so neither is printed",
        fix: "Read the base commits: in a shallow clone run `git fetch --unshallow`, and check that `git` runs in this repository; a base that is not an ancestor of HEAD (a squash merge, a rebase) is judged as `<base>..HEAD`, so record fresh evidence on the code as it stands to clear it.",
    },
    WarningInfo {
        code: "STORAGE_ROWS_NOT_CARRIED",
        meaning: "`canon migrate` removed a Postgres or S3 setting of canon.yaml: the rows or objects that setting held are not copied, and `.canon/progress.db` starts empty; the message names the schema, the bucket or the routing or aging entry",
        fix: "Nothing to do for a store that never held records; otherwise export the rows with canon 0.45 first and keep them outside the repository.",
    },
    WarningInfo {
        code: "STRATEGY_DEMOTED",
        meaning: "later contradictory evidence demoted an active strategy while its promotion was blocked",
        fix: "Review the contradicting trajectory before promoting the strategy again.",
    },
    WarningInfo {
        code: "SUBJECT_APPROVAL_REQUIRED",
        meaning: "the status transition needs an approval, a review or evidence the subject does not have; error.details names each cause when there are several, and nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Get what the message names (the approval, the review, the evidence); after the mode ends `canon gate check` fails on the subject until it is there.",
    },
    WarningInfo {
        code: "SUBJECT_INVALID",
        meaning: "the status transition breaks a rule of the gate that is not a missing approval, review or evidence; error.details names each cause when there are several; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Close the blocker finding or escalate the review round the message names; after the mode ends `canon gate check` fails on the subject until then.",
    },
    WarningInfo {
        code: "SUBJECT_OVERRIDE_ON_RECORD",
        meaning: "a subject stands in its status under a recorded `--override-reason` waiver of gate refusals",
        fix: "Close the gaps the waiver names, then move the subject again without an override.",
    },
    WarningInfo {
        code: "SUBJECT_REOPENED",
        meaning: "a shipped subject was reopened for a follow-up change; shipping again runs every guard",
        fix: "Keep the follow-up in its change, then scenario, evidence and review, before shipping again.",
    },
    WarningInfo {
        code: "SURFACE_REF_UNMATCHED",
        meaning: "a `--surface-ref` value that is not `effect:...` matches no file of the working tree: it is a path pattern read from the repository root (`src/` and `src` the directory, `src/**`, `src/*.rs`; `*` and `?` do not cross `/`, `**` does), so evidence that declares it can never go stale; the value is recorded as given",
        fix: "Spell the value as a file, a directory or a pattern from the repository root that matches at least one file, then record the evidence again (a pattern that matches nothing yet is allowed: it is recorded).",
    },
    WarningInfo {
        code: "TASK_EVIDENCE_REQUIRED",
        meaning: "`tasks done` refused to flip the task: its evidence does not support it; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Record the task's evidence with `canon evidence add --task`; the checked line says it had none.",
    },
    WarningInfo {
        code: "TASK_PROOF_IS_CANON_COMMAND",
        meaning: "a task was flipped on evidence that binds no file and cites a canon command, which reports on canon's own records and proves nothing",
        fix: "Bind the artifact or report that proves the task with `canon evidence add --artifact <path>`.",
    },
    WarningInfo {
        code: "TASK_REIMPORT_INCOMPLETE",
        meaning: "a task was flipped but its change did not re-import cleanly, so the task status record may disagree with the plan",
        fix: "Run `canon ingest-plans` to see why the change did not import.",
    },
    WarningInfo {
        code: "TASK_STATUS_NOT_REFRESHED",
        meaning: "a task was flipped but its status record was not refreshed, so `canon query --kind task` may not match the plan",
        fix: "Run `canon ingest-plans` so the task records match the plan.",
    },
    WarningInfo {
        code: "UNKNOWN_ROLE_IGNORED",
        meaning: "`CANON_ROLE` holds a value that is not a role and was ignored, because the command (`schema`, `context`, `skills get`) does not depend on the role",
        fix: "Set CANON_ROLE to planner, implementer, reviewer or orchestrator, or unset it.",
    },
    WarningInfo {
        code: "WORKFLOW_BOTH_PATHS",
        meaning: "`workflows done` left both paths of a `notNeededWhen` condition recorded: a step and a step it was to replace are both done, so every step that names it is asked. The message names the two steps",
        fix: "Nothing to do when both pieces of work are meant; else finish the steps of the whole path.",
    },
    WarningInfo {
        code: "WORKFLOW_BRANCHES_REQUIRED",
        meaning: "a workflow version locked as it stands splits a step into separate branches that each hold a required step, so a change cannot take one of them alone: canon asks for every step. The message names the step, the branches and their required steps; the version is used as before",
        fix: "In a new version file, make a branch skippable or join the branches, then run `canon workflows lock`.",
    },
    WarningInfo {
        code: "WORKFLOW_CONDITION_UNCHECKED",
        meaning: "`workflows check` found a `notNeededWhen` that can leave out a step with a `verify` or a `role`: whoever records what decides the condition then removes an independent check. The definition is used as written",
        fix: "Nothing to do when that is meant; else drop the condition from the step in a new version file, then run `canon workflows lock`.",
    },
    WarningInfo {
        code: "WORKFLOW_EVIDENCE_INVALID",
        meaning: "`workflows done` got no `--evidence` for a step whose evidence is required, or a value that does not fit the step's evidence kind (`path`: a relative path without `..`; `command`: a non-empty command line; `review`: a review id; `record`: a scenario, finding or workflow event id; another kind: the regular expression `canon.yaml` `workflows.patterns.<kind>` declares); reason `WORKFLOW_EVIDENCE_PATTERN`; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Record the step again with its --evidence; after the mode ends `canon gate check` fails on it until then.",
    },
    WarningInfo {
        code: "WORKFLOW_HANDOFF_REQUIRED",
        meaning: "the first `done` in a change of a step that receives a handoff (another workflow's step names it in `handsTo`) has no `--from` (reason `WORKFLOW_HANDOFF_MISSING`); nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Record the step again with --from <event-id> when the handing step has a `done`.",
    },
    WarningInfo {
        code: "WORKFLOW_REQUIRED",
        meaning: "`canon.yaml` sets `workflows.required: true` and the record names no `--workflow` and `--step`; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Pass --workflow and --step with the next record (`canon workflows status <change>` shows the steps).",
    },
    WarningInfo {
        code: "WORKFLOW_SCALE_REQUIRED",
        meaning: "the repository has a scale file and `workflows.required: true`, and the change's workflow event or tag comes before any `canon workflows judge` of the change; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Judge the change with `canon workflows judge`.",
    },
    WarningInfo {
        code: "WORKFLOW_SCHEMA_REQUIRED",
        meaning: "`texts put` saved a workflow definition that names an evidence schema below `.canon/schemas/` which is not there yet: until it is, `workflows lock` and `workflows check` fail, `gate check` reports it, and nothing can be recorded against the version. The message names the ids of the schemas",
        fix: "Save each schema with `canon texts put <id> --expected none`, or save the definition again without the name, then run `canon workflows lock`.",
    },
    WarningInfo {
        code: "WORKFLOW_SKIP_UNCHECKED",
        meaning: "`workflows check` found a step with an independent `verify` that is `skippable: true`: `workflows skip` settles it with any rationale, and nobody verifies it. The definition is used as written",
        fix: "Nothing to do when that is meant; else write `skippable: false`, or `notNeededWhen` with the step that replaces it, in a new version file, then run `canon workflows lock`.",
    },
    WarningInfo {
        code: "WORKFLOW_STEP_CONFLICT",
        meaning: "the change's progress does not allow the event or tag: a step it `requires` is still pending (reason `WORKFLOW_STEP_OUT_OF_ORDER`, also a `verify` of a step with no `done`), or `workflows skip` named a selected step that is not skippable (reason `WORKFLOW_STEP_NOT_SKIPPABLE`); the message names the step; nothing was written; under advisory mode a missing process step is a warning with this code: the write is made and its record names it",
        fix: "Settle the step the message names; a step skipped against its definition fails `canon gate check` after the mode ends until it is done.",
    },
    WarningInfo {
        code: "WORKFLOW_SUBJECT_SHIPPED",
        meaning: "`workflows waive` or `workflows judge` wrote its record on a change of a shipped subject: `gate check --diff` counts it only in the pull request that adds the change",
        fix: "Open a new change under the subject (`canon changes create`) and record there, or reopen the subject (`canon subjects move <id> --to verifying --reason <why>`).",
    },
    WarningInfo {
        code: "WORKFLOW_WAIVER_COVERS_PULL_REQUEST",
        meaning: "a waiver answers its trigger for the whole pull request that records it, every change in it included, except one whose brief lists a file the trigger covers",
        fix: "Nothing to do when the waiver is meant for the whole pull request.",
    },
    WarningInfo {
        code: "WORKFLOW_WAIVER_KEEPS_STEPS",
        meaning: "a waiver was recorded on a change that already has recorded steps of a workflow the trigger requires: a waiver discards no record, so that workflow stays asked in full",
        fix: "Finish the steps of the workflow the change started.",
    },
    WarningInfo {
        code: "WORKFLOW_WAIVER_LASTING_APPLIES",
        meaning: "`workflows waive --one-pr` was recorded on a change that already has a waiver of the trigger without `--one-pr`: that one still covers the change in every pull request",
        fix: "Nothing to do when the lasting waiver is meant; else a later pull request is not held to the one-pull-request waiver.",
    },
    WarningInfo {
        code: "WORK_BRIEF_INCOMPLETE",
        meaning: "the brief of a `works hand` has no `Next`, `Facts`, `Changes` or `References`, or nothing under it, as a heading or a front-matter member; the message names which. The work is handed over",
        fix: "Nothing is asked; tell the receiver what is missing when it matters.",
    },
    WarningInfo {
        code: "WORK_COPY",
        meaning: "the canon server is away, and the answer is the copy this machine has of a work the caller holds; the message says from when it is, and what others did since is not in it",
        fix: "Go on with the work. `canon works get <id>` gives the work as it is once the server answers.",
    },
    WarningInfo {
        code: "WORK_ITEM_CHANGED",
        meaning: "an item that a work this session holds is about means something else now, or is dropped; the message names the item and the work. It is said once, with the next answer of a `canon works` command other than `open` and `list`, or of an `items` command that writes",
        fix: "Look at the work against the item as it is now, then `canon items mark <item> looked --for <work>`.",
    },
    WarningInfo {
        code: "WORK_KEPT",
        meaning: "an opening or a draft is on this machine alone: the canon server did not take it yet; the message names it and its place",
        fix: "Nothing to do: the next `canon works` command that reaches the server sends it. `canon works list --mine` shows what is kept, and `canon works withdraw <id>` gives it up.",
    },
    WarningInfo {
        code: "WORK_KEPT_REFUSED",
        meaning: "canon refused an opening or a draft that this machine keeps, and it is still kept; the message has the refusal and its place",
        fix: "Answer an opening by saying it again with `--work <id>` and what the refusal asks for; give a draft to the holder of the work, or claim the work and save it again. `canon works withdraw <id>` gives it up.",
    },
    WarningInfo {
        code: "WORK_KEPT_REPLACED",
        meaning: "a draft that this machine kept is forgotten without being sent, because the same caller has a newer draft of the same work; the message names the work and the time of the older one",
        fix: "Nothing to do: the newer draft counts.",
    },
    WarningInfo {
        code: "WORK_KEPT_SENT",
        meaning: "an opening or a draft that this machine kept has been sent, and canon took it; the message names the work",
        fix: "Nothing to do.",
    },
    WarningInfo {
        code: "WORK_OFF_ROADMAP_UNUSED",
        meaning: "`works open` or `works describe` was given `--off-roadmap` for a work that a milestone has, so the reason is not recorded; the message names the milestone. The work is opened",
        fix: "Nothing to do; leave `--off-roadmap` out for such a work.",
    },
    WarningInfo {
        code: "WORK_SEARCH_NOT_GIVEN",
        meaning: "nothing says what there is already for a row somebody delivers: `works open` of a fix said nothing of it, or `works searched` left a row without. The message names the rows, and after an opening the works of other repositories with the same words. The call is recorded",
        fix: "Nothing has to be done. To say it, run `canon works searched <id>` with `--closest <row>=<place>`, or `--looked <row>=<place>` and `--words <row>='<words>'`.",
    },
    WarningInfo {
        code: "WORK_TAKEN_OVER",
        meaning: "another agent took over a work this session held; the message names the work, who took it and why. It is said once, with the next `canon works` answer",
        fix: "Stop working on it and give what you have to its new holder (`canon works get <id>`).",
    },
];

/// Extract the 0.58a `RECORD_CORRUPT` reason token from a `RecordMalformed` violation detail.
pub(crate) fn record_corrupt_reason(detail: &str) -> Option<&'static str> {
    [
        "UNKNOWN_GENERATION",
        "HYBRID_FIELDS",
        "DIGEST_MISSING",
        "QUOTE_MISSING",
    ]
    .into_iter()
    .find(|reason| detail.contains(reason))
}

/// Build a `RECORD_CORRUPT` refusal naming the file from a `RecordMalformed` violation (0.58a F1/F2).
pub(crate) fn record_corrupt_from_violation(v: &canon_model::EvidenceViolation) -> CliError {
    let err = refused("RECORD_CORRUPT", format!("{}: {}", v.subject, v.detail)).hint(
        atip::Hint::text("inspect the file named in the error and restore a well-formed record"),
    );
    match record_corrupt_reason(&v.detail) {
        Some(reason) => err.reason(reason),
        None => err,
    }
}
#[cfg(test)]
mod fix_tests {
    use super::all_codes;

    #[test]
    fn every_code_has_a_clean_fix() {
        for info in all_codes() {
            assert!(!info.fix.is_empty(), "{} has an empty fix", info.code);
            assert_eq!(
                info.fix,
                info.fix.trim_end(),
                "{} fix ends in whitespace",
                info.code
            );
            assert!(
                !info.fix.contains("...") && !info.fix.contains('\u{2026}'),
                "{} fix has an ellipsis",
                info.code
            );
        }
    }

    #[test]
    fn the_registry_is_sorted_by_code_without_repeats_and_only_a_failure_is_a_verdict() {
        let codes = all_codes();
        assert!(
            codes.windows(2).all(|pair| pair[0].code < pair[1].code),
            "the registry must be sorted by code, each once"
        );
        assert!(
            codes.iter().all(|info| !(info.verdict && info.refused)),
            "a verdict is a failure after the work ran (ATIP-0002 5.1)"
        );
    }
}

/// `canon-0-35-crate-1-2` (`atip.crate12.16` and `.17`): canon's own code table can carry a `<SUBJECT>_INCOMPLETE` row (ATIP-0002 3.2) whose
/// reasons are made from its refusal rows, with the helpers of the `atip` crate. The probe row has another name, so it
/// stays a probe whatever canon registers.
#[cfg(test)]
mod incomplete_probe {
    use atip::{
        CodeInfo, Condition, ReasonInfo, count_refusals, find_code, refusal_reasons, with_row,
    };

    use super::CODES;

    const REASONS: [ReasonInfo; count_refusals(CODES)] = refusal_reasons(CODES);
    const PROBE: CodeInfo = CodeInfo::of(
        "RUN_PROBE_INCOMPLETE",
        Condition::Incomplete,
        "probe",
        "probe",
        &REASONS,
    );
    static WITH_PROBE: [CodeInfo; CODES.len() + 1] = with_row(CODES, PROBE);

    #[test]
    fn atip_crate12_16_canons_code_table_gives_a_probe_row_every_refusal_row_as_a_reason() {
        let refusals: Vec<&str> = CODES
            .iter()
            .filter(|row| row.refused)
            .map(|row| row.code)
            .collect();
        assert!(refusals.len() > 10, "canon has refusal rows");
        let reasons: Vec<&str> = REASONS.iter().map(|reason| reason.reason).collect();
        assert_eq!(
            reasons, refusals,
            "the reasons are the refusal codes, in the table's sort order"
        );
        for row in CODES.iter().filter(|row| row.refused) {
            let reason = REASONS
                .iter()
                .find(|reason| reason.reason == row.code)
                .expect("a reason");
            assert_eq!(
                (reason.meaning, reason.fix),
                (row.meaning, row.fix),
                "{}: the meaning and the fix are the row's",
                row.code
            );
        }
        // The order of the table does not matter: the same rows reversed make the same reasons.
        let mut reversed = CODES.to_vec();
        reversed.reverse();
        let from_reversed: [ReasonInfo; count_refusals(CODES)] = refusal_reasons(&reversed);
        assert_eq!(from_reversed, REASONS);
        // The probe row sits in the table in its place, so the table stays sorted by code.
        assert!(
            WITH_PROBE
                .windows(2)
                .all(|pair| pair[0].code < pair[1].code)
        );
        let probe = find_code(&WITH_PROBE, "RUN_PROBE_INCOMPLETE").expect("the probe row");
        assert_eq!(probe.reasons.len(), refusals.len());
        assert_eq!(WITH_PROBE.len(), CODES.len() + 1);
    }

    #[test]
    fn atip_crate12_17_a_reasons_list_of_the_wrong_length_stops_the_evaluation() {
        use std::panic::catch_unwind;

        // A code the table holds makes its reason: the code's name, and the row's own meaning and fix.
        let row = find_code(CODES, "PLAN_STALE").expect("canon registers PLAN_STALE");
        let reason = ReasonInfo::from_code(row);
        assert_eq!(
            (reason.reason, reason.meaning, reason.fix),
            (row.code, row.meaning, row.fix)
        );
        // A length other than the number of refusal rows stops it, so a table that gained a row without its reasons does not build.
        assert!(
            catch_unwind(|| refusal_reasons::<1>(CODES)).is_err(),
            "a reasons list of the wrong length"
        );
    }
}
