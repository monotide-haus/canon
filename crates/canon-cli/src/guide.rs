//! The guide the binary carries (0.28 D10): the skill sources of `canon/skills/`
//! embedded at build time (`build.rs`), so `canon skills get <NAME>` prints the
//! text that matches this very binary, and `canon skills-install` writes a stub
//! that points here instead of a copy that can drift.
//!
//! A guide name (O8) is `canon` (the core guide, `SKILL.src.md`) or the stem of
//! a `reference/<stem>.md` file (`role-implementer`, `canon-gate`, ...). The
//! `scripts/**` files are not guides: they are what `skills-install` projects
//! next to the stub.

use std::sync::LazyLock;

include!(concat!(env!("OUT_DIR"), "/guide_embedded.rs"));

/// The name of the core guide.
pub const CORE: &str = "canon";

/// The core guide's path in the embedded table.
const CORE_FILE: &str = "SKILL.src.md";

const REFERENCE_DIR: &str = "reference/";
const SCRIPTS_DIR: &str = "scripts/";

/// Every embedded file as `(path relative to canon/skills, text)`, sorted by path.
pub fn files() -> &'static [(&'static str, &'static str)] {
    GUIDE_FILES
}

/// The embedded text of `path` (`SKILL.src.md`, `reference/x.md`, `scripts/x.sh`).
fn file(path: &str) -> Option<&'static str> {
    GUIDE_FILES
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, text)| *text)
}

/// The core guide: `SKILL.src.md`, frontmatter included.
pub fn core() -> &'static str {
    file(CORE_FILE).expect("the build embeds SKILL.src.md")
}

/// The references as `(stem, text)`, sorted by stem.
fn references() -> impl Iterator<Item = (&'static str, &'static str)> {
    GUIDE_FILES.iter().filter_map(|(path, text)| {
        path.strip_prefix(REFERENCE_DIR)?
            .strip_suffix(".md")
            .map(|stem| (stem, *text))
    })
}

/// The scripts to project next to the stub, as `(path relative to the skill directory, text)`.
pub fn scripts() -> impl Iterator<Item = (&'static str, &'static str)> {
    GUIDE_FILES
        .iter()
        .filter(|(path, _)| path.starts_with(SCRIPTS_DIR))
        .map(|(path, text)| (*path, *text))
}

/// The guide names: `canon`, then each reference stem in sorted order.
pub fn names() -> &'static [&'static str] {
    static NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
        std::iter::once(CORE)
            .chain(references().map(|(stem, _)| stem))
            .collect()
    });
    &NAMES
}

/// The guide `name` names, or `None` for a name that is not embedded.
pub fn guide(name: &str) -> Option<&'static str> {
    if name == CORE {
        return Some(core());
    }
    references()
        .find(|(stem, _)| *stem == name)
        .map(|(_, text)| text)
}

/// What an agent has to know in a repository whose records are on a canon server: the text of that section of the storage guide.
pub fn on_a_server() -> &'static str {
    guide("canon-storage")
        .and_then(|text| text.split_once("\n## On a canon server\n"))
        .map(|(_, rest)| {
            rest.split_once("\n## ")
                .map_or(rest, |(section, _)| section)
        })
        .expect("the storage guide has the section")
        .trim()
}

/// The core guide followed by every reference, each after a rule and a comment naming its file.
pub fn full() -> String {
    let mut out = String::from(core());
    for (stem, text) in references() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("\n---\n\n<!-- reference/{stem}.md -->\n\n"));
        out.push_str(text);
    }
    out
}

/// The `---` frontmatter block of `source` (both fences, a trailing newline), or `None` without one.
fn frontmatter(source: &str) -> Option<&str> {
    let rest = source.strip_prefix("---\n")?;
    let end = rest.find("\n---\n")?;
    Some(&source[..4 + end + 5])
}

/// The `description` of the guide `name` (`skills list`, `skills get`): its frontmatter's `description:` when it has one, else the first
/// line of prose after its title, with Markdown emphasis and code marks kept as written. `None` for a name that is not embedded.
pub fn description(name: &str) -> Option<String> {
    let text = guide(name)?;
    if let Some(line) = frontmatter(text).and_then(|block| {
        block
            .lines()
            .find_map(|line| line.strip_prefix("description:"))
    }) {
        return Some(line.trim().trim_matches('"').to_string());
    }
    let body = frontmatter(text).map_or(text, |block| &text[block.len()..]);
    let line = body.lines().map(str::trim).find(|line| {
        !line.is_empty()
            && !line.starts_with('#')
            && !line.starts_with("<!--")
            && !line.starts_with("```")
            && !line.starts_with('|')
    });
    let title = body
        .lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(str::trim);
    let mut out = line.or(title).unwrap_or(name).to_string();
    if out.chars().count() > 1024 {
        out = out.chars().take(1021).collect::<String>() + "...";
    }
    Some(out)
}

/// What canon is, the loop in five lines and where the rest lives: the body of every stub.
fn stub_body(version: &str) -> String {
    format!(
        "
# Canon

This repo is managed with canon (canon {version}). Canon records the work as evidence and a gate grades it. This file is a stub: the full guide is built into the `canon` binary, so it always matches the version you run.

## The loop

1. Brief: write it, run `canon briefs check <slug>`, then show it to the human (`canon briefs get <slug> --body`), ask with the harness question tool, and record only their explicit approval (`canon briefs approve ... --relayed-via <tool> --relay-ref <source>`).
2. Spec: add the subject and its scenarios, failure paths included (`canon subjects create`, `canon scenarios create`).
3. Build the change in small units, one scenario at a time.
4. Evidence: record each result with `canon evidence add`; a different agent reviews it (`canon reviews scenario`).
5. Finish: `canon gate check` is clean and `canon status` names no next step.

## The rest comes from the binary

- Run `canon skills get canon` for the full guide (`--full` appends every reference).
- If `canon.yaml` has a `remote:` block, the records are on a canon server and not in `.canon/` here: read \"On a canon server\" in `canon skills get canon-storage` first.
- Run `canon skills get role-implementer` for your role (also `role-planner`, `role-reviewer`, `role-orchestrator`).
- Never guess an argument: your role guide's Commands block lists every argument of every operation the role uses; ask `canon schema <operation>` only for an operation it does not list, or after an `INPUT_INVALID` refusal.
- Human-only acts (`canon briefs approve`, `canon policy approve`, `canon divergences accept`, `canon changes drop`, `canon changes defer`, `canon changes reopen`, a `canon migrate --commit` that re-binds `Approved:` lines): show the human what they approve (`canon briefs get <slug> --body`, to their own view, never retyped), ask with the harness question tool (`ask` in omp, `AskUserQuestion` in Claude Code, otherwise in the chat), count only an explicit approval, then record it with `--relayed-via <tool> --relay-ref <source>`; never remove your role to get past the refusal (`canon skills get role-planner` has the steps).
- Delegated approval: when the owner delegated the approval of briefs to your role (`delegation:` in the approved `.canon/policy.yaml`; `canon status` names the steps), no human's answer is needed: an independent reviewer records `canon reviews brief`, and the orchestrator runs `canon briefs approve <slug> --as orchestrator --actor <your actor id> --delegated` once the latest review is a clean approve (`canon skills get role-orchestrator`).
"
    )
}

/// The `SKILL.md` stub `canon skills-install` writes: `source`'s frontmatter (so harnesses still route to the
/// skill by its name and description) and the stub body carrying `version`.
pub fn stub(source: &str, version: &str) -> String {
    let mut out = frontmatter(source).unwrap_or("---\nname: canon\ndescription: Use for build, implement, change and fix requests in a repo that has canon.yaml.\n---\n").to_string();
    out.push_str(&stub_body(version));
    out
}
