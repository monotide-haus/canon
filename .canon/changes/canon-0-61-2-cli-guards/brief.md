---
kind: feature
touches: []
---
# Refuse a workflow no change can finish, and answer a schema-spelled option

Source: `monotide-haus/canon#338` and `#343` (2026-12-21).

## Intent

- A workflow step can lead to two separate branches meant as alternatives. canon asks for every step, so when both hold a step that cannot be skipped, no change can finish honestly. `canon workflows check` calls this clean.
- `canon schema` names arguments in camel case, not as typed. An agent types `--workflowRole` and is not told which option it means.

## Desired outcome

==**canon refuses a new workflow whose separate branches are all required, and says which option a schema-spelled word means.**==

A version already locked in that shape keeps working and is reported.

## User flow

==**Both problems are fixed where they show.**==

1. F1 The author of a workflow sees two required separate branches → runs `canon workflows check` → it becomes a refusal naming the step, the branches and their required steps.
2. F2 An agent sees an argument name in `canon schema` → types it as an option → it becomes a refusal that names the right option first.

## Step detail

==**A locked workflow is never newly blocked.**==

### F1 Required separate branches are refused

Step 1: A step with two or more `next` steps splits into branches. An earlier step is one that every path from the first step to the splitting step passes. A branch holds every step reached from one `next` without passing the splitting step or an earlier step.

A branch that holds a terminal step, one with an empty `next`, is judged, even when it can also lead back to the splitting step. A branch with no terminal step is a loop, and so is a `next` to an earlier step. Separate branches share no step. A return to the same earlier step does not join them. The check reads the steps after `extends`.

Step 2 (failure): Two or more separate branches each hold a step that is not `skippable`. `canon workflows check` fails with exit 1, as for any other problem, and `canon workflows lock` locks nothing. The problem names the splitting step, those branches and their required steps, and two fixes: make a branch skippable, or join the branches.

Step 3: A version locked as it stands gets the same names as a warning, which asks for a new version file. The check exits 0 when nothing else is wrong, and the version is used as before.

### F2 A schema-spelled option is answered

Step 1: A typed option, with or without `=value`, that is the schema name of an option of the command is still refused as an unknown argument with exit 2. Nothing is written.

Step 2 (failure): On every command, the hint starts with the option to type, such as `--workflow-role`, and says the typed word is its `--input` key. The suggestions list it first.

Step 3: `canon schema` states how every option argument with an entry of its own is typed, in an extension member canon adds. A shared option states it in its shared entry. A positional operand states none. The paging arguments `limit`, `cursor` and `all` state none where they are listed by name only; each is typed as named.

Step 4 (failure): Any other unknown option is refused as today.

## Acceptance

==**Each refusal names what to change.**==

F1:

- Two separate required branches, not locked: `canon workflows check` exits 1 and names the step, both branches and the required steps. `canon workflows lock` leaves the lock file unchanged.
- Two required branches, one with a way back to the splitting step and an end of its own, not locked: refused the same way.
- These pass and lock: one branch wholly skippable; a loop to an earlier step; a required repair step that only leads back; required branches that join later.
- An extending workflow that creates the shape is refused; one that makes a parent's branch skippable passes.
- The shape already locked: the check warns and exits 0, a step can still be recorded, and a corrected new version locks.

F2:

- `canon workflows done` with `--workflowRole`, with or without a value: the hint and the suggestions lead with `--workflow-role`.
- On every command, each option typed by a schema name that differs from its spelling is answered with that option first.
- Every option argument with an entry in `canon schema`, shared ones included, states a spelling the command accepts; no operand does.
- `canon schema` for `skills list` still lists its paging arguments by name only, and each is accepted as named.
- A word that names no argument of the command is refused as today.

## Questions and assumptions

- Assumption: branches that meet again are a parallel split and are allowed. Alternatives that meet again look the same and stay with `#329`.
- Assumption: a branch that can end only by going back to an earlier step is a loop, as a repair step is. Alternatives drawn that way stay with `#329`.
- Assumption: separate branches that every change should finish are refused too; the author joins them.
- Assumption: the check reads the definition alone. Where each scale level selects one branch, a change can finish, yet a new version of that shape is refused. Its author joins the branches, or makes them skippable, which also lets the selecting level skip them.
- Assumption: a locked version is only reported, because refusing it would stop its use and also block locking its fix. None of the 97 versions in the team's workflow catalog at commit `136d2e36` would be refused or reported.
- Assumption: the refusal keeps its code and reason. The tool contract has no field for an option's spelling, so canon adds one.

## Out of scope

- Enforced exclusive branches (`#329`), and a deadlock made by `requires` alone.
- A positional operand typed as an option, and other misspellings.
- The time a write takes: `#336` and `#362`.

Approved: journey 2026-12-22T12:09:55Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAETCT0EKW77HSWAA3MZC4MV)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAETCT0EKW77HSWAA3MZC4MV) (code tree 3b81b2600c6bc8ff9553eedb205af69936d935bc) (brief sha256:67334ad13ac745086998944ba5ac24f0014e522cb07cc29e0f587e928985e258)
