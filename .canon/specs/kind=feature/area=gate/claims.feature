Feature: gate claims
  # canon: {"schema":1,"at":"2026-12-28T23:16:10Z","actor":{"agent_id":"trigger-paths","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-28T23:16:10Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.01
  Scenario: A trigger asks only the change whose touches lists the files
    Given two changes linked to a pull request, one whose brief's touches lists a file of a trigger and one that lists only files elsewhere
    When the gate checks the pull request with a range that changes the listed file of the trigger
    Then only the first change is asked for the steps of the workflow, and the other for none
    And the answer names the trigger, the asked change and the one left out, which is no violation
    And it is the same answer whether the gate reads some records or all
    And once the asked change did the steps the check passes

  # canon: {"schema":1,"at":"2026-12-28T23:16:11Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.02
  Scenario: A file that no change lists is asked of every change
    Given two changes, each listing its own files, and a trigger
    When the range changes a file one of them lists and a file of the trigger that neither lists
    Then both changes are asked for the steps of the workflow
    And the message names touches as the way to say whose a file is, and the file no change lists
    And no change is named as left out

  # canon: {"schema":1,"at":"2026-12-28T23:16:11Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.03
  Scenario: A change that lists no path is left out only when others list every file
    Given a change whose touches lists a file, and a change whose brief lists no path
    When the range changes the listed file alone
    Then the change that lists no path is not asked, and is named as left out
    When the range also changes a file of the trigger that no change lists
    Then the change that lists no path is asked as before
    And a check of that change alone asks it, whatever the others list

  # canon: {"schema":1,"at":"2026-12-28T23:16:11Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.04
  Scenario: A wide touches takes nothing from a change that lists the file
    Given a change whose touches lists every text file, a change whose touches lists one of them, and a change that lists no path
    When the range changes that one file
    Then the wide change and the one that lists the file are both asked, and the third is left out
    And the wide change is asked for a file that no other change lists

  # canon: {"schema":1,"at":"2026-12-28T23:16:11Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.05
  Scenario: A change that started the workflow keeps being asked for it
    Given a change that recorded a step of the workflow and lists only files elsewhere, and a change that lists a file of the trigger the range does not change
    When the range changes a file another change lists
    Then the change that started the workflow is still asked for its open steps
    And the change whose own touches lists a file of the trigger is still asked for them, and is not named as left out
    And a change whose waiver for one pull request releases it from what its brief lists is named as left out

  # canon: {"schema":1,"at":"2026-12-28T23:16:11Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.06
  Scenario: A closed or finished change takes no file from the others
    Given a dropped change whose touches lists every text file, and open changes that do not list the changed file
    When the range changes that file
    Then every open change is asked, and nothing of the dropped one
    When a change that did the workflow before the range, and records nothing in it, lists the file instead
    Then every change that lists no file of the range is asked all the same
    And so it is in a check of the pull request the two are linked to, which names whose answer is older than the files

  # canon: {"schema":1,"at":"2026-12-28T23:16:12Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.07
  Scenario: A brief that does not read is asked, and a removed path is still its change's
    Given a change whose brief's frontmatter does not read, and a change whose approved brief listed a file that an edit took away
    When the range changes that file
    Then the change whose brief does not read is asked
    And the change that listed the file is asked for it, and the changes that do not list it are left out

  # canon: {"schema":1,"at":"2026-12-28T23:16:12Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.08
  Scenario: An answer of a change that is not asked meets no trigger
    Given a change that lists the changed file, and a change that lists only files elsewhere
    When the change that is not asked waives the trigger, or does every step of the workflow, in the pull request
    Then the trigger is not met, and the change that lists the file is still asked
    And no waiver of the other change is named among the answers

  # canon: {"schema":1,"at":"2026-12-28T23:16:12Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F2
  @gate.claims.09
  Scenario: The check on GitHub names the asked and the left out changes and fails until the asked one did the steps
    Given a server that reads the repository through the GitHub App, and a pull request with two linked changes, one of which lists the files a trigger is raised by
    When the check of the pull request is posted
    Then it fails for the steps of the listing change alone, and its summary names the asked and the left out change
    And it names no file and no text of a record
    And once the asked change did the steps the check passes
    And once a file the trigger names is first changed after that answer, both changes are asked again, and the summary says whose answer is older

  # canon: {"schema":1,"at":"2026-12-29T02:22:24Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.10
  Scenario: An answer older than the files leaves nobody out
    Given a change that waived the trigger before the range and lists every text file, and a new change that lists no path
    When the range changes a text file of the trigger
    Then both changes are asked, and the new one owes the steps of the workflow
    And the answer and the message say that the waiver is older than the file
    And so it is in a check of the pull request the two are linked to

  # canon: {"schema":1,"at":"2026-12-29T02:22:24Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.11
  Scenario: An answer after the first change still releases after a merge of the base
    Given a change that lists the changed file, and a change that lists no path
    When the first change answers after the commit that changed the file, and the base branch, which changed it afterwards, is merged in
    Then the change that lists no path is still left out, and the check passes

  # canon: {"schema":1,"at":"2026-12-29T02:22:24Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.12
  Scenario: An answer that cannot be dated leaves nobody out
    Given a change that lists the changed file and answered after it was changed, and a change that lists no path
    When the same range is checked in a shallow clone
    Then both changes are asked, and the answer says that the dates could not be read, not that the answer is older

  # canon: {"schema":1,"at":"2026-12-29T02:22:24Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.13
  Scenario: A change of shipped subjects takes no file from the others
    Given a change of a shipped subject that lists the changed file, and a change of another subject that lists only files elsewhere
    When the pull request the two are linked to is checked
    Then both changes are asked for the steps of the workflow

  # canon: {"schema":1,"at":"2026-12-29T04:06:10Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.14
  Scenario: An answer older than any one listed file leaves nobody out
    Given a finished change that lists every file of the trigger, and a new change that lists no path
    When the range changes one of them before the answer and adds another after it, and the pull request the two are linked to is checked
    Then both changes are asked, and the message names the file the answer is older than

  # canon: {"schema":1,"at":"2026-12-29T04:06:11Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.15
  Scenario: One fresh workflow does not vouch for an old one
    Given a trigger that requires two workflows, and a finished change that did one before the changed file and one after it
    When the pull request it is linked to with a new change is checked
    Then both changes are asked, and the answer says that the finished one is older than the file

  # canon: {"schema":1,"at":"2026-12-29T04:06:12Z","actor":{"agent_id":"trigger-paths","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-73-trigger-paths.F1
  @gate.claims.16
  Scenario: The newer of a waiver and steps counts, also in the second of the commit
    Given a change that lists the changed file, and a change that lists no path
    When the first did the steps after a waiver given before the file was changed, or in the second the file was written
    Then only the first change is asked, and the check passes
