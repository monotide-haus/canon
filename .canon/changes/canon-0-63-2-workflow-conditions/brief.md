---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "three reports, one of them answered by two shapes of one condition, and what existing files keep meaning"
---
# A step says when it is not needed, and a waiver can cover one pull request

Source: `monotide-haus/canon#329`, `#372`, `#371`.

## Materials

| Design sentence | This brief | Difference and why |
|---|---|---|
| "a completion MUST be backed by the evidence set required by its policy and risk tier; absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure." ([Completion evidence](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1, F2 | A step that is not needed has no record of its own. The record that decided it is the evidence, and status names it. |
| "A waiver discards no record." ([The 0.62.3 brief](.canon/changes/canon-0-62-2-workflow-demands/brief.md)) | F5 | none: a waiver for one pull request discards nothing either. |
| A job whose condition is false is reported as skipped and blocks nothing ([GitHub Actions](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-jobs-with-conditions)); a task left out by its condition is marked skipped ([Argo Workflows](https://argo-workflows.readthedocs.io/en/latest/enhanced-depends-logic/)) | Adopted: canon settles the step itself | Neither asks anyone to write the skip down. |

Counted on 24 December 2026 in one other large repository, all branches: 334 changes, 113 skipped steps and 159 waivers. This repository has no workflow.

- 109 skips say only that the change took the other path: a step recording "no screen change" was done. They sit on 12 changes, and F1 would ask for none of them. No step of the screen path was done on any of those. The other 4 skips are judgements and stay.
- 23 of 73 changes hold a pre-review receipt that says the screen changes for people. No recorded skip of a screen step contradicts one, so the reported case is not in these records.
- F5 removes no waiver. 7 waivers on 4 changes name a slice; the new form is for those. 15 others say their change touches no file of the requirement, which 0.62.3 already made needless.

## Intent

User names: `workflows done`, `workflows skip`, `workflows waive`, `workflows status`, `workflows check`, `gate check --diff`, `notNeededWhen`, `--one-pr`, `waived_once`, `separate`.

A workflow lists steps that every change must settle, though some changes need only one of two paths. Today those steps are all marked skippable, and a person writes each skip by hand. A skippable step can also be skipped when an earlier receipt says it is needed. And a waiver covers its change for good: the last slice of a change passes on the waiver signed for the first.

## Desired outcome

==**A check asks the steps that a change's own records say it needs, and a waiver can be limited to the pull request it was signed for.**==

A workflow with no condition and a waiver without the new option behave as today.

This must fail: a change does one screen step and then records that it has no screen change. The check still asks for the other screen steps.

## User flow

1. F1 The author of a change that takes another path records the step of that path → ==**the steps it replaces are settled, with nothing more to write.**==
2. F2 A receipt says a step is needed → the author tries to skip it → canon refuses and names the record that says so.
3. F3 A workflow author writes a condition → `workflows check` says whether it can ever be answered.
4. F4 Anyone reads the progress of a change → each step left out shows the record that decided it.
5. F5 A role waives a requirement for one pull request → the next pull request that edits those files is asked again.

## Step detail

### F1 One path instead of another

- A step may name another step of its workflow in `notNeededWhen`. Once that one is done and verified, this step is not needed.
- A step that is not needed counts as settled: for later steps, for a requirement and at shipping.
- ==**The two paths never both close.**== The named step replaces others only if none of the steps that name it was ever recorded done.
- Once one of them is recorded done, the named step is not needed in turn, with nothing declared on it.
- Recording either side late is accepted and says what it does: a late replacement closes nothing, and a late step brings the whole path back.
- Records merged from two clones that hold both sides ask for the whole path.

### F2 Needed or not by a receipt

- A step may instead name an earlier step, a key and a value. It is not needed when every receipt of that step holds that value under the key.
- Its receipts are the artifacts, the checked files, of its current done and of the verifications that count.
- When in doubt it is needed. That covers a step not yet done, reopened or unverified, another value, a missing key and a changed file.
- A needed step is skipped only if it is also marked skippable. Otherwise the refusal names the event whose receipt asks for it.
- A skip written while the step was not needed does not settle it after that changes.

### F3 Checking a definition

- A step has at most one condition. It may also be skippable, which then speaks for a skip by hand while the step is needed.
- The named step exists, has no condition of its own, and never waits for the steps that name it.
- With a key, the named step comes first and already requires that key in an artifact.
- A condition that can leave out a step with verification, roles or a place in `separate` draws a warning: one record can then remove an independent check.

### F4 Reading progress

- `workflows status` shows such a step as not needed, with the deciding event. Recording and `gate check` read the same answer.
- Not needed is a status of its own, in text and JSON. It is never shown or counted as done.
- When the deciding record is redone, the answer is read again, so a step can become needed later.

### F5 A waiver for one pull request

- `workflows waive` takes `--one-pr`, and canon says at once what the waiver will not cover.
- The record names the requirement in `waived_once`, not where a lasting waiver names it.
- A check of a pull request counts it only when the pull request adds it. It then answers the whole pull request, like any waiver.
- An older one answers nothing that the pull request's files raise. The report names it and asks for a new answer.
- It still stands for the files the change's brief lists.
- Without a pull request range, and at shipping, it counts like any waiver.
- A waiver without the option still covers its change for good. Recording a limited one beside it says that the older one still applies.

## Existing files and records

- A workflow file without the new field means what it meant. A published version never changes, so a condition needs a new version.
- Changes keep the version they started on, with its hand skips.
- Every recorded skip and waiver reads as before. Nothing is rewritten.
- An older canon refuses a definition that has the field, so a repository upgrades every pipeline first. It does not count a limited waiver, so it asks again, after the merge too.

## Acceptance

- F1: ==**the replacing step is done and the check asks none of the replaced steps.**== Failure: with one replaced step already done, it asks for all of them.
- F2: every receipt says no screen change and the screen step is not asked. Failure: one of two receipts differs, its skip is refused and the check asks for it.
- F2: a redone review that changes its answer asks for the step again.
- F3: a condition naming an unknown step, or a key no receipt must hold, is reported. A condition over a verified step is warned about and passes.
- F4: status names the deciding event for each step not needed. Failure: one listed or counted as done.
- F5: the pull request that adds the waiver passes. Failure: the next one that edits those files fails.
- F5: a later slice that edits none of them is not asked for that workflow. An older canon still asks.

## Questions and assumptions

- Decision: canon settles a step that is not needed. The reports ask to accept a skip only under the condition; that keeps every hand record, 109 here. Overrule if each must still be signed.
- Decision: one condition per step, of two shapes. Expressions were rejected: two shapes cover the three reports, and every reader must answer alike.
- Decision: the limit on a waiver is chosen when recording it. Limiting every waiver was rejected: it would fail checks that pass today.
- Decision: an older canon asks again for a limited waiver. Reading it as lasting was rejected: it would pass what the role did not sign.
- Assumption: at shipping a limited waiver counts, because each pull request was checked on its own.

## Out of scope

- A waived workflow that a scale level, a brief or its own records still ask for stays asked, as 0.62.3 decided.
- A condition on a step of another workflow. 3 of the 23 changes above also closed another workflow as having no screen change.
- Combining conditions, and comparing anything but equality.

Approved: journey 2026-12-23T18:47:36Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAJ3HK8B6A4J8TN62R18W40J)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJ3HK8B6A4J8TN62R18W40J) (code tree 6f60cde54f46c98684258dae5837bb2a3f45b020) (brief sha256:a79e309de212ec8573aec82fce74a57ee78e540ff7e29e56fb132d0887f9c53a)
