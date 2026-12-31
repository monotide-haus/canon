//! Validator tables for authoring commands.

use crate::arg_rules::authoring::{
    A_DECISION, A_NUMBER_ALONE, A_REASON, ANSWER_OF_A_WORK, AUTHOR_ACTOR, AUTHOR_SESSION,
    LARGER_WORK, LINK_URL, NAME_AT_VERSION, NONE_ALONE, OFF_ROADMAP, ONE_DELIVERS_A_FIX,
    ONE_LINE_FLOW, ONE_LINE_TITLE, PACK_ID, SCENARIO_TAG, SURFACE, TASK_NUMBER, TWO_PARTS,
    WRITER_ACTOR, WRITER_SESSION,
};
use crate::arg_rules::{
    ACTOR_DESCRIPTION, ANSWER_RELAYED, ROLE_DESCRIPTION, VIA_DESCRIPTION, Validator,
};

pub(crate) const VALIDATORS: &[(&str, &[Validator])] = &[
    (
        "findings settle",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon findings settle --reason ok --commit --plan-digest abc --relayed-via ask --relay-ref issue:1 --actor impl --approver alice",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon findings settle --reason ok --commit --plan-digest abc --relayed-via \"a b\" --relay-ref issue:1 --as implementer --actor impl --approver alice",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon findings settle --reason ok --commit --plan-digest abc --relayed-via ask --relay-ref issue:1 --as implementer --approver alice",
                ],
            },
        ],
    ),
    (
        "workflows retire",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon workflows retire add-login --workflow release@1 --successor release@2 --rationale ok --commit --plan-digest abc --relayed-via ask --relay-ref issue:1 --actor impl --approver alice",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon workflows retire add-login --workflow release@1 --successor release@2 --rationale ok --commit --plan-digest abc --relayed-via \"a b\" --relay-ref issue:1 --as implementer --actor impl --approver alice",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon workflows retire add-login --workflow release@1 --successor release@2 --rationale ok --commit --plan-digest abc --relayed-via ask --relay-ref issue:1 --as implementer --approver alice",
                ],
            },
        ],
    ),
    (
        "workflows close",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon workflows close add-login --workflow release@1 --rationale ok --commit --plan-digest abc --relayed-via ask --relay-ref issue:1 --actor impl --approver alice",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon workflows close add-login --workflow release@1 --rationale ok --commit --plan-digest abc --relayed-via \"a b\" --relay-ref issue:1 --as implementer --actor impl --approver alice",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon workflows close add-login --workflow release@1 --rationale ok --commit --plan-digest abc --relayed-via ask --relay-ref issue:1 --as implementer --approver alice",
                ],
            },
        ],
    ),
    (
        "briefs approve",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --actor impl --digest add-login=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --relayed-via \"a b\" --as implementer --actor impl --digest add-login=sha256:0123456789abcdef",
                    "canon briefs approve add-login --approver alice --note ok --relayed-via \"a(b\" --as implementer --actor impl --digest add-login=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --as implementer --digest add-login=sha256:0123456789abcdef",
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --as implementer --actor \"a b\" --digest add-login=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["relayed-via", "approver", "note"],
                code: "INPUT_INVALID",
                description: ANSWER_RELAYED,
                rejects: &[
                    "canon briefs approve add-login --approver alice --note \" \" --relayed-via ask --relay-ref issue:1 --as implementer --actor impl --digest add-login=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["relayed-via", "relay-ref"],
                code: "INPUT_INVALID",
                description: "A relayed approval names where the human answered with `--relay-ref <source>` (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>`, or an `https://` URL).",
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --as implementer --actor impl --digest add-login=sha256:0123456789abcdef",
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --relay-ref not-a-source --as implementer --actor impl --digest add-login=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["note"],
                code: "APPROVAL_INVALID",
                description: "The approver's own words (`--note`) are one line and, without `--relayed-via`, not blank once trimmed (a blank answer under `--relayed-via` is the relayed validator's, `INPUT_INVALID`; the name, `--approver`, is the domain of its own).",
                rejects: &["canon briefs approve add-login --approver alice --note \" \""],
            },
            Validator {
                arguments: &["relayed-via", "digest", "changes"],
                code: "INPUT_INVALID",
                description: "A relayed approval has, for every change it approves, the digest the human was shown, and names no digest of a change it does not approve. It is `--digest <change>=sha256:<digest>`, once per change; where none is given, the text `briefs get --body` showed this session stands (0.62.3), else the only text of the brief this work tree was shown, and where neither is noted the call is refused. With no change operand the repo's only live change is read, and its digest is checked then.",
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --relay-ref issue:1 --as implementer --actor impl",
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --relay-ref issue:1 --as implementer --actor impl --digest add-login=sha256:0123456789abcdef --digest other=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["digest"],
                code: "INPUT_INVALID",
                description: "`--digest` names a change once: two entries for the same change must carry the same digest.",
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --relayed-via ask --relay-ref issue:1 --as implementer --actor impl --digest add-login=sha256:aa --digest add-login=sha256:bb",
                ],
            },
            Validator {
                arguments: &["delegated", "digest", "changes"],
                code: "INPUT_INVALID",
                description: "A delegated approval may give `--digest <change>=sha256:<digest>`, the digest the approver read (`canon briefs get <change> --body` prints it), and has to when the brief changed since the plan review it rests on (`EDITS_UNSHOWN`). When it does, it names every change the approval covers once and no digest of a change it does not approve. With no change operand the repo's only live change is read, and its digest is checked then.",
                rejects: &[
                    "canon briefs approve add-login add-search --as orchestrator --actor impl --session s1 --delegated --digest add-login=sha256:0123456789abcdef",
                    "canon briefs approve add-login --as orchestrator --actor impl --session s1 --delegated --digest add-login=sha256:0123456789abcdef --digest other=sha256:0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["delegated", "as"],
                code: "INPUT_INVALID",
                description: "`--delegated` approves as the role a `delegation:` entry of the policy names: a role is declared, with `--as` or the `CANON_ROLE` variable.",
                rejects: &["canon briefs approve add-login --delegated --actor impl"],
            },
            Validator {
                arguments: &["delegated", "actor"],
                code: "INPUT_INVALID",
                description: "A delegated approval names the agent that recorded it: `--actor`, else the `CANON_ACTOR` variable, is given and is one word.",
                rejects: &[
                    "canon briefs approve add-login --as orchestrator --delegated",
                    "canon briefs approve add-login --as orchestrator --delegated --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["delegated", "session"],
                code: "INPUT_INVALID",
                description: "A delegated approval names the session that approves: `--session`, else the `CANON_SESSION` variable, is given; it is compared with the author records of the change (`SELF_APPROVAL`).",
                rejects: &[
                    "canon briefs approve add-login --as orchestrator --delegated --actor impl",
                ],
            },
            Validator {
                arguments: &["actor", "relayed-via", "delegated"],
                code: "INPUT_INVALID",
                description: "`--actor` names the agent that records a relayed or a delegated approval: it comes with `--relayed-via` or `--delegated`.",
                rejects: &[
                    "canon briefs approve add-login --approver alice --note ok --actor impl",
                ],
            },
        ],
    ),
    (
        "reviews brief",
        &[
            Validator {
                arguments: &["digest", "change"],
                code: "INPUT_INVALID",
                description: "A given `--digest` names the operand as its change: `<change>=sha256:<digest>` with the change `<change>` the one the review is of; a digest that is not the brief's now is `RELAY_DIGEST_STALE`.",
                rejects: &[
                    "canon reviews brief add-login --actor alice --session s1 --round 1 --verdict approve --digest other=sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: "A plan review names the reviewer's own session: `--session`, else the `CANON_SESSION` variable, else the harness's own (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, the first one set), since a delegated approval compares it with the sessions that wrote the brief (`SELF_REVIEW`); a `--session` that differs from the harness's is refused.",
                rejects: &[
                    "canon reviews brief add-login --actor alice --round 1 --verdict approve --digest add-login=sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                ],
            },
            Validator {
                arguments: &["escalation"],
                code: "REVIEW_ARGUMENT_INVALID",
                description: "`--escalation` names the human's decision an over-cap round rests on: one line, the decision ticket `GT-<number>` (`gt-` is recorded as `GT-`), `MEM-<id>` or an `https://` URL (reason `ESCALATION_SHAPE`); whether it lifts the round reads the policy's `max_rounds` (`ESCALATION_UNNEEDED`).",
                rejects: &[
                    "canon reviews brief add-login --actor alice --session s1 --round 4 --verdict revise --digest add-login=sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --escalation x",
                ],
            },
        ],
    ),
    (
        "policy approve",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon policy approve --approver alice --note ok --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon policy approve --approver alice --note ok --relayed-via \"a b\" --as implementer --actor impl",
                    "canon policy approve --approver alice --note ok --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon policy approve --approver alice --note ok --relayed-via ask --as implementer",
                    "canon policy approve --approver alice --note ok --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["relayed-via", "approver", "note"],
                code: "INPUT_INVALID",
                description: ANSWER_RELAYED,
                rejects: &[
                    "canon policy approve --approver alice --relayed-via ask --as implementer --actor impl --note \" \"",
                ],
            },
        ],
    ),
    (
        "changes defer",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon changes defer add-login --reason ok --ref r1 --approver alice --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon changes defer add-login --reason ok --ref r1 --approver alice --relayed-via \"a b\" --as implementer --actor impl",
                    "canon changes defer add-login --reason ok --ref r1 --approver alice --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon changes defer add-login --reason ok --ref r1 --approver alice --relayed-via ask --as implementer",
                    "canon changes defer add-login --reason ok --ref r1 --approver alice --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
        ],
    ),
    (
        "changes drop",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon changes drop add-login --reason ok --ref r1 --approver alice --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon changes drop add-login --reason ok --ref r1 --approver alice --relayed-via \"a b\" --as implementer --actor impl",
                    "canon changes drop add-login --reason ok --ref r1 --approver alice --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon changes drop add-login --reason ok --ref r1 --approver alice --relayed-via ask --as implementer",
                    "canon changes drop add-login --reason ok --ref r1 --approver alice --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
        ],
    ),
    (
        "changes reopen",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon changes reopen add-login --reason ok --approver alice --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon changes reopen add-login --reason ok --approver alice --relayed-via \"a b\" --as implementer --actor impl",
                    "canon changes reopen add-login --reason ok --approver alice --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon changes reopen add-login --reason ok --approver alice --relayed-via ask --as implementer",
                    "canon changes reopen add-login --reason ok --approver alice --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
        ],
    ),
    (
        "strategies approval-payload",
        &[Validator {
            arguments: &["approval-at"],
            code: "INPUT_INVALID",
            description: crate::arg_rules::CALENDAR_DATE_TIME,
            rejects: &[
                "canon strategies approval-payload 01ARZ3NDEKTSV4RRFFQ69G5FAV --evaluation evaluation.json --approver alice --approval-at 2026-02-30T10:00:00Z --json",
            ],
        }],
    ),
    (
        "changes create",
        &[
            Validator {
                arguments: &["id"],
                code: "INPUT_INVALID",
                description: "the id is not a verb of the changes or briefs collection.",
                rejects: &[
                    "canon changes create --id approve --subject example --title Example --actor planner --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: AUTHOR_ACTOR,
                rejects: &[
                    "canon changes create --id add-login --subject example --title Example --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: AUTHOR_SESSION,
                rejects: &[
                    "canon changes create --id add-login --subject example --title Example --actor planner",
                ],
            },
        ],
    ),
    (
        "briefs attribute",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: AUTHOR_ACTOR,
                rejects: &["canon briefs attribute add-login --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: AUTHOR_SESSION,
                rejects: &["canon briefs attribute add-login --actor planner"],
            },
        ],
    ),
    (
        "changes link",
        &[
            Validator {
                arguments: &["url"],
                code: "INPUT_INVALID",
                description: LINK_URL,
                rejects: &[
                    "canon changes link add-login --url https://example.com/x --actor planner --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon changes link add-login --url https://github.com/acme/widget/pull/57 --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon changes link add-login --url https://github.com/acme/widget/pull/57 --actor planner",
                ],
            },
        ],
    ),
    (
        "changes unlink",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon changes unlink add-login --url https://github.com/acme/widget/pull/57 --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon changes unlink add-login --url https://github.com/acme/widget/pull/57 --actor planner",
                ],
            },
        ],
    ),
    (
        "texts put",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon texts put canon.yaml --content x --expected none --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon texts put canon.yaml --content x --expected none --actor planner",
                ],
            },
        ],
    ),
    (
        "items replace",
        &[
            Validator {
                arguments: &["split"],
                code: "INPUT_INVALID",
                description: TWO_PARTS,
                rejects: &[
                    "canon items replace design#login --split design#code --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["decision"],
                code: "INPUT_INVALID",
                description: A_DECISION,
                rejects: &[
                    "canon items replace design#login --dropped --decision decision:reference --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon items replace design#login --same design#code --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon items replace design#login --same design#code --actor ada"],
            },
        ],
    ),
    (
        "items defer",
        &[
            Validator {
                arguments: &["until"],
                code: "INPUT_INVALID",
                description: crate::arg_rules::CALENDAR,
                rejects: &[
                    "canon items defer design#login --until 2026-02-30 --reason later --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon items defer design#login --until 2099-01-31 --reason later --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon items defer design#login --until 2099-01-31 --reason later --actor ada",
                ],
            },
        ],
    ),
    (
        "items mark",
        &[
            Validator {
                arguments: &["decision"],
                code: "INPUT_INVALID",
                description: A_DECISION,
                rejects: &[
                    "canon items mark design#login changed --decision decision:reference --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon items mark design#login note --reason why --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon items mark design#login note --reason why --actor ada"],
            },
        ],
    ),
    (
        "directives register",
        &[
            Validator {
                arguments: &["id"],
                code: "INPUT_INVALID",
                description: A_NUMBER_ALONE,
                rejects: &[
                    "canon directives register --id directive:41 --source-ref chat:msg-1 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["at"],
                code: "INPUT_INVALID",
                description: crate::arg_rules::CALENDAR,
                rejects: &[
                    "canon directives register --id 41 --source-ref chat:msg-1 --at 2026-02-30T00:00:00Z --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon directives register --id 41 --source-ref chat:msg-1 --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon directives register --id 41 --source-ref chat:msg-1 --actor ada"],
            },
        ],
    ),
    (
        "directives list",
        &[Validator {
            arguments: &["directives"],
            code: "INPUT_INVALID",
            description: A_NUMBER_ALONE,
            rejects: &["canon directives list 41 directive:42"],
        }],
    ),
    (
        "directives get",
        &[Validator {
            arguments: &["id"],
            code: "INPUT_INVALID",
            description: A_NUMBER_ALONE,
            rejects: &["canon directives get directive:41"],
        }],
    ),
    (
        "directives mark",
        &[
            Validator {
                arguments: &["directive"],
                code: "INPUT_INVALID",
                description: A_NUMBER_ALONE,
                rejects: &[
                    "canon directives mark directive:41 nothing --reason \"it is so\" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["decision"],
                code: "INPUT_INVALID",
                description: A_DECISION,
                rejects: &[
                    "canon directives mark 41 answered --decision decision:reference --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["reason"],
                code: "INPUT_INVALID",
                description: A_REASON,
                rejects: &[
                    "canon directives mark 41 nothing --reason \"<TEXT>\" --actor ada --session s1",
                    "canon directives mark 41 open --reason why --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon directives mark 41 answered --decision #412 --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon directives mark 41 answered --decision #412 --actor ada"],
            },
        ],
    ),
    (
        "directives migrate-links",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon directives migrate-links --from links.json --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon directives migrate-links --from links.json --actor ada"],
            },
        ],
    ),
    (
        "docs check",
        &[Validator {
            arguments: &["until"],
            code: "INPUT_INVALID",
            description: crate::arg_rules::CALENDAR,
            rejects: &[
                "canon docs check docs/01-design.md --changed-since HEAD --until 2026-02-30T00:00:00Z --approval-ref approve-1",
            ],
        }],
    ),
    (
        "milestones reschedule",
        &[
            Validator {
                arguments: &["target"],
                code: "INPUT_INVALID",
                description: crate::arg_rules::CALENDAR,
                rejects: &[
                    "canon milestones reschedule first-release --target 2026-02-30 --reason delayed --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["decision"],
                code: "INPUT_INVALID",
                description: A_DECISION,
                rejects: &[
                    "canon milestones reschedule first-release --target 2027-02-15 --reason delayed --decision decision:reference --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon milestones reschedule first-release --target 2027-02-15 --reason delayed --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon milestones reschedule first-release --target 2027-02-15 --reason delayed --actor ada",
                ],
            },
        ],
    ),
    (
        "milestones health",
        &[
            Validator {
                arguments: &["note"],
                code: "INPUT_INVALID",
                description: "the note is not blank.",
                rejects: &[
                    "canon milestones health first-release --health at-risk --note \"   \" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon milestones health first-release --health at-risk --note growing --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon milestones health first-release --health at-risk --note growing --actor ada",
                ],
            },
        ],
    ),
    (
        "works list",
        &[Validator {
            arguments: &["directive"],
            code: "INPUT_INVALID",
            description: A_NUMBER_ALONE,
            rejects: &["canon works list --directive directive:41"],
        }],
    ),
    (
        "works open",
        &[
            Validator {
                arguments: &["directive"],
                code: "INPUT_INVALID",
                description: A_NUMBER_ALONE,
                rejects: &[
                    "canon works open design#login --directive directive:41 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["items", "work-kind", "rows"],
                code: "INPUT_INVALID",
                description: LARGER_WORK,
                rejects: &[
                    "canon works open design#login design#payment --actor ada --session s1",
                    "canon works open design#login --work-kind fix --rows rows.txt --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["deliver", "work-kind"],
                code: "INPUT_INVALID",
                description: ONE_DELIVERS_A_FIX,
                rejects: &[
                    "canon works open design#login --deliver tests=bo --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["title"],
                code: "INPUT_INVALID",
                description: ONE_LINE_TITLE,
                rejects: &[
                    "canon works open design#login --title \"Log\nin\" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["answer"],
                code: "INPUT_INVALID",
                description: ANSWER_OF_A_WORK,
                rejects: &[
                    "canon works open design#login --answer later:5ad569a6 --actor ada --session s1",
                    "canon works open design#login --answer join --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["for-repository"],
                code: "INPUT_INVALID",
                description: NONE_ALONE,
                rejects: &[
                    "canon works open design#login --for-repository none --for-repository acme/widget --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["off-roadmap"],
                code: "INPUT_INVALID",
                description: OFF_ROADMAP,
                rejects: &[
                    "canon works open design#login --off-roadmap \" \" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works open design#login --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works open design#login --actor ada"],
            },
        ],
    ),
    (
        "works describe",
        &[
            Validator {
                arguments: &["directive"],
                code: "INPUT_INVALID",
                description: A_NUMBER_ALONE,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --directive directive:41 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["items", "work-kind", "rows"],
                code: "INPUT_INVALID",
                description: LARGER_WORK,
                rejects: &[
                    "canon works describe 5ad569a6 design#login design#payment --actor ada --session s1",
                    "canon works describe 5ad569a6 design#login --work-kind fix --rows rows.txt --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["deliver", "work-kind"],
                code: "INPUT_INVALID",
                description: ONE_DELIVERS_A_FIX,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --deliver tests=bo --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["title"],
                code: "INPUT_INVALID",
                description: ONE_LINE_TITLE,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --title \"Log\nin\" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["answer"],
                code: "INPUT_INVALID",
                description: ANSWER_OF_A_WORK,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --answer later:5ad569a6 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["for-repository"],
                code: "INPUT_INVALID",
                description: NONE_ALONE,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --for-repository none --for-repository acme/widget --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["off-roadmap"],
                code: "INPUT_INVALID",
                description: OFF_ROADMAP,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --off-roadmap \" \" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works describe 5ad569a6 design#login --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works describe 5ad569a6 design#login --actor ada"],
            },
        ],
    ),
    (
        "works-import",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works-import --file works.ndjson --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works-import --file works.ndjson --actor ada"],
            },
        ],
    ),
    (
        "works claim",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works claim 5ad569a6 --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works claim 5ad569a6 --actor ada"],
            },
        ],
    ),
    (
        "works take-over",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works take-over 5ad569a6 --reason later --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works take-over 5ad569a6 --reason later --actor ada"],
            },
        ],
    ),
    (
        "works save",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works save 5ad569a6 --file draft.md --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works save 5ad569a6 --file draft.md --actor ada"],
            },
        ],
    ),
    (
        "works release",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works release 5ad569a6 --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works release 5ad569a6 --actor ada"],
            },
        ],
    ),
    (
        "works check-dispatch",
        &[Validator {
            arguments: &["directive"],
            code: "INPUT_INVALID",
            description: A_NUMBER_ALONE,
            rejects: &[
                "canon works check-dispatch 5ad569a6 --directive directive:41 --receiver bo",
            ],
        }],
    ),
    (
        "works check-directive",
        &[Validator {
            arguments: &["directive"],
            code: "INPUT_INVALID",
            description: A_NUMBER_ALONE,
            rejects: &["canon works check-directive --directive directive:41 --receiver bo"],
        }],
    ),
    (
        "works hand",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works hand 5ad569a6 --receiver bo --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works hand 5ad569a6 --receiver bo --actor ada"],
            },
        ],
    ),
    (
        "works ask",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works ask 5ad569a6 --whom bo --note why --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works ask 5ad569a6 --whom bo --note why --actor ada"],
            },
        ],
    ),
    (
        "works wait",
        &[
            Validator {
                arguments: &["until"],
                code: "INPUT_INVALID",
                description: crate::arg_rules::CALENDAR,
                rejects: &[
                    "canon works wait 5ad569a6 --on it --until 2026-02-30 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["on", "wait-kind"],
                code: "INPUT_INVALID",
                description: "`--on` is required unless `--wait-kind due` is given.",
                rejects: &[
                    "canon works wait 5ad569a6 --wait-kind release --ref acme/shop@1.2.0 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["wait-kind", "until"],
                code: "INPUT_INVALID",
                description: "`due` and `window` waits require `--until <TIMESTAMP>`.",
                rejects: &[
                    "canon works wait 5ad569a6 --wait-kind due --actor ada --session s1",
                    "canon works wait 5ad569a6 --wait-kind window --on freeze --note \"release freeze\" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["wait-kind", "note"],
                code: "INPUT_INVALID",
                description: "`window` and explicit `other` waits require a non-blank `--note <TEXT>`.",
                rejects: &[
                    "canon works wait 5ad569a6 --wait-kind window --on freeze --until 2030-01-01 --actor ada --session s1",
                    "canon works wait 5ad569a6 --wait-kind other --on custom --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["wait-kind", "ref"],
                code: "INPUT_INVALID",
                description: "`release` waits require `--ref <owner/repo>@<semver>`.",
                rejects: &[
                    "canon works wait 5ad569a6 --wait-kind release --on next --actor ada --session s1",
                    "canon works wait 5ad569a6 --wait-kind release --on next --ref not-a-release --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works wait 5ad569a6 --on it --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works wait 5ad569a6 --on it --actor ada"],
            },
        ],
    ),
    (
        "works settle-released",
        &[
            Validator {
                arguments: &["release-repo"],
                code: "INPUT_INVALID",
                description: "`--release-repo` must be `<owner>/<name>`.",
                rejects: &[
                    "canon works settle-released --release-repo shop --release-version 1.2.0 --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["release-version"],
                code: "INPUT_INVALID",
                description: "`--release-version` must be a semantic version (`<major>.<minor>.<patch>`).",
                rejects: &[
                    "canon works settle-released --release-repo acme/shop --release-version latest --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works settle-released --release-repo acme/shop --release-version 1.2.0 --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon works settle-released --release-repo acme/shop --release-version 1.2.0 --actor ada",
                ],
            },
        ],
    ),
    (
        "works block",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works block 5ad569a6 --on it --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works block 5ad569a6 --on it --actor ada"],
            },
        ],
    ),
    (
        "works settle",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works settle 5ad569a6 --note done --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works settle 5ad569a6 --note done --actor ada"],
            },
        ],
    ),
    (
        "works searched",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works searched 5ad569a6 --closest code=src/session.rs --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon works searched 5ad569a6 --closest code=src/session.rs --actor ada",
                ],
            },
        ],
    ),
    (
        "works align",
        &[
            Validator {
                arguments: &["off-roadmap"],
                code: "INPUT_INVALID",
                description: OFF_ROADMAP,
                rejects: &[
                    "canon works align 5ad569a6 --off-roadmap \" \" --actor ada --session s1",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works align 5ad569a6 --milestone first-release --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works align 5ad569a6 --milestone first-release --actor ada"],
            },
        ],
    ),
    (
        "works look",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &["canon works look 5ad569a6 --verdict same --session s1 --actor \"a b\""],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works look 5ad569a6 --verdict same --actor ada"],
            },
        ],
    ),
    (
        "works close",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works close --delivered code=3f2a91bc --what-changed \"Added retry backoff\" --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &[
                    "canon works close --delivered code=3f2a91bc --what-changed \"Added retry backoff\" --actor ada",
                ],
            },
        ],
    ),
    (
        "works verify",
        &[
            Validator {
                arguments: &["note"],
                code: "INPUT_INVALID",
                description: "the note is not blank.",
                rejects: &[
                    "canon works verify 5ad569a6 --verdict confirmed --note \"   \" --actor bo --session s2",
                ],
            },
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works verify 5ad569a6 --verdict confirmed --note ok --session s2 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works verify 5ad569a6 --verdict confirmed --note ok --actor bo"],
            },
        ],
    ),
    (
        "works report",
        &[
            Validator {
                arguments: &["since", "until"],
                code: "INPUT_INVALID",
                description: "Reads `--since` as a relative window (`<N>h`, `<N>d`, `<N>w`) or an RFC 3339 date/date-time and `--until` as RFC 3339; any calendar date must exist on the calendar: `2026-02-30` is refused.",
                rejects: &[
                    "canon works report --since 2026-02-30 --json",
                    "canon works report --until 2026-02-30 --json",
                ],
            },
            Validator {
                arguments: &["directive"],
                code: "INPUT_INVALID",
                description: A_NUMBER_ALONE,
                rejects: &["canon works report --directive directive:41"],
            },
        ],
    ),
    (
        "works withdraw",
        &[
            Validator {
                arguments: &["actor"],
                code: "INPUT_INVALID",
                description: WRITER_ACTOR,
                rejects: &[
                    "canon works withdraw 5ad569a6 --reason gone --session s1 --actor \"a b\"",
                ],
            },
            Validator {
                arguments: &["actor", "session"],
                code: "INPUT_INVALID",
                description: WRITER_SESSION,
                rejects: &["canon works withdraw 5ad569a6 --reason gone --actor ada"],
            },
        ],
    ),
    (
        "tasks done",
        &[Validator {
            arguments: &["id"],
            code: "INPUT_INVALID",
            description: TASK_NUMBER,
            rejects: &[
                "canon tasks done 1.x --parent add-login",
                "canon tasks done 3..1 --parent add-login",
            ],
        }],
    ),
    (
        "scenarios create",
        &[
            Validator {
                arguments: &["id"],
                code: "INPUT_INVALID",
                description: SCENARIO_TAG,
                rejects: &[
                    "canon scenarios create --id auth.login.1 --title Login",
                    "canon scenarios create --id Auth.login.01 --title Login",
                ],
            },
            Validator {
                arguments: &["title"],
                code: "INPUT_INVALID",
                description: ONE_LINE_TITLE,
                rejects: &["canon scenarios create --id auth.login.01 --title \"Log\nin\""],
            },
            Validator {
                arguments: &["flow"],
                code: "INPUT_INVALID",
                description: ONE_LINE_FLOW,
                rejects: &[
                    "canon scenarios create --id auth.login.01 --title Login --flow \"F1\nF2\"",
                ],
            },
        ],
    ),
    (
        "scenarios retire",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon scenarios retire auth.login.01 --reason ok --approver alice --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon scenarios retire auth.login.01 --reason ok --approver alice --relayed-via \"a b\" --as implementer --actor impl",
                    "canon scenarios retire auth.login.01 --reason ok --approver alice --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon scenarios retire auth.login.01 --reason ok --approver alice --relayed-via ask --as implementer",
                    "canon scenarios retire auth.login.01 --reason ok --approver alice --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
        ],
    ),
    (
        "scenarios supersede",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon scenarios supersede auth.login.01 --by auth.oauth.01 --reason ok --approver alice --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon scenarios supersede auth.login.01 --by auth.oauth.01 --reason ok --approver alice --relayed-via \"a b\" --as implementer --actor impl",
                    "canon scenarios supersede auth.login.01 --by auth.oauth.01 --reason ok --approver alice --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon scenarios supersede auth.login.01 --by auth.oauth.01 --reason ok --approver alice --relayed-via ask --as implementer",
                    "canon scenarios supersede auth.login.01 --by auth.oauth.01 --reason ok --approver alice --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
        ],
    ),
    (
        "scenarios amend",
        &[
            Validator {
                arguments: &["relayed-via", "as"],
                code: "INPUT_INVALID",
                description: ROLE_DESCRIPTION,
                rejects: &[
                    "canon scenarios amend auth.login.01 --reason ok --approver alice --relayed-via ask --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via"],
                code: "INPUT_INVALID",
                description: VIA_DESCRIPTION,
                rejects: &[
                    "canon scenarios amend auth.login.01 --reason ok --approver alice --relayed-via \"a b\" --as implementer --actor impl",
                    "canon scenarios amend auth.login.01 --reason ok --approver alice --relayed-via \"a(b\" --as implementer --actor impl",
                ],
            },
            Validator {
                arguments: &["relayed-via", "actor"],
                code: "INPUT_INVALID",
                description: ACTOR_DESCRIPTION,
                rejects: &[
                    "canon scenarios amend auth.login.01 --reason ok --approver alice --relayed-via ask --as implementer",
                    "canon scenarios amend auth.login.01 --reason ok --approver alice --relayed-via ask --as implementer --actor \"a b\"",
                ],
            },
        ],
    ),
    (
        "features create",
        &[
            Validator {
                arguments: &["id"],
                code: "INPUT_INVALID",
                description: SURFACE,
                rejects: &[
                    "canon features create --id auth --title Login",
                    "canon features create --id auth.login.01 --title Login",
                ],
            },
            Validator {
                arguments: &["title"],
                code: "INPUT_INVALID",
                description: ONE_LINE_TITLE,
                rejects: &["canon features create --id auth.login --title \"Log\nin\""],
            },
        ],
    ),
    (
        "prompts create",
        &[Validator {
            arguments: &["id"],
            code: "INPUT_INVALID",
            description: NAME_AT_VERSION,
            rejects: &[
                "canon prompts create --id reviewer --manifest prompts.json",
                "canon prompts create --id a@b@c --manifest prompts.json",
            ],
        }],
    ),
    (
        "prompts get",
        &[Validator {
            arguments: &["id"],
            code: "INPUT_INVALID",
            description: NAME_AT_VERSION,
            rejects: &["canon prompts get reviewer", "canon prompts get reviewer@"],
        }],
    ),
    (
        "context-packs get",
        &[Validator {
            arguments: &["id"],
            code: "INPUT_INVALID",
            description: PACK_ID,
            rejects: &[
                "canon context-packs get sha256:abc",
                "canon context-packs get sha256:ABCDEF0000000000000000000000000000000000000000000000000000000000",
            ],
        }],
    ),
    (
        "context-packs verify",
        &[Validator {
            arguments: &["id"],
            code: "INPUT_INVALID",
            description: PACK_ID,
            rejects: &["canon context-packs verify sha256:abc"],
        }],
    ),
    (
        "strategies rollback",
        &[Validator {
            arguments: &["approval-at"],
            code: "INPUT_INVALID",
            description: crate::arg_rules::CALENDAR_DATE_TIME,
            rejects: &[
                "canon strategies rollback 01ARZ3NDEKTSV4RRFFQ69G5FAV --reason \"regressed in production\" --actor alice --signature-file approval.sig --approval-at 2026-02-30T10:00:00Z",
            ],
        }],
    ),
];
