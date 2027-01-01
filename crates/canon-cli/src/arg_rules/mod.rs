//! What `canon schema` says about the arguments of a command that clap's tree does not (ATIP-0020, ATIP-0023): the
//! `constraints` between arguments, the `domain` of one argument's own value, and the `validators`.
//!
//! clap says the type of an argument and nothing else about how arguments go together: no `conflicts_with`, `requires`,
//! `required_unless_present` or `ArgGroup` is declared on the command tree, and no argument is required there, because
//! `atip::input::read` judges `required`, the domains and the constraints on the input document after the command line and
//! `--input` are merged (ATIP-0034 3.2). So everything else is a table, in this module and its children, one child per
//! group of commands:
//!
//! - [`Rule`]: a relation between arguments, published as a `constraint` and checked by `atip::input::read`. [`rules_of`]
//!   lists a command's rules in the order its document gives them; `tests/arg_rules.rs` drives every rule through the binary;
//! - [`DomainRow`]: the restriction of one argument's value (a minimum, a length, a pattern), refused as `INPUT_INVALID`
//!   with reason `INVALID_VALUE`, and values just inside and outside it that the tests run through the binary;
//! - [`Validator`]: a stateless check neither can say (a calendar date that must exist, an order between two timestamps),
//!   with calls that it refuses; canon runs it (`crate::validators`).
//!
//! A table that disagrees with the binary fails `tests/arg_rules.rs`: a rule whose violation is not refused with its code, a
//! domain whose boundary is answered differently, a validator whose `rejects` is accepted. The other way, a check the
//! handlers make that no table declares, fails the survey of the sources in the same test.

use std::collections::HashMap;
use std::sync::LazyLock;

use atip::doc::Rule as RuleKind;
use atip::domain::Domain;
use clap::Arg;

/// When a `requires` or `forbids` applies: `name` is given, and, when `values` is not empty, with one of `values`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct When {
    pub name: &'static str,
    pub values: &'static [&'static str],
}

/// One relation of a command's table (ATIP-0023 1.1), its arguments by the names the tables use (a long option, an
/// operand's own name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub kind: RuleKind,
    pub names: &'static [&'static str],
    pub when: Option<When>,
    pub then: &'static [&'static str],
    /// The registered refusal code; `INPUT_INVALID` with reason `CONSTRAINT` when absent.
    pub code: Option<&'static str>,
    /// One sentence saying what the rule means: the message of its refusal.
    pub help: Option<&'static str>,
}

impl Rule {
    const fn of(
        kind: RuleKind,
        names: &'static [&'static str],
        when: Option<When>,
        then: &'static [&'static str],
    ) -> Rule {
        Rule {
            kind,
            names,
            when,
            then,
            code: None,
            help: None,
        }
    }

    /// At least one of `names` is given.
    pub const fn at_least_one(names: &'static [&'static str]) -> Rule {
        Rule::of(RuleKind::AtLeastOne, names, None, &[])
    }

    /// Exactly one of `names` is given.
    pub const fn exactly_one(names: &'static [&'static str]) -> Rule {
        Rule::of(RuleKind::ExactlyOne, names, None, &[])
    }

    /// At most one of `names` is given.
    pub const fn at_most_one(names: &'static [&'static str]) -> Rule {
        Rule::of(RuleKind::AtMostOne, names, None, &[])
    }

    /// When `name` is given, every name in `then` is given.
    pub const fn requires(name: &'static str, then: &'static [&'static str]) -> Rule {
        Rule::of(
            RuleKind::Requires,
            &[],
            Some(When { name, values: &[] }),
            then,
        )
    }

    /// When `name` is given with one of `values`, every name in `then` is given.
    pub const fn requires_in(
        name: &'static str,
        values: &'static [&'static str],
        then: &'static [&'static str],
    ) -> Rule {
        Rule::of(RuleKind::Requires, &[], Some(When { name, values }), then)
    }

    /// When `name` is given, no name in `then` is given.
    pub const fn forbids(name: &'static str, then: &'static [&'static str]) -> Rule {
        Rule::of(
            RuleKind::Forbids,
            &[],
            Some(When { name, values: &[] }),
            then,
        )
    }

    /// When `name` is given with one of `values`, no name in `then` is given.
    pub const fn forbids_in(
        name: &'static str,
        values: &'static [&'static str],
        then: &'static [&'static str],
    ) -> Rule {
        Rule::of(RuleKind::Forbids, &[], Some(When { name, values }), then)
    }

    pub const fn code(mut self, code: &'static str) -> Rule {
        self.code = Some(code);
        self
    }

    pub const fn help(mut self, help: &'static str) -> Rule {
        self.help = Some(help);
        self
    }
}

/// One stateless check of a command's table that neither a domain nor a rule can say (ATIP-0023 1.1): the arguments it
/// reads, its registered code, what it says, and command lines it refuses (published as input documents, `rejects`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Validator {
    pub arguments: &'static [&'static str],
    pub code: &'static str,
    pub description: &'static str,
    pub rejects: &'static [&'static str],
}

/// The name canon's tables give `arg`: its long option, or an operand's own name (its id in kebab case, without an `-id` or
/// `-ids` ending).
pub fn name_of(arg: &Arg) -> String {
    arg.get_long().map_or_else(
        || {
            let id = arg.get_id().as_str().to_lowercase().replace('_', "-");
            id.strip_suffix("-ids")
                .or_else(|| id.strip_suffix("-id"))
                .map_or_else(|| id.clone(), str::to_string)
        },
        str::to_string,
    )
}

/// The placeholder `arg` shows in help: its first value name, else its id in upper case.
pub fn value_name(arg: &Arg) -> String {
    arg.get_value_names()
        .and_then(<[clap::builder::Str]>::first)
        .map_or_else(|| arg.get_id().as_str().to_uppercase(), ToString::to_string)
}

/// Where a domain applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every argument whose value name is this one (`TIMESTAMP`): the value parser the name stands for is shared.
    ValueName(&'static str),
    /// The argument of this name in each of these commands.
    Arguments(&'static [&'static str], &'static str),
    /// The argument of this name in every command that has it.
    Everywhere(&'static str),
}

/// The domain of an argument and values the tests run through the binary: `inside` ones it does not refuse for this
/// reason, `outside` ones it refuses with `INPUT_INVALID`, reason `INVALID_VALUE`.
#[derive(Debug, Clone, Copy)]
pub struct DomainRow {
    pub scope: Scope,
    pub domain: Domain,
    /// Text values just inside the domain (an integer domain's are its bounds).
    pub inside: &'static [&'static str],
    /// Text values just outside it (an integer domain's are the values next to its bounds).
    pub outside: &'static [&'static str],
}

impl DomainRow {
    pub const fn new(scope: Scope, domain: Domain) -> DomainRow {
        DomainRow {
            scope,
            domain,
            inside: &[],
            outside: &[],
        }
    }

    pub const fn inside(mut self, inside: &'static [&'static str]) -> DomainRow {
        self.inside = inside;
        self
    }

    pub const fn outside(mut self, outside: &'static [&'static str]) -> DomainRow {
        self.outside = outside;
        self
    }
}

/// One group's tables.
pub(crate) struct Tables {
    pub rules: &'static [(&'static str, &'static [Rule])],
    pub validators: &'static [(&'static str, &'static [Validator])],
    pub domains: &'static [DomainRow],
}

/// Every group's tables, and the rows shared by all.
pub(crate) fn groups() -> [&'static Tables; 6] {
    [
        &SHARED,
        &evidence::TABLES,
        &authoring::TABLES,
        &authoring::EXTRA_TABLES,
        &reads::TABLES,
        &values::TABLES,
    ]
}

/// The rules of the command `path` that its tables state themselves, in the order the tables list them.
pub fn rules_for(path: &str) -> Vec<Rule> {
    groups()
        .iter()
        .flat_map(|tables| {
            tables
                .rules
                .iter()
                .filter(|(command, _)| *command == path)
                .flat_map(|(_, rules)| rules.iter().copied())
        })
        .collect()
}

/// The relations that used to be clap's own (`conflicts_with`, `ArgGroup`), in the order the command documents list them.
const PORTED: &[(&str, &[Rule])] = &[
    (
        "init",
        &[
            Rule::at_most_one(&["policy", "no-policy"]),
            Rule::at_most_one(&["harness", "no-harness"]),
        ],
    ),
    ("query", &[Rule::at_most_one(&["plugin", "history"])]),
    (
        "reviews change",
        &[Rule::exactly_one(&["upstream-ref", "original-spec-ref"])],
    ),
    (
        "reviews scenario",
        &[Rule::exactly_one(&["upstream-ref", "original-spec-ref"])],
    ),
];

/// The pairs of options a flattened group of arguments gives every command that has it: `--promote` and `--no-promote` of
/// every staged write, `--limit` and `--all` of every bounded listing.
const SHARED_PAIRS: &[[&str; 2]] = &[["promote", "no-promote"], ["limit", "all"]];

/// Every rule of the command `node`, whose path is `path`, in the order its document lists them (spec 10.8.1): its own relations,
/// the pair each flattened group of arguments gives it, then the rest of the tables. Constraints are checked in this order.
pub fn rules_of(node: &clap::Command, path: &str) -> Vec<Rule> {
    let has = |name: &str| {
        node.get_arguments().any(|arg| {
            arg.get_long() == Some(name) || (arg.is_positional() && name_of(arg) == name)
        })
    };
    let mut rules: Vec<Rule> = PORTED
        .iter()
        .filter(|(command, _)| *command == path)
        .flat_map(|(_, rules)| rules.iter().copied())
        .collect();
    for pair in SHARED_PAIRS {
        if pair.iter().all(|name| has(name)) {
            rules.push(match pair {
                ["promote", "no-promote"] => Rule::at_most_one(&["promote", "no-promote"]),
                _ => Rule::at_most_one(&["limit", "all"]),
            });
        }
    }
    rules.extend(rules_for(path));
    rules
}

/// The validators of the command `path`, in the order the tables list them.
pub fn validators_for(path: &str) -> &'static [Validator] {
    static BY_COMMAND: LazyLock<HashMap<&'static str, Vec<Validator>>> = LazyLock::new(|| {
        let mut by_command: HashMap<&'static str, Vec<Validator>> = HashMap::new();
        for tables in groups() {
            for (command, validators) in tables.validators {
                by_command
                    .entry(*command)
                    .or_default()
                    .extend(validators.iter().copied());
            }
        }
        by_command
    });
    BY_COMMAND.get(path).map_or(&[], Vec::as_slice)
}

/// The domain row of the argument `argument` of the command `path`, whose value name is `value_name`: a row of that
/// argument first, else the one of its value name.
pub fn domain_for(
    path: &str,
    argument: &str,
    value_name: Option<&str>,
) -> Option<&'static DomainRow> {
    /// The rows by the name their scope gives, each list in the order of the tables: every call asks for every argument of
    /// the tree, twice.
    static ROWS: LazyLock<HashMap<&str, Vec<&DomainRow>>> = LazyLock::new(|| {
        let mut rows: HashMap<&str, Vec<&DomainRow>> = HashMap::new();
        for row in groups().into_iter().flat_map(|tables| tables.domains) {
            let (Scope::Arguments(_, name) | Scope::Everywhere(name) | Scope::ValueName(name)) =
                row.scope;
            rows.entry(name).or_default().push(row);
        }
        rows
    });
    let named = |name: &str| ROWS.get(name).into_iter().flatten().copied();
    named(argument)
        .find(|row| match row.scope {
            Scope::Arguments(commands, _) => commands.contains(&path),
            Scope::Everywhere(_) => true,
            Scope::ValueName(_) => false,
        })
        .or_else(|| named(value_name?).find(|row| matches!(row.scope, Scope::ValueName(_))))
}

/// Every domain row of every group, for the tests that hold each to the parser.
pub fn domain_rows() -> Vec<&'static DomainRow> {
    groups()
        .into_iter()
        .flat_map(|tables| tables.domains.iter())
        .collect()
}

/// The codes the tables name for `path`: what a command's `errors` must list besides what its sources construct. A value
/// outside a domain is `INPUT_INVALID`, a core code no operation lists (ATIP-0020 1.1).
pub fn codes_for(path: &str) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = Vec::new();
    codes.extend(rules_for(path).iter().filter_map(|rule| rule.code));
    codes.extend(validators_for(path).iter().map(|validator| validator.code));
    codes.sort_unstable();
    codes.dedup();
    codes
}

// ------------------------------------------------------------------ patterns

/// The white space the patterns below are written with. A domain `pattern` is `^`, a restricted I-Regexp body and `$` (spec 10.7.4,
/// Annex V2): no `.`, no `\d`, no `\s`, no `|` outside parentheses. Since atip/1 1.5 the body says white space as the Unicode
/// property `White_Space` (`\p{White_Space}`, `\P{White_Space}`), outside and inside a class, a name Rust `regex` and ECMAScript with
/// the `u` flag read the same: U+0009 to U+000D, U+0020, U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029, U+202F, U+205F and
/// U+3000. A pattern carries no raw line terminator (`^\^.*\$$` of the contract's schema must match it, and `.` does not match one).
macro_rules! white_space {
    () => {
        "\\p{White_Space}"
    };
}

/// A character that is not white space.
macro_rules! not_white_space {
    () => {
        "\\P{White_Space}"
    };
}

/// Any character but a line separator (U+000A to U+000D, U+0085, U+2028 and U+2029). `White_Space` is the space separators, the tab and
/// those seven, so this class (Annex V2) names none of them.
macro_rules! line_char {
    () => {
        "[\\P{White_Space}\\p{Zs}\\t]"
    };
}

/// Any character a command line can carry.
macro_rules! any_char {
    () => {
        "[^\u{0}]"
    };
}

mod authoring;
pub(crate) use authoring::DECISION;
mod evidence;
mod reads;
pub mod relaxed;
pub mod semantic;
mod values;

/// A kebab-case slug: `[a-z0-9]+(-[a-z0-9]+)*` (change, subject and role ids, a domain, a lane).
pub const KEBAB: &str = "^[a-z0-9]+(-[a-z0-9]+)*$";
pub const CHANGE_REF: &str = "^([A-Za-z0-9._-]+/[A-Za-z0-9._-]+:)?[a-z0-9]+(-[a-z0-9]+)*$";
/// `<area>.<surface>.<nn>`: two `[a-z0-9-]+` words and two or more digits.
pub const SCENARIO_ID: &str = "^[a-z0-9-]+\\.[a-z0-9-]+\\.[0-9]{2,}$";
/// `<change>#<n>(.<n>)*`.
pub const TASK_ID: &str = "^[a-z0-9]+(-[a-z0-9]+)*#[0-9]+(\\.[0-9]+)*$";
/// A ULID: 26 characters of Crockford base32, either case; or 8 or more hex digits of its short number ([`crate::short`]).
pub const ULID: &str = "^([0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{26}|[0-9a-fA-F]{8,25})$";
/// A session id: not empty, no leading or trailing white space, no control character.
pub const SESSION_ID: &str = concat!(
    "^[^\\p{Cc}",
    white_space!(),
    "]([^\\p{Cc}]*[^\\p{Cc}",
    white_space!(),
    "])?$"
);
/// A time as a time option reads it (`--expiry`, `--as-of`, `--before`, `--after`, `--since`): an RFC 3339 full-date (`2030-01-01`, that day's UTC
/// midnight) or date-time (`2030-01-01T10:00:00Z`): four digits of year, two of month and day and of each field of the time, `T` and `Z` in either
/// case, an optional fraction and `Z` or `+HH:MM` / `-HH:MM`; no sign on the year, no white space and no other separator (the shape only; that the
/// date exists is a validator's).
pub const TIMESTAMP: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}([Tt][0-9]{2}:[0-9]{2}:[0-9]{2}(\\.[0-9]+)?([Zz]|[-+][0-9]{2}:[0-9]{2}))?$";
/// A time as `--approval-at` reads it: an RFC 3339 date-time and nothing else, the spelling of [`TIMESTAMP`] with a time.
pub const DATE_TIME: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt][0-9]{2}:[0-9]{2}:[0-9]{2}(\\.[0-9]+)?([Zz]|[-+][0-9]{2}:[0-9]{2})$";
/// A calendar date (`YYYY-MM-DD`) as `milestones reschedule --target` reads it.
pub const CALENDAR_DATE: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}$";
/// A board window (`board --since`): a relative shorthand (`7d`, `24h`, `2w`) or an RFC 3339 date/date-time.
pub const BOARD_SINCE: &str = "^([1-9][0-9]*[hdwHDW]|[0-9]{4}-[0-9]{2}-[0-9]{2}([Tt][0-9]{2}:[0-9]{2}:[0-9]{2}(\\.[0-9]+)?([Zz]|[-+][0-9]{2}:[0-9]{2}))?)$";
/// Text with at least one character that is not white space.
pub const NOT_BLANK: &str = concat!("^", any_char!(), "*", not_white_space!(), any_char!(), "*$");
/// One line (no line separator), possibly empty.
pub const ONE_LINE: &str = concat!("^", line_char!(), "*$");
/// A name or a sentence (`--actor`, `--approver`, `--relayed-via`, `--reason`, `--summary`, `--override-reason`): one line of text that is taken
/// with the white space around it (the parser trims it, and a value that is nothing but white space is refused), with no control
/// character, line separator or paragraph separator inside it. The inner class is `[^\p{Cc}\p{Zl}\p{Zp}]` (a space and a no-break space are
/// in it, a tab, an escape and a line break are not); the first and the last character are not white space.
pub const LINE_TEXT: &str = concat!(
    "^",
    white_space!(),
    "*([^\\p{Cc}\\p{Zl}\\p{Zp}]*[^\\p{Cc}",
    white_space!(),
    "])",
    white_space!(),
    "*$"
);
/// A regime key: four `/` separated segments, the first three without white space, the last 6 to 64 lowercase hex digits (`retrieve --regime`, `runs create --regime`).
pub const REGIME_KEY: &str = concat!(
    "^[^/",
    white_space!(),
    "]+/[^/",
    white_space!(),
    "]+/[^/",
    white_space!(),
    "]+/[0-9a-f]{6,64}$"
);
/// One line that neither starts nor ends with white space, and is not empty.
pub const TRIMMED_ONE_LINE: &str = concat!(
    "^",
    not_white_space!(),
    "(",
    line_char!(),
    "*",
    not_white_space!(),
    ")?$"
);
/// A lowercase hex sha-256: 64 digits.
pub const SHA256_HEX: &str = "^[0-9a-f]{64}$";

// -------------------------------------------------------------------- shared

/// The rows every command shares: the safety pair of the four destructive leaves, the id grammars by value name, and
/// the time grammar.
static SHARED: Tables = Tables {
    rules: &[
        ("purge", SAFETY),
        ("artifacts prune", SAFETY),
        ("migrate", SAFETY),
        ("migrate-revert", SAFETY),
        ("ledger compact", SAFETY),
        ("findings settle", SAFETY),
        ("workflows retire", SAFETY),
        ("workflows close", SAFETY),
    ],
    validators: &[
        (
            "purge",
            &[digest_given(&[
                "canon purge --kind run --before 2026-01-01 --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "artifacts prune",
            &[digest_given(&[
                "canon artifacts prune --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "migrate",
            &[digest_given(&[
                "canon migrate --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "migrate-revert",
            &[digest_given(&[
                "canon migrate-revert --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "ledger compact",
            &[digest_given(&[
                "canon ledger compact --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "findings settle",
            &[digest_given(&[
                "canon findings settle --reason ok --approver alice --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "workflows retire",
            &[digest_given(&[
                "canon workflows retire add-login --workflow release@1 --successor release@2 --rationale ok --approver alice --commit --plan-digest \"\" --json",
            ])],
        ),
        (
            "workflows close",
            &[digest_given(&[
                "canon workflows close add-login --workflow release@1 --rationale ok --approver alice --commit --plan-digest \"\" --json",
            ])],
        ),
    ],
    domains: &[
        DomainRow::new(Scope::ValueName("CHANGE_ID"), Domain::matching(KEBAB))
            .inside(&["add-login", "a", "a1-b2"])
            .outside(&["Add-login", "add_login", "-a", "a-", "a--b", ""]),
        DomainRow::new(
            Scope::Arguments(&["works close"], "change"),
            Domain::matching(CHANGE_REF),
        )
        .inside(&["add-login", "acme/app:add-login", "a.b/c_d:a1-b2"])
        .outside(&[
            "Add-login",
            "acme:add-login",
            "acme/app:Add-login",
            "acme/app:",
            "",
        ]),
        DomainRow::new(Scope::ValueName("SUBJECT_ID"), Domain::matching(KEBAB))
            .inside(&["demo", "a-1"])
            .outside(&["Demo", "de mo", "a--b"]),
        DomainRow::new(Scope::ValueName("ROLE"), Domain::matching(KEBAB))
            .inside(&["reviewer", "x-y"])
            .outside(&["Reviewer", "x_y", "-x"]),
        DomainRow::new(Scope::ValueName("PROJECT_ID"), Domain::matching(KEBAB))
            .inside(&["root", "a-1"])
            .outside(&["-a", "Root", "a_b", "a-", "a--b"]),
        DomainRow::new(
            Scope::ValueName("SCENARIO_ID"),
            Domain::matching(SCENARIO_ID),
        )
        .inside(&["auth.login.01", "a-.-b.123"])
        .outside(&["auth.login.1", "Auth.login.01", "auth.login", "a.b.c.01"]),
        DomainRow::new(Scope::ValueName("TASK_ID"), Domain::matching(TASK_ID))
            .inside(&["add-login#1", "add-login#1.2.3", "a#007"])
            .outside(&[
                "Add#1",
                "add-login",
                "add-login#",
                "add-login#1.",
                "add-login#a",
            ]),
        DomainRow::new(Scope::ValueName("RUN_ID"), Domain::matching(ULID))
            .inside(&["01ARZ3NDEKTSV4RRFFQ69G5FAV", "01arz3ndektsv4rrffq69g5fav"])
            .outside(&[
                "01ARZ3NDEKTSV4RRFFQ69G5FA",
                "01ARZ3NDEKTSV4RRFFQ69G5FAI",
                "01ARZ3NDEKTSV4RRFFQ69G5FAVV",
            ]),
        DomainRow::new(Scope::ValueName("REVIEW_ID"), Domain::matching(ULID))
            .inside(&["01ARZ3NDEKTSV4RRFFQ69G5FAV"])
            .outside(&["not-a-ulid", "01ARZ3NDEKTSV4RRFFQ69G5FAL"]),
        DomainRow::new(Scope::ValueName("SESSION_ID"), Domain::matching(SESSION_ID))
            .inside(&["s-1", "a b", "a\u{a0}b", "a\u{feff}"])
            .outside(&[" s", "s ", "a\tb", "\u{a0}s", "s\u{3000}", "\u{2003}s"]),
        DomainRow::new(Scope::ValueName("TIMESTAMP"), Domain::matching(TIMESTAMP))
            .inside(&[
                "2030-01-01",
                "2030-01-01T00:00:00Z",
                "2030-01-01t10:00:00z",
                "2030-01-01T10:00:00.5+09:00",
                "2030-01-01T10:00:00-02:00",
            ])
            .outside(&[
                "tomorrow",
                "2030-1-1",
                "2030-1-01",
                "2030-01-1",
                " 2030-01-01",
                "2030-01-01 ",
                "+2030-01-01",
                "20300-01-01",
                "2030- 01-01",
                "2030-01-01 10:00:00Z",
                "2030-01-01T10:00",
                "2030-01-01T10:00:00",
                "2030-01-01T10:00:00+0200",
                "2030-01-01T10:00:00\u{2212}02:00",
                "01/02/2030",
            ]),
        DomainRow::new(
            Scope::Arguments(&["board", "query", "works report"], "since"),
            Domain::matching(BOARD_SINCE),
        )
        .inside(&["7d", "24h", "2w", "2030-01-01", "2030-01-01T00:00:00Z"])
        .outside(&["tomorrow", "0d", "-7d", "7m", "2030-1-1", "01/02/2030"]),
        DomainRow::new(
            Scope::Arguments(&["milestones reschedule"], "target"),
            Domain::matching(CALENDAR_DATE),
        )
        .inside(&["2027-02-15", "2030-01-01"])
        .outside(&["tomorrow", "2030-1-1", "2030-01-01T00:00:00Z", "01/02/2030"]),
        // `--approval-at` is signed into the payload: a date-time, which a date alone is not.
        DomainRow::new(
            Scope::Arguments(
                &[
                    "evidence add",
                    "evidence approval-payload",
                    "strategies approval-payload",
                    "strategies rollback",
                ],
                "approval-at",
            ),
            Domain::matching(DATE_TIME),
        )
        .inside(&[
            "2030-01-01T00:00:00Z",
            "2030-01-01t10:00:00z",
            "2030-01-01T10:00:00.123456789+09:00",
            "2030-01-01T10:00:00-02:00",
        ])
        .outside(&[
            "tomorrow",
            "2030-01-01",
            "2030-1-1T10:00:00Z",
            " 2030-01-01T10:00:00Z",
            "2030-01-01T10:00:00Z ",
            "+2030-01-01T10:00:00Z",
            "2030-01-01 10:00:00Z",
            "2030-01-01T10:00",
            "2030-01-01T10:00:00",
            "2030-01-01T10:00:00+0200",
            "2030-01-01T10:00:00\u{2212}02:00",
        ]),
        // The most records or hits per page, and the size limit of a bound file: at least 1 (clap's `range(1..)`).
        DomainRow::new(
            Scope::Arguments(
                &[
                    "query",
                    "export",
                    "findings list",
                    "divergences list",
                    "artifacts prune",
                    "texts get",
                ],
                "limit",
            ),
            Domain::at_least(1),
        ),
        DomainRow::new(
            Scope::Arguments(&["search", "retrieve"], "top"),
            Domain::at_least(1),
        ),
        DomainRow::new(Scope::Everywhere("max-artifact-mib"), Domain::at_least(1)),
        DomainRow::new(Scope::Everywhere("keep-days"), Domain::at_least(1)),
        DomainRow::new(
            Scope::Arguments(&["ci-runs add"], "keep"),
            Domain::at_least(1),
        ),
        DomainRow::new(
            Scope::Arguments(&["directives mark"], "pr"),
            Domain::at_least(1),
        ),
    ],
};

/// What the validator of a time option says (every command that has one writes the same sentence): the spelling is the option's domain, that the
/// date exists is this.
pub const CALENDAR: &str = "Reads the value as RFC 3339: a date (`2030-01-01`, UTC midnight) or a date-time (`2030-01-01T10:00:00Z`); the date must exist on the calendar: `2026-02-30` is refused.";
/// What the validator of `--approval-at` says: the same, for a date-time alone.
pub const CALENDAR_DATE_TIME: &str = "Reads the value as an RFC 3339 date-time (`2030-01-01T10:00:00Z`), the instant signed into the payload; the date and the time must exist on the calendar and the clock: `2026-02-30T10:00:00Z` and `2030-01-01T25:00:00Z` are refused.";

/// What the validators of a relayed approval say (`briefs approve`, `policy approve`, `divergences accept`, `migrate`): the environment is
/// a stateless input (spec 11.7), so the role and the actor the variables fill are read here, not by a precondition.
pub const ROLE_DESCRIPTION: &str = "`--relayed-via` records a human's answer on behalf of an agent: a role is declared, with `--as` or the `CANON_ROLE` variable.";
pub const ACTOR_DESCRIPTION: &str = "A relayed approval names the agent that recorded it: `--actor`, else the `CANON_ACTOR` variable, is given and is one word.";
/// The tool of a relayed approval is one word, the same on the four commands that take `--relayed-via`.
pub const VIA_DESCRIPTION: &str = "`--relayed-via` names the tool the human was asked with as one word: no white space, parenthesis or quote (the `Approved:` line writes it as `via <tool>`).";
pub const ANSWER_RELAYED: &str = "A relayed approval carries the human's own name and answer word for word: with `--relayed-via`, `--approver` and `--note` are not blank.";

/// `--plan-digest` is for a commit (0.28 D6): the bare run is the preview, and a `--commit` alone is of the plan the session
/// was shown (ATIP-0041 1.6).
const SAFETY: &[Rule] = &[Rule::requires("plan-digest", &["commit"])];

/// An empty `--plan-digest` is not a `--commit` alone: it is refused, and recalls no plan.
const fn digest_given(rejects: &'static [&'static str]) -> Validator {
    Validator {
        arguments: &["plan-digest"],
        code: "INPUT_INVALID",
        description: "`--plan-digest` is not empty: a commit of the plan the session was shown leaves it out.",
        rejects,
    }
}

// ---------------------------------------------------------- naming the argument at fault

/// The pointer (ATIP-0002 1.1) of the argument of `node` clap named `raw` (its first word: `--name`, or an operand's value
/// name, `[PATH]...`, `<PATH>` or `PATH`): `/` and the argument's catalog name.
pub fn pointer_of(node: &clap::Command, raw: &str) -> Option<String> {
    let bare = raw.trim_matches(|c| matches!(c, '[' | ']' | '<' | '>' | '.'));
    let arg = match raw.strip_prefix("--") {
        Some(long) => node
            .get_arguments()
            .find(|arg| arg.get_long() == Some(long.split('=').next().unwrap_or(long))),
        None => node.get_positionals().find(|arg| value_name(arg) == bare),
    }?;
    Some(atip::pointer([atip::id::clap_argument_name(arg).as_str()]))
}
