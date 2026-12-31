//! The `briefs.require_refs` section of `canon.yaml`: its types and how it is read and refused.

use std::path::Path;

use serde_yaml::Value;

use crate::brief_refs::anchors::{anchors_of, normalize, yaml_block_after};
use crate::brief_refs::{SECTION, glob_matches};
use crate::cli_error::CliError;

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
    pub(crate) fn covers(&self, path: &str) -> bool {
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
                ));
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
pub(crate) fn file_and_anchor(raw: &str) -> Option<(&str, &str)> {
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
                )));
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
            ));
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
            ));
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
            ));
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
        return Err(problem(
            map_key,
            format!(
                "the `yaml` block after `#{anchor}` in `{file}` lists no module (`modules[].name`, or a mapping of names)"
            ),
        ));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_block_is_the_first_yaml_fence_after_the_anchor_and_lists_names_either_way() {
        let text = "## Map {#map}\n\n```bash\nls\n```\n\n```yaml\nmodules:\n  - name: records\n  - name: ledger\n```\n\n```yaml\nother: 1\n```\n";
        let block = yaml_block_after(text, 0).expect("a yaml block");
        let doc: Value = serde_yaml::from_str(&block).expect("yaml");
        assert_eq!(module_names(&doc), ["records", "ledger"]);
        let doc: Value = serde_yaml::from_str("records: {}\nledger: {}\n").expect("yaml");
        assert_eq!(module_names(&doc), ["records", "ledger"]);
    }
}
