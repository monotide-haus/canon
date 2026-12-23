Feature: format idempotency
  # canon: {"schema":1,"at":"2026-12-23T00:40:47Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T00:40:47Z","actor":{"agent_id":"canon-owner"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-61-5-true-messages.F1
  @format.idempotency.01
  Scenario: A repeated request says it was already answered and prints no key
    Given a request that was answered under an idempotency key
    When the same request is sent again with the key
    Then the text answer says the request was already answered
    And no output holds the key

  # canon: {"schema":1,"at":"2026-12-23T00:40:47Z","actor":{"agent_id":"canon-owner"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-61-5-true-messages.F1
  @format.idempotency.02
  Scenario: Another request with a used key is refused and the key is printed nowhere
    Given an idempotency key that was used for one request
    When another request is sent with the key, as text and as JSON
    Then it is refused with `IDEMPOTENCY_KEY_CONFLICT` at `/idempotencyKey`
    And no output holds the key
    And nothing is written
