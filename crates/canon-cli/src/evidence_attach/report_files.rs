//! Reading a `--report` file inside the repository and binding its cases and their attachments.

use super::report_formats::{parse_cucumber, parse_junit, parse_swift_testing, without_hostname};
use super::test_files::{extract_verified_test_symbol, resolve_candidate_test_file};
use super::{
    BindError, BindKind, BoundFile, CaseFile, ReportCase, add_unique_file, format_name,
    outcome_name, push_unique,
};
use canon_model::{CiReport, EvidenceAttachment, ReportFormat, ReportOutcome};
use std::borrow::Cow;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The largest report canon parses into memory, whatever the store's
/// size limit allows.
const MAX_REPORT_BYTES: u64 = 64 * 1024 * 1024;

/// One `--report` read and parsed: where it lives, its digest, and its
/// cases in report order.
#[derive(Debug)]
pub(crate) struct ParsedReport {
    format: ReportFormat,
    /// The path as given, for messages.
    given: PathBuf,
    relative: String,
    pub(crate) resolved: PathBuf,
    external: bool,
    pub(crate) sha256: String,
    /// The report names its machine, so `sha256` is of the copy without the name.
    strips_hostname: bool,
    pub(crate) cases: Vec<ReportCase>,
}

impl ParsedReport {
    /// The report as the store takes it.
    pub(crate) fn file(&self) -> BoundFile {
        BoundFile {
            strips_hostname: self.strips_hostname,
            ..BoundFile::on_disk(self.resolved.clone(), self.sha256.clone())
        }
    }

    /// What the report held, case by case, whether or not a scenario owns the case (0.40).
    pub(crate) fn count(&self) -> CiReport {
        let of = |outcome: ReportOutcome| {
            self.cases
                .iter()
                .filter(|case| case.outcome == outcome)
                .count() as u64
        };
        CiReport {
            path: self.relative.clone(),
            sha256: self.sha256.clone(),
            format: self.format,
            passed: of(ReportOutcome::Passed),
            failed: of(ReportOutcome::Failed),
            skipped: of(ReportOutcome::Skipped),
        }
    }

    pub(crate) fn attachment(
        &self,
        case: &ReportCase,
        repo: &Path,
        explicit_test_file: Option<&(String, PathBuf)>,
        scenario_id: Option<&str>,
        file_cache: &mut std::collections::HashMap<PathBuf, Option<String>>,
    ) -> EvidenceAttachment {
        let resolved_target = if let Some((rel, abs)) = explicit_test_file {
            Some((rel.clone(), abs.clone()))
        } else {
            case.source_file
                .as_deref()
                .and_then(|raw| resolve_candidate_test_file(repo, self.resolved.parent(), raw))
        };
        let (test_file, test_symbol) = match resolved_target {
            Some((rel, abs)) => {
                let text = file_cache
                    .entry(abs)
                    .or_insert_with(|| crate::git_rev::read_text(repo, &rel).ok());
                let sym = text
                    .as_deref()
                    .and_then(|body| extract_verified_test_symbol(body, &case.name, scenario_id));
                (Some(rel), sym)
            }
            None => (None, None),
        };
        EvidenceAttachment {
            path: self.relative.clone(),
            sha256: self.sha256.clone(),
            format: Some(self.format),
            case: Some(case.name.clone()),
            outcome: Some(case.outcome),
            test_file,
            test_symbol,
        }
    }

    /// The files `case` names as its own (module doc), each read inside
    /// the repository and the size limit. Any that cannot be refuses,
    /// naming the case and the path.
    fn case_files(
        &self,
        repo: &Path,
        case: &ReportCase,
        max_bytes: u64,
    ) -> Result<Vec<(EvidenceAttachment, BoundFile)>, BindError> {
        let refusal = |written: &str, why: String| {
            BindError::usage(
                format!("case `{}` in {} names the attachment `{written}`, which cannot be bound: {why}", case.name, self.given.display()),
                format!(
                    "an attachment path in the report is resolved against the report's directory and must stay inside the repository; keep the run's output there (or regenerate the report), raise the limit with {} <MiB>, or drop the attachment from the test",
                    canon_gate::MAX_ARTIFACT_FLAG
                ),
            )
            .on("--report")
        };
        let mut out = Vec::new();
        for (index, file) in case.attachments.iter().enumerate() {
            let (path, bound) = match file {
                CaseFile::Path(written) => {
                    let given = Path::new(written);
                    let candidate = if given.is_absolute() {
                        given.to_path_buf()
                    } else {
                        self.resolved.parent().unwrap_or(Path::new("")).join(given)
                    };
                    let (relative, resolved, opened) = open_in_repo(repo, &candidate, max_bytes)
                        .map_err(|e| {
                            if e.kind() == BindKind::Denied {
                                BindError::denied(
                                    format!("case `{}` in {} names the attachment `{written}`, which cannot be bound: {}", case.name, self.given.display(), e.message()),
                                    format!(
                                        "an attachment path in the report is resolved against the report's directory and must stay inside the repository; keep the run's output there (or regenerate the report), raise the limit with {} <MiB>, or drop the attachment from the test",
                                        canon_gate::MAX_ARTIFACT_FLAG
                                    ),
                                )
                                .on("--report")
                            } else {
                                refusal(written, e.message().to_string())
                            }
                        })?;
                    let sha256 = canon_gate::artifact_store::sha256_reader(opened)
                        .map_err(|e| refusal(written, format!("read it: {e}")))?;
                    (relative, BoundFile::on_disk(resolved, sha256))
                }
                CaseFile::Embedded { mime, bytes } => {
                    let name = format!(
                        "{}.attachments/{}/{}.{}",
                        self.relative,
                        slug(&case.name),
                        index + 1,
                        mime_extension(mime)
                    );
                    if bytes.len() as u64 > max_bytes {
                        return Err(refusal(
                            &name,
                            format!(
                                "it is {} bytes, over the artifact store's limit of {max_bytes} bytes",
                                bytes.len()
                            ),
                        ));
                    }
                    let sha256 = canon_model::sha256_hex(bytes);
                    (
                        name.clone(),
                        BoundFile {
                            resolved: PathBuf::from(&name),
                            sha256,
                            embedded: Some(Arc::clone(bytes)),
                            strips_hostname: false,
                        },
                    )
                }
            };
            out.push((
                EvidenceAttachment {
                    path,
                    sha256: bound.sha256.clone(),
                    format: None,
                    case: None,
                    outcome: None,
                    test_file: None,
                    test_symbol: None,
                },
                bound,
            ));
        }
        Ok(out)
    }

    /// The refusal of a faithful verdict over `matched`, when any of
    /// them did not pass.
    pub(crate) fn contradiction(&self, matched: &[&ReportCase]) -> Option<String> {
        let contradicting: Vec<String> = matched
            .iter()
            .filter(|c| c.outcome != ReportOutcome::Passed)
            .map(|c| format!("`{}` as {}", c.name, outcome_name(c.outcome)))
            .collect();
        (!contradicting.is_empty()).then(|| {
            format!(
                "{} records case {}",
                self.given.display(),
                contradicting.join(", ")
            )
        })
    }
}

/// Bind the files of `cases` into `attachments` (once per digest) and
/// return the files behind the new ones.
pub(crate) fn bind_case_files(
    report: &ParsedReport,
    repo: &Path,
    cases: &[&ReportCase],
    max_bytes: u64,
    attachments: &mut Vec<EvidenceAttachment>,
) -> Result<Vec<BoundFile>, BindError> {
    let mut files = Vec::new();
    for case in cases {
        for (attachment, file) in report.case_files(repo, case, max_bytes)? {
            push_unique(attachments, attachment);
            add_unique_file(&mut files, file);
        }
    }
    Ok(files)
}

/// A case name as one path segment.
fn slug(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "case".to_string()
    } else {
        slug.chars().take(80).collect()
    }
}

fn mime_extension(mime: &str) -> &'static str {
    match mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "text/plain" => "txt",
        "text/html" => "html",
        "text/csv" => "csv",
        "application/json" => "json",
        "application/zip" => "zip",
        "video/webm" => "webm",
        "video/mp4" => "mp4",
        _ => "bin",
    }
}

pub(crate) fn read_report(
    repo: &Path,
    format: ReportFormat,
    path: &Path,
    max_bytes: u64,
) -> Result<ParsedReport, BindError> {
    read_report_file(repo, format, path, max_bytes).map_err(|e| e.on("--report"))
}

fn read_report_file(
    repo: &Path,
    format: ReportFormat,
    path: &Path,
    max_bytes: u64,
) -> Result<ParsedReport, BindError> {
    let (relative, resolved, file, external) = open_report_file(repo, path, max_bytes)?;
    let mut bytes = Vec::new();
    file.take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| BindError::io(format!("read {}: {e}", path.display()), crate::served::operators("check the file is readable by this user and not being written by the test run still"), &e))?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(BindError::usage(
            format!(
                "{} is larger than {MAX_REPORT_BYTES} bytes; bind it with --artifact instead",
                path.display()
            ),
            "bind the file as an opaque --artifact, or split the report per suite",
        ));
    }
    let text = std::str::from_utf8(&bytes).map_err(|cause| {
        BindError::usage(format!("{} is not UTF-8", path.display()), "write the report as UTF-8 (a test runner's XML/JSON output is), or bind the file as an opaque --artifact").caused_by(cause)
    })?;
    let cases = match format {
        ReportFormat::Junit => parse_junit(text),
        ReportFormat::Cucumber => parse_cucumber(text),
        ReportFormat::SwiftTesting => parse_swift_testing(text),
    }
    .map_err(|cause| {
        BindError::usage(
            format!("{} is not a readable {} report: {cause}", path.display(), format_name(format)),
            "pass --report <format>:<path> with the format the file really is (junit, cucumber or swift-testing), regenerate the report if the run was cut short, or bind the file as an opaque --artifact",
        )
        .caused_by(cause)
    })?;
    let stored = match format {
        ReportFormat::Junit => without_hostname(text),
        ReportFormat::Cucumber | ReportFormat::SwiftTesting => Cow::Borrowed(text),
    };
    let sha256 = canon_model::sha256_hex(stored.as_bytes());
    Ok(ParsedReport {
        format,
        given: path.to_path_buf(),
        relative,
        resolved,
        external,
        sha256,
        strips_hostname: matches!(stored, Cow::Owned(_)),
        cases,
    })
}

pub(crate) fn check_external_basename_collision(
    seen: &mut std::collections::BTreeMap<String, (PathBuf, PathBuf, String)>,
    report: &ParsedReport,
) -> Result<(), BindError> {
    if !report.external {
        return Ok(());
    }
    if let Some((prev_given, prev_resolved, prev_sha)) = seen.get(&report.relative) {
        if *prev_resolved != report.resolved && *prev_sha != report.sha256 {
            return Err(BindError::usage(
                format!(
                    "two distinct external --report files share the basename `{}` (`{}` and `{}`): cannot record both without host directory paths",
                    report.relative,
                    prev_given.display(),
                    report.given.display()
                ),
                "give distinct external --report files distinct filenames, or place them inside the repository so their repository-relative paths differ",
            )
            .on("--report"));
        }
    } else {
        seen.insert(
            report.relative.clone(),
            (
                report.given.clone(),
                report.resolved.clone(),
                report.sha256.clone(),
            ),
        );
    }
    Ok(())
}

/// Says that a report stored without the machine name is also bound as an `--artifact`, whose copy keeps it (#411).
pub(crate) fn say_named_copy<'f>(
    report: &ParsedReport,
    mut artifacts: impl Iterator<Item = &'f BoundFile>,
) {
    if report.strips_hostname && artifacts.any(|file| file.resolved == report.resolved) {
        crate::json_out::warn(
            "REPORT_COPY_NAMES_MACHINE",
            format!(
                "warning: `{}` is bound with --artifact too, and that copy is stored as it is, with the name of the machine in it; leave out the --artifact to keep the name out",
                report.relative
            ),
        );
    }
}

/// Open `path` (relative to the CWD as given, like every other CLI
/// path) and require it to resolve inside the repository and fit the
/// store's size limit, returning its repository-relative, `/`-separated
/// path and its resolved location. A path outside the repo would record
/// a machine-local location no reviewer can find.
/// Open a `--report` file inside or outside the repository (0.58 F1 / #297).
/// Inside the repository it keeps the `/`-separated repository-relative path;
/// outside the repository it records only the file basename (never a host-local path)
/// while still copying the report bytes into `.canon/artifacts/sha256/<sha256>`.
fn open_report_file(
    repo: &Path,
    path: &Path,
    max_bytes: u64,
) -> Result<(String, PathBuf, std::fs::File, bool), BindError> {
    let resolved = path.canonicalize().map_err(|e| {
        BindError::io(
            format!("{}: {e}", path.display()),
            "check the path exists and is readable from the directory canon runs in; a relative path is resolved against it",
            &e,
        )
    })?;
    if !resolved.is_file() {
        return Err(BindError::usage(
            format!("{} is not a file", path.display()),
            "name a file, not a directory; archive a directory first (zip or tar) and bind the archive",
        ));
    }
    let (relative, external) = if let Ok(rel) = resolved.strip_prefix(repo) {
        (
            rel.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/"),
            false,
        )
    } else {
        let basename = resolved
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                BindError::usage(
                    format!(
                        "{} is outside the repository and has no valid UTF-8 filename",
                        path.display()
                    ),
                    "give the report file a plain UTF-8 filename or place it inside the repository",
                )
            })?;
        (basename.to_string(), true)
    };
    let file = canon_store::eio::open(&resolved).map_err(|e| {
        BindError::io(
            format!("open {}: {e}", path.display()),
            crate::served::operators("check the file is readable by this user (permissions) and not locked by another process"),
            &e,
        )
    })?;
    let size = file
        .metadata()
        .map_err(|e| {
            BindError::io(
                format!("stat {}: {e}", path.display()),
                crate::served::operators(
                    "check the file is readable by this user (permissions) and still exists",
                ),
                &e,
            )
        })?
        .len();
    if size > max_bytes {
        return Err(BindError::usage(
            format!(
                "{} is {size} bytes, over the artifact store's limit of {max_bytes} bytes; raise it with {} <MiB> if the file belongs in git",
                path.display(),
                canon_gate::MAX_ARTIFACT_FLAG
            ),
            format!(
                "raise the limit with {} <MiB>, or bind a smaller file (trim or compress it)",
                canon_gate::MAX_ARTIFACT_FLAG
            ),
        ));
    }
    Ok((relative, resolved, file, external))
}

pub(crate) fn open_in_repo(
    repo: &Path,
    path: &Path,
    max_bytes: u64,
) -> Result<(String, PathBuf, std::fs::File), BindError> {
    let resolved = path.canonicalize().map_err(|e| {
        BindError::io(format!("{}: {e}", path.display()), "check the path exists and is readable from the directory canon runs in; a relative path is resolved against it", &e)
    })?;
    if !resolved.is_file() {
        return Err(BindError::usage(
            format!("{} is not a file", path.display()),
            "name a file, not a directory; archive a directory first (zip or tar) and bind the archive",
        ));
    }
    let relative = resolved.strip_prefix(repo).map_err(|cause| {
        BindError::denied(
            format!("{} is outside the repository; bound files are recorded by repository-relative path", path.display()),
            "copy the file anywhere under the repository and bind that path; canon stores the bytes under .canon/artifacts/sha256 either way",
        )
        .caused_by(cause)
    })?;
    if !crate::served::may_open(repo, &resolved) {
        return Err(BindError::denied(
            format!("{} is not a file of this call", path.display()),
            "name a file the call uploads",
        ));
    }
    let relative = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let file = canon_store::eio::open(&resolved)
        .map_err(|e| BindError::io(format!("open {}: {e}", path.display()), crate::served::operators("check the file is readable by this user (permissions) and not locked by another process"), &e))?;
    let size = file
        .metadata()
        .map_err(|e| {
            BindError::io(
                format!("stat {}: {e}", path.display()),
                crate::served::operators(
                    "check the file is readable by this user (permissions) and still exists",
                ),
                &e,
            )
        })?
        .len();
    if size > max_bytes {
        return Err(BindError::usage(
            format!(
                "{} is {size} bytes, over the artifact store's limit of {max_bytes} bytes; raise it with {} <MiB> if the file belongs in git",
                path.display(),
                canon_gate::MAX_ARTIFACT_FLAG
            ),
            format!(
                "raise the limit with {} <MiB>, or bind a smaller file (trim or compress it)",
                canon_gate::MAX_ARTIFACT_FLAG
            ),
        ));
    }
    Ok((relative, resolved, file))
}
