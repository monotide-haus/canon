//! `canon divergence accept` (0.22 D1, issue #78) through the real binary:
//! a reviewer's tracked acceptance of a divergent scenario lets its subject
//! ship, stays listed by `status` and `gate check`, and lapses on new
//! evidence or at its expiry. Records are seeded straight into the ledger,
//! as `tests/subject.rs` does, so the evidence's actor and session are the
//! test's to choose.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::Path;
use std::process::Output;

use canon_model::{
    Actor, Divergence, DivergenceFields, DivergenceStatus, Envelope, EvidenceRecord,
    EvidenceVerdict, ProjectId, RecordActivity, RecordKind, RoleId, ScenarioId, SessionId, Sha,
    Subject, SubjectId, SubjectStatus, TotalOrder,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration, TimeZone, Utc};
use serde_json::Value;
use tempfile::TempDir;

#[path = "support/records.rs"]
mod records;
mod support;

const CANON_YAML: &str = "storage:\n  mode: local\n  attachments: git\n";

const SCENARIO: &str = "world.demo.01";
const TRACKING: &str = "https://example.com/engine/issues/118";

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn ledger(repo: &Path) -> GitTier {
    GitTier::new(repo.join(".canon/ledger"))
}

fn role(name: &str) -> RoleId {
    RoleId::parse(name).unwrap()
}

/// A `verifying` subject owning `world.demo.01`, whose latest evidence is a
/// divergent verdict attested by `impl-agent` in session `impl-session`.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("canon.yaml"), CANON_YAML).unwrap();
    let repo = dir.path();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    std::fs::write(
        repo.join(canon_model::paths::FORMAT_FILE),
        format!("{}\n", canon_model::paths::FORMAT_VERSION),
    )
    .unwrap();
    let subject = Subject::new(
        Envelope::current(
            RecordKind::Subject,
            Utc::now(),
            Actor::new("canon", role("implementer")),
        ),
        SubjectId::parse("demo-subject").unwrap(),
        "Seeded",
        "s",
        "dev",
        SubjectStatus::Verifying,
        role("implementer"),
    );
    ledger(repo).write(&subject).unwrap();
    support::declare_scenario(repo, "demo", SCENARIO, Some("demo-subject"));
    attest(repo, EvidenceVerdict::Divergent);
    dir
}

fn attest(repo: &Path, verdict: EvidenceVerdict) {
    attest_binding(repo, verdict, None);
}

/// Attest the scenario, optionally binding one file (a different check).
fn attest_binding(repo: &Path, verdict: EvidenceVerdict, binding: Option<&str>) {
    let actor = Actor::new("impl-agent", role("implementer"))
        .with_session(SessionId::parse("impl-session").unwrap());
    let mut record = EvidenceRecord::new(
        Envelope::current(RecordKind::Evidence, Utc::now(), actor)
            .with_activity(RecordActivity::Verification),
        None,
        Some(ScenarioId::parse(SCENARIO).unwrap()),
        None,
        verdict,
    )
    .with_project_id(ProjectId::parse("demo").unwrap());
    if let Some(path) = binding {
        record.attachments.push(canon_model::EvidenceAttachment {
            path: path.to_string(),
            sha256: "a".repeat(64),
            format: None,
            case: None,
            outcome: None,
            test_file: None,
            test_symbol: None,
        });
    }
    ledger(repo).write(&record).unwrap();
}

/// What was done to a line, and the line after it.
type Damage = (&'static str, fn(&str) -> String);

/// `text` with the string of `field` replaced.
fn with_field(text: &str, field: &str, value: &str) -> String {
    let key = format!("\"{field}\":\"");
    let start = text.find(&key).unwrap() + key.len();
    let end = start + text[start..].find('"').unwrap();
    format!("{}{value}{}", &text[..start], &text[end..])
}

const DAMAGES: [Damage; 5] = [
    ("cut off", |text| text[..text.len() / 2].to_string()),
    ("made older", |text| {
        with_field(text, "at", "2020-01-01T00:00:00Z")
    }),
    ("without a time", |text| with_field(text, "at", "yesterday")),
    ("of another scenario", |text| {
        with_field(text, "scenario_id", "world.demo.02")
    }),
    ("of another role", |text| {
        with_field(text, "role", "operator")
    }),
];

/// An older faithful verdict that stays in the ledger beside a newer divergent one: the file of the newer.
fn faithful_then_divergent(repo: &Path) -> std::path::PathBuf {
    let files = || {
        let below = repo.join(".canon/ledger/kind=evidence");
        std::fs::read_dir(below)
            .into_iter()
            .flatten()
            .flat_map(|month| std::fs::read_dir(month.unwrap().path()).unwrap())
            .map(|file| file.unwrap().path())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let evidence = |scenario: &str, verdict| {
        let actor = Actor::new("impl-agent", role("implementer"))
            .with_session(SessionId::parse("impl-session").unwrap());
        EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, Utc::now(), actor)
                .with_activity(RecordActivity::Verification),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            verdict,
        )
        .with_project_id(ProjectId::parse("demo").unwrap())
    };
    let faithful = EvidenceVerdict::Faithful;
    ledger(repo)
        .write_batch(&[
            &evidence(SCENARIO, faithful),
            &evidence("world.other.01", faithful),
        ])
        .unwrap();
    let before = files();
    attest(repo, EvidenceVerdict::Divergent);
    let after = files();
    assert_eq!(
        (before.len(), after.len()),
        (1, 2),
        "both lie in the ledger"
    );
    after.difference(&before).next().unwrap().clone()
}

/// A verdict nobody can read is no reason to go back to the one before it.
#[test]
fn evidence_storage_15_a_newest_verdict_that_does_not_read_stops_the_ship() {
    for (damage, break_it) in DAMAGES {
        let dir = repo();
        let repo = dir.path();
        let file = faithful_then_divergent(repo);
        let whole = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, break_it(&whole)).unwrap();

        let place = format!("{}:1", file.file_name().unwrap().to_str().unwrap());
        let said = out(&canon(repo, &["gate", "check"]));
        assert!(said.contains(&place), "{damage}: {said}");
        for more in [&[][..], &["--override-reason", "the owner says so"]] {
            let args = ["subjects", "move", "demo-subject", "--to", "shipped"];
            let refused = canon(repo, &[&args, more].concat());
            let said = out(&refused);
            assert_eq!(refused.status.code(), Some(2), "{damage}: {said}");
            assert!(said.contains(&place), "{damage}: {said}");
        }

        // mended, the newest verdict counts again; once it is faithful the subject ships
        std::fs::write(&file, &whole).unwrap();
        let said = out(&ship(repo));
        assert!(!said.contains(&place), "{damage}: {said}");
        assert!(
            said.contains("latest verdict is divergent"),
            "{damage}: {said}"
        );
        attest(repo, EvidenceVerdict::Faithful);
        let shipped = ship(repo);
        assert!(shipped.status.success(), "{damage}: {}", out(&shipped));
    }
}

#[test]
fn evidence_storage_16_nothing_is_decided_on_an_older_verdict() {
    let dir = repo();
    let repo = dir.path();
    for args in [
        &["init", "-q"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "a",
        ],
    ] {
        let git = std::process::Command::new("git")
            .current_dir(repo)
            .args(args)
            .status();
        assert!(git.unwrap().success(), "git {args:?}");
    }
    let file = faithful_then_divergent(repo);
    let whole = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, &whole[..40]).unwrap();
    let audit = [
        "evidence",
        "audit",
        SCENARIO,
        "--project",
        "demo",
        "--ref",
        "run 42",
        "--role",
        "auditor",
        "--actor",
        "auditor-1",
        "--evaluator",
        "auditor-1",
        "--evaluator-version",
        "1.4.0",
        "--evaluator-digest",
        &"0f".repeat(32),
        "--audit-result",
        "confirmed",
    ];
    let place = format!("{}:1", file.file_name().unwrap().to_str().unwrap());
    let held = || -> Vec<_> {
        records::files_below(&repo.join(".canon/ledger"))
            .into_iter()
            .map(|path| (std::fs::read(&path).unwrap(), path))
            .collect()
    };
    let before = held();
    for refused in [canon(repo, &audit), accept(repo, &[])] {
        let said = out(&refused);
        assert_eq!(refused.status.code(), Some(2), "{said}");
        assert!(said.contains("RECORD_CORRUPT"), "{said}");
        assert!(said.contains(&place), "{said}");
        assert_eq!(held(), before, "{said}");
    }
    std::fs::write(&file, &whole).unwrap();
    for done in [canon(repo, &audit), accept(repo, &[])] {
        assert!(done.status.success(), "{}", out(&done));
    }
}

/// `canon divergence accept` with the defaults below; each `(flag, value)` in
/// `overrides` replaces that flag's default (`--scenario` adds another).
fn accept(repo: &Path, overrides: &[(&str, &str)]) -> Output {
    let mut flags: Vec<(&str, &str)> = vec![
        ("--project", "demo"),
        ("--reason", "the engine drops the event"),
        ("--tracking", TRACKING),
        ("--role", "reviewer"),
        ("--actor", "reviewer-2"),
        ("--session", "review-session"),
    ];
    let mut ids: Vec<&str> = vec![SCENARIO];
    for (flag, value) in overrides {
        if *flag == "--scenario" {
            ids.push(value);
            continue;
        }
        match flags.iter_mut().find(|(f, _)| f == flag) {
            Some(slot) => slot.1 = value,
            None => flags.push((flag, value)),
        }
    }
    let mut args = vec!["divergences", "accept"];
    args.extend(ids);
    for (flag, value) in &flags {
        args.extend([*flag, *value]);
    }
    canon(repo, &args)
}

fn ship(repo: &Path) -> Output {
    canon(
        repo,
        &["subjects", "move", "demo-subject", "--to", "shipped"],
    )
}

fn accepted_line() -> String {
    format!("accepted-divergence {SCENARIO} — {TRACKING}")
}

/// A divergent verdict blocks shipping, and the refusal names both ways out.
#[test]
fn a_divergent_verdict_blocks_shipping_and_the_hint_names_both_ways_out() {
    let dir = repo();
    let json = canon(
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
    assert_eq!(json.status.code(), Some(2), "{}", out(&json));
    let body: Value = serde_json::from_slice(&json.stdout).expect("JSON error on stdout");
    assert_eq!(body["error"]["code"], "SUBJECT_APPROVAL_REQUIRED");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("uncovered-cell world.demo.01"),
        "{body}"
    );
    let hint = body["error"]["hint"]["text"]
        .as_str()
        .expect("the refusal carries a hint");
    assert!(
        hint.contains("canon divergences accept world.demo.01 --project demo"),
        "{hint}"
    );
}

/// A reviewer's acceptance lets the subject ship; `status` and `gate check`
/// still list the gap with its tracking reference and expiry.
#[test]
fn an_accepted_divergence_ships_and_stays_listed_in_status_and_gate_check() {
    let dir = repo();
    let repo = dir.path();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );

    let before = canon(repo, &["gate", "check"]);
    assert_eq!(before.status.code(), Some(1), "{}", out(&before));
    assert!(
        out(&before).contains("uncovered-cell world.demo.01"),
        "{}",
        out(&before)
    );
    assert!(
        out(&before).contains("canon divergences accept"),
        "the gate line names the way out: {}",
        out(&before)
    );

    let accepted = accept(repo, &[("--expiry", "2999-01-01")]);
    assert!(accepted.status.success(), "{}", out(&accepted));

    let gate = canon(repo, &["gate", "check"]);
    assert!(
        !out(&gate).contains("uncovered-cell world.demo.01"),
        "an accepted gap is covered: {}",
        out(&gate)
    );
    assert!(
        out(&gate).contains(&accepted_line()) && out(&gate).contains("2999-01-01"),
        "gate check lists it: {}",
        out(&gate)
    );

    let status = canon(repo, &["status"]);
    assert!(
        out(&status).contains(&accepted_line()) && out(&status).contains("2999-01-01"),
        "status lists it: {}",
        out(&status)
    );

    let shipped = ship(repo);
    assert!(shipped.status.success(), "{}", out(&shipped));
}

/// An acceptance without `--expiry` holds until new evidence and says so.
#[test]
fn an_acceptance_without_an_expiry_holds_until_new_evidence() {
    let dir = repo();
    assert!(accept(dir.path(), &[]).status.success());
    assert!(out(&canon(dir.path(), &["gate", "check"])).contains(&accepted_line()));
    assert!(ship(dir.path()).status.success());
}

/// The accepting reviewer must be independent of the evidence: its session refuses when it attested it
/// (even under another actor id), while a distinct non-empty session under the evidence actor (subagent cross-review)
/// is independent.
#[test]
fn acceptance_from_the_evidence_actor_or_session_is_refused() {
    let dir = repo();
    let repo = dir.path();
    let same_session = accept(repo, &[("--session", "impl-session")]);
    assert_eq!(
        same_session.status.code(),
        Some(2),
        "{}",
        out(&same_session)
    );
    assert!(
        out(&same_session).contains("DIVERGENCE_DENIED")
            && out(&same_session).contains("`impl-session`"),
        "{}",
        out(&same_session)
    );

    let same_both = accept(
        repo,
        &[("--actor", "impl-agent"), ("--session", "impl-session")],
    );
    assert_eq!(same_both.status.code(), Some(2), "{}", out(&same_both));
    assert!(
        out(&same_both).contains("DIVERGENCE_DENIED") && out(&same_both).contains("`impl-session`"),
        "{}",
        out(&same_both)
    );

    assert_eq!(
        ship(repo).status.code(),
        Some(2),
        "nothing was accepted, so the gap still blocks"
    );

    let distinct_session = accept(repo, &[("--actor", "impl-agent")]);
    assert!(
        distinct_session.status.success(),
        "{}",
        out(&distinct_session)
    );
}

/// New evidence that says something different (another verdict, or other
/// checks) ends an acceptance: the cell blocks again and the refusal says the
/// acceptance is stale. New evidence that says the same does not (0.23 D5).
#[test]
fn new_evidence_that_says_something_different_makes_the_acceptance_stale_and_blocks_again() {
    let dir = repo();
    let repo = dir.path();
    assert!(accept(repo, &[]).status.success());
    attest(repo, EvidenceVerdict::Divergent);
    assert!(
        out(&canon(repo, &["gate", "check"])).contains("accepted-divergence"),
        "the same verdict from the same checks leaves the acceptance holding"
    );

    attest_binding(repo, EvidenceVerdict::Divergent, Some("reports/other.xml"));
    let shipped = ship(repo);
    assert_eq!(shipped.status.code(), Some(2), "{}", out(&shipped));
    assert!(out(&shipped).contains("reviewer-2"), "{}", out(&shipped));
    assert!(
        out(&shipped).contains("canon divergences accept"),
        "{}",
        out(&shipped)
    );
    assert!(
        !out(&canon(repo, &["gate", "check"])).contains("accepted-divergence"),
        "a stale acceptance is not listed as covering anything"
    );

    assert!(
        accept(repo, &[]).status.success(),
        "a reviewer can accept the new evidence"
    );
    assert!(ship(repo).status.success());
}

/// An acceptance whose expiry has passed blocks again, with a hint.
#[test]
fn an_expired_acceptance_blocks_again() {
    let dir = repo();
    let repo = dir.path();
    assert!(accept(repo, &[("--expiry", "2020-01-01")]).status.success());

    let shipped = ship(repo);
    assert_eq!(shipped.status.code(), Some(2), "{}", out(&shipped));
    assert!(out(&shipped).contains("2020-01-01"), "{}", out(&shipped));
    assert!(
        out(&shipped).contains("canon divergences accept"),
        "{}",
        out(&shipped)
    );
}

/// Only a divergent verdict can be accepted, by a reviewer, with a tracking
/// reference; a batch writes nothing when one of its scenarios is refused.
#[test]
fn refusals_name_the_missing_condition_and_a_batch_writes_nothing() {
    let dir = repo();
    let repo = dir.path();

    let empty = accept(repo, &[("--tracking", " ")]);
    assert_eq!(empty.status.code(), Some(2), "{}", out(&empty));
    assert!(
        out(&empty).contains("INPUT_INVALID") && out(&empty).contains("field: /tracking"),
        "{}",
        out(&empty)
    );

    let implementer = canon(
        repo,
        &[
            "divergences",
            "accept",
            SCENARIO,
            "--project",
            "demo",
            "--reason",
            "r",
            "--tracking",
            TRACKING,
            "--actor",
            "r2",
            "--role",
            "implementer",
        ],
    );
    assert_eq!(implementer.status.code(), Some(2), "{}", out(&implementer));
    assert!(
        out(&implementer).contains("DIVERGENCE_DENIED"),
        "{}",
        out(&implementer)
    );

    let unknown = accept(repo, &[("--scenario", "world.demo.99")]);
    assert_eq!(unknown.status.code(), Some(2), "{}", out(&unknown));
    assert!(
        out(&unknown).contains("world.demo.99") && out(&unknown).contains("field: /scenarios"),
        "{}",
        out(&unknown)
    );
    assert!(
        out(&canon(repo, &["divergences", "list"])).contains("accepted=0"),
        "the unknown scenario refused the whole batch"
    );

    attest(repo, EvidenceVerdict::Faithful);
    let faithful = accept(repo, &[]);
    assert_eq!(faithful.status.code(), Some(2), "{}", out(&faithful));
    assert!(
        out(&faithful).contains("DIVERGENCE_CONFLICT"),
        "{}",
        out(&faithful)
    );
}

/// `divergence status` reports an acceptance beside the other states.
#[test]
fn divergence_status_counts_the_acceptance() {
    let dir = repo();
    assert!(
        accept(dir.path(), &[("--expiry", "2999-01-01")])
            .status
            .success()
    );
    let status = canon(dir.path(), &["divergences", "list", "--json"]);
    let body: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(body["data"]["summary"]["accepted"], 1, "{body}");
    assert_eq!(body["data"]["items"][0]["state"], "accepted", "{body}");
    assert_eq!(body["data"]["items"][0]["tracking"], TRACKING, "{body}");
}

fn git(repo: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(done.status.success(), "git {args:?}: {}", out(&done));
}

/// divergence.lifecycle.04: what `divergences resolve` recorded is what `divergences list` prints.
#[test]
fn status_reflects_a_resolved_divergence() {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    std::fs::write(repo.join("canon.yaml"), CANON_YAML).unwrap();
    support::declare_scenario(repo, "demo", SCENARIO, None);
    git(repo, &["init", "-q"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "a scenario"]);

    let resolved = canon(
        repo,
        &[
            "divergences",
            "resolve",
            SCENARIO,
            "--actor",
            "reviewer-2",
            "--role",
            "reviewer",
        ],
    );
    assert_eq!(resolved.status.code(), Some(0), "{}", out(&resolved));

    let listed = canon(repo, &["divergences", "list"]);
    assert_eq!(listed.status.code(), Some(0), "{}", out(&listed));
    let printed = out(&listed);
    assert!(printed.contains("resolved=1"), "{printed}");
    assert!(
        printed.contains("  demo/world.demo.01: resolved\n"),
        "{printed}"
    );
}

/// `accept` as an agent role (`CANON_ROLE`), with the flags a relay needs on top of the defaults.
fn accept_as(repo: &Path, role: &str, overrides: &[(&str, &str)]) -> Output {
    let mut flags: Vec<(&str, &str)> = vec![
        ("--project", "demo"),
        ("--reason", "the engine drops the event"),
        ("--tracking", TRACKING),
        ("--role", "reviewer"),
        ("--actor", "agent-7"),
        ("--session", "agent-session"),
    ];
    for (flag, value) in overrides {
        match flags.iter_mut().find(|(f, _)| f == flag) {
            Some(slot) => slot.1 = value,
            None => flags.push((flag, value)),
        }
    }
    let mut args = vec!["divergences", "accept", SCENARIO, "--json"];
    for (flag, value) in &flags {
        args.extend([*flag, *value]);
    }
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ROLE", role)
        .env_remove("CANON_ACTOR")
        .output()
        .expect("spawn canon binary")
}

/// The accepted divergence records on the ledger, as JSON.
fn accepted_records(repo: &Path) -> Vec<Value> {
    use canon_store::tier::TierQuery;
    ledger(repo)
        .read(&TierQuery::kind(RecordKind::Divergence))
        .unwrap()
        .records
        .into_iter()
        .map(|r| r.0)
        .filter(|r| r["status"].get("accepted").is_some())
        .collect()
}

/// divergence.lifecycle.14: an agent role records the acceptance with the relay
/// option and the human's name and answer; the record carries the relay, the
/// approver and the answer, and the human's own call leaves no relay.
#[test]
fn divergence_lifecycle_14_a_relayed_acceptance_records_the_relay_the_approver_and_the_answer() {
    let dir = repo();
    let r = dir.path();
    let out = accept_as(
        r,
        "planner",
        &[
            ("--relayed-via", "AskUserQuestion"),
            ("--relay-ref", "issue:1"),
            ("--approver", "Ana"),
            ("--note", "Yes, accept the gap."),
        ],
    );
    assert!(out.status.success(), "{}", out_text(&out));
    let records = accepted_records(r);
    assert_eq!(records.len(), 1, "{records:?}");
    let accepted = &records[0]["status"]["accepted"];
    assert_eq!(
        accepted["relay"],
        serde_json::json!({ "role": "planner", "actor": "agent-7", "tool": "AskUserQuestion", "approver": "Ana", "answer": "Yes, accept the gap." }),
        "{accepted}"
    );
    assert_eq!(
        records[0]["actor"]["role"], "reviewer",
        "the record is still the reviewer's act"
    );
    let status = out_text(&canon(r, &["status"]));
    assert!(
        status.contains(&accepted_line())
            && status.contains("agent-7")
            && status.contains("AskUserQuestion"),
        "status shows the relay: {status}"
    );
    assert!(
        canon(r, &["subjects", "move", "demo-subject", "--to", "shipped"])
            .status
            .success(),
        "the relayed acceptance ships the subject like any other"
    );

    let human = repo();
    assert!(accept(human.path(), &[]).status.success());
    let human_records = accepted_records(human.path());
    assert!(
        human_records[0]["status"]["accepted"]
            .get("relay")
            .is_none(),
        "{human_records:?}"
    );
}

/// divergence.lifecycle.15: a relayed acceptance needs the human's name and
/// answer, is refused with relay denied, and an agent role without the option
/// is `ACTOR_DENIED`; nothing is written by any of them.
#[test]
fn divergence_lifecycle_15_a_relayed_acceptance_without_name_or_answer_or_with_relay_denied_writes_nothing()
 {
    let dir = repo();
    let r = dir.path();
    let refused = |out: &Output, code: &str| {
        assert_eq!(out.status.code(), Some(2), "{}", out_text(out));
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["error"]["code"], code, "{doc}");
        doc
    };
    refused(
        &accept_as(r, "planner", &[("--relayed-via", "ask"), ("--note", "ok")]),
        "INPUT_INVALID",
    );
    refused(
        &accept_as(
            r,
            "planner",
            &[("--relayed-via", "ask"), ("--approver", "Ana")],
        ),
        "INPUT_INVALID",
    );
    refused(
        &accept_as(
            r,
            "planner",
            &[
                ("--relayed-via", "ask"),
                ("--approver", "Ana"),
                ("--note", "  "),
            ],
        ),
        "INPUT_INVALID",
    );
    let plain = refused(&accept_as(r, "planner", &[]), "ACTOR_DENIED");
    assert!(
        plain["error"]["hint"]["text"]
            .as_str()
            .unwrap()
            .contains("--relayed-via"),
        "{plain}"
    );
    let human = canon(
        r,
        &[
            "divergences",
            "accept",
            SCENARIO,
            "--project",
            "demo",
            "--reason",
            "r",
            "--tracking",
            TRACKING,
            "--actor",
            "a",
            "--role",
            "reviewer",
            "--relayed-via",
            "ask",
        ],
    );
    assert_eq!(human.status.code(), Some(2), "{}", out(&human));
    assert!(out(&human).contains("INPUT_INVALID"), "{}", out(&human));
    let yaml = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    std::fs::write(
        r.join("canon.yaml"),
        format!("{yaml}approval:\n  relay: deny\n"),
    )
    .unwrap();
    let denied = refused(
        &accept_as(
            r,
            "planner",
            &[
                ("--relayed-via", "ask"),
                ("--relay-ref", "issue:1"),
                ("--approver", "Ana"),
                ("--note", "ok"),
            ],
        ),
        "ACTOR_DENIED",
    );
    assert!(
        denied["error"]["message"]
            .as_str()
            .unwrap()
            .contains("approval.relay"),
        "{denied}"
    );
    assert!(accepted_records(r).is_empty(), "nothing was written");
}

fn out_text(o: &Output) -> String {
    out(o)
}

/// One divergence record of [`SCENARIO`] at run 1, round 1, `minutes` after a fixed time.
fn divergence(status: DivergenceStatus, minutes: i64) -> Divergence {
    let at = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::minutes(minutes);
    Divergence::new(DivergenceFields {
        envelope: Envelope::current(
            RecordKind::Divergence,
            at,
            Actor::new("reviewer-2", role("reviewer")),
        ),
        project_id: ProjectId::parse("demo").unwrap(),
        scenario_id: ScenarioId::parse(SCENARIO).unwrap(),
        sha: Sha::parse("a".repeat(40)).unwrap(),
        status,
        run_seq: TotalOrder::new(1),
        round: 1,
        reviewer: "reviewer-2".to_string(),
        detail: "the engine drops the event".to_string(),
    })
}

/// The file `record` is stored in, written to a scratch ledger: its name and bytes.
fn stored(record: &Divergence) -> (String, Vec<u8>) {
    let scratch = TempDir::new().unwrap();
    ledger(scratch.path()).write(record).unwrap();
    let entry = std::fs::read_dir(scratch.path().join(".canon/ledger/kind=divergence"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    (
        entry.file_name().into_string().unwrap(),
        std::fs::read(entry.path()).unwrap(),
    )
}

/// [`repo`] with an older open record and a newer deferred one of the same run and round, both in the ledger, the older
/// one's file name sorting first or last as asked; and the two file names, older first.
fn two_records(older_sorts_first: bool) -> (TempDir, String, String) {
    let dir = repo();
    let root = dir.path();
    attest(root, EvidenceVerdict::Faithful);
    policy::put(
        root,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );
    let older = stored(&divergence(DivergenceStatus::Open, 0));
    let newer = (1..200)
        .map(|minutes| {
            stored(&divergence(
                DivergenceStatus::Deferred {
                    reason: "after the release".to_string(),
                    expiry: Utc::now() + Duration::days(30),
                },
                minutes,
            ))
        })
        .find(|(name, _)| (older.0 < *name) == older_sorts_first)
        .expect("a newer record whose name sorts as asked");
    let kind = root.join(".canon/ledger/kind=divergence");
    std::fs::create_dir_all(&kind).unwrap();
    for (name, bytes) in [&older, &newer] {
        std::fs::write(kind.join(name), bytes).unwrap();
    }
    (dir, older.0, newer.0)
}

/// [`two_records`], compacted, and the gate run.
fn compacts_to_the_newer(older_sorts_first: bool) {
    let (dir, older, newer) = two_records(older_sorts_first);
    let root = dir.path();
    let kind = root.join(".canon/ledger/kind=divergence");
    let older_bytes = std::fs::read(kind.join(&older)).unwrap();

    let preview = canon(root, &["ledger", "compact", "--json"]);
    let preview: Value = serde_json::from_slice(&preview.stdout).unwrap();
    let digest = preview["data"]["planDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("no planDigest: {preview}"));
    let commit = canon(
        root,
        &["ledger", "compact", "--commit", "--plan-digest", digest],
    );
    assert!(commit.status.success(), "{}", out(&commit));

    assert!(kind.join(&newer).exists(), "the newer record stays");
    assert!(
        !kind.join(&older).exists(),
        "the older one leaves the ledger"
    );
    let archived = root.join(".canon/archive/kind=divergence").join(&older);
    assert_eq!(
        std::fs::read(archived).ok(),
        Some(older_bytes),
        "the older one is archived as it was"
    );
    let gate = canon(root, &["gate", "check"]);
    assert!(
        !out(&gate).contains(&format!("uncovered-cell {SCENARIO}")),
        "{}",
        out(&gate)
    );
}

/// divergence.lifecycle.16 (0.61.6 F2): of two divergence records of one run and round, compaction keeps the newer deferred
/// one and the gate reports no gap.
#[test]
fn divergence_lifecycle_16_compaction_keeps_the_newer_record_of_one_run_and_round() {
    compacts_to_the_newer(true);
}

/// divergence.lifecycle.17 (0.61.6 F2, failure path): the newer record wins whichever of the two file names sorts first.
#[test]
fn divergence_lifecycle_17_the_newer_record_wins_whichever_file_name_sorts_first() {
    compacts_to_the_newer(false);
}

/// divergence.lifecycle.16 (0.61.6 F2): `migrate`, which compacts the ledger, keeps the newer record too.
#[test]
fn divergence_lifecycle_16_migrate_keeps_the_newer_record_of_one_run_and_round() {
    let (dir, older, newer) = two_records(true);
    let root = dir.path();
    let preview = canon(root, &["migrate"]);
    let digest = support::preview_digest(&String::from_utf8_lossy(&preview.stdout))
        .unwrap_or_else(|| panic!("no planDigest: {}", out(&preview)));
    let migrated = canon(root, &["migrate", "--commit", "--plan-digest", &digest]);
    assert!(migrated.status.success(), "{}", out(&migrated));
    let kind = root.join(".canon/ledger/kind=divergence");
    assert!(kind.join(&newer).exists(), "the newer record stays");
    assert!(!kind.join(&older).exists(), "the older one is archived");
}

/// divergence.lifecycle.17 (0.61.6 F2, failure path): with both records still in the ledger, `divergences list` reads the
/// newer one, whichever file name sorts first.
#[test]
fn divergence_lifecycle_17_divergences_list_reads_the_newer_record_whichever_name_sorts_first() {
    for older_sorts_first in [true, false] {
        let (dir, _, _) = two_records(older_sorts_first);
        let listed = canon(dir.path(), &["divergences", "list", "--json"]);
        let body: Value = serde_json::from_slice(&listed.stdout)
            .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", out(&listed)));
        assert_eq!(body["data"]["items"][0]["state"], "deferred", "{body}");
    }
}
