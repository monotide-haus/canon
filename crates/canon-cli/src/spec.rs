//! The generated command spec (0.28 D2, 0.34 L1, atip/2 since 0.49): canon's catalog, projected from the clap tree
//! ([`crate::cli::command`]) and the table beside it by the contract crate ([`atip::project`]).
//!
//! clap says each operation's id (its command words, `briefs get` is `briefs.get`), summary and arguments (name, type, typed
//! default, possible values, required, repeatable, `cli`); [`table`] says what clap cannot:
//!
//! - [`crate::schema::META`] what an operation does (`effect`, `effectNote`, `x-canon.roles`) and
//!   [`crate::spec_facts::FACTS`] how a repeat behaves (`idempotency`) and what it prints (`outputs`);
//! - [`COLLECTIONS`] the collections, their singletons and the one parent, and [`ITEM_ACTIONS`] which actions act on an item;
//! - [`crate::schema_codes`] which error codes an operation can emit, and [`crate::cli_error::all_codes`] what each means;
//! - [`crate::arg_rules`] the domains, the relations clap keeps private and the validators with their `rejects`;
//! - [`crate::schema_examples`] one example per operation, read into an input document;
//! - [`crate::reports`] the report schemas.
//!
//! [`projection`] is the catalog every `canon schema` answer is served from ([`atip::Catalog::schema_answer`]), and
//! [`generate`] the checked-in `docs/cli/canon.cli.json`, which holds the same answers; `tests/cli_spec.rs` regenerates it and
//! byte-diffs it (`CANON_BLESS_CLI_SPEC=1` rewrites it).
//!
//! Every other call reads the catalog's structure only: [`structure`] is the same projection from the same table with no
//! report schema built (0.52, #180), which is most of what the whole catalog costs.

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use atip::doc::{
    Constraint, Effect, Level, On, OperationDoc, Output, TreeDoc, Validator, ValueType,
};
use atip::{ArgRow, Catalog, Collection, Op, Projection, Table};
use clap::parser::ValueSource;
use clap::{Arg, ArgAction, Command};
use serde_json::{Map, Value, json};

use crate::role::Role;
use crate::schema::{error_codes, example_for, meta_for};
use crate::spec_facts::{OutputKind, OutputMeta, facts_for};

/// The version of this document's own layout: `5` holds the ATIP self-description `answers` array (`{arguments, data}` per `canon schema` answer, matching `atip check --static --spec`); `4` held top-level `tree`/`collections`/`operations`/`schemas`/`errors`/`warnings`; `3` held the atip/1 1.4 documents.
pub const SPEC_VERSION: &str = "5";

/// The repo-relative path of the checked-in spec.
pub const SPEC_PATH: &str = "docs/cli/canon.cli.json";

/// An environment variable canon reads and a user may set.
struct EnvVar {
    name: &'static str,
    about: &'static str,
}

impl EnvVar {
    const fn of(name: &'static str, about: &'static str) -> Self {
        Self { name, about }
    }
}

/// The user-facing variables, sorted by name. A variable read under
/// `crates/` that is neither here nor in [`INTERNAL_ENV`] fails
/// `tests/cli_spec.rs`.
const ENV_VARS: &[EnvVar] = &[
    EnvVar::of("CANON_ACTOR", "Default actor id (`--actor`) of `features create` and `scenarios create`, the author (`--actor`) recorded by `changes create` and `briefs attribute`, the relaying agent (`--actor`, `cli.env`) of `briefs approve`, `policy approve`, `migrate`, `changes defer`, `changes drop`, `changes reopen`, `findings settle` and `workflows retire`, and the actor of `query` and `export` audit lines; falls back to `USER`"),
    EnvVar::of("CANON_APPROVAL_VERIFIER", "External verifier for `--approval-ref` in `workflows waive` and approval references in staged `works hand` receipts: an `http(s)://` URL (`{ref}` placeholder or `?ref=`), `file:<path>` allowlist, or local command; overrides `workflows.approval_verifier` and stage `approval_verifier` in `canon.yaml`"),
    EnvVar::of("CANON_DECISION_VERIFIER", "External verifier for `decision:<ref>` deliverables in `works close`: an `http(s)://` URL (`{ref}` placeholder or `?ref=`), `file:<path>` allowlist, or local command; overrides `works.decision_verifier` in `canon.yaml`"),
    EnvVar::of("CANON_DIRECTIVE_VERIFIER", "External verifier for directive and part numbers in `works open` and `works describe`: `registry`, an `http(s)://` URL (`{ref}`, `{part}`, `{number}`), `file:<path>` allowlist, or local command; overrides `directives.verifier` in `canon.yaml`"),
    EnvVar::of("CANON_REPOSITORY", "The repository on the canon server commands work on, `<owner>/<name>`; `--repository` overrides it, and the `remote:` block of canon.yaml stands behind it"),
    EnvVar::of("CANON_ROLE", "The role you act as: planner, implementer, reviewer or orchestrator; `--as` overrides it. Never filters or fails `context` or `skills get`; `schema` does not read it"),
    EnvVar::of("CANON_SERVER", "The URL of the canon server commands work on instead of the files here; `--server` overrides it, and the `remote:` block of canon.yaml stands behind it. Also the server of `login` and `logout`"),
    EnvVar::of("CANON_SESSION", "Default session id (`--session`) of `changes create` and `briefs attribute` (the author's session) and of `briefs approve --delegated` (the approving session); when it is unset, the harness's own variable fills it (`PI_SESSION_ID`, else `CLAUDE_SESSION_ID`, else `ANTIGRAVITY_CONVERSATION_ID`, the first one set), and a `--session` or `CANON_SESSION` that differs from it is refused. A delegated approval is refused when the actor or the session wrote the brief"),
    EnvVar::of("CANON_SKILLS_SOURCE", "Developer override: a directory `skills-install`, `skills-check` and `skills-doctor` read `SKILL.src.md` and `scripts/` from, when `--skills-source` is not given (default: the text built into the binary)"),
    EnvVar::of("CANON_TOKEN_FILE", "An absolute path to a file with the identity token a platform gives the machine. When set, a canon server is sent the token of this file, read for each request, and no kept one: only over https (or to this machine), and only a token whose audience is that server"),
];

/// Variables canon reads or sets that are not a user's to set: what a canon server tells the binary it runs (`CANON_CODE_COMMIT`, the
/// commit whose code is read; `CANON_RECORDS_REF`, the ref that holds the history of `.canon/`; `CANON_TOKEN_NAME`, the name of
/// the token the caller signed in with; `CANON_SERVED`, set on every call, so that no text tells the caller to write a file of a
/// folder; `CANON_SESSION_ORIGIN`, how the client knew the session it sent (`harness` or `declared`); `CANON_WORKS`, where the works of all its repositories are kept and which of those the caller may read; `CANON_REQUEST_FILES`, the files a call brought, the only ones of the folder a served run opens for what it binds;
/// `CANON_MOVED_EVIDENCE`, a file with the originals of moved evidence that `query --history` shows), a build input,
/// the roots canon points its own DuckDB views at, and debug-build test seams (`CANON_WITNESS_DIR`:
/// where a debug build records which (command, report) pairs it emitted, for the T9 witness; `CANON_TEST_PANIC`:
/// a debug build panics at start, for the test of the `INTERNAL` error; `CANON_TEST_REPO_LOCK_WAIT_MS`: how long a debug
/// build waits for the repository write lock, in milliseconds; `CANON_TEST_HOLD_AFTER_RUN_MS`: how long a debug build keeps
/// the lock after its run; `CANON_TEST_PAUSE_AFTER_GATE_MS`: how long a debug build pauses between the check of a plan's
/// digest and its first effect: the three seams of the test of the lock; `CANON_TEST_INDEX_LOCK_WAIT_MS`: how long a debug build waits for the scenario-index lock, in milliseconds; `CANON_TEST_SERVER_WAIT_MS`: how long a debug build waits for a canon server's answer, in milliseconds;
/// `CANON_TEST_SERVER_PATIENCE_MS`: how long a debug build tries again while a canon server is away, in milliseconds;
/// `CANON_TEST_STOP_AT`: a debug build fails the named step of a command
/// that works in steps with an I/O error after the steps before it made their effects, for the tests of the `<SUBJECT>_INCOMPLETE` codes; `CANON_TEST_EIO`: a debug build fails the reads of the paths a glob names with
/// `EIO`, the error a repeat can pass, for the tests of every `_UNAVAILABLE` call site (`canon_store::eio`); `CANON_TEST_GIT_DEADLINE_MS`: how long a debug build lets one git call run before it stops the git process, in milliseconds
/// (a release build has no such variable and always allows 300 seconds), for the tests of the git deadline (`canon_store::git`);
/// `CANON_BATCH_CHILD`: set by a batch on the process that runs its elements (`next.rs`); `CANON_TEST_BATCH_ITEM`: a shell
/// command a debug build runs in that process before each element, so a test writes or stops between two; `CANON_TEST_PANIC_ARG`:
/// a debug build panics on a call that has this argument, for the test of an element that hits a bug; `CANON_TEST_READS_UNDER`,
/// `CANON_TEST_READS_TO`: a debug build appends to the second how many record files under the first each process read, for the
/// test of what a batch reads; `CANON_TEST_WHOLE_READ`: a debug build reads the records of every change where it would pick
/// those a command turns on, for the test that compares the two; a release build has no such switch).
pub const INTERNAL_ENV: &[&str] = &[
    "CANON_ARCHIVE_ROOT",
    "CANON_BATCH_CHILD",
    "CANON_CODE_COMMIT",
    "CANON_DASHBOARD_DIST",
    "CANON_GIT_CREDENTIAL",
    "CANON_GIT_ROOT",
    "CANON_PROGRESS_ROOT",
    "CANON_LEARN_ROOT",
    "CANON_MOVED_EVIDENCE",
    "CANON_RECORDS_REF",
    "CANON_REQUEST_FILES",
    "CANON_SERVED",
    "CANON_SESSION_ORIGIN",
    "CANON_TEST_BATCH_ITEM",
    "CANON_TEST_EIO",
    "CANON_TEST_FAIL_MIGRATE_AT",
    "CANON_TEST_FAIL_OP_AT",
    "CANON_TEST_GIT_DEADLINE_MS",
    "CANON_TEST_HOLD_AFTER_RUN_MS",
    "CANON_TEST_INDEX_LOCK_WAIT_MS",
    "CANON_TEST_PANIC",
    "CANON_TEST_PANIC_ARG",
    "CANON_TEST_PAUSE_AFTER_GATE_MS",
    "CANON_TEST_READS_TO",
    "CANON_TEST_READS_UNDER",
    "CANON_TEST_REPO_LOCK_WAIT_MS",
    "CANON_TEST_SERVER_PATIENCE_MS",
    "CANON_TEST_SERVER_WAIT_MS",
    "CANON_TEST_STOP_AT",
    "CANON_TEST_WHOLE_READ",
    "CANON_TOKEN_NAME",
    "CANON_WITNESS_DIR",
    "CANON_WORKS",
];

/// Every `CANON_*` variable the spec names.
pub fn env_var_names() -> impl Iterator<Item = &'static str> {
    ENV_VARS.iter().map(|v| v.name)
}

/// The conformance level the catalog claims (ATIP-0035): `atip check --level L2 --deep` passes on the build.
pub const LEVEL: Level = Level::L2;

/// The value type of every parser canon wrote itself, by the value name of the argument that uses it (approaches/rust.md
/// 3.1). clap cannot read a type out of a function: an argument with a parser of its own and a value name that is not here
/// fails the projection. Every one of canon's today is text that the parser checks the form of, so `string`.
pub const CUSTOM_PARSERS: &[(&str, ValueType)] = &[
    ("ACTOR_ID", ValueType::String),
    ("CHANGE_ID", ValueType::String),
    ("FORMAT:PATH", ValueType::String),
    ("ID", ValueType::String),
    ("ITEM_ID", ValueType::String),
    ("KEY", ValueType::String),
    ("MEANING", ValueType::String),
    ("MILESTONE_ID", ValueType::String),
    ("NAME", ValueType::String),
    ("NAME@VERSION", ValueType::String),
    ("PATH_OR_EFFECT", ValueType::String),
    ("PROJECT_ID", ValueType::String),
    ("PULL_REQUEST", ValueType::String),
    ("REF", ValueType::String),
    ("REPO", ValueType::String),
    ("REV", ValueType::String),
    ("REVIEW_ID", ValueType::String),
    ("ROLE", ValueType::String),
    ("RUN_ID", ValueType::String),
    ("SCENARIO_ID", ValueType::String),
    ("SESSION_ID", ValueType::String),
    ("SHA256", ValueType::String),
    ("SUBJECT_ID", ValueType::String),
    ("TASK_ID", ValueType::String),
    ("TEXT", ValueType::String),
    ("TIMESTAMP", ValueType::String),
    ("WORD", ValueType::String),
];

/// How a default that clap does not hold is found, for the arguments whose help promises one: `(command or "*", argument
/// name, note)`. Used only where the argument has no typed default and is not required; a command's own row wins over `*`.
const DEFAULT_NOTES: &[(&str, &str, &str)] = &[
    (
        "*",
        "repo",
        "the nearest ancestor directory holding a canon.yaml",
    ),
    (
        "*",
        "actor",
        "the CANON_ACTOR environment variable, with --relayed-via",
    ),
    ("*", "role", "the role declared with --as or CANON_ROLE"),
    (
        "*",
        "promote",
        "on under canon.yaml `write: { promote: auto }`",
    ),
    ("*", "kind", "every kind"),
    ("*", "change", "the repo's only live change"),
    ("*", "dir", "every configured specs.roots[] entry"),
    ("*", "home", "$HOME"),
    ("*", "suite", "every suite"),
    ("*", "asOf", "now"),
    ("dashboard", "snapshot", "regenerated fresh each run"),
    ("changes list", "pullRequest", "every change"),
    ("files put", "expected", "the file is written as it is"),
    (
        "works open",
        "workKind",
        "`fix` for one item without a list",
    ),
    ("works open", "title", "the title of the first item"),
    ("works open", "work", "canon makes one"),
    (
        "works describe",
        "workKind",
        "`fix` for one item without a list",
    ),
    ("works describe", "title", "the title it came with"),
    (
        "works describe",
        "forRepository",
        "the repositories it came with",
    ),
    (
        "works save",
        "number",
        "the hold this actor and session have",
    ),
    (
        "works hand",
        "number",
        "the hold this actor and session have",
    ),
    (
        "works close",
        "number",
        "the hold this actor and session have",
    ),
    ("works hand", "rows", "as last saved"),
    ("works hand", "stage", "the work's active stage"),
    ("works check-dispatch", "stage", "the work's active stage"),
    ("works close", "rows", "as last saved"),
    (
        "works close",
        "work",
        "the one work this actor and session hold",
    ),
    (
        "works release",
        "work",
        "every work this actor and session hold",
    ),
    ("works settle", "event", "the only one that stands"),
    (
        "migrate-revert",
        "backup",
        "the newest under .canon/migrate-backup/",
    ),
    (
        "scenarios create",
        "change",
        "the --subject's newest adopted change",
    ),
    (
        "scenarios create",
        "feature",
        "derived from the scenario tag",
    ),
    (
        "findings create",
        "resolutionRev",
        "HEAD when --disposition is fixed",
    ),
    (
        "findings create",
        "role",
        "`reviewer`, and no declaration of it",
    ),
    (
        "findings close",
        "resolutionRev",
        "HEAD when --disposition is fixed",
    ),
    ("evidence add", "class", "test-run when a --report is given"),
    (
        "evidence add",
        "ref",
        "the --report paths, comma-separated, when one is given",
    ),
    (
        "evidence add",
        "verdict",
        "derived from the bound cases when a --report is given, else faithful",
    ),
    (
        "login",
        "server",
        "CANON_SERVER, else the `remote:` block of canon.yaml",
    ),
    (
        "logout",
        "server",
        "CANON_SERVER, else the `remote:` block of canon.yaml",
    ),
    (
        "skills-check",
        "skillsSource",
        "CANON_SKILLS_SOURCE, else canon/skills",
    ),
    (
        "skills-doctor",
        "skillsSource",
        "CANON_SKILLS_SOURCE, else canon/skills",
    ),
    (
        "skills-install",
        "skillsSource",
        "CANON_SKILLS_SOURCE, else the text built into the binary",
    ),
    (
        "skills-install",
        "harness",
        "canon.yaml `skills.providers`, else the install lock's harnesses, else the detected harness directories",
    ),
    (
        "skills-check",
        "harness",
        "the harnesses `skills-install` would use",
    ),
    (
        "skills-doctor",
        "harness",
        "the harnesses `skills-install` would use",
    ),
];

fn default_note(command: &str, name: &str) -> Option<&'static str> {
    DEFAULT_NOTES
        .iter()
        .find(|(scope, known, _)| *scope == command && *known == name)
        .or_else(|| {
            DEFAULT_NOTES
                .iter()
                .find(|(scope, known, _)| *scope == "*" && *known == name)
        })
        .map(|(_, _, note)| *note)
}

/// The collections (ATIP-0018 1.2), in the order the tree lists them, a parent before its child: `(name, singleton, parent)`.
/// `skills` is the crate's (ATIP-0046 1) and comes last.
pub const COLLECTIONS: &[(&str, bool, Option<&str>)] = &[
    ("artifacts", false, None),
    ("briefs", false, None),
    ("changes", false, None),
    ("ci-runs", false, None),
    ("tasks", false, Some("changes")),
    ("context-packs", false, None),
    ("divergences", false, None),
    ("evidence", false, None),
    ("features", false, None),
    ("files", false, Some("changes")),
    ("texts", false, None),
    ("findings", false, None),
    ("gate", true, None),
    ("items", false, None),
    ("directives", false, None),
    ("works", false, None),
    ("inventory", true, None),
    ("ledger", true, None),
    ("plugins", false, None),
    ("policy", true, None),
    ("prompts", false, None),
    ("report", true, None),
    ("reviews", false, None),
    ("runs", false, None),
    ("scenarios", false, None),
    ("strategies", false, None),
    ("subjects", false, None),
    ("workflows", false, None),
    ("records", false, None),
    ("roadmap", false, None),
    ("milestones", false, None),
    ("graph", true, None),
    ("docs", true, None),
    ("skills", false, None),
];

/// The actions that act on one item, named by the reserved `id` (ATIP-0018 1.5); every other action of a collection acts
/// on the collection.
pub const ITEM_ACTIONS: &[&str] = &[
    "briefs attribute",
    "briefs check",
    "changes defer",
    "changes drop",
    "changes link",
    "changes reopen",
    "changes unlink",
    "files put",
    "context-packs verify",
    "findings close",
    "milestones health",
    "milestones reschedule",
    "plugins sync",
    "runs end",
    "scenarios retire",
    "scenarios supersede",
    "scenarios amend",
    "strategies approval-payload",
    "strategies promote",
    "strategies rollback",
    "subjects adopt",
    "subjects move",
    "subjects unadopt",
    "tasks done",
    "texts put",
    "works align",
    "works ask",
    "works block",
    "works check-dispatch",
    "works claim",
    "works describe",
    "works hand",
    "works look",
    "works save",
    "works searched",
    "works settle",
    "works take-over",
    "works verify",
    "works wait",
    "works withdraw",
];

/// The required arguments of each operation, by their catalog names (ATIP-0019 1.1). clap requires no argument (a
/// complete `--input` comes with an empty command line, ATIP-0034 3.2): the table says `required`, and `input::read` checks
/// it after the input document is merged with the command line.
pub const REQUIRED: &[(&str, &[&str])] = &[
    ("adapter-authorize", &["response"]),
    ("adapter-validate", &["response"]),
    ("briefs attribute", &["id", "actor"]),
    ("briefs check", &["id"]),
    ("briefs get", &["id"]),
    ("changes create", &["id", "subject", "title", "actor"]),
    ("changes get", &["id"]),
    ("changes link", &["id", "actor"]),
    ("changes unlink", &["id", "actor"]),
    ("texts get", &["id"]),
    ("texts put", &["id", "content", "expected", "actor"]),
    ("files get", &["id", "parent"]),
    ("files list", &["parent"]),
    ("files put", &["id", "parent", "file"]),
    ("changes defer", &["id", "reason", "ref", "approver"]),
    ("changes drop", &["id", "reason", "ref", "approver"]),
    ("changes reopen", &["id", "reason", "approver"]),
    ("completion", &["shell"]),
    ("context-packs create", &["manifest"]),
    ("context-packs get", &["id"]),
    ("context-packs verify", &["id"]),
    (
        "divergences accept",
        &["scenarios", "reason", "tracking", "actor"],
    ),
    ("divergences add", &["scenario", "actor"]),
    (
        "divergences defer",
        &["scenario", "actor", "reason", "expiry"],
    ),
    ("divergences resolve", &["scenario", "actor"]),
    ("ci-runs add", &["report"]),
    ("evidence add-all", &["report"]),
    ("evidence approval-payload", &["approver", "approvalAt"]),
    (
        "evidence audit",
        &[
            "scenario",
            "ref",
            "evaluator",
            "evaluatorVersion",
            "evaluatorDigest",
            "auditResult",
        ],
    ),
    ("export", &["kind"]),
    ("features create", &["id", "title"]),
    ("findings close", &["id", "disposition"]),
    (
        "findings create",
        &["change", "round", "seq", "severity", "actor", "summary"],
    ),
    ("findings list", &["change"]),
    ("items defer", &["item", "until", "reason", "actor"]),
    ("items mark", &["item", "mark", "actor"]),
    ("directives register", &["id", "sourceRef", "actor"]),
    ("directives get", &["id"]),
    ("directives mark", &["directive", "mark", "actor"]),
    ("directives migrate-links", &["file", "actor"]),
    ("milestones get", &["id"]),
    (
        "milestones reschedule",
        &["id", "target", "reason", "actor"],
    ),
    ("milestones health", &["id", "health", "note", "actor"]),
    ("items replace", &["actor"]),
    ("workflows get", &["id"]),
    ("workflows status", &["change"]),
    ("workflows done", &["change", "workflow", "step", "actor"]),
    (
        "workflows skip",
        &["change", "workflow", "step", "rationale", "actor"],
    ),
    ("workflows judge", &["change", "level", "actor"]),
    (
        "workflows verify",
        &["change", "workflow", "step", "result", "actor"],
    ),
    (
        "workflows waive",
        &["change", "trigger", "workflowRole", "rationale", "actor"],
    ),
    (
        "workflows unwaive",
        &["change", "trigger", "rationale", "actor"],
    ),
    ("workflows retire", &["changes", "workflow", "successor"]),
    ("workflows close", &["changes", "workflow"]),
    ("plugins sync", &["id"]),
    ("policy approve", &["approver"]),
    ("prompts create", &["id", "manifest"]),
    ("prompts get", &["id"]),
    ("purge", &["kind", "before"]),
    ("query", &["kind"]),
    ("regime-show", &["roleSegment", "repoName", "area", "hash"]),
    ("report snapshot", &["dir"]),
    ("retrieve", &["forRole"]),
    ("reviews brief", &["change", "actor", "round", "verdict"]),
    ("reviews change", &["change", "actor"]),
    ("reviews scenario", &["scenarios", "actor"]),
    (
        "reviews surface",
        &["surface", "subjects", "verdict", "fidelity", "actor"],
    ),
    ("runs create", &["regime"]),
    ("runs end", &["id", "runOutcome"]),
    ("scenarios create", &["id", "title"]),
    ("scenarios retire", &["id", "reason", "approver"]),
    ("scenarios supersede", &["id", "by", "reason", "approver"]),
    ("scenarios amend", &["id", "reason", "approver"]),
    ("search", &["text"]),
    (
        "strategies approval-payload",
        &["id", "evaluation", "approver", "approvalAt"],
    ),
    ("strategies promote", &["id"]),
    (
        "strategies rollback",
        &["id", "reason", "actor", "signatureFile", "approvalAt"],
    ),
    ("subjects adopt", &["id", "change"]),
    ("subjects create", &["id", "domain", "title"]),
    ("subjects get", &["id"]),
    ("subjects move", &["id", "to"]),
    ("subjects unadopt", &["id", "change"]),
    ("tasks done", &["id", "parent"]),
    ("trace", &["trace"]),
    ("works align", &["id", "actor"]),
    ("works ask", &["id", "whom", "actor"]),
    ("works block", &["id", "on", "actor"]),
    ("works check-dispatch", &["id", "receiver"]),
    ("works check-directive", &["directive", "receiver"]),
    ("works claim", &["id", "actor"]),
    ("works close", &["actor"]),
    ("works describe", &["id", "items", "actor"]),
    ("works get", &["id"]),
    ("works hand", &["id", "receiver", "actor"]),
    ("works look", &["id", "verdict", "actor"]),
    ("works open", &["items", "actor"]),
    ("works release", &["actor"]),
    ("works searched", &["id", "actor"]),
    ("works save", &["id", "file", "actor"]),
    ("works settle", &["id", "actor"]),
    (
        "works settle-released",
        &["releaseRepo", "releaseVersion", "actor"],
    ),
    ("works take-over", &["id", "reason", "actor"]),
    ("works verify", &["id", "verdict", "note", "actor"]),
    ("works wait", &["id", "actor"]),
    ("works withdraw", &["id", "reason", "actor"]),
    ("works-backup", &["output"]),
    ("works-import", &["file", "actor"]),
];

/// What `when` says of the batch output of an operation that takes a batch.
const BATCH_WHEN: &str = "--input is an array or NDJSON";

/// What a failed projection says: a defect of a table or a declaration, found when the catalog is built.
pub type Built<T> = Result<T, String>;

/// The operation id of the command `path`: its words joined by `.` (`briefs get` is `briefs.get`).
pub fn op_id(path: &str) -> String {
    path.replace(' ', ".")
}

/// The command words of the operation `id`, as canon's tables key them.
pub fn path_of(id: &str) -> String {
    id.replace('.', " ")
}

/// The roles whose steps use the operation `id` (`x-canon.roles`); the crate's `schema` and `skills` operations are every role's.
pub fn roles_of(id: &str) -> &'static [Role] {
    meta_for(&path_of(id)).map_or(crate::role::ALL, |meta| meta.roles)
}

/// The clap tree of the whole CLI, built: the root the catalog is projected from.
pub fn built_root() -> Command {
    static ROOT: OnceLock<Command> = OnceLock::new();
    ROOT.get_or_init(|| {
        let mut root = crate::cli::command();
        root.build();
        root
    })
    .clone()
}

/// Every command canon's table has a row for, with its command words: the leaves of the tree but the crate's `schema` and
/// `skills` collection.
fn leaves(root: &Command) -> Vec<(String, &Command)> {
    let mut out = Vec::new();
    for cmd in root
        .get_subcommands()
        .filter(|cmd| !matches!(cmd.get_name(), "help" | "schema" | "skills"))
    {
        let subs: Vec<&Command> = cmd
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
            .collect();
        if subs.is_empty() {
            out.push((cmd.get_name().to_string(), cmd));
        }
        for sub in subs {
            out.push((format!("{} {}", cmd.get_name(), sub.get_name()), sub));
        }
    }
    out
}

/// clap's `--help` and `--version`, and the transport flags `--json` and `--input` (ATIP-0033 4): no argument of an operation.
fn is_transport(arg: &Arg) -> bool {
    matches!(
        arg.get_action(),
        ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version
    ) || (!arg.is_positional() && matches!(arg.get_long(), Some("json" | "input")))
}

const INTEGERS: [fn() -> TypeId; 12] = [
    TypeId::of::<i8>,
    TypeId::of::<i16>,
    TypeId::of::<i32>,
    TypeId::of::<i64>,
    TypeId::of::<u8>,
    TypeId::of::<u16>,
    TypeId::of::<u32>,
    TypeId::of::<u64>,
    TypeId::of::<isize>,
    TypeId::of::<usize>,
    TypeId::of::<i128>,
    TypeId::of::<u128>,
];

fn parses_integer(arg: &Arg) -> bool {
    let id = arg.get_value_parser().type_id();
    INTEGERS.iter().any(|of| id == of())
}

/// Whether the projection cannot read `arg`'s type from clap (approaches/rust.md 3.1): a value parser of canon's own, which
/// the table types. clap's built-in text and path parsers are told from one of canon's returning the same type by name only.
fn is_custom_parser(arg: &Arg) -> bool {
    let parser = arg.get_value_parser();
    let id = parser.type_id();
    let float = id == TypeId::of::<f32>() || id == TypeId::of::<f64>();
    let builtin = matches!(
        format!("{parser:?}").as_str(),
        "ValueParser::string" | "ValueParser::os_string" | "ValueParser::path_buf"
    );
    arg.get_action().takes_values()
        && arg.get_possible_values().is_empty()
        && !parses_integer(arg)
        && !float
        && !builtin
}

/// The name canon's argument tables (`crate::arg_rules`) key an argument by: its long option, or the operand's own name.
fn table_name(arg: &Arg) -> String {
    crate::arg_rules::name_of(arg)
}

/// The catalog name of the argument the tables call `name` in `cmd`.
fn catalog_name(cmd: &Command, name: &str) -> String {
    cmd.get_arguments()
        .find(|arg| arg.get_long() == Some(name) || table_name(arg) == name)
        .map_or_else(|| name.to_string(), atip::id::clap_argument_name)
}

/// The table's row for the argument `arg` of `path`: the type of a parser of canon's own, the domain, the note of a default
/// computed at run time, and `required`. `None` when the table says nothing of it.
fn arg_row(path: &str, arg: &Arg) -> Built<Option<ArgRow>> {
    let name = atip::id::clap_argument_name(arg);
    let value_name = arg
        .get_value_names()
        .and_then(<[clap::builder::Str]>::first)
        .map(ToString::to_string);
    let mut row = ArgRow::new();
    let mut said = false;
    if is_custom_parser(arg) {
        let shown = value_name.as_deref().unwrap_or_default();
        let (_, value_type) = CUSTOM_PARSERS.iter().find(|(known, _)| *known == shown).ok_or_else(|| format!("`{path}`: `{name}` has a parser of canon's own and its value name `{shown}` is not in CUSTOM_PARSERS"))?;
        row = row.value_type(*value_type);
        said = true;
    }
    if arg.get_action().takes_values()
        && arg.get_possible_values().is_empty()
        && let Some(domain) =
            crate::arg_rules::domain_for(path, &table_name(arg), value_name.as_deref())
    {
        row = row.domain(domain.domain.to_value());
        said = true;
    }
    let required = REQUIRED
        .iter()
        .any(|(command, names)| *command == path && names.contains(&name.as_str()));
    if required {
        row = row.required(true);
        said = true;
    } else if arg.get_default_values().is_empty()
        && let Some(note) = default_note(path, &name)
    {
        row = row.default_note(note);
        said = true;
    }
    Ok(said.then_some(row))
}

/// `row` with how the option `arg` is typed, in the `x-canon` member of its argument (`{"option": "--workflow-role"}`):
/// the catalog names arguments in camel case. An operand has no long option. An argument with no help is one of the
/// paging arguments listed by name only (`limit`, `cursor`, `all`): a member of its own would make it an entry, and it
/// is typed as named.
fn spelled(arg: &Arg, row: Option<ArgRow>) -> Option<ArgRow> {
    match arg.get_long() {
        Some(long) if arg.get_help().is_some() => Some(
            row.unwrap_or_default()
                .extension("x-canon", json!({ "option": format!("--{long}") })),
        ),
        _ => row,
    }
}

/// Whether two constraints state one relation: the same rule over the same arguments.
fn same_relation(a: &Constraint, b: &Constraint) -> bool {
    let set = |names: &[String]| names.iter().cloned().collect::<BTreeSet<String>>();
    a.rule == b.rule
        && set(&a.names) == set(&b.names)
        && a.when == b.when
        && set(&a.targets) == set(&b.targets)
}

/// A rule of canon's argument tables as the catalog's constraint, its arguments by their catalog names.
fn constraint_of(cmd: &Command, rule: &crate::arg_rules::Rule) -> Built<Constraint> {
    use atip::doc::Rule as RuleKind;
    let names = |list: &[&str]| {
        list.iter()
            .map(|name| catalog_name(cmd, name))
            .collect::<Vec<_>>()
    };
    let conditional = || {
        rule.when
            .ok_or_else(|| format!("a `{:?}` rule names no condition", rule.kind))
    };
    let mut constraint = match rule.kind {
        RuleKind::AtLeastOne => Constraint::at_least_one(names(rule.names)),
        RuleKind::ExactlyOne => Constraint::exactly_one(names(rule.names)),
        RuleKind::AtMostOne => Constraint::at_most_one(names(rule.names)),
        RuleKind::Requires => {
            let when = conditional()?;
            Constraint::requires(
                catalog_name(cmd, when.name),
                when.values.iter().map(|value| json!(value)).collect(),
                names(rule.then),
            )
        }
        RuleKind::Forbids => {
            let when = conditional()?;
            Constraint::forbids(
                catalog_name(cmd, when.name),
                when.values.iter().map(|value| json!(value)).collect(),
                names(rule.then),
            )
        }
    };
    constraint.code = rule.code.map(str::to_string);
    constraint.help = rule.help.map(str::to_string);
    Ok(constraint)
}

/// The input document (ATIP-0034) the command line `line` gives: each argument given on it, by its catalog name, typed.
/// Examples and `rejects` are written as command lines in canon's tables and published as documents. `cmd`, the built command
/// `path` names, is parsed on in place: it reads the words from its own name on, so no line costs a parse of the whole tree.
fn document_of(cmd: &mut Command, path: &str, line: &str) -> Built<Value> {
    let words = crate::shell::split_argv(line);
    let depth = path.split(' ').count();
    if !words.iter().skip(1).take(depth).eq(path.split(' ')) {
        return Err(format!("`{line}` is no call of `{path}`"));
    }
    let leaf = cmd
        .try_get_matches_from_mut(&words[depth..])
        .map_err(|error| format!("`{line}` does not parse: {}", error.kind()))?;
    let mut document = Map::new();
    for arg in cmd.get_arguments().filter(|arg| !is_transport(arg)) {
        let id = arg.get_id().as_str();
        if leaf.value_source(id) != Some(ValueSource::CommandLine) {
            continue;
        }
        let value = match arg.get_action() {
            ArgAction::SetTrue => Value::Bool(true),
            ArgAction::Count => json!(leaf.get_count(id)),
            _ => {
                let typed: Vec<Value> = leaf
                    .get_raw(id)
                    .into_iter()
                    .flatten()
                    .map(|raw| typed_value(arg, &raw.to_string_lossy()))
                    .collect();
                let repeatable = matches!(arg.get_action(), ArgAction::Append)
                    || arg
                        .get_num_args()
                        .is_some_and(|range| range.max_values() > 1);
                if repeatable {
                    Value::Array(typed)
                } else {
                    typed.into_iter().next().unwrap_or(Value::Null)
                }
            }
        };
        document.insert(atip::id::clap_argument_name(arg), value);
    }
    Ok(Value::Object(document))
}

fn typed_value(arg: &Arg, raw: &str) -> Value {
    if parses_integer(arg)
        && let Ok(number) = raw.parse::<i64>()
    {
        return json!(number);
    }
    Value::String(raw.to_string())
}

/// The output `output` of `path` as the catalog declares it, with the `fields` read off its schema.
fn output_of(
    path: &str,
    output: &OutputMeta,
    schema_version: &str,
    fields: Option<atip::doc::Fields>,
) -> Built<Output> {
    let schema_ref = atip::doc::schema_ref(output.report);
    let when = output.when.map(str::to_string);
    Ok(match output.kind {
        OutputKind::Report => Output::Report {
            schema_ref,
            schema_version: schema_version.to_string(),
            batch: false,
            when,
            fields,
        },
        OutputKind::Artifact => Output::Artifact {
            schema_ref,
            media_type: output
                .media_type
                .ok_or_else(|| {
                    format!(
                        "`{path}`: the artifact `{}` names no media type",
                        output.report
                    )
                })?
                .to_string(),
            schema_version: schema_version.to_string(),
            when,
        },
    })
}

/// Which report schemas a catalog holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Only the ones an operation document reads (the outputs that declare `fields`); every other output's is [`stub`].
    Structure,
    /// All of them.
    Full,
}

/// The mark of the stand-in for a report schema the structure stage does not build: no answer may carry it
/// (`tests/conformance.rs`), so a reader of the structure that reaches a report schema through the crate is found.
pub const STUB_MARKER: &str = "canon-structure-stage-stub";

/// The stand-in the structure stage hands the projection for a report schema it does not build: an object schema.
fn stub() -> Value {
    json!({ "type": "object", "$comment": STUB_MARKER })
}

/// The row of the operation `path` in canon's table. `root` is built. A validator's `rejects` are values the command's own
/// parser would refuse, so they are read as the first parse reads them ([`crate::arg_rules::relaxed::leaf`]).
fn op_of(root: &mut Command, path: &str, stage: Stage) -> Built<Op> {
    let cmd = path
        .split(' ')
        .try_fold(root, |node, word| node.find_subcommand_mut(word))
        .ok_or_else(|| format!("`{path}` is no command of the tree"))?;
    let example = document_of(
        cmd,
        path,
        example_for(path).ok_or_else(|| format!("`{path}` has no example"))?,
    )?;
    let cmd: &Command = cmd;
    let meta =
        meta_for(path).ok_or_else(|| format!("`{path}` has no row in the metadata table"))?;
    let facts = facts_for(path).ok_or_else(|| format!("`{path}` has no row in the facts table"))?;
    let idempotency = || {
        facts
            .idempotency
            .ok_or_else(|| format!("`{path}` writes and declares no idempotency"))
    };
    let mut op = match meta.effect {
        Effect::Read => Op::read(),
        Effect::Write => Op::write(idempotency()?),
        // every plan command remembers the plan it showed (ATIP-0041 1.6)
        Effect::Destructive => {
            Op::destructive(idempotency()?).remembers(crate::plan_memory::DIRECTORY)
        }
    };
    if let Some(note) = meta.effect_note {
        op = op.note(note);
    }
    if let Some((_, verb)) = path.split_once(' ')
        && !atip::id::is_standard_verb(verb)
    {
        op = op.on(if ITEM_ACTIONS.contains(&path) {
            On::Item
        } else {
            On::Collection
        });
    }
    let args: Vec<&Arg> = cmd
        .get_arguments()
        .filter(|arg| !is_transport(arg) && !arg.is_global_set())
        .collect();
    for arg in &args {
        if let Some(row) = spelled(arg, arg_row(path, arg)?) {
            op = op.argument(atip::id::clap_argument_name(arg), row);
        }
    }
    let mut schemas = Map::new();
    // A report's schema, or the stand-in for it; built once, as it is the most of what an operation costs.
    let schema_of = |name: &str| -> Built<(String, Value)> {
        let report = crate::reports::rows_of(path)
            .find(|report| report.name() == name)
            .ok_or_else(|| format!("`{path}` names the report `{name}`, which has no schema"))?;
        let schema = if stage == Stage::Full || crate::fields::declares(path, name) {
            report.schema().schema
        } else {
            stub()
        };
        Ok((report.schema_version().to_string(), schema))
    };
    let add = |name: &str, schema: Value, schemas: &mut Map<String, Value>| {
        atip::project::add_schema(schemas, name, schema)
            .map_err(|problem| format!("`{path}`: {problem}"))
    };
    for output in facts.outputs {
        let (version, schema) = schema_of(output.report)?;
        let fields = crate::fields::doc_for(path, output.report, &schema);
        add(output.report, schema, &mut schemas)?;
        op = op.output(output_of(path, output, &version, fields)?);
    }
    if crate::input::batch_supported(path) {
        let name = crate::reports::batch_output_name(path)
            .ok_or_else(|| format!("`{path}` takes a batch and has no batch report"))?;
        let (version, schema) = schema_of(&name)?;
        add(&name, schema, &mut schemas)?;
        op = op
            .output(Output::Report {
                schema_ref: atip::doc::schema_ref(&name),
                schema_version: version,
                batch: true,
                when: Some(BATCH_WHEN.to_string()),
                fields: None,
            })
            .batch(crate::input::MAX_ELEMENTS as u64);
    }
    op = op.schemas(schemas).max_bytes(crate::input::MAX_BYTES);
    let mut codes: BTreeSet<&str> = error_codes(path).into_iter().collect();
    codes.extend(crate::arg_rules::codes_for(path));
    op = op.errors(codes);
    let reported = atip::constraint::clap_constraints(cmd, &|arg| {
        (!is_transport(arg)).then(|| atip::id::clap_argument_name(arg))
    })
    .map_err(|shape| format!("`{path}`: {shape}"))?;
    for rule in crate::arg_rules::rules_of(cmd, path) {
        let constraint = constraint_of(cmd, &rule)?;
        if !reported.iter().any(|held| same_relation(held, &constraint)) {
            op = op.constraint(constraint);
        }
    }
    let mut relaxed = None;
    for validator in crate::arg_rules::validators_for(path) {
        let relaxed =
            relaxed.get_or_insert_with(|| crate::arg_rules::relaxed::leaf(cmd.clone(), path));
        let reject_lines = if stage == Stage::Full {
            validator.rejects
        } else {
            &validator.rejects[..validator.rejects.len().min(1)]
        };
        let rejects = reject_lines
            .iter()
            .map(|line| document_of(relaxed, path, line))
            .collect::<Built<Vec<_>>>()?;
        let arguments = validator
            .arguments
            .iter()
            .map(|name| catalog_name(cmd, name))
            .collect();
        op = op.validator(
            Validator {
                arguments,
                code: validator.code.to_string(),
                description: validator.description.to_string(),
                extensions: BTreeMap::new(),
            },
            rejects,
        );
    }
    op = op.example(example);
    Ok(op.extension("x-canon", json!({ "roles": meta.roles_value() })))
}

/// canon's table (approaches/rust.md 1): everything the catalog says that the clap tree `root` does not.
///
/// # Errors
/// A row the tables cannot fill (a leaf without metadata, facts or an example, an unlisted parser).
pub fn table(root: &Command) -> Built<Table> {
    table_at(&mut root.clone(), Stage::Full)
}

/// [`table`] holding the report schemas `stage` says. `root` (built) is parsed on in place, for the examples.
fn table_at(root: &mut Command, stage: Stage) -> Built<Table> {
    let mut table = Table::new("canon", env!("CARGO_PKG_VERSION"), LEVEL)
        .errors(crate::cli_error::all_codes().iter().copied())
        .warnings(crate::cli_error::all_warnings().iter().copied())
        .schema_example("evidence.add")
        .guides(crate::guide::names().iter().copied())
        .extension("x-canon", json!({ "rolesForm": crate::schema::ROLES_FORM }));
    for name in [
        "repo",
        "as",
        "relayedVia",
        "reason",
        "approver",
        "actor",
        "manifest",
        "session",
        "project",
        "note",
        "rev",
        "round",
        "detail",
        "role",
        "promote",
        "noPromote",
        "commandResult",
        "run",
        "report",
        "maxArtifactMib",
        "overrideReason",
        "resolutionRev",
        "specRoot",
        "reviewerProvider",
        "reviewerModel",
        "reviewerHarness",
        "upstreamRef",
        "originalSpecRef",
        "reviewOutcome",
        "artifact",
        "skillsSource",
        "harness",
        "noHarness",
    ] {
        table = table.share(name);
    }
    for (name, singleton, parent) in COLLECTIONS {
        let mut collection = Collection::new();
        if *singleton {
            collection = collection.singleton();
        }
        if let Some(parent) = parent {
            collection = collection.parent(*parent);
        }
        table = table.collection(*name, collection);
    }
    // The global `--as` and the options of the crate's `schema` and `skills` leaves are in no row of canon's: they are
    // spelled tool-wide.
    let supplied = root
        .get_subcommands()
        .filter(|cmd| matches!(cmd.get_name(), "schema" | "skills"))
        .flat_map(|cmd| std::iter::once(cmd).chain(cmd.get_subcommands()))
        .flat_map(Command::get_arguments);
    for arg in root
        .get_arguments()
        .chain(supplied)
        .filter(|arg| !is_transport(arg))
    {
        if let Some(row) = spelled(arg, None) {
            table = table.argument(atip::id::clap_argument_name(arg), row);
        }
    }
    let paths: Vec<String> = leaves(root).into_iter().map(|(path, _)| path).collect();
    for path in paths {
        table = table.op(op_id(&path), op_of(root, &path, stage)?);
    }
    Ok(table)
}

/// The catalog, projected from the tree and [`table`].
///
/// # Errors
/// What the projection or the table finds wrong.
pub fn try_projection() -> Built<Projection> {
    project_at(Stage::Full)
}

fn project_at(stage: Stage) -> Built<Projection> {
    let mut root = built_root();
    table_at(&mut root, stage)?
        .project(&root)
        .map_err(|problem| problem.to_string())
}

/// The whole catalog, report schemas included, built once per process: what a `canon schema` answer, the plan of `--fields`
/// and [`generate`] read. Every other reader reads [`structure`].
///
/// # Panics
/// When the tree or a table is incomplete: a defect of this build, which `tests/cli_spec.rs` finds.
pub fn projection() -> &'static Projection {
    static PROJECTION: OnceLock<Projection> = OnceLock::new();
    PROJECTION.get_or_init(|| {
        try_projection().unwrap_or_else(|problem| {
            panic!("the catalog is built from tables the tests keep whole: {problem}")
        })
    })
}

/// The catalog without the report schemas: its tree, collection and operation documents and its two registries are the
/// whole catalog's ([`projection`]), projected from the same table, and each report schema no operation document reads is a
/// stand-in marked [`STUB_MARKER`]. The type gives canon's code no `schemas` to read; the crate reads the catalog it is
/// handed ([`Structure::for_crate`]) as it reads any.
#[derive(Debug)]
pub struct Structure(Projection);

impl Structure {
    /// The `tree` document.
    pub fn tree(&self) -> &TreeDoc {
        &self.0.tree
    }

    /// The `operation` documents, sorted by id.
    pub fn operations(&self) -> &[OperationDoc] {
        &self.0.operations
    }

    /// Whether `id` names an operation.
    pub fn is_operation(&self, id: &str) -> bool {
        self.0.catalog.operations.contains_key(id)
    }

    /// Whether `id` names a collection.
    pub fn is_collection(&self, id: &str) -> bool {
        self.0.catalog.collections.contains_key(id)
    }

    /// The ids valid at `collection` (the root operations and the collections at the root): what a refusal of a command
    /// word expects.
    pub fn expected_at(&self, collection: Option<&str>) -> Vec<&str> {
        self.0.catalog.expected_at(collection)
    }

    /// The catalog to hand to the crate's functions (`atip::input`, `atip::help`), which take one whole.
    pub fn for_crate(&self) -> &Catalog {
        &self.0.catalog
    }
}

/// The catalog's structure, built once per process: what every call reads before and after its handler runs.
static STRUCTURE: std::sync::LazyLock<Structure> = std::sync::LazyLock::new(|| {
    Structure(project_at(Stage::Structure).unwrap_or_else(|problem| {
        panic!("the catalog is built from tables the tests keep whole: {problem}")
    }))
});

/// [`STRUCTURE`].
///
/// # Panics
/// As [`projection`].
pub fn structure() -> &'static Structure {
    &STRUCTURE
}

/// What `atip::input::read` needs of one operation: its full argument set (ATIP-0019 5.1: its own, the shared ones it
/// names, the reserved ones, `fields` when an output declares it), its constraints and its input bound.
struct OperationSpec {
    arguments: Vec<atip::doc::Argument>,
    constraints: Vec<Constraint>,
    input: atip::doc::InputDoc,
}

static OPERATION_SPECS: std::sync::LazyLock<BTreeMap<String, std::sync::OnceLock<OperationSpec>>> =
    std::sync::LazyLock::new(|| {
        structure()
            .operations()
            .iter()
            .map(|doc| (doc.operation.clone(), std::sync::OnceLock::new()))
            .collect()
    });

/// The request processing of the operation `id` (ATIP-0034 3.2), or none for an id the catalog lacks.
pub fn input_spec(id: &str) -> Option<atip::input::Spec<'static>> {
    let (operation, cell) = OPERATION_SPECS.get_key_value(id)?;
    let spec = cell.get_or_init(|| {
        let structure = structure();
        let catalog = structure.for_crate();
        let doc = structure
            .operations()
            .iter()
            .find(|doc| doc.operation == operation.as_str())
            .expect("OPERATION_SPECS keys are built from structure().operations()");
        let item = catalog
            .operation(&doc.operation)
            .is_some_and(|op| catalog.is_item_operation(op));
        let arguments = atip::input::full_arguments(
            &doc.arguments,
            &doc.outputs,
            &structure.tree().arguments,
            item,
            true,
        );
        OperationSpec {
            arguments,
            constraints: doc.constraints.clone(),
            input: doc.input,
        }
    });
    Some(atip::input::Spec {
        operation,
        arguments: &spec.arguments,
        constraints: &spec.constraints,
        input: spec.input,
        errors: crate::cli_error::all_codes(),
        catalog: structure().for_crate(),
    })
}

/// The full set of input argument names for an argument refusal.
pub(crate) fn argument_names(id: &str) -> impl Iterator<Item = &'static str> {
    input_spec(id)
        .into_iter()
        .flat_map(|spec| spec.arguments.iter().map(|argument| argument.name.as_str()))
}

/// A `schema` answer as the role `role` (`--as`) reads it: a tree or a collection lists only the operations whose
/// `x-canon.roles` hold the role, the tree keeps the collections of those operations (and their parents), and the answer
/// names the role in `x-canon.as`. Every other answer is the same for every caller. `None`: a collection that holds no
/// operation of the role.
pub fn for_role(mut data: Value, role: Role) -> Option<Value> {
    let keep = |entry: &Value| {
        entry["operation"]
            .as_str()
            .is_some_and(|id| roles_of(id).contains(&role))
    };
    let retain = |doc: &mut Value| {
        if let Some(operations) = doc["operations"].as_array_mut() {
            operations.retain(keep);
        }
    };
    match data["kind"].as_str() {
        Some("tree") => {
            retain(&mut data);
            let mut held: BTreeSet<String> = data["operations"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    atip::id::split(entry["operation"].as_str()?)
                        .0
                        .map(str::to_string)
                })
                .collect();
            if let Some(collections) = data["collections"].as_array_mut() {
                let parents: Vec<String> = collections
                    .iter()
                    .filter(|collection| {
                        collection["collection"]
                            .as_str()
                            .is_some_and(|name| held.contains(name))
                    })
                    .filter_map(|collection| collection["parent"].as_str().map(str::to_string))
                    .collect();
                held.extend(parents);
                collections.retain(|collection| {
                    collection["collection"]
                        .as_str()
                        .is_some_and(|name| held.contains(name))
                });
            }
        }
        Some("collection") => {
            retain(&mut data);
            if data["operations"].as_array().is_none_or(Vec::is_empty) {
                return None;
            }
        }
        _ => return Some(data),
    }
    data["x-canon"]["as"] = json!(role.as_str());
    Some(data)
}

/// Every removed spelling with its replacement (the CHANGELOG's Upgrading tables
/// and the usage-error hints are generated from it).
pub fn removed_rows() -> Vec<Value> {
    crate::removed_028::ROWS
        .iter()
        .map(|row| {
            let (from, to) = crate::removed_028::releases(row.since);
            json!({ "kind": row.kind, "old": row.old, "scope": row.scope, "new": row.new, "note": row.note, "rule": row.rule, "since": row.since, "from": from, "to": to })
        })
        .collect()
}

/// The record kinds and artifact families, linked to their JSON Schemas under
/// `crates/canon-model/schemas`.
fn records() -> Value {
    use canon_model::envelope::RecordKind;
    use canon_model::family::FamilyKind;
    let dir = "crates/canon-model/schemas";
    let kinds: Vec<Value> = RecordKind::ALL
        .iter()
        .map(|k| json!({ "kind": k.as_str(), "schemaVersion": k.schema_version(), "partition": k.partition_template(), "schema": format!("{dir}/{}.schema.json", k.as_str()) }))
        .collect();
    let families: Vec<Value> = FamilyKind::ALL.iter().map(|f| json!({ "family": f.as_str(), "schema": format!("{dir}/family-{}.schema.json", f.as_str()) })).collect();
    json!({ "kinds": kinds, "families": families })
}

/// The whole spec: the `answers` array of every `canon schema` answer (the tree, every operation and its `--schemas` answer,
/// every collection, and the error/warning registries) in the ATIP self-description format (`{"answers": [{"arguments": ..., "data": ...}]}`),
/// beside what the catalog has no member for (the environment, the removed spellings, the record kinds).
///
/// # Panics
/// As [`projection`].
pub fn generate() -> Value {
    let catalog = &projection().catalog;
    let mut answers: Vec<Value> = Vec::new();
    answers.push(json!({ "arguments": {}, "data": catalog.tree }));
    for (id, doc) in &catalog.operations {
        answers.push(json!({ "arguments": { "operation": id }, "data": doc }));
        if let Some(schemas) = catalog.schemas.get(id) {
            answers.push(json!({
                "arguments": { "operation": id, "schemas": true },
                "data": schemas,
            }));
        }
    }
    for (name, doc) in &catalog.collections {
        answers.push(json!({ "arguments": { "collection": name }, "data": doc }));
    }
    for selector in ["errors", "warnings"] {
        let data = catalog
            .schema_answer(&Map::from_iter([(selector.to_string(), Value::Bool(true))]))
            .expect("a registry answers");
        answers.push(json!({ "arguments": { selector: true }, "data": data }));
    }
    let root = crate::cli::command();
    json!({
        "_doNotEdit": "GENERATED from the clap tree and the tables beside it: do not edit. Regenerate with `CANON_BLESS_CLI_SPEC=1 cargo test -p canon-cli --test cli_spec`.",
        "specVersion": SPEC_VERSION,
        "cli": {
            "name": root.get_name(),
            "version": env!("CARGO_PKG_VERSION"),
            "about": root.get_about().map(std::string::ToString::to_string),
        },
        "envVars": ENV_VARS.iter().map(|v| json!({ "name": v.name, "about": v.about })).collect::<Vec<_>>(),
        "contract": atip::CONTRACT,
        "contractVersion": crate::json_out::DECLARED_MINOR,
        "answers": answers,
        "removed": removed_rows(),
        "records": records(),
    })
}

/// Every `{"arguments", "data"}` entry of a generated spec document ([`generate`] / `docs/cli/canon.cli.json`).
pub fn answers(doc: &Value) -> &[Value] {
    doc.get("answers")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The `data` of the `tree` answer in a generated spec document.
pub fn tree(doc: &Value) -> Option<&Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .find(|data| data["kind"] == "tree")
}

/// Every `operation` answer in a generated spec document, keyed by operation id.
pub fn operations(doc: &Value) -> BTreeMap<&str, &Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .filter(|data| data["kind"] == "operation")
        .filter_map(|data| data["operation"].as_str().map(|id| (id, data)))
        .collect()
}

/// One `operation` answer in a generated spec document by operation id.
pub fn operation<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .find(|data| data["kind"] == "operation" && data["operation"] == id)
}

/// Every `collection` answer in a generated spec document, keyed by collection name.
pub fn collections(doc: &Value) -> BTreeMap<&str, &Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .filter(|data| data["kind"] == "collection")
        .filter_map(|data| data["collection"].as_str().map(|name| (name, data)))
        .collect()
}

/// Every `--schemas` answer in a generated spec document, keyed by operation id.
pub fn schemas(doc: &Value) -> BTreeMap<&str, &Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .filter(|data| data["kind"] == "schemas")
        .filter_map(|data| data["operation"].as_str().map(|id| (id, data)))
        .collect()
}

/// One `--schemas` answer in a generated spec document by operation id.
pub fn operation_schemas<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .find(|data| data["kind"] == "schemas" && data["operation"] == id)
}

/// The `errors` registry answer in a generated spec document.
pub fn errors(doc: &Value) -> Option<&Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .find(|data| data["kind"] == "errors")
}

/// The `warnings` registry answer in a generated spec document.
pub fn warnings(doc: &Value) -> Option<&Value> {
    answers(doc)
        .iter()
        .map(|entry| &entry["data"])
        .find(|data| data["kind"] == "warnings")
}

/// [`generate`] as the text of `docs/cli/canon.cli.json`: pretty-printed, one
/// trailing newline.
pub fn render() -> String {
    let mut text = serde_json::to_string_pretty(&generate()).expect("the spec serializes");
    text.push('\n');
    text
}
