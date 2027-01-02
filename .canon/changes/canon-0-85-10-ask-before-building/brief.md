---
kind: fix
touches: []
---

# Ask for a receipt before the builds of one repository, and number the first code review 1

## Problem

- A repository that records the works of many others can ask for a receipt before a build starts, but only for every build of every repository at once. A team that wants one product's design chapter compared before its builds would stop the builds of all the others too. Today the receipt is asked for at the merge alone, when the code is already written.
- The plan rounds and the code rounds of a change are counted apart. A reviewer who goes on from plan round 4 and records the first code review as round 5 puts the change past the limit of three, and nothing but the signature of a person clears it, though no code round came before (#576).
- The guides say a round past the limit is refused. Since 0.85.5 it is recorded with a warning, and the merge, a delegated approval and shipping are what refuse.

## Fix

User names: for_repositories, work_kinds, --for-repository, --surface

- ==**A receipt can be asked for before the builds of one repository alone.**== A profile of `workflows.work_stages` takes `for_repositories`. Its `work_kinds` then activate it only for a work that names one of them with `--for-repository`. Without the setting nothing changes, and `--surface` still names a profile directly. The setting without `work_kinds` is refused, for it would narrow nothing.
- A first code round numbered past the limit is refused before it is recorded, and the refusal names round 1. A later round past the limit is recorded as today, and so is a first one that names the decision of a person. Rounds may leave numbers out, since a code review that found nothing records none.
- The guides say what happens to a round past the limit.

## What this does not stop

- A build opened as a `fix`, or for a repository the work does not name. The merge still asks for the receipt there.
- A round already recorded under the wrong number. It still needs the decision of a person.

## Verification

- Through the real binary: a build for the repository without the receipt, with a wrong one and with a right one.
- A build that names two repositories, a build of another one, and a `fix` of the same one.
- A first code review numbered 5, and a real fourth round after a recorded one.
- ==**The full test suite, and the gate of this repository.**==
