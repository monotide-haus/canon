//! `canon works close`: the result of each deliverable, and where each row of the list stands.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path};

use canon_model::work_event::{
    AsOf, AttributionMethod, Deliverable, ResultPlace, RowOutcome, RowState, VarianceReason,
    WaitSplitStatus, WorkClosing, WorkKind, WorkOpening, WorkResult, WorkRow, WorkSettlement,
    WorkState,
};
use canon_model::{
    ChangeId, EvidenceRecord, RecordKind, WorkContent, WorkEventId, WorkId, WorkflowEvent,
    WorkflowEventKind, paths,
};
use canon_store::code_commit;
use canon_store::git_tier::GitTier;
use canon_store::tier::{Tier, TierQuery};
use chrono::Utc;

use super::act::{self, Call};
use super::arguments::at;
use super::claim::some;
use super::compare::{ItemRef, is_repository};
use super::find::{self, Found};

/// A `--change` reference for `canon works close`: either a local `<slug>` or a cross-repo
/// `<owner>/<repo>:<slug>` (0.83).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkChangeRef {
    pub repo: Option<String>,
    pub change: ChangeId,
}

impl WorkChangeRef {
    pub fn display(&self) -> String {
        match &self.repo {
            Some(repo) => format!("{repo}:{}", self.change.as_str()),
            None => self.change.as_str().to_string(),
        }
    }
}

/// Parses `--change <slug>` or `--change <owner>/<repo>:<slug>` for `canon works close`.
pub fn parse_change_ref(raw: &str) -> Result<WorkChangeRef, String> {
    let trimmed = raw.trim();
    if let Some((repo, slug)) = trimmed.split_once(':') {
        if !is_repository(repo) {
            return Err(format!(
                "`{trimmed}` is not a valid `<owner>/<repo>:<change-id>` reference"
            ));
        }
        let change = ChangeId::parse(slug)
            .map_err(|err| format!("`{slug}` is not a valid change id: {err}"))?;
        Ok(WorkChangeRef {
            repo: Some(repo.to_string()),
            change,
        })
    } else {
        let change = ChangeId::parse(trimmed)
            .map_err(|err| format!("`{trimmed}` is not a valid change id: {err}"))?;
        Ok(WorkChangeRef { repo: None, change })
    }
}
use super::list::{is_work_ready, standing_blocked_targets_excluding};
use super::open::pairs;
use super::place::Place;
use super::report::WorkCloseReport;
use super::{described, lines, merged, open_state, own, view};
use crate::cli::works::WorkCloseArgs;
use crate::cli_error::{CliError, failed, refused};
use crate::context::resolve_repo_root;

fn invalid(field: &str, why: String, hint: &str) -> CliError {
    at(refused("WORK_RESULT_INVALID", why), field).hint(atip::Hint::text(hint))
}

/// Whether `path` is a file of the code or of the records, inside the repository.
pub(crate) fn is_file(repo: &Path, path: &str) -> bool {
    let inside = Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !inside {
        return false;
    }
    // on a server the disk holds the records and what came with the call; the code is in the commit
    let on_disk = code_commit::named().is_none() || path.starts_with(".canon/");
    (on_disk && repo.join(path).is_file())
        || matches!(code_commit::committed(repo, path), Ok(Some(_)))
}

/// Whether `value` is an address, or `<owner>/<name>#<number>`.
pub(crate) fn is_elsewhere(value: &str) -> bool {
    let is_numbered = value.split_once('#').is_some_and(|(repository, number)| {
        is_repository(repository)
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
    });
    let is_word = !value.contains(|c: char| c.is_whitespace() || c.is_control());
    is_word && (is_numbered || value.contains("://"))
}

/// Whether `value` is `<owner>/<name>@<7..=40 hex>`.
fn is_qualified_commit(value: &str) -> bool {
    value.split_once('@').is_some_and(|(repository, sha)| {
        is_repository(repository)
            && (7..=40).contains(&sha.len())
            && sha.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Whether `reference` matches an existing evidence record in `repo`'s ledger, staging, or archive.
pub(crate) fn evidence_exists(repo: &Path, reference: &str) -> bool {
    if reference.is_empty() || reference.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if (reference.starts_with(".canon/ledger/kind=evidence/")
        || reference.starts_with(".canon/archive/kind=evidence/"))
        && is_file(repo, reference)
    {
        return true;
    }
    let matches_record = |raw: &canon_model::RawRecord| -> bool {
        if let Ok(resolved) = canon_store::partition::resolve_name(RecordKind::Evidence, &raw.0) {
            let stem = resolved.stem();
            if stem == reference || format!("{stem}.json") == reference {
                return true;
            }
        }
        let Ok(record) = serde_json::from_value::<EvidenceRecord>(raw.0.clone()) else {
            return false;
        };
        if let Some(digest) = record.envelope.digest.as_deref() {
            if digest == reference {
                return true;
            }
            let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if hex == needle || (needle.len() >= 12 && hex.starts_with(needle)) {
                return true;
            }
        }
        if let Some(sha) = record.evidence_sha.as_ref().map(canon_model::Sha::as_str) {
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if sha == needle || (needle.len() >= 12 && sha.starts_with(needle)) {
                return true;
            }
        }
        record
            .run_id
            .as_ref()
            .is_some_and(|id| id.to_string() == reference)
            || record
                .scenario_id
                .as_ref()
                .is_some_and(|id| id.as_str() == reference)
            || record
                .task_id
                .as_ref()
                .is_some_and(|id| id.as_str() == reference)
    };
    let ledger_root = repo.join(paths::LEDGER_DIR);
    let mut dirs = Vec::new();
    if ledger_root.is_dir() {
        dirs.push(ledger_root.clone());
    }
    let staging = crate::gate::evidence_staging_dir(&ledger_root);
    if staging.is_dir() {
        dirs.push(staging);
    }
    for dir in dirs {
        let tier = GitTier::new(dir);
        if let Ok(read) = tier.read(&TierQuery::kind(RecordKind::Evidence))
            && read.records.iter().any(matches_record)
        {
            return true;
        }
        if let Ok(history) = tier.read_history(RecordKind::Evidence)
            && history.records.iter().any(matches_record)
        {
            return true;
        }
    }
    false
}

/// Whether `reference` is a structured decision reference (not a generic placeholder word).
fn is_valid_decision_ref(repo: &Path, reference: &str) -> bool {
    if reference.is_empty() || reference.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = reference.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "none"
            | "done"
            | "ok"
            | "yes"
            | "no"
            | "n/a"
            | "na"
            | "wip"
            | "tbd"
            | "todo"
            | "fixed"
            | "completed"
            | "unknown"
            | "placeholder"
            | "null"
            | "true"
            | "false"
    ) {
        return false;
    }
    if is_elsewhere(reference) || is_file(repo, reference) {
        return true;
    }
    if let Some(num) = reference.strip_prefix('#') {
        return !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit());
    }
    if reference.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let allowed =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'#' | b'/');
    let has_separator = reference
        .bytes()
        .any(|b| matches!(b, b'-' | b'_' | b':' | b'#' | b'/'));
    let has_digit = reference.bytes().any(|b| b.is_ascii_digit());
    reference
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic())
        && reference.bytes().all(allowed)
        && has_separator
        && has_digit
}

/// Outcome of checking an external `decision:<ref>` identifier (#527).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DecisionCheck {
    Exists,
    NotFound(String),
    Unavailable(String),
}

/// Injectable external decision verifier seam so `decision:<ref>` existence checks are
/// deterministic in unit tests and pluggable in production (#527).
pub(crate) trait DecisionVerifier {
    fn verify(&self, reference: &str) -> DecisionCheck;
}

/// Default production decision verifier driven by `works.decision_verifier` / `CANON_DECISION_VERIFIER`.
///
/// Supported specs:
/// - `http://...` or `https://...`: performs HTTP GET (no redirects) to the URL with `{ref}` substituted
///   (or `?ref=<ref>` appended before any `#fragment`); HTTP 2xx => `Exists`, HTTP 404/410 => `NotFound`,
///   other status or transport error => `Unavailable`.
/// - `file:<path>`: reads a newline-separated allowlist file of known decision IDs (deterministic, no subprocess).
///   When configured in repository `canon.yaml`, the canonical path must stay inside the repository root.
/// - any other string: runs `sh -c "<cmd> \"$1\"" -- <ref>` ONLY when supplied by the operator-controlled
///   `CANON_DECISION_VERIFIER` environment variable in local CLI mode (never from `canon.yaml` or `canon-server`).
struct ConfiguredDecisionVerifier<'a> {
    source: &'a super::place::DecisionVerifierSource,
    repo: &'a Path,
}

fn percent_encode_ref(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl DecisionVerifier for ConfiguredDecisionVerifier<'_> {
    fn verify(&self, reference: &str) -> DecisionCheck {
        let (spec, from_env) = match self.source {
            super::place::DecisionVerifierSource::Env(s) => (s.trim(), true),
            super::place::DecisionVerifierSource::RepoConfig(s) => (s.trim(), false),
        };
        if let Some(list_path) = spec.strip_prefix("file:") {
            let trimmed = list_path.trim();
            let path = Path::new(trimmed);
            let full = if path.is_absolute() {
                path.to_path_buf()
            } else {
                self.repo.join(path)
            };
            let target = if from_env {
                full
            } else {
                let Ok(canon_repo) = std::fs::canonicalize(self.repo) else {
                    return DecisionCheck::Unavailable(
                        "could not resolve repository root for `works.decision_verifier`"
                            .to_string(),
                    );
                };
                let Ok(canon_target) = std::fs::canonicalize(&full) else {
                    return DecisionCheck::Unavailable(format!(
                        "decision verifier file `{trimmed}` could not be resolved inside the repository"
                    ));
                };
                if !canon_target.starts_with(&canon_repo) {
                    return DecisionCheck::Unavailable(format!(
                        "repository `works.decision_verifier` file `{trimmed}` must stay inside the repository root"
                    ));
                }
                canon_target
            };
            match std::fs::read_to_string(&target) {
                Ok(text) => {
                    if text.lines().map(str::trim).any(|line| line == reference) {
                        DecisionCheck::Exists
                    } else {
                        DecisionCheck::NotFound(format!(
                            "`decision:{reference}` was not found in {}",
                            target.display()
                        ))
                    }
                }
                Err(err) => DecisionCheck::Unavailable(format!(
                    "decision verifier file `{}` could not be read: {err}",
                    target.display()
                )),
            }
        } else if spec.starts_with("http://") || spec.starts_with("https://") {
            let encoded = percent_encode_ref(reference);
            let url = if spec.contains("{ref}") {
                spec.replace("{ref}", &encoded)
            } else {
                let (base, frag) = match spec.split_once('#') {
                    Some((b, f)) => (b, Some(f)),
                    None => (spec, None),
                };
                let sep = if base.contains('?') { '&' } else { '?' };
                match frag {
                    Some(f) => format!("{base}{sep}ref={encoded}#{f}"),
                    None => format!("{base}{sep}ref={encoded}"),
                }
            };
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(5)))
                .http_status_as_error(false)
                .max_redirects(0)
                .build()
                .into();
            match agent.get(&url).call() {
                Ok(resp) => match resp.status().as_u16() {
                    200..=299 => DecisionCheck::Exists,
                    404 | 410 => DecisionCheck::NotFound(format!(
                        "external decision verifier returned HTTP {} for `decision:{reference}`",
                        resp.status().as_u16()
                    )),
                    code => DecisionCheck::Unavailable(format!(
                        "external decision verifier returned HTTP {code} for `decision:{reference}`"
                    )),
                },
                Err(err) => DecisionCheck::Unavailable(format!(
                    "external decision verifier request failed for `decision:{reference}`: {err}"
                )),
            }
        } else {
            if crate::served::served() || !from_env {
                return DecisionCheck::Unavailable(
                    "command-based decision verifier is only allowed via `CANON_DECISION_VERIFIER` in local CLI mode; use an `http(s)://` or in-repo `file:` verifier in `canon.yaml`"
                        .to_string(),
                );
            }
            match std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("{spec} \"$1\""))
                .arg("--")
                .arg(reference)
                .current_dir(self.repo)
                .output()
            {
                Ok(out) if out.status.success() => DecisionCheck::Exists,
                Ok(out) => {
                    let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let msg = if detail.is_empty() {
                        format!("external decision verifier rejected `decision:{reference}`")
                    } else {
                        format!(
                            "external decision verifier rejected `decision:{reference}`: {detail}"
                        )
                    };
                    if out.status.code() == Some(1) {
                        DecisionCheck::NotFound(msg)
                    } else {
                        DecisionCheck::Unavailable(msg)
                    }
                }
                Err(err) => DecisionCheck::Unavailable(format!(
                    "failed to invoke decision verifier for `decision:{reference}`: {err}"
                )),
            }
        }
    }
}

/// Verifies `decision:<reference>` with an injectable verifier, failing closed on NotFound or Unavailable (#527).
pub(crate) fn verify_decision_ref_with(
    verifier: &dyn DecisionVerifier,
    row: Deliverable,
    reference: &str,
) -> Result<(), CliError> {
    match verifier.verify(reference) {
        DecisionCheck::Exists => Ok(()),
        DecisionCheck::NotFound(why) => Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `decision:{reference}`, does not exist externally: {why}",
                row.as_str()
            ),
            "pass a real, existing decision identifier (ticket, issue, or ADR) that the decision verifier recognizes",
        )),
        DecisionCheck::Unavailable(why) => Err(invalid(
            "/delivered",
            format!(
                "could not verify `decision:{reference}` for `{}`: {why}",
                row.as_str()
            ),
            "check `works.decision_verifier` / `CANON_DECISION_VERIFIER` availability and retry",
        )),
    }
}

/// Where a result is, as `--delivered` says it.
fn place_of(place: &Place, row: Deliverable, value: &str) -> Result<ResultPlace, CliError> {
    let repo = &place.repo;
    if let Some(reference) = value.strip_prefix("evidence:").map(str::trim) {
        if evidence_exists(repo, reference) {
            return Ok(ResultPlace::Evidence(reference.to_string()));
        }
        return Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `{value}`, names no recorded evidence in this repository",
                row.as_str()
            ),
            "record evidence first (`canon evidence add`), then pass its digest, run id, scenario id, or task id as `evidence:<id>`",
        ));
    }
    if let Some(reference) = value.strip_prefix("decision:").map(str::trim) {
        if is_valid_decision_ref(repo, reference) {
            if let Some(source) = place.decision_verifier.as_ref() {
                let verifier = ConfiguredDecisionVerifier { source, repo };
                verify_decision_ref_with(&verifier, row, reference)?;
            }
            return Ok(ResultPlace::Decision(reference.to_string()));
        }
        return Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `{value}`, is not a structured decision reference",
                row.as_str()
            ),
            "name a structured decision id (such as `decision:ADR-42`, `decision:#12`, `decision:org/repo#7`), a URL, or a file path in the repository",
        ));
    }
    let is_id = (7..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit());
    if place.is_without_code() {
        if is_elsewhere(value) || is_qualified_commit(value) {
            return Ok(ResultPlace::Reference(value.to_string()));
        }
        return Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `{value}`, is no verifiable reference outside {}, which has no code",
                row.as_str(),
                place.here
            ),
            "name `<owner/name>@<commit>`, `<owner/name>#<number>`, a URL, a recorded `evidence:<id>`, or a structured `decision:<reference>`",
        ));
    }
    if is_id && let Ok(commit) = crate::git_rev::resolve_rev(repo, value) {
        return Ok(ResultPlace::Commit(commit));
    }
    if is_file(repo, value) {
        return Ok(ResultPlace::File(value.to_string()));
    }
    Err(invalid(
        "/delivered",
        format!(
            "the result of `{}`, `{value}`, is no commit and no file of this repository",
            row.as_str()
        ),
        "name a commit that is pushed, a file by its path in the repository, a recorded `evidence:<id>`, or a structured `decision:<reference>`",
    ))
}

/// The results of the call, in the order of the deliverables.
fn results(
    place: &Place,
    found: &Found,
    opening: &WorkOpening,
    args: &WorkCloseArgs,
) -> Result<Vec<WorkResult>, CliError> {
    let mut given: BTreeMap<Deliverable, Vec<ResultPlace>> = BTreeMap::new();
    for (row, value) in pairs(&args.delivered) {
        given
            .entry(row)
            .or_default()
            .push(place_of(place, row, value)?);
    }
    for (row, value) in pairs(&args.passed) {
        if given.contains_key(&row) {
            return Err(invalid(
                "/passed",
                format!("`{}` has a result and is passed on too", row.as_str()),
                "say one of the two for each row",
            ));
        }
        let to = find::anywhere(place, value)?
            .filter(|to| to.id != found.id)
            .ok_or_else(|| {
                invalid(
                    "/passed",
                    format!(
                        "`{value}` is no other work, so nobody delivers `{}`",
                        row.as_str()
                    ),
                    "`canon works list` shows the works; open the one that delivers it first",
                )
            })?;
        if to.state() != WorkState::Open {
            return Err(invalid(
                "/passed",
                format!(
                    "the work {} is {}, so nobody delivers `{}` there any more",
                    to.id,
                    to.state().as_str(),
                    row.as_str()
                ),
                "name an open work; when the other one delivered the row already, give its result with `--delivered`",
            ));
        }
        let to = WorkId::parse(&to.id).map_err(|error| failed("INTERNAL", error.to_string()))?;
        given
            .entry(row)
            .or_default()
            .push(ResultPlace::PassedTo(to));
    }
    let needed: Vec<Deliverable> = opening
        .deliverables
        .iter()
        .filter(|held| held.performer.is_some())
        .map(|held| held.row)
        .collect();
    if let Some(row) = given.keys().find(|row| !needed.contains(row)) {
        let passed = pairs(&args.passed).iter().any(|(given, _)| given == row);
        return Err(invalid(
            if passed { "/passed" } else { "/delivered" },
            format!("the work does not deliver `{}`", row.as_str()),
            "`canon works get` shows what it delivers",
        ));
    }
    let missing: Vec<&str> = needed
        .iter()
        .filter(|row| !given.contains_key(row))
        .map(|row| row.as_str())
        .collect();
    if let Some(first) = missing.first() {
        let opened = found.work.events.first().map(|event| event.envelope.at);
        let merged = opening.branches.iter().find_map(|branch| {
            let commit = merged::merged_as(&place.repo, branch, opened?)?;
            Some(format!(
                "the branch {branch} was merged as {commit}: `--delivered {first}={commit}`"
            ))
        });
        return Err(at(refused(
            "WORK_RESULT_REQUIRED",
            format!("nothing says what came of `{}`", missing.join("`, `")),
        ), "/delivered")
        .expected(missing.iter().map(ToString::to_string).collect::<Vec<_>>())
        .hint(atip::Hint::text(merged.unwrap_or_else(|| {
            format!(
                "add `--delivered {first}=<commit or file>`, or `--passed {first}=<work>` when another work delivers it"
            )
        }))));
    }
    Ok(given
        .into_iter()
        .flat_map(|(row, places)| places.into_iter().map(move |is| WorkResult { row, is }))
        .collect())
}

/// Refuses a list in which a row has no state, or is done/not_applicable/deferred/dropped without required fields.
fn require_states(list: &[WorkRow], states: &[RowOutcome]) -> Result<(), CliError> {
    let known: HashMap<&str, &RowOutcome> =
        states.iter().map(|row| (row.id.as_str(), row)).collect();
    let mut without_state = Vec::new();
    let mut without_proof = Vec::new();
    let mut without_ground = Vec::new();
    let mut without_defer_details = Vec::new();
    let mut without_drop_reason = Vec::new();
    for row in list {
        match known.get(row.id.as_str()) {
            None => without_state.push(row.id.clone()),
            Some(state) => match state.state {
                RowState::Done if state.proof.is_none() => without_proof.push(row.id.clone()),
                RowState::NotApplicable if state.proof.is_none() => {
                    without_ground.push(row.id.clone());
                }
                RowState::Deferred if state.to.is_none() || state.reason.is_none() => {
                    without_defer_details.push(row.id.clone());
                }
                RowState::Dropped if state.reason.is_none() => {
                    without_drop_reason.push(row.id.clone());
                }
                _ => {}
            },
        }
    }
    let mut problems = Vec::new();
    if !without_state.is_empty() {
        problems.push(format!("without a state: {}", some(&without_state)));
    }
    if !without_proof.is_empty() {
        problems.push(format!("done without a proof: {}", some(&without_proof)));
    }
    if !without_ground.is_empty() {
        problems.push(format!(
            "not applicable without a ground: {}",
            some(&without_ground)
        ));
    }
    if !without_defer_details.is_empty() {
        problems.push(format!(
            "deferred without target and reason: {}",
            some(&without_defer_details)
        ));
    }
    if !without_drop_reason.is_empty() {
        problems.push(format!(
            "dropped without a reason: {}",
            some(&without_drop_reason)
        ));
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(at(refused("WORK_ROWS_REQUIRED", problems.join("; ")), "/rows")
        .hint(atip::Hint::text(
            "write `<row><TAB><state><TAB><proof>` for every row into a file (`done`, `open`, `not_applicable`, `deferred`, or `dropped`), and add `--rows <file>`; `done` needs a proof, `not_applicable` a ground, `deferred` a target and reason, and `dropped` a reason",
        )))
}

/// Standing `block` events of `found`: `(event_id, blocked_work_ref)`.
fn standing_blocks(found: &Found) -> Vec<(WorkEventId, String)> {
    found
        .work
        .events
        .iter()
        .filter_map(|event| match &event.content {
            WorkContent::Block(stop) => {
                let already_settled = found.work.events.iter().any(|later| {
                    matches!(&later.content, WorkContent::Settle(end) if end.of == event.event_id)
                });
                (!already_settled).then(|| (event.event_id, stop.what.clone()))
            }
            _ => None,
        })
        .collect()
}

fn is_design_target(target: &str) -> bool {
    let Some((head, _)) = target.split_once('#') else {
        return false;
    };
    let source = head.rsplit_once(':').map_or(head, |(_, source)| source);
    source == "design"
}

fn needs_workflow(opening: &WorkOpening) -> bool {
    match opening.work_kind {
        WorkKind::Build => true,
        WorkKind::Documentation => opening
            .targets
            .iter()
            .any(|target| is_design_target(target)),
        WorkKind::Fix
        | WorkKind::Research
        | WorkKind::Experiment
        | WorkKind::Proof
        | WorkKind::Survey => false,
    }
}

fn push_unique_change(out: &mut Vec<ChangeId>, change: ChangeId) {
    if !out.contains(&change) {
        out.push(change);
    }
}

fn evidence_changes(repo: &Path, reference: &str) -> Vec<ChangeId> {
    let mut out = Vec::new();
    let ledger_root = repo.join(paths::LEDGER_DIR);
    let mut dirs = Vec::new();
    if ledger_root.is_dir() {
        dirs.push(ledger_root.clone());
    }
    let staging = crate::gate::evidence_staging_dir(&ledger_root);
    if staging.is_dir() {
        dirs.push(staging);
    }
    let flows = crate::brief_check::FlowChangesIndex::lazy();
    let mut collect_from = |raw: &canon_model::RawRecord| {
        let mut matched = false;
        if let Ok(resolved) = canon_store::partition::resolve_name(RecordKind::Evidence, &raw.0) {
            let stem = resolved.stem();
            if stem == reference || format!("{stem}.json") == reference {
                matched = true;
            }
        }
        let Ok(record) = serde_json::from_value::<EvidenceRecord>(raw.0.clone()) else {
            return;
        };
        if !matched && let Some(digest) = record.envelope.digest.as_deref() {
            let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if digest == reference
                || hex == needle
                || (needle.len() >= 12 && hex.starts_with(needle))
            {
                matched = true;
            }
        }
        if !matched && let Some(sha) = record.evidence_sha.as_ref().map(canon_model::Sha::as_str) {
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if sha == needle || (needle.len() >= 12 && sha.starts_with(needle)) {
                matched = true;
            }
        }
        if !matched {
            matched = record
                .run_id
                .as_ref()
                .is_some_and(|id| id.to_string() == reference)
                || record
                    .scenario_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == reference)
                || record
                    .task_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == reference);
        }
        if !matched {
            return;
        }
        if let Some(task_id) = record.task_id.as_ref() {
            let slug = task_id
                .as_str()
                .split_once('#')
                .map_or(task_id.as_str(), |(change, _)| change);
            if let Ok(change) = ChangeId::parse(slug) {
                push_unique_change(&mut out, change);
            }
        }
        if let (Some(project_id), Some(scenario_id)) =
            (record.project_id.as_ref(), record.scenario_id.as_ref())
        {
            for change in flows.changes_of(repo, project_id, scenario_id) {
                push_unique_change(&mut out, change.clone());
            }
        }
    };
    for dir in dirs {
        let tier = GitTier::new(dir);
        if let Ok(read) = tier.read(&TierQuery::kind(RecordKind::Evidence)) {
            for raw in &read.records {
                collect_from(raw);
            }
        }
        if let Ok(history) = tier.read_history(RecordKind::Evidence) {
            for raw in &history.records {
                collect_from(raw);
            }
        }
    }
    out
}

fn candidate_changes(
    repo: &Path,
    opening: &WorkOpening,
    results: &[WorkResult],
    explicit: Option<&ChangeId>,
) -> Vec<ChangeId> {
    if let Some(change) = explicit {
        return vec![change.clone()];
    }
    let mut out = Vec::new();
    for target in &opening.targets {
        if let Some(slug) = target.strip_prefix("change:") {
            if let Ok(change) = ChangeId::parse(slug) {
                push_unique_change(&mut out, change);
            }
        } else if let Some((head, item)) = target.split_once('#') {
            let source = head.rsplit_once(':').map_or(head, |(_, source)| source);
            if source == "changes"
                && let Ok(change) = ChangeId::parse(item)
            {
                push_unique_change(&mut out, change);
            }
        }
    }
    let mut commits: Vec<&str> = Vec::new();
    for result in results {
        match &result.is {
            ResultPlace::Evidence(reference) => {
                for change in evidence_changes(repo, reference) {
                    push_unique_change(&mut out, change);
                }
            }
            ResultPlace::Reference(value) | ResultPlace::Decision(value) => {
                if let Ok(pr_ref) = crate::links::parse_pull_request(value)
                    && let Ok(linked) = crate::links::for_pull_request(repo, &pr_ref, &[])
                {
                    for change in linked.changes {
                        push_unique_change(&mut out, change);
                    }
                }
                if is_qualified_commit(value)
                    && let Some((_, sha)) = value.split_once('@')
                {
                    commits.push(sha);
                }
            }
            ResultPlace::Commit(sha) => commits.push(sha.as_str()),
            ResultPlace::File(_) | ResultPlace::PassedTo(_) => {}
        }
    }
    if (!commits.is_empty() || !opening.branches.is_empty())
        && repo.join(paths::CHANGES_DIR).is_dir()
        && let Ok(slugs) = crate::change_read::change_ids(repo)
    {
        for slug in slugs {
            let Ok(links) = crate::links::load(repo, slug.as_str()) else {
                continue;
            };
            let matched = links.links.iter().any(|link| match link.kind {
                crate::links::LinkKind::Commit => commits.iter().any(|sha| {
                    let tail = link.url.rsplit('/').next().unwrap_or("");
                    !tail.is_empty()
                        && (tail == *sha
                            || (tail.len() >= 7 && sha.starts_with(tail))
                            || (sha.len() >= 7 && tail.starts_with(*sha)))
                }),
                crate::links::LinkKind::Branch => opening
                    .branches
                    .iter()
                    .any(|branch| branch_link_matches(&link.url, branch)),
                crate::links::LinkKind::PullRequest => false,
            });
            if matched {
                push_unique_change(&mut out, slug);
            }
        }
    }
    out
}

fn branch_link_matches(link_url: &str, branch: &str) -> bool {
    let clean = link_url
        .split(['?', '#'])
        .next()
        .unwrap_or(link_url)
        .trim_end_matches('/');
    let Some((repo_prefix, link_branch)) = clean
        .split_once("/tree/")
        .or_else(|| clean.split_once("/src/branch/"))
    else {
        return false;
    };
    if link_branch.is_empty() {
        return false;
    }
    if let Some((expected_repo, expected_branch)) = branch.split_once(':') {
        !expected_branch.is_empty()
            && link_branch == expected_branch
            && repo_prefix.ends_with(&format!("/{expected_repo}"))
    } else {
        link_branch == branch
    }
}

fn read_workflow_events(repo: &Path) -> Result<Vec<WorkflowEvent>, CliError> {
    let ledger_root = repo.join(paths::LEDGER_DIR);
    if !ledger_root.is_dir() {
        return Ok(Vec::new());
    }
    let tier = GitTier::new(ledger_root);
    let read = tier
        .read(&TierQuery::kind(RecordKind::WorkflowEvent))
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    read.records
        .iter()
        .map(|raw| {
            serde_json::from_value::<WorkflowEvent>(raw.0.clone()).map_err(|e| {
                crate::read_cause::repo_error(format!("malformed workflow_event record: {e}"))
            })
        })
        .collect()
}

/// Structural thresholds for detecting new-feature work disguised as `work_kind: fix`.
/// Strictly structural (new non-test source files + added non-test lines, or unshipped linked subject) — never prose word matching.
const FIX_GUARD_MIN_NEW_FILES: usize = 3;
const FIX_GUARD_MIN_NEW_LINES: usize = 200;

fn is_non_test_source_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !(lower.starts_with(".canon/")
        || lower.ends_with(".md")
        || lower.ends_with(".txt")
        || lower.ends_with(".lock")
        || lower.ends_with(".json")
        || lower.contains("/tests/")
        || lower.starts_with("tests/")
        || lower.contains("__tests__")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_test.go"))
}

/// Checks purely structural signals that a `fix` work introduced a new feature without a started workflow.
/// Returns `Some(reason)` when the structural guard trips, or `None` for normal fixes.
fn structural_fix_feature_signal(
    place: &Place,
    results: &[WorkResult],
    candidates: &[ChangeId],
) -> Option<String> {
    // Signal 1: linked change belongs to a subject that has never been `shipped` or `adopted`
    // (still in `proposed`, `specced`, `building`, or `verifying`).
    let ledger = place.repo.join(paths::LEDGER_DIR);
    if !candidates.is_empty() && ledger.is_dir() {
        let snapshot = canon_store::snapshot::Snapshot::new(&ledger);
        let mut change_subjects: std::collections::HashMap<
            String,
            std::collections::BTreeSet<String>,
        > = std::collections::HashMap::new();
        if let Ok(read) = snapshot.ledger(RecordKind::Change) {
            for raw in &read.records {
                let Some(cid) = raw.0.get("change_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some(sids) = raw.0.get("subject_ids").and_then(|v| v.as_array()) {
                    for sid in sids.iter().filter_map(|v| v.as_str()) {
                        change_subjects
                            .entry(cid.to_string())
                            .or_default()
                            .insert(sid.to_string());
                    }
                }
                if let Some(sid) = raw.0.get("subject_id").and_then(|v| v.as_str()) {
                    change_subjects
                        .entry(cid.to_string())
                        .or_default()
                        .insert(sid.to_string());
                }
            }
        }
        let mut subject_states: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        if let Ok(read) = snapshot.ledger(RecordKind::Subject) {
            for raw in &read.records {
                let Some(sid) = raw.0.get("subject_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some(st) = raw.0.get("status").and_then(|v| v.as_str()) {
                    subject_states
                        .entry(sid.to_string())
                        .or_default()
                        .push(st.to_string());
                }
                if let Some(cids) = raw.0.get("change_ids").and_then(|v| v.as_array()) {
                    for cid in cids.iter().filter_map(|v| v.as_str()) {
                        change_subjects
                            .entry(cid.to_string())
                            .or_default()
                            .insert(sid.to_string());
                    }
                }
            }
        }
        for cid in candidates {
            if let Some(sids) = change_subjects.get(cid.as_str()) {
                for sid in sids {
                    if let Some(states) = subject_states.get(sid) {
                        let ever_shipped = states
                            .iter()
                            .any(|s| matches!(s.as_str(), "shipped" | "adopted"));
                        let pre_ship = states.iter().any(|s| {
                            matches!(
                                s.as_str(),
                                "proposed" | "specced" | "building" | "verifying"
                            )
                        });
                        if !ever_shipped && pre_ship {
                            let latest = states.last().map_or("unshipped", String::as_str);
                            return Some(format!(
                                "linked change `{}` targets subject `{sid}` which is still `{latest}` (never shipped); new-feature work cannot bypass `workflows.required` as `work_kind: fix`",
                                cid.as_str()
                            ));
                        }
                    }
                }
            }
        }
    }

    // Signal 2: delivered commit(s) add >= 3 brand-new non-test source files AND >= 200 added lines.
    if place.is_without_code() {
        return None;
    }
    let mut new_files: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut new_lines: usize = 0;
    for result in results {
        let ResultPlace::Commit(sha) = &result.is else {
            continue;
        };
        let Ok(out) = canon_store::git::GitCall::new(&place.repo)
            .args([
                "diff-tree",
                "--root",
                "-m",
                "--first-parent",
                "--no-commit-id",
                "-r",
                "--numstat",
                "--diff-filter=A",
                sha,
            ])
            .run()
        else {
            continue;
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let mut cols = line.split('\t');
            let (Some(added_str), Some(_deleted_str), Some(path)) =
                (cols.next(), cols.next(), cols.next())
            else {
                continue;
            };
            if !is_non_test_source_path(path) {
                continue;
            }
            if let Ok(added) = added_str.parse::<usize>()
                && new_files.insert(path.to_string())
            {
                new_lines = new_lines.saturating_add(added);
            }
        }
    }
    if new_files.len() >= FIX_GUARD_MIN_NEW_FILES && new_lines >= FIX_GUARD_MIN_NEW_LINES {
        return Some(format!(
            "delivered commit(s) add {} new non-test source file(s) (+{new_lines} lines), exceeding structural `fix` scope (>= {FIX_GUARD_MIN_NEW_FILES} new files and >= {FIX_GUARD_MIN_NEW_LINES} added lines) without a started workflow",
            new_files.len()
        ));
    }
    None
}

/// Checks whether any change in `candidates` has a started workflow in `repo`, refusing illegal skips of non-skippable steps.
fn check_repo_changes_started(
    repo: &Path,
    is_local: bool,
    candidates: &[ChangeId],
) -> Result<bool, CliError> {
    if candidates.is_empty() {
        return Ok(false);
    }
    let events = read_workflow_events(repo)?;
    let mut defs: Option<Option<crate::workflow::define::Definitions>> = None;
    let mut any_started = false;

    for change_id in candidates {
        let change_events: Vec<WorkflowEvent> = events
            .iter()
            .filter(|e| e.change_id == *change_id)
            .cloned()
            .collect();
        if change_events.is_empty() {
            continue;
        }
        if defs.is_none() {
            defs = Some(if is_local {
                Some(crate::workflow::define::Definitions::load(repo)?)
            } else {
                crate::workflow::define::Definitions::load(repo).ok()
            });
        }
        if let Some(Some(loaded)) = defs.as_ref() {
            let level = loaded
                .scale
                .as_ref()
                .and_then(|s| s.def.as_ref())
                .and_then(|scale| crate::workflow::progress::judged_level(&change_events, scale));
            let retirements = crate::workflow::progress::retirements(&change_events);
            let closures = crate::workflow::progress::closures(&change_events);
            let mut workflows: Vec<&str> = change_events
                .iter()
                .filter_map(|e| e.workflow.as_deref())
                .collect();
            workflows.sort_unstable();
            workflows.dedup();
            for wf in workflows {
                if retirements.contains_key(wf) || closures.contains_key(wf) {
                    continue;
                }
                let Some(effective) = loaded.effective.get(wf) else {
                    continue;
                };
                let selection = crate::workflow::progress::selected(effective, level);
                for settled in crate::workflow::progress::settling(effective, &change_events) {
                    if settled.event.event == WorkflowEventKind::Skip
                        && selection.contains(&settled.step.id)
                        && !settled.step.skippable
                        && settled.step.not_needed_when.is_none()
                    {
                        return Err(at(
                            refused(
                                "WORKFLOW_STEP_CONFLICT",
                                format!(
                                    "change `{}` skipped non-skippable step `{}` in `{}`",
                                    change_id.as_str(),
                                    settled.step.id,
                                    effective.workflow
                                ),
                            )
                            .reason("WORKFLOW_STEP_NOT_SKIPPABLE"),
                            "/change",
                        )
                        .hint(atip::Hint::text(
                            "complete the required step with `canon workflows done` before closing the work",
                        )));
                    }
                }
            }
        }
        let started = crate::workflow::waivers::counted(&change_events).any(|e| {
            matches!(e.event, WorkflowEventKind::Judge | WorkflowEventKind::Done)
                || crate::workflow::waivers::waived_trigger(e).is_some()
        });
        if started {
            any_started = true;
        }
    }
    Ok(any_started)
}

/// Other covered repositories referenced by a work's `for_repositories`, targets, or delivered PRs/commits.
fn referenced_repos(place: &Place, opening: &WorkOpening, results: &[WorkResult]) -> Vec<String> {
    let mut repos = Vec::new();
    let mut push = |name: &str| {
        if !name.is_empty()
            && !name.eq_ignore_ascii_case("none")
            && !name.eq_ignore_ascii_case(&place.here)
            && is_repository(name)
            && !repos
                .iter()
                .any(|seen: &String| seen.eq_ignore_ascii_case(name))
        {
            repos.push(name.to_string());
        }
    };
    for result in results {
        match &result.is {
            ResultPlace::Reference(value) | ResultPlace::Decision(value) => {
                if let Some(item) = ItemRef::issue(value) {
                    push(&item.repository);
                } else if is_qualified_commit(value)
                    && let Some((repo, _)) = value.split_once('@')
                {
                    push(repo);
                }
            }
            _ => {}
        }
    }
    if let Some(for_repos) = opening.for_repositories.as_deref() {
        for repo in for_repos {
            push(repo);
        }
    }
    for target in &opening.targets {
        let parsed = ItemRef::parse(target, &place.here);
        if !parsed.repository.is_empty() {
            push(&parsed.repository);
        }
    }
    repos
}

/// Enforces that qualifying works (`build`, or `documentation` targeting `design#`) have a started workflow
/// when `canon.yaml` sets `workflows.required: true` (0.77.1), plus structural `fix`-vs-new-feature guard (0.79).
///
/// Supports cross-repo workflow verification via `--change <owner>/<repo>:<slug>` and automatic target-repo
/// resolution when closing works in a records-only hub repository (`without_code`) (0.83).
///
/// Returns `Ok(None)` when allowed normally, `Ok(Some(warning))` when the work was opened before
/// `workflows.works_since` and closes with `workflow_unstarted: true` recorded, or `Err` when refused.
fn check_workflow_started(
    place: &Place,
    found: &Found,
    opening: &WorkOpening,
    results: &[WorkResult],
    args: &WorkCloseArgs,
) -> Result<Option<String>, CliError> {
    let config = crate::workflow::define::config(&place.repo)?;
    if !config.required {
        return Ok(None);
    }
    if let Some(cref) = args.change.as_ref()
        && let Some(target_repo) = cref.repo.as_deref()
    {
        let Some(target_path) = place.repo_path(target_repo) else {
            return Err(at(
                refused(
                    "WORKFLOW_REQUIRED",
                    format!(
                        "work {} names `{}` in repository `{target_repo}`, which is not readable or not covered by this server",
                        found.id,
                        cref.display()
                    ),
                ),
                "/change",
            )
            .hint(atip::Hint::text(
                "pass `--change <owner>/<repo>:<slug>` for a readable covered repository, or run `canon works close` inside the target repository",
            )));
        };
        if check_repo_changes_started(
            target_path,
            target_path == place.repo,
            std::slice::from_ref(&cref.change),
        )? {
            return Ok(None);
        }
        let reason = format!(
            "work {} (`{}`) names change `{}` with no started workflow (`canon.yaml` sets `workflows.required: true`)",
            found.id,
            opening.work_kind.as_str(),
            cref.display()
        );
        if let Some(since) = config.works_since
            && found.work.opened_at().is_some_and(|opened| opened < since)
        {
            return Ok(Some(format!(
                "{reason}; work was opened before `workflows.works_since` ({}), so closing proceeds and records `workflow_unstarted: true`",
                since.to_rfc3339()
            )));
        }
        return Err(at(refused("WORKFLOW_REQUIRED", reason), "/change").hint(atip::Hint::text(
            "start a workflow for this change (`canon workflows judge <slug> ...`, `canon workflows done <slug> ...`) in the target repository before closing the work",
        )));
    }

    let explicit_local = args.change.as_ref().map(|c| &c.change);
    let candidates = candidate_changes(&place.repo, opening, results, explicit_local);
    let fix_signal = if opening.work_kind == WorkKind::Fix && args.change.is_none() {
        structural_fix_feature_signal(place, results, &candidates)
    } else {
        None
    };
    if !needs_workflow(opening) && args.change.is_none() && fix_signal.is_none() {
        return Ok(None);
    }
    if check_repo_changes_started(&place.repo, true, &candidates)? {
        return Ok(None);
    }
    if place.is_without_code() {
        for repo_name in referenced_repos(place, opening, results) {
            if let Some(target_path) = place.repo_path(&repo_name) {
                let target_candidates =
                    candidate_changes(target_path, opening, results, explicit_local);
                if check_repo_changes_started(target_path, false, &target_candidates)? {
                    return Ok(None);
                }
            }
        }
    }

    let reason = if let Some(signal) = fix_signal {
        format!("work {} (`fix`): {signal}", found.id)
    } else if candidates.is_empty() {
        format!(
            "work {} (`{}`) has no linked change with a started workflow (`canon.yaml` sets `workflows.required: true`)",
            found.id,
            opening.work_kind.as_str()
        )
    } else {
        let names = candidates
            .iter()
            .map(|c| format!("`{}`", c.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "work {} (`{}`) names change(s) {names} with no started workflow (`canon.yaml` sets `workflows.required: true`)",
            found.id,
            opening.work_kind.as_str()
        )
    };
    if let Some(since) = config.works_since
        && found.work.opened_at().is_some_and(|opened| opened < since)
    {
        return Ok(Some(format!(
            "{reason}; work was opened before `workflows.works_since` ({}), so closing proceeds and records `workflow_unstarted: true`",
            since.to_rfc3339()
        )));
    }
    Err(at(refused("WORKFLOW_REQUIRED", reason), "/change").hint(atip::Hint::text(
        "start a workflow for this work (`canon changes create <slug>`, `canon workflows judge <slug> ...`, `canon workflows done <slug> ...`) and pass `--change <slug>` (or `--change <owner>/<repo>:<slug>`), or link the delivered pull request with `canon changes link <slug> --url <pr>`",
    )))
}

fn close(args: &WorkCloseArgs) -> Result<(WorkCloseReport, bool), CliError> {
    let repo = resolve_repo_root(&args.repo);
    let given = args
        .rows
        .as_deref()
        .map(|file| lines::states(&repo, file).map(|states| (file, states)))
        .transpose()?;
    let wait_split_status = args.wait_split_status.map(WaitSplitStatus::from);
    let attribution_method = args.attribution_method.map(AttributionMethod::from);
    let variance_reason = args.variance_reason.map(VarianceReason::from);
    let mut asked = serde_json::json!({
        "call": "works close", "work": args.work, "delivered": args.delivered, "passed": args.passed,
        "rows": given.as_ref().map(|(_, states)| states), "rev": args.rev, "current": args.current, "number": args.number,
        "whatChanged": args.what_changed, "verifiedAt": args.verified_at,
        "observationSurface": args.observation_surface.map(|s| canon_model::work_event::ObservationSurface::from(s).as_str()),
        "basisRev": args.basis_rev, "verifyCommand": args.verify_command, "verifyExitCode": args.verify_exit_code,
        "verifyOutput": args.verify_output, "runVerify": args.run_verify,
        "nonConvergence": args.non_convergence, "attempts": args.attempts, "escalatedTo": args.escalated_to,
        "requested": args.requested, "unmet": args.unmet,
        "noChangeReason": args.no_change_reason, "closingReport": args.closing_report,
    });
    if let Some(v) = args.actual_active_min {
        asked["actualActiveMin"] = v.into();
    }
    if let Some(v) = args.actual_subagent_min {
        asked["actualSubagentMin"] = v.into();
    }
    if let Some(v) = args.actual_wait_min {
        asked["actualWaitMin"] = v.into();
    }
    if let Some(v) = args.machine_wait_min {
        asked["machineWaitMin"] = v.into();
    }
    if let Some(v) = args.blocked_wait_min {
        asked["blockedWaitMin"] = v.into();
    }
    if let Some(v) = wait_split_status {
        asked["waitSplitStatus"] = v.as_str().into();
    }
    if let Some(v) = args.tokens_in {
        asked["tokensIn"] = v.into();
    }
    if let Some(v) = args.tokens_total {
        asked["tokensTotal"] = v.into();
    }
    if let Some(v) = attribution_method {
        asked["attributionMethod"] = v.as_str().into();
    }
    if let Some(v) = variance_reason {
        asked["varianceReason"] = v.as_str().into();
    }
    if let Some(change) = &args.change {
        asked["change"] = change.display().into();
    }
    if let Some(receipt) = &args.receipt {
        asked["receipt"] = receipt.to_string_lossy().as_ref().into();
    }
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/work", args.work.as_deref()),
        asked,
    )?;
    let mut workflow_warning: Option<String> = None;
    let (events, new) = call.record(|call| {
        let Call { place, found, .. } = call;
        open_state::require_open(found)?;
        let held = own::require(place, found, &call.caller, args.number)?;
        described::require_described(found)?;
        let Some((_, opening)) = found.work.opening() else {
            return Err(refused(
                "WORK_RECORD_CONFLICT",
                format!(
                    "the opening of the work {} does not read, so nobody can say what it delivers",
                    found.id
                ),
            )
            .hint(atip::Hint::text(
                "`canon records missing` and the history of `.canon/ledger` show what became of its record",
            )));
        };
        if opening
            .for_repositories
            .as_deref()
            .is_some_and(|repos| repos.iter().any(|repo| repo.eq_ignore_ascii_case("none")))
        {
            return Err(at(
                refused(
                    "INPUT_INVALID",
                    format!(
                        "work {} lists literal `none` in `for_repositories`; replace it with a real repository or leave it empty",
                        found.id
                    ),
                ),
                "/forRepository",
            )
            .hint(atip::Hint::text(
                "use `<owner/name>` for repository-scoped works or omit literal `none` from `for_repositories`",
            )));
        }
        let results = results(place, found, opening, args)?;
        workflow_warning = check_workflow_started(place, found, opening, &results, args)?;
        let close_receipt = super::stage_receipt::validate_close_receipt(
            place,
            found,
            opening,
            args.receipt.as_deref(),
        )?;
        let rows = match given {
            Some((file, states)) => {
                lines::of_list(&opening.list, &states, file)?;
                states
            }
            None if opening.list.is_empty() => Vec::new(),
            None => view::states(
                &opening.list,
                view::last_draft(place, found)?.as_ref(),
                view::last_brief(found).as_ref(),
            ),
        };
        require_states(&opening.list, &rows)?;
        let as_of = if opening.list.is_empty() {
            None
        } else {
            let Ok(commit) = crate::git_rev::resolve_rev(&place.repo, &args.rev) else {
                return Err(invalid(
                    "/rev",
                    format!("`{}` names no commit the list could be true for", args.rev),
                    "name a commit of this repository with `--rev`",
                ));
            };
            Some(AsOf {
                commit,
                at: Utc::now(),
            })
        };
        let declared_scope: Option<Vec<String>> = args.change.as_ref().and_then(|cref| {
            let brief_repo = cref
                .repo
                .as_deref()
                .and_then(|r| place.repo_path(r))
                .unwrap_or(&place.repo);
            let brief_path = crate::brief::canon_brief(brief_repo, &cref.change)?;
            let text = canon_store::eio::read_to_string(&brief_path).ok()?;
            let paths = canon_ingest::brief::parse(&text)
                .frontmatter
                .map_or_default(|fm| fm.touched_paths);
            (!paths.is_empty()).then_some(paths)
        });
        let narrative = super::closing_report::build_closing_narrative(
            place,
            found,
            args,
            Some(call.caller.session.as_str()),
            declared_scope.as_deref(),
        )?;
        let closing = WorkClosing {
            results,
            rows,
            as_of,
            current: args.current,
            requested: narrative.requested,
            changed: narrative.changed,
            unmet: narrative.unmet,
            no_change_reason: narrative.no_change_reason,
            closing_rev: narrative.closing_rev,
            diff_hygiene: narrative.diff_hygiene,
            non_convergence: narrative.non_convergence,
            actual_active_min: args.actual_active_min,
            actual_subagent_min: args.actual_subagent_min,
            actual_wait_min: args.actual_wait_min,
            machine_wait_min: args.machine_wait_min,
            blocked_wait_min: args.blocked_wait_min,
            wait_split_status,
            tokens_in: args.tokens_in,
            tokens_total: args.tokens_total,
            attribution_method,
            variance_reason,
            workflow_unstarted: workflow_warning.as_ref().map(|_| true),
            close_receipt,
        };
        let mut contents = vec![WorkContent::Close(Box::new(closing))];
        // Atomically auto-settle every standing Block event held by this work in the same write vector.
        for (block_event_id, _) in standing_blocks(found) {
            contents.push(WorkContent::Settle(WorkSettlement {
                of: block_event_id,
                reference: None,
                note: Some("auto-settled on work close".to_string()),
            }));
        }
        Ok((Some(held.number), contents))
    })?;
    let found = &call.found;
    let closed = events.first().and_then(|event| match &event.content {
        WorkContent::Close(closing) => Some((event, closing.as_ref())),
        _ => None,
    });
    let Some((event, closing)) = closed else {
        return Err(failed("INTERNAL", "the call recorded no closing"));
    };
    if let Some(warning) = workflow_warning {
        crate::json_out::warn_at("WORKFLOW_REQUIRED", Some("/change"), warning);
    } else if closing.workflow_unstarted == Some(true) {
        crate::json_out::warn_at(
            "WORKFLOW_REQUIRED",
            Some("/change"),
            format!(
                "work {} closed without a started workflow (opened before `workflows.works_since`, `workflow_unstarted: true`)",
                found.id
            ),
        );
    }
    let settled_ids: Vec<WorkEventId> = events
        .iter()
        .filter_map(|ev| match &ev.content {
            WorkContent::Settle(settlement) => Some(settlement.of),
            _ => None,
        })
        .collect();
    let mut newly_ready_works = Vec::new();
    if !settled_ids.is_empty() {
        let blocked_targets = standing_blocked_targets_excluding(
            &call.place,
            Some((found.repository.as_str(), found.id.as_str())),
        )?;
        let mut seen = Vec::new();
        for ev in &found.work.events {
            if !settled_ids.contains(&ev.event_id) {
                continue;
            }
            let WorkContent::Block(stop) = &ev.content else {
                continue;
            };
            if let Some(dependent) = find::anywhere(&call.place, &stop.what)? {
                let key = (dependent.repository.clone(), dependent.id.clone());
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                if is_work_ready(&dependent, &blocked_targets) {
                    let display = if dependent.repository == call.place.here {
                        dependent.id
                    } else {
                        format!("{}:{}", dependent.repository, dependent.id)
                    };
                    newly_ready_works.push(display);
                }
            }
        }
    }
    let opening = found.work.opening().map(|(_, opening)| opening);
    Ok((
        WorkCloseReport {
            id: found.id.clone(),
            event: event.event_id.to_string(),
            results: closing.results.iter().map(view::result).collect(),
            about: opening
                .map_or_default(|opening| view::about(&opening.targets, &found.repository)),
            rows: view::count(view::list(found), &closing.rows),
            current: closing.current,
            newly_ready_works,
            workflow_unstarted: closing.workflow_unstarted,
        },
        new,
    ))
}

pub(crate) fn run(args: &WorkCloseArgs) -> u8 {
    act::emit("canon works close", args.json, close(args), |report| {
        crate::say!(false, "closed {}: {}", report.id, report.results.join("; "));
        if report.workflow_unstarted == Some(true) {
            crate::say!(
                false,
                "warning: closed without a started workflow (opened before workflows.works_since)"
            );
        }
        if let Some(rows) = &report.rows {
            let mut extra = String::new();
            if rows.deferred > 0 {
                extra.push_str(&format!(", {} deferred", rows.deferred));
            }
            if rows.dropped > 0 {
                extra.push_str(&format!(", {} dropped", rows.dropped));
            }
            crate::say!(
                false,
                "rows: {} of {} done, {} not applicable{extra}, {} open",
                rows.done,
                rows.all,
                rows.not_applicable,
                rows.open
            );
        }
        if !report.newly_ready_works.is_empty() {
            crate::say!(
                false,
                "newly ready: {}",
                report.newly_ready_works.join(", ")
            );
        }
    })
}
