Feature: works milestone
  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F5
  @works.milestone.01
  Scenario: A work on an item a milestone counts is of that milestone
    Given a milestone that names a design section
    When works are opened on an item below it, on a scenario below it and on an item beside it
    Then the first two are of the milestone, also after the section is renamed, and no longer once the roadmap names it no more

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F5
  @works.milestone.02
  Scenario: A milestone that names a work has it, beside those that count its item
    Given one milestone that names a work, one that names a chain and one that counts an item
    When a work is asked for
    Then it is of each that names it or counts its item

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.03
  Scenario: The list picks the works of a milestone, of none and those nobody can say
    Given a work a milestone counts and one no milestone counts
    When the list is asked for the works of a milestone, of none and unknown, before and after the roadmap stops reading
    Then each work is in one answer, and none names no work while the roadmap does not read

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.04
  Scenario: An opening on no milestone is refused until it says why
    Given a repository with `roadmap.works: require`
    When a work is opened on an item no milestone counts, without and with `--off-roadmap`
    Then the first is refused with both ways on, the second opens, and its reason stays when a milestone counts the item later

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.05
  Scenario: Only an opening asks, and only where the setting is
    Given a work that is open before the setting is on
    When it is claimed, saved, handed over, closed or withdrawn
    Then nothing asks for a milestone

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.06
  Scenario: Describing a brought-in work asks as an opening does
    Given a brought-in work and a repository with `roadmap.works: require`
    When it is described with an item no milestone counts
    Then it is refused until `--off-roadmap` says why

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.07
  Scenario: What cannot be read is unknown, never none, and asks nothing
    Given a roadmap that is missing or does not read, or a source of items that does not read
    When a work is opened and asked for
    Then it opens without asking, its milestones are unknown, and those found are still named

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.08
  Scenario: A work recorded elsewhere is judged by the roadmap of its items
    Given a repository without code on a server and the roadmap of another repository
    When a work for that repository is opened in the first
    Then the roadmap of its items decides, with its setting

  # canon: {"schema":1,"at":"2026-12-26T11:15:12Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.09
  Scenario: A repository that is not read is unknown, and one that may not be read is a count
    Given a work whose items are in a repository the server did not read, or the caller may not read
    When the work is asked for
    Then its milestones are unknown, and a repository that may not be read is a count without a name

  # canon: {"schema":1,"at":"2026-12-26T12:09:37Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.10
  Scenario: A split item stays of its milestone and its parts join it
    Given a milestone that names a section that is then split in two
    When works about the whole and about a part are asked for, before and after the roadmap names one part
    Then both are of the milestone, and then what was about the whole and not the other part

  # canon: {"schema":1,"at":"2026-12-26T12:09:37Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.11
  Scenario: A milestone has the works and items it names of another repository
    Given milestones that name a work of another repository and an item of another one
    When works are asked for and listed by those milestones, also while the roadmap cannot be read
    Then each is of the milestones that name it or its item, one of another repository is asked for with its name, and one of a roadmap not read is refused

  # canon: {"schema":1,"at":"2026-12-26T12:09:37Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.12
  Scenario: A line about an item that does not read leaves the milestones unknown
    Given a repository with `roadmap.works: require` and a line about an item that does not read
    When works are opened and asked for
    Then nothing is asked, what was found is named, and the milestones are also unknown

  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.13
  Scenario: A repository the server does not keep is a count, and a work of none is of none
    Given a work about an item of a repository the server does not keep, and a work of no repository
    When both are asked for and listed
    Then the first is unknown with a count of repositories, and the second is of none

  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.14
  Scenario: A reason is not kept for a work a milestone has
    Given a repository with `roadmap.works: require`
    When a work a milestone has is opened with `--off-roadmap`, and one nobody can say it of
    Then the reason of the first is not recorded and the answer says so, and that of the second is kept

  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.15
  Scenario: A milestone nobody has is refused, and so is one of a roadmap not read
    Given a roadmap with one milestone
    When the list is asked for an id it does not have, of a repository that cannot be seen, and of a roadmap that does not read
    Then each is refused, the first as not found and the others as not read, and none as an empty list

  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.16
  Scenario: A get and a list answer while another repository is read
    Given a server that is reading a repository again after a write
    When a work of another repository that is about its items is asked for and listed
    Then both answer without waiting and say that the repository is being read

  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F5
  @works.milestone.17
  Scenario: A fetched roadmap is seen without a write
    Given a work about an item of a repository whose roadmap then comes with a push of code
    When the server fetches the code and catches up
    Then the work is of the milestone, though nothing was written

  # canon: {"schema":1,"at":"2026-12-26T14:56:22Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F5
  @works.milestone.18
  Scenario: A list judges by the roadmap the server fetched
    Given a work about an item of another repository, and a server that has read it
    When the server fetches a push of code that brings a milestone, on its own or because a named commit was not there
    Then a list asked afterwards names the work under that milestone, with no write and no catching up

  # canon: {"schema":1,"at":"2026-12-26T14:56:22Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F5
  @works.milestone.19
  Scenario: A repository that cannot be read is not judged by what was read before
    Given a work whose milestone the server read from a roadmap
    When the server can no longer say at which commit that repository is
    Then the milestones of the work are unknown, with the reason, and what was read before is not said

  # canon: {"schema":1,"at":"2026-12-26T14:56:22Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.20
  Scenario: A repeat says a reason is unused only where the record holds none
    Given a work opened with a reason on an item no milestone counted, which the record holds
    When a milestone counts the item and the same opening is run again
    Then no warning says the reason was not used, while a repeat of an opening that recorded none still says it

  # canon: {"schema":1,"at":"2026-12-26T14:56:22Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.21
  Scenario: A superseded scenario is seen by a list of another repository
    Given a milestone that counts an entry listing a scenario, and a work of another repository about a second scenario
    When the first scenario is superseded by the second, with no line about an item
    Then a list of the other repository names the work under the milestone

  # canon: {"schema":1,"at":"2026-12-26T15:40:23Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F5
  @works.milestone.22
  Scenario: A work about a retired or superseded scenario of an entry is of its milestone
    Given works about scenarios an entry of a milestone lists, one then retired and one superseded
    When the milestones of those works, and of the work about the successor, are asked
    Then each is of the milestone, named once, and what the milestone itself counts is as before
