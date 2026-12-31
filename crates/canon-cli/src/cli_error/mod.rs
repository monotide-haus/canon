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

mod codes;
mod reasons;

use crate::cli_error::codes::{CODES, WARNINGS};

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
