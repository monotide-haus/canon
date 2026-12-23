---
kind: chore
touches: []
---

# One connection for the local progress database

Source: monotide-haus/canon#257.

## Intent

canon keeps run records in `.canon/progress.db`. SQLite puts two more files beside it, `-wal` and `-shm`, and removes them when the last connection closes. canon opens up to five connections. When two are open as a command ends, both can close at the same moment; each sees the other and neither removes the files. So even `canon purge` without `--commit`, which only previews, sometimes leaves two new files. With 0.62.0 on a busy 32-core machine, 43 of 9,600 previews did. In canon's CI a test that compares a directory before and after fails now and then. With one connection there is no second one to close beside it.

## Category

infra

## Invariants

- ==**Every command reads and writes the same records and gives the same answers, errors and exit codes.**==
- While a command runs the two files are there as today, readable by their owner only.
- Two commands on one database wait for each other as long as today.
- Inside one command nothing needs a second connection. The three transactions (a batch write, a rename of record keys, the removal of retired kinds) send every statement on their own connection. No other call keeps one.

## Checks

- ==**A test runs purge previews in parallel and finds neither file after any of them. It ends within seconds.**==
- A unit test of the purge preview, with the first connection held away, fails with a second connection in every run.
- The tests that see both files while the database is open, private to the owner, pass unchanged.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- Files left by a command that was stopped by force.
- The server's database.
- Other tests that fail now and then.

Approved: journey 2026-12-23T15:08:41Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHP4E86SQY15DWZ974S4A81)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHP4E86SQY15DWZ974S4A81) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:05a0f96d10ace5a22d17d763822e9a13582f171d966dae670f4715ab50c7d804)
