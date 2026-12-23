# Brief pass: align

Check that scenarios cover the brief's flow, and that the brief still says
what the scenarios prove. Run it after scenarios exist, or when the check
reports `brief.flow-uncovered` or `brief.flow-no-failure`, which gate
shipping, not approval.

## Scope

The flow steps of the current change against the `.feature` scenarios that
carry `@flow:<change>.<F-id>` (written by `canon scenarios create --flow <F-id>`).
A chore adds no scenarios and has no flow: this pass does not apply to it.

## Inspect

- `canon status`: each flow step with its scenarios and their evidence and review state; steps with no scenario or no failure scenario are flagged.
- `canon briefs check <change> --json`: the coverage findings per step.
- Each step has a `--case failure` scenario for the failure path the Acceptance names, plus `happy` and `edge` where the step has them.
- A scenario's title and steps say what the Acceptance line says. A scenario that proves more than the brief claims means the brief is thin; a brief claim with no scenario is a gap.

## NEVER

- Never retag an existing scenario's case or flow to satisfy coverage: add a new scenario with `canon scenarios create --flow`.
- Never edit the brief to match a scenario that drifted; scenario-led brief edits are a scope change and need a new human answer.
- Never write scenario ids into the brief.
- Never report a step covered because a scenario exists: covered means indexed, and evidence and review are checked separately by the gate.

## Verify

`canon briefs check` no longer lists the coverage rules; `canon status` shows every step with a failure scenario.

**Done when:** `canon briefs check <slug> --json` lists neither `brief.flow-uncovered` nor `brief.flow-no-failure` (read `data.findings[]`), and `canon status` shows each flow step with a scenario and a failure scenario.

## Next

Implement, evidence and review (loop steps 5 to 7). If the brief had to change, the human answers again: show the brief, ask, and record an explicit approval with `--relayed-via` (`canon skills get role-planner`).

## Invariants (every brief pass)

- Never invent policy. An edit that could change what the gate demands, who approves, or what ships goes to the brief's Questions and assumptions, not into the text as a decision.
- Explaining writes nothing. Asked what a finding means or what a pass would do, answer in chat and leave the brief untouched.
- No pass requires another as a prerequisite. Run the one the findings or the human point at, in any order.
- A pass closes only the findings it rechecked: rerun `canon briefs check` after the edit and report a finding as closed only when it is gone from that run. Never claim a rule you did not rerun.
- Write in the brief's language (detected from the text; `language:` in `canon.yaml` overrides it). Edits touch `.canon/changes/<slug>/brief.md` only. An approval holds until its change ends: an edit of the contract (the kind and decision sections; not `## Materials`, the title, the frontmatter or the one `Source:` line above the first section) is said as a warning and the work goes on. An edit of the User flow, the Out of scope or the kind of a brief a person approved is asked again: show it, ask, and record the answer with a new `canon briefs approve` (with `--relayed-via` from that answer).
- After an edit of the contract, record it: `canon briefs attribute <slug> --actor <your actor id> --session <your session id>` (a delegated approval is refused as `UNATTRIBUTED` while the contract has no author record, and as `SELF_APPROVAL` to the actor and session of any record).
