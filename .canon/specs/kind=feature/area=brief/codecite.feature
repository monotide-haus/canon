Feature: brief codecite
  # canon: {"schema":1,"at":"2026-12-23T04:25:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:25:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.01
  Scenario: An export path with a directory blocks until the User names line lists it
    Given an unapproved brief whose step detail names exports/weekly/busy.csv
    When canon briefs check runs
    Then one prose.code-citation blocker names the path and the command exits 1
    And with the path on a User names: line the check passes with no code citation

  # canon: {"schema":1,"at":"2026-12-23T04:25:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.02
  Scenario: A snake-case column in a fenced block blocks
    Given an unapproved brief with a column name in snake case inside a fenced block
    When canon briefs check runs
    Then it exits 1 with a code citation naming the column

  # canon: {"schema":1,"at":"2026-12-23T04:25:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.03
  Scenario: A waive on a draft is invalid and clears nothing
    Given an unapproved brief that cites code and waives prose.code-citation
    When canon briefs check runs
    Then the citation is still reported, the waive is reported as brief.waiver-invalid, no waiver is listed and the command exits 1

  # canon: {"schema":1,"at":"2026-12-23T04:25:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.04
  Scenario: A program source path blocks even when listed
    Given an unapproved brief that names a source file with a directory and lists it on the User names: line
    When canon briefs check runs
    Then both the sentence and the listing line report a code citation

  # canon: {"schema":1,"at":"2026-12-23T04:25:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.05
  Scenario: A path with a line number is never listed
    Given an unapproved brief whose User names: line lists a path and the same path with a line number
    When canon briefs check runs
    Then the path with the line number is still a code citation, in the sentence and on the listing line

  # canon: {"schema":1,"at":"2026-12-23T04:25:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.06
  Scenario: An approved brief that cites code passes until an edit voids its approval
    Given an approved brief that cites a method call and waives the rule
    When canon briefs check runs
    Then it passes with no code citation and the waive is listed as applied
    And after a contract edit the citation blocks and the waive is brief.waiver-invalid

  # canon: {"schema":1,"at":"2026-12-23T04:25:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.07
  Scenario: A shipped brief skips the code-citation and stray-heading blockers
    Given an edited, no longer approved brief that cites code and has a stray heading
    When its change has shipped and canon briefs check runs
    Then neither blocker is reported, though the brief still reads as not approved

  # canon: {"schema":1,"at":"2026-12-23T04:25:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.08
  Scenario: canon's own names pass without being listed
    Given an unapproved brief naming canon commands, canon.yaml, a brief path, a settings key, an error code, an option key and one dotted name that is not canon's
    When canon briefs check runs
    Then only the name that is not canon's is a code citation

  # canon: {"schema":1,"at":"2026-12-23T04:25:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.09
  Scenario: A plain camel-case word passes, and a call or a code span blocks
    Given an unapproved brief with GitHub and another camel-case word in plain text, the latter also with parentheses, and a camel-case word in a code span
    When canon briefs check runs
    Then only the word with parentheses and the one in the code span are code citations

  # canon: {"schema":1,"at":"2026-12-23T04:25:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.10
  Scenario: Every part of the brief but Materials is judged
    Given an unapproved brief with code names above the first section, in a comment, in a table cell, in Out of scope and in Materials
    When canon briefs check runs
    Then each is a code citation except the ones in Materials

  # canon: {"schema":1,"at":"2026-12-23T04:25:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.11
  Scenario: A stray heading blocks a draft and takes no waive
    Given an unapproved brief with a second-level heading above the first section and another under Materials, and a waive of brief.stray-heading
    When canon briefs check runs
    Then both headings are blockers, the waive is brief.waiver-invalid and the command exits 1
    And a heading the repository requires as a section is not reported

  # canon: {"schema":1,"at":"2026-12-23T04:25:19Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.12
  Scenario: A product written like a file blocks until listed
    Given an unapproved brief that names Node.js
    When canon briefs check runs
    Then it is a code citation
    And with Node.js on the User names: line the check passes

  # canon: {"schema":1,"at":"2026-12-23T04:25:19Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.13
  Scenario: Only one User names line of a contract section lists names
    Given unapproved briefs with a second User names: line, or with the line above the first section
    When canon briefs check runs
    Then the names only those lines list are still code citations

  # canon: {"schema":1,"at":"2026-12-23T04:25:19Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.codecite.14
  Scenario: briefs get --body prints the digest the approval records
    Given an unapproved brief
    When canon briefs get --body runs as it is, with Materials added and with a number changed
    Then the digest is the same with Materials and differs with the changed number
    And the Approved: line records the digest that was shown

  # canon: {"schema":1,"at":"2026-12-23T04:25:20Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.codecite.15
  Scenario: briefs get names the changed section of an approved brief
    Given an approved brief whose User flow was then edited
    When canon briefs get runs
    Then the state is changed-since-approval and both the text and JSON forms name User flow
    And with the approved text restored the state is approved and names nothing

  # canon: {"schema":1,"at":"2026-12-23T04:25:20Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F5
  @brief.codecite.16
  Scenario: Approved briefs committed in canon's repository get no draft blocker
    Given every approved brief committed under .canon/changes of canon's repository
    When each is checked
    Then none reports a code citation, a stray heading or an invalid waive
