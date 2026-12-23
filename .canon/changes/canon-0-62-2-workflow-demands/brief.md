---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "four reported problems with one cause, each with a success and a failure path"
---

# A pull request is asked for a workflow once, and only of a change that can take it

Source: monotide-haus/canon#381, #347, #334, #326.

## Intent

A repository can require a workflow for changes to some files, and let named roles waive it. The pull request check then asks changes that cannot or need not answer:

- Each change of a pull request is asked for each required workflow. One group of eleven changes needed 35 extra waivers.
- A change of a shipped subject is silently not counted. canon accepts its waiver, and the check then says no change was found.
- A step that receives work from another workflow asks for a handover, even when the change never entered that workflow. The step cannot start.
- After a waiver, recording the handing step to get the handover brings the waived workflow back in full.

## Desired outcome

==**A check passes only when each requirement raised by the changed files was answered on a change of this pull request.**==

- One waiver, or one change with every required step done, answers a requirement for the whole pull request.
- An answer already there before the pull request never releases another change.
- A change whose brief lists a required file answers for that file itself.
- A change finished on the default branch is not opened again.
- A handover is asked for only on a change that follows a handing workflow, and never after a waiver of one.

This must fail: a change delivered in slices holds a waiver from an earlier slice. The next pull request adds a new change that edits a required file, and nobody records anything. The report names the new change.

## User flow

1. F1 The author of a pull request with several changes sees a requirement reported → answers it on one change → ==**no other change is asked for it.**==
2. F2 The author of a change with unfinished work of its own sees it still reported → finishes it or waives it → the report goes away.
3. F3 The author who merged the default branch, or edited a finished change, sees no demand on those → answers for the pull request's own work → the check judges that alone.
4. F4 The author sees a change of a shipped subject named as not counted → opens a new change or reopens the subject → the records count.
5. F5 A role records a waiver or a scale judgement → reads at once what it will not do → records where it counts.
6. F6 The author of a receiving step, outside the handing workflow, records it without a handover → canon accepts it → the workflow has started.
7. F7 A role waives a workflow that hands work on → the author records the receiving step without a handover → the check asks no step of the waived workflow.

## Step detail

### F1 One answer for the pull request

- The changes of a pull request are those whose brief or workflow records it touches, without closed or shipped ones, as before.
- A change answers a requirement with a permitted waiver, or with every required step done or allowably skipped. Two changes cannot share one answer.
- ==**A requirement is met when a waiver or step recorded by this pull request completes an answer on one change.**==
- Older answers meet it only when some change has one and none that still owes it lacks one. This is the result of today.
- A new waiver therefore speaks for every change of the pull request that does not list the file.
- An unmet requirement is reported on each change that owes it. The report says one answer is enough, and names an older one that covers its own change alone.
- Naming one change to the check judges that change alone, as before.

### F2 What a change still owes

- It owes what it started: a recorded step or scale judgement, or a workflow its brief or records name. A waiver is not a start.
- It owes the requirements raised by files its own brief lists.
- With neither, it owes nothing once another change has answered.
- A change that waived every raised requirement is asked nothing, as before. The move to shipped asks everything it asks today.

### F3 The default branch

- A pull request begins where its branch left the default branch of origin, as the clone records it. What a later merge of that branch brought in is not part of it.
- A repository with no origin, or a range that already ends on the default branch, is read as given.
- With an origin and no recorded default branch, each change answers for itself, as today. The report gives the command that records the branch.
- A change is finished when it was there before, with recorded steps and none open, and the pull request records nothing on it. Editing its brief asks nothing of it.
- A requirement with no change left to ask is still reported once. The report names the finished changes: a record on one, or a new change, answers it.

### F4 Changes of shipped subjects

- Their records count only in the pull request that adds the change.
- An unmet requirement names each change left out for this reason, with its subject.
- It offers a new change under the subject, or reopening it, instead of advising records the pull request already has.

### F5 Said when recording

- On a change of a shipped subject, a waiver or scale judgement is recorded with a warning that says when it counts.
- A waiver says that it answers for the whole pull request.
- A waiver warns when the change already recorded steps of a required workflow: those stay asked.

### F6 The handover

- A change follows a workflow when its scale level or brief asks for it, or it has a record of it. A waived requirement does not count.
- A receiving step's first record asks for a handover only when the change follows a workflow that hands to it. The refusal lists only those.
- A handover that is given is checked as before, also when it comes from another change.

### F7 After a waiver

- A workflow is waived for a change when a waived requirement names it, and no scale level, brief name or other requirement asks for it.
- A step that a waived workflow hands to asks for no handover. This holds even when another followed workflow hands to it too, so two that hand to each other can start.
- A waiver discards no record. A workflow with records stays asked in full, failed verifications included, and the report says why.

## Acceptance

- F1: one waiver, or all steps on one of two changes, gives a clean check. Failure: no answer, or steps split between them, fails.
- F1: an older waiver on one change does not cover a new change. A new change that lists the file is reported although another answered.
- F2: ==**a change with no workflow record passes after another answered.**== Failure: its own started, unfinished workflow is still reported.
- F3: merging the default branch adds no report, and a finished change is not asked again. Failure: a required file with only unanswering finished changes is reported.
- F3: with an origin and no recorded default branch, one waiver does not cover another change.
- F4: a new change, or a reopened subject, gives a clean check. Failure: a waiver on a shipped subject's change leaves the report, which names it.
- F5: recording there succeeds with a warning. Failure: a refused waiver writes and warns nothing.
- F6: a receiving step outside every handing workflow is recorded. Failure: inside one it is refused without a handover, and with a wrong or outdated one.
- F7: waive, record the receiving step, and the check asks no waived step. Failure: a handing step recorded earlier keeps that workflow's open steps and failed verifications.
- F7: a scale level that also asks for the workflow keeps the handover required.

## Questions and assumptions

- A waiver now answers for the whole pull request; until now it spoke for one change. An extra option to cover others was rejected: one waiver would still not clear the reported case. So was listing each change's own files, which every change would have to keep. Overrule if a waiver should stay with its change.
- canon trusts the range for a shared answer only as F3 says. Trusting every range was rejected: an outdated start would let another pull request's waiver pass this one. A pull request into another branch must start its range at the merge base.
- A waiver frees the receiving step and releases no recorded step. Releasing the later steps was rejected: one signature could discard a failed review, and a workflow can hand over from several steps. A change that already recorded the handing step stays asked.

## Out of scope

- A waiver for one pull request only (#371).
- Deciding which change edited which file.
- Records written in two copies at once, and how the check replays them (#348, #361).
- Refusing workflow definitions whose steps wait for each other.

## Materials

- [Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence): a missing answer stays a visible failure.
- [The brief that introduced requirements and waivers](.canon/changes/canon-0-59-workflow-gates/brief.md).
- Counted by reading files on 2026-12-23. This repository has no workflow. One other large repository holds 157 waivers on 68 changes and 36 handovers, none across changes.
- One case passes today and will fail: a pull request with no change of its own that passes only on changes a merge brought in. That repository's pipeline already starts at the merge base, so it has none.
- Its pipeline gets the one-answer rule only if its checkout records the default branch.
- There, 15 changes with a waived requirement and recorded handing-workflow steps are asked as before.

Approved: journey 2026-12-23T13:48:09Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHJ4ZQ6VVGF13E0B1EQXTB1)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHJ4ZQ6VVGF13E0B1EQXTB1) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:333f616c459b7d4ec21c28a36f7d3d11a7b8de8642e1ddf85d0218ea1eecf83f)
