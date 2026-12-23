---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: detail, reason: "refusal codes the user reads, listed on the User names line" }
  - { rule: prose.code-citation, section: acceptance, reason: "refusal codes the user reads" }
  - { rule: prose.code-citation, section: questions, reason: "refusal codes the user reads" }
  - { rule: prose.length, section: brief, reason: "the refusal tables of the person path and the delegated path are what the approver decides on" }
---
# Findings whose source is gone can be settled

Source: `monotide-haus/canon#330`.

## Intent

- A finding names a change, and often a review. When nothing committed holds one of them, `canon status` counts the reference as dangling.
- No command ends that count. Closing the finding leaves the reference dangling, so the choice is a warning for ever or deleting records.
- A repository whose policy forbids dangling references stays red.

## Desired outcome

==**A person or a delegated role can settle such findings with a reason: every finding stays as recorded, and its lost reference counts as settled, not dangling.**==

Nothing is settled by upgrading.

## User flow

- F1: ==**A user previews the findings whose source is gone → sees each one and each missing source → gets a digest of that list.**==
- F2: The user approves the list and gives a reason → one settlement per finding is recorded.
- F3: A reader of `canon status`, `canon query`, `canon findings list` or the gate → sees settled apart from dangling.
- F4: A lost source returns → the reference resolves again and the settlement has no effect.
- F5: An owner delegates settling to a role → the role previews, then settles with its own reason.

## Step detail

User names: `FINDING_CONFLICT`, `SOURCE_PRESENT`, `SOURCES_UNREADABLE`, `PLAN_STALE`, `FINDING_NOT_FOUND`, `FINDING_REASON_REQUIRED`, `ACTOR_DENIED`.

### F1 Preview

Step 1: `canon findings settle` lists committed findings with a dangling change or review reference: id, severity, disposition, summary and the missing id. `--change <id>` and `--review <id>` narrow the list to those missing sources. Without `--commit` nothing is written.

Step 2 (failure): Nothing is listed as settleable and nothing is written when:

| Case | Refusal |
| --- | --- |
| a named change or review still exists | `FINDING_CONFLICT`, reason `SOURCE_PRESENT` |
| no finding refers to a named missing source | `FINDING_NOT_FOUND` |
| canon cannot read the sources a reference may resolve in | `FINDING_CONFLICT`, reason `SOURCES_UNREADABLE` |

### F2 Record

Step 1: The same call also takes `--commit --plan-digest <digest> --reason "<why>" --approver <name>`. Each settlement holds the finding, its missing references, the reason, the approver, the writer and the time.

Step 2: By default a person decides. An agent role records it as the person's relayed answer, with the options and the repository setting that other relayed approvals use, or under a delegation (F5).

Step 3 (failure): ==**The whole call writes nothing**== when:

| Case | Refusal |
| --- | --- |
| an agent role with neither a relayed answer nor `--delegated` | `ACTOR_DENIED` |
| a missing or blank reason | `FINDING_REASON_REQUIRED` |
| the list differs from the previewed digest | `FINDING_CONFLICT`, reason `PLAN_STALE` |

A repeated call reports the findings as already settled and writes nothing.

### F3 Read

Step 1: `canon status` counts settled references per kind, apart from dangling ones. `canon query` and `canon findings list` show the reason and the approver on a settled finding. Closing it later keeps it settled.

Step 2: A policy that forbids dangling references no longer counts settled ones.

Step 3 (failure): Settling changes no disposition and releases no other check. An open blocker still blocks until it is closed as today, and review rounds count as before.

### F4 The source returns

Step 1: The reference resolves and is shown as any other. The settlement stays in history.

Step 2 (failure): A settlement covers only the references it names. Another reference of that finding that goes missing, or a new finding on the same missing source, is dangling.

### F5 Delegated settling

Step 1: The owner adds a `delegation:` entry with `acts: [finding-settle]` and `requires: approver-reading`, and approves the policy. An entry holds one act, so a role may hold one entry per act.

Step 2: The role reads the preview and runs the F2 call with `--delegated` and `--actor <id>` in place of `--approver`. Each settlement names the delegation: the owner, the role, the actor and the policy digest.

Step 3 (failure): The F2 refusals for the reason and the digest apply, and the whole call writes nothing when:

| Case | `DELEGATION_REQUIRED` reason |
| --- | --- |
| no entry, an entry for another act only, or the wrong role | `NO_GRANT` |
| the policy is not approved as it stands | `POLICY_UNAPPROVED` |
| the actor or the session wrote any version of a listed finding | `SELF_APPROVAL` |

Step 4 (failure): An entry for this act with `kinds`, `untouched`, `when` or `requires: clean-plan-review` gives no authority. `canon status` warns `DELEGATION_INVALID`, and `canon policy approve` refuses the policy with `CONFIG_INVALID`, reason `POLICY`.

## Acceptance

- F1: with findings on a missing change and on a missing review, the preview lists exactly those and changes no file.
  - Failure: each case of the F1 table is refused.
- F2: ==**after the commit, every finding record is byte-for-byte unchanged and the dangling count falls by the number of references settled.**==
  - Failure: each case of the F2 table writes nothing.
- F3: with dangling references forbidden, the gate reports them before and not after all are settled.
  - Failure: an open blocker of a subject's change is still reported after it is settled.
- F4: after the lost change record is restored, its findings are neither settled nor dangling in the counts. A new finding on another missing source is dangling.
- F5: with the entry approved, the orchestrator settles without a person's answer, and each settlement shows the delegation.
  - Failure: each case of F5 steps 3 and 4 is refused. A policy with only a `brief-approve` entry gives `NO_GRANT`.

## Questions and assumptions

All are assumptions.

1. A person decides unless the owner delegates, because actor names and roles are declared by the caller. Delegating is safe to offer: settling deletes no record, and an open blocker still blocks.
2. The disposition stays: a lost source says nothing about whether the defect was fixed or refuted.
3. A settlement is a record of its own. An older canon does not read it and keeps counting the reference.
4. canon cannot tell why a source is missing. A source that exists only on another branch is listed too; the person catches it in the preview.
5. The reason is one line and applies to every finding of the call. Different causes are settled in separate calls.
6. The scope keys of an entry limit briefs, and a lost change has none, so canon refuses them here.
7. No plan review of a settlement exists. The role's reading of the previewed list, its digest and its own reason stand in.
8. canon knows a finding's writers by actor, and by session only where one was recorded.
9. Upgrading gives nobody this power: an entry must name the act. An older canon reports such an entry as `DELEGATION_INVALID`, and a separate `brief-approve` entry keeps working.

## Out of scope

- Dangling references of evidence, subjects and scenario records.
- Refusing a new finding that names a change with no source, which canon accepts today.
- Undoing a settlement.
- Waivers (`#326`, `#371`).

Approved: journey 2026-12-23T02:16:38Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAGARXHNJHX97MQ8SFRVRZ3Q)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAGARXHNJHX97MQ8SFRVRZ3Q) (code tree ca75fd8227056dec97d990e1a7a17bff29fa0070) (brief sha256:e5eb999d24172200ea8fcd2ce8ef4b6a8320b8cf75a94f792a63c07d1645e183)
