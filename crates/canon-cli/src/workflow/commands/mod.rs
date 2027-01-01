//! The reading leaves of `canon workflows` (0.58 `canon-0-58-workflow-step`): `check`, `show` and `status`, the
//! workflow summary `canon status` and `canon subjects get` print, the tag checks of the tagged writers and the gate's
//! workflow violations. The writing leaves are [`super::write`].
//!
//! - `check` reads only: it validates every definition and the scale file, printing one line per problem with its file
//!   and JSON Pointer (`WORKFLOW_CHECK_FAILED`, exit 1), then reports each version's lock state; a well-formed
//!   definition that is not locked is `WORKFLOW_UNLOCKED`, one whose bytes changed `WORKFLOW_CHANGED` (exit 2). What a
//!   locked version is only warned about goes to `data.warnings` and `meta.warnings` and changes no exit status.
//! - `show` prints a version as written, or with `--effective` its steps after composition and the rules on who may
//!   write its roles.
//! - `status` prints where a change stands: its scale judgement, each followed workflow's steps, its events and tags.

mod check;
mod completion;
mod demands;
mod gate;
mod get;
mod status;
mod tags;
mod violations;

use super::{artifact, concurrent, define, progress, record, roles, waivers};

pub use check::{VersionState, WorkflowCheckReport, check_report, run_check, version_states};
pub use completion::{WaivedRequirement, adopted_workflow_violations, ship_violations};
pub(crate) use demands::{changes_of_diff, has_triggers, unlinked_violations};
pub use gate::{concurrent_notes, gate_violations, released_of, unjudged_unsettled};
pub(crate) use gate::{gate_violations_with_scope, names_undefined};
pub use get::{WorkflowShowReport, run_get};
pub use status::{
    JudgementView, RetirementView, TagView, WorkflowStatusReport, WorkflowSummary, run_status,
    status_of, summary,
};
pub(crate) use tags::{
    approved_workflow_tag, check_tag_over, followed_workflows, handover_workflows,
};
pub use tags::{brief_touched_paths, brief_workflow_tag, check_brief_tag, check_tag};
