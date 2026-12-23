---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: detail, reason: "refusal codes the user reads, listed on the User names line" }
---
# Findings whose source is gone can be settled

Source: `monotide-haus/canon#330`.

## Intent

- A finding names a change, and often a review. When nothing committed holds one of them, `canon status` counts the reference as dangling.
- No command ends that count. Closing the finding leaves the reference dangling, so the choice is a warning for ever or deleting records.
- A repository whose policy forbids dangling references stays red.

## Desired outcome

==**A person can settle such findings with a reason: every finding stays as recorded, and its lost reference is counted as settled instead of dangling.**==

Nothing is settled by upgrading.

## User flow

- F1: ==**A user previews the findings whose source is gone → sees each one and each missing source → gets a digest of that list.**==
- F2: The user approves the list and gives a reason → one settlement per finding is recorded.
- F3: A reader of `canon status`, `canon query`, `canon findings list` or the gate → sees settled apart from dangling.
- F4: A lost source returns → the reference resolves again and the settlement has no effect.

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

Step 2: Settling is a person's decision. An agent role records it only as the person's relayed answer, with the options and the repository setting that other relayed approvals use.

Step 3 (failure): ==**The whole call writes nothing**== when:

| Case | Refusal |
| --- | --- |
| an agent role without a relayed answer | `ACTOR_DENIED` |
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

## Acceptance

- F1: with findings on a missing change and on a missing review, the preview lists exactly those and changes no file.
  - Failure: each case of the F1 table is refused.
- F2: ==**after the commit, every finding record is byte-for-byte unchanged and the dangling count falls by the number of references settled.**==
  - Failure: each case of the F2 table writes nothing.
- F3: with dangling references forbidden, the gate reports them before and not after all are settled.
  - Failure: an open blocker of a subject's change is still reported after it is settled.
- F4: after the lost change record is restored, its findings are neither settled nor dangling in the counts. A new finding on another missing source is dangling.

## Questions and assumptions

All are assumptions.

1. A person decides, because settling silences a check that a person can switch on, and actor names and roles are declared by the caller.
2. The disposition stays: a lost source says nothing about whether the defect was fixed or refuted.
3. A settlement is a record of its own. An older canon does not read it and keeps counting the reference.
4. canon cannot tell why a source is missing. A source that exists only on another branch is listed too; the person catches it in the preview.
5. The reason is one line and applies to every finding of the call. Different causes are settled in separate calls.

## Out of scope

- Dangling references of evidence, subjects and scenario records.
- Refusing a new finding that names a change with no source, which canon accepts today.
- Undoing a settlement.
- Recreating lost changes or reviews.
- Waivers (`#326`, `#371`).
