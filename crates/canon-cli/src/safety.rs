//! Preview and commit for the destructive operations (0.28 D6; ATIP-0041): `purge`, `artifacts prune`, `migrate`,
//! `migrate-revert` and `ledger compact`. The previewed writes a person decides (0.62: `workflows retire`, `findings
//! settle`) take the same plan and digest; they delete nothing, and a stale digest is their own refusal.
//!
//! A bare run computes the plan and prints it: `effects[]`, the `planDigest` over them and what they were computed from,
//! `committed: false`, exit 0, nothing written (no audit line either). `--commit --plan-digest <PLAN_DIGEST>` computes the plan again
//! and acts only when its digest is the one given; a plan that changed since is `PLAN_STALE` (exit 2) and nothing is written.
//! The flags are [`SafetyArgs`](crate::cli::SafetyArgs), read as a [`Mode`].
//!
//! The plan, its digest, the gate and the preview and commit steps are the `atip` crate's ([`atip::plan`]); this module is
//! canon's side of them: the effect kinds canon uses (`delete`, `skip`, `move`, `rewrite`, `append`, ...), the `inputs` of
//! each plan ([`Reads`]) and how a handler reaches the crate's functions ([`Plan`]).
//!
//! **The digest** (ATIP-0041 1.2) is `sha256:` and the lower-case hex SHA-256 of the RFC 8785 JSON of
//! `{"effects": [...], "inputs": {"arguments": {...}, "reads": {...}}}`:
//!
//! - `effects`: what the commit makes, in the order the handler lists them (a handler lists them in a deterministic order);
//! - `inputs.arguments`: the arguments of the request as its step carries them ([`crate::call`]), by their catalog names,
//!   without the control arguments (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`), `repo` and `as` (which pick
//!   where and who, and what is read there is in `reads`), and the relay arguments of `migrate`;
//! - `inputs.reads`: a digest of each state and file content the plan read ([`Reads`]), so that a change under the plan that
//!   leaves its effects alone (a file edited in place) is still a changed plan. What each command reads is listed in the
//!   CHANGELOG of 0.35.
//!
//! A preview leads `meta.next` with the step that commits its plan (ATIP-0041 1.1); a listing's next page follows it.
//! It also notes the plan for the session ([`crate::plan_memory`]), and where the note holds it that step names no digest:
//! `--commit` alone carries out the plan the session was last shown (ATIP-0041 1.6).
//!
//! A handler builds its `Vec<Effect>` and its [`Reads`], wraps them in [`Plan::new`], asks [`Plan::gate`] whether to act, does the
//! work, and finishes with [`Plan::committed`] in the report.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use atip::Step;
use atip::plan::{self as contract, DIGEST_PREFIX, PlanDigest};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::cli::SafetyArgs;
use crate::cli_error::CliError;
use crate::json_out::Report;
use crate::next::After;
use crate::plan_memory::Note;
use crate::role::Role;
use crate::status::{NextStep, StepActor};

pub use atip::plan::{Effect, Mode};

/// The plan members of a destructive operation's report (ATIP-0041 1.1): `planDigest`, `effects`, `committed`, as
/// `atip::plan::Preview` writes them and with the schema the crate gives them ([`atip::plan::preview_schema`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Preview(pub atip::plan::Preview);

impl Preview {
    /// The same report, marked as acted on.
    #[must_use]
    pub fn committed(self) -> Self {
        Preview(self.0.committed())
    }
}

impl std::ops::Deref for Preview {
    type Target = atip::plan::Preview;

    fn deref(&self) -> &atip::plan::Preview {
        &self.0
    }
}

impl schemars::JsonSchema for Preview {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PlanPreview".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::Schema::try_from(contract::preview_schema())
            .expect("the crate's preview schema is an object")
    }
}

/// Effects a human preview lists before it says how many more there are.
const PREVIEW_LINES: usize = 50;

/// The arguments of `migrate` that record who relays the human's answer to a plan that re-binds `Approved:` lines: they act on
/// a commit and are not part of the plan, so a preview without them and a commit with them are one plan.
const RELAY_ARGUMENTS: [&str; 5] = ["relayedVia", "relayRef", "actor", "approver", "note"];
/// The arguments of `workflows retire` and `findings settle` that say who decides and why (0.62): the preview is read before
/// they are given, so they act on a commit and are not part of the plan.
const DECISION_ARGUMENTS: [&str; 8] = [
    "rationale",
    "reason",
    "approver",
    "relayedVia",
    "relayRef",
    "actor",
    "session",
    "delegated",
];

impl SafetyArgs {
    /// The mode the flags select (`atip::input::read` refused a digest without `commit`). A commit that names no digest has
    /// an empty one: [`Plan::recall`] looks up the plan this session was shown.
    pub fn mode(&self) -> Mode {
        if self.commit {
            Mode::Commit(self.plan_digest.clone().unwrap_or_default())
        } else {
            Mode::Preview
        }
    }
}

/// The arguments of `operation` that say who decides a previewed write and why: the preview is read before they are given,
/// so they act on a commit and are not part of the plan.
pub(crate) fn words_of(operation: &str) -> &'static [&'static str] {
    match operation {
        "migrate" => &RELAY_ARGUMENTS,
        "workflows.retire" | "workflows.close" | "findings.settle" => &DECISION_ARGUMENTS,
        _ => &[],
    }
}

/// The digest of `bytes` as the plans write it: `sha256:` and 64 lower-case hex digits.
pub fn digest_of(bytes: &[u8]) -> String {
    format!("{DIGEST_PREFIX}{}", hex(&Sha256::digest(bytes)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The digest of what is at `path`, whatever it is: a file's bytes (`sha256:…`), a directory's entries by name and content
/// (`dir:sha256:…`), a link's target (`link:sha256:…`), `absent` and `unreadable`. A plan that reads a path records this, so a
/// path that appears, changes or goes away is another plan. Never an error: a path that cannot be read is a state like another.
/// `repo` is the root the plan works in: the lock files and the backups `canon migrate` writes are not read as inputs of a plan
/// that runs while it holds the lock or writes them.
pub fn path_digest(repo: &Path, path: &Path) -> String {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return "absent".to_string(),
        Err(_) => return "unreadable".to_string(),
    };
    if meta.file_type().is_symlink() {
        return fs::read_link(path).map_or_else(
            |_| "unreadable".to_string(),
            |target| format!("link:{}", digest_of(target.to_string_lossy().as_bytes())),
        );
    }
    if meta.is_dir() {
        let Ok(entries) = fs::read_dir(path) else {
            return "unreadable".to_string();
        };
        let mut names: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        let mut hasher = Sha256::new();
        for name in names {
            let child = path.join(&name);
            if untracked(repo, &child) {
                continue;
            }
            hasher.update(name.to_string_lossy().as_bytes());
            hasher.update([0]);
            hasher.update(path_digest(repo, &child).as_bytes());
            hasher.update(*b"\n");
        }
        return format!("dir:{DIGEST_PREFIX}{}", hex(&hasher.finalize()));
    }
    let Ok(mut file) = fs::File::open(path) else {
        return "unreadable".to_string();
    };
    let mut hasher = Sha256::new();
    #[expect(
        clippy::large_stack_arrays,
        reason = "one 64 KiB read buffer, used by this call only"
    )]
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => hasher.update(&buffer[..read]),
            Err(_) => return "unreadable".to_string(),
        }
    }
    format!("{DIGEST_PREFIX}{}", hex(&hasher.finalize()))
}

/// Paths a plan does not read: the three lock files, which a commit creates by holding them, and what `canon migrate` backs up
/// into, which is its output.
fn untracked(repo: &Path, path: &Path) -> bool {
    use canon_model::paths::{
        ARTIFACT_STORE_LOCK_FILE, MIGRATE_BACKUP_DIR, REPO_WRITE_LOCK_FILE,
        SCENARIO_INDEX_LOCK_FILE,
    };
    [
        ARTIFACT_STORE_LOCK_FILE,
        MIGRATE_BACKUP_DIR,
        REPO_WRITE_LOCK_FILE,
        SCENARIO_INDEX_LOCK_FILE,
    ]
    .iter()
    .any(|relative| path == repo.join(relative.trim_end_matches('/')))
}

/// What a plan read: the `inputs.reads` of its digest. Each entry is a name and a digest of the state or file content read.
#[derive(Debug, Clone, Default)]
pub struct Reads(Map<String, Value>);

impl Reads {
    pub fn new() -> Self {
        Self::default()
    }

    /// `name` read as `digest` (a [`digest_of`] or [`path_digest`] text).
    #[must_use]
    pub fn digest(mut self, name: &str, digest: impl Into<String>) -> Self {
        self.0
            .insert(name.to_string(), Value::String(digest.into()));
        self
    }

    /// `name` read as the bytes `bytes`.
    #[must_use]
    pub fn bytes(self, name: &str, bytes: &[u8]) -> Self {
        self.digest(name, digest_of(bytes))
    }

    /// `name` read as the set of `lines` (each a record key, a name): their digest does not depend on the order.
    #[must_use]
    pub fn set<I, S>(self, name: &str, lines: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let sorted: BTreeSet<String> = lines
            .into_iter()
            .map(|line| line.as_ref().to_string())
            .collect();
        let mut text = String::new();
        for line in &sorted {
            text.push_str(line);
            text.push('\n');
        }
        self.digest(name, digest_of(text.as_bytes()))
    }

    /// `relative`, a path under `repo`, read as [`path_digest`] says.
    #[must_use]
    pub fn path(self, repo: &Path, relative: &str) -> Self {
        let digest = path_digest(repo, &repo.join(relative));
        self.digest(&format!("path:{relative}"), digest)
    }

    /// Every path the `effects` name, read as [`path_digest`] says: the files a plan moves, rewrites and removes are what it read.
    #[must_use]
    pub fn effect_paths(mut self, repo: &Path, effects: &[Effect]) -> Self {
        let paths: BTreeSet<&str> = effects
            .iter()
            .filter_map(|effect| effect.path.as_deref())
            .filter(|path| !untracked(repo, &repo.join(path.trim_end_matches('/'))))
            .collect();
        for path in paths {
            self = self.path(repo, path);
        }
        self
    }

    fn into_map(self) -> Map<String, Value> {
        self.0
    }
}

/// The plan of one destructive run: its effects, what it read and the digest over both, with the request it was computed in.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_field_names,
    reason = "the field is the contract plan this type wraps"
)]
pub struct Plan {
    plan: contract::Plan,
    digest: PlanDigest,
    /// The operation id (`ledger.compact`).
    operation: String,
    /// The arguments the request carries ([`crate::call`]): what the preview and commit steps carry.
    arguments: Map<String, Value>,
}

/// The request of this run for the leaf `leaf` (`ledger compact`): its operation and the arguments it carries. A handler run
/// without `main` (a test that calls it directly) has the operation and no arguments.
fn call_of(leaf: &str) -> (String, Map<String, Value>) {
    match crate::call::get() {
        Some(call) => (call.operation.clone(), call.carried.clone()),
        None => (crate::spec::op_id(leaf), Map::new()),
    }
}

/// The preview step of this run as a display string, for the hint of a refusal made before a plan exists.
pub fn preview_command(leaf: &str) -> String {
    let (operation, arguments) = call_of(leaf);
    crate::next::command_line(&contract::preview_step(&operation, &arguments))
}

/// Notes `digest` as the plan this session was shown for this request, and says whether the note holds it. A further page
/// of a plan changes nothing.
pub(crate) fn remember(digest: &str) -> bool {
    let Some(note) = Note::of_call() else {
        return false;
    };
    if !crate::call::get().is_some_and(|call| call.arguments.contains_key("cursor")) {
        note.write(digest);
    }
    note.read().as_deref() == Some(digest)
}

/// [`Plan::recall`] for the leaf `leaf`, whose plan has the digest `current`.
pub(crate) fn recall_for(leaf: &str, mode: &Mode, current: &str) -> Result<Mode, CliError> {
    let (operation, arguments) = call_of(leaf);
    let arguments = step_arguments(&operation, arguments);
    recall(mode, current, &operation, &arguments)
}

fn recall(
    mode: &Mode,
    current: &str,
    operation: &str,
    arguments: &Map<String, Value>,
) -> Result<Mode, CliError> {
    if !matches!(mode, Mode::Commit(given) if given.is_empty()) {
        return Ok(mode.clone());
    }
    let (note, noted) = shown(current, operation, arguments)?;
    if note.take() {
        return Ok(Mode::Commit(noted));
    }
    Err(nothing_shown(Some(&note), operation, arguments))
}

/// The note of the plan a commit that names no digest is of, and its digest, once `current` is found to be that plan. It
/// only reads: [`recall`] takes the note.
fn shown(
    current: &str,
    operation: &str,
    arguments: &Map<String, Value>,
) -> Result<(Note, String), CliError> {
    let Some(note) = Note::of_call() else {
        return Err(nothing_shown(None, operation, arguments));
    };
    let Some(noted) = note.read() else {
        return Err(nothing_shown(Some(&note), operation, arguments));
    };
    contract::gate(&Mode::Commit(noted.clone()), current, operation, arguments)
        .map_err(|stale| refuse_stale(stale).field("/commit"))?;
    Ok((note, noted))
}

/// Refuses a commit that names no digest where this session was shown no plan of the request at all, before a command that
/// reads the words of a decision asks for them. Where only words added at the commit differ from a preview, the command
/// goes on to [`Plan::gate`], which gives the finished call.
pub(crate) fn refuse_unshown(leaf: &str, mode: &Mode) -> Result<(), CliError> {
    if !matches!(mode, Mode::Commit(given) if given.is_empty()) {
        return Ok(());
    }
    let note = Note::of_call();
    if note
        .as_ref()
        .is_some_and(|note| note.read().is_some() || note.shown_with_fewer_words().is_some())
    {
        return Ok(());
    }
    let (operation, arguments) = call_of(leaf);
    Err(nothing_shown(note.as_ref(), &operation, &arguments))
}

/// The digest a decision's refusals name in the calls they print: `given`, or, for a commit that names none, the one this
/// session was shown.
pub(crate) fn digest_named(given: &str) -> String {
    if !given.is_empty() {
        return given.to_string();
    }
    Note::of_call()
        .and_then(|note| note.read().or_else(|| note.shown_with_fewer_words()))
        .unwrap_or_else(|| "<PLAN_DIGEST>".to_string())
}

/// `PLAN_STALE`, its preview step leading `meta.next`.
fn refuse_stale(stale: contract::Failure) -> CliError {
    for step in &stale.next {
        crate::json_out::prepend_next(Plan::next_of(
            step,
            "the plan changed or the digest is not this command's; plan it again, review it, then commit it",
        ));
    }
    stale.error
}

/// The refusal of a commit that names no digest where this session was shown no plan of the request.
fn nothing_shown(note: Option<&Note>, operation: &str, arguments: &Map<String, Value>) -> CliError {
    let error = crate::cli_error::refused(
        "INPUT_INVALID",
        "commit needs planDigest: this session was shown no plan of this request",
    )
    .reason("CONSTRAINT")
    .field("/planDigest");
    if let Some(digest) = note.and_then(Note::shown_with_fewer_words) {
        let finished = Step::new(operation, arguments.clone())
            .with("commit", true)
            .with("planDigest", digest);
        crate::json_out::prepend_next(Plan::next_of(
            &finished,
            "the preview did not hold the words this commit adds: this is the finished call, with the digest the preview showed",
        ));
        return error.hint(
            atip::Hint::from(finished).with_text("a preview given the same words needs no digest"),
        );
    }
    let preview = contract::preview_step(operation, arguments);
    let (why, text) = if crate::plan_memory::party().is_some() {
        (
            "preview the plan; the commit then needs no digest",
            "preview first, then commit",
        )
    } else {
        (
            "preview the plan; the commit then names its digest",
            crate::served::or(
                "no session is named (CANON_SESSION), so nothing is remembered: preview, then commit with the --plan-digest it prints",
                "a canon server remembers no plan: preview, then commit with the --plan-digest it prints",
            ),
        )
    };
    crate::json_out::prepend_next(Plan::next_of(&preview, why));
    error.hint(atip::Hint::from(preview).with_text(text))
}

/// The arguments of the request as the object `inputs.arguments` is: the arguments that make the plan.
fn arguments_of(operation: &str, arguments: &Map<String, Value>) -> Map<String, Value> {
    let words = words_of(operation);
    arguments
        .iter()
        .filter(|(name, _)| {
            !atip::step::is_control(name) && !matches!(name.as_str(), "repo" | "as")
        })
        .filter(|(name, _)| !words.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// The arguments the steps of this plan carry (ATIP-0021 1.1: what the request gave, the environment's values included). A
/// `migrate` that relays no answer carries none of the relay arguments: `CANON_ACTOR` fills `actor` from the environment, and
/// `actor` without `relayedVia` is a request the operation's constraint refuses.
fn step_arguments(operation: &str, mut arguments: Map<String, Value>) -> Map<String, Value> {
    if operation == "migrate" && !arguments.contains_key("relayedVia") {
        arguments.retain(|name, _| !RELAY_ARGUMENTS.contains(&name.as_str()));
    }
    // A decision's step is a person's to run: it repeats the request, and not who the environment says is reading it.
    if matches!(
        operation,
        "workflows.retire" | "workflows.close" | "findings.settle"
    ) {
        arguments.retain(|name, _| {
            !matches!(name.as_str(), "actor" | "session") || crate::call::gave(name)
        });
    }
    arguments
}

impl Plan {
    /// The plan of `leaf` (`purge`, `ledger compact`, `migrate`, …) with `effects` and what it `reads`, in the request of this
    /// run. A number a digest cannot hold is `INTERNAL` (no argument of these operations is one).
    pub fn new(leaf: &str, effects: Vec<Effect>, reads: Reads) -> Result<Self, CliError> {
        let (operation, arguments) = call_of(leaf);
        let mut inputs = Map::new();
        inputs.insert(
            "arguments".to_string(),
            Value::Object(arguments_of(&operation, &arguments)),
        );
        inputs.insert("reads".to_string(), Value::Object(reads.into_map()));
        let plan = contract::Plan::new(effects, inputs);
        let digest = plan.digest().map_err(|error| {
            crate::cli_error::failed(
                "INTERNAL",
                format!("canon could not compute the digest of the plan: {error}"),
            )
            .hint(atip::Hint::text("report it with the command line you ran"))
        })?;
        Ok(Self {
            plan,
            digest,
            arguments: step_arguments(&operation, arguments),
            operation,
        })
    }

    pub fn digest(&self) -> &str {
        self.digest.as_str()
    }

    pub fn effects(&self) -> &[Effect] {
        &self.plan.effects
    }

    /// The report of the plan as a preview (`committed: false`).
    pub fn preview(&self) -> Preview {
        Preview(contract::Preview {
            plan_digest: self.digest().to_string(),
            effects: self.plan.effects.clone(),
            committed: false,
        })
    }

    /// The same report, marked as acted on.
    pub fn committed(&self) -> Preview {
        self.preview().committed()
    }

    /// The preview step that goes with this request: the same arguments without `commit` and `planDigest`.
    fn preview_step(&self) -> Step {
        contract::preview_step(&self.operation, &self.arguments)
    }

    /// The step that commits this plan (ATIP-0041 1.1): the arguments of the preview, `commit` and `planDigest`.
    fn commit_step(&self) -> Step {
        contract::commit_step(&self.operation, &self.arguments, &self.digest)
    }

    /// `step` as a `next` step of the orchestrator's, with `why`.
    fn next_of(step: &Step, why: &str) -> NextStep {
        NextStep {
            command: crate::next::command_line(step),
            why: why.to_string(),
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
        }
    }

    /// Refuses a commit that names no digest where this session's note does not hold this plan. The note stays:
    /// [`Plan::gate`] takes it, after whatever else may still refuse the commit.
    ///
    /// # Errors
    /// `INPUT_INVALID` at `/planDigest` where no note holds a plan of this request; `PLAN_STALE` at `/commit` where the
    /// noted plan is not this one.
    pub fn check_shown(&self, mode: &Mode) -> Result<(), CliError> {
        if matches!(mode, Mode::Commit(given) if given.is_empty()) {
            shown(self.digest(), &self.operation, &self.arguments)?;
        }
        Ok(())
    }

    /// Notes this plan as shown to this session ([`remember`]).
    pub fn remember(&self) -> bool {
        remember(self.digest())
    }

    /// The commit step printed after a preview, which notes the plan: without the digest where the note holds it.
    fn printed_commit_step(&self) -> Step {
        let mut step = self.commit_step();
        if self.remember() {
            step.arguments.remove("planDigest");
        }
        step
    }

    /// Whether the run acts: `Ok(false)` for a preview, `Ok(true)` when `mode` commits this very plan, `PLAN_STALE` (exit 2,
    /// nothing written) when it commits another, with the preview step leading `meta.next` and as the hint.
    ///
    /// A commit that passes is under the repository write lock `main` took before the plan was computed ([`crate::write_lock`]), so
    /// nothing changes the plan between this check and the effects. A debug build pauses here for the milliseconds of
    /// `CANON_TEST_PAUSE_AFTER_GATE_MS`: the tests' way to keep a commit inside that window while another writer tries to enter it.
    pub fn gate(&self, mode: &Mode) -> Result<bool, CliError> {
        let mode = recall(mode, self.digest(), &self.operation, &self.arguments)?;
        let commit = contract::gate(&mode, self.digest(), &self.operation, &self.arguments)
            .map_err(refuse_stale)?;
        if commit {
            // the note of this plan is used up as its work begins
            if let Some(note) = Note::of_call() {
                note.take();
            }
        }
        #[cfg(debug_assertions)]
        if commit
            && let Some(millis) = std::env::var("CANON_TEST_PAUSE_AFTER_GATE_MS")
                .ok()
                .and_then(|text| text.parse::<u64>().ok())
        {
            std::thread::sleep(std::time::Duration::from_millis(millis));
        }
        Ok(commit)
    }

    /// The step after a preview: the step that commits this plan.
    pub fn next_step(&self, why: &str) -> After {
        After::fixed(vec![Self::next_of(&self.printed_commit_step(), why)])
    }

    /// The commit as a person types it.
    pub fn commit_command(&self) -> String {
        crate::next::command_line(&self.commit_step())
    }

    /// The human lines of a preview: each effect, then the commit command.
    pub fn preview_lines(&self) -> Vec<String> {
        let effects = &self.plan.effects;
        let mut lines: Vec<String> = effects
            .iter()
            .take(PREVIEW_LINES)
            .map(effect_line)
            .collect();
        if effects.len() > PREVIEW_LINES {
            lines.push(format!(
                "  ... and {} more (`--json` lists every effect)",
                effects.len() - PREVIEW_LINES
            ));
        }
        lines.push(self.commit_hint());
        lines
    }

    /// The closing line of a human preview: the digest and the commit command.
    pub fn commit_hint(&self) -> String {
        format!(
            "planDigest {}; nothing written. To act: {}",
            self.digest(),
            crate::next::command_line(&self.printed_commit_step())
        )
    }

    /// A preview's output: the report with the commit step as `meta.next[0]` (JSON), or the effects and that command as lines
    /// (human). `command` is the `data` command id (`purge`, `artifacts prune`, ...).
    pub fn finish_preview<R: Report>(&self, command: &str, why: &str, json: bool, report: &R) {
        if json {
            crate::json_out::data_with_next(command, report, &self.next_step(why));
        } else {
            for line in self.preview_lines() {
                println!("{line}");
            }
        }
    }
    /// [`Plan::finish_preview`] for a previewed write a person decides (0.62): the step after it commits the plan, with
    /// `words` (`--rationale`, `--reason`) and `--approver`, which the person gives.
    pub fn finish_decision_preview<R: Report>(
        &self,
        command: &str,
        words: &str,
        json: bool,
        report: &R,
    ) {
        let commit = self.printed_commit_step();
        let held = |name: &str| self.arguments.contains_key(name);
        // a commit that adds words is another request than this preview, so the call a person types then names the digest
        let complete =
            held(words.trim_start_matches('-')) && (held("approver") || held("delegated"));
        let step = if complete {
            crate::next::command_line(&commit)
        } else {
            format!(
                "{} {words} \"<why>\" --approver \"<their name>\"",
                self.commit_command()
            )
        };
        if json {
            let delegated = "a role the policy delegates to passes --delegated and --actor <its id> instead of --approver";
            let why = if self.plan.effects.is_empty() {
                "the plan is empty: nothing will change".to_string()
            } else if complete {
                "a person reads the list and decides, then commits it".to_string()
            } else if commit.arguments.contains_key("planDigest") {
                format!(
                    "a person reads the list and decides, then commits it with {words} and --approver; {delegated}"
                )
            } else {
                format!(
                    "a person reads the list and decides, previews it again with {words} and --approver, then commits it with the step that preview gives; {delegated}"
                )
            };
            crate::json_out::data_with_next(
                command,
                report,
                &After::fixed(vec![NextStep {
                    command: crate::next::command_line(&commit),
                    why,
                    actor: StepActor::Human,
                    role: None,
                }]),
            );
        } else {
            for effect in self.plan.effects.iter().take(PREVIEW_LINES) {
                println!("{}", effect_line(effect));
            }
            if self.plan.effects.len() > PREVIEW_LINES {
                println!(
                    "  ... and {} more (`--json` lists every effect)",
                    self.plan.effects.len() - PREVIEW_LINES
                );
            }
            println!(
                "planDigest {}; nothing written. To act: {step}",
                self.digest()
            );
        }
    }
}

impl Plan {
    /// [`Plan::finish_preview`] for a plan a commit would refuse (something it needs is not usable): the same report, but the step after it
    /// is the preview again with what to set (`blocked`), never the commit; the human closing line says the same.
    pub fn finish_blocked_preview<R: Report>(
        &self,
        command: &str,
        blocked: &str,
        json: bool,
        report: &R,
    ) {
        self.remember();
        if json {
            crate::json_out::data_with_next(
                command,
                report,
                &After::fixed(vec![Self::next_of(&self.preview_step(), blocked)]),
            );
        } else {
            let effects = &self.plan.effects;
            for effect in effects.iter().take(PREVIEW_LINES) {
                println!("{}", effect_line(effect));
            }
            if effects.len() > PREVIEW_LINES {
                println!(
                    "  ... and {} more (`--json` lists every effect)",
                    effects.len() - PREVIEW_LINES
                );
            }
            println!("nothing written. Not committable yet: {blocked}");
        }
    }
}

/// One effect as a human line.
pub fn effect_line(effect: &Effect) -> String {
    let target = effect
        .path
        .as_deref()
        .or(effect.record.as_deref())
        .unwrap_or("");
    match &effect.detail {
        Some(Value::String(detail)) => format!("  {} {target} ({detail})", effect.action),
        Some(detail) => format!(
            "  {} {target} ({})",
            effect.action,
            atip::jcs::to_string(detail).unwrap_or_else(|_| detail.to_string())
        ),
        None => format!("  {} {target}", effect.action),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_error::CliErrorExt;

    fn plan(effects: Vec<Effect>, reads: Reads) -> Plan {
        Plan::new("purge", effects, reads).unwrap()
    }

    #[test]
    fn digest_is_sha256_prefixed_and_follows_the_effects_their_order_and_the_reads() {
        let a = vec![Effect::path("delete", "a"), Effect::record("delete", "b")];
        let b = vec![Effect::record("delete", "b"), Effect::path("delete", "a")];
        let digest = plan(a.clone(), Reads::new()).digest().to_string();
        assert!(
            digest
                .strip_prefix("sha256:")
                .is_some_and(|hex| hex.len() == 64
                    && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))),
            "{digest}"
        );
        assert_eq!(digest, plan(a.clone(), Reads::new()).digest());
        assert_ne!(
            digest,
            plan(b, Reads::new()).digest(),
            "the order of the effects"
        );
        assert_ne!(
            digest,
            plan(a[..1].to_vec(), Reads::new()).digest(),
            "the effects"
        );
        assert_ne!(
            digest,
            plan(a.clone(), Reads::new().bytes("canon.yaml", b"routing: {}")).digest(),
            "what the plan read"
        );
        assert_ne!(
            plan(a.clone(), Reads::new().bytes("x", b"1")).digest(),
            plan(a, Reads::new().bytes("x", b"2")).digest(),
            "what the plan read, changed"
        );
    }

    #[test]
    fn a_stale_digest_is_plan_stale_and_the_right_one_commits() {
        let plan = plan(vec![Effect::path("delete", "a")], Reads::new());
        assert!(!plan.gate(&Mode::Preview).unwrap());
        assert!(plan.gate(&Mode::Commit(plan.digest().to_string())).unwrap());
        let error = plan.gate(&Mode::Commit("0".into())).unwrap_err();
        assert_eq!((error.code(), error.exit()), ("PLAN_STALE", 2));
        let unprefixed = plan.digest().trim_start_matches("sha256:").to_string();
        assert_eq!(
            plan.gate(&Mode::Commit(unprefixed)).unwrap_err().code(),
            "PLAN_STALE",
            "the 0.34 form is another digest"
        );
    }

    #[test]
    fn a_path_is_read_as_what_is_in_it_and_the_locks_are_not() {
        let dir = tempfile::TempDir::new().unwrap();
        let repo = dir.path();
        assert_eq!(path_digest(repo, &repo.join("missing")), "absent");
        fs::create_dir_all(repo.join("tree/sub")).unwrap();
        fs::write(repo.join("tree/a"), "1").unwrap();
        fs::write(repo.join("tree/sub/b"), "2").unwrap();
        let before = path_digest(repo, &repo.join("tree"));
        assert!(before.starts_with("dir:sha256:"), "{before}");
        assert_eq!(before, path_digest(repo, &repo.join("tree")));
        fs::write(repo.join("tree/sub/b"), "3").unwrap();
        assert_ne!(
            before,
            path_digest(repo, &repo.join("tree")),
            "a file edited in place"
        );
        fs::create_dir_all(repo.join(".canon")).unwrap();
        let canon = path_digest(repo, &repo.join(".canon"));
        fs::write(repo.join(canon_model::paths::REPO_WRITE_LOCK_FILE), "").unwrap();
        fs::write(repo.join(canon_model::paths::SCENARIO_INDEX_LOCK_FILE), "").unwrap();
        assert_eq!(
            canon,
            path_digest(repo, &repo.join(".canon")),
            "the lock files are not state a plan reads"
        );
    }

    #[test]
    fn the_arguments_leave_out_what_acts_on_a_plan_and_where_and_who() {
        let carried = Map::from_iter([
            ("kind".to_string(), Value::from("run")),
            ("before".to_string(), Value::from("2020-01-01")),
            ("commit".to_string(), Value::Bool(true)),
            ("planDigest".to_string(), Value::from("sha256:x")),
            ("repo".to_string(), Value::from("/tmp/x")),
            ("actor".to_string(), Value::from("me")),
        ]);
        let purge = arguments_of("purge", &carried);
        assert_eq!(
            serde_json::Value::Object(purge),
            serde_json::json!({"actor": "me", "before": "2020-01-01", "kind": "run"})
        );
        let migrate = arguments_of("migrate", &carried);
        assert!(
            !migrate.contains_key("actor"),
            "a relay argument is not part of the plan of `migrate`"
        );
    }
}
