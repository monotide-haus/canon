---
kind: feature
touches: []
---
# canon 0.61.4: migrate says only what it checked and what it wrote

Source: monotide-haus/canon#367, monotide-haus/canon#368.

## Intent

It takes git history to check a review from before canon 0.15. With that history missing, `canon migrate` makes the review current anyway: one blob-filtered clone pinned 77 reviews that a full clone leaves stale. The gate counts them.

The ledger migration's record also lists outputs that are not there: versions replaced later in the same run, and files git ignores. One repository has 1,209 such entries.

## Desired outcome

==**`canon migrate` makes a review current only after checking it, and its record names only what it left on disk.**==

## User flow

1. F1 A user runs `canon migrate` in a clone lacking needed history → ==**it refuses and names the command**== → the user completes the clone and reruns.
2. F2 A user previews in a complete clone → sees each old review that stays not current, and why → commits and reviews again.
3. F3 A user commits the ledger migration → its record matches the committed files.
4. F4 A user with old reviews reads `canon gate check` → learns what clears them.
5. F5 A user who already migrated follows the release note → finds reviews wrongly made current → reviews them again.

## Step detail

### F1 Missing history

==**Preview and commit both refuse before writing anything.**== The refusal has its own reason, names the affected scenarios and gives every command that applies:

| The clone | Command |
| --- | --- |
| is shallow and lacks a review's commit | `git fetch --unshallow` |
| fetches only some branches and lacks the commit | `git remote set-branches <remote> '*'`, then `git fetch <remote>` |
| has the commit but not all its files (blob or tree filter) | `git fetch --refetch --no-filter <remote>` |

It also says that a fresh full clone works. A review with newer evidence is stale in every clone and needs no history.

### F2 Preview and commit

A review is pinned only when canon reads its scenario at the reviewed commit, finds it unchanged and finds no newer evidence. Every other old review stays as it is and does not count. The preview, as text and JSON, lists each with scenario, reviewer, time and reason: scenario changed, newer evidence, or cannot check.

Cannot check means one of these:

- a complete clone does not have the commit;
- the review names no commit id;
- no feature file at that commit holds the scenario;
- the folder is not a git checkout.

For a missing commit the preview names it. If it exists elsewhere, `git fetch <remote> <commit>` and preview again. A later `canon migrate` judges the review again.

### F3 The migration record

Each output entry names a record file present when the run ends, with its digest. Every record the run wrote or rewrote is listed, including one changed only because it points at another. The run's two event records are not. A file git ignores is migrated, but neither listed nor counted.

### F4 Old-review message

`canon gate check`, `canon status` and `canon subjects move` say that such a review does not count. `canon migrate` pins it only if it can show it is still current. Otherwise the scenario is reviewed again (`canon reviews scenario`).

### F5 Already migrated

For reviews from before 0.15 that an older canon migrated, the release note gives these steps:

1. In a full clone, check out in a separate worktree the commit before the one that rewrote the reviews.
2. Run `canon migrate` there with 0.61.4. It only previews.
3. Look up each listed review in today's repository (`canon query --kind review`). If it still counts, record a new review. No file is edited by hand.

What cannot be recovered:

- The old migration left no mark on unchecked reviews. Without that commit, or if 0.61.4 cannot preview it, review again every scenario whose review is older than the migration.
- If no clone has the reviewed commit, nobody can know whether the scenario changed.
- The wrong output list stays. The record is sealed, no command reads it and the gate is unaffected. `git show --stat` on the migration's commit shows what was written.

## Acceptance

- F1: Shallow, one-branch and blob-filtered clones are refused with no file changed. After the named command, each preview lists what a full clone lists.
  - Failure: a tree-filtered clone is refused too. A full clone's plan digest committed in an incomplete clone is refused.
- F2: ==**In a full clone, only the unchanged old review is pinned.**== A changed one and one whose commit is gone are listed and stay not current.
  - Failure: a shallow clone is not refused when it holds all that is needed, or when newer evidence settles the answer.
- F3: After a run that rewrites referring records, every entry matches a file on disk and no rewritten record is missing.
  - Failure: with ignored record files, or after a stopped and resumed run, the list still matches and names no ignored file.
- F4: All three commands give the new message for an old review.
  - Failure: for a current old review never migrated, the message still leads to `canon migrate`, which pins it.
- F5: For a repository migrated from a blob-filtered clone, the steps list the wrongly pinned review, and a new review replaces it.
  - Failure: in an incomplete clone the preview refuses instead of answering.

## Questions and assumptions

1. Assumption: canon's 0.23 rule, that a review it cannot check is pinned as it stands, is withdrawn. Some repositories will owe more reviews.
2. Assumption: 0.61.4 stays a patch release: a new refusal reason and preview lines, no record format change.
3. Assumption: the whole run is refused, also on later runs while an old review needs history. A shallow clone with no reachable remote migrates from a full clone.
4. Assumption: no correction record for a wrong list, since no command reads it.
5. Assumption: F5 needs no new command; a migrated repository alone holds nothing to judge from.

## Out of scope

- Editing or appending to records earlier migrations wrote.
- Undoing pins automatically in migrated repositories.
- Ignored files stay named in the record's inputs and the fixity check, which report what was read, not what is kept.
