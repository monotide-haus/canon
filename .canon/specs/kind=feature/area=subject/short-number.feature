Feature: subject short-number
  # canon: {"schema":1,"at":"2026-12-23T16:14:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-23T16:14:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-3-short-numbers.F1
  @subject.short-number.01
  Scenario: A text answer names a digest in eight hex digits, and they are taken back
    Given a brief
    When briefs get --body prints its digest line
    Then the digest is eight hex digits without sha256:
    And a relayed approval given those eight records the whole digest
    And two values in one text that begin alike are shown longer until they differ

  # canon: {"schema":1,"at":"2026-12-23T16:14:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-3-short-numbers.F1
  @subject.short-number.02
  Scenario: A digest inside a file's text or a path is shown whole
    Given an approved brief
    When briefs get --body prints the file
    Then the digest of its Approved line is whole
    And where no note can be kept, the digest line is whole and is taken back
    And a digest that is part of a path or a file name is left as it is

  # canon: {"schema":1,"at":"2026-12-23T16:14:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-3-short-numbers.F2
  @subject.short-number.03
  Scenario: A text answer shows a review id as its short number
    Given a brief the reviewer was shown
    When reviews brief answers in text
    Then the review is named by the first eight hex digits of the SHA-256 of its id, not by the id

  # canon: {"schema":1,"at":"2026-12-23T16:14:43Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-3-short-numbers.F2
  @subject.short-number.04
  Scenario: Names are shown whole
    Given a review of a change
    When the answer names the change's brief
    Then the change's slug is whole
    And an id that follows the word session is left as it is

  # canon: {"schema":1,"at":"2026-12-23T16:14:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-3-short-numbers.F3
  @subject.short-number.05
  Scenario: A command given a short number records the long id
    Given a recorded plan review
    When findings create names it by its short number
    Then the finding holds the review's long id
    And the long id is taken as before
    And a preview prints its plan digest whole

  # canon: {"schema":1,"at":"2026-12-23T16:14:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-3-short-numbers.F3
  @subject.short-number.06
  Scenario: A short number that finds nothing to choose is refused
    Given a recorded plan review
    When findings create names a short number of no record
    Then it is refused and no finding is written
    And a short digest that two shown or committed texts of a brief share is refused

  # canon: {"schema":1,"at":"2026-12-23T16:14:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-3-short-numbers.F4
  @subject.short-number.07
  Scenario: The longer number of one of two records that begin alike names it
    Given two record ids whose short numbers share eight digits
    When nine digits of one are given
    Then that record's long id is the one looked up

  # canon: {"schema":1,"at":"2026-12-23T16:14:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-3-short-numbers.F4
  @subject.short-number.08
  Scenario: A number two records share chooses neither
    Given two record ids whose short numbers share eight digits
    When those eight are given
    Then it is refused with both numbers, longer until they differ
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-23T16:14:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:happy
  @flow:canon-0-62-3-short-numbers.F5
  @subject.short-number.09
  Scenario: --json and the records keep the long values
    Given a brief the reviewer was shown
    When reviews brief runs with --json
    Then the answer holds the whole digest and the long review id
    And the record on disk holds both

  # canon: {"schema":1,"at":"2026-12-23T16:14:44Z","actor":{"agent_id":"machine-digests","role":"implementer"}}
  @subject:subject-lifecycle
  @lane:behavior
  @case:failure
  @flow:canon-0-62-3-short-numbers.F5
  @subject.short-number.10
  Scenario: The same answers in text show no long value
    Given a brief the reviewer was shown
    When reviews brief and briefs get --body answer in text
    Then neither holds the whole digest
