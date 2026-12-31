//! The L1 constraint, domain and validator members of the command documents, the numbers and the order of the export
//! window (0.34 `canon-0-34-atip-constraints`, atip/1 spec 10.7.4, 10.7.5, 10.8). Tests are named by scenario id
//! (`atip.constraints.NN`); the sweeps that hold every declaration to the real parser are in `tests/arg_rules.rs`.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
mod rule_support;

use std::collections::BTreeSet;

use atip::doc::ValueType;
use harness::{canon_in, fixture};
use rule_support::view::doc_of;
use serde_json::{Value, json};
use tempfile::TempDir;

fn names(rule: &Value) -> Vec<&str> {
    rule["names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn rules<'a>(doc: &'a Value, kind: &str) -> Vec<&'a Value> {
    doc["constraints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|rule| rule["rule"] == kind)
        .collect()
}

fn has_names(doc: &Value, kind: &str, wanted: &[&str]) -> bool {
    rules(doc, kind).iter().any(|rule| {
        let found = names(rule);
        wanted.iter().all(|name| found.contains(name))
    })
}

struct Run {
    exit: i32,
    body: Value,
}

/// The story repo, built once; every call runs in its own copy.
struct Story {
    repo: TempDir,
    home: TempDir,
}

static STORY: std::sync::LazyLock<Story> = std::sync::LazyLock::new(|| {
    let home = TempDir::new().expect("a home");
    let repo = fixture(home.path());
    Story { repo, home }
});

fn copy_of_story() -> TempDir {
    let copy = TempDir::new().expect("a scratch directory");
    harness::copy_dir(STORY.repo.path(), copy.path());
    copy
}

fn run(args: &[&str]) -> Run {
    let home = &STORY.home;
    let dir = copy_of_story();
    let mut argv: Vec<String> = args.iter().map(ToString::to_string).collect();
    argv.push("--json".to_string());
    let output = canon_in(
        dir.path(),
        home.path(),
        &argv,
        &[("CANON_ROLE", "implementer")],
    );
    Run {
        exit: output.status.code().unwrap_or(-1),
        body: serde_json::from_slice(&output.stdout).unwrap_or(Value::Null),
    }
}

fn refused(run: &Run, code: &str, field: &str) {
    assert_eq!(run.exit, 2, "{}", run.body);
    assert_eq!(run.body["ok"], false, "{}", run.body);
    assert_eq!(run.body["error"]["code"], code, "{}", run.body);
    assert_eq!(run.body["error"]["field"], field, "{}", run.body);
}

/// atip.constraints.01: what clap enforces is in `constraints`: `--policy` with `--no-policy`, `--harness` with `--no-harness`, the exactly-one pair of `review scenario`.
#[test]
fn atip_constraints_01_clap_relations_are_constraints_of_the_document() {
    let init = doc_of("init");
    assert!(
        has_names(init, "atMostOne", &["policy", "no-policy"]),
        "init: {:?}",
        init["constraints"]
    );
    assert!(
        has_names(init, "atMostOne", &["harness", "no-harness"]),
        "init: {:?}",
        init["constraints"]
    );
    assert!(has_names(
        doc_of("reviews scenario"),
        "exactlyOne",
        &["upstream-ref", "original-spec-ref"]
    ));
    assert!(has_names(
        doc_of("reviews change"),
        "exactlyOne",
        &["upstream-ref", "original-spec-ref"]
    ));
    // The safety pair is a pair of `requires`, one each way.
    let purge = doc_of("purge");
    // `purge` remembers its plan (canon-0-63-remembered-plan): `--commit` asks for no digest
    assert!(
        !rules(purge, "requires")
            .iter()
            .any(|rule| rule["if"]["name"] == "commit")
    );
    assert!(
        rules(purge, "requires")
            .iter()
            .any(|rule| rule["if"]["name"] == "plan-digest" && rule["then"] == json!(["commit"]))
    );
    // The same relation is stated once per command (10.8.2), for every command of the spec.
    for doc in rule_support::docs() {
        let mut seen = BTreeSet::new();
        for rule in doc["constraints"].as_array().into_iter().flatten() {
            let mut key = rule.clone();
            key.as_object_mut()
                .expect("a rule is an object")
                .remove("code");
            key.as_object_mut()
                .expect("a rule is an object")
                .remove("help");
            for member in ["names", "then"] {
                if let Some(list) = key.get_mut(member).and_then(Value::as_array_mut) {
                    list.sort_by_key(ToString::to_string);
                }
            }
            assert!(
                seen.insert(key.to_string()),
                "`{}` states {rule} twice",
                doc["command"]
            );
        }
    }
}

/// atip.constraints.02: a declaration that states one relation twice is found by the document check, and `--commit` without
/// `--plan-digest` is `USAGE` naming `--plan-digest`.
#[test]
fn atip_constraints_02_a_relation_stated_twice_is_found_and_a_broken_pair_names_its_argument() {
    refused(
        &run(&[
            "purge",
            "--kind",
            "run",
            "--before",
            "2020-01-01",
            "--commit",
        ]),
        "INPUT_INVALID",
        "/planDigest",
    );
    refused(
        &run(&[
            "purge",
            "--kind",
            "run",
            "--before",
            "2020-01-01",
            "--plan-digest",
            "abc",
        ]),
        "INPUT_INVALID",
        "/commit",
    );
    let mut seeded = harness::catalog().clone();
    let rules = seeded
        .operations
        .get_mut("init")
        .and_then(|doc| doc["constraints"].as_array_mut())
        .expect("init has constraints");
    rules.push(rules[0].clone());
    let problems = atip::check::catalog_problems(&seeded);
    assert!(
        problems
            .iter()
            .any(|problem| problem.starts_with("cat.constraint-twice")),
        "a relation stated twice is a problem of the catalog: {problems:?}"
    );
}

/// atip.constraints.03: the relations the handlers enforce are in the documents with their codes.
#[test]
fn atip_constraints_03_handler_relations_are_constraints_with_their_codes() {
    let retrieve = doc_of("retrieve");
    assert!(
        has_names(retrieve, "exactlyOne", &["regime", "domain"]),
        "{:?}",
        retrieve["constraints"]
    );
    assert!(
        rules(retrieve, "requires")
            .iter()
            .any(|rule| rule["if"]["name"] == "subject" && rule["then"] == json!(["domain"])),
        "{:?}",
        retrieve["constraints"]
    );
    let close = doc_of("findings close");
    let reason = rules(close, "requires")
        .into_iter()
        .find(|rule| rule["then"] == json!(["reason"]))
        .unwrap_or_else(|| panic!("no rule demands --reason: {:?}", close["constraints"]));
    assert_eq!(reason["if"]["name"], "disposition");
    assert_eq!(reason["if"]["in"], json!(["rejected", "deferred"]));
    assert_eq!(reason["code"], "FINDING_REASON_REQUIRED");
    let forbids = rules(close, "forbids")
        .into_iter()
        .find(|rule| rule["then"] == json!(["resolution-rev"]))
        .unwrap_or_else(|| {
            panic!(
                "no rule forbids --resolution-rev: {:?}",
                close["constraints"]
            )
        });
    assert_eq!(forbids["code"], "FINDING_RESOLUTION_REV_CONFLICT");
    let add = doc_of("findings create");
    assert!(
        has_names(add, "atMostOne", &["introduced-rev", "introduced-unknown"]),
        "{:?}",
        add["constraints"]
    );
    let validator = add["validators"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|validator| validator["code"] == "FINDING_INTRODUCED_REQUIRED")
        .unwrap_or_else(|| {
            panic!(
                "no validator for the required origin: {:?}",
                add["validators"]
            )
        });
    assert!(
        validator["arguments"]
            .as_array()
            .is_some_and(|arguments| arguments.contains(&json!("severity")))
    );
    let evidence = doc_of("evidence add");
    assert!(
        has_names(evidence, "atLeastOne", &["task", "scenario"]),
        "{:?}",
        evidence["constraints"]
    );
    // Failure paths, through the binary: a missing reason and a missing origin are refused with their codes.
    refused(
        &run(&[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "rejected",
            "--actor",
            "unit-1",
        ]),
        "FINDING_REASON_REQUIRED",
        "/reason",
    );
    refused(
        &run(&["retrieve", "--for-role", "reviewer"]),
        "INPUT_INVALID",
        "/regime",
    );
}

/// atip.constraints.06: every domain is in the contract's profile, every pattern is a restricted I-Regexp that the Rust
/// `regex` crate compiles, every default is inside its domain, and a domain that breaks one of these is found.
#[test]
fn atip_constraints_06_every_domain_is_in_the_profile_and_holds_the_defaults() {
    let mut problems = Vec::new();
    let mut count = 0;
    for doc in rule_support::docs() {
        for argument in options_of(doc)
            .iter()
            .chain(doc["operands"].as_array().into_iter().flatten())
        {
            let Some(domain) = argument.get("domain") else {
                continue;
            };
            count += 1;
            let value_type = match argument["valueType"].as_str().unwrap_or("string") {
                "integer" => ValueType::Integer,
                "number" => ValueType::Number,
                "path" => ValueType::Path,
                "string" => ValueType::String,
                other => panic!(
                    "`{}` --{}: a {other} has a domain",
                    doc["command"], argument["name"]
                ),
            };
            for problem in atip::domain::profile_problems(value_type, domain) {
                problems.push(format!(
                    "`{}` {}: {problem}",
                    doc["command"], argument["name"]
                ));
            }
            let defaults: Vec<&Value> = match &argument["default"] {
                Value::Null => Vec::new(),
                Value::Array(items) => items.iter().collect(),
                one => vec![one],
            };
            for value in defaults {
                if !atip::domain::admits(domain, value).unwrap_or(false) {
                    problems.push(format!(
                        "`{}` {}: the default {value} is outside {domain}",
                        doc["command"], argument["name"]
                    ));
                }
            }
        }
    }
    assert!(count > 0, "the documents declare {count} domains");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // Failure paths: a default outside the domain, an unrestricted pattern and a keyword outside the profile are found.
    let profile =
        |value_type: ValueType, domain: Value| atip::domain::profile_problems(value_type, &domain);
    assert_eq!(
        atip::domain::admits(&json!({ "minimum": 1 }), &json!(0)),
        Ok(false),
        "a default outside the domain"
    );
    assert!(
        !profile(ValueType::String, json!({ "pattern": "^a|b$" })).is_empty(),
        "an alternation outside parentheses"
    );
    assert!(
        !profile(ValueType::String, json!({ "pattern": "^\\d+$" })).is_empty(),
        "a pattern that is not I-Regexp"
    );
    assert!(
        !profile(ValueType::Integer, json!({ "minLength": 1 })).is_empty(),
        "a keyword outside the profile"
    );
    assert!(
        !profile(
            ValueType::Integer,
            json!({ "minimum": 9_007_199_254_740_992_i64 })
        )
        .is_empty(),
        "an unsafe integer"
    );
    // A pattern may use the white space property (Annex V2): it is no problem; `\s` is.
    assert!(
        profile(
            ValueType::String,
            json!({ "pattern": "^\\p{White_Space}$" })
        )
        .is_empty()
    );
    assert!(
        !profile(ValueType::String, json!({ "pattern": "^\\s+$" })).is_empty(),
        "`\\s` is a problem"
    );
    assert!(profile(ValueType::Integer, json!({ "minimum": 1 })).is_empty());
}

/// atip.constraints.06: a pattern is exactly what the Rust parser of the id kind accepts (a necessary condition for every
/// kind, equality for the kebab and the ULID kinds): random strings over the grammar's own alphabet agree.
#[test]
fn atip_constraints_06_the_id_patterns_agree_with_the_rust_parsers() {
    use canon_cli::arg_rules;
    use canon_model::ids::{
        ChangeId, ProjectId, ReviewId, RoleId, RunId, ScenarioId, SessionId, SubjectId, TaskId,
    };
    type Parse = fn(&str) -> bool;
    let kinds: Vec<(&str, &str, &str, Parse)> = vec![
        ("CHANGE_ID", arg_rules::KEBAB, "abz019-- #.", |s| {
            ChangeId::parse(s).is_ok()
        }),
        ("SUBJECT_ID", arg_rules::KEBAB, "abz019-- #.", |s| {
            SubjectId::parse(s).is_ok()
        }),
        ("ROLE", arg_rules::KEBAB, "abz019-- #.", |s| {
            RoleId::parse(s).is_ok()
        }),
        ("PROJECT_ID", arg_rules::KEBAB, "abz019-- #.", |s| {
            ProjectId::parse(s).is_ok()
        }),
        ("SCENARIO_ID", arg_rules::SCENARIO_ID, "abz019-..#_", |s| {
            ScenarioId::parse(s).is_ok()
        }),
        ("TASK_ID", arg_rules::TASK_ID, "abz019-#..", |s| {
            TaskId::parse(s).is_ok()
        }),
        (
            "RUN_ID",
            arg_rules::ULID,
            "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefilou",
            |s| RunId::parse(s).is_ok(),
        ),
        (
            "REVIEW_ID",
            arg_rules::ULID,
            "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefilou",
            |s| ReviewId::parse(s).is_ok(),
        ),
        (
            "SESSION_ID",
            arg_rules::SESSION_ID,
            "ab1 -\t\n\u{a0}\u{2003}\u{7}\u{200b}",
            |s| SessionId::parse(s).is_ok(),
        ),
    ];
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % bound as u64).unwrap_or(0)
    };
    let mut problems = Vec::new();
    for (name, pattern, alphabet, accepts) in kinds {
        assert_eq!(atip::domain::pattern_problem(pattern), None, "{name}");
        let alphabet: Vec<char> = alphabet.chars().collect();
        let ulid = matches!(name, "RUN_ID" | "REVIEW_ID");
        let compiled =
            atip::domain::compile(&json!({ "pattern": pattern })).expect("the pattern compiles");
        let mut checked = 0;
        for round in 0..20_000 {
            let length = if ulid { 24 + next(5) } else { next(9) };
            let candidate: String = (0..length)
                .map(|_| alphabet[next(alphabet.len())])
                .collect();
            // Seeded successes: a ULID candidate of 26 characters is common enough only when built from valid ones.
            let candidate = if ulid && round % 2 == 0 {
                candidate
                    .chars()
                    .chain("0123456789".chars().cycle())
                    .take(26)
                    .collect()
            } else {
                candidate
            };
            let admitted = compiled.admits(&json!(candidate));
            let parsed = accepts(&candidate);
            checked += 1;
            if name == "SESSION_ID" {
                // The session pattern is a necessary condition only when the parser accepts; equality is not claimed for exotic scalars.
                if parsed && !admitted {
                    problems.push(format!(
                        "{name}: the parser accepts {candidate:?} and the pattern refuses it"
                    ));
                }
            } else if name == "PROJECT_ID" {
                // The option is narrower than the model's grammar of a spec root id (0.37, `canon-0-37-option-values`): the pattern is the kebab slug,
                // every value it admits the parser accepts, and the parser also takes `a-` and `a--b` (the ids of a `canon.yaml` written before).
                if admitted && !parsed {
                    problems.push(format!(
                        "{name}: the pattern admits {candidate:?} and the parser refuses it"
                    ));
                }
            } else if parsed != admitted {
                problems.push(format!(
                    "{name}: the parser says {parsed} and the pattern {admitted} for {candidate:?}"
                ));
            }
        }
        assert!(checked > 0);
    }
    assert!(
        problems.is_empty(),
        "{} problems, the first ten:\n{}",
        problems.len(),
        problems
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// atip.constraints.06: the time patterns are the shape the parsers read (the calendar is a validator's): each pattern admits everything its parser accepts, and
/// refuses nothing of the parser's but a date or a time that is not on the calendar (0.37: RFC 3339 only).
#[test]
fn atip_constraints_06_the_time_pattern_admits_everything_the_parser_accepts() {
    for (pattern, parse) in [
        (
            canon_cli::arg_rules::TIMESTAMP,
            canon_model::timestamp::parse
                as fn(
                    &str,
                ) -> Result<
                    chrono::DateTime<chrono::Utc>,
                    canon_model::timestamp::TimestampError,
                >,
        ),
        (
            canon_cli::arg_rules::DATE_TIME,
            canon_model::timestamp::parse_date_time,
        ),
    ] {
        time_pattern_is_the_shape(pattern, parse);
    }
}

fn time_pattern_is_the_shape(
    pattern: &str,
    parse: fn(
        &str,
    ) -> Result<chrono::DateTime<chrono::Utc>, canon_model::timestamp::TimestampError>,
) {
    assert_eq!(atip::domain::pattern_problem(pattern), None);
    let alphabet: Vec<char> = "0123456789-:TtZz+ .\u{2212}\u{a0}\n".chars().collect();
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % bound as u64).unwrap_or(0)
    };
    let compiled =
        atip::domain::compile(&json!({ "pattern": pattern })).expect("the pattern compiles");
    let mut problems = Vec::new();
    let mut seeds: Vec<String> = [
        "2030-01-01",
        "2030-1-1",
        " 2030-01-01",
        "2030-01-01T10:00:00Z",
        "2030-01-01t10:00:00z",
        "2030-01-01 10:00:00+02:00",
        "2030-01-01T10:00:00.123456789\u{2212}02:00",
        "2030-01-01T10:00:00.123456789-02:00",
        "0001-01-01T00:00:00+00:00",
        "2030-01-01T10:00:60Z",
        "+2030-01-01",
        "-0001-01-01",
        "99999-12-31",
        "2030-01-01T24:00:00Z",
        "2026-02-30",
        "2026-02-30T10:00:00Z",
        "2030-01-01T10:00:00+24:00",
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    for _ in 0..60_000 {
        let length = 6 + next(26);
        seeds.push(
            (0..length)
                .map(|_| alphabet[next(alphabet.len())])
                .collect(),
        );
    }
    for _ in 0..60_000 {
        // Near-misses of a valid time: one character changed, dropped or inserted.
        let base: Vec<char> = "2030-01-01T10:00:00.5+02:00".chars().collect();
        let mut mutated = base.clone();
        match next(3) {
            0 => mutated[next(base.len())] = alphabet[next(alphabet.len())],
            1 => {
                mutated.remove(next(base.len()));
            }
            _ => mutated.insert(next(base.len()), alphabet[next(alphabet.len())]),
        }
        seeds.push(mutated.into_iter().collect());
    }
    let mut accepted = 0;
    for candidate in seeds {
        let parsed = parse(&candidate);
        let admitted = compiled.admits(&json!(candidate));
        if parsed.is_ok() {
            accepted += 1;
            if !admitted {
                problems.push(format!(
                    "the parser accepts {candidate:?} and the pattern refuses it"
                ));
            }
        }
        // What the pattern admits and the parser refuses is a date or a time that does not exist, which the refusal says does not exist (a `Missing`, not a spelling).
        if let (true, Err(error)) = (admitted, &parsed)
            && !matches!(
                error,
                canon_model::timestamp::TimestampError::Missing { .. }
            )
        {
            problems.push(format!(
                "the pattern admits {candidate:?} and the parser refuses its spelling"
            ));
        }
    }
    assert!(
        accepted > 0,
        "the corpus reaches the parser's accepted set ({accepted})"
    );
    assert!(
        problems.is_empty(),
        "{} problems, the first ten:\n{}",
        problems.len(),
        problems
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// atip.constraints.07: a date that is not on the calendar is refused by every option that reads a time, with `USAGE` and the option
/// as `field`; the validator of each command that has one names its options and refuses a call that is otherwise complete.
#[test]
fn atip_constraints_07_every_time_option_declares_the_calendar_validator_and_refuses_an_impossible_date()
 {
    let mut options = 0;
    for doc in rule_support::docs() {
        let time: Vec<&str> = options_of(doc)
            .iter()
            .filter(|option| option["valueName"] == "TIMESTAMP")
            .filter_map(|option| option["name"].as_str())
            .collect();
        if time.is_empty() {
            continue;
        }
        options += time.len();
        let validator = doc["validators"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|validator| {
                time.iter().all(|name| {
                    validator["arguments"]
                        .as_array()
                        .is_some_and(|arguments| arguments.contains(&json!(name)))
                })
            });
        let validator = validator.unwrap_or_else(|| {
            panic!(
                "`{}` reads {time:?} and declares no calendar validator: {:?}",
                doc["command"], doc["validators"]
            )
        });
        assert_eq!(validator["code"], "INPUT_INVALID", "`{}`", doc["command"]);
        for name in &time {
            let call = validator["rejects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|call| call.contains(&format!("--{name}")) && call.contains("2026-02-30"));
            assert!(
                call.is_some(),
                "`{}`: no rejected call gives --{name} 2026-02-30: {:?}",
                doc["command"],
                validator["rejects"]
            );
        }
    }
    assert!(options > 0, "the documents declare time options");
    // The pattern states the shape only: the impossible date matches it, and is the validator's.
    let domain = json!({ "pattern": canon_cli::arg_rules::TIMESTAMP });
    assert_eq!(
        atip::domain::admits(&domain, &json!("2026-02-30")),
        Ok(true)
    );
    refused(
        &run(&["query", "--kind", "change", "--since", "2026-02-30"]),
        "INPUT_INVALID",
        "/since",
    );
}

/// atip.constraints.08: `export --after` later than `--before` is refused with `USAGE` naming `--after` and writes nothing;
/// an equal pair, an earlier `--after` and an empty window stay as they were.
#[test]
fn atip_constraints_08_an_export_window_that_ends_before_it_starts_is_refused() {
    let doc = doc_of("export");
    let validator = doc["validators"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|validator| {
            validator["rejects"].as_array().is_some_and(|calls| {
                calls.contains(&json!(
                    "canon export --kind change --before 2026-01-02 --after 2026-02-01 --json"
                ))
            })
        })
        .unwrap_or_else(|| panic!("no window validator: {:?}", doc["validators"]));
    assert_eq!(validator["code"], "INPUT_INVALID");
    assert!(
        validator["rejects"]
            .as_array()
            .is_some_and(|calls| calls.contains(&json!(
                "canon export --kind change --before 2026-01-02 --after 2026-02-01 --json"
            ))),
        "{validator}"
    );
    let late = run(&[
        "export",
        "--kind",
        "change",
        "--before",
        "2026-01-02",
        "--after",
        "2026-02-01",
    ]);
    refused(&late, "INPUT_INVALID", "/after");
    // Before any read or write: with `--dry-run` and with `--output` too.
    refused(
        &run(&[
            "export",
            "--kind",
            "change",
            "--before",
            "2026-01-02",
            "--after",
            "2026-02-01",
            "--dry-run",
        ]),
        "INPUT_INVALID",
        "/after",
    );
    let home = &STORY.home;
    let dir = copy_of_story();
    let out = dir.path().join("out.ndjson");
    let output = canon_in(
        dir.path(),
        home.path(),
        &[
            "export".into(),
            "--kind".into(),
            "change".into(),
            "--before".into(),
            "2026-01-02".into(),
            "--after".into(),
            "2026-02-01".into(),
            "--output".into(),
            out.to_string_lossy().into_owned(),
            "--json".into(),
        ],
        &[("CANON_ROLE", "implementer")],
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(!out.exists(), "a refused export wrote its output");
    // The same instant on both sides, and an earlier --after, are still an (empty or not) window that succeeds.
    for (after, before) in [("2026-02-01", "2026-02-01"), ("2026-01-01", "2026-02-01")] {
        let ok = run(&[
            "export", "--kind", "change", "--before", before, "--after", after,
        ]);
        assert_eq!(ok.exit, 0, "--after {after} --before {before}: {}", ok.body);
    }
    // An RFC 3339 time with an offset is compared as an instant: 10:00 at +02:00 is 08:00Z, before 09:00Z.
    refused(
        &run(&[
            "export",
            "--kind",
            "change",
            "--after",
            "2026-02-01T10:00:00+02:00",
            "--before",
            "2026-02-01T07:00:00Z",
        ]),
        "INPUT_INVALID",
        "/after",
    );
    assert_eq!(
        run(&[
            "export",
            "--kind",
            "change",
            "--after",
            "2026-02-01T10:00:00+02:00",
            "--before",
            "2026-02-01T09:00:00Z"
        ])
        .exit,
        0
    );
}

/// atip.constraints.10: the edge of the safe range is accepted by every 64-bit integer option, and no declared domain bound is above it.
#[test]
fn atip_constraints_10_the_edge_of_the_safe_range_is_accepted_and_no_domain_goes_beyond_it() {
    for (base, option) in INTEGER_OPTIONS {
        let mut edge = base.to_vec();
        let joined = format!("{option}=9007199254740991");
        edge.push(&joined);
        let accepted = run(&edge);
        assert_ne!(
            accepted.body["error"]["code"],
            "INPUT_INVALID",
            "`{}` {option} 9007199254740991 is the edge and is accepted: {}",
            base.join(" "),
            accepted.body
        );
    }
    for doc in rule_support::docs() {
        for option in options_of(doc) {
            if option["valueType"] != "integer" {
                continue;
            }
            if let Some(maximum) = option["domain"]["maximum"].as_i64() {
                assert!(
                    maximum <= 9_007_199_254_740_991,
                    "`{}` --{}: {maximum}",
                    doc["command"],
                    option["name"]
                );
            }
        }
    }
}

const INTEGER_OPTIONS: [(&[&str], &str); 5] = [
    (&["artifacts", "store", "--dry-run"], "--max-artifact-mib"),
    (
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--class",
            "test-run",
            "--ref",
            "x",
        ],
        "--max-artifact-mib",
    ),
    (&["query", "--kind", "change"], "--limit"),
    (
        &["retrieve", "--for-role", "reviewer", "--domain", "dev"],
        "--top",
    ),
    (&["ingest-records", "--dry-run"], "--interval-secs"),
];

/// atip.constraints.11: an integer option outside ±(2^53-1) is refused, never rounded.
#[test]
fn atip_constraints_11_a_sixty_four_bit_integer_outside_the_safe_range_is_refused_and_never_rounded()
 {
    for (base, option) in INTEGER_OPTIONS {
        for value in [
            "9007199254740992",
            "9007199254740993",
            "18446744073709551616",
            "-9007199254740992",
            "-1",
        ] {
            let mut args = base.to_vec();
            let joined = format!("{option}={value}");
            args.push(&joined);
            let result = run(&args);
            assert_eq!(
                result.exit,
                2,
                "`{}` {option} {value}: {}",
                base.join(" "),
                result.body
            );
            assert_eq!(
                result.body["error"]["code"],
                "INPUT_INVALID",
                "`{}` {option} {value}: {}",
                base.join(" "),
                result.body
            );
            assert_eq!(
                result.body["error"]["field"],
                pointer_of(option),
                "`{}` {option} {value}: {}",
                base.join(" "),
                result.body
            );
        }
    }
    // A negative value written after its option as a separate word is not read as the option's value: the call is refused too.
    for (base, option) in INTEGER_OPTIONS {
        let mut args = base.to_vec();
        args.push(option);
        args.push("-9007199254740992");
        let result = run(&args);
        assert_eq!(
            result.exit,
            2,
            "`{}` {option} -9007199254740992: {}",
            base.join(" "),
            result.body
        );
        assert_eq!(
            result.body["error"]["code"], "INPUT_INVALID",
            "{}",
            result.body
        );
    }
    // Failure path: a domain bound above the safe range is found by the profile check.
    assert!(
        !atip::domain::profile_problems(
            ValueType::Integer,
            &json!({ "maximum": 9_007_199_254_740_992_i64 })
        )
        .is_empty()
    );
}

/// The pointer an input document gives the option `--max-artifact-mib`: `/maxArtifactMib`.
fn pointer_of(option: &str) -> String {
    let mut out = String::from("/");
    let mut up = false;
    for c in option.trim_start_matches('-').chars() {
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

fn options_of(doc: &Value) -> &Vec<Value> {
    doc["options"]
        .as_array()
        .expect("a document lists its options")
}

/// atip.constraints.12: the guides and the checked-in spec say what the documents say: relations are read from the
/// `constraints`, and a generated page lists them.
#[test]
fn atip_constraints_12_the_guides_and_the_spec_read_the_constraints_of_the_documents() {
    let retrieve = doc_of("retrieve");
    assert!(has_names(retrieve, "exactlyOne", &["regime", "domain"]));
    assert!(
        rules(retrieve, "requires")
            .iter()
            .any(|rule| rule["if"]["name"] == "subject" && rule["then"] == json!(["domain"]))
    );
    let init = doc_of("init");
    assert!(has_names(init, "atMostOne", &["policy", "no-policy"]));
    // Every document member is one the contract names; nothing else of a rule is written.
    for doc in rule_support::docs() {
        for rule in doc["constraints"].as_array().into_iter().flatten() {
            for key in rule.as_object().expect("a rule is an object").keys() {
                assert!(
                    ["rule", "names", "if", "then", "code", "help"].contains(&key.as_str())
                        || key.starts_with("x-"),
                    "`{}`: rule member {key}",
                    doc["command"]
                );
            }
        }
        for validator in doc["validators"].as_array().into_iter().flatten() {
            for key in validator
                .as_object()
                .expect("a validator is an object")
                .keys()
            {
                assert!(
                    ["arguments", "code", "description", "rejects"].contains(&key.as_str())
                        || key.starts_with("x-"),
                    "`{}`: validator member {key}",
                    doc["command"]
                );
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ the follow-up round
// (the ATIP author's answers: a relay is a relation, the environment is a stateless input, one code with reasons, the shape of `--input`)

fn words(line: &str) -> Vec<String> {
    let mut all = harness::words(line);
    assert_eq!(all.remove(0), "canon");
    all
}

fn validator_of<'a>(doc: &'a Value, arguments: &[&str]) -> Option<&'a Value> {
    doc["validators"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|validator| validator["arguments"] == json!(arguments))
}

/// atip.constraints.14: `--approver` and `--note` are no domain (the code depends on `--relayed-via`): a validator per code, and the
/// environment's role and actor are validators over `--relayed-via` with `env` declared on `--as` and `--actor`.
#[test]
fn atip_constraints_14_a_relayed_approval_is_a_relation_with_its_validators_and_the_environment_is_declared()
 {
    assert!(
        canon_cli::spec::env_var_names().any(|name| name == "CANON_ROLE"),
        "the spec declares CANON_ROLE"
    );
    for command in [
        "briefs approve",
        "policy approve",
        "divergences accept",
        "migrate",
    ] {
        let doc = doc_of(command);
        let role = validator_of(doc, &["relayed-via", "as"])
            .unwrap_or_else(|| panic!("`{command}`: no role validator: {:?}", doc["validators"]));
        assert_eq!(role["code"], "INPUT_INVALID");
        let answer = validator_of(doc, &["relayed-via", "approver", "note"])
            .unwrap_or_else(|| panic!("`{command}`: no answer validator"));
        assert_eq!(answer["code"], "INPUT_INVALID");
        // The role is the tool-wide variable `CANON_ROLE` (the spec's `envVars`), and `--as` declares no `env` of its own.
        assert!(
            rule_support::view::option(doc, "as").is_none_or(|option| option.get("env").is_none()),
            "`{command}`"
        );
    }
    for command in ["briefs approve", "policy approve", "migrate"] {
        let doc = doc_of(command);
        assert!(
            validator_of(doc, &["relayed-via", "actor"])
                .is_some_and(|validator| validator["code"] == "INPUT_INVALID"),
            "`{command}`"
        );
        assert_eq!(
            rule_support::view::option(doc, "actor").expect("--actor")["env"],
            "CANON_ACTOR",
            "`{command}`"
        );
        // The environment is not "given" for a constraint: `--actor` still requires `--relayed-via` as a rule. `brief approve` (0.46) alone takes `--actor`
        // with `--delegated` as well, so its rules are `atLeastOne` and `forbids` over `--delegated`, not this one.
        if command != "briefs approve" {
            assert!(
                rules(doc, "requires")
                    .iter()
                    .any(|rule| rule["if"]["name"] == "actor"
                        && rule["then"] == json!(["relayed-via"])),
                "`{command}`: {:?}",
                doc["constraints"]
            );
        }
    }
    // The name of the human has one domain, and the code of the human's own answer is its code on both paths (0.37: a blank name under `--relayed-via` was `USAGE`);
    // the words, `--note`, have no domain: the code depends on `--relayed-via`, so a validator holds each.
    let brief = doc_of("briefs approve");
    assert!(
        validator_of(brief, &["note"])
            .is_some_and(|validator| validator["code"] == "APPROVAL_INVALID")
    );
    assert!(
        rule_support::view::option(brief, "note")
            .expect("--note")
            .get("domain")
            .is_none(),
        "`brief approve` --note has a domain"
    );
    for command in ["briefs approve", "policy approve"] {
        assert!(
            rule_support::view::option(doc_of(command), "approver").expect("--approver")["domain"]
                ["pattern"]
                .is_string(),
            "`{command}` --approver has the domain of a name"
        );
        assert!(
            canon_cli::arg_rules::domain_for(command, "approver", Some("NAME")).is_some(),
            "`{command}`: --approver has a domain row"
        );
    }
}

/// atip.constraints.15: each of them refuses in an empty directory with no repository, with its code and the argument at fault;
/// the environment fills the actor and the role; the human's blank answer is `APPROVAL_INVALID`.
#[test]
fn atip_constraints_15_a_relayed_approval_without_role_actor_or_answer_is_refused_before_any_state_is_read()
 {
    let digest = "--digest add-login=sha256:0123456789abcdef";
    let check = |line: &str, envs: &[(&str, &str)], code: &str, field: &str| {
        let outcome = rule_support::run_empty_with(&words(line), envs);
        assert!(!outcome.ok && outcome.exit == 2, "{line}: {outcome:?}");
        assert_eq!(outcome.code.as_deref(), Some(code), "{line}: {outcome:?}");
        assert_eq!(outcome.field.as_deref(), Some(field), "{line}: {outcome:?}");
        assert!(
            outcome.changed.is_empty(),
            "{line}: wrote {:?}",
            outcome.changed
        );
    };
    for command in ["canon briefs approve add-login", "canon policy approve"] {
        let extra = if command.contains("brief") {
            digest
        } else {
            ""
        };
        let base = format!(
            "{command} --approver alice --note ok --relayed-via ask --relay-ref issue:1 {extra}"
        );
        check(
            &format!("{base} --actor impl"),
            &[],
            "INPUT_INVALID",
            "/relayedVia",
        );
        check(
            &base,
            &[("CANON_ROLE", "implementer")],
            "INPUT_INVALID",
            "/relayedVia",
        );
        // A blank name is the domain of `--approver` (0.37), whichever path the call is on: the human's own code.
        check(
            &format!(
                "{command} --note ok --relayed-via ask --relay-ref issue:1 {extra} --as implementer --actor impl --approver \" \""
            ),
            &[],
            "INPUT_INVALID",
            "/approver",
        );
        check(
            &format!(
                "{command} --approver alice --relayed-via ask --relay-ref issue:1 {extra} --as implementer --actor impl --note \" \""
            ),
            &[],
            "INPUT_INVALID",
            "/note",
        );
        // The environment is a stateless input: CANON_ACTOR and CANON_ROLE fill them, and the call goes on to the repository (`CONFIG_REQUIRED`).
        let outcome = rule_support::run_empty_with(
            &words(&base),
            &[("CANON_ROLE", "implementer"), ("CANON_ACTOR", "impl")],
        );
        assert_eq!(
            outcome.code.as_deref(),
            Some("CONFIG_REQUIRED"),
            "{command}: {outcome:?}"
        );
    }
    check(
        "canon briefs approve add-login --approver \" \" --note ok",
        &[],
        "INPUT_INVALID",
        "/approver",
    );
    check(
        "canon briefs approve add-login --approver alice --note \" \"",
        &[],
        "APPROVAL_INVALID",
        "/note",
    );
    check(
        "canon policy approve --approver \" \"",
        &[],
        "INPUT_INVALID",
        "/approver",
    );
    check(
        "canon migrate --commit --plan-digest abc --relayed-via ask --actor impl --approver alice --note ok",
        &[],
        "INPUT_INVALID",
        "/relayedVia",
    );
    check(
        "canon divergences accept auth.login.01 --actor alice --reason why --tracking t --relayed-via ask --approver alice --note ok",
        &[],
        "INPUT_INVALID",
        "/relayedVia",
    );
}

/// atip.constraints.16: the shape of `--input` is the parser's, not a validator's (the ATIP author's ruling): an array on a command whose
/// `input.batch` is false is step-1 `INPUT_INVALID` (`BATCH_UNSUPPORTED`), and `--input` twice is a framing failure (`SYNTAX`). No document declares any of them.
#[test]
fn atip_constraints_16_the_shape_of_input_is_the_parsers_and_no_document_declares_it() {
    for doc in rule_support::docs() {
        for validator in doc["validators"].as_array().into_iter().flatten() {
            assert!(
                !validator["arguments"]
                    .as_array()
                    .is_some_and(|names| names.contains(&json!("input"))),
                "`{}` declares a validator over `input`: {validator}",
                doc["command"]
            );
            for call in validator["rejects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                assert!(
                    !call.contains("--input"),
                    "`{}`: a rejected call carries --input: {call}",
                    doc["command"]
                );
            }
        }
        for example in doc["examples"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            assert!(
                !example.contains("--input -"),
                "`{}`: an example reads stdin: {example}",
                doc["command"]
            );
        }
    }
    for line in [
        "canon artifacts prune --input '[{},{}]'",
        "canon dashboard --input '[{},{}]'",
        "canon ledger compact --input '[{},{}]'",
        "canon migrate --input '[{},{}]'",
        "canon purge --kind run --before 2020-01-01T00:00:00Z --input '[{},{}]'",
    ] {
        let outcome = rule_support::run_empty(&words(line), None);
        assert_eq!(
            (
                outcome.exit,
                outcome.code.as_deref(),
                outcome.reason.as_deref(),
                outcome.field.as_deref()
            ),
            (
                2,
                Some("INPUT_INVALID"),
                Some("BATCH_UNSUPPORTED"),
                Some("")
            ),
            "{line}: {outcome:?}"
        );
        assert!(outcome.changed.is_empty());
    }
    let twice = rule_support::run_empty(&words("canon purge --input '{}' --input '{}'"), None);
    assert_eq!(
        (twice.exit, twice.code.as_deref(), twice.reason.as_deref()),
        (2, Some("INPUT_INVALID"), Some("SYNTAX")),
        "{twice:?}"
    );
}

/// atip.constraints.17: a member of the four approval options that is missing is `EVIDENCE_APPROVAL_REQUIRED`; `EVIDENCE_APPROVAL_INVALID` is one code
/// with two reasons, both exit 2: `MALFORMED` from the arguments alone (before any state is read), `SIGNATURE_MISMATCH` from what reading the signature decides.
#[test]
fn atip_constraints_17_one_approval_code_has_a_reason_for_the_arguments_and_one_for_the_signature()
{
    let registry = run(&["schema", "--error", "EVIDENCE_APPROVAL_INVALID"]);
    assert_eq!(registry.exit, 0, "{}", registry.body);
    let reasons: Vec<&str> = registry.body["data"]["error"]["reasons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["reason"].as_str())
        .collect();
    assert_eq!(
        reasons,
        [
            "MALFORMED",
            "MEANING_NOT_AUTHORIZING",
            "SIGNATURE_MALFORMED",
            "SIGNATURE_MISMATCH",
            "SIGNATURE_REQUIRED",
            "SIGNER_DENIED",
            "SSH_SIGNATURE_RETIRED",
            "VERIFIER_REQUIRED",
        ],
        "{}",
        registry.body
    );
    assert_eq!(registry.body["data"]["error"]["refused"], true);
    // The arguments alone, in an empty directory: each member of the four missing, and a blank approver.
    let add = "canon evidence add --scenario auth.login.01 --class test-run --ref \"npm test\" --role implementer";
    for (extra, code, reason, field) in [
        (
            "--approver alice",
            "EVIDENCE_APPROVAL_REQUIRED",
            None,
            "/approvalRole",
        ),
        (
            "--approver alice --approval-role human",
            "EVIDENCE_APPROVAL_REQUIRED",
            None,
            "/signatureFile",
        ),
        (
            "--approver alice --approval-role human --signature-file nope.sig",
            "EVIDENCE_APPROVAL_REQUIRED",
            None,
            "/approvalAt",
        ),
        (
            "--approval-role human --signature-file nope.sig --approval-at 2030-01-01T00:00:00Z",
            "EVIDENCE_APPROVAL_REQUIRED",
            None,
            "/approver",
        ),
        (
            "--approver \" \" --approval-role human --signature-file nope.sig --approval-at 2030-01-01T00:00:00Z",
            "INPUT_INVALID",
            Some("INVALID_VALUE"),
            "/approver",
        ),
    ] {
        let outcome = rule_support::run_empty(&words(&format!("{add} {extra}")), None);
        assert_eq!(
            (
                outcome.exit,
                outcome.code.as_deref(),
                outcome.reason.as_deref(),
                outcome.field.as_deref()
            ),
            (2, Some(code), reason, Some(field)),
            "{extra}: {outcome:?}"
        );
        assert!(outcome.changed.is_empty());
    }
    // A well-formed set whose signature file is not there: the precondition, in the repository.
    let signed = run(&[
        "evidence",
        "add",
        "--scenario",
        "auth.login.01",
        "--class",
        "test-run",
        "--ref",
        "npm test",
        "--approver",
        "alice",
        "--approval-role",
        "human",
        "--signature-file",
        "nope.sig",
        "--approval-at",
        "2030-01-01T00:00:00Z",
    ]);
    refused(&signed, "EVIDENCE_APPROVAL_INVALID", "/signatureFile");
    assert_eq!(
        signed.body["error"]["reason"], "SIGNATURE_MISMATCH",
        "{}",
        signed.body
    );
}

// ------------------------------------------------------------------------------------------------ round 3 (review of c518cecd)

fn empty(line: &str, role: Option<&str>) -> rule_support::Outcome {
    rule_support::run_empty(&words(line), role)
}

fn assert_refused(outcome: &rule_support::Outcome, code: &str, field: &str) {
    assert!(!outcome.ok && outcome.exit == 2, "{outcome:?}");
    assert_eq!(outcome.code.as_deref(), Some(code), "{outcome:?}");
    assert_eq!(outcome.field.as_deref(), Some(field), "{outcome:?}");
    assert!(outcome.changed.is_empty(), "wrote {:?}", outcome.changed);
}

/// atip.constraints.18: the domains and the constraints a document declares answer before any state is read, in the contract's order
/// (required, domains, constraints in the document's order, validators), the same in an empty directory as in a repository.
#[test]
fn atip_constraints_18_a_declared_domain_or_rule_answers_before_any_state_is_read_and_in_the_contracts_order()
 {
    // The examples of the review: each answered CONFIG_REQUIRED, the missing file or PLAN_SOURCES_REQUIRED.
    let implementer = Some("implementer");
    for (line, code, field) in [
        (
            "canon findings close add-login_1_1 --disposition rejected --actor a",
            "FINDING_REASON_REQUIRED",
            "/reason",
        ),
        (
            "canon findings close add-login_0_1 --disposition fixed --actor a",
            "INPUT_INVALID",
            "/id",
        ),
        (
            "canon divergences add auth.login.01 --state deferred --actor a --reason r",
            "DIVERGENCE_ARGUMENT_INVALID",
            "/expiry",
        ),
        (
            "canon evidence add --scenario auth.login.01 --class test-run --ref r --command-result out.txt",
            "EVIDENCE_ARGUMENT_REQUIRED",
            "/summary",
        ),
        (
            "canon evidence audit auth.login.01 --ref r --evaluator e --evaluator-version 1 --evaluator-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --audit-result confirmed --report-case x",
            "EVIDENCE_ARGUMENT_REQUIRED",
            "/report",
        ),
        (
            "canon evidence approval-payload --rev HEAD --approver alice --approval-at 2030-01-01T00:00:00Z",
            "EVIDENCE_REQUIRED",
            "/task",
        ),
        (
            "canon evidence add --task add-login#1 --class test-run --ref r --report-case x",
            "EVIDENCE_ARGUMENT_REQUIRED",
            "/report",
        ),
        (
            "canon evidence add --scenario auth.login.01 --class test-run --ref r --command-result out.txt --signature-file nosuch",
            "EVIDENCE_ARGUMENT_REQUIRED",
            "/summary",
        ),
    ] {
        assert_refused(&empty(line, implementer), code, field);
    }
    // The same calls with a repository answer the same.
    let repo = run(&[
        "findings",
        "close",
        "add-login_1_1",
        "--disposition",
        "rejected",
        "--actor",
        "a",
    ]);
    refused(&repo, "FINDING_REASON_REQUIRED", "/reason");
    refused(
        &run(&[
            "findings",
            "close",
            "add-login_0_1",
            "--disposition",
            "fixed",
            "--actor",
            "a",
        ]),
        "INPUT_INVALID",
        "/id",
    );
    // The order: a domain before a constraint before a validator, whichever code each has.
    assert_refused(
        &empty(
            "canon findings create --change add-login --round 0 --seq 1 --severity note --actor a --summary s --introduced-rev r --introduced-unknown",
            implementer,
        ),
        "INPUT_INVALID",
        "/round",
    );
    assert_refused(
        &empty(
            "canon findings create --change add-login --round 1 --seq 1 --severity blocker --actor a --summary s --introduced-rev r --introduced-unknown",
            implementer,
        ),
        "FINDING_ARGUMENT_INVALID",
        "/introducedUnknown",
    );
    assert_refused(
        &empty(
            "canon evidence add --scenario auth.login.01 --report junit:r.xml --artifact auth.login.01=a.txt --class audit --ref r --summary s",
            implementer,
        ),
        "EVIDENCE_ARGUMENT_INVALID",
        "/class",
    );
    // The field is the first argument of the rule in the rule's own order, not the order on the command line.
    assert_refused(
        &empty(
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --introduced-unknown --introduced-rev r",
            implementer,
        ),
        "FINDING_ARGUMENT_INVALID",
        "/introducedUnknown",
    );
    assert_refused(
        &empty("canon init --policy light --no-policy", None),
        "INPUT_INVALID",
        "/noPolicy",
    );
}

/// atip.constraints.20: `requires` is enforced when the argument it names conflicts with one present (clap skips it): `migrate`.
#[test]
fn atip_constraints_20_a_requires_clap_skips_because_of_a_conflict_is_enforced() {
    let digest =
        "--commit --plan-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    // `--approver` stands alone since 0.73: a person approves the move of the policy with it, and `--note` is what they said.
    for (given, missing) in [("--actor a", "/relayedVia"), ("--note c", "/approver")] {
        assert_refused(
            &empty(&format!("canon migrate {digest} {given}"), None),
            "INPUT_INVALID",
            missing,
        );
    }
    // The rest of the relation is intact: a revert answers at the repository, and a relayed commit names its role.
    assert_ne!(
        empty(&format!("canon migrate-revert {digest}"), None)
            .code
            .as_deref(),
        Some("INPUT_INVALID")
    );
    assert_refused(
        &empty(
            &format!("canon migrate {digest} --relayed-via ask --actor a --approver b --note c"),
            None,
        ),
        "INPUT_INVALID",
        "/relayedVia",
    );
}

/// atip.constraints.21: a negative number joined to an integer option is that option's value, so the refusal names the
/// option; as a word of its own it is no value; `-0` is 0.
#[test]
fn atip_constraints_21_a_negative_integer_names_its_option_and_minus_zero_is_zero() {
    for (line, field) in [
        ("canon query --kind change --limit=-1", "/limit"),
        (
            "canon query --kind change --limit=-9007199254740992",
            "/limit",
        ),
        (
            "canon artifacts store --max-artifact-mib=-1",
            "/maxArtifactMib",
        ),
        (
            "canon artifacts store --max-artifact-mib=-9007199254740992",
            "/maxArtifactMib",
        ),
        ("canon ingest-records --interval-secs=-1", "/intervalSecs"),
        (
            "canon retrieve --for-role reviewer --domain dev --top=-1",
            "/top",
        ),
        (
            "canon findings create --change add-login --round=-1 --seq 1 --severity note --actor a --summary s",
            "/round",
        ),
    ] {
        assert_refused(&empty(line, Some("implementer")), "INPUT_INVALID", field);
    }
    assert_refused(
        &empty("canon query --kind change --limit -1", None),
        "INPUT_INVALID",
        "",
    );
    // `-0` is the integer 0: accepted where 0 is, refused for the minimum where it is not.
    let zero = empty(
        "canon ingest-records --interval-secs=-0 --dry-run",
        Some("implementer"),
    );
    assert_ne!(zero.code.as_deref(), Some("INPUT_INVALID"), "{zero:?}");
    // A plus sign is no integer spelling.
    assert_refused(
        &empty(
            "canon ingest-records --interval-secs +0 --dry-run",
            Some("implementer"),
        ),
        "INPUT_INVALID",
        "/intervalSecs",
    );
    assert_refused(
        &empty("canon query --kind change --limit=-0", None),
        "INPUT_INVALID",
        "/limit",
    );
    assert_refused(
        &empty(
            "canon retrieve --for-role reviewer --domain dev --top=-0",
            Some("implementer"),
        ),
        "INPUT_INVALID",
        "/top",
    );
    // The edge of the safe range with a space: accepted; one above, refused.
    assert_ne!(
        empty("canon query --kind change --limit 9007199254740991", None)
            .code
            .as_deref(),
        Some("INPUT_INVALID")
    );
    assert_refused(
        &empty("canon query --kind change --limit 9007199254740992", None),
        "INPUT_INVALID",
        "/limit",
    );
}

/// atip.constraints.22: the `retrieve` refusal of a role that disagrees with its regime names the option `--for-role`.
#[test]
fn atip_constraints_22_the_retrieve_role_regime_refusal_names_for_role() {
    let outcome = empty(
        "canon retrieve --for-role reviewer --regime dev/canon/join-spine/9c93d024b1a2",
        None,
    );
    assert_refused(&outcome, "INPUT_INVALID", "/regime");
    let message = outcome.message.unwrap_or_default();
    assert!(
        message.contains("--for-role") && !message.contains("--role "),
        "{message}"
    );
}

// ------------------------------------------------------------------------------------------------ round 4 (review of 575a91b6)

/// A call in a copy of the story repo: the exit, the envelope and what the call changed.
fn run_in_copy(args: &[&str]) -> (Run, Vec<std::path::PathBuf>) {
    let dir = copy_of_story();
    let before = harness::tree(dir.path());
    let mut argv: Vec<String> = args.iter().map(ToString::to_string).collect();
    argv.push("--json".to_string());
    let output = canon_in(
        dir.path(),
        STORY.home.path(),
        &argv,
        &[("CANON_ROLE", "implementer")],
    );
    let changed = harness::changed(&before, &harness::tree(dir.path()));
    (
        Run {
            exit: output.status.code().unwrap_or(-1),
            body: serde_json::from_slice(&output.stdout).unwrap_or(Value::Null),
        },
        changed,
    )
}

/// atip.constraints.23: the stateless stage is part of batch preflight: any element with a stateless fault (a domain, a constraint or a
/// validator) refuses the batch with exit 2 before any element writes, `field` pointed at the element.
#[test]
fn atip_constraints_23_a_stateless_fault_in_any_batch_element_refuses_the_batch_before_it_writes() {
    let good = r#"{"change":"add-login","round":1,"seq":5,"severity":"note","actor":"alice","summary":"fine"}"#;
    for (bad, code, field) in [
        (
            r#"{"change":"add-login","round":1,"seq":6,"severity":"blocker","actor":"alice","summary":"no origin"}"#,
            "FINDING_INTRODUCED_REQUIRED",
            "/1/severity",
        ),
        (
            r#"{"change":"add-login","round":0,"seq":6,"severity":"note","actor":"alice","summary":"round zero"}"#,
            "INPUT_INVALID",
            "/1/round",
        ),
        (
            r#"{"change":"add-login","round":1,"seq":6,"severity":"note","actor":"alice","summary":"both","introducedRev":"HEAD","introducedUnknown":true}"#,
            "FINDING_ARGUMENT_INVALID",
            "/1/introducedUnknown",
        ),
        (
            r#"{"change":"add-login","round":1,"seq":6,"severity":"note","actor":"alice","summary":"two\nrows"}"#,
            "INPUT_INVALID",
            "/1/summary",
        ),
    ] {
        for batch in [format!("[{good},{bad}]"), format!("[{bad},{good}]")] {
            let (outcome, changed) = run_in_copy(&["findings", "create", "--input", &batch]);
            let index = i32::from(batch.starts_with(&format!("[{good}")));
            assert_eq!(outcome.exit, 2, "{batch}: {}", outcome.body);
            assert_eq!(
                outcome.body["error"]["code"], code,
                "{batch}: {}",
                outcome.body
            );
            let at = outcome.body["error"]["field"].as_str().unwrap_or_default();
            assert!(
                at.starts_with(&field.replace("/1", &format!("/{index}"))),
                "{batch}: field {at}"
            );
            assert!(
                changed.is_empty(),
                "{batch}: a refused batch wrote {changed:?}"
            );
        }
    }
    // The same elements, one at a time, are refused the same way; a batch of good elements still writes.
    let (single, _) = run_in_copy(&[
        "findings",
        "create",
        "--change",
        "add-login",
        "--round",
        "0",
        "--seq",
        "6",
        "--severity",
        "note",
        "--actor",
        "alice",
        "--summary",
        "x",
    ]);
    assert_eq!(single.body["error"]["code"], "INPUT_INVALID");
    let two = format!("[{good},{}]", good.replace("\"seq\":5", "\"seq\":6"));
    let (written, changed) = run_in_copy(&["findings", "create", "--input", &two]);
    assert_eq!(written.exit, 0, "{}", written.body);
    assert!(!changed.is_empty());
}

/// atip.constraints.24: the calendar of a time option, the forms of `--surface-ref` and `--introduced-rev` are validators of the stage, not
/// clap's: they answer after the domains and the constraints, whatever the order of the call.
#[test]
fn atip_constraints_24_the_semantic_checks_clap_ran_answer_after_the_domains_and_the_constraints() {
    let implementer = Some("implementer");
    // A broken constraint (the four approval options go together) and an impossible date: the constraint answers.
    assert_refused(
        &empty(
            "canon evidence add --scenario auth.login.01 --class test-run --ref r --approver alice --approval-at 2026-02-30T10:00:00Z",
            implementer,
        ),
        "EVIDENCE_APPROVAL_REQUIRED",
        "/approvalRole",
    );
    // A date alone is no date-time: the domain of `--approval-at` refuses it before the constraint (0.37).
    assert_refused(
        &empty(
            "canon evidence add --scenario auth.login.01 --class test-run --ref r --approver alice --approval-at 2026-02-01",
            implementer,
        ),
        "INPUT_INVALID",
        "/approvalAt",
    );
    // A broken domain (the shape of a time) before the calendar, a calendar when nothing else is broken.
    assert_refused(
        &empty("canon query --kind change --since tomorrow", None),
        "INPUT_INVALID",
        "/since",
    );
    let calendar = empty("canon query --kind change --since 2026-02-30", None);
    assert_refused(&calendar, "INPUT_INVALID", "/since");
    assert!(
        !calendar.message.unwrap_or_default().contains("2026-02-30"),
        "the value is not repeated (ATIP-0006@2.0 1.1)"
    );
    // The divergence options too: `--expiry` and `--as-of` are judged by the stage (the constraint first, then the calendar).
    assert_refused(
        &empty(
            "canon divergences add auth.login.01 --state deferred --expiry 2026-02-30 --actor a",
            implementer,
        ),
        "DIVERGENCE_ARGUMENT_INVALID",
        "/reason",
    );
    assert_refused(
        &empty(
            "canon divergences list --as-of 2026-02-30 --limit 1 --all",
            None,
        ),
        "INPUT_INVALID",
        "/all",
    );
    assert_refused(
        &empty(
            "canon divergences add auth.login.01 --state deferred --reason why --expiry 2026-02-30 --actor a",
            implementer,
        ),
        "INPUT_INVALID",
        "/expiry",
    );
    assert_refused(
        &empty("canon divergences list --as-of 2026-02-30", None),
        "INPUT_INVALID",
        "/asOf",
    );
    assert_refused(
        &empty("canon divergences list --as-of tomorrow", None),
        "INPUT_INVALID",
        "/asOf",
    );
    // The same for `--introduced-rev self` beside a broken exclusivity, and a lone `self`.
    assert_refused(
        &empty(
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --introduced-rev self --introduced-unknown",
            implementer,
        ),
        "FINDING_ARGUMENT_INVALID",
        "/introducedUnknown",
    );
    assert_refused(
        &empty(
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --introduced-rev self",
            implementer,
        ),
        "INPUT_INVALID",
        "/introducedRev",
    );
    // `--surface-ref` on `evidence add`: the form.
    assert_refused(
        &empty(
            "canon evidence add --scenario auth.login.01 --class test-run --ref r --surface-ref /etc/passwd",
            implementer,
        ),
        "INPUT_INVALID",
        "/surfaceRef",
    );
    // A batch refuses them in preflight too.
    let (outcome, changed) = run_in_copy(&[
        "findings",
        "create",
        "--input",
        r#"[{"change":"add-login","round":1,"seq":5,"severity":"note","actor":"a","summary":"ok"},{"change":"add-login","round":1,"seq":6,"severity":"note","actor":"a","summary":"x","introducedRev":"self"}]"#,
    ]);
    assert_eq!(outcome.exit, 2, "{}", outcome.body);
    assert_eq!(outcome.body["error"]["code"], "INPUT_INVALID");
    assert!(changed.is_empty());
}

/// atip.constraints.25: an integer refusal says the declared bound, and clap's own range sentence never contradicts a declared minimum.
#[test]
fn atip_constraints_25_an_integer_refusal_names_the_declared_bound() {
    let id = empty(
        "canon findings close add-login_0_1 --disposition fixed",
        Some("implementer"),
    );
    assert_refused(&id, "INPUT_INVALID", "/id");
    let zero = empty(
        "canon findings create --change add-login --round 0 --seq 1 --severity note --actor a --summary s",
        Some("implementer"),
    );
    assert_refused(&zero, "INPUT_INVALID", "/round");
    assert!(zero.message.unwrap_or_default().contains("\"minimum\":1"));
    let negative = empty(
        "canon findings create --change add-login --round=-1 --seq 1 --severity note --actor a --summary s",
        Some("implementer"),
    );
    assert_refused(&negative, "INPUT_INVALID", "/round");
    let message = negative.message.unwrap_or_default();
    assert!(message.contains("4294967295"), "{message}");
    let limit = empty("canon query --kind change --limit 0", None);
    assert!(limit.message.unwrap_or_default().contains("\"minimum\":1"));
    let seq = empty(
        "canon findings create --change add-login --round 1 --seq 4294967296 --severity note --actor a --summary s",
        Some("implementer"),
    );
    assert_refused(&seq, "INPUT_INVALID", "/seq");
    assert!(seq.message.unwrap_or_default().contains("4294967295"));
}

/// atip.constraints.26: in a directory with no repository a batch answers the first stateless fault of any element, in preflight; a
/// batch with no such fault reaches the repository only when its first element runs, and answers its absence there (spec 11.11).
#[test]
fn atip_constraints_26_a_stateless_fault_in_a_later_element_beats_the_first_elements_missing_repository()
 {
    for (command, items, code, field) in [
        (
            "export",
            r#"[{"kind":"change"},{"kind":"change","after":"2026-02-01","before":"2026-01-02"}]"#,
            "INPUT_INVALID",
            "/1/after",
        ),
        (
            "artifacts store",
            r#"[{},{"maxArtifactMib":0}]"#,
            "INPUT_INVALID",
            "/1/maxArtifactMib",
        ),
        (
            "ingest-records",
            r#"[{},{"intervalSecs":-1}]"#,
            "INPUT_INVALID",
            "/1/intervalSecs",
        ),
        (
            "ingest-plans",
            r#"[{},{"dialect":"nope"}]"#,
            "INPUT_INVALID",
            "/1/planSource",
        ),
    ] {
        let outcome = empty(&format!("canon {command} --input '{items}'"), None);
        assert_refused(&outcome, code, field);
        // The same batch with every element valid is not refused in preflight: the first element runs and fails with the missing repository.
        let valid = items
            .replace(
                r#"{"kind":"change","after":"2026-02-01","before":"2026-01-02"}"#,
                r#"{"kind":"change"}"#,
            )
            .replace(r#"{"maxArtifactMib":0}"#, "{}")
            .replace(r#"{"intervalSecs":-1}"#, "{}")
            .replace(r#"{"dialect":"nope"}"#, "{}");
        let ran = empty(&format!("canon {command} --input '{valid}'"), None);
        assert_eq!(
            (ran.exit, ran.code.as_deref(), ran.field.as_deref()),
            (1, Some("BATCH_INCOMPLETE"), Some("/0")),
            "{command}: {ran:?}"
        );
    }
}
