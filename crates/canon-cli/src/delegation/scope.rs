//! What a brief touches that a grant's scope leaves out.

use super::KEY;
use super::policy::Grant;
use super::touches::BriefFacts;
use super::unmet::Unmet;
use canon_gate::GateContext;
use canon_model::ChangeId;
use canon_policy::{EvalBudget, PolicyValue};

/// The first scope key of `grant` that the brief of `change` (read as `brief`) is outside of, in the order `kinds`, `untouched`, `when`
/// (0.53). The text names the entry, the brief and the closed values; never the `when` expression or the `Change` record's own words.
/// `brief` is `None` for a change with none, which is outside an entry that has `kinds` or `untouched` (0.62).
pub(crate) fn out_of_scope(
    ctx: &GateContext,
    grant: &Grant,
    change: &ChangeId,
    brief: Option<&BriefFacts>,
) -> Option<Unmet> {
    let entry = grant.index;
    let id = change.as_str();
    let names = |values: Vec<&str>| values.join(", ");
    let scope = &grant.scope;
    if let (Some(kinds), None) = (&scope.kinds, brief) {
        return Some(Unmet::new(
            "SCOPE_KINDS",
            None,
            format!(
                "entry {entry} of `{KEY}:` limits `kinds` to [{}], and `{id}` has no brief",
                names(kinds.iter().map(|kind| kind.as_str()).collect())
            ),
        ));
    }
    if let (Some(_), None) = (&scope.untouched, brief) {
        return Some(Unmet::new(
            "SCOPE_UNDECLARED",
            None,
            format!("entry {entry} of `{KEY}:` has `untouched`, and `{id}` has no brief"),
        ));
    }
    if let (Some(kinds), Some(brief)) = (&scope.kinds, brief)
        && !kinds.contains(&brief.kind)
    {
        return Some(Unmet::new(
            "SCOPE_KINDS",
            None,
            format!(
                "entry {entry} of `{KEY}:` limits `kinds` to [{}], and `{id}` is a {} brief",
                names(kinds.iter().map(|kind| kind.as_str()).collect()),
                brief.kind.as_str()
            ),
        ));
    }
    if let (Some(untouched), Some(brief)) = (&scope.untouched, brief) {
        let Some(touches) = &brief.touches else {
            let declares = if brief.declared_since {
                "was read by its approval or approving plan review with no `touches` in its frontmatter: only a new one accepts the declaration added since"
            } else {
                "declares no `touches` in its frontmatter"
            };
            return Some(Unmet::new(
                "SCOPE_UNDECLARED",
                None,
                format!("entry {entry} of `{KEY}:` has `untouched`, and `{id}` {declares}"),
            ));
        };
        let found: Vec<&str> = touches
            .iter()
            .filter(|touch| untouched.contains(touch))
            .map(|touch| touch.as_str())
            .collect();
        if !found.is_empty() {
            let released: Vec<&str> = brief
                .released
                .iter()
                .filter(|touch| untouched.contains(touch))
                .map(|touch| touch.as_str())
                .collect();
            let kept = if released.is_empty() {
                String::new()
            } else {
                format!(
                    "; [{}] was read by its approval or approving plan review and the brief no longer lists it: only a new approval, or before any a new approving plan review, accepts a changed list",
                    names(released)
                )
            };
            return Some(Unmet::new(
                "SCOPE_UNTOUCHED",
                None,
                format!(
                    "entry {entry} of `{KEY}:` keeps [{}] out of the delegation, and `touches` of `{id}` holds [{}]{kept}",
                    names(untouched.iter().map(|touch| touch.as_str()).collect()),
                    names(found)
                ),
            ));
        }
    }
    if let Some(when) = &scope.when {
        let record = ctx
            .changes
            .iter()
            .filter(|record| &record.change_id == change)
            .max_by_key(|record| record.envelope.at);
        let why = match record {
            None => Some("the ledger holds no `Change` record of the brief"),
            Some(record) => match serde_json::to_value(record).ok().and_then(|json| {
                canon_policy::evaluate(when, &json, ctx.now, EvalBudget::default()).ok()
            }) {
                Some(PolicyValue::Bool(true)) => None,
                Some(PolicyValue::Bool(false)) => {
                    Some("it is false for the brief's `Change` record")
                }
                Some(_) => Some("it did not give a bool"),
                None => Some("it could not be evaluated (an error, or the time limit)"),
            },
        };
        if let Some(why) = why {
            return Some(Unmet::new(
                "SCOPE_WHEN",
                None,
                format!("`when` of entry {entry} of `{KEY}:` does not hold for `{id}`: {why}"),
            ));
        }
    }
    None
}
