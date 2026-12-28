//! Other installed skills whose description claims build work.

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::layout::provider_skill_root;
use super::provider::ALL_PROVIDERS;

/// Build verbs, in every form [`build_claims`] matches.
pub const BUILD_VERBS: [&str; 28] = [
    "build",
    "builds",
    "building",
    "built",
    "implement",
    "implements",
    "implementing",
    "implemented",
    "create",
    "creates",
    "creating",
    "created",
    "make",
    "makes",
    "making",
    "made",
    "scaffold",
    "scaffolds",
    "scaffolding",
    "scaffolded",
    "develop",
    "develops",
    "developing",
    "developed",
    "code",
    "codes",
    "coding",
    "coded",
];

/// Build objects, singular and plural, [`build_claims`] matches.
pub const BUILD_OBJECTS: [&str; 44] = [
    "site",
    "sites",
    "website",
    "websites",
    "app",
    "apps",
    "application",
    "applications",
    "game",
    "games",
    "feature",
    "features",
    "frontend",
    "frontends",
    "ui",
    "uis",
    "page",
    "pages",
    "component",
    "components",
    "tool",
    "tools",
    "library",
    "libraries",
    "service",
    "services",
    "api",
    "apis",
    "cli",
    "clis",
    "server",
    "servers",
    "backend",
    "backends",
    "project",
    "projects",
    "prototype",
    "prototypes",
    "product",
    "products",
    "program",
    "programs",
    "script",
    "scripts",
];

/// A skill beside canon's in a provider skill root whose description
/// claims build work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompetingSkill {
    /// The skill's directory.
    pub path: PathBuf,
    /// Its frontmatter `name`, else its directory name.
    pub name: String,
    /// The [`BUILD_VERBS`] and [`BUILD_OBJECTS`] its claiming sentences
    /// hold, verbs first, each in table order.
    pub claims: Vec<&'static str>,
}

/// The YAML frontmatter block `content` opens with, parsed.
fn skill_frontmatter(content: &str) -> Option<serde_yaml::Mapping> {
    let mut lines = content.split_inclusive('\n');
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut yaml = String::new();
    for line in lines {
        if line.trim_end() == "---" {
            return serde_yaml::from_str(&yaml).ok();
        }
        yaml.push_str(line);
    }
    None
}

/// Whether a skill `description` claims build work (#10), and with which
/// words. The rule: some sentence (text between `.`, `!`, `?`, `;` or a
/// line break) holds both a [`BUILD_VERBS`] word and a [`BUILD_OBJECTS`]
/// word. Words are runs of letters and digits, compared lowercase, so
/// `web-app` holds `app` and `rebuild` holds nothing. A verb alone
/// ("Build release notes") or an object alone ("Manage feature branches")
/// is not a claim. Returns every verb and object of the claiming
/// sentences, verbs first, each in table order; empty when none claims.
fn build_claims(description: &str) -> Vec<&'static str> {
    let mut verbs = Vec::new();
    let mut objects = Vec::new();
    for sentence in description.split(['.', '!', '?', ';', '\n']) {
        let words: Vec<String> = sentence
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        let held = |table: &[&'static str]| -> Vec<&'static str> {
            table
                .iter()
                .copied()
                .filter(|keyword| words.iter().any(|word| word == keyword))
                .collect()
        };
        let (sentence_verbs, sentence_objects) = (held(&BUILD_VERBS), held(&BUILD_OBJECTS));
        if !sentence_verbs.is_empty() && !sentence_objects.is_empty() {
            verbs.extend(sentence_verbs);
            objects.extend(sentence_objects);
        }
    }
    let mut claims: Vec<&'static str> = BUILD_VERBS
        .into_iter()
        .filter(|verb| verbs.contains(verb))
        .collect();
    claims.extend(
        BUILD_OBJECTS
            .into_iter()
            .filter(|object| objects.contains(object)),
    );
    claims
}

/// Every skill (`<root>/<dir>/SKILL.md`) in the four provider skill roots
/// other than canon's own (`canon`, and the `canon-*` legacy names `doctor`
/// reports as remnants) whose frontmatter description claims build work.
/// Read only; a skill without a parsable frontmatter description is
/// skipped.
pub fn competing_skills(target_dir: &Path) -> Vec<CompetingSkill> {
    let mut found = Vec::new();
    for provider in ALL_PROVIDERS {
        let Ok(entries) = fs::read_dir(provider_skill_root(target_dir, provider)) else {
            continue;
        };
        let mut dirs: Vec<(String, PathBuf)> = entries
            .flatten()
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
            .filter(|(name, _)| name != "canon" && !name.starts_with("canon-"))
            .collect();
        dirs.sort();
        for (dir_name, path) in dirs {
            let Ok(content) = fs::read_to_string(path.join("SKILL.md")) else {
                continue;
            };
            let Some(frontmatter) = skill_frontmatter(&content) else {
                continue;
            };
            let Some(description) = frontmatter
                .get("description")
                .and_then(serde_yaml::Value::as_str)
            else {
                continue;
            };
            let claims = build_claims(description);
            if claims.is_empty() {
                continue;
            }
            let name = frontmatter
                .get("name")
                .and_then(serde_yaml::Value::as_str)
                .map_or(dir_name, str::to_string);
            found.push(CompetingSkill { path, name, claims });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_claims_need_a_build_verb_and_a_build_object_in_one_sentence() {
        assert_eq!(
            build_claims("Build websites and apps"),
            vec!["build", "websites", "apps"]
        );
        assert_eq!(
            build_claims("Builds Sites, web-apps and GAMES."),
            vec!["builds", "sites", "apps", "games"]
        );
        assert_eq!(
            build_claims("Use to implement a feature"),
            vec!["implement", "feature"]
        );
        assert_eq!(
            build_claims("Notes.\nScaffold UI components"),
            vec!["scaffold", "ui", "components"]
        );
        assert!(
            build_claims("Manage feature branches").is_empty(),
            "an object without a verb is no claim"
        );
        assert!(
            build_claims("Review pages, apps and game assets").is_empty(),
            "objects alone are no claim"
        );
        assert!(
            build_claims("Build release notes").is_empty(),
            "a verb alone is no claim"
        );
        assert!(
            build_claims("Build release notes. Track feature flags").is_empty(),
            "verb and object must share a sentence"
        );
        assert!(
            build_claims("Rebuilds the index; reviews websites").is_empty(),
            "substrings never match"
        );
        assert_eq!(
            build_claims("Build tools for the team"),
            vec!["build", "tools"]
        );
        assert_eq!(
            build_claims("Scaffold a CLI and a backend service"),
            vec!["scaffold", "service", "cli", "backend"]
        );
        assert!(
            build_claims("Write release notes for the project").is_empty(),
            "an object without a build verb is no claim"
        );
    }

    #[test]
    fn skill_frontmatter_reads_plain_quoted_and_folded_descriptions() {
        for (content, expected) in [
            (
                "---\nname: sites\ndescription: Build sites\n---\n# Sites\n",
                "Build sites",
            ),
            (
                "---\r\nname: x\r\ndescription: \"Build: games\"\r\n---\r\n",
                "Build: games",
            ),
            (
                "---\ndescription: >\n  Build apps\n  and games\n---\n",
                "Build apps and games\n",
            ),
        ] {
            let frontmatter = skill_frontmatter(content).unwrap_or_else(|| panic!("{content:?}"));
            assert_eq!(
                frontmatter
                    .get("description")
                    .and_then(serde_yaml::Value::as_str),
                Some(expected),
                "{content:?}"
            );
        }
        assert!(skill_frontmatter("# no frontmatter\n").is_none());
        assert!(skill_frontmatter("---\ndescription: never closed\n").is_none());
    }
}
