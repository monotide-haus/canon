//! The effective approval of each change before and after the migration, which must be equal.

use canon_ingest::contract::Standing;
use canon_model::envelope::RecordKind;
use canon_model::files::brief::BriefRead;
use canon_model::records::ChangeDecision;
use canon_model::records::ChangeState;
use canon_model::ChangeId;
use std::path::Path;

use super::plan::EffectiveApprovalState;

/// Whether `slug` holds a record of this format among `states`. Every canon that writes one reads the change by its records
/// alone, so an `Approved:` line beside them approves nothing and lifts no `reopened`, `deferred` or `dropped`.
pub(crate) fn is_read_by_record(states: &[ChangeState], slug: &str) -> bool {
    states.iter().any(|state| {
        state.change_id.as_str() == slug
            && state.envelope.schema >= RecordKind::ChangeState.schema_version()
    })
}

pub(crate) fn compute_pre_migration_approval_state(
    repo: &Path,
    states: &[ChangeState],
    slug: &str,
    brief_text: &str,
) -> EffectiveApprovalState {
    let mut change_states: Vec<&ChangeState> = states
        .iter()
        .filter(|s| s.change_id.as_str() == slug)
        .collect();
    change_states.sort_by_key(|s| s.envelope.at);

    let by_record = is_read_by_record(states, slug);
    let line = legacy_approval_line(brief_text).filter(|_| !by_record);
    let line_at = line.and_then(crate::brief::approved_at);

    if let Some(latest_cs) = change_states.last() {
        let cs_newer = line_at.is_none_or(|lat| latest_cs.envelope.at >= lat);
        if cs_newer {
            match latest_cs.state {
                ChangeDecision::Reopened => return EffectiveApprovalState::Reopened,
                ChangeDecision::Deferred | ChangeDecision::Dropped => {
                    return EffectiveApprovalState::Closed;
                }
                // an approval recorded with its digest stands whether or not a line repeats it (0.71)
                ChangeDecision::Approved => {
                    if let (Some(recorded), Ok(change)) =
                        (latest_cs.brief_digest.as_deref(), ChangeId::parse(slug))
                    {
                        return judged_state(
                            repo,
                            &change,
                            recorded,
                            latest_cs.brief_read.as_ref(),
                            brief_text,
                        );
                    }
                    if by_record {
                        return EffectiveApprovalState::Unbound;
                    }
                }
            }
        }
    }

    let Some(line) = line else {
        return EffectiveApprovalState::Missing;
    };
    let Some(recorded) = crate::brief::recorded_digest(line) else {
        return EffectiveApprovalState::Unbound;
    };
    match ChangeId::parse(slug) {
        Ok(change) => judged_state(repo, &change, recorded, None, brief_text),
        Err(_) => EffectiveApprovalState::Changed(recorded.to_string()),
    }
}

/// The `Approved:` value this migration folds as the approval in force: canon's own line, else, for a line of before
/// 0.19 that no digest marks and text follows, the first one canon read then.
pub(crate) fn legacy_approval_line(brief_text: &str) -> Option<&str> {
    crate::brief::approval_value(brief_text)
        .or_else(|| canon_ingest::markdown::field(brief_text, "Approved:"))
}

/// Whether the approval holding `recorded` stands for `brief_text`, judged alike before the fold and after it.
fn judged_state(
    repo: &Path,
    change: &ChangeId,
    recorded: &str,
    read: Option<&BriefRead>,
    brief_text: &str,
) -> EffectiveApprovalState {
    let required = crate::brief_bind::required_now(repo).unwrap_or_default();
    let judge = crate::brief_bind::Judge::with_required(repo, change, required);
    match judge.standing(recorded, read, brief_text) {
        Standing::Stands { .. } => EffectiveApprovalState::Bound(recorded.to_string()),
        Standing::Changed(_) | Standing::Unrecoverable => {
            EffectiveApprovalState::Changed(recorded.to_string())
        }
    }
}

pub(crate) fn compute_post_migration_approval_state(
    repo: &Path,
    change: &ChangeId,
    brief_text: &str,
) -> EffectiveApprovalState {
    let states = crate::change_state::local_states(repo);
    let group: Vec<&ChangeState> = states.iter().filter(|s| &s.change_id == change).collect();
    let Ok(Some(head)) = canon_gate::set_aside::resolve_chain_head(change, &group) else {
        return EffectiveApprovalState::Missing;
    };
    match head.state {
        ChangeDecision::Deferred | ChangeDecision::Dropped => EffectiveApprovalState::Closed,
        ChangeDecision::Reopened => EffectiveApprovalState::Reopened,
        ChangeDecision::Approved => match head.brief_digest.as_deref() {
            Some(recorded) => {
                judged_state(repo, change, recorded, head.brief_read.as_ref(), brief_text)
            }
            None => EffectiveApprovalState::Unbound,
        },
    }
}
