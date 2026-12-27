//! `briefs.require_refs` (0.56 `canon-0-56-brief-design-refs`): a feature brief must cite the part of the design it builds, the
//! module of the module map it belongs to, and the code it brings over.
//!
//! # The setting
//! `canon.yaml`'s `briefs.require_refs` has three optional parts; a part that is absent checks nothing:
//!
//! - `design`: `paths` (a non-empty list of path globs, matched at the repository root), `anchor` (default `false`) and
//!   `pin` (absent, or `default-branch`).
//! - `modules`: `map`, `<file>#<anchor>`: the first fenced `yaml` block after that anchor lists the modules, as
//!   `modules[].name` or, for a mapping of names, its top-level keys.
//! - `imports`: `required` (default `true`).
//!
//! The section is validated when it is read: an unknown key, an empty `paths`, a `map` whose file, anchor or block is not there is
//! `CONFIG_INVALID` (reason `BRIEFS`) naming the key, so a typo fails closed ([`RequireRefs::load`]).
//!
//! # The three rules
//! Read by [`Refs::check`] over a `kind: feature` brief; the findings are whole-brief findings (`section: brief` in `waive:`):
//!
//! - `brief.design-ref`: a link in the `Source:` line or the `## Materials` section, as a markdown link `[text](path#anchor)` or a
//!   bare `path#anchor`, to a file matching `design.paths`; with `anchor: true` the link carries `#anchor` and the file has it
//!   (an explicit `{#id}` on a heading, an `<a id>` or `<a name>`, or the GitHub slug of a heading, Unicode letters kept).
//! - `brief.module-place`: the frontmatter `modules:` lists at least one name, each a module of the map.
//! - `brief.imports`: the frontmatter `imports:` is a non-empty list of `<repo>@<sha>:<path>` (`<sha>` seven or more lowercase hex
//!   characters) or `{ none: "<one-line reason>" }`. canon does not read the other repository.
//!
//! # A pinned design (0.62)
//! A design block that is active for the brief (the top one, or a matched conditional rule's) and has `pin:
//! default-branch` turns the pin on. A file such a block covers is cited `path@commit#anchor`, and every citation of it
//! is judged once, at the commit, against the default branch of `origin` as the clone records it
//! ([`crate::brief_pin`]); the checked-out copy is not read, and the other blocks covering the file accept the same
//! citation. With the pin on, only the one `Source:` line above the first section is read, as the contract has it.
//!
//! # An approved brief
//! On an approved, unedited brief nothing blocks: a missing citation is skipped, so a brief approved before the setting stays
//! clean, and a citation that is there and no longer holds (a file or anchor gone, a pin that fails, a module gone from
//! the map, a malformed `imports:`) is an advisory. A citation that names no commit is checked against the checked-out
//! files, as without the pin. An approval records the pinned citations it read; a brief that now lists others draws
//! `brief.pins-changed`. `canon briefs check` of an edited contract, and an approval of it, read every configured blocker again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_ingest::brief::{Brief, Frontmatter, Imports};
use canon_model::path_glob;
use serde_yaml::Value;

use crate::brief_pin::{Pin, PinJudge};
use crate::cli_error::CliError;

/// The advisory of a configured design path that matches no tracked file.
pub(crate) const DESIGN_PATH_RULE: &str = "brief.design-path";

/// The advisory of an approved brief whose pinned citations differ from the approved ones. It is raised after the
/// waivers are applied, so none hides it.
pub(crate) const PINS_CHANGED_RULE: &str = "brief.pins-changed";

/// The key of the section, as the messages name it.
const SECTION: &str = "briefs.require_refs";

// ───────────────────────────── the setting ─────────────────────────────

/// `briefs.require_refs.design`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Design {
    pub paths: Vec<String>,
    pub anchor: bool,
    /// `pin: default-branch`: a citation of these files carries a commit of the remote default branch.
    pub pin: bool,
}

impl Design {
    /// Whether one of the block's globs matches `path`.
    fn covers(&self, path: &str) -> bool {
        self.paths.iter().any(|glob| glob_matches(glob, path))
    }
}

/// `briefs.require_refs.modules`, with the module names read from the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleMap {
    pub file: String,
    pub anchor: String,
    pub names: Vec<String>,
}

/// `briefs.require_refs.conditional[]` (0.59).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalRule {
    pub id: String,
    pub when_touches: Vec<String>,
    pub design: Option<Design>,
    pub required_sections: Vec<String>,
}

/// The validated `briefs.require_refs` section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequireRefs {
    pub design: Option<Design>,
    pub modules: Option<ModuleMap>,
    /// `imports.required`: the part is present and not switched off.
    pub imports: bool,
    /// Conditional reference and section rules activated by frontmatter `touches:` (0.59).
    pub conditional: Vec<ConditionalRule>,
}

/// What is wrong with the section: the key and the problem, in one line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("canon.yaml `{key}`: {problem}")]
pub struct Problem {
    pub key: String,
    pub problem: String,
}

fn problem(key: impl Into<String>, problem: impl Into<String>) -> Problem {
    Problem {
        key: key.into(),
        problem: problem.into(),
    }
}

impl Problem {
    /// The refusal: `CONFIG_INVALID`, reason `BRIEFS`; nothing was read of any brief.
    fn refusal(&self) -> CliError {
        crate::cli_error::refused("CONFIG_INVALID", self.to_string())
            .reason("BRIEFS")
            .hint(atip::Hint::text(format!("fix `{}` in {} (`{SECTION}` takes `design` {{ paths, anchor, pin }}, `modules` {{ map }} and `imports` {{ required }}), then run the command again", self.key, crate::served::place("canon.yaml", "canon.yaml"))))
    }
}

/// The keys of `map`, each of which must be in `allowed`.
fn only_keys(map: &serde_yaml::Mapping, key: &str, allowed: &[&str]) -> Result<(), Problem> {
    for name in map.keys() {
        match name.as_str() {
            Some(name) if allowed.contains(&name) => {}
            Some(name) => {
                return Err(problem(
                    format!("{key}.{name}"),
                    format!(
                        "is not a key canon reads; the keys of `{key}` are {}",
                        allowed
                            .iter()
                            .map(|a| format!("`{a}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ))
            }
            None => return Err(problem(key, "has a key that is not text")),
        }
    }
    Ok(())
}

fn mapping<'v>(value: &'v Value, key: &str) -> Result<&'v serde_yaml::Mapping, Problem> {
    value
        .as_mapping()
        .ok_or_else(|| problem(key, "must be a mapping"))
}

fn flag(map: &serde_yaml::Mapping, key: &str, name: &str, default: bool) -> Result<bool, Problem> {
    match map.get(name) {
        None => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(problem(
            format!("{key}.{name}"),
            "must be `true` or `false`",
        )),
    }
}

/// `file#anchor` split at the first `#`; both parts must say something.
fn file_and_anchor(raw: &str) -> Option<(&str, &str)> {
    let (file, anchor) = raw.split_once('#')?;
    (!file.trim().is_empty() && !anchor.trim().is_empty()).then_some((file.trim(), anchor.trim()))
}

impl RequireRefs {
    /// The section of `canon.yaml` under `repo`: `None` when the file or the section is not there.
    pub fn load(repo: &Path) -> Result<Option<RequireRefs>, CliError> {
        if let Some(doc) = crate::one_answer::config(repo) {
            return Self::from_value(repo, &doc).map_err(|p| p.refusal());
        }
        let path = repo.join("canon.yaml");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(crate::read_cause::config_error(format!(
                    "cannot read `{}`: {e}",
                    path.display()
                )))
            }
        };
        let doc = crate::one_answer::parse_config(&text).map_err(|e| {
            crate::read_cause::config_error(format!("canon.yaml does not parse: {e}"))
        })?;
        Self::from_value(repo, &doc).map_err(|p| p.refusal())
    }

    /// [`Self::load`] over the parsed `canon.yaml`; the files the section names are read from `repo`.
    pub fn from_value(repo: &Path, doc: &Value) -> Result<Option<RequireRefs>, Problem> {
        let briefs = match doc.get("briefs") {
            None | Some(Value::Null) => return Ok(None),
            Some(briefs) => mapping(briefs, "briefs")?,
        };
        only_keys(briefs, "briefs", &["require_refs"])?;
        let section = match briefs.get("require_refs") {
            None | Some(Value::Null) => return Ok(None),
            Some(section) => mapping(section, SECTION)?,
        };
        only_keys(
            section,
            SECTION,
            &["design", "modules", "imports", "conditional"],
        )?;
        let mut refs = RequireRefs::default();
        if let Some(design) = section.get("design") {
            refs.design = Some(design_of(design, &format!("{SECTION}.design"))?);
        }
        if let Some(modules) = section.get("modules") {
            refs.modules = Some(module_map_of(repo, modules)?);
        }
        if let Some(imports) = section.get("imports") {
            let key = format!("{SECTION}.imports");
            refs.imports = match imports {
                Value::Null => true,
                other => {
                    let map = mapping(other, &key)?;
                    only_keys(map, &key, &["required"])?;
                    flag(map, &key, "required", true)?
                }
            };
        }
        if let Some(conditional) = section.get("conditional") {
            refs.conditional = conditional_of(conditional)?;
        }
        Ok(Some(refs))
    }
}

fn conditional_of(value: &Value) -> Result<Vec<ConditionalRule>, Problem> {
    let key = format!("{SECTION}.conditional");
    let Some(items) = value.as_sequence() else {
        return Err(problem(key, "must be a list of conditional rules"));
    };
    let id_re = regex::Regex::new(canon_model::files::workflow::ID_PATTERN).ok();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let item_key = format!("{key}[{i}]");
        let map = mapping(item, &item_key)?;
        only_keys(
            map,
            &item_key,
            &["id", "when_touches", "design", "required_sections"],
        )?;
        let id_key = format!("{item_key}.id");
        let id = match map.get("id").and_then(Value::as_str) {
            Some(raw)
                if !raw.is_empty()
                    && raw.len() <= canon_model::files::workflow::ID_MAX_LENGTH
                    && id_re.as_ref().is_none_or(|re| re.is_match(raw)) =>
            {
                raw.to_string()
            }
            _ => {
                return Err(problem(
                    id_key,
                    "is required and must be a kebab-case id (1..=60 chars)",
                ));
            }
        };
        if !seen.insert(id.clone()) {
            return Err(problem(
                id_key,
                format!("duplicate conditional rule id `{id}`"),
            ));
        }
        let wt_key = format!("{item_key}.when_touches");
        let when_touches = match map.get("when_touches") {
            Some(Value::Sequence(globs)) if !globs.is_empty() => {
                let mut list = Vec::with_capacity(globs.len());
                for (j, entry) in globs.iter().enumerate() {
                    let Some(raw) = entry.as_str() else {
                        return Err(problem(
                            format!("{wt_key}[{j}]"),
                            "must be a repository-relative path glob string",
                        ));
                    };
                    if let Err(msg) = crate::workflow::define::validate_glob_pattern(raw) {
                        return Err(problem(format!("{wt_key}[{j}]"), msg));
                    }
                    list.push(raw.to_string());
                }
                list
            }
            _ => {
                return Err(problem(
                    wt_key,
                    "is required and must be a non-empty list of repository-relative path globs",
                ));
            }
        };
        let design = match map.get("design") {
            None | Some(Value::Null) => None,
            Some(val) => Some(design_of(val, &format!("{item_key}.design"))?),
        };
        let required_sections = match map.get("required_sections") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Sequence(entries)) => {
                let mut list = Vec::with_capacity(entries.len());
                for (j, entry) in entries.iter().enumerate() {
                    let Some(title) = entry.as_str().map(str::trim).filter(|s| !s.is_empty())
                    else {
                        return Err(problem(
                            format!("{item_key}.required_sections[{j}]"),
                            "must be a non-empty heading title",
                        ));
                    };
                    list.push(title.to_string());
                }
                list
            }
            Some(_) => {
                return Err(problem(
                    format!("{item_key}.required_sections"),
                    "must be a list of non-empty heading titles",
                ));
            }
        };
        if design.is_none() && required_sections.is_empty() {
            return Err(problem(
                item_key,
                "must set `design` and/or a non-empty `required_sections` list",
            ));
        }
        out.push(ConditionalRule {
            id,
            when_touches,
            design,
            required_sections,
        });
    }
    Ok(out)
}

fn design_of(value: &Value, key: &str) -> Result<Design, Problem> {
    let map = mapping(value, key)?;
    only_keys(map, key, &["paths", "anchor", "pin"])?;
    let paths_key = format!("{key}.paths");
    let paths = match map.get("paths") {
        None | Some(Value::Null) => {
            return Err(problem(
                paths_key,
                "is required: a list of path globs of the design files",
            ))
        }
        Some(Value::Sequence(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::trim)
                    .filter(|glob| !glob.is_empty())
                    .map(str::to_string)
            })
            .collect::<Option<Vec<String>>>()
            .ok_or_else(|| {
                problem(
                    paths_key.clone(),
                    "must be a list of path globs, none of them empty",
                )
            })?,
        Some(_) => return Err(problem(paths_key, "must be a list of path globs")),
    };
    if paths.is_empty() {
        return Err(problem(
            paths_key,
            "is empty: list at least one path glob of the design files",
        ));
    }
    let pin = match map.get("pin") {
        None => false,
        Some(Value::String(to)) if to == "default-branch" => true,
        Some(_) => {
            return Err(problem(
                format!("{key}.pin"),
                "must be `default-branch`, or be left out",
            ))
        }
    };
    Ok(Design {
        paths,
        anchor: flag(map, key, "anchor", false)?,
        pin,
    })
}

fn module_map_of(repo: &Path, value: &Value) -> Result<ModuleMap, Problem> {
    let key = format!("{SECTION}.modules");
    let map = mapping(value, &key)?;
    only_keys(map, &key, &["map"])?;
    let map_key = format!("{key}.map");
    let raw = match map.get("map") {
        Some(Value::String(raw)) => raw,
        None | Some(Value::Null) => {
            return Err(problem(
                map_key,
                "is required: `<file>#<anchor>` of the module map",
            ))
        }
        Some(_) => return Err(problem(map_key, "must be text, `<file>#<anchor>`")),
    };
    let Some((file, anchor)) = file_and_anchor(raw) else {
        return Err(problem(
            map_key,
            format!("`{raw}` is not `<file>#<anchor>`"),
        ));
    };
    let Some(resolved) = normalize(file) else {
        return Err(problem(
            map_key,
            format!("`{file}` is outside the repository"),
        ));
    };
    let text = crate::git_rev::read_text(repo, &resolved).map_err(|e| {
        problem(
            map_key.clone(),
            format!("the file `{file}` cannot be read: {e}"),
        )
    })?;
    let anchors = anchors_of(&text);
    let Some(at) = anchors
        .iter()
        .find(|(id, _)| id == anchor)
        .map(|(_, at)| *at)
    else {
        return Err(problem(
            map_key,
            format!("the anchor `#{anchor}` is not in `{file}`"),
        ));
    };
    let Some(block) = yaml_block_after(&text, at) else {
        return Err(problem(
            map_key,
            format!("no fenced `yaml` block follows `#{anchor}` in `{file}`"),
        ));
    };
    let doc: Value = serde_yaml::from_str(&block).map_err(|e| {
        problem(
            map_key.clone(),
            format!("the `yaml` block after `#{anchor}` in `{file}` does not parse: {e}"),
        )
    })?;
    let names = module_names(&doc);
    if names.is_empty() {
        return Err(problem(map_key, format!("the `yaml` block after `#{anchor}` in `{file}` lists no module (`modules[].name`, or a mapping of names)")));
    }
    Ok(ModuleMap {
        file: file.to_string(),
        anchor: anchor.to_string(),
        names,
    })
}

/// The module names a map block lists: `modules[].name`, or the top-level keys of a mapping of names.
fn module_names(doc: &Value) -> Vec<String> {
    let Some(top) = doc.as_mapping() else {
        return Vec::new();
    };
    match top.get("modules") {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(|item| item.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect(),
        _ => top
            .keys()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
    }
}

// ───────────────────────────── files and anchors ─────────────────────────────

/// A repository-relative path with `/` separators and no `.` or `..` part; `None` when it climbs out of the repository.
pub(crate) fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// The GitHub slug of a heading's text: inline links and tags dropped, lowercased, letters, digits, `_` and `-` kept, a space is a `-`.
fn slug(heading: &str) -> String {
    let mut plain = String::with_capacity(heading.len());
    let mut rest = heading;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after
            .find("](")
            .and_then(|mid| after[mid + 2..].find(')').map(|end| (mid, mid + 2 + end)));
        if let Some((mid, end)) = link {
            plain.push_str(&rest[..open]);
            plain.push_str(&after[..mid]);
            rest = &after[end + 1..];
        } else {
            plain.push_str(&rest[..=open]);
            rest = after;
        }
    }
    plain.push_str(rest);
    let mut tagless = String::with_capacity(plain.len());
    let mut in_tag = false;
    for c in plain.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => tagless.push(c),
            _ => {}
        }
    }
    let mut out = String::with_capacity(tagless.len());
    for c in tagless.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        } else if c.is_whitespace() {
            out.push('-');
        }
    }
    out
}

/// A heading line's text and its explicit `{#id}`: `## Title {#id}` is `("Title", Some("id"))`.
fn heading_of(line: &str) -> Option<(String, Option<String>)> {
    let trimmed = line.trim_end();
    let indent = trimmed.len() - trimmed.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let body = &trimmed[indent..];
    let hashes = body.len() - body.trim_start_matches('#').len();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &body[hashes..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut text = rest.trim();
    let closing = text.trim_end_matches('#');
    if closing.len() < text.len() && (closing.is_empty() || closing.ends_with([' ', '\t'])) {
        text = closing.trim_end();
    }
    Some(match id_at_end(text) {
        Some((title, id)) => (title.to_string(), Some(id.to_string())),
        None => (text.to_string(), None),
    })
}

/// The explicit id `{#id}` a heading's text ends in, and the text before it.
pub(crate) fn id_at_end(text: &str) -> Option<(&str, &str)> {
    let open = text.rfind("{#")?;
    let id = text[open + 2..].strip_suffix('}')?;
    (!id.is_empty() && !id.contains(char::is_whitespace)).then(|| (text[..open].trim_end(), id))
}

/// The values of the `id` and `name` attributes of the `<a ...>` tags of a line.
fn html_anchors(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lower = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<a") {
        let start = from + at + 2;
        from = start;
        if !lower[start..].starts_with(char::is_whitespace) {
            continue;
        }
        let end = lower[start..].find('>').map_or(line.len(), |e| start + e);
        let tag = &line[start..end];
        let tag_lower = &lower[start..end];
        for attr in ["id", "name"] {
            let mut search = 0;
            while let Some(hit) = tag_lower[search..].find(attr) {
                let at = search + hit;
                search = at + attr.len();
                let before_ok = tag_lower[..at].ends_with(char::is_whitespace);
                let after = tag[at + attr.len()..].trim_start();
                if !before_ok {
                    continue;
                }
                let Some(value) = after.strip_prefix('=').map(str::trim_start) else {
                    continue;
                };
                let Some(quote) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                    continue;
                };
                if let Some(close) = value[1..].find(quote) {
                    found.push(value[1..=close].to_string());
                }
            }
        }
    }
    found
}

/// The lines of a markdown file outside its fenced blocks, each with its 0-based index.
fn outside_fences(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut fence: Option<(char, usize)> = None;
    text.lines().enumerate().filter(move |(_, line)| {
        match (fence, canon_ingest::markdown::fence_of(line)) {
            (None, Some((ch, run, _))) => fence = Some((ch, run)),
            (Some((open_ch, open_run)), Some((ch, run, true)))
                if ch == open_ch && run >= open_run =>
            {
                fence = None;
            }
            (Some(_), _) => {}
            (None, None) => return true,
        }
        false
    })
}

/// One heading of a markdown file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heading {
    /// 0-based.
    pub line: usize,
    /// `##` is 2.
    pub level: usize,
    pub title: String,
    /// The explicit `{#id}`.
    pub id: Option<String>,
}

/// The headings of a markdown file, those in a fenced block or an HTML comment left out. A byte order mark before the first
/// one is no part of it.
pub(crate) fn headings_of(text: &str) -> Vec<Heading> {
    canon_ingest::markdown::text_lines(text.strip_prefix('\u{feff}').unwrap_or(text))
        .filter_map(|(line, content)| {
            let level = heading_level(content)?;
            let (title, id) = heading_of(content)?;
            Some(Heading {
                line,
                level,
                title,
                id,
            })
        })
        .collect()
}

/// The parts of files the brief `text` in the directory `brief_dir` links in its `Source:` line and `## Materials`, each as
/// its path from the repository's root and the anchor. A commit a citation is pinned to is left out.
pub(crate) fn linked_parts(brief_dir: &str, text: &str) -> Vec<(String, String)> {
    let brief = canon_ingest::brief::parse(text);
    let source = canon_ingest::markdown::field_index(text, "Source:");
    cited_targets(&brief, source)
        .iter()
        .filter_map(|(_, target)| {
            let (path, anchor) = file_and_anchor(target)?;
            let path = match path.rsplit_once('@') {
                Some((path, rev)) if crate::brief_pin::is_commit_id(rev) => path,
                _ => path,
            };
            Some((resolve_from(brief_dir, path)?, percent_decoded(anchor)))
        })
        .collect()
}

/// The words with a `#` in the `Source:` line and `## Materials` of the brief `text`: what may name an item as
/// `<source>#<id>`.
pub(crate) fn cited_words(text: &str) -> Vec<String> {
    let brief = canon_ingest::brief::parse(text);
    let source = canon_ingest::markdown::field_index(text, "Source:");
    let materials = brief.sections.iter().filter(|s| s.key == "materials");
    source
        .and_then(|index| brief.lines.get(index))
        .into_iter()
        .chain(materials.flat_map(|section| brief.section_lines(section).iter().skip(1)))
        .flat_map(|line| {
            line.text
                .split(|c: char| c.is_whitespace() || "()[]{}<>,;\"'`|*".contains(c))
        })
        .filter(|word| word.contains('#'))
        .map(str::to_string)
        .collect()
}

/// The `(line, target)` of every link in the line at `source` and in the `## Materials` sections.
fn cited_targets(brief: &Brief, source: Option<usize>) -> Vec<(usize, String)> {
    let mut targets: Vec<(usize, String)> = Vec::new();
    if let Some(line) = source.and_then(|index| brief.lines.get(index)) {
        targets.extend(link_targets(&line.text).into_iter().map(|t| (line.no, t)));
    }
    for section in brief.sections.iter().filter(|s| s.key == "materials") {
        for line in brief.section_lines(section).iter().skip(1) {
            targets.extend(link_targets(&line.text).into_iter().map(|t| (line.no, t)));
        }
    }
    targets
}

/// The path from the repository's root of a link in a brief of the directory `brief_dir`; `None` for a URL and for a path
/// that climbs out.
fn resolve_from(brief_dir: &str, path: &str) -> Option<String> {
    if path.is_empty() || path.contains("://") || path.starts_with("mailto:") {
        return None;
    }
    if path.starts_with("../") {
        normalize(&format!("{brief_dir}/{path}"))
    } else {
        normalize(path)
    }
}

/// The anchors of a markdown file with the 0-based line each is on: an explicit `{#id}` and the GitHub slug of every heading outside
/// a fence (a repeated slug gets `-1`, `-2`, ... as GitHub gives it), and the `id` or `name` of an `<a>` tag.
pub fn anchors_of(text: &str) -> Vec<(String, usize)> {
    let mut anchors: Vec<(String, usize)> = Vec::new();
    let mut slugs: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (index, line) in outside_fences(text) {
        if let Some((heading, explicit)) = heading_of(line) {
            if let Some(id) = explicit {
                anchors.push((id, index));
            }
            let base = slug(&heading);
            if base.is_empty() {
                continue;
            }
            let seen = slugs.entry(base.clone()).or_insert(0);
            let unique = if *seen == 0 {
                base
            } else {
                format!("{base}-{seen}")
            };
            *seen += 1;
            anchors.push((unique, index));
        }
        for id in html_anchors(line) {
            anchors.push((id, index));
        }
    }
    anchors
}

/// The level of an ATX heading line (`##` is 2), `None` for any other line.
fn heading_level(line: &str) -> Option<usize> {
    heading_of(line)?;
    let body = line.trim_start_matches(' ');
    Some(body.len() - body.trim_start_matches('#').len())
}

/// The first fenced `yaml` block after line `after` (0-based) of `text`, within the anchor's section: the search ends at the next heading of
/// the same or a higher level than the anchor's own (the heading at `after`, or the one an `<a id>` line above it names); other fences are
/// skipped whole.
fn yaml_block_after(text: &str, after: usize) -> Option<String> {
    let all: Vec<&str> = text.lines().collect();
    let (start, level) = match all.get(after).copied().and_then(heading_level) {
        Some(level) => (after + 1, Some(level)),
        None => match all
            .iter()
            .enumerate()
            .skip(after + 1)
            .find(|(_, line)| !line.trim().is_empty())
        {
            Some((index, line)) => match heading_level(line) {
                Some(level) => (index + 1, Some(level)),
                None => (after + 1, None),
            },
            None => (after + 1, None),
        },
    };
    let mut lines = all.into_iter().skip(start);
    while let Some(line) = lines.next() {
        let Some((ch, run, _)) = canon_ingest::markdown::fence_of(line) else {
            if level.is_some_and(|own| heading_level(line).is_some_and(|next| next <= own)) {
                return None;
            }
            continue;
        };
        let info = line.trim_start().trim_start_matches(ch).trim();
        let is_yaml = info.split_whitespace().next() == Some("yaml");
        let mut block = String::new();
        for inner in lines.by_ref() {
            if canon_ingest::markdown::fence_of(inner)
                .is_some_and(|(c, r, closing)| closing && c == ch && r >= run)
            {
                break;
            }
            if is_yaml {
                block.push_str(inner);
                block.push('\n');
            }
        }
        if is_yaml {
            return Some(block);
        }
    }
    None
}

/// `%XX` escapes of a link fragment decoded (a Korean anchor copied from a browser's address bar is written that way).
pub(crate) fn percent_decoded(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| {
                raw.get(i + 1..i + 3)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            })
            .flatten();
        if let Some(byte) = escaped {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

// ───────────────────────────── the check ─────────────────────────────

/// What a rule found, before [`crate::brief_check`] gives it a severity: a blocker, or an advisory when the brief is approved and the
/// citation is there but no longer holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefFinding {
    pub rule: &'static str,
    pub advisory: bool,
    pub line: usize,
    pub excerpt: String,
    pub hint: String,
    pub matched: Option<String>,
    /// A citation of a pinned file that fails: no new approval is recorded over it.
    pub failed_pin: bool,
}

/// What [`Refs::check`] found.
#[derive(Debug)]
pub struct RefCheck {
    pub findings: Vec<RefFinding>,
    /// The pinned citations read, `path@commit#anchor` sorted: `Some` when a pin is on for the brief.
    pub pins: Option<Vec<String>>,
    /// The [`PINS_CHANGED_RULE`] advisory, kept apart from `findings` because no waiver applies to it.
    pub changed: Option<RefFinding>,
}

/// The setting, and what it is checked against: the repository, the directory of the brief (for `../` links) and whether the brief is
/// approved and unedited.
#[derive(Debug, Clone)]
pub struct Refs {
    config: RequireRefs,
    repo: PathBuf,
    /// The brief's directory, relative to the repository, `/`-separated.
    brief_dir: String,
    approved: bool,
    /// The pinned citations the head approval recorded, when it recorded any list.
    approved_pins: Option<Vec<String>>,
    /// The design paths are held against the files git tracks: by the commands that judge one brief.
    check_paths: bool,
}

/// The links of the `Source:` line and the `## Materials` sections: what every design block reads.
#[derive(Default)]
struct Citations {
    /// The 0-based index of the `Source:` line read.
    source: Option<usize>,
    /// `(line, target)` of every link.
    targets: Vec<(usize, String)>,
}

/// The state of one check with a pin on.
struct Pinning<'a> {
    /// The active design blocks, the top one first.
    blocks: Vec<&'a Design>,
    judge: PinJudge<'a>,
    /// The pinned citations read, each with the line it is first on.
    read: BTreeMap<String, usize>,
}

impl<'a> Pinning<'a> {
    /// The block that judges the pinned citations of `path`: the first pinned one that covers it.
    fn owner(&self, path: &str) -> Option<&'a Design> {
        self.blocks
            .iter()
            .copied()
            .find(|block| block.pin && block.covers(path))
    }

    fn anchor_required(&self, path: &str) -> bool {
        self.blocks
            .iter()
            .any(|block| block.anchor && block.covers(path))
    }
}

/// One link of the `Source:` line or the `## Materials` section that names a design file.
struct DesignLink<'c> {
    line: usize,
    written: &'c str,
    path: String,
    /// The commit of a citation of a pinned file.
    rev: Option<&'c str>,
    fragment: Option<String>,
}

impl Refs {
    /// The setting of the repository's `canon.yaml` for the brief at `brief_path`; `None` when the repository requires nothing.
    pub fn load(repo: &Path, brief_path: &Path, approved: bool) -> Result<Option<Refs>, CliError> {
        let Some(config) = RequireRefs::load(repo)? else {
            return Ok(None);
        };
        let dir = brief_path.parent().unwrap_or(brief_path);
        let brief_dir = dir
            .strip_prefix(repo)
            .unwrap_or(dir)
            .to_string_lossy()
            .replace('\\', "/");
        Ok(Some(Refs {
            config,
            repo: repo.to_path_buf(),
            brief_dir,
            approved,
            approved_pins: None,
            check_paths: false,
        }))
    }

    /// Holds an approved brief's pinned citations against the ones `head`, its approval record, read.
    #[must_use]
    pub fn with_approval(mut self, head: Option<&canon_model::ChangeState>) -> Self {
        self.approved_pins = head
            .and_then(|head| head.brief_read.as_ref())
            .and_then(|read| read.pins.clone());
        self
    }

    /// Also says each design path that matches no tracked file (`canon briefs check` and `approve`).
    #[must_use]
    pub fn with_path_check(mut self) -> Self {
        self.check_paths = true;
        self
    }

    /// The `## ` titles the conditional rules require of a brief: each is a contract section of it.
    pub fn required_sections(&self) -> Vec<String> {
        self.config
            .conditional
            .iter()
            .flat_map(|rule| rule.required_sections.iter().cloned())
            .collect()
    }

    /// The findings of the rules over the brief `text` (already parsed as `brief`).
    pub fn check(&self, text: &str, brief: &Brief) -> RefCheck {
        let mut out = Vec::new();
        let frontmatter = brief.frontmatter.as_ref();
        let matched = self.matched_rules(frontmatter);
        let blocks: Vec<&Design> = self
            .config
            .design
            .iter()
            .chain(matched.iter().filter_map(|rule| rule.design.as_ref()))
            .collect();
        if self.check_paths {
            self.unmatched_paths(&blocks, &mut out);
        }
        let pinned = blocks.iter().any(|block| block.pin);
        let citations = if blocks.is_empty() {
            Citations::default()
        } else {
            self.citations(text, brief, pinned)
        };
        let mut pinning = pinned.then(|| Pinning {
            blocks,
            judge: PinJudge::new(&self.repo),
            read: BTreeMap::new(),
        });
        if let Some(design) = &self.config.design {
            let rule = ("brief.design-ref", None);
            self.design_with_rule(design, &citations, pinning.as_mut(), rule, &mut out);
        }
        if let Some(map) = &self.config.modules {
            self.modules(map, frontmatter, &mut out);
        }
        if self.config.imports {
            self.imports(frontmatter, &mut out);
        }
        for rule in matched {
            if let Some(design) = &rule.design {
                let named = ("brief.conditional-ref", Some(rule.id.as_str()));
                self.design_with_rule(design, &citations, pinning.as_mut(), named, &mut out);
            }
            for title in &rule.required_sections {
                if !has_non_empty_section(brief, title) {
                    self.push(
                        &mut out,
                        ("brief.conditional-ref", false, 1),
                        format!("conditional rule `{}` requires `## {title}`", rule.id),
                        format!(
                            "add a non-empty `## {title}` section to this brief (required by `briefs.require_refs.conditional` rule `{}`)",
                            rule.id
                        ),
                        Some(rule.id.clone()),
                    );
                }
            }
        }
        let changed = pinning
            .as_ref()
            .and_then(|pinning| self.pins_changed(pinning, citations.source));
        RefCheck {
            findings: out,
            pins: pinning.map(|pinning| pinning.read.into_keys().collect()),
            changed,
        }
    }

    /// One advisory for each path of the active design blocks that matches no tracked file; nothing when git cannot
    /// list them.
    fn unmatched_paths(&self, blocks: &[&Design], out: &mut Vec<RefFinding>) {
        if blocks.is_empty() {
            return;
        }
        let Some(tracked) = crate::git_rev::tracked_files(&self.repo) else {
            return;
        };
        let mut seen = std::collections::BTreeSet::new();
        for glob in blocks.iter().flat_map(|block| &block.paths) {
            if !seen.insert(glob) || tracked.iter().any(|path| glob_matches(glob, path)) {
                continue;
            }
            out.push(RefFinding {
                rule: DESIGN_PATH_RULE,
                advisory: true,
                line: 1,
                excerpt: format!("design path `{glob}` matches no tracked file"),
                hint: format!(
                    "no tracked file matches the design path `{glob}` of canon.yaml `{SECTION}`, so no link can name a design file through it; fix the path{}{}, or add the file to {}",
                    braces_note(glob),
                    crate::served::within("canon.yaml"),
                    crate::served::or("git", "the repository")
                ),
                matched: Some(glob.clone()),
                failed_pin: false,
            });
        }
    }

    /// The conditional rules the frontmatter's `touches:` paths activate.
    fn matched_rules(&self, frontmatter: Option<&Frontmatter>) -> Vec<&ConditionalRule> {
        let touched = frontmatter.map_or(&[][..], |fm| fm.touched_paths.as_slice());
        self.config
            .conditional
            .iter()
            .filter(|rule| {
                touched.iter().any(|path| {
                    rule.when_touches
                        .iter()
                        .any(|glob| glob_matches(glob, path))
                })
            })
            .collect()
    }

    /// A finding, or nothing: a missing citation (`cited` false) is skipped on an approved brief, a broken one is an advisory.
    fn push(
        &self,
        out: &mut Vec<RefFinding>,
        (rule, cited, line): (&'static str, bool, usize),
        excerpt: String,
        hint: String,
        matched: Option<String>,
    ) {
        if self.approved && !cited {
            return;
        }
        out.push(RefFinding {
            rule,
            advisory: self.approved,
            line,
            excerpt,
            hint,
            matched,
            failed_pin: false,
        });
    }

    /// The links of the `Source:` line and the `## Materials` sections. With a pin on the `Source:` line is the one the
    /// contract leaves out, above the first section; else the first one of the file.
    fn citations(&self, text: &str, brief: &Brief, pinned: bool) -> Citations {
        let source = if pinned {
            canon_ingest::contract::layout(text, &self.required_sections()).source_line
        } else {
            canon_ingest::markdown::field_index(text, "Source:")
        };
        Citations {
            source,
            targets: cited_targets(brief, source),
        }
    }

    /// `path@commit` of a file a pinned block covers, split and resolved. A branch or tag name is split off too, so it is
    /// refused as one; a file of the checkout whose own name holds `@` is that file.
    fn split_pin<'c>(&self, pinning: &Pinning<'_>, target: &'c str) -> Option<(String, &'c str)> {
        let (path, rev) = target.rsplit_once('@')?;
        let resolved = self.resolve(path)?;
        pinning.owner(&resolved)?;
        let a_file = || {
            self.resolve(target).is_some_and(|whole| {
                crate::git_rev::committed_file(&self.repo, &whole).is_ok_and(|held| held.is_some())
                    || self.repo.join(whole).is_file()
            })
        };
        (crate::brief_pin::is_commit_id(rev) || !a_file()).then_some((resolved, rev))
    }

    fn design_with_rule<'c>(
        &self,
        design: &Design,
        citations: &'c Citations,
        mut pinning: Option<&mut Pinning<'_>>,
        (rule_name, rule_id): (&'static str, Option<&str>),
        out: &mut Vec<RefFinding>,
    ) {
        let mut links: Vec<DesignLink<'c>> = Vec::new();
        for (line, written) in &citations.targets {
            let (target, fragment) = match written.split_once('#') {
                Some((target, fragment)) => (target, Some(percent_decoded(fragment))),
                None => (written.as_str(), None),
            };
            let split = pinning
                .as_deref()
                .and_then(|pinning| self.split_pin(pinning, target));
            let (path, rev) = match split {
                Some((path, rev)) => (path, Some(rev)),
                None => match self.resolve(target) {
                    Some(path) => (path, None),
                    None => continue,
                },
            };
            if !design.covers(&path) {
                continue;
            }
            if links
                .iter()
                .any(|l| l.path == path && l.rev == rev && l.fragment == fragment)
            {
                continue;
            }
            links.push(DesignLink {
                line: *line,
                written,
                path,
                rev,
                fragment,
            });
        }
        let globs = design
            .paths
            .iter()
            .map(|g| format!("`{g}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let rule_note = rule_id.map_or_default(|id| format!(" (conditional rule `{id}`)"));
        if links.is_empty() {
            let target = if design.pin {
                "path@commit#anchor"
            } else {
                "path#anchor"
            };
            let above = if pinning.is_some() {
                " above the first section, in a paragraph of its own,"
            } else {
                ""
            };
            let braces = design
                .paths
                .iter()
                .find(|glob| glob.contains('{'))
                .map_or("", |glob| braces_note(glob));
            self.push(
                out,
                (rule_name, false, citations.source.map_or(1, |i| i + 1)),
                format!("no link to a design file{rule_note}"),
                format!("link the part of the design this change builds in the `Source:` line{above} or a `## Materials` section, as `[text]({target})` or `{target}`; the design files are {globs}{rule_note}{braces}"),
                rule_id.map(str::to_string),
            );
            return;
        }
        for link in links {
            if let Some(pinning) = pinning.as_deref_mut() {
                if let Some(owner) = pinning.owner(&link.path) {
                    // A citation that names no commit is, on an approved brief, checked as without the pin.
                    if link.rev.is_some() || !self.approved {
                        if std::ptr::eq(owner, design) {
                            self.judge_pin(pinning, &link, (rule_name, &rule_note), out);
                        }
                        continue;
                    }
                }
            }
            let written = link.written.to_string();
            let Ok(file) = crate::git_rev::read_text(&self.repo, &link.path) else {
                self.push(
                    out,
                    (rule_name, true, link.line),
                    written.clone(),
                    format!(
                        "`{}` is not a readable file in the repository{rule_note}; fix the link",
                        link.path
                    ),
                    Some(written),
                );
                continue;
            };
            if !design.anchor {
                continue;
            }
            match link.fragment.as_deref().filter(|f| !f.is_empty()) {
                None => self.push(
                    out,
                    (rule_name, false, link.line),
                    written.clone(),
                    format!("the link carries no `#anchor`; name the part of `{}` this change builds{rule_note}", link.path),
                    Some(written),
                ),
                Some(anchor) if !anchors_of(&file).iter().any(|(id, _)| id == anchor) => self.push(
                    out,
                    (rule_name, true, link.line),
                    written.clone(),
                    format!("the anchor `#{anchor}` is not in `{}` (an explicit `{{#id}}`, an `<a id>`, or the GitHub slug of a heading){rule_note}; fix the link or the file", link.path),
                    Some(written),
                ),
                Some(_) => {}
            }
        }
    }

    /// Judges one citation of a pinned file at its commit, and keeps it among the pins read.
    fn judge_pin(
        &self,
        pinning: &mut Pinning<'_>,
        link: &DesignLink<'_>,
        (rule_name, rule_note): (&'static str, &str),
        out: &mut Vec<RefFinding>,
    ) {
        if let Some(rev) = link.rev {
            let anchor = link.fragment.as_ref().map_or_default(|f| format!("#{f}"));
            pinning
                .read
                .entry(format!("{}@{rev}{anchor}", link.path))
                .or_insert(link.line);
        }
        let refusal = pinning.judge.refusal(&Pin {
            written: link.written,
            path: &link.path,
            rev: link.rev,
            fragment: link.fragment.as_deref(),
            anchor_required: pinning.anchor_required(&link.path),
        });
        if let Some(hint) = refusal {
            out.push(RefFinding {
                rule: rule_name,
                advisory: self.approved,
                line: link.line,
                excerpt: link.written.to_string(),
                hint: format!("{hint}{rule_note}"),
                matched: Some(link.written.to_string()),
                failed_pin: true,
            });
        }
    }

    /// The advisory of an approved brief whose pinned citations are not the ones its approval read. An approval that
    /// recorded no list (given before the pin) is held to none.
    fn pins_changed(&self, pinning: &Pinning<'_>, source: Option<usize>) -> Option<RefFinding> {
        let approved = self.approved_pins.as_ref().filter(|_| self.approved)?;
        let added: Vec<(&String, usize)> = pinning
            .read
            .iter()
            .filter(|(pin, _)| !approved.contains(pin))
            .map(|(pin, line)| (pin, *line))
            .collect();
        let removed: Vec<&String> = approved
            .iter()
            .filter(|pin| !pinning.read.contains_key(*pin))
            .collect();
        if added.is_empty() && removed.is_empty() {
            return None;
        }
        let listed = |what: &str, pins: &mut dyn Iterator<Item = &String>| {
            let pins: Vec<String> = pins.map(|pin| format!("`{pin}`")).collect();
            (!pins.is_empty()).then(|| format!("{what} {}", pins.join(", ")))
        };
        let differences: Vec<String> = [
            listed("added", &mut added.iter().map(|(pin, _)| *pin)),
            listed("removed", &mut removed.into_iter()),
        ]
        .into_iter()
        .flatten()
        .collect();
        Some(RefFinding {
            rule: PINS_CHANGED_RULE,
            advisory: true,
            line: added
                .first()
                .map_or_else(|| source.map_or(1, |i| i + 1), |(_, line)| *line),
            excerpt: "the pinned citations differ from the approved ones".to_string(),
            hint: format!(
                "{}; the approval stands: restore the approved citations, or have the brief approved again to record these",
                differences.join("; ")
            ),
            matched: None,
            failed_pin: false,
        })
    }

    /// The repository-relative path a link names: `../` is the brief's directory, anything else the repository root.
    fn resolve(&self, path: &str) -> Option<String> {
        resolve_from(&self.brief_dir, path)
    }

    fn modules(
        &self,
        map: &ModuleMap,
        frontmatter: Option<&Frontmatter>,
        out: &mut Vec<RefFinding>,
    ) {
        let place = format!("{}#{}", map.file, map.anchor);
        let known = map.names.join(", ");
        let Some(listed) = frontmatter
            .and_then(|f| f.modules.as_ref())
            .filter(|m| !m.names.is_empty())
        else {
            self.push(
                out,
                ("brief.module-place", false, frontmatter.and_then(|f| f.modules.as_ref()).map_or(1, |m| m.line)),
                "no module named".to_string(),
                format!("name the module of the map `{place}` this change belongs to in the frontmatter, `modules: [<name>]`; the map lists: {known}"),
                None,
            );
            return;
        };
        for name in &listed.names {
            if map.names.iter().any(|n| n == name) {
                continue;
            }
            let near = map
                .names
                .iter()
                .filter(|n| canon_ingest::brief::edit_distance(n, name) <= 2)
                .map(|n| format!(" (did you mean `{n}`?)"))
                .next()
                .unwrap_or_default();
            self.push(
                out,
                ("brief.module-place", true, listed.line),
                name.clone(),
                format!(
                    "`{name}` is not a module of the map `{place}`{near}; the map lists: {known}"
                ),
                Some(name.clone()),
            );
        }
    }

    fn imports(&self, frontmatter: Option<&Frontmatter>, out: &mut Vec<RefFinding>) {
        const FORM: &str = "`imports:` is a list of `<repo>@<sha>:<path>` (the sha at least 7 lowercase hex characters), or `imports: { none: \"<one-line reason>\" }` when no code is brought over";
        let Some(decl) = frontmatter.and_then(|f| f.imports.as_ref()) else {
            self.push(
                out,
                ("brief.imports", false, 1),
                "no `imports:`".to_string(),
                format!("cite the code this change brings over in the frontmatter: {FORM}"),
                None,
            );
            return;
        };
        match &decl.value {
            Imports::List(items) if items.is_empty() => self.push(
                out,
                ("brief.imports", false, decl.line),
                "`imports:` is empty".to_string(),
                format!("an empty list says nothing: {FORM}"),
                None,
            ),
            Imports::List(items) => {
                for item in items {
                    match item.as_deref() {
                        Some(entry) if valid_import(entry) => {}
                        Some(entry) => self.push(
                            out,
                            ("brief.imports", true, decl.line),
                            entry.to_string(),
                            format!("`{entry}` is not `<repo>@<sha>:<path>` with a sha of at least 7 lowercase hex characters"),
                            Some(entry.to_string()),
                        ),
                        None => self.push(
                            out,
                            ("brief.imports", true, decl.line),
                            "an entry that is not text".to_string(),
                            format!("each entry is text, `<repo>@<sha>:<path>`: {FORM}"),
                            None,
                        ),
                    }
                }
            }
            Imports::None { reason }
                if reason.trim().is_empty() || reason.trim().contains('\n') =>
            {
                self.push(
                    out,
                    ("brief.imports", reason.trim().contains('\n'), decl.line),
                    "`none` with no one-line reason".to_string(),
                    format!("say why no code is brought over, in one line: {FORM}"),
                    None,
                );
            }
            Imports::None { .. } => {}
            Imports::Other(what) => self.push(
                out,
                ("brief.imports", true, decl.line),
                format!("`imports:` is {what}"),
                format!("{FORM}; a bare `none` is not accepted"),
                None,
            ),
        }
    }
}

/// Whether `brief` contains a `## <title>` heading (case-insensitive match) followed by at least one non-empty body
/// line before the next `##` heading.
fn has_non_empty_section(brief: &Brief, title: &str) -> bool {
    let wanted = title.trim().to_ascii_lowercase();
    for (idx, line) in brief.lines.iter().enumerate() {
        let Some((heading, _)) = heading_of(&line.text) else {
            continue;
        };
        if heading_level(&line.text) != Some(2) {
            continue;
        }
        if heading.trim().to_ascii_lowercase() != wanted {
            continue;
        }
        for body in brief.lines.iter().skip(idx + 1) {
            if heading_level(&body.text).is_some_and(|lvl| lvl <= 2) {
                break;
            }
            if !body.text.trim().is_empty() {
                return true;
            }
        }
    }
    false
}

/// Whether a glob over design files matches `path`; `docs/**/*.md` matches `docs/a.md` too (the matcher's `**` needs the `/` after it to be there,
/// a person reads it as "any depth, none included").
pub(crate) fn glob_matches(glob: &str, path: &str) -> bool {
    path_glob::matches_rooted(glob, path)
        || (glob.contains("**/") && path_glob::matches_rooted(&glob.replace("**/", ""), path))
}

/// What to say of a path that holds braces: a glob takes them literally.
fn braces_note(glob: &str) -> &'static str {
    if glob.contains('{') {
        " (canon does not expand braces: write each alternative as its own path)"
    } else {
        ""
    }
}

/// `<repo>@<sha>:<path>`: a repository name, a sha of seven or more lowercase hex characters, a path.
fn valid_import(entry: &str) -> bool {
    let Some((repo, rest)) = entry.split_once('@') else {
        return false;
    };
    let Some((sha, path)) = rest.split_once(':') else {
        return false;
    };
    !repo.is_empty()
        && !repo.contains(char::is_whitespace)
        && !repo.contains(':')
        && sha.len() >= 7
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !path.is_empty()
        && path.trim() == path
}

/// The link targets of one line of the brief: markdown links `[text](target)` (a title after a space is dropped), then every other
/// whitespace-separated token with the punctuation around it trimmed (a bare `path#anchor`). Which of them name a design file is decided
/// by `design.paths`, not here.
fn link_targets(line: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest_of_line = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find("](") {
        let after = &rest[open + 2..];
        let Some(close) = after.find(')') else {
            break;
        };
        let text_start = rest[..open].rfind('[').unwrap_or(open);
        rest_of_line.push_str(&rest[..text_start]);
        rest_of_line.push(' ');
        let target = after[..close]
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(['<', '>']);
        if !target.is_empty() {
            targets.push(target.to_string());
        }
        rest = &after[close + 1..];
    }
    rest_of_line.push_str(rest);
    for token in rest_of_line.split_whitespace() {
        let token = token.trim_matches(|c: char| {
            matches!(
                c,
                '`' | '\'' | '"' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | ':' | '*'
            )
        });
        let token = token.trim_end_matches('.');
        if !token.is_empty() {
            targets.push(token.to_string());
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_slug_is_the_github_one_and_keeps_korean() {
        assert_eq!(slug("Module Structure"), "module-structure");
        assert_eq!(slug("모듈 구조와 경계"), "모듈-구조와-경계");
        assert_eq!(slug("The `layer` [model](x.md): v2!"), "the-layer-model-v2");
    }

    #[test]
    fn anchors_are_explicit_ids_slugs_with_repeats_and_html_ids_outside_fences() {
        let text = "# Top\n\n## 모듈 구조 {#module-structure}\n\n<a id=\"old-name\"></a>\n## Top\n\n```md\n## Hidden\n```\n";
        let found: Vec<String> = anchors_of(text).into_iter().map(|(id, _)| id).collect();
        assert_eq!(
            found,
            ["top", "module-structure", "모듈-구조", "old-name", "top-1"]
        );
    }

    #[test]
    fn a_map_block_is_looked_for_in_the_anchors_section_only() {
        let later = "## Map {#map}\n\nNo block here.\n\n### Detail\n\n```yaml\nmodules: [a]\n```\n\n## Other\n\n```yaml\nmodules:\n  - name: elsewhere\n```\n";
        // A deeper heading stays inside the section; the next heading of the same level ends it.
        assert_eq!(
            yaml_block_after(later, 0).as_deref(),
            Some("modules: [a]\n")
        );
        let none = "## Map {#map}\n\nNo block here.\n\n## Other\n\n```yaml\nmodules:\n  - name: elsewhere\n```\n";
        assert_eq!(yaml_block_after(none, 0), None);
        // An `<a id>` line above its heading anchors that heading's section.
        let html = "<a id=\"map\"></a>\n## Map\n\n```yaml\nmodules: [a]\n```\n";
        assert_eq!(yaml_block_after(html, 0).as_deref(), Some("modules: [a]\n"));
        // A heading inside a fence ends nothing.
        let fenced =
            "## Map {#map}\n\n```md\n## Not a heading\n```\n\n```yaml\nmodules: [a]\n```\n";
        assert_eq!(
            yaml_block_after(fenced, 0).as_deref(),
            Some("modules: [a]\n")
        );
    }

    #[test]
    fn a_map_block_is_the_first_yaml_fence_after_the_anchor_and_lists_names_either_way() {
        let text = "## Map {#map}\n\n```bash\nls\n```\n\n```yaml\nmodules:\n  - name: records\n  - name: ledger\n```\n\n```yaml\nother: 1\n```\n";
        let block = yaml_block_after(text, 0).expect("a yaml block");
        let doc: Value = serde_yaml::from_str(&block).expect("yaml");
        assert_eq!(module_names(&doc), ["records", "ledger"]);
        let doc: Value = serde_yaml::from_str("records: {}\nledger: {}\n").expect("yaml");
        assert_eq!(module_names(&doc), ["records", "ledger"]);
    }

    #[test]
    fn an_import_is_repo_at_a_sha_of_seven_lowercase_hex_and_a_path() {
        assert!(valid_import("forca@abc1234:packages/launcher"));
        assert!(!valid_import("forca@abc123:packages/launcher"));
        assert!(!valid_import("forca@ABC1234:packages/launcher"));
        assert!(!valid_import("forca@abc1234:"));
        assert!(!valid_import("forca:packages/launcher"));
    }

    #[test]
    fn links_are_markdown_targets_and_bare_tokens_once() {
        let targets = link_targets("Source: see [the layer](docs/design/x.md#layer \"t\") and `docs/design/y.md#a`, later.");
        assert!(
            targets.contains(&"docs/design/x.md#layer".to_string()),
            "{targets:?}"
        );
        assert!(
            targets.contains(&"docs/design/y.md#a".to_string()),
            "{targets:?}"
        );
        assert_eq!(
            targets
                .iter()
                .filter(|t| t.starts_with("docs/design/x.md"))
                .count(),
            1
        );
    }
}
