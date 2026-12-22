---
kind: feature
touches: []
---
# Brief approval binds the contract sections, and a brief cites no code

Source: operator requests buzz 8074e95e and 83bd9976, decision MEM-VIV-2612-2554-4.

## Intent

An approval and a plan review bind the whole brief file. A typo fix or a new Materials link voids both.

A brief is a product document, yet citing code only draws an advisory that most of canon's briefs waive.

## Desired outcome

==**An approval and a plan review stand while the brief's contract is unchanged.**==

The contract is the brief's kind and these sections:

- Intent, Desired outcome, User flow, Step detail, Acceptance, Questions and assumptions, Out of scope;
- for a chore, also Category, Invariants and Checks.

All else is outside it, including Materials, the title, the Source: line, waive and touches.

One contract digest serves `canon briefs get --body`, every `--digest`, author records, the dashboard and the chore review.

A brief awaiting approval may not cite code, and the planner guides say briefs are PRD only.

## User flow

1. F1 The user sees a reviewed or approved brief → edits outside the contract or rewraps a line → the review and approval stand.
2. F2 The user sees such a brief → changes a contract section → both are void, and canon names the section.
3. F3 The planner sees a brief no plan review has approved → edits it → ==**nothing recorded turns stale.**==
4. F4 The user sees records from an earlier canon → upgrades → each stands while the contract is unchanged.
5. F5 The planner sees a draft that cites code → runs `canon briefs check` → it blocks until reworded.

## Step detail

### F1 Only whitespace is normalised

Line endings, blank lines and wrapping are ignored, and a run of spaces counts as one. List items, subheadings, table rows, quotes and nesting still count. Fenced code is compared as written. Wrapping Japanese or Chinese adds no space.

==**Any other difference is a contract change: a word, number, punctuation mark, emphasis, comment or list order.**==

| Edit | Effect |
| --- | --- |
| Materials, title, preamble, Source: or Approved: line, frontmatter but kind | none |
| Whole sections reordered | none |
| Text moved between Materials and Acceptance | Acceptance changed |
| A section removed | that section changed |
| A `##` heading canon does not know | belongs to the section above, in or out with it |
| A known heading renamed | that section is gone; its text joins the section above |
| Kind switched | kind changed |

A Korean brief keeps English headings; canon 0.30's Korean ones remain the old format.

An external-plan brief follows these rules, plan file unbound. A brief with fewer than two known sections stays bound whole, as today.

Failure: removing a waive can bring a check blocker back while the approval stands.

### F2 A contract edit voids both

Evidence add, ship and reopen refuse with BRIEF_APPROVAL_STALE, and delegated approval needs a new plan review. A chore review stops counting. These refusals, `canon briefs get` and `canon status` name each changed section or the kind, in JSON too. Restoring the text restores both.

Failure: an outdated `--digest` is refused with RELAY_DIGEST_STALE and writes nothing. It names no section, since canon holds only the digest.

### F3 Edits before an approving review

The next round reads the current text. Findings bind only the contract they reviewed, as today. A fix outside the contract leaves a revise verdict standing.

Failure: a review carrying a digest from before a contract edit is refused. The reviewer reads the brief again.

### F4 Records from earlier versions

Earlier approvals, reviews and author records stand if the file is unchanged. Otherwise canon reads the committed version they recorded: an equal contract stands, a changed one is stale. Approvals voided only by Materials edits return. Upgrading rewrites nothing.

Failure: that version may be uncommitted, missing from a shallow clone or rewritten away. The record reads stale and says so; the user fetches history or records anew.

### F5 Code citations block

Every section but Materials is judged. The Source: line may cite.

- The prose.code-citation rule blocks in every language, approval included.
- A waive naming it clears nothing and is reported as brief.waiver-invalid.
- Commands, options, capitalised error codes, canon's configuration keys and canon's file names are not citations.

A brief that reads approved, or whose change has shipped, is never blocked for citing code. Its waive still works, and status, gate, ship and reopen report nothing new.

Failure: once a contract edit voids an approval, the whole brief must pass, unchanged sections included.

## Acceptance

- F1: after approval, edit Materials, Source:, a waive and touches, and rewrap. Evidence is accepted; the earlier `--digest` and dashboard page still work. Failure: a Materials line moved into Acceptance voids.
- F2: change a number, reorder two flow items, rename Out of scope. ==**Each refusal names the changed sections.**== Failure: an old `--digest` writes nothing.
- F3: after a revise, edit the contract and record the next review. Failure: the old digest is refused.
- F4: 0.61 records stand unchanged without history, and after a Materials edit with history. Nothing is rewritten. Failure: an Acceptance edit names Acceptance; a shallow clone says the text cannot be recovered.
- F5: a source path fails in Acceptance, waived or not, and passes in Materials. Error codes and options pass. Failure: an approved brief with a citation stays clean until a contract edit.

## Questions and assumptions

- Assumption: a chore's own sections are contract, though the decision lists a feature's; otherwise its promises could change after approval.
- Assumption: touches stays outside, as decided, so narrowing it under a limited delegation gets no new review.
- Assumption: a `--digest` printed before the upgrade is refused.
- Assumption: an older canon reads new records as stale, so all installs upgrade together.
- Assumption: a column or function named in plain words is left to the plan reviewer.
- Assumption: the guides keep the touches key.

## Out of scope

- Judging whether a contract edit changes meaning, or keeping an approval across one.
- Rewriting existing briefs or their waivers.
- Narrowing the evidence a chore approval asks for (`monotide-haus/canon#130`).
