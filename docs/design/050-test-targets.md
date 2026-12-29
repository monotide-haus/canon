# The test behind a record {#test-targets}

A passing record stands for a test. `canon gate check` asks whether that test is still in the tree it judges: the
working tree, or on a server the commit that was named.

## Two ways a record names its test {#test-targets-names}

- **By file.** The report named a test file, or `--test-file` did. The file must be there and hold the recorded
  symbol. A record that fails this is `stale-evidence`, whatever the level of `test-missing` is. In a `.rs` file, a symbol that is
  the case's own function name is also matched as a whole word, so that `adds_items` renamed to `adds_items_twice` is
  noticed. That is a finding the check did not have before 0.68, so it follows `test-missing` like a name that is gone.
  `canon evidence add` records no symbol for a name as short as `adds`.
- **By name only.** A `cargo nextest` JUnit report names no file. The gate reads the stored report, takes the package
  from the case's `classname` (`package`, `package::binary`) and looks for the function among the `.rs` files of that
  package.

## What counts as found {#test-targets-found}

A case name is a path, `module::module::function`. It is found when a package the report names for it has:

- a `fn` of the last segment under a test attribute: one whose path ends in a word with `test` in it (`#[test]`,
  `#[tokio::test]`, `#[rstest]`, `#[test_case]`) or is `quickcheck`, written directly or given by `cfg_attr`; or
- a `fn` of an earlier segment under `rstest`, `test_case` or `test_matrix`, whose cases are named after it, when the
  package has no module of that name.

The module path is not matched: a test of the same name elsewhere in the package counts as found, so deleting one of two
namesakes goes unnoticed. Evidence that names no case is not counted at all. Comments and strings define nothing.
`#[cfg]` and `#[ignore]` are not judged: a function that is written is there. A report that names one case for several
packages needs it in each of them.

## What cannot be told {#test-targets-untold}

canon does not expand macros and runs nothing. It says it cannot tell, and counts the record, when:

- the name is written in the package but not as a test function (a macro argument, a string a test harness reads, a
  function under no test attribute);
- the package's names are not all in its text: it composes function names (`fn [<…>]` of `paste!`, `fn case_~N` of
  `seq!`, `concat_idents!`) or has a `[[test]]` target with `harness = false`;
- the test would lie in a module that includes from `OUT_DIR`, as the path of the file under `src/` gives it. Included
  from a crate's root, from outside `src/`, or in a package whose targets name their root's `path`, this is the whole
  package;
- an earlier segment of the case is a function of that package that is no known generator, under any attribute or none:
  an attribute canon does not know (`#[apply(…)]` of `rstest_reuse`, `#[test_casing]`) may name cases after it. A
  segment with a module of the package between it and the last one is a module of the path, not such a function: in
  `config::tests::gone`, a `fn config` elsewhere in the package changes nothing. A segment that is both a module of the
  package and a generating function may be either;
- files of the package are not in the tree that is judged: it holds a submodule, or a `.rs` file that is a symbolic
  link, or a sparse checkout leaves one of its files out. Links are followed neither in the working tree nor at a named
  commit, so both answer alike and nothing outside the repository is read. Where a `Cargo.toml` itself is a link or is
  left out, no package can be told from another, and this is the whole tree;
- the test function is in the tree but not in the package the report names, as after a move or a renamed crate, or the
  package is not in a tree that has submodules;
- the report is not one of a cargo package (another runner, a doc test, a name that is no Rust path), or the report
  or the tree cannot be read, or the tree holds no cargo package.

What is counted never fails the check, and is never read as found. A name that a macro of another package composes
from parts is reported as gone, and so is a name that is generated in a file reached by `#[path]`; `--test-file` on a new
record is the way past both.

## What is reported {#test-targets-severity}

```yaml
lint:
  rules:
    test-missing: error   # `warn` is the default
```

At `warn` the scenarios whose named test is gone are the `missing_tests` advisory and the check passes. At
`error` each is `stale-evidence`. Records whose test cannot be told are the `untold_tests` advisory at both.

The default is `warn` because such records passed every release before 0.68: a repository must not turn red at an
upgrade for something it was never told. It reads the list, records fresh evidence or retires the scenario, and then
asks for `error`.

## Not done: filling in the file {#test-targets-intake}

`canon evidence add` could write `test_file` when one place defines the test. It does not. With the name looked up, the
file adds nothing to the check, and it takes something away: the record would be judged by file, so moving the test to
another file, its name and body unchanged, would make it stale.

## Cost {#test-targets-cost}

One run lists the tree once and reads each `.rs` file once, however many records it judges. A file is looked through
for what it defines, stepping over everything but `fn`, `mod`, attributes, the ends of items and what may make names
(`include`, `concat_idents`). Only when a name has no
test function are the files that hold such a name cut whole. Their texts are held until every record is judged.
