---
kind: feature
touches: []
---
# canon 0.61.4: migrate says only what it checked and what it wrote

Source: monotide-haus/canon#367, #368.

## Intent

Checking an old review, one from before canon 0.15, takes git history. Without it `canon migrate` still makes the review current and the gate counts it: one blob-filtered clone pinned 77 that a full clone leaves stale.

The ledger migration's record also lists outputs that are not there: versions replaced later in the run, and files git ignores. One repository has 1,209 such entries.

## Desired outcome

==**`canon migrate` makes a review current only after checking it, and its record names only what it left on disk.**==

## User flow

1. F1 A user runs `canon migrate` in a clone lacking needed history → ==**it refuses and names the command**== → the user completes it and reruns.
2. F2 A user previews in a complete clone → sees which old reviews stay not current, and why → commits and reviews again.
3. F3 A user commits the ledger migration → its record matches the committed files.
4. F4 A user with old reviews reads `canon gate check` → learns what clears them.
5. F5 An already-migrated user follows the release note → finds wrongly pinned reviews → reviews them again.

## Step detail

### F1 Missing history

==**Preview and commit both refuse before writing anything.**== The refusal has its own reason, names the affected scenarios, gives every command that applies and says a fresh full clone works.

| The clone | Command |
| --- | --- |
| is shallow and lacks a review's commit | `git fetch --unshallow` |
| fetches only some branches and lacks the commit | `git remote set-branches <remote> '*'`, then `git fetch <remote>` |
| has the commit but not all its files (blob or tree filter) | `git fetch --refetch --no-filter <remote>` |

A review with newer evidence is stale in every clone and needs no history.

### F2 Preview and commit

An old review is pinned only when canon reads its scenario at the reviewed commit, finds it unchanged and finds no newer evidence. Every other one stays as it is and does not count. The preview, as text and JSON, lists each with scenario, reviewer, time and reason: scenario changed, newer evidence, or cannot check.

Cannot check means:

- a complete clone does not have the commit;
- the review names no commit id;
- no feature file at that commit holds the scenario;
- the folder is not a git checkout.

The preview names a missing commit. If it exists elsewhere, `git fetch <remote> <commit>` and preview again. A later `canon migrate` judges the review again.

### F3 The migration record

Each output entry names a record file present when the run ends, with its digest. Every record the run wrote or rewrote is listed, including one changed only because it points at another. The run's two event records are not. A file git ignores is migrated, but neither listed nor counted.

### F4 Old-review message

`canon gate check`, `canon status` and `canon subjects move` say an unpinned old review does not count. They name what clears it: `canon migrate`, only if it can show the review is still current, or else a new review (`canon reviews scenario`).

### F5 Already migrated

For migrated old reviews, the release note gives these steps:

1. In a full clone, add a worktree at the commit before the one that rewrote the reviews.
2. Preview there with 0.61.4: `canon migrate` without `--commit`.
3. Look up each listed review in today's repository (`canon query --kind review`). If it still counts, record a new review. No file is edited by hand.

What cannot be recovered:

- The old migration left no mark on unchecked reviews. Without the pre-migration commit, or if 0.61.4 cannot preview it, review again every scenario whose review is older than the migration.
- If no clone has the reviewed commit, nobody can know whether the scenario changed.
- The wrong output list stays. No command reads it and the gate is unaffected. `git show --stat` on the migration's commit shows what was written.

## Acceptance

- F1: Shallow, one-branch and blob-filtered clones lacking needed history are refused with no file changed. After the named command, each preview lists what a full clone lists.
  - Failure: a tree-filtered clone is refused too. A full clone's plan digest committed in an incomplete clone is refused.
- F2: ==**In a full clone, only the unchanged old review is pinned.**== A changed one and one whose commit is gone are listed and stay not current.
  - Failure: a shallow clone is not refused when it holds all that is needed, or when newer evidence settles the answer.
- F3: After a run that rewrites referring records, every entry matches a file on disk and no rewritten record is missing.
  - Failure: with ignored record files, or after a stopped and resumed run, the list still matches and names no ignored file.
- F4: All three commands give the new message for an unpinned old review.
  - Failure: for a current old review never migrated, the message still leads to `canon migrate`, which pins it.
- F5: For a repository migrated from a blob-filtered clone, the steps list the wrongly pinned review, and a new review replaces it.
  - Failure: in an incomplete clone the preview refuses instead of answering.

## Questions and assumptions

All are assumptions.

1. canon 0.23's rule, pinning an uncheckable review as it stands, is withdrawn. Some repositories will owe more reviews.
2. 0.61.4 stays a patch release: no record format change.
3. The whole run is refused, also on later runs while an old review needs history. A shallow clone with no reachable remote migrates from a full clone.
4. No correction record for a wrong list (F5).
5. F5 needs no new command; a migrated repository alone holds nothing to judge from.

## Out of scope

- Editing or appending to records earlier migrations wrote.
- Undoing pins automatically in migrated repositories.
- Ignored files stay named in the record's inputs and the fixity check, which report what was read.

Approved: journey 2026-12-22T14:06:19Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAF0XTB4MWYW4SBSDBZT6ADP)" (delegated to orchestrator abyss under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF0XTB4MWYW4SBSDBZT6ADP) (code tree 2edcd2fb0ebceea09a7369f68bd5760effe2b8ad) (brief sha256:791b14e7ced14dfc7d554dc2d288197269873de376519fea8d1aeba3d13a364f)
