//! Shared helpers of the grammar test suite (`tests/grammar_t*.rs`, 0.28 T3-T12):
//! the generated spec as data, the per-leaf table (`docs/design/000-cli-commands-0-28.md`)
//! parsed, and a scratch repository the leaves run in.
//!
//! Each test binary uses a subset, so dead-code warnings are expected here.
#![expect(
    dead_code,
    reason = "each test binary that includes this module uses a subset"
)]

use crate::hermetic;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

use serde_json::Value;
use tempfile::TempDir;

#[path = "../support/step.rs"]
pub mod step;

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The spec as canon declares it, in memory: the documents of `canon schema` (`tree`, `collections`, `operations`, `schemas`, the registries).
pub fn spec() -> &'static Value {
    static SPEC: LazyLock<Value> = LazyLock::new(canon_cli::spec::generate);
    &SPEC
}

/// The catalog every `canon schema` answer is served from.
pub fn catalog() -> &'static atip::Catalog {
    &canon_cli::spec::projection().catalog
}

/// An operation's command path as a person types it (`evidence add`, `init-check`): its id with the dot a space.
pub fn path_of(node: &Value) -> String {
    node["operation"]
        .as_str()
        .expect("a node names its operation")
        .replace('.', " ")
}

/// Every operation document of the spec.
pub fn leaves() -> Vec<&'static Value> {
    canon_cli::spec::operations(spec()).into_values().collect()
}

pub fn leaf(path: &str) -> &'static Value {
    leaves()
        .into_iter()
        .find(|n| path_of(n) == path)
        .unwrap_or_else(|| panic!("`{path}` is not an operation of the spec"))
}

/// Operations whose spec `effect` is one of `effects`.
pub fn leaves_with_effect(effects: &[&str]) -> Vec<&'static Value> {
    leaves()
        .into_iter()
        .filter(|n| effects.contains(&n["effect"].as_str().unwrap_or_default()))
        .collect()
}

/// The arguments of an operation as objects: its own, and the shared ones it names, which the tree defines once, and the reserved ones (ATIP-0019 4.1).
pub fn arguments(node: &Value) -> Vec<Value> {
    let shared = canon_cli::spec::tree(spec()).expect("tree")["arguments"]
        .as_array()
        .expect("the tree's shared arguments");
    node["arguments"]
        .as_array()
        .expect("an operation lists its arguments")
        .iter()
        .map(|argument| match argument.as_str() {
            Some(name) => shared
                .iter()
                .find(|s| s["name"] == name)
                .cloned()
                .or_else(|| {
                    atip::catalog::reserved_argument(name)
                        .map(|reserved| reserved_view(name, reserved.to_value()))
                })
                .unwrap_or_else(|| panic!("`{name}` is neither a shared nor a reserved argument")),
            None => argument.clone(),
        })
        .collect()
}

/// A reserved argument (ATIP-0019 4.1) as the library declares it: the text and the value name are the library's (`reserved`), and the
/// reserved `id` is the first operand of an operation that takes it.
fn reserved_view(name: &str, mut argument: Value) -> Value {
    argument["reserved"] = Value::Bool(true);
    if name == "id" {
        argument["cli"] = serde_json::json!({ "position": 0 });
    }
    argument
}

/// The arguments given by name (`--limit`), not by position.
pub fn options(node: &Value) -> Vec<Value> {
    arguments(node)
        .into_iter()
        .filter(|a| a["cli"]["position"].is_null())
        .collect()
}

pub fn option(node: &Value, name: &str) -> Option<Value> {
    options(node).into_iter().find(|o| o["name"] == name)
}

pub fn strings(value: &Value) -> Vec<String> {
    value.as_array().map_or_default(|a| {
        a.iter()
            .filter_map(|s| s.as_str().map(str::to_string))
            .collect()
    })
}

/// Splits a command line into words: whitespace separates; single and double quotes group.
pub fn words(line: &str) -> Vec<String> {
    let (mut out, mut current, mut quote, mut any) =
        (Vec::new(), String::new(), None::<char>, false);
    for c in line.chars() {
        match (c, quote) {
            ('"' | '\'', None) => {
                quote = Some(c);
                any = true;
            }
            (c, Some(q)) if c == q => quote = None,
            (c, None) if c.is_whitespace() => {
                if any {
                    out.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            (c, _) => {
                current.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(current);
    }
    out
}

/// An operation's example as argv without the leading `canon`: the step `{operation, arguments}` the example document makes, rendered (ATIP-0034 Table T9).
pub fn example_argv(node: &Value) -> Vec<String> {
    let id = node["operation"].as_str().expect("an operation id");
    let document = node["examples"][0]
        .as_object()
        .unwrap_or_else(|| panic!("`{id}` has no example"))
        .clone();
    atip::Step::new(id, document).to_argv()
}

/// An argument name as the command line spells it: `planDigest` is `plan-digest`.
pub fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// An operation's first example as the words a person types after `canon`: its command words, the operands in order, then the other
/// arguments as options (`--plan-digest <v>`, a flag alone, a list as repeated options).
pub fn example_words(node: &Value) -> Vec<String> {
    let id = node["operation"].as_str().expect("an operation id");
    let document = node["examples"][0]
        .as_object()
        .unwrap_or_else(|| panic!("`{id}` has no example"));
    let text = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string)
    };
    let mut line: Vec<String> = path_of(node).split(' ').map(str::to_string).collect();
    let mut operands: Vec<Value> = arguments(node)
        .into_iter()
        .filter(|a| !a["cli"]["position"].is_null())
        .collect();
    operands.sort_by_key(|operand| operand["cli"]["position"].as_u64());
    for operand in &operands {
        match document.get(operand["name"].as_str().unwrap_or_default()) {
            Some(Value::Array(items)) => line.extend(items.iter().map(text)),
            Some(value) => line.push(text(value)),
            None => {}
        }
    }
    for option in options(node) {
        let name = option["name"].as_str().unwrap_or_default();
        let Some(value) = document.get(name) else {
            continue;
        };
        let flag = format!("--{}", kebab(name));
        match value {
            Value::Bool(true) => line.push(flag),
            Value::Bool(false) => {}
            Value::Array(items) => {
                for item in items {
                    line.push(flag.clone());
                    line.push(text(item));
                }
            }
            other => {
                line.push(flag);
                line.push(text(other));
            }
        }
    }
    line
}

// ---------------------------------------------------------------------------
// Running canon.

/// `canon <args>` in `dir` with a fixed environment (`HOME` is `home`; no ambient `CANON_*`).
pub fn canon_in(dir: &Path, home: &Path, args: &[String], envs: &[(&str, &str)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "grammar-tests")
        .env("HOME", home)
        .env("CANON_SKILLS_SOURCE", repo_root().join("canon/skills"));
    // a credential `login` keeps goes to the scratch home, whatever the caller's XDG_CONFIG_HOME says
    command.env("XDG_CONFIG_HOME", home.join(".config"));
    for (key, value) in envs {
        command.env(key, value);
    }
    output_with_example_stdin(&mut command, args)
}

/// The token an example of `login --token-stdin` pipes in.
pub const EXAMPLE_TOKEN: &str = "0123456789abcdef0123456789abcdef01234567";

/// The output of `command`, the canon call `args`: `login` reads its token from stdin, so the call gets
/// [`EXAMPLE_TOKEN`] there; any other call gets an empty stdin.
pub fn output_with_example_stdin(command: &mut Command, args: &[String]) -> Output {
    use std::io::Write as _;
    let login = args.first().is_some_and(|word| word == "login");
    if !login {
        return command.output().expect("spawn the canon binary");
    }
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn the canon binary");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(format!("{EXAMPLE_TOKEN}\n").as_bytes())
        .expect("write the token");
    child.wait_with_output().expect("wait for the canon binary")
}

pub fn strs(args: &[&str]) -> Vec<String> {
    args.iter().map(std::string::ToString::to_string).collect()
}

/// `canon <args>` that must exit 0.
pub fn ok(dir: &Path, home: &Path, args: &[&str]) -> Output {
    let out = canon_in(dir, home, &strs(args), &[]);
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// The JSON document on stdout.
pub fn document(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not one JSON document ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

/// Background maintenance is off: `git commit` may start `git gc --auto`, which deletes files while a tree is walked.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A git repo with the story every example tells: subject `demo`, change `add-login`,
/// scenario `auth.login.01` (and `.02`, after the last index sync), finding 1, one
/// evidence record, the locked workflow `delivery@1.0.0` and scale file with `build` done (0.58); committed.
pub fn fixture(home: &Path) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "."]);
    ok(repo, home, &["init", "--no-harness"]);
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    put(repo, "canon.yaml", &format!("{WORKFLOWS_YAML}{config}"));
    put(repo, "workflows/delivery/1.0.0.yaml", DELIVERY_WORKFLOW);
    put(repo, "workflows-scale/1.0.0.yaml", STORY_SCALE);
    ok(repo, home, &["workflows", "lock"]);
    ok(
        repo,
        home,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        home,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    ok(
        repo,
        home,
        &[
            "features",
            "create",
            "--id",
            "auth.login",
            "--title",
            "Login",
        ],
    );
    let feature = ".canon/specs/kind=feature/area=auth/login.feature";
    ok(
        repo,
        home,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.01",
            "--title",
            "Sign in",
            "--feature",
            feature,
        ],
    );
    ok(repo, home, &["inventory", "sync"]);
    // Records about a commit need one.
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "seed"]);
    ok(
        repo,
        home,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "bob",
            "--summary",
            "Naming nit",
        ],
    );
    ok(
        repo,
        home,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "auth.login.01",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--verification",
            "faithful",
            "--summary",
            "1 passed",
            "--actor",
            "impl",
            "--session",
            "s1",
            "--role",
            "implementer",
        ],
    );
    ok(
        repo,
        home,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.02",
            "--title",
            "Sign out",
            "--feature",
            feature,
        ],
    );
    // `build` of `delivery@1.0.0` done by another actor and session than the `workflows verify` example's.
    ok(
        repo,
        home,
        &[
            "workflows",
            "done",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "build",
            "--evidence",
            "cargo test",
            "--actor",
            "impl",
            "--session",
            "s1",
        ],
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "fixture"]);
    dir
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Every file under `root` (`.git` excluded) with its content; `None` marks a directory.
pub fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if relative == Path::new(".git") {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                out.insert(relative, None);
                walk(root, &path, out);
            } else {
                out.insert(relative, std::fs::read(&path).ok());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// The paths whose presence or content differs.
pub fn changed(
    before: &BTreeMap<PathBuf, Option<Vec<u8>>>,
    after: &BTreeMap<PathBuf, Option<Vec<u8>>>,
) -> Vec<PathBuf> {
    let paths: BTreeSet<&PathBuf> = before.keys().chain(after.keys()).collect();
    paths
        .into_iter()
        .filter(|p| before.get(*p) != after.get(*p))
        .cloned()
        .collect()
}

/// A copy of `base` in a fresh directory; keep the guard alive while using the path.
pub fn copy_of(base: &Path) -> (TempDir, PathBuf) {
    let scratch = TempDir::new().unwrap();
    let repo = scratch.path().join("repo");
    copy_dir(base, &repo);
    (scratch, repo)
}

/// Runs `args` on a copy of `base`; returns the paths it changed and the output.
pub fn run_on_copy(base: &Path, home: &Path, args: &[String]) -> (Vec<PathBuf>, Output) {
    let (_guard, repo) = copy_of(base);
    let before = tree(&repo);
    let out = canon_in(&repo, home, args, &[]);
    (changed(&before, &tree(&repo)), out)
}

// ---------------------------------------------------------------------------
// Validating a document against the spec's schemas.

/// The report name an output of a command document refers to (`#/schemas/FindingCloseReport`).
pub fn report_of(output: &Value) -> String {
    output["schemaRef"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/schemas/"))
        .unwrap_or_else(|| panic!("an output names a #/schemas ref: {output}"))
        .to_string()
}

/// A validator of the schema `name` of the operation `node`: the `$ref`s of its `schemas` answer resolve inside it, as a reader of
/// `canon schema <operation> --schemas` resolves them, and the contract's own schemas by `$id`.
pub fn schema_validator(node: &Value, name: &str) -> jsonschema::Validator {
    let id = node["operation"].as_str().expect("an operation id");
    let schemas = &canon_cli::spec::operation_schemas(spec(), id)
        .unwrap_or_else(|| panic!("`{id}`: no schemas answer"))["schemas"];
    assert!(schemas.get(name).is_some(), "`{id}`: no schema `{name}`");
    atip::schema::compile(
        &serde_json::json!({ "$ref": format!("#/schemas/{name}"), "schemas": schemas }),
    )
    .unwrap_or_else(|e| panic!("`{id}`: the schema `{name}` does not compile: {e}"))
}

/// Whether an option takes no value (a `boolean` flag).
pub fn is_flag(option: &Value) -> bool {
    option["valueType"] == "boolean" || option["valueType"] == "switch"
}

/// The default of an option or an operand as the words help would print: none for a switch, a count, `null`.
pub fn default_strings(argument: &Value) -> Vec<String> {
    match &argument["default"] {
        Value::Null | Value::Bool(false) => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map_or_else(|| item.to_string(), str::to_string)
            })
            .collect(),
        Value::String(text) => vec![text.clone()],
        other if other == &serde_json::json!(0) && is_flag(argument) => Vec::new(),
        other => vec![other.to_string()],
    }
}

/// What `canon --json` printed must be: an atip/2 envelope of this tool whose `data` is one of the reports its operation declares in
/// `outputs` (`atip::check::envelope_problems`, which checks both against the catalog). Returns the problems, empty when valid.
pub fn validate_document(document: &Value) -> Vec<String> {
    atip::check::envelope_problems(catalog(), document, None)
}

// ---- the state a leaf's example needs, shared by T9 and T12 ----

/// What the examples of `canon works` name and no repository has, and what [`case`] puts there instead: the number of a work, and
/// the commit that is its result.
pub const WORKS_EXAMPLES: [(&str, &str); 3] = [
    ("5ad569a6", "login-work"),
    ("code=3f2a91bc", "code=docs/design.md"),
    ("7bd0c2f1", "other-work"),
];

/// The two items the examples of `canon items` name.
fn prepare_items(repo: &Path) {
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    let items = "items:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\n";
    put(repo, "canon.yaml", &format!("{items}{config}"));
    put(
        repo,
        "docs/design.md",
        "# Login {#login}\n\n## Sign in {#sign-in}\n",
    );
}

/// An item, and a work about it in the state the example of `canon <name>` begins with.
fn prepare_works(name: &str, repo: &Path, home: &Path) {
    prepare_items(repo);
    put(repo, "draft.md", "half done\n");
    put(repo, "brief.md", "go on with the second half\n");
    put(
        repo,
        "works.ndjson",
        concat!(
            r#"{"id":"login-work","title":"Login","openedAt":"2026-12-01T10:00:00Z","forRepositories":["acme/widget"],"#,
            r#""holder":{"actor":"ada","session":"s-1","number":4,"seenAt":"2026-12-02T10:00:00Z"}}"#,
            "\n"
        ),
    );
    let open = |work: &str, actor: &str, session: &str, more: &[&str]| {
        let mut argv = vec!["works", "open", "design#login", "--work", work];
        argv.extend(["--actor", actor, "--session", session]);
        argv.extend(more);
        ok(repo, home, &argv);
    };
    let work = WORKS_EXAMPLES[0].1;
    match name {
        "works open" | "works-import" => {}
        "works describe" => {
            ok(
                repo,
                home,
                &[
                    "works-import",
                    "--file",
                    "works.ndjson",
                    "--actor",
                    "bo",
                    "--session",
                    "s-2",
                ],
            );
        }
        "works claim" => open(work, "ada", "s-1", &["--no-claim"]),
        "works take-over" => open(work, "bo", "s-2", &[]),
        "works block" => {
            ok(
                repo,
                home,
                &[
                    "works",
                    "open",
                    "design#sign-in",
                    "--work",
                    "other-work",
                    "--actor",
                    "cy",
                    "--session",
                    "s-3",
                ],
            );
            open(work, "ada", "s-1", &[]);
        }
        "works look" => {
            open("other-work", "cy", "s-3", &[]);
            let answer = [
                "--answer",
                "separately:other-work",
                "--reason",
                "another part",
            ];
            open(work, "bo", "s-2", &answer);
        }
        _ => open(work, "ada", "s-1", &[]),
    }
    if name == "works settle" {
        let ask = ["works", "ask", work, "--whom", "bo", "--note", "which?"];
        let by = ["--actor", "ada", "--session", "s-1"];
        ok(repo, home, &[&ask[..], &by].concat());
    }
    if name == "works settle-released" {
        let wait = [
            "works",
            "wait",
            work,
            "--wait-kind",
            "release",
            "--on",
            "release 1.2.0",
            "--ref",
            "acme/shop@1.2.0",
            "--actor",
            "ada",
            "--session",
            "s-1",
        ];
        ok(repo, home, &wait);
    }
    if name == "works verify" {
        put(repo, "docs/design.md", "# Design\n");
        let close = [
            "works",
            "close",
            work,
            "--delivered",
            "code=docs/design.md",
            "--what-changed",
            "Updated login design notes",
            "--actor",
            "ada",
            "--session",
            "s-1",
        ];
        ok(repo, home, &close);
    }
    if name == "works align" {
        put(
            repo,
            "spec/roadmap.json",
            r#"{"schemaVersion":2,"stages":[{"id":"launch","title":"Launch"}],"milestones":[{"id":"first-release","title":"First release","stage":"launch","order":1,"owner":"canon-owner","priority":"P0","target":"2027-01-15","links":{}}]}"#,
        );
    }
}

/// What one leaf's two runs happen in: the directory, the command line, the environment.
pub struct Case {
    pub dir: PathBuf,
    pub argv: Vec<String>,
    pub envs: Vec<(String, String)>,
    pub _guards: Vec<TempDir>,
}

pub fn swapped(mut argv: Vec<String>, from: &str, to: &str) -> Vec<String> {
    let mut seen = false;
    for token in &mut argv {
        if token == from {
            *token = to.to_string();
            seen = true;
        }
    }
    assert!(seen, "the example has no `{from}`: {argv:?}");
    argv
}

pub fn put(repo: &Path, rel: &str, content: &str) {
    let target = repo.join(rel);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, content).unwrap();
}

/// The `workflows:` section of the story's canon.yaml (0.58/0.59).
pub const WORKFLOWS_YAML: &str = "workflows:\n  root: workflows\n  scale: workflows-scale/1.0.0.yaml\n  triggers:\n    - id: ui-surface\n      paths: [\"ui/**\"]\n      require_workflows: [\"delivery@1.0.0\"]\n      waive_roles: [\"reviewer\"]\n";

/// The story's workflow: the examples record `build` done, skip `design` and verify `build`.
pub const DELIVERY_WORKFLOW: &str = "schema: workflow/1\nid: delivery\nversion: 1.0.0\ntitle: Delivery\nsteps:\n  - {id: build, title: Build, requires: [], evidence: {required: true, kind: command}, next: [design]}\n  - {id: design, title: Design, requires: [], skippable: true, evidence: {required: false, kind: path}, next: [ship]}\n  - {id: ship, title: Ship, evidence: {required: false, kind: path}, next: []}\n";

/// The story's scale file: the `workflows judge` example judges `standard`.
pub const STORY_SCALE: &str = "schema: scale/1\nversion: 1.0.0\nlevels:\n  - id: standard\n    title: Standard\n    criteria:\n      - {id: touches-users, text: Does the change touch what users see?, yes: true}\n      - {id: files, text: How many files change?, atLeast: 3}\n    steps: all\n";

pub const MANIFEST: &str = r#"{"manifestVersion":1,"capabilityVersion":1,"selectedDocs":[],"examples":[],"toolSchemas":[],"injectedGuidance":[]}"#;

pub const PORTING_YAML: &str = "id: porting\nnamespace: porting\noverlays:\n  - kind: coverage\n    attaches_to:\n      core_kind: scenario\n      join_key: [project_id, scenario_id]\n    fields:\n      - name: covered\n        type: bool\n      - name: surface_ref\n        type: { list: string }\n";

pub const INVENTORY_YAML: &str = "schema: 1\nkind: inventory\nat: \"2026-07-10T00:00:00Z\"\nactor:\n  agent_id: test\nauth.login.header:\n  upstream:\n    pin: a\n    file: f.tsx\n    symbol: S\n    lines: \"1-2\"\n  covered_by: [auth.login.01]\n";

/// A complete brief with flow steps `F1` and `F2`.
pub fn clean_brief() -> String {
    "# Add login\n\n\
## Intent\n\nAdd login\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n2. F2 The visitor submits a wrong password → sees an error → can retry.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n### F2 Failed submit\n\nFive failures lock the form for thirty seconds.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie.\n- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n\n"
        .to_string()
}

/// The id the story gives the strategy `strategy promote` re-renders: the example names this one, so the story's example is the same words in every run.
pub const STORY_STRATEGY_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

/// A strategy `id` in the warm tier and the trajectories that corroborate it: what `strategy promote` re-renders.
pub fn seed_strategy(repo: &Path, id: &str) {
    use canon_ingest::verdict::{Becomes, Polarity, VerdictRow};
    use canon_learn::{
        ParquetStrategyStore, ParquetTrajectoryStore, StrategyId, StrategyItem, StrategyItemFields,
        StrategyLifecycle, StrategyStore, Trajectory, TrajectoryId, TrajectoryStore,
        TrajectoryVerdict, VerdictOutcome,
    };
    use canon_model::ids::{RegimeKey, RoleId, regime_key};
    use chrono::{Duration, Utc};

    let regime =
        RegimeKey::parse(regime_key("dev", "canon", "join-spine", "9c93d024b1a2")).unwrap();
    let role = RoleId::parse("dev").unwrap();
    let id = StrategyId::parse(id).expect("a strategy id");
    let item = StrategyItem::new(StrategyItemFields {
        id,
        regime_key: regime.clone(),
        role: role.clone(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "prefer the boring, correct option".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Active);
    ParquetStrategyStore::open(repo.join(".canon").join("learn").join("strategies"))
        .append(&item)
        .expect("seed strategy");
    let store =
        ParquetTrajectoryStore::open(repo.join(".canon").join("learn").join("trajectories"));
    let now = Utc::now();
    for i in 0..5 {
        let row = VerdictRow {
            role: role.clone(),
            polarity: Polarity::Success,
            becomes: Becomes::StrategyCandidate,
        };
        let trajectory = Trajectory::new(
            TrajectoryId::new(),
            regime.clone(),
            "landed the change",
            "fixture",
            vec![row],
            now - Duration::days(5 - i),
            vec![],
        )
        .expect("a well formed trajectory");
        store
            .append(
                &trajectory
                    .with_verdict_record(TrajectoryVerdict::new(VerdictOutcome::Success, 0.9)),
            )
            .expect("seed trajectory");
    }
}

/// The first `--manifest` value of an example.
pub fn manifest_of(argv: &[String]) -> String {
    let at = argv
        .iter()
        .position(|a| a == "--manifest")
        .expect("the example names a manifest");
    argv[at + 1].clone()
}

/// A leaf's first example as the story runs it: the example of its document with the ids the story builds for it in place of the ones the
/// example names (`case`). The same words in every run: the story's ids are fixed (a run id a command makes is no part of an example of a
/// command that has rules).
pub fn story_argv_of(node: &Value) -> Vec<String> {
    let argv = example_words(node);
    match path_of(node).as_str() {
        // The example's `auth.login.02` is in the fixture already.
        "scenarios create" => swapped(argv, "auth.login.02", "auth.login.03"),
        "reviews change" => swapped(argv, "add-login", "tidy"),
        "briefs approve" => swapped(argv, "add-search", "add-login"),
        "plugins sync" => swapped(argv, "my-plugin", "porting"),
        "strategies promote" => {
            assert!(
                argv.iter().any(|token| token == STORY_STRATEGY_ID),
                "the example names the story's strategy: {argv:?}"
            );
            argv
        }
        path if path.starts_with("works ") => {
            WORKS_EXAMPLES
                .into_iter()
                .fold(argv, |argv, (example, there)| {
                    if argv.iter().any(|token| token == example) {
                        swapped(argv, example, there)
                    } else {
                        argv
                    }
                })
        }
        _ => argv,
    }
}

/// [`story_argv_of`] for the leaf `name`.
pub fn story_argv(name: &str) -> Vec<String> {
    story_argv_of(leaf(name))
}

/// Prepare actual report and backup inputs used by the published examples.
pub fn prepare_report_example(repo: &Path, home: &Path, operation: &str) {
    match operation {
        "docs.check" | "docs.number" => {
            put(
                repo,
                "docs/01-design.md",
                "---\nowner: team\n---\n# Design\n",
            );
        }
        "evidence.add-all" | "ci-runs.add" => put(
            repo,
            "test-results.xml",
            "<testsuite><testcase name=\"auth.login.01 signs in\"/></testsuite>",
        ),
        "files.get" => put(repo, ".canon/changes/add-login/receipt.json", "{}\n"),
        "files.put" => put(repo, "out/receipt.json", "{}\n"),
        "migrate-revert" => {
            let ignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
            put(
                repo,
                ".gitignore",
                &format!("{ignore}\n.canon/ledger/kind=evidence_record/\n"),
            );
            let preview = document(&ok(repo, home, &["migrate", "--json"]));
            let digest = preview["data"]["planDigest"]
                .as_str()
                .expect("migration preview has a digest");
            ok(
                repo,
                home,
                &["migrate", "--commit", "--plan-digest", digest],
            );
        }
        _ => {}
    }
}

/// The directory and command line a leaf's idempotency check runs: its example in a copy of the
/// fixture, after the state the example needs is built (and the example's ids swapped for the ones built).
pub fn case(name: &str, base: &Path, home: &Path) -> Case {
    let mut argv = story_argv(name);
    let envs: Vec<(String, String)> = Vec::new();
    let mut guards = Vec::new();
    let (guard, repo) = copy_of(base);
    guards.push(guard);
    prepare_report_example(
        &repo,
        home,
        leaf(name)["operation"].as_str().expect("operation id"),
    );
    let mut dir = repo.clone();
    match name {
        // A fresh directory: the second `init` finds what the first wrote.
        "init" => {
            let fresh = TempDir::new().unwrap();
            dir = fresh.path().to_path_buf();
            guards.push(fresh);
        }
        "reviews change" => {
            ok(
                &repo,
                home,
                &[
                    "changes",
                    "create",
                    "--actor",
                    "test-author",
                    "--session",
                    "test-author-session",
                    "--id",
                    "tidy",
                    "--subject",
                    "demo",
                    "--title",
                    "Tidy",
                    "--change-kind",
                    "chore",
                ],
            );
        }
        "context-packs create" | "prompts create" => put(&repo, &manifest_of(&argv), MANIFEST),
        "runs end" => {
            let mut begin = example_argv(leaf("runs create"));
            begin.push("--json".into());
            let out = canon_in(&repo, home, &begin, &[]);
            assert!(
                out.status.success(),
                "dispatch begin: {}",
                String::from_utf8_lossy(&out.stdout)
            );
            let run_id = document(&out)["data"]["runId"]
                .as_str()
                .expect("the run id")
                .to_string();
            argv = swapped(argv, "01ARZ3NDEKTSV4RRFFQ69G5FAV", &run_id);
        }
        "briefs approve" => put(&repo, ".canon/changes/add-login/brief.md", &clean_brief()),
        "tasks done" => {
            put(&repo, ".canon/changes/add-login/brief.md", &clean_brief());
            put(
                &repo,
                ".canon/changes/add-login/tasks.md",
                "# Tasks: Add login\n\n- [ ] 1 Write the failure-path scenarios\n",
            );
            ok(&repo, home, &["ingest-plans"]);
            ok(
                &repo,
                home,
                &[
                    "briefs",
                    "approve",
                    "add-login",
                    "--approver",
                    "alice",
                    "--note",
                    "approved as written",
                ],
            );
            ok(
                &repo,
                home,
                &[
                    "evidence",
                    "add",
                    "--task",
                    "add-login#1",
                    "--class",
                    "test-run",
                    "--ref",
                    "npm test",
                    "--verification",
                    "faithful",
                    "--summary",
                    "1 passed",
                    "--role",
                    "implementer",
                    "--actor",
                    "impl",
                ],
            );
        }
        "plugins sync" => {
            put(&repo, ".canon/plugins/porting/plugin.yaml", PORTING_YAML);
            put(
                &repo,
                ".canon/specs/inventory/kind=inventory/area=auth/surface=login/login.yaml",
                INVENTORY_YAML,
            );
            ok(&repo, home, &["inventory", "sync"]);
        }
        "strategies promote" => seed_strategy(&repo, STORY_STRATEGY_ID),
        "milestones health" | "milestones reschedule" => {
            put(
                &repo,
                "spec/roadmap.json",
                r#"{"schemaVersion":2,"stages":[{"id":"launch","title":"Launch"}],"milestones":[{"id":"first-release","title":"First release","stage":"launch","order":1,"owner":"canon-owner","priority":"P0","target":"2027-01-15","links":{}}]}"#,
            );
        }
        "items replace" | "items defer" | "items mark" => prepare_items(&repo),
        name if name.starts_with("works ") || name == "works-import" => {
            prepare_works(name, &repo, home);
        }
        _ => {}
    }
    Case {
        dir,
        argv,
        envs,
        _guards: guards,
    }
}

pub fn run_case(c: &Case, home: &Path) -> Output {
    let mut argv = c.argv.clone();
    argv.push("--json".into());
    let envs: Vec<(&str, &str)> = c
        .envs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    canon_in(&c.dir, home, &argv, &envs)
}
