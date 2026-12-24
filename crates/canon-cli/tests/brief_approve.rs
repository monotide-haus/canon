//! Integration tests for `canon brief approve` (0.19 D3, #46): the approval
//! is bound to the brief's contract (0.62), and every reader (status, `evidence add`,
//! `canon brief show`) refuses one changed after it. Against the
//! actually-built `canon` binary.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
mod support;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};
use tempfile::TempDir;

/// Makes `repo` a git work tree with one commit, which every revision-bound
/// write needs.
fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

fn ok(repo: &Path, args: &[&str]) {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", stderr(&out));
}

fn brief_path(repo: &Path) -> std::path::PathBuf {
    repo.join(".canon/changes/add-login/brief.md")
}

/// A repo with subject `demo`, change `add-login` (its PRD brief replaced by
/// a clean one) and one task ingested, so `evidence add` has something to
/// attest.
fn repo_with_clean_brief() -> TempDir {
    let dir = TempDir::new().unwrap();
    git_seed(dir.path());
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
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
    std::fs::write(brief_path(repo), en_brief("")).unwrap();
    let tasks = repo.join(".canon/changes/add-login/tasks.md");
    let mut text =
        std::fs::read_to_string(&tasks).unwrap_or_else(|_| "# Tasks: Add login\n".to_string());
    text.push_str("\n- [ ] 1 Write the failure-path scenarios\n");
    std::fs::write(&tasks, text).unwrap();
    ok(repo, &["ingest-plans"]);
    dir
}

const ATTEST: [&str; 12] = [
    "evidence",
    "add",
    "--task",
    "add-login#1",
    "--class",
    "test-run",
    "--ref",
    "npm test",
    "--role",
    "implementer",
    "--actor",
    "impl",
];

fn approve(repo: &Path, who: &str, words: &str) -> Output {
    run(
        repo,
        &["briefs", "approve", "--approver", who, "--note", words],
    )
}

fn status_text(repo: &Path) -> String {
    stdout(&run(repo, &["status"]))
}

/// A complete English PRD brief with flow steps `F1`, `F2`; `extra` is
/// appended (waivers, an approval line).
fn en_brief(extra: &str) -> String {
    format!(
        "# Add login\n\n\
## Intent\n\nAdd login\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n2. F2 The visitor submits a wrong password → sees an error → can retry.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n### F2 Failed submit\n\nFive failures lock the form for thirty seconds.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie.\n- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n\n{extra}"
    )
}

#[test]
fn a_scope_changed_mid_build_is_reapproved_before_its_scenarios_exist() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    assert!(approve(repo, "Ana", "Go.").status.success());
    for to in ["specced", "building"] {
        ok(repo, &["subjects", "move", "demo", "--to", to]);
    }
    let text = std::fs::read_to_string(brief_path(repo)).unwrap();
    std::fs::write(
        brief_path(repo),
        text.replace("thirty seconds", "sixty seconds"),
    )
    .unwrap();
    let check: Value =
        serde_json::from_slice(&run(repo, &["briefs", "check", "add-login", "--json"]).stdout)
            .unwrap();
    let rules: Vec<&str> = check["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["rule"].as_str())
        .collect();
    assert!(
        rules.contains(&"brief.flow-uncovered"),
        "building with no tagged scenario: {rules:?}"
    );

    let out = approve(repo, "Ana", "Sixty seconds, go.");
    assert!(
        out.status.success(),
        "coverage gates shipping, not approval: {}",
        stderr(&out)
    );
    assert!(!status_text(repo).contains("BRIEF_APPROVAL_STALE"));
}

#[test]
fn approving_binds_the_brief_and_any_later_edit_is_refused_until_reapproved() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let out = approve(repo, "Ana", "Go. Ship the failure flow too.");
    assert!(out.status.success(), "{}", stderr(&out));
    let brief = std::fs::read_to_string(brief_path(repo)).unwrap();
    let line = brief
        .lines()
        .find(|l| l.starts_with("Approved:"))
        .expect("the approval line is written");
    assert!(
        line.starts_with("Approved: Ana ")
            && line.contains(" — \"Go. Ship the failure flow too.\" (code tree ")
            && line.contains(") (brief sha256:"),
        "{line}"
    );
    assert!(
        canon_cli::brief::approval_tree(line).is_some(),
        "0.37: the approval records the code tree of the git repo: {line}"
    );
    assert_eq!(brief.matches("Approved:").count(), 1);
    assert!(
        repo.join(".canon/policy.approval.json").is_file(),
        "the policy approval is recorded in the same call"
    );
    let attest = run(repo, &ATTEST);
    assert!(attest.status.success(), "{}", stderr(&attest));
    let json: Value = serde_json::from_str(&stdout(&run(
        repo,
        &["briefs", "get", "add-login", "--json"],
    )))
    .unwrap();
    assert_eq!(
        (
            json["data"]["state"].as_str(),
            json["data"]["next"].as_array().unwrap().len()
        ),
        (Some("approved"), 0),
        "{json}"
    );

    // An edit outside the contract changes nothing.
    edit(repo, "# Add login", "# Sign in");
    assert_stands(repo);

    // One word changes: the approval no longer covers this text.
    std::fs::write(
        brief_path(repo),
        brief.replace("Social sign-in.", "Social sign-in, later."),
    )
    .unwrap();
    let status = status_text(repo);
    assert!(
        status.contains("BRIEF_APPROVAL_STALE")
            && status.contains("canon briefs approve add-login"),
        "{status}"
    );
    let attest = run(repo, &ATTEST);
    assert_eq!(attest.status.code(), Some(2), "{}", stderr(&attest));
    assert!(
        stderr(&attest).contains("BRIEF_APPROVAL_STALE")
            && stderr(&attest).contains("canon briefs approve add-login"),
        "{}",
        stderr(&attest)
    );
    let json: Value = serde_json::from_str(&stdout(&run(
        repo,
        &["briefs", "get", "add-login", "--json"],
    )))
    .unwrap();
    assert_eq!(
        (
            json["data"]["state"].as_str(),
            json["data"]["next"][0]["step"].as_str()
        ),
        (Some("changed-since-approval"), Some("approve")),
        "{json}"
    );

    // A new human answer re-approves; the old line is replaced, not stacked.
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "Fine with the later note",
        ],
    );
    let brief = std::fs::read_to_string(brief_path(repo)).unwrap();
    assert_eq!(brief.matches("Approved:").count(), 1, "{brief}");
    assert!(
        !status_text(repo).contains("BRIEF_APPROVAL_STALE"),
        "{}",
        status_text(repo)
    );
    ok(repo, &ATTEST);

    // One call approves each brief it names.
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-logout",
            "--subject",
            "demo",
            "--title",
            "Add logout",
        ],
    );
    let second = repo.join(".canon/changes/add-logout/brief.md");
    std::fs::write(&second, en_brief("").replace("# Add login", "# Add logout")).unwrap();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "add-login",
            "add-logout",
            "--approver",
            "Ana",
            "--note",
            "Go, both.",
        ],
    );
    for path in [brief_path(repo), second] {
        let brief = std::fs::read_to_string(path).unwrap();
        assert_eq!(brief.matches("Approved:").count(), 1, "{brief}");
        assert!(brief.contains("\"Go, both.\""), "{brief}");
    }
}

#[test]
fn the_same_approval_repeated_is_unchanged_and_a_different_one_is_written() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let approve_json = |note: &str| {
        let out = run(
            repo,
            &[
                "briefs",
                "approve",
                "--approver",
                "Ana",
                "--note",
                note,
                "--json",
            ],
        );
        assert!(out.status.success(), "{}", stderr(&out));
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let first = approve_json("Go.");
    assert!(
        first["data"].get("unchanged").is_none() && first["meta"].get("unchanged").is_none(),
        "{first}"
    );
    let (brief, approval) = (
        std::fs::read(brief_path(repo)).unwrap(),
        std::fs::read(repo.join(".canon/policy.approval.json")).unwrap(),
    );

    let again = approve_json("Go.");
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    assert!(
        again["meta"].get("unchanged").is_none(),
        "`unchanged` is a report member, not a flat `meta` one: {again}"
    );
    assert_eq!(
        std::fs::read(brief_path(repo)).unwrap(),
        brief,
        "the repeat leaves the brief alone"
    );
    assert_eq!(
        std::fs::read(repo.join(".canon/policy.approval.json")).unwrap(),
        approval,
        "and the policy approval"
    );

    let other = approve_json("Go, with a changed answer.");
    assert!(
        other["data"].get("unchanged").is_none() && other["meta"].get("unchanged").is_none(),
        "{other}"
    );
    assert_ne!(
        std::fs::read(brief_path(repo)).unwrap(),
        brief,
        "another answer is a new approval"
    );
}

#[test]
fn a_digestless_approval_stays_approved_with_a_reapprove_advisory() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    std::fs::write(
        brief_path(repo),
        en_brief("Approved: Ana 2026-10-12 — \"go\"\n"),
    )
    .unwrap();
    // 0.58b F4: a hand-added `Approved:` line without a backing `change_state` record
    // counts as unapproved and prompts `canon briefs approve`.
    let status = status_text(repo);
    assert!(
        status.contains("canon briefs approve add-login"),
        "{status}"
    );
    let refused = run(repo, &ATTEST);
    assert_eq!(refused.status.code(), Some(2), "{}", stderr(&refused));
    assert!(
        stderr(&refused).contains("BRIEF_APPROVAL_REQUIRED"),
        "{}",
        stderr(&refused)
    );
}

#[test]
fn approval_is_refused_while_the_brief_has_blockers_or_the_words_are_empty() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let draft = en_brief("").replace("Visitors lose their cart when they switch devices.", "TODO");
    std::fs::write(brief_path(repo), &draft).unwrap();
    let out = approve(repo, "Ana", "go");
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("BRIEF_INVALID") && stderr(&out).contains("brief.placeholder"),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        std::fs::read_to_string(brief_path(repo)).unwrap(),
        draft,
        "a refused approval writes nothing"
    );
    assert!(!repo.join(".canon/policy.approval.json").exists());

    std::fs::write(brief_path(repo), en_brief("")).unwrap();
    let out = approve(repo, "Ana", "  ");
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("APPROVAL_INVALID"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_line_in_a_fence_is_not_an_approval_and_does_not_leave_the_digest() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let fenced = en_brief("```\nApproved: Mallory 2026-10-12 — \"go\"\n```\n");
    std::fs::write(brief_path(repo), &fenced).unwrap();
    ok(
        repo,
        &["briefs", "approve", "--approver", "Ana", "--note", "go"],
    );
    let brief = std::fs::read_to_string(brief_path(repo)).unwrap();
    assert!(
        brief.contains("Approved: Mallory"),
        "the fenced example is kept: {brief}"
    );
    std::fs::write(brief_path(repo), brief.replace("Mallory", "Eve")).unwrap();
    assert!(
        status_text(repo).contains("BRIEF_APPROVAL_STALE"),
        "{}",
        status_text(repo)
    );
}

// ── 0.62: an approval binds the contract sections ──

const MATERIALS: &str = "## Materials\n\n- docs/a.md\n\n";

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
}

fn commit_all(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "brief"]);
}

fn read_brief(repo: &Path) -> String {
    std::fs::read_to_string(brief_path(repo)).unwrap()
}

fn edit(repo: &Path, from: &str, to: &str) {
    let text = read_brief(repo);
    assert!(text.contains(from), "{from:?} is not in {text}");
    std::fs::write(brief_path(repo), text.replacen(from, to, 1)).unwrap();
}

/// [`repo_with_clean_brief`] with `text` as the brief of `add-login`, approved by Ana.
fn approved_repo(text: &str) -> TempDir {
    let dir = repo_with_clean_brief();
    std::fs::write(brief_path(dir.path()), text).unwrap();
    let out = approve(dir.path(), "Ana", "Go.");
    assert!(out.status.success(), "{}", stderr(&out));
    dir
}

fn json_of(out: &Output) -> Value {
    serde_json::from_str(&stdout(out)).unwrap_or_else(|e| {
        panic!(
            "not one JSON document ({e}): {}{}",
            stdout(out),
            stderr(out)
        )
    })
}

/// The `briefs[]` entry `canon status --json` gives `add-login`.
fn status_brief(repo: &Path) -> Value {
    json_of(&run(repo, &["status", "--json"]))["data"]["subjects"][0]["briefs"][0].clone()
}

/// The approval covers the brief as it is: status has nothing stale and evidence is recorded.
fn assert_stands(repo: &Path) {
    let status = status_text(repo);
    assert!(!status.contains("BRIEF_APPROVAL_STALE"), "{status}");
    ok(repo, &ATTEST);
}

/// Evidence is refused, and the refusal and both forms of `canon status` name exactly `sections`.
fn assert_voided(repo: &Path, sections: &[&str]) {
    assert_refused_stale(&run(repo, &ATTEST), sections);
    assert_status_stale(repo, sections);
}

/// `out` is a refusal of the changed contract, naming `sections`.
fn assert_refused_stale(out: &Output, sections: &[&str]) {
    let named = sections.join(", ");
    assert_eq!(out.status.code(), Some(2), "{}", stderr(out));
    assert!(
        stderr(out).contains(&format!("(BRIEF_APPROVAL_STALE): {named}")),
        "{}",
        stderr(out)
    );
}

/// Both forms of `canon status` name exactly `sections`.
fn assert_status_stale(repo: &Path, sections: &[&str]) {
    let named = sections.join(", ");
    let status = status_text(repo);
    assert!(
        status.contains(&format!("(BRIEF_APPROVAL_STALE): {named}")),
        "{status}"
    );
    assert_eq!(
        status_brief(repo)["changedContract"],
        json!({ "kind": false, "sections": sections })
    );
}

/// The approval holds past an edit: evidence is recorded with a warning and a note that name exactly `sections`, and
/// `canon status` shows the brief as approved with the same sections.
fn assert_carried(repo: &Path, sections: &[&str]) {
    let named = sections.join(", ");
    let out = run(repo, &ATTEST);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(&format!(
            "(BRIEF_APPROVAL_STALE): {named}; the approval holds"
        )),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        carried_notes(repo),
        [json!({
            "code": "BRIEF_APPROVAL_STALE", "reason": named, "subject": "add-login"
        })]
    );
    assert_status_carried(repo, sections);
}

/// Both forms of `canon status` show the brief as approved and name exactly `sections`.
fn assert_status_carried(repo: &Path, sections: &[&str]) {
    let status = status_text(repo);
    assert!(
        status.contains(&format!(
            "(BRIEF_APPROVAL_STALE): {}; the approval holds",
            sections.join(", ")
        )),
        "{status}"
    );
    let brief = status_brief(repo);
    assert_eq!(brief["status"], "approved", "{brief}");
    assert_eq!(brief["enforced"], false, "{brief}");
    assert_eq!(
        brief["changedContract"],
        json!({ "kind": false, "sections": sections })
    );
}

/// The evidence records of `repo`.
fn evidence_records(repo: &Path) -> Vec<Value> {
    let mut out = records::records_below(&repo.join(".canon/ledger"));
    out.extend(records::records_below(&repo.join(".canon/archive")));
    out.retain(|record| record["kind"] == "evidence");
    out
}

/// What the evidence records of `repo` say they went past.
fn carried_notes(repo: &Path) -> Vec<Value> {
    evidence_records(repo)
        .iter()
        .flat_map(|record| record["approval_carried"].as_array().into_iter().flatten())
        .cloned()
        .collect()
}

/// The digest `canon briefs get --body` prints: its last line.
fn shown_digest(repo: &Path) -> String {
    let out = run(repo, &["briefs", "get", "add-login", "--body"]);
    assert!(out.status.success(), "{}", stderr(&out));
    stdout(&out)
        .lines()
        .last()
        .and_then(|line| line.strip_prefix("digest: "))
        .expect("the digest line")
        .to_string()
}

/// A planner records Ana's answer for the brief it showed her as `digest`.
fn relayed_approve(repo: &Path, digest: &str) -> Output {
    hermetic::canon()
        .args([
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Go again.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "issue:1",
            "--actor",
            "plan-1",
            "--digest",
            &format!("add-login={digest}"),
            "--json",
        ])
        .env("CANON_ROLE", "planner")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

/// Every `change_state` record file of the ledger, with its bytes.
fn change_states(repo: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(repo.join(".canon/ledger/kind=change_state"))
        .map_or_default(|entries| {
            entries
                .map(|entry| entry.unwrap().path())
                .map(|path| {
                    let bytes = std::fs::read(&path).unwrap();
                    (path, bytes)
                })
                .collect()
        });
    files.sort();
    files
}

/// Adds to `canon.yaml` a rule that requires the section `title` of a brief.
fn require_section(repo: &Path, title: &str) {
    let path = repo.join("canon.yaml");
    let mut yaml = std::fs::read_to_string(&path).unwrap();
    yaml.push_str(&format!(
        "\nbriefs:\n  require_refs:\n    conditional:\n      - id: extra\n        when_touches: [\"infra/**\"]\n        required_sections: [{title}]\n"
    ));
    std::fs::write(&path, yaml).unwrap();
}

/// brief.contract.01
#[test]
fn brief_contract_01_a_materials_edit_and_a_rewrap_keep_the_approval() {
    let dir = approved_repo(&en_brief(MATERIALS));
    let repo = dir.path();
    edit(repo, "docs/a.md", "docs/b.md, the new link");
    edit(
        repo,
        "The server issues the session.",
        "The server\nissues  the session.",
    );
    edit(repo, "# Add login", "# Sign in");
    assert_stands(repo);
}

/// brief.contract.26: `canon briefs get` still reads an approved brief as approved after a one-line edit in Materials.
#[test]
fn brief_contract_26_briefs_get_reads_approved_after_a_one_line_materials_edit() {
    let dir = approved_repo(&en_brief(MATERIALS));
    let repo = dir.path();
    edit(repo, "docs/a.md", "docs/b.md");
    let shown = json_of(&run(repo, &["briefs", "get", "add-login", "--json"]));
    assert_eq!(shown["data"]["state"], "approved", "{shown}");
}

/// brief.contract.02
#[test]
fn brief_contract_02_a_digest_shown_before_a_materials_edit_still_records_the_answer() {
    let dir = approved_repo(&en_brief(MATERIALS));
    let repo = dir.path();
    let shown = shown_digest(repo);
    edit(repo, "docs/a.md", "docs/b.md");
    let out = relayed_approve(repo, &shown);
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
}

/// brief.contract.03
#[test]
fn brief_contract_03_the_same_answer_after_a_materials_edit_writes_nothing() {
    let dir = approved_repo(&en_brief(MATERIALS));
    let repo = dir.path();
    edit(repo, "docs/a.md", "docs/b.md");
    let (brief, records) = (read_brief(repo), change_states(repo));
    let again = json_of(&run(
        repo,
        &[
            "briefs",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    ));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    assert_eq!(read_brief(repo), brief);
    assert_eq!(change_states(repo), records);
}

/// brief.contract.04
#[test]
fn brief_contract_04_a_changed_touches_list_stands_but_only_a_new_approval_records_it() {
    let dir = approved_repo(&format!(
        "---\ntouches: [deletion]\n---\n\n{}",
        en_brief("")
    ));
    let repo = dir.path();
    edit(repo, "touches: [deletion]", "touches: []");
    assert_stands(repo);
    let again = json_of(&run(
        repo,
        &[
            "briefs",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    ));
    assert!(again["data"].get("unchanged").is_none(), "{again}");
    let mut records: Vec<Value> = change_states(repo)
        .iter()
        .map(|(_, bytes)| serde_json::from_slice(bytes).unwrap())
        .collect();
    records.sort_by_key(|record| record["at"].as_str().unwrap().to_string());
    let touches: Vec<&Value> = records
        .iter()
        .map(|record| &record["brief_read"]["touches"])
        .collect();
    assert_eq!(touches, [&json!(["deletion"]), &json!([])]);
}

/// brief.contract.05
#[test]
fn brief_contract_05_a_changed_number_keeps_the_approval_and_is_named() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    edit(repo, "thirty seconds", "sixty seconds");
    assert_carried(repo, &["Step detail"]);
}

/// brief.contract.06
#[test]
fn brief_contract_06_reordered_flow_items_void_the_approval_and_are_named() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    let text = read_brief(repo);
    let line = |start: &str| text.lines().find(|l| l.starts_with(start)).unwrap();
    let (first, second) = (line("1. F1"), line("2. F2"));
    edit(
        repo,
        &format!("{first}\n{second}"),
        &format!("{second}\n{first}"),
    );
    assert_voided(repo, &["User flow"]);
}

/// brief.contract.07
#[test]
fn brief_contract_07_a_renamed_section_voids_the_approval_and_both_sections_are_named() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    edit(repo, "## Out of scope", "## Not doing");
    assert_voided(repo, &["Questions and assumptions", "Out of scope"]);
}

/// brief.contract.08
#[test]
fn brief_contract_08_ship_refuses_a_changed_scope_naming_the_section() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    for to in ["specced", "building", "verifying"] {
        ok(repo, &["subjects", "move", "demo", "--to", to]);
    }
    edit(repo, "Social sign-in.", "Social sign-in, later.");
    let out = run(repo, &["subjects", "move", "demo", "--to", "shipped"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("(BRIEF_APPROVAL_STALE): Out of scope"),
        "{}",
        stderr(&out)
    );
}

/// brief.contract.10
#[test]
fn brief_contract_10_a_changed_kind_voids_the_approval_and_is_named() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    let text = read_brief(repo);
    std::fs::write(brief_path(repo), format!("---\nkind: chore\n---\n\n{text}")).unwrap();
    let status = status_text(repo);
    assert!(
        status.contains("(BRIEF_APPROVAL_STALE): the kind"),
        "{status}"
    );
    assert_eq!(
        status_brief(repo)["changedContract"],
        json!({ "kind": true, "sections": [] })
    );
}

/// brief.contract.11
#[test]
fn brief_contract_11_restored_text_leaves_no_warning() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    let approved = read_brief(repo);
    edit(repo, "thirty seconds", "sixty seconds");
    assert_carried(repo, &["Step detail"]);
    std::fs::write(brief_path(repo), &approved).unwrap();
    assert_stands(repo);
    edit(repo, "Social sign-in.", "Social sign-in, later.");
    assert_voided(repo, &["Out of scope"]);
    std::fs::write(brief_path(repo), approved).unwrap();
    assert_stands(repo);
}

/// brief.contract.12: a brief with a `Source:` line points at an external plan, so its own `tasks.md` is no longer read
/// and `--task` names no task before any brief is judged. Status, which needs no task, is asked.
#[test]
fn brief_contract_12_a_source_line_added_in_a_section_is_contract_text() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    edit(
        repo,
        "## Acceptance\n\n",
        "## Acceptance\n\nSource: a later request\n\n",
    );
    assert_status_carried(repo, &["Acceptance"]);
}

/// brief.contract.13
#[test]
fn brief_contract_13_an_approved_line_typed_in_a_section_is_contract_text() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    edit(
        repo,
        "## Acceptance\n\n",
        "## Acceptance\n\nApproved: Bob said yes on the call\n\n",
    );
    assert_carried(repo, &["Acceptance"]);
}

/// brief.contract.14
#[test]
fn brief_contract_14_an_outdated_digest_is_refused_naming_no_section_and_writes_nothing() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    let shown = shown_digest(repo);
    edit(repo, "thirty seconds", "sixty seconds");
    let (brief, records) = (read_brief(repo), change_states(repo));
    let out = relayed_approve(repo, &shown);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let error = json_of(&out)["error"].clone();
    assert_eq!(error["code"], "RELAY_DIGEST_STALE", "{error}");
    assert!(!error.to_string().contains("Step detail"), "{error}");
    assert_eq!(read_brief(repo), brief);
    assert_eq!(change_states(repo), records);
}

/// brief.contract.15
#[test]
fn brief_contract_15_a_section_the_repository_requires_is_contract_and_is_named() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    require_section(repo, "Rollback");
    std::fs::write(
        brief_path(repo),
        en_brief("## Rollback\n\nRevert the release.\n\n"),
    )
    .unwrap();
    let out = approve(repo, "Ana", "Go.");
    assert!(out.status.success(), "{}", stderr(&out));
    edit(repo, "Revert the release.", "Keep the release.");
    assert_carried(repo, &["Rollback"]);
}

/// brief.contract.16
#[test]
fn brief_contract_16_a_requirement_added_after_the_approval_moves_nothing() {
    let dir = approved_repo(&en_brief("## Notes\n\nKeep it small.\n\n"));
    let repo = dir.path();
    require_section(repo, "Notes");
    assert_stands(repo);
}

// ── records of canon 0.61, which hold a digest of the whole file ──

/// brief.contract.17
#[test]
fn brief_contract_17_an_unchanged_061_approval_stands_without_history() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    support::seed_approval_of_061(repo, "add-login", &read_brief(repo), None);
    assert_stands(repo);
}

/// brief.contract.18
#[test]
fn brief_contract_18_a_061_approval_stands_through_a_materials_edit_and_is_not_rewritten() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    std::fs::write(brief_path(repo), en_brief(MATERIALS)).unwrap();
    commit_all(repo);
    support::seed_approval_of_061(repo, "add-login", &read_brief(repo), None);
    let records = change_states(repo);
    edit(repo, "docs/a.md", "docs/b.md");
    assert_stands(repo);
    assert_eq!(change_states(repo), records);
}

/// brief.contract.19
#[test]
fn brief_contract_19_a_contract_edit_keeps_a_061_approval_and_names_the_section() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    commit_all(repo);
    support::seed_approval_of_061(repo, "add-login", &read_brief(repo), None);
    edit(repo, "thirty seconds", "sixty seconds");
    assert_carried(repo, &["Step detail"]);
}

/// brief.contract.20
#[test]
fn brief_contract_20_a_061_approval_of_an_uncommitted_text_holds_and_says_it_is_unrecoverable() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    std::fs::write(brief_path(repo), en_brief(MATERIALS)).unwrap();
    support::seed_approval_of_061(repo, "add-login", &read_brief(repo), None);
    edit(repo, "docs/a.md", "docs/b.md");
    let recorded = run(repo, &ATTEST);
    assert!(recorded.status.success(), "{}", stderr(&recorded));
    assert!(
        stderr(&recorded).contains("BRIEF_APPROVAL_STALE")
            && stderr(&recorded).contains("the reviewed text cannot be recovered"),
        "{}",
        stderr(&recorded)
    );
    let brief = status_brief(repo);
    assert_eq!(brief["status"], "approved", "{brief}");
    assert!(brief.get("changedContract").is_none(), "{brief}");
    assert!(
        brief["unrecoverable"]
            .as_str()
            .is_some_and(|why| why.contains("fetch the history")),
        "{brief}"
    );
}

/// brief.contract.47 (failure path): a history git does not give is no text that was never there, so the approval is
/// asked again.
#[cfg(unix)]
#[test]
fn brief_contract_47_a_history_git_cannot_read_is_asked_again() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    commit_all(repo);
    support::seed_approval_of_061(repo, "add-login", &read_brief(repo), None);
    edit(repo, "thirty seconds", "sixty seconds");
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let shim = TempDir::new().unwrap();
    let git = shim.path().join("git");
    std::fs::write(
        &git,
        format!(
            "#!/bin/sh\ncase \" $* \" in *' log '*brief.md*) exit 128 ;; esac\nexec '{}' \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut dirs = vec![shim.path().to_path_buf()];
    dirs.extend(std::env::split_paths(&path));
    let out = hermetic::canon()
        .args(ATTEST)
        .current_dir(repo)
        .env("PATH", std::env::join_paths(dirs).unwrap())
        .output()
        .expect("spawn canon binary");
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("BRIEF_APPROVAL_STALE"),
        "{}",
        stderr(&out)
    );
}

/// brief.contract.48: a new approval of a brief whose approval held past an edit is recorded and covers the text.
#[test]
fn brief_contract_48_a_new_approval_covers_the_edited_text() {
    let dir = approved_repo(&en_brief(""));
    let repo = dir.path();
    edit(repo, "thirty seconds", "sixty seconds");
    assert_status_carried(repo, &["Step detail"]);
    let records = change_states(repo).len();
    let out = approve(repo, "Ana", "Go.");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(change_states(repo).len(), records + 1);
    assert_stands(repo);
    assert!(carried_notes(repo).is_empty());
}

/// brief.contract.49 (failure path): an answer an agent relayed is the person's own, so a changed scope is asked again.
#[test]
fn brief_contract_49_a_relayed_answer_is_a_persons_own() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let shown = shown_digest(repo);
    let out = relayed_approve(repo, &shown);
    assert!(out.status.success(), "{}", stderr(&out));
    edit(repo, "can retry", "waits a minute");
    assert_voided(repo, &["User flow"]);
}

/// brief.contract.21
#[test]
fn brief_contract_21_a_shallow_clone_names_the_fetch_and_stands_after_it() {
    let dir = repo_with_clean_brief();
    let origin = dir.path();
    std::fs::write(brief_path(origin), en_brief(MATERIALS)).unwrap();
    support::seed_approval_of_061(origin, "add-login", &read_brief(origin), None);
    commit_all(origin);
    edit(origin, "docs/a.md", "docs/b.md");
    commit_all(origin);

    let parent = TempDir::new().unwrap();
    let url = format!("file://{}", origin.display());
    git(
        parent.path(),
        &["clone", "-q", "--depth", "1", &url, "clone"],
    );
    let clone = parent.path().join("clone");
    let status = status_text(&clone);
    assert!(
        status.contains("shallow clone") && status.contains("git fetch --unshallow"),
        "{status}"
    );
    git(&clone, &["fetch", "-q", "--unshallow"]);
    let status = status_text(&clone);
    assert!(!status.contains("BRIEF_APPROVAL_STALE"), "{status}");
}

/// brief.contract.22
#[test]
fn brief_contract_22_repeating_a_standing_061_approval_writes_nothing() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    ok(repo, &["policy", "approve", "--approver", "Journey"]);
    let tree = canon_cli::git_rev::code_tree(repo, None).unwrap().tree;
    let body = en_brief("");
    let approved = format!(
        "{body}Approved: Journey 2026-10-12T00:00:00Z (approval) — \"go\" (code tree {tree}) (brief {})\n",
        support::whole_file_digest(&body)
    );
    std::fs::write(brief_path(repo), &approved).unwrap();
    support::seed_approval_of_061(repo, "add-login", &approved, Some(tree));
    let records = change_states(repo);
    let again = json_of(&run(
        repo,
        &[
            "briefs",
            "approve",
            "--approver",
            "Journey",
            "--note",
            "go",
            "--json",
        ],
    ));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    assert_eq!(read_brief(repo), approved);
    assert_eq!(change_states(repo), records);
}

/// brief.contract.25
#[test]
fn brief_contract_25_an_author_record_stands_until_the_contract_changes() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    std::fs::write(brief_path(repo), en_brief(MATERIALS)).unwrap();
    let recorded = || {
        let out = run(
            repo,
            &[
                "briefs",
                "attribute",
                "add-login",
                "--actor",
                "planner-1",
                "--session",
                "planner-session",
                "--json",
            ],
        );
        json_of(&out)["data"]["recorded"].clone()
    };
    assert_eq!(recorded(), true);
    edit(repo, "docs/a.md", "docs/b.md");
    assert_eq!(recorded(), false);
    edit(repo, "thirty seconds", "sixty seconds");
    assert_eq!(recorded(), true);
}

// ── what a record of 0.61 costs: the searches of the git history ──

/// A `git` ahead of the real one on `PATH` that notes what each history search and each plain walk is asked.
#[cfg(unix)]
struct Watch(TempDir);

#[cfg(unix)]
impl Watch {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new().unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let real = std::env::split_paths(&path)
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .unwrap();
        // A search is a `log` limited to briefs. Its range comes on stdin, which goes on to git unchanged.
        let script = format!(
            "#!/bin/sh\nnotes='{}'\ncase \" $* \" in\n  *' log '*brief.md*) echo >> \"$notes/searches\" ;;\n  *' --no-walk'*) ;;\n  *' rev-list --all '*) echo >> \"$notes/walks\" ;;\nesac\ncase \" $* \" in\n  *' for-each-ref '*|*' show-ref '*|*' --all '*) echo >> \"$notes/refs\" ;;\nesac\ncase \" $* \" in\n  *' ls-files -z ') [ -n \"$GIT_INDEX_FILE\" ] || echo >> \"$notes/lists\" ;;\nesac\ncase \" $* \" in\n  *' log '*--stdin*brief.md*) cat > \"$notes/range\"; exec '{real}' \"$@\" < \"$notes/range\" ;;\nesac\nexec '{real}' \"$@\"\n",
            dir.path().display(),
            real = real.display()
        );
        let shim = dir.path().join("git");
        std::fs::write(&shim, script).unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self(dir)
    }

    fn run(&self, repo: &Path, args: &[&str]) -> Output {
        for notes in ["searches", "walks", "refs", "range", "lists"] {
            let _ = std::fs::remove_file(self.0.path().join(notes));
        }
        let path = std::env::var_os("PATH").unwrap();
        let mut dirs = vec![self.0.path().to_path_buf()];
        dirs.extend(std::env::split_paths(&path));
        hermetic::canon()
            .args(args)
            .current_dir(repo)
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .output()
            .expect("spawn canon binary")
    }

    fn noted(&self, notes: &str) -> usize {
        std::fs::read_to_string(self.0.path().join(notes))
            .map_or_default(|text| text.lines().count())
    }

    /// The briefs of `canon status` in `repo`, by change.
    fn briefs(&self, repo: &Path) -> std::collections::BTreeMap<String, Value> {
        let status = json_of(&self.run(repo, &["status", "--json"]));
        status["data"]["subjects"][0]["briefs"]
            .as_array()
            .unwrap_or_else(|| panic!("{status}"))
            .iter()
            .map(|brief| (brief["change"].as_str().unwrap().to_string(), brief.clone()))
            .collect()
    }

    /// The one brief of `canon status`, and how many searches it took.
    fn brief(&self, repo: &Path) -> (Value, usize) {
        let brief = self.briefs(repo)["add-login"].clone();
        (brief, self.noted("searches"))
    }

    /// How many commits the last search went through.
    fn commits_searched(&self, repo: &Path) -> usize {
        let range = std::fs::File::open(self.0.path().join("range")).unwrap();
        let out = Command::new("git")
            .args(["rev-list", "--count", "--stdin"])
            .current_dir(repo)
            .stdin(range)
            .output()
            .expect("spawn git");
        stdout(&out).trim().parse().unwrap()
    }
}

/// The copies of what a search listed, in the git directory of `repo`.
#[cfg(unix)]
fn kept_histories(repo: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(repo.join(".git"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("canon-brief-history")
        })
        .collect()
}

/// A repository whose approval of 0.61 read a text only the branch `draft` holds: `main` has the brief with later Materials.
/// Gives the commit of `draft` too.
#[cfg(unix)]
fn repo_approved_on_a_branch() -> (TempDir, String) {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    std::fs::write(brief_path(repo), en_brief("")).unwrap();
    commit_all(repo);
    git(repo, &["switch", "-q", "-c", "draft"]);
    std::fs::write(brief_path(repo), en_brief(MATERIALS)).unwrap();
    commit_all(repo);
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("spawn git");
    git(repo, &["switch", "-q", "main"]);
    support::seed_approval_of_061(repo, "add-login", &en_brief(MATERIALS), None);
    std::fs::write(
        brief_path(repo),
        en_brief(&MATERIALS.replace("docs/a.md", "docs/b.md")),
    )
    .unwrap();
    commit_all(repo);
    (dir, stdout(&head).trim().to_string())
}

/// A batch runs its items in one process (#374), and each asks the history as it is then: a branch that goes between two
/// items takes the text only it holds with it, and the second item's record says so (the approval holds, 0.62.2).
#[cfg(unix)]
#[test]
fn an_item_of_a_batch_asks_the_history_as_it_is_then() {
    let (dir, _) = repo_approved_on_a_branch();
    let repo = dir.path();
    let notes = TempDir::new().unwrap();
    // The actor tells the records of the two items apart.
    let item = |actor: &str| json!({"task": "add-login#1", "class": "test-run", "ref": actor, "role": "implementer", "actor": actor});
    let out = hermetic::canon()
        .args(["evidence", "add", "--json", "--input"])
        .arg(json!([item("first"), item("second")]).to_string())
        .current_dir(repo)
        .env(
            "CANON_TEST_BATCH_ITEM",
            r#"if [ -e "$MARK" ]; then git branch -q -D draft; else : > "$MARK"; fi"#,
        )
        .env("MARK", notes.path().join("mark"))
        .output()
        .expect("spawn canon binary");
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    let items = &body["data"]["items"];
    assert_eq!(items[0]["status"], "written", "{body}");
    assert_eq!(items[1]["status"], "written", "{body}");
    let carried: Vec<Value> = evidence_records(repo)
        .into_iter()
        .filter(|record| record["approval_carried"].is_array())
        .collect();
    assert!(!carried.is_empty(), "{body}");
    for record in carried {
        assert_eq!(record["actor"]["agent_id"], "second", "{record}");
        assert!(
            record["approval_carried"][0]["reason"]
                .as_str()
                .is_some_and(|why| why.contains("cannot be recovered")),
            "{record}"
        );
    }
}

/// #401: `canon status` searched the whole history once for each brief edited after its approval of 0.61.
#[cfg(unix)]
#[test]
fn many_edited_briefs_of_061_take_one_search_and_a_later_command_of_any_worktree_none() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let changes = ["add-login", "add-logout", "add-reset", "add-token"];
    for change in changes {
        if change != "add-login" {
            ok(
                repo,
                &[
                    "changes",
                    "create",
                    "--actor",
                    "test-author",
                    "--session",
                    "test-author-session",
                    "--id",
                    change,
                    "--subject",
                    "demo",
                    "--title",
                    "Add it",
                ],
            );
        }
        let brief = repo.join(format!(".canon/changes/{change}/brief.md"));
        std::fs::write(&brief, en_brief(MATERIALS)).unwrap();
        support::seed_approval_of_061(repo, change, &en_brief(MATERIALS), None);
    }
    commit_all(repo);
    let watch = Watch::new();
    assert_eq!(watch.briefs(repo).len(), changes.len());
    assert_eq!(watch.noted("searches"), 0, "no brief was edited");
    assert!(kept_histories(repo).is_empty());

    for change in changes {
        let brief = repo.join(format!(".canon/changes/{change}/brief.md"));
        let edited = if change == "add-token" {
            en_brief(MATERIALS).replace("thirty seconds", "sixty seconds")
        } else {
            en_brief("")
        };
        std::fs::write(&brief, edited).unwrap();
    }
    let first = watch.briefs(repo);
    assert_eq!(watch.noted("searches"), 1);
    for change in ["add-login", "add-logout", "add-reset"] {
        assert_eq!(first[change]["status"], "approved", "{}", first[change]);
    }
    let changed = &first["add-token"];
    assert_eq!(
        (&changed["status"], &changed["changedContract"]["sections"]),
        (&json!("approved"), &json!(["Step detail"])),
        "{changed}"
    );

    assert_eq!(watch.briefs(repo), first);
    assert_eq!(watch.noted("searches"), 0, "the copy answers");
    let attested = watch.run(repo, &ATTEST);
    assert!(attested.status.success(), "{}", stderr(&attested));
    assert_eq!(watch.noted("searches"), 0, "for every command");

    commit_all(repo);
    let parent = TempDir::new().unwrap();
    let other = parent.path().join("other");
    git(
        repo,
        &["worktree", "add", "-q", "--detach", other.to_str().unwrap()],
    );
    assert_eq!(watch.briefs(&other), first);
    assert_eq!(watch.commits_searched(&other), 1, "only the new commit");
    assert_eq!(watch.briefs(repo), first);
    assert_eq!(watch.noted("searches"), 0, "the copy is shared");
}

/// #398 point 7: a replace ref and `info/grafts` give a commit other parents, so the kept list is made again when
/// either changes; and a command that finds them unchanged asks no more of the refs than the one listing of the tips.
#[cfg(unix)]
#[test]
fn a_replace_ref_or_a_graft_added_or_removed_searches_the_history_again() {
    let (dir, approved) = repo_approved_on_a_branch();
    let repo = dir.path();
    let rev = |name: &str| {
        let out = Command::new("git")
            .args(["rev-parse", name])
            .current_dir(repo)
            .output()
            .expect("spawn git");
        stdout(&out).trim().to_string()
    };
    git(repo, &["switch", "-q", "draft"]);
    std::fs::write(brief_path(repo), en_brief("")).unwrap();
    commit_all(repo);
    let tip = rev("HEAD");
    git(repo, &["switch", "-q", "main"]);
    let base = rev("HEAD");
    assert_ne!(tip, approved);
    let watch = Watch::new();
    // Whether the command could not find the approved text; the approval holds either way (0.62.2).
    let lost = |searches: usize| {
        let (brief, searched) = watch.brief(repo);
        assert_eq!(searched, searches, "{brief}");
        assert_eq!(brief["status"], "approved", "{brief}");
        brief["unrecoverable"].is_string()
    };

    // The tip of `draft` is given `main` as its parent: no ref reaches the approved text.
    git(repo, &["replace", "--graft", &tip, &base]);
    assert!(lost(1));
    git(repo, &["replace", "-d", &tip]);
    assert!(!lost(1));

    // Nothing changed: no search, and of the refs only the listing of the tips.
    assert!(!lost(0));
    assert_eq!((watch.noted("walks"), watch.noted("refs")), (0, 1));

    let grafts = repo.join(".git/info/grafts");
    std::fs::create_dir_all(grafts.parent().unwrap()).unwrap();
    std::fs::write(&grafts, format!("{tip} {base}\n")).unwrap();
    assert!(lost(1));
    std::fs::remove_file(&grafts).unwrap();
    assert!(!lost(1));
}

#[cfg(unix)]
#[test]
fn a_061_approval_stands_on_a_text_that_only_another_branch_holds() {
    let (dir, _) = repo_approved_on_a_branch();
    let repo = dir.path();
    let watch = Watch::new();
    let (brief, searches) = watch.brief(repo);
    assert_eq!((&brief["status"], searches), (&json!("approved"), 1));
    assert_eq!(watch.brief(repo), (brief, 0));
}

#[cfg(unix)]
#[test]
fn a_fetch_that_brings_the_text_of_a_061_approval_is_all_the_next_command_searches() {
    let (dir, _) = repo_approved_on_a_branch();
    let origin = dir.path();
    let parent = TempDir::new().unwrap();
    git(
        parent.path(),
        &[
            "clone",
            "-q",
            "--single-branch",
            origin.to_str().unwrap(),
            "clone",
        ],
    );
    let clone = parent.path().join("clone");
    let watch = Watch::new();
    let (missed, searches) = watch.brief(&clone);
    assert_eq!((&missed["status"], searches), (&json!("approved"), 1));
    assert!(missed["unrecoverable"].is_string(), "{missed}");
    assert_eq!(watch.brief(&clone), (missed, 0), "a miss is kept too");

    git(
        &clone,
        &["fetch", "-q", "origin", "draft:refs/remotes/origin/draft"],
    );
    let (brief, searches) = watch.brief(&clone);
    assert_eq!((&brief["status"], searches), (&json!("approved"), 1));
    assert!(brief["unrecoverable"].is_null(), "{brief}");
    assert_eq!(watch.commits_searched(&clone), 1);
}

/// A squash merge deletes the branch that held the text. No ref holds it then, whatever an earlier command found.
#[cfg(unix)]
#[test]
fn a_deleted_branch_takes_the_text_of_a_061_approval_with_it_and_brings_it_back() {
    let (dir, draft) = repo_approved_on_a_branch();
    let repo = dir.path();
    let watch = Watch::new();
    assert_eq!(watch.brief(repo).0["status"], "approved");

    git(repo, &["branch", "-q", "-D", "draft"]);
    let (gone, searches) = watch.brief(repo);
    assert!(gone["unrecoverable"].is_string(), "{gone}");
    assert_eq!((searches, watch.noted("walks")), (0, 1));

    git(repo, &["branch", "draft", &draft]);
    let (back, searches) = watch.brief(repo);
    assert_eq!((&back["status"], searches), (&json!("approved"), 1));
    assert_eq!(watch.commits_searched(repo), 1);

    // The kept copy names a commit that git no longer has.
    git(repo, &["branch", "-q", "-D", "draft"]);
    git(repo, &["reflog", "expire", "--expire=now", "--all"]);
    git(repo, &["gc", "-q", "--prune=now"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "next"]);
    let (pruned, searches) = watch.brief(repo);
    assert_eq!((pruned, searches), (gone, 1));
    assert_eq!(watch.commits_searched(repo), 1);
}

#[cfg(unix)]
#[test]
fn a_damaged_missing_or_unwritable_copy_of_the_history_changes_no_answer() {
    use std::os::unix::fs::PermissionsExt as _;
    let (dir, _) = repo_approved_on_a_branch();
    let repo = dir.path();
    let watch = Watch::new();
    let (brief, _) = watch.brief(repo);
    assert_eq!(brief["status"], "approved");
    let copies = kept_histories(repo);
    let [copy] = copies.as_slice() else {
        panic!("{copies:?}");
    };
    let whole = std::fs::read(copy).unwrap();
    // One digit of a blob id: still a copy that parses.
    let mut flipped = whole.clone();
    let at = String::from_utf8_lossy(&whole)
        .find("[\"add-login\",\"")
        .unwrap()
        + 14;
    flipped[at] = if whole[at] == b'0' { b'1' } else { b'0' };
    for damaged in [&b""[..], &whole[..whole.len() / 2], &flipped] {
        std::fs::write(copy, damaged).unwrap();
        assert_eq!(watch.brief(repo), (brief.clone(), 1));
        assert_eq!(std::fs::read(copy).unwrap(), whole, "written again");
    }
    std::fs::remove_file(copy).unwrap();
    let git_dir = repo.join(".git");
    std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let unwritable = watch.brief(repo);
    std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(unwritable, (brief, 1));
}

#[cfg(unix)]
#[test]
fn a_061_approval_of_an_archived_change_is_judged_by_the_text_it_had_before_the_archive() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    std::fs::write(brief_path(repo), en_brief(MATERIALS)).unwrap();
    support::seed_approval_of_061(repo, "add-login", &en_brief(MATERIALS), None);
    commit_all(repo);
    let archive = repo.join(".canon/changes/archive");
    std::fs::create_dir_all(&archive).unwrap();
    std::fs::rename(
        repo.join(".canon/changes/add-login"),
        archive.join("add-login"),
    )
    .unwrap();
    std::fs::write(archive.join("add-login/brief.md"), en_brief("")).unwrap();
    commit_all(repo);
    let watch = Watch::new();
    let (brief, searches) = watch.brief(repo);
    assert_eq!(
        (&brief["status"], &brief["brief"], searches),
        (
            &json!("approved"),
            &json!(".canon/changes/archive/add-login/brief.md"),
            1
        )
    );
    assert_eq!(watch.brief(repo), (brief, 0));
}

/// [`en_brief`] with a section only a `canon.yaml` that requires it makes a part of its own; without, it is text of
/// `Out of scope`.
#[cfg(unix)]
fn brief_with_rollback(step: &str) -> String {
    en_brief(&format!("## Rollback\n\n{step}\n\n"))
}

/// A clone of `origin`'s `main` alone, whose approval of 0.61 read `approved`. `main` once required the section Rollback
/// (`main~1`) and no longer does; its brief changed that section since.
#[cfg(unix)]
fn clone_of_main_after(origin: &Path, approved: &str) -> (TempDir, std::path::PathBuf) {
    require_section(origin, "Rollback");
    commit_all(origin);
    git(origin, &["checkout", "-q", "HEAD~1", "--", "canon.yaml"]);
    support::seed_approval_of_061(origin, "add-login", approved, None);
    std::fs::write(brief_path(origin), brief_with_rollback("Keep the release.")).unwrap();
    commit_all(origin);
    let parent = TempDir::new().unwrap();
    git(
        parent.path(),
        &[
            "clone",
            "-q",
            "--single-branch",
            origin.to_str().unwrap(),
            "clone",
        ],
    );
    let clone = parent.path().join("clone");
    (parent, clone)
}

#[cfg(unix)]
const FETCH_DRAFT: [&str; 4] = ["fetch", "-q", "origin", "+draft:refs/remotes/origin/draft"];

/// The sections `canon.yaml` required in the newest commit that lists the text name what changed, and that commit is the
/// merge: whether it holds a text of its own or the one of its first parent.
#[cfg(unix)]
#[test]
fn a_fetched_merge_judges_a_061_approval_by_the_sections_required_in_the_merge() {
    for resolved in [None, Some("Revert the release by hand.")] {
        let dir = repo_with_clean_brief();
        let origin = dir.path();
        commit_all(origin);
        let drafted = brief_with_rollback("Revert the release.");
        git(origin, &["switch", "-q", "-c", "draft"]);
        std::fs::write(brief_path(origin), &drafted).unwrap();
        commit_all(origin);
        git(origin, &["switch", "-q", "main"]);
        let approved = resolved.map_or(drafted, brief_with_rollback);
        let (_parent, clone) = clone_of_main_after(origin, &approved);
        let watch = Watch::new();
        assert!(watch.brief(&clone).0["unrecoverable"].is_string());

        git(origin, &["switch", "-q", "draft"]);
        git(origin, &["merge", "-q", "--no-ff", "--no-commit", "main~1"]);
        std::fs::write(brief_path(origin), &approved).unwrap();
        commit_all(origin);
        git(&clone, &FETCH_DRAFT);
        let (brief, searches) = watch.brief(&clone);
        assert_eq!(
            (&brief["changedContract"]["sections"], searches),
            (&json!(["Rollback"]), 1),
            "{resolved:?}: {brief}"
        );
    }
}

/// Two commits hold a text of the approved digest, which leaves out the `Approved:` line. The later one in the history
/// counts, though its clock was behind and a fetch brought it after the other was kept.
#[cfg(unix)]
#[test]
fn the_newest_commit_of_a_061_approval_is_the_one_history_lists_first_whatever_its_clock_said() {
    let dir = repo_with_clean_brief();
    let origin = dir.path();
    let approved = brief_with_rollback("Revert the release.");
    commit_all(origin);
    git(origin, &["switch", "-q", "-c", "draft"]);
    std::fs::write(brief_path(origin), &approved).unwrap();
    commit_all(origin);
    git(origin, &["switch", "-q", "main"]);
    let (_parent, clone) = clone_of_main_after(origin, &approved);
    git(&clone, &FETCH_DRAFT);
    let watch = Watch::new();
    let (brief, _) = watch.brief(&clone);
    assert_eq!(
        brief["changedContract"]["sections"],
        json!(["Out of scope"]),
        "{brief}"
    );

    git(origin, &["switch", "-q", "draft"]);
    require_section(origin, "Rollback");
    std::fs::write(
        brief_path(origin),
        format!("{approved}Approved: Ana 2026-10-12 — \"go\"\n"),
    )
    .unwrap();
    git(origin, &["add", "-A"]);
    let out = Command::new("git")
        .args(["commit", "-q", "-m", "a clock behind"])
        .env("GIT_COMMITTER_DATE", "2001-01-01T00:00:00Z")
        .current_dir(origin)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "{}", stderr(&out));
    git(&clone, &FETCH_DRAFT);
    let (brief, searches) = watch.brief(&clone);
    assert_eq!(
        (&brief["changedContract"]["sections"], searches),
        (&json!(["Rollback"]), 1),
        "{brief}"
    );
}

// ── a design path that matches no tracked file (#402) ──

#[cfg(unix)]
#[test]
fn a_call_approving_several_briefs_lists_the_files_once_and_says_each_path_once() {
    let dir = repo_with_clean_brief();
    let repo = dir.path();
    let config = repo.join("canon.yaml");
    let mut yaml = std::fs::read_to_string(&config).unwrap();
    yaml.push_str("\nbriefs:\n  require_refs:\n    design:\n      paths: [\"docs/design/*.md\", \"specs/**/*.md\"]\n");
    std::fs::write(&config, yaml).unwrap();
    std::fs::create_dir_all(repo.join("docs/design")).unwrap();
    std::fs::write(repo.join("docs/design/x.md"), "# Design\n").unwrap();
    for change in ["add-logout", "add-reset"] {
        ok(
            repo,
            &[
                "changes",
                "create",
                "--actor",
                "test-author",
                "--session",
                "test-author-session",
                "--id",
                change,
                "--subject",
                "demo",
                "--title",
                "Add it",
            ],
        );
    }
    let changes = ["add-login", "add-logout", "add-reset"];
    for change in changes {
        std::fs::write(
            repo.join(format!(".canon/changes/{change}/brief.md")),
            en_brief("## Materials\n\n- [design](docs/design/x.md)\n\n"),
        )
        .unwrap();
    }
    commit_all(repo);
    let watch = Watch::new();
    let out = watch.run(
        repo,
        &[
            "briefs",
            "approve",
            changes[0],
            changes[1],
            changes[2],
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(watch.noted("lists"), 1);
    let said = stderr(&out);
    assert_eq!(
        said.matches("matches the design path `specs/**/*.md`")
            .count(),
        1,
        "{said}"
    );
    assert!(!said.contains("`docs/design/*.md`"), "{said}");
}
