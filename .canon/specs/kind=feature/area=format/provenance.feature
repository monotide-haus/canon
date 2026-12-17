Feature: format provenance
  # canon: {"schema":1,"at":"2026-12-17T10:01:34Z","actor":{"agent_id":"canon-PER"}}

  # canon: {"schema":1,"at":"2026-12-17T10:01:34Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58-format.F2
  @format.provenance.01
  Scenario: Relayed approvals and change decisions write format-2 sidecar entries with on_behalf_of and quoted_from and recover idempotently across crashes
    Given a brief and change requiring relayed approval or decision provenance
    When canon briefs approve, changes defer/drop/reopen, divergences accept, and policy approve run with --relayed-via and --relay-ref
    Then format-2 approval-relay.json and records store on_behalf_of and quoted_from
    And rerunning an interrupted relayed approval reuses approved_at without duplicating the entry

  # canon: {"schema":1,"at":"2026-12-17T10:02:01Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58-format.F2
  @format.provenance.02
  Scenario: Relayed decisions missing --relay-ref, blank words, bad source, missing sidecar, or conflicting provenance refuse without writing
    Given relayed commands missing --relay-ref, with blank words, invalid source grammar, missing sidecar, or conflicting --relay-ref
    When each relayed command runs
    Then each refuses with QUOTE_REQUIRED, QUOTE_INVALID, RECORD_CORRUPT, or APPROVAL_PROVENANCE_CONFLICT and writes nothing
