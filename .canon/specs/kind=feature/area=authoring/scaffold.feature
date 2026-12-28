Feature: authoring scaffold
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}

  @subject:authoring-scaffold
  @case:happy
  @authoring.scaffold.01
  Scenario: The tag alone determines where a scenario is written
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a repository with one spec root and no feature file yet
    When a scenario is created from its tag with no path given
    Then the file appears at the partitioned path the tag's area and surface derive
    And its Feature heading is the area and surface, and the tag is inside it
    And that path is the same one the feature scaffolding command would have produced

  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.02
  Scenario: Scaffolding a feature that already exists is refused and the existing bytes survive
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a feature file already scaffolded at its derived path
    When the same area and surface is scaffolded again under a different title
    Then the command exits nonzero and says the file already exists
    And the file on disk is byte-for-byte what it was before
    And the create is atomic, so no window exists where the new title half-landed

  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.03
  Scenario: A scenario tag that is already present is refused rather than duplicated
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a feature file already carrying a scenario at some tag
    When that same tag is created again under a different title
    Then the command exits nonzero and names the tag
    And the feature file is byte-for-byte unchanged
    And the tag still appears exactly once in it

  @subject:authoring-scaffold
  @case:happy
  @authoring.scaffold.04
  Scenario: A repository with a single spec root never has to name it
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given exactly one configured spec root
    When a feature is scaffolded with no project selector
    Then the lone root is taken and the file is written under it
    And that is a resolution, not a default, because there is nothing else it could mean

  @subject:authoring-scaffold
  @case:happy
  @authoring.scaffold.05
  Scenario: Naming a project selects that root and leaves every other root alone
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given two configured spec roots
    When a feature is scaffolded naming the second by its configured id
    Then the file is written under the second root
    And the first root's directory is not so much as created
    And naming a root by id is valid even when it is the only one, so a script never has to branch

  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.06
  Scenario: A project id no configured root carries is refused with nothing written
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given two configured spec roots
    When a feature is scaffolded naming an id neither of them carries
    Then the command exits refusing, and the refusal lists the ids that do exist
    And neither root's directory is created
    And the id is never guessed at by nearest match

  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.07
  Scenario: Several configured roots with no selector is ambiguous and refuses rather than guessing
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given two configured spec roots
    When a feature is scaffolded with no project selector
    Then the command refuses, saying how many roots are configured and listing their ids
    And it names the selector that would resolve the ambiguity
    And it names the command that refused, so the message is actionable as written

  @subject:authoring-scaffold
  @case:edge
  @authoring.scaffold.08
  Scenario: A fresh feature stub is not yet a valid corpus entry and the command says what closes that
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a freshly scaffolded feature with no scenario in it
    When the scaffolding command reports success
    Then it prints the next-step invocation, already carrying the first derived tag for that surface
    And checking the corpus still fails, calling the file an empty feature stub not yet a valid corpus entry
    And running the printed invocation is what turns that stub clean

  # canon: {"schema":1,"at":"2026-09-16T11:04:54Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @lane:behavior
  @case:happy
  @authoring.scaffold.09
  Scenario: The provenance line leads the scenario's tags and carries the actor the author named
    Given a scenario is created naming an actor, a subject, and a lane
    When the feature file is read back
    Then the provenance comment sits directly above the scenario's tags, with no blank line between
    And the subject tag, then the lane tag, then the scenario id tag precede the header in that order
    And the provenance names the actor that was given, stamped to the whole second

  # canon: {"schema":1,"at":"2026-09-16T11:04:54Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @lane:behavior
  @case:edge
  @authoring.scaffold.10
  Scenario: The actor falls back to the environment when no flag names one
    Given the environment names an actor and the invocation names none
    When a scenario is created
    Then the provenance carries the environment's actor
    And with neither flag nor environment the actor is the scaffold's own fixed id

  # canon: {"schema":1,"at":"2026-09-16T11:04:54Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @lane:behavior
  @case:failure
  @authoring.scaffold.11
  Scenario: A lane that is not a slug is refused with nothing written
    Given a lane value that is not a kebab-case slug
    When a scenario is created with it
    Then the command refuses before resolving any path
    And the feature file does not exist afterwards

  # canon: {"schema":1,"at":"2026-10-08T14:02:46Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.scaffold.12
  Scenario: The scaffold writes the case tag after subject and lane
    Given a scenario scaffolded with a subject, a lane, a case and a flow
    When the stub is appended
    Then the subject, lane, case and flow tags appear in that order directly above the id tag

  # canon: {"schema":1,"at":"2026-10-12T10:34:27Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.13
  Scenario: The scaffold refuses to write under a root still on the pre-0.17 layout
    Given a spec root that still holds its feature files under features/kind=feature/
    When canon scenarios create derives a path under it, or names one with --feature, or canon features create targets it
    Then each exits 2 with LAYOUT_MIGRATION_REQUIRED
    And nothing is written

  # canon: {"schema":1,"at":"2026-10-21T16:35:44Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.14
  Scenario: A scenario written into an explicit feature file still refuses a project id that names no configured spec root
    Given a repo whose canon.yaml configures one spec root, game
    When scenario new writes into an explicit --feature file under that root and names a --project that is no configured root
    Then it exits 2 with SPEC_ROOT_NOT_FOUND and writes nothing, even though the file itself lies under a configured root

  # canon: {"schema":1,"at":"2026-10-23T11:49:03Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.15
  Scenario: A scenario batch with one invalid element writes nothing and points at the element
    Given a repo with a subject, and a --input array of two scenarios whose second element carries a case that is not a kebab-case slug
    When canon scenarios create --input runs with --json
    Then it exits 2 with error.field /1/case, before the first element is written
    And no feature file exists afterwards, though element 0 was valid

  # canon: {"schema":1,"at":"2026-10-23T11:49:09Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.scaffold.16
  Scenario: scenarios create --from is refused as an unknown argument whose hint names --input
    Given a repo set up by canon init
    When canon scenarios create --from names an NDJSON file
    Then it exits 2 with INPUT_INVALID whose expected list names --input

  # canon: {"schema":1,"at":"2026-12-28T07:47:04Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-71-scenario-ids.F1
  @authoring.scaffold.17
  Scenario: A number that records name and no feature file declares is refused with the number to use instead
    Given a scenario with evidence whose block was removed from its feature file, and no scenario or record at the number after it
    When a scenario is created at the removed number
    Then the command refuses with SCENARIO_CONFLICT, reason NUMBER_HAS_RECORDS
    And it says how many records name the number
    And it names the next number of the surface that neither a scenario nor a record uses
    And it says that putting the removed part of the file back from git brings the scenario back with its records
    And the feature file and the records are what they were before the call

  # canon: {"schema":1,"at":"2026-12-28T07:47:05Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-71-scenario-ids.F1
  @authoring.scaffold.18
  Scenario: The number the refusal offers is created and counts no evidence, and the removed block put back keeps its own
    Given a refusal for a number whose records outlived its scenario
    When a scenario is created at the number the refusal offers
    Then it is written and no record counts for it
    And the removed block put back into the file is a scenario again with the records it had

  # canon: {"schema":1,"at":"2026-12-28T07:47:06Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-71-scenario-ids.F1
  @authoring.scaffold.19
  Scenario: Every kind of record takes a number, archived ones too, and only in the spec root that holds them
    Given numbers named only by a review, only by an audit, only by a divergence, only by archived evidence, and only by evidence of another spec root
    When a scenario is created at each
    Then every record of the spec root written to takes the number, whether it lies in the ledger or in the archive
    And the next number offered skips every number such a record or a scenario uses
    And a record of another spec root takes no number here

  # canon: {"schema":1,"at":"2026-12-28T07:47:07Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-71-scenario-ids.F1
  @authoring.scaffold.20
  Scenario: A batch of creations stops at the number that records name and keeps what it made before
    Given a creation batch whose second element asks for a number that records name and no file declares
    When the batch runs
    Then the first scenario is written and stays
    And the batch is BATCH_INCOMPLETE at the second element, whose own error names the next free number
    And the element after it is skipped
