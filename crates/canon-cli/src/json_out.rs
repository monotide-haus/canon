//! The `--json` output contract: `atip/2` (ATIP-0001, ATIP-0010).
//!
//! In JSON mode stdout carries exactly one document and stderr nothing:
//!
//! - success `{"ok":true,"data":<report>,"meta":{…}}` ([`data`] and friends);
//! - failure `{"ok":false,"error":{…},"meta":{…}}`, plus `data` when the
//!   command keeps a partial report on exit 1
//!   ([`crate::cli_error::CliErrorExt::emit_with_data`]).
//!
//! `meta` is `atip::Meta` (ATIP-0001 1.5): `operation` (the operation id, `evidence.add`; a collection's name before
//! `OPERATION_REQUIRED`; absent when no word resolved), `schemaVersion`, `tool`, `toolVersion`, `contract`,
//! `contractVersion`, `output` (the report's name, when the operation declares several), `context` (what the request
//! resolved: `repo` and `as`), `next` (steps `{operation, arguments, reason}`, [`crate::next`]), `warnings`, `coverage`,
//! `page`, `fields` and canon's own `x-canon`. A member with no value is absent, never `null` and never `[]`. Keys are
//! camelCase; ledger records embedded verbatim keep their own schema.
//!
//! A write's `unchanged` (a repeat found its work done), `waitingOn` and `nextOmitted` are members of its report's `data`
//! ([`Report::STATE_IN_DATA`]). A report that is a stored record, is not an object, or is a batch answer (whose `data` is
//! `items` alone) cannot take them, so they travel in `meta.x-canon`.
//!
//! A report is a [`Report`]: a struct with a derived JSON Schema, so an output without a schema does not compile. In debug
//! builds every document is validated against the contract's envelope schema ([`atip::schema::problems`]) and, when typed,
//! the report's schema; a mismatch panics, so the whole test suite is a check (T7).
//!
//! Human lines a command would print are said by [`say!`]: on stdout in human mode, nowhere in JSON mode (the document
//! carries the same account).

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::PoisonError;

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{json, Map, Value};

pub use crate::reports::Report;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::next::After;

/// The `meta` member of every envelope (ATIP-0001 1.5).
pub type Meta = atip::envelope::Meta;

static UNCHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static BATCH_INPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A write that found its work already done with identical content (a repeat
/// of a `replay-safe` or `content-keyed` leaf, D10) says so with this before
/// it prints its report: the success envelope then carries `unchanged: true`
/// in `data` (in `meta.x-canon` for a report that cannot take it), and a batch
/// reports the element `unchanged`.
pub fn mark_unchanged() {
    UNCHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Records that the run's `--input` was a batch, so a failure without `data`
/// names the batch output's version (spec 6.11).
pub fn set_batch_input(batch: bool) {
    BATCH_INPUT.store(batch, std::sync::atomic::Ordering::Relaxed);
}

/// `meta.schemaVersion` before a command is resolved.
pub const DEFAULT_SCHEMA_VERSION: &str = "1.0";

/// `meta.tool`: the executable's name.
pub const TOOL: &str = "canon";

/// `meta.contract`: the contract the output follows.
pub const CONTRACT: &str = atip::CONTRACT;

/// `meta.contractVersion`: the version of the contract canon declares on every envelope (ATIP-0004 2.4): the minor that
/// holds `planMemory`, which its plan commands declare (ATIP-0041 1.6).
pub const DECLARED_MINOR: &str = "2.1";

/// One entry of `meta.warnings`: a condition that makes the result weaker than
/// it looks. The code is registered in the warning registry ([`crate::cli_error::all_warnings`]),
/// or in the error registry when it is also an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
pub struct Warning {
    pub code: String,
    pub message: String,
    /// The argument or field the warning is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

impl Warning {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }
}

#[derive(Serialize)]
struct Success<'a, R: ?Sized> {
    ok: bool,
    data: &'a R,
    meta: Meta,
}

#[derive(Serialize)]
struct Failure<'a, R: ?Sized> {
    ok: bool,
    error: CliError,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<&'a R>,
    meta: Meta,
}

/// A write's report with the members canon adds to it (see the module docs).
#[derive(Serialize)]
struct WithState<'a, R: ?Sized> {
    #[serde(flatten)]
    report: &'a R,
    #[serde(skip_serializing_if = "Option::is_none")]
    unchanged: Option<bool>,
    #[serde(rename = "waitingOn", skip_serializing_if = "Option::is_none")]
    waiting_on: Option<&'a BTreeMap<String, usize>>,
    #[serde(rename = "nextOmitted", skip_serializing_if = "Option::is_none")]
    next_omitted: Option<usize>,
}

/// A ledger record embedded verbatim in a report: a JSON object that keeps its
/// own snake_case schema (`crates/canon-model/schemas/<kind>.schema.json`),
/// possibly redacted or cut to the `--fields` asked for, so the report's schema
/// cannot pin its members.
#[derive(Debug, Clone, Serialize)]
#[serde(transparent)]
pub struct LedgerRecord(pub Value);

impl JsonSchema for LedgerRecord {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "LedgerRecord".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "description": "A ledger record, verbatim: it keeps its own schema (`crates/canon-model/schemas/<kind>.schema.json`), minus anything redacted or left out by `--fields`"
        })
    }
}

/// The type parameter of a failure that carries no `data`: only its absence is
/// printed, so it has no members and no schema.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct NoData;

impl JsonSchema for NoData {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NoData".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        true.into()
    }
}

impl Report for NoData {
    const STATE_IN_DATA: bool = false;
}

/// `Some(Some(dir))`: the leaf took `--repo dir`; `Some(None)`: it takes `--repo` and was not given one;
/// `None` (never set, or [`set_repo_unused`]): the command names no repo, so `meta.context` is absent.
#[expect(
    clippy::option_option,
    reason = "the three states are named in the doc comment above"
)]
static REPO: std::sync::Mutex<Option<Option<PathBuf>>> = std::sync::Mutex::new(None);
static WARNINGS: std::sync::Mutex<Vec<Warning>> = std::sync::Mutex::new(Vec::new());
static FIRST_NEXT: std::sync::Mutex<Vec<crate::status::NextStep>> =
    std::sync::Mutex::new(Vec::new());
static LAST_SUCCESS_ENVELOPE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Forgets what the call said and did: the process of a batch answers one element after another, and nothing of one is
/// part of the next one's answer.
pub(crate) fn forget() {
    UNCHANGED.store(false, std::sync::atomic::Ordering::Relaxed);
    *REPO.lock().unwrap_or_else(PoisonError::into_inner) = None;
    WARNINGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    FIRST_NEXT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    LAST_SUCCESS_ENVELOPE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
}

/// Returns and clears the most recent JSON success envelope printed to stdout during this process
/// run, for ATIP-0043 1 idempotency-key receipt persistence.
pub fn take_last_success_envelope() -> Option<String> {
    LAST_SUCCESS_ENVELOPE
        .lock()
        .expect("the last-success-envelope slot is not poisoned")
        .take()
}

/// `command` (`canon findings list`, `findings list`) as its operation id (`findings.list`), or a collection's name
/// (`briefs`); none when no word resolved.
pub fn operation_of(command: &str) -> Option<String> {
    let id = command_id(command);
    if id.is_empty() {
        return None;
    }
    let id = crate::spec::op_id(&id);
    debug_assert!(
        {
            let structure = crate::spec::structure();
            structure.is_operation(&id) || structure.is_collection(&id)
        },
        "the command label `{command}` names no operation or collection of the tree"
    );
    Some(id)
}

/// Says a warning: on stderr in human mode; in JSON mode it waits for the
/// document and travels in `meta.warnings`. `code` is registered in
/// [`crate::cli_error::all_warnings`]; one situation is one code, and the same
/// code with the same message is said once.
pub fn warn(code: &'static str, message: String) {
    warn_at(code, None, message);
}

/// [`warn`] naming the argument or field the warning is about.
pub fn warn_at(code: &'static str, field: Option<&str>, message: String) {
    debug_assert!(
        crate::cli_error::warning_info(code).is_some(),
        "warning code {code} is not in cli_error::all_warnings()"
    );
    say(Warning {
        code: code.to_string(),
        message,
        field: field.map(str::to_string),
    });
}

/// [`warn`] of a warning that was put together elsewhere.
pub(crate) fn say(warning: Warning) {
    let mut warnings = WARNINGS.lock().expect("the warnings list is not poisoned");
    if warnings.contains(&warning) {
        return;
    }
    if !atip::json_mode() {
        eprintln!("{}", warning.message);
    }
    warnings.push(warning);
}

/// Puts `step` first in the `meta.next` of whatever envelope this run prints, a failure's included
/// (0.28 D9: `status`, `gate check` and `context` lead a 0.27-era repo to `canon migrate --json`).
/// An envelope without `next` gets one; one with the limit reached drops its last step into
/// `data.nextOmitted`. A plain `canon migrate` step already in the list is replaced by this one.
/// A step the caller cannot run where they are ([`crate::served::runs`]) is not put.
pub fn prepend_next(step: crate::status::NextStep) {
    if !crate::served::runs(&step.command) {
        return;
    }
    FIRST_NEXT
        .lock()
        .expect("the first-step list is not poisoned")
        .push(step);
}

/// Remembers what the parse resolved about where the command works, so
/// `meta.context` can say which repo it worked in: `Some(--repo as given)` for
/// a leaf that takes `--repo`, `None` for one that takes no context option.
/// Called once by `main`, after the parse.
pub fn set_repo(repo: Option<PathBuf>) {
    *REPO.lock().unwrap_or_else(PoisonError::into_inner) = Some(repo);
}

/// Records that the command takes no context option: `meta.context` is absent.
pub fn set_repo_unused() {
    *REPO.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// `command` as the schema id: `canon gate check`, `gate check` and `canon report check` are `gate check` and `report`.
pub fn command_id(command: &str) -> String {
    let mut words = command.split_whitespace().peekable();
    if words.peek() == Some(&"canon") {
        words.next();
    }
    words
        .take_while(|word| !word.starts_with('-'))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `path` relative to the current directory, with `..` steps where it lies outside it; `.` for the directory itself.
pub fn relative_to_cwd(path: &Path) -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    // The path's own components, absolute, with `.` and `..` folded away.
    let parts = |p: &Path| -> Vec<std::ffi::OsString> {
        let absolute = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        let mut parts: Vec<std::ffi::OsString> = Vec::new();
        for component in absolute.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    parts.pop();
                }
                other => parts.push(other.as_os_str().to_owned()),
            }
        }
        parts
    };
    let (target, base) = (parts(path), parts(&cwd));
    let shared = target.iter().zip(&base).take_while(|(a, b)| a == b).count();
    let mut relative = PathBuf::new();
    for _ in shared..base.len() {
        relative.push("..");
    }
    relative.extend(&target[shared..]);
    if relative.as_os_str().is_empty() {
        ".".to_string()
    } else {
        relative.to_string_lossy().replace('\\', "/")
    }
}

/// `meta.context` (ATIP-0001 1.6): what the request resolved and used, the repo canon worked in (a path relative to the
/// current directory, `.` for it) and the role it acted as (`--as`, else `CANON_ROLE`). Empty when it resolved neither.
pub fn context_map() -> Map<String, Value> {
    let mut context = Map::new();
    let given = REPO.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(given) = &given {
        let repo = crate::context::resolve_repo_root(given.as_deref().unwrap_or(Path::new(".")));
        context.insert("repo".to_string(), Value::String(relative_to_cwd(&repo)));
    }
    if let Some(role) = crate::role::declared() {
        context.insert("as".to_string(), Value::String(role.as_str().to_string()));
    }
    context
}

/// Whether `command` (a canonical path) writes, per [`crate::schema::META`].
fn writes(command: &str) -> bool {
    crate::schema::META
        .iter()
        .any(|row| row.path == command && row.effect != crate::schema::Effect::Read)
}

/// Whether the reports of `command` carry `unchanged`, `waitingOn` and `nextOmitted`
/// beside their own members: every write, and `status`, which names its steps.
pub fn carries_state(command: &str) -> bool {
    command == "status" || writes(command)
}

/// The members a write's report gains, as schema properties (they are optional).
pub fn state_properties() -> Map<String, Value> {
    let Value::Object(map) = json!({
        "unchanged": { "type": "boolean", "description": "true when a repeat found its work already done with identical content and wrote nothing; absent otherwise" },
        "waitingOn": { "type": "object", "additionalProperties": { "type": "integer", "minimum": 0 }, "description": "With a declared role: how many steps each other owner holds (`human` for the steps only the human takes)" },
        "nextOmitted": { "type": "integer", "minimum": 1, "description": "How many further `meta.next` steps were left out past the limit" }
    }) else {
        unreachable!("a JSON object literal")
    };
    map
}

/// `schema` with the members of [`state_properties`] added to its root.
pub fn with_state_properties(mut schema: Value) -> Value {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for (name, property) in state_properties() {
            properties.entry(name).or_insert(property);
        }
    }
    schema
}

/// `base` with its minor raised by one: a report that gained members.
pub fn bumped(base: &str) -> String {
    match base.split_once('.') {
        Some((major, minor)) => match minor.parse::<u64>() {
            Ok(minor) => format!("{major}.{}", minor + 1),
            Err(_) => base.to_string(),
        },
        None => base.to_string(),
    }
}

/// The `meta.schemaVersion` of report `R` for `command`: the report's own
/// version, one minor higher where `command` adds the members of [`state_properties`].
pub fn schema_version_of<R: Report>(command: &str) -> String {
    if R::STATE_IN_DATA && carries_state(command) {
        bumped(R::SCHEMA_VERSION)
    } else {
        R::SCHEMA_VERSION.to_string()
    }
}

/// What a write adds to its report, read off the run.
#[derive(Debug, Default)]
struct State {
    unchanged: bool,
    waiting_on: Option<BTreeMap<String, usize>>,
    next_omitted: usize,
}

impl State {
    fn of(after: Option<&After>) -> Self {
        Self {
            unchanged: UNCHANGED.load(std::sync::atomic::Ordering::Relaxed),
            waiting_on: after.and_then(|after| after.waiting_on.clone()),
            next_omitted: after.map_or(0, |after| after.omitted),
        }
    }

    fn is_empty(&self) -> bool {
        !self.unchanged && self.waiting_on.is_none() && self.next_omitted == 0
    }

    fn into_x_canon(self, x_canon: &mut Map<String, Value>) {
        if self.unchanged {
            x_canon.insert("unchanged".to_string(), json!(true));
        }
        if let Some(waiting_on) = self.waiting_on {
            x_canon.insert("waitingOn".to_string(), json!(waiting_on));
        }
        if self.next_omitted > 0 {
            x_canon.insert("nextOmitted".to_string(), json!(self.next_omitted));
        }
    }
}

/// The extra `meta` members a call passes: the keys it may hold are
/// `warnings`, `coverage`, `page` and `x-canon`.
struct Extra {
    warnings: Vec<Warning>,
    coverage: Option<Value>,
    page: Option<atip::envelope::Page>,
    x_canon: Map<String, Value>,
}

fn split_extra(extra: Value) -> Extra {
    let mut out = Extra {
        warnings: Vec::new(),
        coverage: None,
        page: None,
        x_canon: Map::new(),
    };
    let Value::Object(map) = extra else {
        return out;
    };
    for (key, value) in map {
        match key.as_str() {
            "warnings" => {
                out.warnings = serde_json::from_value(value)
                    .expect("`warnings` holds `{code, message}` objects");
            }
            "coverage" => out.coverage = Some(value),
            "page" => {
                out.page = Some(atip::envelope::Page {
                    returned: value["returned"].as_u64().unwrap_or(0),
                    next_cursor: value["nextCursor"].as_str().map(str::to_string),
                    total: value["total"].as_u64(),
                });
            }
            "x-canon" => {
                if let Value::Object(object) = value {
                    out.x_canon.extend(object);
                }
            }
            other => {
                debug_assert!(
                    false,
                    "`{other}` is not a meta member: use `x-canon` or put it in `data`"
                );
                out.x_canon.insert(other.to_string(), value);
            }
        }
    }
    out
}

/// A warning as `meta.warnings` lists it (ATIP-0003 1.1): its `field` a pointer into the input document; a warning about a
/// setting (a key of `canon.yaml`, a variable) names it in its message and has no `field`.
fn contract_warning(warning: Warning) -> atip::envelope::Warning {
    let field = warning
        .field
        .filter(|field| field.starts_with('/') || field.starts_with("--"))
        .map(|field| crate::input::field_for_body(&field).into_owned());
    atip::envelope::Warning {
        code: warning.code,
        message: warning.message,
        field,
    }
}

/// The `meta` for `command`: its steps, then `extra`'s members. `extra`'s
/// `warnings` and every warning said so far become `meta.warnings`. The second
/// value counts the steps a lead step ([`prepend_next`]) pushed past the limit.
fn build_meta(
    command: &str,
    schema_version: String,
    output: Option<String>,
    after: Option<&After>,
    extra: Value,
) -> (Meta, usize) {
    let Extra {
        mut warnings,
        coverage,
        page,
        x_canon,
    } = split_extra(extra);
    for said in std::mem::take(&mut *WARNINGS.lock().expect("the warnings list is not poisoned")) {
        if !warnings.contains(&said) {
            warnings.push(said);
        }
    }
    let mut next: Vec<atip::Step> = after.map_or_default(After::entries);
    let mut pushed_out = 0;
    let first = std::mem::take(
        &mut *FIRST_NEXT
            .lock()
            .expect("the first-step list is not poisoned"),
    );
    if !first.is_empty() {
        let mut steps: Vec<atip::Step> = first.iter().filter_map(crate::next::step_of).collect();
        let lead = steps.len();
        steps.extend(
            next.drain(..)
                .filter(|step| !(step.operation == "migrate" && step.arguments.is_empty())),
        );
        let kept = crate::status::NEXT_LIMIT.max(lead);
        pushed_out = steps.len().saturating_sub(kept);
        steps.truncate(kept);
        next = steps;
    }
    if let Some(step) = page
        .as_ref()
        .and_then(|page| page.next_cursor.as_deref())
        .and_then(crate::paging::next_page_step)
    {
        // The commit step of a destructive preview leads `meta.next` (ATIP-0041 1.1): the next page follows it.
        let behind_commit = next
            .first()
            .is_some_and(|lead| lead.arguments.get("commit") == Some(&Value::Bool(true)));
        next.insert(usize::from(behind_commit), step);
    }
    let mut meta = Meta::new(TOOL, env!("CARGO_PKG_VERSION"), schema_version);
    meta.contract_version = DECLARED_MINOR;
    meta.operation = operation_of(command);
    meta.output = output;
    let context = context_map();
    meta.context = (!context.is_empty()).then_some(context);
    meta.next = next;
    meta.warnings = warnings.into_iter().map(contract_warning).collect();
    meta.coverage = coverage;
    meta.page = page;
    if !x_canon.is_empty() {
        meta.extensions
            .insert("x-canon".to_string(), Value::Object(x_canon));
    }
    (meta, pushed_out)
}

fn success_text<R: Report>(command: &str, data: &R, after: Option<&After>, extra: Value) -> String {
    let id = command_id(command);
    let mut state = State::of(after);
    let output = output_of::<R>(&id);
    let (mut meta, pushed_out) =
        build_meta(command, schema_version_of::<R>(&id), output, after, extra);
    state.next_omitted += pushed_out;
    let in_data = R::STATE_IN_DATA && carries_state(&id);
    let wrapped = if in_data && !state.is_empty() {
        Some(WithState {
            report: data,
            unchanged: state.unchanged.then_some(true),
            waiting_on: state.waiting_on.as_ref(),
            next_omitted: (state.next_omitted > 0).then_some(state.next_omitted),
        })
    } else {
        if !state.is_empty() {
            let mut x_canon = match meta.extensions.remove("x-canon") {
                Some(Value::Object(map)) => map,
                _ => Map::new(),
            };
            state.into_x_canon(&mut x_canon);
            meta.extensions
                .insert("x-canon".to_string(), Value::Object(x_canon));
        }
        None
    };
    let text = match crate::fields::active() {
        // `--fields`: the records of `data` are cut to the kept paths after the whole report, its state included, is serialized.
        Some(active) => {
            let mut projected = match &wrapped {
                Some(wrapped) => serde_json::to_value(wrapped),
                None => serde_json::to_value(data),
            }
            .expect("a report serializes");
            active.projection.apply(&mut projected);
            meta.fields = active.projection.meta_fields().unwrap_or_default();
            atip::line(&Success {
                ok: true,
                data: &projected,
                meta,
            })
        }
        None => match &wrapped {
            Some(wrapped) => atip::line(&Success {
                ok: true,
                data: wrapped,
                meta,
            }),
            None => atip::line(&Success {
                ok: true,
                data,
                meta,
            }),
        },
    };
    #[cfg(debug_assertions)]
    validate::<R>(&id, &text);
    text
}

fn print_success<R: Report>(command: &str, data: &R, after: Option<&After>, extra: Value) {
    print_landed(&success_text(command, data, after, extra));
}

/// Prints the success envelope `text`: this process's own, or its child's once the child's records are on the server.
pub fn print_landed(text: &str) {
    *LAST_SUCCESS_ENVELOPE
        .lock()
        .expect("the last-success-envelope slot is not poisoned") = Some(text.to_string());
    atip::print_line(text);
}

/// The name of the output `data` follows: the batch output for a batch `--input` (whose elements the
/// binary carries as plain JSON), else the output of `R`; only when the command declares several.
fn output_of<R: Report>(command: &str) -> Option<String> {
    if BATCH_INPUT.load(std::sync::atomic::Ordering::Relaxed) {
        crate::reports::batch_output_name(command)
    } else {
        crate::reports::output_name::<R>(command)
    }
}

/// Prints the success envelope for `command` on stdout.
pub fn data<R: Report>(command: &str, data: &R) {
    print_success(command, data, None, Value::Null);
}

/// [`data`], and where the document shows a value of it: the first byte, and the first one after it. `hide` puts a text of the
/// same length that has no byte in common with the value in its place. `None` when `data` does not show it.
pub(crate) fn data_showing<R: Report>(
    command: &str,
    data: &mut R,
    hide: impl FnOnce(&mut R),
) -> Option<(usize, usize)> {
    const BEFORE: &str = r#"{"ok":true,"data":"#;
    let text = success_text(command, data, None, Value::Null);
    print_landed(&text);
    let shown = serde_json::to_string(data).ok()?;
    hide(data);
    let hidden = serde_json::to_string(data).ok()?;
    let is_there = text.strip_prefix(BEFORE)?.starts_with(&shown);
    if !is_there || shown.len() != hidden.len() {
        return None;
    }
    let differs = |at: &usize| shown.as_bytes()[*at] != hidden.as_bytes()[*at];
    let first = (0..shown.len()).find(differs)?;
    let last = (0..shown.len()).rfind(differs)?;
    Some((BEFORE.len() + first, BEFORE.len() + last + 1))
}

/// Prints a write's success envelope with the steps that follow it ([`crate::next`]).
pub fn data_with_next<R: Report>(command: &str, data: &R, after: &After) {
    data_with_next_and_meta(command, data, after, Value::Null);
}

/// [`data_with_next`] with extra `meta` members (a page, `coverage`, …).
pub fn data_with_next_and_meta<R: Report>(
    command: &str,
    data: &R,
    after: &After,
    extra_meta: Value,
) {
    print_success(command, data, Some(after), extra_meta);
}

/// [`data`] with extra `meta` members beside `command` (`page`, `coverage`, `warnings`).
pub fn data_with_meta<R: Report>(command: &str, data: &R, extra_meta: Value) {
    print_success(command, data, None, extra_meta);
}

/// The success envelope [`data`] prints, as a value: for a caller that answers
/// over a socket instead of stdout.
pub fn envelope<R: Report>(command: &str, data: &R) -> Value {
    serde_json::from_str(&success_text(command, data, None, Value::Null))
        .expect("the envelope is JSON")
}

/// The write envelope [`data_with_next_and_meta`] prints, as a value.
pub fn envelope_with_next<R: Report>(
    command: &str,
    data: &R,
    after: &After,
    extra_meta: Value,
) -> Value {
    serde_json::from_str(&success_text(command, data, Some(after), extra_meta))
        .expect("the envelope is JSON")
}

fn failure_text<R: Report>(
    command: &str,
    error: &CliError,
    data: Option<&R>,
    extra_meta: Value,
) -> String {
    let id = command_id(command);
    let (schema_version, output) = match data {
        Some(_) => (schema_version_of::<R>(&id), output_of::<R>(&id)),
        None => (
            crate::reports::declared_version(
                &id,
                BATCH_INPUT.load(std::sync::atomic::Ordering::Relaxed),
            )
            .unwrap_or_else(|| DEFAULT_SCHEMA_VERSION.to_string()),
            None,
        ),
    };
    let mut meta = build_meta(command, schema_version, output, None, extra_meta).0;
    if error.code() != "OPERATION_REQUIRED"
        && meta
            .operation
            .as_ref()
            .is_some_and(|id| crate::spec::structure().is_collection(id))
    {
        meta.operation = None;
    }
    let document = Failure {
        ok: false,
        error: crate::cli_error::with_usage_hint(error, command).body(),
        data,
        meta,
    };
    let text = atip::line(&document);
    #[cfg(debug_assertions)]
    validate::<R>(&id, &text);
    text
}

/// Prints the failure envelope on stdout (nothing on stderr), with `data` when
/// the command keeps a partial report.
pub fn print_failure<R: Report>(command: &str, error: &CliError, data: Option<&R>) {
    print_failure_with_meta(command, error, data, Value::Null);
}

/// [`print_failure`] with extra `meta` members beside `command` (`coverage`, …).
pub fn print_failure_with_meta<R: Report>(
    command: &str,
    error: &CliError,
    data: Option<&R>,
    extra_meta: Value,
) {
    atip::print_line(&failure_text(command, error, data, extra_meta));
}

/// The failure envelope as a value.
pub fn failure_value<R: Report>(command: &str, error: &CliError, data: Option<&R>) -> Value {
    serde_json::from_str(&failure_text(command, error, data, Value::Null))
        .expect("the envelope is JSON")
}

/// The `meta` member a command's warnings travel in: `{ "warnings":
/// [{code, message}, …] }`, or null when there is none. A warning is also said
/// on stderr in human mode by the command that raises it.
pub fn warnings_meta(warnings: &[Warning]) -> Value {
    if warnings.is_empty() {
        Value::Null
    } else {
        json!({ "warnings": warnings })
    }
}

/// Splits a payload that carries its own page `meta` ([`crate::paging`]'s
/// `page`) into `(data, meta)`, so the page state lands in `meta` beside
/// `command` instead of inside `data`.
pub fn split_meta(mut payload: Value) -> (Value, Value) {
    let meta = payload
        .as_object_mut()
        .and_then(|object| object.remove("meta"))
        .unwrap_or(Value::Null);
    (payload, meta)
}

/// Debug builds check every document against the contract's envelope schema
/// and the report's own schema (T7). A mismatch is a bug in canon, not in the caller.
#[cfg(debug_assertions)]
fn validate<R: Report>(command: &str, text: &str) {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    // How a `data` breaks its report's schema. The validator is `atip`'s own, of the `jsonschema` it links.
    type Problems = std::sync::Arc<dyn Fn(&Value) -> Vec<String> + Send + Sync>;
    type ReportValidators = Mutex<HashMap<(String, &'static str), Option<Problems>>>;
    static REPORTS: LazyLock<ReportValidators> = LazyLock::new(|| Mutex::new(HashMap::new()));

    let document: Value = serde_json::from_str(text).expect("a document is JSON");
    witness::<R>(&document);
    let problems = atip::schema::problems(atip::schema::Shape::Envelope, &document);
    assert!(
        problems.is_empty(),
        "the document breaks the atip/2 envelope schema: {problems:?}\n{text}"
    );
    let ok = document["ok"].as_bool().unwrap_or(false);
    if !ok {
        let code = document["error"]["code"].as_str().unwrap_or_default();
        let info = crate::cli_error::code_info(code);
        assert!(
            info.is_some(),
            "error code {code} is not in cli_error::all_codes()"
        );
        if let Some(reason) = document["error"]["reason"].as_str() {
            assert!(
                info.is_some_and(|info| info.find_reason(reason).is_some()),
                "reason {reason} is not registered under {code} in cli_error::all_codes()"
            );
        }
        for detail in document["error"]["details"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let (code, reason) = (
                detail["code"].as_str().unwrap_or_default(),
                detail["reason"].as_str(),
            );
            assert!(
                crate::cli_error::code_info(code).is_some_and(
                    |info| reason.is_none_or(|reason| info.find_reason(reason).is_some())
                ),
                "details item {code}/{reason:?} is not registered"
            );
        }
    }
    for warning in document["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let code = warning["code"].as_str().unwrap_or_default();
        assert!(
            crate::cli_error::warning_info(code).is_some(),
            "warning code {code} is not in cli_error::all_warnings()"
        );
    }
    let Some(data) = document.get("data") else {
        return;
    };
    if crate::fields::active().is_some() && document["meta"].get("fields").is_some() {
        // A projected answer keeps a part of each record: the envelope schema above holds it, the report's own schema does not.
        return;
    }
    let validator = REPORTS
        .lock()
        .expect("the validator cache is not poisoned")
        .entry((command.to_string(), std::any::type_name::<R>()))
        .or_insert_with(|| {
            let mut schema = crate::reports::schema_of::<R>();
            if R::STATE_IN_DATA && carries_state(command) {
                schema = with_state_properties(schema);
            }
            (schema != Value::Bool(true)).then(|| {
                let validator = atip::schema::compile(&schema).unwrap_or_else(|e| {
                    panic!(
                        "the schema of {} does not compile: {e}",
                        std::any::type_name::<R>()
                    )
                });
                std::sync::Arc::new(move |data: &Value| atip::schema::problems_of(&validator, data))
                    as Problems
            })
        })
        .clone();
    if let Some(problems_of) = validator {
        let problems = problems_of(data);
        assert!(
            problems.is_empty(),
            "`data` breaks the schema of {}: {problems:?}\n{text}",
            std::any::type_name::<R>()
        );
    }
}

/// T9: with `CANON_WITNESS_DIR` set, a debug build appends one line per document it
/// prints, `{"command", "ok", "type"}` (`type` is the report's Rust type), to
/// `<dir>/<pid>.ndjson`. `tests/grammar_t9_witness.rs` holds the lines of a whole
/// suite run against the outputs the spec declares.
#[cfg(debug_assertions)]
fn witness<R: Report>(document: &Value) {
    use std::io::Write;

    let Some(dir) = std::env::var_os("CANON_WITNESS_DIR") else {
        return;
    };
    let command = document["meta"]["operation"]
        .as_str()
        .map(crate::spec::path_of);
    let line =
        json!({ "command": command, "ok": document["ok"], "type": std::any::type_name::<R>() });
    let path = Path::new(&dir).join(format!("{}.ndjson", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| writeln!(file, "{line}"));
    assert!(
        written.is_ok(),
        "CANON_WITNESS_DIR is set and {} cannot be written",
        path.display()
    );
}

/// A command's narration: each line is said (stdout in human mode) and kept,
/// so the JSON result can carry the same account.
#[derive(Debug)]
pub struct Log {
    json: bool,
    lines: Vec<String>,
}

impl Log {
    pub fn new(json: bool) -> Self {
        Self {
            json,
            lines: Vec::new(),
        }
    }

    pub fn line(&mut self, line: impl Into<String>) {
        let line = line.into();
        crate::say!(self.json, "{line}");
        self.lines.push(line);
    }

    pub fn into_lines(self) -> Vec<String> {
        self.lines
    }
}

/// `println!` in human mode, nothing in JSON mode (stdout carries the one
/// document, stderr nothing): `say!(json, "…", args)`.
#[macro_export]
macro_rules! say {
    ($json:expr, $($arg:tt)*) => {
        if !$json { println!($($arg)*); }
    };
}

/// `print!` in human mode, nothing in JSON mode: `say_raw!(json, "…", args)`.
#[macro_export]
macro_rules! say_raw {
    ($json:expr, $($arg:tt)*) => {
        if !$json { print!($($arg)*); }
    };
}

/// `eprintln!` in human mode, nothing in JSON mode: `say_err!(json, "…", args)`.
#[macro_export]
macro_rules! say_err {
    ($json:expr, $($arg:tt)*) => {
        if !$json { eprintln!($($arg)*); }
    };
}

/// Narration for a human: `eprintln!` unless the command runs in JSON mode
/// ([`atip::json_mode`]), where stderr stays empty and the document carries the result.
#[macro_export]
macro_rules! human_err {
    ($($arg:tt)*) => {
        if !::atip::json_mode() { eprintln!($($arg)*); }
    };
}

/// A warning: `eprintln!` in human mode, an entry of `meta.warnings` in JSON mode.
/// The first argument is the registered warning code ([`crate::cli_error::all_codes`]);
/// the rest is the message, as for `format!`.
#[macro_export]
macro_rules! warn_err {
    ($code:expr, $($arg:tt)*) => {
        $crate::json_out::warn($code, format!($($arg)*))
    };
}
