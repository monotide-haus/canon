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

## User flow

1. F1 A maintainer writes a workflow file in canon's format → `canon workflows check` accepts it, or names every problem by file and pointer.
2. F2 The maintainer publishes a version and later edits it in place → canon refuses the edited version and says to add a new version file.
3. F3 An agent records a brief, evidence, review or finding with `--workflow` and `--step` → the record carries both; an unknown workflow, version or step is refused with nothing written.
4. F4 An agent records a later step while an earlier required step has no done or skipped record in the same change → refused, naming the missing step; a revise loop back to an earlier step is accepted.
5. F5 An agent marks a skippable step skipped with a rationale, or records a done step with evidence whose value does not fit its kind → the skip is recorded; the bad evidence is refused.
6. F6 A repository sets `workflows.required: true` → a record without workflow and step is refused.

## Step detail

### F1 The format

`workflow/1` fields: `schema` (`"workflow/1"`), `id` (kebab-case, `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$`, at most 60 characters, equal to the directory name), `version` (semver, equal to the file name), `title`, and `steps`: an array in canonical order, never sorted. Each step has `id` (kebab-case, unique in the workflow), `title`, `inputs`, `outputs`, `doneWhen` (lists of strings), `evidence` (`required`, `kind`: one of `path`, `command`, `review`, `record`, `ticket` or a kind the repository declares, and `description`), `skippable` (default false), `requires` (step ids that must be done or skipped first; default the previous step in the array) and `next` (step ids; empty only on a terminal step). A step may point back to an earlier step (a revise loop); a step may not point to itself. Unknown fields are refused.

`canon workflows check` refuses, with `WORKFLOW_INVALID` and one problem line per finding: a schema violation; an id or version that does not match its path; a duplicate step id; a `next` or `requires` that names no step; a self-loop; a step not reachable from the first step; a step from which no terminal step is reachable; an evidence kind with no pattern. It exits 0 with a count of workflows and steps when nothing is wrong. With no `workflows.root` it says workflows are not configured and exits 0.

### F2 Immutable versions

The first time `canon workflows check` accepts a version, it writes the version's digest to `.canon/workflows.lock` (one line per `<id>@<version>`, `sha256:` of the file's bytes). Later checks and every record that names the version compare the file with its locked digest; a mismatch is `WORKFLOW_CHANGED`, naming the file and both digests, with the hint to restore the file and add a new version. Deleting a locked version file is refused the same way while any record names it. The lock is committed with the definitions.

### F3 Workflow and step on records

The flags are accepted by the commands that write a brief's frontmatter (`workflow:` and `step:` keys, checked by `canon briefs check`), `canon evidence add` (and its batch input), `canon reviews brief`, `canon reviews scenario`, `canon reviews change` and `canon findings create`. canon resolves `<id>@<version>` to a locked file and the step to a step of it before anything else is written. An unknown workflow or version is `INPUT_INVALID` with reason `WORKFLOW_UNKNOWN`; an unknown step is `INPUT_INVALID` with reason `STEP_UNKNOWN`; the hint lists the defined ids. The fields go into the record as `workflow` and `step` and are printed by `canon status`, `canon subjects get` and the dashboard's record views. If the record-envelope change (canon-0-58-format) lands first, the same two values fill its `activity` field instead of new top-level fields; this brief does not depend on it.

### F4 Order and revise loops

A change's progress is computed from its own records; no separate state file exists. A step counts as done when the change has a record naming that step with its evidence, and as skipped when it has a skip record. A record for step S is refused with `STEP_OUT_OF_ORDER` when any step in S's `requires` is neither done nor skipped; the message names the missing steps. A record for an earlier step after a later one (a revise loop along a `next` edge back) is accepted and makes the steps after it count as not done again until they are recorded anew. `canon workflows status <change>` prints each step as done, skipped, pending or reopened, with the record that settled it.

### F5 Skips and evidence patterns

`canon workflows skip <change> --workflow <id>@<version> --step <id> --rationale <text>` records a skip; a step with `skippable: false` is refused with `STEP_NOT_SKIPPABLE`, and an empty rationale with `INPUT_INVALID`. Evidence for a step whose `evidence.required` is true must be given, and its value must fit the kind: `path` a relative path without `..`, `command` a non-empty command line, `review` a canon review id (26-character ULID), `record` a canon scenario id or finding id (`<change>_<round>_<seq>`). Other kinds (`ticket`, or any name) take their pattern from `canon.yaml` `workflows.patterns.<kind>` (a regular expression); a value that does not fit is `INPUT_INVALID` with reason `EVIDENCE_PATTERN`. canon ships no team-specific pattern.

### F6 Required mode

`workflows.required: true` makes `--workflow` and `--step` mandatory on every command in F3; a missing pair is `INPUT_INVALID` with reason `WORKFLOW_REQUIRED`. Records written before the setting was turned on are not judged. The setting is read from `canon.yaml` and validated by its schema like the other sections.

## Acceptance

- ==**A repository with `workflows.root` and one valid workflow passes `canon workflows check`; each problem listed in F1 makes it fail with `WORKFLOW_INVALID` and a pointer, one test per problem.**==
- Editing a locked version file makes `canon workflows check` and any record naming it fail with `WORKFLOW_CHANGED`; adding a new version file passes.
- Each command in F3 records `workflow` and `step` when given; an unknown workflow, version or step is refused with its reason and nothing is written (failure path per command).
- A step recorded before its required step is refused with `STEP_OUT_OF_ORDER`; a revise loop back is accepted and `canon workflows status` shows the later steps reopened.
- A skip on a non-skippable step is refused; evidence that does not fit its kind's pattern is refused; a kind declared in `canon.yaml` is accepted with a matching value and refused otherwise.
- With `workflows.required: true`, a record without workflow and step is refused; without it, the record is written as in 0.57.
- `canon schema workflow --json`, the committed JSON Schema and the skills reference page describe the same format (generated from one source).
- canon reads no file outside the repository's own tree for workflows and names no external catalog.

## Questions and assumptions

- Assumption: the lock lives in `.canon/workflows.lock` so the immutability check works without git history; a repository that deletes the lock re-locks the current bytes on the next check, which `canon gate check` reports as a warning.
- Assumption: handoffs (forca) are not canon records; a handoff names its workflow and step through the canon change it points to.
- Question: should `canon gate check` fail a subject whose change skipped a required step without a skip record? Assumed no in this change: the record-time refusal already prevents it.

## Out of scope

- The three house workflows (house-dispatch, kotori-discipline, pamyo-principle); agent-catalog writes them in this format and runs `canon workflows check` in its own CI.
- Publishing workflows in any catalog, and any knowledge of agent-catalog, packs or `catalog.json`.
- Migrating existing records; they carry no workflow and stay valid.
- The record envelope, evidence verdict split and preservation events (canon-0-58-format).
