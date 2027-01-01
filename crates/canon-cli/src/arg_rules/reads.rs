//! Rows of the commands that read, retain and maintain: query, export, purge, retrieve, ingest, migrate, init, skills.

use super::{Rule, Validator};
use atip::domain::Domain;

use super::{
    ACTOR_DESCRIPTION, ANSWER_RELAYED, CALENDAR, DomainRow, NOT_BLANK, ROLE_DESCRIPTION, Scope,
    Tables, VIA_DESCRIPTION,
};

/// `init --language`: trimmed and lowercased (ASCII), then a primary subtag of two or three letters and `-` subtags of one to
/// eight letters or digits (`ko`, `en-US`, `zh-Hant`).
const LANGUAGE: &str = concat!(
    "^",
    white_space!(),
    "*[A-Za-z]{2,3}(-[A-Za-z0-9]{1,8})*",
    white_space!(),
    "*$"
);

/// A `regime-show` segment: at least one character that canonicalizing (trim, white space and `/` to `-`) keeps.
const REGIME_SEGMENT: &str = concat!(
    "^[",
    white_space!(),
    "/]*[^",
    white_space!(),
    "/][^\u{0}]*$"
);

/// The `regime-show --hash`: trimmed and lowercased it is 6 to 64 hex digits.
const REGIME_HASH: &str = concat!(
    "^",
    white_space!(),
    "*[0-9A-Fa-f]{6,64}",
    white_space!(),
    "*$"
);

/// A `--server` naming a canon server (`remote::address::server_url`): trimmed, an `http://` or `https://` URL whose host
/// does not start with `/`.
const SERVER_URL: &str = concat!(
    "^",
    white_space!(),
    "*https?://[^/",
    white_space!(),
    "]",
    any_char!(),
    "*$"
);

/// Every kind but the ones a filter of `query` applies to.
/// What `canon trace` reads an operand as, after trimming (`search/trace.rs`): a review id (26 characters of Crockford base32),
/// a commit sha (7 to 40 hex digits) or a finding key `<change>_<round>_<seq>` with a non-empty change. It is judged from the text
/// alone, before any read; a pattern is a necessary condition: it admits some text (` _1_2`) that the parser then calls unrecognised.
const TRACE_OPERAND: &str = concat!(
    "^",
    white_space!(),
    "*([0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{26}|[0-9A-Fa-f]{7,40}|",
    any_char!(),
    "+_[0-9]+_[0-9]+|[a-z0-9-]+\\.[a-z0-9-]+\\.[0-9]{2,})",
    white_space!(),
    "*$"
);

/// `--pull-request`: `<owner>/<name>#<number>`, a URL, or a bare number; the parser checks a URL further.
const PULL_REQUEST: &str =
    r"^(([^/#\p{White_Space}]+/[^/#\p{White_Space}]+#)?[1-9][0-9]*|https?://[^\p{White_Space}]+)$";

/// `--below`: `<source>#<item>` (`works::items::parse_item_id`).
const ITEM_ID: &str = r"^[^#\p{White_Space}\p{Cc}]+#[^#\p{White_Space}\p{Cc}]+$";

const ITEM_INSIDE: &[&str] = &["design#login", "design#chapters/shelf.md/login"];
const ITEM_OUTSIDE: &[&str] = &["", "login", "#login", "design#", "a b#c", "a#b#c"];

/// What a work is about: an item, `directive:<number>` or an address (`works::items::parse_target`).
const TARGET: &str = r"^([^#\p{White_Space}\p{Cc}]+#[^#\p{White_Space}\p{Cc}]+|directive:[^#\p{White_Space}\p{Cc}]+|[^\p{White_Space}\p{Cc}]+://[^\p{White_Space}\p{Cc}]+)$";

const NOT_CHANGE_KINDS: &[&str] = &[
    "scenario",
    "scenario_state",
    "run",
    "work_event",
    "divergence",
    "trajectory",
    "strategy_item",
    "evidence",
    "subject",
    "finding",
    "finding_settlement",
    "item_event",
    "directive_event",
    "milestone_event",
];
const NOT_STATUS_KINDS: &[&str] = &[
    "scenario",
    "run",
    "work_event",
    "review",
    "divergence",
    "trajectory",
    "strategy_item",
    "evidence",
    "finding",
    "finding_settlement",
    "item_event",
    "directive_event",
    "milestone_event",
];
const NOT_DOMAIN_KINDS: &[&str] = &[
    "change",
    "task",
    "scenario",
    "scenario_state",
    "run",
    "work_event",
    "review",
    "divergence",
    "trajectory",
    "strategy_item",
    "evidence",
    "finding",
    "finding_settlement",
    "change_state",
    "item_event",
    "directive_event",
    "milestone_event",
];

pub(crate) static TABLES: Tables = Tables {
    rules: &[
        ("gate check", &[Rule::at_most_one(&["pull-request", "change"])]),
        ("ingest-plans", &[Rule::requires("dialect", &["plan-source"]), Rule::requires("plan-source", &["dialect"])]),
        ("migrate", &[Rule::requires("relayed-via", &["commit"]), Rule::requires("actor", &["relayed-via"]), Rule::requires("note", &["approver"]), Rule::requires("relay-ref", &["relayed-via"])]),
        (
            "query",
            &[
                Rule::forbids_in("kind", NOT_CHANGE_KINDS, &["change"]).code("QUERY_ARGUMENT_INVALID").help("`--change` applies only to `--kind change`, `--kind task`, `--kind change_state` and `--kind review`."),
                Rule::forbids_in("kind", NOT_STATUS_KINDS, &["status"]).code("QUERY_ARGUMENT_INVALID").help("`--status` applies only to `--kind change`, `--kind task`, `--kind subject`, `--kind change_state` and `--kind scenario_state`."),
                Rule::forbids_in("kind", NOT_DOMAIN_KINDS, &["domain"]).code("QUERY_ARGUMENT_INVALID").help("`--domain` applies only to `--kind subject`."),
            ],
        ),
        ("skills-install", &[Rule::at_most_one(&["harness", "no-harness"])]),
        ("skills-check", &[Rule::at_most_one(&["harness", "no-harness"])]),
        ("skills-doctor", &[Rule::at_most_one(&["harness", "no-harness"])]),
        ("retrieve", &[Rule::exactly_one(&["regime", "domain"]), Rule::requires("subject", &["domain"])]),
    ],
    validators: &[
        (
            "board",
            &[Validator {
                arguments: &["since"],
                code: "INPUT_INVALID",
                description: "Reads `--since` as a relative window (`<N>h`, `<N>d`, `<N>w`) or an RFC 3339 date/date-time; an RFC 3339 date must exist on the calendar: `2026-02-30` is refused.",
                rejects: &["canon board --since 2026-02-30 --json"],
            }],
        ),
        (
            "query",
            &[
                Validator {
                    arguments: &["kind", "status"],
                    code: "QUERY_ARGUMENT_INVALID",
                    description: "`--status` is one of the statuses of the queried kind: `open`, `done` for `task`; `proposed`, `in_progress`, `completed`, `archived` for `change`; `proposed`, `specced`, `building`, `verifying`, `shipped`, `retired` for `subject`.",
                    rejects: &["canon query --kind task --status proposed --json"],
                },
                Validator {
                    arguments: &["kind", "status"],
                    code: "INPUT_INVALID",
                    description: "`--status` of `--kind change_state` is one of `deferred`, `dropped`, `reopened`.",
                    rejects: &["canon query --kind change_state --status open --json"],
                },
                Validator {
                    arguments: &["kind", "status"],
                    code: "INPUT_INVALID",
                    description: "`--status` of `--kind scenario_state` is one of `retired`, `superseded`.",
                    rejects: &["canon query --kind scenario_state --status open --json"],
                },
                Validator { arguments: &["since"], code: "INPUT_INVALID", description: CALENDAR, rejects: &["canon query --kind evidence --since 2026-02-30 --json"] },
            ],
        ),
        (
            "export",
            &[
                Validator { arguments: &["before", "after"], code: "INPUT_INVALID", description: CALENDAR, rejects: &["canon export --kind change --before 2026-02-30 --json", "canon export --kind change --after 2026-02-30 --json"] },
                Validator {
                    arguments: &["after", "before"],
                    code: "INPUT_INVALID",
                    description: "`--after` (inclusive) is not later than `--before` (exclusive); an equal pair is an empty window, a reversed pair is refused before anything is read or written, with `--dry-run` and `--output` too.",
                    rejects: &["canon export --kind change --before 2026-01-02 --after 2026-02-01 --json"],
                },
            ],
        ),
        (
            "migrate",
            &[
                Validator {
                    arguments: &["relayed-via", "as"],
                    code: "INPUT_INVALID",
                    description: ROLE_DESCRIPTION,
                    rejects: &["canon migrate --commit --plan-digest abc --relayed-via ask --actor impl --approver alice --note ok"],
                },
                Validator {
                    arguments: &["relayed-via"],
                    code: "INPUT_INVALID",
                    description: VIA_DESCRIPTION,
                    rejects: &["canon migrate --commit --plan-digest abc --relayed-via \"a b\" --as implementer --actor impl --approver alice --note ok"],
                },
                Validator {
                    arguments: &["relayed-via", "actor"],
                    code: "INPUT_INVALID",
                    description: ACTOR_DESCRIPTION,
                    rejects: &["canon migrate --commit --plan-digest abc --relayed-via ask --as implementer --approver alice --note ok"],
                },
                Validator {
                    arguments: &["relayed-via", "approver", "note"],
                    code: "INPUT_INVALID",
                    description: ANSWER_RELAYED,
                    rejects: &["canon migrate --commit --plan-digest abc --relayed-via ask --as implementer --actor impl --approver alice"],
                },
            ],
        ),
        ("purge", &[Validator { arguments: &["before"], code: "INPUT_INVALID", description: CALENDAR, rejects: &["canon purge --kind run --before 2026-02-30 --json"] }]),
        (
            "retrieve",
            &[Validator {
                arguments: &["for-role", "regime"],
                code: "INPUT_INVALID",
                description: "`--for-role` equals the first segment of `--regime` (the role of the regime key).",
                rejects: &["canon retrieve --for-role reviewer --regime dev/canon/join-spine/9c93d024b1a2 --json"],
            }],
        ),
    ],
    domains: &[
        DomainRow::new(Scope::Arguments(&["trace"], "trace"), Domain::matching(TRACE_OPERAND)).inside(&["01ARZ3NDEKTSV4RRFFQ69G5FAV", "abcdef0", "loop-change_9_9", " a_1_2 ", "auth.login.01"]).outside(&["abc", "not a shape!", "abcdef", "a_1", "a__2", "a_1_x", "a_1_2_"]),
        DomainRow::new(Scope::Arguments(&["items defer", "items mark", "items replace"], "item"), Domain::matching(ITEM_ID))
            .inside(ITEM_INSIDE)
            .outside(ITEM_OUTSIDE),
        DomainRow::new(Scope::Arguments(&["items replace"], "same"), Domain::matching(ITEM_ID))
            .inside(ITEM_INSIDE)
            .outside(ITEM_OUTSIDE),
        DomainRow::new(Scope::Arguments(&["items replace"], "changed"), Domain::matching(ITEM_ID))
            .inside(ITEM_INSIDE)
            .outside(ITEM_OUTSIDE),
        DomainRow::new(Scope::Arguments(&["items replace"], "split"), Domain::matching(ITEM_ID))
            .inside(ITEM_INSIDE)
            .outside(ITEM_OUTSIDE),
        DomainRow::new(Scope::Arguments(&["directives mark"], "into"), Domain::matching(ITEM_ID))
            .inside(ITEM_INSIDE)
            .outside(ITEM_OUTSIDE),
        DomainRow::new(Scope::Arguments(&["items replace"], "instead"), Domain::matching(ITEM_ID))
            .inside(ITEM_INSIDE)
            .outside(ITEM_OUTSIDE),
        DomainRow::new(Scope::Arguments(&["items list"], "below"), Domain::matching(ITEM_ID))
            .inside(&["design#login", "scenario#root/auth.login.01", "standing#tests"])
            .outside(&["", "login", "#login", "design#", "a b#c", "a#b#c"]),
        DomainRow::new(Scope::Arguments(&["works list", "works search"], "item"), Domain::matching(TARGET))
            .inside(&["design#login", "acme/widget:design#login", "directive:41", "https://example.com/a#b"])
            .outside(&["", "login", "design#", "a b#c", "a#b#c"]),
        DomainRow::new(Scope::Arguments(&["works describe", "works open"], "items"), Domain::matching(TARGET))
            .inside(&["design#login", "acme/widget:design#login", "directive:41", "https://example.com/a#b"])
            .outside(&["", "login", "design#", "a b#c", "a#b#c"]),
        // The text is not blank once trimmed; the handler refuses it before it opens the index.
        DomainRow::new(Scope::Arguments(&["search"], "text"), Domain::matching(NOT_BLANK)).inside(&["timeout", " a "]).outside(&["", "   "]),
        DomainRow::new(Scope::Arguments(&["login", "logout"], "server"), Domain::matching(SERVER_URL))
            .inside(&["https://canon.example.com", "http://127.0.0.1:8080/", " https://c "])
            .outside(&["canon.example.com", "https://", "https:///x", "ftp://c", ""]),
        DomainRow::new(Scope::Arguments(&["gate check", "changes list", "workflows waive"], "pull-request"), Domain::matching(PULL_REQUEST))
            .inside(&["57", "acme/widget#57", "https://github.com/acme/widget/pull/57"])
            .outside(&["", "0", "widget#57", "acme/widget", "acme/widget#0"]),
        DomainRow::new(Scope::Arguments(&["init"], "language"), Domain::matching(LANGUAGE)).inside(&["ko", "en-US", " zh-Hant ", "KO"]).outside(&["", "e", "eng1", "en-", "en--us", "한국어", "en-abcdefghi"]),
        DomainRow::new(Scope::Arguments(&["regime-show"], "role-segment"), Domain::matching(REGIME_SEGMENT)).inside(&["reviewer", " a b ", "/x/"]).outside(&["", "  ", "/", " / "]),
        DomainRow::new(Scope::Arguments(&["regime-show"], "repo-name"), Domain::matching(REGIME_SEGMENT)).inside(&["my-repo", "A B"]).outside(&["", "  ", "//"]),
        DomainRow::new(Scope::Arguments(&["regime-show"], "area"), Domain::matching(REGIME_SEGMENT)).inside(&["api", "a/b"]).outside(&["", "\t", "/ /"]),
        DomainRow::new(Scope::Arguments(&["regime-show"], "hash"), Domain::matching(REGIME_HASH)).inside(&["abcdef", " ABCDEF0123 ", "0123456789abcdef"]).outside(&["", "abcde", "abcdeg", "ab cdef", "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789a"]),
    ],
};
