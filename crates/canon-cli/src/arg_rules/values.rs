//! The three value rules of 0.37 (`canon-0-37-option-values`): an option of the same name has the same domain in every command that has it.
//!
//! - an id (`--project`, `--role`, `--domain`): a kebab slug, [`super::KEBAB`]. `--project` and `--role` get it from the shared rows by value name
//!   (`mod.rs`); `--domain` is below;
//! - a name (`--actor`, `--approver`, `--relayed-via`) and a sentence (`--reason`, `--summary`, `--override-reason`): one line of text,
//!   [`super::LINE_TEXT`]. The white space around it is taken and trimmed (the value parser of the option, `cli::trimmed`), a value that is
//!   blank once trimmed and one with a control character, a line separator or a paragraph separator inside it is refused;
//! - the bounds: `--round` starts at 1 wherever it is, `--limit` too (`mod.rs` for the listings, below for `retrieve`), and the key of
//!   `--regime` is the same for the two commands that take it.
//!
//! A value outside its domain is refused as `INPUT_INVALID` with the reason `INVALID_VALUE` at the argument's pointer, whatever the command
//! (ATIP-0020 1.1): a domain carries no code of its own.

use atip::domain::Domain;

use super::{DomainRow, KEBAB, LINE_TEXT, NOT_BLANK, REGIME_KEY, Scope, Tables};

/// Values the one-line text domain takes: the white space around is the parser's to trim, the middle keeps its spaces and its no-break
/// spaces, and any script is text.
const TEXT_INSIDE: &[&str] = &[
    "alice",
    " alice ",
    "\talice\n",
    "a b",
    "a\u{a0}b",
    "a\u{3000}b",
    "알리스",
    "a\u{2028}",
    "\u{85}a",
];
/// Values it refuses: nothing, only white space, and a control character, a line separator or a paragraph separator inside the text.
const TEXT_OUTSIDE: &[&str] = &[
    "",
    " ",
    "\t",
    "\n",
    "\u{85}",
    "\u{2028}",
    "a\nb",
    "a\rb",
    "a\tb",
    "a\u{b}b",
    "a\u{c}b",
    "a\u{1b}b",
    "a\u{7f}b",
    "a\u{1}b",
    "a\u{8}b",
    "a\u{e}b",
    "a\u{1a}b",
    "a\u{1c}b",
    "a\u{1f}b",
    "a\u{80}b",
    "a\u{85}b",
    "a\u{2028}b",
    "a\u{2029}b",
];
/// The sentence rows' own: a sentence with spaces in it.
const SENTENCE_INSIDE: &[&str] = &[
    "the engine drops the event",
    " a ",
    "\ta\n",
    "a\u{a0}b",
    "한 줄의 이유",
    "a\u{2029}",
];

/// A name option's row: [`LINE_TEXT`].
const fn name(commands: &'static [&'static str], option: &'static str) -> DomainRow {
    DomainRow::new(
        Scope::Arguments(commands, option),
        Domain::matching(LINE_TEXT),
    )
    .inside(TEXT_INSIDE)
    .outside(TEXT_OUTSIDE)
}

/// A sentence option's row: [`LINE_TEXT`].
const fn sentence(commands: &'static [&'static str], option: &'static str) -> DomainRow {
    DomainRow::new(
        Scope::Arguments(commands, option),
        Domain::matching(LINE_TEXT),
    )
    .inside(SENTENCE_INSIDE)
    .outside(TEXT_OUTSIDE)
}

pub(crate) static TABLES: Tables = Tables {
    rules: &[],
    validators: &[],
    domains: &[
        // ---------------------------------------------------------------------------------------------- a name: --actor
        // The relay's actor is also one word: that is the validator of the four relayed commands, not this domain, so its inside values are one word.
        DomainRow::new(
            Scope::Arguments(
                &[
                    "briefs approve",
                    "briefs attribute",
                    "changes create",
                    "changes link",
                    "changes unlink",
                    "texts put",
                    "policy approve",
                    "migrate",
                    "changes defer",
                    "changes drop",
                    "changes reopen",
                    "scenarios retire",
                    "scenarios supersede",
                    "scenarios amend",
                ],
                "actor",
            ),
            Domain::matching(LINE_TEXT),
        )
        .inside(&["impl", " impl ", "impl\n", "\timpl"])
        .outside(TEXT_OUTSIDE),
        name(&["runs create"], "actor"),
        name(
            &[
                "divergences add",
                "divergences defer",
                "divergences resolve",
                "divergences accept",
            ],
            "actor",
        ),
        name(
            &[
                "ci-runs add",
                "evidence add",
                "evidence add-all",
                "evidence audit",
            ],
            "actor",
        ),
        name(&["features create", "scenarios create"], "actor"),
        name(
            &["findings create", "findings close", "findings settle"],
            "actor",
        ),
        name(
            &[
                "reviews brief",
                "reviews change",
                "reviews scenario",
                "reviews surface",
            ],
            "actor",
        ),
        name(&["strategies rollback"], "actor"),
        name(&["subjects move", "subjects create"], "actor"),
        name(
            &[
                "workflows done",
                "workflows skip",
                "workflows judge",
                "workflows verify",
                "workflows waive",
                "workflows unwaive",
                "workflows retire",
                "workflows close",
            ],
            "actor",
        ),
        DomainRow::new(
            Scope::Arguments(
                &[
                    "works ask",
                    "directives mark",
                    "directives migrate-links",
                    "directives register",
                    "items defer",
                    "items mark",
                    "items replace",
                    "milestones health",
                    "milestones reschedule",
                    "works align",
                    "works block",
                    "works claim",
                    "works close",
                    "works describe",
                    "works hand",
                    "works look",
                    "works open",
                    "works release",
                    "works save",
                    "works searched",
                    "works settle",
                    "works settle-released",
                    "works take-over",
                    "works verify",
                    "works wait",
                    "works withdraw",
                    "works-import",
                ],
                "actor",
            ),
            Domain::matching(LINE_TEXT),
        )
        .inside(&["impl", " impl ", "impl\n", "\timpl"])
        .outside(TEXT_OUTSIDE),
        // -------------------------------------------------------------------- the people and things a work names: --whom, --on
        name(&["works ask"], "whom"),
        name(&["works search"], "word"),
        name(
            &[
                "works hand",
                "works list",
                "works check-dispatch",
                "works check-directive",
            ],
            "receiver",
        ),
        name(&["works open", "works describe"], "surface"),
        name(
            &["works open", "works describe", "works hand"],
            "commissioned-by",
        ),
        sentence(&["works open", "works describe", "works hand"], "order-ref"),
        sentence(&["works open", "works describe"], "stage-owner"),
        sentence(&["works hand", "works check-dispatch"], "stage"),
        name(&["works block", "works wait"], "on"),
        DomainRow::new(
            Scope::Arguments(
                &["works settle-released", "directives mark"],
                "release-repo",
            ),
            Domain::matching(LINE_TEXT),
        )
        .inside(&["acme/shop", " acme/shop ", "\tacme/shop\n"])
        .outside(TEXT_OUTSIDE),
        name(&["directives register"], "source-ref"),
        name(&["directives mark"], "tag"),
        name(&["directives mark"], "evidence"),
        name(&["directives mark"], "enforced-by"),
        name(&["directives mark"], "work-repo"),
        name(&["docs check"], "changed-since"),
        name(&["docs check", "workflows waive"], "approval-ref"),
        name(&["docs number"], "owner"),
        sentence(&["docs number"], "due"),
        DomainRow::new(
            Scope::Arguments(&["works settle-released"], "release-version"),
            Domain::matching(LINE_TEXT),
        )
        .inside(&["0.78.0", " v0.78.0 ", "\t1.2.3-rc.1\n"])
        .outside(TEXT_OUTSIDE),
        sentence(&["works close"], "what-changed"),
        sentence(&["works close", "works verify"], "verified-at"),
        sentence(&["works close", "works verify"], "basis-rev"),
        sentence(&["works close", "works verify"], "verify-command"),
        sentence(&["works close", "works verify"], "verify-output"),
        sentence(&["works close", "works verify"], "run-verify"),
        sentence(&["works close"], "non-convergence"),
        sentence(&["works close"], "escalated-to"),
        sentence(&["works close"], "requested"),
        sentence(&["works close"], "unmet"),
        sentence(&["works close"], "no-change-reason"),
        // ------------------------------------------------------------------------------------------- a name: --approver
        name(
            &[
                "briefs approve",
                "policy approve",
                "changes defer",
                "changes drop",
                "changes reopen",
                "scenarios retire",
                "scenarios supersede",
                "scenarios amend",
                "findings settle",
                "workflows retire",
                "workflows close",
            ],
            "approver",
        ),
        name(&["divergences accept"], "approver"),
        name(&["migrate"], "approver"),
        name(&["evidence approval-payload"], "approver"),
        name(&["strategies approval-payload"], "approver"),
        name(&["evidence add"], "approver"),
        // --------------------------------------------------------------------------------------- a name: --relayed-via
        // That it is one word (no white space, parenthesis or quote) is the validator of the four commands.
        DomainRow::new(
            Scope::Arguments(
                &[
                    "briefs approve",
                    "policy approve",
                    "divergences accept",
                    "migrate",
                    "changes defer",
                    "changes drop",
                    "changes reopen",
                    "scenarios retire",
                    "scenarios supersede",
                    "scenarios amend",
                    "findings settle",
                    "workflows retire",
                    "workflows close",
                ],
                "relayed-via",
            ),
            Domain::matching(LINE_TEXT),
        )
        .inside(&["ask", "AskUserQuestion", " chat "])
        .outside(TEXT_OUTSIDE),
        // 0.58a (F2): where a relayed decision says the human answered (`GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>`, or `https://...`), no whitespace inside.
        DomainRow::new(
            Scope::Arguments(
                &[
                    "briefs approve",
                    "policy approve",
                    "divergences accept",
                    "migrate",
                    "changes defer",
                    "changes drop",
                    "changes reopen",
                    "scenarios retire",
                    "scenarios supersede",
                    "scenarios amend",
                    "findings settle",
                    "workflows retire",
                    "workflows close",
                ],
                "relay-ref",
            ),
            Domain::matching("^\\p{White_Space}*[^\\p{White_Space}]+\\p{White_Space}*$"),
        )
        .inside(&["issue:123", "https://example.com/1", " session:abc#1 "])
        .outside(&["", " ", "a b", "a\tb"]),
        // ------------------------------------------------------------------------------------------ a sentence: --reason
        sentence(
            &["divergences add", "divergences defer", "divergences accept"],
            "reason",
        ),
        sentence(
            &[
                "changes defer",
                "changes drop",
                "changes link",
                "changes reopen",
                "scenarios retire",
                "scenarios supersede",
                "scenarios amend",
            ],
            "reason",
        ),
        // A reference is what a reader can open (a link, a commit, a file, the date of a conversation): the domain `evidence add --ref` has (one domain per option name, atip.optionvalues.12).
        DomainRow::new(
            Scope::Arguments(
                &[
                    "changes defer",
                    "changes drop",
                    "changes reopen",
                    "scenarios retire",
                    "scenarios supersede",
                    "scenarios amend",
                ],
                "ref",
            ),
            Domain::matching(NOT_BLANK),
        )
        .inside(&["https://example.com/pr/147", " a "])
        .outside(&["", " ", "\t"]),
        sentence(
            &[
                "directives mark",
                "items defer",
                "items mark",
                "milestones reschedule",
                "works align",
                "works describe",
                "works open",
                "works take-over",
                "works withdraw",
            ],
            "reason",
        ),
        DomainRow::new(
            Scope::Arguments(
                &["works ask", "works block", "works settle", "works wait"],
                "ref",
            ),
            Domain::matching(NOT_BLANK),
        )
        .inside(&["https://example.com/pr/147", " a "])
        .outside(&["", " ", "\t"]),
        sentence(&["findings close"], "reason"),
        sentence(
            &["strategies rollback", "strategies approval-payload"],
            "reason",
        ),
        sentence(&["subjects move"], "reason"),
        // `findings settle` refuses a blank reason as `FINDING_REASON_REQUIRED`, not as a value outside the domain, so no
        // blank stands among its outside values.
        DomainRow::new(
            Scope::Arguments(&["findings settle"], "reason"),
            Domain::matching(LINE_TEXT),
        )
        .inside(SENTENCE_INSIDE)
        .outside(&["a\nb", "a\rb", "a\tb", "a\u{1b}b"]),
        // ---------------------------------------------------------------------------------------- a sentence: --summary
        sentence(
            &["evidence add", "evidence add-all", "evidence audit"],
            "summary",
        ),
        sentence(&["findings create"], "summary"),
        sentence(&["subjects create"], "summary"),
        // ------------------------------------------------------------------------------------ a sentence: --override-reason
        sentence(
            &["evidence add", "evidence add-all", "evidence audit"],
            "override-reason",
        ),
        sentence(&["subjects move"], "override-reason"),
        // ---------------------------------------------------------------------------------------------- an id: --domain
        // The subject's domain is a kebab slug wherever it is given; whether it is in the repo's vocabulary is state.
        DomainRow::new(
            Scope::Arguments(&["subjects create"], "domain"),
            Domain::matching(KEBAB),
        )
        .inside(&["dev", "a-1"])
        .outside(&["Dev", "a_b", "-a", "a-", "a--b", "d e", ""]),
        DomainRow::new(
            Scope::Arguments(&["subjects move"], "pir-days"),
            Domain::Integer {
                minimum: Some(1),
                maximum: Some(7),
            },
        ),
        DomainRow::new(
            Scope::Arguments(&["reviews brief"], "round"),
            Domain::at_least(1),
        ),
        DomainRow::new(
            Scope::Arguments(&["query"], "domain"),
            Domain::matching(KEBAB),
        )
        .inside(&["dev", "a-1"])
        .outside(&["Dev", "a_b", "-a", "a-", "a--b", "d e", ""]),
        DomainRow::new(
            Scope::Arguments(&["retrieve"], "domain"),
            Domain::matching(KEBAB),
        )
        .inside(&["join-spine", "a-1"])
        .outside(&["Join", "a_b", "-a", "a-", "a--b", "d e", ""]),
        // ----------------------------------------------------------------------------------------------- the bounds
        // `--round` is 1-based wherever it is given; `findings create` and `findings close` hold it in `evidence.rs`.
        DomainRow::new(
            Scope::Arguments(
                &[
                    "divergences add",
                    "divergences defer",
                    "divergences resolve",
                ],
                "round",
            ),
            Domain::at_least(1),
        ),
        // The regime key is one rule for both commands that take it; `runs create` also holds `--role` to its first segment (its validator).
        DomainRow::new(
            Scope::Arguments(&["retrieve", "runs create"], "regime"),
            Domain::matching(REGIME_KEY),
        )
        .inside(&[
            "reviewer/canon/join-spine/9c93d024b1a2",
            "reviewer/b/c/abcdef",
        ])
        .outside(&[
            "reviewer/b/c",
            "reviewer/b/c/d/abcdef",
            "reviewer//c/abcdef",
            "reviewer/b/c/ABCDEF",
            "reviewer/b/c/abcde",
            "reviewer/b c/c/abcdef",
        ]),
    ],
};
