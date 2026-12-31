//! `canon subjects adopt` and `unadopt`: which subject owns a change, and writing that link.

use super::report::{report_subject, report_subject_warning};
use super::{find_change, find_subject, latest_records};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::{resolve_canon_yaml, resolve_repo_root};
use canon_gate::spec_coverage::subject_scenarios;
use canon_gate::{GateContext, GateCtx};
use canon_model::{Change, ChangeId, RecordKind, Subject, SubjectId};
use canon_policy::SchemaRegistry;
use chrono::Utc;
use std::path::Path;

/// `canon subjects adopt <subject_id> --change <id>` (module doc): link
/// an imported plan [`Change`] to a [`Subject`] via [`adopt_change`],
/// printing the result. Exit `2` on any refusal or store failure.
/// Rerunning it on a linked pair writes nothing and exits `0`. A change
/// may belong to several subjects (0.18 D4): adopting it under a second
/// one adds that subject and says the change now belongs to each, never
/// re-points it.
pub fn run_adopt(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
    json: bool,
) -> u8 {
    // 0.31: the adoption judges the change's brief (the warning it owes), so one in the 0.30 format refuses it.
    if let Some(error) = crate::old_briefs::refusal_among(
        &crate::context::resolve_repo_root(repo),
        std::slice::from_ref(change_id),
    ) {
        return error.emit("canon subjects adopt", json);
    }
    match adopt_change(repo, change_id, subject_id, dry_run) {
        Ok((subject, owners, wrote)) => {
            let (link, now_belongs) = if dry_run {
                ("would link", "would belong")
            } else {
                ("linked", "now belongs")
            };
            let mode = if dry_run {
                "dry run, nothing written"
            } else {
                crate::write_mode::DIRECT
            };
            let human = if wrote && owners.len() > 1 {
                format!(
                    "canon subjects adopt: {link} change `{}` to subject `{}` as well; the change {now_belongs} to {} — {mode}",
                    change_id.as_str(),
                    subject_id.as_str(),
                    quoted_list(&owners),
                )
            } else if wrote {
                format!(
                    "canon subjects adopt: {link} change `{}` to subject `{}` — {mode}",
                    change_id.as_str(),
                    subject_id.as_str()
                )
            } else {
                crate::json_out::mark_unchanged();
                format!(
                    "canon subjects adopt: change `{}` is already linked to subject `{}`; nothing written",
                    change_id.as_str(),
                    subject_id.as_str()
                )
            };
            let warnings: Vec<crate::json_out::Warning> =
                crate::brief::adoption_warning(repo, &subject, change_id)
                    .into_iter()
                    .collect();
            report_subject_warning(
                repo,
                &subject,
                "adopt",
                (!dry_run).then_some(wrote),
                json,
                &human,
                &warnings,
            );
            0
        }
        Err(error) => error.emit("canon subjects adopt", json),
    }
}

/// `canon subjects unadopt <subject_id> --change <id>` (0.25 D1): take
/// the link [`run_adopt`] made back, on both sides. Refused for a change
/// whose canon brief carries an `Approved:` line: it is the subject's
/// approved scope. An unlinked pair writes nothing and exits `0`.
pub fn run_unadopt(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
    json: bool,
) -> u8 {
    match unadopt_change(repo, change_id, subject_id, dry_run) {
        Ok(UnadoptOutcome::Refused(reason, message, hint)) => {
            crate::cli_error::refused("SUBJECT_CONFLICT", message)
                .reason(reason)
                .hint(atip::Hint::text(hint))
                .emit("canon subjects unadopt", json)
        }
        Ok(UnadoptOutcome::Failed(error)) => error.emit("canon subjects unadopt", json),
        Ok(UnadoptOutcome::Done(subject, wrote)) => {
            let human = if wrote {
                let (unlink, mode) = if dry_run {
                    ("would unlink", "dry run, nothing written")
                } else {
                    ("unlinked", crate::write_mode::DIRECT)
                };
                format!(
                    "canon subjects unadopt: {unlink} change `{}` from subject `{}` — {mode}",
                    change_id.as_str(),
                    subject_id.as_str()
                )
            } else {
                crate::json_out::mark_unchanged();
                format!(
                    "canon subjects unadopt: change `{}` is not linked to subject `{}`; nothing written",
                    change_id.as_str(),
                    subject_id.as_str()
                )
            };
            report_subject(
                repo,
                &subject,
                "unadopt",
                (!dry_run).then_some(wrote),
                json,
                &human,
            );
            0
        }
        Err(e) => e.emit("canon subjects unadopt", json),
    }
}

enum UnadoptOutcome {
    /// The subject as it now stands, and whether anything was written.
    Done(Box<Subject>, bool),
    /// The reason of the `SUBJECT_CONFLICT`, the refusal message and its hint.
    Refused(&'static str, String, String),
    /// A failure or refusal that is already a [`CliError`]: a store the write would land in
    /// cannot be written (nothing changed), or the unlink stopped between its two records.
    Failed(CliError),
}

/// The unadopt write: the mirror of [`adopt_change`] and [`persist_adoption`].
/// Removes the change from the subject's `change_ids` and the subject from
/// the change's `subject_ids`, each re-stamped and persisted through the
/// store, only for the side that still carries the link, so a
/// half-written unadopt is finished by running it again.
fn unadopt_change(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
) -> Result<UnadoptOutcome, CliError> {
    let hint = "fix what the message names, then run `canon subjects unadopt` again";
    let unreadable =
        |message: String| crate::read_cause::repo_error(message).hint(atip::Hint::text(hint));
    let unwritten = |message: String| {
        crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message)
            .hint(atip::Hint::text(hint))
    };
    let (subject, change) = lookup_adoption(repo, subject_id, change_id).map_err(unreadable)?;
    let Some(mut subject) = subject else {
        return Err(crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist (author it with `canon subjects create` first)", subject_id.as_str())).hint(atip::Hint::text("author the subject with `canon subjects create --id <id> --domain <domain> --title <title>`, or check the id against the subjects `canon status` lists, then run `canon subjects unadopt` again")));
    };
    let Some(mut change) = change else {
        return Err(crate::cli_error::refused("CHANGE_NOT_FOUND", format!("change `{}` does not exist{}", change_id.as_str(), crate::served::or(" (import it with `canon ingest-plans` first)", ""))).hint(atip::Hint::text(format!("{}check the id against the changes `canon status` lists, then run `canon subjects unadopt` again", crate::served::or("import the change with `canon ingest-plans`, or ", "")))));
    };
    let on_subject = subject.change_ids.contains(change_id);
    let on_change = change.subject_ids.contains(subject_id);
    if !on_subject && !on_change {
        return Ok(UnadoptOutcome::Done(Box::new(subject), false));
    }
    let resolved = resolve_repo_root(repo);
    if let Some(brief) = crate::brief::canon_brief(&resolved, change_id) {
        let states = crate::change_state::local_states(&resolved);
        let approved = crate::change_state::has_any_approved(&states, change_id);
        if approved {
            return Ok(UnadoptOutcome::Refused(
                "APPROVED_BRIEF",
                format!(
                    "change `{}` has an approved brief ({}), so it is subject `{}`'s approved scope and cannot be unadopted",
                    change_id.as_str(),
                    brief.strip_prefix(&resolved).unwrap_or(&brief).display(),
                    subject_id.as_str()
                ),
                format!(
                    "an approved change is the subject's approved scope and stays adopted; to take it out of the plan a human decides with `canon changes defer {0}` or `canon changes drop {0}` (a reason, a reference and the approver; an agent relays the human's answer with --relayed-via); unadopt only a change nobody approved",
                    change_id.as_str()
                ),
            ));
        }
    }
    let tagged = tagged_scenarios(&resolved, subject_id, change_id).map_err(unreadable)?;
    if !tagged.is_empty() {
        return Ok(UnadoptOutcome::Refused(
            "FLOW_TAGGED",
            format!(
                "scenario(s) {} owned by subject `{}` carry a `@flow:{}.*` tag; unadopting the change would make them fall back to an older approval",
                tagged
                    .iter()
                    .map(|s| format!("`{s}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                subject_id.as_str(),
                change_id.as_str()
            ),
            format!(
                "remove or retag the `@flow:{0}.*` tags on those scenarios first, then run `canon subjects unadopt` again; to take the whole change out of the plan instead, a human decides with `canon changes defer {0}` or `canon changes drop {0}`",
                change_id.as_str()
            ),
        ));
    }
    let canon_yaml_path = resolve_canon_yaml(&resolved);
    let registry =
        crate::stores::open_store(&canon_yaml_path).map_err(|e| unreadable(e.to_string()))?;
    // Both sides must be writable before either is: a refusal here changes nothing.
    let sides: Vec<RecordKind> = [
        (on_subject, RecordKind::Subject),
        (on_change, RecordKind::Change),
    ]
    .into_iter()
    .filter_map(|(carries, kind)| carries.then_some(kind))
    .collect();
    if let Err(error) = crate::write_mode::check_kinds_writable(&canon_yaml_path, &sides) {
        return Ok(UnadoptOutcome::Failed(error));
    }
    let now = Utc::now();
    let authority = crate::authority::for_policy(repo);
    if on_subject {
        subject.change_ids.retain(|id| id != change_id);
        subject.envelope.at = now;
        subject.envelope.schema = RecordKind::Subject.schema_version();
        subject.envelope.digest = None;
        subject.envelope.authority = Some(authority.clone());
        if dry_run {
            registry.check_persist::<Subject>().map_err(|e| {
                unwritten(format!(
                    "failed to record the unadoption: {e}; nothing was written"
                ))
            })?;
        } else {
            registry.persist(&subject).map_err(|e| {
                unwritten(format!(
                    "failed to record the unadoption: {e}; nothing was written"
                ))
            })?;
        }
    }
    if on_change {
        change.subject_ids.retain(|id| id != subject_id);
        change.envelope.at = now;
        change.envelope.schema = RecordKind::Change.schema_version();
        change.envelope.digest = None;
        change.envelope.authority = Some(authority);
        let written = if dry_run {
            registry.check_persist::<Change>()
        } else {
            registry.persist(&change).map(drop)
        };
        if let Err(e) = written {
            let repair = format!(
                "canon subjects unadopt {} --change {}",
                subject_id.as_str(),
                change_id.as_str()
            );
            // Past the subject's write, the unlink is half done: a failure after the work began (exit 1), with the repair that finishes it.
            if on_subject && !dry_run {
                let message = format!(
                    "subject `{}` no longer lists change `{}`, but the change record could not be written: {e}; complete the unlink with `{repair}`",
                    subject_id.as_str(),
                    change_id.as_str()
                );
                return Ok(UnadoptOutcome::Failed(
                    crate::cli_error::failed("CHANGE_ADOPTION_INCOMPLETE", message)
                        .reason("WRITE_FAILED")
                        .hint(atip::Hint::text(format!(
                            "finish the unlink: run `{repair}`"
                        ))),
                ));
            }
            return Err(unwritten(format!(
                "failed to record the unadoption: {e}; nothing was written"
            )));
        }
    }
    Ok(UnadoptOutcome::Done(Box::new(subject), true))
}

/// The ids of the scenarios `subject_id` owns that carry a
/// `@flow:<change_id>.*` tag.
fn tagged_scenarios(
    resolved: &Path,
    subject_id: &SubjectId,
    change_id: &ChangeId,
) -> Result<Vec<String>, String> {
    let schemas = SchemaRegistry::load();
    let ctx = GateContext::load(GateCtx::from_repo(resolved), &schemas, Utc::now())
        .map_err(|e| e.to_string())?;
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    Ok(subject_scenarios(&ctx, subject_id)
        .into_iter()
        .filter(|s| {
            flow_changes
                .changes_of(resolved, &s.project_id, &s.scenario_id)
                .contains(change_id)
        })
        .map(|s| s.scenario_id.as_str().to_string())
        .collect())
}

/// `` `a` ``, `` `a` and `b` ``, `` `a`, `b` and `c` ``.
fn quoted_list(ids: &[SubjectId]) -> String {
    let quoted: Vec<String> = ids.iter().map(|id| format!("`{}`", id.as_str())).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => quoted.join(""),
    }
}

/// Look up, then write, an adoption: `canon subjects adopt`'s whole
/// effect. Refuses (`SUBJECT_NOT_FOUND` or `CHANGE_NOT_FOUND`, the operator-facing message with
/// no command prefix) when either record is absent, or `WRITE_DENIED` / `WRITE_INVALID`
/// when a store it would write cannot be; see [`persist_adoption`] for
/// the write. `Ok` carries the subject, every subject the change now
/// belongs to ([`change_owners`]), and whether anything was written
/// (`false`: both sides already carried the link).
pub(crate) fn adopt_change(
    repo: &Path,
    change_id: &ChangeId,
    subject_id: &SubjectId,
    dry_run: bool,
) -> Result<(Subject, Vec<SubjectId>, bool), CliError> {
    let refused = |code: &'static str, message: String| {
        crate::cli_error::refused(code, message).hint(atip::Hint::text(
            "fix what the message names, then run `canon subjects adopt` again",
        ))
    };
    let (subject, change) = lookup_adoption(repo, subject_id, change_id).map_err(|message| {
        crate::read_cause::repo_error(message).hint(atip::Hint::text(
            "fix what the message names, then run `canon subjects adopt` again",
        ))
    })?;
    let Some(subject) = subject else {
        return Err(crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist (author it with `canon subjects create` first)", subject_id.as_str())).hint(atip::Hint::text("author the subject with `canon subjects create --id <id> --domain <domain> --title <title>`, or check the id against the subjects `canon status` lists, then run `canon subjects adopt` again")));
    };
    let Some(change) = change else {
        return Err(change_not_found(repo, change_id));
    };
    let adopted = if dry_run {
        preview_adoption(repo, change, subject)
    } else {
        persist_adoption(repo, change, subject)
    };
    let (subject, change, wrote) = adopted.map_err(|e| {
        if let Some(error) = e.unavailable {
            return error;
        }
        let repair = adopt_command(change_id, subject_id);
        let message = e.describe(change_id, subject_id, &repair);
        // One record written and the other not is a failure after the work began (exit 1), with the repair that finishes it.
        if e.subject_written {
            crate::cli_error::failed("CHANGE_ADOPTION_INCOMPLETE", message)
                .reason("WRITE_FAILED")
                .hint(atip::Hint::text(format!(
                    "finish the adoption: run `{repair}`"
                )))
        } else {
            refused(crate::read_cause::write_code_of_text(&message), message)
        }
    })?;
    // The write is done; an owner list that cannot be read falls back to
    // the change's own side rather than reporting a written adoption as
    // refused.
    let owners = change_owners(repo, &change).unwrap_or_else(|_| change.subject_ids.clone());
    Ok((subject, owners, wrote))
}

/// `CHANGE_NOT_FOUND` of an adoption, with the step that gets the change a record. `canon ingest-plans` leaves a pointer
/// brief's change to its plan (0.69, #451), so for one the answer names the plan instead.
fn change_not_found(repo: &Path, change_id: &ChangeId) -> CliError {
    let id = change_id.as_str();
    let changes = resolve_repo_root(repo).join(canon_model::paths::CHANGES_DIR);
    let (message, hint) = match canon_ingest::plan_adapters::canon::left_brief(&changes, change_id)
    {
        Some(left) => {
            // A server has none of the product's files on its disk, so it cannot say that the plan is missing.
            let nothing = if left.plan_exists || crate::served::served() {
                ""
            } else {
                ", where nothing is"
            };
            let restore = if left.plan_exists {
                ""
            } else {
                "put the plan back or correct the path; "
            };
            let steps = format!(
                "{restore}list the folder of the plan under `plans.sources` in canon.yaml (the plan's change takes the id of its file name) and run `canon ingest-plans`; or, if this brief is the change itself, write its `Source:` line as a sentence, not a path alone, and run `canon ingest-plans`; then run `canon subjects adopt` again"
            );
            (
                format!("change `{id}` does not exist: the `Source:` line of {} points at {}{nothing}, so the change is left to that external plan", left.brief, left.plan),
                crate::served::or(&steps, "whoever runs the server imports the change from that plan; then run `canon subjects adopt` again").to_string(),
            )
        }
        None => (
            format!(
                "change `{id}` does not exist{}",
                crate::served::or(" (import it with `canon ingest-plans` first)", "")
            ),
            format!(
                "{}check the id against the changes `canon status` lists, then run `canon subjects adopt` again",
                crate::served::or("import the change with `canon ingest-plans`, or ", "")
            ),
        ),
    };
    crate::cli_error::refused("CHANGE_NOT_FOUND", message).hint(atip::Hint::text(hint))
}

/// Every subject `change` belongs to, joined from both sides (0.18 D4):
/// its own `subject_ids` in adoption order, then each latest subject
/// whose `change_ids` lists it, by subject id. The same join
/// [`canon_gate::spec_coverage::subject_change_ids`] reads from the
/// subject side.
pub(crate) fn change_owners(repo: &Path, change: &Change) -> Result<Vec<SubjectId>, String> {
    let repo = resolve_repo_root(repo);
    let registry =
        crate::stores::open_store(&resolve_canon_yaml(&repo)).map_err(|e| e.to_string())?;
    let mut owners = change.subject_ids.clone();
    let mut listing: Vec<SubjectId> = latest_records(&registry, RecordKind::Subject)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|raw| serde_json::from_value::<Subject>(raw.0).ok())
        .filter(|s| s.change_ids.contains(&change.change_id) && !owners.contains(&s.subject_id))
        .map(|s| s.subject_id)
        .collect();
    listing.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    owners.extend(listing);
    Ok(owners)
}

/// The latest `subject_id` Subject and `change_id` Change (fold-latest),
/// each `None` when absent — read through the stores the adopt
/// write uses.
pub(crate) fn lookup_adoption(
    repo: &Path,
    subject_id: &SubjectId,
    change_id: &ChangeId,
) -> Result<(Option<Subject>, Option<Change>), String> {
    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = crate::stores::open_store(&canon_yaml_path).map_err(|e| e.to_string())?;
    Ok((
        find_subject(&registry, subject_id)?,
        find_change(&registry, change_id)?,
    ))
}

/// `canon subjects adopt <subject> --change <change>`: the command that
/// completes a half-written adoption. Safe to rerun: [`persist_adoption`]
/// writes only the side that still lacks the link, and nothing once both
/// carry it.
pub(crate) fn adopt_command(change_id: &ChangeId, subject_id: &SubjectId) -> String {
    format!(
        "canon subjects adopt {} --change {}",
        subject_id.as_str(),
        change_id.as_str()
    )
}

/// A failed [`persist_adoption`]: the store error, and whether the
/// subject record had already been written when the change write failed.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
pub(crate) struct AdoptionWriteError {
    pub(crate) subject_written: bool,
    /// The store error that stopped the write.
    #[source]
    source: Box<dyn std::error::Error + Send + Sync>,
    /// Set when a store the write lands in cannot be written: the refusal
    /// made before either record was written (`WRITE_DENIED` or `WRITE_INVALID`).
    pub(crate) unavailable: Option<CliError>,
}

impl AdoptionWriteError {
    fn new(subject_written: bool, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self {
            subject_written,
            source: Box::new(source),
            unavailable: None,
        }
    }

    /// A store the write lands in cannot be written, known before either record is.
    fn unavailable(error: CliError) -> Self {
        Self {
            subject_written: false,
            source: Box::new(std::io::Error::other(error.message())),
            unavailable: Some(error),
        }
    }

    /// The operator-facing message (no command prefix). Before any write:
    /// the error and that nothing was written. Between the two writes:
    /// which record exists, and `repair`, the command that completes the
    /// link.
    pub(crate) fn describe(
        &self,
        change_id: &ChangeId,
        subject_id: &SubjectId,
        repair: &str,
    ) -> String {
        if self.subject_written {
            format!(
                "subject `{}` now lists change `{}`, but the change record could not be written: {}; complete the link with `{repair}`",
                subject_id.as_str(),
                change_id.as_str(),
                self.source
            )
        } else {
            format!(
                "failed to record the adoption: {}; nothing was written",
                self.source
            )
        }
    }
}

/// The stores an adoption writes (the subject's for a subject still lacking
/// the link, the change's for a change still lacking it) can take a record,
/// checked before either is written.
fn adoption_writable(
    canon_yaml_path: &Path,
    needs_subject: bool,
    needs_change: bool,
) -> Result<(), AdoptionWriteError> {
    let kinds: Vec<RecordKind> = [
        (needs_subject, RecordKind::Subject),
        (needs_change, RecordKind::Change),
    ]
    .into_iter()
    .filter_map(|(needed, kind)| needed.then_some(kind))
    .collect();
    crate::write_mode::check_kinds_writable(canon_yaml_path, &kinds)
        .map_err(AdoptionWriteError::unavailable)
}

/// The adopt write, shared by `canon subjects adopt` and `canon changes
/// create`: the subject with the change appended to `change_ids`, and the
/// change with the subject appended to `subject_ids` (design D3 —
/// stamped at adoption time, never derived in canon-model; 0.18 D4 —
/// appended, never re-pointed, so a change adopted by a second subject
/// belongs to both), each re-stamped with a fresh envelope `at` so it
/// deterministically supersedes the prior version in the query fold,
/// persisted through the store. The change is written at its
/// kind's current schema generation, since it is written in the current
/// format. Returns the subject, the change, and whether anything was
/// written.
///
/// # Two records, no transaction
/// The ledger is append-only and each record is its own file, so the
/// pair cannot be written atomically. Two rules make a
/// failure between the writes recoverable:
///
/// - **Subject first.** Readers join a subject's changes from both
///   sides ([`canon_gate::spec_coverage::subject_change_ids`]), and the
///   subject side is the one the gate reads. A subject that lists the change while the change record lacks
///   the link still has that change's open blockers counted, so a
///   half-done adoption errs toward enforcing.
/// - **Only what is missing.** A side that already carries the link is
///   not rewritten, and nothing is written once both do, so
///   [`adopt_command`] completes a half-written adoption and is a no-op
///   on a whole one.
pub(crate) fn persist_adoption(
    repo: &Path,
    mut change: Change,
    mut subject: Subject,
) -> Result<(Subject, Change, bool), AdoptionWriteError> {
    let needs_subject = !subject.change_ids.contains(&change.change_id);
    let needs_change = !change.subject_ids.contains(&subject.subject_id);
    if !needs_subject && !needs_change {
        return Ok((subject, change, false));
    }

    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = crate::stores::open_store(&canon_yaml_path)
        .map_err(|e| AdoptionWriteError::new(false, e))?;
    adoption_writable(&canon_yaml_path, needs_subject, needs_change)?;

    let now = Utc::now();
    let authority = crate::authority::for_policy(&repo);
    if needs_subject {
        subject.change_ids.push(change.change_id.clone());
        subject.envelope.at = now;
        subject.envelope.schema = RecordKind::Subject.schema_version();
        subject.envelope.digest = None;
        subject.envelope.authority = Some(authority.clone());
        registry
            .persist(&subject)
            .map_err(|e| AdoptionWriteError::new(false, e))?;
    }
    if needs_change {
        change.subject_ids.push(subject.subject_id.clone());
        change.envelope.at = now;
        change.envelope.schema = RecordKind::Change.schema_version();
        change.envelope.digest = None;
        change.envelope.authority = Some(authority);
        registry
            .persist(&change)
            .map_err(|e| AdoptionWriteError::new(needs_subject, e))?;
    }
    Ok((subject, change, true))
}

/// [`persist_adoption`] under `--dry-run`: the same decision and the same
/// tier refusals, the records as they would stand, nothing written.
fn preview_adoption(
    repo: &Path,
    mut change: Change,
    mut subject: Subject,
) -> Result<(Subject, Change, bool), AdoptionWriteError> {
    let needs_subject = !subject.change_ids.contains(&change.change_id);
    let needs_change = !change.subject_ids.contains(&subject.subject_id);
    if !needs_subject && !needs_change {
        return Ok((subject, change, false));
    }
    let repo = resolve_repo_root(repo);
    let registry = crate::stores::open_store(&resolve_canon_yaml(&repo))
        .map_err(|e| AdoptionWriteError::new(false, e))?;
    adoption_writable(&resolve_canon_yaml(&repo), needs_subject, needs_change)?;
    if needs_subject {
        registry
            .check_persist::<Subject>()
            .map_err(|e| AdoptionWriteError::new(false, e))?;
        subject.change_ids.push(change.change_id.clone());
    }
    if needs_change {
        registry
            .check_persist::<Change>()
            .map_err(|e| AdoptionWriteError::new(false, e))?;
        change.subject_ids.push(subject.subject_id.clone());
    }
    Ok((subject, change, true))
}
