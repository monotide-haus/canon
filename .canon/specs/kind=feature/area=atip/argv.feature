Feature: atip argv
  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}

  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-atip-check-018.F1
  @atip.argv.01
  Scenario: A malformed command line has one refusal that repeats no value
    Given a command line with a missing value, a repeated option, a value on a switch, a value starting with a dash, no option or an operand too many
    When canon runs it
    Then it is refused with INPUT_INVALID, reason SYNTAX at the empty field, without the value in the answer

  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-atip-check-018.F1
  @atip.argv.02
  Scenario: A switch given twice is not refused
    Given a command line that gives a switch twice
    When canon runs it
    Then the call runs as if the switch were given once
