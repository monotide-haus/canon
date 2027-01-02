//! Workflows (0.58 `canon-0-58-workflow-step`): a repository's own definitions of its way of working, in canon's
//! formats `workflow/1` and `scale/1` ([`canon_model::files::workflow`]), and the record of where each change stands in
//! them (`workflow_event`).
//!
//! - [`define`]: reading `canon.yaml` `workflows:`, the definitions under `workflows.root`, the scale file and
//!   `.canon/workflows.lock`; every problem `canon workflows check` reports, with its file and JSON Pointer; the
//!   effective steps of a workflow that `extends` another.
//! - [`record`]: the write-time checks every command that names a workflow and step runs before it writes (an event of
//!   `canon workflows done|skip|judge|verify`, or a tag of `evidence add`, `reviews …`, `findings …`).
//! - [`progress`]: a change's progress, computed from its `workflow_event` records in one order every clone reads.
//! - [`concurrent`]: what writers who did not see each other recorded, where it matters.
//! - [`commands`]: `canon workflows check|show|status`, the workflow summary of `canon status`, and the tag checks.
//! - [`write`]: `canon workflows lock|done|skip|judge|verify|waive|unwaive`.
//! - [`waivers`]: which records waive a trigger, which are withdrawn, what a waiver releases and how one is shown.
//! - [`retire`]: `canon workflows retire`, a previewed write that releases a version a change moved off.
//! - [`roles`]: who may write the roles of a version (`roles`, `separate`): the rules a version composes, the refusal of
//!   a write that breaks one, and the gate's violations.
//!
//! canon reads definitions only from the repository's own working tree (the same tree it reads `canon.yaml` from) and
//! knows no catalog: the organization's, a house's and a role's workflows are files of the repository like any other.

pub mod approval_verifier;
pub mod artifact;
pub mod close;
pub mod commands;
pub mod concurrent;
pub mod define;
pub mod evidence_schema;
mod judgement;
pub mod progress;
pub mod record;
pub mod retire;
pub mod retroactive;
pub mod roles;
pub mod waivers;
pub mod write;

pub use define::{Definitions, Problem};
