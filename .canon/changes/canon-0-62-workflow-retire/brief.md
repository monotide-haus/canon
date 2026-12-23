---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: detail, reason: "refusal codes the user reads, listed on the User names line" }
  - { rule: prose.code-citation, section: acceptance, reason: "refusal codes the user reads, listed on the User names line" }
  - { rule: prose.code-citation, section: questions, reason: "refusal codes the user reads" }
  - { rule: prose.length, section: brief, reason: "the refusal tables of the person path and the delegated path are what the approver decides on" }
  - { rule: prose.length, section: detail, reason: "the refusal tables of the person path and the delegated path are what the approver decides on" }
---
# A change can retire a workflow version it moved off

Source: `monotide-haus/canon#335`.

## Intent

- A change follows every workflow version its events, its tagged evidence, reviews and findings, or its brief name.
- After a change moves to a newer version, the older one stays followed. The gate asks for every step of both, except old steps the newer version covers by extending the old one.
- A required step cannot be skipped. The way out is to record the old steps as done.

## Desired outcome

==**A person or a delegated role can retire the older version for the newer one, with a reason: the gate judges the newer one, and every record stays.**==

A change with no retirement is judged as before.

## User flow

- F1: ==**A user previews retiring `delivery@1.3.0` of some changes for `delivery@1.4.0` → approves the list with a reason → one event per change is recorded.**==
- F2: A reader runs `canon gate check` or `canon workflows status` → sees the old version as retired and only the newer one's open steps.
- F3: A writer records something under the retired version → is refused.
- F4: An owner delegates retiring to a role → the role previews, then retires with its own reason.

## Step detail

User names: `WORKFLOW_RETIRE_CONFLICT`, `WORKFLOW_RETIRE_NOT_NEWER`, `WORKFLOW_RETIRE_NOT_FOLLOWED`, `WORKFLOW_RETIRE_STILL_REQUIRED`, `WORKFLOW_RETIRED`, `PLAN_STALE`, `ACTOR_DENIED`, `INPUT_INVALID`.

### F1 Retire

Step 1: `canon workflows retire <change>... --workflow <id>@<old> --successor <id>@<new>` lists each change with the open steps of the old version it would stop being asked for, and a digest. Nothing is written.

Step 2: The same call with `--commit --plan-digest <digest> --rationale "<why>" --approver <name>` records one event per change with the writer, session and time.

Step 3: By default a person decides. An agent role records it as the person's relayed answer, with the options and the repository setting that other relayed approvals use, or under a delegation (F4).

Step 4 (failure): All or nothing. One change that cannot retire is named with its refusal, in the preview or the commit, and nothing is written for any:

| Case | Refusal |
| --- | --- |
| the new version is not a higher version of the same id | `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRE_NOT_NEWER` |
| the change does not follow the old version, or has retired it | `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRE_NOT_FOLLOWED` |
| the old version is still asked for (below) | `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRE_STILL_REQUIRED` |
| the new version is unknown, unlocked or changed | the refusal canon gives for that today |
| an agent role with neither a relayed answer nor `--delegated` | `ACTOR_DENIED` |
| a blank rationale | `INPUT_INVALID` |
| the list differs from the previewed digest | `WORKFLOW_RETIRE_CONFLICT`, reason `PLAN_STALE` |

==**Retiring releases only what the change's events and tagged records ask for.**== The old version is still asked for when one of these names it, and the message says which:

- the change's scale level;
- an unwaived trigger that matches the paths the brief touches;
- the brief's own `workflow` tag, which changes only with a new brief approval.

### F2 Judge

Step 1: The gate and the move to `shipped` ask for no step of the retired version and no longer re-read its artifacts. Every selected step of the newer version is asked, even before one is recorded.

Step 2: `canon workflows status` shows the retirement with its target, reason, approver, writer and time, beside the old events and tags. Steps done under the old version do not count for the newer one.

Step 3 (failure): A retirement never releases what a scale level or a trigger asks for. If the change is later judged to a level, or its diff fires a trigger, that names the old version, the gate asks for its steps again. Rules on how events were written, such as self-verification, still apply to the old events. The newer version's rules on who may hold which role do not count them, nor do the old version's own: a retired version takes no record that could replace one.

### F3 After retiring

Step 1 (failure): These are refused with `WORKFLOW_RETIRE_CONFLICT`, reason `WORKFLOW_RETIRED`, and write nothing:

- `done`, `skip` and `verify` for the retired version;
- evidence, reviews or findings of the change tagged with it.

Step 2: Old-version records that arrive from another branch are kept and do not revive the version.

### F4 Delegated retiring

Step 1: The owner adds a `delegation:` entry with `acts: [workflow-retire]` and `requires: approver-reading`, and approves the policy. An entry holds one act, so a role may hold one entry per act.

Step 2: The role reads the preview and runs the F1 commit with `--delegated` and `--actor <id>` in place of `--approver`. Each event names the delegation: the owner, the role, the actor and the policy digest.

Step 3: `kinds`, `untouched` and `when` apply to every listed change as they do for `brief-approve`. A change with no brief is outside an entry that has `kinds` or `untouched`.

Step 4 (failure): The F1 refusals apply, and the whole call writes nothing when:

| Case | `DELEGATION_REQUIRED` reason |
| --- | --- |
| no entry, an entry for another act only, or the wrong role | `NO_GRANT` |
| a listed change is outside the entry's scope | the scope reason, such as `SCOPE_KINDS` |
| the policy is not approved as it stands | `POLICY_UNAPPROVED` |
| the actor or the session recorded a step or a tagged record of the old version in a listed change | `SELF_APPROVAL` |

Step 5 (failure): An entry for this act with `requires: clean-plan-review` gives no authority. `canon status` warns `DELEGATION_INVALID`, and `canon policy approve` refuses the policy with `CONFIG_INVALID`, reason `POLICY`.

## Acceptance

With `delivery` 1.3.0 and 1.4.0, neither extending the other, and a change with records of both:

- F1: retiring 1.3.0 for 1.4.0 in two changes previews both and records one event each, changing no earlier record.
  - Failure: each row of the F1 table writes nothing, also when only the second change fails, and names it. A level that always follows 1.3.0 gives `WORKFLOW_RETIRE_STILL_REQUIRED`.
- F2: ==**before, the gate reports open steps of 1.3.0; after, only those of 1.4.0, and it is clean once they are done.**==
  - Failure: judging the change again to a level that names 1.3.0 brings its steps back.
- F3: `done` for 1.3.0 and a finding tagged with 1.3.0 are refused.
  - Failure: the same calls for 1.4.0 succeed.
- F4: with the entry approved, the orchestrator retires without a person's answer, and each event shows the delegation.
  - Failure: each case of F4 steps 4 and 5 is refused. A policy with only a `brief-approve` entry gives `NO_GRANT`.

## Questions and assumptions

All are assumptions.

1. A person decides unless the owner delegates, because actor names and roles are declared by the caller. Delegating is safe to offer: retiring deletes no record, and every step of the newer version is still asked.
2. Only a newer version of the same id replaces one. Leaving a workflow for another one is a different request.
3. It is an explicit act. A rule that infers it from newer events would change what recorded changes owe, with no record of who decided.
4. A retirement is final for the change.
5. An older canon cannot read the new event and refuses the repository's workflow events. Every checkout and CI needs canon 0.62 before the first retirement.
6. No plan review of a retirement exists. The role's reading of the previewed list, its digest and its own reason stand in.
7. Upgrading gives nobody this power: an entry must name the act. An older canon reports such an entry as `DELEGATION_INVALID`, and a separate `brief-approve` entry keeps working.

## Out of scope

- A waived trigger whose workflow is still asked for, and a handoff that waits on it (`#326`).
- A waiver for one pull request (`#371`).
- Removing a workflow version from a repository.
- Carrying old steps over to the new version.

Approved: journey 2026-12-23T06:35:18Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAGSQK2JHZT03FYHFJ0CEAS5)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAGSQK2JHZT03FYHFJ0CEAS5) (code tree ca75fd8227056dec97d990e1a7a17bff29fa0070) (brief sha256:788b0113632f162512da87a73bf7c05a492a90d643a772bfe905d95cbd1bf519)
