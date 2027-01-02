Feature: works close
  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F4
  @works.close.01
  Scenario: A deliverable without a result refuses the closing
    Given a work with a deliverable that has no result and was passed to no other work
    When its holder closes it
    Then it is refused with the name of the deliverable
    And with a result, or with the work it was passed to, it closes

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F4
  @works.close.02
  Scenario: The result is shown first to the next who opens
    Given a work on an item that was closed with a commit as its result
    When an agent opens a work on that item without a reason
    Then the refusal shows that result first, with a place to open it

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F4
  @works.close.03
  Scenario: The next work gets the open and the changed rows
    Given a closed work on a list of 151 rows that each carry a version, with a few rows left open
    When an agent opens a work for the rest of the same list, in which two finished rows have another version
    Then the work gets the open rows and those two, and no other

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F4
  @works.close.04
  Scenario: A row without a state refuses the closing
    Given a work with a list in which one row has no state, and another is done without a proof
    When its holder closes it
    Then it is refused with the names of both rows

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F4
  @works.close.05
  Scenario: A merged branch offers its commit
    Given a work that names a branch, and that branch merged
    When its holder looks at the work
    Then the answer shows the commit of the merge as a result to take

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F4
  @works.close.06
  Scenario: Two clones that close one work keep both results
    Given two clones that each closed the same work with a result of its own
    When git merges the two
    Then the merge has no conflict, and the work is closed once
    And both results are shown, and the second closing is reported

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F4
  @works.close.07
  Scenario: Without versions only the open rows come back
    Given a closed work on a list whose rows carry no version, with a few rows left open
    When an agent opens a work for the rest of the same list
    Then it gets the open rows, and the answer says that changed rows cannot be told

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F4
  @works.close.08
  Scenario: A branch whose merge cannot be found is said to have none
    Given a work that names a branch, and no merge of that branch that canon can find
    When its holder looks at the work
    Then the answer says that no commit was found, and offers none

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F4
  @works.close.09
  Scenario: A closed list says when it was true
    Given a work on a list with a state and a proof for each row
    When its holder closes it
    Then the result shows the time and the commit it was true for, and the state and proof of each row

  # canon: {"schema":1,"at":"2027-01-02T05:58:54Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-85-9-design-in-step.F2
  @works.close.10
  Scenario: A work that wrote the design closes without a workflow
    Given a repository that requires workflows and a documentation work on a section of the design
    When its holder closes it with the text
    Then the work is closed
    And the section stays not built

  # canon: {"schema":1,"at":"2027-01-02T05:58:55Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-85-9-design-in-step.F2
  @works.close.11
  Scenario: A build without a started workflow is refused
    Given a repository that requires workflows and a build work on a section of the design
    When its holder closes it and no change has a started workflow
    Then the call is refused with WORKFLOW_REQUIRED and the work stays open

  # canon: {"schema":1,"at":"2027-01-02T05:58:56Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-85-9-design-in-step.F3
  @works.close.12
  Scenario: A repository of records alone closes a work that names no repository
    Given a repository of records alone that requires workflows, and a work that names no repository and delivers a measurement
    When its holder closes it
    Then the work is closed and the answer says that no workflow applied

  # canon: {"schema":1,"at":"2027-01-02T05:58:58Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-85-9-design-in-step.F3
  @works.close.13
  Scenario: Code of which nobody can tell the repository still asks for a workflow
    Given a repository of records alone that requires workflows, and a work whose code is at an address that names no repository canon knows
    When its holder closes it
    Then the call is refused with WORKFLOW_REQUIRED

  # canon: {"schema":1,"at":"2027-01-02T06:28:09Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-85-9-design-in-step.F2
  @works.close.14
  Scenario: A documentation that delivers code of the design needs a workflow
    Given a repository that requires workflows and a documentation work on a section of the design
    When its holder closes it with text and code
    Then the call is refused with WORKFLOW_REQUIRED, whatever characters the id of the section has
