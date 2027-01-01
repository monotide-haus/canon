---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "Each failure path the plan review asked for is one sentence of its own; cutting them would drop a condition."
---

# Say of an open work that its pull request was merged

Source: https://github.com/monotide-haus/canon/issues/554

## Materials

- [Holding and handing over](docs/design/020-plan-graph.md#holding)
- [What decides the state of a directive](docs/design/020-plan-graph.md#directive-state)
- [The GitHub App](docs/design/040-server.md#github-app)
- [The works of all repositories](docs/design/040-server.md#server-works)
- [Answers that are kept](docs/design/040-server.md#server-kept)

The design does not describe the hint yet. The build adds it under holding and handing over and updates the last two sections.

## Intent

A work stays open after its pull request is merged, until somebody closes it. A single work can name the commit that merged a declared branch, when canon finds it in the code. The list says nothing of a merge, and neither names a merged pull request. A finished work looks like one still to be done.

A server marks a directive as merged from the results of a closed work or from a declared branch. A branch declared as `owner/name:branch`, the form of brought-in works, never matches.

## Desired outcome

==**An open work says that a pull request of it was merged, heard after its last save.**== It names the pull request, the commit of the merge, when the server heard of it, and why it belongs to the work. The reader decides what is left. A branch declared as `owner/name:branch` marks a directive merged like a bare one.

## User flow

- F1: A pull request is merged on GitHub → the server hears the delivery → it notes the merge once and logs which open works it belongs to.
- F2: Somebody lists works or opens one → reads the hint and checks the work → saves, closes or withdraws it, and ==**the hint goes**==.
- F3: A work declares its branch as `owner/name:branch` → that pull request is merged → the directives of the work read as merged.

## Step detail

### F1: Hearing and noting a merge

- Noted: the repository, number, branch and commit of the merge, and the changes that had the pull request linked then.
- The time heard is when the server received the delivery.
- A branch matches only with a head in that repository itself, never a fork's or an unread one. Numbers and addresses match for a fork too.
- A pull request is noted once. A later delivery changes nothing.
- It needs no directive setting and no directive on the work. It adds no kind of record and no event on a work.
- The server log names the pull request and commit, counts the works the merge belongs to, and names those not private.
- A merge that cannot be noted is logged with its pull request and not tried again, like a lost delivery.
- Only a merge the server is told of counts. A repository on a mirror, one the server does not hold, and local mode have none.

### F2: Reading the hint

The merge belongs to an open work, held or not, in four ways:

| Way | When |
|---|---|
| Branch | The head is in the repository itself, and the work declared that branch: bare for the repositories it is for, or `owner/name:branch`. |
| Target | The work is about that pull request. |
| Change | The pull request was linked on a change the work is about, when the merge was heard. |
| Text | The last save names its address or `owner/name#N`, outside references. |

==**Only a merge heard after the last save of the work counts.**== The last save is the later of its draft and its brief; without either, the opening. Whoever saved after the merge already knew of it.

- Several such pull requests are all listed, and none says the work is done.
- Taking, letting go, asking or waiting does not remove a hint. Neither does a save that changes neither text nor rows.
- The list of works and a single work carry it as `reconcileHint`, and print one line for the work.
- A caller is told only of pull requests in repositories they may read. Who may not read a private work gets no hint.
- The version of a row moves when the hint the caller sees changes.
- What `alreadyDone`, `--ready` and `--already-done` answer stays as it is.

### F3: The branch form of brought-in works

`owner/name:branch` matches that branch of that repository alone. By either form, a fork's head marks nothing by branch. A pull request that only a saved text names never marks one merged.

## Acceptance

==**Each step holds with its failure paths.**==

### F1

- Once a merge is noted, a single work shows the hint, not an answer kept from before. No directive setting is needed.
- A repeated delivery, also after a restart, keeps the first time. It does not bring back a hint that a save removed.
- A lost delivery, or a merge that cannot be noted, gives no hint. The second is logged.
- With the database of the works deleted, earlier hints are gone and later merges show. A restored copy brings back the merges it holds.
- The server log names the pull request and commit, and no private work.

### F2

- Each of the four ways gives a hint that names it, and one printed line.
- Saving a changed draft, handing over, closing or withdrawing removes it.
- No hint comes from references, a bare `#N` or an earlier brief. `#1` is not `#12`.
- With one of two pull requests merged, that one alone is listed and the work stays open.
- A repository the caller may not read leaves no trace in the hint or the version.
- `alreadyDone`, `--ready` and `--already-done` answer as before.
- With 400 open works, one noted merge for each raises the median time of the list by at most 10% or 20 ms, whichever is larger. Both medians are reported.
- The list runs no git and reads no file for a hint.

### F3

- The declared branch form marks the directive merged.
- The same branch name in another repository, or an address in a brief alone, marks nothing.
- A fork's branch, or an unread head repository, gives no hint by branch and marks nothing by branch.

## Questions and assumptions

- Assumption: only the later of the draft and the brief is read. A pull request that the later one no longer names gives no hint by text.
- Assumption: a link put on a change after the merge was heard gives no hint.
- Assumption: a merge into any branch counts, and a later revert is not seen.
- Assumption: a draft written while the server was away counts from when it is sent, so it hides a merge heard in between.
- Assumption: a copy of the database older than a save brings back a hint that the save removed, since the draft is lost.

## Out of scope

- Closing a work by itself, or refusing a call because of a hint.
- A hint for a change that shipped. It stays open on the issue, which this change does not close.
- Marking a directive merged from a pull request that only a text names.
- Merges from before this is released, and looking for a lost delivery.
- Hints on the board, in search and on web pages, and a command to dismiss one.
- New version numbers and release headings.

User names: reconcileHint, alreadyDone, owner/name:branch, owner/name#N

Approved: journey 2027-01-01T19:44:56Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB9CFASP5NSCH3EB0VRG7MF7)" (delegated to orchestrator lute-owner-MAS under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MB9CFASP5NSCH3EB0VRG7MF7) (code tree ef0b61d08f8b5f557ae12de83e0a2eedf8c09440) (brief sha256:3cbf6f03cef7a075af95434ce6e2e02659331661ef1bf868f4cba3e96973c9e2)
