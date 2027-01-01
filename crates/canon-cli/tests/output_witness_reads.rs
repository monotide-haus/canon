//! T9: outputs no other test of the suite reached with `--json`, each run once with its
//! document held to the spec's schemas: the reads that need state (an adapter response, a
//! context pack, a prompt bundle), the human-only acceptance of a divergence, and the
//! failure envelopes of leaves whose refusals no other test provokes.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};

use harness::*;
use serde_json::Value;
use tempfile::TempDir;

fn run(repo: &Path, home: &Path, args: &[&str]) -> (i32, Value) {
    let mut argv = strs(args);
    argv.push("--json".into());
    let out = canon_in(repo, home, &argv, &[]);
    assert!(
        out.stderr.is_empty(),
        "stderr in JSON mode: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let document = document(&out);
    let problems = validate_document(&document);
    assert!(
        problems.is_empty(),
        "canon {args:?}: {problems:?}\n{document}"
    );
    (out.status.code().unwrap(), document)
}

fn repo_copy() -> (TempDir, TempDir, PathBuf) {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    let (scratch, repo) = copy_of(base.path());
    (home, scratch, repo)
}

#[test]
fn an_adapter_response_is_validated_and_refused_authorization_with_its_report() {
    let (home, _scratch, repo) = repo_copy();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/adapter/claude.json"),
        repo.join("response.json"),
    )
    .unwrap();
    let (code, valid) = run(
        &repo,
        home.path(),
        &["adapter-validate", "--response", "response.json"],
    );
    assert_eq!((code, &valid["ok"]), (0, &Value::Bool(true)));
    let (code, refused) = run(
        &repo,
        home.path(),
        &["adapter-authorize", "--response", "response.json"],
    );
    assert_eq!(code, 1, "no policy: default denial");
    assert_eq!(
        refused["data"]["executionAuthorized"], false,
        "the report stays in data on exit 1"
    );
}

#[test]
fn a_context_pack_and_a_prompt_bundle_are_shown_and_verified_after_they_are_added() {
    let (home, _scratch, repo) = repo_copy();
    std::fs::write(repo.join("doc.md"), "a document\n").unwrap();
    std::fs::write(repo.join("manifest.json"), r#"{"manifestVersion":1,"capabilityVersion":1,"selectedDocs":["doc.md"],"examples":[],"toolSchemas":[],"injectedGuidance":[]}"#).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "manifest"]);
    let (code, added) = run(
        &repo,
        home.path(),
        &["context-packs", "create", "--manifest", "manifest.json"],
    );
    assert_eq!(code, 0);
    let id = added["data"]["id"]
        .as_str()
        .expect("the pack's id")
        .to_string();
    assert_eq!(run(&repo, home.path(), &["context-packs", "get", &id]).0, 0);
    assert_eq!(
        run(&repo, home.path(), &["context-packs", "verify", &id]).0,
        0
    );

    assert_eq!(
        run(
            &repo,
            home.path(),
            &[
                "prompts",
                "create",
                "--id",
                "reviewer@v1",
                "--manifest",
                "manifest.json"
            ]
        )
        .0,
        0
    );
    let (code, shown) = run(&repo, home.path(), &["prompts", "get", "reviewer@v1"]);
    assert_eq!(
        (code, shown["data"]["name"].as_str()),
        (0, Some("reviewer"))
    );
}

fn record_scenario_divergence(repo: &Path, home: &Path) {
    let (code, _) = run(
        repo,
        home,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "auth.login.02",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--verification",
            "divergent",
            "--summary",
            "1 failed",
            "--actor",
            "impl",
            "--session",
            "s1",
            "--role",
            "implementer",
        ],
    );
    assert_eq!(code, 0);
}

#[test]
fn a_reviewer_accepts_a_divergent_scenario_attested_by_another_actor() {
    let (home, _scratch, repo) = repo_copy();
    record_scenario_divergence(&repo, home.path());
    let (code, accepted) = run(
        &repo,
        home.path(),
        &[
            "divergences",
            "accept",
            "auth.login.02",
            "--project",
            "root",
            "--reason",
            "the engine drops the event",
            "--tracking",
            "https://example.com/engine/issues/1",
            "--actor",
            "rev",
            "--role",
            "reviewer",
            "--session",
            "s9",
        ],
    );
    assert_eq!(
        (code, &accepted["ok"]),
        (0, &Value::Bool(true)),
        "{accepted}"
    );
}

#[test]
fn leaves_whose_refusals_no_other_test_provokes_answer_with_the_failure_envelope() {
    let (home, _scratch, repo) = repo_copy();
    for (args, leaf, code) in [
        (
            vec!["completion", "no-such-shell"],
            "completion",
            "INPUT_INVALID",
        ),
        (
            vec!["selftest", "--suite", "no-such-suite"],
            "selftest",
            "INPUT_INVALID",
        ),
        (
            vec!["demo-init", "--repo", "canon.yaml"],
            "demo-init",
            "WRITE_INVALID",
        ),
        (
            vec!["subjects", "get", "no-such-subject"],
            "subjects.get",
            "SUBJECT_NOT_FOUND",
        ),
    ] {
        let (exit, body) = run(&repo, home.path(), &args);
        assert_eq!(exit, 2, "{args:?}");
        assert_eq!(
            (
                body["meta"]["operation"].as_str(),
                body["error"]["code"].as_str()
            ),
            (Some(leaf), Some(code)),
            "{body}"
        );
    }
}

#[test]
fn every_batch_leaf_answers_a_one_element_batch_with_its_batch_report() {
    let base_home = TempDir::new().unwrap();
    let base = fixture(base_home.path());
    let mut problems = Vec::new();
    for node in leaves()
        .into_iter()
        .filter(|node| node["input"]["batch"] == true)
    {
        let path = path_of(node);
        let operation = node["operation"].as_str().expect("an operation id");
        let home = TempDir::new().unwrap();
        let built = case(&path, base.path(), home.path());
        let mut request = node["examples"][0].clone();
        match path.as_str() {
            "briefs approve" => request["changes"][0] = "add-login".into(),
            "changes reopen" => {
                ok(
                    &built.dir,
                    home.path(),
                    &[
                        "changes",
                        "defer",
                        "add-login",
                        "--approver",
                        "alice",
                        "--reason",
                        "waiting on the vendor",
                        "--ref",
                        "chat 2026-11-16",
                    ],
                );
            }
            "directives migrate-links" => {
                std::fs::write(
                    built.dir.join("links.json"),
                    r#"[{"directive":"41","work":"5ad569a6"}]"#,
                )
                .unwrap();
            }
            "divergences accept" => {
                record_scenario_divergence(&built.dir, home.path());
                request["scenarios"][0] = "auth.login.02".into();
            }
            "plugins sync" => request["id"] = "porting".into(),
            "reviews brief" => {
                let brief = document(&ok(
                    &built.dir,
                    home.path(),
                    &["briefs", "get", "add-login", "--body", "--json"],
                ));
                let digest = brief["data"]["digest"]
                    .as_str()
                    .expect("the brief has a digest");
                request["digest"] = format!("add-login={digest}").into();
            }
            "reviews change" => request["change"] = "tidy".into(),
            "runs end" => request["id"] = built.argv[2].clone().into(),
            "scenarios amend" => {
                ok(
                    &built.dir,
                    home.path(),
                    &[
                        "scenarios",
                        "retire",
                        "auth.login.01",
                        "--reason",
                        "retired before amend",
                        "--approver",
                        "bob",
                    ],
                );
            }
            "scenarios create" => request["id"] = "auth.login.03".into(),
            "texts put" => {
                let text = std::fs::read_to_string(built.dir.join("canon.yaml")).unwrap();
                request["expected"] = canon_cli::brief_approve::sha256_hex(text.as_bytes()).into();
                request["content"] = format!("{text}\n# saved in a batch\n").into();
            }
            path if path.starts_with("works ") => {
                for (example, there) in WORKS_EXAMPLES {
                    for value in request.as_object_mut().unwrap().values_mut() {
                        match value {
                            Value::Array(values) => {
                                for value in values.iter_mut().filter(|value| **value == example) {
                                    *value = there.into();
                                }
                            }
                            value if *value == example => *value = there.into(),
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
        let batch = vec![request];
        let input = serde_json::to_string(&batch).unwrap();
        let mut argv: Vec<_> = path.split(' ').map(str::to_string).collect();
        argv.extend(["--input".into(), input, "--json".into()]);
        let envs: Vec<_> = built
            .envs
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let out = canon_in(&built.dir, home.path(), &argv, &envs);
        let body = document(&out);
        let output = node["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|output| output["batch"] == true)
            .expect("a batch operation declares its batch output");
        let report = report_of(output);
        let items = body["data"]["items"].as_array();
        let one_item = items.is_some_and(|items| items.len() == 1 && items[0]["index"] == 0);
        let item = &body["data"]["items"][0];
        // The rollback example names a strategy that is not in this repo; execution still emits the batch variant.
        let valid_outcome = if operation == "strategies.rollback" {
            out.status.code() == Some(1)
                && body["ok"] == false
                && body["error"]["code"] == "BATCH_INCOMPLETE"
                && body["error"]["field"] == "/0"
                && item["status"] == "failed"
                && item["error"]["code"] == "STRATEGY_NOT_FOUND"
        } else {
            out.status.success()
                && body["ok"] == true
                && matches!(item["status"].as_str(), Some("written" | "unchanged"))
        };
        let validator = schema_validator(node, &report);
        let errors: Vec<_> = validator
            .iter_errors(&body["data"])
            .map(|e| format!("{e} at {}", e.instance_path()))
            .collect();
        let request = atip::check::Request {
            operation: Some(operation.to_string()),
            batch: Some(batch),
            ..Default::default()
        };
        let envelope = atip::check::envelope_problems(catalog(), &body, Some(&request));
        let meta = &body["meta"];
        if meta["operation"] != operation
            || meta["output"] != report
            || meta["schemaVersion"] != output["schemaVersion"]
            || !one_item
            || !valid_outcome
            || !errors.is_empty()
            || !envelope.is_empty()
        {
            problems.push(format!(
                "{path} ({report}, exit {:?}): {errors:?} {envelope:?}\n{body}",
                out.status.code()
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
