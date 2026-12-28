//! What an idempotency key keeps: what the run it named printed, and what the key is bound to.

use std::path::Path;

use canon_model::server::{Run, BYTES_ALONE};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::refusal::invalid;
use super::{log_problem, Acting, Invocation, Output};
use crate::errors::error;

/// The answer of a write kept beside the records, in the same history commit, for a repeat of its key.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Receipt {
    pub(crate) fingerprint: String,
    /// Absent for a write about works: whoever reads the records must not read a private work here. canon gives the answer
    /// again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) run: Option<Run>,
}

/// Where the receipts of a folder are. Under canon's own receipts, which no check of canon reads.
const RECEIPTS: &str = ".canon/migrate/idempotency/server";

/// Where the answer of the call with the key `name` is kept, from the top of a folder.
pub(crate) fn receipt(name: &str) -> String {
    format!("{RECEIPTS}/{name}.json")
}

impl Receipt {
    pub(crate) fn read(folder: &Path, key: &str) -> Result<Option<Receipt>, atip::Error> {
        let path = folder.join(receipt(key));
        let unreadable = || error("INTERNAL", "the receipt of this key cannot be read");
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|problem| {
                log_problem("a receipt does not parse", &problem);
                unreadable()
            }),
            Err(problem) if problem.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(problem) => {
                log_problem("a receipt cannot be read", &problem);
                Err(unreadable())
            }
        }
    }

    pub(crate) fn write(&self, folder: &Path, key: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(folder.join(RECEIPTS))?;
        let bytes = serde_json::to_vec(self)?;
        std::fs::write(folder.join(receipt(key)), bytes)
    }
}

/// The name of a key's receipt and what the key is bound to: the caller and the operation; the input and the files.
pub(crate) fn receipt_of(
    call: &Invocation<'_>,
    role: Option<&str>,
    key: &str,
) -> Result<(String, String), atip::Error> {
    let unusable = || invalid("idempotencyKey", "the input cannot be bound to a key");
    let mut context = Map::new();
    context.insert("repository".into(), call.repository.to_string().into());
    context.insert("as".into(), role.into());
    let actor = match call.acting {
        Acting::Agent { actor, .. } => actor,
        Acting::Person => None,
    };
    let caller = format!("{}\n{}", call.caller.name, actor.unwrap_or_default());
    let name =
        atip::idempotency::Key::new("canon-server", call.operation, &context, Some(&caller), key)
            .map_err(|problem| {
            log_problem("a key cannot name a receipt", &problem);
            unusable()
        })?;
    let mut bound = call.input.clone();
    // the bytes of a file are part of the request; its name is only where a record keeps it
    let files: Vec<Value> = call
        .files
        .iter()
        .map(|file| {
            let uploaded = file.source.file_name().map(|name| name.to_string_lossy());
            let mut named = Some(&file.path);
            for argument in BYTES_ALONE {
                if bound.get(argument).and_then(Value::as_str) == Some(file.path.as_str()) {
                    bound.insert(argument.to_string(), uploaded.as_deref().into());
                    named = None;
                }
            }
            serde_json::json!([named, uploaded])
        })
        .collect();
    bound.insert("x-files".into(), files.into());
    // what is kept of a write is what one run printed, so a text answer is another request than a JSON one
    if call.output == Output::Text {
        bound.insert("x-output".into(), "text".into());
    }
    let fingerprint = atip::idempotency::fingerprint(&bound).map_err(|problem| {
        log_problem("an input cannot be bound to a key", &problem);
        unusable()
    })?;
    Ok((name.as_str().to_string(), fingerprint))
}
