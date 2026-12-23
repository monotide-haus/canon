---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "The record table, the measured numbers and each step's failure path are what the approver decides on"
---

# A record made in any worktree reaches the branch it is about, without a product commit

Source: the operator's worktree and rebase report; `monotide-haus/canon#348`.

## Intent

In remote mode a detached HEAD cannot write, and a review made from another branch stays on that branch. A write that loses a race is sent again unjudged, so step numbers can repeat and approval histories split. An unmerged records branch can be force-pushed over.

Canon 0.61.4, 20,000 record files, four sessions, 40 writes on the same work: judging every lost race again refused 0 to 3 on Forgejo (three rounds), 4 to 6 on plain git and 5 to 6 on a database prototype. Sending again unjudged refused none. Every ok write was on the server.

## Desired outcome

==**A review, approval or evidence recorded from any worktree counts for the branch it is about, without a product commit or a changed product file.**== Local mode does not change. Remote mode's rules on detached HEADs, a write's branch, retries, server waits and protection change.

## User flow

- F1: A reviewer records from a detached HEAD or another branch → canon picks the branch → the answer names it.
- F2: Another worktree reads that branch → the record is there.
- F3: ==**Two sessions sign at the same moment → both records are kept.**==
- F4: A deciding command → uses the server's current records or refuses.
- F5: Someone force-pushes or deletes a records branch → the server refuses.

## Step detail

### F1 Choosing the branch

Step 1: A write may name a product branch, a change or neither. `canon status` and `canon gate check` accept a branch name. CI names it as today.

Step 2: Without a name, a branch fits when:

- it is neither the default branch nor a reserved one;
- it holds the change's unmerged records, if there are any;
- for a scenario review, chore review or evidence, it has the judged commit and the default branch does not. The checked-out branch is exempt from this.

Step 3: The checked-out branch is used if it fits, else the only branch that fits. So does reading a change by name.

Step 4 (failure): With no fit or several, canon records nothing and lists the candidates. A named branch without the judged code is refused, naming the commit to check out.

Step 5: A verdict judges the recording worktree's code, or the named commit. An approval from a worktree without the branch's code records the branch's latest commit. The worktree's commit and hand edits stay.

### F2 Seeing the record

Step 1: Once the command answers, `canon status` and `canon gate check` for that branch show the record.

Step 2: Elsewhere, `canon status` names the branches and changes with unmerged records.

Step 3 (failure): If the server cannot take the record, nothing is recorded. If the connection drops, the result is reported unknown, and a rerun adds nothing twice (new for workflow steps).

### F3 Signing at the same moment

Step 1: ==**A rejected push is judged again only when a record that arrived since the judgement is about the same work. Otherwise the same records are sent again.**== Judging again reruns the command or batch; it may renumber, or refuse with a reason and a next step. Step numbers stay unique and each approval history stays in one line.

Step 2: Each record is about some work:

| Record | Is about |
| --- | --- |
| step, approval, defer, drop, finding, plan or chore review, brief, its authors, task evidence | the change it names |
| scenario review, evidence or state | its subject's changes that its flow tags name, else all of them; the subject, if it has none |
| subject | that subject and all its changes |
| policy, spec files, workflows, vocabulary and whatever canon cannot place | all work |

A write is about what its records are about, plus any other change its command refers to, such as the one handing a step over. The same work means a shared change or subject. When canon cannot tell, it judges again. Attachments and signature events count with their record.

Step 3: `canon remote publish` refuses to send a file over someone else's newer change, naming it.

Step 4 (failure): After eight rejected pushes canon says to run it again, and records nothing. It never answers ok for a record the server does not hold.

### F4 Commands that decide

Step 1: The gate check, every write, a write's preview and `canon briefs get` wait for the server's current records, a delegated approval's plan review included.

Step 2: Other reads wait two seconds, then use the worktree's copy with today's warning.

Step 3 (failure): A deciding command that cannot reach the server refuses with a reason and a next step. So does a gate check that cannot settle on a branch: it never judges unmerged code against the default branch's records.

### F5 Protecting records

Step 1: The server refuses forced pushes to, and deletion of, any records branch, administrators included.

Step 2 (failure): To delete a leftover branch, as `canon remote disable` may ask, an administrator lifts the rule and restores it.

## Acceptance

- ==**Implement in worktree A, review in B with a detached HEAD, approve in C: no product commit, and the gate in A passes.**== Real server, feature and chore.
- F1: B's review without a branch name reaches A's branch. Failure: two fitting branches are listed, nothing recorded. A worktree lacking a named branch's commit cannot record a scenario review for it.
- F2: A sees B's review at once. Failure: with the server down, B fails and A shows no review; a step repeated after a lost answer adds no event.
- F3: Two sessions complete a step of one change at once: both succeed, the numbers differ and the gate passes. Writes on two changes are resent unjudged. Failure: an approval arriving after a drop is refused; eight rejections leave nothing on the server.
- F3 on Forgejo as measured above, ten writes per session, three rounds, every ok write on the server:
  - Different work: none refused.
  - The same work: the numbers go into `monotide-haus/canon#348`. Any refusal makes an ordering step in the canon server the next change.
- F4: With no server, the gate, a ship, an approval, a step preview and `canon briefs get` refuse; `canon status` warns. Failure: the gate refuses a detached commit no branch carries.
- F5: A new records branch takes appends. Failure: forced push and deletion are refused; without the rule `canon remote check` fails.

## Questions and assumptions

- Judging again on the same work refused writes in the measurement, and may again.
- Should `canon status` elsewhere show records? Assumption: branch and change names only.
- Assumption: any spec file counts as all work.
- Assumption: canon picks among branches this clone knows and fetches none.
- Assumption: a new subject, change or scenario needs a checked-out or named branch.
- Assumption: an approval without the branch's code binds its latest commit, changing the gate's chore comparison.
- Assumption: unsent hand edits are judged only in their own worktree.
- Assumption: a commit hook finding no branch during a rebase only warns.
- Assumption: write permissions stay as today.
- Assumption: no remote-mode repository is in use; an earlier one gets the protection rule by hand.

## Out of scope

- The server's store, and ordering writes in the server.
- Sharing one copy between worktrees.
- Updating a branch's records automatically after it merges the default branch.
- Offline writes.
- Step numbering between two clones in local mode.
- Tasks, runs and handoffs.

Approved: journey 2026-12-23T01:16:29Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAG2YXNAZBK11R05D8JHTX3G)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAG2YXNAZBK11R05D8JHTX3G) (code tree 11eda6ed24b19ff1f71204d0882ab153e3ce27b0) (brief sha256:ac2b75b7b328c7fceed9cabfe5178d7a8e35154d3407afdf7e9d92eb520e5450)
