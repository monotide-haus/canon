---
kind: chore
touches: []
---

# Read the git history of briefs only when the answer needs it

Source: monotide-haus/canon#401.

## Intent

Since 0.62.0 an approval covers the decisions of a brief and no longer its whole text. For an approval written by an older canon, canon looks up the approved text in the git history to say which decisions changed. It searches the history of every branch, once for each such brief. In a repository with 2,697 branches one search takes 15 seconds of processor time, and `canon status` did not finish in 16 minutes. 0.61.5 made no such search. Nobody who works in a repository of that size can move to 0.62.

## Category

infra

## Invariants

- ==**Every command gives the same answer as 0.62.0: the same text, the same JSON, the same exit codes, the same records.**==
- An approval or a review whose decisions did not change still stands, wherever in the history its text is, on any branch.
- A text that no commit holds is still reported as not recoverable, and a shallow clone still says so.
- After a `git fetch` that brings the text, the next command finds it.
- What a search found, and what it did not find, is kept in the git folder that all worktrees of a clone share, never in tracked files. A damaged or missing copy changes no answer.
- After a `git fetch` only the commits that came with it are searched.

## Checks

- A count of git calls shows that a command searches the history at most once, however many briefs need it. It searches nothing when no answer needs it, or when an earlier command in any worktree of the clone already did. The count fails on the code of 0.62.0.
- The answers of 0.62.0 and of this change are compared on a repository with edited, archived, renamed and unrecoverable briefs, and are the same.
- ==**In a full clone of pelago, from the second command on, no command below is slower or uses more peak memory than with 0.61.5. If one is worse, 0.62.1 is not released.**== The commands are `canon status`, `canon briefs approve` and `canon evidence add`.
- The first command in a clone may search once, for all briefs together. In pelago it takes no more than 15 seconds of processor time. It can cost more than one search of today, which looks for a single brief. Its time, the time of 0.62.0 for the same command and the time of the first command after a fetch are written to #401 beside the other numbers.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- The memory a command needs to read the current ledger (#374).
- What an approval covers.
- The git settings and the history of the repositories that use canon.

Approved: journey 2026-12-23T11:38:20Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHAVGS5W7XS86GN30F55GPR)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHAVGS5W7XS86GN30F55GPR) (code tree c6bf859dd39f131b9e8b4e9f863358adc1039eac) (brief sha256:5c6c56089cef11769463b7b5413a6cf250aa863e068a76e227aaf082630ae113)
