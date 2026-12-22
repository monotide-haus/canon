---
kind: feature
touches: []
---
# Brief approval binds the contract sections, and a brief cites no code

Source: operator requests buzz 8074e95e and 83bd9976, decision MEM-VIV-2612-2554-4.

## Intent

An approval and a plan review bind the whole brief file. A typo fix or a new Materials link voids both.

Citing code only draws an advisory, which most of canon's briefs waive.

## Desired outcome

==**An approval and a plan review stand while the brief's contract is unchanged.**==

The contract is the brief's kind and these sections:

- Intent, Desired outcome, User flow, Step detail, Acceptance, Questions and assumptions, Out of scope;
- for a chore, also Category, Invariants and Checks.

All else is outside: Materials, title, Source: and Approved: lines, other frontmatter.

One contract digest serves `canon briefs get --body`, every `--digest`, author records, the dashboard and the chore review.

A brief awaiting approval may not cite code, and the planner guides say briefs are PRD only.

## User flow

1. F1 The user sees a reviewed or approved brief → edits outside the contract → the review and approval stand.
2. F2 The user sees such a brief → changes a contract section → both are void, and canon names the section.
3. F3 The planner sees a brief with no approving review, approval or chore sign-off → edits it → ==**no verdict turns stale.**==
4. F4 The user sees records from an earlier canon → upgrades → each stands if its contract is unchanged.
5. F5 The planner sees a draft that cites code → runs `canon briefs check` → it blocks until fixed.

## Step detail

### F1 Edits outside the contract

Line endings, blank lines and wrapping are ignored, and a run of spaces counts as one. List items, subheadings, table rows, quotes and nesting still count. Fenced code is compared as written. Wrapping Japanese or Chinese adds no space.

==**Any other difference in the contract voids: a word, number, punctuation mark, emphasis, comment or list order.**==

- Moving text into or out of Materials, removing a section or renaming a heading changes the contract. Reordering whole sections does not.
- A `##` heading canon does not know is part of the section above. A draft with one above the first section or under Materials is blocked, and no waive clears it.
- A Korean brief keeps English headings. An external-plan brief follows these rules, plan file unbound. A brief with fewer than two known sections stays bound whole.

Approving reviews and approvals record the touches they read. No later edit to touches lets a delegation approve more or releases a workflow trigger, and the refusal names the value. A new review or approval accepts the changed list.

### F2 A contract edit voids both

Evidence add, ship and reopen refuse with BRIEF_APPROVAL_STALE, delegated approval needs a new plan review, and a chore review stops counting. Each refusal, `canon briefs get` and `canon status` name the changed sections or the kind, in JSON too. Restoring the text restores both.

### F3 Edits before any sign-off

The next round reads the current text, and findings bind only the contract they reviewed. A contract edit still needs a new author record. After a revise over non-contract text, the reviewer closes the findings and records the next round, a step `canon status` names.

### F4 Records from earlier versions

A 0.61 record holds a digest of the whole file, never its text. An unchanged file keeps the record without history. Otherwise canon searches reachable committed versions of the brief for one matching that digest. An equal contract stands, and that version supplies the recorded touches. Upgrading rewrites nothing.

Failure: that version may be uncommitted, or gone after a squash merge or in a shallow clone. A record can then stand locally and read stale in CI, saying the text cannot be recovered. The user fetches history or records anew.

### F5 Code citations block

Every section but Materials is judged; the Source: line may cite. The prose.code-citation rule blocks in every language; no waive clears it. It covers file names and paths, paths with line numbers, code symbols, and dotted, snake-case or camel-case names in code spans.

A name the user types or reads passes only when listed on one `User names:` line in a contract section. The approver signs that line with the contract, and the reviewer judges each name. A source file path with a directory, or a path with a line number, can never be listed.

Canon's own file names (such as canon.yaml), settings keys, commands, options and error codes need no listing.

A brief that reads approved, or whose change has shipped, meets neither this blocker nor the heading one. Its existing waive still works.

Failure: a waive naming the rule on a draft is reported as brief.waiver-invalid. Once a contract edit voids an approval, the whole brief must pass.

## Acceptance

- F1: after approval, edit Materials and rewrap; evidence, the old `--digest` and dashboard page still work. Failure: a dropped deletion value still refuses delegation; a dropped path still requires its workflow.
- F2: change a number, reorder two flow items, rename Out of scope. ==**Each refusal names the changed sections.**== Failure: an outdated `--digest` is refused with RELAY_DIGEST_STALE, names no section and writes nothing.
- F3: after a revise over a waive alone, record an approving round on the same digest. Failure: after a contract edit the old digest is refused.
- F4: an unchanged 0.61 record stands without history, and a Materials-edited one with history. Failure: a shallow clone says the text cannot be recovered.
- F5: a listed export file name passes; unlisted, it or a code-span column blocks, waived or not. An approved brief with a citation passes. Failure: a listed source path blocks.

## Questions and assumptions

- Assumption: a chore's own sections are contract too, or its promises could change after approval.
- Assumption: the User names line is no waiver, being signed and reviewed.
- Assumption: a `--digest` printed before the upgrade is refused.
- Assumption: an older canon reads new records as stale, so installs upgrade together.
- Assumption: the guides keep the touches key.

## Out of scope

- Keeping an approval across a contract edit.
- Rewriting existing briefs or their waivers.
- Narrowing the evidence a chore approval asks for (`monotide-haus/canon#130`).
