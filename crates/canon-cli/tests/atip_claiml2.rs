//! `canon-0-35-claim-l2`: canon claims atip/1 level L2 (scenarios `atip.claiml2.*`; `canon-0-36-atip-dep` moved the checker to the atip repository). The declaration is `canon_cli::json_out::DECLARED_MINOR` and `canon_cli::spec::LEVEL`;
//! the proof is `atip check --level L2 --deep` on the committed fixture, which `just atip-deep` and the job `atip` run and no test of canon runs. The tests here are the behaviours that run does not prove: refusals, batches, previews, secrets and terminals.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

const CANON: &str = env!("CARGO_BIN_EXE_canon");

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The exit status and the one JSON document of `canon <args>` run in `dir`.
fn canon_out(dir: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let output = hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .output()
        .expect("spawn canon");
    let document = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{args:?}: {error}: {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    (output.status.code(), document)
}

fn canon_in(dir: &Path, args: &[&str]) -> Value {
    canon_out(dir, args).1
}

#[test]
fn atip_claiml2_06_input_too_large_names_the_document_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let init = hermetic::canon()
        .args(["init", "--no-harness"])
        .current_dir(dir.path())
        .env_remove("CANON_ROLE")
        .output()
        .expect("init");
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    let big = dir.path().join("big.json");
    std::fs::write(&big, vec![b' '; 8 * 1024 * 1024 + 1]).expect("write");
    let (bytes_exit, bytes) = canon_out(
        dir.path(),
        &[
            "scenarios",
            "create",
            "--input",
            big.to_str().expect("utf8"),
            "--json",
        ],
    );
    let items = format!("[{}]", vec!["{}"; 10_001].join(","));
    let (many_exit, many) = canon_out(
        dir.path(),
        &["scenarios", "create", "--input", &items, "--json"],
    );
    for (exit, document, reason) in [
        (bytes_exit, &bytes, "TOO_MANY_BYTES"),
        (many_exit, &many, "TOO_MANY_ITEMS"),
    ] {
        assert_eq!(exit, Some(2), "a refusal: {document}");
        assert_eq!(
            (
                document["error"]["code"].as_str(),
                document["error"]["reason"].as_str(),
                document["error"]["field"].as_str()
            ),
            (Some("INPUT_TOO_LARGE"), Some(reason), Some("")),
            "{document}"
        );
    }
}

/// A repository with one commit, canon initialised, and a finding `add-login` 1/1 that is open.
fn repo_with_a_finding() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .expect("git")
                .status
                .success(),
            "git {args:?}"
        );
    };
    git(&["init", "-q"]);
    git(&[
        "-c",
        "user.name=fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "commit",
        "--allow-empty",
        "-qm",
        "fixture",
    ]);
    for args in [
        &["init", "--no-harness", "--json"][..],
        &[
            "subjects", "create", "--id", "alpha", "--domain", "core", "--title", "Alpha", "--json",
        ],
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
            "alpha",
            "--title",
            "Add login",
            "--json",
        ],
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
            "fixture",
            "--summary",
            "first",
            "--json",
        ],
    ] {
        let document = canon_in(dir.path(), args);
        assert_eq!(document["ok"], true, "{args:?}: {document}");
    }
    dir
}

#[test]
fn atip_claiml2_15_a_batch_of_unchanged_elements_has_only_items_in_data() {
    let dir = repo_with_a_finding();
    let close = json!({"id": "add-login_1_1", "disposition": "fixed"});
    let (first_exit, first) = canon_out(
        dir.path(),
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "fixed",
            "--json",
        ],
    );
    assert_eq!(
        (first_exit, first["ok"].clone()),
        (Some(0), json!(true)),
        "{first}"
    );
    for count in [1, 2] {
        let batch = Value::Array(vec![close.clone(); count]).to_string();
        let (exit, document) = canon_out(
            dir.path(),
            &["findings", "close", "--input", &batch, "--json"],
        );
        assert_eq!(exit, Some(0), "{document}");
        assert_eq!(document["ok"], true, "{document}");
        let data = document["data"].as_object().expect("data is an object");
        assert_eq!(
            data.keys().collect::<Vec<_>>(),
            ["items"],
            "the batch report is closed: {document}"
        );
        let items = data["items"].as_array().expect("items");
        assert_eq!(items.len(), count);
        for item in items {
            assert_eq!(item["status"], "unchanged", "{document}");
            assert_eq!(
                item["data"]["unchanged"], true,
                "an element carries its ordinary report: {document}"
            );
        }
        assert_eq!(
            atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &document, None),
            Vec::<String>::new()
        );
    }
}

#[test]
fn atip_claiml2_18_no_command_of_canon_reads_a_terminal_for_input_and_init_asks_nothing_on_one() {
    fn sources(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
        for entry in std::fs::read_dir(dir).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push((path.clone(), read(&path)));
            }
        }
    }
    let mut found = Vec::new();
    for krate in std::fs::read_dir(repo_root().join("crates")).expect("crates") {
        let src = krate.expect("a crate").path().join("src");
        if src.is_dir() {
            sources(&src, &mut found);
        }
    }
    assert!(!found.is_empty(), "the scan found canon's sources");
    let mut offenders: Vec<String> = Vec::new();
    for (path, text) in &found {
        for needle in [
            "/dev/tty",
            "rpassword",
            "dialoguer",
            "inquire::",
            "read_password",
            "termios",
        ] {
            // The scan is for the tool that is checked: every crate of this workspace.
            if text
                .lines()
                .any(|line| line.contains(needle) && !line.trim_start().starts_with("//"))
            {
                offenders.push(format!("{}: {needle}", path.display()));
            }
        }
    }
    assert_eq!(
        offenders,
        Vec::<String>::new(),
        "a source opens the controlling terminal or uses a prompt library"
    );
    // Canon hands input framing to atip. Canon's own source must not read stdin a second time. The one other read is no input
    // of a command: the process of a batch takes each element from the batch command that started it, over a pipe.
    let from_the_batch_command = |path: &Path, line: &str| {
        path.ends_with("canon-cli/src/input.rs")
            && line.trim() == "let ordered = std::io::stdin().read_line(&mut order);"
    };
    let mut readers: Vec<String> = found
        .iter()
        .filter(|(path, text)| {
            text.lines().any(|line| {
                !line.trim_start().starts_with("//")
                    && !from_the_batch_command(path, line)
                    && (line.contains("io::stdin()")
                        || line.contains("/dev/stdin")
                        || line.contains("Stdio::inherit"))
            })
        })
        .map(|(path, _)| {
            path.strip_prefix(repo_root().join("crates"))
                .unwrap_or(path)
                .display()
                .to_string()
                .replace("/../", "/")
        })
        .collect();
    readers.sort();
    assert!(
        readers.is_empty(),
        "Canon source reads stdin outside the atip input reader: {readers:?}"
    );
    // And running it: `canon init`, the one command that once asked, run with a terminal on stdin and stderr (a pty from `script`) prints no question and
    // installs for the detected harness. `init.rs` holds no prompt and nothing else reads a line.
    let init = read(&repo_root().join("crates/canon-cli/src/init.rs"));
    assert!(
        !init.contains("read_line") && !init.contains("prompt_providers"),
        "init asks nothing"
    );
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join(".claude")).expect("mkdir");
    let mut command = Command::new("script");
    hermetic::scrub(&mut command);
    if cfg!(target_os = "macos") {
        command.args(["-q", "/dev/null", CANON, "init"]);
    } else {
        command.args([
            "-qec",
            &format!("'{}' init", CANON.replace('\'', r"'\''")),
            "/dev/null",
        ]);
    }
    // The pipe stays open while canon runs: a prompt would wait on it, and this test would not end.
    let mut child = command
        .current_dir(dir.path())
        .env_remove("CANON_ROLE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("`script` gives canon a terminal; install it to run this case");
    let _held_open = child.stdin.take();
    let output = child.wait_with_output().expect("canon init on a terminal");
    let shown = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{shown}");
    assert!(
        read(&dir.path().join("canon.yaml")).ends_with("skills:\n  providers: [claude]\n"),
        "init took the detected harness"
    );
}
