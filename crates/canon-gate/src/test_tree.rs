//! Where the Rust test functions a report names are in the tree that is judged (0.66, `docs/design/test-targets.md`).
//!
//! The tree is listed once and each `.rs` file read once, for the names the caller asks about. The text is only cut
//! into words, marks and strings, with comments dropped: no macro is expanded and nothing is run, so a name the text
//! does not settle is [`Look::Untold`], never a guess.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::Path;

use canon_store::code_commit;
use canon_store::git::GitCall;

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
    /// Read the tree of `repo` (the named commit's on a server) for `names`; `None` when it cannot be listed.
    pub fn read(repo: &Path, names: impl IntoIterator<Item = &'n str>) -> Option<Self> {
        let listed = list(repo)?;
        let (manifests, sources): (Vec<&str>, Vec<&str>) = listed
            .iter()
            .map(String::as_str)
            .filter(|path| is_manifest(path) || path.ends_with(".rs"))
            .partition(|path| is_manifest(path));
        let mut tree = TestTree {
            packages: Vec::new(),
            names: names
                .into_iter()
                .map(|name| (name, Places::default()))
                .collect(),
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
        let sources_unread = each_file(repo, &sources, |path, text| {
            tree.index(owner(path, &package_at), text);
        })
        .is_err();
        tree.partial = manifests_unread || sources_unread;
        Some(tree)
    }

    fn package(&self, name: &str) -> Option<usize> {
        self.packages.iter().position(|known| known == name)
    }

    /// Whether the tree has a package of this name.
    pub fn has_package(&self, name: &str) -> bool {
        self.package(name).is_some()
    }

    /// The names to ask [`Self::read`] for, for one test path.
    pub fn names_of(case: &str) -> impl Iterator<Item = &str> {
        case.split("::").map(bare)
    }

    /// What the tree says of the test `case` (`module::function`, a generated case after it) of `package`.
    pub fn look_up(&self, package: &str, case: &str) -> Look {
        if !Self::names_of(case).all(is_identifier) {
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

    /// Note what one `.rs` file of `package` says of the names asked about.
    fn index(&mut self, package: Option<usize>, text: &str) {
        let mut attribute: Option<Attribute> = None;
        let mut hash = false;
        let (mut test, mut generator) = (false, false);
        // `fn` was the last word; then `fn [`, which `paste!` follows with `<`; or `fn name`, which `seq!` follows
        // with `~`.
        let (mut after_fn, mut after_fn_bracket, mut after_name) = (false, false, false);
        let mut after_mod = false;
        scan(text, |token| {
            if let Some(open) = attribute.as_mut() {
                if let Token::Word(word) = token {
                    self.written(package, word);
                } else if let Token::Text(text) = token {
                    self.written_in(package, text);
                }
                if open.take(token) {
                    test |= open.is_test;
                    generator |= open.is_generator;
                    attribute = None;
                }
                return;
            }
            let bracket = std::mem::take(&mut after_fn_bracket) && token == Token::Mark(b'<');
            let tilde = std::mem::take(&mut after_name) && token == Token::Mark(b'~');
            if bracket || tilde {
                self.composing.extend(package);
            }
            if std::mem::take(&mut after_fn) {
                match token {
                    Token::Word(name) => {
                        match self.names.get_mut(name) {
                            Some(places) if test => places.tests.push((package, generator)),
                            Some(places) => places.functions.extend(package),
                            None => {}
                        }
                        (test, generator) = (false, false);
                        after_name = true;
                        return;
                    }
                    Token::Mark(b'[') => after_fn_bracket = true,
                    _ => {}
                }
            }
            if std::mem::take(&mut after_mod) {
                if let Token::Word(name) = token {
                    if let Some(places) = self.names.get_mut(name) {
                        places.modules.extend(package);
                    }
                }
            }
            match token {
                Token::Word("fn") => after_fn = true,
                Token::Word("mod") => after_mod = true,
                Token::Word(word) => self.written(package, word),
                Token::Text(text) => self.written_in(package, text),
                Token::Mark(b'[') if hash => attribute = Some(Attribute::default()),
                Token::Mark(b';' | b'{' | b'}') => (test, generator) = (false, false),
                Token::Mark(_) => {}
            }
            // `#[` and `#![`.
            hash = token == Token::Mark(b'#') || (hash && token == Token::Mark(b'!'));
        });
    }

    fn written(&mut self, package: Option<usize>, word: &str) {
        if let Some(places) = self.names.get_mut(word) {
            places.written.extend(package);
        }
    }

    fn written_in(&mut self, package: Option<usize>, text: &str) {
        for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            self.written(package, word);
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

/// Cut Rust source into words, marks and strings; comments, numbers, characters and lifetimes are dropped.
fn scan<'t>(source: &'t str, mut visit: impl FnMut(Token<'t>)) {
    let bytes = source.as_bytes();
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    // Past the closing quote of a string whose text starts at `from`, with `\` escapes.
    let string_end = |from: usize| {
        let mut i = from;
        while i < bytes.len() && bytes[i] != b'"' {
            i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
        i.min(bytes.len())
    };
    let word_end = |from: usize| {
        let mut i = from;
        while is_word_byte(at(i)) {
            i += 1;
        }
        i
    };
    let mut i = 0;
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
                visit(Token::Text(source.get(i + 1..end).unwrap_or_default()));
                i = end + 1;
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
                    visit(Token::Text(&source[from..to]));
                    i = to + close.len();
                } else if word == "r" && hashes == 1 {
                    // A raw identifier: the word after `r#` is the name.
                    i = end + 1;
                } else {
                    // `b"…"` and `c"…"` are strings: the prefix is no word.
                    if !(matches!(word, "b" | "c") && matches!(at(end), b'"' | b'\'')) {
                        visit(Token::Word(word));
                    }
                    i = end;
                }
            }
            b if b.is_ascii_whitespace() => i += 1,
            b => {
                visit(Token::Mark(b));
                i += 1;
            }
        }
    }
}

/// A byte of an identifier. Outside strings and comments a byte past ASCII is part of one.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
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
        ];
        let tree = tree(&names);
        for found in [
            "tests::plain",
            "with_a_runtime",
            "tests::parametrised::case_1_small",
            "under_cfg_attr",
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
