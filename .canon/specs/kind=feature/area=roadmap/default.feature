Feature: roadmap default
  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F3
  @roadmap.default.01
  Scenario: texts put saves and validates .canon/roadmap.json when canon.yaml omits roadmap
    Given a canon repository whose `canon.yaml` omits a `roadmap` section
    When a caller runs `canon texts put .canon~roadmap.json` with a valid roadmap JSON document
    Then the command succeeds and writes `.canon/roadmap.json`

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F3
  @roadmap.default.02
  Scenario: texts list and texts get expose .canon/roadmap.json after saving
    Given a canon repository containing `.canon/roadmap.json`
    When a caller runs `canon texts list --json` and `canon texts get .canon~roadmap.json --json`
    Then `.canon/roadmap.json` appears in the listing and its body is returned

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-75-board.F3
  @roadmap.default.03
  Scenario: texts put rejects invalid .canon/roadmap.json (malformed JSON, manual status, bad version, cycle) without modifying prior file
    Given a canon repository with an existing valid `.canon/roadmap.json`
    When a caller submits malformed JSON, a manual status field, an unsupported schema version, or a dependency cycle via `canon texts put .canon~roadmap.json`
    Then each write fails with a validation error and the prior `.canon/roadmap.json` bytes remain unchanged

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F4
  @roadmap.default.04
  Scenario: roadmap check, milestones, status, and board load .canon/roadmap.json automatically when canon.yaml omits roadmap
    Given a canon repository with `.canon/roadmap.json` and no `roadmap` section in `canon.yaml`
    When a caller runs `canon roadmap check`, `canon milestones list`, `canon status`, and `canon board`
    Then all four commands automatically load and evaluate `.canon/roadmap.json`

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F4
  @roadmap.default.05
  Scenario: repositories without roadmap config or .canon/roadmap.json produce no missing-file violations
    Given a canon repository with neither a `roadmap` section in `canon.yaml` nor a `.canon/roadmap.json` file
    When a caller runs `canon roadmap check`, `canon status`, and `canon gate check`
    Then no missing-roadmap violation or advisory is emitted

  # canon: {"schema":1,"at":"2026-12-29T13:45:15Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-75-board.F4
  @roadmap.default.06
  Scenario: explicit roadmap configuration keeps its configured path and fails when required file is missing
    Given a canon repository with an explicit `roadmap` section requiring a missing roadmap file
    When a caller runs `canon roadmap check`
    Then the check uses the configured path and fails with a missing-roadmap error
