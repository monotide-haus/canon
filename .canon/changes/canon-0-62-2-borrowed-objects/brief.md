---
kind: feature
touches: []
---
# Read the git objects a CI runner lends to a checkout

Source: `monotide-haus/canon#313`.

## Materials

- The design this builds on, one git path: docs/design/rust-coding-rules.md#10-one-git-path-039

## Intent

User names: `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GATE_DIFF_INVALID`.

A CI runner may keep copies of repositories, so that a job downloads less. It names them in `GIT_ALTERNATE_OBJECT_DIRECTORIES`, where the job's git finds old files and commits. canon removes this variable before it runs git, so it sees history missing. `gate check --diff` stops with `GATE_DIFF_INVALID`, unless the workflow first copies the value into the repository.

A variable of the shell once made canon record a result against another repository's commit. Since then git gets only the variables on a short list. This one went out with those that choose the repository, its index and where git writes. It chooses none of them.

## Desired outcome

- ==**canon reads the objects the variable lends, and a lent directory is only a place to read from.**==
- The repository, commit and index a command works on stay those of the repository named, and canon writes where it wrote before.
- In a repository that holds every object itself, each verdict, record and digest is the same with the variable as without it.

## User flow

1. F1 A CI job runs `gate check --diff` in a checkout whose older objects are lent → canon hands the variable to git → ==**the verdict is that of a full clone.**==
2. F2 The same run reads the code now and at earlier commits → canon's temporary index finds lent objects too → nothing is added to the repository or a lent directory.
3. F3 The variable names a directory that is not there → git skips it → the command succeeds if nothing is missing, else refuses and names the directory.
4. F4 A person reads the changelog and the design rule → both say that this variable reaches git and why it may.

## Step detail

### F1 The variable reaches git

- Every command benefits. The value is taken unchanged from canon's own environment and read as git reads it: several directories, relative ones, and the ones those list themselves.
- There is no new option, setting, message or warning.
- Every other git variable of the shell is treated as before.
- ==**One reading ignores the variable as before: the context pack's reading of uncommitted changes.**== Its hashed text shortens object ids more the more objects git can see. In a trial, lending 20,000 objects took the ids from 7 to 8 characters, which gives the same files another pack id.

### F2 The temporary index

- canon reads the code tree through an index and an object directory of its own. For them it lists where objects are: the repository's directory and those its alternates file names. The lent directories are added after these; none is replaced.
- New objects still go to canon's temporary directory alone. As with any git command, git may renew the time of a lent file to keep it from cleanup.

### F3 A directory that is not there

- git notes that the directory does not exist and goes on with the others.
- When an object is then found nowhere, the command refuses as it does today, and the message includes git's note with the path.
- A directory that exists but lacks the object gives the same refusal without that note.

### F4 Records of the change

- The changelog says which variable now reaches git and what it can change. The workflow step that copied it into the repository is no longer needed.
- The design rule for the one git path names it beside the other variables that pass.

## Acceptance

- F1:
  - The base commit's objects exist only in a lent directory: `gate check --diff` prints what a full clone prints. ==**Today it stops with `GATE_DIFF_INVALID`.**==
  - A repository holding everything, lent more than 20,000 packed objects: no output, pack id or digest changes.
  - Failure path: without the variable, the borrowing checkout is refused as today.
- F2:
  - The current commit's objects are lent as well. A test result records the code tree of a full clone. No file appears in either object directory. Today it is refused.
  - One object sits behind the repository's alternates file and one in the lent directory: both are read.
  - Failure path: taking either directory away makes the command refuse, naming what git could not read.
- F3:
  - A missing directory listed beside the good one: the check passes. Today it is refused.
  - Failure path: only a missing directory: `GATE_DIFF_INVALID`, and the message holds its path. Today it does not.
- F4:
  - The check of the allowed variables, the changelog and the design rule name this one.
  - Failure path: a shell that points git at another repository, index or object directory still changes no answer and writes nothing there.

## Questions and assumptions

- Decision: every git call gets the variable. Rejected: only the call that lists the diff, since the same run reads those objects again; writing the directories into the repository; a canon setting that repeats what the job says.
- Decision: the context pack keeps its reading. Rejected: an id that changes on such runners; a fixed length for short ids, which changes pack ids of large repositories once. So it still fails in a checkout that holds a changed file's old content only in a lent directory.
- Assumption: a commit that only a lent directory holds can now be read, so canon may judge a record it could not before. The present workaround does the same.
- Assumption: a short commit id a user types may become ambiguous; git then refuses it, as in the job's shell.
- Assumption: git stores no second copy of a lent object, also in the server mode's copy of the records.

## Out of scope

- The other git variables, among them the one server-side hooks use to redirect new objects.
- Setting up the runner or its copies.
- A context pack in a checkout that lacks its own objects.

Approved: journey 2026-12-23T13:48:27Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHJ5CKZHSANCX0C35123A0T)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHJ5CKZHSANCX0C35123A0T) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:5425238f490126db9cebf7af449722bc12a241dd8c47aed4c0ca9b00452c589e)
