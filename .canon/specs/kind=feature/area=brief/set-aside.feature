Feature: brief set-aside
  # canon: {"schema":1,"at":"2026-12-28T23:26:50Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"01a2bdbe-2127-7434-a826-2ee3dd7d99e4"}}

  # canon: {"schema":1,"at":"2026-12-28T23:26:50Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"01a2bdbe-2127-7434-a826-2ee3dd7d99e4"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-73-set-aside.F1
  @brief.set-aside.01
  Scenario: A line that names what was set aside and the decision is not told of
    Given a repository whose canon.yaml declares a reference pattern, and a brief with a line under "Rejected:" that says what was set aside and names a matching reference, one of them in a list and with a Korean particle after the reference
    When canon briefs check runs
    Then it has no brief.set-aside finding

  # canon: {"schema":1,"at":"2026-12-28T23:26:52Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"01a2bdbe-2127-7434-a826-2ee3dd7d99e4"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-73-set-aside.F1
  @brief.set-aside.02
  Scenario: A line without a reference, or with nothing but one, is warned of and follows the level of the rule
    Given the same repository, a brief with one set-aside line without a reference and one that holds the reference and an address only
    When canon briefs check and canon briefs approve run, with the rule not written, at error and at off
    Then by default each line draws one brief.set-aside warning with what to write, the check exits 0 and the approval is recorded
    And at error the check exits 1 and the approval is refused with nothing written
    And at off neither says anything
    And once both lines name a reference and what was set aside, no finding is left

  # canon: {"schema":1,"at":"2026-12-28T23:26:53Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"01a2bdbe-2127-7434-a826-2ee3dd7d99e4"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-73-set-aside.F1
  @brief.set-aside.03
  Scenario: A repository that declares no pattern is not asked
    Given a repository whose canon.yaml declares no pattern, or has no workflows section, and a brief with a set-aside line that has no reference
    When canon briefs check runs
    Then it has no brief.set-aside finding and exits 0

  # canon: {"schema":1,"at":"2026-12-28T23:26:54Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"01a2bdbe-2127-7434-a826-2ee3dd7d99e4"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-73-set-aside.F1
  @brief.set-aside.04
  Scenario: The label of the language, a list below it and lines that only look like one
    Given a repository in Korean that declares a pattern, and a brief with a 「버린 안:」 line without a reference, a label with a list of two options below it, a line that says 없음, a table cell and a fenced block that start with "Rejected:", and a set-aside line in a waived section
    When canon briefs check runs
    Then the labelled line and each listed option draw one finding, and nothing else does
    And an English repository does not take 「버린 안:」 for the label
