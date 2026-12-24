---
kind: chore
---

# Ask git about base commits at once when records are judged one at a time

Source: monotide-haus/canon#374.

## Intent

`canon changes list` and `canon changes get` judge each evidence record by itself. For every record whose code is not the current code, they ask git about its base commit again. In one measure on canon's own records, `changes list` started 4,150 git processes and took 20 s. About half of the processes asked these questions. The batch of `canon-0-63-git-batch` answers them in two calls.

## Category

infra

## Invariants

User names: `base_missing`, `git_unavailable`.

- ==**`canon changes list` and `canon changes get` give the same answer as before: the same text, the same JSON, the same exit codes.**==
  - One exception, as in `canon status`. Where a history has commit dates that run backwards, git's own count of the commits since evidence can be too high. The batch counts exactly, so such evidence may no longer show as stale.
- A commit that is not there is still `base_missing`, and a question git does not answer is still `git_unavailable`, never the other way.
- Nothing is kept between two commands.

## Checks

- ==**A test judges records one at a time, with the batch and without it, and the two answers are equal.**==
- A count shows that git is asked about the base commits in two calls, not once for each record. The count fails on the code of before.
- `canon changes list` prints the same bytes before and after in this repository. Its times before and after are written to #374.
- Formatting, lints and the tests of staleness pass.

## Out of scope

- The diff of the changed paths, still asked for each record that declares a surface.
- The code tree of an old commit, still computed once for each such commit.
- Keeping what git said from one command to the next.
