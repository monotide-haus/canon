---
kind: chore
touches: []
---

# Compute the code tree from the repository's own index

Source: monotide-haus/canon#336, #362, #364 (write commands that run for minutes); the measured design of the unapproved draft `canon-0-41-code-tree-speed`.

## Intent

A record names the code it saw by the id of a tree computed from the work tree. Today canon starts that computation from an empty list of files, so git reads and hashes every file of the repository, changed or not. `canon gate check` can do it twice in one run. On a loaded machine this read is a large part of the minutes that a write command takes in a large repository.

This change is one of two causes. The other is that a command reads the same ledger records many times, and it is the larger one in #364. That issue is related to this change and stays open after it.

## Category

infra

## Invariants

- ==**The id of the code tree is the one canon computes today, in every state of the index and the work tree except the one named below.**==
- Git reads the files that changed and the files whose cached state proves nothing. It skips the others.
- One command computes the work tree's code once for the gate, the status and the code scopes together.
- The repository's index is only read. canon never writes it, never takes its lock and creates no file in the git directory.
- An index that is missing, broken or locked by another git refuses nothing. The id is the same and the computation takes as long as today.
- The exception: a content filter kept the size of a file, and its rule was removed after the commit. Git's own status calls that file clean. canon then names the committed content, where today it names the unfiltered bytes. An edit of the file is still seen.
- Output, records, exit codes and options stay as they are. No option or environment variable is added.

## Checks

- ==**Each state below is compared with plain git reading every file.**==
- Content: clean, modified, untracked, ignored, deleted, renamed, mode change, link, submodule.
- Index: staged only, staged and changed again, intent to add, unmerged, force-added, removed from the index only.
- Hidden changes: assume-unchanged and skip-worktree files that differ on disk, sparse checkouts with and without a cone, a sparse index.
- Stat: a same-size edit within the timestamp of the index, and one with its time put back under weaker stat settings.
- Conversion: line ending rules and filters given after the commit, a line ending setting that is gone.
- Index file: split, missing, empty, cut, locked, rewritten by another git during the call, with a file monitor, of a linked work tree.
- A count shows that an unchanged file is not read again, and that one gate check reads the work tree once.
- `canon status` and `canon gate check` print the same bytes before and after on three large repositories.
- Formatting, lints, the git boundary check and the tests of the store, gate and command line crates pass.

## Out of scope

- Reading each ledger record kind once per command: the next change, `canon-0-61-3-ledger-rescan`.
- Releasing the repository write lock before the next steps are computed.
- Refreshing the repository's own index.

Approved: journey 2026-12-22T11:11:48Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAEPZK2TVSB1VFMV8XKQDVDY)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAEPZK2TVSB1VFMV8XKQDVDY) (code tree 21d70c4ee194a2bd4344b313d12135ffc3cb5226) (brief sha256:efc3508b21ade2ff0f636dc06f5e0507be3d0783861350b7ce9a533569a646ad)
