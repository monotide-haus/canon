---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "settings keys the user types"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "error and finding codes the user reads"
---
# A brief's design citation can be pinned to a commit on the default branch

Source: monotide-haus/canon#331.

## Intent

A repository can require briefs to cite design, checked against the files beside the brief. Design on an unmerged branch passes, so a brief can be approved against a design the default branch lacks.

## Desired outcome

==**With the pin on, citing design the remote default branch lacks blocks approval, unless visibly waived.**==

- The setting is `pin: default-branch` under `briefs.require_refs.design`. A conditional rule's `design` takes it too.
- A pinned citation is `path@commit#anchor`, as a link or bare, in `## Materials` or the `Source:` line above the first section.
- Without the setting nothing changes.

## User flow

1. F1 The team turns the pin on → saves → unapproved briefs citing no commit are blocked.
2. F2 The planner cites design at a commit on the default branch → runs `canon briefs check` → it passes.
3. F3 The planner cites design the default branch lacks → runs the check → ==**it blocks and says what to do.**==
4. F4 The planner's clone cannot answer → runs the check → it blocks and names the fix.
5. F5 The team has approved briefs → turns the pin on or edits a citation → approvals stand.

## Step detail

### F1 Setting

- Any other `pin` value is `CONFIG_INVALID`, naming the key.
- A design file covered by any active `design` block with the pin needs a commit. Other blocks covering that file accept the same citation.
- The commit is at least seven lowercase hex characters. Branch and tag names are refused, because they move.

### F2 What passes

==**Every citation of a pinned file, not just one, must name a default-branch commit holding what it cites.**==

- The remote is `origin`. Its default branch is the one the clone records, as last fetched; canon contacts no server.
- The file matches `paths` and exists at the commit. With `anchor: true`, the anchor exists in that version. The checked-out copy is not read.
- A default branch that moves forward changes nothing, even if it later edits or removes the cited section.
- After a rename or rewrite, the pin is judged against what the clone now records; `git remote set-head origin --auto` updates a renamed one.

### F3 What the author is told

Each refusal is a blocker naming the citation and the branch judged against, under `brief.design-ref` or, for a conditional block, `brief.conditional-ref`. A matching `waive` entry clears it, as today; the approver sees that entry.

| Case | The author is told to |
|---|---|
| No commit | add one |
| Commit not on the default branch, as with a branch commit after a squash merge | merge the design first, then cite the merged commit |
| Commit not found | run `git fetch`; merge the design first if it is unmerged |
| File or anchor absent at the commit | cite a commit that holds it |
| Short commit matching several | write more characters |

When the default branch tip holds the cited file and anchor, the first four cases also print the citation pinned to that tip. The author checks it is the text meant.

### F4 Clones that cannot answer

These rows win over F3.

| Case | The author is told to |
|---|---|
| Shallow clone that cannot show the commit is on the default branch | run `git fetch --unshallow` |
| No `origin` remote | add it and fetch, or remove the pin |
| No recorded default branch | run `git remote set-head origin --auto` |

### F5 Approved briefs

Under 0.62's contract approval, Materials and the top `Source:` line are outside the contract.

- An approved brief with an unchanged contract is never blocked.
- Its citation without a commit is checked against the checked-out files, as before. The missing commit is not reported.
- Editing a pinned citation keeps the approval and any plan review. A new pin that fails is only an advisory; removing the citation draws nothing.
- Before approval, a plan review also stands, but `canon briefs approve` checks again and refuses a failing pin.
- A contract edit voids the approval; every such citation must then pass.

## Acceptance

- F1: without the setting, results are unchanged, a citation containing `@` included. Failure: `pin: main` is refused naming the key; a branch name as commit blocks.
- F1: one pinned citation satisfies a pinned and an unpinned block covering its file. Failure: without its commit it blocks.
- F2: a pin passes after the default branch removes the section. Failure: a rewrite dropping the commit, an anchor only in the checked-out file, or a second, unpinned citation blocks.
- F3: squash-merged design passes at the merged commit, and a waived citation raises no blocker. Failure: at the branch commit it blocks, prints the tip citation, and approval is refused.
- F4: a shallow clone holding enough history passes. Failure: otherwise it names `git fetch --unshallow`; an unfetched commit, missing `origin` or unrecorded default names its fix.
- F5: ==**a brief approved before the pin stays clean.**== Failure: a Materials edit to an unmerged commit keeps the approval with an advisory; after a contract edit it blocks.

## Questions and assumptions

Assumed:

- a local branch never stands in for the remote;
- approval does not record the cited commit, since that would put Materials into the contract;
- a clone is trusted as of its last fetch, so a commit rewritten away on the server still passes until then;
- CI checking unapproved briefs fetches full history and records the default branch;
- older canon refuses the new key, so installs upgrade together;
- a pinned link does not open when clicked on GitHub.

## Out of scope

- Reporting that design changed after the cited commit.
- Pinning the module map or checking imported code.
- Rewriting citations.
