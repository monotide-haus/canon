---
kind: feature
touches: []
---
# canon shows short numbers and takes them back

Source: digests and record ids of 26 to 71 characters in the text canon prints.

## Intent

canon prints digests of 71 characters, commit ids of 40 and record ids of 26. A person reads them aloud, an agent copies them into the next call, and neither needs that length to tell one from another. A record id starts with its time, so cutting it short gives the same head to records made together.

## Desired outcome

==**Every digest and record id canon shows in text is eight characters, and every command takes those eight back.**== Records and `--json` keep the long values, and every comparison is long against long.

## User flow

1. F1 canon prints a digest or commit id in text → it shows the first 8 hex digits, without `sha256:` → the reader has a short number.
2. F2 canon prints a record id in text → it shows the first 8 hex digits of the SHA-256 of that id → the record's short number.
3. F3 A command is given a short number → canon finds the one long value it names → ==**the command compares and records the long value.**==
4. F4 The short number names several → canon refuses and lists them until they differ → it chooses none.
5. F5 A caller reads `--json` or a record → the long value is there → nothing that reads it changes.

## Step detail

### F1 A hash

- A hash value of 40 or more hex digits: commit, tree, digest. Lowercase.
- ==**Two different values with the same eight in one line are both shown longer until they differ.**==
- A value inside a path or a file name stays whole, and so does a file's text shown as it is (`briefs get --body` and its `Approved:` line).

### F2 A record id

- Reviews, runs, workflow events, strategies and other ids of the ULID shape. Nothing is stored: a record written by an older canon has a short number too.
- Names people gave stay whole: versions, pull request numbers, branches, change slugs, scenario ids, finding names, session ids.

### F3 Finding

- A command takes the long value, or 8 or more digits of the short number.
- That holds for a digest given to approve or review. It is looked for among the texts canon knows for that brief: what the work tree was shown, the committed versions and the text now. Two of them with the same eight are refused as several, so a text made to share its head cannot pass for the one that was read.
- A plan digest stays whole: a preview writes nothing, so there is nothing to find it in. canon keeps printing the exact command to paste.
- It holds for a review, run or event id, and for a context pack or strategy id.
- The long id given as before keeps working.

### F4 Several

- The refusal is `INPUT_INVALID` with each candidate's number, longer until they differ. A number that names nothing is refused too.

### F5 Long values

- No stored value and no field of `--json` changes its meaning. canon 0.62 reads every record.

## Acceptance

- F1: ==**a text answer that names a digest shows eight hex digits and no `sha256:`.**== Failure: a digest inside a path is shown whole.
- F2: a review id is shown as its short number. Failure: a change slug and a session id are shown whole.
- F3: a command given the short number acts on that record and writes its long id. Failure: a short number that names nothing is refused.
- F4: two records with the same head are both listed, longer, and nothing is written.
- F5: the same answer in `--json` holds the long values.

## Questions and assumptions

- Decision: the short number is computed each time. Losing nothing, it needs no migration.
- Decision: a value recorded and not looked up (an evaluator or skill digest) is still given whole.

## Out of scope

- A short number field in `--json`.
- The dashboard and report pages.

## Materials

- [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval): an approval still binds to the whole text that was read.

Approved: journey 2026-12-23T16:04:15Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAHSZYDJ9ZV1A3TJQWH6QRZC)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHSZYDJ9ZV1A3TJQWH6QRZC) (code tree 0f8ce1a12f1d6299f8e59958f8f9d0e7a8a9ffce) (brief sha256:e1da4b92484cd9864a906a8797be0365801a3dbfcfd5b716f4b84d4f2d3a1433)
