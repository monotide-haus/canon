//! The operations of the spec as the sweeps read them: a document per operation that names the arguments by the long option a person
//! types (`plan-digest`), operands apart from options, and the example as the command line that runs it.
//!
//! The spec says an argument's name as the input document does (`planDigest`); a call is a command line, and the tables of
//! `canon_cli::arg_rules` name a long option. Every name here is the option's kebab-case spelling, so a rule, a domain and a call
//! mean the same argument.

use std::sync::LazyLock;

use serde_json::{Map, Value, json};

use super::harness;

pub use super::harness::kebab;

/// One word of a command line: bare when a shell reads it as one word, else in double quotes.
fn word(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+".contains(c))
    {
        text.to_string()
    } else {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn names(value: &Value) -> Value {
    Value::Array(value.as_array().map_or_default(|names| {
        names
            .iter()
            .map(|name| json!(kebab(name.as_str().unwrap_or_default())))
            .collect()
    }))
}

fn argument_view(argument: &Value) -> Value {
    let mut view = argument.clone();
    view["name"] = json!(kebab(
        argument["name"].as_str().expect("an argument has a name")
    ));
    if argument["valueType"] == "boolean" {
        view["valueType"] = json!("switch");
    }
    if let Some(value_name) = argument["cli"]["valueName"].as_str() {
        view["valueName"] = json!(value_name);
    }
    if let Some(env) = argument["cli"]["env"].as_str() {
        view["env"] = json!(env);
    }
    if let Some(short) = argument["cli"]["short"].as_str() {
        view["short"] = json!(short);
    }
    view
}

fn constraint_view(constraint: &Value) -> Value {
    let mut view = Map::new();
    view.insert("rule".into(), constraint["rule"].clone());
    if !constraint["names"].is_null() {
        view.insert("names".into(), names(&constraint["names"]));
    }
    if let Some(when) = constraint.get("if") {
        let mut condition = Map::new();
        condition.insert(
            "name".into(),
            json!(kebab(when["name"].as_str().unwrap_or_default())),
        );
        if let Some(values) = when.get("in") {
            condition.insert("in".into(), values.clone());
        }
        view.insert("if".into(), Value::Object(condition));
    }
    for key in ["require", "forbid"] {
        if !constraint[key].is_null() {
            view.insert("then".into(), names(&constraint[key]));
        }
    }
    for key in ["code", "help"] {
        if !constraint[key].is_null() {
            view.insert(key.into(), constraint[key].clone());
        }
    }
    Value::Object(view)
}

/// The first example of an operation as a command line, the way a person types it.
fn example_line(doc: &Value) -> Option<String> {
    doc["examples"].get(0)?.as_object()?;
    let words = harness::example_words(doc);
    Some(
        std::iter::once("canon".to_string())
            .chain(words.iter().map(|w| word(w)))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn view_of(doc: &Value) -> Value {
    let path = harness::path_of(doc);
    let mut all = harness::arguments(doc);
    for argument in &mut all {
        argument["key"] = argument["name"].clone();
    }
    let keyed = |argument: &Value| {
        let mut view = argument_view(argument);
        view["key"] = argument["key"].clone();
        view
    };
    let mut operands: Vec<Value> = all
        .iter()
        .filter(|argument| !argument["cli"]["position"].is_null())
        .map(keyed)
        .collect();
    operands.sort_by_key(|operand| operand["cli"]["position"].as_u64());
    let options: Vec<Value> = all
        .iter()
        .filter(|argument| argument["cli"]["position"].is_null())
        .map(keyed)
        .collect();
    let table = canon_cli::arg_rules::validators_for(&path);
    let validators: Vec<Value> = doc["validators"]
        .as_array()
        .map_or_default(|validators| validators.iter().map(|validator| (validator, table.iter().find(|row| row.code == validator["code"] && row.description == validator["description"].as_str().unwrap_or_default()))).map(|(validator, row)| json!({ "arguments": names(&validator["arguments"]), "code": validator["code"], "description": validator["description"], "rejects": row.map_or_default(|row| row.rejects.to_vec()) })).collect());
    json!({
        "command": path,
        "path": path.split(' ').collect::<Vec<_>>(),
        "operands": operands,
        "options": options,
        "constraints": doc["constraints"].as_array().map_or_default(|rules| rules.iter().map(constraint_view).collect::<Vec<_>>()),
        "validators": validators,
        "examples": example_line(doc).into_iter().collect::<Vec<_>>(),
    })
}

/// Every operation, as the sweeps read it, in the order of the spec.
pub fn docs() -> &'static [Value] {
    static DOCS: LazyLock<Vec<Value>> =
        LazyLock::new(|| harness::leaves().into_iter().map(view_of).collect());
    &DOCS
}

/// The JSON Pointer an input document gives the argument `name` of `doc` (`plan-digest` is `/planDigest`): the `field` of a refusal that blames it.
pub fn pointer(doc: &Value, name: &str) -> String {
    let key = ["operands", "options"]
        .iter()
        .flat_map(|list| doc[*list].as_array().into_iter().flatten())
        .find(|argument| argument["name"] == name)
        .and_then(|argument| argument["key"].as_str());
    format!("/{}", key.map_or_else(|| camel(name), str::to_string))
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The command `path` as the sweeps read it.
pub fn doc_of(path: &str) -> &'static Value {
    docs()
        .iter()
        .find(|doc| doc["command"] == path)
        .unwrap_or_else(|| panic!("`{path}` is not an operation"))
}

/// The option `name` (its long spelling) of `doc`.
pub fn option<'a>(doc: &'a Value, name: &str) -> Option<&'a Value> {
    doc["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| option["name"] == name)
}
