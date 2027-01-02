---
kind: fix
touches: []
---

# Stop fewer works for what is not theirs

## Problem

Five checks stop work that is in order.

- A feature file saved with its title and no scenario yet fails the gate of every pull request of the repository (#572).
- Where every actor of a stage has a receipt schema of its own, a second allowed actor cannot hold a work the first one sealed, so nobody else can hand it on (#565).
- A repository that requires the check `canon` cannot use GitHub's merge queue: the queue waits for the check on a commit of its own, and the server posts on the heads of pull requests alone.
- A repository that asks every record for its workflow step refuses the results of a whole suite run in CI, which belong to no step of one change. So evidence that names a test that moved cannot be recorded again from CI.
- A reviewer who corrects a verdict on a brief nobody edited takes a new review round. The correction then counts against the limit of three, and the change needs the signature of a person.

## Fix

- ==**A feature file with no scenario yet is left out of the index and named.**== It fails the gate of the change that holds it, and is a warning elsewhere. A file that lost the scenarios the index has is refused as before. Any other broken file still stops its root, and the gate names the files.
- An entry of `require_receipt_schema_by_actor` takes `hold_schemas`, further schemas with which the actor may hold the stage. It cannot seal one of them.
- `canon works hand` and `canon workflows done` say early what the next stage and the step `build` will still ask for. They refuse nothing new.
- The server judges the commit the queue builds for a pull request as it judges that pull request, and posts the same check there. It posts no success when the branch names no open pull request or the gate cannot run.
- A server takes `canon evidence add-all --from-ci` without a workflow step from a CI job whose identity it checked. Every other record still needs one.
- A plan review above the highest round is refused while the text is the one that round read, unless it names the decision of a person. The refusal gives the round to record it in, where the earlier review is kept.
- The request log says whether an answer about works was kept.

## Verification

- Tests through the real binary: a feature without a scenario beside another change and in its own, an emptied file, holding with a schema the actor cannot seal, a batch of a CI run without a step beside one that is not from CI, and a verdict corrected on the same text.
- Tests of the server: a queue commit whose pull request passes and one whose does not, a branch that names no pull request, and the log of a repeated read.
- ==**The full test suite, and the gate of this repository.**==

Approved: journey 2027-01-02T06:09:07Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MBAG6Q280G3W765RVWWX8CVW)" (delegated to orchestrator brief-approver-0859 under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MBAG6Q280G3W765RVWWX8CVW) (code tree 2183935757d8f039a77f5d5e74dcdf188a9bc2f7) (brief sha256:aeb43677f4a5b66fdfff21075f6024cf2819e55550eb88430616c041e8508bf8)
