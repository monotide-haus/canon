---
kind: chore
touches: []
---

# Compute the code tree over the code alone, once per command

Source: monotide-haus/canon#362.

## Intent

Most writes note which code they saw: canon computes a tree of the working files without its own records. To do so it first looks at every tracked file, records included, and asks git for the size of each. In canon's own repository that is 80,973 files, of which 3,234 are code. One approval does it twice and spends 33 of the 62 seconds of its git calls there. Everybody waits for this at each approval, test result and review, and the wait grows with the records.

## Category

infra

## Invariants

- ==**Every command records the same code tree as before and calls the same work trees changed: byte for byte the same id for the same files.**==
- A file changed within the same second, a file git was told not to look at, a file a filter or a line-ending rule converts, a deleted file and an untracked file count as they do today.
- The repository's own index is never locked or written.
- When git cannot answer the short way, canon reads the files as it does today and gives the same id.
- A command that writes a code file itself and then needs the tree again sees its own write.

## Checks

- ==**A count shows that an approval computes the code tree of the working files once, and that git is asked for the size of no record file. The count fails on the code of today.**==
- For each case of the second invariant, the id is compared with that of a plain computation that reads every file.
- The same comparison holds with excluded paths and record folders set in the configuration, at the root and in a subfolder.
- Time and number of git calls of one approval, one test result and one review, before and after, in canon's repository and in one other large repository, are written to #362.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- What counts as code.
- Reading the archived records of other scenarios (`canon-0-61-6-own-history`).
- The other git calls of an approval.
