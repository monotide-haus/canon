//! `canon schema [<OPERATION_OR_COLLECTION>] [--collection <NAME>] [--schemas] [--errors] [--error <CODE>] [--warnings]
//! [--warning <CODE>] [--search <TASK>]`: canon's catalog (ATIP-0022 1, ATIP-0035 2), the root operation the contract crate
//! supplies ([`atip::project::schema_command`]).
//!
//! Every answer is served from the catalog [`crate::spec::projection`] builds from the clap tree and canon's table, so it cannot
//! drift from what the parser accepts; the checked-in `docs/cli/canon.cli.json` holds the same answers. What clap does not
//! know of an operation (whether it reads, writes or destroys, and which roles use it) lives in one table, [`META`], with one
//! row per command; [`check_metadata`] reports every command without a row and every row clap has no command for.
//!
//! `x-canon.roles` says which roles' steps use an operation ([`CommandMeta::roles`]): the string `all` when every role's steps
//! use it, else the array of role names (empty: humans only); the tree says so once. `--as <ROLE>` (the flag alone, never
//! `CANON_ROLE`) keeps that role's operations in a tree or a collection ([`crate::spec::for_role`]). The command touches no
//! repository and no network.

use clap::Command;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::cli_error::CliErrorExt as _;
use crate::role::Role;

pub use atip::doc::Effect;

/// Metadata clap cannot supply, for one leaf command.
#[derive(Debug)]
pub struct CommandMeta {
    /// Canonical space-separated path, e.g. `evidence add`.
    pub path: &'static str,
    /// The worst the command does on any invocation. A command whose effect
    /// depends on its arguments says so in `effect_note` (0.21 D1: `subject
    /// status` is `write`, and reads only without `--to`), rather than
    /// being listed as the weaker of the two.
    pub effect: Effect,
    /// The arguments under which the command does less than `effect`.
    pub effect_note: Option<&'static str>,
    /// The roles whose steps use the command (0.21 D3, the plan's step
    /// ownership). Empty: humans only (the command records a human's
    /// decision); the unfiltered `canon schema` lists it.
    pub roles: &'static [Role],
}

/// One row of [`META`].
const fn row(path: &'static str, effect: Effect, roles: &'static [Role]) -> CommandMeta {
    CommandMeta {
        path,
        effect,
        effect_note: None,
        roles,
    }
}

/// What `x-canon.roles` holds for a command the steps of all four roles use (0.38): the string, in place of the four names.
pub const ROLES_ALL: &str = "all";

/// What the root of the tree says, once, about the two forms of `x-canon.roles` (0.38).
pub const ROLES_FORM: &str = "x-canon.roles of a command is the string all (every role) or an array of role names; an empty array is humans only";

impl CommandMeta {
    /// The value of `x-canon.roles` of the command: `all` when every role's steps use it, else the array of role names.
    pub fn roles_value(&self) -> serde_json::Value {
        if crate::role::ALL
            .iter()
            .all(|role| self.roles.contains(role))
        {
            serde_json::Value::String(ROLES_ALL.to_string())
        } else {
            serde_json::Value::Array(
                self.roles
                    .iter()
                    .map(|role| serde_json::Value::String(role.as_str().to_string()))
                    .collect(),
            )
        }
    }

    const fn note(mut self, note: &'static str) -> Self {
        self.effect_note = Some(note);
        self
    }
}

use Effect::{Destructive, Read, Write};
use Role::{Implementer as I, Orchestrator as O, Planner as P, Reviewer as R};

const EVERYONE: &[Role] = &[P, I, R, O];
const HUMAN: &[Role] = &[];

/// One row per operation of canon's table, by its command words; the crate's `schema` and `skills` operations have none.
pub const META: &[CommandMeta] = &[
    row("adapter-authorize", Read, &[O]),
    row("adapter-validate", Read, &[O]),
    row("artifacts prune", Destructive, &[O]),
    row("artifacts verify", Read, &[O]),
    row("board", Read, EVERYONE),
    row("briefs approve", Write, &[P, O]).note("--delegated approves under the policy's delegation: it writes only the brief, never the policy approval; a refused call writes nothing"),
    row("briefs get", Read, &[P, R]).note("keeps the derived index of the record files and `.feature` files (writes the gitignored .canon/index/records.json and .canon/index/.gitignore when one changed or it is missing) so that it opens only the change's own records; `--body` notes the digest of the text it showed under `canon/shown/` in the git directory, for the command that names it next; nothing else in the work tree changes, and a refused call writes no record"),
    row("briefs check", Read, &[P, R]).note("keeps the derived index of the record files and `.feature` files so that it opens only the change's own records: writes the gitignored .canon/index/records.json and .canon/index/.gitignore when one changed or it is missing; a current file is not written, and one that cannot be written changes no answer"),
    row("briefs attribute", Write, &[P]).note("appends an author record only when the brief's approval digest differs from the last record's; a refused call writes nothing"),
    row("changes create", Write, &[P]),
    row("changes defer", Write, HUMAN),
    row("changes drop", Write, HUMAN),
    row("changes reopen", Write, HUMAN),
    row("briefs list", Read, &[P, O]).note("keeps the code trees it computed so that git is not asked for them again (writes the gitignored .canon/index/code.json, .canon/index/code.git-index and .canon/index/.gitignore when one changed or it is missing); a current file is not written, and one that cannot be written changes no answer"),
    row("changes get", Read, EVERYONE).note("keeps a derived index of the record files and `.feature` files so that it opens only the change's own, and the code trees it computed so that git is not asked for them again: writes the gitignored .canon/index/records.json, .canon/index/code.json, .canon/index/code.git-index and .canon/index/.gitignore when what one says changed or it is missing; a current file is not written, and one that cannot be written changes no answer"),
    row("changes list", Read, EVERYONE).note("keeps the code trees it computed so that git is not asked for them again (writes the gitignored .canon/index/code.json, .canon/index/code.git-index and .canon/index/.gitignore when one changed or it is missing); a current file is not written, and one that cannot be written changes no answer"),
    row("changes link", Write, &[P, I, O]),
    row("changes unlink", Write, &[P, I, O]),
    row("texts get", Read, &[P, I, R]),
    row("texts list", Read, &[P, I, R]),
    row("texts put", Write, &[P]).note("a text that does not pass its check is taken back; a brief with blockers is saved and warns; a refused call writes nothing"),
    row("files get", Read, &[P, I, R]),
    row("files list", Read, &[P, I, R]),
    row("files put", Write, &[P, I, R]),
    row("items list", Read, EVERYONE),
    row("items replace", Write, EVERYONE),
    row("items defer", Write, EVERYONE),
    row("items mark", Write, EVERYONE),
    row("directives register", Write, EVERYONE),
    row("directives list", Read, EVERYONE),
    row("directives get", Read, EVERYONE),
    row("directives mark", Write, EVERYONE),
    row("directives migrate-links", Write, EVERYONE),
    row("works search", Read, EVERYONE)
        .note("notes in `.canon/works.db`, which git ignores, that a session which holds a work called, and that one which lost it was told"),
    row("works open", Write, EVERYONE),
    row("works describe", Write, EVERYONE),
    row("works searched", Write, EVERYONE),
    row("works align", Write, EVERYONE),
    row("works get", Read, EVERYONE)
        .note("notes in `.canon/works.db`, which git ignores, that a session which holds a work called, and that one which lost it was told"),
    row("works list", Read, EVERYONE)
        .note("notes in `.canon/works.db`, which git ignores, that a session which holds a work called, and that one which lost it was told"),
    row("works claim", Write, EVERYONE)
        .note("writes the database of the works and no record"),
    row("works take-over", Write, EVERYONE),
    row("works save", Write, EVERYONE)
        .note("writes the database of the works and no record"),
    row("works release", Write, EVERYONE)
        .note("writes the database of the works and no record"),
    row("works hand", Write, EVERYONE),
    row("works ask", Write, EVERYONE),
    row("works wait", Write, EVERYONE),
    row("works block", Write, EVERYONE),
    row("works settle", Write, EVERYONE),
    row("works settle-released", Write, EVERYONE),
    row("works look", Write, EVERYONE),
    row("works close", Write, EVERYONE),
    row("works verify", Write, EVERYONE),
    row("works report", Read, EVERYONE),
    row("works withdraw", Write, EVERYONE),
    row("works check-dispatch", Read, EVERYONE),
    row("works check-directive", Read, EVERYONE),
    row("works calibrate", Read, EVERYONE),
    row("works-index", Write, &[O])
        .note("writes the database of the works, which git ignores"),
    row("works-import", Write, &[O]),
    row("works-backup", Write, &[O]).note("writes the file --output names"),
    row("context", Read, EVERYONE),
    row("context-packs create", Write, &[O, I]),
    row("context-packs get", Read, &[O, I]),
    row("context-packs verify", Read, &[O, I]),
    row("dashboard", Write, &[O]).note("prints one report, then serves until signalled; regenerates .canon/dashboard-snapshot; POST /api/briefs/approve rewrites a brief"),
    row("demo-review", Write, &[O]),
    row("demo-init", Write, &[O]),
    row("runs create", Write, &[O]),
    row("runs diff", Read, &[O]),
    row("runs end", Write, &[O]),
    row("divergences accept", Write, HUMAN).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("divergences add", Write, &[I, R]),
    row("divergences defer", Write, &[I, R]),
    row("divergences resolve", Write, &[I, R]),
    row("divergences list", Read, EVERYONE),
    row("evidence add", Write, &[I]).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("evidence add-all", Write, &[I]).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("ci-runs add", Write, &[I, O]).note("writes one `ci_run` record and moves older active `ci_run` records beyond `--keep` to `.canon/archive/kind=ci_run/`; a refused call writes nothing"),
    row("evidence audit", Write, &[I]).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("evidence approval-payload", Read, &[I, O]),
    row("artifacts store", Write, &[O]).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("export", Write, &[O]).note("writes the --output file (mode 0600), replacing it if it exists, and appends one line to .canon/audit/access.jsonl on each run that succeeds; a refused run writes neither"),
    row("features create", Write, &[P, I]),
    row("findings create", Write, &[R]),
    row("findings close", Write, &[R]),
    row("findings list", Read, EVERYONE),
    row("findings settle", Destructive, EVERYONE).note("without --commit it previews and writes nothing; a refused call writes nothing"),
    row("workflows check", Read, EVERYONE),
    row("workflows lock", Write, &[P, O]),
    row("workflows get", Read, EVERYONE),
    row("workflows status", Read, EVERYONE).note("keeps the derived index of the record files and `.feature` files so that it opens only the change's own records: writes the gitignored .canon/index/records.json and .canon/index/.gitignore when one changed or it is missing; a current file is not written, and one that cannot be written changes no answer"),
    row("workflows done", Write, EVERYONE),
    row("workflows skip", Write, EVERYONE),
    row("workflows judge", Write, &[P, O]),
    row("workflows verify", Write, &[R, O]),
    row("workflows waive", Write, &[R, O]),
    row("workflows unwaive", Write, &[R, O]),
    row("workflows retire", Destructive, EVERYONE).note("without --commit it previews and writes nothing; a refused call writes nothing"),
    row("workflows close", Destructive, EVERYONE).note("without --commit it previews and writes nothing; a refused call writes nothing"),
    row("records missing", Read, EVERYONE),
    row("roadmap check", Read, EVERYONE),
    row("milestones list", Read, EVERYONE),
    row("milestones get", Read, EVERYONE),
    row("milestones reschedule", Write, EVERYONE),
    row("milestones health", Write, EVERYONE),
    row("graph audit", Read, EVERYONE),
    row("docs check", Read, EVERYONE),
    row("docs number", Write, EVERYONE),
    row("format", Read, EVERYONE),
    row("gate check", Read, EVERYONE),
    row("gate install-hooks", Write, &[O]),
    row("gate promote", Write, &[I]),
    row("tasks done", Write, &[I]),
    row("ingest-records", Write, &[O]),
    row("ingest-plans", Write, &[O]),
    row("init", Write, &[O]),
    row("init-check", Read, &[O]),
    row("inventory sync", Write, &[I, O]),
    row("strategies approval-payload", Read, &[O]),
    row("strategies promote", Write, &[O]),
    row("strategies rollback", Write, &[O]),
    row("ledger compact", Destructive, &[O]),
    row("migrate", Destructive, &[O]),
    row("migrate-revert", Destructive, &[O]),
    row("plugins sync", Write, &[O]),
    row("policy approve", Write, HUMAN),
    row("policy get", Read, &[O]),
    row("prompts create", Write, &[O]),
    row("prompts get", Read, &[O]),
    row("purge", Destructive, &[O]).note("a committed run writes one audit line; a preview writes nothing"),
    row("query", Read, EVERYONE).note("appends one line to .canon/audit/access.jsonl; a refused run writes none"),
    row("regime-show", Read, &[O]),
    row("search", Read, EVERYONE).note("first brings the derived index up to date: writes the gitignored .canon/index/search.db (and the -wal and -shm files SQLite may add) and .canon/index/.gitignore when an input changed or the index is missing; a current index is not written"),
    row("trace", Read, EVERYONE).note("first brings the derived index up to date: writes the gitignored .canon/index/search.db (and the -wal and -shm files SQLite may add) and .canon/index/.gitignore when an input changed or the index is missing; a current index is not written"),
    row("login", Write, EVERYONE),
    row("logout", Write, EVERYONE),
    row("report build", Write, &[O]).note("scratch files go under the system temp dir"),
    row("report check", Read, &[O]).note("scratch files go under the system temp dir; writes no repo file"),
    row("report snapshot", Write, &[O]).note("scratch files go under the system temp dir"),
    row("retrieve", Read, EVERYONE),
    row("reviews brief", Write, &[R]),
    row("reviews change", Write, &[R]).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("reviews scenario", Write, &[R]).note("refreshes stale scenario-index records once nothing refuses the call; a refused call writes nothing"),
    row("reviews surface", Write, &[R]),
    row("scenarios create", Write, &[P, I]),
    row("scenarios retire", Write, HUMAN),
    row("scenarios supersede", Write, HUMAN),
    row("scenarios amend", Write, HUMAN),
    row("completion", Read, EVERYONE),
    row("selftest", Read, &[O]).note("scratch directories in the system temp dir, removed on exit"),
    row("skills-check", Read, &[O]),
    row("skills-doctor", Read, &[O]),
    row("skills-install", Write, &[O]),
    row("status", Read, EVERYONE),
    row("subjects adopt", Write, &[P, O]),
    row("subjects create", Write, &[P, O]),
    row("subjects get", Read, &[O]).note("refreshes the stale scenario-index cache once the subject is found; a refused call writes nothing"),
    row("subjects move", Write, &[O]).note("refreshes stale scenario-index records once the transition is allowed; a refused call writes nothing"),
    row("subjects unadopt", Write, &[P, O]),
];

/// The command words of every leaf under `root` but the crate's `schema` and `skills`, sorted.
pub fn leaf_paths(root: &Command) -> Vec<String> {
    fn walk(cmd: &Command, prefix: &mut Vec<String>, out: &mut Vec<String>) {
        let subs: Vec<&Command> = cmd
            .get_subcommands()
            .filter(|c| c.get_name() != "help")
            .collect();
        if subs.is_empty() {
            if !prefix.is_empty() {
                out.push(prefix.join(" "));
            }
            return;
        }
        let top = prefix.is_empty();
        for sub in subs
            .into_iter()
            .filter(|sub| !(top && matches!(sub.get_name(), "schema" | "skills")))
        {
            prefix.push(sub.get_name().to_string());
            walk(sub, prefix, out);
            prefix.pop();
        }
    }
    let mut out = Vec::new();
    walk(root, &mut Vec::new(), &mut out);
    out.sort();
    out
}

/// Drift between clap and [`META`]: empty when they agree exactly.
pub fn check_metadata(root: &Command, meta: &[CommandMeta]) -> Vec<String> {
    let leaves = leaf_paths(root);
    let mut problems = Vec::new();
    for leaf in &leaves {
        if !meta.iter().any(|m| m.path == leaf) {
            problems.push(format!("clap leaf `{leaf}` has no metadata row"));
        }
    }
    for m in meta {
        if !leaves.iter().any(|l| l == m.path) {
            problems.push(format!(
                "metadata row `{}` names no clap leaf command",
                m.path
            ));
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for m in meta {
        if seen.contains(&m.path) {
            problems.push(format!("metadata row `{}` appears twice", m.path));
        }
        seen.push(m.path);
    }
    problems
}

/// `canon schema`'s report: the `data` of one `schema` answer (ATIP-0022 1), held to the contract's catalog schema.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct SchemaReport(pub Value);

impl schemars::JsonSchema for SchemaReport {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SchemaAnswer".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let reference = format!("{}catalog.schema.json#/$defs/data", atip::schema::ID_BASE);
        schemars::json_schema!({ "$ref": reference })
    }
}

impl crate::json_out::Report for SchemaReport {
    /// A schema answer's `meta.schemaVersion` is the contract's version: the catalog is the contract's document, not a report of canon's.
    const SCHEMA_VERSION: &'static str = crate::json_out::DECLARED_MINOR;
}

/// The stable error codes `path` can emit, sorted: its row of the table (derived from the sources and kept in step by
/// `tests/schema_codes.rs`) and what it can answer on a canon server ([`crate::remote::client::codes_of`]). A path the table does not know has none.
pub fn error_codes(path: &str) -> Vec<&'static str> {
    let Some((_, codes)) = crate::schema_codes::ERROR_CODES
        .iter()
        .find(|(p, _)| *p == path)
    else {
        return Vec::new();
    };
    let mut codes = codes.to_vec();
    codes.extend(crate::remote::client::codes_of(path));
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// The minimal example invocation of the leaf command `path`.
pub fn example_for(path: &str) -> Option<&'static str> {
    crate::schema_examples::EXAMPLES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, example)| *example)
}

/// Drift between clap and the example table: empty when every leaf has one
/// example and every example names a leaf.
pub fn check_examples(root: &Command) -> Vec<String> {
    let leaves = leaf_paths(root);
    let mut problems = Vec::new();
    for leaf in &leaves {
        if example_for(leaf).is_none() {
            problems.push(format!("clap leaf `{leaf}` has no example"));
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for (path, example) in crate::schema_examples::EXAMPLES {
        if !leaves.iter().any(|l| l == path) {
            problems.push(format!("example row `{path}` names no clap leaf command"));
        }
        if seen.contains(path) {
            problems.push(format!("example row `{path}` appears twice"));
        }
        seen.push(path);
        if !example.starts_with(&format!("canon {path}")) {
            problems.push(format!(
                "example for `{path}` does not start with `canon {path}`: {example}"
            ));
        }
    }
    problems
}

pub fn meta_for(path: &str) -> Option<&'static CommandMeta> {
    META.iter().find(|m| m.path == path)
}

/// Run `canon schema` with the matches of the crate's command: print the answer and return the exit code. The selectors go to
/// the catalog as they are given ([`atip::Catalog::schema_answer`]), which refuses what names nothing it has; `--schemas`
/// without an operation breaks the `requires` of the crate's table. `as_role` (`--as`) filters a tree or a collection.
pub fn run(matches: &clap::ArgMatches, as_role: Option<Role>) -> u8 {
    const CMD: &str = "canon schema";
    let json = atip::json_mode();
    let mut arguments = Map::new();
    for name in ["operation", "collection", "error", "warning", "search"] {
        if let Some(value) = matches.get_one::<String>(name) {
            arguments.insert(name.to_string(), json!(value));
        }
    }
    for name in ["schemas", "errors", "warnings"] {
        if matches.get_flag(name) {
            arguments.insert(name.to_string(), Value::Bool(true));
        }
    }
    if arguments.contains_key("schemas") && !arguments.contains_key("operation") {
        return crate::cli_error::refused(
            "INPUT_INVALID",
            "`--schemas` answers for one operation, and the call names none",
        )
        .reason("CONSTRAINT")
        .field("/schemas")
        .hint(atip::Hint::text(
            "canon schema <OPERATION> --schemas --json",
        ))
        .emit(CMD, json);
    }
    // 0.58: the file formats canon publishes for a repository to write, `workflow/1` and `scale/1`, by their names. The answer
    // is the catalog's `schemas` kind for `workflows.check`, the operation that validates them, holding the one format named.
    if let (1, Some(file)) = (
        arguments.len(),
        arguments
            .get("operation")
            .and_then(Value::as_str)
            .and_then(crate::file_schema::File::format),
    ) {
        let data = json!({
            "kind": "schemas",
            "operation": "workflows.check",
            "schemas": { file.schema_name(): file.document() },
        });
        if json {
            crate::json_out::data("schema", &SchemaReport(data));
        } else {
            print_human(&data);
        }
        return 0;
    }
    let catalog = &crate::spec::projection().catalog;
    let data = match catalog.schema_answer(&arguments) {
        Ok(data) => data,
        Err(refusal) => return refusal.error(catalog).emit(CMD, json),
    };
    let data = match as_role {
        None => data,
        Some(role) => {
            if let Some(data) = crate::spec::for_role(data, role) {
                data
            } else {
                let field = if arguments.contains_key("collection") {
                    "/collection"
                } else {
                    "/operation"
                };
                return crate::cli_error::refused(
                    "OPERATION_NOT_FOUND",
                    format!(
                        "the {} holds no operation for the role `{}`",
                        &field[1..],
                        role.as_str()
                    ),
                )
                .field(field)
                .hint(atip::Hint::text(format!(
                    "canon schema --as {} --json",
                    role.as_str()
                )))
                .emit(CMD, json);
            }
        }
    };
    if json {
        crate::json_out::data("schema", &SchemaReport(data));
    } else {
        print_human(&data);
    }
    0
}

/// The text of an answer: one line per operation of a tree or a collection, one per code of a registry, and any other
/// document as its JSON on one line.
fn print_human(data: &Value) {
    let rows: Vec<(String, String)> = match data["kind"].as_str() {
        Some("tree" | "collection") => data["operations"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|entry| {
                (
                    entry["operation"].as_str().unwrap_or_default().to_string(),
                    format!(
                        "{:<11} {}",
                        entry["effect"].as_str().unwrap_or_default(),
                        entry["summary"].as_str().unwrap_or_default()
                    ),
                )
            })
            .collect(),
        Some(kind @ ("errors" | "warnings")) => data[kind]
            .as_array()
            .into_iter()
            .flatten()
            .map(|entry| {
                (
                    entry["code"].as_str().unwrap_or_default().to_string(),
                    entry["meaning"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect(),
        _ => {
            atip::print_line(&atip::line(data));
            return;
        }
    };
    let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    for (name, text) in rows {
        println!("{name:<width$}  {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{Arg, ArgAction};

    fn tree() -> Command {
        Command::new("canon")
            .subcommand(
                Command::new("format")
                    .arg(Arg::new("root"))
                    .arg(Arg::new("json").long("json").action(ArgAction::SetTrue)),
            )
            .subcommand(
                Command::new("evidence").subcommand(
                    Command::new("add").arg(
                        Arg::new("scenario")
                            .long("scenario")
                            .action(ArgAction::Append)
                            .required(true),
                    ),
                ),
            )
    }

    #[test]
    fn drift_is_reported_both_ways() {
        let meta = [row("format", Read, EVERYONE), row("ghost", Read, EVERYONE)];
        let problems = check_metadata(&tree(), &meta);
        assert!(problems.iter().any(|p| p.contains("`evidence add`")));
        assert!(problems.iter().any(|p| p.contains("`ghost`")));
        assert!(
            check_metadata(
                &tree(),
                &[
                    row("format", Read, EVERYONE),
                    row("evidence add", Write, &[I])
                ]
            )
            .is_empty()
        );
    }
}
