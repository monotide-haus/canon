Feature: subject machine-digest
  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-machine-digests.F1
  @subject.machine-digest.01
  Scenario: A shown brief is noted in the git directory and no tracked file changes
    Given a repository with a brief
    When a session runs briefs get --body
    Then a note of what it was shown is in the git directory
    And the work tree is as before

  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-machine-digests.F1
  @subject.machine-digest.02
  Scenario: Where the note cannot be written the brief is still shown
    Given a git directory where the note cannot be written
    When a session runs briefs get --body
    Then the brief and its digest are shown
    And a relayed approval without a digest is refused and nothing is approved

  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-machine-digests.F2
  @subject.machine-digest.03
  Scenario: A plan review and a relayed approval without a digest record the text that was shown
    Given a brief the reviewer's session was shown
    When reviews brief runs in that session without --digest
    Then the review records the shown digest and answers with the brief's title
    When a relayed approval without --digest runs in a session that was shown nothing
    Then it records the only text the work tree was shown and answers with the title
    And the same holds where neither the showing nor the approval has a session id

  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-machine-digests.F2
  @subject.machine-digest.04
  Scenario: A brief nobody was shown is not approved, and a session that never opened it records no review
    Given a brief that was never shown
    When a relayed approval names no digest
    Then it is refused
    Given the brief was shown to one session only
    When another session runs reviews brief without --digest
    Then it is refused, and neither call has recorded anything

  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-machine-digests.F3
  @subject.machine-digest.05
  Scenario: A brief shown again after an edit is reviewed and approved as it is now
    Given a brief that was shown and then edited
    When it is shown again and reviews brief and a relayed approval run without a digest
    Then both record the digest of the edited brief

  # canon: {"schema":1,"at":"2026-12-23T16:13:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-machine-digests.F3
  @subject.machine-digest.06
  Scenario: A brief changed after it was shown is refused and nothing is recorded
    Given a brief shown to the planner's and the reviewer's session and then edited
    When each records without a digest
    Then each is refused with RELAY_DIGEST_STALE, also after another session was shown the new text
    And a session that was shown nothing is refused, both as a reviewer and as a relay where the work tree was shown two texts
    And no review and no approval is recorded

  # canon: {"schema":1,"at":"2026-12-23T16:13:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-machine-digests.F5
  @subject.machine-digest.07
  Scenario: A digest is taken by its first eight or more hex digits and wins over the note
    Given a committed brief edited after two sessions were shown it
    When each of them gives a prefix of the digest of the text as it is now
    Then the review and the approval record the whole digest of that text

  # canon: {"schema":1,"at":"2026-12-23T16:13:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-machine-digests.F5
  @subject.machine-digest.08
  Scenario: A prefix of anything but the brief that was read is refused
    Given a brief edited between two showings
    When a prefix of the old digest, or one under eight hex digits, is given
    Then it is refused as stale
    When a prefix of a text that is only on disk, never shown and not committed, is given
    Then it is refused and nothing is recorded
    And a short number that two shown or committed texts share is refused
