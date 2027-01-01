//! Rows of the commands that author and approve: briefs, subjects, scenarios, policy, strategies, prompts, context packs.

mod validators;
mod validators_extra;

use super::{DomainRow, KEBAB, Rule, Scope, Tables};
use atip::domain::Domain;

/// The author of a brief (0.56): the actor is one word, since it is compared with the approving actor of a delegated approval.
pub(crate) const AUTHOR_ACTOR: &str = "The author of the brief is named by one word, `--actor` or the `CANON_ACTOR` variable (required by the catalog), since a delegated approval is refused to the actor of any author record.";
pub(crate) const AUTHOR_SESSION: &str = "The author's session is named, `--session`, else the `CANON_SESSION` variable, else the harness's own (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, the first one set), since a delegated approval is refused to the session of any author record; a `--session` that differs from the harness's is refused.";
/// Who writes a text or a link (0.63).
pub(crate) const WRITER_ACTOR: &str = "The writer is named by one word, `--actor` or the `CANON_ACTOR` variable (required by the catalog).";
pub(crate) const WRITER_SESSION: &str = "The writer's session is named, `--session`, else the `CANON_SESSION` variable, else the harness's own (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, the first one set).";
pub(crate) const LINK_URL: &str =
    "The URL is that of a pull request, a branch or a commit on a code host.";
/// The item ids below have the reserved shape of `id` (ATIP-0019 8), which no operation narrows: the form an operation reads
/// beyond it is a validator over `id`, refused as `INPUT_INVALID` with the reason `INVALID_VALUE` (ATIP-0020 1.2).
pub(crate) const SCENARIO_TAG: &str = "the id is a scenario tag `<area>.<surface>.<nn>` (two `[a-z0-9-]+` words and two or more digits), with at most one leading `@`.";
pub(crate) const SURFACE: &str =
    "the id is `<area>.<surface>`: two `[a-z0-9-]+` words and exactly one `.`.";
pub(crate) const NAME_AT_VERSION: &str =
    "the id is `NAME@VERSION`: both parts non-empty, and no second `@`.";
pub(crate) const PACK_ID: &str =
    "the id is a context pack id: `sha256:` and 64 lower-case hex digits.";
pub(crate) const TASK_NUMBER: &str = "the id is the task's number in its change's plan: digits, with `.` between levels (`3`, `3.1`).";
pub(crate) const ONE_LINE_TITLE: &str = "the title is one line: it holds no line break.";
pub(crate) const OFF_ROADMAP: &str = "the reason is one line that says something.";
pub(crate) const ONE_LINE_FLOW: &str = "the flow step is one line: it holds no line break.";
/// One `--digest` entry: `<change>=sha256:<digest>`, the change not empty.
pub(crate) const DIGEST: &str = "^[^=]+=(sha256:[^\u{0}]*|[0-9a-fA-F]{8,63})$";

/// What a work delivers, and something said of it. Who delivers it may be left out here: that has a refusal of its own.
pub(crate) const DELIVERS: &str =
    "^(text|code|tests|measurement|review|release|table|decision|rows)=[^\\p{Cc}]*$";
pub(crate) const OF_A_ROW: &str = "^(text|code|tests|measurement|review|release|table|decision|rows)=[^\\p{Cc}]*[^\\p{White_Space}\\p{Cc}][^\\p{Cc}]*$";
pub(crate) const BECAUSE: &str =
    "^(after|omitted|wrong|changed|conflicts):[A-Za-z0-9._~:@-]{1,128}$";
pub(crate) const WORK_ID: &str = "^[A-Za-z0-9._~:@-]{1,128}$";
/// The id of a text, as the `id` of a route has it.
pub(crate) const TEXT_ID: &str = "^[A-Za-z0-9._~:@-]+$";
/// The number of a directive, never its text.
pub(crate) const DIRECTIVE: &str = "^[^\\p{White_Space}\\p{Cc}]{1,64}$";
pub(crate) const BRANCH: &str = "^[^\\p{White_Space}\\p{Cc}-][^\\p{White_Space}\\p{Cc}]*$";
pub(crate) const FOR_REPOSITORY: &str = "^(none|[A-Za-z0-9._-]+/[A-Za-z0-9._-]+)$";
pub(crate) const ANSWER_OF_A_WORK: &str =
    "an answer is `join`, `use`, `rest`, `split` or `separately`, a colon and the id of a work.";
pub(crate) const NONE_ALONE: &str =
    "`none` stands alone: a work of no repository is for no other either.";
pub(crate) const TWO_PARTS: &str =
    "an item is split into two or more items; one alone is `--same` or `--changed`.";
pub(crate) const A_NUMBER_ALONE: &str =
    "the number of a directive stands alone, without `directive:` before it.";
pub(crate) const A_REASON: &str =
    "the reason itself stands there, never the empty place of a printed form, such as `<TEXT>`.";
pub(crate) const A_DECISION: &str = "the decision itself stands there, never the empty place of a printed form, such as `decision:reference`.";
/// What somebody can open to read why: a decision, an address, a pull request or an issue, a commit, evidence.
pub(crate) const DECISION: &str = r"^((decision|evidence):[^<>\p{White_Space}\p{Cc}]+|[A-Za-z][A-Za-z0-9+.-]*://[^<>\p{White_Space}\p{Cc}]+|([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)?#[0-9]+|[0-9a-fA-F]{7,64})$";
pub(crate) const LARGER_WORK: &str =
    "a work about several items or with a list is no fix: it names its kind.";
pub(crate) const ONE_DELIVERS_A_FIX: &str =
    "a work that several deliver is no fix: it names its kind.";
pub(crate) const OF_ROW_INSIDE: &[&str] = &["code=ada", "text=a b", "rows=x=y"];
pub(crate) const OF_ROW_OUTSIDE: &[&str] =
    &["", "code", "code=", "code= ", "size=1", "=ada", "code=a\nb"];

pub(crate) const OPENING: &[&str] = &["works open"];
pub(crate) const SEARCHING: &[&str] = &["works open", "works searched"];

pub(crate) const fn of_a_row(options: &'static [&'static str], option: &'static str) -> DomainRow {
    DomainRow::new(
        Scope::Arguments(options, option),
        Domain::matching(OF_A_ROW),
    )
    .inside(OF_ROW_INSIDE)
    .outside(OF_ROW_OUTSIDE)
}

pub(crate) static TABLES: Tables = Tables {
    rules: &[
        (
            "briefs approve",
            &[
                Rule::at_least_one(&["approver", "delegated"]),
                Rule::at_least_one(&["note", "delegated"]),
                Rule::requires("relay-ref", &["relayed-via"]),
                Rule::forbids("delegated", &["approver", "relayed-via", "relay-ref"]),
            ],
        ),
        (
            "changes defer",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
            ],
        ),
        (
            "changes drop",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
            ],
        ),
        (
            "changes link",
            &[
                Rule::exactly_one(&["url", "replaced-by"]),
                Rule::requires("replaced-by", &["reason"]),
                Rule::requires("reason", &["replaced-by"]),
            ],
        ),
        (
            "changes reopen",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
            ],
        ),
        (
            "changes unlink",
            &[Rule::exactly_one(&["url", "replaced-by"])],
        ),
        (
            "findings settle",
            &[
                Rule::requires("relayed-via", &["commit"]),
                Rule::requires("relay-ref", &["relayed-via"]),
                Rule::forbids("delegated", &["approver", "relayed-via", "relay-ref"]),
            ],
        ),
        (
            "workflows retire",
            &[
                Rule::requires("relayed-via", &["commit"]),
                Rule::requires("relay-ref", &["relayed-via"]),
                Rule::forbids("delegated", &["approver", "relayed-via", "relay-ref"]),
            ],
        ),
        (
            "workflows close",
            &[
                Rule::requires("relayed-via", &["commit"]),
                Rule::requires("relay-ref", &["relayed-via"]),
                Rule::forbids("delegated", &["approver", "relayed-via", "relay-ref"]),
                Rule::forbids("allow-unshipped", &["delegated"]).help(
                    "Closing an unshipped change's workflow requires a person's `--approver` and forbids `--delegated`.",
                ),
            ],
        ),
        (
            "policy approve",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
                Rule::requires("relayed-via", &["note"]),
            ],
        ),
        ("scenarios create", &[Rule::requires("change", &["flow"])]),
        ("works search", &[Rule::at_least_one(&["word", "item"])]),
        (
            "items replace",
            &[
                Rule::exactly_one(&["item", "source", "moved"]),
                Rule::exactly_one(&["same", "changed", "split", "dropped", "moved", "back"]),
                Rule::requires("moved", &["diff"]),
                Rule::requires("back", &["source"]),
                Rule::forbids("source", &["same", "changed", "split", "instead"]),
                Rule::requires("dropped", &["decision"]),
                Rule::requires("decision", &["dropped"]),
                Rule::requires("instead", &["dropped"]),
            ],
        ),
        (
            "items mark",
            &[
                Rule::requires_in("mark", &["note"], &["reason"]),
                Rule::requires_in("mark", &["changed"], &["decision"]),
                Rule::requires_in("mark", &["looked"], &["for"]),
                Rule::forbids_in("mark", &["changed", "looked"], &["reason"]),
                Rule::forbids_in("mark", &["note", "looked"], &["decision"]),
                Rule::forbids_in("mark", &["note", "changed"], &["for"]),
            ],
        ),
        (
            "directives list",
            &[Rule::at_most_one(&["directive-state", "left"])],
        ),
        (
            "directives mark",
            &[
                Rule::requires_in("mark", &["settled"], &["into"]),
                Rule::requires_in("mark", &["answered"], &["decision"]),
                Rule::requires_in("mark", &["done"], &["evidence"]),
                Rule::requires_in("mark", &["standing"], &["enforced-by"]),
                Rule::requires_in("mark", &["merged"], &["pr", "rev"]),
                Rule::requires_in("mark", &["released"], &["tag", "rev"]),
                Rule::requires_in("mark", &["nothing", "open"], &["reason"]),
                Rule::requires_in("mark", &["exclude-work"], &["work", "reason"]),
                Rule::requires_in("mark", &["link-work"], &["work"]),
                Rule::forbids_in(
                    "mark",
                    &[
                        "answered",
                        "done",
                        "standing",
                        "merged",
                        "released",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["into"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "done",
                        "standing",
                        "merged",
                        "released",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["decision"],
                ),
                Rule::forbids_in(
                    "mark",
                    &["settled", "answered", "done", "merged", "released"],
                    &["reason"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "answered",
                        "done",
                        "standing",
                        "released",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["pr"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "answered",
                        "done",
                        "standing",
                        "merged",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["tag"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "answered",
                        "done",
                        "standing",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["rev"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "answered",
                        "done",
                        "standing",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["release-repo"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "answered",
                        "standing",
                        "merged",
                        "released",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["evidence"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled",
                        "answered",
                        "done",
                        "merged",
                        "released",
                        "nothing",
                        "open",
                        "exclude-work",
                        "link-work",
                    ],
                    &["enforced-by"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled", "answered", "standing", "merged", "released", "nothing", "open",
                    ],
                    &["work"],
                ),
                Rule::forbids_in(
                    "mark",
                    &[
                        "settled", "answered", "done", "standing", "merged", "released", "nothing",
                        "open",
                    ],
                    &["work-repo"],
                ),
            ],
        ),
        (
            "docs check",
            &[
                Rule::requires("changed-since", &["until", "approval-ref"]),
                Rule::requires("until", &["changed-since", "approval-ref"]),
                Rule::requires("approval-ref", &["changed-since", "until"]),
            ],
        ),
        ("works open", &[Rule::requires("reason", &["answer"])]),
        ("works describe", &[Rule::requires("reason", &["answer"])]),
        ("works ask", &[Rule::at_least_one(&["ref", "note"])]),
        ("works settle", &[Rule::at_least_one(&["ref", "note"])]),
        (
            "works align",
            &[
                Rule::at_least_one(&["milestone", "off-roadmap", "remove-directive"]).help(
                    "Pass `--milestone <id>`, `--off-roadmap <reason>`, or `--remove-directive <id> --reason <text>`.",
                ),
                Rule::at_most_one(&["milestone", "off-roadmap"]).help(
                    "Pass either `--milestone` or `--off-roadmap`, not both.",
                ),
                Rule::requires("remove-directive", &["reason"]).help(
                    "Pass `--reason <text>` explaining why the directive is detached.",
                ),
                Rule::requires("reason", &["remove-directive"]).help(
                    "`--reason` is only used with `--remove-directive`.",
                ),
            ],
        ),
        (
            "workflows waive",
            &[Rule::requires("pull-request", &["one-pr"]).help(
                "`--pull-request` scopes a `--one-pr` waiver; add `--one-pr` or omit `--pull-request`.",
            )],
        ),
        (
            "scenarios retire",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
            ],
        ),
        (
            "scenarios supersede",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
            ],
        ),
        (
            "scenarios amend",
            &[
                Rule::requires("actor", &["relayed-via"]),
                Rule::requires("relay-ref", &["relayed-via"]),
            ],
        ),
        (
            "strategies promote",
            &[
                Rule::requires("evaluation", &["approval"]),
                Rule::requires("approval", &["evaluation"]),
                Rule::requires("signature-file", &["approval"]),
            ],
        ),
    ],
    validators: validators::VALIDATORS,
    domains: &[
        DomainRow::new(
            Scope::Arguments(&["works describe", "works open"], "deliver"),
            Domain::matching(DELIVERS),
        )
        .inside(&["code=ada", "code=none", "code="])
        .outside(&["", "code", "size=ada", "code=a\nb"]),
        DomainRow::new(
            Scope::Arguments(
                &[
                    "directives mark",
                    "items mark",
                    "items replace",
                    "milestones reschedule",
                ],
                "decision",
            ),
            Domain::matching(DECISION),
        )
        .inside(&[
            "decision:77",
            "#412",
            "acme/widget#412",
            "https://example.com/a",
            "3f2a91bc",
            "evidence:run-1",
        ])
        .outside(&[
            "",
            "why not",
            "<decision>",
            "decision:",
            "decision:<ref>",
            "#",
            "412",
        ]),
        DomainRow::new(
            Scope::Arguments(&["items mark"], "for"),
            Domain::matching(WORK_ID),
        )
        .inside(&["hof_1", "a:b@c~d.e-f"])
        .outside(&["", "a b", "a/b"]),
        of_a_row(SEARCHING, "closest"),
        of_a_row(SEARCHING, "looked"),
        of_a_row(SEARCHING, "words"),
        of_a_row(OPENING, "able"),
        of_a_row(OPENING, "tried"),
        of_a_row(OPENING, "gave"),
        DomainRow::new(
            Scope::Arguments(&["works close"], "delivered"),
            Domain::matching(OF_A_ROW),
        )
        .inside(OF_ROW_INSIDE)
        .outside(OF_ROW_OUTSIDE),
        DomainRow::new(
            Scope::Arguments(&["works close"], "passed"),
            Domain::matching(OF_A_ROW),
        )
        .inside(OF_ROW_INSIDE)
        .outside(OF_ROW_OUTSIDE),
        DomainRow::new(
            Scope::Arguments(&["works describe", "works open"], "because"),
            Domain::matching(BECAUSE),
        )
        .inside(&["wrong:5ad569a6", "after:hof_1"])
        .outside(&["", "wrong", "wrong:", "maybe:5ad569a6", "wrong:a b"]),
        DomainRow::new(
            Scope::Arguments(&["works open", "directives mark"], "work"),
            Domain::matching(WORK_ID),
        )
        .inside(&["hof_1", "a:b@c~d.e-f"])
        .outside(&["", "a b", "a/b"]),
        DomainRow::new(
            Scope::Arguments(
                &[
                    "directives mark",
                    "works check-directive",
                    "works check-dispatch",
                    "works describe",
                    "works list",
                    "works open",
                    "works report",
                ],
                "directive",
            ),
            Domain::matching(DIRECTIVE),
        )
        .inside(&["41", "41/2", "dir_2fcc"])
        .outside(&["", "do it soon", "a\tb"]),
        DomainRow::new(
            Scope::Arguments(&["texts get"], "also"),
            Domain::matching(TEXT_ID),
        )
        .inside(&["canon.yaml", ".canon~specs~kind:feature~a.feature"])
        .outside(&["", "a b", "a/b"]),
        DomainRow::new(
            Scope::Arguments(&["directives list"], "directives"),
            Domain::matching(DIRECTIVE),
        )
        .inside(&["41", "41/2", "dir_2fcc"])
        .outside(&["", "do it soon", "a\tb"]),
        DomainRow::new(
            Scope::Arguments(&["works align"], "remove-directive"),
            Domain::matching(DIRECTIVE),
        )
        .inside(&["41", "41/2", "dir_2fcc"])
        .outside(&["", "do it soon", "a\tb"]),
        DomainRow::new(
            Scope::Arguments(&["works describe", "works open"], "branch"),
            Domain::matching(BRANCH),
        )
        .inside(&["main", "feat/login-2"])
        .outside(&["", "-x", "a b"]),
        DomainRow::new(
            Scope::Arguments(
                &["works describe", "works list", "works open"],
                "for-repository",
            ),
            Domain::matching(FOR_REPOSITORY),
        )
        .inside(&["none", "acme/widget"])
        .outside(&["", "acme", "acme/", "acme/a b", "a/b/c"]),
        DomainRow::new(
            Scope::Arguments(&["scenarios create"], "lane"),
            Domain::matching(KEBAB),
        )
        .inside(&["a", "a-1"])
        .outside(&["A", "a_b", "-a", "a-", "a--b", ""]),
        DomainRow::new(
            Scope::Arguments(&["scenarios create"], "case"),
            Domain::matching(KEBAB),
        )
        .inside(&["a", "a-1"])
        .outside(&["A", "a_b", "-a", "a-", "a--b", ""]),
        // A shown digest: `<change>=sha256:<digest>`.
        DomainRow::new(
            Scope::Arguments(&["briefs approve", "reviews brief"], "digest"),
            Domain::matching(DIGEST),
        )
        .inside(&["add-login=sha256:0123456789abcdef", "add-login=sha256:"])
        .outside(&[
            "add-login",
            "=sha256:aa",
            "add-login=aa",
            "add-login=SHA256:aa",
            "add-login=sha256",
            "",
        ]),
    ],
};

pub(crate) static EXTRA_TABLES: Tables = Tables {
    rules: &[],
    validators: validators_extra::VALIDATORS,
    domains: &[],
};
