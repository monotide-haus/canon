//! `canon-report [--check] [--out <path>] [--repo <dir>] [--git-root
//! <dir>] [--learn-root <dir>]` — a thin `[[bin]]`
//! entry over the library API (`lib fn + a thin [[bin]]`, S9
//! assignment #2). The FUTURE `canon-cli` `canon report` arm (part2,
//! deferred — canon-cli is mid-edit by a sibling change now) wires
//! `canon.yaml`-driven path resolution onto the exact same
//! [`canon_report::report`]/[`canon_report::write_report`]/
//! [`canon_report::check_report`] calls this binary makes directly;
//! this bin exists so the crate is independently runnable/testable
//! before that wiring lands, never as a competing entry point once it
//! does.
//!
//! No `clap`/argument-parsing dependency: five plain flags, hand-parsed
//! (mirrors `crates/canon-model/src/bin/xtask.rs`'s own no-framework
//! precedent for a small internal tool).

use std::path::PathBuf;
use std::process::ExitCode;

use canon_report::{ReportInputs, Roots, check_report, write_report};

struct Args {
    check: bool,
    out: PathBuf,
    repo_root: PathBuf,
    git_root: PathBuf,
    learn_root: PathBuf,
}

fn parse_args() -> Args {
    let mut check = false;
    let mut repo_root = PathBuf::from(".");
    let mut out: Option<PathBuf> = None;
    let mut git_root: Option<PathBuf> = None;
    let mut learn_root: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check = true,
            "--out" => out = args.next().map(PathBuf::from),
            "--repo" => repo_root = args.next().map(PathBuf::from).unwrap_or(repo_root),
            "--git-root" => git_root = args.next().map(PathBuf::from),
            "--learn-root" => learn_root = args.next().map(PathBuf::from),
            other => {
                eprintln!("canon-report: unrecognized argument {other:?}");
                std::process::exit(2);
            }
        }
    }

    let git_root = git_root.unwrap_or_else(|| repo_root.join(canon_model::paths::LEDGER_DIR));
    let learn_root = learn_root.unwrap_or_else(|| repo_root.join(canon_model::paths::LEARN_DIR));
    let out = out.unwrap_or_else(|| repo_root.join(canon_report::render::DEFAULT_REPORT_PATH));

    Args {
        check,
        out,
        repo_root,
        git_root,
        learn_root,
    }
}

fn main() -> ExitCode {
    let args = parse_args();
    if let Err(found) = canon_store::storage::require_current_progress_db(&args.repo_root) {
        eprintln!(
            "canon-report: {}",
            canon_store::tier::progress_renamed_text(&found)
        );
        return ExitCode::from(2);
    }
    let progress_db = args.repo_root.join(canon_store::storage::PROGRESS_DB);
    let inputs = ReportInputs::new(
        args.repo_root,
        Roots::new(args.git_root, args.learn_root).with_progress_db(Some(progress_db)),
    );

    if args.check {
        match check_report(&inputs, &args.out) {
            Ok(outcome) => {
                eprintln!("{}", outcome.message(&args.out));
                ExitCode::from(
                    u8::try_from(outcome.exit_code()).expect("check exit code is 0 or 1"),
                )
            }
            Err(e) => {
                eprintln!("canon-report --check: {e}");
                ExitCode::FAILURE
            }
        }
    } else {
        match write_report(&inputs, &args.out) {
            Ok(_content) => {
                eprintln!("canon report: wrote {}", args.out.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("canon-report: {e}");
                ExitCode::FAILURE
            }
        }
    }
}
