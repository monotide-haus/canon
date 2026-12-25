Feature: works movein
  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F2
  @works.movein.01
  Scenario: One wrong line keeps the whole file out
    Given a file of works in which some lines miss a field, hold one canon does not know, or hold a wrong value
    When it is brought in, and when it is only tried with --dry-run
    Then no work is recorded
    And each problem names its line and its field

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-65-moving-in.F2
  @works.movein.02
  Scenario: The same file again adds nothing, and another content is refused
    Given a file of works that was brought in
    When the same file is brought in again, and then one in which a work says something else
    Then the first adds nothing and counts every work as the same
    And the second is refused and names the fields that differ

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F2
  @works.movein.03
  Scenario: A holder goes on with the number it had in the other tool
    Given a work that was brought in with its holder, its number and its draft
    When the holder saves with that number, and one before it saves with an earlier number
    Then the first is saved and the draft reads as it came until then
    And the second is refused, and the next hold has a higher number

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F2
  @works.movein.04
  Scenario: A former id finds the work, and its questions and waits can be settled
    Given a work that was brought in with two former ids, a question and two waits
    When it is read by a former id and one of its waits is settled
    Then it is that work, with the question and the waits as they came
    And a list names the wait whose time is over

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F2
  @works.movein.05
  Scenario: A work nobody described is neither handed over nor closed
    Given a work that was brought in, and its holder
    When the holder hands it over or closes it before it is described
    Then it is refused with WORK_DESCRIPTION_REQUIRED and the call that describes it
    And once it is described it is compared with the other works, and both go on

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F2
  @works.movein.06
  Scenario: A finished work of the other tool is found by its words and asks for nothing
    Given a finished work that was brought in with its result
    When its words are searched for, and somebody opens a work of his own
    Then the search shows it with its result
    And the opening asks for no answer about it

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F1
  @works.movein.07
  Scenario: Works of repositories the server does not have are compared
    Given a repository of records without code
    When two works are opened there on the same item of a repository the server does not have
    Then the second is asked how it stands to the first
    And the answer says that nobody could look at the item

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F1
  @works.movein.08
  Scenario: A row of a list belongs to the repository the work is for
    Given a repository without code, and a list whose rows name no repository
    When a work for one repository is opened with it, and then a work for none
    Then the rows of the first count as those of its repository
    And the second is refused with WORK_FILE_INVALID

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F1
  @works.movein.09
  Scenario: A repository without code is made and comes back from a backup
    Given settings that name a repository with code none
    When it is made, a work is opened in it, and it is put back from a backup
    Then the same work is there
    And every command that needs code says that the repository has none

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F2
  @works.movein.10
  Scenario: A closed repository answers nobody until it is opened
    Given a repository that was made closed, and a file of works
    When agents read, claim and open there while the file comes in
    Then each is refused with the reason MOVING_IN and nothing of theirs is recorded
    And after it is opened the holders go on with their numbers

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F2
  @works.movein.11
  Scenario: A second file comes in beside the first
    Given a closed repository with a file of finished works in it
    When a file of open works comes in too
    Then each file is counted and compared by its own lines
    And a work that says something else in the second file is refused

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F2
  @works.movein.12
  Scenario: A backup of a closed repository comes back closed
    Given a closed repository into which a file with one wrong line was sent
    When it is put back from a backup
    Then no work of that file is in it
    And it is still closed

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-65-moving-in.F2
  @works.movein.13
  Scenario: A repository that was set aside and made anew has nothing of the one before
    Given a repository whose works were held and saved after the move
    When its folder is set aside, it is made anew and the file comes in again
    Then the holders and the drafts are those of the file
    And the other repositories and the folder that was set aside are as they were

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F2
  @works.movein.14
  Scenario: An import that is killed leaves nothing
    Given an import that is killed after its records were written and before they were kept
    When the same file is brought in again
    Then no work was there before
    And all of them are there now, each once

  # canon: {"schema":1,"at":"2026-12-25T15:28:28Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-65-moving-in.F1
  @works.movein.15
  Scenario: A repository without code lives on a git host
    Given a server that keeps its records on a git host
    When a repository without code is made, a file of works comes in, and the volume is lost
    Then the host has the file of works as one commit
    And the server has the works, their holders and their numbers again from the host

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F3
  @works.movein.16
  Scenario: A claim and a hand-over wait for the server and are recorded once
    Given a canon server that is being started anew
    When one agent claims a work and another hands one over meanwhile
    Then both say once that they wait and for how long at most
    And once the server is back both are done, each recorded once

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-65-moving-in.F3
  @works.movein.17
  Scenario: A claim waits while the server migrates its records
    Given a canon server whose records are still of the layout before
    When an agent claims a work and the operator then migrates the records
    Then the claim waits, says why, and gets the work

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-65-moving-in.F3
  @works.movein.18
  Scenario: A claim that waited long enough fails and leaves nothing
    Given a canon server that stays away
    When an agent claims a work, and claims it again with --no-wait
    Then the first fails after the time it said, and the second at once
    And nobody holds the work when the server is back

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-65-moving-in.F3
  @works.movein.19
  Scenario: A waiting call does not come before the opening of its work
    Given an opening that a machine keeps because the server is away
    When its author asks a question about that work and the server comes back
    Then the opening is recorded first and the question after it

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F3
  @works.movein.20
  Scenario: A held work is read without the server as it was saved last
    Given a work its holder saved, and a canon server that is away
    When the holder reads it, and somebody else does
    Then the holder gets the copy of the machine, with the time it is from
    And the other is refused

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-65-moving-in.F3
  @works.movein.21
  Scenario: A call that waits while a repository is moved in is recorded once
    Given a repository that is closed while works are brought in
    When an agent takes over a work there before the file is in
    Then the call waits until the repository is opened
    And it is recorded once, after what was brought in

  # canon: {"schema":1,"at":"2026-12-25T15:29:20Z","actor":{"agent_id":"canon-planner-065","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-65-moving-in.F3
  @works.movein.22
  Scenario: A call that waits for the git host is recorded once
    Given a canon server that answers and whose git host is away
    When a holder asks a question about its work and the host comes back
    Then the question is recorded once on the host
