---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "workflow keys, record fields, command names and violation messages are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "workflow keys, record fields, command names and violation messages are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "workflow keys, record fields, command names and violation messages are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the workflow fields they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the flows are independent; no single scenario is the key"
---
# A workflow that extends another covers the parent's steps it inherits

Source: `monotide-haus/canon#322` (secretariat, 2026-12-20; buzz thread `6a2d49b3`). Seen on `rhodeve/pelago#1010` and `#1023` under canon 0.60: the scale level's `always: [org-kotori-discipline@1.0.0]` and the owner workflow `owner-pelago@1.4.0`, which declares `extends: org-kotori-discipline@1.0.0`. Base `68699d505`. Files read: `crates/canon-cli/src/workflow/progress.rs` (`replay_tracks`, `progress`, `selected`), `crates/canon-cli/src/workflow/define.rs` (`resolve_key`, `compose`, `Step.defined_in`, `Effective.chain`), `crates/canon-cli/src/workflow/record.rs` (`Context::progress`, `check_order`), `crates/canon-cli/src/workflow/commands.rs` (`status_of`, `change_completion_violations`, `ship_violations`), `crates/canon-cli/src/workflow/write.rs`, `crates/canon-cli/tests/workflows.rs`, `canon/skills/reference/canon-workflows.md`. Decision `MEM-VIV-2612-1957-1`: canon owns the workflow format and its reading.

## Intent

A change follows every workflow its scale level lists in `always:`, plus the workflows `canon.yaml` requires, triggers or names on its records. canon counts a workflow's progress only from step records whose `workflow` field names that exact workflow. So when a followed workflow extends another followed workflow, the steps the child inherits must be recorded twice: once under the child and once under the parent. In `rhodeve/pelago`, every change recorded the same six steps under `owner-pelago@1.4.0` and again under `org-kotori-discipline@1.0.0`, or `canon gate check` reported each parent step as an incomplete workflow step.

## Desired outcome

==**A step record made under a workflow counts toward every workflow in its `extends` chain for each step the child inherits unchanged, so a change that follows both a workflow and its parent records each inherited step once.**==

- The chain is the exact versions the child is composed of (`<id>@<version>`). A parent named at a different version is not covered.
- A step the child overrides or removes is not inherited unchanged. The parent's step of that id is still judged on records made under the parent.
- canon reads records this way everywhere it judges progress: `canon workflows status`, `canon gate check` and the ship guard. Write commands and the record format do not change.

## User flow

- F1: A change follows a parent workflow and a child that extends it, and records an inherited step once under the child.
- F2: A change records a step the child overrides or removes, and the parent's step is judged on its own.
- F3: `canon workflows status` shows where a covered step's progress came from.

## Step detail

### F1 Inherited steps count for the parent

Step 1: For each followed workflow W, canon counts the events of the change whose `workflow` is W, and also the events whose `workflow` is a workflow C with W in the effective chain of C (`Effective.chain`, built when `extends` is resolved). It applies at any depth: a grandchild covers the grandparent.

Step 2: Only the step ids that C inherits unchanged from W or from W's ancestors are counted for W. A step is inherited unchanged when its effective definition in C was last defined by W or by an ancestor of W (`Step.defined_in`).

Step 3: Events of both C and W for the same step id are replayed together in record order, as if they were one track. The latest event decides the step's status, as it does today within one workflow. A `done` under C and a later `reopened` under W leave the step reopened for W.

Step 4: Every followed workflow is judged this way, whatever made it followed (`always:`, `workflows.required`, a trigger, a forced workflow, or records). The rule is not limited to `always:`.

Step 5 (failure): A child whose definition does not resolve (a broken parent, a cycle, an unknown version) covers nothing. Its own violation is reported as today, and the parent is judged on its own records.

Step 6 (failure): A child that extends a different version of the parent (for example `extends: org-kotori-discipline@1.1.0` while the level lists `@1.0.0`) covers nothing for the listed version.

### F2 Overridden and removed steps

Step 1: A step the child overrides (`override: true`) is judged for the parent only on records made under the parent. The override may change what the step asks for (evidence, verification), so a record that satisfied the child's step does not answer for the parent's.

Step 2: A step the child removes (`remove: true`) is judged for the parent on records under the parent. Removal applies to the child's own effective steps only.

Step 3: A step the child adds is the child's own and is never counted for the parent.

### F3 Status shows the source

Step 1: `canon workflows status <change>` marks a parent step whose deciding event was recorded under a child as covered by that child. In text output it names the child (`via owner-pelago@1.4.0`). In `--json` the step carries `coveredBy: "<id>@<version>"`; the field is absent when the deciding event is the parent's own.

Step 2: The gate's incomplete-step message for a parent step names the child workflows that could cover it, so a writer learns that one record under the child is enough.

## Acceptance

- F1 Scenario: with `always: [base@1.0.0]` and a followed `child@1.0.0` (`extends: base@1.0.0`) that inherits all six base steps, recording the six steps under `child@1.0.0` only makes `canon gate check` report no incomplete step for `base@1.0.0`, and the ship guard passes. A grandchild that extends the child covers `base@1.0.0` the same way.
- F1 Scenario (failure path): with the same setup, a `reopened` event under `base@1.0.0` after the child's `done` leaves that base step reopened. A child whose parent does not resolve covers nothing, and the base steps are reported incomplete. A child extending `base@1.1.0` covers nothing for `base@1.0.0`.
- F2 Scenario: a child that overrides step `verify` and removes the skippable step `notes` covers the other base steps. With base records for `verify` and `notes` as well, the gate is clean.
- F2 Scenario (failure path): without base records for the overridden `verify` and the removed `notes`, the gate reports exactly those two base steps incomplete. A step the child adds never appears in the base workflow's status.
- F3 Scenario: `canon workflows status --json` shows `coveredBy: "child@1.0.0"` on each covered base step and no `coveredBy` on a step decided by a base record. The text output prints `via child@1.0.0`.
- F3 Scenario (failure path): the gate message for an uncovered overridden base step names no child, and for an inherited one names the child.
- Regenerated together: the CLI spec and docs blocks if the status JSON shape is documented there, `canon/skills/reference/canon-workflows.md` (one paragraph on coverage), and the conformance expectations.
- `just lint`, the touched test files (`tests/workflows.rs` and the new scenario tests) and `canon gate check` on this repository pass.

## Questions and assumptions

1. Assumption: an overridden step does not count for the parent (F2 Step 1). Counting it would let a child weaken a parent step's evidence and still pass the parent. A child that wants full coverage inherits the step unchanged.
2. Assumption: the coverage rule applies to every followed workflow, not only `always:` (F1 Step 4). The double recording comes from following both a parent and a child, whatever made each followed.
3. Assumption: order checks at write time (`check_order`) stay per workflow. A record under the child is ordered by the child's edges, which include the parent's edges for inherited steps.
4. Assumption: no policy or `scale.yaml` key is added; the coverage is how canon reads records. A repository that wants both records still may write them, and the latest event decides.
5. Assumption: `rhodeve/pelago` keeps its records written twice; they stay valid, and new changes record once.

## Out of scope

- Multiple parents (`extends` stays one workflow).
- Changing write-time order checks across workflows.
- A coverage rule between workflows unrelated by `extends`.
- Any change to the scale file format, the workflow file format or the lock.
