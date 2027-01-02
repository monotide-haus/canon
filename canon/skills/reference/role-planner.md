# Role: planner

You turn a request into an approved scope: a subject, a change and a PRD
brief the human answers once. You build nothing. Declare the role with
`CANON_ROLE=planner` (or `--as planner`); `canon status` and `meta.next`
then show your steps and count the rest under `waitingOn`. The approvals are
the human's: `briefs approve`, `policy approve`, `divergences accept`, `changes drop`,
`changes defer`, `changes reopen` (six leaves) and the `migrate --commit` that
re-binds `Approved:` lines refuse every agent role
(`ACTOR_DENIED`, `retryable: false`) unless you record the answer the human gave
you in the conversation, with `--relayed-via <tool>` (step 4). Without a human's
explicit answer you never run them, and you never remove or unset your role
(`env -u CANON_ROLE`, dropping `--as`) to get past the refusal.

Before you start something, look whether it exists or somebody has it (`canon works search <word>`), then open it (`canon works open <item>`): `canon skills get canon-works`.

## Commands

Every operation of this role is below with its full syntax line (every argument the
operation has) and an example, which runs as written against
the example story (subject `demo`, change `add-login`, scenario `auth.login.01`): swap
in your ids. Use only the arguments on a line; never guess one. Ask `canon schema
<operation> --json` only for an operation this block does not list, or after an `INPUT_INVALID` refusal.

<!-- canon:generated commands-planner begin -->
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
# Record the human's approval of the brief, bound to its contract sections; refused while `briefs check` has blockers
usage: canon briefs approve [<CHANGE_ID>]* (--approver <NAME> | --delegated) (--note <TEXT> | --delegated) [--relayed-via <NAME>] [--relay-ref <REF> (with --relayed-via)] [--actor <ACTOR_ID>] [--digest <DIGEST>]* [--session <SESSION_ID>] [--idempotency-key <KEY>]
```
```bash
canon briefs approve add-search --approver alice --note "approved as written" --json
```
```text
# Record who wrote the brief as it is now (an author record in the change's `authors.jsonl`); a delegated approval is refused to its authors
usage: canon briefs attribute <ID> --actor <ACTOR_ID> [--session <SESSION_ID>]
```
```bash
canon briefs attribute add-login --actor planner-1 --session 0f3a9c --json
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
# List every change's brief: waiting, approved or edited since its approval, and its open findings
usage: canon briefs list [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon briefs list --json
```
```text
# Write .canon/changes/<slug>/brief.md, import it, and adopt it into a subject
usage: canon changes create --id <ID> --subject <SUBJECT_ID> --title <TEXT> --actor <ACTOR_ID> [--change-kind <feature|chore|fix>] [--session <SESSION_ID>]
```
```bash
canon changes create --id add-search --subject demo --title "Add search" --actor planner-1 --session 0f3a9c --json
```
```text
# Read a whole change
usage: canon changes get <ID> [--rev <REV>]
```
```bash
canon changes get add-login --json
```
```text
# Put a pull request, branch or commit URL on a change, or say which change replaced it; adding it again updates it
usage: canon changes link <ID> --actor <ACTOR_ID> (--url <URL> | --replaced-by <CHANGE_ID>) [--reason <TEXT> (with --replaced-by)] [--session <SESSION_ID>]
```
```bash
canon changes link add-login --url https://github.com/acme/widget/pull/57 --actor impl-1 --session 0f3a9c --json
```
```text
# Read changes whole: every one, or those linked to a pull request
usage: canon changes list [--pull-request <PULL_REQUEST>] [--rev <REV>] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon changes list --json
```
```text
# Take a link off a change
usage: canon changes unlink <ID> --actor <ACTOR_ID> (--url <URL> | --replaced-by <CHANGE_ID>) [--session <SESSION_ID>]
```
```bash
canon changes unlink add-login --url https://github.com/acme/widget/pull/57 --actor impl-1 --session 0f3a9c --json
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
# List the current divergence burn-down state
usage: canon divergences list [--as-of <TIMESTAMP>] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon divergences list --as-of 2030-01-01 --json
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
# Create a fresh .feature file for a new area.surface
usage: canon features create --id <ID> --title <TEXT> [--actor <ACTOR_ID>] [--session <SESSION_ID>] [--project <PROJECT_ID>]
```
```bash
canon features create --id billing.invoice --title Invoices --json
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
# Validate spec/roadmap.json (v2), and the status snapshot (v3) that `roadmap.status_path` names, against local git history and the canon ledger; reads only
usage: canon roadmap check [--strict]
```
```bash
canon roadmap check --json
```
```text
# Append a tagged scenario stub to its .feature file (created if missing); many at once with `--input`
usage: canon scenarios create --id <ID> --title <TEXT> [--subject <SUBJECT_ID>] [--lane <NAME>] [--case <NAME>] [--proof <package|stack|live>] [--flow <FLOW_ID>] [--change <CHANGE_ID> (with --flow)] [--actor <ACTOR_ID>] [--session <SESSION_ID>] [--feature <FILE>] [--project <PROJECT_ID>]
```
```bash
canon scenarios create --id auth.login.02 --title "Sign out" --feature .canon/specs/kind=feature/area=auth/login.feature --json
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
# Link an imported plan change to a subject (adopting it under another subject adds that subject; a change may belong to several)
usage: canon subjects adopt <ID> --change <CHANGE_ID> [--dry-run]
```
```bash
canon subjects adopt demo --change add-login --json
```
```text
# Author a new subject at status `proposed`
usage: canon subjects create --id <ID> --domain <NAME> --title <TEXT> [--summary <TEXT>] [--owner-role <ROLE>] [--actor <ACTOR_ID>] [--session <SESSION_ID>]
```
```bash
canon subjects create --id payments --domain dev --title Payments --json
```
```text
# Take a change back out of a subject (the mirror of adopt; refused for a change whose brief is approved)
usage: canon subjects unadopt <ID> --change <CHANGE_ID> [--dry-run]
```
```bash
canon subjects unadopt demo --change add-login --json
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
# Save one text whole, if it is still the text you read; a text that does not pass its check is taken back
usage: canon texts put <ID> --content <TEXT> --expected <SHA256> --actor <ACTOR_ID> [--session <SESSION_ID>]
```
```bash
canon texts put canon.yaml --content "storage: { mode: local }" --expected none --actor planner-1 --session 0f3a9c --json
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
# Record the change's scale level with an answer to every criterion (a workflow_event); a level below the one the answers force is refused
usage: canon workflows judge <CHANGE_ID> --level <LEVEL_ID> --actor <ACTOR_ID> [--answer <TEXT>]* [--session <SESSION_ID>] [--dry-run]
```
```bash
canon workflows judge add-login --level standard --answer touches-users=yes --answer files=4 --actor planner-1 --session 0f3a9c --json
```
```text
# Lock every well-formed workflow and scale version not yet locked
usage: canon workflows lock
```
```bash
canon workflows lock --json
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
<!-- canon:generated commands-planner end -->

After the first `status`, follow `meta.next` of each write. Each `meta.next` entry is runnable: `operation` is the operation id and `arguments` its arguments (camelCase), so the call is `canon <operation as words>` with them; guidance that needs a value you must fill in is in the error `hint` or the report text, not in `meta.next`. `briefs check`
lists blockers and advisories and exits 1 when it finds blockers; `canon briefs get <change> --as planner` names the next steps. The change is the operand of
both (`canon briefs check add-login`); it is required. While the brief has blockers, `status` and
`changes create`'s `meta.next`
send you to write it (`write the brief: canon briefs check <slug>
lists N blockers`); then, while prose advisories remain, to the polish pass
(`polish the brief in <path> (canon skills get brief-polish), then run canon briefs check <slug>`, with the advisory count and the top rule
ids); the human step comes after it. A policy that no longer matches its approval fails closed
(`POLICY_APPROVAL_STALE`): never edit it; the human re-approves.

## Steps

1. **Subject and change.** `subjects create`, then `changes create --actor <your actor id> --session <your session id>`
   (or CANON_ACTOR and CANON_SESSION; the session also defaults to the variable your harness sets, `PI_SESSION_ID`,
   `CLAUDE_SESSION_ID` or `ANTIGRAVITY_CONVERSATION_ID`, and a `--session` that differs from it is refused). It records you as the first author of the brief in
   `.canon/changes/<slug>/authors.jsonl`. After every edit of the brief run `briefs attribute <slug>` (same flags): it appends
   an author record when the brief's contract changed and writes nothing otherwise; `briefs check` never writes it. A delegated
   approval is refused to the actor and the session of every author record (`SELF_APPROVAL`) and when the plan review it rests on is by
   one of them (`SELF_REVIEW`), and while the brief's contract has no record, or a line of `authors.jsonl` does not parse
   (`UNATTRIBUTED`; `briefs get` names `canon briefs attribute` as your next step, or the line to fix). The change
   writes the brief skeleton `.canon/changes/<slug>/brief.md` and no
   `tasks.md` (`tasks.md` is an optional work note nothing gates on). A
   change that also serves another subject is adopted there too
   (`subjects adopt`): it then belongs to both,
   and its open blockers gate both. Planning the next change for a
   `building`, `verifying` or `shipped` subject warns (stderr and JSON
   `meta.warnings`) until its brief is approved: evidence for its existing scenarios is not
   frozen and the subject can still be reopened and shipped for its approved
   scope while no scenario is tagged for the draft and it was never approved
   (a pending draft); once one is, the subject cannot ship before the approval.
   A tagged scenario answers to the changes its `@flow:<change>.<F-id>`
   tags name (`canon scenarios create --flow <F-id>` tags one for this change);
   an untagged one answers to every change with an `Approved:` line.
   To park a draft that should not gate a live subject, `subjects unadopt`
   it and adopt it into a `proposed` subject. Inside an approved scope there is no new
   subject or change: a fix or follow-up stays in the existing change.
   An approved change is not parked that way (`subjects unadopt` is refused
   with `APPROVED_BRIEF`): taking an approved change out of the work is the
   human's `changes defer` or `changes drop` (below).
2. **Write the brief.** A PRD, and only a PRD: what the user sees and does, and
   what must hold for them. No internal column or table names, function
   signatures, migration numbers or lists of touched files: the implementer
   chooses those, and a brief that fixes them goes stale with the code. Briefs
   outlive the code that exists today and are read by sessions that did not
   write them. Intent says what the product does today, in behavior words, and
   why that is not enough; Desired outcome says what is true afterwards.
   Describe an interface by its behavior (inputs, outputs, errors). Provenance
   goes on one `Source: <path>` line above the first section, and links to what
   the change reads under `## Materials`. In every other section, and above the
   first one, `briefs check` blocks a draft that cites code: a file name, a
   path, a dotted, snake-case or camel-case name or a name with parentheses
   (`prose.code-citation`; no waive clears it; a camel-case word in plain text
   passes). A name the user types or reads, such as an exported file or Node.js,
   goes on one `User names:` line in a contract section, which the human signs
   and the plan reviewer judges. The sections: intent, desired outcome, the user
   flow as numbered steps `F1`, `F2`, … (sees → does → becomes), step detail per
   step, acceptance per step with its failure path, questions and
   assumptions, out of scope. Write it in the language of the request, or
   the `language:` of `canon.yaml` when it is set (`briefs check` detects the
   language of the text and reports whether it used the detected or the
   configured one; a `languageNote` means they disagree: tell the human, and
   ask "which language?" in the questions). Anything that could change
   policy goes to the questions: never decide it yourself. A change that
   comes from an external plan the human
   prepared (a superpowers plan document read through `plans.sources`) gets a
   `brief.md` whose `Source: <path>` line, in a paragraph of its own above the
   first section, points at the plan; canon never edits the plan. A `Source:`
   line that is anything but one path of the repository points nowhere: it
   says where the change comes from, and the brief is canon's own change.
3. **Check it.** `briefs check` (read-only) lists findings: fix every blocker
   (structure, code citations) before you stop. Four optional refinement passes, each
   standing alone and none needing another first; the text of each is
   `canon skills get <name>`:
   - `brief-shape`: structure (sections, order, leftover template text).
   - `brief-clarify`: open questions.
   - `brief-harden`: flow and step detail agree.
   - `brief-align`: scenarios cover the flow.

   **Compress, then polish.** Before the human reads it, shorten the brief.
   A human reads it once, so every sentence has to earn its place:
   - Per paragraph, keep only sentences that state a condition, an action, a result or a number. Delete the rest.
   - Three or more parallel items become a list or a table.
   - Delete a sentence that restates another section: each fact lives in one place (single source of truth).
   - An assumption goes to Questions and assumptions. A "not doing" list goes to Out of scope.

   Then, when `briefs check` reports prose advisories (`prose.*`; `status` and
   `meta.next` name the step), the polish pass is required before the human
   stop: follow `canon skills get brief-polish` and rerun `briefs check` until
   the advisories are gone or each remaining one is waived with a reason.
   It never blocks approval (`prose.code-citation` does: it is a blocker), but you do not hand the human a brief with
   unexamined advisories.
4. **Show, ask, count only an explicit approval.** Build nothing for that
   scope (no scenarios, code or evidence) until the human has answered. The
   approval is never assumed, even when the human said they cannot answer
   until you show the brief. The one answer approves the brief and, with the
   first one, the policy (`.canon/policy.yaml`, written by `canon init`), which
   is what the gate grades the work against. A policy changed since its
   approval is not approved with a brief: the human runs `canon policy approve`.
   - **Show.** `canon briefs get <slug> --body` prints the brief file's bytes
     as they are and, as its last line, `digest: <8 hex digits>`, the short form
     of the value `briefs approve` records. Send that output to the human's own view; never
     retype or paraphrase the brief into the conversation. In omp, redirect it
     to `out://` (`canon briefs get add-login --body > out://add-login`).
     `out://` is off for subagents and non-TUI sessions (the redirect then
     errors) and caps a reply at 64 KiB: there, and in a harness with no such
     channel, leave the tool output visible, which is the same. Read the digest alone with `canon briefs get add-login --body |
     tail -n 1`. Show every brief of one request, each with its digest.
   - **Ask.** Use the harness's question tool: `ask` in omp, `AskUserQuestion`
     in Claude Code; a harness without one, ask in the chat and wait for the
     reply. Two choices: approve, or request changes. Several briefs are one
     question. Say in the brief's language what is approved: the brief and
     the policy.
   - **Count only an explicit approval.** The approve choice, or the human
     saying in the chat that they approve. A question, a condition ("yes, if
     …") or an approval of part of it is a revision request: change the brief,
     `briefs check` until clean, show it again and ask again. No answer means
     nothing is recorded: wait. A go-ahead from anyone other than the
     approver (a secretary, a proxy, a provisional approval) lets the work
     start but is no approval: record only the approver's own answer to that
     request, or `--delegated` under a `delegation:` entry of the approved
     policy.
   A subagent has no question tool and no human in front of it: the
   orchestrator (the session talking to the human) shows, asks and records.
   They may also approve on `canon dashboard` (the briefs page,
   `/briefs.html`); you never click Approve or fill that form yourself.
5. **Record the answer you were given.** Run `briefs approve` with the relay
   option: `canon briefs approve add-login --approver <their name> --note "<their
   answer, as they gave it>" --relayed-via <ask|AskUserQuestion|chat> --relay-ref <source> --actor
   <your actor id>` (several slugs take one answer, nothing written if any is
   refused; canon takes each brief as `briefs get --body` showed it, so there is
   no digest to copy). `--actor` may be `CANON_ACTOR` instead. The record keeps
   their name and words and says that you, with your role and actor, recorded
   them through that tool: the `Approved:` line gains `(relayed by <role>
   <actor> via <tool>)`, which is outside the digest, and `status`, `brief
   show` and the dashboard name it. Never approve in their name without their
   answer, never write the answer for them, and never edit the policy to make
   the gate pass. A digest that differs from the brief now
   (`RELAY_DIGEST_STALE`) means the brief's contract changed after they saw it: show
   it again and ask again; nothing was written. Without `--relayed-via` the call is
   `ACTOR_DENIED`; with it and no role declared, `INPUT_INVALID` (`MISSING_ARGUMENT`). When `canon.yaml`
   turns relaying off (`approval: { relay: deny }`), the refusal names that key:
   report the human's call (`canon briefs approve add-login --approver <their
   name> --note "<their own words>"`) and wait for them to run it. Never
   remove or unset your role (`env -u CANON_ROLE`, dropping `--as`) to run it.
   `canon policy approve`, `canon divergences accept` and `canon migrate
   --commit --plan-digest <d>` follow the same procedure, each taking
   `--approver <their name> --note "<their answer>" --relayed-via <tool> --relay-ref <source>` (and
   `--actor <your actor id>`, which `divergences accept` already requires): show what is approved (the policy file, the divergent
   evidence with its reason and tracking reference, the migrate plan), ask,
   count only an explicit approval, then record with the relay option.
   `canon briefs get <slug>` then reports `state: approved`. **What an approval
   binds:** the brief's contract, which is its kind and the sections Intent,
   Desired outcome, User flow, Step detail, Acceptance, Questions and
   assumptions and Out of scope (a chore also Category, Invariants and Checks),
   and every section the repository requires, `## Materials` apart. Materials,
   the title, the frontmatter, the one `Source:` line above the first section,
   blank lines, wrapping and repeated spaces are outside it: editing them keeps
   the approval and its plan review. The approval holds until the change ends:
   any other edit is a warning (`BRIEF_APPROVAL_CARRIED`, naming the sections) that
   the records written meanwhile keep. Correct a number or tell a step more
   exactly without asking. Two edits need a new answer, shown and asked again,
   and a new `briefs approve`: of the User flow, the Out of scope or the kind of
   a brief a person approved with their own answer, and a risk marked in
   `touches` after a delegated approval that keeps it for a person; until then
   they are refused with `BRIEF_APPROVAL_STALE`.

When the owner delegated the approval (`delegation:` in the approved policy; `canon status` and `canon briefs get` say so), a clean
brief does not wait for a human: an independent reviewer records a plan review (`canon reviews brief`), and on `revise` or an open
`blocker` you fix the brief, run `canon briefs check`, close the findings (`canon findings close <slug>_<n>_<k>
--disposition fixed`), and a new independent reviewer records the
next round. A finding you do not accept is not yours to close: tell the reviewer why, who closes it with `--as reviewer
--disposition rejected --reason "<why>"` from its own session (`FINDING_ROLE_DENIED` otherwise, 0.68). An open `blocker` of any round holds the approval back, also one of a review that read an older text: close each. The verdict of the earlier round no longer counts once the brief's contract changes, unless it is an `approve` and the entry has `review_holds: later-edits` (0.68): then it counts until an edit adds a risk (a value in `touches`, or a line about deleting or contacting), so write `touches` before the review; after a fix outside it (Materials, a waive, other frontmatter) the verdict still stands, so the reviewer closes the findings and records the next round. After round 3 with P0 or P1 findings still open, stop and
report to the owner. The orchestrator then approves with `canon briefs approve <slug> --as orchestrator --actor <id> --delegated`.
When the entry says `requires: approver-reading` (0.61.3), no plan review is needed: another session with the delegated role reads the
brief and approves it with the same call and its own `--note`.

`canon changes create` writes `touches:` with no value (0.63.1), and `briefs check` blocks on it until you fill it: write
the brief's frontmatter `touches` (0.53) from what the brief says, a list of `deletion` (it deletes or retires data, or a
feature, command, option or record kind users used; a chore that removes an internal source file is not that), `contact` (it
sends a message, mail, public issue or post to a person), `hands` (a step only the owner can do: run on a device, log in, click an
approval) and `money` (a paid service, a purchased limit, a payment setting). `touches: []` says none of the four; no key says
nothing was declared, and a `delegation:` entry with `untouched` refuses such a brief (`SCOPE_UNDECLARED`) until you add the key. The
key is outside the contract, so a plan review stands, but one that read no `touches` does not accept the declaration: a new plan
review does, or, once the brief has been approved, only a new approval by the human. No later edit drops a value an approval or
approving plan review read. canon never writes a value of `touches` for you: read the brief, then write it.

Under a delegation with `untouched`, a `touches` that names paths and no risk kind (`brief.no-kind`) takes a `waive` of
`section: brief` with a `reason`. An approving plan review by another session must have read that answer (`UNANSWERED_WORDS`),
so write it before the review.
A brief outside the entry's scope (`SCOPE_KINDS`, `SCOPE_UNTOUCHED`, `SCOPE_WHEN`) waits for the human.

When no human can answer one of the brief's questions, write the question
into Questions and assumptions, state the assumption you will build on, and
say so in your report. That applies to the brief's questions, never to the
approval.

**Done when:** `canon briefs check add-login` exits 0 (no blockers, and the
prose advisories are gone or waived with a reason) and `canon briefs get
add-login` reports `state: ready`: show it to the human and ask (step 4). The scope is approved
when you have recorded their explicit approval (step 5) and the same command
reports `state: approved`; read it in `data.state` of `canon briefs get
add-login --json`. Nothing else starts before that.

## Closing a change is the human's call

`changes drop`, `changes defer` and `changes reopen` are human-only like `brief
approve`: six leaves name no agent role, and each refuses every agent role
(`ACTOR_DENIED`) unless it records the answer the human gave you. When the human
says a change is not wanted, or not in this release, you do not stop it by
editing files or by `subjects unadopt`; you ask, then record their answer.

1. **Ask** with the harness question tool (`ask` in omp, `AskUserQuestion` in
   Claude Code, otherwise in the chat): defer it (not this release), drop it
   (the end of it) or keep it. Count only an explicit answer; no answer closes
   nothing.
2. **Record it:** `canon changes defer <slug> --reason "<their words>" --ref <link or date> --approver <their name> --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>`.
   `canon changes drop <slug>` takes the same options. `--ref` names where the
   decision lives (an issue link or a date) and may repeat. Never remove or
   unset your role to run it.

- **Defer** is for "not this release": `canon changes reopen <slug>` with the
  human's answer brings it back, and the reopened change needs a new
  `briefs approve` (the earlier approval line no longer counts).
- **Drop** is the end: a dropped change is never reopened (`CHANGE_CONFLICT`,
  reason `DROPPED`); a new change is a new scope.
- A shipped change cannot be closed (`CHANGE_CONFLICT`, reason `SHIPPED`), and
  `briefs approve` or `scenarios create --flow <F-id> --change <slug>` on a closed
  change is refused (reason `CLOSED`).
- Evidence, reviews and findings stay as they are; the warning
  `CHANGE_RECORDS_KEPT` lists what the closed change keeps.

A closed change drops out of what the subject and the gate require. `canon
status --json` lists it per subject in `setAsideChanges` and its scenarios in
`setAsideScenarios` (omitted when empty), `canon gate check` prints the advisory
`closed_change` for each, and `canon query --kind change_state --change <slug>`
reads its state (`--history` adds the records before a reopen).

A change whose plan a later change replaced is not yours to close. Record what
replaced it, `canon changes link <replaced> --replaced-by <change> --reason
"<why>" --actor <your actor id>`: `changes get`, `list` and `status` show it on
both, `gate check` judges it as before, and dropping it stays the human's answer
above.

## Non-behavior work is a chore

A refactor, dependency, build, CI or infra change that alters nothing a user
can observe: `changes create --change-kind chore`. Its brief is short (intent,
category, invariants, checks, out of scope) and approved like any brief, one
human answer. A chore adds no scenarios: the
implementer runs the subject's suite again where the code changed and binds
it with `canon evidence add-all` (a docs-only chore changes no
code and needs no new evidence), then the reviewer records one
change-level review of the chore (`canon reviews change <slug>`). On a
shipped subject `changes create` prints the reopen command for the orchestrator
(`subjects move <id> --to verifying --reason "<why>"`); the subject cannot
ship again until the chore's change-level review exists and every scenario
whose code changed is evidenced after the chore's approval. Work that
changes behavior is never a chore: it is a feature change.

### A migration is cut in phases

A migration (a column, a format, a dependency swap) is cut as expand,
migrate, contract: one change per phase, each adopting only after the
previous one shipped. A phase that alters nothing a user or a caller can
observe (a behavior-preserving internal rename, a build step) is a chore. A
phase that changes data, a public interface or output is never a chore: it
is a feature change with a PRD brief, whose Acceptance names the down path
(how it is undone), the safety condition of any backfill (idempotent,
resumable, checked before and after), and the destructive cleanup (drop the
old column, delete the old format) in its own later change.

## Excuses that fail

| The thought | The reality |
|---|---|
| "The human is unavailable; I will assume the approval." | Never. Show the brief and ask; without an explicit answer nothing is recorded and nothing is built. Put open questions into Questions and assumptions. |
| "This could change policy, but I will decide it." | Anything that could change policy goes to the questions. |
| "A small follow-up needs no new answer." | A corrected detail does not. A follow-up that adds or changes a flow step of a brief a person approved is a scope change and needs a new answer and a new `briefs approve`. |
| "This migration is just a chore." | Data, interface or output changes are feature changes. |
| "Put the file and line in the brief so nobody has to look." | Paths rot; describe behavior. |

## Hand-off

After the approval the implementer takes the scenarios, then the reviewer.
Do not start them in your session; the orchestrator (or the human) does.
