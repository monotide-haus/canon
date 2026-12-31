//! What an install of an earlier canon leaves in a repo, and how `canon migrate` brings it
//! to the current spellings (0.28 D9; 0.49 `canon-0-49-atip-2`, F6): hook entries whose command is a
//! spelling a release removed, canon-owned scripts that call removed spellings, the full skill
//! projection the stub replaces, and the stub, retrieve hook script and `AGENTS.md` block of a canon older than 0.49.
//!
//! One detection feeds two consumers. [`announce`] is the cheap check
//! `status`, `gate check` and `context` run: when it finds anything it adds a
//! warning and puts `canon migrate --json` first in `meta.next`. [`plan`] is the
//! migration's own plan: the `effects[]` it lists, and [`Plan::apply`] writes them
//! after [`backup`] copied every file about to change.
//!
//! # Detection rule
//! A repo holds state of an earlier canon when any of these holds:
//! - a hook command in `.claude/settings.json` or `.codex/hooks.json` starts with
//!   `canon` and a command spelling [`crate::removed_028::ROWS`] lists as removed
//!   whose replacement is a word change alone (`canon skills install` becomes `canon
//!   skills-install`), see [`classify_command`]. A line that is more than a word
//!   change (a `create` that takes `--id`, `task done`, `finding close`, `brief show`,
//!   `brief check` or `skills show` without its operand, a removed option of 0.49) is
//!   listed in the preview and left as written;
//! - the canon-owned pre-commit script (`.canon/scripts/canon-gate-pre-commit.sh`),
//!   or a retrieve hook script (a hook command names it, or the install lock lists it), differs from the one this
//!   canon ships and calls a removed spelling;
//! - `AGENTS.md` holds the canon block (one begin and one end marker) and the block calls a removed spelling. A block that
//!   only says something in other words than this canon's `init` is no old state: every release may reword it, and the
//!   repo's commands still run. [`plan`] refreshes both; user text outside the markers is never touched, and markers that
//!   are not one ordered pair leave the block as it is and the preview says why;
//! - the skill install lock records a canon older than 0.28 (or none), or lists a
//!   `reference/**` file ([`crate::skills::has_full_projection`]), or records a canon older than 0.49
//!   ([`crate::skills::stub_outdated`]) and the install would write something.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::removed_028::{Kind, ROWS, V31, V49, V63, V71};
use crate::safety::Effect;
use crate::skills;
use crate::status::{NextStep, StepActor};

/// The settings files `canon gate install-hooks` merges its entry into.
pub const HOOK_FILES: [&str; 2] = [".claude/settings.json", ".codex/hooks.json"];

/// The script a retrieve hook command runs.
const RETRIEVE_SCRIPT: &str = "canon-retrieve-pre-dispatch.sh";

/// The embedded retrieve script (`scripts/canon-retrieve-pre-dispatch.sh`).
fn retrieve_script() -> &'static str {
    crate::guide::scripts()
        .find(|(path, _)| path.ends_with(RETRIEVE_SCRIPT))
        .map(|(_, text)| text)
        .expect("the build embeds the retrieve hook script")
}

/// Removed commands whose replacement depends on an argument (`review add` is `reviews scenario` or
/// `reviews change`, `subject status` is `subjects get` or `subjects move --to`): a hook command line is
/// never rewritten from them.
const NOT_A_RENAME: [&str; 2] = ["review add", "subject status"];

/// Removed commands whose replacement is more than a word: a `create` takes the id as `--id`, a task is the
/// operand `<n>` and `--parent <change>`, a finding is one operand `<change>_<round>_<seq>`. A hook line that
/// calls one with an operand is listed and never rewritten.
const NOT_WORD_ONLY: [&str; 8] = [
    "change new",
    "feature new",
    "prompt add",
    "scenario new",
    "subject new",
    "task done",
    "gate task",
    "finding close",
];

/// Removed commands whose replacement needs the operand the old command defaulted: called without one, the line is listed.
const NEEDS_OPERAND: [&str; 3] = ["brief show", "brief check", "skills show"];

/// What a hook command line becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rewrite {
    /// The line with the removed command word replaced and every word after it kept.
    To(String),
    /// A line a word change would not mend, and why; it is listed in the preview and left as written.
    Listed(String),
}

/// The 0.49, 0.63 and 0.71 option rows: the removed options of the commands they were typed on.
fn removed_options() -> impl Iterator<Item = &'static crate::removed_028::Row> {
    ROWS.iter()
        .filter(|row| row.kind == Kind::Option && [V49, V63, V71].contains(&row.since))
}

/// Whether `word` types the option `old`; a one-letter option may carry its value in the same word (`-ofile`).
fn types_option(word: &str, old: &str) -> bool {
    word == old || old.len() == 2 && word.starts_with(old)
}

/// The removed option `words` (the command without `canon`, already in the 0.49 command spelling) carries, if any.
fn removed_option_in(words: &[&str]) -> Option<&'static crate::removed_028::Row> {
    removed_options().find(|row| {
        row.scope.iter().any(|scope| {
            let path: Vec<&str> = scope.split_whitespace().collect();
            words.len() >= path.len()
                && words[..path.len()] == path[..]
                && words[path.len()..].iter().any(|word| {
                    let word = word.trim_matches(|c| c == '"' || c == '\'');
                    types_option(word.split('=').next().unwrap_or(word), row.old)
                })
        })
    })
}

/// The disposition of `command`: `None` when it is not a `canon ...` command line that calls a removed
/// spelling (a removed command word, or a removed option of a command), else the line with the command
/// word replaced (only the prefix changes; every word after it is kept as written, the longest removed
/// spelling wins) or, when a word change would not make it a valid call, the reason it is left.
pub fn classify_command(command: &str) -> Option<Rewrite> {
    let rest = command.strip_prefix("canon ")?;
    let found = ROWS
        .iter()
        .filter(|row| {
            row.kind == Kind::Command
                && row.new != crate::removed_028::NONE
                && !row.new.contains("--")
                && !NOT_A_RENAME.contains(&row.old)
        })
        .filter_map(|row| {
            rest.strip_prefix(row.old)
                .filter(|tail| tail.is_empty() || tail.starts_with(char::is_whitespace))
                .map(|tail| (row, tail))
        })
        .max_by_key(|(row, _)| row.old.len());
    let Some((row, tail)) = found else {
        let words: Vec<&str> = rest.split_whitespace().collect();
        return removed_option_in(&words).map(|option| {
            Rewrite::Listed(format!(
                "`{}` is gone from `{}`: {}",
                option.old,
                option.scope.join("`, `"),
                option_fix(option)
            ))
        });
    };
    // A line with no operand has none to move: `canon task done`, the entry `gate install-hooks` wrote, is a word change.
    let operand = tail
        .split_whitespace()
        .next()
        .is_some_and(|word| !word.starts_with('-'));
    if NOT_WORD_ONLY.contains(&row.old) && operand {
        return Some(Rewrite::Listed(format!(
            "`{}` is `{}` now and {}",
            row.old,
            row.new,
            not_word_only(row.old)
        )));
    }
    if NEEDS_OPERAND.contains(&row.old) && !operand {
        return Some(Rewrite::Listed(format!(
            "`{}` is `{}` now and takes the {} as a required operand it did not take before",
            row.old,
            row.new,
            if row.old == "skills show" {
                "guide"
            } else {
                "change"
            }
        )));
    }
    let renamed = format!("{}{tail}", row.new);
    let words: Vec<&str> = renamed.split_whitespace().collect();
    if let Some(option) = removed_option_in(&words) {
        return Some(Rewrite::Listed(format!(
            "`{}` is `{}` now and `{}` is gone from it: {}",
            row.old,
            row.new,
            option.old,
            option_fix(option)
        )));
    }
    Some(Rewrite::To(format!("canon {renamed}")))
}

/// What a line that calls one of [`NOT_WORD_ONLY`] needs besides the new word.
fn not_word_only(old: &str) -> &'static str {
    match old {
        "task done" | "gate task" => {
            "the task `<change>#<n>` is the operand `<n>` and `--parent <change>`"
        }
        "finding close" => "the finding is one operand, `<change>_<round>_<seq>`",
        _ => "the id is `--id`",
    }
}

/// What replaces a removed option, as the table says it.
fn option_fix(row: &crate::removed_028::Row) -> String {
    if row.new == crate::removed_028::NONE {
        row.note.to_string()
    } else if row.note.is_empty() {
        format!("use `{}`", row.new)
    } else {
        format!("use `{}`; {}", row.new, row.note)
    }
}

/// Whether a line of a script runs a removed spelling: `canon <old command>`, or a
/// `canon <command>` line that also carries a removed option of that command.
/// Comment lines never count.
fn line_uses_removed(line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with('#') {
        return false;
    }
    let word_end = |tail: &str| {
        tail.is_empty()
            || !tail.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    // The 0.31 id options are not 0.27-era state: no script canon installed ever spelled them.
    ROWS.iter()
        .filter(|row| row.since != V31)
        .any(|row| match row.kind {
            Kind::Command => line
                .match_indices(&format!("canon {}", row.old))
                .any(|(at, hit)| word_end(&line[at + hit.len()..])),
            Kind::Option => {
                let words =
                    || line.split(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '=');
                row.scope
                    .iter()
                    .any(|scope| line.contains(&format!("canon {scope}")))
                    && words().any(|word| types_option(word, row.old))
            }
            Kind::Bare | Kind::File | Kind::Value => false,
        })
}

/// Whether `text` runs a removed canon spelling outside its comments.
pub fn uses_removed_spelling(text: &str) -> bool {
    text.lines().any(line_uses_removed)
}

/// Every `command` string of a settings document, in document order.
fn commands(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, member) in map {
                match (key.as_str(), member) {
                    ("command", Value::String(command)) => out.push(command.clone()),
                    _ => commands(member, out),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                commands(item, out);
            }
        }
        _ => {}
    }
}

/// `value` with every `command` string run through `f`; whether anything changed.
fn map_commands(value: &mut Value, f: &impl Fn(&str) -> Option<String>) -> bool {
    match value {
        Value::Object(map) => {
            let mut changed = false;
            for (key, member) in map.iter_mut() {
                match (key.as_str(), &mut *member) {
                    ("command", Value::String(command)) => {
                        if let Some(new) = f(command) {
                            *command = new;
                            changed = true;
                        }
                    }
                    _ => changed |= map_commands(member, f),
                }
            }
            changed
        }
        Value::Array(items) => items
            .iter_mut()
            .fold(false, |changed, item| map_commands(item, f) | changed),
        _ => false,
    }
}

/// One settings file whose hook commands move to their current spelling.
#[derive(Debug, Clone)]
pub struct HookFile {
    /// Repo-relative path (`/`-separated).
    pub path: &'static str,
    /// The command pairs `(from, to)`, once each, in document order.
    pub edits: Vec<(String, String)>,
    /// The file as it will be written.
    pub text: String,
}

/// The settings files with a hook command to rewrite, and what they become.
pub fn hook_files(repo: &Path) -> Vec<HookFile> {
    HOOK_FILES
        .iter()
        .filter_map(|path| hook_file(repo, path))
        .collect()
}

fn hook_file(repo: &Path, path: &'static str) -> Option<HookFile> {
    let original = fs::read_to_string(repo.join(path)).ok()?;
    let parsed: Value = serde_json::from_str(&original).ok()?;
    let mut found = Vec::new();
    commands(&parsed, &mut found);
    let mut edits: Vec<(String, String)> = Vec::new();
    for command in found {
        if let Some(Rewrite::To(new)) = classify_command(&command)
            && !edits.iter().any(|(from, _)| *from == command)
        {
            edits.push((command, new));
        }
    }
    if edits.is_empty() {
        return None;
    }
    let mut expected = parsed;
    map_commands(&mut expected, &|command| match classify_command(command) {
        Some(Rewrite::To(new)) => Some(new),
        _ => None,
    });
    // Replace the string literals in place so the file keeps its layout and key order; a file
    // whose literals are spelled another way (escapes) is written back whole.
    let literal = |text: &str| serde_json::to_string(text).expect("a string serializes");
    let mut text = original;
    for (from, to) in &edits {
        text = text.replace(&literal(from), &literal(to));
    }
    if serde_json::from_str::<Value>(&text).ok().as_ref() != Some(&expected) {
        text = format!(
            "{}\n",
            serde_json::to_string_pretty(&expected).expect("settings serialize")
        );
    }
    Some(HookFile { path, edits, text })
}

/// The hook commands a word change would not mend, one note each: the file, the line and why it is left as written.
pub fn listed_hook_lines(repo: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for path in HOOK_FILES {
        let Some(parsed) = fs::read_to_string(repo.join(path))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        else {
            continue;
        };
        let mut found = Vec::new();
        commands(&parsed, &mut found);
        let mut seen: Vec<String> = Vec::new();
        for command in found {
            if let Some(Rewrite::Listed(reason)) = classify_command(&command)
                && !seen.contains(&command)
            {
                out.push(format!(
                    "{path}: hook command `{command}` is left as written: {reason}; edit it by hand"
                ));
                seen.push(command);
            }
        }
    }
    out
}

/// A canon-owned script that calls a removed spelling, and the bytes that replace it.
#[derive(Debug, Clone)]
pub struct ScriptFile {
    /// Repo-relative path (`/`-separated).
    pub path: String,
    pub text: &'static str,
}

/// The scripts to regenerate from the sources embedded in this canon: the pre-commit script and
/// each retrieve hook script a hook command names (inside the repo), when it differs and calls a
/// removed spelling.
pub fn script_files(repo: &Path) -> Vec<ScriptFile> {
    let mut out = Vec::new();
    let mut consider = |path: String, shipped: &'static str| {
        let Ok(current) = fs::read_to_string(repo.join(&path)) else {
            return;
        };
        if current != shipped
            && uses_removed_spelling(&current)
            && !out.iter().any(|script: &ScriptFile| script.path == path)
        {
            out.push(ScriptFile {
                path,
                text: shipped,
            });
        }
    };
    consider(
        canon_model::paths::PRE_COMMIT_SCRIPT.to_string(),
        canon_gate::PRE_COMMIT_SCRIPT,
    );
    let mut found = Vec::new();
    for file in HOOK_FILES {
        if let Some(parsed) = fs::read_to_string(repo.join(file))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        {
            commands(&parsed, &mut found);
        }
    }
    let mut named: Vec<String> = found
        .iter()
        .flat_map(|command| command.split_whitespace())
        .filter_map(retrieve_script_path)
        .collect();
    named.sort();
    named.dedup();
    for path in named {
        consider(path, retrieve_script());
    }
    out
}

/// The retrieve hook scripts of this repo that call a removed spelling and differ from the one this canon ships, repo-relative:
/// the ones a hook command names and the ones the skill install lock lists (`canon skills-install` projects one per harness).
/// Until they are replaced the hook finds no guidance (`canon regime show` is refused and the hook ignores a failure).
pub fn old_retrieve_scripts(repo: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for file in HOOK_FILES {
        if let Some(parsed) = fs::read_to_string(repo.join(file))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        {
            commands(&parsed, &mut found);
        }
    }
    let mut paths: Vec<String> = found
        .iter()
        .flat_map(|command| command.split_whitespace())
        .filter_map(retrieve_script_path)
        .collect();
    paths.extend(
        skills::locked_files(repo)
            .into_iter()
            .filter(|path| path.ends_with(RETRIEVE_SCRIPT)),
    );
    paths.sort();
    paths.dedup();
    paths.retain(|path| {
        fs::read_to_string(repo.join(path))
            .is_ok_and(|current| current != retrieve_script() && uses_removed_spelling(&current))
    });
    paths
}

/// The repo-relative path of a retrieve hook script a command word names: a relative path, or one
/// under `$CLAUDE_PROJECT_DIR`; `None` for any other word.
fn retrieve_script_path(word: &str) -> Option<String> {
    let word = word.trim_matches(|c| c == '"' || c == '\'');
    let word = ["${CLAUDE_PROJECT_DIR}/", "$CLAUDE_PROJECT_DIR/"]
        .iter()
        .find_map(|prefix| word.strip_prefix(prefix))
        .unwrap_or(word);
    let word = word.strip_prefix("./").unwrap_or(word);
    let safe = word.ends_with(RETRIEVE_SCRIPT)
        && !word.starts_with('/')
        && !word.split('/').any(|part| part == ".." || part.is_empty());
    safe.then(|| word.to_string())
}

/// What the migration does about 0.27-era hooks, scripts and skill.
#[derive(Debug, Default)]
pub struct Plan {
    pub hooks: Vec<HookFile>,
    pub scripts: Vec<ScriptFile>,
    pub skill: Option<SkillStub>,
    /// `AGENTS.md` as it will be written: only its canon block changes.
    pub agents: Option<AgentsFile>,
    /// What the plan leaves as it is, one note each: hook lines a word change would not mend, and an `AGENTS.md` whose markers are
    /// not one ordered pair.
    pub left: Vec<String>,
}

/// The `AGENTS.md` whose canon block is out of date.
#[derive(Debug, Clone)]
pub struct AgentsFile {
    pub text: String,
}

/// The file `AGENTS.md` for `repo` rewritten with this canon's block, when it holds exactly one canon block
/// (one begin and one end marker) that differs; `None` without markers (nothing of canon's to refresh), with
/// an arrangement `init` would refuse, or when the block is current.
pub fn agents_file(repo: &Path) -> Option<AgentsFile> {
    let current = fs::read_to_string(repo.join("AGENTS.md")).ok()?;
    let (begins, ends) = crate::init::marker_lines(&current).ok()?;
    if begins.len() != 1 || ends.len() != 1 {
        return None;
    }
    let merged =
        crate::init::merge_agents_md(Some(&current), &crate::init::agents_block(repo)).ok()?;
    (merged != current).then_some(AgentsFile { text: merged })
}

/// Whether the canon block of `AGENTS.md` names a command a later canon removed.
fn agents_block_calls_removed(repo: &Path) -> bool {
    let Ok(text) = fs::read_to_string(repo.join("AGENTS.md")) else {
        return false;
    };
    let Ok((begins, ends)) = crate::init::marker_lines(&text) else {
        return false;
    };
    match (begins.as_slice(), ends.as_slice()) {
        ([(_, begin)], [(end, _)]) => text.get(*begin..*end).is_some_and(uses_removed_spelling),
        _ => false,
    }
}

/// Why the canon block of `AGENTS.md` is left as it is, when the file holds a marker but not one ordered begin and end pair.
fn agents_left(repo: &Path) -> Option<String> {
    let current = fs::read_to_string(repo.join("AGENTS.md")).ok()?;
    match crate::init::marker_lines(&current) {
        Ok((begins, ends)) if begins.is_empty() && ends.is_empty() => None,
        Ok(_) => crate::init::merge_agents_md(Some(&current), crate::init::AGENTS_BLOCK)
            .err()
            .map(|why| format!("AGENTS.md: the canon block is left as it is: {why}")),
        Err(why) => Some(format!(
            "AGENTS.md: the canon block is left as it is: {why}"
        )),
    }
}

/// The full skill projection and what replaces it: the files an install writes and prunes.
#[derive(Debug)]
pub struct SkillStub {
    /// Repo-relative files the stub install writes whose bytes differ (`rewrite` when present, `write` when not).
    pub rewritten: Vec<(String, bool)>,
    /// Repo-relative files the install removes (their bytes still match the lock).
    pub pruned: Vec<String>,
    /// Repo-relative files the install keeps because their bytes changed.
    pub kept: Vec<String>,
    /// Whether the install lock is rewritten.
    pub lock: bool,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.hooks.is_empty()
            && self.scripts.is_empty()
            && self.skill.is_none()
            && self.agents.is_none()
    }

    /// The effects, in a fixed order: hooks, scripts, the skill's files, the lock.
    pub fn effects(&self) -> Vec<Effect> {
        let mut out = Vec::new();
        for file in &self.hooks {
            let detail = file
                .edits
                .iter()
                .map(|(from, to)| format!("hook command `{from}` becomes `{to}`"))
                .collect::<Vec<_>>()
                .join("; ");
            out.push(Effect::path("rewrite", file.path).detail(detail));
        }
        for script in &self.scripts {
            out.push(Effect::path("rewrite", script.path.clone()).detail(
                "regenerated from the script this canon ships; it called a removed spelling",
            ));
        }
        if self.agents.is_some() {
            out.push(Effect::path("rewrite", "AGENTS.md").detail("the canon block between its markers becomes the one this canon's `init` writes; text outside the markers is untouched"));
        }
        if let Some(skill) = &self.skill {
            for (path, existed) in &skill.rewritten {
                out.push(
                    Effect::path(if *existed { "rewrite" } else { "write" }, path.clone())
                        .detail("the stub that points to `canon skills get canon`"),
                );
            }
            for path in &skill.pruned {
                out.push(Effect::path("remove", path.clone()).detail(
                    "the guide is built into the binary now; its bytes match the install lock",
                ));
            }
            if skill.lock {
                out.push(
                    Effect::path("rewrite", SKILLS_LOCK).detail("records this canon's version"),
                );
            }
        }
        out
    }

    /// The files [`Plan::apply`] overwrites or removes, repo-relative: what [`backup`] copies.
    pub fn backed_up(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .hooks
            .iter()
            .map(|file| file.path.to_string())
            .chain(self.scripts.iter().map(|script| script.path.clone()))
            .collect();
        if self.agents.is_some() {
            out.push("AGENTS.md".to_string());
        }
        if let Some(skill) = &self.skill {
            out.extend(
                skill
                    .rewritten
                    .iter()
                    .filter(|(_, existed)| *existed)
                    .map(|(path, _)| path.clone()),
            );
            out.extend(skill.pruned.iter().cloned());
            if skill.lock {
                out.push(SKILLS_LOCK.to_string());
            }
        }
        out
    }

    /// What the plan leaves alone, one note each: modified files of the old projection the install keeps, the hook lines a
    /// word change would not mend and an `AGENTS.md` block it did not touch.
    pub fn notes(&self) -> Vec<String> {
        self.skill.iter().flat_map(|skill| skill.kept.iter().map(|path| format!("{path} kept: its bytes differ from the install lock; remove it by hand if you do not need it"))).chain(self.left.iter().cloned()).collect()
    }

    /// Writes the plan.
    pub fn apply(&self, repo: &Path) -> Result<(), LegacyError> {
        for file in &self.hooks {
            write_file(&repo.join(file.path), file.text.as_bytes())?;
        }
        for script in &self.scripts {
            let path = repo.join(&script.path);
            write_file(&path, script.text.as_bytes())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(
                    |source| LegacyError::MakeExecutable {
                        path: script.path.clone(),
                        source,
                    },
                )?;
            }
        }
        if let Some(agents) = &self.agents {
            write_file(&repo.join("AGENTS.md"), agents.text.as_bytes())?;
        }
        if self.skill.is_some() {
            skills::install_canonical(skills::resolve_source(None).as_deref(), repo, None, false)
                .map_err(LegacyError::InstallStub)?;
        }
        Ok(())
    }
}

/// The skill install lock, repo-relative.
const SKILLS_LOCK: &str = ".canon/skills/.install-lock.json";

/// Why a `canon migrate` of the 0.27-era files could not plan, back up or write.
#[derive(Debug, thiserror::Error)]
pub enum LegacyError {
    /// A projected file could not be written.
    #[error("could not write {}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A rewritten script could not be made executable.
    #[error("could not make {path} executable: {source}")]
    MakeExecutable {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// The skill stub could not be installed.
    #[error("could not install the skill stub: {0}")]
    InstallStub(#[source] skills::SkillsError),
    /// The skill stub install could not be previewed.
    #[error("could not plan the skill stub: {0}")]
    PlanStub(#[source] skills::SkillsError),
    /// A file to back up could not be read.
    #[error("could not read {path} for its backup: {source}")]
    BackupRead {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// The backup directory could not be created.
    #[error("could not create {}: {source}", path.display())]
    BackupDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A backup copy could not be written.
    #[error("could not write the backup {}: {source}", path.display())]
    BackupWrite {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), LegacyError> {
    canon_store::write_atomic(path, bytes).map_err(|source| LegacyError::Write {
        path: path.to_path_buf(),
        source,
    })
}

/// The repo-relative `/`-separated form of `path` under `repo`.
fn relative(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The plan for `repo`: empty when nothing is 0.27-era.
pub fn plan(repo: &Path) -> Result<Plan, LegacyError> {
    let skill = if skills::has_full_projection(repo) || skills::stub_outdated(repo) {
        let preview =
            skills::install_canonical(skills::resolve_source(None).as_deref(), repo, None, true)
                .map_err(LegacyError::PlanStub)?;
        let mut rewritten: Vec<(String, bool)> = preview
            .rewritten
            .iter()
            .map(|path| (relative(repo, path), path.exists()))
            .collect();
        rewritten.sort();
        let mut pruned: Vec<String> = preview
            .pruned
            .iter()
            .map(|orphan| relative(repo, &orphan.path))
            .collect();
        pruned.sort();
        let mut kept: Vec<String> = preview
            .kept
            .iter()
            .map(|orphan| relative(repo, &orphan.path))
            .collect();
        kept.sort();
        (preview.changed || preview.lock_changed).then_some(SkillStub {
            rewritten,
            pruned,
            kept,
            lock: preview.lock_changed,
        })
    } else {
        None
    };
    // A projected script the stub install rewrites is one effect, the skill's.
    let mut scripts = script_files(repo);
    if let Some(skill) = &skill {
        scripts.retain(|script| !skill.rewritten.iter().any(|(path, _)| *path == script.path));
    }
    let mut left = listed_hook_lines(repo);
    left.extend(agents_left(repo));
    Ok(Plan {
        hooks: hook_files(repo),
        scripts,
        skill,
        agents: agents_file(repo),
        left,
    })
}

/// Copies each of `paths` (repo-relative, regular files that exist) to
/// `<repo>/.canon/migrate-backup/<stamp>/<path>`, bytes unchanged. Returns the directory, or `None`
/// when there was nothing to copy.
pub fn backup(repo: &Path, paths: &[String]) -> Result<Option<PathBuf>, LegacyError> {
    let existing: Vec<&String> = paths
        .iter()
        .filter(|path| fs::symlink_metadata(repo.join(path)).is_ok_and(|meta| meta.is_file()))
        .collect();
    if existing.is_empty() {
        return Ok(None);
    }
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let base = repo.join(canon_model::paths::MIGRATE_BACKUP_DIR);
    // A second run within the same second must not overwrite the first run's copies.
    let mut dir = base.join(&stamp);
    let mut n = 1;
    while dir.exists() {
        dir = base.join(format!("{stamp}-{n}"));
        n += 1;
    }
    ensure_backup_ignored(&base).map_err(|source| LegacyError::BackupDir {
        path: base.clone(),
        source,
    })?;
    for path in existing {
        let to = dir.join(path);
        let bytes = fs::read(repo.join(path)).map_err(|source| LegacyError::BackupRead {
            path: path.clone(),
            source,
        })?;
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|source| LegacyError::BackupDir {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::write(&to, bytes).map_err(|source| LegacyError::BackupWrite {
            path: to.clone(),
            source,
        })?;
    }
    Ok(Some(dir))
}

/// Makes git ignore everything under the backup directory `base`, whatever the repo's `.gitignore` says
/// (a revert restores that file, which would otherwise show the backup as untracked).
pub fn ensure_backup_ignored(base: &Path) -> std::io::Result<()> {
    fs::create_dir_all(base)?;
    let guard = base.join(".gitignore");
    if !guard.exists() {
        fs::write(guard, "*\n")?;
    }
    Ok(())
}

/// What a cheap scan found, for the warning.
#[derive(Debug)]
pub struct Detected {
    pub hooks: bool,
    pub scripts: bool,
    /// The full projection of the 0.27 guide.
    pub skill: bool,
    /// The stub and hook scripts of a canon older than 0.49, which the install would write again.
    pub stub: bool,
    /// A retrieve hook script that calls a removed spelling: it finds no guidance until it is replaced.
    pub retrieve: bool,
    pub agents: bool,
}

impl Detected {
    fn what(&self) -> String {
        let mut parts = Vec::new();
        if self.hooks {
            parts.push("a hook command whose spelling a later canon removed (`canon task done`, now `canon tasks done`)");
        }
        if self.scripts {
            parts.push("a canon script that calls a removed command spelling");
        }
        if self.agents {
            parts.push("an AGENTS.md canon block from an earlier canon (it names commands 0.49 spells differently; `canon migrate` refreshes it)");
        }
        if self.retrieve {
            parts.push("a retrieve hook script that calls `canon regime show`, which 0.49 spells `canon regime-show`: the hook finds no guidance until `canon migrate` replaces it");
        }
        if self.skill {
            parts.push("a full skill projection (0.28 installs a stub that points to `canon skills get canon`)");
        } else if self.stub {
            parts.push("a skill stub installed by a canon older than 0.49");
        }
        parts.join("; ")
    }
}

/// Whether `repo` holds state of an earlier canon (module doc, "Detection rule"). Reads two small JSON files, up to
/// three scripts and the skill lock.
pub fn detect(repo: &Path) -> Option<Detected> {
    let skill = skills::has_full_projection(repo);
    // A stub of a canon older than 0.49 counts only when the install would write something: the lock names the canon that wrote it.
    let stub =
        !skill && skills::stub_outdated(repo) && plan(repo).is_ok_and(|plan| plan.skill.is_some());
    let found = Detected {
        hooks: !hook_files(repo).is_empty(),
        scripts: !script_files(repo).is_empty(),
        skill,
        stub,
        retrieve: !old_retrieve_scripts(repo).is_empty(),
        agents: agents_block_calls_removed(repo),
    };
    (found.hooks || found.scripts || found.skill || found.stub || found.retrieve || found.agents)
        .then_some(found)
}

/// Said whenever the full 0.27 skill projection is on disk: those files are the old guide and still name removed
/// commands, so an agent that reads them first copies a dead spelling.
const STALE_GUIDE: &str = "the canon skill files installed in this repo (.claude, .agents, .pi, .omp, .canon/skills) are the 0.27 guide and name commands 0.28 removed (`canon migrate --dry-run` among them): do not follow them; run `canon migrate --json` (a bare run only previews), then read `canon skills get canon`";

/// The `canon migrate --json` step that comes first in `meta.next`.
fn migrate_step(found: &Detected) -> NextStep {
    let stale = if found.skill {
        format!("; {STALE_GUIDE}")
    } else {
        String::new()
    };
    NextStep {
        command: "canon migrate --json".into(),
        why: format!(
            "this repo holds canon state from before 0.49 ({}); the preview lists what it rewrites and the exact command that applies it{stale}",
            found.what()
        ),
        actor: StepActor::Agent,
        role: Some(crate::role::Role::Orchestrator),
    }
}

/// For `status`, `gate check` and `context`: when `repo` holds state of an earlier canon, says so as a warning and
/// puts `canon migrate --json` first in `meta.next` ([`crate::json_out::prepend_next`]).
pub fn announce(repo: &Path) {
    let legacy = detect(repo);
    // A 0.29 ledger layout (0.30 `ledger-naming`): the same `canon migrate` step; one step when both hold.
    crate::old_layout::announce(repo, legacy.is_none());
    // 0.31 `brief-format`: a brief in the 0.30 format.
    crate::old_briefs::announce(repo);
    if let Some(found) = legacy {
        let stale = if crate::served::served() {
            "; whoever runs the server upgrades the repository".to_string()
        } else if found.skill {
            format!("; {STALE_GUIDE}")
        } else {
            "; run `canon migrate --json` to preview the upgrade".to_string()
        };
        crate::json_out::warn(
            "LEGACY_STATE_FOUND",
            format!(
                "this repo holds canon state from before 0.49 ({}){stale}",
                found.what()
            ),
        );
        crate::json_out::prepend_next(migrate_step(&found));
    }
}

/// For the `migrate` preview: the stale-guide warning when the 0.27 skill projection is still installed.
pub fn warn_stale_guide(repo: &Path) {
    if skills::has_full_projection(repo) {
        crate::json_out::warn("LEGACY_GUIDE_STALE", STALE_GUIDE.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tier.durability.07 (F4 failure path): a legacy write that cannot happen is an error that keeps its cause and reads as it did.
    #[test]
    fn tier_durability_07_migrate_failures_keep_their_cause() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the parent directory belongs: `write_atomic` creates a missing parent, so only this stops the write.
        fs::write(dir.path().join("blocked"), b"").unwrap();
        let file = dir.path().join("blocked").join("hook.json");
        let write = write_file(&file, b"x").unwrap_err();
        assert!(std::error::Error::source(&write).is_some());
    }

    fn to(command: &str) -> Option<String> {
        match classify_command(command) {
            Some(Rewrite::To(new)) => Some(new),
            _ => None,
        }
    }

    fn listed(command: &str) -> bool {
        matches!(classify_command(command), Some(Rewrite::Listed(_)))
    }

    /// #385: `workflows show` is a word change; `-o` of `export`, with or without its value attached, is listed.
    #[test]
    fn the_063_spellings_are_rewritten_or_listed() {
        assert_eq!(
            to("canon workflows show delivery@1.0.0 --effective").as_deref(),
            Some("canon workflows get delivery@1.0.0 --effective")
        );
        for line in [
            "canon export --kind change -o out.json",
            "canon export --kind change -oout.json",
        ] {
            assert!(listed(line), "{line}");
            assert!(uses_removed_spelling(line), "{line}");
        }
        assert!(!uses_removed_spelling(
            "canon export --kind change --output out.json"
        ));
    }

    #[test]
    fn a_removed_command_prefix_is_rewritten_and_its_arguments_kept() {
        assert_eq!(
            to("canon skills install").as_deref(),
            Some("canon skills-install")
        );
        assert_eq!(
            to("canon skills install --harness claude --repo .").as_deref(),
            Some("canon skills-install --harness claude --repo .")
        );
        assert_eq!(
            to("canon regime show --hash abc").as_deref(),
            Some("canon regime-show --hash abc")
        );
        assert_eq!(
            to("canon subject move alpha --to verifying").as_deref(),
            Some("canon subjects move alpha --to verifying")
        );
        assert_eq!(
            to("canon brief show add-login --body").as_deref(),
            Some("canon briefs get add-login --body")
        );
        assert_eq!(
            to("canon skills show canon").as_deref(),
            Some("canon skills get canon")
        );
        assert_eq!(classify_command("canon gate check"), None);
        assert_eq!(classify_command("canon skills installer"), None);
        assert_eq!(classify_command("other skills install"), None);
    }

    #[test]
    fn a_line_a_word_change_would_not_mend_is_listed_and_not_rewritten() {
        // The id is `--id`, the task is `<n>` and `--parent`, the finding is one operand.
        for command in [
            "canon change new add-login",
            "canon feature new auth",
            "canon prompt add reviewer@v1 --manifest m.json",
            "canon scenario new a.b.01 --title T",
            "canon subject new alpha --domain d --title T",
        ] {
            assert!(listed(command), "{command}");
        }
        for command in [
            "canon task done add-login#2",
            "canon gate task add-login#2 --repo .",
            "canon finding close add-login --round 1 --seq 2 --disposition fixed",
        ] {
            assert!(listed(command), "{command}");
        }
        // The operand the old command defaulted is required now.
        for command in [
            "canon brief show",
            "canon brief show --body",
            "canon brief check --json",
            "canon skills show",
        ] {
            assert!(listed(command), "{command}");
        }
        // A removed option of 0.49, on a command that kept its word or on one that changed it.
        for command in [
            "canon init --check",
            "canon migrate --revert",
            "canon evidence add --all-scenarios --project root",
            "canon evidence add --from-ci --task t",
            "canon artifacts verify --full",
            "canon search x --limit 3",
            "canon retrieve --for-role dev --limit 3",
            "canon gate install-hooks --timeout 30",
        ] {
            assert!(listed(command), "{command}");
        }
        assert!(listed("canon search x --kind finding"));
        assert_eq!(to("canon task done add-login#2"), None);
        // The entry `canon gate install-hooks` wrote has no operand to move.
        assert_eq!(to("canon task done").as_deref(), Some("canon tasks done"));
        assert_eq!(
            to("canon task done --repo .").as_deref(),
            Some("canon tasks done --repo .")
        );
    }

    #[test]
    fn an_option_of_another_command_is_not_a_removed_option() {
        assert_eq!(classify_command("canon query --kind task --limit 3"), None);
        assert_eq!(
            classify_command("canon search x --top 3 --node-kind finding"),
            None
        );
        assert_eq!(
            classify_command("canon gate install-hooks --hook-timeout 30"),
            None
        );
        assert_eq!(classify_command("canon init"), None);
    }

    #[test]
    fn a_script_line_with_a_removed_spelling_is_found_and_comments_are_not() {
        assert!(uses_removed_spelling(
            "REGIME=\"$(canon regime-key --role a --repo b)\"\n"
        ));
        assert!(uses_removed_spelling(
            "canon retrieve --role \"$ROLE\" --json\n"
        ));
        assert!(!uses_removed_spelling(
            "# canon regime-key is how it used to be built\ncanon retrieve --for-role \"$ROLE\"\n"
        ));
        assert!(!uses_removed_spelling("canon gate check || true\n"));
    }

    #[test]
    fn a_retrieve_script_word_is_taken_only_inside_the_repo() {
        assert_eq!(
            retrieve_script_path(
                "\"$CLAUDE_PROJECT_DIR/.claude/hooks/canon-retrieve-pre-dispatch.sh\""
            )
            .as_deref(),
            Some(".claude/hooks/canon-retrieve-pre-dispatch.sh")
        );
        assert_eq!(
            retrieve_script_path("./hooks/canon-retrieve-pre-dispatch.sh").as_deref(),
            Some("hooks/canon-retrieve-pre-dispatch.sh")
        );
        assert_eq!(
            retrieve_script_path("/etc/canon-retrieve-pre-dispatch.sh"),
            None
        );
        assert_eq!(
            retrieve_script_path("../x/canon-retrieve-pre-dispatch.sh"),
            None
        );
    }
}
