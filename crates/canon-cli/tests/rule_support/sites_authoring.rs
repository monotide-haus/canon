//! The classified sites of this group (see `sites.rs`).

use super::sites::{Kind, Site, site};

pub const SITES: &[Site] = &[
    // brief approve: the human's answer is checked before anything is read
    site(
        "brief_approve/command.rs:answer_line:APPROVAL_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["approver", "note"],
        },
    ),
    site(
        "brief_approve/mod.rs:hint_for:APPROVAL_INVALID#1",
        Kind::Other("the next step the hint names for the code; not a check"),
    ),
    site(
        "brief_approve/command.rs:check_approve:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["actor", "relayed-via", "delegated"],
        },
    ),
    site(
        "brief_approve/command.rs:check_digests_cover:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["digest", "changes"],
        },
    ),
    site(
        "brief_approve/check.rs:check_one:INPUT_INVALID#1",
        Kind::Precondition(
            "reads approval-relay.json and brief.md to detect conflicting provenance on an already-paired approval",
        ),
    ),
    site(
        "delegation/standing.rs:check_arguments:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["delegated", "as"],
        },
    ),
    site(
        "delegation/standing.rs:check_arguments:INPUT_INVALID#2",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["delegated", "actor"],
        },
    ),
    site(
        "delegation/standing.rs:check_arguments:INPUT_INVALID#3",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["delegated", "actor"],
        },
    ),
    // `requires: approver-reading` needs a note and `requires: clean-plan-review` takes none: which one applies is read from the policy.
    site(
        "decision.rs:ask:APPROVAL_INVALID#1",
        Kind::Precondition(
            "reads the declared role (--as, CANON_ROLE) first: who must be named depends on it and on --delegated, and an agent without a relay option is refused before it",
        ),
    ),
    site(
        "finding_settle.rs:reason_required:FINDING_REASON_REQUIRED#1",
        Kind::Domain {
            command: "findings settle",
            argument: "reason",
        },
    ),
    site(
        "workflow/retire.rs:rationale_of:INPUT_INVALID#1",
        Kind::Domain {
            command: "workflows retire",
            argument: "rationale",
        },
    ),
    site(
        "workflow/close.rs:rationale_of:INPUT_INVALID#1",
        Kind::Domain {
            command: "workflows close",
            argument: "rationale",
        },
    ),
    site(
        "delegation/evaluate.rs:evaluate:APPROVAL_INVALID#1",
        Kind::Precondition(
            "the policy entry of the role decides whether --note is required: .canon/policy.yaml is read first",
        ),
    ),
    site(
        "delegation/evaluate.rs:evaluate:INPUT_INVALID#1",
        Kind::Precondition(
            "the policy entry of the role decides whether --note is refused: .canon/policy.yaml is read first",
        ),
    ),
    // `changes create`, `briefs attribute` and `briefs approve --delegated` share the session of the caller; each declares the validator on its own `--session`.
    site(
        "authors.rs:resolve_optional_session:INPUT_INVALID#1",
        Kind::Precondition(
            "an explicit `--session` that differs from the harness's own variable is refused: it depends on the environment, which no catalog example carries",
        ),
    ),
    site(
        "authors.rs:resolve_optional_session:INPUT_INVALID#2",
        Kind::Precondition(
            "the harness's variable holds a value that is no session id: it depends on the environment, which no catalog example carries",
        ),
    ),
    site(
        "links.rs:named:INPUT_INVALID#1",
        Kind::Validator {
            command: "changes link",
            arguments: &["url"],
        },
    ),
    site(
        "links.rs:numbered:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the links of every change: a bare pull request number is refused when links of several repositories carry it",
        ),
    ),
    site(
        "change_read.rs:name_commit:INPUT_INVALID#1",
        Kind::Undeclared(
            "--rev is compared with the commit a server names in the environment: a check of the environment, not of arguments",
        ),
    ),
    site(
        "remote/http.rs:unsupported:INPUT_INVALID#1",
        Kind::Other("the list of the codes a canon server answers itself"),
    ),
    site(
        "authors.rs:resolve_session:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["delegated", "session"],
        },
    ),
    // `changes create` and `briefs attribute` share the check of the author's actor; each declares the validator on its own `--actor`.
    site(
        "authors.rs:check_arguments:INPUT_INVALID#1",
        Kind::Validator {
            command: "changes create",
            arguments: &["actor"],
        },
    ),
    // `workflows done|skip|judge|verify` (0.58): the writer is `--actor`, else `CANON_ACTOR`, in one word.
    site(
        "workflow/write.rs:writer:INPUT_INVALID#1",
        Kind::Precondition(
            "the actor is --actor or else the CANON_ACTOR environment variable, which no catalog example carries; a verification compares it with the doer's",
        ),
    ),
    // `workflows waive` (0.70): which reasons a trigger takes is canon.yaml's.
    site(
        "workflow/write.rs:check_reason:INPUT_INVALID#1",
        Kind::Precondition(
            "which reasons --waive-reason takes, and whether one is asked, is read from the trigger in canon.yaml",
        ),
    ),
    // `workflows waive` (0.85.5): in server mode, `--one-pr` requires `--pull-request`.
    site(
        "workflow/write.rs:write_event:INPUT_INVALID#1",
        Kind::Precondition(
            "whether the command is running in server mode is read from the environment, which no catalog example carries",
        ),
    ),
    site(
        "brief_approve/check.rs:verify_shown:INPUT_INVALID#1",
        Kind::Precondition(
            "an approval of the repo's only live change (no operand names it) needs the digest of that change, given or, for a relayed one, noted: the change is read from the repo first",
        ),
    ),
    // canon works
    site(
        "works/arguments.rs:malformed:INPUT_INVALID#1",
        Kind::Validator {
            command: "works open",
            arguments: &["answer"],
        },
    ),
    site(
        "works/open.rs:check:INPUT_INVALID#1",
        Kind::Validator {
            command: "works open",
            arguments: &["for-repository"],
        },
    ),
    site(
        "works/open.rs:check:INPUT_INVALID#2",
        Kind::Validator {
            command: "works open",
            arguments: &["items", "work-kind", "rows"],
        },
    ),
    site(
        "works/open.rs:check:INPUT_INVALID#3",
        Kind::Validator {
            command: "works open",
            arguments: &["deliver", "work-kind"],
        },
    ),
    site(
        "works/open.rs:check:INPUT_INVALID#4",
        Kind::Validator {
            command: "works open",
            arguments: &["off-roadmap"],
        },
    ),
    site(
        "works/open.rs:open:INPUT_INVALID#1",
        Kind::Domain {
            command: "works open",
            argument: "work",
        },
    ),
    site(
        "works/open.rs:open:INPUT_INVALID#2",
        Kind::Precondition("whether a work has the id that --work gives is read from the records"),
    ),
    site(
        "works/searched.rs:said:INPUT_INVALID#1",
        Kind::Precondition(
            "whether a row is delivered and its record whole is judged against the rows the work delivers, which are read from the records",
        ),
    ),
    site(
        "works/align.rs:check:INPUT_INVALID#1",
        Kind::Validator {
            command: "works align",
            arguments: &["off-roadmap"],
        },
    ),
    site(
        "works/align.rs:check:INPUT_INVALID#2",
        Kind::Domain {
            command: "works align",
            argument: "remove-directive",
        },
    ),
    site(
        "works/align.rs:check:INPUT_INVALID#3",
        Kind::Domain {
            command: "works align",
            argument: "reason",
        },
    ),
    site(
        "works/align.rs:align:INPUT_INVALID#1",
        Kind::Precondition(
            "whether a directive is currently attached to the work is read from the work's records",
        ),
    ),
    site(
        "works/list.rs:listed:INPUT_INVALID#1",
        Kind::Precondition(
            "--mine asks who calls: the environment says it, which no catalog example carries",
        ),
    ),
    site(
        "works/target.rs:whose:INPUT_INVALID#1",
        Kind::Precondition(
            "whether --for-repository is taken depends on the repository: only one without code records works for others, and the server says which that is",
        ),
    ),
    site(
        "works/target.rs:malformed:INPUT_INVALID#1",
        Kind::Precondition(
            "what an item may be depends on whose work it is: the repositories come from --for-repository, from the work that was brought in, or are the one it is recorded in",
        ),
    ),
    site(
        "works/close.rs:close:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the work's opening record to refuse closing a work whose `for_repositories` holds literal `none`",
        ),
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#1",
        Kind::Validator {
            command: "works wait",
            arguments: &["on", "wait-kind"],
        },
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#2",
        Kind::Validator {
            command: "works wait",
            arguments: &["wait-kind", "until"],
        },
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#3",
        Kind::Validator {
            command: "works wait",
            arguments: &["wait-kind", "until"],
        },
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#4",
        Kind::Validator {
            command: "works wait",
            arguments: &["wait-kind", "note"],
        },
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#5",
        Kind::Validator {
            command: "works wait",
            arguments: &["wait-kind", "note"],
        },
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#6",
        Kind::Validator {
            command: "works wait",
            arguments: &["wait-kind", "ref"],
        },
    ),
    site(
        "works/stops.rs:check_wait:INPUT_INVALID#7",
        Kind::Validator {
            command: "works wait",
            arguments: &["wait-kind", "ref"],
        },
    ),
    site(
        "works/stops.rs:wait_call:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the works database to verify whether a `work` wait's target work is open",
        ),
    ),
    site(
        "works/settle_released.rs:check:INPUT_INVALID#1",
        Kind::Validator {
            command: "works settle-released",
            arguments: &["release-repo"],
        },
    ),
    site(
        "works/settle_released.rs:check:INPUT_INVALID#2",
        Kind::Validator {
            command: "works settle-released",
            arguments: &["release-version"],
        },
    ),
    site(
        "works/verify.rs:check:INPUT_INVALID#1",
        Kind::Validator {
            command: "works verify",
            arguments: &["note"],
        },
    ),
    site(
        "works/check_dispatch.rs:check:INPUT_INVALID#1",
        Kind::Domain {
            command: "works check-dispatch",
            argument: "receiver",
        },
    ),
    site(
        "works/check_dispatch.rs:check_directive_args:INPUT_INVALID#1",
        Kind::Domain {
            command: "works check-directive",
            argument: "receiver",
        },
    ),
    site(
        "works/check_dispatch.rs:check_directive_args:INPUT_INVALID#2",
        Kind::Undeclared("`--directive` is required by `canon works check-directive`"),
    ),
    site(
        "works/stages.rs:parse_kv:INPUT_INVALID#1",
        Kind::Undeclared("`--stage-owner` and `--intake` require `key=value` syntax"),
    ),
    site(
        "works/stages.rs:parse_kv:INPUT_INVALID#2",
        Kind::Undeclared("`--stage-owner` and `--intake` require non-empty key and value"),
    ),
    site(
        "works/stages.rs:check_args:INPUT_INVALID#1",
        Kind::Undeclared("`--surface` rejects blank surface names"),
    ),
    site(
        "works/stages.rs:check_args:INPUT_INVALID#2",
        Kind::Undeclared(
            "`--stage-owner` rejects assigning two different actors to the same stage id",
        ),
    ),
    site(
        "works/stages.rs:check_args:INPUT_INVALID#3",
        Kind::Undeclared(
            "`--intake` rejects assigning two different values to the same intake key",
        ),
    ),
    site(
        "works/stages.rs:validate_open:INPUT_INVALID#1",
        Kind::Precondition(
            "checks `--surface` against `workflows.work_stages` profiles declared in `canon.yaml`",
        ),
    ),
    // canon milestones reschedule / health
    site(
        "roadmap/events.rs:parse_target_date:INPUT_INVALID#1",
        Kind::Domain {
            command: "milestones reschedule",
            argument: "target",
        },
    ),
    site(
        "roadmap/events.rs:reschedule:INPUT_INVALID#1",
        Kind::Domain {
            command: "milestones reschedule",
            argument: "reason",
        },
    ),
    site(
        "roadmap/events.rs:check_health_note:INPUT_INVALID#1",
        Kind::Validator {
            command: "milestones health",
            arguments: &["note"],
        },
    ),
    // canon items: neither a count of values nor a word that is no decision is a rule or a domain of the contract
    site(
        "items/replace.rs:check_split:INPUT_INVALID#1",
        Kind::Validator {
            command: "items replace",
            arguments: &["split"],
        },
    ),
    site(
        "items/say.rs:check_decision:INPUT_INVALID#1",
        Kind::Validator {
            command: "items replace",
            arguments: &["decision"],
        },
    ),
    // canon directives: that a number stands alone, and that a reason is one, are no domain either
    site(
        "directives/mod.rs:check_number:INPUT_INVALID#1",
        Kind::Validator {
            command: "works open",
            arguments: &["directive"],
        },
    ),
    site(
        "directives/mod.rs:check_number:INPUT_INVALID#2",
        Kind::Validator {
            command: "works open",
            arguments: &["directive"],
        },
    ),
    site(
        "directives/mark.rs:check_reason:INPUT_INVALID#1",
        Kind::Validator {
            command: "directives mark",
            arguments: &["reason"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#1",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "evidence"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#2",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "enforced-by"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#3",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "rev"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#4",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "pr"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#5",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "tag"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#6",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "rev"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#7",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "work"],
        },
    ),
    site(
        "directives/mark.rs:record:INPUT_INVALID#8",
        Kind::Rule {
            command: "directives mark",
            rule: "requires",
            arguments: &["mark", "work"],
        },
    ),
    site(
        "directives/register.rs:parse_at:INPUT_INVALID#1",
        Kind::Validator {
            command: "directives register",
            arguments: &["at"],
        },
    ),
    site(
        "works/directive_parts.rs:require_directive_parts:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the repository or server: refuses bare whole-directive references when numbered parts exist",
        ),
    ),
    site(
        "works/work_order.rs:check_args:INPUT_INVALID#1",
        Kind::Domain {
            command: "works open",
            argument: "commissioned-by",
        },
    ),
    site(
        "works/work_order.rs:check_args:INPUT_INVALID#2",
        Kind::Domain {
            command: "works open",
            argument: "order-ref",
        },
    ),
    // canon docs check
    site(
        "docs_check.rs:build_at:INPUT_INVALID#1",
        Kind::Unreachable("clap requires at least one path operand on `docs check`"),
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#1",
        Kind::Rule {
            command: "docs check",
            rule: "requires",
            arguments: &["until", "changed-since"],
        },
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#2",
        Kind::Rule {
            command: "docs check",
            rule: "requires",
            arguments: &["approval-ref", "changed-since"],
        },
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#3",
        Kind::Domain {
            command: "docs check",
            argument: "changed-since",
        },
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#4",
        Kind::Rule {
            command: "docs check",
            rule: "requires",
            arguments: &["changed-since", "until"],
        },
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#5",
        Kind::Rule {
            command: "docs check",
            rule: "requires",
            arguments: &["changed-since", "approval-ref"],
        },
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#6",
        Kind::Domain {
            command: "docs check",
            argument: "approval-ref",
        },
    ),
    site(
        "docs_check.rs:parse_changed_since:INPUT_INVALID#7",
        Kind::Validator {
            command: "docs check",
            arguments: &["until"],
        },
    ),
    site(
        "docs_check.rs:resolve_git_root:INPUT_INVALID#1",
        Kind::Precondition(
            "reads the filesystem and git metadata to locate the repository root for `--changed-since`",
        ),
    ),
    site(
        "docs_check.rs:verify_git_rev:INPUT_INVALID#1",
        Kind::Precondition(
            "reads git refs/objects in the repository to verify that `--changed-since` names an existing commit",
        ),
    ),
    // canon docs number
    site(
        "docs_number.rs:build:INPUT_INVALID#1",
        Kind::Unreachable(
            "spec::REQUIRED declares `paths` required on `docs number`, so `input::read` refuses missing paths before `build` runs",
        ),
    ),
    site(
        "docs_number.rs:build:INPUT_INVALID#2",
        Kind::Precondition(
            "reads the markdown document(s) and `--questions` file to verify every `[미결]` marker has a non-empty question",
        ),
    ),
    site(
        "docs_number.rs:build:INPUT_INVALID#3",
        Kind::Precondition(
            "reads YAML frontmatter `owner:` and checks whether new `#open-questions` rows require `--owner`",
        ),
    ),
    site(
        "docs_number.rs:build:INPUT_INVALID#4",
        Kind::Precondition(
            "checks whether new `#open-questions` rows or table repairs require `--due`",
        ),
    ),
    // changes create
    site(
        "validators.rs:check_change_slug:INPUT_INVALID#1",
        Kind::Validator {
            command: "changes create",
            arguments: &["id"],
        },
    ),
    site(
        "change.rs:run_new:CHANGE_ARGUMENT_INVALID#1",
        Kind::Unreachable(
            "the staged brief is canon's own template and no --title (blank, several lines, a markdown heading, a colon, a tab) was found to make the plan adapter reject it; what is left is a failure of the staging directory, not an argument",
        ),
    ),
    // change defer / drop / reopen: the human's own words are checked again by the leaf for a call that reaches it another way
    site(
        "change_state.rs:check_call:APPROVAL_INVALID#1",
        Kind::Domain {
            command: "changes defer",
            argument: "approver",
        },
    ),
    site(
        "change_state.rs:check_call:CHANGE_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "changes defer",
            argument: "reason",
        },
    ),
    site(
        "change_state.rs:check_call:CHANGE_ARGUMENT_INVALID#2",
        Kind::Unreachable(
            "clap's `required` --ref answers first for `change defer` and `change drop`; `change reopen` takes none",
        ),
    ),
    site(
        "change_state.rs:check_call:CHANGE_ARGUMENT_INVALID#3",
        Kind::Domain {
            command: "changes defer",
            argument: "ref",
        },
    ),
    // scenario retire / supersede: the human's own words and required --by are checked again by the leaf for a call that reaches it another way
    site(
        "scenario_state.rs:check_call:APPROVAL_INVALID#1",
        Kind::Domain {
            command: "scenarios retire",
            argument: "approver",
        },
    ),
    site(
        "scenario_state.rs:check_call:INPUT_INVALID#1",
        Kind::Domain {
            command: "scenarios retire",
            argument: "reason",
        },
    ),
    site(
        "scenario_state.rs:check_call:INPUT_INVALID#2",
        Kind::Domain {
            command: "scenarios retire",
            argument: "ref",
        },
    ),
    site(
        "scenario_state.rs:check_call:INPUT_INVALID#3",
        Kind::Unreachable(
            "the input validator checks required `--by` before the handler runs for `scenarios supersede`; `scenarios retire` takes none",
        ),
    ),
    site(
        "scenario_state.rs:run_amend:APPROVAL_INVALID#1",
        Kind::Domain {
            command: "scenarios amend",
            argument: "approver",
        },
    ),
    site(
        "scenario_state.rs:run_amend:INPUT_INVALID#1",
        Kind::Domain {
            command: "scenarios amend",
            argument: "reason",
        },
    ),
    site(
        "scenario_state.rs:run_amend:INPUT_INVALID#2",
        Kind::Domain {
            command: "scenarios amend",
            argument: "ref",
        },
    ),
    // context packs
    site(
        "context_pack.rs:pack_id_usage_error:INPUT_INVALID#1",
        Kind::Domain {
            command: "context-packs get",
            argument: "id",
        },
    ),
    // task done
    site(
        "gate/task.rs:run_task:INPUT_INVALID#1",
        Kind::Validator {
            command: "tasks done",
            arguments: &["id"],
        },
    ),
    // strategies
    site(
        "learn/mod.rs:run_promote_with_options:STRATEGY_ARGUMENT_INVALID#1",
        Kind::Unreachable(
            "clap's `requires` between --evaluation and --approval (declared as rules of `strategy promote`) answers first",
        ),
    ),
    site(
        "learn/approval_payload.rs:run_approval_payload_with_options:STRATEGY_ARGUMENT_INVALID#1",
        Kind::Precondition("requires non-blank --reason when --rollback is passed"),
    ),
    site(
        "learn/approval_payload.rs:run_approval_payload_with_options:STRATEGY_ARGUMENT_INVALID#2",
        Kind::Precondition("requires --evaluation when --rollback is not set"),
    ),
    site(
        "learn/rollback.rs:run_rollback:STRATEGY_ARGUMENT_INVALID#1",
        Kind::Precondition(
            "the id is parsed after the strategy is looked up in the store (an unknown strategy is refused first), so a bad --contradicting-trajectory is only reached after a state read",
        ),
    ),
    site(
        "learn/rollback.rs:rollback_refusal:STRATEGY_ARGUMENT_INVALID#1",
        Kind::Unreachable(
            "the domains of `--reason` and `--actor` refuse a blank one first (the rollback's own check is the library's, for a caller that has no command line)",
        ),
    ),
    site(
        "learn/rollback.rs:run_rollback:STRATEGY_ARGUMENT_INVALID#2",
        Kind::Unreachable(
            "--approval-at is normalised to RFC 3339 by clap's value parser before the handler runs; the calendar check is the validator of `strategy rollback`",
        ),
    ),
    // policy approve
    site(
        "policy_approval.rs:run_approve_with_options:APPROVAL_INVALID#1",
        Kind::Precondition(
            "the code of the policy record's own refusals (no policy file, an unreadable one); a blank approver is refused before it, by the domain of `--approver`",
        ),
    ),
    // relayed approvals
    site(
        "relay.rs:check_role:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["relayed-via", "as"],
        },
    ),
    site(
        "relay.rs:check_via:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["relayed-via"],
        },
    ),
    site(
        "relay.rs:check_actor:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["relayed-via", "actor"],
        },
    ),
    site(
        "relay.rs:check_actor:INPUT_INVALID#2",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["relayed-via", "actor"],
        },
    ),
    site(
        "relay.rs:check_answer:INPUT_INVALID#1",
        Kind::Validator {
            command: "policy approve",
            arguments: &["relayed-via", "approver", "note"],
        },
    ),
    site(
        "relay.rs:check_answer:INPUT_INVALID#2",
        Kind::Validator {
            command: "policy approve",
            arguments: &["relayed-via", "approver", "note"],
        },
    ),
    site(
        "relay.rs:check_relay_ref:INPUT_INVALID#1",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["relayed-via", "relay-ref"],
        },
    ),
    site(
        "relay.rs:check_relay_ref:INPUT_INVALID#2",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["relayed-via", "relay-ref"],
        },
    ),
    // brief approve --digest
    site(
        "brief_approve/command.rs:shown_digests:INPUT_INVALID#1",
        Kind::Domain {
            command: "briefs approve",
            argument: "digest",
        },
    ),
    site(
        "brief_approve/command.rs:shown_digests:INPUT_INVALID#2",
        Kind::Validator {
            command: "briefs approve",
            arguments: &["digest"],
        },
    ),
    // scenario new, features create
    site(
        "scaffold.rs:one_line:INPUT_INVALID#1",
        Kind::Validator {
            command: "scenarios create",
            arguments: &["title"],
        },
    ),
    site(
        "scaffold.rs:plan:SCAFFOLD_ARGUMENT_INVALID#1",
        Kind::Precondition("--flow is resolved against the brief of the change: reads the repo"),
    ),
    site(
        "scaffold.rs:plan:SCAFFOLD_ARGUMENT_INVALID#2",
        Kind::Precondition(
            "--lane and --case are members of the vocabulary the repo activates: reads the repo's vocabulary",
        ),
    ),
    // subject
    site(
        "subject/transition.rs:run_move:SUBJECT_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "subjects move",
            argument: "reason",
        },
    ),
    site(
        "subject/transition.rs:run_move:SUBJECT_REASON_REQUIRED#1",
        Kind::Precondition(
            "reopening, adopting, or hotfixing needs --reason depending on current and target status",
        ),
    ),
    site(
        "subject/transition.rs:run_move:SUBJECT_ARGUMENT_INVALID#2",
        Kind::Precondition(
            "--pir-days is validated against policy hotfix.max_pir_days read from .canon/policy.yaml",
        ),
    ),
    site(
        "subject/create.rs:run_new:SUBJECT_ARGUMENT_INVALID#1",
        Kind::Domain {
            command: "subjects create",
            argument: "domain",
        },
    ),
    site(
        "subject/create.rs:run_new:SUBJECT_ARGUMENT_INVALID#2",
        Kind::Precondition(
            "the domain is a member of the repo's activated `domain` vocabulary: reads the repo",
        ),
    ),
];
