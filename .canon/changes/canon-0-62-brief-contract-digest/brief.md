---
kind: feature
touches: []
---
# Brief approval binds the contract sections, and a brief cites no code

Source: operator requests buzz 8074e95e and 83bd9976, decision MEM-VIV-2612-2554-4.

## Intent

Approvals and plan reviews bind the whole brief, so a typo fix or new Materials link voids both.

Citing code draws only an advisory, mostly waived.

## Desired outcome

==**An approval and a plan review stand while the brief's contract is unchanged.**==

The contract is the kind and these sections:

- Intent, Desired outcome, User flow, Step detail, Acceptance, Questions and assumptions, Out of scope;
- for a chore, also Category, Invariants and Checks;
- any section the repository requires, Materials apart, wherever it sits.

Outside are Materials, title, other frontmatter, canon's approval line and the one Source: line above the first section. Any other line starting Source: or Approved: outside Materials is contract text, judged like the rest.

Every `--digest`, `canon briefs get --body`, author records, dashboard and chore review share one digest.

Unapproved briefs cite no code; planner guides say PRD only.

## User flow

1. F1 The user sees a reviewed or approved brief → edits outside the contract → both stand.
2. F2 The user sees such a brief → edits a contract section → both are void, naming the section.
3. F3 The planner sees a brief with no approving review, approval or sign-off → edits it → ==**no verdict turns stale.**==
4. F4 The user sees earlier-canon records → upgrades → each stands if its contract is unchanged.
5. F5 The planner sees a draft citing code → runs `canon briefs check` → it blocks.

## Step detail

### F1 Outside edits

Line endings, blank lines, wrapping (no added space in Japanese or Chinese) and repeated spaces are ignored. List items, subheadings, table rows, quotes and nesting count; fenced code is compared as written.

==**Any other contract difference voids, down to punctuation, emphasis, a comment or list order.**==

- Moving text to or from Materials and removing or renaming sections change the contract; reordering them does not.
- A `##` heading neither kind-defined nor repository-required, such as a chore's own in a feature brief, joins the section above. Outside a contract section it blocks a draft; no waive clears it.
- Korean briefs keep English headings. External-plan briefs follow these rules, plan file unbound. Under two known sections, a brief stays bound whole.

Approving reviews and approvals record the touches read. No later touches edit widens a delegation or releases a workflow trigger; the refusal names the value. Once a person or delegate approved, only a new approval accepts a changed list; a plan review never replaces the touches an approval read. Before that, an approving review accepts it.

### F2 Contract edits

Evidence add, ship and reopen refuse with BRIEF_APPROVAL_STALE, delegated approval needs a new plan review, and chore reviews stop counting. Refusals, `canon briefs get` and `canon status` name the changed sections or kind, JSON too. Restored text restores both.

### F3 Before sign-off

The next round reads current text; findings bind only the contract reviewed. Contract edits still need a new author record. After a revise over non-contract text, the reviewer closes the findings and records the next round, which `canon status` names.

### F4 Older records

A 0.61 record holds a whole-file digest; an unchanged file needs no history. Otherwise canon searches reachable commits for a matching brief; an equal contract stands, with that version's touches. Upgrading rewrites nothing.

Failure: an uncommitted, squashed or unfetched version leaves the record stale, perhaps only in CI, as unrecoverable; the user fetches history or records anew.

### F5 Code citations

Every section but Materials is judged whole: body, subheadings, table cells, comments and fenced code. The prose.code-citation rule blocks in every language; no waive clears it.

In code spans, fences and plain text, file names, paths (line numbers or not), dotted, snake-case or camel-case names and names with parentheses count. Only a plain-text camel-case word without parentheses passes, like GitHub, for the plan reviewer to judge.

A name the user types or reads, file-like products such as Node.js included, passes only when listed on one `User names:` line in a contract section. The approver signs it with the contract; reviewers judge each name. Never listable: a path with a line number, or with a directory and a programming-language extension canon lists. Data files such as exported reports are listable.

Canon's own file names (such as canon.yaml), settings keys, commands, options and error codes pass unlisted.

Approved or shipped briefs skip this and the heading blocker; existing waives still work.

Failure: a draft's waive naming the rule is reported as brief.waiver-invalid. After an edit voids an approval, the whole brief must pass.

## Acceptance

- F1: after approval, edit Materials and rewrap; evidence, old `--digest` and dashboard work. Failure: a dropped deletion value still refuses delegation, a dropped path still requires its workflow.
- F2: change a number, reorder flow items, rename Out of scope. ==**Each refusal names the changed sections.**== Failure: after approval, a Source: line added under Acceptance voids both; an outdated `--digest` gets RELAY_DIGEST_STALE, naming no section and writing nothing.
- F3: after a revise over a waive alone, an approving round records on that digest. Failure: a contract edit gets the old digest refused.
- F4: an unchanged 0.61 record stands without history, a Materials-edited one with it. Failure: a shallow clone reports the text unrecoverable.
- F5: a listed export path with a directory passes; unlisted, it or a fenced snake-case column blocks, waived or not. Approved citing briefs pass. Failure: a listed program source path blocks.

## Questions and assumptions

Assumed:

- chore sections are contract, else approved promises could change;
- the User names line, signed and reviewed, is no waiver;
- pre-upgrade `--digest` values are refused;
- old canon reads new records as stale, so installs upgrade together;
- the guides keep the touches key.

## Out of scope

- Keeping approval across a contract edit.
- Rewriting old briefs or waivers.
- Narrowing chore approval evidence (monotide-haus/canon#130).

Approved: journey 2026-12-22T12:21:18Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAEV020BFC7DP2PF6TY9507T)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAEV020BFC7DP2PF6TY9507T) (code tree 3b81b2600c6bc8ff9553eedb205af69936d935bc) (brief sha256:d412ac41a8abb8a51370dbc105d5d4f6baca23d1a3b9c3ff5b0848d75adbcc66)
