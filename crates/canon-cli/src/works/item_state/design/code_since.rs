//! Which sections a survey found built have code that changed since, while their text stayed.
//!
//! The row of a survey names in its proof the files that showed that a section is built, and the survey the commit it was true
//! for. Code that is built on goes on changing, and so does the text: a section of which both changed was worked on as one.
//! Where the code changed alone, somebody has to look whether the text still says what is built.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use canon_store::code_commit;
use canon_store::git::GitCall;

use crate::brief_refs::{Heading, headings_of};

/// A section that a survey found built.
pub(crate) struct Shown<'s> {
    pub(crate) id: &'s str,
    /// The heading's own id.
    pub(crate) name: &'s str,
    /// The file of the section.
    pub(crate) path: &'s str,
    /// The commit the survey was true for.
    pub(crate) commit: &'s str,
    pub(crate) proof: &'s str,
}

/// What could be said of the sections.
#[derive(Default)]
pub(crate) struct Since<'s> {
    /// The files of its proof that changed, by the id of each section whose own text did not.
    pub(crate) changed: HashMap<&'s str, Vec<String>>,
    /// Of which sections nothing can be said, and why.
    pub(crate) not_known: Vec<String>,
}

/// Compare the code and the text of `shown` with those of now. `documents` are the files of the design, which are no code.
pub(crate) fn since<'s>(
    repo: &Path,
    shown: Vec<Shown<'s>>,
    documents: &HashSet<String>,
) -> Since<'s> {
    let mut by_commit: BTreeMap<&str, Vec<Shown<'s>>> = BTreeMap::new();
    for section in shown {
        by_commit.entry(section.commit).or_default().push(section);
    }
    let mut since = Since::default();
    for (commit, sections) in by_commit {
        if let Err(why) = at_commit(repo, commit, &sections, documents, &mut since) {
            since.not_known.push(format!(
                "the code of the commit {commit}, which a survey was true for, does not read: {why}"
            ));
        }
    }
    since
}

fn at_commit<'s>(
    repo: &Path,
    commit: &str,
    sections: &[Shown<'s>],
    documents: &HashSet<String>,
    since: &mut Since<'s>,
) -> Result<(), String> {
    // a record holds any text here, and git would take one that starts with `-` for an option
    let commit = &code_commit::commit_id(commit).ok_or("it is no full commit id")?;
    let now = code_commit::head();
    let Changes { files, moved } = Changes::between(repo, commit, now)?;
    if files.iter().all(|file| documents.contains(file)) {
        return Ok(());
    }
    let held = names(repo, &["ls-tree", "-r", "--name-only", "-z", commit])?;
    let mut by_name: HashMap<&str, Vec<&str>> = HashMap::new();
    for file in &held {
        let name = file.rsplit('/').next().unwrap_or(file);
        by_name.entry(name).or_default().push(file);
    }
    let mut texts = Texts {
        repo,
        read: HashMap::new(),
    };
    let mut elsewhere = Vec::new();
    for section in sections {
        let mut code: Vec<String> = named(section.proof, &by_name)
            .into_iter()
            .filter(|file| files.contains(*file) && !documents.contains(*file))
            .map(str::to_string)
            .collect();
        if code.is_empty() {
            continue;
        }
        let path_then = moved.get(section.path).map_or(section.path, String::as_str);
        texts.read(commit, path_then)?;
        texts.read(now, section.path)?;
        let Some(before) = texts.parts(commit, path_then, section.name) else {
            elsewhere.push(format!("`{}`", section.id));
            continue;
        };
        let after = texts.parts(now, section.path, section.name);
        // what was added below it is a section of its own
        let is_same = after.is_some_and(|after| {
            let mut parts = before.iter();
            parts.all(|(id, words)| after.get(id) == Some(words))
        });
        if is_same {
            code.sort_unstable();
            since.changed.insert(section.id, code);
        }
    }
    if !elsewhere.is_empty() {
        since.not_known.push(format!(
            "whether the text of {} changed since the commit {commit} of a survey is not known: at that commit it stood in another file",
            elsewhere.join(", ")
        ));
    }
    Ok(())
}

/// What is different between two commits.
#[derive(Default)]
struct Changes {
    /// The files that were changed, added or deleted.
    files: HashSet<String>,
    /// Where a file that only moved was before, by its path now.
    moved: HashMap<String, String>,
}

impl Changes {
    fn between(repo: &Path, before: &str, now: &str) -> Result<Changes, String> {
        let range = format!("{before}..{now}");
        // only the same bytes under another name count as moved: to find more, git reads every file
        let args = [
            "diff",
            "--name-status",
            "-M100%",
            "--relative",
            "-z",
            &range,
            "--",
        ];
        let mut said = names(repo, &args)?.into_iter();
        let mut changes = Changes::default();
        while let (Some(status), Some(path)) = (said.next(), said.next()) {
            if status.starts_with('R') {
                let now = said.next().ok_or("git names no new path of a moved file")?;
                changes.moved.insert(now, path);
            } else {
                changes.files.insert(path);
            }
        }
        Ok(changes)
    }
}

/// The names `git` lists, which ends each with a NUL.
fn names(repo: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    let listed = GitCall::new(repo)
        .args(args)
        .no_lazy_fetch()
        .tree_listing()
        .run()
        .map_err(|error| error.to_string())?;
    let names = listed.stdout.split(|&byte| byte == 0);
    Ok(names
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect())
}

/// The files `proof` names, by their path or the end of it. What fits several files names none of them.
fn named<'f>(proof: &str, by_name: &HashMap<&str, Vec<&'f str>>) -> HashSet<&'f str> {
    // a word of another script can follow a path without a space, as a Korean particle does
    let is_of_path =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '@' | '+');
    proof
        .split(|c| !is_of_path(c))
        .map(|word| word.trim_end_matches('.').trim_start_matches("./"))
        .filter(|word| word.contains('.'))
        .filter_map(|word| {
            let name = word.rsplit('/').next()?;
            let mut files = by_name.get(name)?.iter().filter(|file| {
                file.strip_suffix(word)
                    .is_some_and(|before| before.is_empty() || before.ends_with('/'))
            });
            let file = files.next()?;
            files.next().is_none().then_some(*file)
        })
        .collect()
}

/// A file of the design at a commit.
struct Document {
    text: String,
    headings: Vec<Heading>,
}

/// The files of the design, each read once at each commit.
struct Texts<'r> {
    repo: &'r Path,
    read: HashMap<(String, String), Option<Document>>,
}

impl Texts<'_> {
    fn read(&mut self, commit: &str, path: &str) -> Result<(), String> {
        let key = (commit.to_string(), path.to_string());
        if !self.read.contains_key(&key) {
            let bytes =
                code_commit::held_at(self.repo, commit, path).map_err(|error| error.to_string())?;
            let document = bytes.map(|bytes| {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let headings = headings_of(&text);
                Document { text, headings }
            });
            self.read.insert(key, document);
        }
        Ok(())
    }

    /// [`Document::parts`] of a file that was [read](Self::read); `None` when the section was not there.
    fn parts<'t>(
        &'t self,
        commit: &str,
        path: &str,
        name: &'t str,
    ) -> Option<HashMap<&'t str, Vec<&'t str>>> {
        let key = (commit.to_string(), path.to_string());
        self.read.get(&key)?.as_ref()?.parts(name)
    }
}

impl Document {
    /// The words of the section with the id `name` and of each section below it, by their ids. A heading without an id
    /// belongs to the section it stands in.
    fn parts<'t>(&'t self, name: &'t str) -> Option<HashMap<&'t str, Vec<&'t str>>> {
        let mut headings = self.headings.iter();
        let own = headings.find(|heading| heading.id.as_deref() == Some(name))?;
        let mut end = usize::MAX;
        let mut below = HashMap::new();
        for heading in headings {
            if heading.level <= own.level {
                end = heading.line;
                break;
            }
            if let Some(id) = heading.id.as_deref() {
                below.insert(heading.line, id);
            }
        }
        let mut part = name;
        let mut parts = HashMap::from([(name, Vec::new())]);
        let lines = self.text.lines().enumerate().take(end);
        for (number, line) in lines.skip(own.line + 1) {
            part = below.get(&number).copied().unwrap_or(part);
            let words = line.split_whitespace();
            parts.entry(part).or_default().extend(words);
        }
        Some(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_names_a_file_by_its_path_or_an_end_of_it_that_fits_one() {
        let files = [
            "apps/shop/login.rs",
            "packages/auth/login.rs",
            "packages/auth/src/rank.live.ts",
        ];
        let mut by_name: HashMap<&str, Vec<&str>> = HashMap::new();
        for file in files {
            let name = file.rsplit('/').next().unwrap();
            by_name.entry(name).or_default().push(file);
        }
        for (proof, wanted) in [
            (
                "acme 3f2a91bc, read: packages/auth/login.rs:130; rank.live.ts.",
                vec!["packages/auth/login.rs", "packages/auth/src/rank.live.ts"],
            ),
            ("auth/login.rs를 읽음", vec!["packages/auth/login.rs"]),
            ("login.rs", vec![]),
            ("xauth/login.rs and https://example.com/a.b", vec![]),
        ] {
            let mut found: Vec<&str> = named(proof, &by_name).into_iter().collect();
            found.sort_unstable();
            assert_eq!(found, wanted, "{proof}");
        }
    }

    #[test]
    fn a_section_ends_at_the_next_heading_that_is_not_below_it() {
        let text = "# Shop {#shop}\n\n## Login {#login}\n\nA  b\n\n### Plain\n\n### Code {#code}\n\nc\n\n## Pay {#pay}\n\nd\n";
        let document = Document {
            text: text.to_string(),
            headings: headings_of(text),
        };
        let words = |name, part: &str| document.parts(name).map(|parts| parts[part].join(" "));
        assert_eq!(words("login", "login").unwrap(), "A b ### Plain");
        assert_eq!(words("login", "code").unwrap(), "### Code {#code} c");
        assert_eq!(words("pay", "pay").unwrap(), "d");
        assert_eq!(document.parts("login").unwrap().len(), 2);
        assert!(document.parts("gone").is_none());
    }
}
