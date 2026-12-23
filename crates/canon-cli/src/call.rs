//! The request this run serves (ATIP-0024 1.1): the operation the command words resolved to and the input document
//! `atip::input::read` made of the command line and `--input` ([`crate::input::read`]). A cursor is bound to its arguments
//! ([`crate::paging`]), a plan's `inputs` and its commit step are written from them ([`crate::safety`]), and `meta.operation`
//! names its operation ([`crate::json_out`]).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value};

/// The request of this run.
#[derive(Debug, Clone)]
pub struct Call {
    /// The operation id (`findings.list`).
    pub operation: String,
    /// The whole validated document: what was given, the environment and the defaults filled in.
    pub arguments: Map<String, Value>,
    /// What a step that repeats the request carries ([`atip::input::Request::carried`]): the document without what a
    /// default filled.
    pub carried: Map<String, Value>,
    /// What the command line and `--input` gave: what the constraints and the validators judge.
    pub given: Map<String, Value>,
}

static CALL: Mutex<Option<Arc<Call>>> = Mutex::new(None);

fn slot() -> MutexGuard<'static, Option<Arc<Call>>> {
    CALL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Records the request of this call. Called once by `main`, after `input::read`.
pub fn record(operation: &str, request: &atip::input::Request) {
    *slot() = Some(Arc::new(Call {
        operation: operation.to_string(),
        arguments: request.arguments.clone(),
        carried: request.carried(),
        given: request.given.clone(),
    }));
}

/// Forgets the request: the process of a batch answers one element after another, each a call of its own.
pub(crate) fn forget() {
    *slot() = None;
}

/// The request [`record`] recorded; none before `main` recorded one (a test that runs a handler directly).
pub fn get() -> Option<Arc<Call>> {
    slot().clone()
}

/// The arguments of this run when it serves `operation`, else none: a handler run without `main`, or run for another
/// operation than the one recorded, has no request to repeat.
pub fn of(operation: &str) -> Option<Arc<Call>> {
    get().filter(|call| call.operation == operation)
}

/// Whether the request gave the argument `name` (`repo`), on the command line or in `--input`: an `error.field` points at an
/// argument the request holds. Without a recorded request (a handler run directly) every argument counts as given.
pub fn gave(name: &str) -> bool {
    get().is_none_or(|call| call.given.contains_key(name))
}

/// The command line that runs this request again with the arguments `more` set, an actor or a session the environment gave
/// written out: a step runs as it stands. None without a recorded request (a batch, a handler run directly).
pub fn again(more: &[(&str, &str)]) -> Option<String> {
    let call = get()?;
    let mut arguments = call.carried.clone();
    for (name, value) in more {
        arguments.insert((*name).to_string(), Value::from(*value));
    }
    Some(crate::next::command_line(&atip::Step::new(
        call.operation.clone(),
        arguments,
    )))
}
