Feature: gate delegated-digest
  # canon: {"schema":1,"at":"2026-12-16T09:19:30Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-16T09:19:30Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-57-fixes.F1
  @gate.delegated-digest.01
  Scenario: briefs approve --delegated --digest <change>=<the digest now> approves the brief as a plain --delegated call does
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:19:56Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F1
  @flow:canon-0-62-brief-contract-digest.F2
  @gate.delegated-digest.02
  Scenario: briefs approve --delegated with the digest of a brief whose contract changed since is refused with RELAY_DIGEST_STALE and nothing is written
    Given a reviewed brief and its digest
    When a contract section is edited and canon briefs approve --delegated --digest is given that digest
    Then it is refused with RELAY_DIGEST_STALE and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T09:20:15Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F1
  @gate.delegated-digest.03
  Scenario: briefs approve --delegated --digest naming a change the call does not approve is refused with INPUT_INVALID and nothing is written
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:20:33Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F1
  @gate.delegated-digest.04
  Scenario: briefs approve --delegated --digest naming one of two approved changes is refused with INPUT_INVALID, and a stale digest with no change operand with RELAY_DIGEST_STALE, nothing written
    Given a step
