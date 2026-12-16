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
- A published version never changes. canon keeps the digest of every version it has accepted in `.canon/workflows.lock`; a version file whose bytes differ from its locked digest is refused, and a change is a new version file.
- `canon workflows check` validates every definition and prints each problem with its file and JSON Pointer; `canon workflows status <change>` shows where a change stands in its workflow.
- `canon briefs`, `canon evidence add`, `canon reviews brief|scenario|change` and `canon findings create` take `--workflow <id>@<version>` and `--step <step-id>` and record both. An unknown workflow, version or step is refused and nothing is written.
- With `workflows.required: true` in `canon.yaml`, a record without workflow and step is refused; without it, both stay optional.
- Identifier patterns that belong to the team (ticket numbers, memory ids) are declared in `canon.yaml`, not built into canon.
- Workflows compose. A workflow may `extend` another (an organization-wide one, a house's, a role's), inheriting its steps and adding, inserting or overriding steps by id; a cycle of `extends` is refused.
- Scale is judged, not guessed. A repository defines its own scale levels (for example Quick, Standard, Full) with their criteria, and a selection rule per level saying which workflows and steps are required. A change records the level it was judged at and the reason; canon checks the reason against the criteria's required answers and requires the steps the level selects.
- Each step names the role that does it and, where it needs one, the role that verifies it independently; a verification from the doer's session or actor is refused.
- One workflow's outputs feed another. A step may declare that it hands an output to a step of another workflow, and that step's record must name the handed record.

## User flow

1. F1 A maintainer writes a workflow file in canon's format → `canon workflows check` accepts it, or names every problem by file and pointer.
2. F2 The maintainer publishes a version and later edits it in place → canon refuses the edited version and says to add a new version file.
3. F3 An agent records a brief, evidence, review or finding with `--workflow` and `--step` → the record carries both; an unknown workflow, version or step is refused with nothing written.
4. F4 An agent records a later step while an earlier required step has no done or skipped record in the same change → refused, naming the missing step; a revise loop back to an earlier step is accepted.
5. F5 An agent marks a skippable step skipped with a rationale, or records a done step with evidence whose value does not fit its kind → the skip is recorded; the bad evidence is refused.
6. F6 A repository sets `workflows.required: true` → a record without workflow and step is refused.
7. F7 A role's workflow extends a house workflow, which extends the organization's → `canon workflows check` resolves the effective steps; a cycle or an override of a step that does not exist is refused.
8. F8 An agent opens a change and records its scale level with the answers to the criteria → the level's selected workflows and steps become required for that change; a level whose criteria answers do not fit is refused, and a change recorded below its level's steps is refused at the missing step.
9. F9 A verifier records the verification of a step → accepted from another session and actor with the verifier role; refused when it is the doer's session or actor.
10. F10 A step hands its output to a step of another workflow → the receiving step's record must name the handed record; a receiving record without it, or naming a record of the wrong step, is refused.

## Step detail

### F1 The format

`workflow/1` fields: `schema` (`"workflow/1"`), `id` (kebab-case, `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$`, at most 60 characters, equal to the directory name), `version` (semver, equal to the file name), `title`, and `steps`: an array in canonical order, never sorted. Each step has `id` (kebab-case, unique in the workflow), `title`, `inputs`, `outputs`, `doneWhen` (lists of strings), `evidence` (`required`, `kind`: one of `path`, `command`, `review`, `record`, `ticket` or a kind the repository declares, and `description`), `skippable` (default false), `requires` (step ids that must be done or skipped first; default the previous step in the array) and `next` (step ids; empty only on a terminal step). A step may point back to an earlier step (a revise loop); a step may not point to itself. Unknown fields are refused.

`canon workflows check` refuses, with `WORKFLOW_INVALID` and one problem line per finding: a schema violation; an id or version that does not match its path; a duplicate step id; a `next` or `requires` that names no step; a self-loop; a step not reachable from the first step; a step from which no terminal step is reachable; an evidence kind with no pattern. It exits 0 with a count of workflows and steps when nothing is wrong. With no `workflows.root` it says workflows are not configured and exits 0.

### F2 Immutable versions

The first time `canon workflows check` accepts a version, it writes the version's digest to `.canon/workflows.lock` (one line per `<id>@<version>`, `sha256:` of the file's bytes). Later checks and every record that names the version compare the file with its locked digest; a mismatch is `WORKFLOW_CHANGED`, naming the file and both digests, with the hint to restore the file and add a new version. Deleting a locked version file is refused the same way while any record names it. The lock is committed with the definitions.

### F3 Workflow and step on records

The flags are accepted by the commands that write a brief's frontmatter (`workflow:` and `step:` keys, checked by `canon briefs check`), `canon evidence add` (and its batch input), `canon reviews brief`, `canon reviews scenario`, `canon reviews change` and `canon findings create`. canon resolves `<id>@<version>` to a locked file and the step to a step of it before anything else is written. An unknown workflow or version is `WORKFLOW_UNKNOWN`; an unknown step is `STEP_UNKNOWN`; the hint lists the defined ids. The fields go into the record as `workflow` and `step` and are printed by `canon status`, `canon subjects get` and the dashboard's record views. If the record-envelope change (canon-0-58-format) lands first, the same two values fill its `activity` field instead of new top-level fields; this brief does not depend on it.

### F4 Order and revise loops

A change's progress is computed from its own records; no separate state file exists. A step counts as done when the change has a record naming that step with its evidence, and as skipped when it has a skip record. A record for step S is refused with `STEP_OUT_OF_ORDER` when any step in S's `requires` is neither done nor skipped; the message names the missing steps. A record for an earlier step after a later one (a revise loop along a `next` edge back) is accepted and makes the steps after it count as not done again until they are recorded anew. `canon workflows status <change>` prints each step as done, skipped, pending or reopened, with the record that settled it.

### F5 Skips and evidence patterns

`canon workflows skip <change> --workflow <id>@<version> --step <id> --rationale <text>` records a skip; a step with `skippable: false` is refused with `STEP_NOT_SKIPPABLE`, and an empty rationale with `INPUT_INVALID`. Evidence for a step whose `evidence.required` is true must be given, and its value must fit the kind: `path` a relative path without `..`, `command` a non-empty command line, `review` a canon review id (26-character ULID), `record` a canon scenario id or finding id (`<change>_<round>_<seq>`). Other kinds (`ticket`, or any name) take their pattern from `canon.yaml` `workflows.patterns.<kind>` (a regular expression); a value that does not fit is `EVIDENCE_PATTERN`. canon ships no team-specific pattern.

### F6 Required mode

`workflows.required: true` makes `--workflow` and `--step` mandatory on every command in F3; a missing pair is `WORKFLOW_REQUIRED`. Records written before the setting was turned on are not judged. The setting is read from `canon.yaml` and validated by its schema like the other sections: the `workflows` section (`root`, `required`, `patterns`) is added to the canon.yaml schema, so an unknown key inside it stays `CONFIG_INVALID`.

Every refusal code this change introduces (`WORKFLOW_INVALID`, `WORKFLOW_CHANGED`, `WORKFLOW_UNKNOWN`, `STEP_UNKNOWN`, `STEP_OUT_OF_ORDER`, `STEP_NOT_SKIPPABLE`, `EVIDENCE_PATTERN`, `WORKFLOW_REQUIRED`, `SCALE_TOO_LOW`, `SCALE_REQUIRED`, `ROLE_MISMATCH`, `SELF_VERIFY`, `HANDOFF_MISSING`, `HANDOFF_WRONG_SOURCE`) is a row of the error registry with its condition, exit code and retryability, like the existing `EVIDENCE_*` and `FINDING_*` codes; none is an `INPUT_INVALID` reason, because each depends on repository state rather than on parsing.

### F7 Inheritance and composition

A workflow file may set `extends: <id>@<version>` (one parent). Its effective steps are the parent's effective steps, then its own changes applied in order: a step with a new id is appended, or inserted with `after: <step-id>` or `before: <step-id>`; a step with an existing id and `override: true` replaces that step's fields it names; `remove: true` drops a step only if it is `skippable` in the parent and nothing else `requires` it. An existing id without `override` is `WORKFLOW_INVALID` (duplicate), and an override or anchor naming no step is `WORKFLOW_INVALID`. A cycle through `extends` is `WORKFLOW_INVALID` with the cycle printed. All F1 checks run on the effective workflow, and `canon workflows show <id>@<version> --effective` prints it. A workflow may also set `labels` (free key/value pairs such as `scope: house`, `house: writing`, `role: canon-owner`) that canon stores and filters on but gives no meaning; the organization, house and role layers are the repository's naming, not canon's.

### F8 Scale levels

`<root>/scale/<version>.yaml` (format `scale/1`, locked like workflows) defines `levels` in order from lightest to heaviest, each with `id`, `title` and `criteria`: a list of questions with `id`, `text` and the answer that forces at least this level (`yes`/`no`, or a number with `atLeast`). A level selects what it requires in two parts: `always` (workflows every change at this level must follow, each `<id>@<version>`) and `steps` (for any workflow the change follows, whether from `always` or chosen with `--workflow`, and for workflows that `extend` it: `all`, or a list of step ids or `labels` selectors; steps not selected are skippable for that change even if the definition says otherwise). A change follows the workflows in `always` plus those its records name, so a level never forces a house or role workflow on a change that names none. One scale file serves the repository. `canon workflows judge <change> --level <id> --answer <criterion>=<value> ...` records a scale judgement: the answers must cover every criterion, and canon computes the lowest level the answers allow; recording a level lower than that is refused with `SCALE_TOO_LOW` naming the criteria that force the higher level, and a higher level is accepted. A new judgement supersedes the last one; raising the level reopens the steps the higher level adds. With a scale definition present and `workflows.required: true`, the first record of a change without a judgement is refused with `SCALE_REQUIRED`. `canon workflows status` prints the level, the answers and who judged.

### F9 Roles and independent verification

A step may set `role` (who does it) and `verify: {role: <role>, independent: true}`; each `role` is one name or a non-empty list of names, and a record matches when its role is any of them. Roles are names the repository chooses; canon compares the record's `--role` (the existing flag on evidence and reviews, and a new one on the other commands of F3) with the step's role and refuses a mismatch with `ROLE_MISMATCH`. A step with `verify` counts as done only when it also has a verification record (`canon workflows verify <change> --step <id> --verdict pass|fail`, or a review whose step is that step) from the verifier role. canon refuses a verification whose session or actor wrote the step's done record with `SELF_VERIFY`, using the same session resolution as `canon reviews brief`. A `fail` verdict reopens the step.

### F10 Handoffs between workflows

A step may declare `handsTo: [{workflow: <id>@<version>, step: <step-id>, output: <name>}]`, where `output` names one of its `outputs`. The receiving step then requires, on its first record in a change, `--from <record>` naming the done record of the handing step (in the same change or another change of the repository). A receiving record without `--from`, or one naming a record of another step, is `HANDOFF_MISSING` or `HANDOFF_WRONG_SOURCE`. `canon workflows check` refuses a `handsTo` whose target workflow, step or output does not exist. Handoffs do not merge the two workflows' order checks: each change keeps its own progress.

## Acceptance

- ==**A repository with `workflows.root` and one valid workflow passes `canon workflows check`; each problem listed in F1 makes it fail with `WORKFLOW_INVALID` and a pointer, one test per problem.**==
- Editing a locked version file makes `canon workflows check` and any record naming it fail with `WORKFLOW_CHANGED`; adding a new version file passes.
- Each command in F3 records `workflow` and `step` when given; an unknown workflow, version or step is refused with its reason and nothing is written (failure path per command).
- A step recorded before its required step is refused with `STEP_OUT_OF_ORDER`; a revise loop back is accepted and `canon workflows status` shows the later steps reopened.
- A skip on a non-skippable step is refused; evidence that does not fit its kind's pattern is refused; a kind declared in `canon.yaml` is accepted with a matching value and refused otherwise.
- With `workflows.required: true`, a record without workflow and step is refused; without it, the record is written as in 0.57.
- `canon schema workflow --json`, the committed JSON Schema and the skills reference page describe the same format (generated from one source).
- canon reads no file outside the repository's own tree for workflows and names no external catalog.
- A three-layer `extends` chain resolves to the expected effective steps (`canon workflows show --effective`); a cycle, a duplicate id without `override`, an anchor or override naming no step, and a `remove` of a required step each fail with `WORKFLOW_INVALID`.
- A scale judgement below the level its answers force is refused with `SCALE_TOO_LOW`; a judgement that misses a criterion is refused; raising the level reopens the steps it adds; with required mode and a scale definition, a change's first record without a judgement is refused with `SCALE_REQUIRED`.
- A record whose role differs from its step's role is refused with `ROLE_MISMATCH`; a verification from the doer's session or actor is refused with `SELF_VERIFY`; a step with `verify` stays pending until a passing verification exists; a failing verification reopens it.
- A receiving step's first record without `--from`, or with a record of the wrong step, is refused; with the handing step's done record it is accepted.

## Questions and assumptions

- Assumption: the lock lives in `.canon/workflows.lock` so the immutability check works without git history; a repository that deletes the lock re-locks the current bytes on the next check, which `canon gate check` reports as a warning.
- Assumption: handoffs (forca) are not canon records; a handoff names its workflow and step through the canon change it points to.
- Question: should `canon gate check` fail a subject whose change skipped a required step without a skip record? Assumed no in this change: the record-time refusal already prevents it.

## Out of scope

- The organization's, houses' and roles' own workflows and scale levels; agent-catalog and the house owners write them in this format and run `canon workflows check` in their own CI.
- Publishing workflows in any catalog, and any knowledge of agent-catalog, packs or `catalog.json`.
- Migrating existing records; they carry no workflow and stay valid.
- The record envelope, evidence verdict split and preservation events (canon-0-58-format).
