---
kind: chore
touches: []
---

# `canon status` works each thing out once

Source: monotide-haus/canon#374.

## Intent

In a large repository one warm `canon status` takes about 4 s of processor time, in canon's own 4.4 s. About a third of it is work done again:

| Repeated work | Large repository | canon's own |
|---|---|---|
| Judging a subject's briefs again for each of its scenarios | 953 times, 1.0 s | none |
| Parsing `canon.yaml` | about 2,000 times | about 900 times |
| Judging the approval of a brief, outside the first row | 756 times for 322 briefs | about 850 times for 130 briefs |
| Taking each record out of a temporary git index | 0.1 s | 0.4 s |
| Asking git the same question about a commit | none | 68 questions, twice each |

Status is to do each of these once.

## Category

infra

## Invariants

- ==**Every answer of `canon status`, `canon evidence add` and `canon gate check` stays the same bytes: text, JSON, order, warnings, errors and exit codes.**== The list of files status says it read is part of that.
- What is remembered belongs to one status. The dashboard, a batch and the next steps of a write each see the files as they are when they ask.
- A `canon.yaml` that is missing, cannot be read or does not parse gives each reader the answer it gives today.
- Whether evidence is held back by a brief is decided by one rule, for status and for `evidence add`.
- The code tree of a repository has the same id as before, also with staged changes, submodules, renamed or missing files.

## Checks

- Counts that a test holds and that fail today, for one status:
  - ==**each brief's approval is judged once;**==
  - `canon.yaml` is parsed once for the briefs;
  - the briefs of a subject are worked out once, however many scenarios it has;
  - git is asked once about each commit that evidence names.
- The code tree is written without removing records one by one, and equals the tree of the former way in the cases the invariant names.
- Two statuses in one process, with a brief, its approval or `canon.yaml` changed between them: the second gives the new answer.
- In canon's repository and in one other large repository, status prints the same bytes as 0.62.1, but for the version and what 0.62.2 changes on purpose.
- Processor time against 0.62.1, five runs each, side by side: at most 0.68 of it in the large repository and 0.80 in canon's own. The numbers are written to #374.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- Judging the text of a brief, which is most of what is left.
- Remembering anything from one command to the next.
- Building canon for speed instead of size.

Approved: journey 2026-12-23T15:50:49Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHR1430VG5EA2BE2GJMS2AY)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHR1430VG5EA2BE2GJMS2AY) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:6975731a6123184a56762f46df273ae6ce94a28f813abdbcb91980c6a7f48504)
