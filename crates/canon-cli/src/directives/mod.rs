//! What became of the directives a team was given (`docs/design/plan-graph.md`, "Directives").
//!
//! canon keeps no list of them and no word of what they say: whoever keeps them asks by number. A state is computed on every
//! call from the works that name the number, the lines about it ([`canon_model::DirectiveEvent`]) and the items the lines settle
//! it into; [`rule`] is that computation and reads nothing. [`read`] gathers what it needs from the database of the works,
//! which holds the lines of every repository ([`lines`]) and, of the items they name, what only the files of their repository
//! say ([`note`]).

pub(crate) mod lines;
pub(crate) mod list;
pub(crate) mod mark;
pub(crate) mod note;
pub(crate) mod read;
pub(crate) mod rule;

pub use rule::DirectiveState;

use crate::cli_error::{refused, CliError};
use crate::works::compare::DIRECTIVE;

/// A recorded number without the prefix `directive:`, which canon 0.66 let a caller write before one.
pub(crate) fn bare(number: &str) -> &str {
    number.trim_start_matches(DIRECTIVE)
}

/// Refuses numbers that `argument` gives with the prefix `directive:`, which begins a target of a work and no number.
pub(crate) fn check_numbers<'n>(
    argument: &str,
    given: impl IntoIterator<Item = &'n String>,
) -> Result<(), CliError> {
    let Some(given) = given
        .into_iter()
        .find(|number| number.starts_with(DIRECTIVE))
    else {
        return Ok(());
    };
    let number = bare(given);
    Err(refused(
        "INPUT_INVALID",
        format!("`{given}` is no number of a directive: the number stands alone"),
    )
    .reason("VALIDATOR")
    .field(argument)
    .hint(atip::Hint::text(if number.is_empty() {
        "write the number alone, such as `41`, or `41/2` for the second thing it asks for"
            .to_string()
    } else {
        format!("write `{number}`")
    })))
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

    #[test]
    fn directives_parts_02_the_prefix_is_read_away_and_refused_when_it_is_written() {
        assert_eq!(bare("directive:41/2"), "41/2");
        assert_eq!(bare("41"), "41");
        check_numbers("/directive", &["41".to_string(), "dir_2fcc".to_string()]).unwrap();
        let refusal = check_numbers(
            "/directive",
            &["40".to_string(), "directive:41".to_string()],
        );
        let refusal = refusal.unwrap_err();
        assert_eq!(refusal.code(), "INPUT_INVALID");
        assert_eq!(refusal.field_pointer(), Some("/directive"));
    }
}
