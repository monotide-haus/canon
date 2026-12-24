---
kind: feature
touches: []
---
# A stored JUnit report does not name the machine

Source: monotide-haus/canon#411.

## Intent

Test runners such as cargo-nextest, bun and pytest write the name of the machine into a JUnit report, as the `hostname` attribute of its test suites. `canon evidence add` stores the report as it is under `.canon/artifacts`, so a public repository publishes the name of a developer's machine or of a CI runner with every such record.

## Desired outcome

==**The stored copy of a JUnit report carries no `hostname` attribute.**== Its digest on the record is the digest of the stored copy, so it verifies as every other attachment does.

## User flow

1. F1 A user binds a JUnit report that names the machine → canon stores a copy without the name → ==**the rest of the report is byte for byte the same.**==
2. F2 The report file changes after canon read it and before canon stores it → the write is refused as before → nothing is stored.

## Step detail

### F1 The stored copy

- Only the `hostname` attribute of the suite elements goes. The file on disk is not touched.
- A report without one is stored byte for byte, with the digest it has today.
- This holds for every command that takes `--report junit:`.
- A file bound with `--artifact` is stored as it is.

### F2 A changed file

- ==**The check compares the copy to be stored with the digest taken when the report was read.**==

## Acceptance

- F1: ==**the stored report has no `hostname`, and `canon gate check` and `canon artifacts verify` accept it.**== Failure: the text `hostname` in a test name or in a test's output is kept.
- F2: a report changed between the read and the store is refused. Failure: an unchanged one is stored.

## Questions and assumptions

- Decision: leave the name out without a warning. Rejected: keeping the bytes and warning, because the name is published all the same.
- Decision: reports already stored stay, since records hold their digests.
- A report that named its machine gets another digest than an older canon gave it.

## Out of scope

- Reports already stored.
- Other places a report may name a machine, such as its properties or its output.

## Materials

- [Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence): a record holds the digest of what is stored.

Approved: journey 2026-12-23T16:05:01Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHSG8NDQZNQS5YA4WX96KJD)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHSG8NDQZNQS5YA4WX96KJD) (code tree 90423744d7e06ddc80aa1bb3608c60c5e73647c6) (brief sha256:c759b6dc90d0c807849605e4652b155c2515956f5172f5e32320eccaec517298)
