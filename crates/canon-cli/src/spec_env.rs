//! Environment variable catalog for the ATIP CLI specification (`crate::spec`).

/// An environment variable canon reads and a user may set.
pub(crate) struct EnvVar {
    pub(crate) name: &'static str,
    pub(crate) about: &'static str,
}

impl EnvVar {
    const fn of(name: &'static str, about: &'static str) -> Self {
        Self { name, about }
    }
}

/// The user-facing variables, sorted by name. A variable read under
/// `crates/` that is neither here nor in [`INTERNAL_ENV`] fails
/// `tests/cli_spec.rs`.
pub(crate) const ENV_VARS: &[EnvVar] = &[
    EnvVar::of(
        "CANON_ACTOR",
        "Default actor id (`--actor`) of `features create` and `scenarios create`, the author (`--actor`) recorded by `changes create` and `briefs attribute`, the relaying agent (`--actor`, `cli.env`) of `briefs approve`, `policy approve`, `migrate`, `changes defer`, `changes drop`, `changes reopen`, `findings settle` and `workflows retire`, and the actor of `query` and `export` audit lines; falls back to `USER`",
    ),
    EnvVar::of(
        "CANON_APPROVAL_VERIFIER",
        "External verifier for `--approval-ref` in `workflows waive` and approval references in staged `works hand` receipts: an `http(s)://` URL (`{ref}` placeholder or `?ref=`), `file:<path>` allowlist, or local command; overrides `workflows.approval_verifier` and stage `approval_verifier` in `canon.yaml`",
    ),
    EnvVar::of(
        "CANON_APPROVAL_VERIFIER_HEADERS",
        "Optional JSON object of extra HTTP headers (`{\"Header\":\"Value\"}`) sent to an `http(s)://` `CANON_APPROVAL_VERIFIER` endpoint; ignored for repository-configured verifiers",
    ),
    EnvVar::of(
        "CANON_APPROVAL_VERIFIER_TOKEN_FILE",
        "Optional path to a secret token file sent to an `http(s)://` `CANON_APPROVAL_VERIFIER` endpoint (using `CANON_APPROVAL_VERIFIER_TOKEN_HEADER`, or `Authorization: Bearer <token>` when unset); fails closed if unreadable or empty",
    ),
    EnvVar::of(
        "CANON_APPROVAL_VERIFIER_TOKEN_HEADER",
        "Optional HTTP header name carrying the token read from `CANON_APPROVAL_VERIFIER_TOKEN_FILE` (for example `X-Service-Token`); defaults to `Authorization` with a `Bearer ` prefix when unset",
    ),
    EnvVar::of(
        "CANON_DECISION_VERIFIER",
        "External verifier for `decision:<ref>` deliverables in `works close`: an `http(s)://` URL (`{ref}` placeholder or `?ref=`), `file:<path>` allowlist, or local command; overrides `works.decision_verifier` in `canon.yaml`",
    ),
    EnvVar::of(
        "CANON_DIRECTIVE_VERIFIER",
        "External verifier for directive and part numbers in `works open` and `works describe`: `registry`, an `http(s)://` URL (`{ref}`, `{part}`, `{number}`), `file:<path>` allowlist, or local command; overrides `directives.verifier` in `canon.yaml`",
    ),
    EnvVar::of(
        "CANON_DIRECTIVE_VERIFIER_HEADERS",
        "Optional JSON object of extra HTTP headers (`{\"Header\":\"Value\"}`) sent to an `http(s)://` `CANON_DIRECTIVE_VERIFIER` endpoint; ignored for repository-configured verifiers",
    ),
    EnvVar::of(
        "CANON_DIRECTIVE_VERIFIER_TOKEN_FILE",
        "Optional path to a secret token file sent to an `http(s)://` `CANON_DIRECTIVE_VERIFIER` endpoint (using `CANON_DIRECTIVE_VERIFIER_TOKEN_HEADER`, or `Authorization: Bearer <token>` when unset); fails closed if unreadable or empty",
    ),
    EnvVar::of(
        "CANON_DIRECTIVE_VERIFIER_TOKEN_HEADER",
        "Optional HTTP header name carrying the token read from `CANON_DIRECTIVE_VERIFIER_TOKEN_FILE` (for example `X-Service-Token`); defaults to `Authorization` with a `Bearer ` prefix when unset",
    ),
    EnvVar::of(
        "CANON_REPOSITORY",
        "The repository on the canon server commands work on, `<owner>/<name>`; `--repository` overrides it, and the `remote:` block of canon.yaml stands behind it",
    ),
    EnvVar::of(
        "CANON_ROLE",
        "The role you act as: planner, implementer, reviewer or orchestrator; `--as` overrides it. Never filters or fails `context` or `skills get`; `schema` does not read it",
    ),
    EnvVar::of(
        "CANON_SERVER",
        "The URL of the canon server commands work on instead of the files here; `--server` overrides it, and the `remote:` block of canon.yaml stands behind it. Also the server of `login` and `logout`",
    ),
    EnvVar::of(
        "CANON_SESSION",
        "Default session id (`--session`) of `changes create` and `briefs attribute` (the author's session) and of `briefs approve --delegated` (the approving session); when it is unset, the harness's own variable fills it (`PI_SESSION_ID`, else `CLAUDE_SESSION_ID`, else `ANTIGRAVITY_CONVERSATION_ID`, the first one set), and a `--session` or `CANON_SESSION` that differs from it is refused. A delegated approval is refused when the actor or the session wrote the brief",
    ),
    EnvVar::of(
        "CANON_SKILLS_SOURCE",
        "Developer override: a directory `skills-install`, `skills-check` and `skills-doctor` read `SKILL.src.md` and `scripts/` from, when `--skills-source` is not given (default: the text built into the binary)",
    ),
    EnvVar::of(
        "CANON_TOKEN_FILE",
        "An absolute path to a file with the identity token a platform gives the machine. When set, a canon server is sent the token of this file, read for each request, and no kept one: only over https (or to this machine), and only a token whose audience is that server",
    ),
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
/// digest and its first effect: the three seams of the test of the lock; `CANON_TEST_INDEX_LOCK_WAIT_MS`: how long a debug
/// build waits for the scenario-index lock, in milliseconds; `CANON_TEST_SERVER_WAIT_MS`: how long a debug build waits for a canon server's answer, in milliseconds;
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
