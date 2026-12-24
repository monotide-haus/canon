---
kind: feature
touches: []
---
# two clones record, and the merge reads right

Source: git merges the workflow records of two clones without a conflict, and the gate fails later.

## Materials

| Design sentence | This brief | Difference and why |
|---|---|---|
| Two events of one change with one number, from two checkouts, "are refused at merge by `canon gate check`" (the 0.58 workflow brief) | Both are read, in one order | The number is a logical clock. A tie means written at once, and refusing it turns a harmless merge red. |
| A change's progress is computed from its events in the order of their numbers (the workflow guide) | The same, with the order inside one number stated | Ties were broken by time, and nothing said so. |
| A rule of roles fails the gate "when an event that settles a step now" breaks it (the workflow guide) | Every gate rule about a step's events is read that way | The gate kept its own reading and judged events that progress no longer counts. |
| Replicas order equal logical times by one fixed rule ([Lamport, 1978](https://lamport.azurewebsites.net/pubs/time-clocks.pdf); [git-bug's data model](https://github.com/git-bug/git-bug/blob/trunk/doc/design/data-model.md)) | Adopted, with rules by meaning ahead of time and id | A rule by time or id alone could let the lighter reading win. |

Part built: [Subsystem boundaries](ARCHITECTURE.md#subsystem-boundaries), the one set of replay rules that status, writes and the gate read.

## Intent

Two roles often record on one change from two clones, for instance two reviewers who verify one step within seconds. Both events take the next number, their files have different names, and the second push rebases cleanly. Later `gate check` fails, and each pair costs a deletion and a new record.

Read on this host: one repository holds 9 such pairs in one change, among 2,838 events of 380 changes. Two others hold no events. `gate check` fails all 9, while `workflows status` and `workflows check` say nothing. Seven pairs are events of different workflows, which change nothing for each other. Two are one step recorded done twice, hours apart.

## Desired outcome

==**Two clones that record and merge get one reading everywhere, and a merge that did no harm turns no gate red.**==

## User flow

1. F1 Two writers record in two clones and merge → every clone reads the events in one order → `workflows status` shows who did what.
2. F2 Both settled the same thing → the safer record counts and both are named → whoever wants the other records it with the printed call.
3. F3 A writer verifies a done → the verification counts for that done alone → a done recorded elsewhere waits for its own.
4. F4 The gate judges the change → it reads the events that progress counts → ==**one reading, one answer.**==

## Step detail

### F1 One order

- A new event's number stays one past the highest its writer saw, so two writers may take the same one.
- Events are read by number. Inside one number a skip comes before a done.
- Then verifications and first settlements come before what settles a step anew, and last the time written and the id.
- So what was recorded beside a new round of an earlier step is reopened by it.
- ==**A repeated number is no longer a failure.**== Nothing is renumbered and no record is rewritten.

### F2 Two records of one thing

- Of two scale judgements with one number, the heavier level counts.
- canon names a pair only where one record replaces the other: one step settled twice, or two judgements.
- `workflows status` lists both writers, which record counts, and the call that records the other instead. `gate check` says it as an advisory.

### F3 A verification names its done

- canon writes into a new verification the done its writer read. No argument is added.
- It counts only while that done is the step's current one. Otherwise status lists it, and the step waits.
- Earlier verifications name none and count as before.

### F4 The gate

- Rules on evidence, independence and sessions apply to the events that count now. An event reopened or replaced since is not judged.
- Rules about a single record, such as a waiver or a retirement, stay as they are.
- The changelog lists both changed answers: equal numbers, and a broken rule on an event that no longer counts.

## Acceptance

- F1: ==**two clones each record a step and merge; both show the same status, and the gate says nothing about numbers.**== Failure: a skip and a done at one number leave the step done.
- F2: both clones record one step done and merge; status names both and the call. Failure: two events of different steps are not named.
- F3: B's verification of B's done does not verify A's done that won the order. Failure: an earlier verification that names no done still counts.
- F4: an event that progress no longer counts raises nothing at the gate. Failure: a verification by the writer of the counted done still fails it.

## Questions and assumptions

- Decision: no new refusal and no agreement between clones. Renumbering before a push was rejected: no writer knows what is unpushed elsewhere.
- Decision: ids that cannot clash were rejected. The number says what a writer had seen; an id made from a clock does not.
- Assumption: an older canon reads a new verification, ignores the name and still fails equal numbers.

## Out of scope

- Writers who never saw each other and took different numbers: their order stays by number. Only a verification names what it read.

Approved: journey 2026-12-23T17:43:39Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHZVG941R1ZZ5HMEF1ATBFW)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHZVG941R1ZZ5HMEF1ATBFW) (code tree c31e7b53a6355d03730c0ff00fa8db5494fd9be4) (brief sha256:4dedf381853055b7a17a293ef4f4d43f74564758a90426d8bf6367297017f9a0)
