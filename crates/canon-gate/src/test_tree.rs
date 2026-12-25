//! Where the Rust test functions a report names are in the tree that is judged (0.66, `docs/design/test-targets.md`).
//!
//! The tree is listed once, for the tests the caller asks about. The text is only cut into words, marks and strings,
//! with comments dropped: no macro is expanded and nothing is run, so a name the text does not settle is
//! [`Look::Untold`], never a guess. Each `.rs` file is read once. It is looked through for what it defines: only `fn`,
//! `mod`, attributes and the ends of items are cut, and the rest is stepped over. When a test has no test function of
//! its name, the files that hold such a name are then cut whole, to see whether it is written there.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use canon_store::code_commit;
use canon_store::git::GitCall;
use regex::bytes::Regex;

/// Where a comment, a literal, an attribute, the end of an item, `fn` or `mod` may begin. Nothing between two of them
/// changes how the text after it is cut, and nothing there defines a name.
static ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?-u)/[/*]|["'#;{}]|\b(?:(?:br|cr|r)#*"|fn\b|mod\b)"#)
        .expect("the anchor pattern is valid")
});

/// The closing quote of a string, or the `\` that keeps the byte after it in the string.
static QUOTE_OR_ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"["\\]"#).expect("the quote pattern is valid"));

/// What the tree says of one test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The package the report names has the test.
    Found,
    /// Nothing in the tree is, or could be, that test.
    Gone,
    /// The text of the tree does not settle it.
    Untold,
}

/// The test functions of a tree, for the names it was asked about.
#[derive(Debug)]
pub struct TestTree<'n> {
    /// The package names of the tree; a package is its position here.
    packages: Vec<String>,
    names: HashMap<&'n str, Places>,
    /// Packages that put function names together (`fn [<…>]` of `paste!`, `fn name_~N` of `seq!`).
    composing: HashSet<usize>,
    /// A file could not be read, so what was not found may be in it.
    partial: bool,
    /// The tree has submodules, whose files are not listed.
    submodules: bool,
}

#[derive(Debug, Default)]
struct Places {
    /// A function of this name under a test attribute: its package, and whether its cases are named after it.
    tests: Vec<(Option<usize>, bool)>,
    /// The packages with a function of this name under any other attribute, or none.
    functions: BTreeSet<usize>,
    /// The packages with a module of this name.
    modules: BTreeSet<usize>,
    /// The packages that write the name in any other way.
    written: BTreeSet<usize>,
}

impl<'n> TestTree<'n> {
    /// Read the tree of `repo` (the named commit's on a server) for the tests `cases` name, each a path as
    /// `module::function`; `None` when it cannot be listed.
    pub fn read(repo: &Path, cases: impl IntoIterator<Item = &'n str>) -> Option<Self> {
        let listed = list(repo)?;
        let (manifests, sources): (Vec<&str>, Vec<&str>) = listed
            .iter()
            .map(String::as_str)
            .filter(|path| is_manifest(path) || path.ends_with(".rs"))
            .partition(|path| is_manifest(path));
        let mut names = HashMap::new();
        let mut leaves = BTreeSet::new();
        for case in cases.into_iter().filter(|case| is_path(case)) {
            names.extend(names_of(case).map(|name| (name, Places::default())));
            leaves.extend(names_of(case).last());
        }
        let mut tree = TestTree {
            packages: Vec::new(),
            names,
            composing: HashSet::new(),
            partial: false,
            // Asked of the listing: a server's folder holds the records and none of the product's files.
            submodules: listed.iter().any(|path| path == ".gitmodules"),
        };
        let mut package_at: HashMap<&str, usize> = HashMap::new();
        let manifests_unread = each_file(repo, &manifests, |path, text| {
            let Some(name) = package_name(text) else {
                return;
            };
            let at = tree.package(name).unwrap_or_else(|| {
                tree.packages.push(name.to_string());
                tree.packages.len() - 1
            });
            package_at.insert(directory(path), at);
        })
        .is_err();
        // Held for the second look: asking git for a commit's files again would cost more than their bytes do here.
        let mut read = Vec::with_capacity(sources.len());
        let sources_unread = each_file(repo, &sources, |path, text| {
            let package = owner(path, &package_at);
            tree.index(package, text);
            read.push((package, text.to_string()));
        })
        .is_err();
        tree.partial = manifests_unread || sources_unread;
        // Whether a name is written matters only where no test function has it.
        leaves.retain(|leaf| tree.names.get(leaf).is_some_and(|p| p.tests.is_empty()));
        if !leaves.is_empty() {
            let leaves: Vec<&str> = leaves.into_iter().collect();
            // Identifiers, so none holds a mark of the pattern's language. Without a pattern every file is cut.
            let any = Regex::new(&leaves.join("|")).ok();
            for (package, text) in &read {
                if any.as_ref().is_none_or(|any| any.is_match(text.as_bytes())) {
                    tree.note_written(*package, text);
                }
            }
        }
        Some(tree)
    }

    fn package(&self, name: &str) -> Option<usize> {
        self.packages.iter().position(|known| known == name)
    }

    /// Whether the tree has a package of this name.
    pub fn has_package(&self, name: &str) -> bool {
        self.package(name).is_some()
    }

    /// What the tree says of the test `case` (`module::function`, a generated case after it) of `package`.
    pub fn look_up(&self, package: &str, case: &str) -> Look {
        if !is_path(case) {
            return Look::Untold;
        }
        let mut names = case.rsplit("::").map(bare);
        let Some(leaf) = names.next() else {
            return Look::Untold;
        };
        let at = self.package(package);
        let here = |packages: &BTreeSet<usize>| at.is_some_and(|at| packages.contains(&at));
        let tested = |places: &Places, generated: bool| {
            at.is_some()
                && places
                    .tests
                    .iter()
                    .any(|(owner, generator)| *owner == at && (*generator || !generated))
        };
        let places = self.names.get(leaf);
        if places.is_some_and(|p| tested(p, false)) {
            return Look::Found;
        }
        // Whether the text leaves a way for the test to be there. A tree with no cargo package at all says nothing: a
        // folder of records without the product's code is one.
        let mut unsettled = places
            .is_some_and(|p| !p.tests.is_empty() || here(&p.written) || here(&p.functions))
            || at.is_some_and(|at| self.composing.contains(&at))
            || self.partial
            || self.packages.is_empty()
            || (at.is_none() && self.submodules);
        // Whether a module stands between the segment looked at and the last one.
        let mut past_module = false;
        for parent in names.filter_map(|name| self.names.get(name)) {
            if tested(parent, true) {
                return Look::Found;
            }
            // A function of this package under an attribute canon does not know may name cases after itself
            // (`#[apply(…)]`, `#[test_casing]`); a generator in another package may have been moved there. The cases of
            // a function hold no module of the source, so a segment before one is a module of the path.
            let function = here(&parent.functions)
                || at.is_some() && parent.tests.iter().any(|(owner, _)| *owner == at);
            unsettled |=
                parent.tests.iter().any(|(_, generator)| *generator) || (function && !past_module);
            past_module |= here(&parent.modules);
        }
        if unsettled {
            Look::Untold
        } else {
            Look::Gone
        }
    }

    /// Note what one `.rs` file of `package` defines of the names asked about.
    fn index(&mut self, package: Option<usize>, text: &str) {
        let bytes = text.as_bytes();
        let mut lexer = Lexer {
            source: text,
            at: 0,
        };
        let (mut test, mut generator) = (false, false);
        while let Some(anchor) = ANCHOR.find_at(bytes, lexer.at) {
            let from = anchor.start();
            // The end of a longer word (`érfn`) begins nothing.
            if from > 0 && is_word_byte(bytes[from]) && is_word_byte(bytes[from - 1]) {
                lexer.at = from + 1;
                continue;
            }
            lexer.at = from;
            // Past a comment this is the token after it, which may be any.
            let Some(token) = lexer.next() else {
                break;
            };
            match token {
                Token::Mark(b';' | b'{' | b'}') => (test, generator) = (false, false),
                // `#[` and `#![`.
                Token::Mark(b'#') => {
                    let after = lexer.at;
                    let mut open = lexer.next();
                    if open == Some(Token::Mark(b'!')) {
                        open = lexer.next();
                    }
                    if open != Some(Token::Mark(b'[')) {
                        lexer.at = after;
                        continue;
                    }
                    let mut attribute = Attribute::default();
                    for token in lexer.by_ref() {
                        if attribute.take(token) {
                            test |= attribute.is_test;
                            generator |= attribute.is_generator;
                            break;
                        }
                    }
                }
                Token::Word("fn") => {
                    let after = lexer.at;
                    match lexer.next() {
                        Some(Token::Word(name)) => {
                            match self.names.get_mut(name) {
                                Some(places) if test => places.tests.push((package, generator)),
                                Some(places) => places.functions.extend(package),
                                None => {}
                            }
                            (test, generator) = (false, false);
                            // `fn name_~N` of `seq!`.
                            let after = lexer.at;
                            if lexer.next() == Some(Token::Mark(b'~')) {
                                self.composing.extend(package);
                            } else {
                                lexer.at = after;
                            }
                        }
                        // `fn [<…>]` of `paste!`.
                        Some(Token::Mark(b'[')) if lexer.next() == Some(Token::Mark(b'<')) => {
                            self.composing.extend(package);
                            lexer.at = after;
                        }
                        _ => lexer.at = after,
                    }
                }
                Token::Word("mod") => {
                    let after = lexer.at;
                    if let Some(Token::Word(name)) = lexer.next() {
                        if let Some(places) = self.names.get_mut(name) {
                            places.modules.extend(package);
                        }
                    }
                    lexer.at = after;
                }
                Token::Word(_) | Token::Mark(_) | Token::Text(_) => {}
            }
        }
    }

    /// Note which of the names asked about one `.rs` file of `package` writes, in any way.
    fn note_written(&mut self, package: Option<usize>, text: &str) {
        for token in (Lexer {
            source: text,
            at: 0,
        }) {
            match token {
                Token::Word(word) => self.written(package, word),
                Token::Text(text) => {
                    for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
                        self.written(package, word);
                    }
                }
                Token::Mark(_) => {}
            }
        }
    }

    fn written(&mut self, package: Option<usize>, word: &str) {
        if let Some(places) = self.names.get_mut(word) {
            places.written.extend(package);
        }
    }
}

/// An attribute being read, from after its `#[`.
#[derive(Debug, Default)]
struct Attribute<'t> {
    depth: usize,
    /// The last word of the path, while the path is being read.
    path_end: &'t str,
    path_read: bool,
    is_test: bool,
    is_generator: bool,
}

impl<'t> Attribute<'t> {
    /// Take the next token; `true` when it closed the attribute.
    fn take(&mut self, token: Token<'t>) -> bool {
        match token {
            Token::Word(word) if !self.path_read => self.path_end = word,
            // Inside `cfg_attr(…)` the attribute it gives is one of the words.
            Token::Word(word) if self.path_end == "cfg_attr" => self.judge(word),
            Token::Mark(b':') | Token::Text(_) => {}
            Token::Mark(mark) => {
                if !self.path_read {
                    self.path_read = true;
                    let end = self.path_end;
                    self.judge(end);
                }
                match mark {
                    b'[' => self.depth += 1,
                    b']' if self.depth == 0 => return true,
                    b']' => self.depth -= 1,
                    _ => {}
                }
            }
            Token::Word(_) => {}
        }
        false
    }

    /// `#[test]`, `#[tokio::test]`, `#[rstest]`, `#[test_case]`, `#[quickcheck]`: what makes a function a test.
    fn judge(&mut self, word: &str) {
        self.is_generator |= matches!(word, "rstest" | "test_case" | "test_matrix");
        self.is_test |= word.contains("test") || word == "quickcheck";
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'t> {
    Word(&'t str),
    Mark(u8),
    /// The inside of a string literal.
    Text(&'t str),
}

/// Cuts Rust source into words, marks and strings; comments, numbers, characters and lifetimes are dropped.
struct Lexer<'t> {
    source: &'t str,
    /// Where the next token is looked for.
    at: usize,
}

impl<'t> Iterator for Lexer<'t> {
    type Item = Token<'t>;

    fn next(&mut self) -> Option<Token<'t>> {
        let source = self.source;
        let bytes = source.as_bytes();
        let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
        // The closing quote of a string whose text starts at `from`, with `\` escapes.
        let string_end = |mut from: usize| loop {
            match QUOTE_OR_ESCAPE.find_at(bytes, from.min(bytes.len())) {
                Some(found) if bytes[found.start()] == b'"' => break found.start(),
                Some(found) => from = found.start() + 2,
                None => break bytes.len(),
            }
        };
        let word_end = |from: usize| {
            let mut i = from;
            while is_word_byte(at(i)) {
                i += 1;
            }
            i
        };
        let mut i = self.at;
        while i < bytes.len() {
            match bytes[i] {
                b'/' if at(i + 1) == b'/' => {
                    i = source[i..].find('\n').map_or(bytes.len(), |n| i + n);
                }
                b'/' if at(i + 1) == b'*' => {
                    let mut depth = 1;
                    i += 2;
                    while i < bytes.len() && depth > 0 {
                        match (bytes[i], at(i + 1)) {
                            (b'/', b'*') => (depth, i) = (depth + 1, i + 2),
                            (b'*', b'/') => (depth, i) = (depth - 1, i + 2),
                            _ => i += 1,
                        }
                    }
                }
                b'"' => {
                    let end = string_end(i + 1);
                    self.at = end + 1;
                    return Some(Token::Text(source.get(i + 1..end).unwrap_or_default()));
                }
                b'\'' if at(i + 1) == b'\\' => {
                    i += 3;
                    while i < bytes.len() && bytes[i] != b'\'' {
                        i += 1;
                    }
                    i += 1;
                }
                b'\'' => {
                    let width = source[i + 1..].chars().next().map_or(0, char::len_utf8);
                    i = if at(i + 1 + width) == b'\'' {
                        i + width + 2
                    } else {
                        word_end(i + 1)
                    };
                }
                b if b.is_ascii_digit() => i = word_end(i),
                b if is_word_byte(b) => {
                    let end = word_end(i);
                    let word = &source[i..end];
                    let hashes = bytes[end..].iter().take_while(|&&b| b == b'#').count();
                    if matches!(word, "r" | "br" | "cr") && at(end + hashes) == b'"' {
                        let from = end + hashes + 1;
                        let close = format!("\"{}", &"################"[..hashes.min(16)]);
                        let to = source[from..]
                            .find(&close)
                            .map_or(bytes.len(), |n| from + n);
                        self.at = to + close.len();
                        return Some(Token::Text(&source[from..to]));
                    } else if word == "r" && hashes == 1 {
                        // A raw identifier: the word after `r#` is the name.
                        i = end + 1;
                    } else if matches!(word, "b" | "c") && matches!(at(end), b'"' | b'\'') {
                        // `b"…"` and `c"…"` are strings: the prefix is no word.
                        i = end;
                    } else {
                        self.at = end;
                        return Some(Token::Word(word));
                    }
                }
                b if b.is_ascii_whitespace() => i += 1,
                b => {
                    self.at = i + 1;
                    return Some(Token::Mark(b));
                }
            }
        }
        self.at = i;
        None
    }
}

/// A byte of an identifier. Outside strings and comments a byte past ASCII is part of one.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// The names of a test path, the function last.
fn names_of(case: &str) -> impl Iterator<Item = &str> {
    case.split("::").map(bare)
}

/// Whether `case` is a Rust path, and so may be a test of the tree.
fn is_path(case: &str) -> bool {
    names_of(case).all(is_identifier)
}

fn bare(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

fn is_identifier(name: &str) -> bool {
    name.chars().next().is_some_and(|first| !first.is_numeric())
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn is_manifest(path: &str) -> bool {
    path == "Cargo.toml" || path.ends_with("/Cargo.toml")
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The package whose directory is the nearest one above `path`.
fn owner(path: &str, package_at: &HashMap<&str, usize>) -> Option<usize> {
    let mut dir = directory(path);
    loop {
        if let Some(package) = package_at.get(dir) {
            return Some(*package);
        }
        if dir.is_empty() {
            return None;
        }
        dir = directory(dir);
    }
}

/// `name` of the `[package]` table of a `Cargo.toml`; a manifest of a workspace alone has none.
fn package_name(manifest: &str) -> Option<&str> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line.split('#').next().map(str::trim_end) == Some("[package]");
            continue;
        }
        if !in_package {
            continue;
        }
        let Some(value) = line
            .strip_prefix("name")
            .and_then(|rest| rest.trim_start().strip_prefix('='))
        else {
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        return value[1..].split(quote).next();
    }
    None
}

/// The files of the tree that may be Rust source or a manifest.
fn list(repo: &Path) -> Option<Vec<String>> {
    if code_commit::named().is_some() {
        return code_commit::files(repo);
    }
    let listed = GitCall::new(repo)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "*.rs",
            "*Cargo.toml",
            ".gitmodules",
        ])
        .tree_listing()
        .run()
        .ok()?;
    let mut paths: Vec<String> = listed
        .stdout
        .split(|&b| b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect();
    // An unmerged path is listed once per stage.
    paths.dedup();
    Some(paths)
}

/// Give `read` the text of each of `paths`. A file that is listed and gone is none; `Err` when another could not be
/// read, after the rest were.
fn each_file<'p>(
    repo: &Path,
    paths: &[&'p str],
    mut read: impl FnMut(&'p str, &str),
) -> io::Result<()> {
    if code_commit::read_committed(repo, paths, |path, bytes| {
        read(path, &String::from_utf8_lossy(bytes));
    })? {
        return Ok(());
    }
    let mut unread = Ok(());
    for &path in paths {
        match std::fs::read(repo.join(path)) {
            Ok(bytes) => read(path, &String::from_utf8_lossy(&bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => unread = Err(e),
        }
    }
    unread
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r##"
//! fn in_a_comment() {}
/* /* fn in_a_nested_comment() */ fn still_in_it() */
const FIXTURE: &str = r#"#[test] fn in_a_raw_string() {}"#;
const PLAIN: &str = "a \" fn in_a_string() {}";
fn no_attribute() {}
#[test]
fn plain() { let quote = '"'; let lifetime: &'static str = ""; }
#[tokio::test(flavor = "multi_thread")]
pub(crate) async fn with_a_runtime() {}
#[rstest]
#[case::small(1)]
fn parametrised(#[case] n: u32) {}
#[cfg_attr(not(miri), test)]
fn under_cfg_attr() {}
#[cfg(test)]
fn test_helper() {}
#[apply(template)]
fn applied() {}
#[test_casing(3, CASES)]
#[test]
fn cased(n: u32) {}
#[test]
fn single() {}
mod tests {}
fn config() {}
mod config;
made_by_a_macro!(from_an_argument);
#[test]
// Said of it.
/* And this. */ fn behind_comments() {}
"##;

    fn tree<'n>(names: &[&'n str]) -> TestTree<'n> {
        let mut tree = TestTree {
            packages: vec!["own".to_string(), "other".to_string()],
            names: names.iter().map(|n| (*n, Places::default())).collect(),
            composing: HashSet::new(),
            partial: false,
            submodules: false,
        };
        tree.index(Some(0), SOURCE);
        tree.note_written(Some(0), SOURCE);
        tree
    }

    /// gate.deleted-test.01: what counts as found, and what is never read as a definition.
    #[test]
    fn gate_deleted_test_01_only_a_function_under_a_test_attribute_is_a_test() {
        let names = [
            "plain",
            "with_a_runtime",
            "parametrised",
            "under_cfg_attr",
            "case_1_small",
            "in_a_comment",
            "in_a_nested_comment",
            "still_in_it",
            "in_a_raw_string",
            "in_a_string",
            "no_attribute",
            "test_helper",
            "from_an_argument",
            "deleted",
            "tests",
            "applied",
            "cased",
            "single",
            "case_1",
            "config",
            "behind_comments",
        ];
        let tree = tree(&names);
        for found in [
            "tests::plain",
            "with_a_runtime",
            "tests::parametrised::case_1_small",
            "under_cfg_attr",
            "behind_comments",
        ] {
            assert_eq!(tree.look_up("own", found), Look::Found, "{found}");
        }
        for gone in [
            "tests::deleted",
            "in_a_comment",
            "in_a_nested_comment",
            "still_in_it",
            // `config` is a function too, but a module stands after it: it is the path, not what generated the case.
            "config::tests::deleted",
        ] {
            assert_eq!(tree.look_up("own", gone), Look::Gone, "{gone}");
        }
        for untold in [
            "in_a_raw_string",
            "in_a_string",
            "no_attribute",
            "test_helper",
            "from_an_argument",
            "a case of another runner",
            // Cases an attribute canon does not know may have named after `applied`, `cased` or `single`.
            "tests::applied::case_1",
            "cased::case_1",
            "single::case_1",
        ] {
            assert_eq!(tree.look_up("own", untold), Look::Untold, "{untold}");
        }
        // The test is in the tree, in another package than the report names.
        assert_eq!(tree.look_up("other", "plain"), Look::Untold);
    }

    /// gate.deleted-test.02: a package that puts function names together hides nothing as gone.
    #[test]
    fn gate_deleted_test_02_a_package_that_composes_names_cannot_be_told() {
        for composing in [
            "paste! { #[test] fn [<composed_ $x>]() {} }",
            "seq!(N in 0..3 { #[test] fn composed_~N() {} });",
        ] {
            let mut tree = tree(&["composed_1"]);
            assert_eq!(tree.look_up("own", "composed_1"), Look::Gone);
            tree.index(Some(0), composing);
            assert_eq!(
                tree.look_up("own", "composed_1"),
                Look::Untold,
                "{composing}"
            );
            assert_eq!(tree.look_up("other", "composed_1"), Look::Gone);
        }
    }

    #[test]
    fn the_package_of_a_manifest_is_its_package_table_name() {
        assert_eq!(
            package_name("[workspace]\n[package] # c\nname = \"a-b\"\n"),
            Some("a-b")
        );
        assert_eq!(package_name("[[bin]]\nname = \"x\"\n"), None);
    }
}
