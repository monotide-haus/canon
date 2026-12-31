//! `brief.set-aside`: a line that writes down an option the brief set aside names the decision that did, and the option.
//! A decision is named by a word that matches a pattern of `workflows.patterns` in canon.yaml; a repository that declares
//! none is not asked.

use std::path::Path;

use regex::Regex;

use super::{Out, Section, excerpt};
use crate::language::Language;

/// The rule's name.
const RULE: &str = "brief.set-aside";

/// The patterns a reference to a decision is read by.
#[derive(Debug, Default)]
pub struct References(Vec<(String, Regex)>);

impl References {
    /// Those `workflows.patterns` of the canon.yaml of `repo` declares. None where the settings or a pattern do not read:
    /// the workflow commands and `canon gate check` say so.
    pub fn read(repo: &Path) -> Self {
        crate::workflow::define::config(repo).map_or_else(
            |_| Self::default(),
            |config| {
                Self(
                    config
                        .patterns
                        .into_iter()
                        .filter_map(|(kind, pattern)| Some((kind, Regex::new(&pattern).ok()?)))
                        .collect(),
                )
            },
        )
    }

    /// Whether `word` names a decision, with or without a particle written onto it.
    fn names(&self, word: &str) -> bool {
        let bare = word.trim_end_matches(|c: char| !c.is_ascii());
        self.0.iter().any(|(_, pattern)| {
            pattern.is_match(word) || (!bare.is_empty() && pattern.is_match(bare))
        })
    }

    /// Whether `said` names a decision, and whether it says anything beside that and addresses.
    fn read_line(&self, said: &str) -> (bool, bool) {
        fn bare(word: &str) -> &str {
            word.trim_matches(['.', ':', '：', '!', '?', '-', '—', '–'])
        }
        let apart =
            |c: char| c.is_whitespace() || "()[]<>{},;\"'`*「」『』（）【】、。，".contains(c);
        let (mut named, mut told) = (false, false);
        for word in said.split(apart).map(bare) {
            if self.names(word) {
                named = true;
            } else if !word.contains("://") {
                // `/` and `·` part words as well, outside an address and a reference written with one
                for part in word.split(['/', '·']).map(bare) {
                    if self.names(part) {
                        named = true;
                    } else if part.chars().any(char::is_alphanumeric) {
                        told = true;
                    }
                }
            }
        }
        (named, told)
    }
}

/// Adds what the set-aside lines of `text`, a brief with the sections `secs`, leave unsaid.
pub(crate) fn set_aside_rules(
    out: &mut Out,
    text: &str,
    secs: &[Section],
    language: &Language,
    references: &References,
) {
    if references.0.is_empty() {
        return;
    }
    for entry in crate::brief_parts::set_aside(text, language) {
        if super::is_none_answer(&entry.said) {
            continue;
        }
        let hint = match references.read_line(&entry.said) {
            (true, true) => continue,
            (true, false) => "say what was set aside beside the reference".to_string(),
            (false, _) => {
                let kinds: Vec<&str> = references.0.iter().map(|(kind, _)| kind.as_str()).collect();
                format!(
                    "name the decision that set it aside: a word that matches a pattern of `workflows.patterns` in canon.yaml ({})",
                    kinds.join(", ")
                )
            }
        };
        let section = secs
            .iter()
            .find(|section| section.lines.iter().any(|line| line.no == entry.line))
            .map(|section| section.key.as_str());
        // a label over nothing is quoted as the line it is
        let said = if entry.said.is_empty() {
            text.lines().nth(entry.line - 1).unwrap_or_default().trim()
        } else {
            &entry.said
        };
        out.push(RULE, section, entry.line, excerpt(said), hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn references(pattern: &str) -> References {
        References(vec![("decision".to_string(), Regex::new(pattern).unwrap())])
    }

    #[test]
    fn a_reference_is_read_in_parentheses_in_a_link_and_before_a_particle() {
        let held = references("^DEC-[0-9]+$");
        for line in [
            "a second cookie (DEC-4).",
            "a second cookie, [DEC-4](https://example.com/4)",
            "쿠키를 둘 두는 안 DEC-4로",
        ] {
            assert_eq!(held.read_line(line), (true, true), "{line}");
        }
        assert_eq!(
            held.read_line("[DEC-4](https://example.com/4)."),
            (true, false)
        );
        assert_eq!(held.read_line("a second cookie (dec 4)"), (false, true));
    }
}
