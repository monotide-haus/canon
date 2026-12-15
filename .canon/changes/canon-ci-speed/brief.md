---
kind: chore
---

# CI time: run the offline suite with nextest, in two partitions

Source: .github/workflows/test.yml, scripts/check-release-workflow-safety.py, monotide-haus/ci .github/workflows/rust.yml at 0a34021529d13af0a562d7862bfeb34c495e46ec (v1.3.1); measured on runs 49566396727 and 49539419266 (`gh api repos/monotide-haus/canon/actions/runs/<id>/jobs`)

## Intent

A pull request run of the Test workflow takes 27 to 29 minutes. The job `offline` takes 26 to 28 of them, about 20 in one step that runs the workspace suite with `cargo test`, one test binary after another. The shared job `rust` takes 14 to 21 minutes and runs the same tests with nextest.

| Run | Wall | `offline` | `rust` | `atip` | corpus-size |
| --- | --- | --- | --- | --- | --- |
| 49566396727 | 1716 s | 1668 s | 1273 s | 362 s | 247 s |
| 49539419266 | 1605 s | 1575 s | 865 s | 234 s | 269 s |

Desired outcome: `offline` runs its suite on two runners and stops being the longest job; the suite runs once less where the shared workflow allows it. No test assertion and no canon behavior changes.

## Category

ci

## Invariants

- I1 ==**No test is removed or skipped, and canon does not change.**== The two partitions run exactly the 3943 tests today's suite step runs, each once; the 26 ignored stay ignored. The four tests of the fresh-HOME DuckDB step, the doc tests and the ignored no-network check still run.
- I2 `offline` runs the suite with cargo-nextest in the same network namespace, as the same user, with the same four skips. A pinned version is installed by an install action pinned to a full commit SHA.
- I3 `offline` is a matrix of two partitions (`--partition hash:k/2`). Every other step (gate, start cost, fresh-HOME DuckDB, three callers, 0.50.0, Forgejo, witness) runs once per run. The legs share them to balance their time.
- I4 The witness check still holds the record of the whole suite against the spec. Each leg hands over its record, and one job after the matrix merges and checks them.
- I5 A seeding run on main runs no test, gate, measurement or witness, as now. `record` waits for every job, and `just release-check` passes.
- I6 `rust` is narrowed only by an input of the shared workflow at its pinned commit; with none, it stays as it is and the report says so.

## Checks

- ==**`just release-check` passes.**==
- The nextest summaries of the two legs add up to 3943 tests run, as the suite step of run 49566396727 did. The 4 skipped tests run in the DuckDB step as now.
- The pull request run is green; its job durations are listed next to the two baseline runs.
- The witness job fails when a leg's record is missing; each other step runs once in the run.

## Out of scope

- Forking or editing the shared `rust` workflow, or moving its pin.
- Changing any test, the nextest profile, or the other jobs (`atip`, corpus-size, `clippy`).
- Balancing the partitions by measured time: the hash split is by count.

## Questions and assumptions

- Assumption: the shared workflow at its pinned commit has no input that skips or narrows its tests (its inputs are the runner, cache, working directory, features, sparse checkout and mise). `rust` keeps its nextest run, so its 14 to 21 minutes become the floor of the run; removing that run needs an input added in monotide-haus/ci first.
- Assumption: nextest alone is a small gain (the `rust` job's nextest took 799 to 1193 s against 1152 to 1224 s for cargo test); the gain is the two partitions.
- Assumption: the install action is the one `rust.yml` already pins, and the nextest version is the newest in that action's manifest at its pinned commit.

Approved: journey 2026-12-15T16:09:00Z — "clean plan review: round 1 approve, no open blocker (review 01M9X7AT3A76E2JSNPD9TXXWE1)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9X7AT3A76E2JSNPD9TXXWE1) (code tree 256326c84b2b2d9ef7fcca5f89068d3533e7a6e8) (brief sha256:f78aa02e6aaca35bdd21c2d67e857142ea788e5888b53edc556e43d11656c79e)
