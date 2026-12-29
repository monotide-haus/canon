Feature: gate proof
  # canon: {"schema":1,"at":"2026-12-15T07:02:26Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}

  # canon: {"schema":1,"at":"2026-12-15T07:02:26Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F1
  @gate.proof.01
  Scenario: With proof-level at error a verifying subject's @proof:live scenario whose newest evidence is live passes gate check
    Given proof-level at error and a verifying subject whose @proof:live scenario's newest evidence is live with an environment
    When gate check runs
    Then it reports no violation

  # canon: {"schema":1,"at":"2026-12-15T07:02:45Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F1
  @gate.proof.02
  Scenario: A @proof:live scenario whose only evidence is package is an uncovered-cell live_proof_missing
    Given proof-level at error and a verifying subject whose @proof:live scenario's only evidence is package
    When gate check runs
    Then it reports an uncovered-cell with reason live_proof_missing for the scenario

  # canon: {"schema":1,"at":"2026-12-15T07:03:03Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F1
  @gate.proof.03
  Scenario: canon scenarios create --proof live writes a @proof:live tag that canon inventory sync reads into the scenario record
    Given a repo with a spec root
    When canon scenarios create --proof live runs and canon inventory sync follows
    Then the feature file carries @proof:live and the scenario record's proof is live

  # canon: {"schema":1,"at":"2026-12-15T07:03:20Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F1
  @gate.proof.04
  Scenario: A proof value outside package|stack|live is refused at the scaffold and a hand-written bad @proof tag reads as package with a diagnostic
    Given a repo with a spec root and a hand-written scenario tagged @proof:bogus
    When canon scenarios create --proof bogus runs and canon inventory sync reads the tag
    Then the scaffold refuses bogus as outside package, stack and live and writes nothing, and sync indexes the hand-written scenario without a proof and says why

  # canon: {"schema":1,"at":"2026-12-15T07:03:36Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F1
  @gate.proof.05
  Scenario: Under mode: require with shipped in scope the ship guard refuses a live_proof_missing scenario and --override-reason does not waive it
    Given proof-level at error with shipped in scope and a subject with a live_proof_missing scenario
    When canon subjects move --to shipped runs with and without --override-reason
    Then both are refused naming live_proof_missing

  # canon: {"schema":1,"at":"2026-12-15T07:03:50Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F1
  @gate.proof.06
  Scenario: A @proof:stack scenario whose newest evidence is live passes gate check
    Given proof-level at error and a @proof:stack scenario whose newest evidence is live with an environment
    When gate check runs
    Then it reports no violation

  # canon: {"schema":1,"at":"2026-12-15T07:04:04Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F1
  @gate.proof.07
  Scenario: A @proof:stack scenario whose newest evidence is package is an uncovered-cell stack_proof_missing
    Given proof-level at error and a @proof:stack scenario whose newest evidence is package
    When gate check runs
    Then it reports an uncovered-cell with reason stack_proof_missing for the scenario

  # canon: {"schema":1,"at":"2026-12-15T07:04:17Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F2
  @gate.proof.08
  Scenario: canon evidence add --proof live --environment records both fields on the evidence record
    Given a scenario with no evidence
    When canon evidence add --proof live --environment "gift-amd64b, serve image sha256:abc" runs
    Then the record stores proof live and that environment

  # canon: {"schema":1,"at":"2026-12-15T07:04:32Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F2
  @gate.proof.09
  Scenario: canon evidence add --proof live with no --environment is refused with EVIDENCE_ARGUMENT_REQUIRED
    Given a scenario
    When canon evidence add --proof live runs with no --environment
    Then it is refused with EVIDENCE_ARGUMENT_REQUIRED, field --environment, and nothing is written

  # canon: {"schema":1,"at":"2026-12-15T07:04:46Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F2
  @gate.proof.10
  Scenario: A blank or multi-line --environment is refused with EVIDENCE_ARGUMENT_INVALID and --proof sometimes is refused as outside the set
    Given a scenario
    When canon evidence add runs with --proof live and a blank or a multi-line --environment, and with --proof sometimes
    Then the first two are refused with EVIDENCE_ARGUMENT_INVALID, field --environment, and the third as outside package, stack and live

  # canon: {"schema":1,"at":"2026-12-15T07:05:00Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F2
  @gate.proof.12
  Scenario: canon evidence add-all --from-ci with no --proof records package
    Given a JUnit report and a CI environment
    When canon evidence add-all --from-ci runs with no --proof
    Then every record of the batch has proof package

  # canon: {"schema":1,"at":"2026-12-15T07:05:14Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F2
  @gate.proof.13
  Scenario: A newer package record after a live one reopens a @proof:live scenario
    Given a @proof:live scenario with a live record and then a newer package record
    When gate check runs under proof-level at error
    Then the scenario is a live_proof_missing again

  # canon: {"schema":1,"at":"2026-12-15T07:05:27Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F3
  @gate.proof.14
  Scenario: proof-level at warn lists the cell as a proof_missing advisory and gate check exits 0
    Given proof-level at warn and a @proof:live scenario with only package evidence
    When gate check runs
    Then it exits 0 with one proof_missing advisory for the scenario and no violation

  # canon: {"schema":1,"at":"2026-12-15T07:05:41Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F3
  @gate.proof.15
  Scenario: A malformed proof-level (level maybe, an unknown option, a scope outside the statuses, null) fails gate check naming the entry and the allowed options or values
    Given a policy whose rule proof-level has the level maybe, an unknown option, a scope outside the statuses, or null
    When gate check runs on each
    Then it exits 1 naming the entry and the allowed options or values

  # canon: {"schema":1,"at":"2026-12-15T07:05:55Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F3
  @gate.proof.16
  Scenario: Without proof-level a @proof:live scenario with package evidence passes as in 0.55
    Given a policy without proof-level and a @proof:live scenario with package evidence
    When gate check runs and the subject is moved to shipped
    Then neither reports a proof violation, as in 0.55

  # canon: {"schema":1,"at":"2026-12-15T07:06:09Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F1
  @gate.proof.17
  Scenario: canon status and canon subjects get show how many @proof:live scenarios of a subject still wait for live evidence
    Given a verifying subject with two @proof:live scenarios, one with live evidence and one with package evidence
    When canon status and canon subjects get run
    Then both say that 1 @proof:live scenario waits for live evidence

  # canon: {"schema":1,"at":"2026-12-15T07:06:24Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-56-live-proof.F1
  @gate.proof.18
  Scenario: proof-level judges only in-scope scenarios outside exclude_lanes that have declared evidence and ignores an audit record
    Given proof-level at error with an excluded lane, a @proof:live scenario with no evidence, one with only an audit record, and one out of scope
    When gate check runs
    Then none is a proof-level violation: the scenario with no evidence is left to evidence-missing

  # canon: {"schema":1,"at":"2026-12-15T07:06:42Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-56-live-proof.F1
  @gate.proof.19
  Scenario: canon context lists the proof levels and the proof-level line of the policy
    Given a policy with proof-level
    When canon context and canon status run
    Then context lists the proof levels package, stack and live and a proof-level line with its level and scope, and status prints the same line

  # canon: {"schema":1,"at":"2026-12-15T07:07:09Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F2
  @gate.proof.11
  Scenario: A package or stack record that carries --environment, and canon evidence audit given --proof or --environment, is refused with EVIDENCE_ARGUMENT_CONFLICT
    Given a scenario and a record to audit
    When canon evidence add runs with --environment on a package or a stack record, and canon evidence audit runs with --proof or --environment
    Then each is refused with EVIDENCE_ARGUMENT_CONFLICT

  # canon: {"schema":1,"at":"2026-12-15T07:52:02Z","actor":{"agent_id":"canon-implementer-liveproof","role":"implementer","session_id":"01a27878-c756-748f-be26-746397f1b60f"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-56-live-proof.F1
  @gate.proof.20
  Scenario: A hand-written @proof tag outside package, stack and live is a proof_tag_invalid violation under proof-level, and the fixed tag passes
    Given proof-level at error and a scenario hand-tagged @proof:lvie with package evidence
    When gate check runs, then the tag is fixed to @proof:live and recorded live
    Then the first run reports an uncovered-cell proof_tag_invalid naming lvie, and the second passes
