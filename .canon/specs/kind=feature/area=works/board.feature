Feature: works board
  # canon: {"schema":1,"at":"2026-12-29T13:45:12Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-29T13:45:12Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F1
  @works.board.01
  Scenario: board returns works, milestones, subjects, directives, blockers, timeline, health, and integrity flags from one snapshot
    Given a canon repository with a roadmap, subjects, active and closed works, waits, and directives
    When the caller runs `canon board --json`
    Then the report returns works, milestones, subjects, directives, blockers, timeline, health, and work integrity flags from one snapshot

  # canon: {"schema":1,"at":"2026-12-29T13:45:13Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F1
  @works.board.02
  Scenario: board passes through layers, rows, and questionsWaiting when status_path is configured
    Given a canon repository whose roadmap configures `status_path` pointing to a valid status file
    When the caller runs `canon board --json`
    Then the report includes `layers`, `rows`, and `questionsWaiting` verbatim from the status file

  # canon: {"schema":1,"at":"2026-12-29T13:45:13Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F1
  @works.board.03
  Scenario: server exposes single-repository board on v2 operation API and web API
    Given a canon-server hosting a repository with works and a roadmap
    When an authorized caller requests the repository board via the v2 board endpoint and `/web/api/repos/{owner}/{name}/board`
    Then both endpoints return HTTP 200 with the repository board report

  # canon: {"schema":1,"at":"2026-12-29T13:45:13Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-75-board.F1
  @works.board.04
  Scenario: board rejects invalid field selections or missing repository root
    Given a directory without a canon repository or a request naming an unknown `--fields` entry
    When the caller runs `canon board --json`
    Then the command fails with a non-zero exit code and structured error

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F2
  @works.board.05
  Scenario: board succeeds with empty milestones when roadmap and status files are absent
    Given a canon repository with no roadmap file and no status file
    When the caller runs `canon board --json`
    Then the command succeeds with an empty milestones list and omitted optional status-file fields

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-75-board.F2
  @works.board.06
  Scenario: board omits protected private work details and reports uncountedPrivate
    Given a repository whose board includes a private work the caller may not read
    When the caller reads the board with restricted visibility
    Then the protected work details are omitted, `uncountedPrivate` is incremented, and affected milestones are marked partial

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-75-board.F2
  @works.board.07
  Scenario: board records unread item sources and returns partial results when a source fails
    Given a canon repository with an unreadable item source
    When the caller runs `canon board --json`
    Then the command succeeds with partial results and lists the failing source under `unread`

  # canon: {"schema":1,"at":"2026-12-29T13:45:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-75-board.F2
  @works.board.08
  Scenario: server refuses non-read HTTP methods on web board endpoint
    Given a canon-server hosting a repository
    When a caller sends POST to `/web/api/repos/{owner}/{name}/board`
    Then the server refuses the request with HTTP 405 Method Not Allowed
