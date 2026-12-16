---
kind: chore
---

# CI: keep pull request CI under 2 minutes while keeping full suite on main and release

Source: `.github/workflows/test.yml`, `.github/workflows/build-native.yml`, `.github/workflows/publish.yml`, `.github/workflows/pr-guard.yml`, `scripts/check-release-workflow-safety.py`, `scripts/build-scope.py`, `scripts/ci-scope.py`, `scripts/check-atip-l2-gate.py`, `monotide-haus/canon#258`, baseline run `49844594884`.

## Intent

Pull request CI takes 17m 45s on the test workflow (run `49844594884`) and 9m 54s on the native build workflow (run `49840022697`). Every pull request runs the full workspace integration suite, release benchmarks, native release binaries, and full ATIP deep L2 checks.

Desired outcome: pull request CI finishes green within 2 minutes wall clock using affected-crate selection and fast checks. Main pushes, manual runs, and releases keep all 3,943 offline tests, witness coverage, cost-shape benchmarks, and full ATIP deep L2 intact. No canon CLI behavior changes.

## Category

ci

## Invariants

- I1 ==**No test is removed and canon behavior does not change.**== Pushes to main and manual runs execute the complete suite: all 3,943 offline tests in two partitions, witness coverage, cost-shape benchmarks, and full ATIP deep L2.
- I2 Pull requests select affected crates from the diff and crate dependency graph. Non-CLI crates run sharded nextest, CLI changes run unit tests plus modified integration targets, and ATIP runs fast L1 with the fixture.
- I3 Native release builds run on release branches and manual dispatches across all four targets. Ordinary pull requests skip native release builds while dashboard changes still run the dashboard build.
- I4 Passing main or manual ATIP deep L2 runs record a tree pass marker that gates publishing. A main ATIP L2 failure blocks releases and files or updates a GitHub issue mentioning the commit author without blocking pull requests.
- I5 Every external action stays pinned to a 40-character commit SHA. Every job uses an allowed pinned runner, and required pull request check names stay unchanged.
- I6 Pre-existing flaky failures in partition 2/2 (#257) remain untouched and stay on main and manual runs.

## Checks

- ==**`just release-check` passes with 0 errors.**==
- All workflow safety, scope selection, native build scope, and ATIP release gate unit tests pass.
- Actionlint reports no new warnings on any workflow.
- Real pull request CI finishes green in at most 2 minutes wall clock.

## Out of scope

- Fixing the flaky remote or tier test failure tracked in #257.
- Changing any canon CLI command, output format, or test assertion.
- Consolidating integration test binaries under the CLI crate.

## Questions and assumptions

- Assumption: compiling all 196 CLI integration binaries takes about 2 minutes before tests start. Pull requests run CLI unit tests, doc tests, and touched integration targets, while main runs the full 3,943-test suite.
- Assumption: the negative action-pinning test fixture is restored to an unpinned ref and ignored by Renovate so automated pinning does not break safety tests.

Approved: journey 2026-12-16T17:49:57Z — "clean plan review: round 1 approve, no open blocker (review 01M9ZZ8B3K790BRT2SRTN2PB1Y)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9ZZ8B3K790BRT2SRTN2PB1Y) (code tree d6994dcf422a29dd66a134ef421d05511fe34631) (brief sha256:f07a383757afa1f7daab5483544511893789f007057cc878abaf999608e231b7)
