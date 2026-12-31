//! Integration tests for `canon status [--repo] [--json]` (0.14 D7),
//! invoking the built `canon` binary against offline git-tier fixtures
//! in a tmpdir. Records are planted through the same `GitTier` root the
//! CLI reads (`tests/subject.rs`'s shape), so each test controls exactly
//! which scenarios, evidence, reviews and findings exist.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
use std::path::Path;
use std::process::{Command, Output};

use canon_model::{
    Actor, AuditResult, ChangeId, Envelope, EvidenceAudit, EvidenceRecord, EvidenceVerdict,
    Finding, FindingSeverity, FindingStage, ProjectId, ProvenanceRef, RecordActivity, RecordKind,
    Review, RoleId, Scenario, ScenarioId, SpecDigest, Subject, SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

mod support;

const CANON_YAML: &str = "storage:\n  mode: local\n  attachments: git\n";

/// Evidence, failure cases and an independent review, all required.
const FULL_POLICY: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n";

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

fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    git_seed(dir.path());
    std::fs::write(dir.path().join("canon.yaml"), CANON_YAML).unwrap();
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(canon_model::paths::FORMAT_FILE),
        format!("{}\n", canon_model::paths::FORMAT_VERSION),
    )
    .unwrap();
    dir
}

fn write_policy(repo: &Path, yaml: &str) {
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, yaml);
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

fn ledger(repo: &Path) -> GitTier {
    GitTier::new(repo.join(".canon/ledger"))
}

fn actor(id: &str, role: &str) -> Actor {
    Actor::new(id, RoleId::parse(role).unwrap())
}

fn seed_subject(repo: &Path, id: &str, status: SubjectStatus, changes: &[&str]) {
    let envelope = Envelope::current(
        RecordKind::Subject,
        Utc::now(),
        actor("canon", "implementer"),
    );
    let subject = Subject::new(
        envelope,
        SubjectId::parse(id).unwrap(),
        "Seeded",
        "s",
        "dev",
        status,
        RoleId::parse("implementer").unwrap(),
    )
    .with_change_ids(
        changes
            .iter()
            .map(|c| ChangeId::parse(*c).unwrap())
            .collect(),
    );
    ledger(repo).write(&subject).unwrap();
}

/// One scenario as `canon inventory sync` writes it from its tags.
fn seed_scenario(repo: &Path, id: &str, subject: Option<&str>, case: Option<&str>) {
    let envelope = Envelope::current(
        RecordKind::Scenario,
        Utc::now(),
        actor("canon", "implementer"),
    );
    let mut scenario = Scenario::new(
        envelope,
        ProjectId::parse("demo").unwrap(),
        ScenarioId::parse(id).unwrap(),
        "seeded",
        "",
        SpecDigest::of(id.as_bytes()),
    );
    scenario.subject_id = subject.map(|s| SubjectId::parse(s).unwrap());
    scenario.case = case.map(str::to_string);
    ledger(repo).write(&scenario).unwrap();
}

fn seed_evidence(repo: &Path, scenario: &str, verdict: EvidenceVerdict) {
    let envelope = Envelope::current(
        RecordKind::Evidence,
        Utc::now(),
        actor("impl-agent", "implementer"),
    )
    .with_activity(RecordActivity::Verification);
    let record = EvidenceRecord::new(
        envelope,
        None,
        Some(ScenarioId::parse(scenario).unwrap()),
        None,
        verdict,
    )
    .with_project_id(ProjectId::parse("demo").unwrap());
    ledger(repo).write(&record).unwrap();
}

/// A review as `canon review add` writes it: pinned to the scenario and
/// what its evidence says in `repo`'s ledger right now.
fn pinned(repo: &Path, mut review: Review) -> Review {
    let ctx = canon_gate::GateContext::load(
        canon_gate::GateCtx::from_repo(repo),
        &canon_policy::SchemaRegistry::load(),
        Utc::now(),
    )
    .unwrap();
    let scenario = canon_gate::spec_coverage::latest_scenarios(&ctx)
        .into_iter()
        .find(|s| {
            Some(&s.scenario_id) == review.scenario_id.as_ref() && s.project_id == review.project_id
        })
        .expect("the reviewed scenario is indexed");
    review.pins = Some(canon_gate::freshness::current_pins(&ctx, scenario));
    review
}

fn seed_review(repo: &Path, scenario: &str, reviewer: &str) {
    let envelope = Envelope::new(
        RecordKind::Review.schema_version(),
        RecordKind::Review,
        Utc::now(),
        actor(reviewer, "reviewer"),
    )
    .with_authority("unapproved-policy")
    .with_activity(canon_model::envelope::RecordActivity::ScenarioReview);
    let review = Review::new(
        envelope,
        ProjectId::parse("demo").unwrap(),
        ScenarioId::parse(scenario).unwrap(),
        reviewer,
        format!("pin-{reviewer}-{scenario}"),
        ProvenanceRef::OriginalSpecRef("specs/demo.feature".into()),
    );
    ledger(repo).write(&pinned(repo, review)).unwrap();
}

fn seed_blocker(repo: &Path, change: &str) {
    let envelope = Envelope::current(
        RecordKind::Finding,
        Utc::now(),
        actor("reviewer-2", "reviewer"),
    )
    .with_activity(RecordActivity::FindingRaised);
    let finding = Finding::new(
        envelope,
        ChangeId::parse(change).unwrap(),
        1,
        1,
        FindingSeverity::Blocker,
        "reviewer-2",
        "unbounded subprocess wait",
    );
    ledger(repo).write(&finding).unwrap();
}

/// context.status.93 (#442): whoever fixes a blocker closes it `fixed`, so the step is the planner's for the brief and the
/// implementer's for the code; the reviewer's part is the look that comes after.
#[test]
fn context_status_93_an_open_blocker_is_shown_to_the_role_that_fixes_it() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_approved_subject(dir.path(), "demo-subject", SubjectStatus::Verifying);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("happy"),
    );
    seed_evidence(dir.path(), "world.demo.01", EvidenceVerdict::Faithful);
    seed_blocker(dir.path(), "c-demo-subject");
    let raised = Envelope::current(
        RecordKind::Finding,
        Utc::now(),
        actor("reviewer-2", "reviewer"),
    )
    .with_activity(RecordActivity::FindingRaised);
    let of_the_brief = Finding::new(
        raised,
        ChangeId::parse("c-demo-subject").unwrap(),
        1,
        2,
        FindingSeverity::Blocker,
        "reviewer-2",
        "the brief names no failure",
    )
    .in_stage(FindingStage::Plan);
    ledger(dir.path()).write(&of_the_brief).unwrap();

    let shown = |role: &str| {
        let out = run(dir.path(), &["status", "--as", role]);
        assert!(out.status.success(), "{}", stderr(&out));
        let text = stdout(&out);
        let closes: Vec<String> = ["1_1", "1_2"]
            .iter()
            .filter(|key| {
                text.contains(&format!(
                    "canon findings close c-demo-subject_{key} --disposition fixed"
                ))
            })
            .map(ToString::to_string)
            .collect();
        (closes, text)
    };
    assert_eq!(shown("implementer").0, ["1_1"]);
    assert_eq!(shown("planner").0, ["1_2"]);
    let (closes, text) = shown("reviewer");
    assert!(closes.is_empty(), "{text}");
    assert!(
        text.contains("waiting on planner: 1") && text.contains("waiting on implementer: "),
        "{text}"
    );
}

/// The approval line the agent records once the human answers (0.16 D1).
const APPROVED: &str = "Approved: Journey 2026-10-11 — \"승인. 네 가정대로 진행\"";

/// Canon's own `brief.md` for `change` at
/// `<repo>/.canon/changes/<change>/` (0.17 D3), with `extra` after the
/// `## Why` paragraph.
fn write_brief(repo: &Path, change: &str, extra: &str) {
    let dir = repo.join(".canon/changes").join(change);
    std::fs::create_dir_all(&dir).unwrap();
    let full = format!("# {change}\n\n## Why\n\nSeeded.\n\n{extra}");
    std::fs::write(dir.join("brief.md"), &full).unwrap();
    if let Some(line) = canon_ingest::markdown::field(&full, "Approved:") {
        let at = canon_cli::brief::approved_at(line).unwrap_or_else(Utc::now);
        support::seed_approved_change_state_at(repo, change, &full, at);
    }
}

/// A subject adopting `c-<id>`, whose brief.md carries an approval.
fn seed_approved_subject(repo: &Path, id: &str, status: SubjectStatus) {
    let change = format!("c-{id}");
    seed_subject(repo, id, status, &[&change]);
    write_brief(repo, &change, &format!("{APPROVED}\n"));
}

/// The steps of `canon status` as its human form lists them: the `next:`
/// block (`# why` over the command, `human:` before a human step's text).
/// In JSON mode `meta.next` holds only the runnable ones. Also returns how
/// many more the human form says follow (`… N more once these are done`).
fn text_steps(repo: &Path) -> (Vec<Value>, u64) {
    let out = run(repo, &["status"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "status always exits 0; stderr: {}",
        stderr(&out)
    );
    let text = stdout(&out);
    let Some((_, block)) = text.split_once("\nnext:\n") else {
        return (Vec::new(), 0);
    };
    let mut steps = Vec::new();
    let mut omitted = 0;
    let mut why = None;
    for line in block.lines() {
        if let Some(more) = line.strip_prefix("  … ") {
            omitted = more.split(' ').next().unwrap().parse().expect("a count");
        } else if let Some(reason) = line.strip_prefix("  # ") {
            why = Some(reason.to_string());
        } else if let (Some(command), Some(reason)) = (line.strip_prefix("  "), why.take()) {
            let (actor, command) = command
                .strip_prefix("human: ")
                .map_or(("agent", command), |rest| ("human", rest));
            steps.push(serde_json::json!({"actor": actor, "command": command, "why": reason}));
        }
    }
    (steps, omitted)
}

/// Whether `command` is a canon command line with no `<placeholder>`: the
/// only kind `meta.next` carries.
fn runnable(command: &str) -> bool {
    command.starts_with("canon ") && !(command.contains('<') && command.contains('>'))
}

/// The status report: `data` as printed, with `next` and `nextOmitted` those
/// of the human form (`why`, `command`, `actor`), because the JSON form lists
/// only the runnable steps (a canon command line with no `<placeholder>`; the
/// five-step cap counts those). Checks `meta.next` against them, in the new
/// entry shape.
fn status_json(repo: &Path) -> Value {
    let out = run(repo, &["status", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "status always exits 0; stderr: {}",
        stderr(&out)
    );
    let doc: Value =
        serde_json::from_str(&stdout(&out)).expect("status --json prints one JSON object");
    assert_eq!(doc["ok"], true, "{doc}");
    let mut report = doc["data"].clone();
    let (steps, omitted) = text_steps(repo);
    let entries: Vec<Value> = doc["meta"]
        .get("next")
        .map_or_default(|n| n.as_array().expect("meta.next is an array").clone());
    assert!(entries.len() <= 5, "{doc}");
    let visible: Vec<&Value> = steps
        .iter()
        .filter(|s| runnable(s["command"].as_str().unwrap()))
        .collect();
    if omitted == 0 {
        assert_eq!(
            entries.len(),
            visible.len(),
            "meta.next is the runnable steps of the human form\nmeta.next: {entries:?}\ntext: {steps:?}"
        );
    } else {
        assert!(
            entries.len() >= visible.len(),
            "meta.next starts with the runnable steps the human form shows\nmeta.next: {entries:?}\ntext: {steps:?}"
        );
    }
    for (entry, step) in entries.iter().zip(visible) {
        let human = canon_cli::next::step_from(step["command"].as_str().unwrap(), "", None)
            .unwrap_or_else(|| panic!("the human step parses: {step}"));
        assert_eq!(entry["operation"], human.operation, "{entry}");
        assert_eq!(
            entry["arguments"],
            Value::Object(human.arguments),
            "{entry}"
        );
        assert_eq!(entry["reason"], step["why"], "{entry}");
    }
    for entry in &entries {
        assert_eq!(entry["x-canon"]["actor"], "agent", "{entry}");
        assert!(
            entry.get("why").is_none()
                && entry.get("actor").is_none()
                && entry.get("role").is_none(),
            "{entry}"
        );
    }
    if entries.is_empty() {
        assert!(
            doc["meta"].get("next").is_none(),
            "no steps, no `meta.next` member: {doc}"
        );
    }
    for step in &steps {
        match step["actor"].as_str() {
            Some("agent") => {}
            Some("human") => assert!(
                !runnable(step["command"].as_str().unwrap()),
                "a human step is no canon command line: {step}"
            ),
            _ => panic!("every step names its actor: {step}"),
        }
    }
    report["next"] = Value::Array(steps);
    report["nextOmitted"] = serde_json::json!(omitted);
    report
}

fn subject<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no subject `{id}` in {report}"))
}

/// The brief entries of `id` (`briefs`, one per change the subject answers for), `[]` when it has none.
fn briefs<'a>(report: &'a Value, id: &str) -> &'a Value {
    subject(report, id).get("briefs").unwrap_or(&Value::Null)
}

/// The first entry of `briefs`.
fn brief<'a>(report: &'a Value, id: &str) -> &'a Value {
    &briefs(report, id)[0]
}

/// The agent's steps: each a canon command line that parses as printed.
fn commands(report: &Value) -> Vec<String> {
    let commands: Vec<String> = report["next"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["actor"] == "agent")
        .map(|n| n["command"].as_str().unwrap().to_string())
        .collect();
    for command in &commands {
        assert_suggestion_parses_and_names_the_unit(command);
    }
    commands
}

/// The human steps' subjects, read off their reasons.
fn human_steps(report: &Value) -> Vec<String> {
    report["next"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["actor"] == "human")
        .map(|n| {
            n["why"]
                .as_str()
                .unwrap()
                .split(':')
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

/// Splits a suggested command the way a POSIX shell would: whitespace
/// outside double quotes separates words, `\"` inside them is a quote.
fn shell_words(command: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut chars) =
        (Vec::new(), String::new(), false, command.chars());
    let mut started = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            '\\' if quoted => word.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    assert!(!quoted, "unbalanced quote in {command}");
    if started {
        words.push(word);
    }
    words
}

/// Fills each `<placeholder>` the way an operator would: `<sha>` with a
/// commit sha, any other with its name as a kebab-case slug, so typed
/// values parse.
fn fill_placeholders(word: &str) -> String {
    let mut out = String::new();
    let mut rest = word;
    while let Some((before, after)) = rest.split_once('<') {
        let (name, tail) = after
            .split_once('>')
            .unwrap_or_else(|| panic!("unclosed placeholder in {word}"));
        out.push_str(before);
        out.push_str(&if name == "sha" {
            "a".repeat(40)
        } else {
            name.replace([' ', '_'], "-").to_lowercase()
        });
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// context.status.14: every suggested command parses through clap as
/// printed (an unknown flag is a parse error before `--help` is reached),
/// and every write suggestion names the unit and its session wherever the
/// command takes `--actor` / `--session`.
fn assert_suggestion_parses_and_names_the_unit(command: &str) {
    let words = shell_words(command);
    assert_eq!(
        words.first().map(String::as_str),
        Some("canon"),
        "{command}"
    );
    let filled: Vec<String> = words[1..].iter().map(|w| fill_placeholders(w)).collect();
    let out = hermetic::canon()
        .args(&filled)
        .arg("--help")
        .output()
        .expect("spawn canon binary");
    assert!(
        out.status.success(),
        "`{command}` must parse as printed: {}",
        stderr(&out)
    );
    let help = stdout(&out);
    for flag in ["--actor", "--session"] {
        if help.contains(&format!("{flag} <")) {
            assert!(
                words.iter().any(|w| w == flag),
                "`{command}` takes {flag} but the suggestion omits it"
            );
        }
    }
}

/// Every file under `dir`, recursively, with its bytes.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push((path.display().to_string(), std::fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

/// A `building` subject with two surfaces: `world.demo` has two scenarios,
/// one evidenced and reviewed by someone else, one neither, and no failure
/// case; `world.edge` has one evidenced failure-case scenario reviewed only
/// by its own evidence actor. An adopted change carries an open blocker.
#[test]
fn status_counts_each_subject_through_the_gates_joins() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(
        dir.path(),
        "demo-subject",
        SubjectStatus::Building,
        &["c-demo"],
    );
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("happy"),
    );
    seed_scenario(
        dir.path(),
        "world.demo.02",
        Some("demo-subject"),
        Some("happy"),
    );
    seed_scenario(
        dir.path(),
        "world.edge.01",
        Some("demo-subject"),
        Some("failure"),
    );
    seed_evidence(dir.path(), "world.demo.01", EvidenceVerdict::Faithful);
    seed_evidence(dir.path(), "world.edge.01", EvidenceVerdict::Divergent);
    seed_review(dir.path(), "world.demo.01", "reviewer-2");
    seed_review(dir.path(), "world.edge.01", "impl-agent");
    seed_blocker(dir.path(), "c-demo");

    let report = status_json(dir.path());
    assert_eq!(report["statusVersion"], 6);
    assert_eq!(report["canonVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(report["policy"]["present"], true);
    let rules: Vec<&str> = report["policy"]["lint"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules,
        [
            "review-missing",
            "open-blocker",
            "blocker-unverified",
            "evidence-missing",
            "evidence-divergent",
            "case-missing"
        ]
    );
    let s = subject(&report, "demo-subject");
    assert_eq!(s["status"], "building");
    assert_eq!(s["scenarios"], 3);
    assert_eq!(s["evidenced"], 2);
    assert_eq!(s["divergent"], 1);
    // distinct_actor: the self-review of world.edge.01 does not count.
    assert_eq!(s["reviewed"], 1, "{s}");
    // building → verifying enters require_review's default scope.
    assert_eq!(s["reviewDue"], true);
    assert_eq!(s["openBlockers"], 1);
    assert_eq!(
        s["missingCases"],
        serde_json::json!([{"projectId": "demo", "surface": "world.demo", "case": "failure"}])
    );

    let text = stdout(&run(dir.path(), &["status"]));
    // The header: the version, then the rules the policy writes and its level.
    let header = format!(
        "canon {}\npolicy: .canon/policy.yaml\n  review-missing: error (distinct_actor: true, scope: [\"verifying\",\"shipped\"]), default off, from the beginning\n",
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        text.starts_with(&header),
        "expected the header\n{header}\ngot\n{text}"
    );
    assert!(
        text.contains("  case-missing: error (cases: [\"failure\"], scope: all), from the beginning\n  level: strict\n"),
        "{text}"
    );
}

/// review.add.27 (0.15 D1/D4): a review whose scenario was re-attested after it is
/// counted stale, a scenario with only an indeterminate review is counted
/// unsigned, and the review step names both.
#[test]
fn status_counts_stale_and_unsigned_reviews() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Building, &[]);
    // `review add --project demo` needs `demo` to be a configured root.
    support::declare_scenario_tagged(
        dir.path(),
        "demo",
        "world.demo.01",
        &["@subject:demo-subject".into(), "@case:happy".into()],
    );
    support::declare_scenario_tagged(
        dir.path(),
        "demo",
        "world.demo.02",
        &["@subject:demo-subject".into(), "@case:failure".into()],
    );
    seed_evidence(dir.path(), "world.demo.01", EvidenceVerdict::Faithful);
    seed_evidence(dir.path(), "world.demo.02", EvidenceVerdict::Faithful);
    let review = |scenario: &str, outcome: &str| {
        let out = run(
            dir.path(),
            &[
                "reviews",
                "scenario",
                scenario,
                "--project",
                "demo",
                "--actor",
                "reviewer-2",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                "specs/demo.feature",
                "--review-outcome",
                outcome,
            ],
        );
        assert!(out.status.success(), "{}", stderr(&out));
    };
    review("world.demo.01", "signed");
    review("world.demo.02", "indeterminate");
    assert_eq!(
        subject(&status_json(dir.path()), "demo-subject")["reviewed"],
        1,
        "the current signed review counts"
    );
    // Attest world.demo.01 again after its review, with another verdict: the
    // evidence now says something the review did not see.
    seed_evidence(dir.path(), "world.demo.01", EvidenceVerdict::NotApplicable);

    let report = status_json(dir.path());
    let s = subject(&report, "demo-subject");
    assert_eq!(
        (
            s["reviewed"].as_u64(),
            s["staleReviews"].as_u64(),
            s["unsignedReviews"].as_u64()
        ),
        (Some(0), Some(1), Some(1)),
        "{s}"
    );
    assert_eq!(
        report["warnings"].as_array().unwrap().len(),
        0,
        "pinned reviews draw no legacy warning: {report}"
    );
}

/// A policy whose settings differ from the defaults prints them as
/// resolved, and no rule it does not write.
#[test]
fn status_header_prints_the_effective_settings() {
    let dir = repo();
    write_policy(
        dir.path(),
        "lint:\n  exclude_lanes: [process]\n  rules:\n    evidence-steps: { level: error, options: { scope: [building] } }\n",
    );
    let text = stdout(&run(dir.path(), &["status"]));
    let header = format!(
        "canon {}\npolicy: .canon/policy.yaml\n  evidence-steps: error (scope: [\"building\"]), from the beginning\n  level: custom\n",
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        text.starts_with(&header),
        "expected the header\n{header}\ngot\n{text}"
    );
}

#[test]
fn status_next_names_the_command_for_each_gap() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_approved_subject(dir.path(), "demo-subject", SubjectStatus::Verifying);
    seed_approved_subject(dir.path(), "empty-subject", SubjectStatus::Building);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("happy"),
    );
    seed_scenario(
        dir.path(),
        "world.demo.02",
        Some("demo-subject"),
        Some("happy"),
    );
    seed_evidence(dir.path(), "world.demo.01", EvidenceVerdict::Faithful);
    seed_blocker(dir.path(), "c-demo-subject");

    let report = status_json(dir.path());
    assert_eq!(
        commands(&report),
        [
            "canon scenarios create --id world.demo.03 --title \"<what happens on this path>\" --subject demo-subject --case failure --actor <unit> --session <session>",
            "canon evidence add --scenario world.demo.02 --project demo --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
            "canon findings close c-demo-subject_1_1 --disposition fixed --actor <unit> --session <session>",
            "canon reviews scenario world.demo.01 --project demo --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<feature file>\"",
            "canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject empty-subject --case happy --actor <unit> --session <session>",
        ]
    );
    assert_eq!(report["nextOmitted"], 0);
    for step in report["next"].as_array().unwrap() {
        let why = step["why"].as_str().unwrap();
        assert!(
            !why.trim().is_empty() && !why.contains('\n'),
            "every step carries a one-line reason: {step}"
        );
    }

    // The human form: each command line directly under its `# why` line.
    let text = stdout(&run(dir.path(), &["status"]));
    let block = text
        .split_once("\nnext:\n")
        .map_or_else(|| panic!("no next: block\n{text}"), |(_, rest)| rest);
    let lines: Vec<&str> = block.lines().collect();
    assert_eq!(lines.len(), 10, "five `# why` + command pairs:\n{block}");
    for (pair, step) in lines.chunks(2).zip(report["next"].as_array().unwrap()) {
        assert_eq!(
            pair[0],
            format!("  # {}", step["why"].as_str().unwrap()),
            "{block}"
        );
        assert_eq!(
            pair[1],
            format!("  {}", step["command"].as_str().unwrap()),
            "{block}"
        );
    }
}

/// Finding 2: a wrong lint rule makes the gate refuse, so status
/// lists the policy repair first and suggests no status move, even for a
/// subject whose scenarios are all evidenced.
#[test]
fn status_treats_an_invalid_coverage_policy_as_a_blocking_gap() {
    let dir = repo();
    write_policy(
        dir.path(),
        "lint: { rules: { case-missing: { level: error, options: { cases: [Not-A-Slug] } } } }\n",
    );
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Verifying, &[]);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("failure"),
    );
    seed_evidence(dir.path(), "world.demo.01", EvidenceVerdict::Faithful);

    let report = status_json(dir.path());
    assert_eq!(commands(&report), ["canon gate check"], "{report}");
    assert!(
        !report["warnings"].as_array().unwrap().is_empty(),
        "{report}"
    );
    assert_eq!(
        run(dir.path(), &["gate", "check"]).status.code(),
        Some(1),
        "the gate this mirrors refuses the invalid section"
    );
}

/// Finding 3: with several spec roots, `canon scenario new` refuses a call
/// without `--project`. Status names the owning root exactly, and the
/// suggested command runs as printed.
#[test]
fn status_names_the_spec_root_when_several_are_configured() {
    let dir = repo();
    std::fs::write(
        dir.path().join("canon.yaml"),
        format!("{CANON_YAML}specs:\n  roots:\n    - id: demo\n      root: specs/demo\n    - id: other\n      root: specs/other\n"),
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("specs/demo")).unwrap();
    std::fs::create_dir_all(dir.path().join("specs/other")).unwrap();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Building, &[]);
    seed_subject(dir.path(), "empty-subject", SubjectStatus::Building, &[]);
    // A real feature file under the configured `demo` root: an index
    // record no feature file declares is marked removed by the refresh.
    let authored = run(
        dir.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "world.demo.01",
            "--title",
            "seeded",
            "--subject",
            "demo-subject",
            "--case",
            "happy",
            "--project",
            "demo",
        ],
    );
    assert!(
        authored.status.success(),
        "{}",
        String::from_utf8_lossy(&authored.stderr)
    );

    let report = status_json(dir.path());
    let next = commands(&report);
    let case_step = "canon scenarios create --id world.demo.02 --title \"<what happens on this path>\" --subject demo-subject --case failure --actor <unit> --session <session> --project demo";
    assert_eq!(next[0], case_step, "{report}");
    assert!(next.contains(&"canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject empty-subject --case happy --actor <unit> --session <session> --project <root-id>".to_string()), "{report}");

    let bin_dir = Path::new(env!("CARGO_BIN_EXE_canon"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = hermetic::scrub(
        Command::new("sh")
            .arg("-c")
            .arg(
                case_step
                    .replace("<unit>", "unit-a")
                    .replace("<session>", "session-a"),
            )
            .env("PATH", path),
    )
    .current_dir(dir.path())
    .output()
    .unwrap();
    assert!(
        out.status.success(),
        "the suggested command must run once its placeholder is filled: {}",
        stderr(&out)
    );
    let written = stdout(&out);
    assert!(
        written.contains("/specs/demo/"),
        "written under the demo root: {written}"
    );
}

/// One spec root: no `--project`, which `canon scenario new` would not need.
#[test]
fn status_omits_the_spec_root_flag_with_one_root() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Building, &[]);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("happy"),
    );
    let report = status_json(dir.path());
    assert!(
        commands(&report)
            .iter()
            .filter(|c| c.starts_with("canon scenarios create")
                || c.starts_with("canon features create"))
            .all(|c| !c.contains("--project ")),
        "{report}"
    );
}

#[test]
fn status_on_a_repo_with_no_subject_points_at_subject_new() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    let report = status_json(dir.path());
    assert_eq!(report["subjects"], serde_json::json!([]));
    assert_eq!(
        commands(&report),
        [
            "canon subjects create --id <id> --domain <domain> --title \"<title>\" --actor <unit> --session <session>"
        ]
    );
}

/// A verifying subject whose scenarios are all evidenced and reviewed.
fn ship_ready(dir: &Path) {
    write_policy(dir, FULL_POLICY);
    seed_subject(
        dir,
        "demo-subject",
        SubjectStatus::Verifying,
        &["c-demo-subject"],
    );
    seed_scenario(dir, "world.demo.01", Some("demo-subject"), Some("happy"));
    seed_scenario(dir, "world.demo.02", Some("demo-subject"), Some("failure"));
    for id in ["world.demo.01", "world.demo.02"] {
        seed_evidence(dir, id, EvidenceVerdict::Faithful);
        seed_review(dir, id, "reviewer-2");
    }
}

/// context.status.62: the advance rule fires only for a subject the
/// transition gates accept and whose brief is approved. The ship step is
/// the agent's own command, with no ask of the human, and following it
/// succeeds.
#[test]
fn context_status_62_ship_is_the_agents_step_once_the_brief_is_approved() {
    let dir = repo();
    ship_ready(dir.path());
    write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));

    let report = status_json(dir.path());
    assert_eq!(
        commands(&report),
        ["canon subjects move demo-subject --to shipped --actor <unit> --session <session>"]
    );
    let step = &report["next"][0];
    assert_eq!(step["actor"], "agent", "{step}");
    let out = run(
        dir.path(),
        &["subjects", "move", "demo-subject", "--to", "shipped"],
    );
    assert!(
        out.status.success(),
        "the suggested transition must pass its gates: {}",
        stderr(&out)
    );
    let report = status_json(dir.path());
    assert_eq!(subject(&report, "demo-subject")["status"], "shipped");
    assert_eq!(
        brief(&report, "demo-subject")["status"],
        "approved",
        "a shipped subject still shows its brief"
    );
    assert_eq!(report["next"], serde_json::json!([]));
}

/// review.round-cap.08 (PR 323 F6): a subject that is otherwise ready to ship, whose change holds a round past the policy's
/// review round cap with no escalation, gets no ship step (the guard refuses it and no override waives it), but the step
/// that names the escalation; the move it would have advised is refused.
#[test]
fn review_round_cap_08_status_withholds_the_ship_step_while_a_round_is_past_the_cap() {
    let dir = repo();
    ship_ready(dir.path());
    write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));
    let added = run(
        dir.path(),
        &[
            "findings",
            "create",
            "--change",
            "c-demo-subject",
            "--round",
            "4",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "reviewer-2",
            "--summary",
            "a note past the cap",
            "--promote",
        ],
    );
    assert!(added.status.success(), "{}", stderr(&added));
    write_policy(
        dir.path(),
        &format!(
            "{FULL_POLICY}    review-rounds: {{ level: error, options: {{ max_rounds: 3 }} }}\n"
        ),
    );

    let report = status_json(dir.path());
    assert_eq!(commands(&report), ["canon gate check"], "{report}");
    assert!(
        report["next"][0]["why"]
            .as_str()
            .is_some_and(|why| why.contains("review-round-cap")),
        "{report}"
    );
    let out = run(
        dir.path(),
        &["subjects", "move", "demo-subject", "--to", "shipped"],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
}

/// PR 323 AR2-1: a committed finding whose bytes were changed after it was sealed (digest mismatch), or whose file name is
/// not the one its body computes, leaves the rounds of its change unjudgeable, so the ship guard refuses with
/// `REVIEW_ROUND_CAP` and `canon status` withholds the ship step, even where no other rule blocks on findings
/// (`block_on_findings: false`).
#[test]
fn review_round_cap_08_a_tampered_or_misnamed_committed_finding_refuses_the_ship_and_withholds_the_step()
 {
    for damage in ["tampered", "misnamed"] {
        let dir = repo();
        ship_ready(dir.path());
        write_policy(
            dir.path(),
            "lint:\n  rules:\n    review-rounds: { level: error, options: { max_rounds: 3 } }\n    review-missing: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
        );
        write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));
        let added = run(
            dir.path(),
            &[
                "findings",
                "create",
                "--change",
                "c-demo-subject",
                "--round",
                "1",
                "--seq",
                "1",
                "--severity",
                "note",
                "--actor",
                "reviewer-2",
                "--summary",
                "a note within the cap",
                "--promote",
            ],
        );
        assert!(added.status.success(), "{}", stderr(&added));
        let ledger = dir.path().join(".canon/ledger/kind=finding");
        let file = records::record_files(&ledger)
            .pop()
            .expect("the committed finding");
        if damage == "tampered" {
            let mut body: Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            body["summary"] = Value::from("rewritten after it was sealed");
            std::fs::write(&file, serde_json::to_string_pretty(&body).unwrap()).unwrap();
        } else {
            let name = file.file_name().unwrap().to_string_lossy().to_string();
            std::fs::rename(
                &file,
                file.with_file_name(name.replacen("_1_1_", "_1_2_", 1)),
            )
            .unwrap();
        }

        let report = status_json(dir.path());
        assert_eq!(
            commands(&report),
            ["canon gate check"],
            "{damage}: {report}"
        );
        let out = run(
            dir.path(),
            &[
                "subjects",
                "move",
                "demo-subject",
                "--to",
                "shipped",
                "--json",
            ],
        );
        assert_eq!(out.status.code(), Some(2), "{damage}: {}", stderr(&out));
        assert!(
            stdout(&out).contains("REVIEW_ROUND_CAP"),
            "{damage}: {}",
            stdout(&out)
        );
    }
}

/// context.status.70 (0.18 D3): a shipped subject whose gate went red
/// after it shipped (an unattested, unreviewed new scenario and an open
/// blocker) is flagged with what the ship guard would refuse, per
/// failure class, and its one step is the reopen command, which parses
/// and, followed, reopens it; the flag and the reopen step are then gone.
#[test]
fn context_status_70_a_shipped_subject_whose_gate_is_red_is_flagged_and_its_step_is_the_reopen() {
    let dir = repo();
    ship_ready(dir.path());
    write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));
    assert!(
        run(
            dir.path(),
            &["subjects", "move", "demo-subject", "--to", "shipped"]
        )
        .status
        .success()
    );
    assert!(
        subject(&status_json(dir.path()), "demo-subject")
            .get("red")
            .is_none(),
        "a green shipped subject is not flagged"
    );

    seed_blocker(dir.path(), "c-demo-subject");
    seed_scenario(
        dir.path(),
        "world.demo.03",
        Some("demo-subject"),
        Some("failure"),
    );
    let report = status_json(dir.path());
    let red = "1 uncovered-cell (first: world.demo.03), 1 unreviewed-promotion (first: world.demo.03), 1 open-blocker (first: c-demo-subject#1.1)";
    assert_eq!(
        subject(&report, "demo-subject")["red"],
        serde_json::json!(red.split(", ").collect::<Vec<_>>())
    );
    let reopen = "canon subjects move demo-subject --to verifying --reason \"<why it reopens>\" --actor <unit> --session <session>";
    assert_eq!(commands(&report), [reopen]);

    let out = run(
        dir.path(),
        &[
            "subjects",
            "move",
            "demo-subject",
            "--to",
            "verifying",
            "--reason",
            "follow-up: a blocker and a new failure path",
            "--actor",
            "impl-agent",
        ],
    );
    assert!(
        out.status.success(),
        "the suggested reopen goes through: {}",
        stderr(&out)
    );
    let report = status_json(dir.path());
    assert_eq!(subject(&report, "demo-subject")["status"], "verifying");
    assert!(subject(&report, "demo-subject").get("red").is_none());
    assert!(
        !commands(&report).iter().any(|c| c.contains("--reason")),
        "{report}"
    );
}

/// context.status.70: the red flag reads the ship guard's own inputs. A
/// refuted audit (`false-success`) makes a shipped subject red; an open
/// blocker under a `require_review` without `block_on_findings` does
/// not, as it does not refuse shipping.
#[test]
fn context_status_70_the_red_flag_follows_the_ship_guard_audits_in_blockers_only_when_they_block() {
    let dir = repo();
    ship_ready(dir.path());
    write_policy(
        dir.path(),
        "lint:\n  rules:\n    review-missing: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
    );
    write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));
    let out = run(
        dir.path(),
        &["subjects", "move", "demo-subject", "--to", "shipped"],
    );
    assert!(out.status.success(), "{}", stderr(&out));

    seed_blocker(dir.path(), "c-demo-subject");
    let report = status_json(dir.path());
    assert!(
        subject(&report, "demo-subject").get("red").is_none(),
        "a blocker that does not refuse shipping does not make the gate red: {report}"
    );
    assert_eq!(
        subject(&report, "demo-subject")["openBlockers"],
        1,
        "status still counts it"
    );

    let envelope = Envelope::current(
        RecordKind::Evidence,
        Utc::now(),
        actor("auditor-1", "auditor"),
    )
    .with_activity(RecordActivity::Audit);
    let audit = EvidenceRecord::new(
        envelope,
        None,
        Some(ScenarioId::parse("world.demo.01").unwrap()),
        None,
        EvidenceVerdict::Divergent,
    )
    .with_project_id(ProjectId::parse("demo").unwrap())
    .with_audit(EvidenceAudit {
        evaluator_id: "auditor-1".into(),
        evaluator_version: "1.0.0".into(),
        evaluator_digest: "a".repeat(64),
        result: AuditResult::Refuted,
    });
    ledger(dir.path()).write(&audit).unwrap();
    let report = status_json(dir.path());
    assert_eq!(
        subject(&report, "demo-subject")["red"],
        serde_json::json!(["1 false-success (first: world.demo.01)"]),
        "{report}"
    );
    assert_eq!(
        commands(&report)[0],
        "canon subjects move demo-subject --to verifying --reason \"<why it reopens>\" --actor <unit> --session <session>"
    );
    let out = run(
        dir.path(),
        &[
            "subjects",
            "move",
            "demo-subject",
            "--to",
            "verifying",
            "--reason",
            "follow-up: the audit refuted run.01",
            "--actor",
            "impl-agent",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let out = run(
        dir.path(),
        &["subjects", "move", "demo-subject", "--to", "shipped"],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "the ship guard refuses on the same gap: {}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("false-success world.demo.01"),
        "{}",
        stderr(&out)
    );
}

/// context.status.61: a ship-ready subject whose newest adopted change's
/// brief.md carries no `Approved:` line gets the one human step and no
/// move-on; a subject with no change at all has no brief to answer, so it
/// gets no human step and its brief line is an advisory.
#[test]
fn context_status_61_an_unapproved_brief_is_the_only_human_step_and_blocks_the_move_on() {
    let dir = repo();
    ship_ready(dir.path());
    write_brief(
        dir.path(),
        "c-demo-subject",
        "Status: draft, awaiting the human.\n",
    );
    seed_subject(dir.path(), "bare-subject", SubjectStatus::Building, &[]);
    seed_scenario(
        dir.path(),
        "world.bare.01",
        Some("bare-subject"),
        Some("failure"),
    );
    seed_evidence(dir.path(), "world.bare.01", EvidenceVerdict::Faithful);

    let report = status_json(dir.path());
    assert_eq!(human_steps(&report), ["demo-subject"], "{report}");
    assert!(
        commands(&report)
            .iter()
            .all(|c| !c.starts_with("canon subjects move demo-subject")),
        "no move-on without an approved brief: {report}"
    );
    assert!(
        report["next"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["why"].as_str().unwrap().starts_with("demo-subject"))
            .all(|n| n["actor"] == "human"),
        "the human step is the subject's only step: nothing is built or attested before the answer: {report}"
    );
    assert!(
        report["next"].as_array().unwrap().iter().any(
            |n| n["actor"] == "agent" && n["why"].as_str().unwrap().starts_with("bare-subject")
        ),
        "nothing to answer withholds nothing: the subject with no change gets the agent's next step: {report}"
    );
    let whys: Vec<&str> = report["next"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["actor"] == "human")
        .map(|n| n["why"].as_str().unwrap())
        .collect();
    assert!(
        whys[0].contains(".canon/changes/c-demo-subject/brief.md"),
        "{}",
        whys[0]
    );
    for why in &whys {
        assert!(
            why.contains("`canon briefs approve ") && why.contains("--approver"),
            "{why}"
        );
    }
    let demo = subject(&report, "demo-subject");
    assert_eq!(
        demo["briefs"],
        serde_json::json!([{"status": "unapproved", "enforced": true, "change": "c-demo-subject", "brief": ".canon/changes/c-demo-subject/brief.md", "briefExists": true, "heldScenarios": 2}]),
        "the one change with no approved scope yet awaits its first approval, with no reason"
    );
    assert_eq!(
        subject(&report, "bare-subject")["briefs"],
        serde_json::json!([{"status": "unapproved", "enforced": false, "briefExists": false}])
    );
}

/// context.status.60: the brief is approved when the subject's newest
/// adopted change's canon brief.md has a line starting `Approved:` (indent
/// allowed); status shows that change, its brief.md and the recorded
/// words, for building, verifying and shipped subjects only.
#[test]
fn context_status_60_status_reads_the_approval_from_the_changes_brief() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(
        dir.path(),
        "demo-subject",
        SubjectStatus::Building,
        &["c-first", "c-second"],
    );
    write_brief(dir.path(), "c-first", "No approval here.\n");
    write_brief(dir.path(), "c-second", &format!("  {APPROVED}\n"));
    seed_approved_subject(dir.path(), "done-subject", SubjectStatus::Shipped);
    seed_subject(dir.path(), "early-subject", SubjectStatus::Specced, &[]);

    let report = status_json(dir.path());
    let words = APPROVED.strip_prefix("Approved: ").unwrap();
    assert_eq!(
        subject(&report, "demo-subject")["briefs"],
        serde_json::json!([{"status": "approved", "reason": "approved", "enforced": false, "change": "c-second", "brief": ".canon/changes/c-second/brief.md", "briefExists": true, "approval": words}]),
        "the change with an approval line is the one the subject answers for; the never-approved one is a pending draft"
    );
    assert_eq!(
        subject(&report, "demo-subject")["pendingDrafts"],
        serde_json::json!(["c-first"]),
        "{report}"
    );
    assert_eq!(
        subject(&report, "done-subject")["briefs"],
        serde_json::json!([{"status": "approved", "reason": "approved", "enforced": false, "change": "c-done-subject", "brief": ".canon/changes/c-done-subject/brief.md", "briefExists": true, "approval": words}]),
        "a shipped subject shows its brief in full"
    );
    assert!(
        subject(&report, "early-subject").get("briefs").is_none(),
        "a specced subject carries no briefs field"
    );
    assert_eq!(
        human_steps(&report),
        ["demo-subject"],
        "only the pending draft is reported to the human: {report}"
    );
}

/// context.status.63: only a line that starts with `Approved:`, says
/// something, and sits outside HTML comments and fenced code blocks
/// approves. Each case runs in its own repo with one subject, so its
/// report stays under the `next` cap and its human step is checked
/// exactly; the controls prove a comment or fence that has closed does
/// not hide a later approval.
#[test]
fn context_status_63_a_line_that_only_mentions_approval_does_not_approve() {
    let refused = [
        ("empty", "Approved:\n".to_string()),
        ("mid-line", "Status: Approved: by the agent\n".to_string()),
        (
            "comment-one-line",
            "<!-- Approved: Journey 2026-10-11 -->\n".to_string(),
        ),
        ("comment-multi-line", format!("<!--\n{APPROVED}\n-->\n")),
        (
            "comment-opened-mid-line",
            format!("Draft notes <!-- not yet:\n{APPROVED}\n-->\n"),
        ),
        ("fence-backtick", format!("```\n{APPROVED}\n```\n")),
        ("fence-tilde", format!("~~~md\n{APPROVED}\n~~~\n")),
        (
            "fence-nested",
            format!("````\n```\n{APPROVED}\n```\n````\n"),
        ),
        ("fence-unclosed", format!("```\n{APPROVED}\n")),
    ];
    let accepted = [
        (
            "after-comment",
            format!("<!-- a note -->\n<!--\nmore\n-->\n{APPROVED}\n"),
        ),
        (
            "after-fence",
            format!("```\nApproved: in code\n```\n{APPROVED}\n"),
        ),
    ];
    // One building subject adopting `c-<case>`, whose brief.md is `body`.
    let report_for = |case: &str, body: &str| {
        let dir = repo();
        write_policy(dir.path(), FULL_POLICY);
        seed_subject(
            dir.path(),
            "demo-subject",
            SubjectStatus::Building,
            &[&format!("c-{case}")],
        );
        write_brief(dir.path(), &format!("c-{case}"), body);
        let report = status_json(dir.path());
        assert_eq!(
            report["nextOmitted"], 0,
            "{case}: the report stays under the next cap: {report}"
        );
        report
    };

    for (case, body) in &refused {
        let report = report_for(case, body);
        assert_eq!(
            brief(&report, "demo-subject")["status"],
            "unapproved",
            "{case} must not approve:\n{body}"
        );
        let humans: Vec<&Value> = report["next"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["actor"] == "human")
            .collect();
        assert_eq!(humans.len(), 1, "{case}: exactly one human step: {report}");
        assert!(
            humans[0]["why"]
                .as_str()
                .unwrap()
                .starts_with("demo-subject: "),
            "{case}: the step is the subject's: {report}"
        );
        assert!(
            humans[0]["why"]
                .as_str()
                .unwrap()
                .contains(&format!(".canon/changes/c-{case}/brief.md")),
            "{case}: {report}"
        );
    }
    for (case, body) in &accepted {
        let report = report_for(case, body);
        assert_eq!(
            brief(&report, "demo-subject")["status"],
            "approved",
            "{case} must approve:\n{body}"
        );
        assert!(
            human_steps(&report).is_empty(),
            "{case}: an approved brief asks no human: {report}"
        );
    }
}

/// context.status.65: a fix stays inside the approved change, so
/// a newer adopted change is a new scope. An approval on an older change
/// does not cover it: status names the newest change and asks for the
/// human. While no scenario is tagged for that change it is a pending
/// draft, marked as not yet part of the scope, and the ship step stays.
#[test]
fn context_status_65_an_older_changes_approval_does_not_cover_a_newer_change() {
    let dir = repo();
    ship_ready(dir.path());
    write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));
    seed_subject(
        dir.path(),
        "demo-subject",
        SubjectStatus::Verifying,
        &["c-demo-subject", "c-scope-two"],
    );
    write_brief(
        dir.path(),
        "c-scope-two",
        "A new scope, not yet approved.\n",
    );
    seed_subject(
        dir.path(),
        "other-subject",
        SubjectStatus::Building,
        &["c-other-old", "c-other-new"],
    );
    write_brief(dir.path(), "c-other-old", &format!("{APPROVED}\n"));

    let report = status_json(dir.path());
    assert_eq!(
        subject(&report, "demo-subject")["briefs"],
        serde_json::json!([{"status": "approved", "reason": "approved", "enforced": false, "change": "c-demo-subject", "brief": ".canon/changes/c-demo-subject/brief.md", "briefExists": true, "approval": APPROVED.strip_prefix("Approved: ").unwrap()}]),
        "the older change's approval is the subject's whole answered scope"
    );
    assert_eq!(
        subject(&report, "other-subject")["pendingDrafts"],
        serde_json::json!(["c-other-new"]),
        "a draft with no brief is a pending draft too: {report}"
    );
    assert_eq!(
        human_steps(&report),
        ["demo-subject"],
        "a change with no brief has no brief to answer: {report}"
    );
    // The newest change is a pending draft: no scenario is tagged for it, so
    // the subject is still shipped for its approved scope and says why.
    assert_eq!(
        subject(&report, "demo-subject")["pendingDrafts"],
        serde_json::json!(["c-scope-two"]),
        "{report}"
    );
    assert!(
        commands(&report)
            .iter()
            .any(|c| c.starts_with("canon subjects move demo-subject")),
        "a pending draft does not withhold the ship step: {report}"
    );
    let why = |id: &str| {
        report["next"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["actor"] == "human" && n["why"].as_str().unwrap().starts_with(id))
            .unwrap()["why"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(
        why("demo-subject").contains(".canon/changes/c-scope-two/brief.md"),
        "{}",
        why("demo-subject")
    );
}

/// context.status.64 (0.17 D3, 0.54): a change from an external plan is answered in a canon brief that points at it: the brief
/// carries the approval and its `Source:` line, with or without plan sources, and status never edits the external document. A
/// change with no canon brief is not enforced (the external plan is not looked for).
#[test]
fn context_status_64_an_external_change_is_answered_in_a_canon_brief_that_points_at_it() {
    let dir = repo();
    let plans = "plans:\n  sources:\n    - dialect: superpowers\n      root: docs/plans\n";
    std::fs::write(
        dir.path().join("canon.yaml"),
        format!("{CANON_YAML}{plans}"),
    )
    .unwrap();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(
        dir.path(),
        "live-subject",
        SubjectStatus::Building,
        &["c-live"],
    );
    seed_subject(
        dir.path(),
        "old-subject",
        SubjectStatus::Shipped,
        &["c-old"],
    );
    // The old change's canon brief points at its external plan and holds
    // the approval.
    let plan = dir.path().join("docs/plans/c-old.md");
    std::fs::create_dir_all(plan.parent().unwrap()).unwrap();
    std::fs::write(
        &plan,
        "# Old Implementation Plan\n\n**Goal:** Seeded.\n\n### Task 1: Do it\n- [ ] step\n",
    )
    .unwrap();
    let external_before = std::fs::read(&plan).unwrap();
    write_brief(
        dir.path(),
        "c-old",
        &format!("Source: docs/plans/c-old.md\n\n{APPROVED}\n"),
    );

    let report = status_json(dir.path());
    assert_eq!(
        subject(&report, "live-subject")["briefs"],
        serde_json::json!([{"status": "unapproved", "enforced": false, "change": "c-live", "briefExists": false}]),
        "a change with no canon brief is not enforced: {report}"
    );
    let words = APPROVED.strip_prefix("Approved: ").unwrap();
    assert_eq!(
        subject(&report, "old-subject")["briefs"],
        serde_json::json!([{"status": "approved", "reason": "approved", "enforced": false, "change": "c-old", "brief": ".canon/changes/c-old/brief.md", "briefExists": true, "source": "docs/plans/c-old.md", "approval": words}]),
        "{report}"
    );
    assert!(
        report["next"]
            .as_array()
            .unwrap()
            .iter()
            .all(|n| n["actor"] != "human"),
        "no human step is asked for a change with no brief: {report}"
    );
    assert_eq!(
        std::fs::read(&plan).unwrap(),
        external_before,
        "status never edits an external plan"
    );

    std::fs::write(
        dir.path().join("canon.yaml"),
        format!("{CANON_YAML}plans:\n  sources: []\n"),
    )
    .unwrap();
    let report = status_json(dir.path());
    assert_eq!(
        brief(&report, "old-subject")["status"],
        "approved",
        "the canon brief needs no plan source: {report}"
    );
}

/// context.status.04: untagged scenarios are listed as unowned, and the
/// last step is tagging them and running `canon status` again (it
/// re-indexes the edit), never `canon inventory sync`.
#[test]
fn context_status_04_status_lists_scenarios_no_subject_owns() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Proposed, &[]);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("failure"),
    );
    seed_scenario(dir.path(), "world.loose.01", None, None);
    seed_scenario(dir.path(), "world.loose.02", None, None);

    let report = status_json(dir.path());
    assert_eq!(
        report["unowned"],
        serde_json::json!(["world.loose.01", "world.loose.02"])
    );
    let next = report["next"].as_array().unwrap();
    let last = next.last().unwrap();
    assert_eq!(last["command"], "canon status");
    let why = last["why"].as_str().unwrap();
    assert!(why.contains("world.loose.01"), "{last}");
    assert!(
        !why.contains("sync"),
        "status re-indexes the edit itself: {last}"
    );
}

#[test]
fn status_warns_when_no_policy_enforces_coverage() {
    let dir = repo();
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Building, &[]);
    seed_scenario(dir.path(), "world.demo.01", Some("demo-subject"), None);

    let report = status_json(dir.path());
    assert_eq!(report["policy"]["present"], false);
    assert!(report["policy"]["lint"].is_null());
    let warnings = report["warnings"].as_array().unwrap();
    assert!(!warnings.is_empty(), "{report}");

    write_policy(dir.path(), "trust_required:\n  p1: human\n");
    let report = status_json(dir.path());
    assert_eq!(report["policy"]["present"], true);
    assert!(
        !report["warnings"].as_array().unwrap().is_empty(),
        "{report}"
    );
}

#[test]
fn status_reports_an_unreadable_canon_yaml_and_is_unverifiable() {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("canon.yaml"), "storage:\n  mode: [local\n").unwrap();

    // Nothing could be counted: the report is still printed, and the exit is 1 (D3), never a silent 0.
    let out = run(dir.path(), &["status", "--json"]);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    let report: Value =
        serde_json::from_str(&stdout(&out)).expect("status --json prints one JSON object");
    assert_eq!(report["ok"], false, "{report}");
    assert_eq!(report["error"]["code"], "UNVERIFIABLE", "{report}");
    assert!(
        !report["data"]["warnings"].as_array().unwrap().is_empty(),
        "{report}"
    );
    assert_eq!(
        report["meta"]["coverage"]["skipped"]
            .as_array()
            .map(std::vec::Vec::is_empty),
        Some(false),
        "{report}"
    );
}

#[test]
fn status_is_a_read_that_writes_nothing() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(
        dir.path(),
        "demo-subject",
        SubjectStatus::Verifying,
        &["c-demo"],
    );
    seed_scenario(dir.path(), "world.demo.01", Some("demo-subject"), None);
    seed_blocker(dir.path(), "c-demo");

    let before = snapshot(dir.path());
    for args in [&["status"][..], &["status", "--json"][..]] {
        let out = run(dir.path(), args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "gaps never fail a read: {}",
            stderr(&out)
        );
    }
    assert_eq!(
        snapshot(dir.path()),
        before,
        "status must not write any file, including .canon/audit"
    );
}

#[test]
fn status_caps_next_at_five() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    for n in 1..=7 {
        seed_approved_subject(dir.path(), &format!("subject-{n}"), SubjectStatus::Building);
    }
    seed_scenario(dir.path(), "world.demo.01", None, None);

    let report = status_json(dir.path());
    assert_eq!(report["next"].as_array().unwrap().len(), 5);
    assert_eq!(
        report["nextOmitted"], 3,
        "7 subject steps + 1 unowned step, 5 shown"
    );

    // The JSON form lists only runnable steps and the cap counts those: seven
    // steps hold a `<placeholder>`, the one runnable step is the unowned scenario's.
    let doc: Value =
        serde_json::from_str(&stdout(&run(dir.path(), &["status", "--json"]))).unwrap();
    let next = doc["meta"]["next"].as_array().unwrap();
    assert_eq!(next.len(), 1, "{doc}");
    assert_eq!(
        (&next[0]["operation"], &next[0]["arguments"]),
        (&serde_json::json!("status"), &serde_json::json!({})),
        "{doc}"
    );
    assert!(
        doc["data"].get("nextOmitted").is_none(),
        "nothing runnable is past the cap, so no `nextOmitted`: {doc}"
    );
}

/// context.status.09: a corpus the refresh cannot index (here, headers
/// with no provenance comment) leaves the index empty; status says so
/// once and names `canon inventory sync` for the reasons.
#[test]
fn context_status_09_status_on_an_unindexable_corpus_points_at_inventory_sync() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Verifying, &[]);
    seed_subject(dir.path(), "other-subject", SubjectStatus::Building, &[]);
    let feature = dir
        .path()
        .join(".canon/specs/kind=feature/area=world/demo.feature");
    std::fs::create_dir_all(feature.parent().unwrap()).unwrap();
    std::fs::write(&feature, "Feature: demo\n\n  @subject:demo-subject\n  @world.demo.01\n  Scenario: A demo\n    Given a step\n").unwrap();

    let report = status_json(dir.path());
    assert_eq!(commands(&report), ["canon inventory sync"]);
}

/// 0.14 acceptance rerun G10: with no `.feature` scenario at all, a sync
/// has nothing to index, so status says to write features and each
/// subject's scenarios instead of `canon inventory sync`.
#[test]
fn status_with_no_feature_scenarios_points_at_writing_them() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Building, &[]);

    let report = status_json(dir.path());
    let commands = commands(&report);
    assert_eq!(
        commands,
        [
            "canon features create --id <area>.<surface> --title \"<feature>\" --actor <unit> --session <session>",
            "canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject demo-subject --case happy --actor <unit> --session <session>"
        ],
        "{report}"
    );
    assert!(
        !commands.iter().any(|c| c.contains("inventory sync")),
        "{report}"
    );
    for command in &commands {
        assert_suggestion_parses_and_names_the_unit(command);
    }
}

/// context.status.66: a `proposed` subject whose newest adopted change
/// has an unapproved brief.md shows its brief, and the human step is
/// its only step: nothing starts the work before the human answers.
/// Approving the brief brings the feature and scenario steps back.
#[test]
fn context_status_66_a_proposed_subject_with_an_unapproved_brief_asks_only_the_human() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(
        dir.path(),
        "demo-subject",
        SubjectStatus::Proposed,
        &["c-demo-subject"],
    );
    write_brief(
        dir.path(),
        "c-demo-subject",
        "Status: draft, awaiting the human.\n",
    );

    let report = status_json(dir.path());
    assert_eq!(
        subject(&report, "demo-subject")["briefs"],
        serde_json::json!([{"status": "unapproved", "enforced": true, "change": "c-demo-subject", "brief": ".canon/changes/c-demo-subject/brief.md", "briefExists": true}])
    );
    assert_eq!(human_steps(&report), ["demo-subject"], "{report}");
    assert_eq!(
        report["next"].as_array().unwrap().len(),
        1,
        "the human step is the only step: {report}"
    );
    let text = stdout(&run(dir.path(), &["status"]));
    assert!(
        !text.contains("canon features create") && !text.contains("canon scenarios create"),
        "{text}"
    );

    write_brief(dir.path(), "c-demo-subject", &format!("{APPROVED}\n"));
    let report = status_json(dir.path());
    assert_eq!(
        brief(&report, "demo-subject")["status"],
        "approved",
        "{report}"
    );
    assert!(human_steps(&report).is_empty(), "{report}");
    assert_eq!(
        commands(&report),
        [
            "canon features create --id <area>.<surface> --title \"<feature>\" --actor <unit> --session <session>",
            "canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject demo-subject --case happy --actor <unit> --session <session>"
        ],
        "{report}"
    );
}

/// context.status.67: a `proposed` subject with no brief to answer (no
/// adopted change, or a change with no brief) keeps the steps it
/// had, with no brief field; and showing a `proposed` subject's brief
/// adds no transition check: its `proposed → specced` move succeeds
/// with an unapproved brief and prints nothing about it.
#[test]
fn context_status_67_a_proposed_subject_with_no_brief_keeps_its_steps_and_its_brief_adds_no_transition_check()
 {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "bare-subject", SubjectStatus::Proposed, &[]);
    seed_subject(
        dir.path(),
        "draft-subject",
        SubjectStatus::Proposed,
        &["c-draft"],
    );

    let report = status_json(dir.path());
    for id in ["bare-subject", "draft-subject"] {
        assert!(
            subject(&report, id).get("brief").is_none(),
            "{id} has no brief to show: {report}"
        );
    }
    assert!(human_steps(&report).is_empty(), "{report}");
    assert_eq!(
        commands(&report),
        [
            "canon features create --id <area>.<surface> --title \"<feature>\" --actor <unit> --session <session>",
            "canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject bare-subject --case happy --actor <unit> --session <session>",
            "canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject draft-subject --case happy --actor <unit> --session <session>",
        ],
        "{report}"
    );
    assert!(!stdout(&run(dir.path(), &["status"])).contains("brief:"));

    seed_subject(
        dir.path(),
        "held-subject",
        SubjectStatus::Proposed,
        &["c-held"],
    );
    write_brief(dir.path(), "c-held", "Status: draft, awaiting the human.\n");
    seed_scenario(
        dir.path(),
        "world.held.01",
        Some("held-subject"),
        Some("failure"),
    );
    let out = run(
        dir.path(),
        &[
            "subjects",
            "move",
            "held-subject",
            "--to",
            "specced",
            "--actor",
            "lead",
        ],
    );
    assert!(
        out.status.success(),
        "the move to specced does not read the brief: {}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("brief"), "{}", stderr(&out));
}

/// context.status.68: readers refresh the scenario index themselves, so
/// no step names `canon inventory sync`, `canon format` or `canon ingest
/// plans`: the empty subject's step just says to specify it, and the
/// unowned step is `canon status`, after tagging.
#[test]
fn context_status_68_no_step_names_a_sync_while_readers_refresh() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_subject(dir.path(), "demo-subject", SubjectStatus::Building, &[]);
    seed_subject(dir.path(), "empty-subject", SubjectStatus::Building, &[]);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("failure"),
    );
    seed_scenario(dir.path(), "world.loose.01", None, None);

    let report = status_json(dir.path());
    assert_eq!(report["nextOmitted"], 0, "{report}");
    let steps = report["next"].as_array().unwrap();
    assert!(
        steps.iter().any(|n| n["command"]
            .as_str()
            .unwrap()
            .contains("--subject empty-subject")),
        "{report}"
    );
    let unowned = steps.last().unwrap();
    assert_eq!(unowned["command"], "canon status", "{report}");
    for step in steps {
        let line = format!(
            "{} {}",
            step["command"].as_str().unwrap(),
            step["why"].as_str().unwrap()
        );
        for bookkeeping in ["inventory sync", "canon format", "ingest-plans"] {
            assert!(
                !line.contains(bookkeeping),
                "no step names `{bookkeeping}`: {step}"
            );
        }
    }
}

/// context.status.69: the evidence step's reason names `canon gate
/// promote` only when `canon.yaml` keeps writes staged (`manual`, or no
/// `write:` key); under `auto` the attestation is final.
#[test]
fn context_status_69_the_evidence_step_names_gate_promote_only_when_writes_stay_staged() {
    let dir = repo();
    write_policy(dir.path(), FULL_POLICY);
    seed_approved_subject(dir.path(), "demo-subject", SubjectStatus::Building);
    seed_scenario(
        dir.path(),
        "world.demo.01",
        Some("demo-subject"),
        Some("failure"),
    );
    let evidence_why = |dir: &Path| {
        let report = status_json(dir);
        let step = report["next"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| {
                n["command"]
                    .as_str()
                    .unwrap()
                    .starts_with("canon evidence add")
            })
            .cloned();
        step.unwrap_or_else(|| panic!("{report}"))["why"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let stages = |dir: &Path| evidence_why(dir).contains("canon gate promote");
    assert!(stages(dir.path()), "no write section is manual");
    std::fs::write(
        dir.path().join("canon.yaml"),
        format!("{CANON_YAML}write:\n  promote: manual\n"),
    )
    .unwrap();
    assert!(stages(dir.path()));
    std::fs::write(
        dir.path().join("canon.yaml"),
        format!("{CANON_YAML}write:\n  promote: auto\n"),
    )
    .unwrap();
    assert!(!stages(dir.path()));
}

/// context.status.80: the policy level is the level line's level when it
/// names a known one, else the level its lint rules match exactly,
/// else `custom`; `null` without a policy.
#[test]
fn context_status_80_status_names_the_policy_level_from_its_line_else_its_sections_else_custom() {
    let light = "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
    let standard = "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n";
    for (policy, level) in [
        (
            format!("# canon policy level: light\n{FULL_POLICY}"),
            "light",
        ),
        (
            format!("# a note\n#\n# canon policy level: standard\n{light}"),
            "standard",
        ),
        (
            format!("# canon policy level: extreme\n{FULL_POLICY}"),
            "strict",
        ),
        (FULL_POLICY.to_string(), "strict"),
        (standard.to_string(), "standard"),
        (light.to_string(), "light"),
        (light.replace("scope: all", "scope: [building]"), "custom"),
        (
            format!(
                "{FULL_POLICY}    audit-missing: {{ level: error, options: {{ rate: 0.5 }} }}\n"
            ),
            "custom",
        ),
        (format!("{FULL_POLICY}    ci-run: error\n"), "custom"),
        (
            format!(
                "{standard}    review-missing: {{ level: error, options: {{ distinct_actor: false }} }}\n"
            ),
            "custom",
        ),
        ("lint: {}\n".to_string(), "custom"),
        (format!("{light}# canon policy level: strict\n"), "light"),
    ] {
        let dir = repo();
        write_policy(dir.path(), &policy);
        assert_eq!(
            status_json(dir.path())["policy"]["level"],
            level,
            "{policy}"
        );
        let human = stdout(&run(dir.path(), &["status"]));
        assert!(
            human.contains(&format!("\n  level: {level}")),
            "{policy}\n{human}"
        );
    }
    let dir = repo();
    assert_eq!(status_json(dir.path())["policy"]["level"], Value::Null);
    assert!(!stdout(&run(dir.path(), &["status"])).contains("level:"));
}
