---
kind: chore
---

# Publish canon under the @monotide npm scope

Source: Buzz #agents-journey thread 46ff5113, messages 2a96843d and c737096e (the owner's instruction of 2026-12-16, relayed by the secretariat): the packages published on npmjs under `@journeykit` move to the scope of the GitHub organization that holds the repository, `monotide-haus` → `@monotide`.

## Intent

canon lives in `monotide-haus/canon` but its five npm packages are still published as `@journeykit/canon` and `@journeykit/canon-core-<platform>`. The `@monotide` organization exists on npmjs and holds no package yet. Desired outcome: the next release publishes `@monotide/canon` and `@monotide/canon-core-darwin-arm64`, `-linux-arm64`, `-linux-x64`, `-win32-x64`, and nothing in the repository names the old canon packages any more. canon itself does not change.

## Category

build

## Invariants

- I1 ==**One name per package.**== Each `package.json` `name` is the published name; no workflow rewrites it, and no alias, second package or fallback keeps the old name.
- I2 The launcher resolves its platform package under `@monotide` (`packages/cli/src/index.ts` `scope`), and its `optionalDependencies` name the four `@monotide/canon-core-*` packages at the launcher's version.
- I3 The publish and build workflows, the release scripts and their tests, the release smoke install and the tarball names use the new names; `just release-check`'s safety check passes.
- I4 Install commands in README, AGENTS.md, the website (English and Korean), the skills and the dashboard hint name `@monotide/canon`.
- I5 Recorded history is not rewritten: `.canon/` records and briefs, CHANGELOG entries of shipped releases and design/research notes keep the name they had.
- I6 `@journeykit/atip-check` stays: it belongs to the atip repository, which moves it in its own change.

## Checks

- ==**`bun test` in `packages/cli` passes.**==
- `python3 scripts/check-release-workflow-safety.py` passes; `scripts/test-release-workflow-safety.py` fails only its existing `test_rejects_mutable_action_ref`, as on main.
- `rg '@journeykit/canon|journeykit-canon|"@journeykit"'` outside the I5 history finds nothing.
- The pull request's CI is green.

## Out of scope

- The first publish under the new scope (an org token from security, once) and the trusted-publisher setup on npmjs; `npm deprecate` of the five old packages after the release.
- Moving consumers (pelago, forca, agent-governance, lots, oshiz-qa, rhei-ui, ci); their owners or Renovate move them on release day.
- Internal registry packages (`@kantoregion/*`), which stay as they are.

Approved: journey 2026-12-16T12:45:08Z — "clean plan review: round 2 approve, no open blocker (review 01M9ZE0GMPRPQM24VETGHNWKZE)" (delegated to orchestrator canon-orchestrator-scope under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9ZE0GMPRPQM24VETGHNWKZE) (code tree aaf5e141bc05e12317d35ef79c3a116cca6dbc2f) (brief sha256:30569dc42b8e12b0fdf0dd24f13e8f6cffb29c2c30a53237ba348006b8002538)
