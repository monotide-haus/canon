//! `canon works align`: bind an open work directly to one or more milestones, record why it stands outside any roadmap
//! milestone, or detach misattached directive links (append-only, also permitted on closed works). Anybody who may write
//! in the repository can run it, including on undescribed works and works held by another.

use std::collections::BTreeSet;

use canon_model::WorkContent;
use canon_model::work_event::WorkAlignment;

use super::act::{self, Call};
use super::open_state;
use super::report::WorkEventReport;
use crate::cli::works::WorkAlignArgs;
use crate::cli_error::{CliError, refused};
use crate::roadmap::membership::{Roadmaps, canonical_milestone_refs, default_roadmap_repo};
use crate::works::compare::ItemRef;

/// Normalize and deduplicate `--remove-directive` entries while preserving caller order.
fn normalize_remove_directives(raw: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in raw {
        let bare = crate::directives::bare(item).to_string();
        if seen.insert(bare.clone()) {
            out.push(bare);
        }
    }
    out
}

/// Validates the stateless arguments of `canon works align`.
pub(crate) fn check(args: &WorkAlignArgs) -> Result<(), CliError> {
    if let Some(reason) = &args.off_roadmap {
        crate::scaffold::one_line("offRoadmap", reason)?;
        if reason.is_empty() {
            return Err(refused("INPUT_INVALID", "`--off-roadmap` says no reason")
                .field("/offRoadmap")
                .hint(atip::Hint::text(
                    "say in one line why the work is on no milestone",
                )));
        }
    }
    for item in &args.remove_directive {
        crate::scaffold::one_line("removeDirective", item)?;
        if crate::directives::bare(item).is_empty() {
            return Err(
                refused("INPUT_INVALID", "`--remove-directive` names no directive")
                    .field("/removeDirective")
                    .hint(atip::Hint::text(
                        "pass the directive id to detach (for example `dir_...` or `directive:dir_...`)",
                    )),
            );
        }
    }
    if let Some(reason) = &args.reason {
        crate::scaffold::one_line("reason", reason)?;
        if reason.is_empty() {
            return Err(refused("INPUT_INVALID", "`--reason` says no reason")
                .field("/reason")
                .hint(atip::Hint::text(
                    "say in one line why the directive is detached",
                )));
        }
    }
    crate::authors::check_arguments(
        args.author.actor.as_deref(),
        args.author.session_id.as_ref(),
    )
}

fn align(args: &WorkAlignArgs) -> Result<(WorkEventReport, bool), CliError> {
    let remove_directives = normalize_remove_directives(&args.remove_directive);
    let directive_only =
        !remove_directives.is_empty() && args.milestone.is_empty() && args.off_roadmap.is_none();
    let asked = serde_json::json!({
        "call": "works align",
        "id": args.id,
        "milestone": args.milestone,
        "offRoadmap": args.off_roadmap,
        "removeDirective": remove_directives,
        "reason": args.reason,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    let mut unused_off_roadmap: Option<String> = None;
    let (events, new) = call.record(|call| {
        let found = &call.found;
        if !remove_directives.is_empty() {
            let removed = found.work.removed_directives();
            let mut current: BTreeSet<&str> = found.work.directives().collect();
            if let Some((_, opening)) = found.work.opening() {
                for target in &opening.targets {
                    if target.starts_with("directive:") {
                        let bare = crate::directives::bare(target);
                        if !removed.contains(bare) {
                            current.insert(bare);
                        }
                    }
                }
            }
            for dir in &remove_directives {
                if !current.contains(dir.as_str()) {
                    return Err(refused(
                        "INPUT_INVALID",
                        format!(
                            "directive `{dir}` is not currently attached to work {}",
                            found.id
                        ),
                    )
                    .field("/removeDirective")
                    .hint(atip::Hint::text(
                        "check `canon works get <id>` for currently attached directives",
                    )));
                }
            }
        }
        let alignment = if directive_only {
            WorkAlignment {
                milestones: found.work.direct_milestones().to_vec(),
                off_roadmap: found.work.off_roadmap().map(str::to_string),
                remove_directives: remove_directives.clone(),
                remove_directives_reason: args.reason.clone(),
            }
        } else {
            open_state::require_open(found)?;
            let for_repos = found.work.for_repositories().unwrap_or(&[]);
            let default_repo = default_roadmap_repo(&found.repository, for_repos);
            let mut roadmaps = Roadmaps::new(&call.place);
            if args.milestone.is_empty() {
                let targets: Vec<ItemRef> = found
                    .work
                    .opening()
                    .into_iter()
                    .flat_map(|(_, opening)| &opening.targets)
                    .map(|target| ItemRef::parse(target, &found.repository))
                    .collect();
                let roadmap_membership = roadmaps.judge_with_direct(
                    &found.repository,
                    Some(found.key),
                    &found.id,
                    &targets,
                    for_repos,
                    &[],
                )?;
                if roadmap_membership.milestones.is_empty() {
                    WorkAlignment {
                        milestones: Vec::new(),
                        off_roadmap: args.off_roadmap.clone(),
                        remove_directives: remove_directives.clone(),
                        remove_directives_reason: args.reason.clone(),
                    }
                } else {
                    unused_off_roadmap = roadmap_membership.text(&call.place.here);
                    WorkAlignment {
                        milestones: Vec::new(),
                        off_roadmap: None,
                        remove_directives: remove_directives.clone(),
                        remove_directives_reason: args.reason.clone(),
                    }
                }
            } else {
                roadmaps.validate_direct(default_repo, &args.milestone)?;
                let milestones =
                    canonical_milestone_refs(&found.repository, default_repo, &args.milestone);
                WorkAlignment {
                    milestones,
                    off_roadmap: None,
                    remove_directives: remove_directives.clone(),
                    remove_directives_reason: args.reason.clone(),
                }
            }
        };
        Ok((call.hold_of_caller()?, vec![WorkContent::Align(alignment)]))
    })?;
    if unused_off_roadmap.is_none()
        && !new
        && args.off_roadmap.is_some()
        && call.found.work.off_roadmap().is_none()
    {
        let mut roadmaps = Roadmaps::new(&call.place);
        let membership = roadmaps.of(&call.found)?;
        if !membership.milestones.is_empty() {
            unused_off_roadmap = membership.text(&call.place.here);
        }
    }
    if let Some(milestones_text) = unused_off_roadmap {
        crate::json_out::warn_at(
            "WORK_OFF_ROADMAP_UNUSED",
            Some("/offRoadmap"),
            format!(
                "`--off-roadmap` is not recorded: the work {} is of a milestone, {milestones_text}",
                call.found.id
            ),
        );
    }
    Ok((call.report(&events)?, new))
}

pub(crate) fn run(args: &WorkAlignArgs) -> u8 {
    let detached = !args.remove_directive.is_empty()
        && args.milestone.is_empty()
        && args.off_roadmap.is_none();
    act::emit("canon works align", args.json, align(args), |report| {
        if detached {
            crate::say!(false, "{}: detached directive(s)", report.id);
        } else {
            crate::say!(false, "{}: recorded roadmap alignment", report.id);
        }
    })
}
