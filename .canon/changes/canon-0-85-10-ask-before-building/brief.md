---
kind: fix
touches: []
---

# Ask for a receipt before the builds of one repository

## Problem

- A repository that records the works of many others can ask for a receipt before a build starts, but only for every build of every repository at once. A team that wants one product's design chapter compared before its builds would stop the builds of all the others too. Today the receipt is asked for at the merge alone, when the code is already written.
- The guides say a round past the limit is refused. Since 0.85.5 it is recorded with a warning, and the merge, a delegated approval and shipping are what refuse.

## Fix

User names: for_repositories, work_kinds, --for-repository, --surface

- ==**A receipt can be asked for before the builds of one repository alone.**== A profile of `workflows.work_stages` takes `for_repositories`. Its `work_kinds` then activate it only for a work that names one of them with `--for-repository`. Without the setting nothing changes, and `--surface` still names a profile directly. The setting without `work_kinds` is refused, for it would narrow nothing.
- The guides say what happens to a round past the limit.

## What this does not stop

- A build opened as a `fix`, or for a repository the work does not name. The merge still asks for the receipt there.
- A review numbered wrongly. A round past the limit is recorded as today, whatever its number, and needs the decision of a person (#576).

## Verification

- Through the real binary: a build for the repository without the receipt, with a wrong one and with a right one.
- A build that names two repositories, a build of another one, and a `fix` of the same one.
- ==**The full test suite, and the gate of this repository.**==

Approved: journey 2027-01-02T10:49:34Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MBAZYF3WVWGV8KQYZVFVDBFT)" (delegated to orchestrator secretariat under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MBAZYF3WVWGV8KQYZVFVDBFT) (code tree 913eb874813c495c5935a0a9a126161aa81bd46c) (brief sha256:876db069907fd1c9f74f70dfd73f289efcc58d1e866f02323c6d6cf88ba1cf30)
