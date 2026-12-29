# Agent instructions (canon)

This repository holds Canon, a 12-crate Rust workspace (`crates/`) and Bun package workspace (`packages/`) shipping the `canon` CLI (`@monotide/canon`). Read `README.md` for quick-start commands and `ARCHITECTURE.md` for subsystem boundaries, invariants, and knowledge ownership.

## Repository layout and knowledge classes

- `crates/`: 12 Rust crates (`canon-model`, `canon-store`, `canon-ingest`, `canon-gate`, `canon-learn`, `canon-report`, `canon-cli`, `canon-fmt`, `canon-policy`, `canon-vocab`, `canon-plugin`, `canon-server`). `atip` is an external crates.io dependency (`0.8.0`), not a workspace member.
- `packages/`: Bun workspace for the `@monotide/canon` launcher (`packages/cli`), prebuilt native packages (`packages/core-*`), dashboard (`packages/dashboard`), and documentation site (`packages/website`).
- `docs/`: Design records (`docs/design/`), generated CLI spec (`docs/cli/canon.cli.json`), remote deployment guides (`docs/remote/`), and research notes (`docs/research/`).
- Canonical sources (`ARCHITECTURE.md`, `canon.yaml`, `crates/`, `.canon/specs/`, `canon/skills/SKILL.src.md`) are authoritative. Provider projections (`.claude/`, `.agents/`, `.omp/`, `.pi/`) are generated from `canon/skills/` with `canon skills-install --skills-source canon/skills` (or `canon skills-install` after rebuilding `canon-cli`); edit the canonical source and regenerate instead of editing projections by hand.
- Empirical memory in `canon-learn` is evidence-derived and never rewrites canonical policy or architecture.

## Coding and documentation rules

- **Toolchain:** `rust-toolchain.toml` pins the Rust channel (`1.100.1`) shared by local builds, CI jobs, and release workflows.
- **Lints and boundaries:** Root `Cargo.toml` (`[workspace.lints]`) and `clippy.toml` define the workspace lints (`docs/design/030-rust-coding-rules.md`). Production code (`--lib --bins`) forbids `unwrap()`, crate sources forbid `pub(super)` and `pub(in ..)` (`scripts/check_visibility.sh`), and every `git` invocation in `crates/*/src` goes through `canon_store::git::GitCall` (except `crates/canon-server/src/git.rs`, which cannot depend on `canon-store`; enforced by `scripts/check_git_boundary.py`).
- **Generated files:** Do not hand-edit generated blocks or specs.
  - Regenerate `canon:generated` blocks (`CHANGELOG.md`, `canon/skills/reference/role-*.md`, `packages/website/src/content/docs/{,ko/}cli.mdx`) with `just docs` (`CANON_BLESS_DOCS=1 cargo test -p canon-cli --test docs_generated`).
  - Regenerate `docs/cli/canon.cli.json` with `CANON_BLESS_CLI_SPEC=1 cargo test -p canon-cli --test cli_spec`.
  - Regenerate `conformance/cases/` expectations with `just conformance` (`conformance/regenerate.sh`).
- **Workflow safety:** External GitHub Actions must be pinned to full commit SHAs and runners must come from the pinned list in `scripts/check-release-workflow-safety.py`.

## Verification recipes

Run `just` to list all contributor recipes (defined in `justfile`):

- `just lint`: workspace clippy (`-D warnings`), production no-`unwrap` clippy, and `scripts/check_git_boundary.py`.
- `just test`: workspace tests (`cargo test --workspace --locked`).
- `just gate`: build `canon-cli`, run `canon inventory sync`, and run `canon gate check`.
- `just release-check`: run `scripts/check-release-workflow-safety.py` and the release script test suite.
- `just atip-static` / `just atip` / `just atip-deep`: run `@monotide/atip-check` (`tools/atip-check/`) against `docs/cli/canon.cli.json` (static) or the built binary.
- `python3 scripts/check-knowledge.py --as-of 2026-12-25`: validate `canon/knowledge-index.json` paths, primary links, and review metadata.

<!-- canon:begin -->

## Canon

Features in this repo are managed with canon. Start with `canon status`,
and run `canon skills get canon` for the full guide before you change a
feature.

Your role guide's Commands block lists every argument of every operation the role uses; run `canon schema <operation> --json` only for an operation it does not list, or after an `INPUT_INVALID` refusal. Pass
`--json` and read `error.code` and `error.hint` when a command fails.

Roles: if you were spawned as one (planner, implementer, reviewer, orchestrator), set `CANON_ROLE` (or pass `--as`) and run `canon skills get role-<role>` for what the role does; with no role, follow `canon status`.

Before you start something, look whether it exists or somebody has it: `canon works search <word>`, then `canon works open <item>` (`canon skills get canon-works`).

The loop:

1. Brief: for a new subject or a scope change, write the PRD brief in the change's `.canon/changes/<slug>/brief.md` (intent, outcome, user flow `F1`, `F2`, …, step detail, acceptance, questions and assumptions, out of scope), in the `language:` of `canon.yaml` (unset: the request's language, with "which language?" in the questions). Run `canon briefs check` until it has no blockers, then show it to the human in that language with `canon briefs get <slug> --body` (their own view, never retyped) and ask with the harness question tool (`ask` in omp, `AskUserQuestion` in Claude Code, otherwise in the chat): build and attest nothing for that scope until the human answers. The approval is never assumed, even when the human said they cannot answer until you show it. Only an explicit approval counts; a question or a condition is a revision request, and no answer records nothing. One human answer approves the brief, and with the first one the policy (a policy changed since its approval takes `canon policy approve`); record it in one call: `canon briefs approve <slug> --approver <their name> --note "<their words>" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or the human runs the call themselves, or approves on `canon dashboard`); never unset your role (`env -u CANON_ROLE`, no `--as`) to run it yourself. Never approve without a human answer. The one exception is a repository whose `.canon/policy.yaml` holds a `delegation:` grant for your role: once another session's independent `canon reviews brief` of the brief as it stands now ended in `approve` and no `blocker` finding is open, approve with `canon briefs approve <slug> --delegated`; a reviewer records its P0 and P1 findings as `blocker`. Where the grant says `requires: approver-reading`, no plan review is needed: a session of the granted role that wrote no version of the brief reads it and approves with `canon briefs approve <slug> --delegated --note "<its own words>"`. An approval holds until its change ends: an edit after it is a warning, and only a changed user flow, out of scope or kind of a brief a person approved, or a risk added to `touches` that the delegation keeps for a person, needs a new answer.
2. Subject: `canon subjects create`, then `canon changes create` for the change (`--change-kind chore` for a refactor, dependency, build, CI or infra change that alters no behavior: short brief, no scenarios, the suite run again with `canon evidence add-all`, then one change-level review with `canon reviews change <slug>`; behavior-changing work is never a chore); it writes the brief skeleton `.canon/changes/<slug>/brief.md`. A change from an external plan (a superpowers plan document) gets its brief there too: a `brief.md` whose `Source: <path>` line points at the plan; canon never edits the plan.
3. Scenarios: `canon scenarios create --flow <F-id>`, one per behavior of a flow step, failure paths included (`--case failure`).
4. Units: split the work; one actor id and session per unit.
5. Implement: tests named by scenario id.
6. Evidence: `canon evidence add` (it promotes itself under `write: { promote: auto }`; only under `write.promote: manual` run `canon gate promote` after it).
7. Independent review: a different session (a separate process with its own session id, never this session under another label; without a subagent tool, start one), one that can run the checks it signs off, records `canon reviews scenario` (or `canon reviews change` for a chore) and `canon findings create`, on every change; a reviewer that cannot run the tests says so and does not sign off.
8. Transition: `canon subjects move`, with `canon gate check` clean; move to `shipped` yourself once its guard passes, unless the brief says the human ships. The ship guard and `canon evidence add` refuse while the brief is unapproved or an edit of it needs a new answer, and shipping also needs every flow step covered by a scenario with a failure case; they are backstops, the stop is at step 1.

Done when `canon gate check` exits 0 and `canon status` names no next step for the subject (`canon subjects get <id>` reads where it stands).

Inside an approved scope, never stop for a human: fixes, follow-ups and review rounds stay in the approved change, never `canon changes create` (a new change is a new scope), and go straight to scenario, implement, evidence and review; a corrected brief keeps its approval, and only a follow-up that adds or changes a flow step of a brief a person approved needs a new answer. `tasks.md` is an optional work note nothing gates on. When no human can answer one of the brief's questions, write your assumption into the brief and proceed on it; that covers the brief's questions and work inside an approved scope, never the approval. `.canon/policy.yaml` is what the gate grades against.
<!-- canon:end -->
