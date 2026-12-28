//! `canon evidence add --artifact/--report` (experimental evidence
//! binding): bind an attestation to files the team's own runner or agent
//! already produced.
//!
//! Canon never runs a test — it cannot, across every language and every
//! agent-driven QA tool a team uses. It READS what those tools wrote:
//!
//! - `--artifact <path>` (repeatable): any file — a trace, a screenshot
//!   archive, an agent QA log, a review document — bound by sha256.
//! - `--report <junit|cucumber|swift-testing>:<path>` (repeatable): a
//!   machine-readable test report. Canon parses it, finds the case for
//!   this evidence's scenario, and records the case and its outcome
//!   alongside the digest. `swift-testing` is Swift Testing's JSON-lines
//!   event stream (`swift test --experimental-event-stream-output`,
//!   0.18 D1): a test's display name is its case name, else its
//!   function name, and its outcome comes from its events (a failing
//!   issue fails it, `testSkipped` skips it, a test that started and
//!   ended without one passed, one that never ended failed).
//!
//! # Finding the cases
//! A case is bound when it is the scenario's OWN case: its leading
//! scenario id — the first scenario-id-shaped token
//! (`<area>.<surface>.<nn>`) in its full name, read as the runner
//! writes it: classname (a JUnit describe path) first, then name;
//! dotted (`cart.add.04`) or with dots and hyphens as underscores
//! (`cart_add_04`, the form a test function can carry) — equals the
//! scenario id. Dotted ids right after the leading one, with only spaces
//! and commas between (`cart.add.04, cart.add.05: …`), are its own too:
//! one test can prove several scenarios. A Cucumber tag equal to the
//! scenario id also binds. A case that only MENTIONS another id after
//! its own (`game.session.04: restarting as in game.session.01`) is
//! never bound to the mentioned one. PLUS every case named by a
//! `--report-case <name>` (repeatable; the case whose name equals it,
//! or ends with `::<name>`, so a Rust test is named by its function).
//! Each bound case is its own attachment, carrying that case's name and
//! outcome — a Scenario Outline's examples, or three tests for one
//! scenario, are all recorded, never folded into one. Naming a case
//! cannot hide another: the scenario's own cases are bound whether or
//! not `--report-case` is given. No match at all refuses, and so does a
//! `--report-case` that names no case: a binding that names nothing is
//! not a binding.
//!
//! # One report, many records (0.18 D1)
//! With no `--scenario`, a task's evidence binds EVERY case in the
//! report ([`BindRequest::all_cases`]), so a faithful verdict needs all
//! of them to pass. `evidence add-all` ([`read_batch`], [`BatchReports::bind`]) binds the
//! report once and splits it by owner: each indexed scenario that owns
//! a case (the rule above) gets its own record, with its own cases and
//! a verdict from them. A case whose id is not indexed is named and
//! skipped. Every record pins the same report blob.
//!
//! # Attachments by test (0.24 D4, #83)
//! A report says which file belongs to which test, so a record binds the
//! files of ITS cases and no other: a JUnit `<testcase>`'s `<system-out>`
//! lines `[[ATTACHMENT|<path>]]` (Playwright's reporter; the path is
//! relative to the report's directory, an absolute one must lie inside
//! the repository) and a Cucumber step's `embeddings` (base64 bytes,
//! stored by digest under a name derived from the report, the case and
//! the embedding's index). Such a file that is missing, escapes the
//! repository or exceeds the size limit refuses the bind, naming the
//! case and the path. A bare `--artifact` is bound to the record of a
//! single scenario; the batch refuses it (it would bind to every
//! record) and takes `--artifact <scenario-id>=<path>` instead
//! ([`parse_artifact`]).
//!
//! # Storing the bytes (0.14 D4)
//! [`bind`] only reads. It returns each bound file's resolved path and
//! digest alongside the attachments, and `canon evidence add` copies the
//! bytes into the artifact store (`canon_gate::artifact_store`) after
//! every refusal has passed, just before the record is staged. A file
//! larger than the size limit is refused here (exit 2), naming the
//! override flag. A JUnit report is stored [`without_hostname`], and its
//! digest is of that copy.
//!
//! # Refusals
//! A file outside the repository, an unreadable or unparseable report,
//! a file over the size limit, or no matching case is a usage error
//! (exit 2). A `faithful` verdict backed by a report in which ANY bound
//! case failed or was skipped is refused (exit 1): the report
//! contradicts the claim.

use std::io::Read;
mod batch;
mod case_match;
mod report_files;
mod report_formats;
mod store;
mod test_files;

pub use batch::{
    derived_verdict, read_batch, BatchBound, BatchReports, BatchRequest, ScenarioBinding,
};
use canon_model::{EvidenceAttachment, EvidenceVerdict, ReportFormat, ReportOutcome};
use case_match::names_case;
pub use case_match::{match_cases, CaseMatchError};
use report_files::{
    bind_case_files, check_external_basename_collision, open_in_repo, read_report, say_named_copy,
};
use report_formats::without_hostname;
pub use report_formats::{parse_cucumber, parse_junit, parse_swift_testing, ReportParseError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub use store::{require_store, store_files, store_files_held, stored_line, Attached, HeldStore};
use test_files::committed_test_file;

/// Why binding refused, graded to the `canon evidence add` exit code.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    /// The invocation is wrong (missing file, bad format, no case): 2.
    /// Every refusal says how to get unstuck (`hint`) and, when one flag
    /// caused it, which (`field`). `source` is the underlying failure, when
    /// there is one; the message already says what it said.
    #[error("{message}")]
    Usage {
        message: String,
        hint: String,
        field: Option<&'static str>,
        /// Which condition the refusal is: a value that is wrong, a file that is not there, or one canon may not read.
        kind: BindKind,
        #[source]
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    },
    /// The report contradicts the verdict: 1.
    #[error("{0}")]
    Contradiction(String),
}

/// The condition of a refused binding (spec 7.2.2): the file is not what the binding needs (`INVALID`), is not there
/// (`NOT_FOUND`), is outside the repository or unreadable by this user (`DENIED`), or the system failed the read in a way a repeat can
/// pass (`UNAVAILABLE`, the one retryable condition).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindKind {
    Invalid,
    NotFound,
    Denied,
    Unavailable,
}

impl BindKind {
    /// What a failed file operation says about the file: missing, not permitted, failed for a repeat to pass, or in a form that cannot
    /// be used (a directory where a file belongs, and the like).
    fn of_io(error: &std::io::Error) -> Self {
        use crate::read_cause::{of_io, Cause};
        match of_io(error) {
            Cause::NotFound => BindKind::NotFound,
            Cause::Denied => BindKind::Denied,
            Cause::Unavailable => BindKind::Unavailable,
            Cause::WrongPath | Cause::Other => BindKind::Invalid,
        }
    }
}

impl BindError {
    fn usage(message: impl Into<String>, hint: impl Into<String>) -> Self {
        BindError::Usage {
            message: message.into(),
            hint: hint.into(),
            field: None,
            kind: BindKind::Invalid,
            source: None,
        }
    }

    /// A refusal whose condition is what the failed file operation `error` says.
    fn io(message: impl Into<String>, hint: impl Into<String>, error: &std::io::Error) -> Self {
        BindError::Usage {
            message: message.into(),
            hint: hint.into(),
            field: None,
            kind: BindKind::of_io(error),
            source: None,
        }
    }

    /// A file canon may not bind because it lies outside the repository.
    fn denied(message: impl Into<String>, hint: impl Into<String>) -> Self {
        BindError::Usage {
            message: message.into(),
            hint: hint.into(),
            field: None,
            kind: BindKind::Denied,
            source: None,
        }
    }

    pub fn kind(&self) -> BindKind {
        match self {
            BindError::Usage { kind, .. } => *kind,
            BindError::Contradiction(_) => BindKind::Invalid,
        }
    }

    /// Records the failure behind a usage refusal.
    fn caused_by(self, cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        match self {
            BindError::Usage {
                message,
                hint,
                field,
                kind,
                ..
            } => BindError::Usage {
                message,
                hint,
                field,
                kind,
                source: Some(Box::new(cause)),
            },
            other @ BindError::Contradiction(_) => other,
        }
    }

    /// Names the flag the refused file was given with.
    fn on(self, flag: &'static str) -> Self {
        match self {
            BindError::Usage {
                message,
                hint,
                kind,
                source,
                ..
            } => BindError::Usage {
                message,
                hint,
                field: Some(flag),
                kind,
                source,
            },
            other @ BindError::Contradiction(_) => other,
        }
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            BindError::Usage { .. } => 2,
            BindError::Contradiction(_) => 1,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            BindError::Usage { message, .. } | BindError::Contradiction(message) => message,
        }
    }

    pub fn hint(&self) -> Option<&str> {
        match self {
            BindError::Usage { hint, .. } => Some(hint),
            BindError::Contradiction(_) => None,
        }
    }

    pub fn field(&self) -> Option<&'static str> {
        match self {
            BindError::Usage { field, .. } => *field,
            BindError::Contradiction(_) => None,
        }
    }
}

/// One parsed report case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportCase {
    pub name: String,
    /// JUnit `classname`; Cucumber feature name.
    pub group: String,
    /// Cucumber scenario tags (`@` stripped); empty for JUnit.
    pub tags: Vec<String>,
    pub outcome: ReportOutcome,
    /// The files the report names as this case's own.
    pub attachments: Vec<CaseFile>,
    /// Candidate source test file reported by the runner (JUnit `file`/`classname`, Cucumber `uri`,
    /// Swift Testing `sourceLocation.filePath`), resolved against the repository at bind time.
    pub source_file: Option<String>,
}

/// A file a report says belongs to one case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaseFile {
    /// A JUnit `[[ATTACHMENT|<path>]]` path, as written: relative to the
    /// report's directory.
    Path(String),
    /// A Cucumber embedding, decoded.
    Embedded { mime: String, bytes: Arc<[u8]> },
}

/// `--artifact <path>` or `--artifact <scenario-id>=<path>`: the scenario
/// id scopes the file to that scenario's record. The part before the
/// first `=` is a scope only when it is shaped like a scenario id
/// (`<area>.<surface>.<nn>`), so a path containing `=` stays a path;
/// write `./<id>=<file>` for a file literally named that way.
pub fn parse_artifact(value: &Path) -> (Option<String>, PathBuf) {
    if let Some((id, path)) = value.to_str().and_then(|v| v.split_once('=')) {
        if canon_model::ScenarioId::parse(id).is_ok() {
            return (Some(id.to_string()), PathBuf::from(path));
        }
    }
    (None, value.to_path_buf())
}

/// `--report` was not `<format>:<path>`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReportSpecError {
    /// No `:` between the format and the path.
    #[error("`{0}` is not <junit|cucumber|swift-testing>:<path>")]
    NotFormatAndPath(String),
    /// A format canon has no parser for.
    #[error("`{0}` is not a supported report format (expected junit, cucumber or swift-testing)")]
    UnsupportedFormat(String),
    /// An empty path after the `:`.
    #[error("`{0}` names no file")]
    NoFile(String),
}

/// Parse `--report`'s `<format>:<path>`.
pub fn parse_report_spec(value: &str) -> Result<(ReportFormat, PathBuf), ReportSpecError> {
    let (format, path) = value
        .split_once(':')
        .ok_or_else(|| ReportSpecError::NotFormatAndPath(value.to_string()))?;
    let format = match format {
        "junit" => ReportFormat::Junit,
        "cucumber" => ReportFormat::Cucumber,
        "swift-testing" => ReportFormat::SwiftTesting,
        other => return Err(ReportSpecError::UnsupportedFormat(other.to_string())),
    };
    if path.is_empty() {
        return Err(ReportSpecError::NoFile(value.to_string()));
    }
    Ok((format, PathBuf::from(path)))
}

/// Inputs for [`bind`].
#[derive(Debug)]
pub struct BindRequest<'a> {
    pub repo: &'a Path,
    pub artifacts: &'a [PathBuf],
    pub reports: &'a [(ReportFormat, PathBuf)],
    /// `--report-case`, repeatable: cases bound IN ADDITION to the ones
    /// carrying the scenario id.
    pub report_cases: &'a [String],
    /// Optional explicit source test file inside the repository backing `--report` cases.
    pub test_file: Option<&'a Path>,
    /// The scenario id the default case match looks for.
    pub scenario_id: Option<&'a str>,
    /// Bind every case of every report (0.18 D1): a task's evidence with
    /// no `--scenario` and no `--report-case`.
    pub all_cases: bool,
    /// `--verdict` as claimed (an audit's result counts as a claim). `None`:
    /// with a report bound the verdict is derived from the bound cases
    /// ([`derived_verdict`]), else `faithful`. A claimed `faithful` over a
    /// failed or skipped case is refused.
    pub verdict: Option<EvidenceVerdict>,
    /// The store's size limit for one file, in bytes.
    pub max_bytes: u64,
}

/// One file [`bind`] read: where it is now and the digest recorded for
/// it, so the caller can store exactly those bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundFile {
    pub resolved: PathBuf,
    pub sha256: String,
    /// The bytes of a Cucumber embedding: there is no file, and
    /// `resolved` is only the name the record shows.
    pub embedded: Option<Arc<[u8]>>,
    /// The file is a JUnit report that names its machine: what is stored, and what `sha256` is of, is the file
    /// [`without_hostname`].
    pub strips_hostname: bool,
}

impl BoundFile {
    fn on_disk(resolved: PathBuf, sha256: String) -> Self {
        BoundFile {
            resolved,
            sha256,
            embedded: None,
            strips_hostname: false,
        }
    }

    /// The bytes behind the digest, made anew from the file: the store refuses them when they are not.
    fn reader(&self) -> std::io::Result<Box<dyn Read>> {
        match &self.embedded {
            Some(bytes) => Ok(Box::new(std::io::Cursor::new(Arc::clone(bytes)))),
            None if self.strips_hostname => {
                let report = std::fs::read_to_string(&self.resolved)?;
                let stored = without_hostname(&report).into_owned().into_bytes();
                Ok(Box::new(std::io::Cursor::new(stored)))
            }
            None => Ok(Box::new(std::fs::File::open(&self.resolved)?)),
        }
    }
}

/// What [`bind`] produced: the record's attachments and the files
/// behind them, one entry per distinct digest.
#[derive(Debug)]
pub struct Bound {
    pub attachments: Vec<EvidenceAttachment>,
    pub files: Vec<BoundFile>,
    /// The verdict the record carries: the claimed one, else what the bound
    /// cases show, else `faithful`.
    pub verdict: EvidenceVerdict,
}

impl Bound {
    fn add_file(&mut self, file: BoundFile) {
        add_unique_file(&mut self.files, file);
    }
}

fn add_unique_file(files: &mut Vec<BoundFile>, file: BoundFile) {
    if !files.iter().any(|f| f.sha256 == file.sha256) {
        files.push(file);
    }
}

/// Add an opaque attachment unless the record already binds those bytes.
fn push_unique(attachments: &mut Vec<EvidenceAttachment>, attachment: EvidenceAttachment) {
    if !attachments
        .iter()
        .any(|a| a.format.is_none() && a.sha256 == attachment.sha256)
    {
        attachments.push(attachment);
    }
}

/// Read and hash each opaque `--artifact` file — inside the repository,
/// within the store's size limit — returning its repository-relative
/// path and the file behind it. Writes nothing. `canon reviews scenario
/// --artifact` (0.16 D5) binds through this, so a review's files meet
/// exactly the checks an evidence record's do.
pub fn bind_artifacts(
    repo: &Path,
    artifacts: &[PathBuf],
    max_bytes: u64,
) -> Result<Vec<(String, BoundFile)>, BindError> {
    let repo = canonical_repo(repo)?;
    artifacts
        .iter()
        .map(|path| hash_artifact(&repo, path, max_bytes))
        .collect()
}

fn canonical_repo(repo: &Path) -> Result<PathBuf, BindError> {
    repo.canonicalize().map_err(|e| {
        BindError::io(
            format!("resolve repository root: {e}"),
            crate::served::or(
                "run canon from inside the repository, or pass --repo <root>",
                "whoever runs the server checks its repository",
            ),
            &e,
        )
    })
}

fn hash_artifact(
    repo: &Path,
    path: &Path,
    max_bytes: u64,
) -> Result<(String, BoundFile), BindError> {
    let (relative, resolved, file) =
        open_in_repo(repo, path, max_bytes).map_err(|e| e.on("--artifact"))?;
    let sha256 = canon_gate::artifact_store::sha256_reader(file).map_err(|e| {
        BindError::io(
            format!("read {}: {e}", path.display()),
            crate::served::operators("check the file is readable by this user"),
            &e,
        )
        .on("--artifact")
    })?;
    Ok((relative, BoundFile::on_disk(resolved, sha256)))
}

const FAITHFUL_NEEDS_PASSES: &str = "a faithful verdict needs every bound case to pass (attest the verdict the report shows, or fix the test)";

/// Read, hash, and (for reports) match every requested file. Writes
/// nothing (module doc).
pub fn bind(request: &BindRequest<'_>) -> Result<Bound, BindError> {
    let repo = canonical_repo(request.repo)?;
    let explicit_test_file = match request.test_file {
        Some(path) => {
            if let Some(held) = path
                .to_str()
                .and_then(|written| committed_test_file(&repo, written))
            {
                Some(held)
            } else {
                let (relative, resolved, _) =
                    open_in_repo(&repo, path, u64::MAX).map_err(|e| e.on("--test-file"))?;
                Some((relative, resolved))
            }
        }
        None => None,
    };
    let mut file_cache: std::collections::HashMap<PathBuf, Option<String>> =
        std::collections::HashMap::new();
    let mut bound = Bound {
        attachments: Vec::new(),
        files: Vec::new(),
        verdict: EvidenceVerdict::Faithful,
    };
    let mut outcomes: Vec<ReportOutcome> = Vec::new();

    for path in request.artifacts {
        let (relative, file) = hash_artifact(&repo, path, request.max_bytes)?;
        push_unique(
            &mut bound.attachments,
            EvidenceAttachment {
                path: relative,
                sha256: file.sha256.clone(),
                format: None,
                case: None,
                outcome: None,
                test_file: None,
                test_symbol: None,
            },
        );
        bound.add_file(file);
    }

    let mut named_unmatched: Vec<&str> = request.report_cases.iter().map(String::as_str).collect();
    let mut seen_external = std::collections::BTreeMap::new();
    for (format, path) in request.reports {
        let report = read_report(&repo, *format, path, request.max_bytes)?;
        check_external_basename_collision(&mut seen_external, &report)?;
        let matched: Vec<&ReportCase> = if request.all_cases {
            report.cases.iter().collect()
        } else {
            match_cases(&report.cases, request.report_cases, request.scenario_id)
                .map_err(|e| {
                    BindError::usage(format!("{}: {e}", path.display()), "name the cases to bind with --report-case <name>, or start each test name with the scenario id so it is picked up by default")
                        .on("--report-case")
                })?
        };
        named_unmatched.retain(|name| !matched.iter().any(|c| names_case(c, name)));
        if request.verdict == Some(EvidenceVerdict::Faithful) {
            if let Some(contradiction) = report.contradiction(&matched) {
                return Err(BindError::Contradiction(format!(
                    "{contradiction}; {FAITHFUL_NEEDS_PASSES}"
                )));
            }
        }
        outcomes.extend(matched.iter().map(|case| case.outcome));
        say_named_copy(&report, bound.files.iter());
        bound.add_file(report.file());
        bound.attachments.extend(matched.iter().map(|case| {
            report.attachment(
                case,
                &repo,
                explicit_test_file.as_ref(),
                request.scenario_id,
                &mut file_cache,
            )
        }));
        for file in bind_case_files(
            &report,
            &repo,
            &matched,
            request.max_bytes,
            &mut bound.attachments,
        )? {
            bound.add_file(file);
        }
    }
    if let Some(name) = named_unmatched.first() {
        return Err(BindError::usage(
            format!("--report-case `{name}` names no case in any --report; a binding that names nothing is not a binding"),
            "copy a case name from the report (the suffix after `::` is enough), or drop --report-case to bind the cases carrying the scenario id",
        )
        .on("--report-case"));
    }
    bound.verdict = request.verdict.unwrap_or_else(|| derived_verdict(outcomes));
    Ok(bound)
}

fn format_name(format: ReportFormat) -> &'static str {
    match format {
        ReportFormat::Junit => "JUnit XML",
        ReportFormat::Cucumber => "Cucumber JSON",
        ReportFormat::SwiftTesting => "Swift Testing event stream",
    }
}

fn outcome_name(outcome: ReportOutcome) -> &'static str {
    match outcome {
        ReportOutcome::Passed => "passed",
        ReportOutcome::Failed => "failed",
        ReportOutcome::Skipped => "skipped",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;
    use sha2::Sha256;
    use tempfile::TempDir;

    /// atip.codestored.11: a file the system fails to read in a way a repeat can pass is the `UNAVAILABLE` condition of a binding, whichever
    /// file operation failed; the other causes keep their conditions.
    #[test]
    fn atip_codestored_11_a_binding_the_system_fails_to_read_is_unavailable() {
        let eio = std::io::Error::from_raw_os_error(5);
        assert_eq!(BindKind::of_io(&eio), BindKind::Unavailable);
        assert_eq!(
            BindKind::of_io(&std::io::Error::from(std::io::ErrorKind::TimedOut)),
            BindKind::Unavailable
        );
        assert_eq!(
            BindKind::of_io(&std::io::Error::from_raw_os_error(13)),
            BindKind::Denied
        );
        assert_eq!(
            BindKind::of_io(&std::io::Error::from(std::io::ErrorKind::NotFound)),
            BindKind::NotFound
        );
        assert_eq!(
            BindKind::of_io(&std::io::Error::from(std::io::ErrorKind::IsADirectory)),
            BindKind::Invalid
        );
        assert_eq!(
            BindError::io("read x", "wait", &eio).kind(),
            BindKind::Unavailable
        );
    }

    #[test]
    fn binding_refusals_are_errors() {
        parse_report_spec("junit").unwrap_err();
        parse_report_spec("tap:a.tap").unwrap_err();
        parse_report_spec("junit:").unwrap_err();
        match_cases(&[], &[], None).unwrap_err();
        match_cases(&[], &["x".to_string()], Some("a.b.01")).unwrap_err();
    }

    pub(crate) const JUNIT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <testsuites>
      <testsuite name="canon-gate">
    <testcase classname="canon-gate" name="spec_coverage::tests::cart_add_04_refuses_out_of_stock"/>
    <testcase classname="cart" name="cart.add.01 adds &amp; counts"></testcase>
    <testcase classname="cart" name="cart.add.010 later"><failure message="boom"/></testcase>
    <testcase classname="cart" name="cart.add.02 flaky"><skipped/></testcase>
    <testcase classname="cart" name="cart.add.03 broken"><system-out>x</system-out><error type="E"/></testcase>
      </testsuite>
    </testsuites>"#;

    pub(crate) fn names(matched: &[&ReportCase]) -> Vec<(String, ReportOutcome)> {
        matched
            .iter()
            .map(|c| (c.name.clone(), c.outcome))
            .collect()
    }

    pub(crate) fn request<'a>(
        repo: &'a Path,
        artifacts: &'a [PathBuf],
        reports: &'a [(ReportFormat, PathBuf)],
        verdict: EvidenceVerdict,
    ) -> BindRequest<'a> {
        BindRequest {
            repo,
            artifacts,
            reports,
            report_cases: &[],
            test_file: None,
            scenario_id: Some("cart.add.01"),
            all_cases: false,
            verdict: Some(verdict),
            max_bytes: 25 * 1024 * 1024,
        }
    }

    #[test]
    fn bind_records_digests_and_refuses_contradictions_and_outside_files() {
        let repo = TempDir::new().unwrap();
        std::fs::write(repo.path().join("trace.zip"), b"trace-bytes").unwrap();
        std::fs::write(repo.path().join("junit.xml"), JUNIT).unwrap();

        let artifacts = vec![repo.path().join("trace.zip")];
        let reports = vec![(ReportFormat::Junit, repo.path().join("junit.xml"))];
        let bound = bind(&request(
            repo.path(),
            &artifacts,
            &reports,
            EvidenceVerdict::Faithful,
        ))
        .unwrap();
        let attached = &bound.attachments;
        assert_eq!(attached[0].path, "trace.zip");
        assert_eq!(
            attached[0].sha256,
            format!("{:x}", Sha256::digest(b"trace-bytes"))
        );
        assert_eq!(attached[1].outcome, Some(ReportOutcome::Passed));
        assert_eq!(
            (
                attached[1].path.as_str(),
                attached[1].format,
                attached[1].case.as_deref()
            ),
            (
                "junit.xml",
                Some(ReportFormat::Junit),
                Some("cart.add.01 adds & counts")
            )
        );
        assert_eq!(
            attached[1].sha256,
            format!("{:x}", Sha256::digest(JUNIT.as_bytes()))
        );
        assert_eq!(
            bound
                .files
                .iter()
                .map(|f| f.sha256.as_str())
                .collect::<Vec<_>>(),
            vec![attached[0].sha256.as_str(), attached[1].sha256.as_str()],
            "every bound file is handed back for the store, once per digest"
        );
        assert!(
            !repo.path().join(".canon").exists(),
            "bind only reads; storing is the caller's step"
        );

        let failing = BindRequest {
            scenario_id: Some("cart.add.03"),
            ..request(repo.path(), &[], &reports, EvidenceVerdict::Faithful)
        };
        assert!(
            matches!(bind(&failing), Err(BindError::Contradiction(_))),
            "a faithful claim over a failed case is refused"
        );
        let explicit = vec!["cart.add.03 broken".to_string()];
        let hidden = BindRequest {
            report_cases: &explicit,
            ..request(repo.path(), &[], &reports, EvidenceVerdict::Faithful)
        };
        assert!(
            matches!(bind(&hidden), Err(BindError::Contradiction(m)) if m.contains("cart.add.03 broken")),
            "a failed case named alongside a passing one refuses faithful"
        );
        let honest = BindRequest {
            scenario_id: Some("cart.add.03"),
            ..request(repo.path(), &[], &reports, EvidenceVerdict::Divergent)
        };
        assert_eq!(
            bind(&honest).unwrap().attachments[0].outcome,
            Some(ReportOutcome::Failed),
            "a divergent verdict may cite the failing case"
        );
        let unknown = vec!["no_such_test".to_string()];
        let nameless = BindRequest {
            report_cases: &unknown,
            ..request(repo.path(), &[], &reports, EvidenceVerdict::Faithful)
        };
        assert!(
            matches!(bind(&nameless), Err(BindError::Usage { message: m, .. }) if m.contains("no_such_test")),
            "a --report-case that names nothing refuses"
        );

        let outside = TempDir::new().unwrap();
        std::fs::write(outside.path().join("x.log"), b"x").unwrap();
        let elsewhere = vec![outside.path().join("x.log")];
        let err = bind(&request(
            repo.path(),
            &elsewhere,
            &[],
            EvidenceVerdict::Faithful,
        ))
        .unwrap_err();
        assert!(
            matches!(
                &err,
                BindError::Usage {
                    field: Some("--artifact"),
                    ..
                }
            ),
            "{err:?}"
        );

        let oversized = BindRequest {
            max_bytes: 4,
            ..request(repo.path(), &artifacts, &[], EvidenceVerdict::Faithful)
        };
        assert!(
            matches!(bind(&oversized), Err(BindError::Usage { message: m, .. }) if m.contains("--max-artifact-mib")),
            "a file over the size limit refuses, naming the override flag"
        );
    }

    #[test]
    fn report_spec_parses_format_and_path() {
        assert_eq!(
            parse_report_spec("junit:target/nextest/junit.xml").unwrap(),
            (
                ReportFormat::Junit,
                PathBuf::from("target/nextest/junit.xml")
            )
        );
        parse_report_spec("tap:out.tap").unwrap_err();
        parse_report_spec("junit:").unwrap_err();
        parse_report_spec("junit.xml").unwrap_err();
        assert_eq!(
            parse_report_spec("swift-testing:.build/events.jsonl").unwrap(),
            (
                ReportFormat::SwiftTesting,
                PathBuf::from(".build/events.jsonl")
            )
        );
    }

    /// evidence.add.84: with `all_cases` every case is bound, so one
    /// failed case refuses a faithful verdict.
    #[test]
    fn evidence_add_84_all_cases_binds_every_case() {
        let repo = TempDir::new().unwrap();
        std::fs::write(repo.path().join("junit.xml"), JUNIT).unwrap();
        let reports = vec![(ReportFormat::Junit, repo.path().join("junit.xml"))];
        let all = BindRequest {
            scenario_id: None,
            all_cases: true,
            ..request(repo.path(), &[], &reports, EvidenceVerdict::Divergent)
        };
        assert_eq!(bind(&all).unwrap().attachments.len(), 5);
        let faithful = BindRequest {
            scenario_id: None,
            all_cases: true,
            ..request(repo.path(), &[], &reports, EvidenceVerdict::Faithful)
        };
        assert!(
            matches!(bind(&faithful), Err(BindError::Contradiction(m)) if m.contains("cart.add.010 later"))
        );
    }

    /// `<id>=<path>` scopes only when the prefix is shaped like a scenario id.
    #[test]
    fn artifact_scope_needs_an_id_shaped_prefix() {
        assert_eq!(
            parse_artifact(Path::new("cart.add.01=shots/a.png")),
            (
                Some("cart.add.01".to_string()),
                PathBuf::from("shots/a.png")
            )
        );
        assert_eq!(
            parse_artifact(Path::new("shots/a=b.png")),
            (None, PathBuf::from("shots/a=b.png"))
        );
        assert_eq!(
            parse_artifact(Path::new("./cart.add.01=a.png")),
            (None, PathBuf::from("./cart.add.01=a.png"))
        );
    }
}
