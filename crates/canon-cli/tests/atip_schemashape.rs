//! `canon-0-38-schema-shape` (scenarios `atip.schemashape.*`): an id operand is named for what it is (`subject`, `pack`, `trace`) and the id options for the id they take
//! (`TRACE_ID`, `SKILL_ID`, `EVALUATOR_ID`, `TRAJECTORY_ID`); `x-canon.roles` of a command all four roles use is the string `all`, every other command keeps the array of role
//! names, and the root of the tree says the two forms once. Against the built binary and the documents it declares.
//!
//! The check that seeded faults must trip is a small pure function in this file (`roles_problems`): each real input passes it, each seeded fault is
//! found. Tests are named by scenario id (`atip_schemashape_05_…` proves `atip.schemashape.05`).

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

use serde_json::{Value, json};
use tempfile::TempDir;

/// The three options whose value name was `ID`, with the command and the value name of 0.38.
const OPTIONS: [(&str, &str, &str); 3] = [
    ("runs create", "skill", "SKILL_ID"),
    ("evidence audit", "evaluator", "EVALUATOR_ID"),
    (
        "strategies rollback",
        "contradicting-trajectory",
        "TRAJECTORY_ID",
    ),
];

/// The Canon-defined commands the steps of all four roles use.
const ALL_ROLES: [&str; 67] = [
    "board",
    "changes get",
    "changes list",
    "completion",
    "context",
    "directives get",
    "directives list",
    "directives mark",
    "directives migrate-links",
    "directives register",
    "divergences list",
    "docs check",
    "docs number",
    "findings list",
    "findings settle",
    "format",
    "gate check",
    "graph audit",
    "items defer",
    "items list",
    "items mark",
    "items replace",
    "login",
    "logout",
    "milestones get",
    "milestones health",
    "milestones list",
    "milestones reschedule",
    "query",
    "records missing",
    "retrieve",
    "roadmap check",
    "search",
    "status",
    "trace",
    "workflows check",
    "workflows close",
    "workflows done",
    "workflows get",
    "workflows retire",
    "workflows skip",
    "workflows status",
    "works align",
    "works ask",
    "works block",
    "works calibrate",
    "works check-directive",
    "works check-dispatch",
    "works claim",
    "works close",
    "works describe",
    "works get",
    "works hand",
    "works list",
    "works look",
    "works open",
    "works release",
    "works report",
    "works save",
    "works search",
    "works searched",
    "works settle",
    "works settle-released",
    "works take-over",
    "works verify",
    "works wait",
    "works withdraw",
];
const CRATE_OPERATIONS: [&str; 3] = ["schema", "skills get", "skills list"];

/// The commands only a human runs: the empty array of roles.
const HUMAN_ONLY: [&str; 8] = [
    "changes defer",
    "changes drop",
    "changes reopen",
    "divergences accept",
    "policy approve",
    "scenarios amend",
    "scenarios retire",
    "scenarios supersede",
];

const ROLES: [&str; 4] = ["planner", "implementer", "reviewer", "orchestrator"];

// ---------------------------------------------------------------------------
// The calls and the documents.

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path))
        .unwrap_or_else(|e| panic!("`{path}` is readable: {e}"))
}

fn canon_in(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "schema-shape-test")
        .output()
        .expect("spawn canon")
}

fn document(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// What canon prints for `args` run in a directory that holds no repository.
fn answer<A: AsRef<str>>(args: &[A]) -> Value {
    let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    let dir = TempDir::new().expect("a directory");
    let out = canon_in(dir.path(), &args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    document(&out)
}

/// A repository `canon init` set up, without a policy and without a harness.
fn repo() -> TempDir {
    let dir = TempDir::new().expect("a repository");
    let out = canon_in(
        dir.path(),
        &["init", "--repo", ".", "--no-policy", "--no-harness"],
    );
    assert!(out.status.success(), "{}", text(&out));
    dir
}

/// Every file under `dir` with its content, but the git directory and the derived index (a trace that answers may write that).
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .expect("under the root")
                .to_path_buf();
            if rel.starts_with(".git") || rel.starts_with(".canon/index") {
                continue;
            }
            if entry.file_type().expect("a file type").is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(rel, std::fs::read(&path).expect("a readable file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The spec the binary generates: the document of every operation.
fn command_doc(command: &str) -> &'static Value {
    harness::leaf(command)
}

/// `contradicting-trajectory` is the key `contradictingTrajectory`.
fn key_of(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The argument of a document: `--name`'s key in the input document.
fn option_named<'a>(doc: &'a Value, name: &str) -> &'a Value {
    let key = key_of(name);
    doc["arguments"]
        .as_array()
        .and_then(|arguments| {
            arguments
                .iter()
                .find(|argument| argument["name"] == key.as_str())
        })
        .unwrap_or_else(|| panic!("`{}` has no --{name}", harness::path_of(doc)))
}

/// The arguments of `canon schema <command> --json`: the schema call takes the operation id.
fn schema_args(command: &str) -> Vec<String> {
    vec![
        "schema".to_string(),
        canon_cli::spec::op_id(command),
        "--json".to_string(),
    ]
}

/// The operations of the tree a `schema` answer lists, as the command words a person types.
fn listed_commands(tree: &Value) -> Vec<String> {
    tree["operations"]
        .as_array()
        .expect("operations")
        .iter()
        .map(|entry| {
            canon_cli::spec::path_of(entry["operation"].as_str().expect("an operation id"))
        })
        .collect()
}

// ===========================================================================
// atip.schemashape.01 - 02 (F1): the trace operand.

#[test]
fn atip_schemashape_01_the_trace_operand_is_named_for_what_it_takes() {
    let doc = answer(&["schema", "trace", "--json"]);
    let operands: Vec<&Value> = doc["data"]["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .filter(|argument| !argument["cli"]["position"].is_null())
        .collect();
    assert_eq!(operands.len(), 1, "{operands:?}");
    assert_eq!(
        (
            operands[0]["name"].as_str(),
            operands[0]["cli"]["valueName"].as_str()
        ),
        (Some("trace"), Some("TRACE_ID")),
        "{operands:?}"
    );
    assert_eq!(
        atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &doc, None),
        Vec::<String>::new()
    );
    let dir = TempDir::new().expect("a directory");
    let help = canon_in(dir.path(), &["trace", "--help"]);
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    let usage = help
        .lines()
        .find(|line| line.starts_with("Usage:"))
        .expect("trace usage");
    assert!(
        usage.contains("[TRACE_ID]") && !usage.contains("[ID]"),
        "{usage}"
    );
}

/// A repository whose evidence is at two shas that start alike, so `abcdef0` is ambiguous.
fn trace_repo() -> TempDir {
    let dir = TempDir::new().expect("a repository");
    let repo = dir.path();
    let yaml = "storage:\n  mode: local\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\nwrite:\n  promote: auto\n";
    std::fs::write(repo.join("canon.yaml"), yaml).expect("canon.yaml");
    std::fs::write(
        repo.join(".gitignore"),
        ".canon/index/\n.canon/progress.db*\n",
    )
    .expect("gitignore");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A"],
        &["commit", "-q", "-m", "base"],
    ] {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "gc.auto=0",
            ])
            .args(args)
            .current_dir(repo)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    use canon_store::tier::{RawWrite, Tier};
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    std::fs::write(repo.join(".canon/format"), "0.58\n").unwrap();
    let tier = canon_store::git_tier::GitTier::new(repo.join(".canon/ledger"));
    for (n, sha) in [
        "abcdef0123456789abcdef0123456789abcdef01",
        "abcdef0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ]
    .iter()
    .enumerate()
    {
        let mut body = json!({
            "activity": "verification",
            "actor": {"agent_id": "t", "role": "implementer"},
            "at": "2026-08-01T00:00:00Z",
            "authority": "unapproved-policy",
            "evidence": {"kind": "test-run", "ref": "x"},
            "evidence_sha": sha,
            "kind": "evidence",
            "project_id": "root",
            "run_seq": n,
            "scenario_id": format!("loop.run.0{}", n + 1),
            "schema": 3,
            "verification": "faithful"
        });
        let digest = canon_model::jcs::record_jcs_digest(&body).unwrap();
        body["digest"] = json!(digest);
        tier.write(&RawWrite(canon_model::RawRecord(body)))
            .expect("write the record");
    }
    dir
}

#[test]
fn atip_schemashape_02_a_trace_operand_that_is_refused_names_trace_id_and_is_refused_as_before() {
    let dir = trace_repo();
    let before = files(dir.path());
    let cases = [
        ("abc", "INPUT_INVALID"),
        ("a_1", "INPUT_INVALID"),
        ("not a shape!", "INPUT_INVALID"),
        ("deadbeefdead", "TRACE_NOT_FOUND"),
        ("01ARZ3NDEKTSV4RRFFQ69G5FAV", "TRACE_NOT_FOUND"),
        ("loop-change_9_9", "TRACE_NOT_FOUND"),
        ("abcdef0", "TRACE_CONFLICT"),
    ];
    for (operand, code) in cases {
        let out = canon_in(dir.path(), &["trace", operand, "--json"]);
        assert_eq!(out.status.code(), Some(2), "{operand}: {}", text(&out));
        let error = document(&out)["error"].clone();
        assert_eq!(error["code"], code, "{operand}: {error}");
        assert_eq!(error["field"], "/trace", "{operand}: {error}");
        if code == "INPUT_INVALID" {
            assert_eq!(error["reason"], "INVALID_VALUE", "{operand}: {error}");
            assert!(
                error.get("received").is_none(),
                "the value is not repeated: {error}"
            );
        }
    }
    assert_eq!(files(dir.path()), before, "a refusal writes nothing");
}

// ===========================================================================
// atip.schemashape.05 - 06 (F3): the value names of three options.

#[test]
fn atip_schemashape_05_the_three_options_that_took_a_bare_id_name_what_they_take() {
    for (command, option, value_name) in OPTIONS {
        let built = option_named(command_doc(command), option);
        assert_eq!(
            built["cli"]["valueName"], value_name,
            "`{command} --{option}`"
        );
        assert!(
            built.get("valueType").is_none(),
            "the value is a string as before: {built}"
        );
        assert_eq!(
            option_named(&answer(&schema_args(command))["data"], option),
            built,
            "`{command}`: the binary answers the document of the spec"
        );
        let mut help: Vec<&str> = command.split(' ').collect();
        help.push("--help");
        let dir = TempDir::new().expect("a directory");
        let shown = String::from_utf8_lossy(&canon_in(dir.path(), &help).stdout).into_owned();
        assert!(
            shown.contains(&format!("--{option} <{value_name}>"))
                && !shown.contains(&format!("--{option} <ID>")),
            "{command}: {shown}"
        );
    }
    // Option names, whether the option is required and the domain are 0.37's.
    assert_eq!(
        option_named(command_doc("evidence audit"), "evaluator").get("required"),
        Some(&json!(true))
    );
    assert_eq!(
        option_named(command_doc("evidence audit"), "evaluator")["domain"],
        json!({ "pattern": "^\\P{White_Space}([\\P{White_Space}\\p{Zs}\\t]*\\P{White_Space})?$" })
    );
    for (command, option) in [
        ("runs create", "skill"),
        ("strategies rollback", "contradicting-trajectory"),
    ] {
        let built = option_named(command_doc(command), option);
        assert!(
            built.get("required").is_none() && built.get("domain").is_none(),
            "{built}"
        );
    }
}

#[test]
fn atip_schemashape_06_a_value_the_three_options_refuse_is_refused_with_the_code_and_the_domain_of_0_37()
 {
    let dir = repo();
    let before = files(dir.path());
    let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let audit = canon_in(
        dir.path(),
        &[
            "evidence",
            "audit",
            "auth.login.01",
            "--ref",
            "r",
            "--evaluator",
            " a",
            "--evaluator-version",
            "1",
            "--evaluator-digest",
            digest,
            "--audit-result",
            "confirmed",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(audit.status.code(), Some(2), "{}", text(&audit));
    let error = document(&audit)["error"].clone();
    assert_eq!(
        (
            error["code"].as_str(),
            error["reason"].as_str(),
            error["field"].as_str(),
            error.get("received")
        ),
        (
            Some("INPUT_INVALID"),
            Some("INVALID_VALUE"),
            Some("/evaluator"),
            None
        ),
        "{error}"
    );
    let begin = canon_in(
        dir.path(),
        &[
            "runs",
            "create",
            "--regime",
            "implementer/canon/core/abc123",
            "--skill-digest",
            digest,
            "--json",
        ],
    );
    assert_eq!(begin.status.code(), Some(2), "{}", text(&begin));
    let error = document(&begin)["error"].clone();
    assert_eq!(
        (error["code"].as_str(), error["field"].as_str()),
        (Some("DISPATCH_ARGUMENT_INVALID"), Some("/skill")),
        "{error}"
    );
    let signature = dir.path().join("approval.sig");
    std::fs::write(&signature, "signature").expect("a signature file");
    let rollback = canon_in(
        dir.path(),
        &[
            "strategies",
            "rollback",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "--reason",
            "r",
            "--actor",
            "a",
            "--signature-file",
            "approval.sig",
            "--approval-at",
            "2030-01-01T10:00:00Z",
            "--contradicting-trajectory",
            "nosuch",
            "--json",
        ],
    );
    assert_eq!(rollback.status.code(), Some(2), "{}", text(&rollback));
    assert_eq!(document(&rollback)["error"]["code"], "STRATEGY_NOT_FOUND");
    std::fs::remove_file(&signature).expect("the signature file goes");
    assert_eq!(files(dir.path()), before, "nothing is written");
}

// ===========================================================================
// atip.schemashape.07 - 10 (F4): the roles.

/// The commands of the 0.37.0 tree that later releases removed (0.39: `canon ingest sessions`; 0.47: `canon artifacts move` and `canon tier age`).
const REMOVED_SINCE_0_37: [&str; 3] = ["artifacts move", "ingest sessions", "tier age"];
/// The one command of 0.37 whose roles grew: `brief approve` was a human-only act and is also the planner's and the orchestrator's under a delegation (0.46).
const ROLES_GREW_IN_0_46: [(&str, [&str; 2]); 1] =
    [("briefs approve", ["planner", "orchestrator"])];

/// The tree of 0.37.0 as that binary printed `x-canon.roles`: `(command, roles)` for each of its 78 commands, the command in the spelling of 0.49.
static ROLES_0_37: LazyLock<BTreeMap<String, Vec<String>>> = LazyLock::new(|| {
    let fixture: Value = serde_json::from_str(&read("crates/canon-cli/tests/atip/roles_0_37.json"))
        .expect("the fixture is JSON");
    fixture["commands"]
        .as_object()
        .expect("commands")
        .iter()
        .map(|(command, roles)| {
            (
                command.clone(),
                roles
                    .as_array()
                    .expect("an array")
                    .iter()
                    .map(|role| role.as_str().expect("a name").to_string())
                    .collect(),
            )
        })
        .collect()
});

/// The operations of the spec as `{command, x-canon}` entries: the shape the check of the roles reads.
fn entries() -> Vec<Value> {
    harness::leaves()
        .into_iter()
        .map(|doc| json!({ "command": harness::path_of(doc), "x-canon": doc["x-canon"] }))
        .collect()
}

/// What is wrong with the roles of the command entries of a tree: a missing member (it means nothing), a value that is neither `all` nor an array of known role names,
/// an array that says all four roles, a name twice, or an empty array on a command that is not one of `human_only`.
fn roles_problems(commands: &[Value], human_only: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    for entry in commands {
        let command = entry["command"].as_str().unwrap_or_default();
        let Some(roles) = entry
            .get("x-canon")
            .and_then(|declared| declared.get("roles"))
        else {
            if CRATE_OPERATIONS.contains(&command) {
                continue;
            }
            problems.push(format!("`{command}` has no roles member"));
            continue;
        };
        match roles {
            Value::String(word) if word == "all" => {}
            Value::String(word) => problems.push(format!(
                "`{command}` roles is the string `{word}`, not `all`"
            )),
            Value::Array(names) => {
                let names: Vec<&str> = names
                    .iter()
                    .map(|name| name.as_str().unwrap_or("<not a string>"))
                    .collect();
                if let Some(unknown) = names.iter().find(|name| !ROLES.contains(name)) {
                    problems.push(format!(
                        "`{command}` roles names `{unknown}`, which is no role"
                    ));
                }
                if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
                    problems.push(format!("`{command}` roles names a role twice"));
                }
                if ROLES.iter().all(|role| names.contains(role)) {
                    problems.push(format!("`{command}` roles names all four roles: say `all`"));
                }
                if names.is_empty() && !human_only.contains(&command) {
                    problems.push(format!(
                        "`{command}` roles is empty and is not a command only a human runs"
                    ));
                }
            }
            other => problems.push(format!(
                "`{command}` roles is {other}, neither `all` nor an array"
            )),
        }
    }
    problems
}

#[test]
fn atip_schemashape_07_a_command_all_four_roles_use_says_all_and_every_other_command_keeps_the_array()
 {
    let commands = entries();
    let problems = roles_problems(&commands, &HUMAN_ONLY);
    assert!(problems.is_empty(), "{problems:#?}");
    let mut says_all: Vec<&str> = commands
        .iter()
        .filter(|entry| entry["x-canon"]["roles"] == "all")
        .map(|entry| entry["command"].as_str().expect("command"))
        .collect();
    says_all.sort_unstable();
    assert_eq!(says_all, ALL_ROLES, "Canon-defined commands for all roles");
    let mut empty: Vec<&str> = commands
        .iter()
        .filter(|entry| entry["x-canon"]["roles"] == json!([]))
        .map(|entry| entry["command"].as_str().expect("command"))
        .collect();
    empty.sort_unstable();
    assert_eq!(
        empty, HUMAN_ONLY,
        "the human-only commands keep the empty array"
    );
    // The binary says what the spec says.
    for command in ALL_ROLES
        .iter()
        .chain(HUMAN_ONLY.iter())
        .chain(["evidence add"].iter())
    {
        assert_eq!(
            answer(&schema_args(command))["data"]["x-canon"],
            command_doc(command)["x-canon"],
            "`{command}`"
        );
    }
    for command in ALL_ROLES {
        assert_eq!(
            answer(&schema_args(command))["data"]["x-canon"],
            json!({ "roles": "all" }),
            "{command}"
        );
    }
    for command in CRATE_OPERATIONS {
        assert!(
            answer(&schema_args(command))["data"]
                .get("x-canon")
                .is_none(),
            "{command}"
        );
    }
    // Every command of 0.37 has the roles it had: the four names became `all`, the other arrays are as they were.
    assert!(!ROLES_0_37.is_empty());
    for (command, before) in ROLES_0_37.iter() {
        if REMOVED_SINCE_0_37.contains(&command.as_str()) {
            assert!(
                !commands
                    .iter()
                    .any(|entry| entry["command"] == command.as_str()),
                "`{command}` was removed and is not listed"
            );
            continue;
        }
        let entry = commands
            .iter()
            .find(|entry| entry["command"] == command.as_str())
            .unwrap_or_else(|| panic!("`{command}` is still listed"));
        let now = &entry["x-canon"]["roles"];
        if CRATE_OPERATIONS.contains(&command.as_str()) {
            assert!(now.is_null(), "{command} is crate-owned");
            continue;
        }
        if let Some((_, grown)) = ROLES_GREW_IN_0_46
            .iter()
            .find(|(name, _)| *name == command.as_str())
        {
            assert_eq!(*now, json!(grown), "`{command}` grew in 0.46");
            continue;
        }
        let is_all = ROLES
            .iter()
            .all(|role| before.iter().any(|name| name == role));
        if is_all {
            assert_eq!(now, "all", "`{command}` was the four names");
        } else {
            assert_eq!(*now, json!(before), "`{command}` keeps its array");
        }
    }
}

#[test]
fn atip_schemashape_08_the_listings_of_a_role_are_the_commands_it_had_and_the_guides_hold_them() {
    let dir = repo();
    let guide_of = |role: &str| read(&format!("canon/skills/reference/role-{role}.md"));
    for role in ROLES {
        let by_schema: BTreeSet<String> = {
            let out = canon_in(dir.path(), &["schema", "--as", role, "--json"]);
            assert!(out.status.success(), "schema --as {role}: {}", text(&out));
            listed_commands(&document(&out)["data"])
                .into_iter()
                .collect()
        };
        // What the metadata table says: the commands whose rows name the role.
        let by_table: BTreeSet<String> = canon_cli::schema::META
            .iter()
            .filter(|meta| meta.roles.iter().any(|name| name.as_str() == role))
            .map(|meta| meta.path)
            .chain(CRATE_OPERATIONS)
            .map(str::to_string)
            .collect();
        assert_eq!(by_schema, by_table, "schema --as {role}");
        // What 0.37 listed for the role: every command of that tree whose roles array held the role.
        let before: BTreeSet<String> = ROLES_0_37
            .iter()
            .filter(|(command, roles)| {
                !REMOVED_SINCE_0_37.contains(&command.as_str())
                    && roles.iter().any(|name| name == role)
            })
            .map(|(command, _)| command.clone())
            .collect();
        assert!(
            before.is_subset(&by_schema),
            "{role}: a command 0.37 listed is gone: {:?}",
            before.difference(&by_schema).collect::<Vec<_>>()
        );
        assert!(
            by_schema
                .difference(&before)
                .all(|command| !ROLES_0_37.contains_key(command)
                    || ROLES_GREW_IN_0_46.iter().any(|(name, _)| name == command)),
            "{role}: a command 0.37 did not list for the role is listed: {:?}",
            by_schema.difference(&before).collect::<Vec<_>>()
        );
        assert!(
            ALL_ROLES.iter().all(|command| by_schema.contains(*command)),
            "{role} lists the thirteen commands of all four roles"
        );
        let context = canon_in(dir.path(), &["context", "--as", role, "--json"]);
        assert!(
            context.status.success(),
            "context --as {role}: {}",
            text(&context)
        );
        let by_context: BTreeSet<String> = document(&context)["data"]["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|entry| entry["command"].as_str().expect("command").to_string())
            .collect();
        assert_eq!(
            by_context, by_schema,
            "context --as {role} lists what schema --as {role} lists"
        );
        let status = canon_in(dir.path(), &["status", "--as", role, "--json"]);
        assert!(status.status.success(), "{}", text(&status));
        // The command block of the role's guide holds each command of the role.
        let guide = guide_of(role);
        for command in &by_schema {
            assert!(
                guide.lines().any(|line| line
                    .strip_prefix(&format!("usage: canon {command}"))
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))),
                "the {role} guide has no usage line of `{command}`"
            );
        }
    }
}

#[test]
fn atip_schemashape_09_a_roles_value_that_is_not_all_or_an_array_of_role_names_or_a_missing_member_fails_the_check()
 {
    let commands = entries();
    assert!(roles_problems(&commands, &HUMAN_ONLY).is_empty());
    let mutate = |command: &str, roles: Option<Value>| -> Vec<String> {
        let mut copy = commands.clone();
        let entry = copy
            .iter_mut()
            .find(|entry| entry["command"] == command)
            .expect("the command");
        match roles {
            Some(roles) => entry["x-canon"]["roles"] = roles,
            None => {
                entry["x-canon"]
                    .as_object_mut()
                    .expect("x-canon")
                    .remove("roles");
            }
        }
        roles_problems(&copy, &HUMAN_ONLY)
    };
    let seeded: [(&str, Option<Value>, &str); 8] = [
        ("status", Some(json!("any")), "not `all`"),
        ("status", Some(json!("ALL")), "not `all`"),
        ("status", Some(json!({})), "neither `all` nor an array"),
        ("status", Some(json!(4)), "neither `all` nor an array"),
        (
            "evidence add",
            Some(json!(["implementer", "janitor"])),
            "which is no role",
        ),
        (
            "evidence add",
            Some(json!([
                "planner",
                "implementer",
                "reviewer",
                "orchestrator"
            ])),
            "say `all`",
        ),
        (
            "evidence add",
            Some(json!([])),
            "not a command only a human runs",
        ),
        ("evidence add", None, "has no roles member"),
    ];
    for (command, roles, expected) in seeded {
        let problems = mutate(command, roles.clone());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains(command) && problem.contains(expected)),
            "{command} {roles:?}: {problems:?}"
        );
    }
    let twice = mutate("evidence add", Some(json!(["implementer", "implementer"])));
    assert!(
        twice.iter().any(|problem| problem.contains("a role twice")),
        "{twice:?}"
    );
    // A member that is missing is not read as `all` and not as humans only: the check names it, whichever the command.
    for command in ["status", "briefs approve"] {
        assert!(
            mutate(command, None)
                .iter()
                .any(|problem| problem.contains("has no roles member")),
            "{command}"
        );
    }
}

#[test]
fn atip_schemashape_10_the_root_of_the_tree_says_the_two_forms_once() {
    let tree = answer(&["schema", "--json"])["data"].clone();
    assert_eq!(
        tree["x-canon"]
            .as_object()
            .expect("an object")
            .keys()
            .collect::<Vec<_>>(),
        ["rolesForm"],
        "the root says the two forms and nothing else"
    );
    assert!(tree["x-canon"]["rolesForm"].is_string());
    let filtered = answer(&["schema", "--as", "reviewer", "--json"])["data"].clone();
    assert_eq!(
        filtered["x-canon"]["as"], "reviewer",
        "a filtered tree says the role"
    );
    assert_eq!(
        filtered["x-canon"]
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["as", "rolesForm"]),
        "a filtered tree says the two forms beside the role"
    );
    // No collection and no operation document says it again.
    let group = answer(&["schema", "subjects", "--json"])["data"].clone();
    assert!(
        !serde_json::to_string(&group)
            .expect("serializes")
            .contains("rolesForm"),
        "a collection document does not say it: {group}"
    );
    for doc in harness::leaves() {
        assert!(
            !serde_json::to_string(doc)
                .expect("serializes")
                .contains("rolesForm"),
            "`{}` says the two forms again",
            harness::path_of(doc)
        );
    }
}
