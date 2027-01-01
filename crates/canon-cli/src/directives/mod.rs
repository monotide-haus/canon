//! What became of the directives a team was given (`docs/design/020-plan-graph.md`, "Directives").
//!
//! canon keeps no list of them and no word of what they say: whoever keeps them asks by number. A state is computed on every
//! call from the works that name the number, the lines about it ([`canon_model::DirectiveEvent`]) and the items the lines settle
//! it into; [`rule`] is that computation and reads nothing. [`read`] gathers what it needs from the database of the works,
//! which holds the lines of every repository ([`lines`]) and, of the items they name, what only the files of their repository
//! say ([`note`]).

pub(crate) mod lines;
pub(crate) mod list;
pub(crate) mod mark;
pub(crate) mod migrate_links;
pub(crate) mod note;
pub(crate) mod read;
pub(crate) mod register;
pub(crate) mod rule;

pub use rule::DirectiveState;

use crate::cli_error::{CliError, refused};
use crate::works::compare::DIRECTIVE;

/// A recorded number without the prefix `directive:`, which canon 0.65 let a caller write before one.
pub(crate) fn bare(number: &str) -> &str {
    number.trim_start_matches(DIRECTIVE)
}

/// Whether `number` has valid directive number syntax (no `directive:` prefix, no empty or whitespace-bearing segments,
/// no invalid part suffix such as `/0`, `/01`, or `/-1`).
pub(crate) fn check_number(argument: &str, number: &str) -> Result<(), CliError> {
    if number.starts_with(DIRECTIVE) {
        return Err(refused(
            "INPUT_INVALID",
            "a directive is named by its number alone, without `directive:` before it",
        )
        .reason("VALIDATOR")
        .field(argument)
        .hint(atip::Hint::text(
            "write the number alone, such as `41`, or `41/2` for the second thing it asks for",
        )));
    }
    let has_empty_segment = number.is_empty() || number.split('/').any(str::is_empty);
    let has_forbidden_char = number.chars().any(|c| c.is_whitespace() || c.is_control());
    let bad_part_suffix = number.rsplit_once('/').is_some_and(|(_, part)| {
        let negative_digits = part
            .strip_prefix('-')
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
        let zero_or_leading_zero =
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) && part.starts_with('0');
        negative_digits || zero_or_leading_zero
    });
    if has_empty_segment || has_forbidden_char || bad_part_suffix {
        return Err(refused(
            "INPUT_INVALID",
            format!("`{number}` is not a valid directive number"),
        )
        .reason("VALIDATOR")
        .field(argument)
        .hint(atip::Hint::text(
            "write a plain directive id or part number such as `41` or `41/2` (no spaces, empty/trailing slashes, or zero/negative part indices)",
        )));
    }
    Ok(())
}

/// Refuses directive numbers that break directive number syntax.
pub(crate) fn check_numbers<'n>(
    argument: &str,
    given: impl IntoIterator<Item = &'n String>,
) -> Result<(), CliError> {
    for number in given {
        check_number(argument, number)?;
    }
    Ok(())
}

/// Whether an id can be `text`.
pub(crate) fn is_id(text: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "._:@-~".contains(c);
    !text.is_empty() && text.chars().all(is_plain)
}

/// The id of a number: `/` written `~`. Of a number that holds a `~` itself, or a character an id cannot hold, there is none.
pub(crate) fn id_of(number: &str) -> Option<String> {
    let id = number.replace('/', "~");
    (!number.contains('~') && is_id(&id)).then_some(id)
}

/// Canonical directive number for an ATIP `id` argument (`~` stands in for `/` in part numbers,
/// mirroring [`id_of`] and `directives get`).
///
/// Converts `41~2` -> `41/2` and `dir_2fcc~1` -> `dir_2fcc/1` whenever replacing `~` with `/`
/// yields a valid part number ([`whole_of`]); leaves non-part ids untouched.
pub(crate) fn number_from_id(id: &str) -> String {
    if id.contains('~') {
        let part = id.replace('~', "/");
        if whole_of(&part).is_some() {
            return part;
        }
    }
    id.to_string()
}

/// The directive that `number` is a part of: `41` of `41/2`. None for a number of any other form, which is one directive
/// letter for letter.
pub(crate) fn whole_of(number: &str) -> Option<&str> {
    let (whole, part) = number.rsplit_once('/')?;
    let is_count = part.bytes().all(|digit| digit.is_ascii_digit()) && !part.starts_with('0');
    (!whole.is_empty() && !part.is_empty() && is_count).then_some(whole)
}

/// The directives that `number` is a part of, the nearest first.
pub(crate) fn wholes(number: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(whole_of(number), |whole| whole_of(whole))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directives_parts_01_a_part_ends_in_a_slash_and_a_count_from_one() {
        for (number, whole) in [
            ("41/1", Some("41")),
            ("41/20", Some("41")),
            ("dir_2fcc/3", Some("dir_2fcc")),
            ("board/41", Some("board")),
            ("board/41/2", Some("board/41")),
            ("41", None),
            ("41/0", None),
            ("41/01", None),
            ("41/", None),
            ("/1", None),
            ("board/x", None),
            ("41/-1", None),
            ("41/1a", None),
        ] {
            assert_eq!(whole_of(number), whole, "{number}");
        }
        assert_eq!(
            wholes("board/41/2").collect::<Vec<_>>(),
            ["board/41", "board"]
        );
    }
}
