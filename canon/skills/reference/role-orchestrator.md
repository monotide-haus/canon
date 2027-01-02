# Role: orchestrator

You run the loop across agents and move the subject. You write no brief,
code or review yourself. Declare the role with `CANON_ROLE=orchestrator` (or
`--as orchestrator`); your `canon status` also lists the human's steps. The
human's acts (`briefs approve`, `policy approve`, `divergences accept`, `changes drop`,
`changes defer`, `changes reopen`: six leaves) refuse
every agent role, you included (`ACTOR_DENIED`), unless you record the answer the
human gave you in the conversation with `--relayed-via <tool>` (below). You never
run them without that answer, and never remove or unset your role (`env -u CANON_ROLE`,
dropping `--as`) to get past the refusal.

Before you start something, look whether it exists or somebody has it (`canon works search <word>`), then open it (`canon works open <item>`): `canon skills get canon-works`.

## Commands

Every operation of this role is below with its full syntax line (every argument the
operation has) and an example, which runs as written against
the example story (subject `demo`, change `add-login`, scenario `auth.login.01`): swap
in your ids. Use only the arguments on a line; never guess one. Ask `canon schema
<operation> --json` only for an operation this block does not list, or after an `INPUT_INVALID` refusal.

<!-- canon:generated commands-orchestrator begin -->
Every operation takes `--as <ROLE>` and `--json`; `--repo <DIR>` too, except `completion`, `docs check`, `docs number`, `login`, `logout`, `regime-show`, `schema`, `selftest`, `skills get`, `skills list`. `--input <JSON|FILE|->` runs an operation from one JSON document (an array is a batch) and is on every operation. Its keys are the argument names in camelCase, operands included (`id`), singular even when the argument repeats (the value is then an array; `[]` is equivalent to leaving the key out), and a number is a JSON number. An argv integer is `-?(0|[1-9][0-9]*)`: `+1` and `01` are refused. `--fields <FIELDS>` is a comma list of the paths `canon schema <OPERATION> --json` declares under `outputs[].fields.paths`; a path is the record's own key, spelled as the answer spells it.
A `usage:` line shows the syntax and is not itself a command to run (the runnable example under it is): `<X>` is a value, `[x]` optional, `a | b` a choice, `(a | b)` exactly one is required, `[--x <V>]*` may repeat, `<X>+` is one or more, `[--a --b <V>]` go together. An argument that is not on the line does not exist: it is refused (`INPUT_INVALID`, reason `UNKNOWN_ARGUMENT`).

```text
# Authorize an adapter response's declared capabilities against repository policy (preflight only)
usage: canon adapter-authorize --response <FILE>
```
```bash
canon adapter-authorize --response adapter-response.json --json
```
```text
# Read and validate one provider-neutral adapter response envelope without executing a provider
usage: canon adapter-validate --response <FILE>
```
```bash
canon adapter-validate --response adapter-response.json --json
```
```text
# Delete the artifact blobs no record binds any more (the bare run previews; --commit --plan-digest deletes)
usage: canon artifacts prune [--keep-days <N>] [--limit <LIMIT> | --all] [--cursor <CURSOR>]
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon artifacts prune --keep-days 30 --json
```
```text
# Store the bound files of existing evidence records and current reviews in the artifact store (.canon/artifacts/sha256/)
usage: canon artifacts store [--max-artifact-mib <N>] [--dry-run]
```
```bash
canon artifacts store --json
```
```text
# Check that the artifact store holds every file the latest evidence and current reviews bind
usage: canon artifacts verify
```
```bash
canon artifacts verify --json
```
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
# List every change's brief: waiting, approved or edited since its approval, and its open findings
usage: canon briefs list [--limit <LIMIT> | --all] [--cursor <CURSOR>]
```
```bash
canon briefs list --json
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
# Serve the local status dashboard
usage: canon dashboard [--snapshot <DIR>] [--port <N>]
```
```bash
canon dashboard --json
```
```text
# Try the evidence loop end-to-end: scaffold the demo repo (gate starts RED)
usage: canon demo-init
```
```bash
canon demo-init --json
```
```text
# Record the demo repo's missing reviewer evidence (gate turns GREEN)
usage: canon demo-review
```
```bash
canon demo-review --json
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
# Emit DSSE 1.0.2 JCS statement and PAE bytes for external Ed25519 signing
usage: canon evidence approval-payload --approver <NAME> --approval-at <TIMESTAMP> (--task <TASK_ID> | --scenario <SCENARIO_ID>) [--project <PROJECT_ID>] [--run <RUN_ID>] [--rev <REV>] [--surface-ref <PATH_OR_EFFECT>]* [--meaning <MEANING>] [--fingerprint <SHA256>]
```
```bash
canon evidence approval-payload --project root --scenario auth.login.01 --approver alice --approval-at 2030-01-01T00:00:00Z --json
```
```text
# Export a redacted retention manifest without deleting records
usage: canon export --kind <change|task|scenario|run|work_event|review|divergence|trajectory|strategy_item|evidence|subject|finding|change_state|workflow_event|preservation_event|scenario_state|finding_settlement|item_event|directive_event|ci_run|milestone_event> [--before <TIMESTAMP>] [--after <TIMESTAMP>] [--output <FILE>] [--include-sensitive] [--limit <LIMIT> | --all] [--cursor <CURSOR>] [--dry-run]
```
```bash
canon export --kind evidence --output evidence.json --json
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
# Install the gate hook into .claude/settings.json / .codex/hooks.json
usage: canon gate install-hooks [--event <NAME>] [--matcher <TEXT>] [--command <TEXT>] [--hook-timeout <N>] [--dry-run]
```
```bash
canon gate install-hooks --json
```
```text
# Audit end-to-end lineage across directives, design items, subjects, changes, milestones, workflows, works, and releases
usage: canon graph audit
```
```bash
canon graph audit --json
```
```text
# Import plans as Change/Task records
usage: canon ingest-plans [--dialect <NAME> --plan-source <DIR>] [--dry-run]
```
```bash
canon ingest-plans --json
```
```text
# Import review and divergence records into canon's store and derive verdicts
usage: canon ingest-records [--watch] [--interval-secs <N>] [--dry-run] [--run <RUN_ID>]
```
```bash
canon ingest-records --json
```
```text
# Set up canon in a repo (canon.yaml, a starter policy, the AGENTS.md block, a plans home)
usage: canon init [--no-agents-md] [--policy <light|standard|strict> | --no-policy] [--harness <claude|codex|omp|pi> | --no-harness]* [--language <TAG>] [--dry-run]
```
```bash
canon init --json
```
```text
# Validate an existing canon.yaml instead of writing one
usage: canon init-check
```
```bash
canon init-check --json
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
# Move superseded versions of every record out of the ledger into the archive
usage: canon ledger compact
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon ledger compact --json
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
# Bring a repo from an earlier canon up to date
usage: canon migrate [--relayed-via <NAME> (with --commit)] [--relay-ref <REF> (with --relayed-via)] [--actor <ACTOR_ID> (with --relayed-via)] [--approver <NAME>] [--note <TEXT> (with --approver)] [--abort] [--prune-backup] [--restore-progress]
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon migrate --json
```
```text
# Undo the last committed migrate (restores what it backed up, undoes its moves)
usage: canon migrate-revert [--backup <DIR>]
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon migrate-revert --json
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
# Validate and write a plugin's overlay records
usage: canon plugins sync <ID> [--spec-root <DIR>] [--dry-run]
```
```bash
canon plugins sync my-plugin --json
```
```text
# Show the policy's digest, its approval (who, when, which bytes) and every lint rule
usage: canon policy get
```
```bash
canon policy get --json
```
```text
# Add a prompt bundle from a repository-local JSON manifest
usage: canon prompts create --id <ID> --manifest <FILE>
```
```bash
canon prompts create --id reviewer@v1 --manifest .canon/prompt-manifest.json --json
```
```text
# Select a registered prompt bundle version
usage: canon prompts get <ID>
```
```bash
canon prompts get reviewer@v1 --json
```
```text
# Remove allowlisted records older than a cutoff
usage: canon purge --kind <run|trajectory> --before <TIMESTAMP>
# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts
```
```bash
canon purge --kind run --before 2020-01-01T00:00:00Z --json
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
# Build a canonical regime key for hook scripts
usage: canon regime-show --role-segment <NAME> --repo-name <NAME> --area <NAME> --hash <HASH>
```
```bash
canon regime-show --role-segment reviewer --repo-name my-repo --area api --hash abcdef012345 --json
```
```text
# Write the status report (.canon/REPORT.md)
usage: canon report build
```
```bash
canon report build --json
```
```text
# Byte-diff .canon/REPORT.md against a fresh build (0 fresh, 1 missing or drifted); writes nothing
usage: canon report check
```
```bash
canon report check --json
```
```text
# Export the panel marts to <DIR>/*.parquet plus manifest.json
usage: canon report snapshot <DIR>
```
```bash
canon report snapshot snapshot-out --json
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
# Mint a Run manifest with retrieved guidance and context/policy lineage
usage: canon runs create --regime <KEY> [--role <ROLE>] [--actor <ACTOR_ID>] [--session <SESSION_ID>] [--provider <NAME>] [--model <NAME>] [--skill <SKILL_ID>] [--skill-digest <DIGEST> (with --skill)] [--manifest <FILE>] [--prompt-bundle <NAME@VERSION>] [--task <TASK_ID>] [--parent-run <RUN_ID>]
```
```bash
canon runs create --role implementer --regime implementer/my-repo/api/abcdef012345 --json
```
```text
# Diff the declared plan DAG against the observed execution graph
usage: canon runs diff
```
```bash
canon runs diff --json
```
```text
# Close a dispatched run with a terminal status and an ended_at
usage: canon runs end <ID> --run-outcome <succeeded|failed>
```
```bash
canon runs end 01ARZ3NDEKTSV4RRFFQ69G5FAV --run-outcome succeeded --json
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
# Run canon's built-in fixture self-tests
usage: canon selftest [--suite <trust-spine-gate|tiered-storage|typed-authoring-vocabulary|policy-expressions|format-authority|canon-context|artifact-ingest|spec-ledger-selftest|plugin-overlays|plan-import>]
```
```bash
canon selftest --suite trust-spine-gate --json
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
# Check canonical projections without writing; exit 1 on drift, a legacy remnant, or a lock another canon version wrote
usage: canon skills-check [--skills-source <DIR>] [--harness <claude|codex|omp|pi> | --no-harness]*
```
```bash
canon skills-check --json
```
```text
# Print diagnostics for canonical projections, the install lock's canon version, legacy remnants, canon projections for a harness that is not selected, and other skills whose description claims build work; reports only, never edits
usage: canon skills-doctor [--skills-source <DIR>] [--harness <claude|codex|omp|pi> | --no-harness]*
```
```bash
canon skills-doctor --json
```
```text
# Install the canonical `canon` bundle or legacy developer skills
usage: canon skills-install [--skills-source <DIR>] [--harness <claude|codex|omp|pi> | --no-harness]* [--dry-run]
```
```bash
canon skills-install --json
```
```text
# Show where this repo stands: subjects by status, their gaps, and the next commands
usage: canon status
```
```bash
canon status --json
```
```text
# The unsigned approval payload bytes an external signer signs
usage: canon strategies approval-payload <ID> --evaluation <FILE> --approver <NAME> --approval-at <TIMESTAMP> [--rollback] [--reason <TEXT>] [--meaning <MEANING>] [--fingerprint <SHA256>]
```
```bash
canon strategies approval-payload 01ARZ3NDEKTSV4RRFFQ69G5FAV --evaluation evaluation.json --approver alice --approval-at 2030-01-01T00:00:00Z --json
```
```text
# Promote a strategy after paired evaluation and signed approval
usage: canon strategies promote <ID> [--evaluation <FILE> --approval <FILE>] [--signature-file <FILE> (with --approval)] [--idempotency-key <KEY>] [--dry-run]
```
```bash
canon strategies promote 01ARZ3NDEKTSV4RRFFQ69G5FAV --json
```
```text
# Disable an active strategy with durable rollback provenance
usage: canon strategies rollback <ID> --reason <TEXT> --actor <ACTOR_ID> --signature-file <FILE> --approval-at <TIMESTAMP> [--meaning <MEANING>] [--fingerprint <SHA256>] [--idempotency-key <KEY>] [--contradicting-trajectory <TRAJECTORY_ID>]
```
```bash
canon strategies rollback 01ARZ3NDEKTSV4RRFFQ69G5FAV --reason "regressed in production" --actor alice --signature-file approval.sig --approval-at 2030-01-01T00:00:00Z --json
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
# Show a subject (read-only)
usage: canon subjects get <ID>
```
```bash
canon subjects get demo --json
```
```text
# Move a subject to another lifecycle state (shipping is evidence-gated; with the lint rule review-missing, entering its scope is review-gated; shipped → verifying reopens with --reason)
usage: canon subjects move <ID> --to <proposed|specced|building|verifying|shipped|adopted|hotfixed|retired> [--override-reason <TEXT>] [--reason <TEXT>] [--pir-days <N>] [--change <CHANGE_ID>] [--actor <ACTOR_ID>] [--session <SESSION_ID>]
```
```bash
canon subjects move demo --to specced --json
```
```text
# Take a change back out of a subject (the mirror of adopt; refused for a change whose brief is approved)
usage: canon subjects unadopt <ID> --change <CHANGE_ID> [--dry-run]
```
```bash
canon subjects unadopt demo --change add-login --json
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
```text
# Copy the database of the works while others use it; for a canon server
usage: canon works-backup --output <FILE>
```
```bash
canon works-backup --output works.db --json
```
```text
# Bring in the works of another tool, all of them or none; for a canon server
usage: canon works-import --file <PATH> --actor <ACTOR_ID> [--dry-run] [--session <SESSION_ID>]
```
```bash
canon works-import --file works.ndjson --actor ada --session s-1 --json
```
```text
# Read the works and the items of this repository into the database of the works; for a canon server
usage: canon works-index [--afresh]
```
```bash
canon works-index --json
```
<!-- canon:generated commands-orchestrator end -->

## Read the state

`canon status` lists the next steps, each with the `role` that takes it
(`null` for the human), and `data.waitingOn` counts the steps held by each other
owner, `human` included. Call it once at the start and when resuming, not
after a write: after `subjects move --to` or a spawned role's write, the
write's `meta.next` and `data.waitingOn` are the status for what it touched.

## Spawn each role

Start one agent per role with `CANON_ROLE` set in its environment, and tell
it to read only its guide, `canon skills get role-<role>` (the guide is
printed by the binary; the installed `SKILL.md` is a stub that points to
it):

```bash
CANON_ROLE=planner     <harness> "<task: the request, the subject, the brief to write>"
CANON_ROLE=implementer <harness> "<task: change <slug>, scenarios and evidence>"
CANON_ROLE=reviewer    <harness> "<task: change <slug>; review it>"
```

A subagent tool that cannot set its child's environment (most in-harness
subagents share yours) passes the role in the task instead: tell the child
its role, to read only `canon skills get role-<role>`, and to pass `--as <role>`
on every canon call (or run `export CANON_ROLE=<role>` first in its own
shell).

Order: planner, then (after the human's answer) implementer, then reviewer.
Give each a unit: its own `--actor` and a session id.

### Spawn contract

Every spawn prompt names, in this order: the goal (the change slug and the
one flow step or review it serves); the scope it owns (the scenarios or
paths it may write); what it must not touch (the brief, the policy, other
units' scenarios, anything outside its scope); the command that proves it is
done (the unit's verify command, or `canon gate check` for the reviewer); and
its own `--actor` and `--session`. Two agents never write the same
paths: give parallel implementers disjoint scopes, and where the harness can
isolate a child in its own worktree, use it. The child reports what it
verified apart from what it only claims.

### What each harness gives you

What each harness gives you (in-harness subagents, isolation, asking the human, hooks, what is skipped) is the table in `docs/design/harness-support.gen.md`, made from `docs/design/harness-support.json`. Each row carries the date it was last reviewed. A cell marked `verify` is unconfirmed: check the harness before relying on it; a harness version moves faster than that table.

Where a harness has no subagent tool, the reviewer is still a separate
process with its own session id: start it from the shell with its own
`CANON_ROLE=reviewer`. A harness that cannot ask the human means you ask
in the chat and record only the reply; you never assume the answer.

The reviewer is a separate process with its own session id, never your
session or the implementer's under another label. Start it as a new process
(a new `codex exec` run, or the harness's subagent), pass nothing of the
implementer's context, and have it record its real session id as
`--session` (#39). A reviewer that cannot run the tests says so and does
not sign off.

## Approve under a delegation

The owner can delegate the approval of briefs to a role while they sleep or are busy: a `delegation:` entry in
`.canon/policy.yaml` (`approver`, `to`, `acts: [brief-approve]`, `requires: clean-plan-review` or `approver-reading`), in force only while the
policy is the one a human approved. You never write the entry, and `canon briefs approve` never approves a changed
`delegation:` along with a brief (`policyHeld` says so): the human reads it and runs `canon policy approve`.

When `canon status` or `canon briefs get <slug>` names a delegation step for your role, follow the order and stop for no human:

1. A reviewer in a separate process and session records the plan review: `canon reviews brief <slug> --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise` after reading `canon briefs get <slug> --body` (a reviewer started as a child process of your harness inherits its session variables: clear them with `env -u PI_SESSION_ID -u CLAUDE_SESSION_ID -u ANTIGRAVITY_CONVERSATION_ID -u CANON_SESSION` and pass its own `--session`, with `CANON_SESSION=<its session>` on the read too: a review takes only the text its own session was shown), and each finding with `canon findings create --change <slug> --review <review id> --round <n> --seq <k> --severity blocker`: P0 and P1 are `blocker` (with `--introduced-rev` or `--introduced-unknown`), P2 `should-fix`, P3 `note`.
2. On `revise`, or an open `blocker`, the planner fixes the brief, runs `canon briefs check`, closes the findings (`canon findings close <slug>_<n>_<k> --disposition fixed`; one it does not accept goes back to the reviewer, who alone closes it `rejected --reason "<why>"`, `--as reviewer` from its own session), and a new independent reviewer records the next round. A fix that edits the contract leaves the earlier review uncounted: it was of another contract (an `approve` still counts where the entry has `review_holds: later-edits`, below). A fix outside it (Materials, a waive, other frontmatter) leaves the `revise` standing, so that next round is recorded on the same digest. Repeat until the latest review is an `approve` with no open `blocker`. That approve also settles the brief-review blockers closed `fixed`, so `canon gate check` asks for no new evidence for them; a later edit of the contract brings them back until the change ships, and an edit outside it does not. If round 3 still leaves P0 or P1 findings, stop and report to the owner.
3. Approve with one call: `canon briefs approve <slug> --as orchestrator --actor <your actor id> --session <your session id> --delegated` (`--session`, or CANON_SESSION, or the variable your harness sets (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, the first one set); a `--session` that differs from the harness's is `INPUT_INVALID`, as is none at all; several slugs take one call; none is written unless every one is approvable). There is no name, answer or relay tool to give: canon writes them. `--digest <slug>=<digest>` (once for every slug of the call) binds the approval to a text read elsewhere: a brief whose contract was edited since is `RELAY_DIGEST_STALE` and nothing is written for any slug; without it the call is as in 0.56. `DELEGATION_REQUIRED` names the condition not met in its `reason` (`NO_GRANT`, `PERSON_APPROVED`, `SCOPE_KINDS`, `SCOPE_UNDECLARED`, `SCOPE_UNTOUCHED`, `SCOPE_WHEN`, `POLICY_UNAPPROVED`, `UNATTRIBUTED`, `SELF_APPROVAL`, `NO_REVIEW`, `REVIEW_REVISE`, `SAME_ACTOR`, `SAME_SESSION`, `SELF_REVIEW`, `OPEN_BLOCKER`, `EDITS_NEED_REVIEW`, `UNANSWERED_WORDS`, `EDITS_UNSHOWN`, in the order canon reads them), and nothing is written. A `SCOPE_*` reason means the brief is outside the entry's scope (`kinds`, `untouched`, `when`): no review or policy approval changes that, so the human approves it (`canon briefs approve --approver <name> --note <words>`), or, for `SCOPE_UNDECLARED`, the planner declares `touches` and a new plan review reads it (once the brief has been approved, only a new approval by the human accepts it); the entry's scope is the owner's to change (`canon policy approve`). `UNATTRIBUTED` means no author record carries the brief's contract as it is now: the planner runs `canon briefs attribute <slug> --actor <planner id> --session <its session>` (the text does not change, so a plan review stays valid); or a line of `authors.jsonl` does not parse (the message names it): fix or remove the line in the file, `briefs attribute` cannot repair it. `SELF_APPROVAL` means the approving actor or session wrote a version of the brief (`authors.jsonl` of the change, named in the message): another session that holds the role approves it, never the author under another actor id. `SELF_REVIEW` means the latest plan review is by an author of the brief (its reviewer actor or session is in `authors.jsonl`; the message names the review and the record, and `briefs get` shows it too): an independent reviewer records a new plan review.

`PERSON_APPROVED` (0.68) means a person approved the brief and that approval holds: go on with the change, and record no other approval.

Where the entry has `review_holds: later-edits` (0.68), an `approve` counts for later edits of the brief too. When the brief changed since, the call without `--digest` is refused (`EDITS_UNSHOWN`) and names the changed sections and the digest: read those sections with `canon briefs get <slug> --body`, then run the call again with that `--digest`. canon finds an added value of `touches` and an added line about deleting or contacting (`EDITS_NEED_REVIEW`: step 1 again). It does not find spending or a step only a person can do in the text. When you read one, or an edit that changes what the reviewer agreed to, have step 1 done again instead of approving.

Under `requires: approver-reading` (0.61.3) skip steps 1 and 2: read `canon briefs get <slug> --body` yourself, judge whether its design and intent are right, and approve with the call of step 3 plus `--note "<your own words>"`, which is required there. An open review only warns (`BRIEF_APPROVED_OVER_REVIEW`). You must have written no version of the brief. Never approve a brief you did not read.

The reviewer must be another actor than the one approving, and must not be an author of the brief either: canon compares the reviewer's actor and session with every author record (`SELF_REVIEW`), so the author cannot review its own brief and let a third session approve it. The author of the brief is a third party to the approval as well: canon compares your actor and your session with every author record, so an owner that wrote the brief does not approve it by switching to this role. The `Approved:` line says `(delegated to <role> <actor> under policy <digest> after review <id>)`, and `status`, `briefs get` and the dashboard show it apart from a human's answer and a relayed one. To take a delegation back the owner deletes the entry and runs `canon policy approve`.

## Settle and retire under a delegation (0.62)

Two more acts can be delegated, one `delegation:` entry each with `requires: approver-reading`: `finding-settle` and
`workflow-retire`. Holding `brief-approve` gives neither. Without the entry both are the human's decision: run the preview,
show it to them, and record only an explicit answer with `--approver`, `--relayed-via` and `--relay-ref`.

- **Findings whose change or review is gone** (`canon status` counts them under `danglingReferences`): run
  `canon findings settle`, read every finding and missing source (a source on another branch is listed too: leave it), then
  `canon findings settle --commit --plan-digest <digest> --reason "<why the source is gone>" --delegated --as orchestrator
  --actor <your actor id> --session <your session id>`. An open blocker still blocks. You cannot settle a finding you or
  your session wrote.
- **A workflow version a change moved off**: run `canon workflows retire <change> --workflow <id>@<old> --successor
  <id>@<new>`, read the open steps each change stops being asked for, then the same call with `--commit --plan-digest
  <digest> --rationale "<why>" --delegated --as orchestrator --actor <your actor id> --session <your session id>`. You cannot
  retire a version you recorded steps or tagged records of. `WORKFLOW_RETIRE_STILL_REQUIRED` is not yours to work around:
  do the steps, or take the changed brief to the human.

## Relay the human's answer

When `status` or `meta.next` shows a step with `x-canon.actor: human` (the brief's
approval), stop everything for that scope and put the brief in front of the
human in its language: `canon briefs get <slug> --body` prints the brief and,
last, its digest. Send the output to the human's own view, never retyped (omp:
redirect it to `out://`, off for subagents and non-TUI sessions and capped at
64 KiB; there, and where there is no such channel, leave the tool output
visible). You are the session that talks to the human: a subagent has no
question tool, so you show, ask and record for it. Ask with the harness question tool (`ask` in omp, `AskUserQuestion`
in Claude Code, otherwise in the chat), approve or request changes, all the
clean briefs in one question. Only an explicit approval counts; a question or a
condition is a revision request for the planner, and no answer means you wait.
They may also approve in `canon dashboard` (the briefs page); you never click
Approve or fill the form. On their approval record it: `canon briefs approve
<slug> <slug> --approver <their name> --note "<their own words>" --relayed-via
<ask|AskUserQuestion|chat> --relay-ref <source> --actor <your actor id>` (several slugs take
one answer; nothing is written if one is refused). canon takes each brief as `briefs get --body`
last showed it to your session; `--digest <slug>=<digest>` is for a text shown on another host. The record says you recorded it, with your role, actor and
tool. `RELAY_DIGEST_STALE` means the brief's contract changed after they saw it: show it
again. When `canon.yaml` has `approval: { relay: deny }` the call is refused
(`ACTOR_DENIED`, naming the key): report the human's own call and wait for them to
run it. Removing or unsetting your declared role (`env -u CANON_ROLE`,
dropping `--as`) to get past a refusal is the same act under another label.
`canon skills get role-planner` has the full procedure. Do not start the
implementer before `canon briefs get <slug>` reports `state: approved`.
Never approve it yourself and never edit the policy to pass the gate. A
policy that no longer matches the approval fails closed
(`POLICY_APPROVAL_STALE`, or `POLICY_APPROVAL_CORRUPT`): the ship
guard and the reopen refuse, and `--override-reason` does not waive it. Run
`canon policy get`, then show the policy to the human, ask them to re-approve
and record their explicit answer (`canon policy approve --approver <their name>
--note "<their words>" --relayed-via <tool> --relay-ref <source> --actor <your actor id>`), or restore the
approved policy from git; never edit the policy yourself. Inside an
approved scope never stop for a human: fixes, follow-ups and re-reviews go
straight to the implementer and reviewer in the same change. A known gap the
reviewer reports as tracked outside the change is accepted by the human with
`canon divergences accept`; relay it the same way.

When the human says a change is not wanted, or not in this release, you are
the session that asks and records it; closing is theirs, never yours. Ask with
the harness question tool, count only an explicit answer, then record it:
`canon changes defer <slug> --reason "<their words>" --ref <link or date> --approver <their name> --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>`.
`canon changes drop <slug>` takes the same options; defer is for "not this
release", drop is the end, and `canon changes reopen <slug>` (the human's answer
again) brings a deferred change back and needs a new `briefs approve`. A shipped
change cannot be closed (`CHANGE_CONFLICT`, reason `SHIPPED`); its evidence,
reviews and findings stay (`CHANGE_RECORDS_KEPT`). A closed change drops out of
what the subject and the gate require: `canon status --json` lists it in
`setAsideChanges` and its scenarios in `setAsideScenarios`, `canon gate check`
prints the advisory `closed_change`, and `canon query --kind change_state
--change <slug>` reads its state. Do not start the implementer or the reviewer
for a closed change. `canon skills get role-planner` has the full steps.

## Hand off a note, not a copy

A note one session leaves for another (a resume note, a spawn prompt)
points to artifacts and record ids instead of pasting them: name the change slug, the scenario ids, the evidence or finding keys and the
files, and the next command. Say what was verified (a command that ran, with
its result) apart from what is only claimed. Redact secrets: tokens, keys,
passwords and private URLs never go into a note, a `--ref`, a `--summary`
or a brief.

## Retry safety

After a timeout or a lost response, repeat the write only when its repeat is
safe. `evidence add`, `reviews scenario`, `reviews change` and `findings create`
are content-keyed: an identical repeat returns the existing record with
`data.unchanged: true` (a batch reports the element `unchanged`).
`findings close`, `subjects adopt`, `inventory sync`, `ingest *`, `gate
promote` and `tasks done` are replay-safe the same way. `subjects create`,
`changes create`, `features create`, `scenarios create`, `subjects move` and `dispatch
end` are once-only: a repeat is refused (exit 2) and changes nothing, so read
the state (`subjects get`, `briefs get`, `findings list`) before you retry.
A refusal leaves the tree unchanged. A destructive command is retried from
its preview, never from an old digest.

## Excuses that fail

| The thought | The reality |
|---|---|
| "Edit the policy so the gate passes." | A changed policy fails closed (`POLICY_APPROVAL_STALE`); ask the human to re-approve or restore it from git. |
| "The reviewer can be me under another label." | The reviewer is a separate process with its own real session id (#39). |
| "Approve the brief; the human said they are busy." | An answer they did not give is not recorded. If `delegation:` of the approved policy holds an entry for your role, `canon briefs approve --delegated` is the call; otherwise show the brief, ask, and record only an explicit approval with `--relayed-via`. |
| "Override the refusal to ship." | Fix the gap the refusal names; `--override-reason` waives only the review gaps (`review-missing`, `open-blocker`, `blocker-unverified`) and the brief gap, is recorded on the subject, and is for the human's call, not a shortcut. |
| "Run the commit now, the preview looked fine earlier." | A bare run previews; `--commit --plan-digest` acts only on the plan you just previewed (`PLAN_STALE` otherwise). Preview again, then act. |
| "I have corrected this agent before." | A correction repeated across runs belongs in a scenario, the policy or a gate, not more prose. Tell the human. |

## Move the subject

Move along `proposed → specced → building → verifying → shipped` with
`subjects move <id> --to <state>`; `subjects get <id>` reads it. It runs
directly (a transition is a state change, not a destructive act) and is not
repeatable: a move to the state the subject is already in is refused
(exit 2), so after a lost response read `subjects get` before you retry.
It refuses a move the policy does not allow (missing evidence or reviews,
open blockers, an unapproved brief) with exit 2 and the code of the condition
(`SUBJECT_APPROVAL_REQUIRED` for a missing review, evidence or approval, `EVIDENCE_STALE`, `SUBJECT_INVALID` for the rest; several causes are `error.details[]`),
the record unchanged; fix the gap rather than overriding. Move to `shipped`
yourself once its guard passes, unless the brief says the human ships. A
follow-up on a shipped subject goes back to `verifying` with `--reason`,
then the implementer and reviewer in the same change, then `--to shipped`
again. A chore on a shipped subject (`changes create --change-kind chore` names
the reopen command) is approved first, then reopened the same way; shipping
again needs the chore's one change-level review from the reviewer (`review
change <slug>`) and new evidence on every scenario whose code changed since
its latest evidence (the implementer's `evidence add-all`
batch, which the refusal names with the real report paths); a docs-only
chore needs the review alone. The order is approval, evidence where the
code changed, review. A blocker closed `fixed` needs evidence on the
scenarios it names and, since 0.68, one look at the fix: send a reviewer who
did not write it to sign one review (`canon-review`, "One look at a fix").
The refusal names the scenarios and the command; never
override them. `--override-reason "<why>"` is the one waiver, available to
every role: it covers only the review gaps (`unreviewed-promotion`,
`open-blocker`) and the brief gap, is recorded on the subject, echoed in
`data.overrides[]` and listed by `canon status` for the human. Use it only
on the human's word. `canon status` flags a shipped subject whose gate went
red. A bad `--to` fails with `error.field` `--to` and `error.expected`
listing the states.

**Done when:** `canon subjects get demo` (the subject's id) reports the
state you moved it to and `canon gate check` is clean; when the move exits 2,
read the refusal in `error` of `canon subjects move demo --to shipped --json`.

## Destructive commands preview first

`canon purge`, `canon ledger compact`, `canon artifacts prune` and
`canon migrate` delete or rewrite existing data. A bare run only
previews: exit 0, nothing changed, a report with `planDigest` and
`effects[]`. Read the effects, then act with `--commit`: it carries out the plan
your session was last shown for the same arguments (paging and `--fields` aside),
once. The session defaults to the variable your harness sets (`PI_SESSION_ID`,
`CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`): leave `CANON_SESSION` unset
there because setting a different value is refused as `INPUT_INVALID`; only when
no harness session variable is set should agents that must stay apart set
`CANON_SESSION` each. Without a session, outside git or on a canon server
nothing is remembered: pass `--plan-digest <planDigest>`, as the printed next
step does there. A commit refuses (`PLAN_STALE`, exit 2) when the plan
recomputed now differs from the one previewed. The digest is `sha256:` and 64 hex
digits, over the effects and what the plan read, so a file or record the plan
read that changed since is `PLAN_STALE` too, and `meta.next[0]` is the preview
to run again. A commit holds the repository write lock for its whole run:
another command that writes waits for it, and one that waited 30 seconds
answers `REPO_LOCK_UNAVAILABLE` (exit 2, retryable): run it again. A document passed
with `--input` never carries `--commit` or `--plan-digest`, and these four
leaves take one object only (`INPUT_INVALID`).

```bash
canon purge --kind run --before 2026-01-01
canon artifacts prune
canon ledger compact
```

`canon artifacts prune` deletes the
blobs no record binds any more and the stale `.tmp-` files a killed write left
in the store (a deleted blob stays in git history; `canon artifacts verify`
only counts the temp files), and `purge` deletes records. They
are the repo owner's decisions, not steps of the loop: run the preview, give
the human the effects, and run the commit only on their answer. If the repo is
large, the store is slow or the human has not asked for it, do not run it.

**Done when:** the commit report shows `committed: true` and a rerun of the
bare command previews no effects (`effects[]` empty); read both in `data` of
the report.

## Upgraded repo

After a repo moves to a newer canon, `canon status`, `canon gate check` and
`canon context` warn when they find state of an earlier canon (the skill lock and
stub, a hook command or entry in an old spelling, the retrieve hook script that
calls `canon regime-show`, an old `AGENTS.md` block) and put `canon migrate --json`
first in `meta.next`. Recover in two runnable steps, then refresh the skill:

```bash
canon migrate
canon skills-install
```

1. `canon migrate` previews and prints the `planDigest`; the preview's own
   `meta.next` carries the next command with that digest filled in.
2. `canon migrate --commit --plan-digest <digest from the preview>` applies
   it: it moves the layout, rewrites canon's own hook commands (a hook line whose
   change is more than the command word is listed and left for you to edit),
   scripts and the `AGENTS.md` block between its markers,
   compacts the ledger (moves every superseded version to `.canon/archive`,
   as `canon ledger compact` does), re-pins the reviews written before 0.23
   that it can show are still current (the others stay, are listed and do not
   count until reviewed again; the gate, `status` and `subjects move` print one
   advisory naming them) and replaces an old full skill with the
   stub. It backs up every file it rewrites under
   `.canon/migrate-backup/<timestamp>/` (local, git-ignored; `canon migrate-revert` restores from it), is safe to run again (a second run
   finds nothing to move) and refuses uncommitted changes under a path it
   moves: commit first. It also refuses a clone that lacks the history an old
   review is judged against and names the fetch that completes it. In CI run
   it with full history (`fetch-depth: 0`).
3. `canon skills-install` refreshes the stub and the scripts for the selected
   harnesses; `canon skills-check` reports a skill written by another canon
   version (exit 1, `SKILLS_CHECK_FAILED`), `canon skills-doctor` explains it.

Commit what it changes, except the backup: `.canon/migrate-backup/` is local and
git-ignored, and `canon migrate-revert` needs it (keep it until you are sure).

**Done when:** `canon migrate` reports nothing left to move, `canon skills-check` exits 0, and `canon status` and `canon gate check` no longer warn
about 0.27 state; read the first in `data` of `canon migrate --json`, the
others in `meta.warnings` (`[{code, message}]`).

Reference: `canon skills get canon-subject`.
