//! The dashboard's briefs page endpoints and the server around them (0.25
//! D2/D3, #102 #103), against the actually-built `canon` binary: a real
//! server on a real port, a throwaway repo with real briefs, raw HTTP.
//!
//! The binary of a test build embeds no app, so every repo here is
//! "canon's own checkout" by the development override: a
//! `packages/dashboard/package.json` naming `@canon-dev/dashboard` and a
//! `dist/` with a page in it. The embedded table itself is unit-tested in
//! `src/dashboard.rs`; `duckdb` is taken off `PATH` so the snapshot cannot
//! be generated, which is the case for a consumer without it.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn ok(repo: &Path, args: &[&str]) {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A complete English PRD brief with flow steps `F1`, `F2` (no blockers).
fn clean_brief(title: &str) -> String {
    format!(
        "# {title}\n\n\
## Intent\n\n{title}\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n2. F2 The visitor submits a wrong password → sees an error → can retry.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n### F2 Failed submit\n\nFive failures lock the form for thirty seconds.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie.\n- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
    )
}

/// The policy approval as it is on disk (the setup's own approval of `settled` wrote one).
fn policy_approval(repo: &Path) -> Option<Vec<u8>> {
    std::fs::read(repo.join(".canon/policy.approval.json")).ok()
}

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(".canon/changes").join(change).join("brief.md")
}

/// A repo that looks like canon's checkout to the dashboard, with subject
/// `demo` and these changes: `ready` (a clean brief), `blocked` (the
/// scaffold's brief, which still has placeholders) and `settled` (approved
/// already); `archived` sits in the changes archive, unapproved.
fn repo_with_briefs() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    for change in ["ready", "blocked", "settled"] {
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
                change,
            ],
        );
    }
    std::fs::write(brief_path(repo, "ready"), clean_brief("Ready change")).unwrap();
    std::fs::write(brief_path(repo, "settled"), clean_brief("Settled change")).unwrap();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "settled",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    let archived = repo.join(".canon/changes/archive/archived");
    std::fs::create_dir_all(&archived).unwrap();
    std::fs::write(archived.join("brief.md"), clean_brief("Archived change")).unwrap();

    let package = repo.join("packages/dashboard");
    std::fs::create_dir_all(package.join("dist")).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@canon-dev/dashboard"}"#,
    )
    .unwrap();
    for page in ["index.html", "briefs.html"] {
        std::fs::write(
            package.join("dist").join(page),
            format!("<html>canon dashboard {page}</html>"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(package.join("dist/snapshot")).unwrap();
    std::fs::write(
        package.join("dist/snapshot/manifest.json"),
        r#"{"demo":true}"#,
    )
    .unwrap();
    dir
}

/// A live `canon dashboard` and the port it bound; killed on drop.
struct Live {
    child: Child,
    port: u16,
    startup: Value,
    /// Everything the server wrote to stderr.
    stderr: PathBuf,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts `canon dashboard --port 0 --json` with no `duckdb` on `PATH` and
/// waits for its one JSON document on stdout.
fn serve(repo: &Path) -> Live {
    serve_with(repo, false)
}

/// [`serve`], with `git` (and nothing else) on the server's `PATH` when `git` is set: an approval from the page
/// computes the code tree it records with it (0.37).
fn serve_with(repo: &Path, git: bool) -> Live {
    let no_tools = repo.join("no-tools");
    std::fs::create_dir_all(&no_tools).unwrap();
    if git {
        let found = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join("git"))
            .find(|path| path.is_file())
            .expect("git on PATH");
        std::os::unix::fs::symlink(found, no_tools.join("git")).unwrap();
    }
    let stderr = repo.join("dashboard.stderr");
    let mut child = hermetic::canon()
        .args(["dashboard", "--port", "0", "--json"])
        .current_dir(repo)
        .env("PATH", &no_tools)
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&stderr).unwrap())
        .spawn()
        .expect("spawn canon dashboard");
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .expect("the startup document");
    let startup: Value =
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("startup document {line:?}: {e}"));
    let url = startup["data"]["url"]
        .as_str()
        .expect("data.url")
        .to_string();
    let port = url
        .trim_start_matches("http://127.0.0.1:")
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    Live {
        child,
        port,
        startup,
        stderr,
    }
}

struct Reply {
    code: u16,
    head: String,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("body {:?}: {e}", self.body))
    }
}

/// One raw HTTP/1.1 request; `headers` are sent as given.
fn http(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read the response");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a header/body separator");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .expect("a status code");
    Reply {
        code,
        head,
        body: String::from_utf8_lossy(&raw[split + 4..]).into_owned(),
    }
}

fn get(live: &Live, path: &str) -> Reply {
    http(
        live.port,
        "GET",
        path,
        &[("Host", format!("127.0.0.1:{}", live.port))],
        b"",
    )
}

/// The headers of a well-formed approval from the page.
fn page_headers(port: u16, length: usize) -> Vec<(&'static str, String)> {
    vec![
        ("Host", format!("127.0.0.1:{port}")),
        ("Origin", format!("http://127.0.0.1:{port}")),
        ("Content-Type", "application/json".to_string()),
        ("Content-Length", length.to_string()),
    ]
}

fn post_approval(live: &Live, request: &Value) -> Reply {
    let body = request.to_string();
    http(
        live.port,
        "POST",
        "/api/briefs/approve",
        &page_headers(live.port, body.len()),
        body.as_bytes(),
    )
}

fn brief_of(live: &Live, change: &str) -> Value {
    let list = get(live, "/api/briefs").json();
    list["data"]["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["changeId"] == change)
        .unwrap_or_else(|| panic!("no pending brief `{change}` in {list}"))
        .clone()
}

fn approval_request(live: &Live, change: &str) -> Value {
    json!({ "changeId": change, "by": "Ana", "note": "Ship it.", "sha256": brief_of(live, change)["sha256"] })
}

/// Copies a directory tree (the repo twin for the CLI comparison).
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// `text` with the approval time (RFC 3339, to the second) blanked out.
fn without_timestamp(text: &str) -> String {
    text.split(' ')
        .map(|w| {
            if w.len() == 20 && w.ends_with('Z') && w.as_bytes()[10] == b'T' {
                "<when>"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// report.dashboard.05: the list names only live, unapproved briefs.
#[test]
fn report_dashboard_05_lists_only_live_unapproved_briefs_with_sections_and_findings() {
    let dir = repo_with_briefs();
    for change in ["korean", "oldheading"] {
        ok(
            dir.path(),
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
                change,
            ],
        );
    }
    std::fs::write(
        brief_path(dir.path(), "korean"),
        clean_brief("Korean change")
            .replace("The visitor sees the form", "방문자는 입력란을 본다")
            .replace("Visitors lose their cart", "방문자는 장바구니를 잃는다"),
    )
    .unwrap();
    std::fs::write(
        brief_path(dir.path(), "oldheading"),
        clean_brief("Old heading change").replace("## User flow", "## 사용자 흐름"),
    )
    .unwrap();
    let live = serve(dir.path());
    let list = get(&live, "/api/briefs");
    assert_eq!(list.code, 200);
    let list = list.json();
    let ids: Vec<&str> = list["data"]["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["changeId"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["blocked", "korean", "oldheading", "ready"],
        "settled is approved and archived is not live: {list}"
    );

    // A Korean-prose brief reads the same as the English one: the sections are found by their English headings.
    let section_keys = |brief: &Value| -> Vec<String> {
        brief["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["key"].as_str().unwrap().to_string())
            .collect()
    };
    let korean = brief_of(&live, "korean");
    assert_eq!(
        section_keys(&korean),
        section_keys(&brief_of(&live, "ready")),
        "{korean}"
    );
    let korean_flow = korean["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "flow")
        .unwrap();
    assert_eq!(
        korean_flow["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["F1", "F2"]
    );
    assert!(
        korean_flow["steps"][0]["text"]
            .as_str()
            .unwrap()
            .contains("방문자는 입력란을 본다"),
        "{korean}"
    );
    assert_eq!(korean["approvable"], true, "{korean}");
    // A shipped Korean heading is flagged old-format and blocks approval.
    let old = brief_of(&live, "oldheading");
    assert!(
        old["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "brief.old-format" && f["blocksApproval"] == true),
        "{old}"
    );
    assert_eq!(old["approvable"], false, "{old}");

    let ready = brief_of(&live, "ready");
    let on_disk = std::fs::read(brief_path(dir.path(), "ready")).unwrap();
    assert_eq!(
        ready["text"].as_str().unwrap().as_bytes(),
        on_disk.as_slice()
    );
    let digest = canon_cli::brief_bind::bind(dir.path(), std::str::from_utf8(&on_disk).unwrap())
        .unwrap()
        .0;
    assert_eq!(
        ready["sha256"],
        digest.strip_prefix("sha256:").unwrap(),
        "the digest is of the brief's contract"
    );
    assert_eq!(ready["subjects"], json!(["demo"]));
    assert_eq!(ready["brief"], ".canon/changes/ready/brief.md");
    assert_eq!(ready["approvable"], true);
    let sections = ready["sections"].as_array().unwrap();
    let keys: Vec<&str> = sections
        .iter()
        .map(|s| s["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "intent",
            "outcome",
            "flow",
            "detail",
            "acceptance",
            "questions",
            "out-of-scope"
        ]
    );
    let flow = sections.iter().find(|s| s["key"] == "flow").unwrap();
    let steps: Vec<&str> = flow["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(steps, ["F1", "F2"]);
    assert_eq!(flow["heading"], "User flow");
    assert!(
        flow["steps"][1]["text"]
            .as_str()
            .unwrap()
            .starts_with("F2 The visitor submits a wrong password")
    );
    let advisories: Vec<&Value> = ready["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["level"] == "error")
        .collect();
    assert!(advisories.is_empty(), "{ready}");

    let blocked = brief_of(&live, "blocked");
    assert_eq!(blocked["approvable"], false);
    let finding = blocked["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["level"] == "error" && f["blocksApproval"] == true)
        .expect("a blocker that blocks approval");
    assert!(
        finding["rule"].as_str().unwrap().starts_with("brief."),
        "{finding}"
    );
    assert!(finding["line"].as_u64().unwrap() >= 1 && finding["message"].is_string());
    assert!(blocked["counts"]["blockers"].as_u64().unwrap() >= 1);
}

/// report.dashboard.11: the list carries each brief's advisory findings (rule
/// id, line, matched text) and the language source, and a brief that has only
/// advisories stays approvable. The grouping by rule and the badge are the
/// page's own (`packages/dashboard`).
#[test]
fn report_dashboard_11_lists_the_advisory_findings_of_a_brief_without_blockers() {
    let dir = repo_with_briefs();
    let text = clean_brief("Ready change").replace(" ==**F2 covers the failure path.**==", "");
    let lines: Vec<&str> = text.lines().collect();
    // The key-sentence finding sits on the first body line of the acceptance section.
    let heading = lines
        .iter()
        .position(|l| l.starts_with("## Acceptance"))
        .unwrap();
    let acceptance_line = (heading + 1..lines.len())
        .find(|&i| !lines[i].trim().is_empty())
        .unwrap()
        + 1;
    std::fs::write(brief_path(dir.path(), "ready"), &text).unwrap();
    let live = serve(dir.path());

    let ready = brief_of(&live, "ready");
    assert_eq!(ready["approvable"], true, "{ready}");
    assert_eq!(ready["languageSource"], "detected", "{ready}");
    let findings = ready["findings"].as_array().unwrap();
    let key: Vec<&Value> = findings
        .iter()
        .filter(|f| f["rule"] == "prose.key-sentence")
        .collect();
    assert_eq!(key.len(), 1, "{ready}");
    assert_eq!(
        (key[0]["level"].as_str(), key[0]["section"].as_str()),
        (Some("warn"), Some("acceptance"))
    );
    assert_eq!(
        key[0]["line"].as_u64(),
        Some(acceptance_line as u64),
        "{}",
        key[0]
    );
    let advisories = findings.iter().filter(|f| f["level"] == "warn").count() as u64;
    assert!(advisories >= 1);
    assert_eq!(
        ready["counts"],
        json!({ "blockers": 0, "advisories": advisories }),
        "{ready}"
    );
}

/// report.dashboard.16: sections are found by their English heading, so the page reads the key, the role and the
/// flow steps from it, a Korean-prose brief reads the same, and a brief with a shipped Korean heading is flagged old-format.
#[test]
fn report_dashboard_16_reads_sections_by_their_english_headings() {
    let dir = repo_with_briefs();
    let text =
        clean_brief("Ready change").replace("The visitor sees the form", "방문자는 입력란을 본다");
    std::fs::write(brief_path(dir.path(), "ready"), text).unwrap();
    let live = serve(dir.path());
    let ready = brief_of(&live, "ready");
    let sections = ready["sections"].as_array().unwrap();
    let flow = sections.iter().find(|s| s["key"] == "flow").unwrap();
    assert_eq!(
        (
            flow["heading"].as_str(),
            flow["role"].as_str(),
            flow["steps"].as_array().unwrap().len()
        ),
        (Some("User flow"), Some("normative"), 2)
    );
    let roles: Vec<(&str, &str)> = sections
        .iter()
        .map(|s| (s["key"].as_str().unwrap(), s["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        roles,
        [
            ("intent", "context"),
            ("outcome", "normative"),
            ("flow", "normative"),
            ("detail", "normative"),
            ("acceptance", "normative"),
            ("questions", "question"),
            ("out-of-scope", "context")
        ]
    );

    // A shipped Korean heading is the old format: the page names `canon migrate` as the way out and approval is blocked.
    let old = clean_brief("Ready change").replace("## User flow", "## 사용자 흐름");
    std::fs::write(brief_path(dir.path(), "ready"), old).unwrap();
    let live = serve(dir.path());
    let ready = brief_of(&live, "ready");
    let found = ready["findings"].as_array().unwrap();
    assert!(
        found
            .iter()
            .any(|f| f["rule"] == "brief.old-format" && f["blocksApproval"] == true),
        "{ready}"
    );
    assert_eq!(ready["approvable"], false, "{ready}");
}

/// subject.lifecycle.52 (dashboard leg): a brief whose approval an agent
/// relayed is listed under `relayed`, with who relayed it and through which
/// tool, and is not listed as waiting.
#[test]
fn subject_lifecycle_52_the_briefs_list_carries_the_relayed_approvals() {
    let dir = repo_with_briefs();
    let repo = dir.path();
    let shown = canon(repo, &["briefs", "get", "ready", "--body"]);
    let digest = String::from_utf8(shown.stdout)
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .strip_prefix("digest: ")
        .unwrap()
        .to_string();
    let relayed = hermetic::canon()
        .args([
            "briefs",
            "approve",
            "ready",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "issue:1",
            "--actor",
            "plan-1",
            "--digest",
            &format!("ready={digest}"),
        ])
        .current_dir(repo)
        .env("CANON_ROLE", "planner")
        .output()
        .unwrap();
    assert!(
        relayed.status.success(),
        "{}",
        String::from_utf8_lossy(&relayed.stderr)
    );
    let live = serve(repo);
    let list = get(&live, "/api/briefs").json();
    let ids: Vec<&str> = list["data"]["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["changeId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["blocked"], "ready is approved now: {list}");
    let relayed = list["data"]["relayed"].as_array().unwrap();
    assert_eq!(
        relayed.len(),
        1,
        "settled was the human's own approval: {list}"
    );
    assert_eq!(relayed[0]["changeId"], "ready");
    assert_eq!(
        relayed[0]["relay"],
        json!({ "role": "planner", "actor": "plan-1", "tool": "ask" })
    );
    assert!(
        relayed[0]["approval"]
            .as_str()
            .unwrap()
            .contains("(relayed by planner plan-1 via ask)"),
        "{list}"
    );
}

/// report.dashboard.06: approving from the page records what the CLI records.
#[test]
fn report_dashboard_06_approving_from_the_page_equals_canon_brief_approve() {
    let dir = repo_with_briefs();
    let twin = TempDir::new().unwrap();
    copy_tree(dir.path(), twin.path());
    let live = serve(dir.path());

    let reply = post_approval(&live, &approval_request(&live, "ready"));
    assert_eq!(reply.code, 200, "{}", reply.body);
    let page = reply.json();

    let cli = canon(
        twin.path(),
        &[
            "briefs",
            "approve",
            "ready",
            "--approver",
            "Ana",
            "--note",
            "Ship it.",
            "--json",
        ],
    );
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let cli: Value = serde_json::from_slice(&cli.stdout).unwrap();

    assert_eq!(
        page["data"], cli["data"],
        "the response is the `brief approve --json` data"
    );
    assert_eq!(page["meta"]["operation"], "briefs.approve");
    assert!(
        page["meta"]["next"].is_array(),
        "a write returns meta.next: {page}"
    );
    let page_brief = std::fs::read_to_string(brief_path(dir.path(), "ready")).unwrap();
    let cli_brief = std::fs::read_to_string(brief_path(twin.path(), "ready")).unwrap();
    assert_eq!(
        without_timestamp(&page_brief),
        without_timestamp(&cli_brief)
    );
    assert!(page_brief.contains("Approved: Ana "), "{page_brief}");
    let record = |repo: &Path| -> Value {
        let mut approval: Value = serde_json::from_str(
            &std::fs::read_to_string(repo.join(".canon/policy.approval.json"))
                .expect("the policy approval is recorded"),
        )
        .unwrap();
        let obj = approval.as_object_mut().unwrap();
        assert!(
            obj.remove("approved_at").is_some(),
            "the policy approval carries its time: {approval}"
        );
        obj.remove("operation_id");
        approval
    };
    assert_eq!(record(dir.path()), record(twin.path()));

    // Approved, it leaves the list.
    let ids: Vec<String> = get(&live, "/api/briefs").json()["data"]["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["changeId"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["blocked"]);
}

/// format.approvals.09 (F1): an approval through the dashboard leaves a policy that changed since its approval as it was, and its
/// answer says so.
#[test]
fn format_approvals_09_the_dashboard_leaves_a_changed_policy_and_says_so() {
    let dir = repo_with_briefs();
    let policy = dir.path().join(".canon/policy.yaml");
    let mut changed = std::fs::read_to_string(&policy).unwrap();
    changed.push_str("# changed since its approval\n");
    std::fs::write(&policy, changed).unwrap();
    let kept = policy_approval(dir.path());
    let live = serve(dir.path());

    let reply = post_approval(&live, &approval_request(&live, "ready"));
    assert_eq!(reply.code, 200, "{}", reply.body);
    let answer = reply.json();
    assert_eq!(answer["data"]["policyApproved"], false, "{answer}");
    assert_eq!(
        answer["meta"]["warnings"][0]["code"], "POLICY_CHANGED_SINCE_APPROVAL",
        "{answer}"
    );
    assert_eq!(policy_approval(dir.path()), kept);
}

/// report.dashboard.07: a contract that changed since the page loaded is refused.
#[test]
fn report_dashboard_07_refuses_a_brief_that_changed_since_the_page_loaded() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let request = approval_request(&live, "ready");
    let policy_before = policy_approval(dir.path());
    let path = brief_path(dir.path(), "ready");
    let edited = format!(
        "{}\nOne more line.\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, &edited).unwrap();

    let reply = post_approval(&live, &request);
    assert_eq!(reply.code, 409, "{}", reply.body);
    let error = &reply.json()["error"];
    assert_eq!(error["code"], "BRIEF_PAGE_STALE");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        edited,
        "nothing was written"
    );
    assert_eq!(
        policy_approval(dir.path()),
        policy_before,
        "no policy approval was recorded"
    );
}

/// brief.contract.23: an edit outside the contract between the page load and the answer refuses nothing.
#[test]
fn brief_contract_23_the_page_approves_a_brief_whose_materials_changed_since_it_loaded() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let request = approval_request(&live, "ready");
    let path = brief_path(dir.path(), "ready");
    let edited = format!(
        "{}\n## Materials\n\n- docs/new.md\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, edited).unwrap();

    let reply = post_approval(&live, &request);
    assert_eq!(reply.code, 200, "{}", reply.body);
}

/// brief.contract.24: an approved brief comes back to the page only when an edit is asked again.
#[test]
fn brief_contract_24_an_approved_brief_returns_to_the_page_only_when_it_is_asked_again() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let path = brief_path(dir.path(), "settled");
    let pending = |live: &Live| {
        get(live, "/api/briefs").json()["data"]["briefs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["changeId"] == "settled")
    };
    let approved = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, approved.replace("# Settled change", "# Renamed")).unwrap();
    assert!(!pending(&live));
    std::fs::write(&path, approved.replace("thirty seconds", "sixty seconds")).unwrap();
    assert!(!pending(&live), "the approval holds past a corrected step");
    let other_scope = approved.replace("Social sign-in.", "Social sign-in, later.");
    std::fs::write(&path, other_scope).unwrap();
    assert_eq!(brief_of(&live, "settled")["changedSinceApproval"], true);
}

/// report.dashboard.08: a brief with blockers is not approved from the page.
#[test]
fn report_dashboard_08_refuses_a_brief_with_blockers() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let before = std::fs::read(brief_path(dir.path(), "blocked")).unwrap();
    let policy_before = policy_approval(dir.path());
    let reply = post_approval(&live, &approval_request(&live, "blocked"));
    assert_eq!(reply.code, 409, "{}", reply.body);
    assert_eq!(reply.json()["error"]["code"], "BRIEF_INVALID");
    assert_eq!(
        std::fs::read(brief_path(dir.path(), "blocked")).unwrap(),
        before
    );
    assert_eq!(
        policy_approval(dir.path()),
        policy_before,
        "no policy approval was recorded"
    );
}

/// `repo_with_briefs` with more clean unapproved changes: `ready2`, `ready3`, `ready4`.
fn repo_with_more_briefs() -> TempDir {
    let dir = repo_with_briefs();
    let repo = dir.path();
    for change in ["ready2", "ready3", "ready4"] {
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
                change,
            ],
        );
        std::fs::write(brief_path(repo, change), clean_brief(change)).unwrap();
    }
    dir
}

fn multi_request(live: &Live, changes: &[&str]) -> Value {
    let briefs: Vec<Value> = changes
        .iter()
        .map(|c| json!({ "changeId": c, "sha256": brief_of(live, c)["sha256"] }))
        .collect();
    json!({ "by": "Ana", "note": "Ship them.", "briefs": briefs })
}

/// report.dashboard.13: three briefs selected on the page are approved by one
/// request, recorded as `canon brief approve` with the three ids records
/// them, and a request naming one brief the old way still works.
#[test]
fn report_dashboard_13_several_selected_briefs_are_approved_as_the_cli_approves_them() {
    let dir = repo_with_more_briefs();
    let twin = TempDir::new().unwrap();
    copy_tree(dir.path(), twin.path());
    let live = serve(dir.path());

    let reply = post_approval(&live, &multi_request(&live, &["ready", "ready2", "ready3"]));
    assert_eq!(reply.code, 200, "{}", reply.body);
    let page = reply.json();
    let cli = canon(
        twin.path(),
        &[
            "briefs",
            "approve",
            "ready",
            "ready2",
            "ready3",
            "--approver",
            "Ana",
            "--note",
            "Ship them.",
            "--json",
        ],
    );
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let cli: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(
        page["data"], cli["data"],
        "the response is the several-id `brief approve --json` data"
    );
    assert_eq!(page["data"]["approvals"].as_array().unwrap().len(), 3);
    for change in ["ready", "ready2", "ready3"] {
        let from_page = std::fs::read_to_string(brief_path(dir.path(), change)).unwrap();
        let from_cli = std::fs::read_to_string(brief_path(twin.path(), change)).unwrap();
        assert_eq!(
            without_timestamp(&from_page),
            without_timestamp(&from_cli),
            "{change}"
        );
        assert!(from_page.contains("Approved: Ana "), "{from_page}");
    }
    let strip = |repo: &Path| -> Value {
        let mut approval: Value = serde_json::from_str(
            &std::fs::read_to_string(repo.join(".canon/policy.approval.json")).unwrap(),
        )
        .unwrap();
        let obj = approval.as_object_mut().unwrap();
        obj.remove("approved_at");
        obj.remove("operation_id");
        approval
    };
    assert_eq!(strip(dir.path()), strip(twin.path()));
    let ids: Vec<String> = get(&live, "/api/briefs").json()["data"]["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["changeId"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["blocked", "ready4"], "the three left the list");

    let legacy = post_approval(&live, &approval_request(&live, "ready4"));
    assert_eq!(
        legacy.code, 200,
        "a request with one brief in the old shape is still accepted: {}",
        legacy.body
    );
    assert_eq!(legacy.json()["data"]["change"], "ready4");
}

/// gate.approval-tree.03: the page's approval, the command's and a relayed one
/// record the same code tree in the same place, and the relay still reads back.
#[test]
fn gate_approval_tree_03_the_page_the_command_and_a_relay_record_the_tree_alike() {
    let dir = repo_with_more_briefs();
    let repo = dir.path();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(repo)
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "t"]);
    git(&["config", "user.email", "t@example.com"]);
    // What the dashboard server writes into the repo is not code.
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    std::fs::write(
        repo.join("canon.yaml"),
        format!("{config}\ncode:\n  exclude: [\"dashboard.stderr\", \"no-tools/**\"]\n"),
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "setup"]);
    let live = serve_with(repo, true);

    let page = post_approval(&live, &approval_request(&live, "ready"));
    assert_eq!(page.code, 200, "{}", page.body);
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "ready2",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    let shown = canon(repo, &["briefs", "get", "ready3", "--body"]);
    let digest = String::from_utf8(shown.stdout)
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .strip_prefix("digest: ")
        .unwrap()
        .to_string();
    let relayed = hermetic::canon()
        .args([
            "briefs",
            "approve",
            "ready3",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "issue:1",
            "--actor",
            "plan-1",
            "--digest",
            &format!("ready3={digest}"),
        ])
        .current_dir(repo)
        .env("CANON_ROLE", "planner")
        .output()
        .unwrap();
    assert!(
        relayed.status.success(),
        "{}",
        String::from_utf8_lossy(&relayed.stderr)
    );

    let line = |change: &str| -> String {
        let text = std::fs::read_to_string(brief_path(repo, change)).unwrap();
        text.lines()
            .find_map(|l| l.strip_prefix("Approved: "))
            .unwrap_or_else(|| panic!("no approval in {text}"))
            .to_string()
    };
    let (from_page, from_command, from_relay) = (line("ready"), line("ready2"), line("ready3"));
    let tree = canon_cli::brief::approval_tree(&from_command)
        .unwrap_or_else(|| panic!("the command's approval records a tree: {from_command}"))
        .to_string();
    assert_eq!(
        canon_cli::brief::approval_tree(&from_page),
        Some(tree.as_str()),
        "the page records the tree the command does: {from_page}"
    );
    assert_eq!(
        canon_cli::brief::approval_tree(&from_relay),
        Some(tree.as_str()),
        "{from_relay}"
    );
    assert!(
        from_relay.contains(&format!(
            "(relayed by planner plan-1 via ask) (code tree {tree}) (brief sha256:"
        )),
        "the relay marker comes first: {from_relay}"
    );
    assert!(
        from_page.contains(&format!(" (code tree {tree}) (brief sha256:")),
        "{from_page}"
    );

    let list = get(&live, "/api/briefs").json();
    let relayed = list["data"]["relayed"].as_array().unwrap();
    assert_eq!(relayed.len(), 1, "only ready3 was relayed: {list}");
    assert_eq!(relayed[0]["changeId"], "ready3");
    assert_eq!(
        relayed[0]["relay"],
        json!({ "role": "planner", "actor": "plan-1", "tool": "ask" }),
        "{list}"
    );
}

/// report.dashboard.14: a selected brief edited after the page read it
/// refuses the whole request with a 409 naming it, and nothing is written.
#[test]
fn report_dashboard_14_a_selected_brief_edited_after_the_page_read_it_refuses_all_of_them() {
    let dir = repo_with_more_briefs();
    let live = serve(dir.path());
    let request = multi_request(&live, &["ready", "ready2", "ready3"]);
    let before: Vec<Vec<u8>> = ["ready", "ready2", "ready3"]
        .iter()
        .map(|c| std::fs::read(brief_path(dir.path(), c)).unwrap())
        .collect();
    let policy_before = policy_approval(dir.path());
    let path = brief_path(dir.path(), "ready2");
    let edited = format!(
        "{}\nOne more line.\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, &edited).unwrap();

    let reply = post_approval(&live, &request);
    assert_eq!(reply.code, 409, "{}", reply.body);
    let doc = reply.json();
    assert_eq!(doc["error"]["code"], "BRIEF_PAGE_STALE", "{doc}");
    assert!(
        doc["error"]["message"]
            .as_str()
            .unwrap()
            .contains("`ready2`"),
        "{doc}"
    );
    assert!(
        doc.get("data").is_none(),
        "a refusal carries no data: {doc}"
    );
    assert!(
        doc["error"].get("details").is_none(),
        "one stale brief is the refusal itself, with no per-id entries: {doc}"
    );
    assert_eq!(
        std::fs::read(brief_path(dir.path(), "ready")).unwrap(),
        before[0]
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        edited,
        "the edited brief is as its editor left it"
    );
    assert_eq!(
        std::fs::read(brief_path(dir.path(), "ready3")).unwrap(),
        before[2]
    );
    assert_eq!(
        policy_approval(dir.path()),
        policy_before,
        "no policy approval was recorded"
    );
}

/// report.dashboard.15: a brief with blockers is refused with the rest, named.
#[test]
fn report_dashboard_15_a_request_that_includes_a_blocked_brief_refuses_all_of_them() {
    let dir = repo_with_more_briefs();
    let live = serve(dir.path());
    let request = multi_request(&live, &["ready", "blocked"]);
    let before = std::fs::read(brief_path(dir.path(), "ready")).unwrap();
    let policy_before = policy_approval(dir.path());
    assert_eq!(
        brief_of(&live, "blocked")["approvable"],
        false,
        "the page offers no selection for it"
    );

    let reply = post_approval(&live, &request);
    assert_eq!(reply.code, 409, "{}", reply.body);
    let doc = reply.json();
    assert_eq!(doc["error"]["code"], "BRIEF_INVALID");
    assert!(
        doc["error"]["message"]
            .as_str()
            .unwrap()
            .contains("`blocked`"),
        "{doc}"
    );
    assert_eq!(
        std::fs::read(brief_path(dir.path(), "ready")).unwrap(),
        before
    );
    assert_eq!(policy_approval(dir.path()), policy_before);

    let neither = post_approval(&live, &json!({ "by": "Ana", "note": "x", "briefs": [] }));
    assert_eq!(neither.code, 400, "{}", neither.body);
}

/// report.dashboard.09: a request that is not the page's own is refused before the brief is read.
#[test]
fn report_dashboard_09_refuses_requests_that_are_not_the_pages_own() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let port = live.port;
    let request = approval_request(&live, "ready");
    let body = request.to_string();
    let before = std::fs::read(brief_path(dir.path(), "ready")).unwrap();
    let with = |name: &str, value: Option<String>| -> Vec<(&'static str, String)> {
        let mut headers = page_headers(port, body.len());
        headers.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        if let Some(value) = value {
            headers.push((Box::leak(name.to_string().into_boxed_str()), value));
        }
        headers
    };
    type Case<'a> = (&'a str, Vec<(&'static str, String)>, u16, &'a str);
    let cases: Vec<Case<'_>> = vec![
        (
            "foreign Origin",
            with("Origin", Some("http://evil.example".into())),
            403,
            "DASHBOARD_REQUEST_DENIED",
        ),
        (
            "another port's Origin",
            with(
                "Origin",
                Some(format!("http://127.0.0.1:{}", port.wrapping_add(1))),
            ),
            403,
            "DASHBOARD_REQUEST_DENIED",
        ),
        (
            "no Origin",
            with("Origin", None),
            403,
            "DASHBOARD_REQUEST_DENIED",
        ),
        (
            "foreign Host",
            with("Host", Some("evil.example".into())),
            403,
            "DASHBOARD_REQUEST_DENIED",
        ),
        (
            "rebound Host",
            with("Host", Some(format!("evil.example:{port}"))),
            403,
            "DASHBOARD_REQUEST_DENIED",
        ),
        (
            "form content type",
            with(
                "Content-Type",
                Some("application/x-www-form-urlencoded".into()),
            ),
            400,
            "DASHBOARD_REQUEST_INVALID",
        ),
        (
            "text content type",
            with("Content-Type", Some("text/plain".into())),
            400,
            "DASHBOARD_REQUEST_INVALID",
        ),
        (
            "no content type",
            with("Content-Type", None),
            400,
            "DASHBOARD_REQUEST_INVALID",
        ),
        (
            "no length",
            with("Content-Length", None),
            400,
            "DASHBOARD_REQUEST_INVALID",
        ),
    ];
    for (name, headers, code, error) in cases {
        let reply = http(
            port,
            "POST",
            "/api/briefs/approve",
            &headers,
            body.as_bytes(),
        );
        assert_eq!(reply.code, code, "{name}: {}", reply.body);
        assert_eq!(reply.json()["error"]["code"], error, "{name}");
    }
    assert_eq!(
        std::fs::read(brief_path(dir.path(), "ready")).unwrap(),
        before,
        "no refused request wrote"
    );
    let wrong_method = http(
        port,
        "GET",
        "/api/briefs/approve",
        &[("Host", format!("127.0.0.1:{port}"))],
        b"",
    );
    assert_eq!(wrong_method.code, 405);
    assert!(wrong_method.head.contains("Allow: POST"));
    for path in [
        "/api/status",
        "/api/briefs",
        "/api/briefs/approve",
        "/",
        "/index.html",
        "/briefs.html",
        "/assets/app.js",
        "/live-snapshot/manifest.json",
        "/live-snapshot/mart_subjects.parquet",
        "/nonexistent",
    ] {
        for host in [
            "evil.example",
            "evil.example:80",
            &format!("evil.example:{port}"),
            &format!("127.0.0.1:{}", port.wrapping_add(1)),
            "",
        ] {
            let rebound = http(port, "GET", path, &[("Host", host.to_string())], b"");
            assert_eq!(
                rebound.code, 403,
                "GET {path} under Host `{host}`: {}",
                rebound.body
            );
            assert_eq!(
                rebound.json()["error"]["code"],
                "DASHBOARD_REQUEST_DENIED",
                "GET {path} under Host `{host}`"
            );
        }
        let no_host = http(port, "GET", path, &[], b"");
        assert_eq!(no_host.code, 403, "GET {path} with no Host");
    }
    assert_eq!(
        get(&live, "/briefs.html").code,
        200,
        "the page's own Host is served"
    );
    let localhost = http(
        port,
        "POST",
        "/api/briefs/approve",
        &[
            ("Host", format!("localhost:{port}")),
            ("Origin", format!("http://localhost:{port}")),
            ("Content-Type", "application/json; charset=utf-8".into()),
            ("Content-Length", body.len().to_string()),
        ],
        body.as_bytes(),
    );
    assert_eq!(
        localhost.code, 200,
        "localhost is the same dashboard: {}",
        localhost.body
    );
    assert_ne!(
        std::fs::read(brief_path(dir.path(), "ready")).unwrap(),
        before,
        "only the localhost request wrote"
    );
}

/// report.dashboard.09: a body over 64 KiB is refused from its Content-Length alone, before any body byte is read.
#[test]
fn report_dashboard_09_refuses_an_oversize_body_without_waiting_for_it() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let before = std::fs::read(brief_path(dir.path(), "ready")).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", live.port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let headers = page_headers(live.port, 70_000);
    let mut request = String::from("POST /api/briefs/approve HTTP/1.1\r\n");
    for (name, value) in &headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    // Headers only: the connection stays open and not one body byte follows.
    stream.write_all(request.as_bytes()).unwrap();
    let started = std::time::Instant::now();
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") || !String::from_utf8_lossy(&raw).contains('}')
    {
        let n = stream
            .read(&mut chunk)
            .expect("an answer before the client sent any body");
        assert!(n > 0, "the server closed without answering");
        raw.extend_from_slice(&chunk[..n]);
    }
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "answered after {:?}: the guard waited for the body",
        started.elapsed()
    );
    let text = String::from_utf8_lossy(&raw);
    assert!(text.starts_with("HTTP/1.1 400"), "{text}");
    assert!(text.contains("DASHBOARD_REQUEST_INVALID"), "{text}");
    assert_eq!(
        std::fs::read(brief_path(dir.path(), "ready")).unwrap(),
        before
    );
}

/// report.dashboard.10: an empty or multi-line answer, an unknown change and a malformed body are refused and write nothing.
#[test]
fn report_dashboard_10_leaves_the_brief_untouched_on_every_refusal() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let port = live.port;
    let before = std::fs::read(brief_path(dir.path(), "ready")).unwrap();
    let policy_before = policy_approval(dir.path());
    let sha = brief_of(&live, "ready")["sha256"].clone();
    let post = |headers: Vec<(&'static str, String)>, body: &str| {
        http(
            port,
            "POST",
            "/api/briefs/approve",
            &headers,
            body.as_bytes(),
        )
    };

    for (by, note, label) in [
        ("", "Ship it.", "--approver"),
        ("Ana", "", "--note"),
        ("Ana\nBob", "Ship it.", "--approver"),
        ("Ana", "one\ntwo", "--note"),
    ] {
        let reply = post_approval(
            &live,
            &json!({ "changeId": "ready", "by": by, "note": note, "sha256": sha }),
        );
        assert_eq!(reply.code, 400, "{by:?} {note:?}: {}", reply.body);
        assert_eq!(reply.json()["error"]["code"], "APPROVAL_INVALID");
        assert!(
            reply.json()["error"]["message"]
                .as_str()
                .unwrap()
                .contains(label),
            "{}",
            reply.body
        );
    }
    let unknown = post_approval(
        &live,
        &json!({ "changeId": "no-such-change", "by": "Ana", "note": "Go.", "sha256": sha }),
    );
    assert_eq!(
        (unknown.code, unknown.json()["error"]["code"].clone()),
        (404, json!("BRIEF_NOT_FOUND"))
    );
    let archived = post_approval(
        &live,
        &json!({ "changeId": "archived", "by": "Ana", "note": "Go.", "sha256": sha }),
    );
    assert_eq!(archived.code, 404, "an archived change is not live");
    let malformed = post(page_headers(port, 2), "{}");
    assert_eq!(
        (malformed.code, malformed.json()["error"]["code"].clone()),
        (400, json!("DASHBOARD_REQUEST_INVALID"))
    );
    let bad_id = post_approval(
        &live,
        &json!({ "changeId": "../../etc", "by": "Ana", "note": "Go.", "sha256": sha }),
    );
    assert_eq!(bad_id.code, 400);

    assert_eq!(
        std::fs::read(brief_path(dir.path(), "ready")).unwrap(),
        before
    );
    assert_eq!(
        policy_approval(dir.path()),
        policy_before,
        "no policy approval was recorded"
    );
}

/// report.dashboard.04: no snapshot is a message, never demo data.
#[test]
fn report_dashboard_04_a_repo_whose_snapshot_cannot_be_generated_is_still_served() {
    let dir = repo_with_briefs();
    let live = serve(dir.path());
    let warnings = live.startup["meta"]["warnings"]
        .as_array()
        .expect("meta.warnings");
    assert!(
        warnings.len() == 1 && warnings[0]["code"] == "DASHBOARD_SNAPSHOT_UNAVAILABLE",
        "{}",
        live.startup
    );
    assert_eq!(live.startup["data"]["snapshotAvailable"], false);
    let stderr = std::fs::read_to_string(&live.stderr).unwrap();
    assert!(
        stderr.is_empty(),
        "JSON mode writes nothing to stderr: {stderr:?}"
    );

    let status = get(&live, "/api/status");
    assert_eq!(status.code, 200);
    let snapshot = &status.json()["data"]["snapshot"];
    assert_eq!(snapshot["available"], false);

    assert_eq!(
        get(&live, "/briefs.html").code,
        200,
        "the briefs page works without a snapshot"
    );
    assert_eq!(get(&live, "/api/briefs").code, 200);
    assert_eq!(get(&live, "/live-snapshot/manifest.json").code, 404);
    let demo = get(&live, "/snapshot/manifest.json");
    assert_eq!(
        demo.code, 404,
        "the demo fixture is never served: {}",
        demo.body
    );
}

/// report.generation.17: over a progress path that is a directory the dashboard is
/// up, says the snapshot is unavailable naming the path, and serves the briefs.
#[test]
fn report_generation_17_a_progress_path_that_is_a_directory_is_named_as_why_there_is_no_snapshot() {
    if Command::new("duckdb").arg("--version").output().is_err() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = repo_with_briefs();
    let repo = dir.path();
    std::fs::write(
        repo.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.join(".canon/progress.db/nested")).unwrap();
    let stderr = repo.join("dashboard.stderr");
    let mut child = hermetic::canon()
        .args(["dashboard", "--port", "0", "--json"])
        .current_dir(repo)
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&stderr).unwrap())
        .spawn()
        .expect("spawn canon dashboard");
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .expect("the startup document");
    let startup: Value =
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("startup document {line:?}: {e}"));
    let url = startup["data"]["url"]
        .as_str()
        .expect("data.url")
        .to_string();
    let port = url
        .trim_start_matches("http://127.0.0.1:")
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let live = Live {
        child,
        port,
        startup,
        stderr,
    };

    assert_eq!(
        live.startup["data"]["snapshotAvailable"], false,
        "{}",
        live.startup
    );
    let status = get(&live, "/api/status");
    assert_eq!(status.code, 200);
    let snapshot = &status.json()["data"]["snapshot"];
    assert_eq!(snapshot["available"], false);
    let reason = snapshot["reason"].as_str().unwrap();
    assert!(reason.contains(".canon/progress.db"), "{reason}");
    assert_eq!(
        get(&live, "/briefs.html").code,
        200,
        "the briefs page works"
    );
    assert_eq!(get(&live, "/api/briefs").code, 200);
}

/// report.dashboard.04: an explicit snapshot with a manifest is served and reported available.
#[test]
fn report_dashboard_04_serves_an_explicit_snapshot_without_duckdb() {
    let dir = repo_with_briefs();
    let snapshot = dir.path().join("my-snapshot");
    std::fs::create_dir_all(&snapshot).unwrap();
    std::fs::write(snapshot.join("manifest.json"), r#"{"ok":true}"#).unwrap();
    let mut child = hermetic::canon()
        .args([
            "dashboard",
            "--port",
            "0",
            "--json",
            "--snapshot",
            snapshot.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let startup: Value = serde_json::from_str(&line).unwrap();
    let live = Live {
        port: startup["data"]["url"]
            .as_str()
            .unwrap()
            .trim_start_matches("http://127.0.0.1:")
            .split('/')
            .next()
            .unwrap()
            .parse()
            .unwrap(),
        child,
        startup,
        stderr: dir.path().join("unused"),
    };
    assert_eq!(
        get(&live, "/api/status").json()["data"]["snapshot"]["available"],
        true
    );
    assert_eq!(
        get(&live, "/live-snapshot/manifest.json").body,
        r#"{"ok":true}"#
    );
}

/// report.dashboard.03: a taken port is its own refusal, naming the way out.
#[test]
fn report_dashboard_03_a_port_in_use_is_refused_with_the_flag_that_fixes_it() {
    let dir = repo_with_briefs();
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let out = canon(dir.path(), &["dashboard", "--port", &port, "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"]["code"], "DASHBOARD_PORT_UNAVAILABLE");
    let hint = error["error"]["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("--port <n>") && hint.contains("--port 0"),
        "{hint}"
    );
    assert!(error["error"]["message"].as_str().unwrap().contains(&port));
}

/// report.dashboard.02: with no app to serve, the refusal names how to get one.
#[test]
fn report_dashboard_02_no_app_is_refused_and_another_projects_dashboard_is_never_served() {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    let package = repo.join("packages/dashboard");
    std::fs::create_dir_all(package.join("dist")).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@acme/dashboard"}"#,
    )
    .unwrap();
    std::fs::write(
        package.join("dist/index.html"),
        "<html>someone else's app</html>",
    )
    .unwrap();
    let out = canon(repo, &["dashboard", "--port", "0", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"]["code"], "DASHBOARD_UNSUPPORTED");
    let hint = error["error"]["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("bun add -g @monotide/canon")
            && hint.contains("bun run --cwd packages/dashboard build"),
        "{hint}"
    );
}

/// report.dashboard.02: a `--repo` that does not exist is refused and nothing is created there.
#[test]
fn report_dashboard_02_a_missing_repo_is_refused_and_not_created() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("no-such-repo");
    let out = canon(
        dir.path(),
        &[
            "dashboard",
            "--repo",
            missing.to_str().unwrap(),
            "--port",
            "0",
            "--json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"]["code"], "REPO_INVALID");
    assert!(
        error["error"]["hint"]["text"]
            .as_str()
            .unwrap()
            .contains("--repo")
    );
    assert!(!missing.exists(), "the refused repo was created");
}

/// Every file under `dir` with its bytes, in path order.
fn files_under(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in rd.flatten().map(|e| e.path()) {
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.push((path, bytes));
            }
        }
    }
    out.sort();
    out
}

/// A refusal over a policy approval file that does not read: the message names the file, there is no `field` (the file is no part of
/// the request), and the hint says to restore it or have a person approve the policy.
fn assert_unreadable_approval_refusal(refusal: &Value) {
    assert_eq!(refusal["code"], "POLICY_APPROVAL_CORRUPT", "{refusal}");
    assert!(refusal.get("field").is_none(), "{refusal}");
    assert!(
        refusal["message"]
            .as_str()
            .unwrap_or_default()
            .contains(".canon/policy.approval.json"),
        "{refusal}"
    );
    let hint = refusal["hint"]["text"].as_str().unwrap_or_default();
    assert!(
        hint.contains("restore .canon/policy.approval.json from git")
            && hint.contains("canon policy approve"),
        "{refusal}"
    );
}

/// format.approvals.04 (F1, failure path), the dashboard's approve path: a policy approval file that does not read answers 409 with
/// `POLICY_APPROVAL_CORRUPT`, as `canon briefs approve` refuses, and the approval file, the brief and the ledger are left as they were.
#[test]
fn format_approvals_04_the_dashboard_answers_409_policy_approval_corrupt_and_writes_nothing() {
    let dir = repo_with_briefs();
    let repo = dir.path();
    std::fs::write(repo.join(".canon/policy.approval.json"), "{not json").unwrap();
    let live = serve(repo);
    let request = approval_request(&live, "ready");
    let before = (
        policy_approval(repo),
        std::fs::read(brief_path(repo, "ready")).unwrap(),
        files_under(&repo.join(".canon/ledger")),
    );
    for attempt in ["first", "repeat"] {
        let reply = post_approval(&live, &request);
        assert_eq!(reply.code, 409, "{attempt}: {}", reply.body);
        let error = &reply.json()["error"];
        assert_unreadable_approval_refusal(error);
        let after = (
            policy_approval(repo),
            std::fs::read(brief_path(repo, "ready")).unwrap(),
            files_under(&repo.join(".canon/ledger")),
        );
        assert_eq!(after, before, "{attempt}: nothing is written");
    }
}

/// format.approvals.04 (F1, failure path), the dashboard's approve path with several briefs: an approval file that does not read
/// answers 409 with `POLICY_APPROVAL_CORRUPT` for the request and for each brief, keeping the hint to restore the file or have a
/// person approve the policy (reloading the page does not help), and nothing is written.
#[test]
fn format_approvals_04_the_dashboard_refuses_several_briefs_over_an_unreadable_approval_with_its_restore_hint()
 {
    let dir = repo_with_more_briefs();
    let repo = dir.path();
    std::fs::write(repo.join(".canon/policy.approval.json"), "{not json").unwrap();
    let live = serve(repo);
    let request = multi_request(&live, &["ready", "ready2"]);
    let before = (
        policy_approval(repo),
        files_under(&repo.join(".canon/changes")),
        files_under(&repo.join(".canon/ledger")),
    );
    let reply = post_approval(&live, &request);
    assert_eq!(reply.code, 409, "{}", reply.body);
    let error = &reply.json()["error"];
    assert_unreadable_approval_refusal(error);
    let details = error["details"].as_array().expect("one detail per brief");
    assert_eq!(details.len(), 2, "{error}");
    for detail in details {
        assert_unreadable_approval_refusal(detail);
    }
    let after = (
        policy_approval(repo),
        files_under(&repo.join(".canon/changes")),
        files_under(&repo.join(".canon/ledger")),
    );
    assert_eq!(after, before, "nothing is written");
}

/// gate.advisory.06 (F1, failure path): approving a brief from the page never approves a policy that newly declares `advisory` (0.62).
#[test]
fn gate_advisory_06_approving_from_the_page_never_switches_the_mode_on() {
    let dir = repo_with_briefs();
    let repo = dir.path();
    let path = repo.join(".canon/policy.yaml");
    let policy = std::fs::read_to_string(&path).unwrap();
    let until = (chrono::Utc::now() + chrono::Duration::days(5)).date_naive();
    std::fs::write(
        &path,
        format!("{policy}\nadvisory: {{ until: {until}, reason: record only }}\n"),
    )
    .unwrap();
    let before = policy_approval(repo);
    let live = serve(repo);
    let reply = post_approval(&live, &approval_request(&live, "ready"));
    assert_eq!(reply.code, 200, "{}", reply.body);
    assert_eq!(reply.json()["data"]["policyHeld"], json!(["advisory"]));
    assert_eq!(policy_approval(repo), before);
}

/// The `data` of one `--json` call of canon that succeeds.
fn data(repo: &Path, args: &[&str]) -> Value {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice::<Value>(&out.stdout).expect("one JSON document")["data"].clone()
}

/// report.dashboard.40
#[test]
fn report_dashboard_40_a_delegated_approval_carries_the_number_canon_trace_finds_its_plan_review_by()
 {
    let dir = repo_with_briefs();
    let repo = dir.path();
    // A plan review records the commit it was made at.
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let status = Command::new("git")
            .args(args)
            .current_dir(repo)
            .status()
            .expect("spawn git");
        assert!(status.success(), "git {args:?}");
    }
    let policy = repo.join(".canon/policy.yaml");
    let entry = "\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";
    let text = std::fs::read_to_string(&policy).unwrap();
    std::fs::write(&policy, format!("{}\n{entry}", text.trim_end())).unwrap();
    ok(
        repo,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    ok(
        repo,
        &[
            "briefs",
            "attribute",
            "ready",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
        ],
    );
    let shown = data(repo, &["briefs", "get", "ready", "--body", "--json"]);
    let digest = format!("ready={}", shown["digest"].as_str().unwrap());
    let review = data(
        repo,
        &[
            "reviews",
            "brief",
            "ready",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s-rev-1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &digest,
            "--json",
        ],
    );
    let id = review["reviewId"].as_str().unwrap();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "ready",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-session",
            "--delegated",
        ],
    );

    let live = serve_with(repo, true);
    let list = get(&live, "/api/briefs").json();
    let delegated = &list["data"]["delegated"][0];
    assert_eq!(delegated["delegation"]["reviewId"], id, "{list}");
    let number = delegated["reviewNumber"].as_str().expect("reviewNumber");
    assert_eq!(number, canon_cli::short::of_id(id));

    let traced = data(repo, &["trace", &number[..8], "--json"]);
    assert_eq!(traced["resolvedAs"], "review", "{traced}");
    assert_eq!(traced["operand"], id, "{traced}");
    assert!(!traced["chain"].as_array().unwrap().is_empty(), "{traced}");
}
