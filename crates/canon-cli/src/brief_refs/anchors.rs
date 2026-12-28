//! The cited files and their anchors: path normalizing, heading slugs and ids, fences and the YAML block under an anchor.

use canon_ingest::brief::Brief;

use crate::brief_refs::link_targets;
use crate::brief_refs::setting::file_and_anchor;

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
pub(crate) fn slug(heading: &str) -> String {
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
pub(crate) fn heading_of(line: &str) -> Option<(String, Option<String>)> {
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
pub(crate) fn cited_targets(brief: &Brief, source: Option<usize>) -> Vec<(usize, String)> {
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
pub(crate) fn resolve_from(brief_dir: &str, path: &str) -> Option<String> {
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
pub(crate) fn heading_level(line: &str) -> Option<usize> {
    heading_of(line)?;
    let body = line.trim_start_matches(' ');
    Some(body.len() - body.trim_start_matches('#').len())
}

/// The first fenced `yaml` block after line `after` (0-based) of `text`, within the anchor's section: the search ends at the next heading of
/// the same or a higher level than the anchor's own (the heading at `after`, or the one an `<a id>` line above it names); other fences are
/// skipped whole.
pub(crate) fn yaml_block_after(text: &str, after: usize) -> Option<String> {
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
}
