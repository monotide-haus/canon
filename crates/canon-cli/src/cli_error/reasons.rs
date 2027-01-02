//! Reason tables for canon error codes.

use atip::ReasonInfo;

pub(crate) const APPROVAL_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MALFORMED",
        meaning: "the approval arguments are not well formed (a blank or multi-line approver, a role that is not human, a timestamp that is not RFC 3339): raised from the arguments alone, before any state is read",
        fix: "Give the approver as one trimmed line, `--approval-role human` and an RFC 3339 `--approval-at`.",
    },
    ReasonInfo {
        reason: "MEANING_NOT_AUTHORIZING",
        meaning: "the signed approval statement carries a `meaning` other than `approval`, which does not authorize the action",
        fix: "Sign a statement whose `meaning` is `approval`, then record the approval again.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MALFORMED",
        meaning: "the signature input is neither 64 raw Ed25519 bytes nor standard base64 decoding to 64 bytes",
        fix: "Pass 64 raw Ed25519 signature bytes or standard base64 encoding of 64 bytes produced over the DSSE PAE bytes.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MISMATCH",
        meaning: "the Ed25519 signature does not verify over the DSSE PAE bytes for the authorized signer key",
        fix: "Sign the exact DSSE PAE bytes `canon evidence approval-payload` prints with a key the policy's `allowed_signers` lists, and pass that signature file.",
    },
    ReasonInfo {
        reason: "SIGNATURE_REQUIRED",
        meaning: "the signature input file is empty",
        fix: "Sign the DSSE PAE bytes and pass the non-empty signature file.",
    },
    ReasonInfo {
        reason: "SIGNER_DENIED",
        meaning: "the signer principal or SPKI DER key fingerprint is not listed in `approval.allowed_signers`",
        fix: "Use a signer principal and Ed25519 key listed in `.canon/policy.yaml`'s `approval.allowed_signers` JSON file.",
    },
    ReasonInfo {
        reason: "SSH_SIGNATURE_RETIRED",
        meaning: "an armored SSH signature (`BEGIN SSH SIGNATURE`) was supplied; SSHSIG signatures are retired in canon 0.58b",
        fix: "Sign the DSSE PAE bytes from `canon evidence approval-payload` with an Ed25519 key (for example `openssl pkeyutl -sign -rawin`).",
    },
    ReasonInfo {
        reason: "VERIFIER_REQUIRED",
        meaning: "no policy-pinned `approval.allowed_signers` file is configured in `.canon/policy.yaml`",
        fix: "Set `approval: { allowed_signers: <path> }` in `.canon/policy.yaml` pointing to a JSON signer list (`allowed-signers.schema.json`) and approve the policy.",
    },
];

pub(crate) const STRATEGY_PROMOTION_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MEANING_NOT_AUTHORIZING",
        meaning: "the promotion approval carries a `meaning` other than `approval`",
        fix: "Sign a promotion statement with `meaning: approval`.",
    },
    ReasonInfo {
        reason: "SIGNATURE_INVALID",
        meaning: "the Ed25519 signature over the strategy promotion DSSE PAE bytes failed verification",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload` with an authorized Ed25519 key.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MALFORMED",
        meaning: "the signature input is neither 64 raw Ed25519 bytes nor standard base64 decoding to 64 bytes",
        fix: "Supply 64 raw Ed25519 bytes or standard base64 encoding of 64 bytes.",
    },
    ReasonInfo {
        reason: "SIGNATURE_REQUIRED",
        meaning: "the promotion approval carries no signature bytes",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload` and supply the signature.",
    },
    ReasonInfo {
        reason: "SIGNER_DENIED",
        meaning: "the approver principal or SPKI DER key fingerprint is not listed in `approval.allowed_signers`",
        fix: "Sign with an Ed25519 key listed in `.canon/policy.yaml`'s `approval.allowed_signers` JSON file.",
    },
    ReasonInfo {
        reason: "SSH_SIGNATURE_RETIRED",
        meaning: "an armored SSH signature was supplied; SSHSIG signatures are retired in canon 0.58b",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload` with an Ed25519 key.",
    },
    ReasonInfo {
        reason: "VERIFIER_REQUIRED",
        meaning: "no policy-pinned `approval.allowed_signers` verifier is configured in `.canon/policy.yaml`",
        fix: "Set `approval: { allowed_signers: <path> }` in `.canon/policy.yaml` and approve the policy.",
    },
];

pub(crate) const STRATEGY_SIGNATURE_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MEANING_NOT_AUTHORIZING",
        meaning: "the rollback approval carries a `meaning` other than `approval`",
        fix: "Sign a rollback statement with `meaning: approval`.",
    },
    ReasonInfo {
        reason: "SIGNATURE_MALFORMED",
        meaning: "the rollback signature input is neither 64 raw Ed25519 bytes nor standard base64 decoding to 64 bytes",
        fix: "Supply 64 raw Ed25519 bytes or standard base64 encoding of 64 bytes.",
    },
    ReasonInfo {
        reason: "SSH_SIGNATURE_RETIRED",
        meaning: "an armored SSH signature was supplied; SSHSIG signatures are retired in canon 0.58b",
        fix: "Sign the DSSE PAE bytes from `canon strategies approval-payload --rollback` with an Ed25519 key.",
    },
];

pub(crate) const DIRECTIVE_CONFLICT_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "NOT_SETTLED_HERE",
    meaning: "an item of `--into` is of another repository, and a line settles a directive only into items of the repository it is written in",
    fix: "Run the call of the hint in the repository of the item; what is settled in several repositories counts together.",
}];

pub(crate) const MIGRATION_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BACKUP_MISSING",
        meaning: "no pre-migration progress backup exists at `.canon/migrate/progress.db.before` (or its manifest is missing)",
        fix: "Nothing to restore: `.canon/migrate/progress.db.before` was never created or was already pruned.",
    },
    ReasonInfo {
        reason: "HISTORY_MISSING",
        meaning: "a review written before canon 0.15 can only be judged against history this clone leaves out (a shallow clone, one that fetches only some branches, or a filtered one); nothing was written",
        fix: "Run the git commands the message lists, or clone afresh in full, then run `canon migrate` again; the hint says what to do when no remote can complete the history.",
    },
    ReasonInfo {
        reason: "JOURNAL_MISMATCH",
        meaning: "an unfinished operation journal under `.canon/migrate/ops/` found bytes matching neither its recorded before-state nor its recorded after-state; nothing was written",
        fix: "Inspect the unexpected modification under `.canon/` named in the error before retrying.",
    },
    ReasonInfo {
        reason: "MIGRATION_IN_PROGRESS",
        meaning: "an unfinished migration journal exists at `.canon/migrate/journal.json`",
        fix: "Resume with `canon migrate --commit --plan-digest <digest>` or roll back with `canon migrate --abort`.",
    },
    ReasonInfo {
        reason: "NO_ACTIVE_MIGRATION",
        meaning: "no active migration journal exists at `.canon/migrate/journal.json` to abort",
        fix: "Nothing to abort: no migration is currently in progress.",
    },
    ReasonInfo {
        reason: "STAGED_RECORDS",
        meaning: "records remain in `.canon/ledger/_staging/`",
        fix: "Run `canon gate promote` to drain staged records before running `canon migrate --commit`.",
    },
];

pub(crate) const MIGRATION_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "APPROVAL_STATE_CHANGED",
        meaning: "post-migration approval, review, or acceptance state diverged from the pre-migration baseline; migration rolled back",
        fix: "Inspect the differing change state reported in the message before retrying.",
    },
    ReasonInfo {
        reason: "FIXITY_FAILED",
        meaning: "one or more pre-migration files failed digest verification; nothing was written",
        fix: "Restore the corrupted file(s) named in the error before running `canon migrate`.",
    },
    ReasonInfo {
        reason: "QUOTE_MISSING",
        meaning: "a 0.58a relayed `Approved:` line has no matching well-formed format-2 entry in `approval-relay.json`; nothing was written",
        fix: "Restore the matching `approval-relay.json` entry before running `canon migrate`.",
    },
    ReasonInfo {
        reason: "RECORD_MALFORMED",
        meaning: "an input record or `approval-relay.json` file breaks its schema; nothing was written",
        fix: "Repair the malformed file named in the error before running `canon migrate`.",
    },
    ReasonInfo {
        reason: "REFERENCE_UNRESOLVED",
        meaning: "a translated reference target could not be resolved, was ambiguous, or formed a cycle; migration rolled back",
        fix: "Inspect the unresolved reference named in the error before retrying.",
    },
];

pub(crate) const PLAN_STALE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "JOURNAL_MISMATCH",
    meaning: "an unfinished migration or operation journal found bytes or SQLite rows matching neither its recorded before-state nor its recorded after-state (or a modified non-owned tracked file under `.canon/`); nothing was written",
    fix: "Inspect the unexpected modification under `.canon/` named in the error before resuming or aborting.",
}];
pub(crate) const INPUT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "APPROVAL_PROVENANCE_CONFLICT",
        meaning: "the brief already carries a matching relayed approval whose `approval-relay.json` provenance differs from the new `--relay-ref` or quote",
        fix: "Keep the existing approval provenance, or reopen/edit the brief before recording a new human approval.",
    },
    ReasonInfo {
        reason: "BATCH_UNSUPPORTED",
        meaning: "the document is an array or NDJSON and the command takes one object",
        fix: "Pass one JSON object and run the command once per item.",
    },
    ReasonInfo {
        reason: "CONSTRAINT",
        meaning: "the arguments break a rule between arguments the command declares (one of a set required, two that exclude each other, one that needs another) and the rule names no code of its own",
        fix: "Give the arguments the rule asks for; `canon schema <command> --json` lists the command's constraints.",
    },
    ReasonInfo {
        reason: "CONTROL_IN_DOCUMENT",
        meaning: "a document key names an argument that only the command line can set",
        fix: "Drop the key and pass the flag on the command line.",
    },
    ReasonInfo {
        reason: "DIRECTIVE_PART_REQUIRED",
        meaning: "a bare directive number was passed to `works open`, while numbered parts of that directive already exist in the repository database",
        fix: "Name the specific directive part (for example `--directive <id>/1`) listed in `error.expected`.",
    },
    ReasonInfo {
        reason: "EMPTY",
        meaning: "the `--input` value or its source holds no JSON",
        fix: "Pass inline JSON, a file path, or `-` with a document on stdin.",
    },
    ReasonInfo {
        reason: "FILE_REF_UNREADABLE",
        meaning: "a ranged `--file-ref` (`path:L` or `path:start-end`) names a file missing at the reviewed revision or a line range out of bounds",
        fix: "Pass a valid line range at `--rev` (or cite the plain path without line numbers for a missing or deleted file).",
    },
    ReasonInfo {
        reason: "INVALID_VALUE",
        meaning: "a value has the wrong type, is outside its closed set or its domain, or is null",
        fix: "Give the argument a value of the type and domain `canon schema <command> --json` lists, or omit it.",
    },
    ReasonInfo {
        reason: "MISSING_ARGUMENT",
        meaning: "a required argument is absent",
        fix: "Give the argument `field` names.",
    },
    ReasonInfo {
        reason: "NOT_JSON",
        meaning: "the source is not JSON, nor NDJSON where a file or stdin allows it",
        fix: "Fix the JSON, or put one object per line in a file and pass its path.",
    },
    ReasonInfo {
        reason: "NOT_OBJECT",
        meaning: "the document, or an item of a batch, is JSON but not an object",
        fix: "Pass an object, or an array of objects.",
    },
    ReasonInfo {
        reason: "POINTER_TARGET_LEGACY",
        meaning: "`--pointer` names an older-generation record that carries no JCS `digest`",
        fix: "Point `--pointer` at a newest-generation committed record that carries a `digest`.",
    },
    ReasonInfo {
        reason: "POINTER_UNRESOLVED",
        meaning: "`--pointer` names a record path or RFC 6901 JSON Pointer that does not resolve to a committed record member",
        fix: "Pass `<committed-record-path>#<json-pointer>` pointing at an existing member of a committed record.",
    },
    ReasonInfo {
        reason: "QUOTE_INVALID",
        meaning: "`--relay-ref` does not match the decision source grammar (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>`, or an `https://` URL)",
        fix: "Pass a valid `--relay-ref` source (`GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>`, or `https://...`).",
    },
    ReasonInfo {
        reason: "QUOTE_REQUIRED",
        meaning: "a relayed decision (`--relayed-via`) is missing `--relay-ref` or has blank quoted words (`--note` / `--reason`)",
        fix: "Pass `--relay-ref <source>` and the human's verbatim non-blank words.",
    },
    ReasonInfo {
        reason: "STDIN_TTY",
        meaning: "`--input -` reads stdin and stdin is a terminal",
        fix: "Pipe the document in, or pass it inline or as a file.",
    },
    ReasonInfo {
        reason: "SYNTAX",
        meaning: "the command line does not parse: an unexpected operand, a flag given twice or without its value, `--input` given twice or without a value, or `--input -` beside another option that reads stdin",
        fix: "Correct the command line; `canon schema <command> --json` lists the command's arguments.",
    },
    ReasonInfo {
        reason: "UNKNOWN_ARGUMENT",
        meaning: "an option on the command line or a key of the document is not an argument of the command",
        fix: "Use only the arguments `canon schema <command> --json` lists.",
    },
    ReasonInfo {
        reason: "UNREADABLE",
        meaning: "the file named by `--input` cannot be read, or is not UTF-8 text",
        fix: "Give a readable UTF-8 file, or pass the document inline.",
    },
    ReasonInfo {
        reason: "VALIDATOR",
        meaning: "the arguments break a check of the command that reads several arguments together (a validator), and the check names no code of its own",
        fix: "Correct the arguments `field` and the message name; `canon schema <command> --json` lists the command's validators.",
    },
];

pub(crate) const RECORD_CORRUPT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "DIGEST_MISSING",
        meaning: "a newest-generation closed-kind record is missing its required JCS `digest` field",
        fix: "Restore or rewrite the record through canon so its `digest` is sealed.",
    },
    ReasonInfo {
        reason: "HYBRID_FIELDS",
        meaning: "an older-generation record carries a field introduced by a newer format generation",
        fix: "Remove the newer-generation field or rewrite the record at the current generation.",
    },
    ReasonInfo {
        reason: "QUOTE_MISSING",
        meaning: "a format-2 relayed approval or newest-generation relayed decision has `on_behalf_of` (or a 0.58a relayed `Approved:` line) without a matching well-formed `quoted_from` entry",
        fix: "Restore the matching `approval-relay.json` entry or record the decision with a valid `quoted_from`.",
    },
    ReasonInfo {
        reason: "UNKNOWN_GENERATION",
        meaning: "a record declares a schema generation that canon never defined for its kind",
        fix: "Restore a valid record generation or upgrade to a canon release that defines it.",
    },
];

pub(crate) const INPUT_TOO_LARGE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "TOO_MANY_BYTES",
        meaning: "the `--input` source is over 8 MiB",
        fix: "Shrink the document, or split a batch into several runs.",
    },
    ReasonInfo {
        reason: "TOO_MANY_ITEMS",
        meaning: "a batch is over 10000 items",
        fix: "Split the batch into several runs, each under the limit.",
    },
];

/// The reasons registered under each `<SUBJECT>_INCOMPLETE` code that stops after an earlier step made its effects (spec 8.3.2, 7.6): a
/// reason is the code of the refusal a later step met, or, for a stop that has no refusal to name, what stopped the work. Each code keeps its
/// own list, in the sort order of the names, and registers only a reason the sources can meet at that code (`canon-0-36-codes-incomplete`).
pub(crate) const ARTIFACTS_PRUNE_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon artifacts prune --commit` deleted some blobs, then a later local blob could not be removed; what it deleted stays deleted, no blob a record binds was touched (`data` says what was deleted)",
    fix: "Read what was done (`canon artifacts verify`), make `.canon/artifacts/sha256` writable, then preview and commit a new plan.",
}];

pub(crate) const ARTIFACTS_STORE_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ARTIFACTS_STORE_FAILED",
        meaning: "`canon artifacts store` stored some blobs, then the write of a later blob failed; the stored blobs stay",
        fix: "Read what was stored (`canon artifacts verify`), check that the artifact store is writable and has space, then run the same command again to store the rest.",
    },
    ReasonInfo {
        reason: "ARTIFACTS_STORE_UNAVAILABLE",
        meaning: "`canon artifacts store` stored some blobs, then the check of a later blob in the store failed; the stored blobs stay",
        fix: "Read what was stored (`canon artifacts verify`), wait for the store to answer, then run the same command again to store the rest.",
    },
];

pub(crate) const CHANGE_ADOPTION_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "the adoption or unlink wrote its first record, then the write of the second failed, so the subject and the change disagree about their link",
    fix: "Run the repair command named in the hint to finish the link between the change and its subject.",
}];

pub(crate) const HOOKS_INSTALL_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon gate install-hooks` wrote a hook file (or the first two), then the write of the next file, or of the pre-commit script, failed; what it wrote stays",
    fix: "Read what was written (`canon status`), check that the path the message names is writable, then run `canon gate install-hooks` again.",
}];

pub(crate) const LEDGER_COMPACT_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "REPO_DENIED",
        meaning: "`canon ledger compact --commit` moved some versions, then a later kind of the ledger could not be read because this user may not read it; what moved stays in the archive",
        fix: "Read what was done (`canon status`), make the ledger directory the message names readable, then preview again with `canon ledger compact`.",
    },
    ReasonInfo {
        reason: "REPO_INVALID",
        meaning: "`canon ledger compact --commit` moved some versions, then a later kind of the ledger could not be read (a path that is no directory); what moved stays in the archive",
        fix: "Read what was done (`canon status`), fix what the message names, then preview again with `canon ledger compact`.",
    },
    ReasonInfo {
        reason: "REPO_UNAVAILABLE",
        meaning: "`canon ledger compact --commit` moved some versions, then the system failed a read of the ledger in a way a repeat can pass; what moved stays in the archive",
        fix: "Read what was done (`canon status`), wait a moment, then preview again with `canon ledger compact`.",
    },
    ReasonInfo {
        reason: "WRITE_FAILED",
        meaning: "`canon ledger compact --commit` moved some versions, then a later move into the archive failed; what moved stays in the archive",
        fix: "Read what was done (`canon status`), fix the file-system problem the message names, then preview again with `canon ledger compact`.",
    },
];

pub(crate) const PLUGIN_SYNC_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon plugins sync` wrote some overlay records, then could not write others (`data.roots` names each error); the written ones stay",
    fix: "Read what was done (`canon status`, `data.roots`), fix each error `data.roots` lists, then run `canon plugins sync` again.",
}];

pub(crate) const RETENTION_PURGE_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WRITE_FAILED",
    meaning: "`canon purge --commit` deleted some records, then a later deletion failed (`data` names the counts); what was deleted stays deleted",
    fix: "Read what was done (`canon status`), fix the file-system problem the message names, then preview again with `canon purge` and commit its new plan.",
}];

pub(crate) const DIVERGENCE_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "PROMOTION_INVALID",
    meaning: "`canon divergences add` staged the divergence record and the gate then refused to promote it, so the record stays staged and was not committed",
    fix: "Read what was done (`canon status`), fix the record the message names, then run `canon gate promote`; the refused record is still staged, so do not add it again.",
}];

pub(crate) const BRIEF_APPROVAL_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BRIEF_INVALID",
        meaning: "the named brief could not take an approval line",
        fix: "Correct the brief before retrying the approval.",
    },
    ReasonInfo {
        reason: "BRIEF_WRITE_FAILED",
        meaning: "the named brief could not be written",
        fix: "Make the brief writable before retrying the approval.",
    },
    ReasonInfo {
        reason: "POLICY_APPROVAL_FAILED",
        meaning: "the policy approval could not be recorded",
        fix: "Fix the policy write failure before retrying the approval.",
    },
    ReasonInfo {
        reason: "WRITE_FAILED",
        meaning: "an approval record or operation journal step could not be written",
        fix: "Check that `.canon/` is writable and retry the approval.",
    },
];

pub(crate) const EVIDENCE_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "PROMOTION_FAILED",
        meaning: "`canon evidence add-all` could not finish promoting staged evidence; earlier promotions remain committed",
        fix: "Follow the first `meta.next` step, fix the promotion error, then run `canon gate promote`; do not add the evidence again.",
    },
    ReasonInfo {
        reason: "PROMOTION_INVALID",
        meaning: "the gate refused to promote staged evidence; with `canon evidence add-all`, records promoted before the refusal are already committed",
        fix: "Follow the first `meta.next` step, fix the named record, then run `canon gate promote`; do not add the evidence again.",
    },
];

pub(crate) const FINDING_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "PROMOTION_INVALID",
    meaning: "`canon findings create` or `canon findings close` staged the finding record and the gate then refused to promote it, so the record stays staged and was not committed",
    fix: "Read what was done (`canon status`), fix the record the message names, then run `canon gate promote`; the refused record is still staged, so do not add it again.",
}];

pub(crate) const FINDING_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "AMBIGUOUS",
        meaning: "the id `<change>_<round>_<seq>` names two or more different findings (two reviewers recorded one id in separate checkouts), so a close of it would move one of them, not necessarily the one meant",
        fix: "Record one of the findings again under the next free seq (`canon findings create`, the message names the seq) and remove its old record file, then close the other.",
    },
    ReasonInfo {
        reason: "SOURCES_UNREADABLE",
        meaning: "`findings settle` cannot read the sources a finding's reference may resolve in (the plan sources, the spec roots, or a change or review record), so it calls no reference missing; nothing was written",
        fix: "Fix or remove what the message names, then run the command again.",
    },
    ReasonInfo {
        reason: "SOURCE_PRESENT",
        meaning: "`findings settle` was narrowed with `--missing-change` or `--missing-review` to a change or review that still exists; nothing was written",
        fix: "Name only sources that are gone; `canon findings settle` without the filter lists them.",
    },
    ReasonInfo {
        reason: "STAGED",
        meaning: "the finding `canon findings close` names is still staged, never committed, so there is no recorded disposition to move",
        fix: "Run `canon gate promote` to commit the staged finding, then close it.",
    },
];

pub(crate) const INIT_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "CONFIG_INVALID",
        meaning: "`canon init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because the `skills:` section of canon.yaml is malformed (the reason of the refusal `canon skills-install` makes before it starts)",
        fix: "Read what init wrote (`canon status`), make the `skills:` section of canon.yaml a mapping whose `providers` is a list of claude, codex, omp, pi (`[]` for none), then run `canon skills-install`; do not run `canon init` again.",
    },
    ReasonInfo {
        reason: "SKILLS_SOURCE_NOT_FOUND",
        meaning: "`canon init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because the skill source (the directory CANON_SKILLS_SOURCE names) does not exist or holds no SKILL.src.md",
        fix: "Read what init wrote (`canon status`), point CANON_SKILLS_SOURCE at a directory that holds a SKILL.src.md or unset it, then run `canon skills-install`; do not run `canon init` again.",
    },
    ReasonInfo {
        reason: "SKILLS_TARGET_INVALID",
        meaning: "`canon init` wrote canon.yaml and the files beside it, then its last step could not install the canon skill because a link on the way to a projection is not the one layout canon accepts (the refusal `canon skills-install` makes before it writes)",
        fix: "Read what init wrote (`canon status`), make each provider's `skills` directory a directory or a link to another provider's `skills` directory inside the repository, then run `canon skills-install`; do not run `canon init` again.",
    },
];

pub(crate) const SKILLS_TARGET_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "SYMLINK_LEAF",
        meaning: "a projected file or a directory under `<provider>/skills/canon`, the install lock or canon.yaml is a symlink",
        fix: "Replace the symlink with the file or directory it stands for, then run the command again.",
    },
    ReasonInfo {
        reason: "SYMLINK_OUTSIDE",
        meaning: "a provider's `skills` directory is a symlink that resolves outside the repository or does not resolve (broken, or a loop)",
        fix: "Point the link at another provider's `skills` directory inside the repository, or replace it with a directory, then run the command again.",
    },
    ReasonInfo {
        reason: "SYMLINK_UNMANAGED",
        meaning: "a link canon does not write through: a provider's `skills` directory links inside the repository to a directory that is no other provider's `skills` directory, the provider directory or the link's target path holds a symlink, or the repository directory is one",
        fix: "Point the link at another provider's `skills` directory (`.claude/skills`, `.agents/skills`, `.omp/skills`, `.pi/skills`), which is a plain directory, or replace it with a directory, then run the command again.",
    },
];

pub(crate) const INVENTORY_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "INVENTORY_FAILED",
        meaning: "`inventory sync` indexed some spec roots, then the record store failed while it indexed a later one; the records of the earlier roots stay",
        fix: "Read what was done (`canon status`), fix what the message names, then run `canon inventory sync` again.",
    },
    ReasonInfo {
        reason: "INVENTORY_INVALID",
        meaning: "`inventory sync` indexed some spec roots, then left a root unindexed because its corpus has format violations or declares a scenario twice (`data.roots` says per root and names each violation)",
        fix: "Read what was done (`canon status`, `data.roots`), fix the violations the root names, then run `canon inventory sync` again.",
    },
];

pub(crate) const INVENTORY_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "DUPLICATE_SCENARIOS",
        meaning: "a spec root declares the same scenario twice and the sync indexed nothing (`error.details` names each duplicate by root); nothing was written",
        fix: "Remove the duplicate scenario the detail names, then run `canon inventory sync` again.",
    },
    ReasonInfo {
        reason: "VIOLATIONS",
        meaning: "a spec root's corpus has format violations and the sync indexed nothing (`error.details` names each one by root); nothing was written",
        fix: "Fix the violations `error.details` names (`canon format` repairs what it can), then run `canon inventory sync` again.",
    },
];

pub(crate) const MIGRATION_INCOMPLETE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "INDEX",
        meaning: "`canon migrate` moved the files, then the scenario index could not be rebuilt or its rebuild found problems; what moved stays moved",
        fix: "Read what was done (`canon status`), run `canon inventory sync` and fix what it reports, then run `canon migrate` again.",
    },
    ReasonInfo {
        reason: "PINS",
        meaning: "`canon migrate` moved the files and rebuilt the index, then the reviews could not be pinned to what their evidence says; what moved stays moved",
        fix: "Read what was done (`canon status`), fix what the message names, then run `canon migrate` again; it finishes the reviews.",
    },
    ReasonInfo {
        reason: "STOPPED",
        meaning: "`canon migrate` (or `canon migrate-revert`) stopped part-way, after it had begun changing the repo; what it changed stays changed and the originals are in `.canon/migrate-backup/`",
        fix: "Read what was done (`canon status`), fix what the message names, then run `canon migrate` again; it finishes the rest.",
    },
];

pub(crate) const STRATEGY_INCOMPLETE_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "STRATEGY_PROMOTION_INVALID",
    meaning: "`canon strategies promote` demoted an active strategy because a contradicting trajectory turned it off, and then the promotion gate blocked the promotion, so the strategy stays demoted",
    fix: "Read what was done (`canon status`, `canon strategies promote <id> --dry-run`), then record the evidence the gate asks for (`canon ingest-records`).",
}];

pub(crate) const WORKFLOW_LOCK_REQUIRED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_UNLOCKED",
    meaning: "a workflow or scale version has no line in `.canon/workflows.lock`",
    fix: "Run `canon workflows lock` to record the version's digest, then commit `.canon/workflows.lock` with the definition.",
}];
pub(crate) const WORKFLOW_LOCK_CONFLICT_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_CHANGED",
    meaning: "a workflow or scale version file, or a schema file a version names in `evidence.schema`, has bytes other than the digest `.canon/workflows.lock` holds for them: a published version was edited in place",
    fix: "Restore the file from git (`git checkout -- <file>`) and put the change in a new version file (a new rule in a new schema file it names), then run `canon workflows lock`.",
}];
pub(crate) const WORKFLOW_NOT_FOUND_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_TRIGGER_UNKNOWN",
        meaning: "`--trigger` names no trigger id declared in canon.yaml `workflows.triggers` (`workflows unwaive` also takes one a waiver of the change names)",
        fix: "Pass one of the trigger ids listed in canon.yaml `workflows.triggers`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_UNKNOWN",
        meaning: "`--workflow` names no workflow version under `workflows.root` (or none is configured), or the version does not pass `canon workflows check`",
        fix: "Pass one of the `<id>@<version>` values the hint lists, or fix the definition in a new version (`canon workflows check`).",
    },
];
pub(crate) const WORKFLOW_STEP_NOT_FOUND_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_STEP_UNKNOWN",
    meaning: "`--step` names no step of the version's effective definition",
    fix: "Pass one of the step ids the hint lists.",
}];
pub(crate) const WORKFLOW_CLOSE_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "CHANGE_NOT_SHIPPED",
        meaning: "a listed change has no adopting subject or has an adopting subject whose status is neither `shipped` nor `adopted`",
        fix: "Finish the workflow steps (`canon workflows done`), retire it to a newer version (`canon workflows retire`), or ship/adopt the governing subject first.",
    },
    ReasonInfo {
        reason: "WORKFLOW_CLOSE_NOT_FOLLOWED",
        meaning: "a listed change does not follow the version `--workflow` names, or has already retired or closed it",
        fix: "List only changes that follow the version (`canon workflows status <change>`).",
    },
];
pub(crate) const WORKFLOW_RETIRE_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_RETIRED",
        meaning: "`workflows done`, `skip` or `verify`, or a tag of evidence, a review or a finding, names a version the change retired; nothing was written",
        fix: "Record it under the version the change follows now (`canon workflows status <change>` shows it).",
    },
    ReasonInfo {
        reason: "WORKFLOW_RETIRE_NOT_FOLLOWED",
        meaning: "a listed change does not follow the version `--workflow` names, or has retired it already (a retirement is final)",
        fix: "List only changes whose events, tagged records or brief name the version (`canon workflows status <change>`).",
    },
    ReasonInfo {
        reason: "WORKFLOW_RETIRE_NOT_NEWER",
        meaning: "`--successor` is not a higher version of the same workflow id as `--workflow`",
        fix: "Pass --successor <id>@<version> with the same id and a higher version; leaving a workflow for another one is not a retirement.",
    },
    ReasonInfo {
        reason: "WORKFLOW_RETIRE_STILL_REQUIRED",
        meaning: "the change's scale level, an unwaived trigger that matches the paths its brief touches, or the brief's `workflow` tag asks for the version; the message says which",
        fix: "Do the version's steps; the brief's `workflow` tag changes only with a new brief approval.",
    },
];

pub(crate) const WORKFLOW_STEP_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_STEP_NOT_SKIPPABLE",
        meaning: "`workflows skip` named a selected step whose definition says `skippable: false`",
        fix: "Do the step and record it with `canon workflows done`, or skip only a step the definition marks skippable.",
    },
    ReasonInfo {
        reason: "WORKFLOW_STEP_OUT_OF_ORDER",
        meaning: "a `done` or `skip` event, or a tag, names a step while a step it `requires` is still pending in the same change, or a `verify` names a step with no `done` to verify",
        fix: "Settle the step the message names first (`canon workflows done` or `canon workflows skip`), then run the command again.",
    },
    ReasonInfo {
        reason: "WORKFLOW_STEP_RETROACTIVE_APPROVAL_REQUIRED",
        meaning: "`workflows done` detected a retroactive step whose definition sets `retroactive: require-approval`, and the caller did not pass `--retroactive --rationale <why>`",
        fix: "Re-run with `--retroactive --rationale <why>`, then have another session run `canon workflows verify <change> --workflow <wf> --step <step> --result pass`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_STEP_RETROACTIVE_DISALLOWED",
        meaning: "`workflows done` attempted a retroactive recording on a step whose definition sets `retroactive: disallow`",
        fix: "Record steps with `retroactive: disallow` in order before settling downstream steps or recording change evidence.",
    },
];
pub(crate) const WORKFLOW_EVIDENCE_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_EVIDENCE_MISSING",
        meaning: "the `artifact` path does not exist, is not a regular file, or resolves outside the repository root",
        fix: "Create or commit the artifact file inside the repository and pass its repository-relative path.",
    },
    ReasonInfo {
        reason: "WORKFLOW_EVIDENCE_PATTERN",
        meaning: "the `--evidence` value does not fit the step's evidence kind, or a step whose evidence is required got none",
        fix: "Pass an --evidence value of the step's kind (`canon workflows get <id>@<version>` names it).",
    },
    ReasonInfo {
        reason: "WORKFLOW_EVIDENCE_SCHEMA",
        meaning: "the `artifact` file failed JSON/YAML parsing, missed a required non-empty key from `requiredKeys`, or does not match the JSON Schema `evidence.schema` names",
        fix: "Fix the artifact file so it parses as JSON/YAML, populates every key in `requiredKeys` and matches the schema at the places the message names.",
    },
];
pub(crate) const WORKFLOW_SCALE_INVALID_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_SCALE_TOO_LOW",
    meaning: "the judged level is below the heaviest level the answers force, or the answers miss a criterion, name no criterion or give a value outside its type",
    fix: "Answer every criterion (yes/no or a number) and judge at least the level the message names.",
}];
pub(crate) const WORKFLOW_ROLE_DENIED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORKFLOW_ROLE_MISMATCH",
        meaning: "`--workflow-role` is missing or outside the step's `role` list (`workflows done`), its `verify.role` list (`workflows verify`), or the trigger's `waive_roles` list (`workflows waive`)",
        fix: "Pass --workflow-role with one of the names the step or trigger lists.",
    },
    ReasonInfo {
        reason: "WORKFLOW_ROLE_SEPARATION",
        meaning: "the writer's actor or session already holds, in a record that settles a step of the change now, another role of a `separate` group that holds the named `--workflow-role`",
        fix: "Have an actor and a session that hold no other role of the group run the command the message shows.",
    },
    ReasonInfo {
        reason: "WORKFLOW_SELF_VERIFY",
        meaning: "the verification comes from the session or the actor that recorded the step's latest `done`, and the step's verification is independent",
        fix: "Have another session and actor with the verifier role run `canon workflows verify`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_TRIGGER_UNWAIVABLE",
        meaning: "the trigger declares an empty `waive_roles` list and cannot be waived",
        fix: "Complete every workflow listed in the trigger's `require_workflows`, or configure `waive_roles` in canon.yaml.",
    },
    ReasonInfo {
        reason: "WORKFLOW_VERIFY_SESSION_COLLISION",
        meaning: "under `verify.mode: all` with `independent: true`, another role already recorded a passing verification from the same session",
        fix: "Have a separate session with the verifier role run `canon workflows verify`.",
    },
    ReasonInfo {
        reason: "WORKFLOW_WRITER_MISMATCH",
        meaning: "the writer's canon role or actor id does not fit the rule the workflow version, or one it extends, has for the named `--workflow-role` under `roles`",
        fix: "Have a writer the rule allows run the command the message shows, with its own --as, --actor and --session.",
    },
];
pub(crate) const WORKFLOW_HANDOFF_REQUIRED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_HANDOFF_MISSING",
    meaning: "the first `done` in a change of a step that receives a handoff has no `--from`",
    fix: "Pass --from with the handing step's current `done` event (`canon workflows status <change>` prints it).",
}];
pub(crate) const WORKFLOW_HANDOFF_INVALID_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORKFLOW_HANDOFF_WRONG_SOURCE",
    meaning: "`--from` names no `done` event of a step that hands to this step, or the step receives no handoff",
    fix: "Pass the `done` event of a step whose `handsTo` names this step, or drop --from for a step that receives no handoff.",
}];
pub(crate) const WORK_STAGE_INPUT_REQUIRED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "WORK_STAGE_FIELD_MISSING",
        meaning: "a required `--intake <key>=<value>` field declared by the matched `workflows.work_stages` profile (or `requester`/`order` under `require_order`) is absent",
        fix: "Pass `--intake <key>=<value>` for every field the message names.",
    },
    ReasonInfo {
        reason: "WORK_STAGE_RECEIPT_MISSING",
        meaning: "the matched `workflows.work_stages` profile or stage requires a JSON receipt (`--prior-art-receipt <path>` on open, or `--receipt <path>` on hand/close/dispatch) and none was provided or sealed",
        fix: "Generate a JSON receipt satisfying the configured schema and pass `--prior-art-receipt <path>` or `--receipt <path>`.",
    },
];
pub(crate) const WORK_STAGE_ROLE_DENIED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "WORK_STAGE_ROLE_MISMATCH",
    meaning: "the assigned stage owner, claiming/receiving actor, or order requester does not match the stage's `allowed_actors`, workflow `roles.<role>.actor`, or non-self-order constraint",
    fix: "Assign, claim, hand over, or order using an actor allowed for that stage (`canon works check-dispatch <id> --receiver <actor>`).",
}];
pub(crate) const BRIEF_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "BLOCKERS",
    meaning: "`briefs check` found blocker findings; data.findings names each",
    fix: "Resolve every blocker finding in data.findings, then run `canon briefs check` again.",
}];

pub(crate) const DOCS_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "ERRORS",
    meaning: "`docs check` found error-level findings; data.files names each",
    fix: "Resolve every error finding in data.files, then run `canon docs check` again.",
}];

pub(crate) const BRIEF_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BLOCKERS",
        meaning: "the brief has blocker findings, so the human cannot approve it yet",
        fix: "Resolve every blocker finding (`canon briefs check` lists them), then ask the human to approve again.",
    },
    ReasonInfo {
        reason: "UNAPPROVABLE",
        meaning: "the brief's text cannot take an `Approved:` line (for example an open code fence)",
        fix: "Close the open code fence or other construct in the brief text so an `Approved:` line can be added, then approve again.",
    },
    ReasonInfo {
        reason: "UNATTRIBUTED",
        meaning: "no author record of the change carries the brief's current digest (it was edited without `canon briefs attribute`), or `authors.jsonl` is unreadable or has a line that does not parse",
        fix: "The planner who wrote the brief runs `canon briefs attribute <change> --actor <planner id> --session <its session>`, or repairs the unreadable or corrupt `authors.jsonl`, before a plan review is recorded.",
    },
    ReasonInfo {
        reason: "UNREADABLE",
        meaning: "brief.md cannot be read as the brief: a directory stands where the file belongs, or the file is not UTF-8 text",
        fix: "Put the change's brief.md, a UTF-8 text file, where the message says, then run the command again.",
    },
];

pub(crate) const DELEGATION_REQUIRED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "EDITS_NEED_REVIEW",
        meaning: "the role's entry has `review_holds: later-edits`, and the edits made since the latest plan review need a new one: `touches` lists a value that review did not read, or is or was missing; the message names each",
        fix: "Write `touches` in the brief's frontmatter when it has none, then an independent reviewer reads the brief and records a new plan review (`canon reviews brief <change> --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`).",
    },
    ReasonInfo {
        reason: "EDITS_UNSHOWN",
        meaning: "the brief changed since the plan review the approval rests on (`review_holds: later-edits`), and the call named no digest of the text it approves; the message names the review, the text it read, the sections changed since and the `--digest` to pass",
        fix: "Read the sections the message names (`canon briefs get <change> --body`), then run the call again with `--digest <change>=<digest>`; when an edit spends money, needs a person's hands or changes what the reviewer agreed to, have an independent reviewer record a new plan review instead.",
    },
    ReasonInfo {
        reason: "NO_GRANT",
        meaning: "the declared role (--as or CANON_ROLE) holds no valid entry for the act in `delegation:` of .canon/policy.yaml (`brief-approve`, `finding-settle` or `workflow-retire`): no entry, an entry for another act only, or an invalid entry (a key missing or unknown, an act or condition this release does not know or the act does not take, more than one act, a `to` that is no canon role, a blank `approver`, or two entries for the same role and act)",
        fix: "The owner writes the entry for your role and approves the policy (`canon policy approve`); until then a person decides, or you relay their answer. `canon status` names invalid entries (DELEGATION_INVALID).",
    },
    ReasonInfo {
        reason: "NO_REVIEW",
        meaning: "no plan review (`canon reviews brief`) is bound to the brief as it is now; after an edit, a review of the older text does not count, unless the role's entry has `review_holds: later-edits` and the review was recorded by canon 0.62 or later",
        fix: "An independent reviewer reads `canon briefs get <change> --body` and records `canon reviews brief <change> --actor <reviewer id> --round <n> --verdict approve|revise`.",
    },
    ReasonInfo {
        reason: "OPEN_BLOCKER",
        meaning: "a finding of any plan review of the change, of this text of the brief or an older one (any reviewer's), is still an open `blocker` (its latest version is not `fixed` or `rejected`; `deferred` counts as open, and so does one that waits in staging for `canon gate promote`); or, under `review_holds: later-edits`, one was closed as `fixed` after the latest plan review and the brief changed since that review, so no reviewer has read the fix; each `error.details[].message` names the finding as `<change>_<round>_<seq>`",
        fix: "Fix and close each blocker finding (`canon findings close`; a staged one after `canon gate promote`), or have the reviewer close it as rejected with a reason, then run the call again. For one closed as fixed since the review, an independent reviewer records a new plan review first.",
    },
    ReasonInfo {
        reason: "PERSON_APPROVED",
        meaning: "a person approved the brief, in their own name or through an agent that relayed their answer, and that approval holds for the brief as it is: a delegated approval would take its place; the message names the person and the time, and the `workflow` of the brief when it changed since",
        fix: "Nothing: the brief is approved, so go on with the change. A changed `workflow` counts only once a person approves again. Only a person replaces their answer (`canon briefs approve <change> --approver <name> --note <words>`).",
    },
    ReasonInfo {
        reason: "POLICY_UNAPPROVED",
        meaning: "the policy is not the approved one (never approved, or edited after its approval), so its `delegation:` gives no authority",
        fix: "A human reads `delegation:` and runs `canon policy approve --approver <human>`; `canon briefs approve` never approves a changed `delegation:` itself.",
    },
    ReasonInfo {
        reason: "REVIEW_REVISE",
        meaning: "the latest plan review of the brief (by round, then by the time it was recorded) says revise",
        fix: "Fix the brief for each blocker finding, close the findings (`canon findings close`), run `canon briefs check`, then have an independent reviewer record the next round; stop and report to the owner when round 3 still leaves P0 or P1 findings.",
    },
    ReasonInfo {
        reason: "REVIEW_ROUND_CAP",
        meaning: "plan reviews of the change passed the policy's `max_rounds` (`review-rounds`) without an escalation or human brief approval",
        fix: "Have a human approve the brief (`canon briefs approve <change> --approver <name> --note <words>`), or record an escalated plan review/finding with `--escalation <GT-<number>|MEM-<id>|https://…>`.",
    },
    ReasonInfo {
        reason: "SAME_ACTOR",
        meaning: "the reviewer of the latest plan review is the actor approving (`--actor`)",
        fix: "Have an independent reviewer, another actor in another session, record the plan review.",
    },
    ReasonInfo {
        reason: "SAME_SESSION",
        meaning: "the latest plan review of the brief was recorded in the approving session (`--session`), whatever the actor names, or names no session, so the two cannot be compared",
        fix: "Approve from another session, or have an independent reviewer in another session record a new plan review, which records its session.",
    },
    ReasonInfo {
        reason: "SCOPE_KINDS",
        meaning: "the brief's kind (`feature`, `chore` from `kind: chore`, or `fix` from `kind: fix` in its frontmatter) is not in the `kinds` of the role's entry",
        fix: "A human approves the brief (`canon briefs approve --approver <name> --note <words>`), or split the change into briefs of the kinds the entry takes, or the owner edits `kinds` of the entry and approves the policy again (`canon policy approve`).",
    },
    ReasonInfo {
        reason: "SCOPE_UNDECLARED",
        meaning: "the role's entry has `untouched` and the brief declares no `touches` in its frontmatter (no key declares nothing, and `touches: []` declares none of the four), or its approval or approving plan review read none and `[]` was added since",
        fix: "Write `touches` in the brief's frontmatter, a list of `deletion`, `contact`, `hands`, `money` (`[]` for none). `touches` is outside the contract, so a plan review stands, but one that read no `touches` does not take the declaration: an independent reviewer records a new plan review. Once the brief has been approved, only a new approval takes it, so a human approves it (`canon briefs approve --approver <name> --note <words>`).",
    },
    ReasonInfo {
        reason: "SCOPE_UNTOUCHED",
        meaning: "the brief's `touches` holds at least one value that the `untouched` of the role's entry keeps out of the delegation, or the scope a person approved (User flow, Out of scope or the kind) changed since",
        fix: "A human approves the brief (`canon briefs approve --approver <name> --note <words>`): it declares something the delegation leaves to a human, or changes the scope a human approved (restoring that text clears it too).",
    },
    ReasonInfo {
        reason: "SCOPE_WHEN",
        meaning: "the `when` of the role's entry is false for the brief's latest `Change` record, or it gave an error, a value that is not a bool, ran past its time limit, or the ledger holds no `Change` record of the brief",
        fix: "A human approves the brief, or the owner edits `when` of the entry (it reads `record.change_id` and `record.subject_ids`) and approves the policy again (`canon policy approve`).",
    },
    ReasonInfo {
        reason: "SELF_APPROVAL",
        meaning: "the approving actor (`--actor`) or session (`--session`) matches an author record of the change (`.canon/changes/<slug>/authors.jsonl`, written by `canon changes create` and `canon briefs attribute`): whoever wrote any version of the brief cannot approve it under a delegation; the message names the record. For `workflows retire --delegated`, the actor or session recorded a step or a tagged record of the retired version in a listed change; for `findings settle --delegated`, it wrote a version of a listed finding",
        fix: "Have another session that holds the delegated role act, with an actor and a session that did none of the work, or have a person decide.",
    },
    ReasonInfo {
        reason: "SELF_REVIEW",
        meaning: "the latest plan review the approval rests on is by an author of the brief: its reviewer actor or its session matches an author record of the change (`authors.jsonl`); the message names the review and the record. `canon briefs get` and `canon status` show it too, since it does not depend on the caller",
        fix: "An independent reviewer, whose actor and session wrote no version of the brief, records a new plan review (`canon reviews brief <change> --actor <reviewer id> --session <its session> --round <n> --verdict approve`).",
    },
    ReasonInfo {
        reason: "UNANSWERED_WORDS",
        meaning: "the entry has `untouched` and `touches` names paths with no risk kind (`brief.no-kind`) without a `waive` answer the latest clean plan review read",
        fix: "Answer `brief.no-kind` in the brief's frontmatter (a `waive` entry with `rule: brief.no-kind`, `section: brief`, and `reason`, or add the risk kind in `touches`, which leaves the brief to a person), then another session records a new plan review and the call runs again; or a person approves with `--approver`.",
    },
    ReasonInfo {
        reason: "UNATTRIBUTED",
        meaning: "no author record of the change carries the brief's current digest (it was edited without `canon briefs attribute`, or the change was created before 0.56 and has no record), or a line of `authors.jsonl` does not parse (a merge conflict, a truncated write) so an author may be lost; the message names the line",
        fix: "The planner who wrote the brief runs `canon briefs attribute <change> --actor <planner id> --session <its session>`; the brief's text does not change, so a plan review bound to it stays valid. For a line that does not parse, fix or remove it in the file: `canon briefs attribute` cannot repair it.",
    },
];

pub(crate) const CONTEXT_INPUT_INVALID_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "SECRET",
    meaning: "a selected context input contains plaintext secret material",
    fix: "Remove the plaintext secret from the selected input or deselect it, then build the pack again.",
}];

pub(crate) const CONFIG_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ARTIFACTS",
        meaning: "the `artifacts:` section of canon.yaml holds a key canon removed (`openspec_root`, removed in 0.54.0): a removed key is refused, never read as absent",
        fix: "Remove the key from the `artifacts:` section; nothing replaces it.",
    },
    ReasonInfo {
        reason: "BRIEFS",
        meaning: "the `briefs.require_refs` section of canon.yaml is present but unusable: a key canon does not read, an empty `design.paths`, a flag that is not true or false, a `design.pin` other than `default-branch`, or a `modules.map` whose file, anchor or fenced `yaml` block is not there; the message names the key and nothing was checked",
        fix: "Fix or remove the key the message names (`design`: `paths`, `anchor` and `pin`; `modules`: `map`, `<file>#<anchor>`; `imports`: `required`), then run the command again.",
    },
    ReasonInfo {
        reason: "CANON_YAML",
        meaning: "canon.yaml itself is present but unusable: it does not parse, is not a mapping, is no file, breaks `canon-yaml.schema.json` in a section no other reason of this code names, or holds a key canon does not read (0.57)",
        fix: "Fix canon.yaml where the message points (`canon init-check` lists every problem), then run the command again.",
    },
    ReasonInfo {
        reason: "DASHBOARD",
        meaning: "the `learn:` section of canon.yaml, which the dashboard reads, is present but unusable",
        fix: "Fix the `learn:` section of canon.yaml (`canon init-check` reports what is wrong), then start the dashboard again.",
    },
    ReasonInfo {
        reason: "PLANS",
        meaning: "a `plans.sources` entry of canon.yaml names a plan dialect canon removed (`openspec`, removed in 0.54.0); `error.expected` lists the dialects that remain",
        fix: "Remove that entry from `plans.sources` and keep the directory it names as history; canon reads nothing under it.",
    },
    ReasonInfo {
        reason: "POLICY",
        meaning: "`.canon/policy.yaml` is present but unusable: its `adapter_capabilities` section, or the `approval.allowed_signers` setting a `strategies rollback` reads (or the allowed-signers file it names), is malformed; or, for `reviews brief` and `findings create`, the file does not parse or its `reviews` section is malformed (the message names the section), so canon cannot read the review round cap; or, for `policy approve` (and `briefs approve` when it approves the policy), a `delegation:` entry for `finding-settle` or `workflow-retire` asks for a key or a `requires` its act does not take",
        fix: "Fix the policy file the message names, then run the command again.",
    },
    ReasonInfo {
        reason: "SKILLS",
        meaning: "the `skills:` section of canon.yaml is present but malformed",
        fix: "Make the `skills:` section a mapping whose `providers` is a list of claude, codex, omp, pi (`[]` for none), or pass --harness once for each harness or --no-harness.",
    },
    ReasonInfo {
        reason: "SPECS",
        meaning: "the `specs:` section of canon.yaml is present but malformed",
        fix: "Fix the `specs:` section the message names, then run the command again.",
    },
    ReasonInfo {
        reason: "STORAGE",
        meaning: "the `storage:` section of canon.yaml is unusable (a key it does not have, a `mode` other than `local`, an `attachments` other than `git` or `lfs`), its `remote:` block is no pointer to a repository of a canon server (`url` and `repository`, nothing else), or canon.yaml still holds a key of the removed per-kind storage settings (`tiers`, `routing`, `aging`, `artifact_store`); the message names the key, the error has no `field`, and nothing was written",
        fix: "Fix or remove the key the message names; for a removed key run `canon migrate` to preview the rewrite, then `canon migrate --commit --plan-digest <digest>`.",
    },
];

pub(crate) const SKILLS_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "DRIFT",
    meaning: "`skills-check` found an installed skill missing, stale, a legacy remnant, an orphan the bundle no longer ships, or written by another canon version",
    fix: "Run `canon skills-install` to refresh the installed skills.",
}];

pub(crate) const DISPATCH_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ALREADY_ENDED",
        meaning: "the dispatch run was already ended; ending it again would rewrite the provenance of its end",
        fix: "Nothing to do: the run is closed; start a new run with `canon runs create` if more work is needed.",
    },
    ReasonInfo {
        reason: "NOT_RUNNING",
        meaning: "the run's recorded status is not running, so it cannot be ended",
        fix: "Close only runs whose recorded status is running; inspect the manifest for the run's status.",
    },
];

pub(crate) const DIVERGENCE_CONFLICT_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "NOT_DIVERGENT",
    meaning: "the scenario's latest evidence is not divergent (or there is none), so there is no gap to accept",
    fix: "Accept only a scenario whose latest evidence is divergent; `canon divergences list` shows candidates.",
}];

pub(crate) const DIVERGENCE_DENIED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "NOT_REVIEWER",
        meaning: "the step is not a reviewer's: only a reviewer step accepts a divergence",
        fix: "Pass --role reviewer (or declare --as reviewer).",
    },
    ReasonInfo {
        reason: "SELF_ATTESTED",
        meaning: "the accepting actor or session attested the evidence itself",
        fix: "Have an independent reviewer, in a session that did not attest the evidence, accept the divergence.",
    },
];

pub(crate) const CHANGE_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "CLOSED",
        meaning: "the change is already deferred or dropped: a repeat of the same decision is `unchanged`, any other `changes defer`, `changes drop`, `briefs approve` or `scenarios create --flow --change` is refused and nothing is written",
        fix: "Leave the closed change alone; a human reopens a deferred change with `canon changes reopen`, and a dropped change is replaced by a new change (`canon changes create`, naming the dropped one in its `Source:`).",
    },
    ReasonInfo {
        reason: "CYCLE",
        meaning: "the change named by `changes link --replaced-by` was itself replaced by this one, directly or through others; nothing was written",
        fix: "Name a change this one did not replace, or take the wrong record off with `canon changes unlink <change> --replaced-by <change>`.",
    },
    ReasonInfo {
        reason: "DROPPED",
        meaning: "the change was dropped, which is final: `canon changes reopen` does not bring it back",
        fix: "Write a new change with `canon changes create` and name the dropped change in its `Source:`.",
    },
    ReasonInfo {
        reason: "NOT_DEFERRED",
        meaning: "`canon changes reopen` was asked for a change that is not deferred (it was never closed, or it was reopened already)",
        fix: "Reopen only a change `canon query --kind change_state --status deferred` lists.",
    },
    ReasonInfo {
        reason: "SELF_REPLACE",
        meaning: "`changes link --replaced-by` named the change itself; nothing was written",
        fix: "Name the change that replaced it.",
    },
    ReasonInfo {
        reason: "SHIPPED",
        meaning: "the change already shipped (a subject moved to shipped with it on its change list after its brief was approved), or canon cannot read the move or approval history to rule that out, so it cannot be deferred or dropped",
        fix: "Write a new change that removes the behavior (`canon changes create`, naming this change in its `Source:`); a shipped change is not closed. On a shallow clone, fetch the full history (`git fetch --unshallow`) and run the command again.",
    },
];

pub(crate) const SUBJECT_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "APPROVED_BRIEF",
        meaning: "the change carries an approved brief, which is the subject's approved scope, so it stays adopted",
        fix: "Leave the change adopted, unadopt only a change nobody approved, or, to take an approved change out of the plan, have a human decide with `canon changes defer` or `canon changes drop`.",
    },
    ReasonInfo {
        reason: "FLOW_TAGGED",
        meaning: "a scenario the subject owns is tagged `@flow:<change>.*`, so unadopting the change would make it fall back to an older approval",
        fix: "Remove or retag the `@flow:<change>.*` tags on those scenarios first, then unadopt again.",
    },
    ReasonInfo {
        reason: "TRANSITION",
        meaning: "the status change is not an allowed transition",
        fix: "Check the subject's status with `canon subjects get` and request an allowed transition.",
    },
];

pub(crate) const SUBJECT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "FALSE_SUCCESS",
        meaning: "a scenario the transition rests on has a latest audit that is `refuted`: an external evaluator found its declared success false, and a `faithful` verdict does not override it",
        fix: "Fix the behavior the audit refuted, re-attest it, record the evaluator's new audit (`canon evidence audit <SCENARIO_ID>`), then run `canon subjects move` again.",
    },
    ReasonInfo {
        reason: "MALFORMED_EVIDENCE",
        meaning: "a record the gate reads to judge the transition does not parse or lacks a required field, so it counts as no evidence and the gate fails closed",
        fix: "Fix or remove the record `error.details` names, then run `canon subjects move` again.",
    },
    ReasonInfo {
        reason: "OPEN_BLOCKER",
        meaning: "an open `blocker` finding sits on a change the subject adopts, and the review policy blocks the transition on open findings",
        fix: "Close the blocker finding (`canon findings close`) once it is fixed, then run `canon subjects move` again.",
    },
    ReasonInfo {
        reason: "REVIEW_ROUND_CAP",
        meaning: "a change the subject answers for holds a review round past the policy's `max_rounds` that no escalated record covers (`review-round-cap`); a status override does not waive it",
        fix: "Escalate the open blockers to the human, record the next round of that stage with `--escalation <ref>` naming the decision (`canon reviews brief` or `canon findings create`), then run `canon subjects move` again.",
    },
];

pub(crate) const UPSTREAM_UNAVAILABLE_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MOVING_IN",
        meaning: "the repository is closed while its records are brought in: nothing is read or written",
        fix: "Wait until the server's operator opens it, then run the same command again.",
    },
    ReasonInfo {
        reason: "RECORDS_FETCHING",
        meaning: "the canon server is fetching the records of the repository from the git host: nothing is read or written until all of them are there",
        fix: "Wait a moment, then run the same command again.",
    },
    ReasonInfo {
        reason: "RECORDS_FETCH_FAILED",
        meaning: "the canon server could not fetch the records of the repository from the git host and tries again by itself: nothing is read or written",
        fix: "Run the same command again later; whoever runs the server finds the cause in its log.",
    },
];

pub(crate) const REPORT_CHECK_FAILED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "STALE",
    meaning: "`report check` found the report missing or out of date",
    fix: "Run `canon report build` or `canon report snapshot` to refresh the report.",
}];

pub(crate) const REVIEW_ARGUMENT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ESCALATION_SHAPE",
        meaning: "`reviews brief --escalation` is blank, more than one line, or none of `GT-<number>`, `MEM-<id>`, an `https://` URL and the `guillotine#<digits>` an older record holds; nothing was written",
        fix: "Pass the reference of the human's decision in one of the three shapes.",
    },
    ReasonInfo {
        reason: "ESCALATION_UNNEEDED",
        meaning: "`reviews brief --escalation` was given for a round within the policy's `max_rounds`, or the policy sets no cap: an escalation is recorded only when it lifts a round past the cap; nothing was written",
        fix: "Drop --escalation and run the command again.",
    },
];

pub(crate) const FINDING_ARGUMENT_INVALID_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "ESCALATION_SHAPE",
        meaning: "`findings create --escalation` is blank, more than one line, or none of `GT-<number>`, `MEM-<id>`, an `https://` URL and the `guillotine#<digits>` an older record holds; nothing was written",
        fix: "Pass the reference of the human's decision in one of the three shapes.",
    },
    ReasonInfo {
        reason: "ESCALATION_UNNEEDED",
        meaning: "`findings create --escalation` was given for a round within the policy's `max_rounds`, or the policy sets no cap: an escalation is recorded only when it lifts a round past the cap; nothing was written",
        fix: "Drop --escalation and run the command again.",
    },
];

pub(crate) const REVIEW_ROUND_CONFLICT_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "BACKWARD",
        meaning: "the round is lower than the highest round already recorded for the change in its stage (plan reviews and plan-stage findings, or code-stage findings, staged ones included), or a plan review repeats the highest plan round for a brief digest no plan review of that round bound; an escalation does not lift it",
        fix: "Record the round the message names: the highest one again (a finding, or a plan review of a digest already reviewed at it) or the next one.",
    },
    ReasonInfo {
        reason: "FIRST_ROUND",
        meaning: "the round is past the cap, names no escalation and is the first code round of the change: plan and code rounds are counted apart, so it carries the number of the plan rounds or a slip",
        fix: "Record it as code round 1; where earlier code rounds found nothing, record a note that says so for the last of them, then this round.",
    },
    ReasonInfo {
        reason: "OVER_CAP",
        meaning: "the round is past the policy's `max_rounds` for its stage and the call names no escalation; the team rule sends the open blockers to the human after the last round",
        fix: "Escalate to the human, then record the round again with `--escalation <ref>` naming the decision (`GT-<number>`, `MEM-<id>` or an `https://` URL).",
    },
    ReasonInfo {
        reason: "SAME_TEXT",
        meaning: "a plan review names a round above the highest plan round while the whole brief is the text a review of that round read, with no escalation: nothing was edited, so it is no new round",
        fix: "Record the verdict again at the highest round; the earlier review is kept and the newest counts.",
    },
];

pub(crate) const FINDING_ROLE_DENIED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "SELF_REVIEW",
    meaning: "the session recorded evidence of what the blocker is about and another session raised the blocker, so it would drop the objection to its own work, whatever role it declares; the finding stays open",
    fix: "Have an independent reviewer close it from its own session (`--as reviewer --session <the reviewer's session>`), or close it as `fixed` if you fixed it.",
}];

pub(crate) const EVIDENCE_DENIED_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "SELF_REVIEW",
    meaning: "the recorder, by actor or session, is on record as having looked at the fix of a blocker that still waits for its first evidence of this scenario since it was closed; that evidence would make them the author of what they read; nothing was written",
    fix: "Whoever fixed it, or CI, records this run; after that the same recorder may record evidence of the scenario. A recorder that wrote the fix has another session look at it.",
}];

pub(crate) const REVIEW_DENIED_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "SELF_REVIEW",
        meaning: "the reviewing session matches a session that attested the target evidence or authored the target change's brief; nothing was written",
        fix: "Have an independent reviewer in a separate session run `canon reviews scenario` or `canon reviews change` (clear inherited harness session variables if starting a separate session).",
    },
    ReasonInfo {
        reason: "SESSION_REQUIRED",
        meaning: "a signed `reviews scenario` or `reviews change` was invoked without a session (`--session`, `CANON_SESSION`, or a harness session variable); nothing was written",
        fix: "Run from an independent session and pass `--session <your session id>`, set `CANON_SESSION`, or run under a harness that sets `PI_SESSION_ID`, `CLAUDE_SESSION_ID`, or `ANTIGRAVITY_CONVERSATION_ID`.",
    },
];
