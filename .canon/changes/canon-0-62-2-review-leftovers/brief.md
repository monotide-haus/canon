---
kind: feature
touches: []
---
# Nine open points from the reviews of 0.62.0

Source: monotide-haus/canon#398.

## Intent

User names: `askedAgain`, `.gitignore`.

The reviews of 0.62.0 and of the 0.62.1 fix left nine small points. Five change what a user sees:

- A pull request check asks for a step of a retired workflow version, and recording it is refused without saying how to go on.
- A repository whose tracked files are all excluded from the code is told to commit, although it has.
- A design citation merged since the last fetch is answered with advice to merge it.
- A policy file that is no valid document is approved without a word.
- canon keeps a list of past brief versions, and a change of git's replace refs or grafts leaves it outdated.

## Desired outcome

==**Each message names the next step that works, and no answer comes from an outdated list.**==

## User flow

1. F1 A check asks for a retired step because of a changed file → the author records it → the refusal names the two ways out → ==**the author takes one.**==
2. F2 A repository with no code file left approves or records → canon computes the empty code tree → the command goes on.
3. F3 An author cites a design merged since the last fetch → the refusal asks to fetch first → the citation passes.
4. F4 A person approves a policy that is no valid document → canon approves it as before and warns.
5. F5 A clone adds or removes a replace ref or a graft → the next command searches the history again.

## Step detail

### F1 The retired version

- The refusal says: add the changed path to the brief's `touches`, or waive the trigger.
- The guide no longer says that a pull request check sets `askedAgain` in the status. The status reads no range.

### F2 No code file

- This happens when every tracked file is excluded, `canon.yaml` and `.gitignore` included. Today canon answers `COMMIT_REQUIRED`.

### F3 The design citation

- Both refusals of a commit that is not on the default branch start with `git fetch origin`, and keep the other commands and the merge advice.

### F4 The policy file

- ==**The approval is not refused.**== The warning says that the file is no valid document, that advisory mode stays off, and that the gate check reports it.
- Both ways of approving a policy warn.

### F5 The kept list

- The list is rebuilt when the replace refs or the grafts differ from the ones it was built with.

## Acceptance

- F1: the refusal names `touches` and the waiver. Failure: a retired version that no changed path asks for is refused as before.
- F2: the command succeeds. Failure: outside a git work tree the refusal stays.
- F3: the first command in the refusal is the fetch, and following it passes. Failure: unmerged design stays refused.
- F4: the approval succeeds and warns. Failure: a valid policy draws no warning, and one that breaks the schema is refused as before.
- F5: ==**after a replace ref is added or removed the answer is the one of a fresh search.**== Failure: with nothing changed no search runs.
- The two tests that say the gate check is clean read every violation, and the advisory test reads the warning of the late review too.
- The tests of the release checks run on every pull request.

## Questions and assumptions

- Decision: F4 warns. Rejected: refusing, which the issue asks for, since no incident asks for a new refusal.
- Decision: one point stays as 0.62.1 has it. A commit can hold a live and an archived brief of one change; a later commit that changes `canon.yaml` and only one of them leaves the other judged by the earlier `canon.yaml`. canon refuses to create such a pair, so only a copy by hand makes it, and finding it would cost a read per commit of the history.

## Out of scope

- The other points of the reviews of later releases.

## Materials

- [Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence): what canon cannot tell is said.
- [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval): the policy approval.

Approved: journey 2026-12-23T15:05:43Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHP5G738V8SE1PFBE83EZCM)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHP5G738V8SE1PFBE83EZCM) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:c6d695055653797671ef97ee2f04f36865f4dde37f823ded0a38bd73d96044a8)
