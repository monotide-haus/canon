//! Every operation takes `--input <JSON|FILE|->` (ATIP-0034): its arguments as a JSON document, or a batch of them.
//!
//! clap parses the command line first, on a tree that requires nothing and reads a value with a domain as text
//! ([`crate::arg_rules::relaxed`]). [`read`] hands what it parsed to `atip::input::read`, which is ATIP-0034 3.2 steps 1 to
//! 5: it frames `--input` (inline, a file or `-`, the size bound before parsing, a batch), reads the values the command line
//! gave, merges the two (`INPUT_CONFLICT` at `/<name>`), fills `cli.env` and the defaults, and validates the document
//! against the operation's `Input` and constraints (`UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT`, `INVALID_VALUE`, `CONSTRAINT`,
//! `CONTROL_IN_DOCUMENT`). Its refusal is the answer, with the pointers of the input document.
//!
//! The handlers read clap's typed arguments, so the request is written back as a command line ([`render`]: every argument
//! the request carries as `--name=value`, the operands after `--`) and the real tree parses it; the validators of the
//! command then judge it ([`crate::validators`]).
//!
//! **A batch** (an array, or NDJSON from a file or stdin) is preflighted whole before anything runs (ATIP-0047 2): every item
//! through steps 1 to 5 and the validators, a failure there the item's own code with `field` `/<index>/…`, exit 2, nothing
//! run. Then the items run in order in one child process ([`serve_batch`]), which answers each as a `canon … --json` call
//! of its own and keeps the records it has read for the next one; the first failure, a refusal made from
//! state included, stops the run: `BATCH_INCOMPLETE`, exit 1, `field` `/<index>`, the item `failed` with its own `error`, the
//! rest `skipped`. The answer's `data` is `items` alone; the `unchanged`, `waitingOn` and `nextOmitted` of a run travel in
//! `meta.x-canon`. One batch does not stop midway on a refusal: `scenarios retire` or `supersede` on the records of a folder
//! is judged whole before it writes ([`crate::scenario_batch`]).

use std::any::TypeId;
use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::sync::OnceLock;

use clap::{Arg, ArgAction, ArgMatches, Command, FromArgMatches as _};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::reports::Report;
use crate::scenario_batch::{Closing, Pass};

/// The most bytes one document may hold; larger is refused before it is read further.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// The most elements one batch may hold.
pub const MAX_ELEMENTS: usize = 10_000;

// ---------------------------------------------------------------- batch report

/// What happened to one element of a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ItemStatus {
    /// The element ran and wrote.
    Written,
    /// The element ran and found its record already present with identical content.
    Unchanged,
    /// The element ran and failed; `error` says why.
    Failed,
    /// An earlier element failed, so this one never ran.
    Skipped,
}

/// One element of a batch, in input order.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem<R> {
    /// 0-based position in the input.
    pub index: usize,
    pub status: ItemStatus,
    /// The element's ordinary report: a `written` or `unchanged` element has one, a `failed` or `skipped` one has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<R>,
    /// The element's ordinary error, its `field` a pointer into the batch (`/2/scenario`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "crate::cli_error::error_schema")]
    pub error: Option<Value>,
}

/// `Batch<Name>Report`: the `data` of an operation run with a JSON array or NDJSON as `--input`: `items` and nothing else
/// (ATIP-0047 2.2). `R` is the operation's ordinary report; the binary itself carries each element's report as JSON.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchReport<R> {
    pub items: Vec<BatchItem<R>>,
}

impl<R: Serialize + JsonSchema> Report for BatchReport<R> {
    /// 2.1: failed items declare the ATIP error object already used on the wire.
    /// 2.0: `unchanged`, `waitingOn` and `nextOmitted` left `data` in 0.49.
    const SCHEMA_VERSION: &'static str = "2.1";
    /// A batch answer's `data` holds `items` alone: what a run adds goes to `meta.x-canon`.
    const STATE_IN_DATA: bool = false;
}

/// Whether a leaf takes a batch: every writing leaf with an enveloped report.
/// The destructive leaves, `workflows retire` and `findings settle` bind one plan (O16), `dashboard` serves until it is
/// stopped, `login` reads its token on stdin, and `logout` names one server.
pub fn batch_supported(path: &str) -> bool {
    crate::schema::meta_for(path).is_some_and(|m| m.effect == crate::schema::Effect::Write)
        && !matches!(
            path,
            "dashboard"
                | "findings settle"
                | "login"
                | "logout"
                | "workflows close"
                | "workflows retire"
        )
}

/// Whether `arg` reads an integer (its value parser is one of Rust's integer types).
pub fn is_integer(arg: &Arg) -> bool {
    let id = arg.get_value_parser().type_id();
    [
        TypeId::of::<u8>(),
        TypeId::of::<u16>(),
        TypeId::of::<u32>(),
        TypeId::of::<u64>(),
        TypeId::of::<usize>(),
        TypeId::of::<i32>(),
        TypeId::of::<i64>(),
    ]
    .iter()
    .any(|integer| id == *integer)
}

// ---------------------------------------------------------------- field pointers

/// The operands of the operation being run, `(value name, catalog name)`: what an error that names an operand by its value
/// name points at.
static OPERANDS: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// The `error.field` to print for `field`, always a JSON Pointer into the input document (ATIP-0002 1.1, ATIP-0034 3.2): a
/// pointer stays as it is, `--input` is the document as a whole (`""`), an option is the pointer of its argument
/// (`--plan-digest` → `/planDigest`) and an operand's value name the pointer of the operand (`SCENARIO_ID` → `/scenario`).
pub fn field_for_body(field: &str) -> std::borrow::Cow<'_, str> {
    if field.is_empty() || field.starts_with('/') {
        return field.into();
    }
    if field == "--input" {
        return "".into();
    }
    if let Some(long) = field.strip_prefix("--") {
        let long = long.split('=').next().unwrap_or(long);
        return atip::pointer([atip::id::camel_case(long).as_str()]).into();
    }
    let bare = field.trim_matches(|c| matches!(c, '<' | '>' | '[' | ']' | '.'));
    if let Some((_, name)) = OPERANDS
        .get()
        .into_iter()
        .flatten()
        .find(|(value_name, name)| value_name == bare || name == bare)
    {
        return atip::pointer([name.as_str()]).into();
    }
    atip::pointer([atip::id::camel_case(&bare.to_lowercase().replace('_', "-")).as_str()]).into()
}

// ---------------------------------------------------------------- the request

/// What `main` does after [`read`].
#[derive(Debug)]
pub enum Read {
    /// Run the operation: the command line the request is written back to, for the real tree to parse.
    One(Vec<OsString>),
    /// The run is over (a refusal, or a finished batch).
    Exit(ExitCode),
}

/// The command `words` name under `root`.
fn node<'a>(root: &'a Command, words: &[String]) -> Option<&'a Command> {
    words
        .iter()
        .try_fold(root, |node, word| node.find_subcommand(word))
}

/// ATIP-0034 3.2 steps 1 to 5 for the parse `first` of the relaxed tree `relaxed` (built): the operation the words resolve to,
/// its input document, and either the command line the real tree `root` (built) parses for the handlers, or a batch run here.
pub fn read(root: &Command, relaxed: &Command, first: &ArgMatches, program: OsString) -> Read {
    let json = atip::argv_wants_json();
    let leaf = atip::help::leaf(relaxed, first);
    let label = std::iter::once("canon")
        .chain(leaf.words.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    let fail = |error: CliError, label: &str| {
        crate::run::entry::record_context(root, first);
        Read::Exit(ExitCode::from(error.emit(label, json)))
    };
    let operation =
        match atip::help::require_operation(crate::spec::structure().for_crate(), &leaf.words) {
            Ok(operation) => operation,
            Err((_, error)) => return fail(error, &label),
        };
    let Some(mut spec) = crate::spec::input_spec(&operation) else {
        return fail(
            crate::cli_error::failed(
                "INTERNAL",
                format!("canon hit a bug: `{operation}` has no catalog entry"),
            )
            .hint(atip::Hint::text("report it with the command line you ran")),
            &label,
        );
    };
    let _ = OPERANDS.set(
        leaf.command
            .get_positionals()
            .map(|arg| {
                (
                    crate::arg_rules::value_name(arg),
                    atip::id::clap_argument_name(arg),
                )
            })
            .collect(),
    );
    let Some(real) = node(root, &leaf.words) else {
        return fail(
            crate::cli_error::failed(
                "INTERNAL",
                format!("canon hit a bug: `{label}` is no command of the tree"),
            )
            .hint(atip::Hint::text("report it with the command line you ran")),
            &label,
        );
    };
    let wants_json = leaf.matches.get_flag("json");
    // `texts get` reads many ids in one run: its `--input` takes a batch, which is one request
    let gathers = operation == "texts.get";
    if gathers {
        spec.input.batch = true;
        spec.input.max_items = Some(MAX_ELEMENTS as u64);
    }
    let received = match crate::remote::client::Caller::of(&spec, first) {
        Some(caller) => caller.read(&spec, leaf.command, leaf.matches),
        None => atip::input::read(&spec, leaf.command, leaf.matches, &atip::Process),
    };
    let received = received.and_then(|received| match received {
        atip::Received::Batch(requests) if gathers => gathered(requests).map(|request| {
            crate::texts::IDS_OF_A_BATCH.store(true, std::sync::atomic::Ordering::Relaxed);
            atip::Received::One(request)
        }),
        other => Ok(other),
    });
    match received {
        // ATIP-0002 4.3, ATIP-0047 1.2 (단두대 #210): a batch element that is not an object is `NOT_OBJECT` at `/<index>`; a document
        // that is neither an object nor an array keeps `""`. The reader of `--input` names the pointer.
        Err(mut error) => {
            if matches!(
                operation.as_str(),
                "changes.defer" | "changes.drop" | "changes.reopen"
            ) && error.reason_name() == Some("INVALID_VALUE")
                && error.field_pointer() == Some("/reason")
                && leaf.matches.contains_id("relayed_via")
                && leaf.matches.get_one::<String>("relayed_via").is_some()
                && leaf
                    .matches
                    .get_one::<String>("reason")
                    .is_some_and(|s| s.trim().is_empty())
            {
                error = error.reason("QUOTE_REQUIRED");
            }
            if operation == "findings.settle"
                && error.reason_name() == Some("INVALID_VALUE")
                && error.field_pointer() == Some("/reason")
                && leaf
                    .matches
                    .get_one::<String>("reason")
                    .is_some_and(|s| s.trim().is_empty())
            {
                error = crate::finding_settle::reason_required();
            }
            if error.reason_name() == Some("UNKNOWN_ARGUMENT")
                && let Some(hint) = error
                    .field_pointer()
                    .and_then(|field| field.strip_prefix('/'))
                    .and_then(|key| crate::removed::renamed_key_hint(&leaf.words.join(" "), key))
            {
                error = error.hint(atip::Hint::text(hint));
            }
            if operation == "directives.get"
                && error.reason_name() == Some("INVALID_VALUE")
                && error.field_pointer() == Some("/id")
                && let Some(given) = leaf.matches.get_one::<String>("id")
            {
                let hint = if crate::directives::id_of(given).is_some() {
                    "an id holds no `/`: write it `~`, as in `canon directives get 41~2` for `41/2`"
                } else {
                    "no id can hold this number: run `canon directives list <number>`, whose line then shows all that `get` shows"
                };
                error = error.hint(atip::Hint::text(hint));
            }
            fail(error, &label)
        }
        Ok(atip::Received::One(mut request)) => {
            // A short number stands for the long id from here on (ATIP-0056).
            if let Err(error) = crate::short::expand(&operation, &mut request) {
                return fail(error, &label);
            }
            crate::call::record(&operation, &request);
            Read::One(
                std::iter::once(program)
                    .chain(
                        render(real, &leaf.words, &request.carried(), wants_json)
                            .into_iter()
                            .map(OsString::from),
                    )
                    .collect(),
            )
        }
        Ok(atip::Received::Batch(requests)) => {
            crate::run::entry::record_context(root, first);
            crate::json_out::set_batch_input(true);
            Read::Exit(run_batch(
                root,
                real,
                &leaf.words,
                &label,
                &requests,
                wants_json,
                json,
            ))
        }
    }
}

/// The arguments of an element of a `texts get` batch that are not its ids.
fn besides(arguments: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
    arguments
        .iter()
        .filter(|(name, _)| !matches!(name.as_str(), "id" | "each"))
}

/// The one request a batch of `texts get` is: the ids of its elements in their order, answered with `texts` even when there is
/// one. Each element names one id, and nothing else may differ between them.
fn gathered(mut requests: Vec<atip::input::Request>) -> Result<atip::input::Request, CliError> {
    let mut ids = Vec::with_capacity(requests.len());
    for (index, request) in requests.iter().enumerate() {
        if request.arguments.contains_key("also")
            || !besides(&request.arguments).eq(besides(&requests[0].arguments))
        {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                "the elements of a `texts get` batch are the ids of one call: each holds one `id`, and nothing else may differ between them",
            )
            .reason("CONSTRAINT")
            .field(format!("/{index}")));
        }
        ids.extend(request.arguments.get("id").cloned());
    }
    // a batch that holds nothing is refused where it is framed
    let mut first = requests.swap_remove(0);
    let also = ids.split_off(1);
    for arguments in [&mut first.arguments, &mut first.given] {
        arguments.insert("each".to_string(), Value::Bool(true));
        if !also.is_empty() {
            arguments.insert("also".to_string(), Value::Array(also.clone()));
        }
    }
    Ok(first)
}

/// The command line of the request `arguments` of the leaf `leaf` (whose words are `words`): every argument as the flag
/// clap reads (`--name=value` once per value, a boolean `true` as `--name`, a count as that many flags), the operands after
/// `--` in their order, and `--json` when the call asked for it.
pub fn render(
    leaf: &Command,
    words: &[String],
    arguments: &Map<String, Value>,
    json: bool,
) -> Vec<String> {
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let mut line: Vec<String> = words.to_vec();
    let mut operands: Vec<(usize, Vec<String>)> = Vec::new();
    for arg in leaf.get_arguments() {
        let Some(value) = arguments.get(&atip::id::clap_argument_name(arg)) else {
            continue;
        };
        let repeatable = matches!(arg.get_action(), ArgAction::Append)
            || arg
                .get_num_args()
                .is_some_and(|range| range.max_values() > 1);
        let values: Vec<String> = match value {
            Value::Array(items) if repeatable => items.iter().map(text).collect(),
            other => vec![text(other)],
        };
        if arg.is_positional() {
            operands.push((arg.get_index().unwrap_or(usize::MAX), values));
            continue;
        }
        let Some(long) = arg.get_long() else { continue };
        match arg.get_action() {
            ArgAction::SetTrue => {
                if value == &Value::Bool(true) {
                    line.push(format!("--{long}"));
                }
            }
            ArgAction::Count => line.extend(std::iter::repeat_n(
                format!("--{long}"),
                value
                    .as_u64()
                    .map_or(0, |n| usize::try_from(n).unwrap_or(0)),
            )),
            _ => line.extend(values.into_iter().map(|value| format!("--{long}={value}"))),
        }
    }
    if json {
        line.push("--json".to_string());
    }
    if !operands.is_empty() {
        operands.sort_by_key(|(index, _)| *index);
        line.push("--".to_string());
        line.extend(operands.into_iter().flat_map(|(_, values)| values));
    }
    line
}

// ---------------------------------------------------------------- batch

/// `error` of the batch item at `index`: its `field` under `/<index>` (`/2/scenario`), or `/<index>` for the item as a whole.
fn at_item(error: CliError, index: usize) -> CliError {
    let field = format!(
        "/{index}{}",
        error.field_pointer().map_or_default(field_for_body)
    );
    error.field(field)
}

/// The error of a child's failure envelope, its `field` under the item. An item that stopped midway is its subject's
/// `<SUBJECT>_INCOMPLETE` (`INIT_INCOMPLETE`, `EVIDENCE_INCOMPLETE`, …) with the refusal's code as its reason (ATIP-0002 3.2), and
/// the batch is `BATCH_INCOMPLETE`.
fn error_of(envelope: &Value, index: usize) -> CliError {
    at_item(error_from(&envelope["error"]), index)
}

/// The error an envelope's `error` member `body` says.
pub(crate) fn error_from(body: &Value) -> CliError {
    let row = body["code"].as_str().and_then(crate::cli_error::code_info);
    let code = row.map_or("INTERNAL", |info| info.code);
    let mut error = crate::cli_error::failed(
        code,
        body["message"]
            .as_str()
            .unwrap_or("the element failed without a message"),
    )
    .hint(atip::Hint::text(
        body["hint"]["text"]
            .as_str()
            .unwrap_or("run the element on its own to see its output"),
    ));
    if let Some(reason) = row
        .zip(body["reason"].as_str())
        .and_then(|(info, reason)| info.find_reason(reason))
    {
        error = error.reason(reason.reason);
    }
    if let Some(field) = body["field"].as_str() {
        error = error.field(field);
    }
    if let Some(received) = body.get("received") {
        error = error.received(received.clone());
    }
    if let Some(values) = body["expected"].as_array() {
        error = error.expected(values.iter().filter_map(Value::as_str));
    }
    if let Some(values) = body["suggestions"].as_array() {
        error = error.suggestions(values.iter().filter_map(Value::as_str));
    }
    error
}

struct Child {
    exit: i32,
    envelope: Option<Value>,
    stderr: String,
}

/// The first word of the process a batch runs its elements in ([`serve_batch`]).
pub const BATCH_WORKER: &str = "--batch-worker";

/// Marker sent by the batch parent after printing the final batch report cleanly, confirming that
/// pending remote idempotency keys buffered by the worker may now be removed.
#[derive(serde::Deserialize, serde::Serialize)]
struct CommitBatch {
    commit_batch: bool,
}

/// One line the batch command sends the process that runs its elements.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Order {
    Element(Vec<String>),
    /// The pass over the elements that comes, of a batch judged whole before it writes.
    Pass(Pass),
    /// The batch finished printing cleanly: mark all buffered remote write keys answered.
    Commit(CommitBatch),
}

/// The process of a batch: asks the batch command for one command line after another and answers each with `answer`, as a
/// call of its own, until one fails (its exit status is then that element's) or none is left. On stdout a NUL byte asks
/// for the next line, and one ends the answer of each element that succeeded ([`Worker`]); no JSON document holds one. The
/// batch command sends a line only when asked, so with it gone no further element starts; a [`Pass`] is taken in on the
/// way. The elements share one seeded index ([`crate::git_rev::keep_code_index`]), removed when this returns.
pub fn serve_batch(answer: impl Fn(Vec<OsString>) -> ExitCode) -> ExitCode {
    let _index = crate::git_rev::keep_code_index();
    // A batch command that is gone must not end this process by SIGPIPE: it returns, and what it holds is removed.
    let mark = || {
        crate::run::entry::set_sigpipe(false);
        let mut out = std::io::stdout().lock();
        let marked = out.write_all(b"\0").and_then(|()| out.flush());
        crate::run::entry::set_sigpipe(true);
        marked
    };
    let mut order = String::new();
    loop {
        before_element();
        if mark().is_err() {
            crate::remote::pending::abandon_batch();
            return ExitCode::FAILURE;
        }
        let line = loop {
            order.clear();
            // the pipe from the batch command, not a request: nothing to read once that command is gone or has no more
            let ordered = std::io::stdin().read_line(&mut order);
            if !ordered.is_ok_and(|read| read > 0) {
                crate::remote::pending::abandon_batch();
                return ExitCode::SUCCESS;
            }
            match serde_json::from_str::<Order>(&order) {
                Ok(Order::Element(line)) => break line,
                Ok(Order::Pass(pass)) => crate::scenario_batch::enter(pass),
                Ok(Order::Commit(commit)) => {
                    if commit.commit_batch {
                        crate::remote::pending::complete_batch();
                    } else {
                        crate::remote::pending::abandon_batch();
                    }
                    return ExitCode::SUCCESS;
                }
                Err(_) => {
                    crate::remote::pending::abandon_batch();
                    eprintln!("canon cannot read the element of the batch");
                    return ExitCode::FAILURE;
                }
            }
        };
        let argv = std::iter::once(OsString::from("canon"))
            .chain(line.into_iter().map(OsString::from))
            .collect();
        let code = answer(argv);
        if code != ExitCode::SUCCESS {
            crate::scenario_batch::abandon();
            crate::remote::pending::abandon_batch();
            return code;
        }
        // before the mark: the batch command goes on once it reads it, and finds nothing held
        forget_element();
        // what the element said on stderr ends here; a stderr nobody reads costs that, nothing else
        let _ = std::io::stderr().write_all(b"\0");
        if mark().is_err() {
            crate::remote::pending::abandon_batch();
            return ExitCode::FAILURE;
        }
    }
}

/// The tests' way into a batch: a debug build runs the shell command `CANON_TEST_BATCH_ITEM` names before each element, so a
/// test writes or stops between two instead of waiting for the moment.
fn before_element() {
    #[cfg(debug_assertions)]
    if let Some(script) = std::env::var_os("CANON_TEST_BATCH_ITEM") {
        let _ = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .env_remove("CANON_TEST_BATCH_ITEM")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
    }
}

/// What the process of a batch forgets between two elements: everything a single call starts without. The records and
/// files it has read stay, each checked against its file's size and time before it is used again.
fn forget_element() {
    crate::call::forget();
    crate::role::forget();
    crate::json_out::forget();
    crate::brief_history::forget_histories();
    crate::fields::forget();
    canon_store::storage::forget_refused_progress_db();
}

/// The one process that answers the elements of a batch, asked element by element.
struct Worker {
    process: std::process::Child,
    orders: std::process::ChildStdin,
    answers: BufReader<std::process::ChildStdout>,
    errors: Option<std::thread::JoinHandle<Vec<u8>>>,
}

impl Worker {
    fn start(exe: &Path) -> std::io::Result<Self> {
        let mut command = std::process::Command::new(exe);
        command
            .args([BATCH_WORKER, "--json"])
            .env(crate::next::BATCH_CHILD_ENV, "1");
        crate::remote::address::pass_on(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut process = command.spawn()?;
        let orders = process.stdin.take().expect("stdin is piped");
        let answers = BufReader::new(process.stdout.take().expect("stdout is piped"));
        let mut said = process.stderr.take().expect("stderr is piped");
        let errors = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // what could be read is what is reported
            let _ = said.read_to_end(&mut bytes);
            bytes
        });
        Ok(Self {
            process,
            orders,
            answers,
            errors: Some(errors),
        })
    }

    /// Hands it the command line of the element it asked for, or the pass that comes. A process that is gone by now is one
    /// that ends without an answer: the write fails instead of ending this command by SIGPIPE, and nothing else is made of
    /// it.
    fn send(&mut self, order: &(impl Serialize + ?Sized)) {
        let mut bytes = serde_json::to_vec(order).expect("an order serializes");
        bytes.push(b'\n');
        crate::run::entry::set_sigpipe(false);
        let _ = self.orders.write_all(&bytes);
        crate::run::entry::set_sigpipe(true);
    }

    /// What it says up to its next mark, without the mark, and whether there was one: none when it ended instead.
    fn read_to_mark(&mut self) -> (Vec<u8>, bool) {
        let mut said = Vec::new();
        // a read that fails ends the answer as the end of the process does
        let _ = self.answers.read_until(0, &mut said);
        let marked = said.pop_if(|byte| *byte == 0).is_some();
        (said, marked)
    }

    /// The answer to the next element, `line` its command line. The one the process ended with carries the process's exit
    /// status and what it said on stderr.
    fn answer(&mut self, line: &[String]) -> Child {
        // nothing stands before the mark that asks for the element
        let (said, succeeded) = if self.read_to_mark().1 {
            self.send(line);
            self.read_to_mark()
        } else {
            (Vec::new(), false)
        };
        let envelope = serde_json::from_slice(&said).ok();
        if succeeded {
            return Child {
                exit: 0,
                envelope,
                stderr: String::new(),
            };
        }
        let exit = self
            .process
            .wait()
            .ok()
            .and_then(|status| status.code())
            .unwrap_or(-1);
        let errors = self
            .errors
            .take()
            .and_then(|errors| errors.join().ok())
            .unwrap_or_default();
        let last = errors.rsplit(|byte| *byte == 0).next().unwrap_or_default();
        Child {
            exit,
            envelope,
            stderr: String::from_utf8_lossy(last).trim().to_string(),
        }
    }

    /// Confirms that the batch printed cleanly, allowing the worker to mark buffered remote keys
    /// answered, then waits for it to exit.
    fn commit_and_finish(mut self) {
        if self.read_to_mark().1 {
            self.send(&CommitBatch { commit_batch: true });
        }
        self.finish();
    }

    /// Waits for it to end. With no further element to give, its stdin is closed and what it still says is read: the mark
    /// that asks for the next element must find a reader, or SIGPIPE ends the process before it is done.
    fn finish(self) {
        let Self {
            mut process,
            orders,
            mut answers,
            ..
        } = self;
        drop(orders);
        // its answers are read; neither what follows them nor how it ended changes any of them
        let _ = std::io::copy(&mut answers, &mut std::io::sink());
        let _ = process.wait();
    }
}

/// The error of a child that produced no failure document: a bug in canon, whatever the element was.
fn crashed(child: &Child) -> CliError {
    let message = if child.stderr.is_empty() {
        format!(
            "the element's run ended with exit {} and no error document",
            child.exit
        )
    } else {
        format!(
            "the element's run ended with exit {}: {}",
            child.exit, child.stderr
        )
    };
    crate::cli_error::failed("INTERNAL", message).hint(atip::Hint::text("run the element on its own to see its output, and report what it prints at https://github.com/monotide-haus/canon/issues"))
}

/// The error of a batch that stopped at element `index` (ATIP-0047 2.2): `BATCH_INCOMPLETE`, `field` exactly `/<index>`,
/// while `data.items[index].error` keeps the element's own error.
fn incomplete(element: &CliError, index: usize) -> CliError {
    crate::cli_error::failed("BATCH_INCOMPLETE", format!("the batch stopped at element {index}: {}: {}; the elements before it were applied and the ones after it were skipped", element.code(), element.message())).hint(atip::Hint::text("`data.items` says what each element did: fix the failed one, then run the batch again (the written ones report `unchanged`)"))
        .field(format!("/{index}"))
}

/// Preflights every item of the batch `requests` of the leaf `leaf` (its words `words`, under the real tree `root`), then runs
/// them in order in one child process. A batch of `scenarios retire` or `supersede` on the records of a folder is judged whole
/// in that process before it writes ([`crate::scenario_batch`]): one refused element is the answer, as one the
/// preflight refused, and nothing is written.
fn run_batch(
    root: &Command,
    leaf: &Command,
    words: &[String],
    label: &str,
    requests: &[atip::input::Request],
    wants_json: bool,
    json: bool,
) -> ExitCode {
    let refuse = |error: CliError| ExitCode::from(error.emit(label, json));
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            return refuse(
                crate::cli_error::failed(
                    "INTERNAL",
                    format!("canon cannot find its own executable to run the batch: {e}"),
                )
                .hint(atip::Hint::text("run the elements one by one instead")),
            );
        }
    };
    // `--fields` is read against the output the request selects, and the output of a batch declares none (ATIP-0030 1.1).
    if requests
        .iter()
        .any(|request| request.given.contains_key("fields"))
    {
        return refuse(crate::cli_error::refused("INPUT_INVALID", format!("`{label}` takes no `--fields` with a batch: the output of a batch declares no fields")).reason("UNKNOWN_ARGUMENT").field("/fields").expected(crate::spec::argument_names(&words.join("."))).hint(atip::Hint::text("drop `--fields`, or run one element at a time with it")));
    }
    // Preflight: the validators of every item before the first write. They read no state, so an item may name an object an
    // earlier item creates; what the state refuses is the failure of that item when it runs.
    let mut lines: Vec<Vec<String>> = Vec::with_capacity(requests.len());
    let mut calls: Vec<clap::ArgMatches> = Vec::with_capacity(requests.len());
    let mut closing: Vec<Closing> = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        // A child inherits the same environment and defaults. Rendering those as explicit flags instead changes
        // request constraints and validators, e.g. an inherited CANON_ACTOR is not an explicit --actor.
        let line = render(leaf, words, &request.given, true);
        let parsed = match root
            .clone()
            .try_get_matches_from(std::iter::once("canon".to_string()).chain(line.iter().cloned()))
        {
            Ok(parsed) => parsed,
            Err(error) => {
                return refuse(at_item(
                    crate::run::entry::usage_parts(&error, root).1,
                    index,
                ));
            }
        };
        let mut matches = parsed.clone();
        if let Ok(cli) = crate::cli::Cli::from_arg_matches_mut(&mut matches) {
            if let Some((_, error)) =
                crate::validators::refusal(&cli, root, &parsed, &request.given)
            {
                return refuse(at_item(error, index));
            }
            closing.extend(Closing::of(&cli));
        }
        calls.push(parsed);
        lines.push(line);
    }

    // A server is sent one element after another, each judged alone.
    let judged_whole = match closing_on_folders(&calls, closing.len()) {
        Ok(on_folders) => on_folders,
        Err(error) => return refuse(error),
    };
    // Each element takes the lock for its own write; a batch that finds it held starts none. On a server the lock is the
    // server's. The probe leaves nothing behind: an element that writes makes the file again.
    if let Some(parsed) = calls.first() {
        match crate::remote::client::address_of(parsed) {
            Ok(Some(_)) => {}
            Ok(None) => match crate::write_lock::hold_for_call(root, parsed) {
                Ok(Some(hold)) => hold.leave_no_trace(),
                Ok(None) => {}
                Err(code) => return code,
            },
            Err(error) => return refuse(error),
        }
    }
    let mut worker = None;
    let (report, failure) = if judged_whole {
        let mut pass = Pass {
            judging: true,
            closing,
        };
        let preview = pass.is_preview();
        tell(&mut worker, &exe, &pass);
        match run_elements(&mut worker, &exe, &lines) {
            (_, Some((index, error))) => {
                if let Some(Ok(worker)) = worker {
                    worker.finish();
                }
                // one whose process ended without an answer names no field of its own
                return refuse(if error.field_pointer().is_some() {
                    error
                } else {
                    error.field(format!("/{index}"))
                });
            }
            // a preview writes nothing: what was judged is its answer
            judged if preview => judged,
            _ => {
                pass.judging = false;
                tell(&mut worker, &exe, &pass);
                run_elements(&mut worker, &exe, &lines)
            }
        }
    } else {
        run_elements(&mut worker, &exe, &lines)
    };
    let failure = failure.map(|(index, element)| incomplete(&element, index));
    if wants_json || json {
        let data = BatchReport { items: report };
        let code = if let Some(error) = &failure {
            if let Some(Ok(worker)) = worker {
                worker.finish();
            }
            ExitCode::from(error.emit_with_data(label, true, &data))
        } else {
            crate::json_out::data(label, &data);
            if let Some(Ok(worker)) = worker {
                worker.commit_and_finish();
            }
            ExitCode::SUCCESS
        };
        return code;
    }
    for item in &report {
        let status = serde_json::to_value(item.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        println!("{label}: [{}] {status}", item.index);
    }
    if let Some(error) = failure {
        if let Some(Ok(worker)) = worker {
            worker.finish();
        }
        eprintln!("{}", error.human_text());
        ExitCode::from(error.exit())
    } else {
        if let Some(Ok(worker)) = worker {
            worker.commit_and_finish();
        }
        ExitCode::SUCCESS
    }
}

/// Whether the batch `calls`, `closing` of which close a scenario, is one to judge whole: a closing batch on folders. Where
/// each element writes is told before any of them does: one that cannot say refuses the batch, and so does a closing batch of
/// folders and servers, since a server's element cannot be judged with the others.
fn closing_on_folders(calls: &[clap::ArgMatches], closing: usize) -> Result<bool, CliError> {
    if closing == 0 {
        return Ok(false);
    }
    let mut served = None;
    for (index, call) in calls.iter().enumerate() {
        let address =
            crate::remote::client::address_of(call).map_err(|error| at_item(error, index))?;
        if served.is_some_and(|served| served != address.is_some()) {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                "a batch that closes scenarios is of folders or of canon servers: a server judges its elements alone, and nothing of a mix could be judged whole; nothing was written",
            )
            .reason("CONSTRAINT")
            .field(format!("/{index}"))
            .hint(atip::Hint::text(
                "give the elements of the folders and those of each server as batches of their own",
            )));
        }
        served = Some(address.is_some());
    }
    Ok(served == Some(false))
}

/// Tells the process of the batch, started when there is none yet, which pass over the elements comes. One that did not
/// start is reported by the first element.
fn tell(worker: &mut Option<std::io::Result<Worker>>, exe: &Path, pass: &Pass) {
    if let Ok(worker) = worker.get_or_insert_with(|| Worker::start(exe)) {
        worker.send(pass);
    }
}

/// Runs the elements `lines` in order in the process of the batch; the first failure stops the run, and is returned with its
/// index.
fn run_elements(
    worker: &mut Option<std::io::Result<Worker>>,
    exe: &Path,
    lines: &[Vec<String>],
) -> (Vec<BatchItem<Value>>, Option<(usize, CliError)>) {
    let mut report: Vec<BatchItem<Value>> = Vec::with_capacity(lines.len());
    let mut failure: Option<(usize, CliError)> = None;
    for (index, line) in lines.iter().enumerate() {
        if failure.is_some() {
            report.push(BatchItem {
                index,
                status: ItemStatus::Skipped,
                data: None,
                error: None,
            });
            continue;
        }
        let child = match worker.get_or_insert_with(|| Worker::start(exe)) {
            Ok(worker) => worker.answer(line),
            Err(e) => Child {
                exit: -1,
                envelope: None,
                stderr: format!("could not start canon: {e}"),
            },
        };
        match &child.envelope {
            Some(envelope) if envelope["ok"] == true && child.exit == 0 => {
                // `unchanged` is a member of the report, or of `meta.x-canon` for a report that cannot take one.
                let unchanged = envelope["data"]["unchanged"] == true
                    || envelope["meta"]["x-canon"]["unchanged"] == true;
                let status = if unchanged {
                    ItemStatus::Unchanged
                } else {
                    ItemStatus::Written
                };
                report.push(BatchItem {
                    index,
                    status,
                    data: Some(envelope["data"].clone()),
                    error: None,
                });
            }
            envelope => {
                let error = match envelope {
                    Some(envelope) if envelope["ok"] == false => error_of(envelope, index),
                    _ => crashed(&child),
                };
                report.push(BatchItem {
                    index,
                    status: ItemStatus::Failed,
                    data: None,
                    error: Some(
                        serde_json::to_value(error.body()).expect("an error body serializes"),
                    ),
                });
                failure = Some((index, error));
            }
        }
    }
    (report, failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// atip.midway.08: a batch element that stops midway is `failed` with its `<SUBJECT>_INCOMPLETE` and its reason as its own error, the
    /// batch is `BATCH_INCOMPLETE` (ATIP-0002 3.2, ATIP-0047 2.2); a reason the registry does not hold under the code is not carried.
    #[test]
    fn atip_midway_08_an_element_that_stopped_midway_keeps_its_code_and_reason_in_its_item_error() {
        let child = json!({"ok": false, "error": {"code": "INIT_INCOMPLETE", "reason": "SKILLS_SOURCE_NOT_FOUND", "message": "wrote canon.yaml, then the install was refused", "retryable": false}});
        let element = error_of(&child, 0);
        assert_eq!(
            (
                element.code(),
                element.reason_name(),
                element.exit(),
                element.retryable()
            ),
            ("INIT_INCOMPLETE", Some("SKILLS_SOURCE_NOT_FOUND"), 1, false)
        );
        assert_eq!(element.field_pointer(), Some("/0"));
        let batch = incomplete(&element, 0);
        assert_eq!((batch.code(), batch.exit()), ("BATCH_INCOMPLETE", 1));
        assert!(
            batch.message().contains("INIT_INCOMPLETE"),
            "{}",
            batch.message()
        );
        let made_up = json!({"ok": false, "error": {"code": "INIT_INCOMPLETE", "reason": "MADE_UP", "message": "m", "retryable": false}});
        assert_eq!(
            error_of(&made_up, 0).reason_name(),
            None,
            "an unregistered reason is dropped, so the item error stays one the registry holds"
        );
    }

    #[test]
    fn an_item_error_points_under_its_index() {
        let child = json!({"ok": false, "error": {"code": "INPUT_INVALID", "reason": "INVALID_VALUE", "field": "/round", "message": "m", "refused": true, "retryable": false}});
        assert_eq!(error_of(&child, 2).field_pointer(), Some("/2/round"));
    }
}
