//! Running a parsed command line: [`run`] matches the top-level [`Command`]
//! and hands each group to its own module; [`entry`] holds what `main` needs
//! around the parse (usage errors, the missing-config refusal, SIGPIPE).

pub mod adapter;
pub mod artifacts;
pub mod brief;
pub mod change;
pub mod context_pack;
pub mod demo;
pub mod dispatch;
pub mod divergence;
pub mod entry;
pub mod evidence;
pub mod feature;
pub mod finding;
pub mod gate;
pub mod ingest;
pub mod inventory;
pub mod ledger;
pub mod plugin;
pub mod policy;
pub mod prompt;
pub mod regime;
pub mod remote;
pub mod report;
pub mod review;
pub mod scenario;
pub mod skills;
pub mod strategy;
pub mod subject;
pub mod task;
pub mod text;
mod top;
pub mod workflow;
pub mod works;

use crate::cli::top::{
    CompletionArgs, ContextArgs, DashboardArgs, FormatArgs, InitArgs, InitCheckArgs, MigrateArgs,
    MigrateRevertArgs, PurgeArgs, RetrieveArgs, SelftestArgs, StatusArgs,
};
use crate::cli::{Cli, Command};
use crate::cli_error::CliErrorExt as _;
use canon_model::RoleId;
use std::process::ExitCode;
use top::{
    run_completion, run_context, run_dashboard, run_fmt, run_init, run_query, run_regime_show,
    run_report, run_retrieve,
};

pub fn run(cli: Cli) -> ExitCode {
    let declared_role = cli.declared_role;
    if matches!(cli.command, Command::Dashboard(_)) {
        entry::set_sigpipe(false);
    }
    // These record what they saw of the code and write records and `.canon/` files alone, so each computes the working
    // tree's code once (#362). A command that may write a code file (`tasks done`, `init`, `migrate`, `skills install`)
    // or that serves for as long as it runs (`dashboard`) is not named here and reads the files every time it asks.
    let _one_reading = matches!(
        cli.command,
        Command::Brief { .. }
            | Command::CiRuns { .. }
            | Command::Evidence { .. }
            | Command::Review { .. }
            | Command::Finding { .. }
            | Command::Divergence { .. }
            | Command::Subject { .. }
    )
    .then(crate::git_rev::hold_one_reading);
    match cli.command {
        Command::Policy { action } => policy::run(action),
        Command::DemoInit(args) => demo::run(crate::cli::DemoCommand::Init(args)),
        Command::DemoReview(args) => demo::run(crate::cli::DemoCommand::Review(args)),
        Command::ContextPack { action } => context_pack::run(action),
        Command::AdapterValidate(args) => adapter::run(crate::cli::AdapterCommand::Validate(args)),
        Command::AdapterAuthorize(args) => {
            adapter::run(crate::cli::AdapterCommand::Authorize(args))
        }
        Command::Prompt { action } => prompt::run(action),
        Command::Feature { action } => feature::run(action),
        Command::Scenario { action } => scenario::run(action),
        Command::Subject { action } => subject::run(action),
        Command::Change { action } => change::run(action),
        Command::Brief { action } => brief::run(action),
        Command::Text { action } => text::run_text(action),
        Command::File { action } => text::run_file(action),
        Command::Item { action } => match action {
            crate::cli::ItemCommand::List(args) => {
                ExitCode::from(crate::works::items::run_list(&args))
            }
            crate::cli::ItemCommand::Replace(args) => {
                ExitCode::from(crate::items::replace::run_replace(&args))
            }
            crate::cli::ItemCommand::Defer(args) => {
                ExitCode::from(crate::items::defer::run_defer(&args))
            }
            crate::cli::ItemCommand::Mark(args) => {
                ExitCode::from(crate::items::mark::run_mark(&args))
            }
        },
        Command::Directive { action } => match action {
            crate::cli::DirectiveCommand::Register(args) => {
                ExitCode::from(crate::directives::register::run(&args))
            }
            crate::cli::DirectiveCommand::List(args) => {
                ExitCode::from(crate::directives::list::run_list(&args))
            }
            crate::cli::DirectiveCommand::Get(args) => {
                ExitCode::from(crate::directives::list::run_get(&args))
            }
            crate::cli::DirectiveCommand::Mark(args) => {
                ExitCode::from(crate::directives::mark::run_mark(&args))
            }
            crate::cli::DirectiveCommand::MigrateLinks(args) => {
                ExitCode::from(crate::directives::migrate_links::run(&args))
            }
        },
        Command::Work { action } => works::run(action),
        Command::WorksIndex(args) => works::run_index(&args),
        Command::WorksImport(args) => works::run_import(&args),
        Command::WorksBackup(args) => works::run_backup(&args),
        Command::Inventory { action } => inventory::run(action),
        Command::Gate { action } => gate::run(action),
        Command::Evidence { action } => evidence::run(*action),
        Command::CiRuns { action } => match action {
            crate::cli::CiRunsCommand::Add(args) => ExitCode::from(crate::ci_runs::run_add(&args)),
        },
        Command::Artifacts { action } => artifacts::run(action),
        Command::Finding { action } => finding::run(action),
        Command::Workflow { action } => workflow::run(action),
        Command::Roadmap { action } => match action {
            crate::cli::RoadmapCommand::Check(args) => {
                let repo = args
                    .repo
                    .repo
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new("."));
                crate::roadmap::run_check(repo, args.strict, args.json)
            }
        },
        Command::Milestone { action } => match action {
            crate::cli::MilestoneCommand::List(args) => {
                ExitCode::from(crate::roadmap::milestones::run_list(&args))
            }
            crate::cli::MilestoneCommand::Get(args) => {
                ExitCode::from(crate::roadmap::milestones::run_get(&args))
            }
            crate::cli::MilestoneCommand::Reschedule(args) => {
                ExitCode::from(crate::roadmap::events::run_reschedule(&args))
            }
            crate::cli::MilestoneCommand::Health(args) => {
                ExitCode::from(crate::roadmap::events::run_health(&args))
            }
        },
        Command::Graph { action } => match action {
            crate::cli::GraphCommand::Audit(args) => ExitCode::from(crate::graph_audit::run(&args)),
        },
        Command::Docs { action } => match action {
            crate::cli::DocsCommand::Check(args) => ExitCode::from(crate::docs_check::run(&args)),
            crate::cli::DocsCommand::Number(args) => ExitCode::from(crate::docs_number::run(&args)),
        },
        Command::Records { action } => match action {
            crate::cli::RecordsCommand::Missing(args) => ExitCode::from(crate::missing::run(&args)),
        },
        Command::Review { action } => review::run(action),
        Command::Divergence { action } => divergence::run(action),
        Command::IngestRecords(args) => ingest::run(crate::cli::IngestCommand::Records(args)),
        Command::IngestPlans(args) => ingest::run(crate::cli::IngestCommand::Plans(args)),
        Command::Strategy { action } => strategy::run(action),
        Command::Task { action } => task::run(action),
        Command::RegimeShow(args) => regime::run(crate::cli::RegimeCommand::Show(args)),
        Command::Report { action } => report::run(action),
        Command::Dispatch { action } => dispatch::run(action),
        Command::Plugin { action } => plugin::run(action),
        Command::SkillsInstall(args) => skills::run(crate::cli::SkillsCommand::Install(args)),
        Command::SkillsCheck(args) => skills::run(crate::cli::SkillsCommand::Check(args)),
        Command::SkillsDoctor(args) => skills::run(crate::cli::SkillsCommand::Doctor(args)),
        Command::Ledger { action } => ledger::run(action),
        Command::Login(args) => remote::login(&args),
        Command::Logout(args) => remote::logout(&args),
        Command::Query(args) => run_query(args),
        Command::Search(args) => crate::search::run_search(args),
        Command::Trace(args) => crate::search::run_trace(args),
        Command::Export(args) => ExitCode::from(crate::retention::run_export(args)),
        Command::Purge(PurgeArgs {
            kind,
            before,
            safety,
            repo,
            json,
            ..
        }) => ExitCode::from(crate::retention::run_purge(
            &repo,
            kind,
            before,
            &safety.mode(),
            json,
        )),
        Command::Format(FormatArgs { dir, repo, json }) => run_fmt(dir.as_deref(), &repo, json),
        Command::Context(ContextArgs { repo, json, fields }) => {
            run_context(&repo, json, crate::cli::fields_text(&fields), declared_role)
        }
        Command::Status(StatusArgs { repo, json, fields }) => ExitCode::from(crate::status::run(
            &repo,
            json,
            crate::cli::fields_text(&fields).as_deref(),
        )),
        Command::Board(args) => ExitCode::from(crate::board::run(&args)),
        Command::Init(InitArgs {
            repo,
            no_agents_md,
            policy,
            no_policy,
            harness,
            no_harness,
            language,
            dry_run,
            json,
            ..
        }) => {
            let policy =
                (!no_policy).then(|| policy.unwrap_or(crate::policy_level::PolicyLevel::Strict));
            let skills = match crate::skills::harness_flags(&harness, no_harness) {
                Ok(Some(providers)) => crate::init::SkillsChoice::Providers(providers),
                Ok(None) => crate::init::SkillsChoice::Detected,
                Err(err) => {
                    return ExitCode::from(skills::skills_error(&err).emit("canon init", json));
                }
            };
            run_init(
                &repo,
                false,
                crate::init::InitOptions {
                    agents_md: !no_agents_md,
                    policy,
                    skills,
                    language,
                    dry_run: dry_run.dry_run,
                },
                json,
            )
        }
        Command::InitCheck(InitCheckArgs { repo, json }) => run_init(
            &repo,
            true,
            crate::init::InitOptions {
                agents_md: true,
                policy: Some(crate::policy_level::PolicyLevel::Strict),
                skills: crate::init::SkillsChoice::Detected,
                language: None,
                dry_run: false,
            },
            json,
        ),
        Command::Migrate(MigrateArgs {
            repo,
            safety,
            json,
            relayed_via,
            relay_ref,
            actor,
            approver,
            note,
            abort,
            prune_backup,
            restore_progress,
        }) => {
            let root = crate::context::resolve_repo_root(&repo);
            if abort {
                return ExitCode::from(crate::migrate_058b::run_abort(&root, json));
            }
            if prune_backup {
                return ExitCode::from(crate::migrate_058b::run_prune_backup(&root, json));
            }
            if restore_progress {
                return ExitCode::from(crate::migrate_058b::run_restore_progress(&root, json));
            }
            ExitCode::from(crate::migrate::run(
                &repo,
                &safety.mode(),
                crate::migrate::RelayArgs {
                    via: relayed_via,
                    relay_ref,
                    actor,
                    approver,
                    note,
                },
                json,
            ))
        }
        Command::MigrateRevert(MigrateRevertArgs {
            repo,
            safety,
            backup,
            json,
        }) => ExitCode::from(crate::migrate_names::run_revert(
            &repo,
            backup.as_deref(),
            &safety.mode(),
            json,
        )),
        Command::Retrieve(RetrieveArgs {
            for_role,
            regime,
            domain,
            subject_id,
            limit,
            repo,
            json,
        }) => run_retrieve(
            &repo,
            &for_role,
            regime.as_ref(),
            domain.as_deref(),
            subject_id.as_ref(),
            limit,
            json,
        ),
        Command::Dashboard(DashboardArgs {
            repo,
            snapshot,
            port,
            json,
            ..
        }) => run_dashboard(&repo, snapshot.as_deref(), port, json),
        Command::Selftest(SelftestArgs { suite, json }) => {
            crate::selftest::run_selftest(suite.as_deref(), json)
        }
        Command::Completion(CompletionArgs { shell, json }) => run_completion(shell, json),
    }
}

/// The attribution `--role` a record carries: the flag, else the declared
/// role (`--as` / `CANON_ROLE`); required only when neither is set (0.28).
fn record_role(
    flag: Option<RoleId>,
    repo: &std::path::Path,
    command: &str,
    json: bool,
) -> Result<RoleId, ExitCode> {
    use crate::role::Role;
    if let Some(role) = flag {
        crate::role::warn_if_unknown(&role, &crate::context::resolve_repo_root(repo));
        return Ok(role);
    }
    match Role::current(None) {
        Some(role) => Ok(RoleId::parse(role.as_str()).expect("a role name is a valid role id")),
        None => Err(ExitCode::from(
            crate::cli_error::refused("INPUT_INVALID", "the following required argument was not provided: --role <ROLE>").reason("MISSING_ARGUMENT")
                .expected(crate::spec::argument_names(&crate::spec::op_id(command.trim_start_matches("canon "))))
                .field("/role").hint(atip::Hint::text("pass --role <planner|implementer|reviewer|orchestrator>, or declare the role you act as with --as <role> (or CANON_ROLE)"))
                .emit(command, json),
        )),
    }
}
