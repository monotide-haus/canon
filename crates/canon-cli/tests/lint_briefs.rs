//! What the level of each brief rule does to `canon briefs check` and `canon briefs approve`, through the built `canon`
//! binary. The rules come from the table canon judges by: a rule without a draft here fails the tests.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_gate::lint::{FIXED_BRIEF_RULES, RULES};
use serde_json::Value;
use tempfile::TempDir;

const CHANGE: &str = "add-login";
const LEVELS: [&str; 5] = ["off", "hint", "info", "warn", "error"];
/// The rules that hold a ship and never an approval.
const COVERAGE: [&str; 2] = ["brief.flow-uncovered", "brief.flow-no-failure"];
/// The rules without a level that only tell.
const TELLING: [&str; 5] = [
    "brief.replaced-decision",
    "brief.design-path",
    "brief.no-kind",
    "brief.touches-missing",
    "brief.pins-changed",
];

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) {
    let out = canon(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", text(&out));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(repo: &Path, relative: &str, body: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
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

/// Every file under `.canon` with its bytes.
fn files(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![repo.join(".canon")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path, bytes);
            }
        }
    }
    out
}

/// A repository with a tracked design file, the subject `demo` in building and the change `add-login`.
fn base() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
    ok(repo, &["init", "--no-harness", "--no-agents-md"]);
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
            "author",
            "--session",
            "author-session",
            "--id",
            CHANGE,
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    for status in ["specced", "building"] {
        ok(repo, &["subjects", "move", "demo", "--to", status]);
    }
    write(
        repo,
        "docs/design/x.md",
        "# Design\n\n## Layer\n\nThe layer.\n\n## Module map {#module-map}\n\n```yaml\nmodules:\n  - name: records\n```\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "x"]);
    dir
}

const FEATURE: &str = "# Add login\n\n\
## Intent\n\nAdd login\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n2. F2 The visitor submits a wrong password → sees an error → can retry.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n### F2 Failed submit\n\nFive failures lock the form for thirty seconds.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie.\n- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

const CHORE: &str = "---\nkind: chore\n---\n\n# Bump the client\n\n\
## Intent\n\nBump the client\n\nThe client has a security fix.\n\n\
## Category\n\ndependency\n\n\
## Invariants\n\n- Requests and responses stay byte-identical. ==**No behavior changes.**==\n\n\
## Checks\n\n- The suite runs again at the chore commit. ==**The suite is the check.**==\n\n\
## Out of scope\n\nNone.\n";

const FIX: &str = "---\nkind: fix\n---\n\n# Fix login crash\n\n\
## Problem\n\nSubmitting an empty email crashes the login handler instead of returning a validation error.\n\n\
## Fix\n\nReject empty email addresses before looking up the account. ==**Empty email returns a validation error.**==\n\n\
## Verification\n\nAdd a regression test for empty email submission and re-run the login test suite. ==**The regression test passes.**==\n";

const JAPANESE: &str = "# add-login\n\n\
## Intent\n\n会議の時間を決めるとき、参加者の予定が見えない。主催者が時間を選ぶあいだ、参加者の予定を表示する。\n\n\
## Desired outcome\n\n主催者は予定表を開くと、全員の予定が見える。 ==**予定の詳細は表示されない。**==\n\n\
## User flow\n\n1. F1 主催者は予定表を見て → 参加者を追加すると → その人の予定が表示される。 ==**表示は二秒以内に行われる。**==\n\n\
## Step detail\n\n### F1 ステップの詳細\n\n予定の描画では、重なる予定を結合する。 ==**予定の題名は描画しない。**==\n\n\
## Acceptance\n\n- F1: 参加者を追加すると予定が描画される。 ==**題名は描画されない。**==\n\n\
## Questions and assumptions\n\nなし。\n\n\
## Out of scope\n\nなし。\n";

/// An approval line without a digest: the brief is approved, and what its flow asks of the scenarios is due.
const APPROVED: &str = "\nApproved: Ana 2026-10-14 — \"Go.\"\n";

/// A brief that breaks one rule, and what the repository around it needs.
struct Draft {
    text: String,
    /// What canon.yaml gets beside what `canon init` wrote.
    config: String,
    /// Other keys of the policy.
    policy: &'static str,
    /// The text of the scenarios of the flow.
    scenarios: Option<&'static str>,
}

fn draft(text: String) -> Draft {
    Draft {
        text,
        config: String::new(),
        policy: "",
        scenarios: None,
    }
}

fn swapped(base: &str, from: &str, to: &str) -> Draft {
    assert!(base.contains(from), "`{from}` is not in the brief");
    draft(base.replacen(from, to, 1))
}

fn requiring(config: &str) -> Draft {
    Draft {
        config: format!("briefs:\n  require_refs:\n{config}"),
        ..draft(FEATURE.to_string())
    }
}

const PATTERNS: &str = "workflows:\n  patterns:\n    decision: \"^DEC-[0-9]+$\"\n";
const DESIGN: &str = "    design:\n      paths: [\"docs/design/**/*.md\"]\n";
const KEEPS: &str = "delegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n    untouched: [deletion, contact, hands, money]\n";

/// A brief that breaks `rule`; of the rules that take a level, that one alone.
fn breaking(rule: &str) -> Draft {
    let intent = "Visitors lose their cart when they switch devices.";
    let detail = "The server issues the session.";
    match rule {
        "brief.section-missing" => swapped(FEATURE, "\n## Out of scope\n\nSocial sign-in.\n", ""),
        "brief.section-order" => {
            let at = |heading: &str| FEATURE.find(heading).unwrap();
            let (questions, scope) = (at("## Questions"), at("## Out of scope"));
            draft(format!(
                "{}{}\n{}",
                &FEATURE[..questions],
                &FEATURE[scope..],
                &FEATURE[questions..scope]
            ))
        }
        "brief.placeholder" => swapped(FEATURE, "Social sign-in.", "TODO the providers."),
        "brief.flow-no-steps" => {
            let text = FEATURE
                .replace("1. F1 The", "1. The")
                .replace("2. F2 The", "2. The");
            draft(text)
        }
        "brief.detail-mismatch" => swapped(FEATURE, "### F2 Failed", "### F3 Failed"),
        "brief.flow-uncovered" => draft(format!("{FEATURE}{APPROVED}")),
        "brief.flow-no-failure" => Draft {
            scenarios: Some(
                "Feature: Login\n\n  @subject:demo @flow:add-login.F1 @case:happy\n  @world.login.01\n  Scenario: Valid\n    Given a form\n\n  @subject:demo @flow:add-login.F2 @case:happy\n  @world.login.02\n  Scenario: Wrong\n    Given a form\n",
            ),
            ..draft(format!("{FEATURE}{APPROVED}"))
        },
        "brief.chore-section" => swapped(
            CHORE,
            "## Out of scope",
            "## Acceptance\n\n- The client starts. ==**It starts.**==\n\n## Out of scope",
        ),
        "brief.chore-category" => swapped(CHORE, "\ndependency\n", "\nparty\n"),
        "brief.chore-empty" => swapped(
            CHORE,
            "- Requests and responses stay byte-identical. ==**No behavior changes.**==",
            "==**None.**==",
        ),
        "brief.fix-empty" => swapped(
            FIX,
            "Reject empty email addresses before looking up the account. ==**Empty email returns a validation error.**==",
            "==**None.**==",
        ),
        "brief.design-ref" => requiring(DESIGN),
        "brief.conditional-ref" => {
            let mut draft = requiring(
                "    conditional:\n      - id: core\n        when_touches: [\"src/**\"]\n        design:\n          paths: [\"docs/design/**/*.md\"]\n",
            );
            draft.text = format!("---\ntouches: [src/login.rs]\n---\n\n{FEATURE}");
            draft
        }
        "brief.module-place" => requiring("    modules:\n      map: docs/design/x.md#module-map\n"),
        "brief.imports" => requiring("    imports: {}\n"),
        "brief.stray-heading" => swapped(FEATURE, "## Intent", "## Notes\n\nText.\n\n## Intent"),
        "brief.set-aside" => Draft {
            config: PATTERNS.into(),
            ..swapped(
                FEATURE,
                "None.\n",
                "- Rejected: a second cookie for each device.\n",
            )
        },
        "brief.legacy" => draft("# Add login\n\n## Why\n\nVisitors lose their cart.\n".into()),
        "prose.code-citation" => swapped(FEATURE, detail, "The server calls `issue_session`."),
        "prose.evaluative" => swapped(FEATURE, intent, "It is important that carts stay."),
        "prose.connective" => swapped(FEATURE, detail, "Therefore the server issues the session."),
        "prose.contrast" => swapped(FEATURE, detail, "The session is not a file but a cookie."),
        "prose.colloquial" => swapped(
            FEATURE,
            "None.\n",
            "- 조직 밖 초대 대상자의 캘린더 공유 기본값이 맞는지 확인해요.\n",
        ),
        "prose.degree" => swapped(FEATURE, detail, "The server issues the session very fast."),
        "prose.sentence-length" => swapped(
            FEATURE,
            detail,
            &format!("The server {}waits.", "word ".repeat(40)),
        ),
        "prose.paragraph-length" => swapped(FEATURE, detail, &"The server waits. ".repeat(6)),
        "prose.key-sentence" => swapped(FEATURE, " ==**The cart follows the account.**==", ""),
        "prose.parenthetical" => swapped(
            FEATURE,
            detail,
            "The server (one of the pool) issues the session (a signed cookie) at once (within a second).",
        ),
        "prose.decision-history" => swapped(
            FEATURE,
            detail,
            "The server has issued it since 2026-09-14.",
        ),
        "prose.ai-vocabulary" => swapped(FEATURE, detail, "The server issues a robust session."),
        "prose.ko-ending" => swapped(
            FEATURE,
            "None.\n",
            "- 조직 밖 초대 대상자의 캘린더 공유 기본값을 정해야 합니다.\n",
        ),
        "prose.ja-ending" => swapped(
            JAPANESE,
            "参加者の予定が見えない。",
            "参加者の予定が見えません。結果を保存する。",
        ),
        "prose.ja-wording" => swapped(JAPANESE, "予定を表示する。", "予定を表示することができる。"),
        "prose.length" => swapped(FEATURE, intent, &format!("{intent} ").repeat(16)),

        "brief.section-duplicate" => swapped(
            FEATURE,
            "## Questions",
            "## Intent\n\nAgain.\n\n## Questions",
        ),
        "brief.flow-duplicate-id" => swapped(FEATURE, "2. F2 The", "2. F1 The"),
        "brief.waiver-invalid" => draft(format!(
            "---\nwaive:\n  - rule: brief.nothing\n    section: intent\n    reason: why\n---\n\n{FEATURE}"
        )),
        "brief.frontmatter-invalid" => draft(format!("---\nowner: Ana\n---\n\n{FEATURE}")),
        "brief.old-format" => swapped(FEATURE, "## Intent", "## 의도"),
        "brief.replaced-decision" => swapped(
            FEATURE,
            "## Desired outcome",
            "### Decisions this replaces\n\n- the copy in each checkout\n\n## Desired outcome",
        ),
        "brief.design-path" => requiring("    design:\n      paths: [\"nowhere/**/*.md\"]\n"),
        "brief.unattributed" | "brief.touches-missing" => Draft {
            policy: KEEPS,
            ..draft(FEATURE.to_string())
        },
        "brief.no-kind" => Draft {
            policy: KEEPS,
            ..draft(format!("---\ntouches: [src/login.rs]\n---\n\n{FEATURE}"))
        },
        other => panic!("no brief here breaks `{other}`: write one"),
    }
}

/// A copy of `base` that holds `draft` under an approved policy with `lint`.
fn repo_of(base: &Path, draft: &Draft, lint: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    copy_dir(base, repo);
    write(
        repo,
        &format!(".canon/changes/{CHANGE}/brief.md"),
        &draft.text,
    );
    if !draft.config.is_empty() {
        let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
        write(repo, "canon.yaml", &format!("{config}\n{}", draft.config));
    }
    if let Some(scenarios) = draft.scenarios {
        write(
            repo,
            ".canon/specs/kind=feature/area=world/login.feature",
            scenarios,
        );
    }
    write(
        repo,
        canon_model::paths::POLICY_FILE,
        &format!("{}{lint}", draft.policy),
    );
    ok(repo, &["policy", "approve", "--approver", "Ana"]);
    dir
}

fn check(repo: &Path) -> (Option<i32>, Value) {
    let out = canon(repo, &["briefs", "check", CHANGE, "--json"]);
    (out.status.code(), json_of(&out)["data"].clone())
}

/// The findings of `report` as `(rule, level)`, each rule once.
fn levels(report: &Value) -> BTreeMap<&str, &str> {
    report["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("no findings: {report}"))
        .iter()
        .map(|finding| {
            assert!(finding.get("severity").is_none(), "{finding}");
            (
                finding["rule"].as_str().unwrap(),
                finding["level"].as_str().unwrap(),
            )
        })
        .collect()
}

fn approve(repo: &Path) -> Output {
    canon(
        repo,
        &[
            "briefs",
            "approve",
            CHANGE,
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    )
}

fn holds_at_its_level(base: &Path, rule: &str, level: &str) {
    let what = format!("{rule} at {level}");
    let dir = repo_of(
        base,
        &breaking(rule),
        &format!("lint: {{ rules: {{ {rule}: {level} }} }}\n"),
    );
    let repo = dir.path();
    let (exit, report) = check(repo);
    assert_eq!(exit, Some(i32::from(level == "error")), "{what}: {report}");
    let expected: BTreeMap<&str, &str> = (level != "off")
        .then_some((rule, level))
        .into_iter()
        .collect();
    assert_eq!(levels(&report), expected, "{what}: {report}");
    let count = report["findings"].as_array().unwrap().len();
    for finding in report["findings"].as_array().unwrap() {
        assert_eq!(finding["fixed"], false, "{what}: {finding}");
    }

    let said = text(&canon(repo, &["briefs", "check", CHANGE]));
    let shown = said.contains(&format!("\n  {level} {rule}"));
    match level {
        "error" | "warn" => assert!(shown, "{what}: {said}"),
        "info" => assert!(
            !shown && said.contains(&format!("\n  info: {rule} {count}\n")),
            "{what}: {said}"
        ),
        _ => assert!(!said.contains(rule), "{what}: {said}"),
    }

    let before = files(repo);
    let out = approve(repo);
    let body = json_of(&out);
    if level == "error" && !COVERAGE.contains(&rule) {
        assert_eq!(out.status.code(), Some(2), "{what}: {body}");
        assert_eq!(body["error"]["code"], "BRIEF_INVALID", "{what}: {body}");
        assert_eq!(body["error"]["reason"], "BLOCKERS", "{what}: {body}");
        assert!(before == files(repo), "{what}: nothing is written");
        return;
    }
    assert!(out.status.success(), "{what}: {}", text(&out));
    let warned: Vec<&str> = body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|warning| warning["code"] == "BRIEF_INVALID")
        .map(|warning| warning["message"].as_str().unwrap())
        .collect();
    if level == "warn" {
        assert_eq!(warned.len(), 1, "{what}: {body}");
        for part in [
            rule,
            &format!("{count} finding(s)"),
            "`canon briefs check add-login`",
        ] {
            assert!(warned[0].contains(part), "{what}: {}", warned[0]);
        }
        assert_eq!(levels(&body["data"]), expected, "{what}: {body}");
    } else {
        assert_eq!(warned, [""; 0], "{what}: {body}");
        assert!(body["data"].get("findings").is_none(), "{what}: {body}");
    }
}

/// gate.lint.03: each brief rule that takes a level, at each of the five.
#[test]
fn gate_lint_03_each_brief_rule_answers_by_its_level() {
    let base = base();
    let rules: Vec<&str> = RULES
        .iter()
        .map(|spec| spec.id.as_str())
        .filter(|name| name.starts_with("brief.") || name.starts_with("prose."))
        .collect();
    assert_eq!(rules.len(), 34);
    let cases: Vec<(&str, &str)> = rules
        .iter()
        .flat_map(|rule| LEVELS.map(|level| (*rule, level)))
        .collect();
    std::thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(8)) {
            let base = base.path();
            scope.spawn(move || {
                for (rule, level) in part {
                    holds_at_its_level(base, rule, level);
                }
            });
        }
    });
}

/// gate.lint.03: a rule that takes no level says so, and answers the same whatever the policy says of the others.
#[test]
fn gate_lint_03_a_rule_without_a_level_says_it_is_fixed() {
    let base = base();
    let all_off = RULES
        .iter()
        .map(|spec| spec.id.as_str())
        .filter(|name| name.starts_with("brief.") || name.starts_with("prose."))
        .map(|name| format!("    {name}: off\n"))
        .collect::<String>();
    let all_off = format!("lint:\n  rules:\n{all_off}");
    for rule in FIXED_BRIEF_RULES {
        let dir = if rule == "brief.pins-changed" {
            repinned(base.path(), &all_off)
        } else {
            repo_of(base.path(), &breaking(rule), &all_off)
        };
        let (exit, report) = check(dir.path());
        let level = if TELLING.contains(&rule) {
            "warn"
        } else {
            "error"
        };
        let found = levels(&report);
        assert_eq!(found.get(rule), Some(&level), "{rule}: {report}");
        assert_eq!(
            exit,
            Some(i32::from(found.values().any(|level| *level == "error"))),
            "{rule}: {report}"
        );
        for finding in report["findings"].as_array().unwrap() {
            assert_eq!(finding["fixed"], true, "{rule}: {finding}");
        }
        let said = text(&canon(dir.path(), &["briefs", "check", CHANGE]));
        assert!(
            said.contains(&format!("\n  {level} {rule}")) && said.contains("(takes no level)"),
            "{rule}: {said}"
        );
    }
}

/// A repository whose brief was approved with a pinned citation that is gone from it now.
fn repinned(base: &Path, lint: &str) -> TempDir {
    let mut pinned = requiring(&format!("{DESIGN}      pin: default-branch\n"));
    let commit = git(base, &["rev-parse", "--short=8", "HEAD"]);
    let citation = format!("docs/design/x.md@{commit}#layer");
    pinned.text = FEATURE.replacen("## Intent", &format!("Source: {citation}\n\n## Intent"), 1);
    let dir = repo_of(base, &pinned, lint);
    let repo = dir.path();
    // The default branch is the one a fetch of `origin` left.
    git(
        repo,
        &[
            "remote",
            "add",
            "origin",
            &format!("file://{}", base.display()),
        ],
    );
    git(repo, &["fetch", "-q", "origin"]);
    git(repo, &["remote", "set-head", "origin", "-a"]);
    let out = approve(repo);
    assert!(out.status.success(), "{}", text(&out));
    let path = repo.join(format!(".canon/changes/{CHANGE}/brief.md"));
    let approved = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, approved.replace(&citation, "none")).unwrap();
    dir
}

/// gate.lint.13: a waiver takes its finding away before the rule has a level, and at `off` it matches nothing.
#[test]
fn gate_lint_13_a_waiver_comes_before_the_level() {
    let base = base();
    let mut two = swapped(FEATURE, "Social sign-in.", "TODO the providers.");
    two.text = format!(
        "---\nwaive:\n  - rule: brief.placeholder\n    section: out-of-scope\n    reason: a policy question\n---\n\n{}",
        two.text.replacen("None.\n", "- TODO the lock time.\n", 1)
    );
    for level in ["error", "warn", "off"] {
        let dir = repo_of(
            base.path(),
            &two,
            &format!("lint: {{ rules: {{ brief.placeholder: {level} }} }}\n"),
        );
        let (exit, report) = check(dir.path());
        assert_eq!(exit, Some(i32::from(level == "error")), "{level}: {report}");
        let left: Vec<(&str, &str, &str)> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["rule"].as_str().unwrap(),
                    f["section"].as_str().unwrap(),
                    f["level"].as_str().unwrap(),
                )
            })
            .collect();
        let expected: &[_] = if level == "off" {
            &[]
        } else {
            &[("brief.placeholder", "questions", level)]
        };
        assert_eq!(left, expected, "{level}: {report}");
        let waivers = report["waivers"].as_array().unwrap();
        assert_eq!(waivers.len(), 1, "{level}: {report}");
        assert_eq!(waivers[0]["applied"], level != "off", "{level}: {report}");
        assert_eq!(waivers[0]["level"], level, "{level}: {report}");
        let said = text(&canon(dir.path(), &["briefs", "check", CHANGE]));
        let state = if level == "off" {
            "waiver matches nothing"
        } else {
            "waived"
        };
        assert!(
            said.contains(&format!(
                "  {state}: {level} brief.placeholder [out-of-scope]"
            )),
            "{level}: {said}"
        );
    }
}

/// The `brief.set-aside` findings of a brief with `lines` under its questions, as the line each excerpt quotes and the
/// hint.
fn set_aside(base: &Path, config: &str, lines: &str) -> Vec<(String, String)> {
    let draft = Draft {
        config: config.into(),
        ..swapped(FEATURE, "None.\n", lines)
    };
    let dir = repo_of(base, &draft, "lint: {}\n");
    let (exit, report) = check(dir.path());
    assert_eq!(exit, Some(0), "{lines}: {report}");
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == "brief.set-aside")
        .map(|finding| {
            assert_eq!(finding["level"], "warn", "{finding}");
            let of = |key: &str| finding[key].as_str().unwrap().to_string();
            (of("excerpt"), of("hint"))
        })
        .collect()
}

/// brief.set-aside.01, .02: a line that names the decision and the option is not told of; one that lacks either is, with
/// what to write. The levels are [`gate_lint_03_each_brief_rule_answers_by_its_level`]'s.
#[test]
fn brief_set_aside_01_02_only_a_line_without_a_decision_or_an_option_is_warned_of() {
    let base = base();
    let whole = "- Rejected: a second cookie for each device (DEC-4).\n- **Rejected:** DEC-5, a cookie for each tab.\n";
    assert_eq!(set_aside(base.path(), PATTERNS, whole), []);

    let found = set_aside(
        base.path(),
        PATTERNS,
        "- Rejected: a second cookie for each device.\n- Rejected: [DEC-4](https://example.com/4).\n",
    );
    let said: Vec<&str> = found.iter().map(|(line, _)| line.as_str()).collect();
    assert_eq!(
        said,
        [
            "a second cookie for each device.",
            "[DEC-4](https://example.com/4)."
        ]
    );
    assert!(found[0].1.contains("workflows.patterns"), "{}", found[0].1);
    assert!(found[1].1.contains("what was set aside"), "{}", found[1].1);
}

/// brief.set-aside.03: without a pattern there is nothing a decision could be named by.
#[test]
fn brief_set_aside_03_a_repository_without_a_pattern_is_not_asked() {
    let base = base();
    for config in ["", "workflows:\n  required: false\n"] {
        let found = set_aside(base.path(), config, "- Rejected: a second cookie.\n");
        assert_eq!(found, [], "{config}");
    }
}

/// brief.set-aside.04: the label of the language, the list below a label, and lines that only look like one.
#[test]
fn brief_set_aside_04_the_label_is_read_in_its_language_and_over_a_list() {
    let base = base();
    let lines = "- 버린 안: 쿠키를 둘 두는 안.\n- Rejected:\n  - a cookie for each tab (DEC-4)\n  - a cookie for each window\n- Rejected: none.\n\n| Rejected: a table cell | x |\n\n```\nRejected: in a block\n```\n";
    let said = |config: &str| -> Vec<String> {
        set_aside(base.path(), config, lines)
            .into_iter()
            .map(|(line, _)| line)
            .collect()
    };
    assert_eq!(said(PATTERNS), ["a cookie for each window"]);
    assert_eq!(
        said(&format!("language: ko\n{PATTERNS}")),
        ["쿠키를 둘 두는 안.", "a cookie for each window"]
    );

    let waived = swapped(
        &format!(
            "---\nwaive:\n  - rule: brief.set-aside\n    section: questions\n    reason: told elsewhere\n---\n\n{FEATURE}"
        ),
        "None.\n",
        "- Rejected: a second cookie.\n",
    );
    let dir = repo_of(
        base.path(),
        &Draft {
            config: PATTERNS.into(),
            ..waived
        },
        "lint: {}\n",
    );
    let (exit, report) = check(dir.path());
    assert_eq!(exit, Some(0), "{report}");
    assert_eq!(levels(&report), BTreeMap::new(), "{report}");
}

/// brief.set-aside.04: code and `Decisions this replaces` are not read, a line right below an item goes on with it, `/`
/// and `·` part words, and a label over nothing is quoted as it stands.
#[test]
fn brief_set_aside_04_reads_neither_code_nor_replaced_decisions_and_joins_what_goes_on() {
    let base = base();
    let quoted = |lines: &str| -> Vec<String> {
        set_aside(base.path(), PATTERNS, lines)
            .into_iter()
            .map(|(line, _)| line)
            .collect()
    };
    let none: [&str; 0] = [];
    for lines in [
        "None.\n\n    Rejected: a line of code\n",
        "- A list item.\n\n      Rejected: a line of code in it\n",
        "None.\n\n## Decisions this replaces\n\n- Rejected: the old rule\n",
        "Rejected:\n- a cookie for each tab\nbecause tabs do not share one (DEC-4).\n",
        "- Rejected: a cookie for each tab (DEC-4/DEC-5).\n- Rejected: a cookie for each window (DEC-4·DEC-5).\n",
    ] {
        assert_eq!(quoted(lines), none, "{lines}");
    }
    // a nested item is no code, however deep it stands
    assert_eq!(
        quoted("- Options:\n\n    - Rejected: a second cookie.\n"),
        ["a second cookie."]
    );
    assert_eq!(quoted("Rejected:\n"), ["Rejected:"]);
}
