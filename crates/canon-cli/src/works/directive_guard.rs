//! Single-assignee and unique-directive-work enforcement for `canon works open`, `describe`, and `check-dispatch` (0.82).

use std::collections::{BTreeMap, BTreeSet};

use canon_model::work_event::{Assignment, Deliverable};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::arguments::at;
use super::compare::DIRECTIVE;
use super::place::{Place, db_error};
use crate::cli_error::{CliError, refused};
use crate::workflow::define::Config;

/// An open work linked to a directive (either as its `--item directive:<id>` target or as a `--directive <id>` citation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveWorkRef {
    pub directive: String,
    pub work_id: String,
    pub repository: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `target` (`--item directive:<id>`) or `citation` (`--directive <id>`).
    pub link_kind: String,
}

/// Result of directive-level checks on `canon works check-dispatch --directive <id>`.
#[derive(Debug, Default)]
pub(crate) struct DirectiveDispatchOutcome {
    pub blocked: bool,
    pub reason: Option<String>,
    pub hint: Option<String>,
    pub conflicts: Vec<DirectiveWorkRef>,
    pub advisory: Vec<DirectiveWorkRef>,
}

/// Whether an actor string contains multi-actor separators (`,`, `;`, `+`, or whitespace).
pub(crate) fn is_multi_actor_value(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.contains([',', ';', '+']) || trimmed.chars().any(char::is_whitespace)
}

/// Enforce single-actor values on `--stage-owner` and (when `workflows.single_assignee: true`)
/// reject multi-actor `--deliver` values or > 1 distinct non-review performer across deliverables.
pub(crate) fn validate_single_assignee(
    wf_config: &Config,
    deliverables: &[Assignment],
    stage_owners: &[String],
) -> Result<(), CliError> {
    for raw in stage_owners {
        if let Some((stage, actor)) = raw.split_once('=')
            && is_multi_actor_value(actor)
        {
            return Err(at(
                refused(
                    "WORK_PERFORMER_CONFLICT",
                    format!(
                        "stage `{}` names multiple actors (`{}`); assign one actor per stage",
                        stage.trim(),
                        actor.trim()
                    ),
                ),
                "/stageOwner",
            )
            .hint(atip::Hint::text(
                "assign one actor to each `--stage-owner <stage>=<actor>`",
            )));
        }
    }

    if !wf_config.single_assignee {
        return Ok(());
    }

    let mut non_review_owners: BTreeSet<&str> = BTreeSet::new();
    for item in deliverables {
        let Some(performer) = item.performer.as_deref() else {
            continue;
        };
        if is_multi_actor_value(performer) {
            return Err(at(
                refused(
                    "WORK_PERFORMER_CONFLICT",
                    format!(
                        "deliverable `{}` names multiple performers (`{performer}`) under `workflows.single_assignee: true`",
                        item.row.as_str()
                    ),
                ),
                "/deliver",
            )
            .hint(atip::Hint::text(
                "assign one actor per work, or split into separate works (or numbered directive parts)",
            )));
        }
        if item.row != Deliverable::Review {
            non_review_owners.insert(performer);
        }
    }

    if non_review_owners.len() > 1 {
        let names: Vec<&str> = non_review_owners.into_iter().collect();
        return Err(at(
            refused(
                "WORK_PERFORMER_CONFLICT",
                format!(
                    "multiple performers ({}) are assigned to one work under `workflows.single_assignee: true`",
                    names.join(", ")
                ),
            ),
            "/deliver",
        )
        .hint(atip::Hint::text(
            "assign one owner to this work and open separate works for other owners (reviewers remain allowed on `--deliver review=<actor>`)",
        )));
    }
    Ok(())
}

/// Query open works visible to the caller that either target `directive:<bare>` or cite `<bare>` via `--directive`.
pub(crate) fn find_open_works_for_directive(
    place: &Place,
    directive: &str,
    exclude_work: Option<(&str, &str)>,
) -> Result<(Vec<DirectiveWorkRef>, Vec<DirectiveWorkRef>), CliError> {
    let bare = crate::directives::bare(directive);
    let target_item = format!("{DIRECTIVE}{bare}");
    let sql = |error: rusqlite::Error| db_error(&error.into());

    let visible = |repo: &str, is_private: bool| -> bool {
        place
            .covered
            .iter()
            .find(|held| held.name == repo)
            .is_some_and(|held| held.shows(is_private))
    };

    let mut targeted: Vec<DirectiveWorkRef> = Vec::new();
    let mut seen_keys: BTreeSet<(String, String)> = BTreeSet::new();

    let mut stmt_target = place
        .db
        .conn()
        .prepare_cached(
            "SELECT repository.name, work.id, work.title, work.private,
                    (SELECT hold.actor FROM hold WHERE hold.repository = repository.name AND hold.work = work.id AND hold.ended IS NULL LIMIT 1)
             FROM target
             JOIN work ON work.key = target.work
             JOIN repository ON repository.id = work.repository
             WHERE work.state = 'open' AND target.repository = '' AND target.item = ?1
             ORDER BY repository.name, work.id",
        )
        .map_err(sql)?;
    let target_rows = stmt_target
        .query_map([&target_item], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(sql)?;
    for row in target_rows {
        let (repo, work_id, title, is_private, holder) = row.map_err(sql)?;
        if !visible(&repo, is_private) {
            continue;
        }
        if exclude_work == Some((repo.as_str(), work_id.as_str())) {
            continue;
        }
        seen_keys.insert((repo.clone(), work_id.clone()));
        targeted.push(DirectiveWorkRef {
            directive: bare.to_string(),
            work_id,
            repository: repo,
            holder,
            title,
            link_kind: "target".to_string(),
        });
    }

    let mut cited: Vec<DirectiveWorkRef> = Vec::new();
    let mut stmt_dir = place
        .db
        .conn()
        .prepare_cached(
            "SELECT repository.name, work.id, work.title, work.private,
                    (SELECT hold.actor FROM hold WHERE hold.repository = repository.name AND hold.work = work.id AND hold.ended IS NULL LIMIT 1)
             FROM directive
             JOIN work ON work.key = directive.work
             JOIN repository ON repository.id = work.repository
             WHERE work.state = 'open' AND directive.number = ?1
             ORDER BY repository.name, work.id",
        )
        .map_err(sql)?;
    let dir_rows = stmt_dir
        .query_map([bare], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(sql)?;
    for row in dir_rows {
        let (repo, work_id, title, is_private, holder) = row.map_err(sql)?;
        if !visible(&repo, is_private) {
            continue;
        }
        if exclude_work == Some((repo.as_str(), work_id.as_str())) {
            continue;
        }
        if seen_keys.contains(&(repo.clone(), work_id.clone())) {
            continue;
        }
        cited.push(DirectiveWorkRef {
            directive: bare.to_string(),
            work_id,
            repository: repo,
            holder,
            title,
            link_kind: "citation".to_string(),
        });
    }

    Ok((targeted, cited))
}

fn format_work_list(refs: &[DirectiveWorkRef]) -> String {
    refs.iter()
        .map(|r| {
            let holder = r.holder.as_deref().unwrap_or("unclaimed");
            format!("{} ({}, holder: {holder})", r.work_id, r.repository)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Enforce `workflows.unique_directive_work` at `canon works open` / `describe`:
/// - Hard-refuses duplicate open works targeting `--item directive:<id>` when `unique_directive_work: true`
///   (numbered parts `dir_xxx/1` and `dir_xxx/2` remain distinct).
/// - Never blocks `--directive <id>` standing-principle citations; returns advisory matches so callers emit `WORK_DIRECTIVE_SHARED`.
pub(crate) fn enforce_unique_directive_open(
    place: &Place,
    wf_config: &Config,
    items: &[String],
    directives: &[String],
    current_work_id: &str,
) -> Result<Vec<(String, Vec<DirectiveWorkRef>)>, CliError> {
    let exclude = Some((place.here.as_str(), current_work_id));
    let mut targeted_dirs: BTreeSet<String> = BTreeSet::new();

    for item in items {
        let Some(number) = item.strip_prefix(DIRECTIVE) else {
            continue;
        };
        let bare = crate::directives::bare(number).to_string();
        if !targeted_dirs.insert(bare.clone()) {
            continue;
        }
        if wf_config.unique_directive_work {
            let (targeted, _) = find_open_works_for_directive(place, &bare, exclude)?;
            if let Some(first) = targeted.first() {
                return Err(at(
                    refused(
                        "WORK_DIRECTIVE_CONFLICT",
                        format!(
                            "directive `{bare}` already has an open work under `workflows.unique_directive_work: true`: {}",
                            format_work_list(&targeted)
                        ),
                    ),
                    "/items",
                )
                .hint(atip::Hint::text(format!(
                    "join or hand off `{}` instead, or split into distinct numbered parts (`directive:{bare}/1`, `directive:{bare}/2`)",
                    first.work_id
                ))));
            }
        }
    }

    // Advisory notice for `--directive <id>` citations (never refused, protects standing-principle references).
    let mut advisory: BTreeMap<String, Vec<DirectiveWorkRef>> = BTreeMap::new();
    for number in directives {
        let bare = crate::directives::bare(number).to_string();
        if targeted_dirs.contains(&bare) {
            continue;
        }
        let (mut targeted, cited) = find_open_works_for_directive(place, &bare, exclude)?;
        targeted.extend(cited);
        if !targeted.is_empty() {
            advisory.insert(bare, targeted);
        }
    }
    Ok(advisory.into_iter().collect())
}

/// Emit `WORK_DIRECTIVE_SHARED` advisory warnings for `--directive` citations shared with open works.
pub(crate) fn warn_shared_directives(advisory: &[(String, Vec<DirectiveWorkRef>)]) {
    for (directive, refs) in advisory {
        crate::json_out::warn_at(
            "WORK_DIRECTIVE_SHARED",
            Some("/directive"),
            format!(
                "directive `{directive}` is also linked to open work(s): {}",
                format_work_list(refs)
            ),
        );
    }
}

/// Evaluate `--directive <id>` conflicts for `canon works check-dispatch`.
///
/// - When `workflows.unique_directive_work` is `true`: open works targeting `directive:<id>` (excluding `current_work`,
///   and excluding a work already held by `receiver` when no `work_id` was passed) deny dispatch (`blocked = true`).
/// - When `workflows.unique_directive_work` is `false`: reports the same works as advisory information without blocking.
/// - Standing-principle `--directive <id>` citations (`link_kind == "citation"`) are ALWAYS advisory-only.
pub(crate) fn evaluate_directive_dispatch(
    place: &Place,
    wf_config: &Config,
    current_work: Option<(&str, &str)>,
    receiver: &str,
    directives: &[String],
) -> Result<DirectiveDispatchOutcome, CliError> {
    let mut out = DirectiveDispatchOutcome::default();
    let mut seen_directives: BTreeSet<String> = BTreeSet::new();
    let mut blocking_reasons: Vec<String> = Vec::new();
    let mut first_hint: Option<String> = None;

    for raw in directives {
        let bare = crate::directives::bare(raw).to_string();
        if !seen_directives.insert(bare.clone()) {
            continue;
        }
        let (targeted, cited) = find_open_works_for_directive(place, &bare, current_work)?;
        for item in targeted {
            let same_holder_no_work_arg =
                current_work.is_none() && item.holder.as_deref() == Some(receiver);
            if same_holder_no_work_arg {
                out.advisory.push(item);
            } else {
                if wf_config.unique_directive_work {
                    let holder = item.holder.as_deref().unwrap_or("unclaimed");
                    blocking_reasons.push(format!(
                        "directive `{bare}` already has open work `{}` ({}, holder: {holder})",
                        item.work_id, item.repository
                    ));
                    if first_hint.is_none() {
                        first_hint = Some(format!(
                            "dispatch on existing work `{}` instead, or split into numbered parts (`{bare}/1`, `{bare}/2`)",
                            item.work_id
                        ));
                    }
                }
                out.conflicts.push(item);
            }
        }
        out.advisory.extend(cited);
    }

    if wf_config.unique_directive_work && !blocking_reasons.is_empty() {
        out.blocked = true;
        out.reason = Some(blocking_reasons.join("; "));
        out.hint = first_hint;
    }
    Ok(out)
}
