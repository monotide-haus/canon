Feature: roadmap tracking
  # canon: {"schema":1,"at":"2026-12-29T17:13:05Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}

  # canon: {"schema":1,"at":"2026-12-29T17:13:05Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:happy
  @flow:canon-0-76-roadmap-tracking.F1
  @roadmap.tracking.01
  Scenario: Direct milestone bindings satisfy milestone requirements and expose cross-repository works on target listings and boards
    Given a repository with roadmap works required and a second covered repository with a declared milestone
    When a work is opened with a direct milestone binding and a cross-repository work targets the first repository
    Then the direct milestone binding satisfies the milestone requirement without an off-roadmap reason and the cross-repository work appears on the target repository listing and board

  # canon: {"schema":1,"at":"2026-12-29T17:13:07Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:failure
  @flow:canon-0-76-roadmap-tracking.F1
  @roadmap.tracking.02
  Scenario: Opening or describing a work with an unknown milestone or an unreadable explicit target roadmap refuses the call
    Given a repository with a readable roadmap and a second repository whose roadmap is unreadable
    When a caller opens or describes a work with an unknown milestone id or an explicit milestone in the unreadable repository
    Then the command refuses the call with a milestone error and writes no event

  # canon: {"schema":1,"at":"2026-12-29T17:13:07Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:happy
  @flow:canon-0-76-roadmap-tracking.F2
  @roadmap.tracking.03
  Scenario: Closing a blocker automatically settles standing blocks, reports newly ready works, and lists ready works cleanly alongside cross-repository roadmap dependencies
    Given an open work blocking a second open work and a roadmap with a valid cross-repository milestone dependency
    When the blocker work is closed with delivered output and ready works are listed
    Then the standing block settles atomically, the close report names the newly ready work, the ready filter returns it, and roadmap check accepts the cross-repository dependency

  # canon: {"schema":1,"at":"2026-12-29T17:13:07Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:failure
  @flow:canon-0-76-roadmap-tracking.F2
  @roadmap.tracking.04
  Scenario: Blocking a missing work or creating a dependency cycle across blocks, milestones, or workflows is refused, and missing required owner or target on open milestones fails roadmap check
    Given open works and a roadmap configured with owner and target requirements
    When a caller blocks a missing work id or closes a dependency cycle across blocks, milestones, or workflows, or omits owner or target on an open milestone
    Then block commands refuse with missing-target or cycle errors and roadmap check reports the cycle and missing fields

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:happy
  @flow:canon-0-76-roadmap-tracking.F3
  @roadmap.tracking.05
  Scenario: Milestone events record reschedules and declared health, conservation-of-total progress counts unioned works, and server mirrored release tags resolve release milestones
    Given a repository with a milestone linked to direct works and a release tag mirrored on the server
    When the milestone is rescheduled and given a declared health and the board and milestone list are queried
    Then append-only milestone events are recorded, the roadmap target updates, progress conserves total across done, in progress, open, deferred, dropped, unverified, and unknown counts, and the server resolves the mirrored release tag

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:failure
  @flow:canon-0-76-roadmap-tracking.F3
  @roadmap.tracking.06
  Scenario: Editing a milestone target date without a matching milestone event fails gate diff check, and a target set after completion is flagged retroactive and never on time
    Given a committed roadmap whose milestone target is edited directly without a milestone event and a completed milestone given a target date after completion
    When gate diff check and board evaluation run
    Then gate diff reports an unexplained target edit and the board flags the post-completion target as retroactive and never on time

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:happy
  @flow:canon-0-76-roadmap-tracking.F4
  @roadmap.tracking.07
  Scenario: Critical path computes float and transitive root blockers, and work estimates and measured actuals calibrate reference-class scale factors empirically
    Given a multi-milestone dependency graph with targets and blockers and closed works with raw duration estimates and direct measured actuals
    When board evaluation and work calibration run
    Then critical path flags, total and free float, computed risk, and transitive root blockers are reported, and calibration shrinks each reference class smoothly from the one-tenth prior toward direct samples

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:failure
  @flow:canon-0-76-roadmap-tracking.F4
  @roadmap.tracking.08
  Scenario: Calibration falls back to the one-tenth prior with zero direct samples, isolates prorated rows, and reports insufficient data when history is sparse
    Given closed works with no direct estimate-actual pairs alongside prorated session rows
    When work calibration runs
    Then the scale factor stays at the one-tenth default prior, prorated rows are isolated from direct calibration, and sparse classes report insufficient data without monetary cost fields

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:happy
  @flow:canon-0-76-roadmap-tracking.F5
  @roadmap.tracking.09
  Scenario: Board period reads return weekly deltas, burn-up counts, stale asks, and a three-line summary, while server portfolio board aggregates readable repositories and graph audit checks full lineage
    Given repositories with activity inside a period window, a stale open question, and a linked plan graph served by canon server
    When board runs with a period window, the server portfolio board endpoint is queried, and graph audit runs
    Then the board returns period deltas, burn-up counts, stale asks, and a three-line summary, the portfolio endpoint aggregates readable repositories, and graph audit checks full lineage

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:failure
  @flow:canon-0-76-roadmap-tracking.F5
  @roadmap.tracking.10
  Scenario: Graph audit flags forward gaps, backward orphans, and dependency cycles across directives, items, milestones, workflows, and works
    Given a repository with an unlinked directive, an orphan work outside any milestone, and a dependency cycle
    When graph audit runs
    Then the audit report lists every forward gap, backward orphan, and dependency cycle explicitly

  # canon: {"schema":1,"at":"2026-12-29T17:13:08Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:happy
  @flow:canon-0-76-roadmap-tracking.F6
  @roadmap.tracking.11
  Scenario: Closed kind registry registers milestone events while preserving the public owner field, and generated schemas and documentation match current source
    Given the workspace with the milestone event record kind registered
    When schema export, kind registry, and generated documentation checks run
    Then the registry contains the milestone event kind with the existing public owner field intact and all generated schemas and documentation match source

  # canon: {"schema":1,"at":"2026-12-29T17:13:09Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_c6a23fafdc0bdef351245704"}}
  @subject:plan-graph-tracking
  @case:failure
  @flow:canon-0-76-roadmap-tracking.F6
  @roadmap.tracking.12
  Scenario: Unreadable cross-repository roadmaps and hidden private works degrade to unknown or unchecked without leaking protected details or failing unrelated reads
    Given a repository referencing an unreadable cross-repository roadmap and containing a private work the caller may not read
    When board, portfolio board, and graph audit run
    Then unreadable sources report as unknown or unchecked, hidden private works stay redacted, and unrelated repository reads succeed
