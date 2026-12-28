Feature: gate risk-words
  # canon: {"schema":1,"at":"2026-12-24T01:53:52Z","actor":{"agent_id":"SrvFront"}}

  # canon: {"schema":1,"at":"2026-12-24T01:53:52Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-63-1-delegated-words.F1
  @gate.risk-words.01
  Scenario: A new brief holds an empty touches line that the check names until it is filled
    Given a change canon changes create wrote, feature or chore
    When canon briefs check runs, then again with touches: [] written
    Then the line with no value is the blocker brief.placeholder and then is not, and canon wrote no value itself

  # canon: {"schema":1,"at":"2026-12-24T01:53:56Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F1
  @gate.risk-words.02
  Scenario: A brief with no touches key gets an advisory and no blocker
    Given a clean brief with no touches key, as older briefs are
    When canon briefs check runs
    Then it reports brief.touches-missing as an advisory and exits without a blocker

  # canon: {"schema":1,"at":"2026-12-24T01:53:59Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-63-1-delegated-words.F2
  @gate.risk-words.03
  Scenario: Every body line that holds a listed word is quoted, and the frontmatter and comments are not read
    Given a brief with such words in its title, a flow line, Out of scope, a fenced block, a comment and a waive reason
    When canon briefs check runs
    Then each body line is quoted as an advisory and neither the comment nor the frontmatter is

  # canon: {"schema":1,"at":"2026-12-24T01:54:01Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F2
  @gate.risk-words.04
  Scenario: A waive entry of a word rule without match answers nothing
    Given a deleting line and a waive entry of brief.deletion-word without match
    When canon briefs check runs
    Then the entry is the blocker brief.waiver-invalid and the line is still quoted

  # canon: {"schema":1,"at":"2026-12-24T01:54:04Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-63-1-delegated-words.F3
  @gate.risk-words.05
  Scenario: A plan review records the answers it read and shows each asked line with its answer
    Given a brief whose deleting line has a waive entry
    When another session records an approving plan review
    Then the answer says the line, that a waive answers it and why

  # canon: {"schema":1,"at":"2026-12-24T01:54:07Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F3
  @gate.risk-words.06
  Scenario: A waiver written after the review is not counted
    Given a brief approved by a plan review before it had any answer
    When a waive entry is added and canon briefs approve --delegated runs
    Then it is refused with UNANSWERED_WORDS until a new review reads the answer

  # canon: {"schema":1,"at":"2026-12-24T01:54:09Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-63-1-delegated-words.F4
  @gate.risk-words.07
  Scenario: A brief whose asked lines have read answers is approved by delegation
    Given an entry whose untouched holds deletion, requiring a clean plan review or the approver's reading
    When the brief is answered, reviewed and approved with --delegated
    Then the approval is recorded, and under approver-reading it took the review too

  # canon: {"schema":1,"at":"2026-12-24T01:54:12Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F4
  @gate.risk-words.08
  Scenario: An entry asks only about the kinds its untouched holds
    Given a brief with a deleting line and no answer
    When it is approved under an entry whose untouched holds only contact
    Then the approval is recorded as before and no line is asked about

  # canon: {"schema":1,"at":"2026-12-24T01:54:15Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F5
  @gate.risk-words.09
  Scenario: An unanswered line, a match no line holds and a list of paths alone are refused
    Given an entry with untouched
    When canon briefs approve --delegated runs on each such brief
    Then each is DELEGATION_REQUIRED with UNANSWERED_WORDS, quoting the line, and nothing is written

  # canon: {"schema":1,"at":"2026-12-24T01:54:17Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F5
  @gate.risk-words.10
  Scenario: The policy's word list replaces canon's, and one that is unapproved or unreadable passes nothing
    Given a policy whose briefs.risk_words replaces the deletion list
    When the list is used, then changed without approval, then written as no list
    Then the new words alone are asked about, then the approval is refused as unapproved, then as POLICY_INVALID

  # canon: {"schema":1,"at":"2026-12-24T01:54:20Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-63-1-delegated-words.F6
  @gate.risk-words.11
  Scenario: A person approves the same brief with no waiver
    Given a brief with a deleting line and no answer
    When a person approves it with --approver
    Then the approval is recorded and no line is asked about

  # canon: {"schema":1,"at":"2026-12-24T01:54:22Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-63-1-delegated-words.F6
  @gate.risk-words.12
  Scenario: A delegated retry changes nothing of a person's approval
    Given a brief a person approved with an unanswered line
    When canon briefs approve --delegated runs
    Then the person's approval stands unchanged

  # canon: {"schema":1,"at":"2026-12-24T01:54:25Z","actor":{"agent_id":"SrvFront"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-63-1-delegated-words.F4
  @gate.risk-words.13
  Scenario: A server judges the lines as a folder does
    Given a served repository whose entry keeps deletion for a person
    When a delegated approval is asked before and after the answer is reviewed
    Then it is refused with UNANSWERED_WORDS and then recorded

  # canon: {"schema":1,"at":"2026-12-27T17:21:51Z","actor":{"agent_id":"BriefReading","role":"planner"}}
  @subject:delegated-words
  @case:failure
  @flow:canon-0-69-brief-reading.F3
  @gate.risk-words.14
  Scenario: A line that only holds the letters of a word is not asked about
    Given lines that tell of an interruption or of finishing, or only hold the letters of a listed word
    When canon briefs check runs
    Then none of them is quoted

  # canon: {"schema":1,"at":"2026-12-27T17:22:02Z","actor":{"agent_id":"BriefReading","role":"planner"}}
  @subject:delegated-words
  @case:happy
  @flow:canon-0-69-brief-reading.F3
  @gate.risk-words.15
  Scenario: The common forms of deleting and contacting are asked about
    Given an entry whose untouched holds deletion and contact, and lines that remove or withdraw in Korean, and sign out or notify in Korean and English
    When canon briefs check runs
    Then each line is quoted under the rule of its kind
