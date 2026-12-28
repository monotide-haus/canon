Feature: works open
  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F2
  @works.open.01
  Scenario: A small fix opens with its target alone
    Given an item without any work or result
    When an agent opens a work and gives the item alone
    Then the work is open, and the agent holds it

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.02
  Scenario: An open work on the same item asks for an answer
    Given an item with an open work
    When an agent opens another work on it without an answer
    Then it is refused, and the refusal names the open work
    And with an answer and a reference to that work it opens

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.03
  Scenario: Half of the shorter list asks for an answer
    Given an open work with a list of 150 rows
    When an agent opens a work with a list of 200 rows, 75 of them the same, without an answer
    Then it is refused, and the refusal names the other work and the 75 shared rows

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.04
  Scenario: Less than half of the shorter list is only shown
    Given an open work with a list of 150 rows
    When an agent opens a work with a list of 200 rows, 74 of them the same, without an answer
    Then the work opens, and the answer shows the other work and the 74 shared rows

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.05
  Scenario: A work on an item above or below is only shown
    Given an open work on a design section, and an item below that section
    When an agent opens a work on the item below without an answer
    Then the work opens, and the answer shows the work above

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.06
  Scenario: A deliverable without a performer is refused
    Given a work to build whose row for tests names nobody
    When an agent opens it
    Then it is refused with a code of its own that names the row, and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.07
  Scenario: A deliverable with two performers is refused
    Given a work to build whose row for code names two performers
    When an agent opens it
    Then it is refused with another code than a row without a performer, and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.08
  Scenario: None without places and words is refused
    Given a work to build whose search record says there is none for the code
    When an agent opens it without the places searched and the words used
    Then it is refused with a code of its own that names the row
    And with places and words it opens

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.09
  Scenario: Something that may already do it needs a trial
    Given a work to build whose search record names something that may already do it
    When an agent opens it without what the trial gave
    Then it is refused with a code of its own
    And a work whose search found nothing of the kind is not asked for a trial

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.10
  Scenario: A finished result opens again only for a reason
    Given an item with a finished result
    When an agent opens a work on it without a reason
    Then it is refused with a code of its own that names the result and the five reasons

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F2
  @works.open.11
  Scenario: A reason and the result are the whole answer
    Given an item with a finished result
    When an agent opens a small fix on it with one of the five reasons and that result
    Then the work opens without any other answer, and its record holds the reason and the result

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F2
  @works.open.12
  Scenario: A work done separately opens at once and is read later
    Given an item with an open work
    When an agent opens another one separately, with a reason
    Then the work opens at once, and it is listed as not read by another agent
    And the reading of its own author is refused, and one of another agent takes it off that list

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.13
  Scenario: An answer needs a reference that can be opened
    Given an item with an open work
    When an agent answers with a reference that names no work and no result
    Then it is refused, and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.14
  Scenario: A withdrawn work is shown with its reason
    Given an item with a work that was withdrawn for a reason
    When an agent opens a work on it without an answer
    Then it is refused, and the refusal shows the withdrawn work and the reason

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.15
  Scenario: A directive is a number and not a text
    Given a work opened with the number of a directive
    When an agent lists the works of that number
    Then the work is in the answer
    And opening a work with a sentence in the place of the number is refused

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.16
  Scenario: The records hold only the id and the state of a private work
    Given a server with a backup folder, and a private work that was opened, handed over and closed
    When all files and commit messages of the repository's records are read
    Then they hold its id and its states with their times, and private as the actor
    And no title, target, deliverable, brief, result, actor or session of it is in them

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F2
  @works.open.17
  Scenario: A work over two repositories is one work
    Given a token for two repositories
    When an agent opens a work with a target and a deliverable in each
    Then both repositories show the same work, each with its part
    And opening a work on either target without an answer is refused

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.18
  Scenario: Two openings at once on one item do not both pass unasked
    Given an item without a work
    When two agents open a work on it at the same time from two repositories, without an answer
    Then one opens and the other is told to ask again
    And asked again, the other is refused with the name of the first work

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.19
  Scenario: A repeat after a lost answer opens nothing new
    Given an opening that was recorded and whose answer was lost
    When the client sends it again with the same key
    Then the answer names the same work, and there is one work

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.20
  Scenario: A server without a backup folder refuses a private work
    Given a server whose settings name no backup folder
    When an agent opens a private work
    Then it is refused with a code of its own, and neither the records nor the database hold anything of it

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.21
  Scenario: A private work outlives the database
    Given a server with a backup folder, and a private work that was opened just now, before the next hourly backup
    When the database is lost and the server starts again
    Then a token that may write in the repository reads the work as it was opened
    And a token that only reads sees its id and its state

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F2
  @works.open.22
  Scenario: An opening says which repositories were not compared
    Given a server that cannot read one of its other repositories
    When an agent opens a work
    Then the work opens, and its record and the answer name that repository as not compared
    And when the work's own repository cannot be read the opening is refused with a time to try again

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F2
  @works.open.23
  Scenario: The kind of a work says which rows it needs
    Given a documentation work with a row for the text and none for the review
    When an agent opens it
    Then it is refused with a code of its own that names the missing row
    And with a performer, or with none written for that row, it opens

  # canon: {"schema":1,"at":"2026-12-27T11:42:31Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-68-unsearched-works.F1
  @works.open.24
  Scenario: A fix opened without a search record says so
    Given two repositories of one server, one with a work of the same words
    When a fix is opened without a search record, with places but no words, partly, and with a whole record
    Then the fix opens and the warning names the rows without a record, how an opening says it and the works with the same words, a whole record warns of nothing, and a larger work is refused as before

  # canon: {"schema":1,"at":"2026-12-27T11:42:31Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:edge
  @flow:canon-0-68-unsearched-works.F1
  @works.open.25
  Scenario: A described work is not said to lack a search
    Given a work brought in from another tool
    When it is described
    Then no warning speaks of a search, its answers name no such row, and the list of works without one does not have it

  # canon: {"schema":1,"at":"2026-12-27T12:15:43Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-68-unsearched-works.F3
  @works.open.26
  Scenario: The spellings of one issue are one item
    Given a work on an issue, one recorded as `acme/shop#7` and one opened as `acme/shop#2382`
    When others open a work on the same issue as `acme/shop:issues#<number>` or by its issue or pull request address
    Then each is refused with `WORK_ANSWER_REQUIRED`, `works list` and `works search` find the work by any spelling, and `works list` shows `acme/shop:issues#<number>`

  # canon: {"schema":1,"at":"2026-12-27T12:15:43Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-68-unsearched-works.F3
  @works.open.27
  Scenario: A work of no repository keeps the address of an issue
    Given a server without code in its records repository
    When a work of no repository is opened, described and closed with the address of an issue
    Then its record keeps the address, a work on the same issue of the repository asks for an answer, and an item of a repository is still refused

  # canon: {"schema":1,"at":"2026-12-27T12:39:27Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-68-unsearched-works.F3
  @works.open.28
  Scenario: An issue of a held repository is taken without being looked up
    Given a server that holds a repository whose settings name no source `issues`
    When a work on an issue of it is opened, searched, listed, described and closed, by any spelling
    Then the number is taken as an item canon could not look at, the answer says so, and a milestone that names it has the work

  # canon: {"schema":1,"at":"2026-12-27T12:39:27Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:failure
  @flow:canon-0-68-unsearched-works.F3
  @works.open.29
  Scenario: What canon can look up is still refused when it is not there
    Given a repository with no source `issues`, and then one with it
    When a work is opened on `issues#abc`, on an issue of a repository canon does not see, and on a number the source does not have
    Then each is refused with `ITEM_NOT_FOUND`

  # canon: {"schema":1,"at":"2026-12-27T17:26:01Z","actor":{"agent_id":"works-planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-69-leftover-works.F3
  @works.open.30
  Scenario: A search record is added to an open work
    Given a fix opened without a search record, with code and tests
    When another agent says what was looked for with `works searched`, one row at a time, once with a key and again
    Then each row leaves the warning and `searchNotGiven`, `works get` shows the record, and the repeat records nothing new

  # canon: {"schema":1,"at":"2026-12-27T17:26:02Z","actor":{"agent_id":"works-planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-69-leftover-works.F3
  @works.open.31
  Scenario: A search record that is not whole, late or from one who may not write is refused
    Given an open work and a token that only reads
    When nothing, places without words, a row the work does not deliver, a withdrawn work or a read token is given to `works searched`
    Then each is refused and nothing is recorded
