Feature: atip option spelling
  # canon: {"schema":1,"at":"2026-12-22T13:56:31Z","actor":{"agent_id":"GuardsTests"}}

  # canon: {"schema":1,"at":"2026-12-22T14:02:56Z","actor":{"agent_id":"GuardsTests"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-61-2-cli-guards.F2
  @atip.optionspelling.01
  Scenario: A schema-named option of workflows done is answered with its spelling
    Given `canon workflows done` typed with `--workflowRole`, with or without a value
    When the command line is parsed
    Then it is refused as an unknown argument with exit 2 and nothing is written
    And the hint starts with `--workflow-role`, says the typed word is its `--input` key, and the suggestions list it first

  # canon: {"schema":1,"at":"2026-12-22T14:03:04Z","actor":{"agent_id":"GuardsTests"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-61-2-cli-guards.F2
  @atip.optionspelling.02
  Scenario: Every command answers each schema name with its option
    Given every command and every option whose schema name differs from how it is typed
    When the schema name is typed as an option
    Then the refusal's hint and suggestions lead with that option

  # canon: {"schema":1,"at":"2026-12-22T14:03:12Z","actor":{"agent_id":"GuardsTests"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-61-2-cli-guards.F2
  @atip.optionspelling.03
  Scenario: Every option entry in schema states an accepted spelling and no operand does
    Given `canon schema`
    When it describes an option argument with an entry of its own, a shared one included
    Then `x-canon.option` states a spelling the command accepts
    And no positional operand states one

  # canon: {"schema":1,"at":"2026-12-22T14:03:20Z","actor":{"agent_id":"GuardsTests"}}
  @subject:atip-schema
  @case:edge
  @flow:canon-0-61-2-cli-guards.F2
  @atip.optionspelling.04
  Scenario: Paging arguments listed by name only are typed as named
    Given `canon schema` for `skills list`
    When it lists `limit`, `cursor` and `all` by name only
    Then they state no spelling and each is accepted as named
    And a command that describes `limit` states `--limit`

  # canon: {"schema":1,"at":"2026-12-22T14:03:28Z","actor":{"agent_id":"GuardsTests"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-61-2-cli-guards.F2
  @atip.optionspelling.05
  Scenario: A word that names no argument of the command is refused as before
    Given a word that names no argument of the command: another command's schema name, a misspelling, or nothing
    When it is typed as an option
    Then it is refused as before, its hint leading with no option
