Feature: brief contract
  # canon: {"schema":1,"at":"2026-12-23T04:24:23Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:24:23Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.01
  Scenario: A Materials edit, a rewrap and a new title keep the approval
    Given an approved brief
    When a link in Materials changes, a sentence is wrapped onto two lines with a doubled space, and the title is renamed
    Then canon status reports no stale approval and evidence add records the evidence

  # canon: {"schema":1,"at":"2026-12-23T04:24:24Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.02
  Scenario: A digest read before a Materials edit still records the relayed answer
    Given an approved brief and the digest canon briefs get --body showed
    When Materials is edited and a planner then relays a new answer with that digest
    Then the approval is accepted

  # canon: {"schema":1,"at":"2026-12-23T04:24:27Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.03
  Scenario: The same answer after a Materials edit writes nothing
    Given an approved brief whose Materials was edited since
    When canon briefs approve runs with the same approver and note
    Then it reports the brief unchanged, and neither the brief file nor the approval records change

  # canon: {"schema":1,"at":"2026-12-23T04:24:29Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.04
  Scenario: A changed touches list leaves the approval standing, and only a new approval records it
    Given a brief approved with touches: [deletion]
    When the list is changed to touches: []
    Then the approval still stands for evidence add
    And approving again with the same words is recorded as a new approval holding the empty list, beside the first one holding deletion

  # canon: {"schema":1,"at":"2026-12-23T04:24:30Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.05
  Scenario: A changed number keeps the approval and names the section
    Given a brief approved by a person
    When a number in Step detail is changed
    Then evidence add records the evidence, warns with BRIEF_APPROVAL_CARRIED naming Step detail, and the record names the code, the change and the section
    And canon status shows the brief as approved and names Step detail in both its text and JSON forms

  # canon: {"schema":1,"at":"2026-12-23T04:24:32Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.06
  Scenario: Reordered flow items void the approval and name User flow
    Given an approved brief with two flow items
    When the two items swap places
    Then evidence add and canon status report BRIEF_APPROVAL_STALE naming User flow

  # canon: {"schema":1,"at":"2026-12-23T04:24:34Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.07
  Scenario: A renamed section voids the approval and names both sections that changed
    Given an approved brief
    When the Out of scope heading is renamed
    Then evidence add and canon status report BRIEF_APPROVAL_STALE naming Questions and assumptions and Out of scope

  # canon: {"schema":1,"at":"2026-12-23T04:24:35Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.08
  Scenario: Ship is refused over a changed scope, naming the section
    Given a verifying subject whose brief a person approved
    When Out of scope is changed and the subject is moved to shipped
    Then the move exits 2 with BRIEF_APPROVAL_STALE naming Out of scope

  # canon: {"schema":1,"at":"2026-12-23T04:24:38Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.09
  Scenario: Reopen is refused over a changed brief, naming what changed
    Given a shipped subject with an approved brief
    When a sentence of the brief is changed and the subject is reopened
    Then the reopen exits 2 with BRIEF_APPROVAL_STALE naming the whole brief
    And the subject stays shipped

  # canon: {"schema":1,"at":"2026-12-23T04:24:39Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.10
  Scenario: A changed kind voids the approval and is named
    Given an approved feature brief
    When its frontmatter is changed to declare a chore
    Then canon status reports BRIEF_APPROVAL_STALE naming the kind, and its JSON marks the kind as changed with no changed section

  # canon: {"schema":1,"at":"2026-12-23T04:24:40Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.11
  Scenario: Restoring the approved text leaves no warning
    Given a brief a person approved, whose Step detail or Out of scope was changed
    When the approved text is put back
    Then canon status reports no stale approval and evidence add records the evidence without a warning

  # canon: {"schema":1,"at":"2026-12-23T04:24:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.12
  Scenario: A Source line added under Acceptance is contract text
    Given a brief approved by a person
    When a line starting Source: is added under Acceptance
    Then canon status shows the brief as approved with BRIEF_APPROVAL_CARRIED naming Acceptance

  # canon: {"schema":1,"at":"2026-12-23T04:24:43Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.13
  Scenario: An Approved line typed inside a section is contract text
    Given a brief approved by a person
    When a line starting Approved: is typed under Acceptance
    Then evidence add records the evidence and warns with BRIEF_APPROVAL_CARRIED naming Acceptance, and canon status names it too

  # canon: {"schema":1,"at":"2026-12-23T04:24:45Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.14
  Scenario: An outdated digest is refused, naming no section and writing nothing
    Given the digest of an approved brief, read before its Step detail was changed
    When a planner relays an answer with that digest
    Then canon briefs approve exits 2 with RELAY_DIGEST_STALE and names no section
    And the brief and the approval records are unchanged

  # canon: {"schema":1,"at":"2026-12-23T04:24:46Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.15
  Scenario: A section the repository requires is part of the contract and is named
    Given a repository that requires a Rollback section, and an approved brief holding one
    When the text of Rollback is changed
    Then evidence add records the evidence and warns with BRIEF_APPROVAL_CARRIED naming Rollback, and canon status names it too

  # canon: {"schema":1,"at":"2026-12-23T04:24:48Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.16
  Scenario: A section requirement added after the approval moves nothing
    Given an approved brief with a Notes section the repository does not require
    When canon.yaml then requires Notes
    Then the approval still stands for evidence add and canon status

  # canon: {"schema":1,"at":"2026-12-23T04:24:49Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.17
  Scenario: An unchanged brief approved by canon 0.61 stands without any history
    Given an approval recorded by canon 0.61 over the whole file, of a brief that no commit holds
    When canon status and evidence add run on the unchanged brief
    Then the approval stands

  # canon: {"schema":1,"at":"2026-12-23T04:24:50Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.18
  Scenario: A 0.61 approval stands through a Materials edit and is not rewritten
    Given a committed brief with an approval recorded by canon 0.61
    When Materials is edited
    Then the approval stands for evidence add and canon status
    And the approval records are unchanged

  # canon: {"schema":1,"at":"2026-12-23T04:24:52Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F4
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.19
  Scenario: A 0.61 approval holds past a contract edit, naming the section
    Given a committed brief with an approval recorded by canon 0.61
    When a number in Step detail is changed
    Then evidence add records the evidence and warns with BRIEF_APPROVAL_CARRIED naming Step detail, and canon status names it too

  # canon: {"schema":1,"at":"2026-12-23T04:24:53Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F4
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.20
  Scenario: A 0.61 approval of an uncommitted text holds, and the warning says what changed cannot be told
    Given an approval recorded by canon 0.61 of a brief that was never committed
    When Materials is edited and evidence add and canon status run
    Then evidence add records the evidence and warns that the reviewed text cannot be recovered
    And canon status lists the brief as approved with no changed section, telling the user to fetch the history

  # canon: {"schema":1,"at":"2026-12-23T04:24:55Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.21
  Scenario: A shallow clone names the fetch, and the approval stands after it
    Given a shallow clone without the commit holding the brief that canon 0.61 approved
    When canon status runs in the clone
    Then it says the clone is shallow and names git fetch --unshallow
    And after that fetch it reports no stale approval

  # canon: {"schema":1,"at":"2026-12-23T04:24:57Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.22
  Scenario: Repeating a standing 0.61 approval writes nothing
    Given a brief with a standing approval recorded by canon 0.61
    When canon briefs approve runs with the same approver and note
    Then it reports the brief unchanged, and neither the brief file nor the approval records change

  # canon: {"schema":1,"at":"2026-12-23T04:24:58Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.23
  Scenario: The briefs page approves a brief whose Materials changed since the page loaded
    Given the dashboard briefs page showing an unapproved brief
    When Materials is added to the brief file and the page then posts the approval
    Then the server accepts it

  # canon: {"schema":1,"at":"2026-12-23T04:24:59Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.24
  Scenario: An approved brief returns to the briefs page only when an edit is asked again
    Given a brief a person approved and the dashboard briefs page
    When its title is renamed, and then a number in Step detail is changed
    Then the page does not list it
    And after Out of scope is changed the page lists it as changed since approval

  # canon: {"schema":1,"at":"2026-12-23T04:25:01Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F3
  @brief.contract.25
  Scenario: An author record stands until the contract changes
    Given a brief recorded with canon briefs attribute
    When Materials is edited and attribute runs again, then Step detail is edited and attribute runs again
    Then the run after the Materials edit records nothing
    And the run after the Step detail edit writes a new author record

  # canon: {"schema":1,"at":"2026-12-23T04:25:03Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.26
  Scenario: briefs get reads approved after a one-line Materials edit
    Given an approved brief
    When one line of Materials is changed and canon briefs get runs
    Then the state is approved

  # canon: {"schema":1,"at":"2026-12-23T04:25:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.30
  Scenario: Materials and a rewrap keep the plan review and its digest
    Given a delegating repository and the digest of an attributed brief with an approving plan review
    When a Materials section is added and a sentence is rewrapped
    Then the digest is unchanged and the delegated approval goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:06Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.31
  Scenario: A deletion value dropped after the review still refuses delegation
    Given a delegation that excludes deletion, and a brief with touches: [deletion] whose plan review approved it
    When the value is removed, or the whole touches list is
    Then the delegated approval is refused with SCOPE_UNTOUCHED, and the refusal names deletion

  # canon: {"schema":1,"at":"2026-12-23T04:25:07Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.32
  Scenario: A later plan review never replaces the touches a person approved
    Given a brief with touches: [deletion] approved by a person, under a delegation that excludes deletion
    When the brief drops the value, its contract changes and a new plan review approves it
    Then the delegated approval is refused with SCOPE_UNTOUCHED

  # canon: {"schema":1,"at":"2026-12-23T04:25:09Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.33
  Scenario: Before any approval a new plan review accepts a dropped touches value
    Given a delegation that excludes deletion, and a reviewed brief whose deletion value was then dropped, so delegation refuses it
    When a new plan review approves the brief
    Then the delegated approval goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:09Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.34
  Scenario: A path dropped after the approval still requires its workflow
    Given a brief approved while it named a path that triggers a required workflow
    When the path is removed from the brief and canon gate check runs
    Then the workflow step is still a violation, and it names the dropped path

  # canon: {"schema":1,"at":"2026-12-23T04:25:10Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.35
  Scenario: A contract edit needs a new plan review, and the refusal names the section
    Given a brief with an approving plan review
    When Out of scope is changed and a delegated approval is asked
    Then it is refused with NO_REVIEW naming Out of scope and not Intent
    And once the reviewed text is restored the delegated approval goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:11Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.36
  Scenario: A plan review with an outdated digest is refused, naming no section
    Given a brief digest read before a contract edit
    When canon reviews brief is given that digest
    Then it exits 2 with RELAY_DIGEST_STALE, names no section and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:25:11Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @brief.contract.37
  Scenario: A contract edit stops a chore review counting until the text is restored
    Given a verifying subject whose chore has a change review
    When an invariant of the chore brief is changed and the subject is moved to shipped
    Then the move is refused naming Invariants
    And with the reviewed text restored the subject ships

  # canon: {"schema":1,"at":"2026-12-23T04:25:12Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.38
  Scenario: Materials added to a chore brief keep its review
    Given a verifying subject whose approved chore has a change review
    When a Materials section is added to the chore brief and the subject is moved to shipped
    Then the move succeeds

  # canon: {"schema":1,"at":"2026-12-23T04:25:13Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F3
  @brief.contract.39
  Scenario: A revise over a waive is followed by an approving round on the same digest
    Given a brief whose plan review said revise with a blocker over a waive, and the waive then removed
    When the digest is read again, the delegated approval is asked and canon status runs
    Then the digest is unchanged, the approval is refused with REVIEW_REVISE, and canon status names round 2 and closing the findings
    And after the finding is closed the next round approves on that digest and the delegated approval goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:13Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F3
  @brief.contract.40
  Scenario: A contract edit needs a new author record and refuses the old digest
    Given a brief with a revise in round 1 over a text edited only in Materials
    When a contract section is then changed and round 2 is recorded
    Then it is refused with UNATTRIBUTED, and with the old digest it is refused with RELAY_DIGEST_STALE
    And after canon briefs attribute the round is recorded

  # canon: {"schema":1,"at":"2026-12-23T04:25:13Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.41
  Scenario: An unchanged 0.61 plan review stands without history
    Given a plan review recorded by canon 0.61 and no commit holding the brief
    When a delegated approval is asked for the unchanged brief
    Then it goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.42
  Scenario: A 0.61 plan review of a Materials-edited brief stands on its committed text and touches
    Given two committed briefs reviewed by canon 0.61, one then listing deletion and one listing nothing, under a delegation that excludes deletion
    When both now list nothing and gained Materials, and a delegated approval is asked for each
    Then the first is refused with SCOPE_UNTOUCHED and the second goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.43
  Scenario: A shallow clone reports a 0.61 reviewed text as unrecoverable
    Given a shallow clone without the version of the brief that canon 0.61 reviewed
    When a delegated approval is asked there
    Then it is refused with NO_REVIEW and the message names git fetch --unshallow
    And with the full history the approval goes through

  # canon: {"schema":1,"at":"2026-12-23T04:25:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.44
  Scenario: A 0.61 chore review stands on its committed brief after a Materials edit
    Given a chore review recorded by canon 0.61 and Materials added to the chore brief since
    When the subject is moved to shipped while no commit holds the reviewed text
    Then the move is refused saying the text cannot be recovered
    And once a commit holds the reviewed text, the move with the Materials edit succeeds

  # canon: {"schema":1,"at":"2026-12-23T04:25:15Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-brief-contract-digest.F4
  @brief.contract.45
  Scenario: A round canon 0.61 recorded may be repeated for the same contract
    Given a round 1 plan review recorded by canon 0.61 over the whole file
    When another reviewer records round 1 of the unchanged contract
    Then it is recorded

  # canon: {"schema":1,"at":"2026-12-23T04:25:15Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @brief.contract.46
  Scenario: A delegated digest read before a Materials edit still approves
    Given a reviewed brief and its digest
    When Materials is added and canon briefs approve --delegated --digest is given that digest
    Then the brief is approved

  # canon: {"schema":1,"at":"2026-12-23T15:55:00Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.47
  Scenario: An approval is asked again when git cannot read the history that holds the approved text
    Given a committed brief with an approval recorded by canon 0.61, and a git whose search of the history fails
    When Step detail is changed and evidence add runs
    Then it exits 2 with BRIEF_APPROVAL_STALE

  # canon: {"schema":1,"at":"2026-12-23T15:55:01Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.48
  Scenario: A new approval covers the edited text
    Given an approved brief whose Step detail was changed
    When canon briefs approve runs again with the same answer
    Then a new approval is recorded, and evidence add and canon status say nothing about a change

  # canon: {"schema":1,"at":"2026-12-23T15:55:02Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.49
  Scenario: An answer an agent recorded for a person is that person's own
    Given a brief approved with a relayed answer
    When User flow is changed and evidence add runs
    Then it exits 2 with BRIEF_APPROVAL_STALE naming User flow

  # canon: {"schema":1,"at":"2026-12-23T15:55:03Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.50
  Scenario: A corrected step stops nothing, from the evidence to the ship and the reopen
    Given a verifying subject whose brief a person approved, with Step detail changed since
    When evidence is added for its scenarios, canon gate check and canon status run, and the subject is shipped and reopened
    Then each command succeeds and warns with BRIEF_APPROVAL_CARRIED naming Step detail, and canon status has no step for a person
    And the records of the ship and the reopen name the code, the change and the section
    And with the approved text put back the next ship warns and records nothing

  # canon: {"schema":1,"at":"2026-12-23T15:55:04Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.51
  Scenario: A delegated approval holds past an edited flow
    Given a brief approved under a delegation
    When User flow is changed and evidence add and canon briefs get run
    Then the evidence is recorded with BRIEF_APPROVAL_CARRIED naming User flow
    And canon briefs get reads approved, names User flow and has no approve step

  # canon: {"schema":1,"at":"2026-12-23T15:55:05Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.52
  Scenario: A risk marked after a delegated approval that kept it for a person is a person's to answer
    Given a brief approved under a delegation that keeps deletions for a person
    When touches is changed to list deletion, and the policy is then changed so that its delegation takes deletions
    Then evidence add exits 2 with BRIEF_APPROVAL_STALE naming the deletion before and after the policy change, and a second delegated approval is refused with SCOPE_UNTOUCHED
    And taking the mark back lets the evidence through, marking it again refuses it again, and a person's approval lets it through

  # canon: {"schema":1,"at":"2026-12-23T15:55:06Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.53
  Scenario: A delegated approval does not replace the scope a person agreed to
    Given a brief a person approved, then corrected in Step detail and approved again under a delegation
    When Step detail is changed, or Out of scope is
    Then the brief reads approved after the first and changed since its approval after the second

  # canon: {"schema":1,"at":"2026-12-23T16:27:00Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-approval-carries.F2
  @brief.contract.55
  Scenario: A delegated approval is refused once the scope a person agreed to has changed
    Given a brief a person approved, its User flow edited since, and a clean plan review of the edited text
    When canon briefs approve --delegated runs
    Then it exits 2 with DELEGATION_REQUIRED and SCOPE_UNTOUCHED naming User flow, nothing is written and the brief still reads as changed since its approval
    And the person's own approval of the edited text is taken

  # canon: {"schema":1,"at":"2026-12-23T15:55:07Z","actor":{"agent_id":"canon-owner-per-soo"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-62-2-approval-carries.F1
  @brief.contract.54
  Scenario: A brief its delegation no longer takes keeps the approval, and the warning says so
    Given a brief approved under a delegation for features only
    When the brief is changed to a chore and evidence add runs
    Then the evidence is recorded and the warning says the brief is now outside its delegation

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-review-leftovers.F5
  @brief.contract.56
  Scenario: A replace ref or a graft added or removed searches the history again
    Given a clone that keeps the list of old brief texts
    When a replace ref or a graft is added or removed and canon status runs
    Then the history is searched again and the answer is the one of a fresh search

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-review-leftovers.F5
  @brief.contract.57
  Scenario: With replace refs and grafts unchanged no search runs
    Given a clone that keeps the list of old brief texts and whose replace refs and grafts did not change
    When canon status runs again
    Then no search of the history runs and the refs are read once

  # canon: {"schema":1,"at":"2026-12-23T17:12:42Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-3-reviewed-briefs.F2
  @brief.contract.58
  Scenario: No approving review is recorded over a code name
    Given an unapproved draft that names code, and one that waives the code-citation rule
    When a reviewer records an approving plan review of each
    Then both are refused and nothing is written, and a review that asks for changes is recorded

  # canon: {"schema":1,"at":"2026-12-23T17:12:49Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-3-reviewed-briefs.F3
  @brief.contract.59
  Scenario: A reviewed brief that names code is approved with a warning
    Given a brief that names code and has a standing approving review by a reviewer who wrote no version of it
    When a person, a relayed answer and a delegation each approve it
    Then each approval is recorded with a warning that names the lines, and the brief's text is not changed

  # canon: {"schema":1,"at":"2026-12-23T17:12:55Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-3-reviewed-briefs.F3
  @brief.contract.60
  Scenario: Without a standing approving review the names block
    Given briefs that name code with no plan review, with a newer review that asks for changes, with a contract edit since the review, and with another blocker
    When a person approves each
    Then each is refused and nothing is written, and the other blocker alone is named where the review stands

  # canon: {"schema":1,"at":"2026-12-23T17:13:00Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-3-reviewed-briefs.F3
  @brief.contract.61
  Scenario: A reviewed text that cannot be recovered blocks
    Given a brief that names code, reviewed by canon 0.61 and never committed, then edited outside its contract
    When a person approves it
    Then it is refused over the code name

  # canon: {"schema":1,"at":"2026-12-23T17:13:05Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-3-reviewed-briefs.F3
  @brief.contract.62
  Scenario: A review by an author of the brief lets nothing by
    Given a brief that names code whose approving review is by a reviewer recorded as one of its authors
    When a person approves it
    Then it is refused over the code name

  # canon: {"schema":1,"at":"2026-12-23T17:13:10Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-3-reviewed-briefs.F3
  @brief.contract.63
  Scenario: A name in a section required only since the review blocks
    Given a reviewed brief with a code name under a heading canon.yaml did not require at the review
    When canon.yaml requires that section and a person approves the brief
    Then it is refused over the code name

  # canon: {"schema":1,"at":"2026-12-23T17:13:15Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-3-reviewed-briefs.F1
  @brief.contract.64
  Scenario: A draft that names code or waives the rule blocks as before
    Given an unapproved draft that names code and waives the code-citation rule
    When canon briefs check runs
    Then it exits 1 with the code citation and the invalid waiver as blockers

  # canon: {"schema":1,"at":"2026-12-23T17:35:17Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-63-1-open-blockers.F1
  @brief.contract.67
  Scenario: A deferred blocker holds the delegated approval
    Given a delegated approval asks for a plan review, and a blocker of round 1 is open on a text of the contract that round 2 has since approved anew, and the blocker was deferred
    When the orchestrator approves by delegation
    Then it is refused with OPEN_BLOCKER naming the blocker

  # canon: {"schema":1,"at":"2026-12-23T17:35:21Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-63-1-open-blockers.F1
  @brief.contract.68
  Scenario: A blocker about the code does not hold the brief
    Given a blocker about the code of the change is open and a plan review approved the brief
    When the orchestrator approves by delegation
    Then the approval is recorded

  # canon: {"schema":1,"at":"2026-12-23T17:35:26Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-63-1-open-blockers.F1
  @brief.contract.69
  Scenario: Under the approver's own reading an old blocker warns and the approval is given
    Given the delegation asks for the approver's own reading, and a blocker of an older text is open
    When the orchestrator approves with its own words
    Then the approval is recorded and warns, naming the blocker

  # canon: {"schema":1,"at":"2026-12-23T17:35:31Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-63-1-open-blockers.F2
  @brief.contract.71
  Scenario: One of two blockers closed leaves the other holding
    Given two blockers of an older text are open and a reviewer rejected the first
    When the orchestrator approves by delegation
    Then it is refused with OPEN_BLOCKER naming the second alone

  # canon: {"schema":1,"at":"2026-12-23T17:35:42Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-63-1-open-blockers.F1
  @brief.contract.65
  Scenario: A blocker of a review that read an older text holds the delegated approval
    Given a delegated approval asks for a plan review, and a blocker of round 1 is open on a text of the contract that round 2 has since approved anew
    When the orchestrator approves by delegation
    Then it is refused with OPEN_BLOCKER naming the blocker, and briefs get says the delegation is not ready

  # canon: {"schema":1,"at":"2026-12-23T17:35:47Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-63-1-open-blockers.F1
  @brief.contract.66
  Scenario: An old blocker does not hold a person's approval
    Given a delegated approval asks for a plan review, and a blocker of round 1 is open on a text of the contract that round 2 has since approved anew
    When a person reads the brief and approves it
    Then briefs get offers the approval and it is recorded

  # canon: {"schema":1,"at":"2026-12-23T17:35:51Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-63-1-open-blockers.F2
  @brief.contract.70
  Scenario: Closing the blocker clears the approval with no further review
    Given a delegated approval asks for a plan review, and a blocker of round 1 is open on a text of the contract that round 2 has since approved anew, and the author closed the blocker as fixed
    When the orchestrator approves by delegation
    Then the approval is recorded with no further review

  # canon: {"schema":1,"at":"2026-12-23T17:35:55Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-63-1-open-blockers.F1
  @brief.contract.72
  Scenario: A blocker of an archived plan review holds
    Given a delegated approval asks for a plan review, and a blocker of round 1 is open on a text of the contract that round 2 has since approved anew, and the review of round 1 was moved to the archive
    When the orchestrator approves by delegation
    Then it is refused with OPEN_BLOCKER naming the blocker
