//! Where the Rust test functions a report names are in the tree that is judged (0.68, `docs/design/050-test-targets.md`).
//!
//! The tree is listed once, for the tests the caller asks about. The text is only cut into words, marks and strings,
//! with comments dropped: no macro is expanded and nothing is run, so a name the text does not settle is
//! [`Look::Untold`], never a guess. Each `.rs` file is read once. It is looked through for what it defines: only `fn`,
//! `mod`, attributes, the ends of items and what may make names are cut, and the rest is stepped over. When a test has
//! no test function of its name, the files that hold such a name are then cut whole, to see whether it is written there.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use canon_store::code_commit;
use canon_store::git::GitCall;
use regex::bytes::Regex;

/// Where a comment, a literal, an attribute, the end of an item, `fn`, `mod`, `include` or `concat_idents` may begin.
/// Nothing between two of them changes how the text after it is cut, and nothing there defines a name.
static ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?-u)/[/*]|["'#;{}]|\b(?:(?:br|cr|r)#*"|fn\b|mod\b|include\b|concat_idents\b)"#)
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
    /// Where a package's test names are not all given by the text it lists: the package, and the module they lie under
    /// (empty: any of it). None of those is gone.
    hidden: HashSet<(usize, String)>,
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
        let Listing { files, left } = list(repo)?;
        let (manifests, sources): (Vec<&str>, Vec<&str>) = files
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
            hidden: HashSet::new(),
            partial: false,
            // Asked of the listing: a server's folder holds the records and none of the product's files.
            submodules: files.iter().any(|path| path == ".gitmodules"),
        };
        let mut package_at: HashMap<&str, usize> = HashMap::new();
        // The packages with a target whose root is not where its name says.
        let mut moved = HashSet::new();
        let manifests_unread = each_file(repo, &manifests, |path, text| {
            let manifest = manifest(text);
            let Some(name) = manifest.package else {
                return;
            };
            let at = tree.package(name).unwrap_or_else(|| {
                tree.packages.push(name.to_string());
                tree.packages.len() - 1
            });
            package_at.insert(directory(path), at);
            if manifest.own_harness {
                tree.hide(Some(at));
            }
            if manifest.own_roots {
                moved.insert(at);
            }
        })
        .is_err();
        // What is left out of a package hides its names; a manifest left out, whose package a file is.
        for path in &left {
            if is_manifest(path) {
                tree.partial = true;
            } else if path.ends_with(".rs") {
                tree.hide(owner(path, &package_at).map(|(at, _)| at));
            }
        }
        if tree.submodules {
            tree.partial |= each_file(repo, &[".gitmodules"], |_, text| {
                for path in submodule_paths(text) {
                    tree.hide(owner(path, &package_at).map(|(at, _)| at));
                }
            })
            .is_err();
        }
        // Held for the second look: asking git for a commit's files again would cost more than their bytes do here.
        let mut read = Vec::with_capacity(sources.len());
        let sources_unread = each_file(repo, &sources, |path, text| {
            let package = owner(path, &package_at);
            let at = package.map(|(at, _)| at);
            if tree.index(at, text) {
                if let Some((at, below)) = package {
                    let module = if moved.contains(&at) {
                        String::new()
                    } else {
                        module_of(below)
                    };
                    tree.hidden.insert((at, module));
                }
            }
            read.push((at, text.to_string()));
        })
        .is_err();
        tree.partial |= manifests_unread || sources_unread;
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

    /// None of the names of `package` is gone.
    fn hide(&mut self, package: Option<usize>) {
        self.hidden
            .extend(package.map(|package| (package, String::new())));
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
            || at.is_some_and(|at| {
                self.hidden
                    .iter()
                    .any(|(package, module)| *package == at && under(case, module))
            })
            || self.partial
            || self.packages.is_empty()
            || (at.is_none() && self.submodules);
        // Whether a module stands between the segment looked at and the last one.
        let mut past_module = false;
        for parent in names.filter_map(|name| self.names.get(name)) {
            // A module of the path is no generator of the same name; where the package has both, neither is taken.
            if tested(parent, true) && !here(&parent.modules) {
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

    /// Note what one `.rs` file of `package` defines of the names asked about. `true` when it includes what a build
    /// script wrote, whose items lie under its module.
    fn index(&mut self, package: Option<usize>, text: &str) -> bool {
        let bytes = text.as_bytes();
        let mut lexer = Lexer {
            source: text,
            at: 0,
        };
        let (mut test, mut generator) = (false, false);
        let mut includes_output = false;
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
                                self.hide(package);
                            } else {
                                lexer.at = after;
                            }
                        }
                        // `fn [<…>]` of `paste!`.
                        Some(Token::Mark(b'[')) if lexer.next() == Some(Token::Mark(b'<')) => {
                            self.hide(package);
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
                Token::Word("include") => {
                    let after = lexer.at;
                    includes_output |=
                        lexer.next() == Some(Token::Mark(b'!')) && names_out_dir(&mut lexer);
                    lexer.at = after;
                }
                Token::Word("concat_idents") => {
                    let after = lexer.at;
                    if lexer.next() == Some(Token::Mark(b'!')) {
                        self.hide(package);
                    }
                    lexer.at = after;
                }
                Token::Word(_) | Token::Mark(_) | Token::Text(_) => {}
            }
        }
        includes_output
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

/// Whether the group that opens at `lexer` holds the string `OUT_DIR`, as `include!(concat!(env!("OUT_DIR"), …))` does.
fn names_out_dir(lexer: &mut Lexer<'_>) -> bool {
    let mut depth = 0usize;
    for token in lexer {
        match token {
            Token::Mark(b'(' | b'[' | b'{') => depth += 1,
            Token::Mark(b')' | b']' | b'}') => depth = depth.saturating_sub(1),
            Token::Text("OUT_DIR") => return true,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    false
}

/// An attribute being read, from after its `#[`.
#[derive(Debug, Default)]
struct Attribute<'t> {
    depth: usize,
    /// The last word read of a path: the attribute's own, or one that `cfg_attr` gives.
    word: &'t str,
    path_read: bool,
    /// Inside `cfg_attr(…)`: the depth of its list, and whether its condition is behind.
    given: Option<(usize, bool)>,
    is_test: bool,
    is_generator: bool,
}

impl<'t> Attribute<'t> {
    /// Take the next token; `true` when it closed the attribute.
    fn take(&mut self, token: Token<'t>) -> bool {
        match token {
            Token::Word(word) => {
                if !self.path_read || self.given == Some((self.depth, true)) {
                    self.word = word;
                }
            }
            Token::Mark(b':') | Token::Text(_) => {}
            Token::Mark(mark) => {
                let ends_a_given_path = matches!(mark, b'(' | b',' | b')' | b'=')
                    && self.given == Some((self.depth, true));
                if !self.path_read || ends_a_given_path {
                    self.path_read = true;
                    let word = std::mem::take(&mut self.word);
                    self.judge(word);
                    // `cfg_attr(condition, attributes…)`, on its own or as one of another's attributes.
                    if mark == b'(' && word == "cfg_attr" {
                        self.given = Some((self.depth + 1, false));
                    }
                }
                match mark {
                    b'(' | b'[' | b'{' => self.depth += 1,
                    b']' if self.depth == 0 => return true,
                    b')' | b']' | b'}' => self.depth = self.depth.saturating_sub(1),
                    b',' if self.given == Some((self.depth, false)) => {
                        self.given = Some((self.depth, true));
                    }
                    _ => {}
                }
            }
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
                    self.at = (end + 1).min(bytes.len());
                    return Some(Token::Text(source.get(i + 1..end).unwrap_or_default()));
                }
                b'\'' if at(i + 1) == b'\\' => {
                    i += 3;
                    while i < bytes.len() && bytes[i] != b'\'' {
                        i += 1;
                    }
                    i = (i + 1).min(bytes.len());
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
                        self.at = (to + close.len()).min(bytes.len());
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

/// Whether the test `case` lies under `module`; every test lies under the empty one.
fn under(case: &str, module: &str) -> bool {
    module.is_empty()
        || case
            .strip_prefix(module)
            .is_some_and(|rest| rest.starts_with("::"))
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

/// The package whose directory is the nearest one above `path`, and `path` as it lies below that directory.
fn owner<'p>(path: &'p str, package_at: &HashMap<&str, usize>) -> Option<(usize, &'p str)> {
    let mut dir = directory(path);
    loop {
        if let Some(&package) = package_at.get(dir) {
            return Some((package, path[dir.len()..].trim_start_matches('/')));
        }
        if dir.is_empty() {
            return None;
        }
        dir = directory(dir);
    }
}

/// The module that what the file `below` a package holds lies under, as test names spell it; empty when that is a
/// crate's root, or no module the path tells.
fn module_of(below: &str) -> String {
    let module = below
        .strip_prefix("src/")
        .and_then(|path| path.strip_suffix(".rs"))
        .unwrap_or_default();
    let module = module.strip_suffix("/mod").unwrap_or(module);
    if matches!(module, "lib" | "main") || module.starts_with("bin/") {
        return String::new();
    }
    module.replace('/', "::")
}

/// What a `Cargo.toml` says of the tests below it.
#[derive(Debug, Default)]
struct Manifest<'t> {
    /// `name` of the `[package]` table; a manifest of a workspace alone has none.
    package: Option<&'t str>,
    /// A `[[test]]` target has `harness = false`: its own `main` names its tests.
    own_harness: bool,
    /// A `[lib]`, `[[bin]]` or `[[test]]` target roots at a file whose path reads as a module of another root.
    own_roots: bool,
}

fn manifest(text: &str) -> Manifest<'_> {
    let mut found = Manifest::default();
    let mut table = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            table = line.split('#').next().map_or(line, str::trim_end);
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim_start();
        let quoted = value
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))
            .and_then(|quote| value[1..].split(quote).next());
        match (table, key.trim_end()) {
            ("[package]", "name") => found.package = quoted,
            ("[[test]]", "harness") => found.own_harness |= value.starts_with("false"),
            // A manifest may spell out `src/lib.rs`: only a root its path would not tell is one of its own.
            ("[lib]" | "[[bin]]" | "[[test]]", "path") => {
                found.own_roots |=
                    quoted.is_some_and(|root| !module_of(root.trim_start_matches("./")).is_empty());
            }
            _ => {}
        }
    }
    found
}

/// The `path` of each submodule a `.gitmodules` lists.
fn submodule_paths(modules: &str) -> impl Iterator<Item = &str> {
    modules.lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "path").then(|| value.trim().trim_matches('"'))
    })
}

/// What a tree lists of what may be Rust source or a manifest, and of its submodules.
#[derive(Debug, Default)]
struct Listing {
    /// The files canon reads.
    files: Vec<String>,
    /// Those whose text is not in the tree as it stands: a link, which neither mode follows, and a file a sparse
    /// checkout leaves out.
    left: Vec<String>,
}

impl Listing {
    fn add(&mut self, path: String, left: bool) {
        if left {
            self.left.push(path);
        } else {
            self.files.push(path);
        }
    }
}

fn list(repo: &Path) -> Option<Listing> {
    let mut listing = Listing::default();
    if code_commit::named().is_some() {
        for (path, link) in code_commit::files_and_links(repo)? {
            listing.add(path, link);
        }
        return Some(listing);
    }
    let listed = GitCall::new(repo)
        .args([
            "ls-files",
            "-z",
            "-t",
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
    let mut last: &[u8] = &[];
    for entry in listed.stdout.split(|&b| b == 0) {
        // `<tag> <path>`; the tag of a file that a sparse checkout leaves out is `S`.
        let [tag, b' ', name @ ..] = entry else {
            continue;
        };
        // An unmerged path is listed once per stage.
        if name == last {
            continue;
        }
        last = name;
        let path = String::from_utf8_lossy(name).into_owned();
        let left = match std::fs::symlink_metadata(repo.join(&path)) {
            Ok(meta) => meta.is_symlink(),
            Err(error) => *tag == b'S' && error.kind() == io::ErrorKind::NotFound,
        };
        listing.add(path, left);
    }
    Some(listing)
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
            hidden: HashSet::new(),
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
            manifest("[workspace]\n[package] # c\nname = \"a-b\"\n").package,
            Some("a-b")
        );
        assert_eq!(manifest("[[bin]]\nname = \"x\"\n").package, None);
    }

    fn git(repo: &Path, args: &[&str]) {
        GitCall::new(repo)
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    /// A working tree holding `files`, with the package `demo` unless they bring a manifest.
    fn checkout(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let demo = [("Cargo.toml", "[package]\nname = \"demo\"\n")];
        let own = files.iter().any(|(path, _)| *path == "Cargo.toml");
        for (path, text) in demo.iter().filter(|_| !own).chain(files) {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        git(dir.path(), &["init", "-q"]);
        dir
    }

    /// What the tree of `repo` says of the test `case` of the package `demo`.
    fn of_demo(repo: &Path, case: &str) -> Look {
        TestTree::read(repo, [case]).unwrap().look_up("demo", case)
    }

    /// gate.deleted-test.01: a file that stops inside a string, a comment or a character is read to its end.
    #[test]
    fn gate_deleted_test_01_a_file_cut_off_anywhere_is_read() {
        const WHOLE: &str = r###"#[test] fn kept() { "a \" é"; r#"b"#; br##"c"##; cr"d"; b"\\"; b'\''; '\u{e9}'; 'é'; 'x; /* e /* f */ */ // g
}"###;
        for (end, _) in WHOLE.char_indices() {
            let mut tree = tree(&["kept"]);
            tree.index(Some(0), &WHOLE[..end]);
            tree.note_written(Some(0), &WHOLE[..end]);
        }
    }

    /// gate.deleted-test.02: a segment that is a module and a generating function cannot be told.
    #[test]
    fn gate_deleted_test_02_a_module_beside_a_generator_of_its_name_cannot_be_told() {
        let generator = "#[test_case(1)]\nfn roundtrip(n: u32) {}\n";
        let alone = checkout(&[("src/lib.rs", generator)]);
        assert_eq!(of_demo(alone.path(), "roundtrip::_1"), Look::Found);
        // The module lost its test.
        let both = checkout(&[
            ("src/lib.rs", "mod codec;\nmod roundtrip {}\n"),
            ("src/codec.rs", generator),
        ]);
        assert_eq!(of_demo(both.path(), "roundtrip::keeps_empty"), Look::Untold);
    }

    /// gate.deleted-test.02: names a harness, a build script or a macro makes are not gone.
    #[test]
    fn gate_deleted_test_02_names_the_text_cannot_give_are_not_gone() {
        let manifest = |target: &str| {
            format!("[package]\nname = \"demo\"\n[[{target}]]\nname = \"own\"\nharness = false # its own\n")
        };
        let benched = checkout(&[("Cargo.toml", &manifest("bench"))]);
        assert_eq!(of_demo(benched.path(), "deleted"), Look::Gone);
        let harnessed = checkout(&[("Cargo.toml", &manifest("test"))]);
        assert_eq!(of_demo(harnessed.path(), "deleted"), Look::Untold);

        let joined = checkout(&[("src/lib.rs", "concat_idents!(made_, by_name);\n")]);
        assert_eq!(of_demo(joined.path(), "deleted"), Look::Untold);

        let generated = "include!(concat!(env!(\"OUT_DIR\"), \"/tests.rs\"));\n";
        let built = checkout(&[("src/lib.rs", generated)]);
        assert_eq!(of_demo(built.path(), "made::deleted"), Look::Untold);
        // What a module includes lies under it: the rest of the package is as it reads. A manifest may spell out the
        // root its path already tells.
        let spelled = "[package]\nname = \"demo\"\n[[bin]]\npath = \"src/main.rs\"\n";
        let inside = checkout(&[
            ("Cargo.toml", spelled),
            ("src/main.rs", "mod data;\n"),
            ("src/data.rs", generated),
        ]);
        assert_eq!(of_demo(inside.path(), "data::deleted"), Look::Untold);
        assert_eq!(of_demo(inside.path(), "other::deleted"), Look::Gone);
        // Unless a target's root is elsewhere than its name says.
        let moved = "[package]\nname = \"demo\"\n[lib]\npath = \"./src/data.rs\"\n";
        let root = checkout(&[("Cargo.toml", moved), ("src/data.rs", generated)]);
        assert_eq!(of_demo(root.path(), "other::deleted"), Look::Untold);
        // Text that only speaks of it includes nothing.
        let said = checkout(&[(
            "src/lib.rs",
            "const S: &str = \"concat_idents!\"; // include!(env!(\"OUT_DIR\"))\ninclude!(\"other.in\");\n",
        )]);
        assert_eq!(of_demo(said.path(), "deleted"), Look::Gone);
    }

    /// gate.deleted-test.02: files of a package that are not in the tree as it stands may hold the test.
    #[test]
    fn gate_deleted_test_02_a_package_with_files_left_out_hides_nothing_as_gone() {
        let kept = ("tests/kept.rs", "#[test]\nfn skipped() {}\n");
        let sparse = checkout(&[kept]);
        git(sparse.path(), &["add", "-A"]);
        std::fs::remove_file(sparse.path().join(kept.0)).unwrap();
        // Removed and not yet staged: deleted.
        assert_eq!(of_demo(sparse.path(), "skipped"), Look::Gone);
        git(sparse.path(), &["update-index", "--skip-worktree", kept.0]);
        assert_eq!(of_demo(sparse.path(), "skipped"), Look::Untold);

        let modules = "[submodule \"common\"]\n\tpath = tests/common\n\turl = ../common\n";
        let submodule = checkout(&[(".gitmodules", modules)]);
        assert_eq!(of_demo(submodule.path(), "deleted"), Look::Untold);
        // A submodule outside every package says nothing of one.
        let beside = checkout(&[
            ("Cargo.toml", "[workspace]\n"),
            ("demo/Cargo.toml", "[package]\nname = \"demo\"\n"),
            (".gitmodules", modules),
        ]);
        assert_eq!(of_demo(beside.path(), "deleted"), Look::Gone);
    }

    /// gate.deleted-test.01: `cfg_attr` makes a test of a function only when what it gives is a test attribute.
    #[test]
    fn gate_deleted_test_01_a_condition_on_test_is_no_test_attribute() {
        let dir = checkout(&[(
            "src/lib.rs",
            "#[cfg_attr(test, allow(dead_code))]\nfn helper() {}\n\
             #[cfg_attr(all(test, unix), allow(unused_tests), must_use)]\nfn listed() {}\n\
             #[cfg_attr(unix, ignore = \"no test here\", test)]\nfn real() {}\n\
             #[cfg_attr(miri, cfg_attr(unix, tokio::test))]\nfn nested() {}\n\
             #[cfg_attr(test, test_case(1))]\nfn cased(n: u32) {}\n",
        )]);
        for untold in ["helper", "listed"] {
            assert_eq!(of_demo(dir.path(), untold), Look::Untold, "{untold}");
        }
        for found in ["real", "nested", "cased::_1"] {
            assert_eq!(of_demo(dir.path(), found), Look::Found, "{found}");
        }
    }
}
