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
- canon keeps nothing in the repository's tracked files for this, and a damaged or missing local copy changes no answer.

## Checks

- A count of git calls shows that a command searches the history at most once, however many briefs need it, and not at all when no answer needs it. The count fails on the code of 0.62.0.
- The answers of 0.62.0 and of this change are compared on a repository with edited, archived, renamed and unrecoverable briefs, and are the same.
- ==**In a full clone of pelago, `canon status`, `canon briefs approve` and `canon evidence add` take no more time and no more peak memory than with 0.61.5. The numbers are written to #401. If one of them is worse, 0.62.1 is not released.**==
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- The memory a command needs to read the current ledger (#374).
- What an approval covers.
- The git settings and the history of the repositories that use canon.
