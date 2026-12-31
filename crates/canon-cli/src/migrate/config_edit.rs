//! The textual edits of `canon.yaml`, which keep every other byte.

use serde_yaml::Value;

use super::Plan;
use super::RootConfigEdit;
use crate::skills;

/// `text` with the plan's `canon.yaml` edits: the first `roots_done`
/// root moves', `skills.providers`, and
/// last the scaffold comment lines. Each edit checks its own result; the
/// comment lines change no value of the file, read once more.
pub(crate) fn render_config(text: &str, plan: &Plan, roots_done: usize) -> Result<String, String> {
    let mut out = text.to_string();
    for root in plan.roots.iter().take(roots_done) {
        if let Some(edit) = &root.config {
            out = edit_spec_root(&out, edit)?;
        }
    }
    if let Some(providers) = &plan.providers {
        out = skills::rewrite_skills_section(&out, providers).map_err(|e| e.to_string())?;
    }
    let (commented, lines) = crate::scaffold_comments::rewrite(&out);
    if !lines.is_empty() {
        let value = |text: &str| serde_yaml::from_str::<Value>(text).ok();
        if value(&commented).is_none() || value(&commented) != value(&out) {
            return Err("bringing the scaffold comment lines up to date would change a value of canon.yaml (a line that reads as one of them stands inside a value); change those lines by hand".to_string());
        }
        out = commented;
    }
    Ok(out)
}

/// The file's newline: `\r\n` when it uses it, else `\n`.
pub(crate) fn newline_of(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The line span `[start, end)` of the top-level `key:` section: the key
/// line and the indented lines after it (a blank line belongs to it only
/// when an indented line follows), as `canon skills-install` reads
/// `skills:`.
fn section(lines: &[&str], key: &str) -> Option<(usize, usize)> {
    let start = lines.iter().position(|line| {
        line.strip_prefix(key)
            .is_some_and(|rest| rest.starts_with(':'))
    })?;
    let mut end = start + 1;
    let mut cursor = start + 1;
    while let Some(line) = lines.get(cursor) {
        if line.trim().is_empty() {
            cursor += 1;
        } else if line.starts_with(' ') || line.starts_with('\t') {
            cursor += 1;
            end = cursor;
        } else {
            break;
        }
    }
    Some((start, end))
}

/// The list items of the section span `[start, end)`: the line index each
/// one starts at, at the indent of the first `- ` line after `list_key:`.
fn list_items(lines: &[&str], (start, end): (usize, usize), list_key: &str) -> Vec<usize> {
    let Some(key_line) = (start..end).find(|&i| {
        lines[i]
            .trim_start()
            .strip_prefix(list_key)
            .is_some_and(|rest| rest.starts_with(':'))
    }) else {
        return Vec::new();
    };
    let key_indent = indent(lines[key_line]);
    let mut items = Vec::new();
    let mut item_indent = None;
    for (i, line) in lines.iter().enumerate().take(end).skip(key_line + 1) {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let at = indent(line);
        if at <= key_indent && !(at == key_indent && trimmed.starts_with("- ")) {
            break;
        }
        if trimmed.starts_with("- ") && item_indent.is_none_or(|indent| indent == at) {
            item_indent = Some(at);
            items.push(i);
        }
    }
    items
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The YAML scalar for a path: plain when it is plain-safe, else quoted.
fn scalar(path: &str) -> String {
    if !path.is_empty()
        && !path.starts_with('-')
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
    {
        path.to_string()
    } else {
        serde_json::to_string(path).unwrap_or_default()
    }
}

/// `text` with one `specs.roots` edit applied textually, then checked:
/// the result must parse to `text`'s document with exactly that edit.
fn edit_spec_root(text: &str, edit: &RootConfigEdit) -> Result<String, String> {
    let nl = newline_of(text);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let refuse = |what: &str| {
        format!(
            "could not rewrite canon.yaml `specs.roots` safely ({what}); set it by hand: {}",
            describe_root_edit(edit)
        )
    };
    let rewritten = match edit {
        RootConfigEdit::Section { new_root, former } => {
            let mut out = text.to_string();
            if !out.is_empty() {
                if !out.ends_with('\n') {
                    out.push_str(nl);
                }
                out.push_str(nl);
            }
            for line in [
                "# The .feature corpus: <root>/kind=feature/area=<area>/<surface>.feature."
                    .to_string(),
                "# `canon migrate` moved it from `former_roots`; reviews pinned before".to_string(),
                "# the move still find their scenarios there.".to_string(),
                "specs:".to_string(),
                "  roots:".to_string(),
                "    - id: root".to_string(),
                format!("      root: {}", scalar(new_root)),
                format!("      former_roots: [{}]", scalar(former)),
            ] {
                out.push_str(&line);
                out.push_str(nl);
            }
            out
        }
        RootConfigEdit::Entry {
            index,
            new_root,
            former,
            explicit_root,
        } => {
            let span =
                section(&lines, "specs").ok_or_else(|| refuse("no top-level `specs:` block"))?;
            let items = list_items(&lines, span, "roots");
            let first = *items
                .get(*index)
                .ok_or_else(|| refuse("its `roots:` entries are not a block list"))?;
            let last = items.get(index + 1).copied().unwrap_or(span.1);
            let key_of = |line: &str, key: &str| -> Option<usize> {
                let trimmed = line.trim_start();
                let body = trimmed.strip_prefix("- ").unwrap_or(trimmed);
                body.strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with(':'))
                    .then(|| line.len() - body.len())
            };
            let mut out: Vec<String> = lines.iter().map(std::string::ToString::to_string).collect();
            let ending = |line: &str| {
                if line.ends_with("\r\n") {
                    "\r\n"
                } else if line.ends_with('\n') {
                    "\n"
                } else {
                    nl
                }
            };
            if *explicit_root {
                let at = (first..last)
                    .find(|&i| key_of(lines[i], "root").is_some())
                    .ok_or_else(|| refuse("no `root:` line in the entry"))?;
                let line = lines[at];
                let col = key_of(line, "root").unwrap_or_default();
                let value = line[col + "root:".len()..].trim_end_matches(['\r', '\n']);
                let comment = value
                    .find(" #")
                    .map_or_default(|i| &value[value[..=i].trim_end().len()..]);
                out[at] = format!(
                    "{}root: {}{comment}{}",
                    &line[..col],
                    scalar(new_root),
                    ending(line)
                );
                out.insert(
                    at + 1,
                    format!(
                        "{}former_roots: [{}]{}",
                        " ".repeat(col),
                        scalar(former),
                        ending(line)
                    ),
                );
            } else {
                let at = (first..last)
                    .find(|&i| key_of(lines[i], "id").is_some())
                    .ok_or_else(|| refuse("no `id:` line in the entry"))?;
                let col = key_of(lines[at], "id").unwrap_or_default();
                let end = (first..last)
                    .rev()
                    .find(|&i| !lines[i].trim().is_empty())
                    .unwrap_or(at);
                let line = lines[end];
                if !line.ends_with('\n') {
                    out[end].push_str(nl);
                }
                out.insert(
                    end + 1,
                    format!(
                        "{}former_roots: [{}]{}",
                        " ".repeat(col),
                        scalar(former),
                        ending(line)
                    ),
                );
            }
            out.concat()
        }
    };
    let expected = |text: &str| -> Option<Value> {
        let mut doc: Value = serde_yaml::from_str(text).ok()?;
        let map = doc.as_mapping_mut()?;
        let entry = match edit {
            RootConfigEdit::Section { .. } => {
                let mut roots = serde_yaml::Mapping::new();
                roots.insert(
                    "roots".into(),
                    Value::Sequence(vec![Value::Mapping(serde_yaml::Mapping::from_iter([(
                        "id".into(),
                        "root".into(),
                    )]))]),
                );
                map.insert("specs".into(), Value::Mapping(roots));
                map.get_mut("specs")?.get_mut("roots")?.get_mut(0)?
            }
            RootConfigEdit::Entry { index, .. } => {
                map.get_mut("specs")?.get_mut("roots")?.get_mut(*index)?
            }
        };
        let entry = entry.as_mapping_mut()?;
        let (new_root, former, explicit) = match edit {
            RootConfigEdit::Section { new_root, former } => (new_root, former, true),
            RootConfigEdit::Entry {
                new_root,
                former,
                explicit_root,
                ..
            } => (new_root, former, *explicit_root),
        };
        if explicit {
            entry.insert("root".into(), new_root.as_str().into());
        }
        let mut formers = entry
            .get("former_roots")
            .and_then(Value::as_sequence)
            .cloned()
            .unwrap_or_default();
        formers.push(former.as_str().into());
        entry.insert("former_roots".into(), Value::Sequence(formers));
        Some(doc)
    };
    let parsed: Option<Value> = serde_yaml::from_str(&rewritten).ok();
    if parsed.is_none() || parsed != expected(text) {
        return Err(refuse(
            "the edited file would not parse to exactly that change",
        ));
    }
    Ok(rewritten)
}

fn describe_root_edit(edit: &RootConfigEdit) -> String {
    match edit {
        RootConfigEdit::Section { new_root, former } => format!(
            "`specs: {{ roots: [{{ id: root, root: {new_root}, former_roots: [{former}] }}] }}`"
        ),
        RootConfigEdit::Entry {
            index,
            new_root,
            former,
            ..
        } => {
            format!("`specs.roots[{index}]` with `root: {new_root}` and `former_roots: [{former}]`")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT_ENTRY: &str = "# head\r\nspecs:\r\n  roots:\r\n    - id: canon # own corpus\r\n      root: specs  # the old default\r\n    - id: game\r\n      root: examples/specs\r\nplans:\r\n  sources: []\r\n";

    #[test]
    fn a_root_edit_keeps_comments_and_crlf_and_adds_former_roots() {
        let edit = RootConfigEdit::Entry {
            index: 0,
            new_root: ".canon/specs".into(),
            former: "specs".into(),
            explicit_root: true,
        };
        let out = edit_spec_root(ROOT_ENTRY, &edit).unwrap();
        assert_eq!(
            out,
            "# head\r\nspecs:\r\n  roots:\r\n    - id: canon # own corpus\r\n      root: .canon/specs  # the old default\r\n      former_roots: [specs]\r\n    - id: game\r\n      root: examples/specs\r\nplans:\r\n  sources: []\r\n"
        );
    }

    #[test]
    fn an_entry_without_root_gains_only_former_roots() {
        let text = "specs:\n  roots:\n    - id: root\nwrite:\n  promote: auto\n";
        let edit = RootConfigEdit::Entry {
            index: 0,
            new_root: ".canon/specs".into(),
            former: "specs".into(),
            explicit_root: false,
        };
        assert_eq!(
            edit_spec_root(text, &edit).unwrap(),
            "specs:\n  roots:\n    - id: root\n      former_roots: [specs]\nwrite:\n  promote: auto\n"
        );
    }

    #[test]
    fn an_absent_specs_key_gains_a_section() {
        let edit = RootConfigEdit::Section {
            new_root: ".canon/specs".into(),
            former: "specs".into(),
        };
        let out = edit_spec_root("write:\n  promote: auto\n", &edit).unwrap();
        let doc: Value = serde_yaml::from_str(&out).unwrap();
        assert_eq!(
            doc["specs"]["roots"][0]["root"],
            Value::from(".canon/specs")
        );
        assert_eq!(
            doc["specs"]["roots"][0]["former_roots"][0],
            Value::from("specs")
        );
        assert!(
            out.starts_with("write:\n  promote: auto\n\n# The .feature corpus"),
            "{out}"
        );
    }

    #[test]
    fn a_flow_style_roots_list_is_refused_not_guessed() {
        let edit = RootConfigEdit::Entry {
            index: 0,
            new_root: ".canon/specs".into(),
            former: "specs".into(),
            explicit_root: true,
        };
        edit_spec_root("specs: { roots: [{ id: root, root: specs }] }\n", &edit).unwrap_err();
    }
}
