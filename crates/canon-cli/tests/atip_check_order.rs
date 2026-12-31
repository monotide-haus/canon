//! The order of the stateless checks (canon 0.35 `canon-0-35-canon-check-order`, atip/1 1.2 spec 11.7 step 6, 10.8.1, 10.8.3,
//! `L1.check-order` of approaches/checker.md): an invocation that breaks two stages at once is answered by the earlier one, with its
//! code and `field`: a failure to parse (the earliest on the line), then `required`, then the domains, the constraints and the
//! validators. Tests are named by scenario id (`atip.checkorder.NN`).
//!
//! The sweeps build their calls the way the checker does, from the command documents alone: the document's example is the passing
//! invocation, and each pair changes it to break two stages. The answer of the pair is held to the answer of the earlier stage broken
//! alone (or, for two constraints, to the first rule the document lists that the call breaks). Every call runs in an empty directory with
//! an empty environment: the stateless stage answers before any state is read.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
mod rule_support;

use std::sync::Mutex;

use rule_support::calls::{self, Source};
use rule_support::search::{
    Assignment, Found, Goal, complete, constraints, parse_call, walk_pairs,
};
use rule_support::{Outcome, declared_role, given_from, run_empty_with, violations};
use serde_json::Value;

/// The call that breaks rule `at` of `doc` and, when it can, nothing else: read from the stored table (`tests/atip/rule_calls.jsonl`), which
/// holds what the search of every set of the arguments the rules name found, and shared by the sweeps of this binary.
fn violate(doc: &Value, _rules: &[atip::doc::Constraint], at: usize) -> Option<Found> {
    calls::read(doc, &example_of(doc), Source::Doc, Goal::Violate(at))
        .map(|found| completed(doc, found))
}

/// The call of a search with every required argument the search did not name, as the passing example gives it: the rules say which
/// arguments break them, and a call must still be whole for the stateless stage to reach them.
fn completed(doc: &Value, found: Found) -> Found {
    complete(doc, &example_of(doc), found)
}

// -------------------------------------------------------------------------------------------------------------- the calls

/// The example of a command: the invocation that passes (without `canon` and `--json`).
fn example_of(doc: &Value) -> Vec<String> {
    rule_support::search::doc_example(doc)
}

/// The arguments the example gives, by name.
fn passing(doc: &Value) -> Assignment {
    parse_call(doc, &example_of(doc))
        .unwrap_or_else(|problem| panic!("`{}`: {problem}", doc["command"]))
        .text
}

/// The options of a document in the order it declares them, and its operands before them.
fn arguments(doc: &Value) -> Vec<&Value> {
    doc["operands"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(doc["options"].as_array().into_iter().flatten())
        .collect()
}

fn is_operand(doc: &Value, name: &str) -> bool {
    rule_support::is_operand(doc, name)
}

/// The `field` an answer names for the argument `name`: its pointer in the input document.
fn field_for(doc: &Value, name: &str) -> String {
    rule_support::view::pointer(doc, name)
}

/// The words of a call: the command path, then the arguments as the assignment gives them. Options are written as `--name=value`,
/// in the document's order (or its reverse), the operands before them (or after, when `operands_last`); an operand that starts with a
/// dash comes after `--`. Nothing the assignment does not name is added.
fn render(doc: &Value, assignment: &Assignment, reversed: bool) -> Vec<String> {
    let mut words: Vec<String> = doc["path"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|word| word.as_str().map(str::to_string))
        .collect();
    let mut operand_words: Vec<String> = Vec::new();
    for operand in doc["operands"].as_array().into_iter().flatten() {
        if let Some(values) = assignment.get(operand["name"].as_str().unwrap_or_default()) {
            operand_words.extend(values.iter().cloned());
        }
    }
    let mut option_words: Vec<Vec<String>> = Vec::new();
    for option in doc["options"].as_array().into_iter().flatten() {
        let name = option["name"].as_str().unwrap_or_default();
        let Some(values) = assignment.get(name) else {
            continue;
        };
        for value in values {
            option_words.push(vec![if matches!(
                option["valueType"].as_str(),
                Some("switch" | "count")
            ) {
                format!("--{name}")
            } else {
                format!("--{name}={value}")
            }]);
        }
    }
    if reversed {
        option_words.reverse();
    }
    let dashed = operand_words.iter().any(|word| word.starts_with('-'));
    if reversed && !dashed {
        words.extend(option_words.into_iter().flatten());
        words.extend(operand_words);
    } else if dashed {
        words.extend(option_words.into_iter().flatten());
        words.push("--".to_string());
        words.extend(operand_words);
    } else {
        words.extend(operand_words);
        words.extend(option_words.into_iter().flatten());
    }
    words
}

/// Runs a call in an empty directory with an empty environment and the role the call declares.
fn run(doc: &Value, assignment: &Assignment, words: &[String]) -> Outcome {
    let path = doc["command"].as_str().unwrap_or_default();
    match declared_role(path, assignment) {
        Some(role) => run_empty_with(words, &[("CANON_ROLE", role)]),
        None => run_empty_with(words, &[]),
    }
}

/// What a refusal answers: its code and its `field`.
fn answer(outcome: &Outcome) -> (Option<String>, Option<String>) {
    (outcome.code.clone(), outcome.field.clone())
}

fn refused(outcome: &Outcome) -> bool {
    !outcome.ok && outcome.exit == 2
}

/// A value outside the domain of the argument, when the document or the tool's table gives one: a row's `outside` value, else one just
/// beyond an integer bound.
fn broken_value(doc: &Value, argument: &Value) -> Option<String> {
    let path = doc["command"].as_str().unwrap_or_default();
    let name = argument["name"].as_str().unwrap_or_default();
    let operand = is_operand(doc, name);
    if let Some(row) = canon_cli::arg_rules::domain_for(path, name, argument["valueName"].as_str())
        && let Some(value) = row
            .outside
            .iter()
            .find(|value| !(operand && value.starts_with('-')))
    {
        return Some((*value).to_string());
    }
    if argument["valueType"] == "integer" {
        if let Some(minimum) = argument["domain"]["minimum"].as_i64() {
            return Some((minimum - 1).to_string());
        }
        if let Some(maximum) = argument["domain"]["maximum"].as_i64() {
            return Some((maximum + 1).to_string());
        }
    }
    None
}

/// The arguments with a value outside their domain, in the operation document's argument order.
fn breakable(doc: &Value) -> Vec<(String, String)> {
    let path = doc["command"].as_str().unwrap_or_default();
    let spec = canon_cli::spec::input_spec(&canon_cli::spec::op_id(path)).expect("operation input");
    let arguments = arguments(doc);
    spec.arguments
        .iter()
        .filter_map(|declared| {
            let name = rule_support::view::kebab(&declared.name);
            let arg = arguments.iter().copied().find(|arg| arg["name"] == name)?;
            if matches!(arg["valueType"].as_str(), Some("switch" | "count" | "enum"))
                || matches!(name.as_str(), "as" | "json")
            {
                return None;
            }
            broken_value(doc, arg).map(|value| (name, value))
        })
        .collect()
}

/// The `required` arguments of a document, operands in their order and then options in their declaration order.
fn required(doc: &Value) -> Vec<String> {
    arguments(doc)
        .into_iter()
        .filter(|argument| argument["required"] == true && argument["name"] != "json")
        .filter_map(|argument| argument["name"].as_str().map(str::to_string))
        .collect()
}

fn in_parallel<T: Sync>(jobs: &[T], work: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let next = Mutex::new(0usize);
    let problems = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                loop {
                    let at = {
                        let mut next = next.lock().expect("the counter");
                        let at = *next;
                        *next += 1;
                        at
                    };
                    let Some(job) = jobs.get(at) else { return };
                    let found = work(job);
                    problems.lock().expect("the problems").extend(found);
                }
            });
        }
    });
    let mut problems = problems.into_inner().expect("the problems");
    problems.sort();
    problems
}

/// Every command document that a call can be built for: the command has an example the sweeps can read.
fn commands() -> Vec<&'static Value> {
    rule_support::docs()
        .into_iter()
        .filter(|doc| doc["examples"][0].is_string() && parse_call(doc, &example_of(doc)).is_ok())
        .collect()
}

fn empty(line: &str, envs: &[(&str, &str)]) -> Outcome {
    run_empty_with(&harness::words(line.trim_start_matches("canon ")), envs)
}

/// `CANON_ROLE` is no input document: the refusal names the variable in its message and has no `field`.
fn assert_role_invalid(outcome: &Outcome) {
    assert!(refused(outcome), "{outcome:?}");
    assert_eq!(
        (outcome.code.as_deref(), outcome.field.as_deref()),
        (Some("ROLE_INVALID"), None),
        "{outcome:?}"
    );
    assert!(
        outcome
            .message
            .as_deref()
            .is_some_and(|message| message.contains("CANON_ROLE")),
        "{outcome:?}"
    );
    assert!(
        outcome.changed.is_empty(),
        "a refusal wrote {:?}",
        outcome.changed
    );
}

fn assert_answer(outcome: &Outcome, code: &str, field: &str) {
    assert!(refused(outcome), "{outcome:?}");
    assert_eq!(
        (outcome.code.as_deref(), outcome.field.as_deref()),
        (Some(code), Some(field)),
        "{outcome:?}"
    );
    assert!(
        outcome.changed.is_empty(),
        "a refusal wrote {:?}",
        outcome.changed
    );
}

// ----------------------------------------------------------------------------------------------------------------- F1

/// atip.checkorder.01: two failures to parse are answered by the one earliest on the command line, in every command: two unknown
/// options, and an unknown option before or after a value that is not one of the `possibleValues` of `--as`.
#[test]
fn atip_checkorder_01_the_earliest_failure_to_parse_answers() {
    let docs = commands();
    let problems = in_parallel(&docs, |doc| {
        let mut problems = Vec::new();
        let path = doc["command"].as_str().unwrap_or_default();
        let base = passing(doc);
        let words = render(doc, &base, false);
        for (extra, field) in [
            (vec!["--zz-first", "--zz-second"], "/zzFirst"),
            (vec!["--zz-second", "--zz-first"], "/zzSecond"),
            (vec!["--zz-first", "--as=zzz"], "/zzFirst"),
            (vec!["--as=zzz", "--zz-first"], ""),
        ] {
            let mut call = words.clone();
            call.extend(extra.iter().map(ToString::to_string));
            let outcome = run(doc, &base, &call);
            if !refused(&outcome)
                || answer(&outcome) != (Some("INPUT_INVALID".to_string()), Some(field.to_string()))
            {
                problems.push(format!(
                    "`{path}`: `{}` answered {:?}, not INPUT_INVALID {field}",
                    call.join(" "),
                    answer(&outcome)
                ));
            }
        }
        problems
    });
    assert!(docs.len() > 60, "{} commands", docs.len());
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// atip.checkorder.02 (the failure path): a value of the wrong type that comes before an unknown option answers, not the unknown
/// option; the call of the brief, `canon finding close --bogus --seq x ...`, is answered by the unknown option that comes first.
#[test]
fn atip_checkorder_02_a_value_of_the_wrong_type_before_an_unknown_option_answers() {
    let implementer = [("CANON_ROLE", "implementer")];
    let typed = empty(
        "canon findings create --change add-login --round x --bogus --seq 1",
        &implementer,
    );
    assert_answer(&typed, "INPUT_INVALID", "/round");
    let unknown = empty(
        "canon findings create --bogus --change add-login --round x --seq 1",
        &implementer,
    );
    assert_answer(&unknown, "INPUT_INVALID", "/bogus");
    let two = empty(
        "canon findings close add-login_1_1 --bogus --other --disposition fixed",
        &implementer,
    );
    assert_answer(&two, "INPUT_INVALID", "/bogus");
    // A command word the tree lacks is a failure to parse too, ahead of a broken domain further on.
    let word = empty("canon findings nosuch --round 0", &[]);
    assert_eq!(
        (word.code.as_deref(), word.field.as_deref()),
        (Some("OPERATION_NOT_FOUND"), None),
        "{word:?}"
    );
}

// ----------------------------------------------------------------------------------------------------------------- F2

/// atip.checkorder.03: a failure to parse answers before a missing required argument, and a missing required argument answers
/// before a broken domain or constraint; among several missing, the operands come first and then the options in declaration order.
#[test]
fn atip_checkorder_03_a_missing_required_argument_is_answered_after_a_failure_to_parse_and_before_the_rest()
 {
    let docs: Vec<&Value> = commands()
        .into_iter()
        .filter(|doc| !required(doc).is_empty())
        .collect();
    let pairs = Mutex::new(0usize);
    let problems = in_parallel(&docs, |doc| {
        let mut problems = Vec::new();
        let path = doc["command"].as_str().unwrap_or_default();
        let base = passing(doc);
        let needed = required(doc);
        let rules = constraints(doc);
        // The first and the last required argument, each alone and both: the field is the first missing in the document's order.
        let mut cases: Vec<Vec<String>> = vec![
            vec![needed[0].clone()],
            vec![needed[needed.len() - 1].clone()],
        ];
        if needed.len() > 1 {
            cases.push(vec![needed[needed.len() - 1].clone(), needed[0].clone()]);
        }
        for missing in cases {
            let mut assignment = base.clone();
            for name in &missing {
                assignment.remove(name);
            }
            // A command line fills the operands from the left: whichever is left out, the last ones have no value. One that takes
            // several gets what there is, so there the operand that was left out is the one without a value.
            let is_operand = |name: &&String| {
                let operands = doc["operands"].as_array().map_or(&[][..], Vec::as_slice);
                operands
                    .iter()
                    .all(|operand| operand["cli"]["variadic"] != true)
                    && operands
                        .iter()
                        .any(|operand| operand["name"] == name.as_str())
            };
            let operands: Vec<&String> = needed.iter().filter(is_operand).collect();
            let left_out = missing.iter().filter(is_operand).count();
            let expected = operands[operands.len() - left_out..]
                .first()
                .copied()
                .or_else(|| needed.iter().find(|name| missing.contains(name)))
                .map_or_default(|name| field_for(doc, name));
            let words = render(doc, &assignment, false);
            let alone = run(doc, &assignment, &words);
            *pairs.lock().expect("count") += 1;
            if !(refused(&alone)
                && answer(&alone) == (Some("INPUT_INVALID".to_string()), Some(expected.clone())))
            {
                problems.push(format!(
                    "`{path}`: `{}` answered {:?}, not INPUT_INVALID {expected}",
                    words.join(" "),
                    answer(&alone)
                ));
                continue;
            }
            // A failure to parse beside it answers first.
            let mut with_unknown = words;
            with_unknown.push("--zz-first".to_string());
            let outcome = run(doc, &assignment, &with_unknown);
            if answer(&outcome)
                != (
                    Some("INPUT_INVALID".to_string()),
                    Some("/zzFirst".to_string()),
                )
            {
                problems.push(format!(
                    "`{path}`: `{}` answered {:?}, not the unknown option",
                    with_unknown.join(" "),
                    answer(&outcome)
                ));
            }
            // A broken domain of another argument, written first on the line and last, answers after it.
            if let Some((name, value)) = breakable(doc)
                .into_iter()
                .find(|(name, _)| !missing.contains(name))
            {
                let mut broken = assignment.clone();
                broken.insert(name, vec![value]);
                for reversed in [false, true] {
                    let call = render(doc, &broken, reversed);
                    let outcome = run(doc, &broken, &call);
                    *pairs.lock().expect("count") += 1;
                    if answer(&outcome) != answer(&alone) {
                        problems.push(format!(
                            "`{path}`: `{}` answered {:?}, not the missing required {:?}",
                            call.join(" "),
                            answer(&outcome),
                            answer(&alone)
                        ));
                    }
                }
            }
            // A broken constraint answers after it too.
            for at in 0..rules.len() {
                let Some(found) = violate(doc, &rules, at) else {
                    continue;
                };
                let mut broken = assignment.clone();
                broken.extend(
                    found
                        .assignment
                        .iter()
                        .filter(|(name, _)| !missing.contains(name))
                        .map(|(name, values)| (name.clone(), values.clone())),
                );
                let given = given_from(doc, &broken);
                if violations(&rules, &given).is_empty() {
                    continue;
                }
                let call = render(doc, &broken, false);
                let outcome = run(doc, &broken, &call);
                *pairs.lock().expect("count") += 1;
                if answer(&outcome) != answer(&alone) {
                    problems.push(format!("`{path}`: `{}` breaks {} and misses {missing:?}; answered {:?}, not the missing required {:?}", call.join(" "), rule_support::label(&rules[at]), answer(&outcome), answer(&alone)));
                }
            }
        }
        problems
    });
    assert!(
        docs.len() > 20,
        "{} commands with a required argument",
        docs.len()
    );
    assert!(
        *pairs.lock().expect("count") > 100,
        "the sweep is not empty"
    );
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// atip.checkorder.04 (the failure path): only a required argument missing is `USAGE` naming it; only a domain broken is the domain's code.
#[test]
fn atip_checkorder_04_a_missing_required_argument_alone_and_a_broken_domain_alone_keep_their_own_codes()
 {
    let missing = empty(
        "canon findings create --round 1 --seq 1 --severity note --actor a --summary s",
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&missing, "INPUT_INVALID", "/change");
    let domain = empty(
        "canon findings create --change add-login --round 0 --seq 1 --severity note --actor a --summary s",
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&domain, "INPUT_INVALID", "/round");
    let both = empty(
        "canon findings create --round 0 --seq 1 --severity note --actor a --summary s",
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&both, "INPUT_INVALID", "/change");
    // An operand missing is named by its own name, and comes before an option missing.
    let operand = empty(
        "canon findings close --disposition fixed",
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&operand, "INPUT_INVALID", "/id");
}

// ----------------------------------------------------------------------------------------------------------------- F3

/// atip.checkorder.05: a broken domain is answered before a broken constraint, and of two broken domains the first in the document's
/// order answers, whatever order the command line gives them in.
#[test]
fn atip_checkorder_05_a_broken_domain_is_answered_before_a_constraint_and_before_a_later_domain() {
    let docs = commands();
    let pairs = Mutex::new((0usize, 0usize));
    let problems = in_parallel(&docs, |doc| {
        let mut problems = Vec::new();
        let path = doc["command"].as_str().unwrap_or_default();
        let base = passing(doc);
        let rules = constraints(doc);
        let broken = breakable(doc);
        // Two domains: each alone answers for itself; the pair answers as the first in the document's order, written either way round.
        for (first, second) in broken.iter().zip(broken.iter().skip(1)) {
            let (mut one, mut two, mut both) = (base.clone(), base.clone(), base.clone());
            one.insert(first.0.clone(), vec![first.1.clone()]);
            two.insert(second.0.clone(), vec![second.1.clone()]);
            both.insert(first.0.clone(), vec![first.1.clone()]);
            both.insert(second.0.clone(), vec![second.1.clone()]);
            let (alone_first, alone_second) = (
                run(doc, &one, &render(doc, &one, false)),
                run(doc, &two, &render(doc, &two, false)),
            );
            if !refused(&alone_first)
                || !refused(&alone_second)
                || answer(&alone_first) == answer(&alone_second)
            {
                continue;
            }
            for reversed in [false, true] {
                let call = render(doc, &both, reversed);
                let outcome = run(doc, &both, &call);
                pairs.lock().expect("count").0 += 1;
                if answer(&outcome) != answer(&alone_first) {
                    problems.push(format!(
                        "`{path}`: `{}` answered {:?}, not the first domain's {:?}",
                        call.join(" "),
                        answer(&outcome),
                        answer(&alone_first)
                    ));
                }
            }
        }
        // A domain and a constraint.
        for at in 0..rules.len() {
            let Some((name, value)) = broken
                .iter()
                .find(|(name, _)| !rules[at].members().contains(&name.as_str()))
            else {
                continue;
            };
            let Some(found) = violate(doc, &rules, at) else {
                continue;
            };
            let mut alone = base.clone();
            alone.insert(name.clone(), vec![value.clone()]);
            let domain_alone = run(doc, &alone, &render(doc, &alone, false));
            let mut combined = found.assignment.clone();
            combined.insert(name.clone(), vec![value.clone()]);
            let given = given_from(doc, &combined);
            if !refused(&domain_alone) || violations(&rules, &given).is_empty() {
                continue;
            }
            let constraint_alone = run(
                doc,
                &found.assignment,
                &render(doc, &found.assignment, false),
            );
            if answer(&constraint_alone) == answer(&domain_alone) {
                continue;
            }
            for reversed in [false, true] {
                let call = render(doc, &combined, reversed);
                let outcome = run(doc, &combined, &call);
                pairs.lock().expect("count").1 += 1;
                if answer(&outcome) != answer(&domain_alone) {
                    problems.push(format!("`{path}`: `{}` breaks {} and the domain of --{name}; answered {:?}, not the domain's {:?}", call.join(" "), rule_support::label(&rules[at]), answer(&outcome), answer(&domain_alone)));
                }
            }
        }
        problems
    });
    let (domains, with_constraints) = *pairs.lock().expect("count");
    assert!(
        domains > 10 && with_constraints > 20,
        "the sweep is not empty: {domains} pairs of domains, {with_constraints} of a domain and a constraint"
    );
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// atip.checkorder.06 (the call of the brief and its failure paths): `--round 0 --promote --no-promote` is the domain's, a constraint
/// alone is the constraint's.
#[test]
fn atip_checkorder_06_the_round_domain_answers_before_the_promote_conflict() {
    let rest = "--change add-login --seq 1 --severity note --actor a --summary s";
    let both = empty(
        &format!("canon findings create {rest} --round 0 --promote --no-promote"),
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&both, "INPUT_INVALID", "/round");
    let flipped = empty(
        &format!("canon findings create {rest} --no-promote --promote --round 0"),
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&flipped, "INPUT_INVALID", "/round");
    let constraint = empty(
        &format!("canon findings create {rest} --round 1 --promote --no-promote"),
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&constraint, "INPUT_INVALID", "/noPromote");
    // Two domains broken: the first in the document's order (`--round` before `--seq`), though `--seq` is written first.
    let two = empty(
        "canon findings create --change add-login --seq 0 --round 0 --severity note --actor a --summary s",
        &[("CANON_ROLE", "implementer")],
    );
    assert_answer(&two, "INPUT_INVALID", "/round");
}

// ----------------------------------------------------------------------------------------------------------------- F4

/// atip.checkorder.07: of two broken constraints with different codes the first the document lists answers, with its field; and a
/// constraint is answered before a validator.
#[test]
fn atip_checkorder_07_the_first_constraint_the_document_lists_answers() {
    let docs = commands();
    let pairs = Mutex::new(0usize);
    let problems = in_parallel(&docs, |doc| {
        let mut problems = Vec::new();
        let path = doc["command"].as_str().unwrap_or_default();
        let rules = constraints(doc);
        // Every rule against the later ones of another code, at most eight pairs for a command (the calls are read from the stored table: a search
        // for a call that breaks two rules looks at every set of the arguments the rules name).
        let visited = walk_pairs(&rules, |first, second| {
            calls::read(
                doc,
                &example_of(doc),
                Source::Doc,
                Goal::Both(first, second),
            )
        });
        for ((first, second), found) in visited {
            let Some(found) = found.map(|found| completed(doc, found)) else {
                continue;
            };
            let given = given_from(doc, &found.assignment);
            let Some((at, fault)) = violations(&rules, &given).into_iter().next() else {
                continue;
            };
            let expected = (
                Some(rule_support::search::code_of(&rules[at])),
                Some(field_for(doc, &fault)),
            );
            for reversed in [false, true] {
                let call = render(doc, &found.assignment, reversed);
                let outcome = run(doc, &found.assignment, &call);
                *pairs.lock().expect("count") += 1;
                if answer(&outcome) != expected {
                    problems.push(format!(
                        "`{path}`: `{}` breaks {} and {}; answered {:?}, not {expected:?}",
                        call.join(" "),
                        rule_support::label(&rules[first]),
                        rule_support::label(&rules[second]),
                        answer(&outcome)
                    ));
                }
            }
        }
        problems
    });
    assert!(*pairs.lock().expect("count") > 40, "the sweep is not empty");
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// atip.checkorder.08: a validator's `rejects` call, changed to break a constraint too, is answered by the constraint; unchanged it is
/// the validator's.
#[test]
fn atip_checkorder_08_a_constraint_is_answered_before_a_validator() {
    let docs = commands();
    let pairs = Mutex::new(0usize);
    let problems = in_parallel(&docs, |doc| {
        let mut problems = Vec::new();
        let path = doc["command"].as_str().unwrap_or_default();
        let rules = constraints(doc);
        for validator in doc["validators"].as_array().into_iter().flatten() {
            let Some(call) = validator["rejects"][0].as_str() else {
                continue;
            };
            let mut words = harness::words(call);
            words.remove(0);
            words.retain(|word| word != "--json");
            let Ok(parsed) = parse_call(doc, &words) else {
                continue;
            };
            let code = validator["code"].as_str().unwrap_or_default().to_string();
            // The call a validator rejects is the one the tool lists: no role in the environment (a relayed approval is refused for the want of one).
            let alone = run_empty_with(&words, &[]);
            if !refused(&alone) || alone.code.as_deref() != Some(code.as_str()) {
                problems.push(format!(
                    "`{path}`: `{call}` answered {:?}, not the validator's {code}",
                    answer(&alone)
                ));
                continue;
            }
            let own: Vec<&str> = validator["arguments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            for at in 0..rules.len() {
                if rule_support::search::code_of(&rules[at]) == code {
                    continue;
                }
                let Some(found) = violate(doc, &rules, at) else {
                    continue;
                };
                let mut combined = parsed.text.clone();
                for (name, values) in &found.assignment {
                    if !own.contains(&name.as_str()) {
                        combined.insert(name.clone(), values.clone());
                    }
                }
                let given = given_from(doc, &combined);
                let Some((first, fault)) = violations(&rules, &given).into_iter().next() else {
                    continue;
                };
                if rule_support::search::code_of(&rules[first]) == code {
                    continue;
                }
                let expected = (
                    Some(rule_support::search::code_of(&rules[first])),
                    Some(field_for(doc, &fault)),
                );
                let call = render(doc, &combined, false);
                let outcome = run_empty_with(&call, &[]);
                *pairs.lock().expect("count") += 1;
                if answer(&outcome) != expected {
                    problems.push(format!("`{path}`: `{}` breaks {} and the validator {code}; answered {:?}, not {expected:?}", call.join(" "), rule_support::label(&rules[at]), answer(&outcome)));
                }
            }
        }
        problems
    });
    assert!(*pairs.lock().expect("count") > 5, "the sweep is not empty");
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// atip.checkorder.18 (the failure path of F4): a constraint broken beside a validator's fault is answered by the constraint, and each of
/// the two alone keeps its own code: the constraint's call is not swallowed by the validator, nor the validator's by the constraint.
#[test]
fn atip_checkorder_18_a_constraint_beside_a_validators_fault_answers_and_each_alone_keeps_its_code()
{
    // brief approve: `--relay-ref` needs `--relayed-via` (a constraint, USAGE); a blank `--note` is a validator (APPROVAL_INVALID).
    let validator = empty(
        "canon briefs approve add-login --approver alice --note \" \"",
        &[],
    );
    assert_answer(&validator, "APPROVAL_INVALID", "/note");
    let constraint = empty(
        "canon briefs approve add-login --approver alice --note ok --relay-ref ref1",
        &[],
    );
    assert_answer(&constraint, "INPUT_INVALID", "/relayedVia");
    let both = empty(
        "canon briefs approve add-login --approver alice --note \" \" --relay-ref ref1",
        &[],
    );
    assert_answer(&both, "INPUT_INVALID", "/relayedVia");
    let flipped = empty(
        "canon briefs approve add-login --relay-ref ref1 --approver alice --note \" \"",
        &[],
    );
    assert_answer(&flipped, "INPUT_INVALID", "/relayedVia");
    // `--actor` without `--relayed-via` or `--delegated` is refused by the validator of `brief approve`; a blank `--note` beside it is answered by the same field.
    let actor = empty(
        "canon briefs approve add-login --approver alice --note ok --actor impl",
        &[],
    );
    assert_answer(&actor, "INPUT_INVALID", "/actor");
    // The name of the human is a domain (0.37), which answers before a constraint: a blank `--approver` is `APPROVAL_INVALID` beside the same constraint.
    let domain = empty(
        "canon briefs approve add-login --approver \" \" --note ok",
        &[],
    );
    assert_answer(&domain, "INPUT_INVALID", "/approver");
    let domain_first = empty(
        "canon briefs approve add-login --approver \" \" --note ok --actor impl",
        &[],
    );
    assert_answer(&domain_first, "INPUT_INVALID", "/approver");
    // policy approve: the same, its `--approver` holds the one domain.
    let domain = empty("canon policy approve --approver \" \"", &[]);
    assert_answer(&domain, "INPUT_INVALID", "/approver");
    let domain_first = empty("canon policy approve --approver \" \" --actor impl", &[]);
    assert_answer(&domain_first, "INPUT_INVALID", "/approver");
}

// ----------------------------------------------------------------------------------------------------------------- F5

/// atip.checkorder.09: an unknown `CANON_ROLE` is a check that depends on an environment value, so it is a validator and answers
/// last; alone it is `ROLE_INVALID`; an explicit `--as` that is no role is a failure to parse.
#[test]
fn atip_checkorder_09_an_unknown_role_in_the_environment_answers_after_every_other_stateless_check()
{
    let bogus = [("CANON_ROLE", "bogus")];
    let rest = "--change add-login --seq 1 --severity note --actor a --summary s";
    // Alone: the role.
    let alone = empty(&format!("canon findings create {rest} --round 1"), &bogus);
    assert_role_invalid(&alone);
    assert_role_invalid(&empty("canon status", &bogus));
    // Beside a broken domain, a missing required argument, a broken constraint, a validator and a failure to parse: those answer.
    assert_answer(
        &empty(&format!("canon findings create {rest} --round 0"), &bogus),
        "INPUT_INVALID",
        "/round",
    );
    assert_answer(
        &empty(
            "canon findings create --seq 1 --severity note --actor a --summary s --round 1",
            &bogus,
        ),
        "INPUT_INVALID",
        "/change",
    );
    assert_answer(
        &empty(
            &format!("canon findings create {rest} --round 1 --promote --no-promote"),
            &bogus,
        ),
        "INPUT_INVALID",
        "/noPromote",
    );
    assert_answer(
        &empty("canon export --kind change --before 2026-02-30", &bogus),
        "INPUT_INVALID",
        "/before",
    );
    assert_answer(
        &empty(
            &format!("canon findings create {rest} --round 1 --zz-first"),
            &bogus,
        ),
        "INPUT_INVALID",
        "/zzFirst",
    );
    // The relayed approval's own role validator names the variable too, after the constraints.
    let digest =
        "add-login=sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let relay = empty(
        &format!(
            "canon briefs approve add-login --relayed-via ask --actor a --approver alice --note ok --digest {digest}"
        ),
        &bogus,
    );
    assert_role_invalid(&relay);
    let relay_constraint = empty(
        "canon briefs approve add-login --actor a --approver alice --note ok",
        &bogus,
    );
    assert_answer(&relay_constraint, "INPUT_INVALID", "/actor");
}

/// atip.checkorder.10 (the failure path): a role the explicit `--as` names that is none is a failure to parse, as before (`USAGE`, `--as`),
/// answered by the stage that reads it and ahead of the later ones; and `--as` overrides an unknown `CANON_ROLE`.
#[test]
fn atip_checkorder_10_an_explicit_role_that_is_none_keeps_its_code_and_overrides_the_variable() {
    let rest = "--change add-login --seq 1 --severity note --actor a --summary s";
    let implementer = [("CANON_ROLE", "implementer")];
    assert_answer(
        &empty(
            &format!("canon findings create {rest} --round 1 --as zzz"),
            &implementer,
        ),
        "INPUT_INVALID",
        "",
    );
    assert_answer(
        &empty(
            &format!("canon findings create {rest} --round 0 --as zzz"),
            &implementer,
        ),
        "INPUT_INVALID",
        "",
    );
    assert_answer(
        &empty(
            &format!("canon findings create {rest} --round 0 --as zzz"),
            &[("CANON_ROLE", "bogus")],
        ),
        "INPUT_INVALID",
        "",
    );
    let overridden = empty(
        &format!("canon findings create {rest} --round 1 --as implementer"),
        &[("CANON_ROLE", "bogus")],
    );
    assert_ne!(
        overridden.code.as_deref(),
        Some("ROLE_INVALID"),
        "{overridden:?}"
    );
    assert_eq!(
        empty(
            &format!("canon findings create {rest} --round 0 --as implementer"),
            &[("CANON_ROLE", "bogus")]
        )
        .code
        .as_deref(),
        Some("INPUT_INVALID")
    );
}

// ----------------------------------------------------------------------------------------------------------------- F6

/// atip.checkorder.11: the `field` of a violated rule is the one the contract's table names, for each of the five rule kinds.
#[test]
fn atip_checkorder_11_the_field_of_each_kind_of_rule_follows_the_contracts_table() {
    let implementer = [("CANON_ROLE", "implementer")];
    // requires: the first name of `then` the call does not give.
    assert_answer(
        &empty("canon ingest-plans --dialect superpowers", &[]),
        "INPUT_INVALID",
        "/planSource",
    );
    assert_answer(
        &empty("canon migrate --note x", &implementer),
        "INPUT_INVALID",
        "/approver",
    );
    // forbids: the first name of `then` the call gives, in the rule's order, not the call's.
    assert_answer(
        &empty(
            "canon briefs approve add-login --delegated --note ok --approver alice",
            &implementer,
        ),
        "INPUT_INVALID",
        "/approver",
    );
    assert_answer(
        &empty(
            "canon briefs approve add-login --delegated --approver alice --note ok",
            &implementer,
        ),
        "INPUT_INVALID",
        "/approver",
    );
    // atMostOne: the second of the names the call gives, in the rule's order, whatever order the line gives them in.
    assert_answer(
        &empty(
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --no-promote --promote",
            &implementer,
        ),
        "INPUT_INVALID",
        "/noPromote",
    );
    assert_answer(
        &empty(
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --promote --no-promote",
            &implementer,
        ),
        "INPUT_INVALID",
        "/noPromote",
    );
    // exactlyOne, several given: the second given in the rule's order; none given: the first name of the rule.
    assert_answer(
        &empty(
            "canon retrieve --for-role reviewer --domain dev --regime reviewer/canon/join-spine/9c93d024b1a2",
            &[],
        ),
        "INPUT_INVALID",
        "/domain",
    );
    assert_answer(
        &empty("canon retrieve --for-role reviewer", &[]),
        "INPUT_INVALID",
        "/regime",
    );
    assert_answer(
        &empty(
            "canon reviews scenario auth.login.01 --actor a --original-spec-ref HEAD --upstream-ref HEAD",
            &implementer,
        ),
        "INPUT_INVALID",
        "/originalSpecRef",
    );
    assert_answer(
        &empty(
            "canon reviews scenario auth.login.01 --actor a",
            &implementer,
        ),
        "INPUT_INVALID",
        "/upstreamRef",
    );
    assert_answer(
        &empty("canon reviews change add-login --actor a", &implementer),
        "INPUT_INVALID",
        "/upstreamRef",
    );
    // atLeastOne: the first name of the rule when the call gives none of them.
    assert_answer(
        &empty("canon evidence add --scenario auth.login.01", &implementer),
        "INPUT_INVALID",
        "/class",
    );
    assert_answer(
        &empty(
            "canon evidence add --scenario auth.login.01 --class test-run",
            &implementer,
        ),
        "INPUT_INVALID",
        "/ref",
    );
    assert_answer(
        &empty("canon evidence add --class test-run --ref r", &implementer),
        "EVIDENCE_REQUIRED",
        "/task",
    );
    assert_answer(
        &empty(
            "canon evidence approval-payload --approver a --approval-at 2030-01-01T00:00:00Z",
            &implementer,
        ),
        "EVIDENCE_REQUIRED",
        "/task",
    );
}

/// atip.checkorder.12 (every rule): the answer for each rule of each command is the code of the rule and the field the table names for
/// the way the rule is broken: held to the document's rules by the same function the sweeps use.
#[test]
fn atip_checkorder_12_every_rule_is_answered_with_the_field_of_the_first_argument_at_fault() {
    let docs = commands();
    let count = Mutex::new(0usize);
    let problems = in_parallel(&docs, |doc| {
        let mut problems = Vec::new();
        let path = doc["command"].as_str().unwrap_or_default();
        // The crate owns schema's parser and selector checks, exercised by the schema operation tests.
        if path == "schema" {
            return problems;
        }
        let rules = constraints(doc);
        for at in 0..rules.len() {
            let Some(found) = violate(doc, &rules, at) else {
                continue;
            };
            let given = given_from(doc, &found.assignment);
            let Some((first, fault)) = violations(&rules, &given).into_iter().next() else {
                continue;
            };
            let expected = (
                Some(rule_support::search::code_of(&rules[first])),
                Some(field_for(doc, &fault)),
            );
            let call = render(doc, &found.assignment, false);
            let outcome = run(doc, &found.assignment, &call);
            *count.lock().expect("count") += 1;
            if answer(&outcome) != expected {
                problems.push(format!(
                    "`{path}`: `{}` breaks {}; answered {:?}, not {expected:?}",
                    call.join(" "),
                    rule_support::label(&rules[at]),
                    answer(&outcome)
                ));
            }
        }
        problems
    });
    assert!(*count.lock().expect("count") > 50, "the sweep is not empty");
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// atip.checkorder.19 (the failure path of F6): a call that satisfies a rule is not answered with that rule's `field`, for each of the
/// five kinds; its twin that breaks the rule is. The near miss is the case a table that names a field for every call would get wrong.
#[test]
fn atip_checkorder_19_a_call_that_satisfies_a_rule_is_not_answered_with_the_rules_field() {
    let implementer = [("CANON_ROLE", "implementer")];
    // (rule kind, the call that satisfies the rule, the call that breaks it, the field the broken call names)
    let pairs: [(&str, &str, &str, &str); 5] = [
        (
            "requires",
            "canon ingest-plans --dialect superpowers --plan-source plans",
            "canon ingest-plans --dialect superpowers",
            "/planSource",
        ),
        (
            "forbids",
            "canon briefs approve add-login --approver alice --note ok",
            "canon briefs approve add-login --delegated --approver alice",
            "/approver",
        ),
        (
            "atMostOne",
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --promote",
            "canon findings create --change add-login --round 1 --seq 1 --severity note --actor a --summary s --promote --no-promote",
            "/noPromote",
        ),
        (
            "exactlyOne",
            "canon retrieve --for-role reviewer --regime reviewer/canon/join-spine/9c93d024b1a2",
            "canon retrieve --for-role reviewer",
            "/regime",
        ),
        (
            "atLeastOne",
            "canon evidence add --scenario auth.login.01 --class test-run --ref r",
            "canon evidence add --scenario auth.login.01",
            "/class",
        ),
    ];
    for (kind, satisfied, broken, field) in pairs {
        let outcome = empty(broken, &implementer);
        assert!(
            refused(&outcome) && outcome.field.as_deref() == Some(field),
            "{kind}: `{broken}` names {field}: {outcome:?}"
        );
        let outcome = empty(satisfied, &implementer);
        assert_ne!(
            outcome.field.as_deref(),
            Some(field),
            "{kind}: `{satisfied}` satisfies the rule and is not answered with {field}: {outcome:?}"
        );
        assert!(
            outcome.changed.is_empty(),
            "{kind}: a call the stateless stage lets through wrote {:?}",
            outcome.changed
        );
    }
}

// ------------------------------------------------------------------------------------------------------------- --input

/// atip.checkorder.13: the order is the same with `--input` and without it: a document that breaks a domain and a constraint is
/// answered by the domain, a missing required key by the missing key, and the code is the one argv gives.
#[test]
fn atip_checkorder_13_the_order_is_the_same_through_an_input_document() {
    let implementer = [("CANON_ROLE", "implementer")];
    let flag = empty(
        "canon findings create --change add-login --seq 1 --severity note --actor a --summary s --round 0 --promote --no-promote",
        &implementer,
    );
    let document = empty(
        r#"canon findings create --input '{"change":"add-login","seq":1,"severity":"note","actor":"a","summary":"s","round":0,"promote":true,"noPromote":true}'"#,
        &implementer,
    );
    assert_eq!(flag.code, document.code, "{flag:?} {document:?}");
    assert_eq!(flag.code.as_deref(), Some("INPUT_INVALID"));
    assert!(
        document
            .field
            .as_deref()
            .is_some_and(|field| field.ends_with("round")),
        "{document:?}"
    );
    let missing_flag = empty(
        "canon findings create --seq 1 --severity note --actor a --summary s --round 0",
        &implementer,
    );
    let missing_document = empty(
        r#"canon findings create --input '{"seq":1,"severity":"note","actor":"a","summary":"s","round":0}'"#,
        &implementer,
    );
    assert_eq!(
        missing_flag.code, missing_document.code,
        "{missing_flag:?} {missing_document:?}"
    );
    assert_eq!(missing_flag.code.as_deref(), Some("INPUT_INVALID"));
    assert!(
        missing_document
            .field
            .as_deref()
            .is_some_and(|field| field.ends_with("change")),
        "{missing_document:?}"
    );
    let constraint_flag = empty(
        "canon findings create --change add-login --seq 1 --severity note --actor a --summary s --round 1 --promote --no-promote",
        &implementer,
    );
    let constraint_document = empty(
        r#"canon findings create --input '{"change":"add-login","seq":1,"severity":"note","actor":"a","summary":"s","round":1,"promote":true,"noPromote":true}'"#,
        &implementer,
    );
    assert_eq!(
        constraint_flag.code, constraint_document.code,
        "{constraint_flag:?} {constraint_document:?}"
    );
    assert_eq!(constraint_flag.code.as_deref(), Some("INPUT_INVALID"));
}

// ------------------------------------------------------------------------------------------------------------ the tables

/// atip.checkorder.14: the rules clap used to enforce while it parsed (`conflicts_with`, `requires`, `required_unless_present`,
/// `ArgGroup`) are the tool's tables, so no relation is declared to clap: the command tree has none, and the parser alone accepts a
/// call that breaks one, which the stateless stage then refuses.
#[test]
fn atip_checkorder_14_the_command_tree_declares_no_relation_to_clap() {
    let mut root = canon_cli::cli::command();
    root.build();
    let mut leaves = 0;
    fn walk(command: &clap::Command, leaves: &mut usize, problems: &mut Vec<String>) {
        if command.get_name() == "schema" {
            return;
        }
        let children: Vec<&clap::Command> = command
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
            .collect();
        if children.is_empty() {
            *leaves += 1;
            if command
                .get_groups()
                .any(|group| group.is_required_set() || !group.clone().is_multiple())
            {
                problems.push(format!("`{}` declares an ArgGroup", command.get_name()));
            }
            for arg in command.get_arguments() {
                if !command.get_arg_conflicts_with(arg).is_empty() {
                    problems.push(format!(
                        "`{}` --{} declares a conflict",
                        command.get_name(),
                        arg.get_id()
                    ));
                }
            }
        }
        for child in children {
            walk(child, leaves, problems);
        }
    }
    let mut problems = Vec::new();
    walk(&root, &mut leaves, &mut problems);
    assert!(leaves > 60, "{leaves} leaves");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // `--promote --no-promote` parses (the parser has no conflict) and is refused by the tables.
    let relaxed = canon_cli::arg_rules::relaxed::tree(canon_cli::cli::command());
    relaxed
        .try_get_matches_from([
            "canon",
            "findings",
            "list",
            "--change",
            "add-login",
            "--all",
            "--limit",
            "5",
        ])
        .expect("the parser has no conflict to refuse");
}

/// A rule of the tables as the document says it (the options by their long names).
fn rule_json(rule: &canon_cli::arg_rules::Rule) -> Value {
    let mut member = serde_json::Map::new();
    member.insert(
        "rule".into(),
        serde_json::to_value(rule.kind).expect("a rule kind"),
    );
    if let Some(when) = &rule.when {
        let mut condition = serde_json::Map::new();
        condition.insert("name".into(), when.name.into());
        if !when.values.is_empty() {
            condition.insert("in".into(), serde_json::json!(when.values));
        }
        member.insert("if".into(), Value::Object(condition));
        member.insert("then".into(), serde_json::json!(rule.then));
    } else {
        member.insert("names".into(), serde_json::json!(rule.names));
    }
    if let Some(code) = rule.code {
        member.insert("code".into(), code.into());
    }
    if let Some(help) = rule.help {
        member.insert("help".into(), help.into());
    }
    Value::Object(member)
}

/// atip.checkorder.15 (the failure path): the order table is not decorative: a rule table row that is removed makes the sweeps fail,
/// which is checked here by the rules a document lists being the ones `rules_of` gives (the document is built from it).
#[test]
fn atip_checkorder_15_the_document_lists_the_rules_the_stateless_stage_enforces() {
    let mut root = canon_cli::cli::command();
    root.build();
    let mut checked = 0;
    for doc in rule_support::docs() {
        let path = doc["command"].as_str().unwrap_or_default();
        if canon_cli::schema::meta_for(path).is_none() {
            continue;
        }
        let node = path.split(' ').fold(&root, |command, word| {
            command
                .find_subcommand(word)
                .expect("a command of the tree")
        });
        let enforced: Vec<serde_json::Value> = canon_cli::arg_rules::rules_of(node, path)
            .iter()
            .map(rule_json)
            .collect();
        let listed: Vec<Value> = doc["constraints"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            listed, enforced,
            "`{path}`: the document lists the rules the stage enforces, in its order"
        );
        checked += listed.len();
    }
    assert!(checked > 50, "{checked} rules");
}

// ------------------------------------------------------------------------------------------ a tool-wide option before the command

/// atip.checkorder.17: a `--as` that is no role, written before the command words or after a group word, is a failure to parse at the place it
/// was written: it answers ahead of an unknown command word, a missing command or a group without a command that follows it; an unknown option
/// or an unknown command word written before it still answers first. And the refusal of two options that exclude each other names the closed
/// set of the one at fault.
#[test]
fn atip_checkorder_17_a_leading_unknown_role_answers_before_an_unknown_or_missing_command() {
    for line in [
        "canon --as zzz nosuch",
        "canon --as zzz",
        "canon --as=zzz findings nosuch",
        "canon --as zzz findings",
        "canon --json --as zzz nosuch",
        "canon --repo . --as zzz status",
        "canon findings --as zzz nosuch",
        "canon findings --as=zzz nosuch",
        "canon findings --repo . --as zzz nosuch",
        "canon findings --as zzz",
        "canon findings --json --as zzz nosuch",
    ] {
        let outcome = empty(line, &[]);
        // `--as` is no argument of the operation the call names: the answer names it by the pointer of the tool-wide option (`/as`) or, once the
        // parser has taken a word of the path, by the root of the document.
        assert_eq!(
            (outcome.code.as_deref(), outcome.reason.as_deref()),
            (Some("INPUT_INVALID"), Some("INVALID_VALUE")),
            "`{line}`: {outcome:?}"
        );
        assert!(
            matches!(outcome.field.as_deref(), Some("/as" | "")),
            "`{line}`: {outcome:?}"
        );
        assert_eq!(outcome.exit, 2, "`{line}`");
        assert!(outcome.changed.is_empty());
    }
    // Written the same way after a leaf it was always answered where it stood; an unknown option before it answers first.
    assert_eq!(
        empty("canon status --as zzz", &[]).reason.as_deref(),
        Some("INVALID_VALUE")
    );
    // an unknown option before any command word: the call names no operation (canon-0-63-atip-check-018 F1)
    let unknown = empty("canon --bogus --as zzz nosuch", &[]);
    assert_eq!(
        (unknown.code.as_deref(), unknown.field.as_deref()),
        (Some("OPERATION_REQUIRED"), None),
        "{unknown:?}"
    );
    // An unknown command word written before the `--as` answers first, and a `--as` that names a role is not a failure.
    for line in [
        "canon findings nosuch --as zzz",
        "canon findings --as reviewer nosuch",
        "canon findings --as=reviewer nosuch",
    ] {
        let word = empty(line, &[]);
        assert_eq!(
            (word.code.as_deref(), word.field.as_deref()),
            (Some("OPERATION_NOT_FOUND"), None),
            "`{line}`: {word:?}"
        );
    }
    let word = empty("canon nosuch", &[]);
    assert_eq!(
        (word.code.as_deref(), word.field.as_deref()),
        (Some("OPERATION_NOT_FOUND"), None),
        "{word:?}"
    );
    let bare = empty("canon findings", &[]);
    assert_eq!(bare.code.as_deref(), Some("OPERATION_REQUIRED"), "{bare:?}");
    // The pair that excludes itself names the second of its names.
    let pair = empty("canon init --policy light --no-policy", &[]);
    assert_eq!(
        (
            pair.code.as_deref(),
            pair.reason.as_deref(),
            pair.field.as_deref()
        ),
        (Some("INPUT_INVALID"), Some("CONSTRAINT"), Some("/noPolicy")),
        "{pair:?}"
    );
}
