---
kind: feature
touches: []
---
# A brief's design citation can be pinned to a commit on the default branch

Source: monotide-haus/canon#331.

## Intent

A repository can require briefs to cite design, checked against the files beside the brief. Design on an unmerged branch passes, so a brief can be approved against a design the default branch lacks.

## Desired outcome

==**With the pin on, citing design the remote default branch lacks blocks approval, unless visibly waived.**==

- The setting is `pin: default-branch` in the design part of the required-references setting, conditional rules included.
- A pinned citation is `path@commit#anchor`, as a link or bare, in `## Materials` or the `Source:` line above the first section.
- Without the setting nothing changes.

## User flow

1. F1 The team turns the pin on → saves → unapproved briefs citing no commit are blocked.
2. F2 The planner cites design on the default branch → runs `canon briefs check` → it passes.
3. F3 The planner cites design it lacks → runs the check → ==**it blocks and says what to do.**==
4. F4 The planner's clone cannot answer → runs the check → it names a fix that works there.
5. F5 The team has approved briefs → turns the pin on or edits a citation → approvals stand.

## Step detail

### F1 Setting

- Any other `pin` value is a configuration error naming the key.
- A design file covered by any active design block with the pin needs a commit. Other blocks covering that file accept the same citation.
- The commit is at least seven lowercase hex characters. Branch and tag names are refused, because they move.

### F2 What passes

==**Every citation of a pinned file, not just one, must name a default-branch commit holding what it cites.**==

- The remote is `origin`. Its default branch is the one the clone records, as last fetched; canon contacts no server.
- Any ancestor of its tip counts, a commit inside a merged branch included.
- The file matches `paths` and exists at the commit. With `anchor: true`, the anchor exists in that version. The checked-out copy is not read.
- Later edits or removals on the default branch change nothing.
- After a rename or rewrite, the pin is judged against what the clone now records.

### F3 What the author is told

Each refusal is a design reference blocker naming the citation and the branch judged against. A matching `waive` entry clears it, as today. With the pin on, `canon briefs approve` lists the reference waivers in force, in its answer and the approval record.

"Refresh" means these commands, printed:

1. `git remote set-branches origin '*'`
2. `git fetch origin`, with `--unshallow` in a shallow clone
3. `git remote set-head origin --auto`

| Case | The author is told to |
|---|---|
| No commit | add one |
| Commit not on the default branch, as after a squash merge | `git fetch` first, by refreshing; if still not there, merge the design and cite the merged commit |
| Commit not found | refresh; merge the design first if it is unmerged |
| File or anchor absent at the commit | cite a commit that holds it |
| Short commit matching several | write more characters |

When the default branch tip holds the cited file and anchor, the first four cases also print the citation pinned to that tip.

### F4 Clones that cannot answer

These rows win over F3.

| Case | The author is told to |
|---|---|
| Shallow clone that cannot show the commit is on the default branch | refresh |
| No recorded default branch | refresh |
| No `origin` remote | `git remote add origin <url>`, then refresh; or remove the pin |
| Filtered clone without that version of the file | `git cat-file -p <commit>:<path>`, which fetches it |

### F5 Approved briefs

Under 0.62's contract approval, Materials and the top `Source:` line are outside the contract.

- An approved brief with an unchanged contract is never blocked.
- A citation without a commit is checked against the checked-out files, as before; the missing commit is not reported.
- An approving plan review and an approval record the pinned citations they read, beside the touches, binding nothing into the contract.
- Editing one keeps both standing. On an approved brief, an advisory says the pins differ from the approved ones, removal included; no waiver hides it. A failing new pin draws its own advisory.
- Before approval, `canon briefs approve` checks again and refuses a failing pin.
- A contract edit voids the approval; every such citation must then pass.

## Acceptance

- F1: without the setting, results are unchanged, a citation containing `@` included. Failure: `pin: main` or a branch name as commit is refused.
- F1: one pinned citation satisfies a pinned and an unpinned block covering its file. Failure: without its commit it blocks.
- F2: a commit inside a merged branch passes, even after the section is removed. Failure: a rewritten-away commit, an anchor only in the checked-out file, or a second, unpinned citation blocks.
- F3: squash-merged design passes at the merged commit. Failure: at the branch commit it blocks, prints the tip citation, and approval is refused.
- F3: approving a waived citation lists the waiver. Failure: one added after the plan review is listed too.
- F4: in single-branch, shallow and filtered clones, the printed commands lead to a pass. Failure: until run, the check blocks and contacts no server.
- F5: ==**a brief approved before the pin stays clean.**== Failure: swapping or removing a pin after approval keeps it and draws the advisory; after a contract edit a bad pin blocks.

## Questions and assumptions

Assumed:

- a clone is trusted as of its last fetch, so a commit rewritten away on the server still passes until then;
- CI checking unapproved briefs fetches full history and records the default branch;
- older canon refuses the new key, so installs upgrade together.

## Out of scope

- Reporting that design changed after the cited commit.
- Pinning the module map or checking imported code.

Approved: journey 2026-12-23T01:17:21Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAF8BJYHMPXG8GATC0YC0PYE)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF8BJYHMPXG8GATC0YC0PYE) (code tree 2edcd2fb0ebceea09a7369f68bd5760effe2b8ad) (brief sha256:1a9e4bd84b4fae45a6ca81058b20e3ecf94f67791a370bc20aa629efec9704e9)
