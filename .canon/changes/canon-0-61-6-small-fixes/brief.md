---
kind: feature
touches: []
---
# Eight small fixes of 0.61.6

Source: `monotide-haus/canon#391`, `#312`, `#320`, `#353`, `#358`, `#365`, `#380`, `#352`.

## Intent

canon can act on a ship it cannot prove, drop a newer divergence record, omit who approved, and name the wrong cause or next step.

## Desired outcome

==**canon acts only on what it can prove, keeps the newer record, and names the real cause and next step.**==

## User flow

- F1: ==**A planner sees a blocker back on a change not proven shipped → gets a new brief review → it is settled.**==
- F2: A reader compacts or migrates → the newer divergence record stays current.
- F3: An orchestrator approves under a delegation → the record names its session.
- F4: A user is refused an unreadable approval file → restores read permission → retries.
- F5: A user is refused an unreadable ledger directory → restores access → retries.
- F6: A second verifier of a failed round is refused → stops.
- F7: A reader of a clean gate sees that open changes were not judged → checks one.

## Step detail

### F1 Only a proven ship

This replaces Step 4 of F2 of the approved brief `canon-0-61-4-brief-findings`.

Step 1: ==**Only a ship canon can prove lets an approving review of an older text settle the blocker.**==

Step 2 (failure): When canon cannot tell, the change counts as not shipped: a review of the current text, or new evidence, settles it. `canon gate check` reports `open-blocker` and, where an older approval exists, why the ship cannot be told. `canon changes drop` still refuses such a change.

### F2 The newer record

Step 1: Two divergence records of a scenario can share a run and round. The newer by time is current in `canon ledger compact`, `canon migrate`, `canon gate check` and `canon divergences list`.

Step 2 (failure): A newer record that an earlier version archived is not moved back. Moving its file back into the ledger makes it current, and it stays.

### F3 The approving session

Step 1: A delegated approval stores the approving session.

Step 2 (failure): The session that wrote any version of the brief is refused, under any actor name, with `DELEGATION_REQUIRED` (`SELF_APPROVAL`). Where the harness names the session, another label is refused with `INPUT_INVALID`.

### F4 The approval file

This covers `canon subjects move` into or out of `shipped`, and `canon briefs approve`, delegated or not. `canon gate check` and `canon policy get` give the same advice.

Step 1: With read permission restored, the command uses the approval already there.

Step 2 (failure): An unreadable file is refused with `POLICY_APPROVAL_DENIED`. The hint says to restore read permission and retry, never to approve again. `POLICY_APPROVAL_CORRUPT` (restore it, or a person approves) and `POLICY_APPROVAL_UNAVAILABLE` (retry) keep their meaning. A delegated approval now answers these, not `DELEGATION_REQUIRED`.

### F5 The ledger directory

Step 1: With access restored, the command runs as before.

Step 2 (failure): A directory that cannot be listed is refused by its cause, and the message names it. Reviews, findings and `canon gate check` answer `REPO_DENIED` or `REPO_UNAVAILABLE`, as today. `canon export` and `canon purge` answer `RETENTION_STORE_DENIED` or `RETENTION_STORE_UNAVAILABLE`, not `RETENTION_STORE_INVALID`.

### F6 The second verdict

Step 1: The first verification of a round is recorded as today.

Step 2 (failure): After a fail, another is refused as today (`WORKFLOW_STEP_CONFLICT`, `WORKFLOW_STEP_OUT_OF_ORDER`). The message says the round already ended in a fail and nothing more is needed. The hint does not ask the verifier to record the step done.

### F7 What the gate judges

Step 1: The workflow guide names the changes whose steps `canon gate check` judges:

- the one given with `--change`;
- the governing changes of shipped subjects;
- those in the `--diff` range, when a workflow trigger matches it.

Closed changes are not judged.

Step 2 (failure): A plain `canon gate check` adds one advisory line for unjudged changes that are not closed, have a workflow event and would fail under `--change`. It gives the count, up to five ids, and names `--change`. Exit status and violations do not change.

## Acceptance

F1:

- With a proven ship, an approval of an older text settles the blocker.
- ==**Failure: where the ship cannot be told, the blocker is reported with the reason, until an approval of the current text.**==

F2:

- With equal run and round, the newer deferred record stays in the ledger after compaction, and the gate reports no gap.
- Failure: the same holds whichever file name sorts first.

F3:

- A delegated approval by another session stores that session.
- Failure: the writer's session is refused under another actor name, and under another label with a harness variable.

F4:

- With permission restored, the command succeeds and the file is unchanged.
- Failure: all three calls give the same code and hint, and `canon gate check` and `canon policy get` do not advise a new approval.

F5:

- Failure: with an unreadable review directory, a review write and the gate answer `REPO_DENIED`, and export `RETENTION_STORE_DENIED`.

F6:

- Failure: after the first verifier fails a round, the second reads that nothing more is needed, and nothing is written.

F7:

- The guide names the three kinds of judged change.
- With an open change holding a pending step, plain gate check exits 0 and prints the line, in JSON too.
- Failure: with every step settled, or with `--change`, there is no line.

## Checks

- ==**The test of a refused review cap configuration fails on an empty or null `error.field`: the field must be absent.**==

## Questions and assumptions

- Upgrading can bring back an `open-blocker` where the ship cannot be told. In a shallow clone, `git fetch --unshallow` may prove it.
- F3: a differing label is already refused under a harness variable; this adds the record.
- An advisory line is added because a reader of "clean" does not open the guide.

## Out of scope

- A writer or approver with no harness variable, who can pass under any label (`#379`).
- Recording a second verdict of a failed round.

Approved: journey 2026-12-23T04:02:02Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAGGY6EGERE08MCX8QD38N0B)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAGGY6EGERE08MCX8QD38N0B) (code tree 242159a5e66351d7ae68c014c7b8081923d3e6e5) (brief sha256:028fc17ab42f007abd9edb92b4b94e032d195afb722b7e4395d7e4f764a3c608)
