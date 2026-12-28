//! How much of a long value a text shows (ATIP-0056): eight hex digits, more only where two values shown together
//! begin alike. What a value's short form is (a hash's own digits, an id's digest) is its caller's to say.

use std::collections::BTreeSet;
use std::ops::Bound;

/// The hex digits a text shows of a long value.
pub const LEN: usize = 8;

/// The number of digits of `short` that tell it from every other of `others`: eight, or more where two begin alike.
pub fn telling<'a>(short: &str, others: impl Iterator<Item = &'a str>) -> usize {
    others.fold(LEN, |length, other| {
        let alike = short
            .bytes()
            .zip(other.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        length.max((alike + 1).min(short.len()))
    })
}

/// `value` as a place that shows every value of `place` writes it: the digits that tell it from the others there. A
/// value no longer than that stands whole.
#[must_use]
pub fn among<'a>(value: &'a str, place: &BTreeSet<&str>) -> &'a str {
    // The value that shares the longest beginning with `value` stands next to it in order.
    let before = place.range::<&str, _>(..value).next_back();
    let after = place
        .range::<&str, _>((Bound::Excluded(value), Bound::Unbounded))
        .next();
    let length = telling(value, before.into_iter().chain(after).copied());
    value.get(..length).unwrap_or(value)
}
