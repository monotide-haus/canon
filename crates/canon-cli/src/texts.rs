//! The repository's texts, read and saved whole: briefs, feature files, workflow definitions, the evidence schemas they name and
//! settings files. A save names the sha256 of the text that was read, so the second of two saves from one text is refused and
//! nothing of it is written; a text that does not pass canon's check of its kind is taken back. A brief with blockers is a draft,
//! and a definition whose schema is not there yet waits for it: each is saved and the answer says so.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use canon_model::family::FamilyKind;
use canon_model::{ChangeId, paths};
use canon_store::git::GitCall;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::brief_approve::sha256_hex;
use crate::change_read::{PartState, read_failed, write_failed};
use crate::cli::text::{TextGetArgs, TextListArgs, TextPutArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::next::After;
use crate::paging::{Page, PageMeta};
use crate::role::Role;
use crate::status::{NextStep, StepActor};
use crate::workflow::define::{Definitions, Problem};

const CANON_YAML: &str = "canon.yaml";
const POLICY_YAML: &str = ".canon/policy.yaml";

/// The one folder below `.canon/` where a schema that a definition names is a text.
const SCHEMAS_DIR: &str = ".canon/schemas/";

/// Which kind of text a path holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TextKind {
    Brief,
    Feature,
    Workflow,
    /// A JSON Schema that a workflow definition names for an evidence.
    Schema,
    Settings,
    /// A declarative roadmap JSON document.
    Roadmap,
}

/// One text in the list.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextEntry {
    /// What `texts get` and `texts put` take; absent for a path that has no id ([`id_of`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub path: String,
    pub kind: TextKind,
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// The `texts list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextListReport {
    pub texts: Vec<TextEntry>,
}

impl Report for TextListReport {}

/// The `texts get` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextReport {
    pub id: String,
    pub path: String,
    pub kind: TextKind,
    pub bytes: u64,
    pub sha256: String,
    pub body: String,
}

impl Report for TextReport {}

/// One entry of the answer for several ids: the text as a single read gives it, or why it was not read.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextResult {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<TextKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "crate::cli_error::error_schema")]
    pub error: Option<Value>,
}

/// The `texts get` report of several ids.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextManyReport {
    /// One entry for each id of the page, in the order asked.
    pub texts: Vec<TextResult>,
}

impl Report for TextManyReport {}

/// The `texts put` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextPutReport {
    pub id: String,
    pub path: String,
    pub kind: TextKind,
    pub bytes: u64,
    pub sha256: String,
    /// The sha256 of the text it replaced; absent for a new text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

impl Report for TextPutReport {}

/// The id of a repository path: `/` written `~` and `=` written `:`, so that it has the shape of an `id`. A path that itself
/// holds `~` or `:`, or a character an id cannot hold, has none: it is refused, never written as another path's id.
///
/// # Errors
/// The sentence that says why `path` has no id.
pub fn id_of(path: &str) -> Result<String, String> {
    if let Some(taken) = path.chars().find(|c| matches!(c, '~' | ':')) {
        return Err(format!(
            "`{path}` has no id: it holds `{taken}`, which an id uses for another character; rename the file"
        ));
    }
    if let Some(odd) = path
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-' | '/' | '=')))
    {
        return Err(format!(
            "`{path}` has no id: an id holds letters, digits and `._@-`, not `{odd}`; rename the file"
        ));
    }
    Ok(path.replace('/', "~").replace('=', ":"))
}

/// The path an id stands for: the inverse of [`id_of`].
pub fn path_of(id: &str) -> String {
    id.replace('~', "/").replace(':', "=")
}

/// Whether `path` is a plain relative path that stays in `repo`: no `.`, `..`, `.git` or empty segment, and no symlink on the
/// way.
pub(crate) fn contained(repo: &Path, path: &str) -> bool {
    if path.split('/').any(|segment| {
        matches!(segment, "" | "." | "..")
            || segment.eq_ignore_ascii_case(".git")
            || segment.contains('\\')
    }) {
        return false;
    }
    let mut at = repo.to_path_buf();
    path.split('/').all(|segment| {
        at.push(segment);
        !at.symlink_metadata().is_ok_and(|meta| meta.is_symlink())
    })
}

/// Whether a path that a definition names as a schema is a text: one in [`SCHEMAS_DIR`]. Everything else below `.canon/` is
/// canon's own (records, approvals, the lock), and a schema may hold any key, so a save there could write one of them.
fn takes_schema(repo: &Path, path: &str) -> bool {
    path.starts_with(SCHEMAS_DIR) && contained(repo, path)
}

/// A schema that a definition names, that is not there yet and that a save can bring.
struct Awaited<'a> {
    /// The version file that names it, and where.
    file: &'a str,
    pointer: &'a str,
    schema: &'a str,
    /// What canon's check says of the name while the file is not there.
    said: &'a str,
}

impl Awaited<'_> {
    fn is(&self, problem: &Problem) -> bool {
        problem.file == self.file && problem.pointer == self.pointer && problem.message == self.said
    }
}

fn awaited<'a>(repo: &Path, definitions: &'a Definitions) -> Vec<Awaited<'a>> {
    let absent = |path: &str| {
        repo.join(path)
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    definitions
        .versions
        .values()
        .flat_map(|version| version.schemas.iter().map(move |named| (version, named)))
        .filter_map(|(version, named)| {
            let read = definitions.schemas.get(&named.path)?;
            let said = read.compiled.as_ref().err()?;
            (read.digest.is_none()
                && takes_schema(repo, &named.path)
                && id_of(&named.path).is_ok()
                && absent(&named.path))
            .then_some(Awaited {
                file: &version.file,
                pointer: &named.pointer,
                schema: &named.path,
                said,
            })
        })
        .collect()
}

/// Where the repository keeps the texts whose place `canon.yaml` and the workflow definitions say, as paths from its root.
struct Layout<'a> {
    repo: &'a Path,
    specs: Vec<String>,
    workflows: Option<String>,
    scale: Option<String>,
    roadmap: Option<String>,
    /// The evidence schemas the definitions name, read when first asked for.
    schemas: OnceCell<BTreeSet<String>>,
}

impl<'a> Layout<'a> {
    /// A `canon.yaml` that does not read leaves only the fixed places, so that it can still be read and repaired here.
    fn read(repo: &'a Path) -> Self {
        let specs = crate::inventory::load_spec_roots(&repo.join(CANON_YAML))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|root| relative(repo, &root.root))
            .collect();
        let config = crate::workflow::define::config(repo).unwrap_or_default();
        let roadmap = match crate::roadmap::load_roadmap_section(repo) {
            Ok(Some(section)) => {
                let path = crate::roadmap::normalize_rel_str(&section.path);
                path.starts_with(".canon/").then_some(path)
            }
            Ok(None) => Some(crate::roadmap::DEFAULT_CANON_ROADMAP_PATH.to_string()),
            Err(_) => None,
        };
        Layout {
            repo,
            specs,
            workflows: config.root,
            scale: config.scale,
            roadmap,
            schemas: OnceCell::new(),
        }
    }

    fn schemas(&self) -> &BTreeSet<String> {
        self.schemas.get_or_init(|| {
            let mut out: BTreeSet<String> = if self.workflows.is_some() {
                Definitions::load(self.repo).map_or_default(|definitions| {
                    definitions
                        .versions
                        .into_values()
                        .flat_map(|version| version.schemas)
                        .map(|named| named.path)
                        .collect()
                })
            } else {
                BTreeSet::new()
            };
            if let Ok(config) = crate::workflow::define::config(self.repo) {
                for profile in config.work_stages.values() {
                    if let Some(close_schema) = &profile.require_close_receipt_schema {
                        out.insert(close_schema.clone());
                    }
                    for stage in &profile.stages {
                        if let Some(stage_schema) = &stage.require_receipt_schema {
                            out.insert(stage_schema.clone());
                        }
                    }
                }
            }
            out
        })
    }

    fn kind(&self, path: &str) -> Option<TextKind> {
        if [CANON_YAML, POLICY_YAML, paths::PROJECT_FILE].contains(&path)
            || self.scale.as_deref() == Some(path)
        {
            return Some(TextKind::Settings);
        }
        if brief_change(path).is_some() {
            return Some(TextKind::Brief);
        }
        let under = |root: &str| {
            path.strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        // The feature files canon reads and checks are those of a spec root's corpus, `<root>/kind=feature/`.
        let corpus = FamilyKind::Feature.layout_descriptor().corpus_dir();
        if path.ends_with(".feature")
            && self
                .specs
                .iter()
                .any(|root| Path::new(path).starts_with(Path::new(root).join(&corpus)))
        {
            return Some(TextKind::Feature);
        }
        let definition = [".yaml", ".yml", ".json"]
            .iter()
            .any(|extension| path.ends_with(extension));
        if definition && self.workflows.as_deref().is_some_and(under) {
            return Some(TextKind::Workflow);
        }
        if self.roadmap.as_deref() == Some(path) && contained(self.repo, path) {
            return Some(TextKind::Roadmap);
        }
        (self.schemas().contains(path) && takes_schema(self.repo, path)).then_some(TextKind::Schema)
    }

    /// Whether `path` is a schema a definition names outside `.canon/`: a file of the code, which is committed with the code
    /// and never saved here. A definition is a `.yaml` file, so that one stays repairable whoever names it.
    fn is_schema_of_the_code(&self, path: &str) -> bool {
        !Path::new(path).starts_with(paths::CANON_DIR)
            && !path.ends_with(".yaml")
            && contained(self.repo, path)
            && matches!(self.kind(path), None | Some(TextKind::Workflow))
            && self.schemas().contains(path)
    }

    /// Every text there is, by its path.
    fn texts(&self) -> BTreeMap<String, TextKind> {
        let repo = self.repo;
        let mut found = BTreeSet::new();
        found.extend([CANON_YAML, POLICY_YAML, paths::PROJECT_FILE].map(str::to_string));
        found.extend(self.scale.clone());
        found.extend(self.roadmap.clone());
        if let Ok(entries) = std::fs::read_dir(repo.join(paths::CHANGES_DIR)) {
            found.extend(
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .map(|change| format!("{}/{change}/brief.md", paths::CHANGES_DIR)),
            );
        }
        for root in &self.specs {
            found.extend(
                canon_fmt::util::feature_files(&repo.join(root))
                    .filter_map(|path| relative(repo, &path)),
            );
        }
        if let Some(root) = &self.workflows {
            found.extend(
                canon_fmt::util::walk_files(repo, root).filter_map(|path| relative(repo, &path)),
            );
        }
        found.extend(self.schemas().iter().cloned());
        found
            .into_iter()
            .filter(|path| repo.join(path).is_file() && !self.is_schema_of_the_code(path))
            .filter_map(|path| self.kind(&path).map(|kind| (path, kind)))
            .collect()
    }
}

/// `path` as a path from `repo` with `/` separators; `None` outside it.
fn relative(repo: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(repo).ok().or_else(|| {
        // A spec root may be written from the current directory.
        path.is_relative().then_some(path)
    })?;
    Some(
        inside
            .to_str()?
            .replace(std::path::MAIN_SEPARATOR, "/")
            .trim_start_matches("./")
            .to_string(),
    )
}

/// The change whose brief `path` is.
fn brief_change(path: &str) -> Option<ChangeId> {
    let slug = path
        .strip_prefix(paths::CHANGES_DIR)?
        .strip_prefix('/')?
        .strip_suffix("/brief.md")?;
    ChangeId::parse(slug).ok()
}

/// One text an id names: its path and kind.
struct Named {
    path: String,
    kind: TextKind,
}

fn named(repo: &Path, layout: &Layout, id: &str) -> Result<Named, CliError> {
    let path = path_of(id);
    let kind = contained(repo, &path).then(|| layout.kind(&path)).flatten();
    let Some(kind) = kind else {
        return Err(crate::cli_error::refused(
            "TEXT_NOT_FOUND",
            format!("`{path}` is no brief, feature file, workflow definition, evidence schema, roadmap or settings file of this repository"),
        )
        .field("/id")
        .hint(atip::Hint::text("run `canon texts list` for the ids")));
    };
    Ok(Named { path, kind })
}

fn read_bytes(repo: &Path, path: &str) -> Result<Option<Vec<u8>>, CliError> {
    match canon_store::eio::read(repo.join(path)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(read_failed(path, &e)),
    }
}

fn get(repo: &Path, layout: &Layout, id: &str) -> Result<TextReport, CliError> {
    let Named { path, kind } = named(repo, layout, id)?;
    let missing = || {
        crate::cli_error::refused("TEXT_NOT_FOUND", format!("`{path}` does not exist"))
            .field("/id")
            .hint(atip::Hint::text(
                "save a new text with `canon texts put <id> --expected none`",
            ))
    };
    let bytes = read_bytes(repo, &path)?.ok_or_else(missing)?;
    let sha256 = sha256_hex(&bytes);
    let size = bytes.len() as u64;
    let body = String::from_utf8(bytes).map_err(|_not_utf8| {
        crate::cli_error::failed(
            "TEXT_INVALID",
            format!("`{path}` is there and is not UTF-8 text"),
        )
    })?;
    Ok(TextReport {
        id: id.to_string(),
        path,
        kind,
        bytes: size,
        sha256,
        body,
    })
}

fn list(repo: &Path) -> Vec<TextEntry> {
    Layout::read(repo)
        .texts()
        .into_iter()
        .map(|(path, kind)| {
            let bytes = std::fs::read(repo.join(&path));
            TextEntry {
                id: id_of(&path).ok(),
                state: if bytes.is_ok() {
                    PartState::Present
                } else {
                    PartState::Unreadable
                },
                bytes: bytes.as_ref().ok().map(|bytes| bytes.len() as u64),
                sha256: bytes.ok().map(|bytes| sha256_hex(&bytes)),
                kind,
                path,
            }
        })
        .collect()
}

/// Who wrote `path` last and when: canon's own write record, else the history of the records, else the file's time.
fn last_writer(repo: &Path, path: &str) -> (Option<String>, Option<String>) {
    if let Some(write) = crate::write_log::last_of(repo, path) {
        return (Some(write.actor), Some(write.at.to_rfc3339()));
    }
    let reference = canon_store::code_commit::records_ref().unwrap_or("HEAD");
    let logged = GitCall::new(repo)
        .args(["log", "-1", "--format=%an%x09%aI", reference, "--"])
        .args([path])
        .run()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|line| {
            let (author, at) = line.trim().split_once('\t')?;
            Some((Some(author.to_string()), Some(at.to_string())))
        });
    logged.unwrap_or_else(|| {
        let changed = std::fs::metadata(repo.join(path))
            .and_then(|meta| meta.modified())
            .ok();
        (
            None,
            changed.map(|at| chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339()),
        )
    })
}

/// The refusal of a save whose `expected` is not the text's sha256 now.
fn moved(repo: &Path, path: &str, current: Option<&str>) -> CliError {
    let (actor, at) = if current.is_some() {
        last_writer(repo, path)
    } else {
        (None, None)
    };
    let now = current.map_or_else(
        || "does not exist".to_string(),
        |sha| format!("is sha256 {sha} now"),
    );
    let by = actor
        .as_deref()
        .map_or_default(|actor| format!(", written by {actor}"));
    let when = at.as_deref().map_or_default(|at| format!(" at {at}"));
    let mut held = serde_json::json!({ "path": path });
    // Outside `data` no member is null (ATIP-0001 1.4): a text that is not there has no sha256 and no writer.
    for (name, value) in [
        ("sha256", current),
        ("actor", actor.as_deref()),
        ("at", at.as_deref()),
    ] {
        if let Some(value) = value {
            held[name] = value.into();
        }
    }
    crate::cli_error::refused(
        "TEXT_CONFLICT",
        format!("`{path}` {now}{by}{when}: it moved since it was read, and nothing was saved"),
    )
    .field("/expected")
    .expected([current.unwrap_or("none").to_string()])
    .hint(atip::Hint::text(
        "read the text again with `canon texts get <id>`, redo the change on it, then save with the sha256 it answers",
    ))
    .extension("x-canon", serde_json::json!({ "current": held }))
}

/// Whether `expected` names the text `current`.
pub(crate) fn expects(expected: &str, current: Option<&str>) -> bool {
    match current {
        Some(sha) => expected
            .strip_prefix("sha256:")
            .unwrap_or(expected)
            .eq_ignore_ascii_case(sha),
        None => expected == "none",
    }
}

/// The problems canon's check of `kind` finds in the repository as it is, so that a save is judged by what it adds; and what
/// the save of `path` leaves to do, which takes nothing back: for a brief, the rule of each blocker `canon briefs check` would
/// fail on; for a definition, each schema it names that is not there yet.
fn problems(
    repo: &Path,
    layout: &Layout<'_>,
    path: &str,
    kind: TextKind,
) -> (BTreeSet<String>, Vec<String>) {
    let mut found = BTreeSet::new();
    let mut unfinished = Vec::new();
    match kind {
        TextKind::Feature => {
            for root in &layout.specs {
                let dir = repo.join(root);
                found.extend(
                    crate::served::fmt_check(&dir)
                        .violations
                        .iter()
                        .map(|violation| {
                            // The message names the file as the repository knows it, not where the folder is; a server's by the
                            // id its caller reads and saves it under.
                            let file = violation.path.strip_prefix(repo).unwrap_or(&violation.path);
                            let file = file.to_string_lossy();
                            let file = crate::served::named(&file, || {
                                crate::served::text_at(repo, &dir.join(&violation.path))
                                    .into_owned()
                            });
                            format!("{file}: {}", violation.detail)
                        }),
                );
            }
        }
        TextKind::Settings if path == POLICY_YAML => {
            let registry = canon_policy::SchemaRegistry::load();
            found.extend(
                canon_gate::PolicyResolution::resolve(repo, &registry)
                    .diagnostics
                    .iter()
                    .filter(|diagnostic| {
                        use canon_gate::PolicyDiagnostic as D;
                        matches!(
                            diagnostic,
                            D::Malformed { .. }
                                | D::InvalidPredicate { .. }
                                | D::InvalidSection { .. }
                                | D::InvalidLint(_)
                        )
                    })
                    .map(|diagnostic| format!("{diagnostic:?}")),
            );
        }
        TextKind::Settings if path == CANON_YAML => {
            let file = repo.join(CANON_YAML);
            if let Ok(text) = std::fs::read_to_string(&file) {
                found.extend(crate::context::canon_yaml_problems(&text).map(|(_, said)| said));
                if let Err(e) = serde_yaml::from_str::<serde_yaml::Value>(&text) {
                    found.insert(format!("canon.yaml is not YAML: {e}"));
                }
                if crate::served::served() {
                    found.extend(crate::served::settings_leading_out(repo, &text));
                }
            }
            if let Err(e) = crate::stores::read_storage(&file) {
                found.insert(e.to_string());
            }
            if let Err(e) = crate::inventory::load_spec_roots(&file) {
                found.insert(e.to_string());
            }
            if let Err(e) = crate::write_mode::configured_promote_mode(&file) {
                found.insert(e.to_string());
            }
            if let Err(e) = crate::workflow::define::config(repo) {
                found.insert(e.message().to_string());
            }
        }
        // the loader says what it does not take, on a server a folder outside the repository's too
        TextKind::Settings if path == paths::PROJECT_FILE => found.extend(
            canon_vocab::resolve_snapshot(repo, None)
                .1
                .into_iter()
                .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message)),
        ),
        TextKind::Workflow | TextKind::Settings | TextKind::Schema => {
            if kind == TextKind::Schema {
                match std::fs::read_to_string(repo.join(path)) {
                    Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                        Ok(value) => {
                            if let Err(err) = jsonschema::draft202012::new(&value) {
                                found.insert(format!("{path}: invalid JSON Schema: {err}"));
                            }
                        }
                        Err(err) => {
                            found.insert(format!("{path}: invalid JSON: {err}"));
                        }
                    },
                    Err(err) => {
                        found.insert(format!("{path}: cannot read schema: {err}"));
                    }
                }
            }
            match Definitions::load(repo) {
                Ok(definitions) => {
                    // A definition is saved before the schemas it names: that one is not there yet does not take it back.
                    let awaited = if kind == TextKind::Workflow {
                        awaited(repo, &definitions)
                    } else {
                        Vec::new()
                    };
                    let report = crate::workflow::commands::check_report(&definitions);
                    // An unlocked workflow definition may name a `handsTo` target workflow that is still being
                    // uploaded (including mutual `handsTo` pairs uploaded one by one); `workflows check` and
                    // `workflows lock` still require every `handsTo` target to exist and pass check.
                    let is_unlocked_file = report
                        .versions
                        .iter()
                        .any(|v| v.file == path && v.lock == "unlocked");
                    let is_awaited_hands_to = |problem: &Problem| -> bool {
                        kind == TextKind::Workflow
                            && is_unlocked_file
                            && problem.file == path
                            && problem.pointer.ends_with("/workflow")
                            && problem
                                .message
                                .ends_with("names no workflow version that passes check")
                    };
                    found.extend(
                        report
                            .problems
                            .iter()
                            .filter(|problem| {
                                !awaited.iter().any(|named| named.is(problem))
                                    && !is_awaited_hands_to(problem)
                            })
                            .map(Problem::line),
                    );
                    unfinished.extend(
                        awaited
                            .iter()
                            .filter(|named| named.file == path)
                            .map(|named| named.schema.to_string()),
                    );
                    unfinished.extend(
                        report
                            .problems
                            .iter()
                            .filter(|problem| is_awaited_hands_to(problem))
                            .map(|problem| problem.message.clone()),
                    );
                    // With the bytes a changed file has now, so that no save changes them again.
                    found.extend(
                        report
                            .versions
                            .iter()
                            .filter(|version| version.lock == "changed")
                            .map(|version| {
                                format!(
                                    "{}: `{}` is published, and a published version never changes (it is {} now)",
                                    version.file, version.workflow, version.digest
                                )
                            }),
                    );
                }
                Err(e) => {
                    found.insert(e.message().to_string());
                }
            }
        }
        TextKind::Roadmap => match crate::roadmap::validate_roadmap_path(repo, path) {
            Ok(violations) => found.extend(violations),
            Err(e) => {
                found.insert(e.message().to_string());
            }
        },
        TextKind::Brief => {
            if let (Some(change), Ok(text)) =
                (brief_change(path), std::fs::read_to_string(repo.join(path)))
            {
                let file = repo.join(path);
                match crate::brief_check::check_text(repo, change, &file, &text, None, None)
                    .and_then(|checked| crate::brief_bind::bind(repo, &text).map(|_| checked))
                {
                    // The save records its writer as the author after this check, so a text nobody is yet named as
                    // writing is not counted against it.
                    Ok(checked) => {
                        for finding in checked.evaluation.findings {
                            if !finding.level.blocks()
                                || finding.rule == crate::brief_check::UNATTRIBUTED_RULE
                            {
                                continue;
                            }
                            // With a frontmatter that does not read, neither its kind nor its waivers are known.
                            if finding.rule == "brief.frontmatter-invalid" {
                                found.insert(format!("{}: {}", finding.rule, finding.excerpt));
                            }
                            unfinished.push(finding.rule);
                        }
                    }
                    Err(e) => {
                        found.insert(e.message().to_string());
                    }
                }
            }
        }
    }
    (found, unfinished)
}

/// Puts `path` back to `previous`, removing a file that was not there.
fn put_back(file: &Path, previous: Option<&[u8]>) -> std::io::Result<()> {
    match previous {
        Some(bytes) => canon_store::atomic::write_atomic(file, bytes),
        None => canon_store::atomic::remove_file_durable(file),
    }
}

struct Saved {
    report: TextPutReport,
    changed: bool,
    /// The rule of each blocker of a saved brief, or each schema a saved definition waits for.
    unfinished: Vec<String>,
}

fn put(repo: &Path, args: &TextPutArgs) -> Result<Saved, CliError> {
    let layout = Layout::read(repo);
    let path = path_of(&args.id);
    if layout.is_schema_of_the_code(&path) {
        return Err(crate::cli_error::refused(
            "TEXT_NOT_FOUND",
            format!("`{path}` is a file of the code, which is no text: an evidence schema is one only below `.canon/schemas/`"),
        )
        .field("/id")
        .hint(atip::Hint::text(
            "commit the file with the code, or name a schema below `.canon/schemas/` in a new workflow version",
        )));
    }
    let Named { path, kind } = named(repo, &layout, &args.id)?;
    let previous = read_bytes(repo, &path)?;
    let current = previous.as_deref().map(sha256_hex);
    let report = |previous: Option<String>| TextPutReport {
        id: args.id.clone(),
        path: path.clone(),
        kind,
        bytes: args.content.len() as u64,
        sha256: sha256_hex(args.content.as_bytes()),
        previous,
    };
    // A save repeated after its answer was lost finds its own text there.
    if previous.as_deref() == Some(args.content.as_bytes()) {
        let unfinished = match kind {
            TextKind::Brief | TextKind::Workflow => problems(repo, &layout, &path, kind).1,
            _ => Vec::new(),
        };
        return Ok(Saved {
            report: report(current),
            changed: false,
            unfinished,
        });
    }
    if !expects(&args.expected, current.as_deref()) {
        return Err(moved(repo, &path, current.as_deref()));
    }
    let brief = brief_change(&path);
    let file: PathBuf = repo.join(&path);
    if let (Some(change), None) = (&brief, &previous)
        && !file.parent().is_some_and(Path::is_dir)
    {
        return Err(crate::cli_error::refused(
            "TEXT_NOT_FOUND",
            format!("there is no change `{change}` to write a brief for"),
        )
        .field("/id")
        .hint(atip::Hint::text(
            "create the change first with `canon changes create`",
        )));
    }
    let (before, _) = if kind == TextKind::Roadmap {
        (BTreeSet::new(), Vec::new())
    } else {
        problems(repo, &layout, &path, kind)
    };
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| write_failed(&path, &e))?;
    }
    canon_store::atomic::write_atomic(&file, args.content.as_bytes())
        .map_err(|e| write_failed(&path, &e))?;
    // `canon.yaml` says where the others are, so it is read again after its own save.
    let layout = Layout::read(repo);
    let (after, unfinished) = problems(repo, &layout, &path, kind);
    let mut new: Vec<String> = after.difference(&before).cloned().collect();
    if path == CANON_YAML {
        // no other command runs while the file breaks its schema, so that it did before is no reason to save it
        let left = crate::context::canon_yaml_problems(&args.content).map(|(_, said)| said);
        new.extend(left.filter(|said| before.contains(said)));
    }
    if !new.is_empty() {
        put_back(&file, previous.as_deref()).map_err(|e| write_failed(&path, &e))?;
        let saved = format!("`{path}`");
        return Err(crate::cli_error::refused(
            "TEXT_INVALID",
            format!(
                "{} does not pass canon's check and was taken back: {}",
                crate::served::named(&saved, || format!("the text `{}`", args.id)),
                new.join("; ")
            ),
        )
        .field("/content")
        .hint(atip::Hint::text(
            "fix what the message names, then save again",
        )));
    }
    let actor = args.author.actor.as_deref().unwrap_or_default().trim();
    if let Some(change) = &brief {
        attribute(repo, change, &args.content, actor, args)?;
    }
    crate::write_log::record(
        repo,
        match kind {
            TextKind::Settings => crate::write_log::Kind::Settings,
            _ => crate::write_log::Kind::Text,
        },
        &path,
        brief.as_ref(),
        actor,
    )?;
    Ok(Saved {
        report: report(current),
        changed: true,
        unfinished,
    })
}

/// Records the saving actor and session as an author of the brief, as `briefs attribute` does.
fn attribute(
    repo: &Path,
    change: &ChangeId,
    text: &str,
    actor: &str,
    args: &TextPutArgs,
) -> Result<(), CliError> {
    let (digest, _) = crate::brief_bind::bind(repo, text)?;
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    if crate::authors::stands(&crate::authors::read(repo, change).list, &judge, text) {
        return Ok(());
    }
    let session = crate::authors::session_of(args.author.session_id.as_ref());
    crate::authors::append(
        repo,
        change,
        &crate::authors::record(actor, &session, &digest),
    )
    .map_err(|e| write_failed(&crate::authors::relative(change), &e))
}

/// How many bytes of text one page of several ids holds. A text larger than this is a page of its own.
const PAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Set when the ids of the call are the elements of an `--input` batch.
pub(crate) static IDS_OF_A_BATCH: AtomicBool = AtomicBool::new(false);

/// Where the id at `place` of those asked stands in the input of the call.
fn pointer(place: usize) -> String {
    if IDS_OF_A_BATCH.load(Ordering::Relaxed) {
        return format!("/{place}/id");
    }
    match place.checked_sub(1) {
        None => "/id".to_string(),
        Some(further) => format!("/also/{further}"),
    }
}

/// The page of the ids of `args`: one entry each, in the order asked. An id that names no text, or a text that is not UTF-8,
/// is that entry's `error`; any other failure is the call's.
fn get_many(repo: &Path, args: &TextGetArgs) -> Result<(TextManyReport, PageMeta), CliError> {
    let page = Page {
        limit: args
            .limit
            .map(|limit| usize::try_from(limit).unwrap_or(usize::MAX)),
        cursor: args.cursor.clone(),
        arguments: crate::call::get().map_or_default(|call| call.arguments.clone()),
    };
    // a cursor names the place of the last entry it was given with, among the ids it was issued for
    let start = match crate::paging::resume("texts get", &page)? {
        None => 0,
        Some(last) => {
            last.parse::<usize>()
                .map_err(|_not_a_place| atip::cursor::expired())?
                + 1
        }
    };
    let layout = Layout::read(repo);
    let total = 1 + args.also.len();
    let mut texts = Vec::new();
    let mut held = 0;
    for (place, id) in std::iter::once(&args.id)
        .chain(&args.also)
        .enumerate()
        .skip(start)
        .take(page.limit.unwrap_or(usize::MAX))
    {
        let result = match get(repo, &layout, id) {
            Ok(text) => {
                if !texts.is_empty() && held + text.bytes > PAGE_BYTES {
                    break;
                }
                held += text.bytes;
                TextResult {
                    id: text.id,
                    path: Some(text.path),
                    kind: Some(text.kind),
                    bytes: Some(text.bytes),
                    sha256: Some(text.sha256),
                    body: Some(text.body),
                    error: None,
                }
            }
            Err(error) if matches!(error.code(), "TEXT_NOT_FOUND" | "TEXT_INVALID") => TextResult {
                id: id.clone(),
                path: None,
                kind: None,
                bytes: None,
                sha256: None,
                body: None,
                error: Some(
                    serde_json::to_value(error.field(pointer(place))).expect("an error serializes"),
                ),
            },
            Err(error) => return Err(error),
        };
        texts.push(result);
    }
    let end = start + texts.len();
    let next_cursor = match end.checked_sub(1) {
        Some(last) if end < total => {
            Some(crate::paging::issue("texts get", &page, &last.to_string())?)
        }
        _ => None,
    };
    let meta = PageMeta {
        returned: texts.len(),
        total,
        next_cursor,
    };
    Ok((TextManyReport { texts }, meta))
}

fn show_many(args: &TextGetArgs, report: &TextManyReport, meta: &PageMeta) {
    if args.json {
        crate::json_out::data_with_meta("texts get", report, meta.to_json());
        return;
    }
    for text in &report.texts {
        match (&text.body, &text.error) {
            (Some(body), _) => {
                println!("==> {} <==", text.id);
                print!("{body}");
                if !body.ends_with('\n') {
                    println!();
                }
            }
            (None, error) => eprintln!(
                "{}: {}",
                text.id,
                error
                    .as_ref()
                    .and_then(|error| error["message"].as_str())
                    .unwrap_or("not read")
            ),
        }
    }
    if let Some(line) = meta.human_line() {
        println!("{line}");
    }
}

pub(crate) fn run_get(args: &TextGetArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    if args.each || !args.also.is_empty() || args.limit.is_some() || args.cursor.is_some() {
        return match get_many(&repo, args) {
            Ok((report, meta)) => {
                show_many(args, &report, &meta);
                0
            }
            Err(e) => e.emit("canon texts get", args.json),
        };
    }
    match get(&repo, &Layout::read(&repo), &args.id) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("texts get", &report);
            } else {
                print!("{}", report.body);
            }
            0
        }
        Err(e) => e.emit("canon texts get", args.json),
    }
}

pub(crate) fn run_list(args: &TextListArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    let paged = crate::paging::paginate(
        "texts list",
        list(&repo),
        |text| text.path.clone(),
        &args.page.page(),
    );
    match paged {
        Ok((texts, meta)) => {
            if args.json {
                crate::json_out::data_with_meta(
                    "texts list",
                    &TextListReport { texts },
                    meta.to_json(),
                );
            } else {
                for text in &texts {
                    println!(
                        "{}  {}  {}",
                        text.sha256
                            .as_deref()
                            .and_then(|sha| sha.get(..8))
                            .unwrap_or("unreadable"),
                        text.id.as_deref().unwrap_or("(no id)"),
                        text.path
                    );
                }
                if let Some(line) = meta.human_line() {
                    println!("{line}");
                }
            }
            0
        }
        Err(e) => e.emit("canon texts list", args.json),
    }
}

/// Warns that the saved definition names schemas or `handsTo` target workflows that are not there yet.
fn schema_warning(saved: &TextPutReport, awaited: &[String]) {
    if awaited.is_empty() {
        return;
    }
    let named = crate::served::named(&saved.path, || format!("the text `{}`", saved.id));
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut hands_to: Vec<&str> = Vec::new();
    for item in awaited {
        if let Ok(id) = id_of(item) {
            ids.insert(id);
        } else {
            hands_to.push(item.as_str());
        }
    }
    if !ids.is_empty() {
        crate::json_out::warn(
            "WORKFLOW_SCHEMA_REQUIRED",
            format!(
                "{named} is saved and names schemas that are not there yet: save each with `canon texts put <id> --expected none` ({}); `canon workflows lock` is refused until then",
                ids.into_iter().collect::<Vec<_>>().join(", ")
            ),
        );
    }
    if !hands_to.is_empty() {
        crate::json_out::warn(
            "WORKFLOW_SCHEMA_REQUIRED",
            format!(
                "{named} is saved while a referenced `handsTo` workflow is not there yet ({}); save each target workflow with `canon texts put <id> --expected none`, then run `canon workflows lock`",
                hands_to.join("; ")
            ),
        );
    }
}

/// Warns that the saved brief has blockers, and names the check that reads them as the next step.
fn draft_warning(saved: &TextPutReport, blockers: &[String]) -> Option<After> {
    let change = brief_change(&saved.path).filter(|_| !blockers.is_empty())?;
    let rules: BTreeSet<&str> = blockers.iter().map(String::as_str).collect();
    let named = if crate::served::served() {
        format!("the text `{}`", saved.id)
    } else {
        format!("`{}`", saved.path)
    };
    crate::json_out::warn(
        "BRIEF_SAVED_WITH_BLOCKERS",
        format!(
            "{named} is saved as a draft with {} blocker(s) of `canon briefs check`: {}",
            blockers.len(),
            rules.into_iter().collect::<Vec<_>>().join(", ")
        ),
    );
    Some(After::fixed(vec![NextStep {
        command: format!("canon briefs check {change}"),
        why: "it names each blocker of the draft and how to fix it".to_string(),
        actor: StepActor::Agent,
        role: Some(Role::Planner),
    }]))
}

pub(crate) fn run_put(args: &TextPutArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    match put(&repo, args) {
        Ok(saved) => {
            if !saved.changed {
                crate::json_out::mark_unchanged();
            }
            let next = if saved.report.kind == TextKind::Workflow {
                schema_warning(&saved.report, &saved.unfinished);
                None
            } else {
                draft_warning(&saved.report, &saved.unfinished)
            };
            if args.json {
                match &next {
                    Some(next) => {
                        crate::json_out::data_with_next("texts put", &saved.report, next);
                    }
                    None => crate::json_out::data("texts put", &saved.report),
                }
            } else {
                let named = crate::served::named(&saved.report.path, || {
                    format!("the text `{}`", saved.report.id)
                });
                println!(
                    "canon texts put: {named} {} (sha256 {})",
                    if saved.changed { "saved" } else { "unchanged" },
                    saved.report.sha256.get(..8).unwrap_or_default()
                );
                for line in next.iter().flat_map(After::lines) {
                    println!("{line}");
                }
            }
            0
        }
        Err(e) => e.emit("canon texts put", args.json),
    }
}

#[cfg(test)]
mod tests {
    use super::{id_of, path_of};

    #[test]
    fn an_id_and_its_path_round_trip_and_a_path_that_would_read_as_another_is_refused() {
        for path in [
            "canon.yaml",
            ".canon/policy.yaml",
            ".canon/roadmap.json",
            ".canon/changes/add-login/brief.md",
            ".canon/specs/kind=feature/area=remote/sync.feature",
            "spec/flows/review@2.yaml",
        ] {
            let id = id_of(path).expect("the path has an id");
            assert!(!id.contains('/') && !id.contains('='), "{id}");
            assert_eq!(path_of(&id), path);
        }
        for path in ["a~b.feature", "a:b.feature", "a b.feature"] {
            assert!(id_of(path).is_err(), "{path} has no id");
        }
    }
}
