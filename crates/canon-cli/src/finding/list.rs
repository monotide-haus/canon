//! `canon findings list`: the current version of a change's findings, as a page and as a table.

use super::citations::{ResolvedRecordPointer, resolve_pointer_by_digest};
use super::{finding_id, severity_slug};
use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;
use crate::gate::evidence_staging_dir;
use canon_model::{Actor, ChangeId, Finding, FindingDisposition, RecordKind, RoleId};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use canon_store::partition::content_digest;
use canon_store::tier::{Tier, TierQuery};
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;

/// One finding of `canon findings list`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingRow<'a> {
    /// The item's id: `<change>_<round>_<seq>`.
    pub id: String,
    pub round: u32,
    pub seq: u32,
    pub severity: &'static str,
    pub disposition: &'static str,
    pub reviewer: &'a str,
    pub summary: &'a str,
    pub resolution_sha: Option<&'a str>,
    pub file_ref: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_quote: Option<&'a canon_model::TextQuote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<&'a canon_model::RecordPointer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer_resolved: Option<ResolvedRecordPointer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repro_cmd: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_outcome: Option<&'a str>,
    pub reason: Option<&'a str>,
    /// Who closed it (0.38): the actor of the closing version; absent while the finding is open.
    pub closed_by: Option<&'a str>,
    /// The role the closing version was recorded under; absent while open, and for a close that declared none.
    pub closed_role: Option<&'a str>,
    /// The missing references of the finding a settlement covers (0.62), with its reason and approver.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<crate::references::Settled>,
}
/// `canon findings list`: a change's findings, one page of `items` (ATIP-0028 1.1); paging is in `meta.page`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingListReport<'a> {
    pub change_id: &'a str,
    pub items: Vec<FindingRow<'a>>,
}

impl crate::reports::Report for FindingListReport<'_> {
    /// 2.1 (0.62): the optional `items[].settled`.
    const SCHEMA_VERSION: &'static str = "2.1";
}

/// `canon findings list` (0.18, #34).
#[derive(Debug, Clone)]
pub struct FindingListArgs {
    pub change_id: ChangeId,
    /// Only findings whose CURRENT disposition is `open`.
    pub open: bool,
    pub json: bool,
    pub page: crate::paging::Page,
    /// `--fields`: the row fields `--json` keeps.
    pub fields: Option<String>,
}

/// The current version of every committed finding on `change_id`, one
/// per `(round, seq, identity)`, ordered by round, seq, then the time it
/// was raised: two reviewers' findings under one id are two rows
/// ([`Finding::identity_key`]). The fold is [`fold_latest_by_key`], the
/// rule [`find_findings`] and the report use, so a closed finding lists
/// with its closing disposition, never the one it was raised with.
///
/// [`find_findings`]: super::close::find_findings
enum FindingsReadError {
    Store(canon_store::tier::StoreError),
    Corrupt(canon_model::EvidenceViolation),
}

fn current_findings(
    tier: &GitTier,
    change_id: &ChangeId,
) -> Result<Vec<Finding>, FindingsReadError> {
    let read = tier
        .read(&TierQuery::kind(RecordKind::Finding))
        .map_err(FindingsReadError::Store)?;
    if let Some(corrupt) = read
        .violations
        .iter()
        .find(|v| v.class == canon_model::FailureClass::RecordMalformed)
    {
        return Err(FindingsReadError::Corrupt(corrupt.clone()));
    }
    let versions: Vec<(Finding, String)> = read
        .records
        .into_iter()
        .filter_map(|raw| {
            let finding = Finding::from_body(&raw.0).ok()?;
            (&finding.change_id == change_id).then(|| (finding, content_digest(&raw.0)))
        })
        .collect();
    let mut current: Vec<Finding> = fold_latest_by_key(
        versions,
        |(f, _)| (f.round, f.seq, f.identity_key()),
        |(f, _)| f.envelope.at,
        |(f, _)| f.envelope.schema,
        |(_, digest)| digest.as_str(),
    )
    .into_values()
    .map(|(finding, _)| finding)
    .collect();
    current.sort_by_key(|f| (f.round, f.seq, f.envelope.at));
    Ok(current)
}

/// Print the findings recorded against one change (`canon findings
/// list`, 0.18 #34): round, seq, severity, disposition, reviewer and
/// summary per finding, each at its latest version
/// ([`current_findings`]). `--open` keeps the findings whose current
/// disposition is `open`; `--json` prints `{change_id, findings: [...]}`.
///
/// Committed findings only: a staged one is not yet a record, and its
/// count is named on stderr with the command that commits it. Exit `0`
/// whether or not anything matched; `2` when the ledger cannot be read.
pub fn run_list(repo: &Path, args: &FindingListArgs) -> u8 {
    let repo = resolve_repo_root(repo);
    let ledger_root = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx.ledger_root,
        Err(e) => return e.emit("canon findings list", args.json),
    };
    let read =
        current_findings(&GitTier::new(&ledger_root), &args.change_id).and_then(|committed| {
            Ok((
                committed,
                current_findings(
                    &GitTier::new(evidence_staging_dir(&ledger_root)),
                    &args.change_id,
                )?
                .len(),
            ))
        });
    let (mut findings, staged) = match read {
        Ok(read) => read,
        Err(FindingsReadError::Store(e)) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings list", args.json);
        }
        Err(FindingsReadError::Corrupt(v)) => {
            return crate::cli_error::record_corrupt_from_violation(&v)
                .emit("canon findings list", args.json);
        }
    };
    if args.open {
        findings.retain(|f| f.disposition() == FindingDisposition::Open);
    }
    if let Err(e) = crate::fields::select("findings list", args.fields.as_deref(), None) {
        return e.emit("canon findings list", args.json);
    }
    let (findings, meta) = match crate::paging::paginate(
        "findings list",
        findings,
        |f| format!("{}-{}", f.round, f.seq),
        &args.page,
    ) {
        Ok(paged) => paged,
        Err(e) => return e.emit("canon findings list", args.json),
    };

    // Only a finding settlement makes this command read the sources a reference resolves in.
    let sources = ledger_root
        .join(format!("kind={}", RecordKind::FindingSettlement.as_str()))
        .is_dir()
        .then(|| crate::references::Sources::load(&repo))
        .and_then(|sources| {
            sources
                .map_err(|error| {
                    crate::say_err!(
                        args.json,
                        "canon findings list: settlements not shown: {error}"
                    );
                })
                .ok()
        });
    let settled: Vec<Vec<crate::references::Settled>> = findings
        .iter()
        .map(|finding| {
            sources.as_ref().map_or_else(Vec::new, |sources| {
                serde_json::to_value(finding)
                    .map_or_default(|body| sources.settled(RecordKind::Finding, &body))
            })
        })
        .collect();

    if args.json {
        let rows = findings.iter().zip(settled).map(|(f, settled)| FindingRow {
            id: finding_id(args.change_id.as_str(), f.round, f.seq),
            round: f.round,
            seq: f.seq,
            severity: severity_slug(f.severity),
            disposition: f.disposition().as_str(),
            reviewer: &f.reviewer,
            summary: &f.summary,
            resolution_sha: f.resolution_sha().map(canon_model::Sha::as_str),
            file_ref: f.file_ref.as_deref(),
            file_quote: f.file_quote.as_ref(),
            pointer: f.pointer.as_ref(),
            pointer_resolved: f
                .pointer
                .as_ref()
                .and_then(|ptr| resolve_pointer_by_digest(&repo, &ledger_root, ptr)),
            repro_cmd: f.repro_cmd.as_deref(),
            observed: f.observed.as_deref(),
            expected_outcome: f.expected_outcome.as_deref(),
            reason: f.reason.as_deref(),
            closed_by: closer_of(f).map(|actor| actor.agent_id.as_str()),
            closed_role: closer_of(f)
                .and_then(|actor| actor.role.as_ref())
                .map(RoleId::as_str),
            settled,
        });
        crate::json_out::data_with_meta(
            "findings list",
            &FindingListReport {
                change_id: args.change_id.as_str(),
                items: rows.collect(),
            },
            meta.to_json(),
        );
    } else if findings.is_empty() {
        let which = if args.open {
            "open findings"
        } else {
            "findings"
        };
        println!(
            "canon findings list: no committed {which} on change `{}`",
            args.change_id
        );
    } else {
        print!("{}", render_finding_table(&findings, &settled));
        if let Some(line) = meta.human_line() {
            println!("{line}");
        }
    }
    if staged > 0 {
        crate::say_err!(
            args.json,
            "canon findings list: {staged} staged finding(s) on change `{}` are not listed until committed — run `canon gate promote`",
            args.change_id
        );
    }
    0
}

/// The actor of the version that closed `finding`; `None` while it is open.
fn closer_of(finding: &Finding) -> Option<&Actor> {
    (finding.disposition() != FindingDisposition::Open).then_some(&finding.envelope.actor)
}

/// One header row and one row per finding, columns padded to their
/// widest cell; the summary, last, is never padded and carries the
/// closing reason, when there is one, as a trailing `[reason: …]`.
fn render_finding_table(
    findings: &[Finding],
    settled: &[Vec<crate::references::Settled>],
) -> String {
    const LIST_COLUMNS: usize = 7;
    let header: [&str; LIST_COLUMNS] = [
        "round",
        "seq",
        "severity",
        "disposition",
        "reviewer",
        "closed by",
        "summary",
    ];
    let rows: Vec<[String; LIST_COLUMNS]> = findings
        .iter()
        .zip(settled)
        .map(|(f, settled)| {
            [
                f.round.to_string(),
                f.seq.to_string(),
                severity_slug(f.severity).to_string(),
                f.disposition().as_str().to_string(),
                f.reviewer.clone(),
                match closer_of(f) {
                    Some(actor) => match &actor.role {
                        Some(role) => format!("{} ({role})", actor.agent_id),
                        None => actor.agent_id.clone(),
                    },
                    None => "-".to_string(),
                },
                {
                    let mut cell = f.summary.clone();
                    if let Some(reason) = &f.reason {
                        cell = format!("{cell} [reason: {reason}]");
                    }
                    for reference in settled {
                        cell = format!(
                            "{cell} [settled: {} `{}` — {} ({})]",
                            reference.target, reference.id, reference.reason, reference.approver
                        );
                    }
                    cell
                },
            ]
        })
        .collect();
    let mut widths = header.map(str::len);
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: [&str; LIST_COLUMNS]| {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                out.push_str(cell);
            } else {
                out.push_str(cell);
                out.push_str(&" ".repeat(widths[i] - cell.chars().count() + 2));
            }
        }
        out.push('\n');
        out
    };
    let mut out = line(header);
    for row in &rows {
        out.push_str(&line([
            &row[0], &row[1], &row[2], &row[3], &row[4], &row[5], &row[6],
        ]));
    }
    out
}
