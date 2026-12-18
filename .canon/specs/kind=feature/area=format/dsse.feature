Feature: format dsse
  # canon: {"schema":1,"at":"2026-12-18T03:48:24Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:48:24Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F5
  @format.dsse.01
  Scenario: Ed25519 DSSE risk approvals, strategy promotions, and strategy rollbacks verify in process against allowed-signers JSON, store durable envelopes, and pass gate re-verification
    Given an Ed25519 key listed in allowed-signers JSON and DSSE PAE payloads emitted by approval-payload commands
    When signed risk approvals, strategy promotions, and strategy rollbacks are submitted and canon gate check runs
    Then signatures verify in process without ssh-keygen, durable DSSE envelopes are stored, and gate check re-verifies all envelopes and operation bindings cleanly

  # canon: {"schema":1,"at":"2026-12-18T03:48:55Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F5
  @format.dsse.02
  Scenario: Retired SSH signatures, missing or invalid signer lists, bad signatures, non-authorizing meanings, and transplanted or corrupt envelopes fail closed with their F5 codes and gate violations
    Given armored SSH signatures, missing or malformed signer lists, wrong-length or invalid signatures, non-authorizing meanings, and transplanted or corrupt stored DSSE envelopes
    When signed approval commands and canon gate check run
    Then every F5 refusal row returns its exact code and reason writing nothing and gate check fails closed with approval-signature-invalid or approval-envelope-malformed
