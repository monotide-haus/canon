//! The removed-spellings table: every removed spelling (a command, a bare group
//! that used to run, an option) with the spelling that replaced it: the 0.27
//! spellings 0.28 replaced, the 0.30 `--<noun>-id` options 0.31 made bare nouns,
//! the 0.37 `--providers` list 0.38 made the repeatable `--harness`, the 0.48 commands and options 0.49 made atip/2
//! operations (`canon-0-49-atip-2`, its `command-table.md`), and the later renames, each marked by its release.
//!
//! One data table, three consumers: [`crate::removed`] reads it to turn an old
//! spelling into a usage error (exit 2, `error.hint` names the replacement,
//! `error.expected` lists it), [`crate::spec`] emits it as the spec's `removed`
//! section, and the CHANGELOG's Upgrading tables are generated from that section.
//! It mirrors the 0.27 → 0.28 sections of `docs/design/000-cli-commands-0-28.md`;
//! the 0.24 option renames the 0.25 hints already covered stay here too
//! (`since`), so one lookup answers every removed spelling.

/// What kind of spelling a row removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A command (a leaf, or a group word): `old` is the command path.
    Command,
    /// A group that ran bare in 0.27 and is now a usage error without a subcommand.
    Bare,
    /// An option (`--name` or `-n`) typed on one of `scope`'s commands.
    Option,
    /// A file of the repository canon reads (0.51): `old` and `new` are paths; `canon migrate` moves it, and every command
    /// that opens it refuses the old path (`STORAGE_MIGRATION_REQUIRED`).
    File,
    /// A value an option or a `canon.yaml` key took (0.54): `old` is the value, `scope` names where it was a value, and `new` is
    /// [`NONE`] when nothing replaces it. The refusal is made where the value is read, never by the clap tree.
    Value,
}

/// One removed spelling and its replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub kind: Kind,
    /// The removed spelling: a command path (`gate task`), a group (`brief`), or an option (`--agent-id`, `-k`).
    pub old: &'static str,
    /// Command paths (without `canon`) the removed option was typed on; empty for commands.
    pub scope: &'static [&'static str],
    /// The 0.28 spelling that replaces it. A command is written without `canon`; it is what the hint tells the caller to type.
    pub new: &'static str,
    /// What else changed, one clause (empty when `new` says it all).
    pub note: &'static str,
    /// The decision that made the change (the table's Rule column).
    pub rule: &'static str,
    /// The release that removed the spelling.
    pub since: &'static str,
    /// An option row only: the option's value becomes the operand of the replacement command, so the hint can name
    /// the command the caller typed with the value filled in (see [`crate::removed`]).
    pub operand: bool,
}

const V28: &str = "0.28.0";
/// The release that made every id option a bare noun (`--actor-id` became `--actor`).
pub const V31: &str = "0.31.0";
/// The release that made the harness list a repeatable `--harness` (`--providers` was removed).
pub const V38: &str = "0.38.0";
/// The release that made every command an atip/2 operation: collections in the plural, `create` and `get`, root operations
/// for the modes an option chose (`init-check`, `migrate-revert`, `evidence add-all`).
pub const V49: &str = "0.49.0";
/// The release that renamed the progress database (`canon-0-51-remote-mode`, F9).
pub const V51: &str = "0.51.0";
/// The release that removed the `openspec` plan dialect (`canon-0-54-openspec-end`).
pub const V54: &str = "0.54.0";
/// The plan dialect 0.54 removed: the `old` of its [`Kind::Value`] row, refused in `canon.yaml` and in `canon ingest-plans --dialect`.
pub const PLAN_DIALECT: &str = "openspec";
/// The release in which canon became a client of a canon server and its first remote mode ended (`canon-0-63-server`), and
/// its grammar became uniform (`canon-0-63-cli-grammar`, #385).
pub const V63: &str = "0.63.0";
/// The release that named the options of `findings settle` for what they take, a source that is gone
/// (`canon-0-71-missing-source-options`).
pub const V71: &str = "0.71.0";
/// The decisions of the 0.63 rows.
const SERVER: &str = "a command works on a canon server without a copy (canon-0-63-server)";
const GRAMMAR: &str =
    "one verb for one read and one spelling for one option (canon-0-63-cli-grammar)";
/// The decision of the 0.49 rows.
const ATIP2: &str = "an operation of atip/2 (canon-0-49-atip-2)";

/// `new` of a row whose spelling nothing replaced (0.50, #171): the row's `note` says why. The refusal then carries the reason in
/// `error.hint.text` and no `hint.operation`, and the generated table prints `none` and the reason. Every row of 0.49.0 has a successor.
pub const NONE: &str = "none";

/// The two releases the rows of `since` compare: the last one that had the old spelling and the first that refuses it. The generated
/// tables head their columns with them.
pub const fn releases(since: &str) -> (&'static str, &'static str) {
    // `str` equality is not `const`: compare the bytes.
    const fn is(left: &str, right: &str) -> bool {
        let (left, right) = (left.as_bytes(), right.as_bytes());
        if left.len() != right.len() {
            return false;
        }
        let mut i = 0;
        while i < left.len() {
            if left[i] != right[i] {
                return false;
            }
            i += 1;
        }
        true
    }
    if is(since, V28) {
        ("0.27", "0.28")
    } else if is(since, V31) {
        ("0.30", "0.31")
    } else if is(since, V38) {
        ("0.37", "0.38")
    } else if is(since, V49) {
        ("0.48.1", "0.49.0")
    } else if is(since, V51) {
        ("0.50.0", "0.51.0")
    } else if is(since, V54) {
        ("0.53.0", "0.54.0")
    } else if is(since, V63) {
        ("0.62.4", "0.63.0")
    } else {
        ("0.70.0", "0.71.0")
    }
}

/// An option 0.71 renamed on `findings settle`.
const fn missing_source(old: &'static str, new: &'static str, note: &'static str) -> Row {
    Row {
        kind: Kind::Option,
        old,
        scope: &["findings settle"],
        new,
        note,
        rule: "an option name keeps one meaning (canon-0-71-missing-source-options)",
        since: V71,
        operand: false,
    }
}

/// A command 0.49 renamed to the operation `new`.
const fn renamed(old: &'static str, new: &'static str, note: &'static str) -> Row {
    Row {
        kind: Kind::Command,
        old,
        scope: &[],
        new,
        note,
        rule: ATIP2,
        since: V49,
        operand: false,
    }
}

/// An option 0.49 removed from `scope`: renamed to the option `new`, or become the operation `new`.
const fn option49(
    old: &'static str,
    scope: &'static [&'static str],
    new: &'static str,
    note: &'static str,
) -> Row {
    Row {
        kind: Kind::Option,
        old,
        scope,
        new,
        note,
        rule: ATIP2,
        since: V49,
        operand: false,
    }
}

/// A command of the first remote mode, which 0.63 removed.
const fn remote(old: &'static str, new: &'static str, note: &'static str) -> Row {
    Row {
        kind: Kind::Command,
        old,
        scope: &[],
        new,
        note,
        rule: SERVER,
        since: V63,
        operand: false,
    }
}

const fn command(
    old: &'static str,
    new: &'static str,
    note: &'static str,
    rule: &'static str,
) -> Row {
    Row {
        kind: Kind::Command,
        old,
        scope: &[],
        new,
        note,
        rule,
        since: V28,
        operand: false,
    }
}

const fn bare(old: &'static str, new: &'static str, note: &'static str, rule: &'static str) -> Row {
    Row {
        kind: Kind::Bare,
        old,
        scope: &[],
        new,
        note,
        rule,
        since: V28,
        operand: false,
    }
}

const fn option(
    old: &'static str,
    scope: &'static [&'static str],
    new: &'static str,
    note: &'static str,
    rule: &'static str,
) -> Row {
    Row {
        kind: Kind::Option,
        old,
        scope,
        new,
        note,
        rule,
        since: V28,
        operand: false,
    }
}

/// An option whose value moved into the operand of `new` (or of the leaf it was typed on, when `scope` holds `new`).
const fn operand(
    old: &'static str,
    scope: &'static [&'static str],
    new: &'static str,
    note: &'static str,
    rule: &'static str,
) -> Row {
    Row {
        kind: Kind::Option,
        old,
        scope,
        new,
        note,
        rule,
        since: V28,
        operand: true,
    }
}

/// An id option 0.31 renamed to the bare noun: the option takes the same value on the same command.
const fn bare_noun(old: &'static str, scope: &'static [&'static str], new: &'static str) -> Row {
    Row {
        kind: Kind::Option,
        old,
        scope,
        new,
        note: "",
        rule: "an id option is the bare noun",
        since: V31,
        operand: false,
    }
}

const CHANGE_OPERAND: &[&str] = &["briefs get", "briefs check", "briefs approve"];
const SCENARIO_OPERAND: &[&str] = &[
    "divergences add",
    "divergences defer",
    "divergences resolve",
    "divergences accept",
];
const REVIEWER: &[&str] = &[
    "divergences add",
    "divergences defer",
    "divergences resolve",
    "divergences accept",
    "findings create",
    "reviews scenario",
    "reviews change",
];
const SKILLS: &[&str] = &["skills-install", "skills-check", "skills-doctor"];
const HARNESS_COMMANDS: &[&str] = &["init", "skills-install", "skills-check", "skills-doctor"];
const DESTRUCTIVE: &[&str] = &["ledger compact", "migrate", "purge"];

/// The commands that took the branch of the first remote mode.
const REMOTE_BRANCH: &[&str] = &[
    "artifacts store",
    "briefs approve",
    "briefs attribute",
    "briefs get",
    "changes create",
    "changes defer",
    "changes drop",
    "changes reopen",
    "context-packs create",
    "divergences accept",
    "divergences add",
    "divergences defer",
    "divergences resolve",
    "evidence add",
    "evidence add-all",
    "evidence audit",
    "features create",
    "findings close",
    "findings create",
    "findings settle",
    "gate check",
    "gate install-hooks",
    "gate promote",
    "ingest-plans",
    "ingest-records",
    "plugins sync",
    "policy approve",
    "prompts create",
    "reviews brief",
    "reviews change",
    "reviews scenario",
    "scenarios create",
    "scenarios retire",
    "scenarios supersede",
    "status",
    "strategies promote",
    "strategies rollback",
    "subjects adopt",
    "subjects create",
    "subjects move",
    "subjects unadopt",
    "tasks done",
    "workflows done",
    "workflows judge",
    "workflows retire",
    "workflows skip",
    "workflows verify",
    "workflows waive",
];

/// Every removed spelling, in the order of the table's 0.27 → 0.28 sections.
/// `new` is a spelling (a command path with its option names), never a command
/// line with placeholders: hints stay free of `<PLACEHOLDER>` and ellipses (T14),
/// and `note` says in words what an operand is.
pub const ROWS: &[Row] = &[
    // ── Commands ──
    bare(
        "brief",
        "briefs get",
        "a group is never runnable; the change is the operand",
        "D2",
    ),
    command(
        "context-pack new",
        "context-packs create --manifest",
        "",
        "D1 Renames",
    ),
    command("demo add", "demo-review", "", "D1 Renames"),
    command(
        "divergence promote",
        "gate promote --kind divergence",
        "",
        "D1 Renames",
    ),
    command("divergence status", "divergences list", "", "D1 Renames"),
    command("evidence vault", "artifacts store", "", "D1 Renames"),
    command(
        "fmt",
        "format",
        "the `fmt` alias is gone; the directory is an optional operand",
        "D8, D12",
    ),
    command(
        "gate selftest",
        "selftest --suite trust-spine-gate",
        "",
        "D1 Renames",
    ),
    command(
        "gate task",
        "tasks done",
        "the task id is the operand; installed hooks are rewritten by `canon migrate`",
        "D1 Renames",
    ),
    command(
        "ingest artifacts",
        "ingest-records",
        "\"artifact\" now means the blob store only",
        "D1 Renames",
    ),
    command(
        "learn promote",
        "strategies promote",
        "the strategy id is the operand",
        "D1 Renames",
    ),
    command(
        "learn approve",
        "strategies approval-payload --evaluation --approver --approval-at",
        "the strategy id is the operand; `approve` is reserved for commands that record a human approval",
        "D1 Renames",
    ),
    command(
        "learn rollback",
        "strategies rollback",
        "the strategy id is the operand",
        "D1 Renames",
    ),
    command(
        "regime-key",
        "regime-show --role-segment --repo-name --area --hash",
        "",
        "D1 Renames, D5",
    ),
    bare(
        "report",
        "report build",
        "`report check` and `report snapshot` are the other two modes",
        "D1 Renames",
    ),
    command(
        "review add",
        "reviews scenario",
        "split by what it reviews: `review change` reviews a chore change",
        "D1 Renames",
    ),
    command(
        "subject status",
        "subjects get",
        "`subject move --to` changes the state",
        "D1 Renames",
    ),
    // ── Modes that became leaves ──
    option("--check", &["report"], "report check", "", "D1 Renames"),
    operand(
        "--snapshot",
        &["report"],
        "report snapshot",
        "the output directory is the operand",
        "D1 Renames",
    ),
    option(
        "--check",
        &["format"],
        "format",
        "`format` always validates; drop the flag",
        "D12",
    ),
    option("--check-config", &["init"], "init-check", "", "D1 Renames"),
    // ── Primary object moved into the operand ──
    operand(
        "--change-id",
        CHANGE_OPERAND,
        "briefs get",
        "the change is the operand",
        "D1 r2",
    ),
    operand(
        "--change",
        CHANGE_OPERAND,
        "briefs get",
        "the change is the operand",
        "D1 r2",
    ),
    operand(
        "--change-id",
        &["findings close"],
        "findings close",
        "the change is the operand",
        "D1 r2",
    ),
    operand(
        "--run-id",
        &["runs end"],
        "runs end",
        "the run is the operand",
        "D1 r1",
    ),
    operand(
        "--subject-id",
        &["subjects adopt", "subjects unadopt"],
        "subjects adopt",
        "the subject is the operand and the change is `--change`",
        "D1 r1",
    ),
    operand(
        "--name",
        &["prompts create", "prompts get"],
        "prompts create",
        "name and version are one operand, name@version",
        "D1 r1, D12",
    ),
    operand(
        "--version",
        &["prompts create", "prompts get"],
        "prompts create",
        "name and version are one operand, name@version",
        "D1 r1, D12",
    ),
    operand(
        "--scenario-id",
        SCENARIO_OPERAND,
        "divergences add",
        "the scenario is the operand",
        "D1 r2",
    ),
    operand(
        "--scenario-id",
        &["reviews scenario"],
        "reviews scenario",
        "the scenarios are operands",
        "D1 r2",
    ),
    option(
        "--scenario-ids-from",
        &["reviews scenario"],
        "--input",
        "a batch is an `--input` array",
        "D7",
    ),
    operand(
        "--change-id",
        &["reviews scenario"],
        "reviews change",
        "a chore change is reviewed with `review change`",
        "D1 Renames",
    ),
    operand(
        "--scenario-id",
        &["reviews change"],
        "reviews scenario",
        "scenarios are reviewed with `review scenario`",
        "D1 Renames",
    ),
    option(
        "--scenario-ids-from",
        &["reviews change"],
        "reviews scenario",
        "scenarios are reviewed with `review scenario`",
        "D1 Renames",
    ),
    operand(
        "--change-id",
        &["reviews change"],
        "reviews change",
        "the change is the operand",
        "D1 r2",
    ),
    option(
        "--from",
        &["scenarios create"],
        "--input",
        "a batch is an `--input` array with an `id` per element",
        "D7",
    ),
    option(
        "--all",
        &["schema"],
        "schema",
        "the listing is unfiltered; `--as` filters it by role",
        "D3",
    ),
    // ── Attribution and approval options ──
    option("--agent-id", &["runs create"], "--actor", "", "D1 Renames"),
    option(
        "--reviewer",
        REVIEWER,
        "--actor",
        "it is the reviewer, and required where `--reviewer` was",
        "D1 Renames, O9",
    ),
    option(
        "--by",
        &["briefs approve", "policy approve"],
        "--approver",
        "",
        "D1 Renames",
    ),
    option(
        "--principal",
        &["strategies approval-payload"],
        "--approver",
        "",
        "D1 Renames",
    ),
    option(
        "--approval-by",
        &["evidence add", "evidence approval-payload"],
        "--approver",
        "",
        "D1 Renames",
    ),
    option(
        "--approved-at",
        &["strategies rollback"],
        "--approval-at",
        "",
        "D1 Renames",
    ),
    option(
        "--signature",
        &["strategies promote"],
        "--signature-file",
        "",
        "D1 Renames",
    ),
    option(
        "--approval-signature-file",
        &["evidence add"],
        "--signature-file",
        "",
        "D1 Renames",
    ),
    option(
        "--context-manifest",
        &["runs create"],
        "--manifest",
        "",
        "D1 Renames",
    ),
    // ── Commit options (0.28 D7b) ──
    option(
        "--sha",
        &[
            "divergences add",
            "divergences defer",
            "divergences resolve",
        ],
        "--rev",
        "the commit the record is about; default HEAD",
        "D1 Renames, D7b",
    ),
    option(
        "--pin",
        &["reviews scenario", "reviews change"],
        "--rev",
        "default HEAD",
        "D1 Renames, D7b",
    ),
    option(
        "--artifact-sha",
        &[
            "evidence add",
            "evidence audit",
            "evidence approval-payload",
        ],
        "--rev",
        "default HEAD",
        "D1 Renames, D7b",
    ),
    option(
        "--reviewed-sha",
        &["findings create"],
        "--rev",
        "default HEAD",
        "D7b",
    ),
    option(
        "--resolution-sha",
        &["findings create", "findings close"],
        "--resolution-rev",
        "default HEAD when fixed",
        "D7b",
    ),
    option(
        "--introduced-by",
        &["findings create"],
        "--introduced-rev",
        "no default",
        "D7b",
    ),
    // ── Value-named and shared options ──
    option("--out", &["export"], "--output", "", "D1 Renames"),
    option("-k", &["retrieve"], "--top", "", "D1 Renames"),
    option("--k", &["retrieve"], "--top", "", "D1 Renames"),
    option(
        "--role",
        &["retrieve"],
        "--for-role",
        "`--role` means only attribution",
        "D12",
    ),
    option(
        "--kind",
        &["evidence add"],
        "--class",
        "an external re-audit is `evidence audit`, not `--class audit`",
        "D1 Renames, Q3",
    ),
    option(
        "--kind",
        &["changes create"],
        "--change-kind",
        "`--kind` is reserved for record kinds",
        "D12",
    ),
    option(
        "--status",
        &["runs end"],
        "--run-outcome",
        "",
        "D1 Renames, D12",
    ),
    option(
        "--status",
        &["divergences add"],
        "--state",
        "",
        "D1 Renames, D12",
    ),
    option(
        "--outcome",
        &["reviews scenario", "reviews change"],
        "--review-outcome",
        "",
        "D12",
    ),
    option("--source", SKILLS, "--skills-source", "", "D12"),
    option(
        "--source",
        &["ingest-plans"],
        "--plan-source",
        "",
        "D1 Renames, D12",
    ),
    option(
        "--role",
        &["regime-show"],
        "--role-segment",
        "",
        "D1 Renames, D5",
    ),
    option(
        "--repo",
        &["regime-show"],
        "--repo-name",
        "the repo segment of the key; `--repo` names a directory on other commands",
        "D1 Renames, D5",
    ),
    option(
        "--target",
        SKILLS,
        "--repo",
        "the repo is `--repo` on every command; omit it to use the nearest directory holding canon.yaml",
        "D5",
    ),
    option(
        "--canon-yaml",
        &["query"],
        "--repo",
        "the repo's canon.yaml is found from `--repo`, or from the nearest directory holding one when it is omitted",
        "D5",
    ),
    // ── Destructive leaves preview by default ──
    option(
        "--dry-run",
        DESTRUCTIVE,
        "--commit --plan-digest",
        "the bare run previews; `--commit --plan-digest` acts",
        "D6",
    ),
    option(
        "--plan",
        &["purge"],
        "purge",
        "the bare run previews; `--commit --plan-digest` acts",
        "D6",
    ),
    option(
        "--confirm",
        &["purge"],
        "--commit --plan-digest",
        "the bare run previews; `--commit --plan-digest` acts",
        "D6",
    ),
    // ── Evidence re-audit moved to `evidence audit` ──
    option(
        "--evaluator-id",
        &["evidence add"],
        "evidence audit",
        "an external evaluator's re-audit is its own command",
        "Q3",
    ),
    option(
        "--evaluator-version",
        &["evidence add"],
        "evidence audit",
        "an external evaluator's re-audit is its own command",
        "Q3",
    ),
    option(
        "--evaluator-digest",
        &["evidence add"],
        "evidence audit",
        "an external evaluator's re-audit is its own command",
        "Q3",
    ),
    option(
        "--audit-result",
        &["evidence add"],
        "evidence audit",
        "an external evaluator's re-audit is its own command",
        "Q3",
    ),
    // ── 0.31: an id option is the bare noun ──
    bare_noun(
        "--actor-id",
        &[
            "runs create",
            "divergences accept",
            "divergences add",
            "divergences defer",
            "divergences resolve",
            "evidence add",
            "evidence audit",
            "features create",
            "findings create",
            "findings close",
            "reviews change",
            "reviews scenario",
            "scenarios create",
            "strategies rollback",
            "subjects move",
            "subjects create",
        ],
        "--actor",
    ),
    bare_noun(
        "--session-id",
        &[
            "runs create",
            "divergences accept",
            "divergences add",
            "divergences defer",
            "divergences resolve",
            "evidence add",
            "evidence audit",
            "features create",
            "findings create",
            "findings close",
            "reviews change",
            "reviews scenario",
            "scenarios create",
            "subjects move",
            "subjects create",
        ],
        "--session",
    ),
    bare_noun(
        "--project-id",
        &[
            "divergences accept",
            "divergences add",
            "divergences defer",
            "divergences resolve",
            "evidence add",
            "evidence approval-payload",
            "evidence audit",
            "features create",
            "reviews change",
            "reviews scenario",
            "scenarios create",
        ],
        "--project",
    ),
    bare_noun(
        "--change-id",
        &[
            "findings create",
            "findings list",
            "query",
            "scenarios create",
            "subjects adopt",
            "subjects unadopt",
        ],
        "--change",
    ),
    bare_noun(
        "--run-id",
        &[
            "evidence add",
            "evidence approval-payload",
            "evidence audit",
            "ingest-records",
        ],
        "--run",
    ),
    bare_noun(
        "--task-id",
        &["runs create", "evidence add", "evidence approval-payload"],
        "--task",
    ),
    bare_noun(
        "--subject-id",
        &["changes create", "retrieve", "scenarios create"],
        "--subject",
    ),
    bare_noun(
        "--scenario-id",
        &[
            "evidence add",
            "evidence approval-payload",
            "findings create",
        ],
        "--scenario",
    ),
    bare_noun("--skill-id", &["runs create"], "--skill"),
    bare_noun("--parent-run-id", &["runs create"], "--parent-run"),
    bare_noun("--evaluator-id", &["evidence audit"], "--evaluator"),
    bare_noun("--review-id", &["findings create"], "--review"),
    bare_noun("--plugin-id", &["query"], "--plugin"),
    bare_noun(
        "--contradicting-trajectory-id",
        &["strategies rollback"],
        "--contradicting-trajectory",
    ),
    // ── 0.49: every command is an operation of atip/2 ──
    renamed("brief approve", "briefs approve", ""),
    renamed(
        "brief check",
        "briefs check",
        "the change is the operand, which is required",
    ),
    renamed(
        "brief show",
        "briefs get",
        "the change is the operand, which is required",
    ),
    renamed("change defer", "changes defer", ""),
    renamed("change drop", "changes drop", ""),
    renamed("change new", "changes create", "the slug is `--id`"),
    renamed("change reopen", "changes reopen", ""),
    renamed("context-pack add", "context-packs create", ""),
    renamed("context-pack show", "context-packs get", ""),
    renamed("context-pack verify", "context-packs verify", ""),
    renamed("dispatch begin", "runs create", "a dispatch is a run"),
    renamed("dispatch diff", "runs diff", "a dispatch is a run"),
    renamed("dispatch end", "runs end", "a dispatch is a run"),
    renamed("divergence accept", "divergences accept", ""),
    renamed("divergence add", "divergences add", ""),
    renamed("divergence defer", "divergences defer", ""),
    renamed("divergence list", "divergences list", ""),
    renamed("divergence resolve", "divergences resolve", ""),
    renamed("feature new", "features create", "the surface is `--id`"),
    renamed("finding add", "findings create", ""),
    renamed(
        "finding close",
        "findings close",
        "the finding is one operand, `<change>_<round>_<seq>`",
    ),
    renamed("finding list", "findings list", ""),
    renamed("plugin sync", "plugins sync", ""),
    renamed("policy show", "policy get", ""),
    renamed("prompt add", "prompts create", "name@version is `--id`"),
    renamed("prompt show", "prompts get", ""),
    renamed("review brief", "reviews brief", ""),
    renamed("review change", "reviews change", ""),
    renamed("review scenario", "reviews scenario", ""),
    renamed("scenario new", "scenarios create", "the scenario is `--id`"),
    renamed(
        "skills show",
        "skills get",
        "the guide is the operand, which is required",
    ),
    renamed(
        "strategy approval-payload",
        "strategies approval-payload",
        "",
    ),
    renamed("strategy promote", "strategies promote", ""),
    renamed("strategy rollback", "strategies rollback", ""),
    renamed("subject adopt", "subjects adopt", ""),
    renamed("subject move", "subjects move", ""),
    renamed("subject new", "subjects create", "the subject is `--id`"),
    renamed("subject show", "subjects get", ""),
    renamed("subject unadopt", "subjects unadopt", ""),
    renamed(
        "task done",
        "tasks done",
        "`<change>#<n>` is the operand `<n>` and `--parent <change>`",
    ),
    renamed("adapter authorize", "adapter-authorize", ""),
    renamed("adapter validate", "adapter-validate", ""),
    renamed("demo init", "demo-init", ""),
    renamed("demo review", "demo-review", ""),
    renamed("ingest plans", "ingest-plans", ""),
    renamed("ingest records", "ingest-records", ""),
    renamed("regime show", "regime-show", ""),
    renamed("skills check", "skills-check", ""),
    renamed("skills doctor", "skills-doctor", ""),
    renamed("skills install", "skills-install", ""),
    option49(
        "--check",
        &["init"],
        "init-check",
        "a mode that changes what the command does is its own operation",
    ),
    option49(
        "--revert",
        &["migrate"],
        "migrate-revert",
        "a mode that changes what the command does is its own operation",
    ),
    option49(
        "--all-scenarios",
        &["evidence add"],
        "evidence add-all",
        "a mode that changes what the command does is its own operation",
    ),
    option49(
        "--from-ci",
        &["evidence add"],
        "evidence add-all",
        "`--from-ci` records the whole suite, which `evidence add-all` does",
    ),
    option49(
        "--full",
        &["artifacts verify"],
        "artifacts verify",
        "it always hashes every blob again",
    ),
    option49(
        "--limit",
        &["search", "retrieve"],
        "--top",
        "the most hits of one answer, which is never paged",
    ),
    option49(
        "--kind",
        &["search"],
        "--node-kind",
        "`--kind` names a record kind",
    ),
    option49("--timeout", &["gate install-hooks"], "--hook-timeout", ""),
    option49(
        "--round",
        &["findings close"],
        "findings close",
        "the finding is one operand, `<change>_<round>_<seq>`",
    ),
    option49(
        "--seq",
        &["findings close"],
        "findings close",
        "the finding is one operand, `<change>_<round>_<seq>`",
    ),
    // ── 0.63: the first remote mode ──
    remote(
        "remote archive",
        NONE,
        "whoever runs the canon server decides what becomes of a repository",
    ),
    remote(
        "remote check",
        "status",
        "it answers from the server, or says why it cannot",
    ),
    remote(
        "remote disable",
        NONE,
        "`canon-server export` gives a repository's folder back for local mode",
    ),
    remote(
        "remote enable",
        NONE,
        "`canon-server import` takes a repository in, and a `remote:` block with `url` and `repository` in canon.yaml points at it",
    ),
    remote(
        "remote exchange",
        "login",
        "CI keeps a token of the server like everyone else",
    ),
    remote(
        "remote get",
        "status",
        "there is no copy; canon.yaml's `remote:` block names the server",
    ),
    remote(
        "remote land",
        NONE,
        "records live on the server and need no landing",
    ),
    remote("remote login", "login", "`--url` is `--server`"),
    remote("remote logout", "logout", "`--url` is `--server`"),
    remote(
        "remote publish",
        NONE,
        "a write is on the server when its command has answered",
    ),
    remote(
        "remote sync",
        "status",
        "there is no copy to sync: every command answers from the server",
    ),
    Row {
        kind: Kind::Option,
        old: "--branch",
        scope: REMOTE_BRANCH,
        new: NONE,
        note: "records belong to no branch of the product repository",
        rule: SERVER,
        since: V63,
        operand: false,
    },
    // ── 0.63: one verb and one spelling ──
    Row {
        kind: Kind::Command,
        old: "workflows show",
        scope: &[],
        new: "workflows get",
        note: "the same operand, options and answer",
        rule: GRAMMAR,
        since: V63,
        operand: false,
    },
    Row {
        kind: Kind::Option,
        old: "-o",
        scope: &["export"],
        new: "--output",
        note: "no option of canon has a short form",
        rule: GRAMMAR,
        since: V63,
        operand: false,
    },
    // ── 0.54: a plan dialect ──
    Row {
        kind: Kind::Value,
        old: PLAN_DIALECT,
        scope: &[
            "ingest-plans --dialect",
            "canon.yaml plans.sources[].dialect",
        ],
        new: NONE,
        note: "keep the directory as history and remove the source",
        rule: "the end of OpenSpec support (canon-0-54-openspec-end)",
        since: V54,
        operand: false,
    },
    // ── 0.71: the options that name a source that is gone ──
    missing_source(
        "--change",
        "--missing-change",
        "it names a change whose record is gone",
    ),
    missing_source(
        "--review",
        "--missing-review",
        "it names a review whose record is gone",
    ),
    // ── 0.51: the progress database's name ──
    Row {
        kind: Kind::File,
        old: canon_model::paths::LEGACY_PROGRESS_DB,
        scope: &[],
        new: canon_model::paths::PROGRESS_DB_FILE,
        note: "`canon migrate` moves it in every work folder, and the `.gitignore` line moves with it",
        rule: "the progress store is named for what it holds (canon-0-51-remote-mode)",
        since: V51,
        operand: false,
    },
    // ── 0.38: the harness list is a repeatable option ──
    Row {
        kind: Kind::Option,
        old: "--providers",
        scope: HARNESS_COMMANDS,
        new: "--harness",
        note: "once for each name; `--no-harness` for none",
        rule: "a list is a repeatable option",
        since: V38,
        operand: false,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_names_what_replaces_it() {
        for row in ROWS {
            assert!(!row.old.is_empty() && !row.new.is_empty(), "{row:?}");
            assert_eq!(
                matches!(row.kind, Kind::Option | Kind::Value),
                !row.scope.is_empty(),
                "an option or value row names where it applied, a command row none: {row:?}"
            );
            assert!(row.old != row.new || row.kind == Kind::Option, "{row:?}");
        }
    }

    #[test]
    fn no_row_is_listed_twice() {
        for (i, a) in ROWS.iter().enumerate() {
            for b in &ROWS[i + 1..] {
                let overlap = a.kind == b.kind
                    && a.old == b.old
                    && (a.kind != Kind::Option || a.scope.iter().any(|s| b.scope.contains(s)));
                assert!(!overlap, "{a:?} and {b:?} remove the same spelling");
            }
        }
    }
}
