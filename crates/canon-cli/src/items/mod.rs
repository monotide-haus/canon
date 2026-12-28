//! What a team says of the items of its design that the files holding them cannot say: where one went, that it is put off, that
//! there is nothing to build, that it means something else now (`docs/design/020-plan-graph.md`, "Replacing a design").
//!
//! Each such word is a record of its own, a line ([`canon_model::ItemEvent`]). [`Lines`] reads them and follows them, and
//! [`States`] says with them and with the works which of the six states an item has. No opening of a work reads a line.

pub(crate) mod defer;
pub(crate) mod gone;
mod lines;
pub(crate) mod mark;
pub(crate) mod replace;
pub(crate) mod say;
pub(crate) mod scenarios;

pub use lines::{Fate, Lines};

pub use crate::works::item_state::{Ground, ItemState, Judged, Ref, RowEvidence, States};
