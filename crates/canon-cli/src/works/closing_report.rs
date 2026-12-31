//! Narrative closing-report parsing and structural verification for `canon works close` and `canon works verify`.
//!
//! Structural validation only — prose is never rejected by a word blocklist.

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::work_event::{
    compute_receipt_sha256, ChangeEntry, DemandOutcome, DiffHygiene, NonConvergence,
    ObservationKind, ObservationSurface, RowState, UnmetEntry,
};
use serde::Deserialize;

use super::arguments::at;
use super::close::{evidence_exists, is_elsewhere, is_file};
use super::compare::is_repository;
use super::directive_parts::known_directive_parts;
use super::find::Found;
use super::lines;
use super::place::Place;
use crate::cli::works::WorkCloseArgs;
use crate::cli_error::{refused, CliError};

/// Optional JSON document accepted by `canon works close --closing-report <PATH>`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
struct ClosingReportFile {
    #[serde(default)]
    requested: Vec<DemandOutcome>,
    #[serde(default)]
    changed: Vec<ChangeEntry>,
    #[serde(default)]
    unmet: Vec<UnmetEntry>,
    #[serde(default)]
    no_change_reason: Option<String>,
    #[serde(default)]
    non_convergence: Option<NonConvergence>,
}

/// Validated closing report fields ready to store on `WorkClosing`.
#[derive(Debug, Clone)]
pub(crate) struct ClosingNarrative {
    pub(crate) requested: Vec<DemandOutcome>,
    pub(crate) changed: Vec<ChangeEntry>,
    pub(crate) unmet: Vec<UnmetEntry>,
    pub(crate) no_change_reason: Option<String>,
    pub(crate) closing_rev: Option<String>,
    pub(crate) diff_hygiene: Option<DiffHygiene>,
    pub(crate) non_convergence: Option<NonConvergence>,
}

/// Output captured by the local `--run-verify` runner (GAP-6).
#[derive(Debug, Clone)]
pub(crate) struct CapturedVerify {
    pub(crate) command: String,
    pub(crate) exit_code: i32,
    pub(crate) output_excerpt: String,
}

const MAX_VERIFY_OUTPUT_BYTES: usize = 4000;

/// Runs `--run-verify <CMD>` locally in `repo` and captures exit code and a bounded output excerpt.
/// Refused inside `canon-server` so remote API calls never execute arbitrary shell commands on the server.
pub(crate) fn run_verify_command(repo: &Path, command: &str) -> Result<CapturedVerify, CliError> {
    if crate::served::served() {
        return Err(at(
            refused(
                "REMOTE_OPERATION_UNSUPPORTED",
                "`--run-verify` runs locally and cannot execute commands on canon-server",
            ),
            "/runVerify",
        )
        .hint(atip::Hint::text(
            "run the verification command locally and pass `--verify-command`, `--verify-exit-code`, and `--verify-output`",
        )));
    }
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(repo)
        .output()
        .map_err(|err| {
            invalid(
                "/runVerify",
                format!("failed to execute `--run-verify` command `{command}`: {err}"),
                "check that the command is executable in this repository",
            )
        })?;
    let exit_code = output.status.code().unwrap_or(-1);
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&stderr);
    }
    let trimmed = combined.trim();
    let excerpt = if trimmed.len() <= MAX_VERIFY_OUTPUT_BYTES {
        trimmed.to_string()
    } else {
        let mut end = MAX_VERIFY_OUTPUT_BYTES;
        while end > 0 && !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &trimmed[..end])
    };
    Ok(CapturedVerify {
        command: command.to_string(),
        exit_code,
        output_excerpt: excerpt,
    })
}

/// Lint/type-suppression code markers scanned strictly on added source diff lines (GAP-7).
const CODE_SUPPRESSION_TOKENS: &[&str] = &[
    "@ts-ignore",
    "@ts-expect-error",
    "eslint-disable",
    "#[allow(",
    "// nolint",
    "# noqa",
];

fn is_source_code_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !lower.starts_with(".canon/")
        && !lower.ends_with(".md")
        && !lower.ends_with(".txt")
        && !lower.ends_with(".json")
        && !lower.ends_with(".lock")
}

/// Computes purely structural code-diff hygiene metrics on `closing_rev` (GAP-7).
/// Never inspects prose; returns `None` in code-less repositories or when `git` diff cannot be read.
pub(crate) fn compute_diff_hygiene(
    place: &Place,
    closing_rev: Option<&str>,
    declared_scope: Option<&[String]>,
) -> Option<DiffHygiene> {
    if place.is_without_code() {
        return None;
    }
    let rev = closing_rev?;
    let diff_out = canon_store::git::GitCall::new(&place.repo)
        .args([
            "diff-tree",
            "--root",
            "-m",
            "--first-parent",
            "--no-commit-id",
            "-p",
            "--unified=0",
            rev,
        ])
        .run()
        .ok()?;
    let diff_stdout = String::from_utf8_lossy(&diff_out.stdout);

    let mut current_file = String::new();
    let mut added_suppressions: u32 = 0;
    let mut suppression_lines: Vec<String> = Vec::new();
    let mut changed_files: BTreeSet<String> = BTreeSet::new();
    let mut deleted_files: BTreeSet<String> = BTreeSet::new();

    for line in diff_stdout.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            current_file = rest.trim().to_string();
            if !current_file.is_empty() {
                changed_files.insert(current_file.clone());
            }
            continue;
        }
        if line == "+++ /dev/null" {
            current_file.clear();
            continue;
        }
        if let Some(rest) = line.strip_prefix("--- a/") {
            let prev = rest.trim().to_string();
            // Track potential deletion; cleared if +++ b/ follows or checked via diff-tree --diff-filter=D below.
            let _ = prev;
            continue;
        }
        if !current_file.is_empty()
            && is_source_code_path(&current_file)
            && line.starts_with('+')
            && !line.starts_with("+++")
        {
            let added = &line[1..];
            if CODE_SUPPRESSION_TOKENS
                .iter()
                .any(|tok| added.contains(tok))
            {
                added_suppressions = added_suppressions.saturating_add(1);
                if suppression_lines.len() < 12 {
                    let snippet = added.trim();
                    let short: String = snippet.chars().take(80).collect();
                    suppression_lines.push(format!("{current_file}: {short}"));
                }
            }
        }
    }

    if let Ok(del_out) = canon_store::git::GitCall::new(&place.repo)
        .args([
            "diff-tree",
            "--root",
            "-m",
            "--first-parent",
            "--no-commit-id",
            "--name-only",
            "-r",
            "--diff-filter=D",
            rev,
        ])
        .run()
    {
        let del_stdout = String::from_utf8_lossy(&del_out.stdout);
        for line in del_stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if is_source_code_path(line) {
                deleted_files.insert(line.to_string());
            }
        }
    }

    let mut dangling_deleted_refs: u32 = 0;
    for deleted in &deleted_files {
        let stem = Path::new(deleted)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(deleted.as_str());
        if stem.len() < 4 {
            continue;
        }
        if let Ok(grep_out) = canon_store::git::GitCall::new(&place.repo)
            .args(["grep", "-F", "-l", "--", stem, rev])
            .run()
        {
            let grep_stdout = String::from_utf8_lossy(&grep_out.stdout);
            let count = grep_stdout
                .lines()
                .filter(|l| !l.contains(".canon/") && !l.ends_with(".md"))
                .count();
            dangling_deleted_refs =
                dangling_deleted_refs.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        }
    }

    let outside_scope_files = match declared_scope {
        Some(scope) if !scope.is_empty() => {
            let count = changed_files
                .iter()
                .filter(|file| {
                    is_source_code_path(file)
                        && !scope.iter().any(|prefix| {
                            let pat = prefix.trim_end_matches("**").trim_end_matches('/');
                            !pat.is_empty() && file.starts_with(pat)
                        })
                })
                .count();
            u32::try_from(count).unwrap_or(u32::MAX)
        }
        _ => 0,
    };

    if added_suppressions == 0 && outside_scope_files == 0 && dangling_deleted_refs == 0 {
        return None;
    }

    Some(DiffHygiene {
        added_suppressions,
        outside_scope_files,
        dangling_deleted_refs,
        suppression_lines,
    })
}

fn invalid(field: &str, why: String, hint: &str) -> CliError {
    at(refused("WORK_RESULT_INVALID", why), field).hint(atip::Hint::text(hint))
}

/// Returns true when `value` looks like `<owner/repo>@<7..=40 hex>`.
fn is_qualified_sha(value: &str) -> bool {
    value.split_once('@').is_some_and(|(repo, sha)| {
        is_repository(repo)
            && (7..=40).contains(&sha.len())
            && sha.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Returns true when `value` looks like a bare `#<digits>` PR/issue reference.
fn is_bare_issue_number(value: &str) -> bool {
    value
        .strip_prefix('#')
        .is_some_and(|num| !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()))
}

/// Returns true when `value` looks like a bare ticket token `<PREFIX>-<digits>`.
fn is_bare_ticket(value: &str) -> bool {
    value.split_once('-').is_some_and(|(prefix, num)| {
        (2..=12).contains(&prefix.len())
            && prefix.bytes().all(|b| b.is_ascii_uppercase())
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Returns true when `value` is a single token that looks like a file path rather than prose.
fn looks_like_bare_path(value: &str) -> bool {
    if value.contains(|c: char| c.is_whitespace()) || value.contains("://") {
        return false;
    }
    if value.contains('/') {
        return true;
    }
    let Some((_, ext)) = value.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "json"
            | "jsonl"
            | "md"
            | "mdx"
            | "yaml"
            | "yml"
            | "toml"
            | "py"
            | "go"
            | "sql"
            | "sh"
            | "txt"
            | "css"
            | "html"
    )
}

/// Returns true when a single token is a bare reference (SHA, `#N`, ticket, URL, prefixed ref, or path).
fn is_bare_ref_token(token: &str) -> bool {
    let cleaned = token
        .trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']'))
        .trim_end_matches(':');
    if cleaned.is_empty() {
        return true;
    }
    let is_hex_sha =
        (7..=64).contains(&cleaned.len()) && cleaned.bytes().all(|b| b.is_ascii_hexdigit());
    let is_prefixed_ref = cleaned.starts_with("evidence:")
        || cleaned.starts_with("decision:")
        || cleaned.starts_with("commit:")
        || cleaned.starts_with("file:");
    is_hex_sha
        || is_bare_issue_number(cleaned)
        || is_bare_ticket(cleaned)
        || is_elsewhere(cleaned)
        || is_qualified_sha(cleaned)
        || is_prefixed_ref
        || looks_like_bare_path(cleaned)
}

/// Returns true when `token` is a bare structural label word accompanying a reference (e.g., `PR #42`, `commit abcdef1`).
fn is_bare_ref_label(token: &str) -> bool {
    let cleaned = token
        .trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']'))
        .trim_end_matches(':')
        .to_ascii_lowercase();
    matches!(
        cleaned.as_str(),
        "pr" | "issue" | "commit" | "file" | "ref" | "link" | "ticket" | "see"
    )
}

/// Returns true when `summary` is empty or contains only bare PR/issue/commit/URL/file references with no narrative prose.
pub(crate) fn is_bare_reference_only(summary: &str) -> bool {
    let trimmed = summary.trim();
    if trimmed.is_empty() {
        return true;
    }
    let mut saw_ref = false;
    for token in trimmed.split_whitespace() {
        if is_bare_ref_token(token) {
            saw_ref = true;
        } else if !is_bare_ref_label(token) {
            return false;
        }
    }
    saw_ref
}

/// Returns true when `value` is a structured `<scheme>:<target>` runtime location with no whitespace or control characters.
fn is_structured_runtime_locator(value: &str) -> bool {
    if value.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((scheme, target)) = value.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && !target.is_empty()
        && scheme
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+' | b'.'))
}

/// Validates that a supplied `verified_at` location exists when it names a commit, repo file, or `evidence:<id>`,
/// or otherwise matches a valid URL, qualified reference, or structured `<scheme>:<target>` runtime locator.
pub(crate) fn validate_verified_at(
    place: &Place,
    field: &str,
    raw: &str,
) -> Result<String, CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invalid(
            field,
            "`verified_at` must not be empty".to_string(),
            "name a commit, repository file, recorded `evidence:<id>`, URL, or structured `<scheme>:<target>` runtime locator, or omit `--verified-at` to record as unverified",
        ));
    }
    if let Some(reference) = trimmed.strip_prefix("evidence:").map(str::trim) {
        if evidence_exists(&place.repo, reference) {
            return Ok(trimmed.to_string());
        }
        return Err(invalid(
            field,
            format!("`{trimmed}` names no recorded evidence in this repository"),
            "record evidence first (`canon evidence add`), or omit `--verified-at` to record the change as unverified",
        ));
    }
    if let Some(rev) = trimmed.strip_prefix("commit:").map(str::trim) {
        if place.is_without_code() {
            if is_qualified_sha(rev) {
                return Ok(trimmed.to_string());
            }
            return Err(invalid(
                field,
                format!("`{trimmed}` is not `<owner/repo>@<commit>` in a repository without code"),
                "name `commit:<owner/repo>@<sha>`, a URL, or omit `--verified-at`",
            ));
        }
        if crate::git_rev::resolve_rev(&place.repo, rev).is_ok() {
            return Ok(trimmed.to_string());
        }
        return Err(invalid(
            field,
            format!("`{trimmed}` names no commit in this repository"),
            "pass a commit that exists in this repository, or omit `--verified-at`",
        ));
    }
    if let Some(path) = trimmed.strip_prefix("file:").map(str::trim) {
        if is_file(&place.repo, path) {
            return Ok(trimmed.to_string());
        }
        return Err(invalid(
            field,
            format!("`{trimmed}` names no file in this repository"),
            "pass an existing file path in this repository, or omit `--verified-at`",
        ));
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or_default();
        if !rest.is_empty() && !trimmed.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Ok(trimmed.to_string());
        }
        return Err(invalid(
            field,
            format!("`{trimmed}` is not a valid URL"),
            "pass a full URL without whitespace",
        ));
    }
    if is_elsewhere(trimmed) || is_qualified_sha(trimmed) {
        return Ok(trimmed.to_string());
    }
    if !trimmed.contains(|c: char| c.is_whitespace()) {
        let is_hex =
            (7..=40).contains(&trimmed.len()) && trimmed.bytes().all(|b| b.is_ascii_hexdigit());
        if is_hex {
            if !place.is_without_code() {
                if crate::git_rev::resolve_rev(&place.repo, trimmed).is_ok() {
                    return Ok(trimmed.to_string());
                }
                return Err(invalid(
                    field,
                    format!("`{trimmed}` names no commit in this repository"),
                    "pass a real commit SHA in this repository, or omit `--verified-at`",
                ));
            }
            return Ok(trimmed.to_string());
        }
        if !place.is_without_code() && is_file(&place.repo, trimmed) {
            return Ok(trimmed.to_string());
        }
        if looks_like_bare_path(trimmed) && !place.is_without_code() {
            return Err(invalid(
                field,
                format!("`{trimmed}` names no file in this repository"),
                "pass an existing file path in this repository, a URL, a structured `<scheme>:<target>` runtime locator, or omit `--verified-at`",
            ));
        }
        if is_structured_runtime_locator(trimmed) {
            return Ok(trimmed.to_string());
        }
    }
    Err(invalid(
        field,
        format!("`{trimmed}` is not a verifiable commit, file, URL, `evidence:<id>`, or structured `<scheme>:<target>` locator"),
        "pass a real commit SHA, existing file path, `evidence:<id>`, URL, `<owner/repo>#<N>`, or structured runtime locator such as `pod:<name>` or `live:<env>`, or omit `--verified-at`",
    ))
}

/// Resolves `basis_rev` against local git when possible; otherwise preserves the supplied hash/digest verbatim.
pub(crate) fn normalize_basis_rev(place: &Place, rev: Option<&str>) -> Option<String> {
    let raw = rev?.trim();
    if raw.is_empty() {
        return None;
    }
    if !place.is_without_code() {
        if let Ok(resolved) = crate::git_rev::resolve_rev(&place.repo, raw) {
            return Some(resolved);
        }
    }
    Some(raw.to_string())
}

/// Parses `--requested <demand>=<status>[:<detail>]`.
fn parse_requested_flag(raw: &str) -> Result<DemandOutcome, CliError> {
    let Some((demand, rhs)) = raw.split_once('=') else {
        return Err(invalid(
            "/requested",
            format!("`{raw}` is not `<demand>=<status>[:<detail>]`"),
            "use `<demand>=done:<summary>`, `<demand>=open:<note>`, `<demand>=deferred:<to>:<reason>`, or `<demand>=dropped:<reason>`",
        ));
    };
    let demand = demand.trim();
    let rhs = rhs.trim();
    if demand.is_empty() || rhs.is_empty() {
        return Err(invalid(
            "/requested",
            format!("`{raw}` must name both a demand and its status"),
            "use `<demand>=done:<summary>`, `<demand>=open:<note>`, `<demand>=deferred:<to>:<reason>`, or `<demand>=dropped:<reason>`",
        ));
    }
    let (status_raw, rest) = match rhs.split_once(':') {
        Some((s, r)) => (s.trim(), Some(r.trim())),
        None => (rhs, None),
    };
    let Some(status) = RowState::parse(status_raw) else {
        return Err(invalid(
            "/requested",
            format!("unknown demand status `{status_raw}` in `{raw}`"),
            "valid statuses are `done`, `open`, `not_applicable`, `deferred`, and `dropped`",
        ));
    };
    match status {
        RowState::Deferred => {
            let Some((to, reason)) = rest.and_then(|r| r.split_once(':')) else {
                return Err(invalid(
                    "/requested",
                    format!("deferred demand `{demand}` requires `<to>:<reason>`"),
                    "format deferred demands as `--requested '<demand>=deferred:<target>:<reason>'`",
                ));
            };
            Ok(DemandOutcome {
                demand: demand.to_string(),
                status,
                summary: None,
                to: Some(to.trim().to_string()),
                reason: Some(reason.trim().to_string()),
            })
        }
        RowState::Dropped => {
            let reason = rest.filter(|r| !r.is_empty()).map(str::to_string);
            Ok(DemandOutcome {
                demand: demand.to_string(),
                status,
                summary: None,
                to: None,
                reason,
            })
        }
        RowState::Done | RowState::Open | RowState::NotApplicable => Ok(DemandOutcome {
            demand: demand.to_string(),
            status,
            summary: rest.filter(|r| !r.is_empty()).map(str::to_string),
            to: None,
            reason: None,
        }),
    }
}

/// Parses `--unmet <what>` or `--unmet <status>:<what>[:<to>[:<reason>]]`.
fn parse_unmet_flag(raw: &str) -> Result<UnmetEntry, CliError> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("deferred:") {
        let mut parts = rest.splitn(3, ':').map(str::trim);
        let what = parts.next().unwrap_or_default();
        let to = parts.next().unwrap_or_default();
        let reason = parts.next().unwrap_or_default();
        return Ok(UnmetEntry {
            what: what.to_string(),
            status: RowState::Deferred,
            to: (!to.is_empty()).then(|| to.to_string()),
            reason: (!reason.is_empty()).then(|| reason.to_string()),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("dropped:") {
        let mut parts = rest.splitn(2, ':').map(str::trim);
        let what = parts.next().unwrap_or_default();
        let reason = parts.next().unwrap_or_default();
        return Ok(UnmetEntry {
            what: what.to_string(),
            status: RowState::Dropped,
            to: None,
            reason: (!reason.is_empty()).then(|| reason.to_string()),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("open:") {
        return Ok(UnmetEntry {
            what: rest.trim().to_string(),
            status: RowState::Open,
            to: None,
            reason: None,
        });
    }
    Ok(UnmetEntry {
        what: trimmed.to_string(),
        status: RowState::Open,
        to: None,
        reason: None,
    })
}

/// Validates legal closing states (`Deferred` requires `to` + `reason`; `Dropped` requires `reason`).
fn validate_demands_and_unmet(
    requested: &[DemandOutcome],
    unmet: &[UnmetEntry],
) -> Result<(), CliError> {
    for item in requested {
        if item.demand.trim().is_empty() {
            return Err(invalid(
                "/requested",
                "a requested demand entry has an empty demand name".to_string(),
                "name each demand explicitly",
            ));
        }
        match item.status {
            RowState::Deferred => {
                if item.to.as_deref().map(str::trim).is_none_or(str::is_empty)
                    || item
                        .reason
                        .as_deref()
                        .map(str::trim)
                        .is_none_or(str::is_empty)
                {
                    return Err(invalid(
                        "/requested",
                        format!(
                            "deferred demand `{}` requires both `to` and `reason`",
                            item.demand
                        ),
                        "specify where the deferred demand moved (`to`) and why (`reason`)",
                    ));
                }
            }
            RowState::Dropped => {
                if item
                    .reason
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
                {
                    return Err(invalid(
                        "/requested",
                        format!("dropped demand `{}` requires a `reason`", item.demand),
                        "state why the demand was dropped",
                    ));
                }
            }
            RowState::Done | RowState::Open | RowState::NotApplicable => {}
        }
    }
    for item in unmet {
        if item.what.trim().is_empty() {
            return Err(invalid(
                "/unmet",
                "an unmet entry has an empty description".to_string(),
                "describe what remained unmet",
            ));
        }
        match item.status {
            RowState::Done | RowState::NotApplicable => {
                return Err(invalid(
                    "/unmet",
                    format!(
                        "unmet entry `{}` cannot have status `{}`",
                        item.what,
                        item.status.as_str()
                    ),
                    "use `open`, `deferred`, or `dropped` for unmet entries",
                ));
            }
            RowState::Deferred => {
                if item.to.as_deref().map(str::trim).is_none_or(str::is_empty)
                    || item
                        .reason
                        .as_deref()
                        .map(str::trim)
                        .is_none_or(str::is_empty)
                {
                    return Err(invalid(
                        "/unmet",
                        format!(
                            "deferred unmet item `{}` requires both `to` and `reason`",
                            item.what
                        ),
                        "format as `deferred:<what>:<to>:<reason>`",
                    ));
                }
            }
            RowState::Dropped => {
                if item
                    .reason
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
                {
                    return Err(invalid(
                        "/unmet",
                        format!("dropped unmet item `{}` requires a `reason`", item.what),
                        "format as `dropped:<what>:<reason>`",
                    ));
                }
            }
            RowState::Open => {}
        }
    }
    Ok(())
}

/// Checks that numbered directive demands attached to the work are accounted for when multiple demands exist or `--requested` is supplied.
fn require_directive_coverage(
    place: &Place,
    found: &Found,
    requested: &[DemandOutcome],
    unmet: &[UnmetEntry],
) -> Result<(), CliError> {
    let declared: Vec<String> = found.work.directives().map(str::to_string).collect();
    if declared.is_empty() {
        return Ok(());
    }
    let mut expected = BTreeSet::new();
    for dir in &declared {
        let parts = known_directive_parts(place, dir)?;
        if parts.is_empty() {
            expected.insert(dir.clone());
        } else {
            expected.extend(parts);
        }
    }
    let require_all = expected.len() >= 2 || !requested.is_empty();
    if !require_all {
        return Ok(());
    }
    let mut covered = BTreeSet::new();
    for item in requested {
        let bare = crate::directives::bare(item.demand.trim());
        covered.insert(bare.to_string());
    }
    for item in unmet {
        for token in item.what.split_whitespace() {
            let trimmed = token.trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '(' | ')'));
            let bare = crate::directives::bare(trimmed);
            if expected.contains(bare) {
                covered.insert(bare.to_string());
            }
        }
    }
    let missing: Vec<String> = expected
        .into_iter()
        .filter(|need| !covered.contains(need))
        .collect();
    if !missing.is_empty() {
        return Err(invalid(
            "/requested",
            format!(
                "closing report omits required directive demand(s): {}",
                missing.join(", ")
            ),
            "account for every directive demand with `--requested '<demand>=<status>:<summary>'` (or disclose it under `--unmet`)",
        ));
    }
    Ok(())
}

/// Loads an optional `--closing-report <PATH>` JSON file.
fn load_report_file(repo: &Path, path: &Path) -> Result<ClosingReportFile, CliError> {
    let raw = lines::text(repo, path, "/closingReport")?;
    serde_json::from_str(&raw).map_err(|error| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!("`{}`: invalid closing report JSON: {error}", path.display()),
            ),
            "/closingReport",
        )
        .hint(atip::Hint::text(
            "provide a JSON object with `requested`, `changed`, `unmet`, and/or `no_change_reason`",
        ))
    })
}

/// Builds and validates the structured closing narrative for `canon works close`.
pub(crate) fn build_closing_narrative(
    place: &Place,
    found: &Found,
    args: &WorkCloseArgs,
    issuer_session: Option<&str>,
    declared_scope: Option<&[String]>,
) -> Result<ClosingNarrative, CliError> {
    let from_file = match args.closing_report.as_deref() {
        Some(path) => load_report_file(&place.repo, path)?,
        None => ClosingReportFile::default(),
    };
    let mut requested = from_file.requested;
    for raw in &args.requested {
        requested.push(parse_requested_flag(raw)?);
    }
    let mut unmet = from_file.unmet;
    for raw in &args.unmet {
        unmet.push(parse_unmet_flag(raw)?);
    }

    // GAP-8: validate optional non-convergence escalation flags.
    let non_convergence = if let Some(gate) = args.non_convergence.as_deref() {
        let attempts = args.attempts.ok_or_else(|| {
            invalid(
                "/attempts",
                "`--non-convergence` requires `--attempts <N>` (at least 1)".to_string(),
                "pass `--attempts <N>` and `--escalated-to <target>` alongside `--non-convergence <gate>`",
            )
        })?;
        if attempts == 0 {
            return Err(invalid(
                "/attempts",
                "`--attempts` must be at least 1".to_string(),
                "pass `--attempts 1` or higher",
            ));
        }
        let escalated_to = args
            .escalated_to
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                invalid(
                    "/escalatedTo",
                    "`--non-convergence` requires `--escalated-to <target>`".to_string(),
                    "name the ticket, owner, or channel receiving the escalation",
                )
            })?
            .trim()
            .to_string();
        Some(NonConvergence {
            unmet_gate: gate.trim().to_string(),
            attempts,
            escalated_to,
        })
    } else if args.attempts.is_some() || args.escalated_to.is_some() {
        return Err(invalid(
            "/nonConvergence",
            "`--attempts` and `--escalated-to` require `--non-convergence <gate>`".to_string(),
            "pass `--non-convergence <gate>` alongside `--attempts` and `--escalated-to`",
        ));
    } else if let Some(nc) = from_file.non_convergence {
        if nc.unmet_gate.trim().is_empty() || nc.attempts == 0 || nc.escalated_to.trim().is_empty()
        {
            return Err(invalid(
                "/closingReport",
                "`non_convergence` requires non-empty `unmet_gate`, `attempts >= 1`, and non-empty `escalated_to`".to_string(),
                "fix `non_convergence` in the closing report JSON",
            ));
        }
        Some(nc)
    } else {
        None
    };

    // GAP-6: optional built-in verification runner.
    let captured = match args.run_verify.as_deref() {
        Some(cmd) => Some(run_verify_command(&place.repo, cmd)?),
        None => None,
    };

    let verify_command = captured
        .as_ref()
        .map(|c| c.command.clone())
        .or_else(|| args.verify_command.clone());
    let verify_exit_code = captured
        .as_ref()
        .map(|c| c.exit_code)
        .or(args.verify_exit_code);
    let verify_output = captured
        .as_ref()
        .map(|c| c.output_excerpt.clone())
        .or_else(|| args.verify_output.clone());

    let mut changed = from_file.changed;
    let surface = args.observation_surface.map(ObservationSurface::from);
    for summary in &args.what_changed {
        changed.push(ChangeEntry {
            summary: summary.clone(),
            verified_at: args.verified_at.clone(),
            surface,
            basis_rev: args.basis_rev.clone(),
            observation: None,
            command: verify_command.clone(),
            exit_code: verify_exit_code,
            output_excerpt: verify_output.clone(),
            receipt_sha256: None,
        });
    }
    let no_change_reason = args
        .no_change_reason
        .clone()
        .or(from_file.no_change_reason)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if changed.is_empty() && no_change_reason.is_none() && non_convergence.is_none() {
        return Err(at(
            refused(
                "WORK_RESULT_REQUIRED",
                "closing requires at least one narrative `--what-changed` entry, `--no-change-reason`, or `--non-convergence`",
            ),
            "/whatChanged",
        )
        .hint(atip::Hint::text(
            "pass `--what-changed '<what actually changed>'` (with optional `--verified-at <place> --observation-surface <surface>`), `--no-change-reason '<why no change was needed>'`, or `--non-convergence <gate> --attempts <N> --escalated-to <target>`",
        )));
    }

    for entry in &mut changed {
        if is_bare_reference_only(&entry.summary) {
            return Err(invalid(
                "/whatChanged",
                format!(
                    "`{}` is a bare reference rather than a narrative description of what changed",
                    entry.summary
                ),
                "describe what actually changed in prose (e.g. `--what-changed 'Added retry backoff to sync client'`), not a PR number, commit hash, URL, or file path alone",
            ));
        }
        entry.basis_rev = normalize_basis_rev(place, entry.basis_rev.as_deref());
        match entry.verified_at.as_deref() {
            Some(where_verified) => {
                let checked = validate_verified_at(place, "/verifiedAt", where_verified)?;
                entry.verified_at = Some(checked);
                entry.observation = Some(ObservationKind::Observed);
            }
            None => {
                // Omitting `verified_at` is permitted: automatically classified as `inferred` (unverified)
                // and hoisted to the top of `canon works report`.
                entry.observation = Some(ObservationKind::Inferred);
            }
        }
        if let (Some(cmd), Some(code)) = (entry.command.as_deref(), entry.exit_code) {
            if entry.receipt_sha256.is_none() {
                entry.receipt_sha256 = Some(compute_receipt_sha256(
                    cmd,
                    code,
                    entry.output_excerpt.as_deref(),
                    entry.basis_rev.as_deref(),
                    issuer_session,
                ));
            }
        }
    }

    validate_demands_and_unmet(&requested, &unmet)?;
    require_directive_coverage(place, found, &requested, &unmet)?;

    let closing_rev = if place.is_without_code() {
        None
    } else {
        crate::git_rev::resolve_rev(&place.repo, "HEAD").ok()
    };
    let diff_hygiene = compute_diff_hygiene(place, closing_rev.as_deref(), declared_scope);

    Ok(ClosingNarrative {
        requested,
        changed,
        unmet,
        no_change_reason,
        closing_rev,
        diff_hygiene,
        non_convergence,
    })
}
