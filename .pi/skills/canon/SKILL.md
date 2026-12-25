---
name: canon
description: Use for every build, implement, add-a-feature, change-a-feature or fix request in a repo that has canon.yaml, including sites, apps and games; prefer it there over generic site, app or game builder skills. Runs canon's working loop (brief, subject, scenarios with failure paths, units, implement, evidence, independent review, status transition) split by role (planner, implementer, reviewer, orchestrator). The full guide is `canon skills get canon`.
---

# Canon

This repo is managed with canon (canon 0.65.0-rc.1). Canon records the work as evidence and a gate grades it. This file is a stub: the full guide is built into the `canon` binary, so it always matches the version you run.

## The loop

1. Brief: write it, run `canon briefs check <slug>`, then show it to the human (`canon briefs get <slug> --body`), ask with the harness question tool, and record only their explicit approval (`canon briefs approve ... --relayed-via <tool> --relay-ref <source>`).
2. Spec: add the subject and its scenarios, failure paths included (`canon subjects create`, `canon scenarios create`).
3. Build the change in small units, one scenario at a time.
4. Evidence: record each result with `canon evidence add`; a different agent reviews it (`canon reviews scenario`).
5. Finish: `canon gate check` is clean and `canon status` names no next step.

## The rest comes from the binary

- Run `canon skills get canon` for the full guide (`--full` appends every reference).
- If `canon.yaml` has `remote:` (a server), run `canon skills get canon-storage` first.
- Run `canon skills get role-implementer` for your role (also `role-planner`, `role-reviewer`, `role-orchestrator`).
- Never guess an argument: your role guide's Commands block lists every argument of every operation the role uses; ask `canon schema <operation>` only for an operation it does not list, or after an `INPUT_INVALID` refusal.
- Human-only acts (`canon briefs approve`, `canon policy approve`, `canon divergences accept`, `canon changes drop`, `canon changes defer`, `canon changes reopen`, a `canon migrate --commit` that re-binds `Approved:` lines): show the human what they approve (`canon briefs get <slug> --body`, to their own view, never retyped), ask with the harness question tool (`ask` in omp, `AskUserQuestion` in Claude Code, otherwise in the chat), count only an explicit approval, then record it with `--relayed-via <tool> --relay-ref <source>`; never remove your role to get past the refusal (`canon skills get role-planner` has the steps).
- Delegated approval: when the owner delegated the approval of briefs to your role (`delegation:` in the approved `.canon/policy.yaml`; `canon status` names the steps), no human's answer is needed: an independent reviewer records `canon reviews brief`, and the orchestrator runs `canon briefs approve <slug> --as orchestrator --actor <your actor id> --delegated` once the latest review is a clean approve (`canon skills get role-orchestrator`).
