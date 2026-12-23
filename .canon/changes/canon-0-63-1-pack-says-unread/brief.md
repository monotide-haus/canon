---
kind: feature
touches: []
---
# A context pack reads lent objects and says what it could not read

Source: `monotide-haus/canon#409`.

## Materials

| sentence of the design (place) | this brief | difference and why |
|---|---|---|
| "replay and evaluation MUST use the recorded run inputs and injected guidance." ([Reproducible context](ARCHITECTURE.md#2-every-run-has-reproducible-context)) | F1 | none: lent objects give the inputs that a full clone records. |
| "Missing optional lineage is preserved as missing data, not guessed from a provider projection." ([Reproducible context](ARCHITECTURE.md#2-every-run-has-reproducible-context)) | F2, F3 | The uncommitted changes are not optional lineage. The rule is the same: what is missing is said, not replaced by file names alone or by "clean". |

## Intent

User names: `context-packs create`, `context-packs get`, `dispatch begin`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`.

A context pack records what a run worked from, including a digest of the uncommitted changes. When git cannot produce those changes, canon hashes only the names of the changed files, or records a clean tree, and says nothing. A CI checkout that borrows old objects through `GIT_ALTERNATE_OBJECT_DIRECTORIES` is such a case: canon reads them everywhere but here. A missing object, a file that cannot be opened and a required content filter that cannot run are others.

## Desired outcome

- ==**A checkout that borrows objects gets the digest a full clone gives.**==
- What git still cannot read is named in the pack and in the answer. The pack is made and the run starts.
- A repository without a commit, and a folder outside git, are recorded as before.

## User flow

1. F1 A CI job creates a pack in a checkout whose old objects are lent → canon reads them → ==**the digest is that of a full clone.**==
2. F2 A user creates a pack, or starts a run with `dispatch begin`, where git cannot read a changed file → the answer names the file and git's message → `context-packs get` shows the same later.
3. F3 A pack before the first commit, or outside git → made as before, with no note.

## Step detail

### F1 Lent objects count

- The hashed changes write object ids in full, so they no longer depend on how many objects git sees.
- So the digest of a tree with uncommitted changes differs once from the one an earlier release gave. A clean tree's does not.

### F2 The pack says what is missing

- Every changed file git can read is still hashed with its content.
- When git cannot even list the changed files, the pack says so and does not call the tree clean.
- ==**The note is part of the pack's id.**== There is no refusal and no new error code.

### F3 Nothing to compare with

- Before the first commit, and outside git, canon asks only for what it can get, as today.

## Acceptance

- F1:
  - A changed file's old content is only lent: two different edits give two digests, each that of a full clone. ==**Today they give one.**==
  - Failure path: without the variable the pack is made and names the file.
- F2:
  - An old object is gone: record and answer name the file and give git's message. An edit of another, readable file still changes the digest.
  - A required filter cannot run: the pack does not say the tree is clean. Today it does.
  - `dispatch begin` in the same state starts the run, and its pack carries the note.
  - Failure path: when git reads everything, there is no note and the record has no new field.
- F3:
  - No commit, and no git: the digest is as before and there is no note.
  - Failure path: after the first commit, the same folder with an unreadable change carries the note.

## Questions and assumptions

- Decision: say it, do not refuse. No run is known to have been harmed, and a refusal would stop runs from starting.
- Decision: full ids. Rejected: short ids, whose length grows with the objects git sees, so lent objects would change a pack's id.
- Rejected: hashing the unreadable file's bytes instead, which would give two kinds of digest.
- Assumption: an earlier release reports a pack that carries the note as damaged. It reads other new packs.

## Out of scope

- The content of untracked files, which no pack has hashed.
- A repository that git will not open at all, which is still read as no repository.
- Packs already made.

Approved: journey 2026-12-23T17:38:14Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHZA5HT2MG5N582YAZSKEG0)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHZA5HT2MG5N582YAZSKEG0) (code tree 97b39810d0add8e838f60233f291a59dba3f76bc) (brief sha256:780b4972ef44308c5329c7ddd64b7949b45e0a5315aab756abd17190b3a968a9)
