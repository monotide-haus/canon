---
kind: chore
---

# Ask git about all base commits in one batch

Source: monotide-haus/canon#374.

## Intent

To judge staleness canon starts three git processes for every commit that evidence names: whether it is there, whether HEAD descends from it, and how many commits lie between. In a repository with 26,000 records and 361 such commits, `canon status` starts about 1,090 git processes, and it spends most of its time on them.

## Category

infra

## Invariants

User names: `base_missing`, `git_unavailable`.

- ==**Every command gives the same answer as before: the same text, the same JSON, the same exit codes, the same records.**==
  - One exception. Where a history has commit dates that run backwards, git's own count of the commits since evidence can be too high. The batch counts exactly, so such evidence may no longer be called too old. `canon changes list` and `canon changes get` still use git's count.
- A commit that is not there is still `base_missing`, and a question git does not answer is still `git_unavailable`, never the other way.
- Nothing is kept between two commands.
- One base commit alone is asked about as before.

## Checks

- ==**A test asks about every base commit both ways, one by one and in the batch, and the two answers are equal.**== It does so in histories with merges and with a commit missing. It does so with ids of a tag, a tree and a blob, and without a head. It does so in shallow and partial clones, and with grafts and replace refs. It does so with a commit removed, emptied, damaged or unreadable.
- A git that hangs on the batch is stopped at its deadline, and every commit is then asked about one by one. `canon gate check` and `canon status` answer as they do without the hang.
- A count shows that a commit the batch answers for is not asked about one by one. The count fails on the code of before.
- `canon status` and `canon gate check` print the same bytes before and after in a repository of 26,000 record files. Their times, before and after, are written to #374.
- Formatting, lints and the tests of staleness pass.

## Out of scope

- The diff of the changed paths, still one call for each base commit of evidence that declares a surface.
- How canon waits for a git process.
- Keeping what git said from one command to the next.
- `canon changes list` and `canon changes get`, which judge each evidence record by itself. They ask about one commit at a time, as before. Sharing git's answers across one such call is a later change.

Approved: journey 2026-12-24T02:42:37Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAJYS0RZN3AJ4E78YSAQ4GD0)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJYS0RZN3AJ4E78YSAQ4GD0) (code tree 1b1b5de1262614923efb8e2f0f4d2d6a0fa2638d) (brief sha256:bde90f049f0f967be5a8701bbf19e01acb24dda97ccc5e0cbe9458ca8b9c70ee)
