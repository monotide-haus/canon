Feature: roadmap check
  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-60-roadmap-gates.F1
  @roadmap.check.01
  Scenario: Valid spec/roadmap.json v2 passes canon roadmap check with roadmapHealth ok
    Given a repository with roadmap config and valid v2 spec/roadmap.json
    When canon roadmap check runs
    Then it exits 0 with roadmapHealth ok

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-60-roadmap-gates.F1
  @roadmap.check.02
  Scenario: Manual status, cyclic dependsOn, unknown links, and missing required roadmap fail closed
    Given a repository with invalid or missing required spec/roadmap.json
    When canon roadmap check runs
    Then it fails closed with structured roadmap violation codes

  # canon: {"schema":1,"at":"2026-12-26T16:55:00Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-66-roadmap-stages.F1
  @roadmap.check.03
  Scenario: A roadmap with stages, a milestone's stage, lacks and held passes, and the milestones answer the same
    Given a roadmap with stages, one of them held, and a milestone that names a stage and says what it lacks
    When canon roadmap check, milestones list and milestones get run
    Then the check exits 0 with roadmapHealth ok
    And the milestones answer as they do without the three members

  # canon: {"schema":1,"at":"2026-12-26T16:55:01Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-66-roadmap-stages.F1
  @roadmap.check.04
  Scenario: A roadmap with none of the three members, or with an empty list of stages, is judged as before
    Given a roadmap without stages, stage and lacks, and one whose stages are an empty list
    When canon roadmap check runs on each
    Then each exits 0 with roadmapHealth ok

  # canon: {"schema":1,"at":"2026-12-26T16:55:01Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-66-roadmap-stages.F1
  @roadmap.check.05
  Scenario: A new key that is none of the three members is still refused
    Given a roadmap with the three members and a further new key at the top and in a milestone
    When canon roadmap check runs
    Then it fails with ROADMAP_INVALID_SCHEMA at each of the further keys and at nothing else

  # canon: {"schema":1,"at":"2026-12-26T16:55:02Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-66-roadmap-stages.F2
  @roadmap.check.06
  Scenario: A stage that no stage has is refused, also when the roadmap has no stages
    Given a milestone whose stage is the id of no stage, with stages and without them
    When canon roadmap check runs
    Then it fails with ROADMAP_UNKNOWN_STAGE at the milestone's stage

  # canon: {"schema":1,"at":"2026-12-26T16:55:03Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-66-roadmap-stages.F2
  @roadmap.check.07
  Scenario: Two stages with one id are refused
    Given two stages with one id
    When canon roadmap check runs
    Then it fails with ROADMAP_DUPLICATE_ID at the id of the second stage

  # canon: {"schema":1,"at":"2026-12-26T16:55:03Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-66-roadmap-stages.F2
  @roadmap.check.08
  Scenario: An empty lacks and a lacks of two lines are refused
    Given milestones whose lacks is empty, blank, broken into two lines or no string
    When canon roadmap check runs
    Then it fails with ROADMAP_INVALID_SCHEMA at each lacks

  # canon: {"schema":1,"at":"2026-12-26T16:55:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-66-roadmap-stages.F2
  @roadmap.check.09
  Scenario: A held that is not an object with a basis alone is refused
    Given stages whose held is no object, has no basis, an empty basis, a basis that is no string or a further key
    When canon roadmap check runs
    Then it fails with ROADMAP_INVALID_SCHEMA at each held or at the member of it that is wrong

  # canon: {"schema":1,"at":"2026-12-26T16:55:05Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-66-roadmap-stages.F2
  @roadmap.check.10
  Scenario: A stage or a member of the wrong shape is refused at its place
    Given stages that are no list, an entry that is no object, a wrong id or title, an unknown key and a stage that is no string
    When canon roadmap check runs
    Then it fails with ROADMAP_INVALID_SCHEMA at each of these places

  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-atip-check-018.F3
  @roadmap.check.11
  Scenario: A configured roadmap with no file fails roadmap check and not the gate
    Given canon.yaml configures a roadmap whose file is missing, without require_present
    When canon roadmap check and canon gate check run
    Then roadmap check fails with ROADMAP_MISSING and the gate names the file in an advisory without failing on it

  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-atip-check-018.F3
  @roadmap.check.12
  Scenario: Without a roadmap section roadmap check passes
    Given canon.yaml without a roadmap section
    When canon roadmap check runs
    Then it answers ok

  # canon: {"schema":1,"at":"2026-12-27T08:43:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-68-roadmap-design.F1
  @roadmap.check.13
  Scenario: A design document or section the repository does not have is told as an advisory and fails nothing
    Given a milestone that names a document the repository does not have and a section its document does not have
    When canon roadmap check runs, in a checkout and for a named commit
    Then it exits 0 and tells each under advisories with ROADMAP_DESIGN_NOT_FOUND
    And for a named commit the documents of that commit are read

  # canon: {"schema":1,"at":"2026-12-27T08:43:32Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-68-roadmap-design.F1
  @roadmap.check.14
  Scenario: A milestone that names design documents and sections passes, and milestones get shows them without counting them
    Given a repository with design documents and a roadmap whose milestone names them, with and without a section
    When canon roadmap check, milestones list and milestones get run
    Then the check exits 0 with roadmapHealth ok and no advisory
    And milestones get shows the design entries, and the state and the list are as without them

  # canon: {"schema":1,"at":"2026-12-27T08:43:33Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-68-roadmap-design.F1
  @roadmap.check.15
  Scenario: A design that is no list of well-formed entries, each once, is refused at its place
    Given design members that are no list, an empty list, entries the pattern refuses and an entry named twice
    When canon roadmap check runs
    Then it fails with ROADMAP_INVALID_SCHEMA at each of these places
    And canon refuses exactly the entries that the pattern in the schema of milestones get refuses
