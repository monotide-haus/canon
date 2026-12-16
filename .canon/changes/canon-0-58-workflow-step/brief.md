---
kind: feature
touches: []
---
# Workflows: a canon-owned definition format, and workflow and step on every record

Source: the owner's instruction of 2026-12-17, relayed by the secretariat in Buzz #agents-journey thread aef97308 (messages aef97308, d8d08e74, f4efabbf): records must say which step of which workflow they belong to, workflows must be defined so that a machine can lint and check them, and canon must stay self-contained (no dependency on agent-catalog, packs or catalog.json). Prior art read: bard `docs/openresearch.md` and `packages/drum-core/src/openresearch/index.ts` (nine ordered phases, done needs evidence, skipped needs a rationale, unknown names refused; its gate is advisory, which this change does not copy), and the `workflow/1` draft in thread aef97308 (message 1da9e89d).

## Intent

canon records say what was done (a brief, evidence, a review, a finding) but not where in the team's way of working it was done. A team that runs a defined workflow (plan review before build, research before proposal) cannot see from the ledger that a step was skipped, and nothing refuses a record that names a step the workflow does not have. canon also has no format for writing such a workflow down, so each team invents one, and a tool that checks it would have to know that team's catalog. canon owns the format, the check and the refusals, and reads definitions only from the repository that uses it.

## Desired outcome

==**A repository writes its workflows in canon's own format, `canon workflows check` proves them well formed, and from then on every brief, evidence, review and finding names its workflow and step, and canon refuses a record whose workflow or step is not defined or comes out of order.**==

- A workflow is one YAML file per version, `<root>/<workflow-id>/<version>.yaml`, under the directory `canon.yaml` names in `workflows.root`. Its format is `workflow/1`, published by canon: a JSON Schema committed with canon's other schemas, `canon schema workflow --json`, and a reference page in canon's skills.
- A published version never changes. `canon workflows lock` records the digest of each version in `.canon/workflows.lock`; a version file whose bytes differ from its locked digest, or a version with no lock entry, is refused, and a change is a new version file.
- `canon workflows check` validates every definition and prints each problem with its file and JSON Pointer; `canon workflows status <change>` shows where a change stands in its workflow.
- Progress through a workflow is its own record kind, `workflow_event`, written by `canon workflows done|skip|judge|verify`. `canon evidence add`, `canon reviews brief|scenario|change` and `canon findings create` also take `--workflow <id>@<version>` and `--step <step-id>` to say which step they were done in. An unknown workflow, version or step is refused and nothing is written.
- With `workflows.required: true` in `canon.yaml`, a record without workflow and step is refused; without it, both stay optional.
- Identifier patterns that belong to the team (ticket numbers, memory ids) are declared in `canon.yaml`, not built into canon.
- Workflows compose. A workflow may `extend` another (an organization-wide one, a house's, a role's), inheriting its steps and adding, inserting or overriding steps by id; a cycle of `extends` is refused.
- Scale is judged, not guessed. A repository defines its own scale levels (for example Quick, Standard, Full) with their criteria, and a selection rule per level saying which workflows and steps are required. A change records the level it was judged at and the reason; canon checks the reason against the criteria's required answers and requires the steps the level selects.
- Each step names the role that does it and, where it needs one, the role that verifies it independently; a verification from the doer's session or actor is refused.
- One workflow's outputs feed another. A step may declare that it hands an output to a step of another workflow, and that step's record must name the handed record.

## User flow

1. F1 A maintainer writes a workflow file in canon's format → `canon workflows check` accepts it, or names every problem by file and pointer.
2. F2 The maintainer publishes a version and later edits it in place → canon refuses the edited version and says to add a new version file.
3. F3 An agent records a step done with `canon workflows done` (and tags its evidence, review or finding with `--workflow` and `--step`) → the event and the tags carry both; an unknown workflow, version or step is refused with nothing written.
4. F4 An agent marks a later step done while an earlier required step is still pending in the same change → refused, naming the missing step; a revise loop back to an earlier step is accepted and reopens the steps after it.
5. F5 An agent marks a skippable step skipped with a rationale, or marks a step done with evidence whose value does not fit its kind → the skip is recorded; the bad evidence is refused.
6. F6 A repository sets `workflows.required: true` → a record without workflow and step is refused.
7. F7 A role's workflow extends a house workflow, which extends the organization's → `canon workflows check` resolves the effective steps; a cycle or an override of a step that does not exist is refused.
8. F8 An agent opens a change and records its scale level with the answers to the criteria → the level's selected workflows and steps become required for that change; a level whose criteria answers do not fit is refused, and a change recorded below its level's steps is refused at the missing step.
9. F9 A verifier records the verification of a step → accepted from another session and actor with the verifier role; refused when it is the doer's session or actor.
10. F10 A step hands its output to a step of another workflow → the receiving step's record must name the handed record; a receiving record without it, or naming a record of the wrong step, is refused.

## Step detail

### F1 The format

`workflow/1` fields: `schema` (`"workflow/1"`), `id` (kebab-case, `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$`, at most 60 characters, equal to the directory name), `version` (semver, equal to the file name), `title`, and `steps`: an array in canonical order, never sorted. Each step has `id` (kebab-case, unique in the workflow), `title`, `inputs`, `outputs`, `doneWhen` (lists of strings), `evidence` (`required`, `kind`: one of `path`, `command`, `review`, `record`, `ticket` or a kind the repository declares, and `description`), `skippable` (default false), `requires` (step ids that must be done or skipped first; default the previous step in the array) and `next` (step ids; empty only on a terminal step). A step may point back to an earlier step (a revise loop); a step may not point to itself. Unknown fields are refused.

`canon workflows check` is a verdict command like `canon briefs check`: it exits non-zero with `WORKFLOW_CHECK_FAILED` and one problem line per finding (each with its file and JSON Pointer) when it finds any of: a schema violation; an id or version that does not match its path; a duplicate step id; a `next` or `requires` that names no step; a self-loop; a step not reachable from the first step; a step from which no terminal step is reachable; an evidence kind with no pattern. It exits 0 with a count of workflows and steps when nothing is wrong. With no `workflows.root` it says workflows are not configured and exits 0.

### F2 Immutable versions

`canon workflows lock` (a write command) adds the digest of every version not yet locked to `.canon/workflows.lock` (one line per `<id>@<version>`, `sha256:` of the file's bytes); it never rewrites an existing line. `canon workflows check` only reads: a version with no lock line is `WORKFLOW_UNLOCKED`, and one whose bytes differ from its line is `WORKFLOW_CHANGED`, naming the file and both digests, with the hint to restore the file and add a new version. Every command that names a version applies the same two checks before writing. `canon gate check` fails when a record names a version that is missing from the lock or from the tree, so deleting the lock or a locked file cannot pass silently. The lock is committed with the definitions.

### F3 Workflow events and tags on records

Progress lives in one new record kind, `workflow_event` (added to canon-model's closed kind set with its schema, join keys and the state-model registry). Each event has a ULID `event_id`, `change_id`, `workflow` (`<id>@<version>`), `step`, `event` (`done`, `skip`, `judge`, `verify`), the actor and session, `at`, and per event: `evidence` (done), `rationale` (skip), `level` and `answers` (judge), `verdict` (verify), `workflow_role` (done, verify), and `from` (done, F10). Events of one change are ordered by a per-change sequence number assigned at write; two events with the same change and sequence (two checkouts) are refused at merge by `canon gate check` like duplicate finding ids. Writers: `canon workflows done <change> --workflow --step [--evidence <value>] [--workflow-role <name>] [--from <event-id>]`, `canon workflows skip`, `canon workflows judge`, `canon workflows verify`.

`canon evidence add` (and its batch input), `canon reviews brief`, `canon reviews scenario`, `canon reviews change` and `canon findings create` take `--workflow` and `--step` as tags: canon checks them as below and stores them, but a tag alone never settles a step. A brief carries them as optional frontmatter keys `workflow:` and `step:` (added to the brief schema), set before approval like any brief text.

canon resolves `<id>@<version>` to a locked file and the step to a step of its effective definition before anything else is written. An unknown workflow or version is `WORKFLOW_UNKNOWN`; an unknown step is `WORKFLOW_STEP_UNKNOWN`; the hint lists the defined ids. Events and tags are printed by `canon status`, `canon subjects get`, `canon workflows status` and the dashboard's record views. If the record-envelope change (canon-0-58-format) lands first, the tag's two values fill its `activity` field instead of new top-level fields; this brief does not depend on it.

### F4 Order and revise loops

A change's progress is computed from its `workflow_event` records in sequence order; no separate state file exists. A step is done when its latest settling event is `done` (with evidence when `evidence.required`) and, for a step with `verify`, a later passing `verify` exists; skipped when it is `skip`; not selected when the change's scale level does not select it (F8); otherwise pending. A `done` or `skip` event for step S, or a tag naming S, is refused with `WORKFLOW_STEP_OUT_OF_ORDER` when any step in S's `requires` is pending; done, skipped and not-selected steps all satisfy `requires`. A `done` for an earlier step after a later one (a revise loop along a `next` edge back) is accepted and reopens every step reachable from it along `next` that was settled after it, until they are settled anew. `canon workflows status <change>` prints each step as done, skipped, not selected, pending or reopened, with the event that settled it.

### F5 Skips and evidence patterns

`canon workflows skip <change> --workflow <id>@<version> --step <id> --rationale <text>` records a skip; a selected step with `skippable: false` is refused with `WORKFLOW_STEP_NOT_SKIPPABLE`, and an empty rationale with `INPUT_INVALID`. `canon workflows done` for a step whose `evidence.required` is true needs `--evidence`, and its value must fit the step's kind: `path` a relative path without `..`, `command` a non-empty command line, `review` a canon review id (26-character ULID), `record` a canon scenario id, finding id (`<change>_<round>_<seq>`) or workflow event id. Other kinds (`ticket`, or any name) take their pattern from `canon.yaml` `workflows.patterns.<kind>` (a regular expression); a value that does not fit is `WORKFLOW_EVIDENCE_PATTERN`. canon ships no team-specific pattern.

### F6 Required mode

`workflows.required: true` makes `--workflow` and `--step` mandatory on every tagged command in F3; a missing pair is `WORKFLOW_REQUIRED`. Records written before the setting was turned on are not judged. The setting is read from `canon.yaml` and validated by its schema like the other sections: the `workflows` section (`root`, `required`, `patterns`, `scale`) is added to the canon.yaml schema, so an unknown key inside it stays `CONFIG_INVALID`.

Refusal codes follow canon's error contract, atip/2 (ATIP-0002 2.1): every `error.code` is `<SUBJECT>_<CONDITION>` with a condition word from that list, registered as a row of the error registry with its condition, exit code and retryability. The names this brief uses for the refusals are the `error.reason` under those codes; none is an `INPUT_INVALID` reason, because each depends on repository state rather than on parsing. All are refusals (exit 2, not retryable) except `WORKFLOW_CHECK_FAILED`, which is a verdict (exit 1).

| `error.code` | `error.reason` |
| --- | --- |
| `WORKFLOW_LOCK_REQUIRED` | `WORKFLOW_UNLOCKED` |
| `WORKFLOW_LOCK_CONFLICT` | `WORKFLOW_CHANGED` |
| `WORKFLOW_NOT_FOUND` | `WORKFLOW_UNKNOWN` (also: no `workflows.root`, no scale file, an unknown scale level, a level listing a workflow that no longer exists) |
| `WORKFLOW_STEP_NOT_FOUND` | `WORKFLOW_STEP_UNKNOWN` |
| `WORKFLOW_STEP_CONFLICT` | `WORKFLOW_STEP_OUT_OF_ORDER` (also: `verify` of a step with no `done`), `WORKFLOW_STEP_NOT_SKIPPABLE` |
| `WORKFLOW_EVIDENCE_INVALID` | `WORKFLOW_EVIDENCE_PATTERN` (also: required `--evidence` missing) |
| `WORKFLOW_SCALE_INVALID` | `WORKFLOW_SCALE_TOO_LOW` (also: a malformed, missing or untyped `--answer`) |
| `WORKFLOW_ROLE_DENIED` | `WORKFLOW_ROLE_MISMATCH`, `WORKFLOW_SELF_VERIFY` |
| `WORKFLOW_HANDOFF_REQUIRED` | `WORKFLOW_HANDOFF_MISSING` |
| `WORKFLOW_HANDOFF_INVALID` | `WORKFLOW_HANDOFF_WRONG_SOURCE` |
| `WORKFLOW_HANDOFF_STALE` | (none) |
| `WORKFLOW_REQUIRED` | (none) |
| `WORKFLOW_SCALE_REQUIRED` | (none) |
| `WORKFLOW_CHECK_FAILED` | (none; verdict) |

Where this brief says a call "is" or "is refused with" one of the reason names, the call returns that reason under its code above. Under required mode `WORKFLOW_REQUIRED` is checked before `WORKFLOW_SCALE_REQUIRED`. Definitions, the scale file and the lock are read from the working tree of the repository the command runs in; remote mode reads them from the same tree it reads `canon.yaml` from. `canon findings close` and `canon evidence add-all` are tagged commands like the others (add-all applies one tag to every record of the batch).

### F7 Inheritance and composition

A workflow file may set `extends: <id>@<version>` (one parent). Its effective steps are the parent's effective steps, then its own entries applied in order: a step with a new id is inserted after the last step, or at `after: <step-id>` / `before: <step-id>`; a step with an existing id and `override: true` replaces the fields it names (including `next` and `requires`); `remove: true` drops a step only if it is `skippable` in the parent, and its edges are dropped with it. In a workflow with `extends`, every added step must state `requires` and `next` explicitly and every edge into it must be added by overriding the step that leads to it (for example the parent's terminal step gets `override: true` with a new `next`); the default "previous step" for `requires` applies only to workflows without `extends`, so composition never rebinds an edge silently. An existing id without `override` is a `WORKFLOW_CHECK_FAILED` problem (duplicate), an override or anchor naming no step is a `WORKFLOW_CHECK_FAILED` problem, and a cycle through `extends` is a `WORKFLOW_CHECK_FAILED` problem with the cycle printed. All F1 checks, reachability included, run on the effective workflow, and `canon workflows show <id>@<version> --effective` prints it. A workflow may also set `labels` (free key/value pairs such as `scope: house`, `house: writing`, `role: canon-owner`) that canon stores and filters on but gives no meaning; the organization, house and role layers are the repository's naming, not canon's.

### F8 Scale levels

The scale file named by `canon.yaml` `workflows.scale` (a path outside `workflows.root`, format `scale/1`, versioned in its own `version` field and locked like workflows) defines `levels` in order from lightest to heaviest, each with `id`, `title` and `criteria`: questions with `id`, `text` and the threshold that forces at least this level (`yes: true` or `no: true` for a yes/no question, `atLeast: <n>` for a number). A criterion id may appear in several levels; it keeps the same `text` and answer type in each, and numeric thresholds do not decrease with heavier levels (checked by `canon workflows check`). One answer per criterion id is given; a level is forced when any one of its criteria is met, and the judged level must be at least the heaviest forced level. A level selects what it requires in two parts: `always` (workflows every change at this level follows, each `<id>@<version>`) and `steps` (for every workflow the change follows, whether from `always` or named by its events and tags, and for workflows that `extend` it: `all`, or a list of step ids or `labels` selectors). A step the level does not select is "not selected" for that change: it needs no skip event and satisfies `requires` (F4); `WORKFLOW_STEP_NOT_SKIPPABLE` applies only to selected steps. A change follows the workflows in `always` plus those its events and tags name, so a level never forces a house or role workflow on a change that names none. One scale file serves the repository. A record that names a workflow the level does not list is accepted: the level only adds requirements, it never forbids a workflow. `canon workflows judge <change> --level <id> --answer <criterion>=<value> ...` writes a `judge` event: the answers must cover every criterion id, and a level below the heaviest forced level is refused with `WORKFLOW_SCALE_TOO_LOW` naming the criteria that force it. A new judgement supersedes the last one; raising the level makes the steps it newly selects pending. With a scale definition present and `workflows.required: true`, a change's first event or tag without a prior judgement is refused with `WORKFLOW_SCALE_REQUIRED`. `canon workflows status` prints the level, the answers and who judged.

### F9 Roles and independent verification

A step may set `role` (who does it) and `verify: {role: <role>, independent: true}`; each `role` is one name or a non-empty list of names. These workflow roles are names the repository chooses and are separate from canon's own roles (`--as`: planner, implementer, reviewer, orchestrator). `canon workflows done` and `canon workflows verify` take `--workflow-role <name>`, required when the step names a role; a name outside the step's role list is `WORKFLOW_ROLE_MISMATCH`. Tags on other records carry no workflow role and are not role-checked. A step with `verify` counts as done only when a passing `verify` event follows its latest `done`. A `verify` event whose session or actor wrote that `done` is refused with `WORKFLOW_SELF_VERIFY`, resolving the session as `canon reviews brief` does. A `fail` verdict reopens the step.

### F10 Handoffs between workflows

A step may declare `handsTo: [{workflow: <id>@<version>, step: <step-id>, output: <name>}]`, where `output` names one of its `outputs`. The receiving step's first `done` event in a change must carry `--from <event-id>`, the ULID of a `done` event of the handing step in any change of the repository. Without it the event is `WORKFLOW_HANDOFF_MISSING`; an event of another step is `WORKFLOW_HANDOFF_WRONG_SOURCE`; a handing event that has since been reopened, superseded by a later `done` of the same step, or failed verification is `WORKFLOW_HANDOFF_STALE`. `canon workflows check` refuses a `handsTo` whose target workflow, step or output does not exist and a cycle of `handsTo` edges. Handoffs do not merge the two workflows' order checks: each change keeps its own progress.

## Acceptance

- ==**A repository with `workflows.root` and one valid workflow passes `canon workflows check`; each problem listed in F1 makes it fail with `WORKFLOW_CHECK_FAILED` and a pointer, one test per problem.**==
- A version without a lock line is refused with `WORKFLOW_UNLOCKED`, and editing a locked version file with `WORKFLOW_CHANGED`, both by `canon workflows check` and by any command naming it; `canon gate check` fails when a record names a version missing from the lock; `canon workflows check` writes nothing.
- `canon workflows done|skip|judge|verify` write `workflow_event` records; each tagged command in F3 stores its tag; an unknown workflow, version or step is refused with its code and nothing is written (failure path per command); a tag never settles a step.
- A `done` before its required step is pending is refused with `WORKFLOW_STEP_OUT_OF_ORDER`; a revise loop back is accepted and `canon workflows status` shows the later steps reopened; a step the scale level does not select satisfies `requires` without a skip.
- A skip on a non-skippable step is refused; evidence that does not fit its kind's pattern is refused; a kind declared in `canon.yaml` is accepted with a matching value and refused otherwise.
- With `workflows.required: true`, a record without workflow and step is refused; without it, the record is written as in 0.57.
- `canon schema workflow --json`, the committed JSON Schema and the skills reference page describe the same format (generated from one source).
- canon reads no file outside the repository's own tree for workflows and names no external catalog.
- A three-layer `extends` chain resolves to the expected effective steps (`canon workflows show --effective`); a cycle, a duplicate id without `override`, an anchor or override naming no step, and a `remove` of a required step each make `canon workflows check` fail with `WORKFLOW_CHECK_FAILED`.
- A scale judgement below the level its answers force is refused with `WORKFLOW_SCALE_TOO_LOW`; a judgement that misses a criterion is refused; raising the level reopens the steps it adds; with required mode and a scale definition, a change's first record without a judgement is refused with `WORKFLOW_SCALE_REQUIRED`.
- A `done` or `verify` whose `--workflow-role` is outside the step's role list is refused with `WORKFLOW_ROLE_MISMATCH`; a verification from the doer's session or actor is refused with `WORKFLOW_SELF_VERIFY`; a step with `verify` stays pending until a passing verification exists; a failing verification reopens it.
- A receiving step's first `done` without `--from`, with an event of the wrong step, or with a reopened or superseded handing event is refused; with the handing step's current `done` it is accepted.

## Questions and assumptions

- Assumption: the lock lives in `.canon/workflows.lock` so the immutability check works without git history; only `canon workflows lock` writes it, and a lost lock fails `canon gate check` instead of re-locking.
- Assumption: handoffs (forca) are not canon records; a handoff names its workflow and step through the canon change it points to.
- Assumption: `canon gate check` does not re-judge progress; the write-time refusals (order, skip, role, verify, handoff) are the gate for workflows, and `canon gate check` adds only the lock and duplicate-sequence checks.

## Out of scope

- The organization's, houses' and roles' own workflows and scale levels; agent-catalog and the house owners write them in this format and run `canon workflows check` in their own CI.
- Publishing workflows in any catalog, and any knowledge of agent-catalog, packs or `catalog.json`.
- Migrating existing records; they carry no workflow and stay valid.
- The record envelope, evidence verdict split and preservation events (canon-0-58-format).

Approved: journey 2026-12-16T20:47:18Z — "clean plan review: round 4 approve, no open blocker (review 01MA09GJ8EEF1P0XBA4ETPNAJ5)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA09GJ8EEF1P0XBA4ETPNAJ5) (code tree b6fd733bc8ba29511c70d702fdea64b5714c765b) (brief sha256:7181eba192c831e731f8e8cbeea9aad719e09ef5ee0fe303fc4d64c2fa80e44c)
