//! Evidence a recorder may not be the first to record, having looked at the fix that waits for it (0.68).

use super::report::LookSkipped;
use crate::cli_error::CliError;
use canon_gate::review_gate::looks_by;
use canon_gate::GateContext;
use canon_model::{Actor, ProjectId, ScenarioId};

/// The blockers whose fix `recorder` looked at and that wait for this evidence of `scenario` (0.68), as `<change>#<round>.<seq>`.
pub(crate) fn own_looks(
    ctx: &GateContext,
    project: &ProjectId,
    scenario: &ScenarioId,
    recorder: &Actor,
) -> Vec<String> {
    canon_gate::spec_coverage::latest_scenario(ctx, project, scenario).map_or_default(|scenario| {
        looks_by(ctx, scenario, recorder)
            .iter()
            .map(canon_gate::review_gate::FixedBlocker::id)
            .collect()
    })
}

/// What a recorder that looked at a fix is told of `scenario`, one of whose `blockers` waits for this evidence.
pub(crate) fn own_look_line(
    scenario: &ScenarioId,
    blockers: &[String],
    recorder: &Actor,
) -> String {
    let session = recorder
        .session_id
        .as_ref()
        .map_or_else(String::new, |session| format!(" (session `{session}`)"));
    format!(
        "`{}`{session} looked at the fix of blocker(s) {}, which wait for the first evidence of `{}` since they were closed; whoever read a fix does not record that evidence",
        recorder.agent_id,
        blockers.join(", "),
        scenario.as_str()
    )
}

const OWN_LOOK_HINT: &str = "whoever fixed it, or CI, records this run; after that you may record evidence of it as before. If you wrote the fix yourself, have another session look at it";

/// The refusal of evidence its recorder may not be the first to record ([`own_looks`]), one line for each scenario.
pub(crate) fn own_look_refusal(lines: &[String]) -> CliError {
    crate::cli_error::refused(
        "EVIDENCE_DENIED",
        format!("{}; no record is written", lines.join("; ")),
    )
    .reason("SELF_REVIEW")
    .hint(atip::Hint::text(OWN_LOOK_HINT))
}

/// Says `EVIDENCE_SCENARIO_SKIPPED` for each scenario of the batch its recorder may not record first ([`own_looks`]) and returns
/// them as `data.lookSkipped`.
pub(crate) fn say_looked_at(
    scenario_ids: &[ScenarioId],
    looked_at: Vec<(usize, Vec<String>)>,
    recorder: &Actor,
) -> Vec<LookSkipped> {
    looked_at
        .into_iter()
        .map(|(i, blockers)| {
            let id = &scenario_ids[i];
            crate::json_out::warn(
                "EVIDENCE_SCENARIO_SKIPPED",
                format!(
                    "canon evidence add: skipped {} — {}; {OWN_LOOK_HINT}",
                    id.as_str(),
                    own_look_line(id, &blockers, recorder)
                ),
            );
            LookSkipped {
                scenario_id: id.as_str().to_string(),
                blockers,
            }
        })
        .collect()
}
