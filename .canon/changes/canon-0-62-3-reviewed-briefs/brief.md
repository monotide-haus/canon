---
kind: feature
touches: []
---
# A reviewed brief is not sent back for code names

Source: the code-citation blocker that the change canon-0-62-brief-contract-digest added.

## Materials

| sentence of the design (place) | this brief | difference and why |
|---|---|---|
| "Approval is a typed `EvidenceApproval` attached to evidence; it records approver, role, and timestamp." ([Accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval)) | F3 | A brief's approval is its own record, not one attached to evidence; it keeps who approved and when, as today. |
| "a field declaration alone MUST NOT be described as enforcement" ([Accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval)) | F2, F3 | none: a waiver line clears nothing; the standing review is what lets a reviewed text pass. |

## Intent

User names: `brief.waiver-invalid`, `prose.code-citation`.

Since 0.62 a draft brief may not name code. A brief that was reviewed with an earlier canon, with that name or a waiver for it in its text, is refused at approval. The author puts the wording right, and the review often stops counting, so it is done again for text that nobody changed in substance. At the same time a new review can still approve a text that names code, so the refusal comes late.

## Desired outcome

==**The rule stops a text where it is reviewed. A text with a standing approving review is approved with a warning.**==

## User flow

1. F1 The author checks a draft that names code, or waives the rule → `canon briefs check` blocks, as today.
2. F2 A reviewer records an approving plan review of such a text → canon refuses and says what to change; a review that asks for changes is recorded.
3. F3 The approver approves a brief that has a standing approving review → ==**canon approves it and warns, naming each line.**==

## Step detail

### F1 Drafts

- Checking and reading a draft report what they report today. No waiver clears the rule.

### F2 Recording a review

- An approving plan review of a text with a code name or with a waiver of that rule is refused and nothing is written. The refusal names each line and says to take the name out, list it on the `User names:` line or remove the waiver.
- A review that asks for changes is recorded as today.
- A review recorded before this version stands as it is.

### F3 Approval

- This holds for a person's approval, a relayed one and a delegated one.
- A standing approving review is the newest plan review of the brief, with the verdict approve, whose contract text is the brief's as it is now.
- With one, the code-citation finding and the invalid waiver of that rule are warnings that name their lines. Nobody has to edit the brief.
- ==**Without one they block, as today. Every other blocker still blocks, among them any other invalid waiver.**==

## Acceptance

- F2: an approving plan review of a draft that names code is refused and leaves no record. The same review with the verdict revise is recorded.
- F2 failure path: a draft that waives the rule is refused the same way.
- F3: a brief reviewed with an earlier canon names code. A person, a relayed answer and a delegation each approve it, with a warning that names the line. ==**The brief's text is not changed.**==
- F3 failure path: approval is refused as today with no plan review, with a newest review that asks for changes, or after an edit of a contract section.
- F3 failure path: a brief with another blocker is refused.

## Questions and assumptions

- Assumption: a review that canon recorded before this version was made by a reviewer who read the names and accepted them.

## Out of scope

- A waiver that clears the rule on a new text.
- A reviewed text that was never committed and was edited after its review: canon cannot recover it.
- The stray-heading rule.

Approved: journey 2026-12-23T17:10:54Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHXZ2VB0J64WDXR8E45GEDZ)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHXZ2VB0J64WDXR8E45GEDZ) (code tree d6664b8d94c8ae091cde6d6944b37ed5ac0f9ce6) (brief sha256:4b6703dd9219b8e8d253257f91fe381e96d2325e11b20dfbcda5acd0d59f3a9d)
