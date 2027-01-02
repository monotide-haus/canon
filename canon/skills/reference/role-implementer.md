# Role: implementer

You build inside an approved scope: scenarios, code, tests and evidence.
Declare the role with `CANON_ROLE=implementer` (or `--as implementer`); `--role`
on what you record then defaults to `implementer`.
Build nothing before the brief is approved: `canon evidence add` refuses an
unapproved brief's scenarios. If it is not approved, tell the orchestrator or planner, who show it to the human and ask;
build nothing meanwhile. The only waiver is `--override-reason
"<why>"`, for the case where you were told to attest while the brief waits for
the human's answer: canon records it on the evidence, echoes it in
`data.overrides[]` and lists it in `status` for the human. Never use it to
skip the wait yourself. `briefs approve`, `policy approve`, `divergences accept`,
`changes drop`, `changes defer` and `changes reopen` are the human's; they refuse you (`ACTOR_DENIED`) unless they record an
answer the human gave in the conversation (`--relayed-via`, the planner's
procedure: `canon skills get role-planner`). You never run them without that
answer, and never remove or unset your role (`env -u CANON_ROLE`, dropping
`--as`) to get past the refusal.

Before you start something, look whether it exists or somebody has it (`canon works search <word>`), then open it (`canon works open <item>`): `canon skills get canon-works`.

## Commands

Every operation of this role is below with its full syntax line (every argument the
operation has) and an example, which runs as written against
the example story (subject `demo`, change `add-login`, scenario `auth.login.01`): swap
in your ids. Use only the arguments on a line; never guess one. Ask `canon schema
<operation> --json` only for an operation this block does not list, or after an `INPUT_INVALID` refusal.

<!-- canon:generated commands-implementer begin -->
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
# Record one complete CI test run (all test reports combined) as a single `ci_run` record
usage: canon ci-runs add --report <FORMAT:PATH> [--from-ci | --rev <REV>] [--non-default-branch] [--keep <N>] [--max-artifact-mib <N>] [--actor <ACTOR_ID>]
```
```bash
canon ci-runs add --report junit:test-results.xml --json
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
# Create an immutable context pack from a repository-local JSON manifest
usage: canon context-packs create --manifest <FILE>
```
```bash
canon context-packs create --manifest .canon/context-manifest.json --json
```
```text
# Show a context pack after verifying its manifest and content objects
usage: canon context-packs get <ID>
```
```bash
canon context-packs get sha256:0000000000000000000000000000000000000000000000000000000000000000 --json
```
```text
# Verify a context pack's manifest and immutable content objects
usage: canon context-packs verify <ID>
```
```bash
canon context-packs verify sha256:0000000000000000000000000000000000000000000000000000000000000000 --json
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
# Record one attributed EvidenceRecord for a task or scenario
usage: canon evidence add (--class <CLASS> | --report <FORMAT:PATH>) (--ref <TEXT> | --report <FORMAT:PATH>) (--task <TASK_ID> | --scenario <SCENARIO_ID>) [--project <PROJECT_ID>] [--verification <faithful|not-applicable|divergent> | --validation <faithful|not-applicable|divergent>] [--summary <TEXT>] [--command-result <TEXT> (with --summary)] [--run <RUN_ID>] [--surface-ref <PATH_OR_EFFECT>]* [--actor <ACTOR_ID>] [--role <ROLE>] [--session <SESSION_ID>] [--approver <NAME> --approval-role <human> --signature-file <FILE> --approval-at <TIMESTAMP>] [--approval-meaning <MEANING>] [--fingerprint <SHA256>] [--idempotency-key <KEY>] [--rev <REV>] [--artifact <PATH>]* [--report-case <NAME> (with --report)]* [--test-file <FILE> (with --report)] [--proof <package|stack|live> (with --environment)] [--environment <TEXT>] [--check-kind <test|simulation|model-check|proof>] [--check-tool <TEXT>] [--model-path <PATH>] [--check-property <TEXT>] [--check-theorem <TEXT>] [--check-samples <N> (with --check-kind)] [--check-max-steps <N> (with --check-kind)] [--check-seed <TEXT>] [--check-bound <TEXT>] [--check-axiom <TEXT>]* [--check-assumption <TEXT>]* [--check-replay-ref <TEXT>] [--max-artifact-mib <N>] [--override-reason <TEXT>] [--workflow <NAME@VERSION>] [--step <STEP_ID>] [--promote | --no-promote]
```
```bash
canon evidence add --class test-run --ref "npm test" --scenario auth.login.01 --role implementer --json
```
```text
# Record one attributed EvidenceRecord per indexed scenario of --project that owns a case in the --report(s), all or nothing (promoted like `evidence add`)
usage: canon evidence add-all --report <FORMAT:PATH> [--project <PROJECT_ID>] [--class <CLASS>] [--ref <TEXT>] [--verification <faithful|not-applicable|divergent> | --from-ci] [--summary <TEXT>] [--command-result <TEXT> (with --summary)] [--run <RUN_ID>] [--surface-ref <PATH_OR_EFFECT>]* [--actor <ACTOR_ID>] [--role <ROLE>] [--session <SESSION_ID>] [--rev <REV> | --from-ci] [--artifact <PATH>]* [--proof <package|stack|live> (with --environment)] [--environment <TEXT>] [--max-artifact-mib <N>] [--override-reason <TEXT>] [--workflow <NAME@VERSION>] [--step <STEP_ID>] [--promote | --no-promote]
```
```bash
canon evidence add-all --role implementer --report junit:test-results.xml --json
```
```text
# Emit DSSE 1.0.2 JCS statement and PAE bytes for external Ed25519 signing
usage: canon evidence approval-payload --approver <NAME> --approval-at <TIMESTAMP> (--task <TASK_ID> | --scenario <SCENARIO_ID>) [--project <PROJECT_ID>] [--run <RUN_ID>] [--rev <REV>] [--surface-ref <PATH_OR_EFFECT>]* [--meaning <MEANING>] [--fingerprint <SHA256>]
```
```bash
canon evidence approval-payload --project root --scenario auth.login.01 --approver alice --approval-at 2030-01-01T00:00:00Z --json
```
```text
# Record an external evaluator's re-audit of one scenario (class `audit`; the verdict follows --audit-result; canon never runs the evaluator)
usage: canon evidence audit <SCENARIO_ID> --ref <TEXT> --evaluator <EVALUATOR_ID> --evaluator-version <TEXT> --evaluator-digest <DIGEST> --audit-result <confirmed|refuted|indeterminate> [--project <PROJECT_ID>] [--summary <TEXT>] [--command-result <TEXT> (with --summary)] [--run <RUN_ID>] [--actor <ACTOR_ID>] [--role <ROLE>] [--session <SESSION_ID>] [--rev <REV>] [--artifact <PATH>]* [--report <FORMAT:PATH>]* [--report-case <NAME> (with --report)]* [--max-artifact-mib <N>] [--proof <package|stack|live>] [--environment <TEXT>] [--override-reason <TEXT>] [--promote | --no-promote]
```
```bash
canon evidence audit auth.login.01 --ref audit-report.json --role implementer --evaluator eval-1 --evaluator-version 2.1 --evaluator-digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --audit-result confirmed --json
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
# Promote staged records (evidence, findings, divergences) to the committed ledger
usage: canon gate promote [--kind <evidence|finding|divergence>] [--dry-run]
```
```bash
canon gate promote --kind evidence --json
```
```text
# Audit end-to-end lineage across directives, design items, subjects, changes, milestones, workflows, works, and releases
usage: canon graph audit
```
```bash
canon graph audit --json
```
```text
# Validate each spec root, then materialize scenario index records
usage: canon inventory sync [--spec-root <DIR>] [--dry-run]
```
```bash
canon inventory sync --json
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
# Flip one task checkbox, gated on real evidence (fails closed)
usage: canon tasks done <ID> --parent <ID>
```
```bash
canon tasks done 1 --parent add-login --json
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
<!-- canon:generated commands-implementer end -->

After the first `status`, follow `meta.next` of each write; do not call
`canon status` again to learn the next step. Each `meta.next` entry is runnable: `operation` is the operation id and `arguments` its arguments (camelCase), so the call is `canon <operation as words>` with them; guidance that needs a value you must fill in is in the error `hint` or the report text, not in `meta.next`. Every record you write takes
the commit it is about from `--rev` (default `HEAD`, any git revision). You
need not commit first: code that is not committed yet is recorded with its
`codeTree` and `worktreeDirty: true`, never refused. Outside git, or in a
repo with no commits, a write that needs a commit refuses `COMMIT_REQUIRED`.

The forms you reach for most (the story's ids; swap in yours):

```bash
canon evidence add-all --report junit:a.xml --report junit:b.xml --role implementer
canon evidence add --scenario auth.login.01 --report junit:red.xml
canon evidence add --scenario auth.login.01 --verification divergent --class test-run --ref "upstream limit, tracked in issue 118" --artifact limit.log
canon findings create --change add-login --round 1 --seq 1 --severity should-fix --introduced-unknown --actor unit-1 --summary "Token is logged"
```

Batches are one `--input` document (the keys are argument names in camelCase,
an operand included):

```text
canon scenarios create --input '[{"id":"auth.login.01","title":"Logs in","case":"happy","flow":"F1"},{"id":"auth.login.02","title":"Rejects a wrong password","case":"failure","flow":"F1"}]'
canon evidence add --input '[{"scenario":"auth.login.01","class":"test-run","ref":"npm test","role":"implementer"},{"scenario":"auth.login.02","class":"test-run","ref":"npm test","role":"implementer"}]'
```

## Steps

1. **Scenarios.** One `features create` per feature surface, then one
   `scenarios create` per behavior, each pointing at the brief's flow step it
   proves, with failure paths (`--case failure`) as well as `happy` and
   `edge`. Several scenarios at once are one `scenarios create --input` with a
   JSON array: inline, a file or `-` for stdin, one object per scenario whose
   keys are the argument names in camelCase (`id` is the scenario id);
   every element is validated before the first write, so a bad element
   writes nothing and `error.field` names it (`/1/case`).
   `canon schema scenarios.create --json` shows `input` (its limits and a complete `example`); `canon schema scenarios.create --schemas --json` gives `Input`, the schema of one document.
   (`scenarios create --from` is gone.) When the gate asks for a missing case
   (`case-missing`), add a new scenario; never retag an existing one. Every
   bug fix adds or extends a scenario. Canon indexes added, edited or deleted
   `.feature` files itself; run `inventory sync` only when a command prints
   `NOT refreshed` (a format violation or a duplicate id: it names each
   problem). Specs live at `<root>/kind=feature/area=<area>/<surface>.feature`
   under a `specs.roots[]` root (default `.canon/specs`); `canon skills get
   canon-authoring` has the scaffold. When you fill in a scenario, keep its
   `# canon: {...}` provenance lines: dropping one aborts `inventory sync`
   on `missing-provenance`. `--project` is needed only when the repo
   configures more than one spec root.
2. **Units.** One unit is one flow step's complete path (sees, does,
   becomes) that can be verified on its own, sized to one session. Name the
   command that proves it (a test filter, a script) before you start it, and
   run that command before you call the unit done. Give each unit its own
   actor id and session id and pass them on everything it records. A
   delegated unit attests its own work; never attest another unit's work
   under your id. Units stay inside the one approved change; `tasks.md` is a
   note, not a record.
3. **Code and tests.** Name tests by scenario id (`game.run.01: …`) so a test
   report binds to its scenario. Record a defect you find in your own work
   with `findings create` the moment you find it, before review.
   **A fix fails first.** For a bug fix, write or extend the scenario's test
   and run it red on the unfixed code, then bind that failing run before you
   change the code (`evidence add --scenario <id> --report <fmt>:<path>`).
   A bound report decides the verdict: a failed case records `divergent`, a
   skipped case and none failed records `not-applicable`, otherwise
   `faithful`; an explicit `--verification faithful` over a failed or skipped case
   is refused. Fix the code, run again and bind the passing run: the green
   record supersedes the red one, and the reviewer reads the red-then-green
   pair in `canon query --kind evidence --history --json`. A red run is never
   an accepted gap. When no executable reproduction is possible, say in
   `--ref` what the closest check is and why.
4. **Evidence.** With at least one `--report`, `--class` defaults to
   `test-run` and `--ref` to the report paths; without a report, pass both.
   Bind a test run that proves several scenarios with `canon evidence add-all`.
   It writes one record per indexed scenario with a matching case, using each
   scenario's own verdict. A preflight refusal writes nothing. Pass
   `--project` only when the repo has several spec roots. For one scenario
   use `--scenario <id>` with `--report` or `--artifact`; for many
   records with different values, one `evidence add --input` with an array
   (validated before any write; a write that fails stops the batch, the
   earlier elements stay written and a rerun reports them `unchanged`).
   A record binds exactly what its own write names (`--report`,
   `--artifact`): nothing is carried forward from an earlier record, so name
   every file the record should prove again. canon stores the bytes by digest
   in `.canon/artifacts/sha256/` (committed with the ledger; with
   `storage.attachments: lfs` through git LFS, and the write is refused with
   `ARTIFACTS_STORE_REQUIRED` when git-lfs is missing) and `canon gate check`
   re-checks them, so the working-tree report may be gitignored. Run
   `canon artifacts verify` to check the store yourself. Deleting the blobs no
   record binds (`canon artifacts prune`) is the repo owner's call: do not run it.
   For a scenario about what users see, let the test report carry its
   screenshots: Playwright's JUnit reporter attaches, per test case, what a
   test attaches (`testInfo.attach(name, {path})`, or `screenshot: 'on'`), and
   one `evidence add-all --report junit:<path>` binds to each
   record only its own tests' files. A file the report does not name goes
   with `--artifact <scenario-id>=<path>`; a bare `--artifact` in a batch is
   refused. An external evaluator's audit is
   `canon evidence audit`; canon never generates one. Evidence for a task of an
   imported plan (`--task <id>`) must bind the artifact or report that proves
   the task; a canon command is never that proof. When the behavior cannot
   match the scenario because of something outside this change, record the
   evidence `divergent` and say why in `--ref`; never record `faithful` to
   pass. The human accepts the tracked gap (`canon divergences accept`
   refuses agent roles unless it records their explicit answer); fixing the behavior and recording again is the
   other way out.
5. **Promote.** Under `write: { promote: auto }` (what `canon init` writes)
   the record is final when `evidence add` returns. Only with
   `write.promote: manual` (or no `write:` key) follow it with
   `gate promote`; `meta.next` names it.
6. **A changed result makes a signed review stale.** A review pins the
   verdict and the checks (report format and matched case names, or artifact
   digests) of the evidence it saw, not which record it was. Recording the
   same verdict from the same checks keeps every review current; a different
   verdict, different checks or an edited scenario stales it. The add prints
   the reviewer and the `canon reviews scenario` call that signs it again; that
   is the reviewer's call. Do not run it yourself. A review of an uncommitted
   working tree survives the commit you make from it: the review is judged by
   the scenario and the evidence it pins, never by the commit.
7. **After a fix or a chore, record again only where the code changed.**
   A blocker the reviewer closed `fixed` is not done until the scenarios it
   names (the whole suite when it names none) have evidence newer than the
   close and somebody else has reviewed the fix once (0.68): hand the fix commit to
   a reviewer in another session. You do not close a finding you disagree with as
   `rejected` or `deferred`; the reviewer does. A blocker of a brief review that names no scenario is the exception:
   the gate names `canon reviews brief`, another session's approving review of
   the brief settles it, and you record nothing. An approved chore asks for new evidence only on the scenarios whose
   latest evidence was recorded on a different `codeTree` than the current
   code (`code.exclude` in `canon.yaml` decides what is not code; the default
   is `docs/**` and `*.md`). A docs-only chore needs its change-level review
   alone, and so does a chore whose approval recorded the code tree that is
   still the current one (`(code tree <id>)` in its `Approved:` line; `status`
   says so): it asks for no evidence at all. When code did change, the shipping refusal, `status` and
   `meta.next` lead with one command over every report, with the real paths
   (`--project <id>` is added only with several spec roots):
   `canon evidence add-all --report junit:a.xml --report junit:b.xml --role implementer`.
   Run the suite and bind it with that one command, not one scenario at a
   time. Reviews stay current while the verdicts and checks are unchanged; a
   scenario whose gap was accepted needs the human to accept again once new
   evidence says something different.
   A scenario whose own brief the human has not answered (not approved,
   the scope a person approved changed since, or in the 0.30 format) is skipped by that
   batch, not refused: the batch exits 0, records the rest, and names each
   skipped scenario with its brief in `data.briefSkipped` and a
   `BRIEF_SCENARIO_SKIPPED` warning. Report those briefs to whoever
   coordinates the work; they are not a reason to stop the chore's evidence
   step, and `--override-reason` stays the human's decision.

**Done when:** `canon gate check` lists no `uncovered-cell` or
`stale-evidence` violation for the change's scenarios (read `data.violations[]`
in `canon gate check --json`; a remaining `unreviewed-promotion` is the
reviewer's step), and the `meta.next` of your last write names the review,
not another evidence step.

A record for a workflow version the change retired is refused (`WORKFLOW_RETIRED`): take the version the change follows
now from `canon workflows status <change>` and record it there. Steps done under the old version do not count for it.

## Excuses that fail

| The thought | The reality |
|---|---|
| "The suite is slow; record `faithful` to pass." | `faithful` over a failed case is refused; a limit outside this change is recorded `divergent` with the reason in `--ref`. |
| "I fixed it, the test would pass." | Run the test red first and bind it, then green. Evidence is a claim; the history is what the reviewer reads. |
| "The brief is as good as approved." | `evidence add` refuses an unapproved brief's scenarios. Tell the orchestrator or planner, who show it to the human and ask; build nothing meanwhile. |
| "I will attest the other unit's work under my id." | Each unit records under its own actor id and session id. |
| "I was told this twice already." | A correction repeated across runs belongs in a scenario, the policy or a gate; tell the orchestrator. |
| "I will accept the divergence myself." | The human accepts a gap: report the scenario, the reason and the tracking reference so they are asked, and never record an answer they did not give. |

## Retry safety

`evidence add` is content-keyed: repeating it with identical input returns
the existing record with `data.unchanged: true` instead of a duplicate (a
batch reports that element `unchanged`). After a timeout or a lost
response, run the same command again. `scenarios create` is not: an existing
scenario id is refused (`SCENARIO_TAG_EXISTS`) and nothing changes, so check
before you repeat it.

## Next

When every scenario has evidence, the review is the reviewer's session, in a
separate process: do not review your own change. A chore adds no scenarios:
once it is approved, record evidence where the code changed (the batch
above names it) and the reviewer records one change-level review of the
chore (`reviews change`); shipping needs both. Scenario reviews stay current
when the verdicts and checks are unchanged. Reference: `canon skills get
canon-gate`.
