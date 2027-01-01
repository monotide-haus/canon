//! Validator tables for scenario, feature, prompt, context-pack, and strategy authoring commands.

use crate::arg_rules::authoring::{
    NAME_AT_VERSION, ONE_LINE_FLOW, ONE_LINE_TITLE, PACK_ID, SCENARIO_TAG, SURFACE, TASK_NUMBER,
};
use crate::arg_rules::{ACTOR_DESCRIPTION, ROLE_DESCRIPTION, VIA_DESCRIPTION, Validator};

pub(crate) const VALIDATORS: &[(&str, &[Validator])] = &[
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
