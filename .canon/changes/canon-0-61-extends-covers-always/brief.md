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

A change follows the workflows its scale level lists in `always:`, the workflows a trigger or a forced level makes it follow, and the workflows named on its records or brief. canon counts a workflow's progress only from step records whose `workflow` field names that exact workflow. So when a followed workflow extends another followed workflow, the steps the child inherits must be recorded twice: once under the child and once under the parent. In `rhodeve/pelago`, every change recorded the same six steps under `owner-pelago@1.4.0` and again under `org-kotori-discipline@1.0.0`, or `canon gate check` reported each parent step as an incomplete workflow step.

## Desired outcome

==**A parent workflow's step that the parent's own records have not touched counts as satisfied when a child workflow that inherits the step unchanged has settled it on its own records, so a change that follows both records each inherited step once.**==

- Each workflow's records are still replayed on their own track, as today. Coverage reads a child's settled status of a step; it never merges the child's events into the parent's track. Integrity checks (self-verify, session collision, hand-offs) stay per track.
- The chain is the exact versions the child is composed of (`<id>@<version>`). A parent named at a different version is not covered.
- A step the child overrides, removes or adds is not inherited unchanged and covers nothing.
- Every reader of a workflow's progress for a change uses one coverage-aware entry: `canon workflows status`, `canon gate check`, the ship guard, and the write-time order checks. The record format does not change.

## User flow

- F1: A change follows a parent workflow and a child that extends it, and settles an inherited step once under the child.
- F2: A change records a parent step the child overrides or removes, under the parent, after settling the inherited steps under the child.
- F3: `canon workflows status` and the gate show where a covered step's status came from.

## Step detail

### F1 Inherited steps count for the parent

Step 1: For a workflow W the change follows and a step s of W, canon first takes W's own status of s from W's own track. Coverage applies only when W's own track holds no event for s and W's own status of s is not satisfied (a step W does not select is already satisfied and shows no coverage). Then canon looks at each covering workflow C: a workflow with events on the change whose definition resolves and whose effective chain (`Effective.chain`) contains W. If s is inherited unchanged in C and C's own status of s is settled, s counts as settled for W. This holds at any depth: a grandchild with events covers the grandparent.

Step 2: Settled means `done` with every required verification passed on C's track, or `skipped` on C's track. A `skipped` covers only when s is skippable in W. `not selected` on C's track never covers, because it comes from C's level selection and not from a record. Labels are not inherited, so a selector that picks a step in W may leave it unselected in C.

Step 3: Inherited unchanged means the step's effective definition in C was last defined by W or by an ancestor of W (`Step.defined_in`). An override at an intermediate level breaks it: with `base` ← `mid` (overrides `verify`) ← `leaf`, a record of `verify` under `leaf` covers `mid` and never `base`. A step whose neighbours' edges `compose` changed through a removal is still inherited unchanged; only its own definition counts. A step that receives a hand-off in W (named by a `handsTo` of W) is never covered, because hand-off senders are checked on the exact workflow.

Step 4: Once W's own track holds an event for s, W's own track decides s, whatever C says: a failing `verify` or a reopen on W's track stays reopened for W. A revise loop on W's own track reopens only the steps W's own track settled; steps covered by C stay covered until C's track reopens them. A revise loop on C's track uncovers the steps it reopens on C.

Step 5: One function computes the coverage-aware progress of a workflow for a change, and every reader of step status calls it: `Context::progress`, the forced-workflow path in `change_completion_violations`, and the order check in `write.rs`. No reader calls `progress::progress` directly for those purposes. Verification stays per track: `canon workflows verify --workflow W --step s` needs W's own `done` of s, as today, and `current_verified_roles` reads W's own track.

Step 6 (failure): A child whose own definition does not resolve (a broken middle level, an `extends` cycle, a check failure) covers nothing. The base still resolves and is judged on its own track; the child's own violation is reported as today.

Step 7 (failure): A child extending another version of the parent (`extends: base@1.1.0` while the level lists `base@1.0.0`) covers nothing for the listed version.

### F2 Overridden and removed steps, recorded under the parent

Step 1: A step the child overrides is judged for the parent only on the parent's track. The override may change what the step asks for, so the child's record does not answer for the parent's step.

Step 2: A step the child removes is judged for the parent on the parent's track.

Step 3: Write-time order checks use coverage-aware progress. Recording `canon workflows done <change> --workflow base@1.0.0 --step verify` is accepted when `verify`'s predecessors in `base` are settled on `base`'s track or covered. Today this write is refused with `WORKFLOW_STEP_OUT_OF_ORDER` because the predecessors were recorded under the child.

Step 4: Hand-off receiving steps of W are recorded under W (F1 Step 3), and their senders are checked on W's coverage-aware progress.

### F3 Where a covered status came from

Step 1: In `canon workflows status <change> --json`, a parent step settled by coverage carries `coveredBy: "<id>@<version>"`, the nearest covering descendant (shortest chain distance; ties by key order). Its `status`, `event` and `verifiedBy` are the covering track's. The field is absent when W's own track decides the step, when W does not select it, and on any unsettled step.

Step 2: In text output, a covered step line ends with `  via <id>@<version>` after the existing `(event)` part.

Step 3: The gate's three unsettled-step messages (incomplete, awaiting verification, reopened) keep their text. For a step with no event on W's own track that a workflow the change follows inherits unchanged and could cover (F1 Steps 2 and 3), the message ends with `; or record it under <id>@<version>`, naming the nearest such descendant. Steps the child overrides, removes or receives by hand-off, and steps W's own track has touched, get no such suffix.

## Acceptance

- F1 Scenario: `always: [base@1.0.0]` and a followed `child@1.0.0` (`extends: base@1.0.0`) inheriting all six base steps. Settling the six steps under the child only makes `canon gate check` report nothing for `base@1.0.0`, and the ship guard passes. A followed grandchild covers `base` the same way. A child-covered `skip` of a skippable step covers it. A step with verification roles counts only once its verifications pass on the child's track. The same holds when `base` is followed through a trigger-forced level.
- F1 Scenario (failure path): the child settles all six steps, then records `done` of step 2 again; the revise loop reopens steps 3 to 6 on the child. The gate then reports base steps 3 to 6 as incomplete (`base` has no records), each message ending with `; or record it under child@1.0.0`. A failing `verify` recorded under `base` after `base`'s own `done` of a step keeps that step reopened for `base` although the child settled it. A child `skip` of a step that is skippable in the child but not in `base` does not cover it. A hand-off receiving step of `base` settled under the child does not cover it. A child whose middle level does not resolve covers nothing. A child extending `base@1.1.0` covers nothing for `base@1.0.0`. A labels selector that leaves a step unselected in the child does not cover it in `base`. With `base` ← `mid` (overrides `verify`) ← `leaf` and only `leaf` with records, `verify` stays incomplete for `base`.
- F2 Scenario: a child that overrides `verify` and removes the skippable `notes` covers the other base steps. `canon workflows done <change> --workflow base@1.0.0 --step verify` is accepted after the child settled `verify`'s predecessors, and with base records for `verify` and `notes` the gate is clean.
- F2 Scenario (failure path): without the base records for `verify` and `notes`, the gate reports exactly those two base steps incomplete, with no `or record it under` suffix. `canon workflows verify <change> --workflow base@1.0.0 --step plan` with only the child's `done` of `plan` is refused as today, because `base`'s own track has no `done` of it.
- F3 Scenario: `canon workflows status --json` shows `coveredBy: "child@1.0.0"` on each covered base step, `coveredBy: "grandchild@1.0.0"` when only the grandchild is followed, and no `coveredBy` on a step settled by a base record. Text output prints `via child@1.0.0`.
- F3 Scenario (failure path): a step awaiting verification on the child's track has no `coveredBy` and keeps its base status.
- Regenerated together: the CLI spec (`CANON_BLESS_CLI_SPEC=1 cargo test -p canon-cli --test cli_spec`), the docs blocks (`just docs`), the conformance expectations (`just conformance`), and `canon/skills/reference/canon-workflows.md` (a coverage paragraph and the status lines at 91-92).
- `just lint`, `tests/workflows.rs`, `tests/canon_059_workflow_gates.rs`, the new scenario tests and `canon gate check` on this repository pass.

## Questions and assumptions

1. Assumption: an overridden step does not count for the parent (F2 Step 1). Counting it would let a child weaken a parent step's requirement and still pass the parent.
2. Assumption: coverage applies to every followed workflow, not only `always:`. The double recording comes from following both a parent and a child, whatever made each followed.
3. Assumption: tracks are not merged (Desired outcome). Merging would let one record under the parent reopen steps settled under the child and would cross the per-track integrity checks.
4. Assumption: no policy or `scale.yaml` key is added; coverage is how canon reads records.
5. Assumption: changes that already recorded steps twice stay valid, because a parent's own settled status always wins (F1 Step 4).
6. Assumption: `canon workflows status` and the gate keep their current sets of followed workflows. The covering set is independent of them: any workflow with events on the change whose chain contains W (F1 Step 1), so no followed-set computation is needed at write time.

## Out of scope

- Multiple parents (`extends` stays one workflow).
- Merging tracks across workflows.
- Coverage between workflows unrelated by `extends`.
- Any change to the scale file format, the workflow file format or the lock.
- Aligning the followed-workflow sets of `canon workflows status` and the gate.

Approved: journey 2026-12-20T18:38:42Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAABEC26JP13VA6KX6V1C7X2)" (delegated to orchestrator architecture-owner under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAABEC26JP13VA6KX6V1C7X2) (code tree ebd3fdab464338934cae319672b73a44b36bcccf) (brief sha256:72a7f3b88a189486a4baf8f546b7497c7109dde2e04c1292b02253cac80ded58)
