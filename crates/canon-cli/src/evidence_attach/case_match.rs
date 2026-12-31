//! Which cases of a report are a scenario's own, and which a `--report-case` names.

use super::ReportCase;

/// The scenario ids `case` is for, as written (module doc): every tag
/// shaped like one, else those its classname leads with, then its name.
pub(crate) fn case_scenario_tokens(case: &ReportCase) -> Vec<String> {
    let tags: Vec<String> = case.tags.iter().filter(|t| is_id(t)).cloned().collect();
    if !tags.is_empty() {
        return tags;
    }
    let text = id_text(case);
    let Some((start, end)) = leading_id(text) else {
        return Vec::new();
    };
    std::iter::once(&text[start..end])
        .chain(ids_right_after(&text[end..]))
        .map(str::to_string)
        .collect()
}

/// Where the ids of `case` stand: its classname when that has one, else its name.
pub(crate) fn id_text(case: &ReportCase) -> &str {
    if leading_id_end(&case.group).is_some() {
        &case.group
    } else {
        &case.name
    }
}

/// Whether the whole of `token` is one dotted scenario id.
fn is_id(token: &str) -> bool {
    leading_id_end(token) == Some(token.len()) && token.split('.').count() == 3
}

/// The dotted ids `rest` begins with, each after spaces and commas alone.
fn ids_right_after(rest: &str) -> impl Iterator<Item = &str> {
    let mut rest = rest;
    std::iter::from_fn(move || {
        let next = rest.trim_start_matches([' ', ',']);
        let is_of_id =
            |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-');
        let end = next.bytes().take_while(|b| is_of_id(*b)).count();
        // a full stop or a dash after an id is the title's
        let token = next[..end].trim_end_matches(['.', '-']);
        let after = &next[token.len()..];
        if next.len() == rest.len() || !is_id(token) {
            return None;
        }
        rest = after;
        Some(token)
    })
}

/// Where the first scenario id of `text` starts and ends.
fn leading_id(text: &str) -> Option<(usize, usize)> {
    let end = leading_id_end(text)?;
    let bytes = text.as_bytes();
    // `leading_id_end` guarantees `<area><sep><surface><sep><digits>`.
    let digits = bytes[..end]
        .iter()
        .rev()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let separator_at = end - digits - 1;
    let separator = bytes[separator_at];
    let segment = |b: &&u8| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || (separator == b'.' && **b == b'-')
    };
    let surface_start = separator_at
        - bytes[..separator_at]
            .iter()
            .rev()
            .take_while(segment)
            .count();
    let area_end = surface_start - 1;
    let start = area_end - bytes[..area_end].iter().rev().take_while(segment).count();
    Some((start, end))
}

/// Whether `--report-case <name>` names `case`.
pub(crate) fn names_case(case: &ReportCase, name: &str) -> bool {
    case.name == name || case.name.ends_with(&format!("::{name}"))
}

/// No report case could be bound.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CaseMatchError {
    /// Nothing to match by: no `--scenario` and no `--report-case`.
    #[error("no --scenario to match the report by; name the case with --report-case")]
    NothingToMatchBy,
    /// Nothing in the report matched. `wanted` reads `for scenario `x` or named `y``.
    #[error(
        "no case {wanted} among its {total} case(s); start the test name with the scenario id or tag it, or name the case with --report-case"
    )]
    NoMatch { wanted: String, total: usize },
}

/// Every case this evidence binds (module doc): the ones whose own
/// scenario id is this one, plus the ones `explicit` names, each once,
/// in report order. Empty is an error.
pub fn match_cases<'c>(
    cases: &'c [ReportCase],
    explicit: &[String],
    scenario_id: Option<&str>,
) -> Result<Vec<&'c ReportCase>, CaseMatchError> {
    if explicit.is_empty() && scenario_id.is_none() {
        return Err(CaseMatchError::NothingToMatchBy);
    }
    let matched: Vec<&ReportCase> = cases
        .iter()
        .filter(|c| {
            scenario_id.is_some_and(|id| owns_scenario(c, id))
                || explicit.iter().any(|name| names_case(c, name))
        })
        .collect();
    if matched.is_empty() {
        let mut wanted = Vec::new();
        if let Some(id) = scenario_id {
            wanted.push(format!("for scenario `{id}`"));
        }
        wanted.extend(explicit.iter().map(|n| format!("named `{n}`")));
        return Err(CaseMatchError::NoMatch {
            wanted: wanted.join(" or "),
            total: cases.len(),
        });
    }
    Ok(matched)
}

/// Whether `case` is `id`'s own case (module doc): a Cucumber tag equal
/// to `id`, or `id` as the case's LEADING scenario id — the first
/// scenario-id-shaped token of its full name, read as a runner writes
/// it: the classname (a describe path) first, then the name — or one of
/// the ids right after that. A case for `game.session.04` that mentions
/// `game.session.01` later is `.04`'s alone.
pub(crate) fn owns_scenario(case: &ReportCase, id: &str) -> bool {
    if case.tags.iter().any(|t| t == id) {
        return true;
    }
    let text = id_text(case);
    leads_with(text, id)
        || leading_id_end(text)
            .is_some_and(|end| ids_right_after(&text[end..]).any(|other| other == id))
}

/// Whether the first scenario id of `text` is `id`, dotted or underscored.
pub(crate) fn leads_with(text: &str, id: &str) -> bool {
    let underscored = id.replace(['.', '-'], "_");
    leading_id_end(text).is_some_and(|end| {
        [id, underscored.as_str()].iter().any(|form| {
            text[..end].strip_suffix(form).is_some_and(|before| {
                !before
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
            })
        })
    })
}

/// The byte offset where `text`'s first scenario-id-shaped token ends,
/// or `None` when it has none. A token is shaped like a scenario id
/// (`<area>.<surface>.<nn>`, `nn` two or more digits) when it ends in
/// a run of 2+ digits with no ASCII alphanumeric after it, preceded by
/// either `.` and two dot-joined `[a-z0-9-]` segments (`cart.add.04`)
/// or `_` and two underscore-joined `[a-z0-9]` segments (`cart_add_04`,
/// the form a test function carries, hyphens and dots both `_`).
fn leading_id_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let bounded = i == bytes.len() || !bytes[i].is_ascii_alphanumeric();
        if bounded
            && i - start >= 2
            && start > 0
            && ends_with_two_segments(&bytes[..start - 1], bytes[start - 1])
        {
            return Some(i);
        }
    }
    None
}

/// Whether `before` ends with two `separator`-joined, non-empty
/// segments (`.`: `[a-z0-9-]+`; `_`: `[a-z0-9]+`).
fn ends_with_two_segments(before: &[u8], separator: u8) -> bool {
    let segment =
        |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || (separator == b'.' && b == b'-');
    if separator != b'.' && separator != b'_' {
        return false;
    }
    let surface = before.iter().rev().take_while(|b| segment(**b)).count();
    let rest = &before[..before.len() - surface];
    surface > 0
        && rest.last() == Some(&separator)
        && rest[..rest.len() - 1].last().is_some_and(|b| segment(*b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence_attach::report_formats::parse_cucumber;
    use crate::evidence_attach::report_formats::parse_junit;
    use crate::evidence_attach::tests::JUNIT;
    use crate::evidence_attach::tests::names;
    use canon_model::ReportOutcome;

    /// The id must match as a whole token (`cart.add.01` is not
    /// `cart.add.010`), and the underscored form finds a Rust test fn.
    #[test]
    fn scenario_ids_match_whole_tokens_in_either_form() {
        let cases = parse_junit(JUNIT).unwrap();
        assert_eq!(
            names(&match_cases(&cases, &[], Some("cart.add.01")).unwrap()),
            vec![(
                "cart.add.01 adds & counts".to_string(),
                ReportOutcome::Passed
            )]
        );
        assert_eq!(
            names(&match_cases(&cases, &[], Some("cart.add.04")).unwrap())[0].1,
            ReportOutcome::Passed
        );
        assert!(
            match_cases(&cases, &[], Some("cart.add.09"))
                .unwrap_err()
                .to_string()
                .contains("5 case(s)")
        );
        assert_eq!(
            names(
                &match_cases(
                    &cases,
                    &["cart_add_04_refuses_out_of_stock".to_string()],
                    None
                )
                .unwrap()
            )[0]
            .0,
            "spec_coverage::tests::cart_add_04_refuses_out_of_stock",
            "--report-case names a Rust test by its function"
        );
        match_cases(&cases, &[], None).unwrap_err();
    }

    /// 0.14 acceptance rerun G7: a case binds only to its OWN leading
    /// scenario id. A case for `game.session.04` that mentions
    /// `game.session.01` binds to `.04` and never to `.01`, in dotted or
    /// underscored form; an id in the classname (a describe path) leads
    /// the name.
    #[test]
    fn a_case_binds_to_its_leading_scenario_id_never_to_one_it_mentions() {
        let report = r#"<testsuite>
            <testcase classname="src/session.test.ts" name="game.session.01: a new run starts at wave one"/>
            <testcase classname="src/session.test.ts" name="game.session.04: restarting resets the run as in game.session.01"><failure/></testcase>
            <testcase classname="session" name="tests::game_session_05_restart_mirrors_game_session_01"/>
            <testcase classname="game.session.06 &gt; pause" name="freezes the clock, unlike game.session.01"/>
            <testcase classname="session" name="build v1.2.10 then game.session.07"/>
        </testsuite>"#;
        let cases = parse_junit(report).unwrap();
        let bound = |id: &str| {
            names(&match_cases(&cases, &[], Some(id)).unwrap())
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            bound("game.session.01"),
            ["game.session.01: a new run starts at wave one"],
            "the mentions in .04, .05 and .06 bind nothing to .01"
        );
        assert_eq!(
            bound("game.session.04"),
            ["game.session.04: restarting resets the run as in game.session.01"]
        );
        assert_eq!(
            bound("game.session.05"),
            ["tests::game_session_05_restart_mirrors_game_session_01"],
            "underscored leading id"
        );
        assert_eq!(
            bound("game.session.06"),
            ["freezes the clock, unlike game.session.01"],
            "the describe path's id leads the name's mention"
        );
        assert!(
            match_cases(&cases, &[], Some("game.session.07")).is_err(),
            "an earlier id-shaped token (v1.2.10) leads, so the case is not .07's own"
        );
        assert_eq!(
            names(
                &match_cases(
                    &cases,
                    &["build v1.2.10 then game.session.07".to_string()],
                    Some("game.session.07")
                )
                .unwrap()
            )[0]
            .0,
            "build v1.2.10 then game.session.07",
            "--report-case still binds a case by name"
        );
    }

    /// 0.14 D5: `--report-case` is repeatable and ADDS to the id-carrying
    /// cases — naming one passing case never hides another that carries
    /// the scenario id.
    #[test]
    fn named_cases_add_to_the_id_carrying_cases_and_never_replace_them() {
        let cases = parse_junit(JUNIT).unwrap();
        let explicit = vec![
            "cart.add.02 flaky".to_string(),
            "cart.add.03 broken".to_string(),
        ];
        assert_eq!(
            names(&match_cases(&cases, &explicit, Some("cart.add.01")).unwrap()),
            vec![
                (
                    "cart.add.01 adds & counts".to_string(),
                    ReportOutcome::Passed
                ),
                ("cart.add.02 flaky".to_string(), ReportOutcome::Skipped),
                ("cart.add.03 broken".to_string(), ReportOutcome::Failed),
            ]
        );
    }

    const CUCUMBER: &str = r#"[
      {"name": "Cart", "elements": [
        {"type": "background", "name": "", "steps": [{"result": {"status": "failed"}}]},
        {"type": "scenario", "name": "Adding", "tags": [{"name": "@cart.add.01"}], "steps": [{"result": {"status": "passed"}}]},
        {"type": "scenario", "name": "Refusing", "tags": [{"name": "@cart.add.02"}],
         "steps": [{"result": {"status": "passed"}}], "after": [{"result": {"status": "passed"}}]},
        {"type": "scenario", "name": "Pending", "tags": [{"name": "@cart.add.03"}], "steps": [{"result": {"status": "pending"}}]},
        {"type": "scenario", "name": "Outline", "tags": [{"name": "@cart.add.04"}], "steps": [{"result": {"status": "passed"}}]},
        {"type": "scenario", "name": "Outline", "tags": [{"name": "@cart.add.04"}], "steps": [{"result": {"status": "failed"}}]}
      ]}
    ]"#;

    /// Tags match exactly; a failed Background fails the scenario after
    /// it; a pending step is not a pass; every Outline example is bound.
    #[test]
    fn cucumber_tags_backgrounds_and_outlines() {
        let cases = parse_cucumber(CUCUMBER).unwrap();
        assert_eq!(
            names(&match_cases(&cases, &[], Some("cart.add.01")).unwrap())[0].1,
            ReportOutcome::Failed,
            "the failed Background belongs to this scenario"
        );
        assert_eq!(
            names(&match_cases(&cases, &[], Some("cart.add.02")).unwrap())[0].1,
            ReportOutcome::Passed
        );
        assert_eq!(
            names(&match_cases(&cases, &[], Some("cart.add.03")).unwrap())[0].1,
            ReportOutcome::Skipped
        );
        assert_eq!(
            names(&match_cases(&cases, &[], Some("cart.add.04")).unwrap()),
            vec![
                ("Outline".to_string(), ReportOutcome::Passed),
                ("Outline".to_string(), ReportOutcome::Failed)
            ]
        );
        parse_cucumber("{}").unwrap_err();
    }
}
