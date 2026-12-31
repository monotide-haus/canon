//! Handlers of the top-level leaf commands.

use crate::cli::top::QueryArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use canon_model::{RegimeKey, RoleId, SubjectId, regime_key};
use std::process::ExitCode;

/// The error of a query that could not read the records: the `storage:` refusal (`CONFIG_INVALID`) when `canon.yaml` still holds a removed
/// placement key or an unusable `storage:` setting; `REPO_UNAVAILABLE` (exit 2, retryable) when the system failed the read in a way a
/// repeat can pass, because a query only reads and no work is left half done (spec 8.3); `QUERY_FAILED` for any other failure (a store
/// that cannot be opened names itself).
fn query_error(error: &crate::query::QueryError) -> CliError {
    match error {
        crate::query::QueryError::Open(open) => crate::read_cause::store_cli_error(open),
        // A directory the system would not list is the repository's read error, like any other path it refuses.
        crate::query::QueryError::Store(store @ canon_store::tier::StoreError::Scan { .. }) => {
            crate::read_cause::repo_error(store.to_string())
        }
        crate::query::QueryError::Store(store) => query_failure(&store.to_string()),
        crate::query::QueryError::Corrupt(v) => crate::cli_error::record_corrupt_from_violation(v),
        crate::query::QueryError::Moved(missing) => crate::query::originals_missing(missing),
    }
}

fn query_failure(message: &str) -> CliError {
    // A refusal of the file system (a path that is no file or no directory: `policy: …`) is a refusal of the path, which waiting does not fix.
    if message.starts_with("policy: ") {
        return crate::read_cause::repo_error(message);
    }
    crate::read_cause::unavailable_before_work(message).unwrap_or_else(|| {
        crate::cli_error::failed("QUERY_FAILED", message).hint(atip::Hint::text(
            "run `canon inventory sync` to rebuild the index, then run the query again",
        ))
    })
}

/// `plugin: None` calls the EXACT SAME [`crate::query::run`] path this
/// function used before sensitive query output was added. The selected
/// formatter receives the already-policy-validated `include_sensitive` bit,
/// while the default formatter wrappers remain redacted. `plugin: Some(id)`
/// calls [`crate::query::run_with_plugin`] instead; every diagnostic it
/// returns is printed to stderr regardless of whether a projection actually
/// resolved, and stdout uses the matching core/overlay formatter with the
/// same sensitive-output authorization.
pub(crate) fn run_query(args: QueryArgs) -> ExitCode {
    let QueryArgs {
        kind,
        since,
        repo,
        json,
        plugin_id: plugin,
        history,
        change_id,
        status,
        domain,
        include_sensitive,
        page,
        fields,
    } = args;
    let repo = repo.as_path();
    let since = match since.as_deref() {
        Some(raw) => match crate::board::parse_since(raw) {
            Ok(spec) => Some(spec.resolve(chrono::Utc::now())),
            Err(err) => {
                crate::cli_error::refused("INPUT_INVALID", err)
                    .field("/since")
                    .emit("canon query", json);
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    let page = page.page();
    if let Err(err) = crate::retention::validate_sensitive(repo, include_sensitive) {
        crate::cli_error::refused("QUERY_ARGUMENT_INVALID", err.to_string())
            .hint(atip::Hint::text(
                "`canon schema query` lists the accepted arguments and their forms",
            ))
            .emit("canon query", json);
        return ExitCode::from(2);
    }
    let Some(plugin_id) = plugin else {
        return match crate::query::run(
            repo,
            kind,
            since,
            change_id.as_ref(),
            status.as_deref(),
            domain.as_deref(),
            history,
        ) {
            Ok(outcome) => {
                let outcome = match crate::query::page_outcome(
                    outcome,
                    &page,
                    crate::cli::fields_text(&fields).as_deref(),
                    false,
                ) {
                    Ok(outcome) => outcome,
                    Err(err) => return ExitCode::from(err.emit("canon query", json)),
                };
                let _ = crate::retention::audit_query(
                    repo,
                    kind,
                    since,
                    include_sensitive,
                    outcome.records.len(),
                );
                if json {
                    print_query(
                        &crate::query::report(&outcome, include_sensitive),
                        outcome.page.as_ref(),
                        &[],
                    );
                } else {
                    print!(
                        "{}",
                        crate::query::format_human_with_sensitive(&outcome, include_sensitive)
                    );
                }
                ExitCode::SUCCESS
            }
            Err(err) => ExitCode::from(query_error(&err).emit("canon query", json)),
        };
    };

    match crate::query::run_with_plugin(
        repo,
        kind,
        since,
        &plugin_id,
        change_id.as_ref(),
        status.as_deref(),
        domain.as_deref(),
    ) {
        Ok((outcome, plugin_outcome)) => {
            let outcome = match crate::query::page_outcome(
                outcome,
                &page,
                crate::cli::fields_text(&fields).as_deref(),
                true,
            ) {
                Ok(outcome) => outcome,
                Err(err) => return ExitCode::from(err.emit("canon query", json)),
            };
            let _ = crate::retention::audit_query(
                repo,
                kind,
                since,
                include_sensitive,
                outcome.records.len(),
            );
            for msg in &plugin_outcome.diagnostics {
                crate::say_err!(json, "canon query --plugin {plugin_id}: {msg}");
            }
            let diagnostics: Vec<crate::json_out::Warning> = plugin_outcome
                .diagnostics
                .iter()
                .map(|msg| {
                    crate::json_out::Warning::new(
                        "QUERY_PLUGIN_DIAGNOSTIC",
                        format!("canon query --plugin {plugin_id}: {msg}"),
                    )
                })
                .collect();
            if plugin_outcome.projections.is_empty() {
                if json {
                    print_query(
                        &crate::query::report(&outcome, include_sensitive),
                        outcome.page.as_ref(),
                        &diagnostics,
                    );
                } else {
                    print!(
                        "{}",
                        crate::query::format_human_with_sensitive(&outcome, include_sensitive)
                    );
                }
            } else if json {
                print_query(
                    &crate::query::report_with_overlay(
                        &outcome,
                        &plugin_id,
                        &plugin_outcome.projections,
                        include_sensitive,
                    ),
                    outcome.page.as_ref(),
                    &diagnostics,
                );
            } else {
                print!(
                    "{}",
                    crate::query::format_human_with_overlay_and_sensitive(
                        &outcome,
                        &plugin_id,
                        &plugin_outcome.projections,
                        include_sensitive
                    )
                );
            }
            ExitCode::SUCCESS
        }
        Err(err) => ExitCode::from(query_error(&err).emit("canon query", json)),
    }
}

/// `base`, plus how to repair a `missing-provenance` violation when one is
/// among them (#64: editing a generated `.feature` drops the line).
pub(crate) fn with_provenance_fix(base: &str, missing_provenance: bool) -> String {
    if missing_provenance {
        format!(
            "{base}; for missing-provenance, {}{}",
            crate::served::gate_said(canon_fmt::PROVENANCE_FIX.to_string()),
            crate::served::within(".canon/specs")
        )
    } else {
        base.to_string()
    }
}

/// `canon format [<DIR>]`: validates the corpus under `DIR`, or under every
/// configured `specs.roots[]` entry when none is given. A relative `DIR`
/// resolves under `--repo` when that is given, else the current directory.
/// Exit 1 = violations, or a corpus with no file to check (`unverifiable`);
/// exit 2 = `DIR` is not a directory, or the configured roots cannot be read.
pub(crate) fn run_fmt(
    dir: Option<&std::path::Path>,
    repo: &crate::cli::RepoArgs,
    json: bool,
) -> ExitCode {
    let mut coverage = crate::coverage::Coverage::new();
    let mut report = canon_fmt::FmtReport::default();
    let mut check = |id: &str,
                     shown: String,
                     root: &std::path::Path,
                     coverage: &mut crate::coverage::Coverage| {
        let one = crate::fmt::run(root);
        coverage.root(id, shown, one.files_checked);
        report.files_checked += one.files_checked;
        report.violations.extend(one.violations);
    };
    if let Some(dir) = dir {
        let resolved = match repo.given() {
            Some(_) if !dir.is_absolute() => repo.join(dir),
            _ => dir.to_path_buf(),
        };
        // A corpus root that is not a directory holds no files to find wrong: it must not read as clean.
        if !resolved.is_dir() {
            let error = crate::read_cause::repo_io_error(format!("`{}` is not a directory, so there is no corpus to check", resolved.display()))
                .field("DIR").hint(atip::Hint::text(crate::served::or("pass the corpus directory, e.g. `canon format .canon/specs`, relative to the current directory or to --repo", "pass the corpus directory, e.g. `canon format .canon/specs`, relative to the repository's root")));
            return ExitCode::from(error.emit("canon format", json));
        }
        check("dir", dir.display().to_string(), &resolved, &mut coverage);
    } else {
        let roots = match crate::inventory::load_spec_roots(&repo.join("canon.yaml")) {
            Ok(roots) => roots,
            Err(err) => {
                let error = crate::read_cause::config_error(err.to_string()).hint(atip::Hint::text(format!("fix `specs.roots` in {}{}", crate::served::place("canon.yaml", "canon.yaml"), crate::served::or(" (`canon init-check` reports what is wrong), or pass the corpus directory: `canon format <DIR>`", ""))));
                return ExitCode::from(error.emit("canon format", json));
            }
        };
        for root in roots {
            let shown = root
                .root
                .strip_prefix(&**repo)
                .unwrap_or(&root.root)
                .display()
                .to_string();
            if root.root.is_dir() {
                check(root.id.as_str(), shown, &root.root, &mut coverage);
            } else {
                coverage.skip(
                    shown,
                    format!("spec root `{}` is not a directory", root.id.as_str()),
                );
            }
        }
    }
    coverage.count("files", report.files_checked);
    crate::say_raw!(json, "{}", crate::fmt::format_human(&report));
    let unverifiable = report.is_clean() && coverage.examined_nothing();
    let data = crate::fmt::format_json(&report, unverifiable);
    if unverifiable {
        let error = crate::coverage::unverifiable_error(
            "canon format",
            "0 files",
            "author a spec with `canon features create`, or pass the corpus directory: `canon format <DIR>`",
        );
        return ExitCode::from(error.emit_with_data_and_meta(
            "canon format",
            json,
            &data,
            coverage.meta(),
        ));
    }
    if report.is_clean() {
        if json {
            crate::json_out::data_with_meta("format", &data, coverage.meta());
        }
        ExitCode::SUCCESS
    } else {
        let missing_provenance = report
            .violations
            .iter()
            .any(|v| v.class == canon_fmt::FmtFailureClass::MissingProvenance);
        let hint = with_provenance_fix(
            "fix each violation named in data.violations, then run `canon format` again",
            missing_provenance,
        );
        let error = crate::cli_error::failed(
            "FORMAT_CHECK_FAILED",
            format!(
                "{} violation(s) in {} checked file(s)",
                report.violations.len(),
                report.files_checked
            ),
        )
        .hint(atip::Hint::text(hint));
        ExitCode::from(error.emit_with_data_and_meta("canon format", json, &data, coverage.meta()))
    }
}

/// `canon init [--repo <dir>] [--no-agents-md] [--policy <level> | --no-policy]` / `canon
/// init-check` (s19 P4, `crate::init`'s module doc):
/// `check_config: false` scaffolds a fresh repo, or on an existing
/// `canon.yaml` refreshes only the AGENTS.md block (see
/// `crate::init::run_init` for the exit codes); `check_config: true`
/// READ-ONLY validates an existing config instead (`2` on a missing
/// file, `0` when every present section parses clean, `1` when a
/// present section fails).
pub(crate) fn run_init(
    repo: &std::path::Path,
    check_config: bool,
    options: crate::init::InitOptions,
    json: bool,
) -> ExitCode {
    let code = if check_config {
        crate::init::run_check_config(repo, json)
    } else {
        crate::init::run_init(repo, options, json)
    };
    ExitCode::from(code)
}

/// A capability query, never validation (invariant 1): always
/// `ExitCode::SUCCESS`, mirroring `resolve_surface`'s own infallibility —
/// there is no corpus check here to fail against. `repo` is first resolved
/// via [`crate::context::resolve_repo_root`] (design D7, task 1.4) —
/// the `--repo`-omitted/`--repo .` nearest-`canon.yaml` ancestor walk —
/// before [`crate::context::resolve_surface`] ever reads it.
pub(crate) fn run_context(
    repo: &std::path::Path,
    json: bool,
    fields: Option<String>,
    role: Option<crate::role::Role>,
) -> ExitCode {
    let chosen = match crate::fields::choose("context", fields.as_deref(), None) {
        Ok(chosen) => chosen,
        Err(e) => return ExitCode::from(e.emit("canon context", json)),
    };
    let repo = crate::context::resolve_repo_root(repo);
    // `context` needs no canon.yaml: only a repo that has one can hold 0.27-era state.
    if repo.join("canon.yaml").is_file() {
        crate::legacy::announce(&repo);
    }
    let surface = crate::context::resolve_surface(&repo, crate::context::ContextOptions { role });
    if json {
        if let Some(chosen) = &chosen {
            chosen.activate();
        }
        crate::json_out::data("context", &surface);
    } else {
        let sections = chosen.as_ref().map(crate::fields::Chosen::paths);
        print!(
            "{}",
            crate::context::render_outline(&surface, sections.as_deref())
        );
    }
    ExitCode::SUCCESS
}

/// `canon retrieve` (S8 part2, design.md decision 3): once
/// `crate::retrieve::run` clears the `--role`/`--regime` usage
/// precondition, this ALWAYS exits `0` — a store outage or malformed
/// row degrades to empty guidance internally (`retrieve_guidance`'s own
/// fail-soft contract), never surfaced as a nonzero exit here. The
/// ONLY nonzero exit is the usage precondition itself (`--role`
/// disagreeing with `--regime`'s own leading segment), reported and
/// exiting `2` (mirrors `canon gate check`'s own 0-clean/1-red/2-usage
/// convention) — never reachable via `retrieve_guidance`, which has no
/// error channel at all (`crate::retrieve`'s own module doc).
pub(crate) fn run_retrieve(
    repo: &std::path::Path,
    role: &RoleId,
    regime: Option<&RegimeKey>,
    domain: Option<&str>,
    subject: Option<&SubjectId>,
    k: Option<usize>,
    json: bool,
) -> ExitCode {
    match crate::retrieve::run_scoped(repo, role, regime, domain, subject, k) {
        Ok(o) => {
            if json {
                let warnings: Vec<crate::json_out::Warning> = crate::retrieve::serving_note(&o)
                    .map(|note| crate::json_out::Warning::new("RETRIEVE_REGIME_FELL_BACK", note))
                    .into_iter()
                    .collect();
                crate::json_out::data_with_meta(
                    "retrieve",
                    &crate::retrieve::RetrieveReport(&o.guidance),
                    crate::json_out::warnings_meta(&warnings),
                );
            } else {
                print!("{}", crate::retrieve::format_human_scoped(role, &o));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            use crate::retrieve::RetrieveCliError as E;
            // How the call scopes the retrieval is its usage; only a regime key that cannot be derived is the retrieval's own failure.
            let error = match &e {
                E::NoScope => crate::cli_error::refused("INPUT_INVALID", e.to_string()).reason("VALIDATOR").field("/regime").expected(["--regime", "--domain"]).hint(atip::Hint::text("canon retrieve --for-role <ROLE> --domain <DOMAIN>")),
                E::ScopeConflict => crate::cli_error::refused("INPUT_INVALID", e.to_string()).reason("VALIDATOR").field(if domain.is_none() { "/subject" } else { "/regime" }).expected(["--regime", "--domain"]).hint(atip::Hint::text("pass --regime or --domain, not both")),
                E::SubjectWithoutDomain => crate::cli_error::refused("INPUT_INVALID", e.to_string()).reason("VALIDATOR").field("/subject").hint(atip::Hint::text("add --domain <DOMAIN>, or drop --subject")),
                E::RoleRegimeMismatch { .. } => crate::cli_error::refused("INPUT_INVALID", "the role segment of --regime is not the role --for-role names").reason("VALIDATOR").field("/regime").hint(atip::Hint::text(crate::served::or("pass the same role to --for-role and --regime (`canon regime-show` prints a valid key)", "pass the same role to --for-role and --regime"))),
                E::DerivationFailed { .. } => crate::cli_error::refused("RETRIEVE_INVALID", e.to_string()).hint(atip::Hint::text(crate::served::or("check --domain and --subject (`canon regime-show` prints a valid key) and that the repo directory has a usable name", "check --domain and --subject; if both are right, whoever runs the server checks the name of its repository directory"))),
            };
            ExitCode::from(error.emit("canon retrieve", json))
        }
    }
}

/// `canon regime-show` (S8 `s8-retrieve-before-task` whole-branch-review
/// fix): serialize + VALIDATE one canonical `regime_key` so shell hooks
/// route through the identical `canon_model::ids::regime_key`
/// normalizer the Rust write path uses, never a second derivation
/// (design decision 1). Prints the validated key and exits `0`; on a
/// malformed result (empty segment / bad `<hash>`, which `regime_key`
/// can still produce — see its doc) reports to stderr and exits `2`
/// with nothing on stdout, so the hook's own `|| exit 0` degrades it to
/// a silent no-op rather than passing a malformed `--regime` on.
pub(crate) fn run_regime_show(
    role: &str,
    repo: &str,
    area: &str,
    hash: &str,
    json: bool,
) -> ExitCode {
    if let Ok(valid) = RegimeKey::parse(regime_key(role, repo, area, hash)) {
        if json {
            crate::json_out::data(
                "regime-show",
                &crate::retrieve::RegimeShowReport {
                    regime_key: valid.as_str(),
                },
            );
        } else {
            println!("{}", valid.as_str());
        }
        ExitCode::SUCCESS
    } else {
        // The argument at fault: a segment that canonicalizing leaves empty, else the hash.
        let empty = |segment: &str| segment.chars().all(|c| c.is_whitespace() || c == '/');
        let field = if empty(role) {
            "--role-segment"
        } else if empty(repo) {
            "--repo-name"
        } else if empty(area) {
            "--area"
        } else {
            "--hash"
        };
        ExitCode::from(crate::cli_error::refused("INPUT_INVALID", format!("the regime key is not valid: `{field}` is empty once canonicalized, or the hash is not one")).reason("INVALID_VALUE").field(field).hint(atip::Hint::text("a regime key is <role>/<repo>/<area>/<hash>; `canon schema regime-show` lists the inputs")).emit("canon regime-show", json))
    }
}

/// `canon report` (S9 part2, tasks.md 3.1): resolves `--repo` +
/// `canon-report`'s `Roots` (`crate::report::resolve_inputs`) then
/// dispatches to exactly one of `canon-report`'s three library entry
/// points — never reimplements any of them (module doc of
/// `crate::report`). `--snapshot <dir>` takes priority when given
/// (module doc of the `Report` clap variant); otherwise `--check`
/// surfaces `canon_report::CheckOutcome::exit_code()` UNCHANGED (`0`
/// no-drift / `1` `MISSING`/`DRIFT`, design D2); the flagless default
/// writes the report. The report reads every record kind directly (the
/// ledger, `.canon/progress.db` and `.canon/learn`), so it has nothing to warn about.
pub(crate) fn run_report(
    repo: &std::path::Path,
    check: bool,
    snapshot_dir: Option<&std::path::Path>,
    json: bool,
) -> ExitCode {
    let command = if check {
        "canon report check"
    } else if snapshot_dir.is_some() {
        "canon report snapshot"
    } else {
        "canon report build"
    };
    // A present but unusable `canon.yaml` is a usage error (exit 2),
    // the same refusal every command that opens the records makes —
    // never a report of the default ledger.
    let (repo, inputs) = match crate::report::resolve_inputs(repo) {
        Ok(resolved) => resolved,
        Err(err) => {
            return ExitCode::from(err.to_cli_error().emit(command, json));
        }
    };

    if let Some(dir) = snapshot_dir {
        // The snapshot is written into `dir` (created when absent): a directory that cannot take it is refused first.
        if let Some(code) =
            crate::write_mode::refuse_unwritable(&[dir], "canon report snapshot", json)
        {
            return ExitCode::from(code);
        }
        return match crate::report::snapshot(&inputs, dir) {
            Ok(manifest) => {
                crate::say!(json, "canon report snapshot: wrote {} table(s) to {}", manifest.tables.len(), dir.display());
                if json {
                    let tables: Vec<_> = manifest.tables.iter().map(|t| crate::report::SnapshotTable { table: &t.table, file: &t.file }).collect();
                    crate::json_out::data("report snapshot", &crate::report::ReportSnapshotReport { directory: dir.display().to_string(), tables });
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                ExitCode::from(crate::cli_error::failed("REPORT_FAILED", err.to_string()).hint(atip::Hint::text("check that the ledger is readable (`canon gate check` shows its state), then run the command again")).emit("canon report snapshot", json))
            }
        };
    }

    let report_path = crate::report::default_report_path(&repo);

    if check {
        return match canon_report::check_report(&inputs, &report_path) {
            Ok(outcome) => {
                crate::say_err!(json, "{}", outcome.message(&report_path));
                let state = match outcome {
                    canon_report::CheckOutcome::NoDrift => "fresh",
                    canon_report::CheckOutcome::Missing => "missing",
                    canon_report::CheckOutcome::Drift => "drift",
                };
                let data = crate::report::ReportCheckReport { state, path: report_path.display().to_string() };
                if outcome.exit_code() == 0 {
                    if json {
                        crate::json_out::data("report check", &data);
                    }
                    ExitCode::SUCCESS
                } else {
                    let error = crate::cli_error::failed("REPORT_CHECK_FAILED", format!("the report is {state}")).reason("STALE").hint(atip::Hint::text("regenerate it with `canon report build`"));
                    ExitCode::from(error.emit_with_data("canon report check", json, &data))
                }
            }
            Err(err) => {
                ExitCode::from(crate::cli_error::failed("REPORT_FAILED", err.to_string()).hint(atip::Hint::text("check that the ledger is readable (`canon gate check` shows its state), then run the command again")).emit("canon report check", json))
            }
        };
    }

    match crate::report::build(&inputs, &report_path) {
        Ok(_content) => {
            crate::say!(json, "canon report build: wrote {}", report_path.display());
            if json {
                crate::json_out::data("report build", &crate::report::ReportBuildReport { path: report_path.display().to_string() });
            }
            ExitCode::SUCCESS
        }
        Err(crate::report::BuildError::Unavailable(error)) => ExitCode::from(error.emit("canon report build", json)),
        Err(err) => {
            ExitCode::from(crate::cli_error::failed("REPORT_FAILED", err.to_string()).hint(atip::Hint::text("check that the ledger is readable (`canon gate check` shows its state), then run the command again")).emit("canon report build", json))
        }
    }
}

/// `canon dashboard` (S9 part3, tasks.md 6.1): resolves + (re)generates
/// the snapshot and binds the static server (`crate::dashboard::prepare`,
/// module doc for the default-vs-explicit `--snapshot` rule), then serves
/// forever — this subcommand never returns on success; the process exits
/// only via the standard SIGINT/SIGTERM default handler (no signal
/// handling installed, matching every other local dev-server tool).
pub(crate) fn run_dashboard(
    repo: &std::path::Path,
    snapshot: Option<&std::path::Path>,
    port: u16,
    json: bool,
) -> ExitCode {
    match crate::dashboard::prepare(repo, snapshot, port) {
        Ok(bound) => {
            crate::say!(
                json,
                "canon dashboard: app       = {}",
                bound.app.describe()
            );
            crate::say!(
                json,
                "canon dashboard: snapshot  = {}",
                bound.snapshot_dir.display()
            );
            let mut warnings = Vec::new();
            if let crate::dashboard::SnapshotState::Unavailable { reason, fix } = &bound.snapshot {
                let warning = format!(
                    "{reason}; the panels page says so instead of showing panels; to fix it: {fix}"
                );
                crate::say_err!(json, "canon dashboard: warning: {warning}");
                warnings.push(crate::json_out::Warning::new(
                    "DASHBOARD_SNAPSHOT_UNAVAILABLE",
                    warning,
                ));
            }
            crate::say!(json, "canon dashboard: briefs    = {}", bound.briefs_url());
            crate::say!(json, "canon dashboard: serving {}", bound.url());
            if json {
                // The one document: where it serves. The server then runs until the process is stopped.
                let data = crate::dashboard::DashboardReport {
                    url: bound.url(),
                    briefs_url: bound.briefs_url(),
                    app: bound.app.describe(),
                    snapshot: bound.snapshot_dir.display().to_string(),
                    snapshot_available: bound.snapshot == crate::dashboard::SnapshotState::Ready,
                };
                crate::json_out::data_with_meta(
                    "dashboard",
                    &data,
                    crate::json_out::warnings_meta(&warnings),
                );
            }
            bound.serve_forever();
            ExitCode::SUCCESS
        }
        Err(err) => ExitCode::from(err.to_cli_error().emit("canon dashboard", json)),
    }
}

/// Prints one query document as the envelope: the page state goes into `meta`,
/// beside the command's `warnings`.
fn print_query(
    report: &crate::query::QueryReport,
    page: Option<&crate::paging::PageMeta>,
    warnings: &[crate::json_out::Warning],
) {
    let mut meta = serde_json::Map::new();
    if let Some(page) = page {
        page.insert_into(&mut meta);
    }
    if !warnings.is_empty() {
        meta.insert(
            "warnings".to_string(),
            serde_json::to_value(warnings).expect("warnings serialize"),
        );
    }
    let meta = if meta.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::Value::Object(meta)
    };
    crate::json_out::data_with_meta("query", report, meta);
}

/// `canon completion <SHELL>`: text mode prints the script itself, so
/// `canon completion zsh > _canon` is the whole installation; `--json`
/// envelopes it as `{shell, script}`.
pub(crate) fn run_completion(shell: crate::cli::CompletionShell, json: bool) -> ExitCode {
    let report = crate::completion::script(shell);
    if json {
        crate::json_out::data("completion", &report);
    } else {
        std::print!("{}", report.script);
    }
    ExitCode::SUCCESS
}
