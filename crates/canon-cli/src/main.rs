//! `canon` — the single entrypoint binary. The command tree is
//! `canon_cli::cli`; running a parsed command is `canon_cli::run`.

use std::ffi::OsString;
use std::process::ExitCode;

use canon_cli::cli::{self, Cli};
use canon_cli::cli_error::CliErrorExt as _;
use canon_cli::input::Read;
use canon_cli::run::entry::{refuse_without_config, set_sigpipe, usage_error};
use clap::FromArgMatches;

/// Where to report a bug: the message of an `INTERNAL` error names it.
const ISSUES: &str = "https://github.com/monotide-haus/canon/issues";

/// musl's allocator is slow for canon's allocation pattern; a musl build (the static Linux release binary) allocates through jemalloc instead.
/// Other targets keep the system allocator and do not depend on the crate.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() -> ExitCode {
    set_sigpipe(true);
    install_panic_hook();
    let args: Vec<OsString> = std::env::args_os().collect();
    let code = if args
        .get(1)
        .is_some_and(|word| word == canon_cli::input::BATCH_WORKER)
    {
        canon_cli::input::serve_batch(answer)
    } else {
        answer(args)
    };
    #[cfg(debug_assertions)]
    count_reads_for_test();
    code
}

/// One call, from its command line (program first) to its exit status.
fn answer(args: Vec<OsString>) -> ExitCode {
    // A bug must not end the process with Rust's exit 101 and a backtrace on stderr: it is the `INTERNAL`
    // error (exit 1), in the JSON envelope when `--json` is in argv.
    if let Ok(code) = std::panic::catch_unwind(move || run(args)) {
        code
    } else {
        let message = PANIC
            .lock()
            .map(|mut slot| slot.take())
            .ok()
            .flatten()
            .unwrap_or_else(|| "a panic with no message".to_string());
        let error = canon_cli::cli_error::failed("INTERNAL", format!("canon hit a bug: {message}"))
            .hint(atip::Hint::text(format!(
                "report it at {ISSUES} with the command line you ran and this message"
            )));
        ExitCode::from(error.emit("canon", atip::argv_wants_json()))
    }
}

/// The tests' count of what each process of a call read: a debug build appends its process id and the number of record
/// files it read under `CANON_TEST_READS_UNDER` to the file `CANON_TEST_READS_TO` names, as it ends.
#[cfg(debug_assertions)]
fn count_reads_for_test() {
    use std::io::Write as _;
    let (Some(under), Some(to)) = (
        std::env::var_os("CANON_TEST_READS_UNDER"),
        std::env::var_os("CANON_TEST_READS_TO"),
    ) else {
        return;
    };
    let files = canon_store::git_tier::reads_under(std::path::Path::new(&under)).files;
    let line = format!("{} {files}\n", std::process::id());
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(to)
        .and_then(|mut file| file.write_all(line.as_bytes()))
        .expect("the count of reads is written");
}

/// What the panic hook saw, for the `INTERNAL` error `main` prints.
static PANIC: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Keeps a panic on the main thread off stderr (the error `main` prints carries it); a panic on
/// another thread (the dashboard's) is reported as Rust does.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    let main_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() != main_thread {
            default(info);
            return;
        }
        let payload = info.payload();
        let text = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic with no message".to_string());
        let at = info
            .location()
            .map_or_default(|location| format!(" at {}:{}", location.file(), location.line()));
        if let Ok(mut slot) = PANIC.lock() {
            *slot = Some(format!("{text}{at}"));
        }
    }));
}

/// `--json` anywhere before the first `--` is moved to the end of the words before it, so the leaf
/// that takes it sees it wherever the caller put it (`canon --json status`, `canon status --json`).
fn relocate_json(args: Vec<OsString>) -> Vec<OsString> {
    // `canon help <command>` explains a command in text; `--json` there is not a word to explain.
    if args
        .iter()
        .skip(1)
        .take_while(|arg| *arg != "--")
        .find(|arg| !arg.to_string_lossy().starts_with('-'))
        .is_some_and(|word| word == "help")
    {
        return args.into_iter().filter(|arg| arg != "--json").collect();
    }
    let end = args
        .iter()
        .skip(1)
        .position(|arg| arg == "--")
        .map_or(args.len(), |at| at + 1);
    if !args[1..end].iter().any(|arg| arg == "--json") {
        return args;
    }
    let mut moved: Vec<OsString> = args[..end]
        .iter()
        .filter(|arg| *arg != "--json")
        .cloned()
        .collect();
    moved.push(OsString::from("--json"));
    moved.extend(args[end..].iter().cloned());
    moved
}

fn run(args: Vec<OsString>) -> ExitCode {
    #[cfg(debug_assertions)]
    assert!(
        std::env::var_os("CANON_TEST_PANIC").is_none()
            && std::env::var_os("CANON_TEST_PANIC_ARG").is_none_or(|word| !args.contains(&word)),
        "CANON_TEST_PANIC asked for a panic"
    );
    let mut command = cli::command();
    command.build();
    let args = canon_cli::run::entry::hoist_tool_wide_options(&command, relocate_json(args));
    // ATIP-0034 3.2: the command line parses, then `atip::input::read` merges it with `--input`, fills the environment and the
    // defaults, and validates the document (required, types, domains, constraints).
    let (relaxed, first) = match canon_cli::validators::parse(args.clone()) {
        Ok(parsed) => parsed,
        Err(code) => return code,
    };
    let argv = match canon_cli::input::read(&command, &relaxed, &first, args[0].clone()) {
        Read::One(argv) => argv,
        Read::Exit(code) => return code,
    };
    // The request, written back as a command line, parses on the real tree for the typed arguments the handlers read.
    let mut matches = match command.try_get_matches_from_mut(argv) {
        Ok(matches) => matches,
        Err(error) => {
            canon_cli::run::entry::record_context(&command, &first);
            return usage_error(&error);
        }
    };
    canon_cli::run::entry::record_context(&command, &matches);
    let parsed = matches.clone();
    let given = canon_cli::call::get().map_or_default(|call| call.given.clone());
    // The crate's commands (`schema`, `skills list`, `skills get`) are no variant of canon's derived tree: they answer from the matches.
    // `canon schema` does not read `CANON_ROLE` at all (ATIP-0035 2): only its `--as` declares a role there. `skills` never fails on
    // the role: a bad `CANON_ROLE` is a warning there.
    let declared = parsed
        .get_one::<canon_cli::role::Role>("declared_role")
        .copied();
    match parsed.subcommand() {
        Some(("schema", sub)) => {
            canon_cli::role::init_flag_only(declared);
            return ExitCode::from(canon_cli::schema::run(sub, declared));
        }
        Some(("skills", sub)) => {
            if let Some(error) = canon_cli::role::declare(declared) {
                canon_cli::json_out::warn("UNKNOWN_ROLE_IGNORED", error.message().to_string());
            }
            return canon_cli::run::skills::run_builtin(sub);
        }
        _ => {}
    }
    let cli = match Cli::from_arg_matches_mut(&mut matches) {
        Ok(cli) => cli,
        Err(error) => return usage_error(&error.format(&mut command.clone())),
    };
    // The role is resolved before any command runs. An unknown `CANON_ROLE` is a check that depends on an environment value, so it is a
    // validator and answers after the others (spec 10.8.1). `canon context` never fails on the role: a bad `CANON_ROLE` is a warning there.
    let unknown_role = canon_cli::role::declare(cli.declared_role).and_then(|error| {
        if matches!(&cli.command, canon_cli::cli::Command::Context(_)) {
            canon_cli::json_out::warn("UNKNOWN_ROLE_IGNORED", error.message().to_string());
            return None;
        }
        Some(error)
    });
    // The validators (ATIP-0023 1.1) answer before any precondition or state read.
    if let Some(code) = canon_cli::validators::check(&cli, &command, &parsed, &given) {
        return code;
    }
    if let Some(error) = unknown_role {
        return ExitCode::from(error.emit("canon", atip::argv_wants_json()));
    }
    // Before canon.yaml is read: a newer canon may also have added a key to it.
    if let Some(code) = canon_cli::migrate_058b::refuse_if_newer_format(&parsed) {
        return code;
    }
    if let Some(code) = refuse_without_config(&command, &parsed) {
        return code;
    }
    if let Some(code) = canon_cli::old_layout::refuse_write(&command, &parsed) {
        return code;
    }
    if let Some(code) = canon_cli::migrate_058b::refuse_if_unmigrated(&command, &parsed) {
        return code;
    }
    // The repository write lock (atip/1 12.7): a committed destructive command holds it from before it recomputes its plan to its
    // last effect, and every other leaf that writes what a plan reads holds it while it writes (`write_lock::POLICY`). It is
    // released when the run ends, so the plan cannot change between the check of its digest and the effects.
    let write_lock = match canon_cli::write_lock::hold_for_call(&command, &parsed) {
        Ok(hold) => hold,
        Err(code) => return code,
    };
    // ATIP-0043 1 idempotency key: checked under `PLAN_LOCK` before any remote sync or write so
    // repeats replay verbatim with zero side effects, payload mismatches refuse with
    // `IDEMPOTENCY_KEY_CONFLICT` at `/idempotencyKey`, and concurrent calls serialize on `PLAN_LOCK`.
    let idempotency_pending = match canon_cli::idempotency::begin(&command, &parsed) {
        canon_cli::idempotency::Outcome::Unused => None,
        canon_cli::idempotency::Outcome::Proceed(pending) => Some(pending),
        canon_cli::idempotency::Outcome::Replay(code) => return code,
        canon_cli::idempotency::Outcome::Refused(code) => {
            if let Some(hold) = write_lock {
                hold.leave_no_trace();
            }
            return code;
        }
    };
    // Remote mode (0.51): refuse what it does not do, make the copy ready, and open a records write; a local-mode repository
    // is untouched. An open write runs in a child, and its answer is printed once its records are on the server
    // (`remote::write::run_call`).
    if let Err(code) = canon_cli::remote::write::begin_for_call(&command, &parsed) {
        if let Some(hold) = write_lock {
            hold.leave_no_trace();
        }
        return code;
    }
    // In remote mode that may just have brought records of a newer format into the copy.
    if let Some(code) = canon_cli::migrate_058b::refuse_if_newer_format(&parsed) {
        canon_cli::remote::access::go_home();
        if let Some(hold) = write_lock {
            hold.leave_no_trace();
        }
        return code;
    }
    let line = || canon_cli::input::child_line(&command, &parsed, &args);
    let code = canon_cli::remote::write::run_call(line).unwrap_or_else(|| {
        let code = canon_cli::run::run(cli);
        if code == ExitCode::SUCCESS && (write_lock.is_some() || canon_cli::remote::child()) {
            canon_cli::migrate_058b::ensure_format_marker_if_clean_for_call(&parsed);
        }
        code
    });
    canon_cli::remote::access::go_home();
    canon_cli::remote::write::answered();
    if code == ExitCode::SUCCESS {
        if let Some(pending) = idempotency_pending {
            if let Err(err) = pending.commit(canon_cli::json_out::take_last_success_envelope()) {
                if !atip::json_mode() {
                    eprintln!("warning: could not persist idempotency receipt: {err}");
                }
            }
        }
    }
    // The tests' way to keep the lock held past the last effect, to see another writer wait for it and a killed holder release it.
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("CANON_TEST_HOLD_AFTER_RUN_MS")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(millis));
    }
    // A refusal makes no effect (spec 8.2): a call that took the lock by making its file takes the file back when it ended refused.
    if code != ExitCode::SUCCESS {
        if let Some(hold) = write_lock {
            hold.leave_no_trace();
        }
    }
    code
}
