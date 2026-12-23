Feature: review ticket-ref
  # canon: {"schema":1,"at":"2026-12-23T00:09:33Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T00:09:33Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F1
  @review.ticket-ref.01
  Scenario: A round past the cap is written with a GT ticket by both commands
    Given a plan stage that reached the review round cap, so round 4 needs an escalation
    When `canon reviews brief` and `canon findings create` record round 4 with `--escalation GT-<number>`
    Then both are written and record that reference, and the gate reports no round over the cap

  # canon: {"schema":1,"at":"2026-12-23T00:09:34Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F1
  @review.ticket-ref.02
  Scenario: A small gt- ticket is recorded in capitals
    Given a plan stage that reached the review round cap, so round 4 needs an escalation
    When round 4 is recorded with `gt-<number>`, as an option or in an `--input` document
    Then the record holds `GT-<number>`

  # canon: {"schema":1,"at":"2026-12-23T00:09:34Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F1
  @review.ticket-ref.03
  Scenario: The older escalation shapes are recorded as given
    Given a plan stage that reached the review round cap, so round 4 needs an escalation
    When round 4 is recorded with `guillotine#<number>`, a memory id or an `https://` address
    Then both commands record it exactly as given

  # canon: {"schema":1,"at":"2026-12-23T00:09:35Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-5-ticket-notation.F1
  @review.ticket-ref.04
  Scenario: A malformed ticket escalation is refused and nothing is written
    Given a plan stage that reached the review round cap, so round 4 needs an escalation
    When `--escalation` is `GT-`, `GT-0`, `GT-012`, `GT-12x`, `gt-0` or `GT` and a number split by a space
    Then both commands refuse it, naming `GT-<number>`
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-23T00:09:36Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F2
  @review.ticket-ref.05
  Scenario: An approval relayed from a GT ticket reads back and passes the gate
    Given a brief waiting for approval
    When an agent records the human's answer with `--relay-ref GT-<number>`
    Then `canon query` reads the approval back with that ticket as its source
    And `canon gate check` reports no invalid record

  # canon: {"schema":1,"at":"2026-12-23T00:09:36Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F2
  @review.ticket-ref.06
  Scenario: A small gt- relay reference is recorded in capitals
    Given a brief waiting for approval
    When the answer is relayed with `gt-<number>` to `briefs approve`, `changes defer` and `policy approve`
    Then each record holds `GT-<number>`
    And the same brief approval typed again in capitals is accepted as the same answer

  # canon: {"schema":1,"at":"2026-12-23T00:09:37Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F2
  @review.ticket-ref.07
  Scenario: The older relay reference shapes are recorded as given
    Given an approved change
    When an agent relays a human's answer with a session and its turn, an `issue:` reference or an `https://` address
    Then each is accepted and the recorded source is as given

  # canon: {"schema":1,"at":"2026-12-23T00:09:37Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-5-ticket-notation.F2
  @review.ticket-ref.08
  Scenario: A malformed ticket relay reference is refused and nothing is written
    Given a brief waiting for approval
    When `--relay-ref` is `GT-`, `GT-0`, `GT-012`, `GT-12x`, `gt-0` or `guillotine#<number>` on `briefs approve` or `changes defer`
    Then it is refused, naming `GT-<number>`
    And `GT` and a number split by a space is refused too, and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T00:09:38Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F3
  @review.ticket-ref.09
  Scenario: Closing a finding keeps an older ticket reference as written
    Given a finding escalated with `guillotine#<number>`
    When it is closed as rejected
    Then the closed finding holds the same reference

  # canon: {"schema":1,"at":"2026-12-23T00:09:38Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-5-ticket-notation.F3
  @review.ticket-ref.10
  Scenario: Records with older spellings are read without being rewritten
    Given records that hold `guillotine#<number>` as an escalation and `guillotine:<number>` as a relayed source
    When `canon gate check`, `canon status` and `canon briefs get` run
    Then no invalid record and no round over the cap is reported
    And no record is rewritten

  # canon: {"schema":1,"at":"2026-12-23T00:09:39Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-5-ticket-notation.F3
  @review.ticket-ref.11
  Scenario: A stored malformed ticket source is reported as an invalid source
    Given a stored approval whose relayed source is `GT-0` or a small `gt-` ticket
    When `canon gate check` runs
    Then it fails, reporting a malformed record that carries an invalid source
