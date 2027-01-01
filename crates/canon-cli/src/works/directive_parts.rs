//! Directive-part validation for `canon works open` and `canon works describe`.

use std::collections::BTreeSet;

use crate::cli_error::{CliError, refused};
use crate::works::place::{Place, db_error};

/// Known parts of `directive` visible to the caller in `place.db` (from `directive` works and `directive_line` events).
pub(crate) fn known_directive_parts(
    place: &Place,
    directive: &str,
) -> Result<Vec<String>, CliError> {
    let mut parts = BTreeSet::new();
    let escaped = directive
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let like_pattern = format!("{escaped}/%");
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let mut work_parts = place
        .db
        .conn()
        .prepare_cached(
            "SELECT DISTINCT directive.number, repository.name, work.private
         FROM directive
         JOIN work ON work.key = directive.work
         JOIN repository ON repository.id = work.repository
         WHERE directive.number LIKE ?1 ESCAPE '\\'",
        )
        .map_err(sql)?;
    let rows = work_parts
        .query_map([&like_pattern], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })
        .map_err(sql)?;
    for row in rows {
        let (number, repo, is_private) = row.map_err(sql)?;
        let visible = place
            .covered
            .iter()
            .find(|held| held.name == repo)
            .is_some_and(|held| held.shows(is_private));
        if visible && crate::directives::wholes(&number).any(|whole| whole == directive) {
            parts.insert(number);
        }
    }
    let mut line_rows = place
        .db
        .conn()
        .prepare_cached(
            "SELECT repository.name, directive_line.body
         FROM directive_line
         JOIN repository ON repository.id = directive_line.repository",
        )
        .map_err(sql)?;
    let lines = line_rows
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql)?;
    for row in lines {
        let (repo, body) = row.map_err(sql)?;
        let readable = place
            .covered
            .iter()
            .find(|held| held.name == repo)
            .is_some_and(|held| held.readable);
        if !readable {
            continue;
        }
        if let Ok(event) = serde_json::from_str::<canon_model::DirectiveEvent>(&body) {
            let number = crate::directives::bare(&event.directive);
            if crate::directives::wholes(number).any(|whole| whole == directive) {
                parts.insert(number.to_string());
            }
        }
    }
    Ok(parts.into_iter().collect())
}

/// Validates directive targets and refuses bare whole-directive references when numbered parts already exist.
/// Returns any directives whose external verifier did not answer so the caller can mark them unverified.
pub(crate) fn require_directive_parts(
    place: &Place,
    directives: &[String],
    items: &[String],
) -> Result<Vec<super::directive_verifier::UnverifiedDirective>, CliError> {
    let mut to_check: Vec<(&str, &str)> = directives
        .iter()
        .map(|number| ("/directive", number.as_str()))
        .collect();
    for item in items {
        if let Some(number) = item.strip_prefix(crate::works::compare::DIRECTIVE) {
            crate::directives::check_number("/items", number)?;
            to_check.push(("/items", number));
        }
    }
    for &(field, number) in &to_check {
        let parts = known_directive_parts(place, number)?;
        if let Some(first) = parts.first() {
            return Err(refused(
                "INPUT_INVALID",
                format!(
                    "directive `{number}` already has numbered parts ({}); name a specific part instead of the whole directive",
                    parts.join(", ")
                ),
            )
            .reason("DIRECTIVE_PART_REQUIRED")
            .field(field)
            .expected(parts.clone())
            .hint(atip::Hint::text(format!(
                "pass a specific part such as `--directive {first}` (or `directive:{first}` for a no-repository target)"
            ))));
        }
    }
    super::directive_verifier::verify_directives(place, &to_check)
}
