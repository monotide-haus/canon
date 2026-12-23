---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: detail, reason: "refusal codes the user reads, listed on the User names line" }
  - { rule: prose.code-citation, section: acceptance, reason: "refusal codes the user reads, listed on the User names line" }
---
# A change can retire a workflow version it moved off

Source: `monotide-haus/canon#335`.

## Intent

- A change follows every workflow version its events, its tagged evidence, reviews and findings, or its brief name.
- After a change moves to a newer version, the older one stays followed. The gate asks for every step of both, except old steps the newer version covers by extending the old one.
- A required step cannot be skipped. The way out is to record the old steps as done.

## Desired outcome

==**A change can retire the older version in favour of the newer one, with a reason: the gate then judges the newer one, and every record stays.**==

A change with no retirement is judged as before.

## User flow

- F1: ==**A user retires `delivery@1.3.0` of a change in favour of `delivery@1.4.0` → gives a reason and the person who decided → one event is recorded.**==
- F2: A reader runs `canon gate check` or `canon workflows status` → sees the old version as retired and only the newer one's open steps.
- F3: A writer records something under the retired version → is refused.

## Step detail

User names: `WORKFLOW_RETIRE_CONFLICT`, `WORKFLOW_RETIRE_NOT_NEWER`, `WORKFLOW_RETIRE_NOT_FOLLOWED`, `WORKFLOW_RETIRE_STILL_REQUIRED`, `WORKFLOW_RETIRED`, `ACTOR_DENIED`, `INPUT_INVALID`.

### F1 Retire

Step 1: `canon workflows retire <change> --workflow <id>@<old> --to <id>@<new> --rationale "<why>" --approver <name>` records the event with the writer, session and time.

Step 2: Retiring is a person's decision. An agent role records it only as the person's relayed answer, with the options and the repository setting that other relayed approvals use.

Step 3 (failure): Nothing is written when:

| Case | Refusal |
| --- | --- |
| the new version is not a higher version of the same id | `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRE_NOT_NEWER` |
| the change does not follow the old version, or has retired it | `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRE_NOT_FOLLOWED` |
| the old version is still asked for (below) | `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRE_STILL_REQUIRED` |
| the new version is unknown, unlocked or changed | the refusal canon gives for that today |
| an agent role without a relayed answer | `ACTOR_DENIED` |
| a blank rationale | `INPUT_INVALID` |

==**Retiring releases only what the change's events and tagged records ask for.**== The old version is still asked for when one of these names it, and the message says which:

- the change's scale level;
- an unwaived trigger that matches the paths the brief touches;
- the brief's own `workflow` tag, which changes only with a new brief approval.

### F2 Judge

Step 1: The gate and the move to `shipped` ask for no step of the retired version and no longer re-read its artifacts. Every selected step of the newer version is asked, even before one is recorded.

Step 2: `canon workflows status` shows the retirement with its target, reason, approver, writer and time, beside the old events and tags. Steps done under the old version do not count for the newer one.

Step 3 (failure): A retirement never releases what a scale level or a trigger asks for. If the change is later judged to a level, or its diff fires a trigger, that names the old version, the gate asks for its steps again. Rules on how events were written, such as self-verification, still apply to the old events.

### F3 After retiring

Step 1 (failure): These are refused with `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRED`, and write nothing:

- `done`, `skip` and `verify` for the retired version;
- evidence, reviews or findings of the change tagged with it.

Step 2: Old-version records that arrive from another branch are kept and do not revive the version.

## Acceptance

With `delivery` 1.3.0 and 1.4.0, neither extending the other, and a change with records of both:

- F1: retiring 1.3.0 for 1.4.0 records one event and changes no earlier record.
  - Failure: each row of the F1 table writes nothing. A level that always follows 1.3.0 gives `WORKFLOW_RETIRE_STILL_REQUIRED`.
- F2: ==**before, the gate reports open steps of 1.3.0; after, only those of 1.4.0, and it is clean once they are done.**==
  - Failure: judging the change again to a level that names 1.3.0 brings its steps back.
- F3: `done` for 1.3.0 and a finding tagged with 1.3.0 are refused.
  - Failure: the same calls for 1.4.0 succeed.

## Questions and assumptions

All are assumptions.

1. A person decides: retiring drops steps and verifications that a workflow asked for, and actor names and roles are declared by the caller.
2. Only a newer version of the same id replaces one. Leaving a workflow for another one is a different request.
3. It is an explicit act. A rule that infers it from newer events would change what recorded changes owe, with no record of who decided.
4. A retirement is final for the change.
5. An older canon cannot read the new event and refuses the repository's workflow events. Every checkout and CI needs canon 0.62 before the first retirement.

## Out of scope

- A waived trigger whose workflow is still asked for, and a handoff that waits on it (`#326`).
- A waiver for one pull request (`#371`).
- Removing a workflow version from a repository.
- Carrying old steps over to the new version.
- Retiring in several changes at once.
