//! The validators of the command tree (ATIP-0023 1.1): the stateless checks of a request that the catalog declares in
//! `canon schema <operation>` as `validators`. They run for every request, after `atip::input::read` validated its input
//! document and BEFORE any precondition (`CONFIG_REQUIRED`, `LAYOUT_MIGRATION_REQUIRED`) or state read, so a request they
//! refuse is refused the same way in an empty directory. The checks themselves sit next to the command that owns them
//! (`check_*`, each taking the parsed arguments and nothing else: no repository, no environment that is not an argument, no
//! file); this module only runs them, in one place, in front of the handlers, which do not call them again.
//!
//! A refusal is `INPUT_INVALID` with reason `INVALID_VALUE` when the validator reads one argument and `VALIDATOR` when it reads
//! several (unless the check names a code or reason of its own), and its `field` is an argument the request gave
//! (ATIP-0002 1.1): an argument the environment filled, or one left out, is no member of the input document.

use std::process::ExitCode;

use serde_json::{Map, Value};

use crate::cli::DivergenceCliCommand;
use crate::cli::brief::BriefCommand;
use crate::cli::change::ChangeCommand;
use crate::cli::evidence::EvidenceCommand;
use crate::cli::feature::FeatureCommand;
use crate::cli::finding::FindingCommand;
use crate::cli::milestones::MilestoneCommand;
use crate::cli::policy::PolicyCommand;
use crate::cli::review::ReviewCommand;
use crate::cli::scenario::ScenarioCommand;
use crate::cli::text::TextCommand;
use crate::cli::workflow::WorkflowCommand;
use crate::cli::{AuthorArgs, Cli, Command, DirectiveCommand, ItemCommand, WorkCommand};
use crate::cli_error::{CliError, CliErrorExt as _};

/// The first parse of `args`: on the relaxed tree (built), which requires nothing and reads a value with a domain as text
/// ([`crate::arg_rules::relaxed`]), so what is left for `atip::input::read` to judge is judged there, in its order (ATIP-0034
/// 3.2). A malformed command line answers first ([`crate::run::entry::malformed_argv`]), then a failure to parse (an
/// unknown option or command word, a value that is no integer or not one of its `possibleValues`; the earliest on the
/// line; an operand too many after every unknown option). `Err` is the exit code, the refusal already printed.
pub fn parse(args: Vec<std::ffi::OsString>) -> Result<(clap::Command, clap::ArgMatches), ExitCode> {
    if let Some(code) = crate::run::entry::malformed_argv(&args) {
        return Err(code);
    }
    let mut relaxed = crate::arg_rules::relaxed::tree_for(crate::spec::built_root(), &args);
    relaxed.build();
    match relaxed.try_get_matches_from_mut(args.clone()) {
        Ok(matches) => Ok((relaxed, matches)),
        Err(error) => {
            // `--help --json` and `--version --json` answer a refusal, after the path is resolved (ATIP-0035 1.2).
            if let Some(code) = crate::run::entry::help_json_refusal(&relaxed, &args, &error) {
                return Err(code);
            }
            if let Some(code) = crate::run::entry::framing_refusal(&relaxed, &args, &error) {
                return Err(code);
            }
            // The failure that comes first on the line answers, though clap judged a value later than it (`--seq x --bogus`).
            let error = crate::arg_rules::relaxed::earlier_failure(&relaxed, &args, &error)
                .unwrap_or(error);
            let error = crate::arg_rules::relaxed::option_behind_operand(&relaxed, &args, &error)
                .unwrap_or(error);
            Err(crate::run::entry::usage_error(&error))
        }
    }
}

/// The catalog name of the argument the tables call `name` in `node`.
fn catalog_name(node: &clap::Command, name: &str) -> String {
    node.get_arguments()
        .find(|arg| arg.get_long() == Some(name) || crate::arg_rules::name_of(arg) == name)
        .map_or_else(|| atip::id::camel_case(name), atip::id::clap_argument_name)
}

/// `error`, a refusal of a validator of `path` (whose command is `node`), with the reason and the `field` the module docs
/// say. `given` is what the request gave.
fn as_validator(
    error: CliError,
    node: &clap::Command,
    path: &str,
    given: &Map<String, Value>,
) -> CliError {
    if error.code() != "INPUT_INVALID" {
        return error;
    }
    let field = error.field_pointer().map(|field| {
        crate::input::field_for_body(field)
            .trim_start_matches('/')
            .to_string()
    });
    let validators = crate::arg_rules::validators_for(path);
    let arguments: Vec<Vec<String>> = validators
        .iter()
        .filter(|validator| validator.code == "INPUT_INVALID")
        .map(|validator| {
            validator
                .arguments
                .iter()
                .map(|name| catalog_name(node, name))
                .collect()
        })
        .collect();
    let held = arguments
        .iter()
        .find(|names| field.as_ref().is_some_and(|field| names.contains(field)))
        .or_else(|| arguments.first());
    let mut error = error;
    if error.reason_name().is_none() {
        error = error.reason(if held.is_some_and(|names| names.len() == 1) {
            "INVALID_VALUE"
        } else {
            "VALIDATOR"
        });
    }
    if field
        .as_ref()
        .is_some_and(|field| given.contains_key(field))
    {
        return error;
    }
    // The argument at fault is not in the input document: the first of the validator's arguments that is, else the document.
    let at = held
        .and_then(|names| names.iter().find(|name| given.contains_key(*name)))
        .map_or_else(String::new, |name| atip::pointer([name.as_str()]));
    error.field(at)
}

fn check_change_slug(slug: &str) -> Result<(), CliError> {
    let reserved = crate::spec::structure().operations().iter().any(|doc| {
        let (collection, verb) = atip::id::split(&doc.operation);
        matches!(collection, Some("changes" | "briefs")) && slug == verb
    });
    if reserved {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "the id is an operation verb of changes or briefs, not a change id",
        )
        .field("/id"));
    }
    Ok(())
}

/// The relay validators of a previewed write a person decides (0.62).
fn check_decision_relay(command: &str, args: &crate::cli::DecisionArgs) -> Result<(), CliError> {
    crate::relay::check_companions(
        command,
        &crate::relay::Call {
            via: args.relayed_via.as_deref(),
            actor: args.actor.as_deref(),
            approver: args.approver.as_deref(),
            note: None,
            relay_ref: args.relay_ref.as_deref(),
        },
    )
}

/// Who writes in a call of `canon works` but `open`, which has a check of its own; none in one that reads.
fn author_of(action: &WorkCommand) -> Option<(&'static str, &AuthorArgs)> {
    Some(match action {
        WorkCommand::Claim(args) => ("canon works claim", &args.author),
        WorkCommand::TakeOver(args) => ("canon works take-over", &args.author),
        WorkCommand::Save(args) => ("canon works save", &args.author),
        WorkCommand::Release(args) => ("canon works release", &args.author),
        WorkCommand::Hand(args) => ("canon works hand", &args.author),
        WorkCommand::Ask(args) => ("canon works ask", &args.author),
        WorkCommand::Block(args) => ("canon works block", &args.author),
        WorkCommand::Settle(args) => ("canon works settle", &args.author),
        WorkCommand::Look(args) => ("canon works look", &args.author),
        WorkCommand::Searched(args) => ("canon works searched", &args.author),
        WorkCommand::Close(args) => ("canon works close", &args.author),
        WorkCommand::Withdraw(args) => ("canon works withdraw", &args.author),
        WorkCommand::Open(_)
        | WorkCommand::Describe(_)
        | WorkCommand::Align(_)
        | WorkCommand::Wait(_)
        | WorkCommand::SettleReleased(_)
        | WorkCommand::Verify(_)
        | WorkCommand::Report(_)
        | WorkCommand::Search(_)
        | WorkCommand::Get(_)
        | WorkCommand::List(_)
        | WorkCommand::CheckDispatch(_)
        | WorkCommand::CheckDirective(_)
        | WorkCommand::Calibrate(_) => return None,
    })
}

/// The refusal of the first validator the request breaks, with the label of its command, in the order of the command's
/// document; `None` when it breaks none. It reads nothing but the parsed arguments, `given` (what the request gave) and the
/// role the environment declares.
pub fn refusal(
    cli: &Cli,
    root: &clap::Command,
    matches: &clap::ArgMatches,
    given: &Map<String, Value>,
) -> Option<(String, CliError)> {
    if let Some(found) = crate::arg_rules::semantic::check(root, matches) {
        return Some(found);
    }
    let (label, result): (&str, Result<(), CliError>) = match &cli.command {
        Command::Brief {
            action: BriefCommand::Approve(args),
        } => (
            "canon briefs approve",
            crate::brief_approve::check_approve(args, given),
        ),
        Command::Brief {
            action: BriefCommand::Attribute(args),
        } => (
            crate::authors::COMMAND,
            crate::authors::check_arguments(
                args.author.actor.as_deref(),
                args.author.session_id.as_ref(),
            ),
        ),
        Command::Text {
            action: TextCommand::Put(args),
        } => (
            "canon texts put",
            crate::authors::check_arguments(
                args.author.actor.as_deref(),
                args.author.session_id.as_ref(),
            ),
        ),
        Command::Policy {
            action: PolicyCommand::Approve(args),
        } => (
            "canon policy approve",
            crate::relay::check_arguments(
                "canon policy approve",
                &crate::relay::Call {
                    via: args.relayed_via.as_deref(),
                    actor: args.actor.as_deref(),
                    approver: Some(&args.approver),
                    note: args.note.as_deref(),
                    relay_ref: args.relay_ref.as_deref(),
                },
            ),
        ),
        Command::Divergence {
            action: DivergenceCliCommand::Accept(args),
        } => (
            "canon divergences accept",
            crate::divergence::check_role(args.role.as_ref()).and_then(|()| {
                crate::relay::check_arguments(
                    "canon divergences accept",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: Some(&args.actor_id),
                        approver: args.approver.as_deref(),
                        note: args.note.as_deref(),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                )
            }),
        ),
        Command::Migrate(args) => (
            "canon migrate",
            crate::relay::check_arguments(
                "canon migrate",
                &crate::relay::Call {
                    via: args.relayed_via.as_deref(),
                    actor: args.actor.as_deref(),
                    approver: args.approver.as_deref(),
                    note: args.note.as_deref(),
                    relay_ref: args.relay_ref.as_deref(),
                },
            ),
        ),
        Command::Feature {
            action: FeatureCommand::New(args),
        } => (
            "canon features create",
            crate::scaffold::one_line("title", &args.title),
        ),
        Command::Change { action } => match action {
            ChangeCommand::Get(_) | ChangeCommand::List(_) => return None,
            ChangeCommand::Link(args) => (
                "canon changes link",
                args.target
                    .url
                    .as_deref()
                    .map_or(Ok(()), crate::links::check_url)
                    .and_then(|()| {
                        crate::authors::check_arguments(
                            args.author.actor.as_deref(),
                            args.author.session_id.as_ref(),
                        )
                    }),
            ),
            ChangeCommand::Unlink(args) => (
                "canon changes unlink",
                crate::authors::check_arguments(
                    args.author.actor.as_deref(),
                    args.author.session_id.as_ref(),
                ),
            ),
            ChangeCommand::Defer(args) => (
                "canon changes defer",
                crate::relay::check_arguments(
                    "canon changes defer",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: args.actor.as_deref(),
                        approver: Some(&args.approver),
                        note: Some(&args.reason),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                ),
            ),
            ChangeCommand::Drop(args) => (
                "canon changes drop",
                crate::relay::check_arguments(
                    "canon changes drop",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: args.actor.as_deref(),
                        approver: Some(&args.approver),
                        note: Some(&args.reason),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                ),
            ),
            ChangeCommand::Reopen(args) => (
                "canon changes reopen",
                crate::relay::check_arguments(
                    "canon changes reopen",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: args.actor.as_deref(),
                        approver: Some(&args.approver),
                        note: Some(&args.reason),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                ),
            ),
            ChangeCommand::New(args) => (
                "canon changes create",
                check_change_slug(args.slug.as_str()).and_then(|()| {
                    crate::authors::check_arguments(
                        args.author.actor.as_deref(),
                        args.author.session_id.as_ref(),
                    )
                }),
            ),
        },
        Command::Scenario { action } => match action {
            ScenarioCommand::Retire(args) => (
                "canon scenarios retire",
                crate::relay::check_arguments(
                    "canon scenarios retire",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: args.actor.as_deref(),
                        approver: Some(&args.approver),
                        note: Some(&args.reason),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                ),
            ),
            ScenarioCommand::Supersede(args) => (
                "canon scenarios supersede",
                crate::relay::check_arguments(
                    "canon scenarios supersede",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: args.actor.as_deref(),
                        approver: Some(&args.approver),
                        note: Some(&args.reason),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                ),
            ),
            ScenarioCommand::Amend(args) => (
                "canon scenarios amend",
                crate::relay::check_arguments(
                    "canon scenarios amend",
                    &crate::relay::Call {
                        via: args.relayed_via.as_deref(),
                        actor: args.actor.as_deref(),
                        approver: Some(&args.approver),
                        note: Some(&args.reason),
                        relay_ref: args.relay_ref.as_deref(),
                    },
                ),
            ),
            ScenarioCommand::New(args) => (
                "canon scenarios create",
                crate::scaffold::one_line("title", &args.title).and_then(|()| {
                    args.flow
                        .as_deref()
                        .map_or(Ok(()), |flow| crate::scaffold::one_line("flow", flow))
                }),
            ),
        },
        Command::Evidence { action } => match &**action {
            EvidenceCommand::Add(args) => ("canon evidence add", crate::evidence::check_add(args)),
            EvidenceCommand::AddAll(args) => (
                "canon evidence add-all",
                crate::evidence::check_add_all(args),
            ),
            EvidenceCommand::Audit(args) => {
                ("canon evidence audit", crate::evidence::check_audit(args))
            }
            EvidenceCommand::ApprovalPayload(_) => return None,
        },
        Command::Finding {
            action: FindingCommand::Add(args),
        } => ("canon findings create", crate::finding::check_add(args)),
        Command::Finding {
            action: FindingCommand::Settle(args),
        } => (
            "canon findings settle",
            check_decision_relay("canon findings settle", &args.decision),
        ),
        Command::Workflow {
            action: WorkflowCommand::Retire(args),
        } => (
            "canon workflows retire",
            check_decision_relay("canon workflows retire", &args.decision),
        ),
        Command::Workflow {
            action: WorkflowCommand::Close(args),
        } => (
            "canon workflows close",
            check_decision_relay("canon workflows close", &args.decision),
        ),
        Command::Review {
            action: ReviewCommand::Scenario(args),
        } => (
            "canon reviews scenario",
            crate::authors::resolve_optional_session(args.review.session_id.as_ref()).map(|_| ()),
        ),
        Command::Review {
            action: ReviewCommand::Change(args),
        } => (
            "canon reviews change",
            crate::authors::resolve_optional_session(args.review.session_id.as_ref()).map(|_| ()),
        ),
        Command::Review {
            action: ReviewCommand::Brief(args),
        } => (
            "canon reviews brief",
            args.digest
                .as_deref()
                .map_or(Ok(()), |given| {
                    crate::review::plan_digest_of(&args.change_id, given).map(drop)
                })
                .and_then(|()| {
                    crate::authors::resolve_session(
                        args.session_id.as_ref(),
                        crate::authors::SessionUse::PlanReview,
                    )
                    .map(|_| ())
                })
                .and_then(|()| crate::review::check_escalation(args.escalation.as_deref())),
        ),
        Command::Review {
            action: ReviewCommand::Surface(args),
        } => (
            "canon reviews surface",
            crate::review::check_surface_args(args).and_then(|()| {
                crate::authors::resolve_optional_session(args.session_id.as_ref()).map(|_| ())
            }),
        ),
        Command::Query(args) => (
            "canon query",
            crate::query::validate_scope(
                args.kind,
                args.change_id.as_ref(),
                args.status.as_deref(),
                args.domain.as_deref(),
            )
            .map_err(|error| error.to_cli_error()),
        ),
        Command::Item { action } => {
            let (label, author, own) = match action {
                ItemCommand::List(_) => return None,
                ItemCommand::Replace(args) => (
                    "canon items replace",
                    &args.author,
                    crate::items::replace::check_split(&args.split)
                        .and_then(|()| crate::items::say::check_decision(args.decision.as_deref())),
                ),
                ItemCommand::Defer(args) => ("canon items defer", &args.author, Ok(())),
                ItemCommand::Mark(args) => (
                    "canon items mark",
                    &args.author,
                    crate::items::say::check_decision(args.decision.as_deref()),
                ),
            };
            let author = || {
                crate::authors::check_arguments(author.actor.as_deref(), author.session_id.as_ref())
            };
            (label, own.and_then(|()| author()))
        }
        Command::Directive { action } => match action {
            DirectiveCommand::Register(args) => {
                let directive = crate::directives::number_from_id(&args.id);
                (
                    "canon directives register",
                    crate::directives::check_number("/id", &directive)
                        .and_then(|()| {
                            crate::directives::register::parse_at(args.at.as_deref()).map(|_| ())
                        })
                        .and_then(|()| {
                            crate::authors::check_arguments(
                                args.author.actor.as_deref(),
                                args.author.session_id.as_ref(),
                            )
                        }),
                )
            }
            DirectiveCommand::List(args) => (
                "canon directives list",
                crate::directives::check_numbers("/directives", &args.directives),
            ),
            DirectiveCommand::Get(args) => (
                "canon directives get",
                crate::directives::check_numbers("/id", [&args.id]),
            ),
            DirectiveCommand::Mark(args) => (
                "canon directives mark",
                crate::directives::check_numbers("/directive", [&args.directive])
                    .and_then(|()| crate::items::say::check_decision(args.decision.as_deref()))
                    .and_then(|()| crate::directives::mark::check_reason(args.reason.as_deref()))
                    .and_then(|()| {
                        crate::authors::check_arguments(
                            args.author.actor.as_deref(),
                            args.author.session_id.as_ref(),
                        )
                    }),
            ),
            DirectiveCommand::MigrateLinks(args) => (
                "canon directives migrate-links",
                crate::authors::check_arguments(
                    args.author.actor.as_deref(),
                    args.author.session_id.as_ref(),
                ),
            ),
        },
        Command::Work {
            action: WorkCommand::List(args),
        } => (
            "canon works list",
            crate::directives::check_numbers("/directive", &args.directive),
        ),
        Command::Work {
            action: WorkCommand::Report(args),
        } => (
            "canon works report",
            crate::directives::check_numbers("/directive", &args.directive),
        ),
        Command::Work {
            action: WorkCommand::Wait(args),
        } => (
            "canon works wait",
            crate::works::stops::check_wait(args).and_then(|()| {
                crate::authors::check_arguments(
                    args.author.actor.as_deref(),
                    args.author.session_id.as_ref(),
                )
            }),
        ),
        Command::Work {
            action: WorkCommand::SettleReleased(args),
        } => (
            "canon works settle-released",
            crate::works::settle_released::check(args).and_then(|()| {
                crate::authors::check_arguments(
                    args.author.actor.as_deref(),
                    args.author.session_id.as_ref(),
                )
            }),
        ),
        Command::Work {
            action: WorkCommand::Verify(args),
        } => (
            "canon works verify",
            crate::works::verify::check(args).and_then(|()| {
                crate::authors::check_arguments(
                    args.author.actor.as_deref(),
                    args.author.session_id.as_ref(),
                )
            }),
        ),
        Command::Work {
            action: WorkCommand::Open(args),
        } => ("canon works open", crate::works::open::check(args)),
        Command::Work {
            action: WorkCommand::Describe(args),
        } => (
            "canon works describe",
            crate::works::open::check(&args.opening().1),
        ),
        Command::Work {
            action: WorkCommand::Align(args),
        } => ("canon works align", crate::works::align::check(args)),
        Command::Work {
            action: WorkCommand::CheckDispatch(args),
        } => (
            "canon works check-dispatch",
            crate::works::check_dispatch::check(args),
        ),
        Command::Work {
            action: WorkCommand::CheckDirective(args),
        } => (
            "canon works check-directive",
            crate::works::check_dispatch::check_directive_args(args),
        ),
        Command::WorksImport(args) => (
            "canon works-import",
            crate::authors::check_arguments(
                args.author.actor.as_deref(),
                args.author.session_id.as_ref(),
            ),
        ),
        Command::Work { action } => {
            let (label, author) = author_of(action)?;
            (
                label,
                crate::authors::check_arguments(
                    author.actor.as_deref(),
                    author.session_id.as_ref(),
                ),
            )
        }
        Command::Milestone { action } => match action {
            MilestoneCommand::List(_) | MilestoneCommand::Get(_) => return None,
            MilestoneCommand::Reschedule(args) => (
                "canon milestones reschedule",
                crate::roadmap::events::parse_target_date(&args.target)
                    .map(|_| ())
                    .and_then(|()| crate::items::say::check_decision(args.decision.as_deref()))
                    .and_then(|()| {
                        crate::authors::check_arguments(
                            args.author.actor.as_deref(),
                            args.author.session_id.as_ref(),
                        )
                    }),
            ),
            MilestoneCommand::Health(args) => (
                "canon milestones health",
                crate::roadmap::events::check_health_note(&args.note).and_then(|()| {
                    crate::authors::check_arguments(
                        args.author.actor.as_deref(),
                        args.author.session_id.as_ref(),
                    )
                }),
            ),
        },
        Command::Export(args) => ("canon export", crate::retention::check_window(args)),
        _ => return None,
    };
    let error = result.err()?;
    let words: Vec<String> = label
        .split_whitespace()
        .skip(1)
        .map(str::to_string)
        .collect();
    let node = words
        .iter()
        .try_fold(root, |node, word| node.find_subcommand(word))?;
    Some((
        label.to_string(),
        as_validator(error, node, &words.join(" "), given),
    ))
}

/// Refuses the request when it breaks a validator: the exit code to end with, or `None`.
pub fn check(
    cli: &Cli,
    root: &clap::Command,
    matches: &clap::ArgMatches,
    given: &Map<String, Value>,
) -> Option<ExitCode> {
    refusal(cli, root, matches, given)
        .map(|(label, error)| ExitCode::from(error.emit(&label, atip::argv_wants_json())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::FromArgMatches as _;

    /// `canon findings create` with `flags` set over a call that passes every check.
    fn finding(flags: &[(&str, &str)]) -> Option<u8> {
        let mut given = vec![
            ("--change", "add-login"),
            ("--round", "1"),
            ("--seq", "1"),
            ("--severity", "note"),
            ("--actor", "alice"),
            ("--summary", "ok"),
        ];
        for (flag, value) in flags {
            match given.iter_mut().find(|(name, _)| name == flag) {
                Some(entry) => entry.1 = value,
                None => given.push((flag, value)),
            }
        }
        let mut argv = vec!["canon", "findings", "create"];
        argv.extend(given.iter().flat_map(|(flag, value)| [*flag, *value]));
        let mut command = crate::cli::command();
        command.build();
        let mut matches = command
            .clone()
            .try_get_matches_from(argv)
            .expect("the call parses");
        let cli = Cli::from_arg_matches_mut(&mut matches).expect("the call reads back");
        let Command::Finding {
            action: FindingCommand::Add(args),
        } = cli.command
        else {
            panic!("not `findings create`")
        };
        crate::finding::check_add(&args).err().map(|_| 2)
    }

    /// The call is refused (exit 2); the codes of the refusals are held by `tests/finding.rs` and `tests/validators_first.rs`.
    fn refused(result: Option<u8>) {
        assert_eq!(result, Some(2));
    }

    #[test]
    fn a_zero_round_or_seq_is_refused() {
        refused(finding(&[("--round", "0")]));
        refused(finding(&[("--seq", "0")]));
        assert_eq!(finding(&[]), None);
    }

    #[test]
    fn an_empty_actor_or_summary_is_refused() {
        for blank in ["", "   "] {
            refused(finding(&[("--summary", blank)]));
            refused(finding(&[("--actor", blank)]));
        }
    }

    /// Every member of the IMPORTED set, over every free-text field, so a later edit that narrows the
    /// check to `'\n'`, or that misses a field, fails here.
    #[test]
    fn every_row_line_break_in_every_free_text_field_is_refused() {
        for separator in canon_ingest::task_rows::ROW_LINE_BREAKS {
            let injected = format!("ok{separator}| forged | row |");
            for flag in ["--summary", "--actor", "--file-ref"] {
                refused(finding(&[(flag, &injected)]));
            }
        }
    }

    /// Every non-`Fixed` disposition, not just `Open`: `rejected` and `deferred` clear `resolution_sha` in
    /// the model, so a check that only refused `Open` would silently DROP a sha the caller supplied.
    #[test]
    fn a_resolution_rev_with_any_non_fixed_disposition_is_refused() {
        for disposition in ["open", "rejected", "deferred"] {
            refused(finding(&[
                ("--disposition", disposition),
                ("--resolution-rev", "HEAD"),
            ]));
        }
        assert_eq!(
            finding(&[("--disposition", "fixed"), ("--resolution-rev", "HEAD")]),
            None
        );
    }
}
