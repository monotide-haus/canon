Feature: gate unlinked
  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F1
  @gate.unlinked.01
  Scenario: A pull request without a linked change fails for each trigger its range raises
    Given a repository with three triggers, and a pull request without a linked change that changes files of two of them
    When the gate checks the pull request with its range
    Then the verdict is fail with one violation for each of the two triggers
    And each names its trigger, files it matched and the call that links a change
    And it is the same answer whether the gate reads some records or all

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-72-unlinked-pull-request.F1
  @gate.unlinked.02
  Scenario: A pull request without a linked change whose range raises no trigger has nothing judged
    Given the same repository, and a pull request without a linked change that changes no file of a trigger
    When the gate checks the pull request with its range
    Then the verdict is none and the exit status 0
    And without a range the verdict is none for every pull request without a linked change

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F1
  @gate.unlinked.03
  Scenario: A range that cannot be read is refused where the repository has triggers
    Given a repository with triggers, and a pull request without a linked change
    When the gate checks it with a range that names a commit nobody has
    Then the check is refused with GATE_DIFF_INVALID
    And a repository without triggers answers none, as before

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F1
  @gate.unlinked.04
  Scenario: A pull request whose closed changes left an open one in its range asks that one
    Given a pull request whose one linked change was dropped, and a range that raises a trigger and edits an open change
    When the gate checks the pull request with its range
    Then the open change is asked for the steps of the workflow, and no link is asked for
    And what is asked of that change as a whole, such as a scale judgement, holds the check up too

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F1
  @gate.unlinked.05
  Scenario: Advisory mode warns of the triggers an unlinked pull request raises
    Given a repository in advisory mode, and a pull request without a linked change that raises a trigger
    When the gate checks the pull request with its range
    Then the trigger is among the warnings, nothing fails and the verdict is none

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.06
  Scenario: The check on GitHub fails for an unlinked pull request that raises a trigger
    Given a server on the GitHub App and an open pull request without a linked change that changes a file of a trigger
    When the server posts the check
    Then its conclusion is failure and its title says that no change is linked
    And its summary names the trigger and the call that links a change, and no text of a violation

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.07
  Scenario: The check on GitHub is no pass when the base of the pull request cannot be had
    Given a repository with triggers, and a pull request whose base commit the code host does not have
    When the server posts the check
    Then its conclusion is action_required

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.08
  Scenario: A merge of the default branch into the pull request raises nothing on GitHub
    Given a pull request that changes no file of a trigger, whose base GitHub names is older than what it merged
    And the default branch changed a file of a trigger and was merged into the pull request
    When the server posts the check
    Then its conclusion is success and its title says that nothing was judged

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.09
  Scenario: A repository without triggers gets the check it got before
    Given a repository without triggers, and a pull request whose base commit the code host does not have
    When the server posts the check
    Then the check is the one of the version before, to the letter

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.10
  Scenario: The check on GitHub fails while a linked change owes a triggered workflow
    Given an open pull request that raises a trigger, whose check failed for want of a linked change
    When a change that has not done the steps of the workflow is linked to it
    Then the check still fails, and its title counts the linked change

  # canon: {"schema":1,"at":"2026-12-28T16:29:30Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.11
  Scenario: A pull request that is given another base is judged again
    Given a pull request whose check is not green because its base cannot be had
    When GitHub says that the pull request has another base
    Then the check is judged again from the new base

  # canon: {"schema":1,"at":"2026-12-28T16:32:17Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F1
  @gate.unlinked.12
  Scenario: A pull request whose linked changes are all closed fails for each trigger its range raises
    Given a pull request whose one linked change was dropped, and a range that raises a trigger and touches no open change
    When the gate checks the pull request with its range
    Then the verdict is fail, and the violation names the trigger and the call that links an open change

  # canon: {"schema":1,"at":"2026-12-28T17:59:19Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.13
  Scenario: A merge of what came to the default branch a moment ago raises nothing on GitHub
    Given a server that serves a repository with triggers, and an open pull request that changes no file of a trigger
    When the default branch gets a change of such a file and is merged into the pull request at once
    Then the check on the merge says that nothing was judged

  # canon: {"schema":1,"at":"2026-12-28T17:59:19Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.14
  Scenario: Another base that no webhook spoke of is seen when the repository is read again
    Given a judged pull request, and a webhook that is off
    When it is given another base, and the repository was not heard of for half an hour
    Then the check is judged again from the new base

  # canon: {"schema":1,"at":"2026-12-28T17:59:19Z","actor":{"agent_id":"unlinked-pull"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-72-unlinked-pull-request.F2
  @gate.unlinked.15
  Scenario: A waiver for one pull request answers no trigger on a server
    Given a pull request whose linked change has a waiver of the raised trigger with --one-pr and nothing else
    When the server judges it
    Then the check fails, and the violation says to record a waiver without --one-pr
    And with such a waiver the check passes
