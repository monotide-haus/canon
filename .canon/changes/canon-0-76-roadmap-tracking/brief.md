---
touches: []
---

# Direct milestone linking, schedule ledger, dependency checks, calibration, and portfolio board

## Materials

- [The milestone of a work](docs/design/020-plan-graph.md#work-milestone)
- [Dates and progress](docs/design/020-plan-graph.md#dates)
- [Planned and actual](docs/design/020-plan-graph.md#planned-actual)
- [Since when](docs/design/020-plan-graph.md#since)
- [Stages](docs/design/020-plan-graph.md#stages)

## Intent

Teams tracking milestones and works across multiple repositories cannot directly bind a new work to a milestone at open time, lose release tag visibility on a server that strips tags, miss cross-repository works on a target repository's board, and lack cycle validation or automatic unblocking on work blocks. In addition, editing a milestone target date overwrites history with no critical-path risk propagation, and planning accuracy cannot be calibrated from measured execution times.

## Desired outcome

==**Canon tracks the full plan graph from directives and design items through milestones, workflows, works, and releases with append-only schedule history, validated dependency graphs, automatic unblocking, critical-path risk propagation, empirical estimate calibration, and multi-repository board deltas.**==

## User flow

- F1: Link works directly to milestones when opening or describing a work, and surface cross-repository works in listings and boards.
- F2: Validate work blocks for existence and cycles, automatically unblock dependents when a blocker closes, list ready works, and check cross-repository dependency graphs and roadmap fields.
- F3: Compute conservation-of-total milestone progress, resolve mirrored release tags on the server, record append-only milestone schedule and health events, and refuse unexplained target changes in diff checks.
- F4: Compute critical-path float and transitive risk propagation, record raw estimates and measured actuals, and calibrate reference-class scale factors empirically.
- F5: Read weekly scope-separated burn-up deltas and stale question alerts on the board, aggregate a multi-repository portfolio board on the server, and audit end-to-end graph lineage.
- F6: Degrade honestly on unreadable cross-repository sources while keeping completed milestones free of retroactive target penalties and keeping schemas consistent.

## Step detail

### F1: Direct milestone linking and cross-repository work visibility

When opening or describing a work, a caller can name one or more milestones directly. If the target roadmap is readable and does not contain that milestone, the command refuses the call. A work's milestones are the union of direct milestone bindings, item-mediated bindings, and existing roadmap work links. In repositories that require a milestone on every work, a valid direct milestone binding satisfies the rule without an off-roadmap reason.

Listing works or reading the board for a repository includes works recorded there as well as works targeting that repository through targets, target repositories, or milestone bindings, while hiding private works and respecting read permissions.

### F2: Validated blocks, automatic unblock, ready frontier, and unified graph checks

Blocking another work verifies that the target work exists and that adding the edge creates no cycle across standing blocks. When a work closes, any standing block events recorded on it settle automatically in the same write, and the close answer lists open dependent works that now have no remaining standing blocks, waits, or open questions. Listing works with the ready filter returns open works on that ready frontier.

Checking a roadmap accepts cross-repository dependencies, detects cycles across milestone dependencies, standing work blocks, and workflow edges, and enforces optional owner and target requirements from configuration without demanding targets on milestones that are already done.

### F3: Milestone progress, server release tags, and schedule ledger

A new closed milestone event record kind records initial target dates, target reschedules with prior date, new date, reason, and optional decision reference, and declared milestone health with a note. Dedicated milestone commands append these events and update the roadmap target date when rescheduling. Diff checks refuse roadmap target edits that lack a matching milestone event. A target set after a milestone finished is flagged as retroactive and never counts as on time.

Milestone progress counts direct works, existing roadmap links, and directive links when higher-priority links are absent, reporting total, done, in progress, open, deferred, dropped, unverified, unknown, and percentage. On a server, repository fetches mirror remote tags so release-linked milestones resolve instead of falling back to unknown.

### F4: Critical path, risk propagation, and empirical calibration

A forward and backward pass over the milestone dependency graph computes critical path membership, total float, free float, computed risk, and transitive root blockers.

Opening or describing a work accepts an optional raw duration estimate in minutes that is never backfilled from due dates. Closing a work accepts optional measured active minutes, wait minutes split into machine wait and blocked wait when available, token counts, attribution method, and variance reason. Calibration groups closed works by repository and work kind with a one-tenth prior when no direct samples exist, shrinks log-ratios from direct attributions without arbitrary thresholds while isolating prorated samples, and reports insufficient data when history is sparse.

### F5: Weekly deltas, portfolio board, and lineage audit

Reading the board with a period filter returns completed items, slipped milestones, newly blocked and unblocked works, added and dropped scope, waiting operator decisions, stale open questions, scope-separated burn-up counts, and a three-line executive summary.

The server exposes a portfolio board endpoint aggregating all readable repositories. A graph audit command checks forward gaps, backward orphans, and cycles across directives, design items, subjects, changes, milestones, workflows, works, and results or releases, reporting unreadable repositories as unknown.

### F6: Honest degradation and schema consistency

Unreadable cross-repository roadmaps or hidden private works surface as unchecked or unknown without leaking protected details or failing unrelated reads. The closed kind registry registers the new milestone event kind while keeping its existing public owner field name, and all generated schemas and documentation match current source.

## Acceptance

- Direct milestone bindings satisfy milestone requirements, reject unknown milestone names, and expose cross-repository works on target boards.
- Work blocks reject missing targets and dependency cycles, closing a blocker settles standing blocks and lists newly ready works, and the ready filter lists unblocked open works.
- Milestone events record target sets, reschedules, and declared health; diff checks refuse unexplained target edits; targets added after completion never count as on time; server tag mirroring resolves release milestones.
- Critical path analysis reports float and transitive root blockers; empirical calibration starts at one-tenth with zero direct samples, shrinks smoothly as direct samples grow, isolates prorated rows, and reports insufficient data when sparse.
- Board period reads return weekly deltas, burn-up counts, stale questions, and a three-line summary; the server portfolio board aggregates readable repositories; graph audit reports lineage gaps and unreadable scopes honestly.
- All workspace lints, generated schema and documentation checks, and unit and integration tests pass.

## Questions and assumptions

- Assumption: Monetary cost fields stay out of public board and report responses so planning surfaces show time, scope, and token telemetry without financial figures.
- Assumption: Formal verification proof tiers and a first-class work due timestamp remain deferred to a subsequent release.

## Out of scope

- Multi-month Monte Carlo schedule simulation.
- Formal verification proof evidence tiers and first-class work due timestamps.
- Incremental materialized view caching for tens of thousands of works.

Approved: journey 2026-12-29T17:08:02Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB1C9AZJ8A37WB5R5SRSFM6M)" (delegated to orchestrator roadmap-brief-approver under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MB1C9AZJ8A37WB5R5SRSFM6M) (code tree 3631712066bbb4ee0ed2dd9a0f697cfc0cafe60e) (brief sha256:bdb5dfd1bf06dcc075a85746d3ad9c7333efe7d762dc39bc367d135804385779)
