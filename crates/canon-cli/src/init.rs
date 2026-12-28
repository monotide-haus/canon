//! `canon init [--repo <dir>] [--no-agents-md] [--policy <level> |
//! --no-policy]` + `canon init-check [--repo <dir>]` (s19
//! `canon-init-scaffold` spec, 0.14 D2): scaffolds a fresh, WORKING
//! `canon.yaml` skeleton (design D8/D9) at `<repo>/canon.yaml`, plus what
//! a repo needs to start the working loop: a starter `.canon/policy.yaml`
//! a human approves, at the level `--policy` names
//! ([`crate::policy_level`], 0.16 D3; `strict` by default), the
//! commented `plans:` examples (canon's own changes live in
//! `.canon/changes/`, read with no entry; `plans.sources` lists only
//! external plans canon reads, 0.17 D2), and a
//! canon block in `AGENTS.md` between `<!-- canon:begin -->`/`<!-- canon:end -->`.
//! It never overwrites an existing `canon.yaml` or `policy.yaml`; a
//! second `init` on a repo that already has `canon.yaml` only refreshes
//! the `AGENTS.md` block. With `--check` it READ-ONLY validates an
//! EXISTING `canon.yaml` by chaining the loaders the other commands
//! use: [`StorageConfig::from_yaml`] (the one a command that opens a
//! record store reads `storage:` with), [`crate::inventory::load_spec_roots`] and
//! [`crate::plans::load_plan_sources_from_config`] (design D7). This
//! module reimplements NONE of their validation logic -- it only
//! chains them and formats one PASS/FAIL/"not configured" line per
//! section, never stopping at the first failure (mirroring `canon
//! fmt --check`'s own "report everything" convention).
//!
//! # Harness choice (0.17 D5)
//! A fresh `init` also picks the harnesses the canon skill is installed
//! for ([`SkillsChoice`]): `--harness` (once per name) or `--no-harness` answers; otherwise it takes the
//! detected ones (`.claude`, `.codex`, `.omp`, `.pi` directories), on a
//! terminal as well as off one: `init` never asks (spec 5.5, 0.35). The
//! answer is written as `canon.yaml` `skills.providers` and the
//! skill is installed (the stub written from the text built into the
//! binary, with no `canon/skills` tree in the repo), as `canon skills-install`
//! does. With no flag and nothing detected, it
//! records nothing, installs nothing and says how to choose.
//! `--check` validates `skills:` through
//! [`crate::skills::configured_providers`].
//!
//! # `<repo>` is used literally, never an ancestor walk
//! Every other subcommand's `--repo` resolves through
//! `crate::context::resolve_repo_root`'s nearest-ancestor-`canon.yaml`
//! walk -- appropriate for a command operating INSIDE an already-
//! configured repo. `canon init`'s whole job is bootstrapping the
//! FIRST `canon.yaml`, so walking up to find some OTHER ancestor's
//! existing config would resolve to the wrong place entirely (and
//! could spuriously refuse-as-already-exists against a config this
//! invocation never intended to touch); `<repo>/canon.yaml` (spec.md's
//! own literal join) is used exactly as given, default `.` meaning cwd.

use std::borrow::Cow;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::storage::{Attachments, StorageConfig, StorageError, PROGRESS_DB};
use canon_store::tier::{Tier, TierQuery};

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::policy_level::{starter_policy, PolicyLevel};
use crate::skills::{self, Provider};

/// The lines [`scaffold_gitignore`] ensures are present in
/// `<repo>/.gitignore`, each under its own comment: one glob covering
/// the work tree's sqlite file AND its WAL/SHM sidecars
/// (`.canon/progress.db-wal`/`.canon/progress.db-shm` -- sqlite's own
/// WAL-journal-mode naming convention), since all three share the
/// `.canon/progress.db` prefix; the read-access audit directory `canon
/// query`/`export`/`purge` append to (#8), which is local operator
/// state and would otherwise show up as untracked after the first
/// query; the derived scenario index, which every reader rebuilds
/// from the `.feature` files when stale (0.16 D2), so committing it
/// would only commit churn; and the lock files that serialize those
/// rebuilds and artifact-store writes, which are local process state;
/// and the derived directories `canon dashboard`/`canon report`
/// write (the regenerated snapshot, the learn scratch area), which
/// would otherwise be untracked after the
/// first run (#105, #107); and the archive of superseded scenario index
/// versions, which every rewrite of the derived index fills.
const GITIGNORE_LINES: [(&str, &str); 13] = [
    ("# canon's sqlite file for task/run -- db file + WAL/SHM sidecars.", paths::PROGRESS_DB_GITIGNORE),
    ("# canon's read-access audit log (canon query/export/purge) -- local, never committed.", paths::AUDIT_GITIGNORE),
    ("# canon's scenario index -- derived from the .feature files, rebuilt by every reader.", paths::SCENARIO_INDEX_GITIGNORE),
    ("# the archive of superseded scenario index versions -- derived like the index, never committed.", paths::SCENARIO_ARCHIVE_GITIGNORE),
    ("# the lock that serializes scenario index rebuilds -- local process state.", paths::SCENARIO_INDEX_LOCK_FILE),
    ("# the lock that serializes artifact store writes -- local process state.", paths::ARTIFACT_STORE_LOCK_FILE),
    ("# the lock a committed destructive command and every writer of what its plan reads hold -- local process state.", paths::REPO_WRITE_LOCK_FILE),
    ("# the snapshot `canon dashboard` and `canon report snapshot` regenerate -- derived, never committed.", paths::DASHBOARD_SNAPSHOT_GITIGNORE),
    ("# canon's learn scratch area -- rebuildable, never committed.", paths::LEARN_GITIGNORE),
    ("# the copies `canon migrate` keeps so `--revert` can restore them -- local, never committed.", paths::MIGRATE_BACKUP_GITIGNORE),
    ("# canon's crash-safe migration journal and pre-migration backups -- local, never committed.", paths::MIGRATE_GITIGNORE),
    ("# the index `canon search` and `canon trace` build from the records -- derived, rebuilt when stale, never committed.", paths::INDEX_GITIGNORE),
    ("# the database of the works: who holds one and the drafts -- local, never committed.", paths::WORKS_DB_GITIGNORE),
];

/// The `storage:` block `canon init` writes and `canon migrate` writes where the removed placement keys were: the one setting of where
/// records live (their places are fixed), at its defaults.
pub(crate) const STORAGE_BLOCK: &str = "storage:\n  mode: local\n  attachments: git\n";

/// D8/D9's skeleton `canon.yaml` body: the [`STORAGE_BLOCK`], one working
/// `specs.roots[]` entry at [`paths::SPECS_DIR`] (D9: a present `specs:` section
/// requires at least one root, so this ships real rather than empty;
/// 0.17 D1 keeps it inside `.canon/`), and one
/// `plans:` section that configures no source (0.17 D2): `canon changes
/// create` writes canon's own changes under
/// [`canon_model::paths::CHANGES_DIR`], which every plan reader reads
/// with no entry, so `plans.sources` lists only external plans canon
/// reads, shown as a commented superpowers example.
fn skeleton_yaml() -> String {
    let mut out = String::new();
    out.push_str("# canon.yaml -- scaffolded by `canon init` (s19 canon-init-scaffold).\n");
    out.push_str("# Where records live is fixed: task and run in this work tree's\n");
    out.push_str(&format!(
        "# `{}` (never committed), every other kind in `{}/`.\n",
        paths::PROGRESS_DB_FILE,
        paths::LEDGER_DIR
    ));
    out.push_str("# `attachments` is how the evidence bytes under `.canon/artifacts` go\n");
    out.push_str("# into git: `git` (plain files) or `lfs` (git's LFS filter).\n");
    out.push_str(STORAGE_BLOCK);
    out.push_str("specs:\n");
    out.push_str("  # The .feature corpus: <root>/kind=feature/area=<area>/<surface>.feature.\n");
    out.push_str("  roots:\n");
    out.push_str("    - id: root\n");
    out.push_str(&format!("      root: {}\n", paths::SPECS_DIR));
    out.push_str("plans:\n");
    out.push_str("  # canon's own changes live in .canon/changes/<slug>/ (`canon changes\n");
    out.push_str("  # create` writes brief.md there); every reader reads them\n");
    out.push_str("  # with no entry here. `sources` lists external plans you prepare,\n");
    out.push_str("  # which canon only reads and never writes into.\n");
    out.push_str("  # Their briefs and approvals live in .canon/changes/<change>/brief.md.\n");
    out.push_str("  #   - dialect: superpowers   # writing-plans documents\n");
    out.push_str("  #     root: docs/superpowers/plans\n");
    out.push_str("  sources: []\n");
    out.push_str("write:\n");
    out.push_str("  # Staged writes (`canon evidence add`, `canon findings create|close`,\n");
    out.push_str("  # `canon divergences add`) promote in the same run. `manual` keeps\n");
    out.push_str("  # them staged until `canon gate promote`; `--no-promote` keeps one.\n");
    out.push_str("  promote: auto\n");
    out.push_str("# approval:\n");
    out.push_str("#   # An agent may record the answer a human gave in the conversation for\n");
    out.push_str(
        "#   # `canon briefs approve`, `canon policy approve`, `canon divergences accept`\n",
    );
    out.push_str("#   # and a `canon migrate --commit` that re-binds approvals, with\n");
    out.push_str(
        "#   # `--relayed-via <tool>`; the record says it was relayed. `deny` refuses that\n",
    );
    out.push_str("#   # (ACTOR_DENIED): the human runs those calls themselves. Default: allow.\n");
    out.push_str("#   relay: allow\n");
    out
}

/// The [`GITIGNORE_LINES`] entries `<repo>/.gitignore` lacks, as
/// `(comment, line)`, in order. A missing or unreadable file lacks all. A repository on a canon server lacks none: canon writes
/// no record there. Where the file leaves the whole ledger out and names the kinds it keeps, those of the works and of the lines about items are two more,
/// and that of the lines about directives where there are any: `canon directives mark` asks for it before it writes the first.
pub(crate) fn missing_gitignore_lines(repo: &Path) -> Vec<(&'static str, &'static str)> {
    if crate::remote::address::points(repo) {
        return Vec::new();
    }
    let existing = fs::read_to_string(repo.join(".gitignore")).unwrap_or_default();
    let has = |line: &str| existing.lines().any(|have| have.trim() == line);
    let kept = [
        (
            "# the events of the works -- records, always committed.",
            paths::WORK_EVENTS_KEPT,
        ),
        (
            "# the lines about items -- records, always committed.",
            paths::ITEM_EVENTS_KEPT,
        ),
        (
            "# the lines about directives -- records, always committed.",
            paths::DIRECTIVE_EVENTS_KEPT,
        ),
    ];
    let directives = repo.join(paths::LEDGER_DIR).join("kind=directive_event");
    let kept = kept.into_iter().filter(|(_, line)| {
        has(paths::LEDGER_IGNORED) && (*line != paths::DIRECTIVE_EVENTS_KEPT || directives.exists())
    });
    GITIGNORE_LINES
        .iter()
        .copied()
        .chain(kept)
        .filter(|(_, line)| !has(line))
        .collect()
}

/// What `canon skills-doctor` and `canon init-check` say when
/// `<repo>/.gitignore` lacks managed lines (#105, #107): the lines, and
/// the command that adds them. `None` when none is missing, and when
/// the directory is neither a git checkout nor carries a `.gitignore`
/// (nothing there for git to show as untracked).
pub(crate) fn gitignore_gap(repo: &Path) -> Option<String> {
    if !repo.join(".git").exists() && !repo.join(".gitignore").exists() {
        return None;
    }
    let (kept, local): (Vec<&str>, Vec<&str>) = missing_gitignore_lines(repo)
        .into_iter()
        .map(|(_, line)| line)
        .partition(|line| {
            [
                paths::WORK_EVENTS_KEPT,
                paths::ITEM_EVENTS_KEPT,
                paths::DIRECTIVE_EVENTS_KEPT,
            ]
            .contains(line)
        });
    let mut gaps = Vec::new();
    if !local.is_empty() {
        gaps.push(format!(
            "{}, which canon writes and git would show as untracked",
            local.join(", ")
        ));
    }
    if !kept.is_empty() {
        gaps.push(format!(
            "{}, so git ignores the works or the lines about items or directives",
            kept.join(", ")
        ));
    }
    (!gaps.is_empty()).then(|| {
        format!(
            "`.gitignore` lacks {}; fix: `canon migrate`",
            gaps.join("; and ")
        )
    })
}

/// What `canon search` and `canon trace` warn when `<repo>/.gitignore` lacks the line of the search index
/// directory: until `canon init` adds it, only the `.gitignore` the first index build writes inside
/// `.canon/index` keeps the index out of git. `None` when the line is there, and outside a git checkout
/// with no `.gitignore`.
pub(crate) fn index_ignore_gap(repo: &Path) -> Option<String> {
    if !repo.join(".git").exists() && !repo.join(".gitignore").exists() {
        return None;
    }
    missing_gitignore_lines(repo).iter().any(|(_, line)| *line == paths::INDEX_GITIGNORE).then(|| format!("`.gitignore` lacks `{}`, the search index directory; run `canon init` to add it (until then `{}/.gitignore` keeps the index out of git)", paths::INDEX_GITIGNORE, paths::INDEX_DIR))
}

/// Ensures every [`GITIGNORE_LINES`] entry is present in
/// `<repo>/.gitignore` -- appends each missing one under its comment (or
/// under the comment the file kept without it; never a second copy of a
/// comment), creating the file if absent, so a `.gitignore` a prior `canon init`
/// (or the repo's own `git init`) already wrote is never duplicated.
/// `.gitignore` commonly PRE-EXISTS a `canon init` invocation (e.g. a
/// `git init`-then-`canon init` sequence), and a repo initialized by an
/// older canon lacks the lines added since (#35), so this appends rather
/// than mirroring `canon.yaml`'s create-fails-if-exists refusal: a fresh
/// `canon init`, a re-run on an existing repo and `canon migrate` all
/// call it. Returns the lines it added.
pub(crate) fn scaffold_gitignore(repo: &Path) -> std::io::Result<Vec<&'static str>> {
    let path = repo.join(".gitignore");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let missing = missing_gitignore_lines(repo);
    if missing.is_empty() {
        return Ok(Vec::new());
    }
    // A managed comment the file kept without its line gets the line
    // directly under it; a comment is never written twice. Every other
    // byte of the file is kept as it was.
    let mut segments: Vec<String> = existing.split_inclusive('\n').map(str::to_string).collect();
    let mut appended = String::new();
    for (comment, line) in &missing {
        match segments.iter().position(|have| have.trim() == *comment) {
            Some(at) => {
                if !segments[at].ends_with('\n') {
                    segments[at].push('\n');
                }
                segments.insert(at + 1, format!("{line}\n"));
            }
            None => appended.push_str(&format!("{comment}\n{line}\n")),
        }
    }
    let mut text: String = segments.concat();
    if !appended.is_empty() && !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&appended);
    fs::write(&path, text)?;
    Ok(missing.into_iter().map(|(_, line)| line).collect())
}

/// Whether `.canon/.gitattributes` lacks the line that keeps git's hands off the evidence files. A repository on a canon server
/// lacks none: canon writes no record there.
pub(crate) fn lacks_record_attributes(repo: &Path) -> std::io::Result<bool> {
    Ok(!crate::remote::address::points(repo)
        && canon_store::evidence_files::missing_attributes(repo)?.is_some())
}

/// Write that line; whether it was missing.
pub(crate) fn ensure_record_attributes(repo: &Path) -> std::io::Result<bool> {
    Ok(lacks_record_attributes(repo)? && canon_store::evidence_files::ensure_attributes(repo)?)
}

/// [`scaffold_gitignore`], or under `--dry-run` only the lines it would add.
fn gitignore_step(repo: &Path, dry_run: bool) -> std::io::Result<Vec<&'static str>> {
    if dry_run {
        return Ok(missing_gitignore_lines(repo)
            .into_iter()
            .map(|(_, line)| line)
            .collect());
    }
    let added = scaffold_gitignore(repo)?;
    // The repository write lock's file is made with the `.gitignore` line that names it, so a repository set up by this canon is
    // locked from its first call without a refused call ever having to make it (`write_lock`).
    if !crate::remote::address::points(repo) {
        let _ = crate::write_lock::create_file(repo);
    }
    Ok(added)
}

/// Opening marker of the canon block `init` owns in `AGENTS.md`.
pub(crate) const AGENTS_BEGIN: &str = "<!-- canon:begin -->";
/// Closing marker of the canon block `init` owns in `AGENTS.md`.
pub(crate) const AGENTS_END: &str = "<!-- canon:end -->";

/// The canon block, markers included, no trailing newline (0.14 D2):
/// harness-neutral, short, and pointing at `canon status` and the skill
/// for everything else. It is written as Markdown formatters leave it
/// (Prettier, oxfmt), so their check passes on the file `init` wrote.
pub const AGENTS_BLOCK: &str = "\
<!-- canon:begin -->

## Canon

Features in this repo are managed with canon. Start with `canon status`,
and run `canon skills get canon` for the full guide before you change a
feature.

Your role guide's Commands block lists every argument of every operation the role uses; run `canon schema <operation> --json` only for an operation it does not list, or after an `INPUT_INVALID` refusal. Pass
`--json` and read `error.code` and `error.hint` when a command fails.

Roles: if you were spawned as one (planner, implementer, reviewer, orchestrator), set `CANON_ROLE` (or pass `--as`) and run `canon skills get role-<role>` for what the role does; with no role, follow `canon status`.

Before you start something, look whether it exists or somebody has it: `canon works search <word>`, then `canon works open <item>` (`canon skills get canon-works`).

The loop:

1. Brief: for a new subject or a scope change, write the PRD brief in the change's `.canon/changes/<slug>/brief.md` (intent, outcome, user flow `F1`, `F2`, …, step detail, acceptance, questions and assumptions, out of scope), in the `language:` of `canon.yaml` (unset: the request's language, with \"which language?\" in the questions). Run `canon briefs check` until it has no blockers, then show it to the human in that language with `canon briefs get <slug> --body` (their own view, never retyped) and ask with the harness question tool (`ask` in omp, `AskUserQuestion` in Claude Code, otherwise in the chat): build and attest nothing for that scope until the human answers. The approval is never assumed, even when the human said they cannot answer until you show it. Only an explicit approval counts; a question or a condition is a revision request, and no answer records nothing. One human answer approves the brief, and with the first one the policy (a policy changed since its approval takes `canon policy approve`); record it in one call: `canon briefs approve <slug> --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or the human runs the call themselves, or approves on `canon dashboard`); never unset your role (`env -u CANON_ROLE`, no `--as`) to run it yourself. Never approve without a human answer. The one exception is a repository whose `.canon/policy.yaml` holds a `delegation:` grant for your role: once another session's independent `canon reviews brief` of the brief as it stands now ended in `approve` and no `blocker` finding is open, approve with `canon briefs approve <slug> --delegated`; a reviewer records its P0 and P1 findings as `blocker`. Where the grant says `requires: approver-reading`, no plan review is needed: a session of the granted role that wrote no version of the brief reads it and approves with `canon briefs approve <slug> --delegated --note \"<its own words>\"`. An approval holds until its change ends: an edit after it is a warning, and only a changed user flow, out of scope or kind of a brief a person approved, or a risk added to `touches` that the delegation keeps for a person, needs a new answer.
2. Subject: `canon subjects create`, then `canon changes create` for the change (`--change-kind chore` for a refactor, dependency, build, CI or infra change that alters no behavior: short brief, no scenarios, the suite run again with `canon evidence add-all`, then one change-level review with `canon reviews change <slug>`; behavior-changing work is never a chore); it writes the brief skeleton `.canon/changes/<slug>/brief.md`. A change from an external plan (a superpowers plan document) gets its brief there too: a `brief.md` whose `Source: <path>` line points at the plan; canon never edits the plan.
3. Scenarios: `canon scenarios create --flow <F-id>`, one per behavior of a flow step, failure paths included (`--case failure`).
4. Units: split the work; one actor id and session per unit.
5. Implement: tests named by scenario id.
6. Evidence: `canon evidence add` (it promotes itself under `write: { promote: auto }`; only under `write.promote: manual` run `canon gate promote` after it).
7. Independent review: a different session (a separate process with its own session id, never this session under another label; without a subagent tool, start one), one that can run the checks it signs off, records `canon reviews scenario` (or `canon reviews change` for a chore) and `canon findings create`, on every change; a reviewer that cannot run the tests says so and does not sign off.
8. Transition: `canon subjects move`, with `canon gate check` clean; move to `shipped` yourself once its guard passes, unless the brief says the human ships. The ship guard and `canon evidence add` refuse while the brief is unapproved or an edit of it needs a new answer, and shipping also needs every flow step covered by a scenario with a failure case; they are backstops, the stop is at step 1.

Done when `canon gate check` exits 0 and `canon status` names no next step for the subject (`canon subjects get <id>` reads where it stands).

Inside an approved scope, never stop for a human: fixes, follow-ups and review rounds stay in the approved change, never `canon changes create` (a new change is a new scope), and go straight to scenario, implement, evidence and review; a corrected brief keeps its approval, and only a follow-up that adds or changes a flow step of a brief a person approved needs a new answer. `tasks.md` is an optional work note nothing gates on. When no human can answer one of the brief's questions, write your assumption into the brief and proceed on it; that covers the brief's questions and work inside an approved scope, never the approval. `.canon/policy.yaml` is what the gate grades against.
<!-- canon:end -->";

/// What [`AGENTS_BLOCK`] says of files a repository on a canon server does not have, and what is true there.
const ON_A_SERVER: [(&str, &str); 2] = [
    (
        "write the PRD brief in the change's `.canon/changes/<slug>/brief.md`",
        "write the PRD brief as the text `.canon~changes~<slug>~brief.md` on the server (`canon texts put`)",
    ),
    (
        "it writes the brief skeleton `.canon/changes/<slug>/brief.md`",
        "it writes the brief skeleton, the text `.canon~changes~<slug>~brief.md` on the server",
    ),
];

/// The canon block of `repo`: [`AGENTS_BLOCK`], and where `canon.yaml` points to a canon server also what the storage guide
/// says about working there.
pub(crate) fn agents_block(repo: &Path) -> Cow<'static, str> {
    if !crate::remote::address::points(repo) {
        return Cow::Borrowed(AGENTS_BLOCK);
    }
    let block = ON_A_SERVER
        .iter()
        .fold(AGENTS_BLOCK.to_string(), |block, (here, there)| {
            block.replacen(here, there, 1)
        });
    let section = format!(
        "### On a canon server\n\n{}\n\n### The loop\n",
        crate::guide::on_a_server()
    );
    Cow::Owned(block.replacen("The loop:\n", &section, 1))
}

/// The byte span `[start, end)` of every standalone `marker` line (the
/// line's trimmed text is exactly the marker) outside fenced code
/// blocks, with `end` before the line's newline. `Err` when the text
/// ends inside an unclosed fence: a block appended there would land in
/// the fence and never be found again.
pub(crate) fn marker_lines(text: &str) -> Result<(MarkerSpans, MarkerSpans), String> {
    let (mut begins, mut ends) = (Vec::new(), Vec::new());
    let mut open_fence: Option<(char, usize)> = None;
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        let span = (offset, offset + line.len());
        offset += raw.len();
        match (open_fence, canon_ingest::markdown::fence_of(line)) {
            (None, Some((ch, run, _))) => open_fence = Some((ch, run)),
            (Some((open_ch, open_run)), Some((ch, run, true)))
                if ch == open_ch && run >= open_run =>
            {
                open_fence = None;
            }
            (Some(_), _) => {}
            (None, None) if line.trim() == AGENTS_BEGIN => begins.push(span),
            (None, None) if line.trim() == AGENTS_END => ends.push(span),
            (None, None) => {}
        }
    }
    if open_fence.is_some() {
        return Err("AGENTS.md ends inside an unclosed code fence; close it and rerun".to_string());
    }
    Ok((begins, ends))
}

type MarkerSpans = Vec<(usize, usize)>;

/// `AGENTS.md`'s content with the canon block `block` ([`agents_block`]) merged in. `existing` is
/// the current file (`None` when absent). Only standalone marker lines
/// outside fenced code blocks count as markers, so a file that quotes
/// them in a code sample is not mistaken for one canon owns. With no
/// markers the block is appended after a blank line; with exactly one
/// begin line followed by exactly one end line, that span is replaced
/// in place. Any other arrangement (a duplicate or unmatched marker, an
/// end before the begin, a trailing unclosed fence) is refused rather
/// than guessed at, before anything is written. Bytes outside the
/// markers are never changed, and merging the result again is a
/// byte-identical no-op.
pub(crate) fn merge_agents_md(existing: Option<&str>, block: &str) -> Result<String, String> {
    let Some(text) = existing else {
        return Ok(format!("{block}\n"));
    };
    match marker_lines(text)? {
        (begins, ends) if begins.is_empty() && ends.is_empty() => {
            let mut out = text.to_string();
            if !out.is_empty() {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
            }
            out.push_str(block);
            out.push('\n');
            Ok(out)
        }
        (begins, ends) if begins.len() == 1 && ends.len() == 1 && begins[0].1 <= ends[0].0 => {
            Ok(format!("{}{block}{}", &text[..begins[0].0], &text[ends[0].1..]))
        }
        (begins, ends) => Err(format!(
            "AGENTS.md must hold exactly one `{AGENTS_BEGIN}` line followed by one `{AGENTS_END}` line outside code fences (found {} begin, {} end); fix the markers by hand and rerun",
            begins.len(),
            ends.len()
        )),
    }
}

/// What a `canon init` run did, step by step: each step is said in human
/// form (stdout, or stderr under `--json`) and kept as `{ "step", "detail" }`
/// for the JSON `data.steps`.
struct InitLog {
    json: bool,
    /// `--dry-run`: every step is a preview and the document says so.
    dry_run: bool,
    /// Whether [`InitLog::finish`] prints the JSON document; `canon demo-init`
    /// runs `init` inside its own command and prints one of its own.
    emit_data: bool,
    steps: Vec<InitStep>,
    /// Whether any step wrote (or, under `--dry-run`, would write) something; a run
    /// that did not found the repo already set up and reports `meta.unchanged`.
    wrote: bool,
}

impl InitLog {
    /// The command a refusal is reported under: `init`, or `demo-init` when it runs inside that command.
    fn command(&self) -> &'static str {
        if self.emit_data {
            "canon init"
        } else {
            "canon demo-init"
        }
    }

    fn new(json: bool, dry_run: bool, emit_data: bool) -> Self {
        Self {
            json,
            dry_run,
            emit_data,
            steps: Vec::new(),
            wrote: false,
        }
    }

    fn step(&mut self, step: &str, detail: impl Into<String>, line: String) {
        crate::say!(self.json, "{line}");
        self.steps.push(InitStep {
            step: step.to_string(),
            detail: detail.into(),
        });
    }

    fn finish(self, repo: &Path) -> u8 {
        if self.emit_data {
            if !self.wrote {
                crate::json_out::mark_unchanged();
            }
            crate::next::finish(
                repo,
                "init",
                &crate::next::Scope::Repo,
                false,
                self.json,
                &InitReport {
                    dry_run: self.dry_run,
                    steps: self.steps,
                },
            );
        }
        0
    }
}

/// One step `canon init` took.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InitStep {
    pub step: String,
    pub detail: String,
}

/// `canon init`'s report (`InitReport`): what it did, step by step.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InitReport {
    /// True when `--dry-run` previewed the run without writing.
    pub dry_run: bool,
    pub steps: Vec<InitStep>,
}

impl crate::json_out::Report for InitReport {}

/// One `canon.yaml` section `init-check` examined.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InitCheckSection {
    pub section: String,
    /// `pass`, `fail`, `warn` or `not-configured`.
    pub status: String,
    pub detail: String,
}

/// `canon init-check`'s report (`InitCheckReport`).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InitCheckReport {
    pub ok: bool,
    pub sections: Vec<InitCheckSection>,
}

impl crate::json_out::Report for InitCheckReport {
    /// 2.0 (0.51): the progress section is `progress-store`.
    const SCHEMA_VERSION: &'static str = "2.0";
}

/// What `canon init` writes besides `canon.yaml` (the opt-out flags).
#[derive(Debug, Clone)]
pub struct InitOptions {
    /// Write or refresh the canon block in `AGENTS.md`.
    pub agents_md: bool,
    /// The level of the starter `.canon/policy.yaml` to write; `None`
    /// writes none.
    pub policy: Option<PolicyLevel>,
    /// How a fresh `init` picks the harnesses to install the canon skill
    /// for (0.17 D5).
    pub skills: SkillsChoice,
    /// `--language <tag>` (0.19 D6): recorded as `canon.yaml`'s
    /// `language:`, the language briefs are written in. `None` records
    /// nothing (an unset language reads as `en`).
    pub language: Option<String>,
    /// `--dry-run`: run every check, write nothing, report what would be
    /// written or refreshed.
    pub dry_run: bool,
}

/// How a fresh `canon init` picks the harnesses (0.17 D5; since 0.35 it never asks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillsChoice {
    /// Neither `--harness` nor `--no-harness`: the detected harnesses.
    Detected,
    /// `--harness <name>` for each name, or `--no-harness`: this list (empty for none), sorted, without duplicates.
    Providers(Vec<Provider>),
    /// Record and install nothing (`canon demo-init`).
    Skip,
}

/// The harnesses a fresh `init` installs for, and whether the choice is
/// recorded as `skills.providers` (an answer, or a detection that found
/// something; nothing detected without an answer records nothing).
struct InitSkills {
    providers: Vec<Provider>,
    recorded: bool,
}

/// Resolves [`InitOptions::skills`] for a fresh `init` in `repo`. Nothing
/// is asked: without `--harness` or `--no-harness` the detected harnesses are the choice,
/// on a terminal and off one (spec 5.5: a tool never prompts).
fn choose_skills(repo: &Path, choice: &SkillsChoice) -> Option<InitSkills> {
    match choice {
        SkillsChoice::Skip => None,
        SkillsChoice::Providers(providers) => Some(InitSkills {
            providers: providers.clone(),
            recorded: true,
        }),
        SkillsChoice::Detected => {
            let detected = skills::detected_providers(repo);
            let recorded = !detected.is_empty();
            Some(InitSkills {
                providers: detected,
                recorded,
            })
        }
    }
}

/// The `skills:` section appended to the skeleton: the recorded choice,
/// or a commented example when nothing is recorded.
fn skills_section(skills: Option<&InitSkills>) -> String {
    let mut out = String::from(skills::SKILLS_CONFIG_COMMENT);
    match skills {
        Some(chosen) if chosen.recorded => {
            out.push_str(&skills::skills_config_block(&chosen.providers));
        }
        _ => out.push_str("# skills:\n#   providers: [claude, codex]\n"),
    }
    out
}

/// The `language:` line appended to the skeleton (0.19 D6): the recorded
/// tag, or a commented example when none is given.
fn language_section(language: Option<&crate::language::Language>) -> String {
    let mut out = String::from("# The language briefs are written in: templates and prose rules ship for\n# `en` and `ko`; any other tag gets `en` headings and the structure rules.\n");
    match language {
        Some(language) => out.push_str(&format!("language: {}\n", language.tag)),
        None => out.push_str("# language: en\n"),
    }
    out
}

/// Installs the canon skill for the chosen harnesses through
/// [`skills::install_canonical`] (which follows the `skills.providers`
/// just written), and prints what happened. `Err` carries the exit code.
fn install_chosen_skills(
    repo: &Path,
    canon_yaml_path: &Path,
    chosen: &InitSkills,
    dry_run: bool,
    log: &mut InitLog,
) -> Result<(), u8> {
    if chosen.providers.is_empty() {
        if chosen.recorded {
            log.step(
                "skills-none",
                "skills.providers is []",
                format!(
                    "canon init: skills.providers is [] — no canon skill installed; {}",
                    skills::CHOOSE_PROVIDERS
                ),
            );
        } else {
            log.step("skills-none", "no harness detected", format!("canon init: no harness detected (no .claude, .codex, .omp or .pi directory), so no canon skill is installed; {}", skills::CHOOSE_PROVIDERS));
        }
        return Ok(());
    }
    let source = skills::resolve_source(None);
    // A preview has not written `skills.providers` yet, so it names the choice.
    match skills::install_canonical(
        source.as_deref(),
        repo,
        dry_run.then_some(chosen.providers.as_slice()),
        dry_run,
    ) {
        Ok(report) => {
            let dirs = report
                .roots
                .iter()
                .map(|provider| {
                    skills::provider_bundle_root(repo, *provider)
                        .display()
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(", ");
            let verb = if dry_run {
                "would install"
            } else {
                "installed"
            };
            log.wrote |= report.changed || report.config_written.is_some();
            log.step(
                "skills-installed",
                dirs.clone(),
                format!(
                    "canon init: {verb} the canon skill for {} ({dirs})",
                    skills::provider_names(&report.providers)
                ),
            );
            Ok(())
        }
        Err(e) => {
            Err(skill_install_error(&e, canon_yaml_path, chosen, dry_run)
                .emit(log.command(), log.json))
        }
    }
}

/// What a failed skill install of a fresh `init` is. `canon skills-install` says of the same error a refusal before its work
/// (`SKILLS_SOURCE_NOT_FOUND`: the skill source, `CONFIG_INVALID`: the `skills:` section; `SKILLS_TARGET_INVALID`: a link on the
/// way to the projection canon does not accept; `WRITE_DENIED` or `WRITE_INVALID`: a target that cannot be written) or a failure
/// (`SKILLS_FAILED`), and `init` says the same with what its step order changes (spec 8.3, 8.3.2): by this step the run has
/// written `canon.yaml` and the files beside it, so nothing can be an exit 2 any more.
/// - the refusal of an argument or of the layout (`SKILLS_SOURCE_NOT_FOUND`, `CONFIG_INVALID`, `SKILLS_TARGET_INVALID`) is
///   `INIT_INCOMPLETE` with that code as its reason;
/// - a target that cannot be written is the I/O category's code for the work, `WRITE_FAILED`, which keeps its name;
/// - any other failure is `SKILLS_FAILED`.
///
/// `meta.next` leads with the command that reads what `init` wrote. A preview (`--dry-run`) wrote nothing, so there a
/// refusal stays what it is, exit 2 with its own code.
fn skill_install_error(
    error: &skills::SkillsError,
    canon_yaml_path: &Path,
    chosen: &InitSkills,
    dry_run: bool,
) -> CliError {
    let said = crate::run::skills::skills_error(error);
    if dry_run {
        let hint = format!("fix what the message names (the override {} must name a directory with a SKILL.src.md, or be unset), then run the command again", skills::CANONICAL_SOURCE_ENV);
        return match said.code() {
            "CONFIG_INVALID" => crate::cli_error::refused("CONFIG_INVALID", error.to_string())
                .reason("SKILLS")
                .hint(atip::Hint::text(hint)),
            code @ ("SKILLS_SOURCE_NOT_FOUND" | "WRITE_DENIED" | "WRITE_INVALID") => {
                crate::cli_error::refused(code, error.to_string()).hint(atip::Hint::text(hint))
            }
            "SKILLS_TARGET_INVALID" => said,
            _ => crate::cli_error::failed("SKILLS_FAILED", error.to_string())
                .hint(atip::Hint::text(hint)),
        };
    }
    let said = said.code();
    let message =
        format!(
        "wrote `skills: {{ providers: [{}] }}` to {} but did not install the canon skill: {error}",
        chosen.providers.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", "),
        canon_yaml_path.display()
    );
    crate::json_out::prepend_next(crate::status::NextStep {
        command: "canon status --json".into(),
        why: "read what `canon init` already wrote (canon.yaml, .gitignore, the starter policy, the AGENTS.md block) before running anything again".into(),
        actor: crate::status::StepActor::Agent,
        role: Some(crate::role::Role::Orchestrator),
    });
    crate::json_out::prepend_next(crate::status::NextStep {
        command: "canon skills-install --json".into(),
        why: "install the canon skill once its cause is fixed; it follows skills.providers in canon.yaml".into(),
        actor: crate::status::StepActor::Agent,
        role: Some(crate::role::Role::Orchestrator),
    });
    let hint = format!("read what init wrote with `canon status`, fix what the message names (the override {} must name a directory with a SKILL.src.md, or be unset; the skill directories must be writable), then run `canon skills-install`; it follows skills.providers", skills::CANONICAL_SOURCE_ENV);
    match said {
        "CONFIG_INVALID" | "SKILLS_SOURCE_NOT_FOUND" | "SKILLS_TARGET_INVALID" => {
            crate::cli_error::failed("INIT_INCOMPLETE", message)
                .hint(atip::Hint::text(hint))
                .reason(said)
        }
        "WRITE_DENIED" | "WRITE_INVALID" => {
            crate::cli_error::failed("WRITE_FAILED", message).hint(atip::Hint::text(hint))
        }
        _ => crate::cli_error::failed("SKILLS_FAILED", message).hint(atip::Hint::text(hint)),
    }
}

/// Write `merged` to `AGENTS.md` unless it already holds exactly those
/// bytes, and print what happened.
fn write_agents_md(
    path: &Path,
    existing: Option<&str>,
    merged: &str,
    dry_run: bool,
    log: &mut InitLog,
) -> std::io::Result<()> {
    if existing == Some(merged) {
        log.step(
            "agents-md-current",
            path.display().to_string(),
            format!(
                "canon init: the canon block in {} is already current",
                path.display()
            ),
        );
        return Ok(());
    }
    if !dry_run {
        fs::write(path, merged)?;
    }
    let verb = match (existing.is_some(), dry_run) {
        (true, false) => "refreshed",
        (false, false) => "wrote",
        (true, true) => "would refresh",
        (false, true) => "would write",
    };
    log.wrote = true;
    log.step(
        "agents-md",
        path.display().to_string(),
        format!("canon init: {verb} the canon block in {}", path.display()),
    );
    Ok(())
}

/// Write the starter policy at `level` (0.14 D2, 0.16 D3) unless
/// `.canon/policy.yaml` exists, which is left byte-for-byte alone. Every
/// level parses with zero diagnostics through
/// `canon_gate::PolicyResolution::resolve` (pinned by
/// [`crate::policy_level`]'s tests).
fn scaffold_policy(
    repo: &Path,
    level: PolicyLevel,
    dry_run: bool,
    log: &mut InitLog,
) -> std::io::Result<()> {
    let path = repo.join(paths::POLICY_FILE);
    let created = if dry_run {
        if path.exists() {
            Err(std::io::ErrorKind::AlreadyExists.into())
        } else {
            Ok(None)
        }
    } else {
        fs::create_dir_all(repo.join(paths::CANON_DIR))?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map(Some)
    };
    match created {
        Ok(file) => {
            if let Some(mut file) = file {
                file.write_all(starter_policy(level).as_bytes())?;
            }
            let verb = if dry_run { "would write" } else { "wrote" };
            log.wrote = true;
            log.step(
                "policy",
                path.display().to_string(),
                format!(
                    "canon init: {verb} {} — a human reviews it and approves it with `canon policy approve --approver <who>`: the gate grades the work against it, and `canon status` and `canon gate check` say so until it is approved",
                    path.display()
                ),
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            log.step(
                "policy-exists",
                path.display().to_string(),
                format!(
                    "canon init: {} already exists — left unchanged",
                    path.display()
                ),
            );
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

/// `canon init [--repo <dir>] [--no-agents-md] [--policy <level> |
/// --no-policy]` (task 4.1, 0.14 D2, 0.16 D3). Returns the process exit
/// code.
///
/// - A fresh repo gets `canon.yaml`, the `.gitignore` line, the
///   commented plans examples, the starter policy at the requested
///   level (unless `--no-policy`) and the `AGENTS.md` block (unless
///   `--no-agents-md`):
///   exit `0`.
/// - A repo whose `canon.yaml` exists keeps it byte-identical
///   (`create_new` is the atomic refusal) and only refreshes the
///   `AGENTS.md` block and adds the canon `.gitignore` lines it lacks
///   (#35, a repo initialized by an older canon): exit `0`. With
///   `--no-agents-md` and no line missing there is nothing left to do,
///   so that is the pre-0.14 refusal, exit `2`.
/// - Unbalanced `AGENTS.md` markers refuse (exit `2`) before anything is written.
/// - A fresh repo also records and installs the harness choice
///   ([`SkillsChoice`], 0.17 D5); an install that fails after the writes
///   exits `1`: `INIT_INCOMPLETE` when `canon skills-install` would have
///   refused its arguments (the reason is that refusal's code),
///   `WRITE_FAILED` when a target cannot be written, `SKILLS_FAILED`
///   otherwise, and `meta.next` leads with `canon status`. A rerun never
///   installs.
pub fn run_init(repo: &Path, options: InitOptions, json: bool) -> u8 {
    run_init_in(repo, options, json, true)
}

/// [`run_init`], with `emit_data: false` leaving the JSON document to the
/// calling command (`canon demo-init`).
pub(crate) fn run_init_in(repo: &Path, options: InitOptions, json: bool, emit_data: bool) -> u8 {
    let dry_run = options.dry_run;
    let mut log = InitLog::new(json, dry_run, emit_data);
    let agents_path = repo.join("AGENTS.md");
    let Ok(language) = options
        .language
        .as_deref()
        .map(crate::language::Language::parse)
        .transpose()
    else {
        return crate::cli_error::refused(
            "INPUT_INVALID",
            "--language takes a BCP 47 language tag such as `en` or `ko`",
        )
        .reason("INVALID_VALUE")
        .field("/language")
        .hint(atip::Hint::text(
            "`canon schema init` lists the accepted arguments and their forms",
        ))
        .emit(log.command(), json);
    };
    let agents = if options.agents_md {
        let existing = match fs::read_to_string(&agents_path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return crate::read_cause::repo_io_error(format!("failed to read `{}`: {e}", agents_path.display())).hint(atip::Hint::text("check that the repository is readable from here, or pass --repo <path> for its root")).emit(log.command(), json);
            }
        };
        match merge_agents_md(existing.as_deref(), &agents_block(repo)) {
            Ok(merged) => Some((existing, merged)),
            Err(e) => {
                return crate::cli_error::refused("INIT_AGENTS_MD_CONFLICT", e).hint(atip::Hint::text("resolve the conflict in AGENTS.md by hand, or run `canon init --no-agents-md`")).emit(log.command(), json);
            }
        }
    } else {
        None
    };

    let canon_yaml_path = repo.join("canon.yaml");
    let skills = if canon_yaml_path.exists() {
        None
    } else {
        choose_skills(repo, &options.skills)
    };

    // Everything this run will write is checked before the first write (the repo directory included): an unwritable target refuses with nothing changed.
    let (gitignore_path, policy_path) = (repo.join(".gitignore"), repo.join(paths::POLICY_FILE));
    let fresh = !canon_yaml_path.exists();
    let mut targets: Vec<&Path> = Vec::new();
    if fresh {
        targets.push(&canon_yaml_path);
        if options.policy.is_some() {
            targets.push(&policy_path);
        }
    }
    if !missing_gitignore_lines(repo).is_empty() {
        targets.push(&gitignore_path);
    }
    let attributes_path = repo.join(paths::RECORD_ATTRIBUTES_FILE);
    let lacks_attributes = match lacks_record_attributes(repo) {
        Ok(lacks) => lacks,
        Err(e) => {
            return crate::read_cause::repo_error(format!(
                "cannot read `{}`: {e}",
                attributes_path.display()
            ))
            .emit(log.command(), json)
        }
    };
    if lacks_attributes {
        targets.push(&attributes_path);
    }
    if agents
        .as_ref()
        .is_some_and(|(existing, merged)| existing.as_deref() != Some(merged.as_str()))
    {
        targets.push(&agents_path);
    }
    if let Some(code) = crate::write_mode::refuse_unwritable(&targets, log.command(), json) {
        return code;
    }
    if let Err(e) = (!dry_run).then(|| fs::create_dir_all(repo)).transpose() {
        return crate::cli_error::refused(
            "WRITE_FAILED",
            format!("failed to create `{}`: {e}", repo.display()),
        )
        .hint(atip::Hint::text(
            "check that the path is writable and the disk has room, then run the command again",
        ))
        .emit(log.command(), json);
    }
    let created = if dry_run {
        if canon_yaml_path.exists() {
            Err(std::io::ErrorKind::AlreadyExists.into())
        } else {
            Ok(None)
        }
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&canon_yaml_path)
            .map(Some)
    };
    match created {
        Ok(file) => {
            if let Some(mut file) = file {
                let config = skeleton_yaml()
                    + &language_section(language.as_ref())
                    + &skills_section(skills.as_ref());
                if let Err(e) = file.write_all(config.as_bytes()) {
                    return crate::cli_error::refused("WRITE_FAILED", format!("failed to write `{}`: {e}", canon_yaml_path.display())).hint(atip::Hint::text("check that the path is writable and the disk has room, then run the command again")).emit(log.command(), json);
                }
            }
            let verb = if dry_run { "would write" } else { "wrote" };
            log.wrote = true;
            log.step(
                "config",
                canon_yaml_path.display().to_string(),
                format!("canon init: {verb} {}", canon_yaml_path.display()),
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let missing = missing_gitignore_lines(repo);
            // `canon demo-init` (`emit_data` false) scaffolds a fresh repo and has nothing to refresh: any existing config refuses, before the policy it would overwrite.
            if !emit_data || (agents.is_none() && missing.is_empty() && !lacks_attributes) {
                if emit_data {
                    log.step(
                        "config-exists",
                        canon_yaml_path.display().to_string(),
                        format!(
                            "canon init: {} already exists and nothing is left to refresh",
                            canon_yaml_path.display()
                        ),
                    );
                    return log.finish(repo);
                }
                return crate::cli_error::refused("CONFIG_EXISTS", format!("`{}` already exists; never overwriting an existing config", canon_yaml_path.display())).hint(atip::Hint::text("keep the existing canon.yaml and check it with `canon init-check`, or remove it first to start over")).emit(log.command(), json);
            }
            let what = if crate::remote::address::points(repo) {
                "the AGENTS.md block"
            } else if agents.is_some() {
                "the AGENTS.md block and the canon .gitignore lines"
            } else {
                "the canon .gitignore lines"
            };
            let refreshed = if dry_run {
                format!("{what} would be refreshed")
            } else {
                format!("{what} are refreshed")
            };
            log.step(
                "config-exists",
                canon_yaml_path.display().to_string(),
                format!(
                    "canon init: {} already exists — left unchanged; {refreshed}",
                    canon_yaml_path.display()
                ),
            );
            if matches!(options.skills, SkillsChoice::Providers(_)) {
                log.step("providers-ignored", "--harness", "canon init: --harness and --no-harness are not applied to an existing canon.yaml; run `canon skills-install` with them, which records the list in skills.providers".to_string());
            }
            if options.language.is_some() {
                log.step("language-ignored", "--language", "canon init: --language is not applied to an existing canon.yaml; add `language: <tag>` to it by hand".to_string());
            }
            match gitignore_step(repo, dry_run) {
                Ok(added) if !added.is_empty() => {
                    log.wrote = true;
                    log.step(
                        "gitignore",
                        added.join(", "),
                        format!(
                            "canon init: {} .gitignore: {}",
                            if dry_run { "would add to" } else { "added to" },
                            added.join(", ")
                        ),
                    );
                }
                Ok(_) => {}
                Err(e) => {
                    return crate::cli_error::refused("WRITE_FAILED", format!("failed to update `.gitignore`: {e}")).hint(atip::Hint::text("check that the path is writable and the disk has room, then run the command again")).emit(log.command(), json);
                }
            }
            let added = if dry_run {
                Ok(lacks_attributes)
            } else {
                ensure_record_attributes(repo)
            };
            match added {
                Ok(true) => {
                    log.wrote = true;
                    log.step(
                        "attributes",
                        paths::RECORD_ATTRIBUTES_FILE.to_string(),
                        format!(
                            "canon init: {} {}: {}",
                            if dry_run { "would add to" } else { "added to" },
                            paths::RECORD_ATTRIBUTES_FILE,
                            paths::RECORD_ATTRIBUTES_LINE
                        ),
                    );
                }
                Ok(false) => {}
                Err(e) => return crate::cli_error::refused("WRITE_FAILED", format!("failed to update `{}`: {e}", paths::RECORD_ATTRIBUTES_FILE)).hint(atip::Hint::text("check that the path is writable and the disk has room, then run the command again")).emit(log.command(), json),
            }
            if let Some((existing, merged)) = agents {
                if let Err(e) = write_agents_md(
                    &agents_path,
                    existing.as_deref(),
                    &merged,
                    dry_run,
                    &mut log,
                ) {
                    return crate::cli_error::refused("WRITE_FAILED", format!("failed to write `{}`: {e}", agents_path.display())).hint(atip::Hint::text("check that the path is writable and the disk has room, then run the command again")).emit(log.command(), json);
                }
            }
            return log.finish(repo);
        }
        Err(e) => {
            return crate::cli_error::refused(
                "WRITE_FAILED",
                format!("failed to create `{}`: {e}", canon_yaml_path.display()),
            )
            .hint(atip::Hint::text(
                "check that the path is writable and the disk has room, then run the command again",
            ))
            .emit(log.command(), json);
        }
    }

    if let Err(e) = gitignore_step(repo, dry_run) {
        return crate::cli_error::refused(
            "WRITE_FAILED",
            format!(
                "wrote `{}` but failed to update `.gitignore`: {e}",
                canon_yaml_path.display()
            ),
        )
        .hint(atip::Hint::text(
            "check that the path is writable and the disk has room, then run the command again",
        ))
        .emit(log.command(), json);
    }
    if !dry_run {
        if let Err(e) = crate::migrate_058b::write_format_marker(repo) {
            return e.emit(log.command(), json);
        }
    }
    log.step(
        "format",
        repo.join(paths::FORMAT_FILE).display().to_string(),
        format!(
            "canon init: {} {}",
            if dry_run { "would write" } else { "wrote" },
            repo.join(paths::FORMAT_FILE).display()
        ),
    );
    if let Some(level) = options.policy {
        if let Err(e) = scaffold_policy(repo, level, dry_run, &mut log) {
            return crate::cli_error::refused(
                "WRITE_FAILED",
                format!(
                    "failed to write `{}`: {e}",
                    repo.join(paths::POLICY_FILE).display()
                ),
            )
            .hint(atip::Hint::text(
                "check that the path is writable and the disk has room, then run the command again",
            ))
            .emit(log.command(), json);
        }
    }
    if let Some((existing, merged)) = agents {
        if let Err(e) = write_agents_md(
            &agents_path,
            existing.as_deref(),
            &merged,
            dry_run,
            &mut log,
        ) {
            return crate::cli_error::refused(
                "WRITE_FAILED",
                format!("failed to write `{}`: {e}", agents_path.display()),
            )
            .hint(atip::Hint::text(
                "check that the path is writable and the disk has room, then run the command again",
            ))
            .emit(log.command(), json);
        }
    }
    if let Some(chosen) = &skills {
        if let Err(code) = install_chosen_skills(repo, &canon_yaml_path, chosen, dry_run, &mut log)
        {
            return code;
        }
    }
    log.finish(repo)
}

/// Opens `.canon/progress.db` the way a reader does, without creating it: an absent file reads as empty, a file or directory that does not
/// open as a database is `Err` naming the file and why.
fn check_progress_db(repo: &Path) -> Result<(), String> {
    let tier = SqliteTier::connect_read_only(&repo.join(PROGRESS_DB))
        .map_err(|e| format!("cannot open {PROGRESS_DB}: {e}"))?;
    // The open alone does not read the file: a query that matches nothing (`since` in the future) does.
    let query =
        TierQuery::kind(RecordKind::Task).since(chrono::Utc::now() + chrono::Duration::days(1));
    tier.read(&query)
        .map(drop)
        .map_err(|e| format!("cannot open {PROGRESS_DB}: {e}"))
}

/// `canon init-check [--repo <dir>]` (task 4.2). Returns the
/// process exit code: `2` when `<repo>/canon.yaml` is missing (fails
/// loud, distinct from any content report) or holds a removed placement key or an
/// unusable `storage:` value, `0` when every PRESENT
/// section parses clean under its own existing loader, `1` when at
/// least one present section fails -- printing one PASS/FAIL/"not
/// configured" line per section regardless (never stopping at the
/// first failure, design D7).
pub fn run_check_config(repo: &Path, json: bool) -> u8 {
    let canon_yaml_path = repo.join("canon.yaml");
    let Ok(text) = fs::read_to_string(&canon_yaml_path) else {
        return crate::cli_error::refused(
            "CONFIG_REQUIRED",
            format!(
                "`{}` does not exist; run `canon init` first",
                canon_yaml_path.display()
            ),
        )
        .hint(atip::Hint::text(
            "run `canon init` in the repository root first",
        ))
        .emit("canon init-check", json);
    };

    let mut all_ok = true;
    let mut report = String::new();

    // `storage:` and the store it names. A removed placement key or a value outside the closed set is the refusal every command that
    // opens a record store gives (exit 2, nothing written); a file that does not parse is a failed section.
    match StorageConfig::from_yaml(&text) {
        Ok(config) => match config.attachments {
            Attachments::Lfs
                if !canon_gate::artifact_store::has_lfs_attributes(repo).unwrap_or(false) =>
            {
                all_ok = false;
                report.push_str("[FAIL] storage: attachments is lfs but .canon/artifacts/.gitattributes lacks the filter line; fix: `canon migrate`\n");
            }
            attachments => report.push_str(&format!(
                "[PASS] storage (mode: local, attachments: {})\n",
                attachments.as_str()
            )),
        },
        Err(error @ (StorageError::OldKey { .. } | StorageError::Invalid { .. })) => {
            return crate::read_cause::storage_error(
                &error,
                format!("`{}`: {error}", canon_yaml_path.display()),
            )
            .emit("canon init-check", json);
        }
        Err(error) => {
            all_ok = false;
            report.push_str(&format!("[FAIL] storage: {error}\n"));
        }
    }
    // The progress database's pre-0.51 name is the refusal every reader of the database gives (exit 2), not a failed section.
    // A pointer has none: its server keeps the records, and a file an old checkout left is not read.
    if !crate::remote::address::points(repo) {
        if let Err(error) = crate::progress_db::require_current(repo) {
            return error.emit("canon init-check", json);
        }
        match check_progress_db(repo) {
            Ok(()) => report.push_str(&format!("[PASS] progress-store: {PROGRESS_DB} (sqlite file of this worktree; another worktree of the repository has its own)\n")),
            Err(e) => {
                all_ok = false;
                report.push_str(&format!("[FAIL] progress-store: {e}\n"));
            }
        }
    }

    // `load_spec_roots` resolves the single default root even for an
    // absent `specs:` key (a legitimate, already-successful state) --
    // this section is PASS/FAIL only, never "not configured".
    match crate::inventory::load_spec_roots(&canon_yaml_path) {
        Ok(_) => report.push_str("[PASS] specs\n"),
        Err(e) => {
            all_ok = false;
            report.push_str(&format!("[FAIL] specs: {e}\n"));
        }
    }

    // `load_plan_sources_from_config` itself can't distinguish a
    // legitimately ABSENT `plans:` key from a present-but-empty
    // `sources: []` (both resolve to `Ok(vec![])`, its own established
    // fail-soft-on-absent contract) -- that distinction is made here,
    // once, off the SAME already-parsed YAML doc, never a second
    // config parser.
    let plans_present = serde_yaml::from_str::<serde_yaml::Value>(&text)
        .ok()
        .and_then(|doc| doc.get("plans").cloned())
        .is_some();
    if plans_present {
        match crate::plans::load_plan_sources_from_config(&canon_yaml_path, repo) {
            Ok(_) => report.push_str("[PASS] plans\n"),
            Err(e) => {
                all_ok = false;
                report.push_str(&format!("[FAIL] plans: {e}\n"));
            }
        }
    } else {
        report.push_str("[not configured] plans\n");
    }

    // `write:` (0.16 D2): absent is the `manual` default, so it is
    // reported as such rather than as a pass of nothing.
    let write_present = serde_yaml::from_str::<serde_yaml::Value>(&text)
        .ok()
        .and_then(|doc| doc.get("write").cloned())
        .is_some();
    match crate::write_mode::configured_promote_mode(&canon_yaml_path) {
        Ok(mode) if write_present => {
            report.push_str(&format!("[PASS] write (promote: {})\n", mode.as_str()));
        }
        Ok(_) => report.push_str("[not configured] write (promote: manual)\n"),
        Err(e) => {
            all_ok = false;
            report.push_str(&format!("[FAIL] write: {e}\n"));
        }
    }

    // `skills:` (0.17 D5): absent falls back to the install lock's
    // providers, then the detected harnesses, so it is not a failure.
    match skills::configured_providers(&canon_yaml_path) {
        Ok(Some(providers)) => report.push_str(&format!("[PASS] skills (providers: {})\n", skills::provider_names(&providers))),
        Ok(None) => report.push_str("[not configured] skills (providers: the install lock's, else the detected harnesses)\n"),
        Err(e) => {
            all_ok = false;
            report.push_str(&format!("[FAIL] skills: {e}\n"));
        }
    }

    // `language:` (0.19 D6): absent reads as `en`, so it is not a failure.
    match crate::language::from_yaml(&text) {
        Ok(language) if text.lines().any(|l| l.starts_with("language:")) => {
            report.push_str(&format!("[PASS] language ({})\n", language.tag));
        }
        Ok(_) => {}
        Err(e) => {
            all_ok = false;
            report.push_str(&format!("[FAIL] language: {e}\n"));
        }
    }

    // The whole file against `canon-yaml.schema.json` (0.57): the problems the entry gate refuses every other command for.
    match crate::context::canon_yaml_problems(&text) {
        None => report.push_str("[PASS] schema (canon-yaml.schema.json)\n"),
        Some((_, message)) => {
            all_ok = false;
            report.push_str(&format!("[FAIL] schema: {message}\n"));
        }
    }

    // The managed `.gitignore` lines (#105, #107): a gap is advice, not a
    // config failure, so it never changes the exit code.
    if let Some(gap) = gitignore_gap(repo) {
        report.push_str(&format!("[WARN] gitignore: {gap}\n"));
    }

    // `delegation:` of the policy (0.46): an entry that gives no authority is advice, not a config failure, so it never changes the exit code.
    for warning in crate::delegation::warnings(repo) {
        report.push_str(&format!("[WARN] delegation: {}\n", warning.message));
        if json {
            crate::json_out::warn_at(
                "DELEGATION_INVALID",
                warning.field.as_deref(),
                warning.message,
            );
        }
    }

    crate::say_raw!(json, "{report}");
    let sections: Vec<InitCheckSection> = report
        .lines()
        .filter_map(|line| {
            let (status, rest) = line.strip_prefix('[')?.split_once("] ")?;
            let section = rest.split([' ', ':']).next().unwrap_or(rest);
            let status = if status == "not configured" {
                "not-configured"
            } else {
                status
            };
            Some(InitCheckSection {
                section: section.to_string(),
                status: status.to_ascii_lowercase(),
                detail: rest.to_string(),
            })
        })
        .collect();
    let data = InitCheckReport {
        ok: all_ok,
        sections,
    };
    if all_ok {
        if json {
            crate::json_out::data("init-check", &data);
        }
        0
    } else {
        crate::cli_error::failed(
            "CONFIG_CHECK_FAILED",
            "a present canon.yaml section fails its loader",
        )
        .hint(atip::Hint::text("data.sections names each failing section"))
        .emit_with_data("canon init-check", json, &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `skills:` section init appends parses back to the choice, and
    /// the skeleton with it still loads under every section loader.
    #[test]
    fn skills_section_round_trips_through_the_config_loader() {
        let dir = tempfile::tempdir().unwrap();
        let canon_yaml = dir.path().join("canon.yaml");
        let chosen = InitSkills {
            providers: vec![Provider::Codex, Provider::Pi],
            recorded: true,
        };
        std::fs::write(
            &canon_yaml,
            skeleton_yaml() + &skills_section(Some(&chosen)),
        )
        .unwrap();
        assert_eq!(
            skills::configured_providers(&canon_yaml).unwrap(),
            Some(vec![Provider::Codex, Provider::Pi])
        );
        StorageConfig::from_yaml(&std::fs::read_to_string(&canon_yaml).unwrap()).unwrap();
        std::fs::write(&canon_yaml, skeleton_yaml() + &skills_section(None)).unwrap();
        assert_eq!(skills::configured_providers(&canon_yaml).unwrap(), None);
    }

    #[test]
    fn skeleton_yaml_parses_clean_through_every_existing_loader() {
        let dir = tempfile::tempdir().unwrap();
        let canon_yaml_path = dir.path().join("canon.yaml");
        std::fs::write(&canon_yaml_path, skeleton_yaml()).unwrap();
        let text = std::fs::read_to_string(&canon_yaml_path).unwrap();

        assert_eq!(StorageConfig::from_yaml(&text).unwrap().attachments, Attachments::Git, "a new repo is in local mode with git attachments, and carries none of the removed placement keys");
        crate::inventory::load_spec_roots(&canon_yaml_path).unwrap();
        crate::plans::load_plan_sources_from_config(&canon_yaml_path, dir.path()).unwrap();
        assert_eq!(
            crate::write_mode::configured_promote_mode(&canon_yaml_path).unwrap(),
            canon_model::files::canon_yaml::PromoteMode::Auto,
            "a new repo promotes on write"
        );
    }

    fn has_every_gitignore_line(text: &str) -> bool {
        GITIGNORE_LINES
            .iter()
            .all(|(_, line)| text.lines().any(|have| have.trim() == *line))
    }

    #[test]
    fn scaffold_gitignore_creates_a_fresh_file_with_the_progress_db_glob_and_the_audit_dir() {
        let dir = tempfile::tempdir().unwrap();
        scaffold_gitignore(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(".gitignore")).unwrap();
        assert!(has_every_gitignore_line(&text), "{text}");
        assert!(
            text.lines()
                .any(|line| line.trim() == paths::AUDIT_GITIGNORE),
            "{text}"
        );
    }

    #[test]
    fn scaffold_gitignore_appends_to_an_existing_file_without_disturbing_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
        scaffold_gitignore(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(".gitignore")).unwrap();
        assert!(text.contains("target/\n"), "{text}");
        assert!(has_every_gitignore_line(&text), "{text}");
    }

    #[test]
    fn scaffold_gitignore_is_idempotent_and_adds_only_the_missing_line() {
        let dir = tempfile::tempdir().unwrap();
        // A repo initialized before #8 already carries the progress-db line.
        std::fs::write(
            dir.path().join(".gitignore"),
            format!("{}\n", paths::PROGRESS_DB_GITIGNORE),
        )
        .unwrap();
        scaffold_gitignore(dir.path()).unwrap();
        scaffold_gitignore(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(".gitignore")).unwrap();
        for (_, line) in GITIGNORE_LINES {
            assert_eq!(
                text.lines().filter(|have| have.trim() == line).count(),
                1,
                "`{line}` must appear exactly once across repeated scaffolds: {text}"
            );
        }
    }

    /// The default (`strict`) starter is 0.15's starter byte for byte,
    /// under one added level line.
    #[test]
    fn strict_starter_policy_is_the_pre_level_starter_under_one_level_line() {
        const PRE_LEVEL_STARTER: &str = "\
# .canon/policy.yaml -- scaffolded by `canon init`.
#
# This file is what `canon gate check` grades the work against. A human
# should review and approve it, and every later change to it, with
# `canon policy approve --approver <who>`: the agent doing the work should not
# write the rules it is graded by.
spec_coverage:
  # Every scenario in the spec corpus needs evidence (`canon evidence
  # add`). Add `scope: [building, verifying]` to check only scenarios
  # whose subject is in one of those statuses.
  require_evidence: true
  # Every feature surface (`<area>.<surface>`) needs at least one
  # `@case:failure` scenario, so no feature is specified by its golden
  # path alone.
  require_cases: [failure]
  # Every scenario of a subject in `verifying` or `shipped` needs a
  # review (`canon reviews scenario`) by an actor other than its evidence
  # author, and an open blocker finding on an adopted change blocks.
  require_review: {}
";
        assert_eq!(
            starter_policy(PolicyLevel::Strict),
            format!(
                "# canon policy level: strict\n{PRE_LEVEL_STARTER}{}{}",
                crate::policy_level::REVIEWS_SECTION,
                crate::policy_level::DELEGATION_DOC
            )
        );
    }

    #[test]
    fn starter_policy_resolves_with_zero_diagnostics_and_turns_spec_coverage_on() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        std::fs::write(
            dir.path().join(paths::POLICY_FILE),
            starter_policy(PolicyLevel::Strict),
        )
        .unwrap();
        let policy = canon_gate::PolicyResolution::resolve(
            dir.path(),
            &canon_policy::SchemaRegistry::load(),
        );
        assert!(
            policy.diagnostics.is_empty(),
            "the starter policy must load clean, unknown-key check included: {:?}",
            policy.diagnostics
        );
        match policy.spec_coverage {
            Some(canon_gate::SpecCoverage::Active {
                require_evidence,
                require_cases,
                require_review,
                ..
            }) => {
                assert!(require_evidence);
                assert_eq!(require_cases, vec!["failure".to_string()]);
                assert!(require_review.is_some(), "require_review must be on");
            }
            other => panic!("expected an active spec_coverage section, got {other:?}"),
        }
    }

    #[test]
    fn merge_agents_md_creates_appends_and_is_idempotent() {
        let fresh = merge_agents_md(None, AGENTS_BLOCK).unwrap();
        assert!(
            fresh.starts_with(AGENTS_BEGIN) && fresh.ends_with(&format!("{AGENTS_END}\n")),
            "{fresh}"
        );
        assert_eq!(merge_agents_md(Some(&fresh), AGENTS_BLOCK).unwrap(), fresh);

        let existing = "# Project\n\nOur rules.";
        let merged = merge_agents_md(Some(existing), AGENTS_BLOCK).unwrap();
        assert!(
            merged.starts_with("# Project\n\nOur rules.\n\n"),
            "{merged}"
        );
        assert_eq!(
            merge_agents_md(Some(&merged), AGENTS_BLOCK).unwrap(),
            merged
        );
    }

    #[test]
    fn merge_agents_md_replaces_only_the_marked_span() {
        let existing =
            format!("before\n{AGENTS_BEGIN}\nstale text\n{AGENTS_END}\nafter {AGENTS_END}\n");
        let merged = merge_agents_md(Some(&existing), AGENTS_BLOCK).unwrap();
        assert_eq!(
            merged,
            format!("before\n{AGENTS_BLOCK}\nafter {AGENTS_END}\n")
        );
    }

    #[test]
    fn merge_agents_md_refuses_any_marker_arrangement_but_one_ordered_pair() {
        for text in [
            format!("{AGENTS_BEGIN}\nhalf a block\n"),
            format!("{AGENTS_END}\n"),
            format!("{AGENTS_BEGIN}\n{AGENTS_BEGIN}\nx\n{AGENTS_END}\n"),
            format!("{AGENTS_BEGIN}\nx\n{AGENTS_END}\n{AGENTS_END}\n"),
            format!("{AGENTS_END}\nx\n{AGENTS_BEGIN}\n"),
            format!("{AGENTS_BEGIN}\na\n{AGENTS_END}\n{AGENTS_BEGIN}\nb\n{AGENTS_END}\n"),
        ] {
            assert!(
                merge_agents_md(Some(&text), AGENTS_BLOCK).is_err(),
                "must refuse: {text}"
            );
        }
    }

    #[test]
    fn merge_agents_md_ignores_markers_inside_code_fences() {
        let existing = format!("# Docs\n\n```md\n{AGENTS_BEGIN}\nquoted\n{AGENTS_END}\n```\n\n~~~~\n{AGENTS_BEGIN}\n~~~\nstill fenced\n~~~~\n");
        let merged = merge_agents_md(Some(&existing), AGENTS_BLOCK).unwrap();
        assert_eq!(
            merged,
            format!("{existing}\n{AGENTS_BLOCK}\n"),
            "fenced markers are text, so the block is appended"
        );
        assert_eq!(
            merge_agents_md(Some(&merged), AGENTS_BLOCK).unwrap(),
            merged
        );
    }

    #[test]
    fn merge_agents_md_refuses_a_trailing_unclosed_fence() {
        merge_agents_md(Some("# Docs\n\n```\nnever closed\n"), AGENTS_BLOCK).unwrap_err();
    }
}
