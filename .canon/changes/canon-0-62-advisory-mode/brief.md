# Advisory mode: process checks warn for a limited time

Source: a request of dogfooding repositories.

## Intent

- A dogfooding repository wants canon to record and report, not to hold back writes and merges.
- Most checks have no way out: the merge fails, and a write waits for the missing step.
- What protects the truth of a record, and who may act, must not loosen with it.

## Desired outcome

==**A repository says in its approved policy that process checks only warn, until a date at most 30 days away. What canon lets through this way stays visible, and after the date everything blocks again by itself.**==

A repository that does not write the key behaves as before.

## User flow

- F1: A person writes `advisory` with an end date and a reason → approves the policy → the mode is on.
- F2: CI runs the gate check under the mode → it exits 0 and lists every process problem as a warning.
- F3: ==**An agent makes a write that a missing process step would refuse → the write is made, warns, and the record says so.**==
- F4: An agent moves a subject to `shipped` → it moves → the record says what was let through.
- F5: The end date passes → checks and writes block again → what was shipped under the mode is asked for again.

## Step detail

### F1 The switch

Step 1: The policy takes one new top-level key, `advisory`, with two required values: `until`, a date, and `reason`, one line. The mode lasts through that day in UTC.

Step 2: ==**The mode is on only while the policy in force is the approved one**==, and `until` is at most 30 days after the day of that approval. `canon status` shows the mode, its date and its reason.

Step 3 (failure): With the policy unapproved or changed, the approval unreadable, or the date passed, everything answers as without the key. The gate check says why the mode is off.

Step 4 (failure): A missing or unknown value, a blank reason or a text that is no date fails the gate check and cannot be approved. A date more than 30 days ahead cannot be approved either.

Step 5 (failure): Approving a brief never approves a policy that newly declares or changes `advisory`, and a delegated approval never does. `canon policy approve` does.

### F2 The merge check

Step 1: The first line says that the mode is on, until when, why and how many warnings. Each process problem follows as today, marked as a warning.

Step 2: With `--json`, warnings are a list of their own, shaped like violations, with the mode's date and reason. The violations list holds only what fails, so each is counted apart.

Step 3 (failure): A problem of the integrity or authority class fails the check as today, with or without warnings beside it. A check that examined nothing still does not pass.

### F3 Writes

Step 1: Evidence, reviews, findings, workflow steps, scenario retirement and a task's checkbox are made when only process reasons stand against them. Each is a warning with the code and hint of the refusal.

Step 2: The record itself says it was made under the mode: until when, under which policy and past what. A checked task says so on its line. Other writes carry no note.

Step 3 (failure): With any integrity or authority reason the write is refused as today and nothing is written, also when a process reason stands beside it.

Step 4 (failure): `--override-reason` works as today. What it waives is recorded as an override, not a second time as the mode's.

### F4 Shipping

Step 1: A move to `shipped`, or a reopen, is made when only process reasons stand against it. The record says so as in F3, and the move warns each reason.

Step 2 (failure): A move the status chain does not allow, a refuted audit, a missing bound file or a changed policy refuses it as today.

### F5 After the end

Step 1: No record is rewritten or deleted. Checks and writes answer as without the key, from what the records say now.

Step 2 (failure): A subject still `shipped` by a move made under the mode is held to the ship guard again. The gate check fails on each missing thing until it is added, or the subject is reopened and shipped normally.

Step 3 (failure): A step skipped, or done without its evidence, under the mode is a violation again while it is the step's latest record.

Step 4: The gate check keeps counting the marked records.

## Acceptance

- F1: ==**without the key, and with it unapproved, changed or past its date, exit codes and refusals are those of today.**== A date 31 days after the approval leaves the mode off.
- F2: with one missing review and one corrupt record the check exits 1 with one violation and one warning. After the repair it exits 0 with the warning.
- F3: evidence for an unapproved brief and a step done out of order are written, warn their codes and carry the note. A self-verification is still refused.
- F4: a subject with a missing review moves to `shipped`, and its record names what was let through.
- F5: with the date passed, the check fails on that shipped subject until the review exists, and no record file changed.

## Questions and assumptions

- Assumption: one switch, no list of checks. Rejected: a level per check.
- Assumption: the switch is policy, so a person decides it. Rejected: an option, variable or configuration an agent could set.
- Assumption: a later date needs a new approval. Rejected: a mode without end.
- Assumption: shipping is allowed, where the hold is felt most. Rejected: keeping it closed.
- Assumption: process means a true record with a step missing: brief approval, review, blocker, round cap, workflow order, evidence, a divergent verdict, scenario case, reference.
- Assumption: integrity is never softened: a warning would leave a false or unreadable record that later readings build on.
- Assumption: authority is never softened: a warning lets someone act without the right, and seeing it later does not undo it.
- Assumption: approving and checking a brief are unchanged: nothing waits for them under the mode.
- Assumption: an older canon fails on the unknown key and cannot approve it, so CI is upgraded first.
- Assumption: an older canon reads a marked record as a normal one and keeps the note. Rejected: a new record format, which would make it reject the ledger.

## Out of scope

- Softening integrity or authority.
- A new per-check override.
- Turning it on anywhere.

Approved: journey 2026-12-23T05:09:41Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAGMHZG3JK2JEBT6DKK15EFD)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAGMHZG3JK2JEBT6DKK15EFD) (code tree 3552a9ae282539d645ed2d1dea4a289ed67dbc70) (brief sha256:99e7d2a31fadbb5534b84023290501eb1fe66d661939e961547d91b041662385)
