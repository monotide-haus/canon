# Role: reviewer

You are the independent second look. Declare the role with
`CANON_ROLE=reviewer` (or `--as reviewer`); `--role` on `reviews scenario`,
`reviews change` and `findings create` then defaults to `reviewer`. The human's
acts refuse you (`ACTOR_DENIED`): `briefs approve`, `policy approve`,
`divergences accept`, `changes drop`, `changes defer` and `changes reopen`, unless you record the answer the human gave you in the
conversation with `--relayed-via <tool>` (the divergence acceptance below).
Name what the human has to decide; never look for another flag that grants it.
You never run them without that answer, and never remove or unset your role
(`env -u CANON_ROLE`, dropping `--as`) to get past the refusal.

Before you start something, look whether it exists or somebody has it (`canon works search <word>`), then open it (`canon works open <item>`): `canon skills get canon-works`.

## Commands

Every operation of this role is below with its full syntax line (every argument the
operation has) and an example, which runs as written against
the example story (subject `demo`, change `add-login`, scenario `auth.login.01`): swap
in your ids. Use only the arguments on a line; never guess one. Ask `canon schema
<operation> --json` only for an operation this block does not list, or after an `INPUT_INVALID` refusal.

<!-- canon:generated commands-reviewer begin -->
Every operation takes `--as <ROLE>` and `--json`; `--repo <DIR>` too, except `completion`, `docs check`, `docs number`, `login`, `logout`, `schema`, `skills get`, `skills list`. `--input <JSON|FILE|->` runs an operation from one JSON document (an array is a batch) and is on every operation. Its keys are the argument names in camelCase, operands included (`id`), singular even when the argument repeats (the value is then an array; `[]` is equivalent to leaving the key out), and a number is a JSON number. An argv integer is `-?(0|[1-9][0-9]*)`: `+1` and `01` are refused. `--fields <FIELDS>` is a comma list of the paths `canon schema <OPERATION> --json` declares under `outputs[].fields.paths`; a path is the record's own key, spelled as the answer spells it.
A `usage:` line shows the syntax and is not itself a command to run (the runnable example under it is): `<X>` is a value, `[x]` optional, `a | b` a choice, `(a | b)` exactly one is required, `[--x <V>]*` may repeat, `<X>+` is one or more, `[--a --b <V>]` go together. An argument that is not on the line does not exist: it is refused (`INPUT_INVALID`, reason `UNKNOWN_ARGUMENT`).

```text
# Read a repository's product board (works, milestones, subjects, directives, blockers, timeline, health) in one snapshot
usage: canon board [--directives <N>]* [--since <TIMESTAMP>] [--repos <REPO>]*
```
```bash
canon board --json
```
```text
# Read the brief against the rules
usage: canon briefs check <ID>
```
```bash
canon briefs check add-login --json
```
```text
# Show where the change stands and the next one to three steps; never edits
usage: canon briefs get <ID> [--body]
```
```bash
canon briefs get add-login --json
```
```text
# Read a whole change
usage: canon changes get <ID> [--rev <REV>]
```
```bash
canon changes get add-login --json
```
```text
# Read changes whole: every one, or those linked to a pull request
usage: canon changes list [--pull-request <PULL_REQUEST>] [--rev <REV>] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon changes list --json
```
```text
# Write the shell completion script for canon (bash, zsh or fish)
usage: canon completion <bash|zsh|fish>
```
```bash
canon completion zsh --json
```
```text
# Show what you can author here: record kinds, fields, enums, policies
usage: canon context
```
```bash
canon context --json
```
```text
# Show one directive with everything its state stands on
usage: canon directives get <ID>
```
```bash
canon directives get 41 --json
```
```text
# Say of each directive what became of it
usage: canon directives list [<N>]* [--directive-state <in_work|settled|answered|nothing|needs_verification|done|standing|merged|released|deployed|open|unknown> | --left] [--directive-kind <actionable|standing>] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon directives list 41 42/1 --left --json
```
```text
# Say of a directive what no work can say
usage: canon directives mark <N> <settled|answered|done|standing|merged|released|nothing|open|exclude-work|link-work> --actor <ACTOR_ID> [--into <ITEM_ID> (with settled)]* [--decision <REF> (with answered)] [--evidence <TEXT> (with done)] [--enforced-by <REF> (with standing)] [--work <WORK_ID> (with exclude-work or link-work)] [--work-repo <NAME>] [--reason <TEXT> (with nothing or open or exclude-work)] [--pr <N> (with merged)] [--rev <REV> (with merged or released)] [--tag <NAME> (with released)] [--release-repo <NAME>] [--dry-run] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon directives mark 41 answered --decision "#412" --actor ada --session s-1 --json
```
```text
# Bulk-import directive-to-work links from a JSON file without mutating closed works (skips duplicates and missing works, reports counts)
usage: canon directives migrate-links --file <PATH> --actor <ACTOR_ID> [--dry-run] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon directives migrate-links --file links.json --actor ada --session s-1 --json
```
```text
# Register an external directive by id and provenance reference (append-only, idempotent by id, never stores directive text)
usage: canon directives register --id <ID> --source-ref <REF> --actor <ACTOR_ID> [--directive-kind <actionable|standing>] [--at <TIMESTAMP>] [--dry-run] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon directives register --id 41 --source-ref chat:msg-1 --actor ada --session s-1 --json
```
```text
# Add a divergence candidate, staged with no run_seq yet
usage: canon divergences add <SCENARIO_ID> --actor <ACTOR_ID> [--project <PROJECT_ID>] [--rev <REV>] [--state <open|still-divergent|resolved|deferred> (with --reason)] [--reason <TEXT>] [--expiry <TIMESTAMP>] [--round <N>] [--session <SESSION_ID>] [--detail <TEXT>] [--role <ROLE>] [--promote | --no-promote]
```
```bash
canon divergences add auth.login.01 --actor alice --role reviewer --json
```
```text
# Directly record a deferred divergence (requires --reason/--expiry)
usage: canon divergences defer <SCENARIO_ID> --actor <ACTOR_ID> --reason <TEXT> --expiry <TIMESTAMP> [--project <PROJECT_ID>] [--rev <REV>] [--round <N>] [--session <SESSION_ID>] [--role <ROLE>]
```
```bash
canon divergences defer auth.login.01 --actor alice --reason "waiting on the vendor" --expiry 2030-01-01T00:00:00Z --role reviewer --json
```
```text
# List the current divergence burn-down state
usage: canon divergences list [--as-of <TIMESTAMP>] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon divergences list --as-of 2030-01-01 --json
```
```text
# Directly record a resolved divergence
usage: canon divergences resolve <SCENARIO_ID> --actor <ACTOR_ID> [--project <PROJECT_ID>] [--rev <REV>] [--round <N>] [--session <SESSION_ID>] [--detail <TEXT>] [--role <ROLE>]
```
```bash
canon divergences resolve auth.login.01 --actor alice --role reviewer --json
```
```text
# Lint one or more design documents against the `design-doc/*` structural rules
usage: canon docs check [<PATH>]* [--section-only] [--supersedes <FILE>] [--changed-since <REV> --until <TIMESTAMP> --approval-ref <REF>]
```
```bash
canon docs check docs/01-design.md --json
```
```text
# Assign `TBR-NN` tracking IDs to untracked certainty markers and append `{#open-questions}` rows
usage: canon docs number <PATH>+ [--owner <NAME>] [--due <TEXT>] [--questions <FILE>] [--dry-run]
```
```bash
canon docs number docs/01-design.md --owner team --due 2027-01-15 --dry-run --json
```
```text
# Read one file a change holds, with its bytes
usage: canon files get <ID> --parent <ID>
```
```bash
canon files get receipt.json --parent add-login --json
```
```text
# List the files a change holds beside its brief
usage: canon files list --parent <ID> [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon files list --parent add-login --json
```
```text
# Put a file beside a change's brief
usage: canon files put <ID> --parent <ID> --file <PATH> [--expected <SHA256>]
```
```bash
canon files put receipt.json --parent add-login --file out/receipt.json --json
```
```text
# Move an already-committed finding's disposition
usage: canon findings close <ID> --disposition <fixed|rejected|deferred> [--resolution-rev <REV>] [--reason <TEXT>] [--actor <ACTOR_ID>] [--role <ROLE>] [--session <SESSION_ID>] [--workflow <NAME@VERSION>] [--step <STEP_ID>] [--promote | --no-promote]
```
```bash
canon findings close add-login_1_1 --disposition rejected --reason "works as designed" --as reviewer --json
```
```text
# Record one code-review finding
usage: canon findings create --change <CHANGE_ID> --round <N> --seq <N> --severity <blocker|should-fix|note> --actor <ACTOR_ID> --summary <TEXT> [--disposition <open|fixed|rejected|deferred> | --resolution-rev <REV>] [--rev <REV>] [--introduced-rev <REV> | --introduced-unknown] [--review <REVIEW_ID>] [--escalation <REF>] [--file-ref <TEXT>] [--pointer <POINTER>] [--repro-cmd <TEXT>] [--observed <TEXT>] [--expected-outcome <TEXT>] [--scenario <SCENARIO_ID>]* [--role <ROLE>] [--session <SESSION_ID>] [--workflow <NAME@VERSION>] [--step <STEP_ID>] [--promote | --no-promote]
```
```bash
canon findings create --change add-login --round 1 --seq 2 --severity should-fix --actor alice --summary "Token is logged" --introduced-unknown --json
```
```text
# List a change's committed findings at their latest version
usage: canon findings list --change <CHANGE_ID> [--open] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon findings list --change add-login --json
```
```text
# Settle committed findings whose change or review is gone
usage: canon findings settle [--missing-change <CHANGE_ID>]* [--missing-review <REVIEW_ID>]* [--reason <TEXT>] [--approver <NAME> | --delegated] [--relayed-via <NAME> | --delegated] [--relay-ref <REF> | --delegated] [--actor <ACTOR_ID>] [--session <SESSION_ID>]
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon findings settle --json
```
```text
# Validate a spec/artifact corpus against canon's format
usage: canon format [<DIR>]
```
```bash
canon format .canon/specs --json
```
```text
# Run the coverage/ledger/staleness/trust checks (0 clean, 1 red, 2 usage)
usage: canon gate check [--release] [--pull-request <PULL_REQUEST> | --change <CHANGE_ID>] [--rev <REV>] [--diff <REF>] [--no-wait]
```
```bash
canon gate check --json
```
```text
# Audit end-to-end lineage across directives, design items, subjects, changes, milestones, workflows, works, and releases
usage: canon graph audit
```
```bash
canon graph audit --json
```
```text
# Put an item off until a day is over; then it is open again
usage: canon items defer <ITEM_ID> --until <TIMESTAMP> --reason <TEXT> --actor <ACTOR_ID> [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon items defer "design#login" --until 2099-01-31 --reason "after the release" --actor ada --session s-1 --json
```
```text
# List what a work can be about
usage: canon items list [--source <SOURCE_ID>] [--below <ITEM_ID>] [--item-state <dropped|note|in_work|built|deferred|open>] [--out-of-step] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon items list --json
```
```text
# Say of an item that there is nothing to build, that it means something else now, or that somebody looked at it since
usage: canon items mark <ITEM_ID> <note|changed|looked> --actor <ACTOR_ID> [--reason <TEXT> (with note)] [--decision <REF> (with changed)] [--for <WORK_ID> (with looked)] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon items mark "design#login" note --reason "it only explains" --actor ada --session s-1 --json
```
```text
# Say where an item of a design went
usage: canon items replace [<ITEM_ID>] --actor <ACTOR_ID> (--source <SOURCE_ID> | --moved) (--same <ITEM_ID> | --changed <ITEM_ID> | --split <ITEM_ID> | --dropped | --moved | --back) [--decision <REF> (with --dropped)] [--instead <ITEM_ID> (with --dropped)]* [--diff <REF>] [--dry-run] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon items replace "design#login" --same "design#sign-in" --actor ada --session s-1 --json
```
```text
# Keep a token for a canon server, read from stdin
usage: canon login [--server <URL>] [--token-stdin]
```
```bash
canon login --server https://canon.example.com --token-stdin --json
```
```text
# Forget the token kept for a canon server
usage: canon logout [--server <URL>]
```
```bash
canon logout --server https://canon.example.com --json
```
```text
# Show one milestone
usage: canon milestones get <ID>
```
```bash
canon milestones get first-release --json
```
```text
# Declare the current health of a milestone and record a `milestone_event` in the ledger
usage: canon milestones health <ID> --health <on-track|at-risk|off-track> --note <TEXT> --actor <ACTOR_ID> [--session <SESSION_ID>]
```
```bash
canon milestones health first-release --health at-risk --note "review queue growing" --actor ada --session s-1 --json
```
```text
# List the milestones of the roadmap with the state of each, computed from what it names
usage: canon milestones list [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon milestones list --json
```
```text
# Set or reschedule a milestone's target date and record a `milestone_event` in the ledger
usage: canon milestones reschedule <ID> --target <TIMESTAMP> --reason <TEXT> --actor <ACTOR_ID> [--decision <REF>] [--session <SESSION_ID>]
```
```bash
canon milestones reschedule first-release --target 2027-02-15 --reason "upstream API delayed" --actor ada --session s-1 --json
```
```text
# Read stored records
usage: canon query --kind <change|task|scenario|run|work_event|review|divergence|trajectory|strategy_item|evidence|subject|finding|change_state|workflow_event|preservation_event|scenario_state|finding_settlement|item_event|directive_event|ci_run|milestone_event> [--since <TIMESTAMP>] [--plugin <PLUGIN_ID> | --history] [--change <CHANGE_ID>] [--status <STATUS>] [--domain <NAME>] [--include-sensitive] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon query --kind evidence --json
```
```text
# List the records a canon server answered as done that are missing since its git host was put back, and mark those that could have stopped a change; reads only
usage: canon records missing
```
```bash
canon records missing --json
```
```text
# Fetch role-scoped strategy guidance
usage: canon retrieve --for-role <ROLE> (--regime <KEY> | --domain <NAME>) [--subject <SUBJECT_ID> (with --domain)] [--top <N>]
```
```bash
canon retrieve --for-role reviewer --domain dev --top 20 --json
```
```text
# Record an independent reviewer's verdict on a change's brief (a plan review), bound to the brief's digest as the reviewer read it (`canon briefs get --body`)
usage: canon reviews brief <CHANGE_ID> --actor <ACTOR_ID> --round <N> --verdict <approve|revise> [--project <PROJECT_ID>] [--digest <DIGEST>] [--rev <REV>] [--escalation <REF>] [--session <SESSION_ID>] [--reviewer-provider <NAME>] [--reviewer-model <NAME>] [--reviewer-harness <NAME>] [--dropped-count <N>] [--clean-pass] [--workflow <NAME@VERSION>] [--step <STEP_ID>]
```
```bash
canon reviews brief add-login --actor alice --round 1 --verdict approve --digest add-login=sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --session alice-session --json
```
```text
# Write one attributed Review record for a chore or fix change directly to the ledger (exactly one provenance ref required)
usage: canon reviews change <CHANGE_ID> --actor <ACTOR_ID> (--upstream-ref <TEXT> | --original-spec-ref <TEXT>) [--project <PROJECT_ID>] [--rev <REV>] [--role <ROLE>] [--session <SESSION_ID>] [--review-outcome <signed|indeterminate|unavailable>] [--reviewer-provider <NAME>] [--reviewer-model <NAME>] [--reviewer-harness <NAME>] [--artifact <PATH>]* [--max-artifact-mib <N>] [--dropped-count <N>] [--clean-pass] [--workflow <NAME@VERSION>] [--step <STEP_ID>]
```
```bash
canon reviews change add-login --actor alice --original-spec-ref docs/prd.md --role reviewer --session reviewer-session --json
```
```text
# Write one attributed Review record per scenario directly to the ledger, nothing to promote (exactly one provenance ref required)
usage: canon reviews scenario <SCENARIO_ID>+ --actor <ACTOR_ID> (--upstream-ref <TEXT> | --original-spec-ref <TEXT>) [--project <PROJECT_ID>] [--rev <REV>] [--role <ROLE>] [--session <SESSION_ID>] [--review-outcome <signed|indeterminate|unavailable>] [--reviewer-provider <NAME>] [--reviewer-model <NAME>] [--reviewer-harness <NAME>] [--artifact <PATH>]* [--max-artifact-mib <N>] [--dropped-count <N>] [--clean-pass] [--workflow <NAME@VERSION>] [--step <STEP_ID>]
```
```bash
canon reviews scenario auth.login.01 --actor alice --original-spec-ref docs/prd.md --role reviewer --session reviewer-session --json
```
```text
# Write one attributed surface Review record directly to the ledger covering a named product surface and one or more subjects (`--subjects`)
usage: canon reviews surface <NAME> --subjects <SUBJECT_ID> --verdict <pass|reject> --fidelity <shown|partly|not-shown> --actor <ACTOR_ID> [--except <TEXT>]* [--code-scope <TEXT>]* [--note <TEXT>] [--project <PROJECT_ID>] [--rev <REV>] [--session <SESSION_ID>] [--reviewer-provider <NAME>] [--reviewer-model <NAME>] [--reviewer-harness <NAME>] [--dropped-count <N>] [--clean-pass] [--workflow <NAME@VERSION>] [--step <STEP_ID>]
```
```bash
canon reviews surface login --subjects demo --verdict pass --fidelity shown --actor alice --session reviewer-session --json
```
```text
# Validate spec/roadmap.json (v2), and the status snapshot (v3) that `roadmap.status_path` names, against local git history and the canon ledger; reads only
usage: canon roadmap check [--strict]
```
```bash
canon roadmap check --json
```
```text
# Describe the tool: its collections, operations, arguments, schemas and errors
usage: canon schema [<OPERATION>] [--collection <COLLECTION> | --errors | --error <CODE> | --warnings | --warning <CODE> | --search <TASK>] [--schemas (with --operation)]
```
```bash
canon schema --json
```
```text
# Search records, brief sections and scenario text, with each hit's neighbors in the record graph
usage: canon search <TEXT> [--node-kind <change|task|scenario|run|review|divergence|trajectory|strategy_item|evidence|subject|finding|change_state|workflow_event|preservation_event|scenario_state|finding_settlement|item_event|directive_event|ci_run|milestone_event|brief>]* [--expand <N>] [--top <N>]
```
```bash
canon search timeout --node-kind finding --json
```
```text
# Show one guide for agents
usage: canon skills get <ID> [--full]
```
```bash
canon skills get canon --json
```
```text
# List the guides for agents
usage: canon skills list [--limit <LIMIT>] [--cursor <CURSOR>] [--all]
```
```bash
canon skills list --json
```
```text
# Show where this repo stands: subjects by status, their gaps, and the next commands
usage: canon status
```
```bash
canon status --json
```
```text
# Read one text (a brief, a feature file, a workflow definition, an evidence schema it names or a settings file) with its sha256
usage: canon texts get <ID> [<ID>]* [--each] [--limit <LIMIT>] [--cursor <CURSOR>]
```
```bash
canon texts get canon.yaml --json
```
```text
# List the texts that can be read and saved, each with its sha256
usage: canon texts list [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon texts list --json
```
```text
# Follow a finding's review loop in time order: review, finding, fix, re-review, evidence
usage: canon trace <TRACE_ID>
```
```bash
canon trace add-login_1_1 --json
```
```text
# Check every workflow definition and the scale file (workflow/1, scale/1)
usage: canon workflows check
```
```bash
canon workflows check --json
```
```text
# Close an open workflow version on changes whose governing subjects are already `shipped` or `adopted`
usage: canon workflows close <CHANGE_ID>+ --workflow <NAME@VERSION> [--rationale <TEXT>] [--allow-unshipped | --delegated] [--approver <NAME> | --delegated] [--relayed-via <NAME> | --delegated] [--relay-ref <REF> | --delegated] [--actor <ACTOR_ID>] [--session <SESSION_ID>]
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon workflows close add-login --workflow delivery@1.0.0 --json
```
```text
# Record a step of a change done (a workflow_event); refused when a step it requires is pending, or its evidence does not fit the step's kind
usage: canon workflows done <CHANGE_ID> --workflow <NAME@VERSION> --step <STEP_ID> --actor <ACTOR_ID> [--evidence <TEXT>] [--workflow-role <NAME>] [--from <EVENT_ID>] [--retroactive --rationale <TEXT>] [--session <SESSION_ID>] [--dry-run]
```
```bash
canon workflows done add-login --workflow delivery@1.0.0 --step build --evidence "cargo test" --actor impl-1 --session 0f3a9c --json
```
```text
# Show one workflow version as written, or with --effective its steps after composition (extends)
usage: canon workflows get <ID> [--effective]
```
```bash
canon workflows get delivery@1.0.0 --effective --json
```
```text
# Retire a workflow version the changes moved off, for a newer version of the same id
usage: canon workflows retire <CHANGE_ID>+ --workflow <NAME@VERSION> --successor <NAME@VERSION> [--rationale <TEXT>] [--approver <NAME> | --delegated] [--relayed-via <NAME> | --delegated] [--relay-ref <REF> | --delegated] [--actor <ACTOR_ID>] [--session <SESSION_ID>]
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon workflows retire add-login --workflow delivery@1.0.0 --successor delivery@2.0.0 --json
```
```text
# Record a skippable step of a change skipped, with the rationale (a workflow_event)
usage: canon workflows skip <CHANGE_ID> --workflow <NAME@VERSION> --step <STEP_ID> --rationale <TEXT> --actor <ACTOR_ID> [--session <SESSION_ID>] [--dry-run]
```
```bash
canon workflows skip add-login --workflow delivery@1.0.0 --step design --rationale "no UI in this change" --actor impl-1 --session 0f3a9c --json
```
```text
# Show where a change stands in its workflows
usage: canon workflows status <CHANGE_ID>
```
```bash
canon workflows status add-login --json
```
```text
# Withdraw the standing waivers of a `workflows.triggers` entry on a change (a workflow_event)
usage: canon workflows unwaive <CHANGE_ID> --trigger <ID> --rationale <TEXT> --actor <ACTOR_ID> [--session <SESSION_ID>] [--dry-run]
```
```bash
canon workflows unwaive add-login --trigger ui-surface --rationale "recorded for the wrong change" --actor reviewer-1 --session 7b2e10 --json
```
```text
# Record the independent verification of a done step (a workflow_event)
usage: canon workflows verify <CHANGE_ID> --workflow <NAME@VERSION> --step <STEP_ID> --result <pass|fail> --actor <ACTOR_ID> [--workflow-role <NAME>] [--evidence <TEXT>] [--session <SESSION_ID>] [--dry-run]
```
```bash
canon workflows verify add-login --workflow delivery@1.0.0 --step build --result pass --actor reviewer-1 --session 7b2e10 --json
```
```text
# Record an authorized waiver for a `workflows.triggers` entry on a change (a workflow_event); refused when the trigger is unknown, has empty `waive_roles`, or `--workflow-role` is not permitted
usage: canon workflows waive <CHANGE_ID> --trigger <ID> --workflow-role <NAME> --rationale <TEXT> --actor <ACTOR_ID> [--waive-reason <ID>] [--approval-ref <REF>] [--one-pr] [--pull-request <PULL_REQUEST> (with --one-pr)] [--session <SESSION_ID>] [--dry-run]
```
```bash
canon workflows waive add-login --trigger ui-surface --workflow-role reviewer --rationale "non-visual copy edit" --actor reviewer-1 --session 7b2e10 --json
```
```text
# Bind an open work directly to milestones or record why it is off-roadmap
usage: canon works align <ID> --actor <ACTOR_ID> (--milestone <MILESTONE_ID> | --off-roadmap <TEXT> | --remove-directive <ID>) [--reason <TEXT> (with --remove-directive)] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works align 5ad569a6 --milestone first-release --actor ada --session s-1 --json
```
```text
# Record a question to a person
usage: canon works ask <ID> --whom <NAME> --actor <ACTOR_ID> (--ref <TEXT> | --note <TEXT>) [--idempotency-key <KEY>] [--no-wait] [--session <SESSION_ID>]
```
```bash
canon works ask 5ad569a6 --whom "the owner" --note "which of the two?" --actor ada --session s-1 --json
```
```text
# Record what a work keeps from going on
usage: canon works block <ID> --on <NAME> --actor <ACTOR_ID> [--ref <TEXT>] [--note <TEXT>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works block 5ad569a6 --on 7bd0c2f1 --actor ada --session s-1 --json
```
```text
# Calibrate raw duration estimates against actuals from closed works or an external TSV file
usage: canon works calibrate [--actuals-tsv <FILE>]
```
```bash
canon works calibrate --json
```
```text
# Check whether directive(s) already have conflicting open works for another owner
usage: canon works check-directive --directive <N> --receiver <NAME>
```
```bash
canon works check-directive --directive 41 --receiver ada --json
```
```text
# Check whether an actor is allowed to hold or receive the active (or named) stage of a work
usage: canon works check-dispatch <ID> --receiver <NAME> [--stage <TEXT>] [--directive <N>]*
```
```bash
canon works check-dispatch 5ad569a6 --receiver ada --json
```
```text
# Hold a work nobody holds; the answer has its brief, its draft and the rows left
usage: canon works claim <ID> --actor <ACTOR_ID> [--no-wait] [--session <SESSION_ID>]
```
```bash
canon works claim 5ad569a6 --actor ada --session s-1 --json
```
```text
# Close a work you hold with the result of each deliverable and a structured closing report
usage: canon works close [<WORK_ID>] --actor <ACTOR_ID> [--delivered <TEXT>]* [--passed <TEXT>]* [--rows <PATH>] [--rev <REV>] [--current] [--what-changed <TEXT>]* [--verified-at <TEXT>] [--observation-surface <user-live|deploy-shape|repo-test|internal-metric>] [--basis-rev <REV>] [--verify-command <TEXT>] [--verify-exit-code <N>] [--verify-output <TEXT>] [--run-verify <TEXT>] [--non-convergence <TEXT>] [--attempts <N>] [--escalated-to <TEXT>] [--requested <TEXT>]* [--unmet <TEXT>]* [--no-change-reason <TEXT>] [--closing-report <PATH>] [--receipt <PATH>] [--number <N>] [--actual-active-min <N>] [--actual-subagent-min <N>] [--actual-wait-min <N>] [--machine-wait-min <N>] [--blocked-wait-min <N>] [--wait-split-status <split|unsplit>] [--tokens-in <N>] [--tokens-total <N>] [--attribution-method <direct|session_prorata>] [--variance-reason <scope_change|upstream_blocked|review_rework|env_failure|under_estimated>] [--change <CHANGE_ID>] [--idempotency-key <KEY>] [--no-wait] [--session <SESSION_ID>]
```
```bash
canon works close --delivered code=3f2a91bc --what-changed "Added retry backoff to sync client" --actor ada --session s-1 --json
```
```text
# Say what a work that came from another tool is about and delivers, and compare it with the others
usage: canon works describe <ID> <ITEM_ID>+ --actor <ACTOR_ID> [--work-kind <build|documentation|research|experiment|proof|survey|fix>] [--title <TEXT>] [--rows <PATH>] [--deliver <TEXT>]* [--answer <TEXT>]* [--reason <TEXT> (with --answer)] [--because <TEXT>] [--directive <N>]* [--branch <REF>]* [--for-repository <NAME>]* [--off-roadmap <TEXT>] [--milestone <MILESTONE_ID>]* [--estimate-raw-min <N>] [--surface <NAME>] [--stage-owner <TEXT>]* [--intake <TEXT>]* [--prior-art-receipt <PATH>] [--commissioned-by <NAME>] [--order-ref <TEXT>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works describe 5ad569a6 "design#login" --actor ada --session s-1 --json
```
```text
# Show one work: its state, who holds it, its draft and brief, what it waits for, its results
usage: canon works get <ID> [--events]
```
```bash
canon works get 5ad569a6 --json
```
```text
# Hand a work you hold to somebody else, with a brief
usage: canon works hand <ID> --receiver <NAME> --actor <ACTOR_ID> [--stage <TEXT>] [--receipt <PATH>] [--commissioned-by <NAME>] [--order-ref <TEXT>] [--file <PATH>] [--rows <PATH>] [--number <N>] [--idempotency-key <KEY>] [--no-wait] [--session <SESSION_ID>]
```
```bash
canon works hand 5ad569a6 --receiver bo --file brief.md --actor ada --session s-1 --json
```
```text
# List the works of the repository, the last opened first
usage: canon works list [--mine] [--item <ITEM_ID>] [--work-state <open|closed|withdrawn>] [--directive <N>]* [--receiver <NAME>] [--for-repository <NAME>]* [--unread-separate] [--search-not-given] [--already-done] [--milestone <MILESTONE_ID>]* [--ready] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon works list --work-state open --json
```
```text
# Say of a work done separately whether that is right; for another agent than its author
usage: canon works look <ID> --verdict <separate|same> --actor <ACTOR_ID> [--note <TEXT>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works look 5ad569a6 --verdict separate --actor ada --session s-1 --json
```
```text
# Open a work on one or more items; whoever opens it holds it
usage: canon works open <ITEM_ID>+ --actor <ACTOR_ID> [--work-kind <build|documentation|research|experiment|proof|survey|fix>] [--title <TEXT>] [--rows <PATH>] [--deliver <TEXT>]* [--closest <TEXT>]* [--looked <TEXT>]* [--words <TEXT>]* [--able <TEXT>]* [--tried <TEXT>]* [--gave <TEXT>]* [--answer <TEXT>]* [--reason <TEXT> (with --answer)] [--because <TEXT>] [--directive <N>]* [--branch <REF>]* [--for-repository <NAME>]* [--off-roadmap <TEXT>] [--milestone <MILESTONE_ID>]* [--estimate-raw-min <N>] [--surface <NAME>] [--stage-owner <TEXT>]* [--intake <TEXT>]* [--prior-art-receipt <PATH>] [--commissioned-by <NAME>] [--order-ref <TEXT>] [--brief <PATH>] [--private] [--no-claim] [--work <WORK_ID>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works open "design#login" --actor ada --session s-1 --json
```
```text
# Let go of a work, or of every work this session holds when none is named
usage: canon works release [<WORK_ID>] --actor <ACTOR_ID> [--note <TEXT>] [--session <SESSION_ID>]
```
```bash
canon works release 5ad569a6 --actor ada --session s-1 --json
```
```text
# Extract closing reports of closed works by time window or directive, hoisting unverified and flagged items first
usage: canon works report [--since <TIMESTAMP>] [--until <TIMESTAMP>] [--directive <N>]*
```
```bash
canon works report --since 7d --json
```
```text
# Save the draft of the next brief of a work you hold
usage: canon works save <ID> --file <PATH> --actor <ACTOR_ID> [--rows <PATH>] [--number <N>] [--session <SESSION_ID>]
```
```bash
canon works save 5ad569a6 --file draft.md --actor ada --session s-1 --json
```
```text
# Look for what exists: for each word one line per repository, then the works and results that have it
usage: canon works search [<WORD>]* (--item <ITEM_ID>) [--limit <LIMIT>]
```
```bash
canon works search login --json
```
```text
# Add what was looked for to the search record of an open work
usage: canon works searched <ID> --actor <ACTOR_ID> [--closest <TEXT>]* [--looked <TEXT>]* [--words <TEXT>]* [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works searched 5ad569a6 --closest code=src/session.rs --actor ada --session s-1 --json
```
```text
# End a question, a wait or a block
usage: canon works settle <ID> --actor <ACTOR_ID> (--ref <TEXT> | --note <TEXT>) [--event <NAME>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works settle 5ad569a6 --note "the first one" --actor ada --session s-1 --json
```
```text
# Settle standing release waits whose target `<owner/repo>@<semver>` is satisfied by a released version
usage: canon works settle-released --release-repo <NAME> --release-version <NAME> --actor <ACTOR_ID> [--session <SESSION_ID>]
```
```bash
canon works settle-released --release-repo acme/shop --release-version 1.2.0 --actor ada --session s-1 --json
```
```text
# Hold a work somebody else holds, with a reason that is recorded
usage: canon works take-over <ID> --reason <TEXT> --actor <ACTOR_ID> [--idempotency-key <KEY>] [--no-wait] [--session <SESSION_ID>]
```
```bash
canon works take-over 5ad569a6 --reason "its holder is away until Monday" --actor ada --session s-1 --json
```
```text
# Record an independent or self-check revalidation of a closed work
usage: canon works verify <ID> --verdict <confirmed|refined|downgraded|evicted> --note <TEXT> --actor <ACTOR_ID> [--basis-rev <REV>] [--verified-at <TEXT>] [--observation-surface <user-live|deploy-shape|repo-test|internal-metric>] [--callers-checked] [--verify-command <TEXT>] [--verify-exit-code <N>] [--verify-output <TEXT>] [--run-verify <TEXT>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works verify 5ad569a6 --verdict confirmed --note "Observed live login flow on staging" --actor bo --session s-2 --json
```
```text
# Record what a work waits for
usage: canon works wait <ID> --actor <ACTOR_ID> [--on <NAME>] [--wait-kind <due|work|release|window|person|deploy-window|other>] [--ref <TEXT>] [--note <TEXT>] [--until <TIMESTAMP>] [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works wait 5ad569a6 --on "the release" --actor ada --session s-1 --json
```
```text
# Withdraw an open work; the reason is shown to the next who opens one on the same items
usage: canon works withdraw <ID> --reason <TEXT> --actor <ACTOR_ID> [--idempotency-key <KEY>] [--session <SESSION_ID>]
```
```bash
canon works withdraw 5ad569a6 --reason "the screen is gone" --actor ada --session s-1 --json
```
<!-- canon:generated commands-reviewer end -->

`reviews scenario` needs exactly one of `--upstream-ref <ref>` or
`--original-spec-ref <path>`; add `--artifact <path>` (repeatable) for
user-visible behavior. `--rev` is the commit you reviewed (default `HEAD`;
any git revision, a short sha included). With `write.promote: manual`,
follow `findings create` and `findings close` with `canon gate promote --as
reviewer --json`. `reviews scenario` has no `--summary` or note option: what you
found goes in `findings create --summary`.

The forms you reach for most (the story's ids; swap in yours):

```bash
canon reviews scenario auth.login.01 auth.login.02 --actor reviewer-1 --session session-7 --original-spec-ref docs/prd.md
canon reviews scenario auth.login.01 --actor reviewer-1 --session session-7 --review-outcome indeterminate --original-spec-ref docs/prd.md
canon reviews change add-login --actor reviewer-1 --session session-7 --original-spec-ref docs/prd.md
canon findings create --change add-login --round 1 --seq 2 --severity blocker --actor reviewer-1 --session session-7 --summary "No rate limit" --scenario auth.login.01 --scenario auth.login.02 --introduced-rev HEAD~3
canon findings close add-login_1_2 --disposition fixed --resolution-rev HEAD
canon findings close add-login_1_3 --disposition rejected --reason "works as designed" --as reviewer --session session-7
canon findings list --change add-login --open
```

Several findings at once are one `--input` array (the keys are option names
in camelCase):

```text
canon findings create --input '[{"change":"add-login","round":1,"seq":3,"severity":"note","actor":"reviewer-1","summary":"Token is logged"},{"change":"add-login","round":1,"seq":4,"severity":"should-fix","introducedUnknown":true,"actor":"reviewer-1","summary":"Error text leaks the user name"}]'
```

A review pins what you saw: the scenario's digest plus the verdict
and checks (report format and matched case names, or artifact digests) of its
latest evidence per role, not which record held them. It stays current when
the implementer records the same verdict from the same checks again, and
goes stale when the verdict or the checks differ or the scenario changes.
A review of code that is not committed yet is allowed: the record carries
`codeTree` and `worktreeDirty: true`, and the commit made from that working
tree has the same `codeTree`, so the review survives the commit; only its
pins (above) make it stale, never the commit or the code tree. Reviews
written before 0.23 do not count; `canon migrate` re-pins only those it can
show are still current (the orchestrator's step), and the others need a new
review (an advisory names them).

Run `gate check` once, before `reviews scenario`: its `unreviewed-promotion`
violations are the subjects and scenarios that need your review. Do not loop
it. After `reviews scenario`, read its `meta.next` instead of calling `gate check`
or `status` again. Each `meta.next` entry is runnable: `operation` is the operation id and `arguments` its arguments (camelCase), so the call is `canon <operation as words>` with them; guidance that needs a value you must fill in is in the error `hint` or the report text, not in `meta.next`.

## Separate session

You run as a separate process with your own session id, never the session
that wrote the code and evidence under another `--actor` or
`--session` label. Pass your real session id as `--session` on
everything you record. A harness with no subagent tool starts you (a new
`codex exec` run in this repo, say). Such a child process inherits the session variables of the harness that started it (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, `CANON_SESSION`): whoever starts you clears them (`env -u PI_SESSION_ID -u CLAUDE_SESSION_ID -u ANTIGRAVITY_CONVERSATION_ID -u CANON_SESSION`) and you pass your own `--session`, or your review would carry the author's session and be refused as `SELF_REVIEW`. Review happens on every change.

## Read the PRD

1. `briefs check`: the brief must have no blockers (exit 1 means it has some).
2. Read the brief itself, `.canon/changes/<slug>/brief.md`: intent, the flow
   `F1`, `F2`, …, acceptance and failure path per step, out of scope. You do
   not refine the brief; a brief defect is a finding, not an edit.
3. Check the scenarios against it: every flow step has a scenario that
   proves it, every step has a failure scenario, each scenario's steps match
   the step's acceptance, and nothing builds what the brief puts out of
   scope.

## Run the checks yourself

Run the build, the tests and the app the evidence claims to cover, on the
code you review: the commit `--rev` names, or the working tree when it is
not committed yet. Compare the results with the evidence records. Never sign
what you could not run: a reviewer that cannot run the tests says so and
does not sign off; record that instead (`--review-outcome indeterminate`,
or `unavailable` when you could not run). Only `signed` counts; the others
stay on the record as a review gap.

## Check the checks

Passing is not enough. Read each bound test against its scenario's Then
steps, in two separate passes, and say which pass a finding came from:

1. **Spec fidelity.** The brief's step and the scenario against the test
   (the PRD read above). Finding: the check pins behavior the scenario does
   not require, or skips a Then step it states.
2. **Standards.** The diff and the test against the code it claims to prove.
   Finding: the test passes without proving anything. The usual ways:
   - the expected value is computed by the code under test (tautology);
   - it asserts an implementation detail (a call count, a private name), not behavior;
   - it never reaches the real path or the real side effect (a file written, a record stored, a request sent);
   - it asserts only that no error happened;
   - it mocks the unit it is meant to test.

When a check looks weak, you may name the one-line change to the code that
should make it fail and run it if it is cheap; if the test stays green, record
the finding. For a fix, read `canon query --kind evidence --history --json`
for that scenario's records: expect an earlier non-faithful version, or a
named closest reproduction in `--ref`; record a finding when neither exists.
`canon trace <finding key>` lists the loop around a finding in time order (the
review that raised it, the fix, the re-review, the evidence at those commits);
`canon search "<text>"` finds earlier findings and the scenarios about the same
thing.
Put one blast-radius fact in the finding or review `--summary`: what else the
change touches that the checks do not exercise. Read the waivers too:
`status` lists every `--override-reason` an implementer or the orchestrator
used (it is echoed in `data.overrides[]` of the write that took it). A
waiver whose reason does not hold is a finding. Do all of this before you
sign.

## A known gap is the human's to accept

`divergences accept` is for a scenario whose honest evidence is `divergent`
and whose gap is limited by something outside this change (an upstream
limit, a platform bug) and is tracked there. It records a human's decision,
so it refuses every agent role (`ACTOR_DENIED`), you included, unless it records
the answer the human gave you. What you do: confirm the evidence really is
divergent and the limit is outside this change, then put to the human the
scenario ids, the reason, the tracking reference and an expiry when the limit
should be gone by a date, in their own view and not retyped (omp: `out://`).
Ask with the harness question tool (`ask` in omp, `AskUserQuestion` in Claude
Code, otherwise in the chat): accept the gap, or not. Only an explicit
approval counts; a question or a condition is not one, and no answer records
nothing. Then record it from a session that did not attest the evidence
(`DIVERGENCE_DENIED` otherwise): `canon divergences accept <ids> --actor
<your actor id> --reason "<why>" --tracking <ref> --approver <their name> --note
"<their answer>" --relayed-via <tool> --relay-ref <source>`; the record carries the relay, the
approver and their answer. When `canon.yaml` has `approval: { relay: deny }` the
call is refused (`ACTOR_DENIED`, naming the key) and the human runs it themselves.
You never unset your role to run it. Never suggest it to skip
a fix the implementer can make in this change. The acceptance pins that
evidence: new evidence for the scenario, or its expiry, ends it, and the
human accepts (or the implementer fixes) again. An accepted gap counts as
covered for the ship guard and stays listed as `accepted-divergence` in
`status` and `gate check`.

## Review a brief (a plan review)

When `canon status` or `canon briefs get <slug>` names a plan review (the owner delegated the approval of briefs), you read the
brief as an independent reviewer, in a session of your own, never the planner's or the orchestrator's. Read it with
`canon briefs get <slug> --body`, which prints the text and, last, `digest: <8 hex digits>`, and record the verdict: it binds to the
text your session was just shown, so there is no digest to copy (`--digest` is for a text shown on another host):

```bash
canon reviews brief add-login --actor reviewer-1 --session reviewer-session --round 1 --verdict revise
```

Check the brief's frontmatter `touches` (0.53) against what the brief says: it lists `deletion` for anything it deletes or retires
that users used, `contact` for any message, mail or public post to a person, `hands` for a step only the owner can do, and `money`
for a paid service or payment. A value the brief needs and `touches` lacks, or a `touches: []` on a brief that has one, is a
`blocker`: canon cannot verify the declaration, so a wrong `touches` lets a brief past the delegation's `untouched` scope. A
`delegation:` entry with `untouched` refuses a brief with no `touches` at all.

`canon reviews brief` prints each line a delegated approval asks about, with what answers it (0.63.1), and your approving
review records the `waive` entries it read. Read each against its line: a reason that does not hold for that line, or a line
that does newly delete data or contact a person, is a `blocker`. An answer added after your review is not counted.

Where the delegation has `review_holds: later-edits` (0.68), your `approve` counts for later edits of the brief too, until one adds
a value to `touches` or a line about deleting or contacting. A finding you leave open for the planner to fix after your `approve`
is not read by you again: record as `blocker` what you must see fixed.

The brief is a PRD only, and `briefs check` cannot judge every name. Read each name on its `User names:` line and each
camel-case word written in plain text: it must be one the user types or reads (an exported file, a product), never an
internal column, function or module. Such a name, or a column name, function signature, migration number or file list
outside `## Materials`, is a defect you record.

Record every defect with `canon findings create --change add-login --review <review id> --round 1 --seq <k> --severity <s>`
(`--introduced-unknown` for a new blocker or should-fix). The `review id` is in the output. Severity follows your priority:

| Your priority | `--severity` |
|---|---|
| P0, P1 | `blocker` |
| P2 | `should-fix` |
| P3 | `note` |

`--review` on a `blocker` says what settles it after the planner closes it `fixed`: a blocker that names this review and no
scenario is about the brief's text, so a later approving brief review settles it with no new evidence. So a defect of the brief's
text names the review and never a scenario. A defect of the code you find while reading a brief is another matter, since no brief
review shows that code was fixed: record it without `--review`, or name each affected scenario with `--scenario`, and new evidence
and one look at the fix are asked for.

`--verdict approve` is for a brief with no P0 or P1 left in your view; `revise` otherwise. The review counts while the brief's
contract is the one you read: when the planner edits a decision section, record the next round (`--round 2`) on the new digest.
A fix outside the contract (Materials, a waive, other frontmatter) leaves the digest as it was: close the findings and record
the next round on it. A verdict you correct on a brief nobody edited is recorded again at its round: a new round is refused there
(`SAME_TEXT`). A digest that is not the brief's now is `RELAY_DIGEST_STALE` and nothing is written. Without the lint rule `review-rounds` in `.canon/policy.yaml` canon counts no rounds:
after round 3 with P0 or P1 findings still open, the orchestrator stops and reports to the owner. With `max_rounds: <n>` in that rule
(the starter policy of `canon init` sets 3) canon counts the rounds of each stage, plan reviews and plan-stage findings together:
a round past `<n>` is recorded with a warning, and the gate, a delegated approval and shipping refuse the change until the human decides and the round is recorded with
`--escalation <GT-<number>|MEM-<id>|https://…>`. A round lower than one already recorded is refused (`BACKWARD`), and so is a first code round numbered past `<n>` (`FIRST_ROUND`): the first code review is code round 1 however many plan rounds there were. An
`--escalation` on a round within the cap is refused (`ESCALATION_UNNEEDED`). A plan review is not a chore's sign-off (`reviews change`).

## Record

- Every defect is a finding; `findings list` shows round, seq, severity and
  disposition, so the next seq and the open blockers are one command away.
  `--rev` of a finding is the commit the round reviewed; `--introduced-rev`
  is the commit that introduced the defect and has no default: source it
  (`git log -S`, `git blame`) or leave it out, never guess it. For a blocking
  finding (`--severity blocker`), record the command that reproduced it and
  what you saw with `--repro-cmd`, `--observed`, and `--expected-outcome` so the next
  reader can re-run the proof directly; a close carries those fields over.
  Many findings at once are one `findings create --input` with an array,
  validated before any write.
- When recording a review (`reviews scenario`, `reviews change`, `reviews brief`,
  `reviews surface`), pass `--dropped-count <n>` if you dropped candidate
  defects after verifying them, and `--clean-pass` when you explicitly attest
  zero remaining defects.
- Close a finding once it is dealt with: `findings close <slug> --round <n>
  --seq <n> --disposition fixed` records `--resolution-rev` (default
  `HEAD`). When you close it `rejected` or `deferred`, give the reason in
  one line with `--reason "<why>"`: the close is refused without it
  (`FINDING_REASON_REQUIRED`), and `findings list` shows it as
  `[reason: …]` so the next reader sees why it was not fixed. Closing a
  finding that already has that disposition is `unchanged`.
  Only you close a finding `rejected` or `deferred`: another role, or none, is
  refused (`FINDING_ROLE_DENIED`), so declare `--as reviewer`; the close records
  that role. Pass your own `--session`: the session that recorded the evidence is
  refused for a blocker it did not raise, and a reviewer started from the author's
  harness inherits that harness's session.
- Sign off in one batch with `reviews scenario <ids>`, all or nothing. It writes
  directly; nothing to promote. canon stores and re-checks attached bytes
  and never compares images.
- Pass `--scenario` for each scenario a finding is about. A blocker you
  close `fixed` then stays blocking until the implementer records evidence
  again for those scenarios alone (`evidence add --scenario <id>`); the
  close inherits the list. It also waits for one look at the fix (0.68): read the
  commit the close names and sign one of its scenarios (`canon reviews scenario`),
  even when the evidence says the same as before. Closing the blocker `fixed`
  yourself, `--as reviewer` from a session that recorded no evidence, is that
  look. A blocker naming no scenario asks for the whole
  suite again (`evidence add-all`), which on a big suite is
  a long e2e run for a one-scenario fix, so name them. The one exception is a
  defect of a brief's text raised with `--review <brief review id>`: it names no
  scenario, and a later approving brief review settles it. Your pinned review
  of a scenario stays current when the new evidence says the same, otherwise look again.
- Fixes you ask for return as a re-review of the same change. When new
  evidence changes a verdict or the checks and so stales your review, look
  again before you sign it again.
  A chore has no scenarios: review it with one change-level review, `canon reviews change <slug> --actor <me> --session <session>
  --upstream-ref <ref>` (or `--original-spec-ref <path>`). It signs the
  chore's invariants and checks against the diff and pins its brief, so
  editing the brief stales it. The chore also needs new evidence on every
  scenario whose code changed since its latest evidence (the implementer's
  batch) before it ships; a docs-only chore needs your review alone.

**Done when:** `canon gate check` lists no `unreviewed-promotion` violation
and no open blocker for the change (read `data.violations[]` in `canon gate
check --json`; `canon findings list --change add-login --open` shows the
open findings), or each remaining one is a finding you recorded and the
implementer owns. Your last write's `meta.next` names the next step.

## Retry safety

`reviews scenario`, `reviews change` and `findings create` are content-keyed: an
identical repeat is reported `unchanged` (`data.unchanged: true`, or the
element's `status` in a batch), so after a timeout run the same command
again. A different finding under an occupied round and seq is refused
(`FINDING_EXISTS`): take the next seq. `findings close` with the same
disposition is a no-op too.

## Excuses that fail

| The thought | The reality |
|---|---|
| "I will review this under a new session label." | A review is a separate process with its own real session id; a relabelled self-review is not independent (#39). |
| "The tests pass, so I can sign." | Read the test against the Then steps first; a green test can prove nothing. |
| "I cannot run the tests, but the evidence looks right." | Say so and record `indeterminate` or `unavailable`; never sign what you could not run. |
| "This is a minor defect; I will skip the finding." | Every defect is a finding; severity says how much it matters. |
| "I will edit the brief to fix it." | A brief defect is a finding, not an edit. |
| "I will accept the gap myself, the limit is real." | The human accepts it: ask them, and record only their explicit answer with `--relayed-via`. |

Reference: `canon skills get canon-review`.
