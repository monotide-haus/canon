//! The classified sites of this group (see `sites.rs`).

use super::sites::{Kind, Site, site};

pub const SITES: &[Site] = &[
    site(
        "dashboard_briefs.rs:status_of:APPROVAL_INVALID#1",
        Kind::Other(
            "the HTTP status the dashboard gives a refusal code (a table of codes to 400), not a check of an argument",
        ),
    ),
    site(
        "init.rs:run_init_in:INPUT_INVALID#1",
        Kind::Domain {
            command: "init",
            argument: "language",
        },
    ),
    site(
        "input.rs:run_batch:INPUT_INVALID#1",
        Kind::Other(
            "`--fields` with a batch: the output of a batch declares no `fields` (spec 6.10, 10.9.1), which is where the contract says it; the paging change's",
        ),
    ),
    site(
        "input.rs:gathered:INPUT_INVALID#1",
        Kind::Other(
            "the elements of a `texts get` batch differ in something besides `id`: a rule across the elements of a batch, not one of the command's arguments",
        ),
    ),
    site(
        "input.rs:closing_on_folders:INPUT_INVALID#1",
        Kind::Other(
            "the elements of a batch that closes scenarios are of folders and of servers: a rule across the elements of a batch, not one of the command's arguments",
        ),
    ),
    site(
        "query.rs:to_cli_error:QUERY_ARGUMENT_INVALID#1",
        Kind::Rule {
            command: "query",
            rule: "forbids",
            arguments: &["kind", "change"],
        },
    ),
    site(
        "query.rs:to_cli_error:QUERY_ARGUMENT_INVALID#2",
        Kind::Validator {
            command: "query",
            arguments: &["kind", "status"],
        },
    ),
    site(
        "query.rs:to_cli_error:INPUT_INVALID#1",
        Kind::Validator {
            command: "query",
            arguments: &["kind", "status"],
        },
    ),
    site(
        "retention.rs:check_window:INPUT_INVALID#1",
        Kind::Validator {
            command: "export",
            arguments: &["after", "before"],
        },
    ),
    site(
        "run/entry.rs:usage_error:INPUT_INVALID#1",
        Kind::Other("an old schema path in words is refused in favor of an operation id"),
    ),
    site(
        "run/entry.rs:usage_error:INPUT_INVALID#2",
        Kind::Other(
            "the old composite task operand is refused with a structured step carrying id and parent",
        ),
    ),
    site(
        "run/entry.rs:usage_error:INPUT_INVALID#3",
        Kind::Other("a removed record kind is no longer a possible value of the argument"),
    ),
    site(
        "run/entry.rs:usage_error:INPUT_INVALID#4",
        Kind::Other("a removed option is no argument of this operation"),
    ),
    site(
        "run/ingest.rs:run_ingest_plans:INPUT_INVALID#1",
        Kind::Other(
            "a dialect canon removed is no possible value of `--dialect`: a row of the removed-spellings table refuses it, the argument declares no domain for it",
        ),
    ),
    site(
        "run/entry.rs:help_json_refusal:INPUT_INVALID#1",
        Kind::Other(
            "the refusal of `--help` or `--version` with `--json` (spec 4.4.1): it maps a request for text to the envelope, it does not check an argument of a command",
        ),
    ),
    site(
        "run/entry.rs:usage_parts:INPUT_INVALID#1",
        Kind::Other("maps a CLI parser failure to its ATIP reason"),
    ),
    site(
        "run/entry.rs:usage_parts:INPUT_INVALID#2",
        Kind::Other("maps a missing argument when the operation's clap node prints help"),
    ),
    site(
        "run/entry.rs:usage_parts:INPUT_INVALID#3",
        Kind::Other("maps an option the operation does not take to an unknown-argument refusal"),
    ),
    site(
        "run/entry.rs:usage_parts:INPUT_INVALID#4",
        Kind::Other("maps a word that is not a valid operand to a syntax refusal"),
    ),
    site(
        "safety.rs:nothing_shown:INPUT_INVALID#1",
        Kind::Precondition(
            "`--commit` without a digest where this session was shown no plan of the request: reads the plan note in the git directory",
        ),
    ),
    site(
        "run/skills.rs:run_skills_get:INPUT_INVALID#1",
        Kind::Other("missing the required guide id; the catalog declares it required"),
    ),
    site(
        "run/skills.rs:skills_error:SKILLS_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "the install lock names a provider canon does not know: reads the install lock, so it is no argument of the command line",
        ),
    ),
    site(
        "run/top.rs:run_query:QUERY_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "`--include-sensitive` without `query.allow_sensitive: true` in .canon/policy.yaml: reads the policy file",
        ),
    ),
    site(
        "run/top.rs:run_query:INPUT_INVALID#1",
        Kind::Validator {
            command: "query",
            arguments: &["since"],
        },
    ),
    site(
        "run/top.rs:run_regime_show:INPUT_INVALID#1",
        Kind::Domain {
            command: "regime-show",
            argument: "hash",
        },
    ),
    site(
        "run/top.rs:run_retrieve:INPUT_INVALID#1",
        Kind::Rule {
            command: "retrieve",
            rule: "exactlyOne",
            arguments: &["regime", "domain"],
        },
    ),
    site(
        "run/top.rs:run_retrieve:INPUT_INVALID#2",
        Kind::Rule {
            command: "retrieve",
            rule: "exactlyOne",
            arguments: &["regime", "domain"],
        },
    ),
    site(
        "run/top.rs:run_retrieve:INPUT_INVALID#3",
        Kind::Rule {
            command: "retrieve",
            rule: "requires",
            arguments: &["subject", "domain"],
        },
    ),
    site(
        "run/top.rs:run_retrieve:INPUT_INVALID#4",
        Kind::Validator {
            command: "retrieve",
            arguments: &["for-role", "regime"],
        },
    ),
    site(
        "search/mod.rs:run_trace:INPUT_INVALID#1",
        Kind::Domain {
            command: "trace",
            argument: "trace",
        },
    ),
    site(
        "validators.rs:as_validator:INPUT_INVALID#1",
        Kind::Other(
            "normalizes the reason of a validator refusal; this branch does not make a new refusal",
        ),
    ),
    site(
        "validators.rs:as_validator:INPUT_INVALID#2",
        Kind::Other("finds the corresponding validator declaration to normalize a refusal"),
    ),
    site(
        "remote/address.rs:take:INPUT_INVALID#1",
        Kind::Other(
            "`--server` or `--repository` without its value or twice: the two say where a request goes and are taken out before the line is parsed",
        ),
    ),
    site(
        "remote/address.rs:server_of:INPUT_INVALID#1",
        Kind::Domain {
            command: "login",
            argument: "server",
        },
    ),
    site(
        "remote/client.rs:post:INPUT_INVALID#1",
        Kind::Precondition(
            "reads canon.yaml and the environment: only a call of a canon server puts an operand into a path",
        ),
    ),
    site(
        "remote/client.rs:post:INPUT_INVALID#2",
        Kind::Precondition(
            "reads canon.yaml and the environment: only a call of a canon server sends a DELETE request without a body",
        ),
    ),
    site(
        "run/remote.rs:keep:INPUT_INVALID#1",
        Kind::Precondition("reads stdin: it is a terminal, cannot be read or holds no token"),
    ),
    site(
        "run/remote.rs:keep:INPUT_INVALID#2",
        Kind::Undeclared(
            "`login` reads its token from stdin only, so `--token-stdin` is a boolean that must be set: the contract has no form for a boolean that must be true",
        ),
    ),
    site(
        "migrate_lint.rs:commit:INPUT_INVALID#1",
        Kind::Precondition(
            "`--commit` without `--approver` where the plan moves the policy into `lint`: reads the policy and the plan",
        ),
    ),
    site(
        "migrate_058b/command.rs:validate_relay_args:INPUT_INVALID#1",
        Kind::Precondition("relayed 0.58b migration requires non-blank --note"),
    ),
    site(
        "migrate_058b/command.rs:validate_relay_args:INPUT_INVALID#2",
        Kind::Precondition("relayed 0.58b migration requires --relay-ref"),
    ),
    site(
        "migrate_058b/command.rs:validate_relay_args:INPUT_INVALID#3",
        Kind::Precondition("relayed 0.58b migration requires non-empty --relay-ref"),
    ),
    site(
        "migrate_058b/command.rs:validate_relay_args:INPUT_INVALID#4",
        Kind::Precondition("relayed 0.58b migration validates --relay-ref grammar"),
    ),
    site(
        "migrate_058b/command.rs:validate_relay_args:INPUT_INVALID#5",
        Kind::Precondition("relayed 0.58b migration requires --approver"),
    ),
    site(
        "migrate_058b/command.rs:validate_relay_args:INPUT_INVALID#6",
        Kind::Precondition("relayed 0.58b migration requires --actor"),
    ),
    site(
        "board/mod.rs:build_for_repo:INPUT_INVALID#1",
        Kind::Domain {
            command: "board",
            argument: "since",
        },
    ),
    site(
        "board/portfolio.rs:build_local:INPUT_INVALID#1",
        Kind::Domain {
            command: "board",
            argument: "since",
        },
    ),
    site(
        "board/portfolio.rs:build_local:INPUT_INVALID#2",
        Kind::Undeclared("`--repos` requires at least one non-empty repository after trimming"),
    ),
    site(
        "remote/client.rs:answer_portfolio_board:INPUT_INVALID#1",
        Kind::Domain {
            command: "board",
            argument: "since",
        },
    ),
    site(
        "remote/client.rs:answer_portfolio_board:INPUT_INVALID#2",
        Kind::Undeclared("`--repos` requires at least one non-empty repository after trimming"),
    ),
    site(
        "remote/client.rs:answer_portfolio_board:INPUT_INVALID#3",
        Kind::Precondition(
            "reads canon.yaml and the environment: against a canon server, `--repos` takes `<owner>/<name>` repository names",
        ),
    ),
    site(
        "roadmap/calibration.rs:build:INPUT_INVALID#1",
        Kind::Precondition("reads the file passed to `--actuals-tsv` from disk"),
    ),
];
