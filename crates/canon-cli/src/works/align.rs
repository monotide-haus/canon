//! `canon works align`: bind an open work directly to one or more milestones, or record why it stands outside any roadmap
//! milestone. Anybody who may write in the repository can run it, including on undescribed works and works held by another.

use canon_model::work_event::WorkAlignment;
use canon_model::WorkContent;

use super::act::{self, Call};
use super::open_state;
use super::report::WorkEventReport;
use crate::cli::works::WorkAlignArgs;
use crate::cli_error::{refused, CliError};
use crate::roadmap::membership::{canonical_milestone_refs, default_roadmap_repo, Roadmaps};
use crate::works::compare::ItemRef;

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
    crate::authors::check_arguments(
        args.author.actor.as_deref(),
        args.author.session_id.as_ref(),
    )
}

fn align(args: &WorkAlignArgs) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "works align",
        "id": args.id,
        "milestone": args.milestone,
        "offRoadmap": args.off_roadmap,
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
        open_state::require_open(found)?;
        let for_repos = found.work.for_repositories().unwrap_or(&[]);
        let default_repo = default_roadmap_repo(&found.repository, for_repos);
        let mut roadmaps = Roadmaps::new(&call.place);
        let alignment = if args.milestone.is_empty() {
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
                }
            } else {
                unused_off_roadmap = roadmap_membership.text(&call.place.here);
                WorkAlignment {
                    milestones: Vec::new(),
                    off_roadmap: None,
                }
            }
        } else {
            roadmaps.validate_direct(default_repo, &args.milestone)?;
            let milestones =
                canonical_milestone_refs(&found.repository, default_repo, &args.milestone);
            WorkAlignment {
                milestones,
                off_roadmap: None,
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
    act::emit("canon works align", args.json, align(args), |report| {
        crate::say!(false, "{}: recorded roadmap alignment", report.id);
    })
}
