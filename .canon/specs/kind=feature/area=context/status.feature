Feature: context status
  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.status.01
  Scenario: Status counts each subject's scenarios, evidence, reviews, blockers and missing cases through the gate's own joins
    Given a building subject owning scenarios on two surfaces, with evidence on some, one divergent verdict, a review by another actor on one, a self-review on another, and an open blocker on its adopted change
    When status is run
    Then the subject is listed under its status with its counted scenarios, evidenced, divergent and reviewed counts and its open blockers
    And a self-review does not count when the review rule wants a distinct actor
    And the surface with no failure case is named as a missing required case
    And the header names the canon version and the effective coverage, case and review settings

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.status.02
  Scenario: Status ends with the next commands, one per gap, chosen by fixed rules
    Given a verifying subject with a surface lacking a failure case, an unevidenced scenario, an open blocker and an evidenced but unreviewed scenario, and a building subject owning no scenario
    When status is run
    Then the next list names, in order, a new failure scenario with the next free number, an evidence attestation for the unevidenced scenario, the finding close for the blocker, a review by another actor, and a new scenario for the empty subject
    And each command carries a one-line reason

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.status.03
  Scenario: Status suggests shipping only a subject the ship gate accepts
    Given a verifying subject whose every scenario is evidenced and independently reviewed, with a failure case on its surface and its change's brief approved
    When status is run
    Then the only next command is moving that subject to shipped
    And running that command passes the ship and review gates
    And afterwards status lists the subject as shipped with nothing next

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.04
  Scenario: Status lists the scenarios no subject owns
    Given scenarios that carry no subject tag beside one that does
    When status is run
    Then the untagged scenarios are listed as unowned
    And the next list ends with canon status naming the first untagged scenario, never an inventory sync

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.status.05
  Scenario: Status warns when no policy makes the gate enforce coverage
    Given a repository with subjects and scenarios but no policy file
    When status is run
    Then it exits zero, reports the policy absent and warns that the gate requires no evidence, failure cases or review
    And with a policy file that has no coverage section it warns that the section is missing instead

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.07
  Scenario: Status is a read that exits zero and writes nothing
    Given a repository with an unevidenced scenario and an open blocker
    When status is run in both the human and the JSON form
    Then each run exits zero
    And no file in the repository is created or changed, including the access audit log

  # canon: {"schema":1,"at":"2026-10-10T15:35:47Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.08
  Scenario: Status caps the next list at five and counts the rest
    Given seven building subjects that each own no scenario and one unowned scenario
    When status is run
    Then exactly five next commands are listed
    And the three further commands are counted, not listed

  # canon: {"schema":1,"at":"2026-10-10T15:35:48Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.09
  Scenario: Status on subjects with no scenario records points at the inventory sync
    Given subjects and a .feature corpus with scenarios that its own refresh cannot index, so the ledger holds no scenario records
    When status is run
    Then its only next command is the inventory sync, not one empty-subject step per subject

  # canon: {"schema":1,"at":"2026-10-10T15:59:34Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.status.11
  Scenario: An unusable coverage policy is a blocking gap that withholds every move-on suggestion
    Given a policy whose coverage section is unusable
    And a verifying subject whose every scenario is evidenced
    When status is run
    Then it warns that the coverage section is unusable
    And the first next command is the gate check, with the reason naming the section to fix
    And no subject is suggested to move to its next status

  # canon: {"schema":1,"at":"2026-10-10T15:59:34Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.12
  Scenario: With several spec roots a suggested scenario command names its root
    Given a manifest that configures two spec roots
    And a subject owning a scenario under one root with no failure case, and a subject owning no scenario
    When status is run
    Then the suggested failure scenario names its owning root with the project flag, and running it as printed succeeds
    And the empty subject's suggestion carries a root placeholder and its reason lists the configured roots
    And with a single spec root no project flag is suggested

  # canon: {"schema":1,"at":"2026-10-10T15:59:34Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.13
  Scenario: The header prints the policy settings as resolved, not as defaults
    Given a policy that narrows the coverage scope, excludes a lane, requires no case and has no review rule
    When status is run
    Then the header prints each setting as resolved, with no case required and the review rule absent

  # canon: {"schema":1,"at":"2026-10-10T18:06:29Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.14
  Scenario: Every status write suggestion names the unit and its session
    Given a subject with an unevidenced scenario, an open blocker finding and a due review
    When status is run
    Then every suggested command parses as printed
    And every write suggestion carries `--actor <unit>` and `--session <session>` wherever its command takes them

  # canon: {"schema":1,"at":"2026-10-10T18:33:15Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.15
  Scenario: With no feature scenarios at all, status says to write them rather than sync
    Given a subject and no .feature file holding any scenario
    When status is run
    Then the next list names canon features create, then a scenario new step with --subject for the subject
    And it never suggests canon inventory sync, which would index nothing

  # canon: {"schema":1,"at":"2026-10-10T19:28:02Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.status.40
  Scenario: Status warns that the policy in force is not the approved one
    Given a repository whose policy has no approval record, or whose policy changed after it was approved
    When canon status runs
    Then it warns that the policy is not approved, or changed since approval, and names `canon policy approve`
    And the warning appears in the --json warnings too
    And status still exits 0

  # canon: {"schema":1,"at":"2026-10-11T14:44:45Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:context-capability
  @case:happy
  @context.status.60
  Scenario: Status reads a subject's brief approvals from the canon brief.md of each change it answers for
    Given a building subject adopting a never-approved untagged change and a newer change whose brief.md has a line starting "Approved:" with the human's words
    And a shipped subject with an approved brief and a specced subject
    When canon status runs
    Then the building and shipped subjects each show their briefs as approved, one entry per change it answers for, naming the change, its brief.md and the recorded words, in --json
    And the specced subject carries no briefs field
    And the never-approved change is in pendingDrafts, and the only human step is the building subject's

  # canon: {"schema":1,"at":"2026-10-11T14:44:50Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:context-capability
  @case:failure
  @context.status.61
  Scenario: An unapproved brief is the only human step and withholds the move-on
    Given a verifying subject whose scenarios are all evidenced and reviewed, and whose newest change's brief.md has no "Approved:" line
    And a building subject that adopts no change
    When canon status runs
    Then the verifying subject gets one step whose actor is human and no other step: nothing is built or attested for the subject until the human answers
    And its reason names the brief.md that has no "Approved:" line and the canon briefs approve command with --approver
    And the human step is the verifying subject's only step, so it is not suggested to move on
    And the subject with no change has no brief to answer, so it gets no human step and its next step is the agent's
    And the briefs field reads unapproved for both, enforced for the verifying subject's and not enforced, with no brief file, for the subject with no change

  # canon: {"schema":1,"at":"2026-10-11T14:44:50Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:context-capability
  @case:edge
  @context.status.62
  Scenario: With the brief approved and the guard passing, shipping is the agent's own step
    Given a verifying subject whose scenarios are all evidenced and reviewed, and whose change's brief.md carries an "Approved:" line
    When canon status runs
    Then the only step is the agent's canon subjects move <id> --to shipped command
    And following it succeeds, after which status lists nothing next

  # canon: {"schema":1,"at":"2026-10-11T14:44:50Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:context-capability
  @case:failure
  @context.status.63
  Scenario: An approval that is only mentioned, commented out or quoted in code does not approve the brief
    Given building subjects whose change's brief.md holds an empty "Approved:" line, "Approved:" mid-line, an "Approved:" line in a one-line or multi-line HTML comment, or one inside a backtick, tilde, nested or unclosed code fence
    And control subjects whose "Approved:" line follows a comment or fence that has closed
    When canon status runs
    Then each of the first reads as not approved and gets exactly one human step, naming its brief.md
    And each control reads as approved

  # canon: {"schema":1,"at":"2026-10-11T14:44:50Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:context-capability
  @case:edge
  @context.status.64
  Scenario: An external change is answered in a canon brief that points at it
    Given canon.yaml configures a superpowers source
    And a building subject's change has no canon brief
    And a shipped subject's external change has a canon brief.md holding a "Source:" line that points at the plan doc and the "Approved:" line
    When canon status runs
    Then the building subject's change has no brief to answer: it is not enforced and no human step is asked for it
    And the shipped subject's brief reads as approved from its canon brief.md, naming its source
    And no external plan doc is edited
    And with plans.sources empty the shipped subject's canon brief still approves

  # canon: {"schema":1,"at":"2026-10-11T15:16:45Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:context-capability
  @case:failure
  @context.status.65
  Scenario: An older change's approval does not cover a newer change a scenario tags, and an untagged never-approved one is a pending draft
    Given a ship-ready verifying subject whose older change is approved and whose newer adopted change's brief.md has no "Approved:" line and no tagged scenario
    And a building subject whose older change is approved and whose newer change has no brief
    When canon status runs
    Then the verifying subject's briefs list holds only the older change, approved, and the newer change is in pendingDrafts
    And the verifying subject gets the human step naming the newer change's brief.md, lists that change in pendingDrafts, and is still suggested to ship for its approved scope
    And the building subject's newer change, having no brief to answer, is a pending draft too and it gets no human step

  # canon: {"schema":1,"at":"2026-10-11T14:43:36Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.80
  Scenario: Status names the policy level from its level line, else from its sections, else custom
    Given policies whose level line names a level, whose level line is missing or names no known level, and whose sections match no level
    When status is run on each
    Then the level is the level line's level when it names a known one, even if the sections differ
    And without a usable level line it is the level the spec_coverage section matches exactly
    And a section with any other setting, such as a scope, an audit or a non-default review, is custom
    And --json carries the same level under policy.level, null when there is no policy

  # canon: {"schema":1,"at":"2026-10-12T03:41:10Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.status.66
  Scenario: A proposed subject whose brief is unapproved shows the brief and asks only the human
    Given a proposed subject owning no scenario, whose newest adopted change has a brief.md with no "Approved:" line, in a repo whose .feature files hold no scenario
    When canon status runs
    Then the subject shows its brief as not approved, naming that brief.md, in --json
    And its only next step is the human's
    And no step starts the work: neither canon features create nor canon scenarios create is suggested
    And once the brief.md carries an "Approved:" line the brief reads as approved and the feature and scenario steps come back

  # canon: {"schema":1,"at":"2026-10-12T03:41:10Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.67
  Scenario: A proposed subject with no brief to answer keeps its steps, and showing a brief adds no transition check
    Given a proposed subject that adopts no change, and a proposed subject whose newest adopted change has no brief
    When canon status runs
    Then neither carries a brief field or a brief line, and neither gets a human step
    And each still gets its canon scenarios create step, after one canon features create step
    And a proposed subject whose brief is unapproved still moves to specced, with no brief line in its output: status reads that brief, the move to specced does not

  # canon: {"schema":1,"at":"2026-10-12T03:41:10Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.status.68
  Scenario: No status step names a sync, a format run or a plans import for a corpus the gate can read
    Given a building subject owning no scenario beside one that owns scenarios, and a scenario with no subject tag
    When canon status runs
    Then the empty subject gets a step for it
    And the untagged scenario's step is canon status
    And no step names canon inventory sync, canon format or canon ingest-plans

  # canon: {"schema":1,"at":"2026-10-12T03:41:11Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.status.69
  Scenario: The evidence step names gate promote only when writes stay staged
    Given a building subject with an unevidenced scenario
    When canon status runs in a repo whose canon.yaml says write promote auto
    Then the evidence step's reason does not name canon gate promote
    And in a repo with write promote manual, or with no write section, the same reason names canon gate promote

  # canon: {"schema":1,"at":"2026-10-12T18:00:06Z","actor":{"agent_id":"018-n2-impl"}}
  @subject:context-capability
  @case:failure
  @context.status.70
  Scenario: A shipped subject whose gate went red is flagged and its step is the reopen
    Given a shipped subject that gained an unattested, unreviewed scenario and an open blocker on its change after it shipped
    When canon status runs
    Then the subject is flagged red, naming the uncovered scenario, the unreviewed scenario and the open blocker
    And its only step is canon subjects move with --to verifying and a reason
    And once the reopen is followed the flag and the reopen step are gone

  # canon: {"schema":1,"at":"2026-10-21T16:24:33Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:context-capability
  @case:happy
  @context.status.81
  Scenario: A clean brief with advisories left gets the planner's polish step before the human stop
    Given a subject whose unapproved brief has no blockers and advisories left
    When canon status runs or a write returns meta.next
    Then the planner's polish step comes first, naming canon skills get brief-polish, the rule id of the advisory and canon briefs check for the change
    And the human stop stays after it in the list, and while blockers remain only the canon briefs check step is given

  # canon: {"schema":1,"at":"2026-10-21T16:24:53Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:context-capability
  @case:happy
  @context.status.82
  Scenario: A pending draft with advisories left gets the polish step before its report step
    Given a subject with an approved change and a pending draft whose brief has no blockers and advisories left
    When canon status runs
    Then the first step for the draft is the planner's polish step naming canon skills get brief-polish and the rule id, then canon briefs check for it
    And the human report step follows it, and the subject's own steps are not held back

  # canon: {"schema":1,"at":"2026-10-21T16:25:01Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:context-capability
  @case:edge
  @context.status.83
  Scenario: A brief with no advisories keeps the human stop alone, and approval ignores advisories
    Given a brief with no blockers and no advisories, and another with advisories whose subject has a brief approval
    When canon status runs and canon briefs approve runs on the brief that has advisories
    Then the clean brief's only step is the human stop, with no polish step
    And the approval is recorded: advisories never refuse it

  # canon: {"schema":1,"at":"2026-10-26T18:13:21Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-2026-10-26"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-30-record-links.F4
  @context.status.84
  Scenario: Status counts references to missing sources per kind and gives the same JSON on every checkout of one commit
    Given a repo with findings, evidence and a subject that point at changes, a review, a task and a scenario that no committed source has
    When canon status --json is run in the working tree and in a fresh clone of the same commit
    Then both print the same `danglingReferences` with its count per kind of reference: `finding.change_id`, `finding.review_id`, `evidence.task_id`, `evidence.scenario_id` and `subject.change_ids`
    And the human status prints the total on one line

  # canon: {"schema":1,"at":"2026-10-26T18:13:22Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-2026-10-26"}}
  @subject:context-capability
  @case:edge
  @flow:canon-0-30-record-links.F4
  @context.status.85
  Scenario: A gitignored derived record is not a source, legacy review pins are not checked and gate check is unchanged
    Given a finding whose change has only a gitignored derived change record, and a review written before 0.23 that pins old evidence record names
    When canon status, canon query and canon gate check are run
    Then the finding's change counts as dangling and the old pin is not checked
    And canon gate check prints and exits the same whether or not the reference dangles

  # canon: {"schema":1,"at":"2026-10-27T10:24:24Z","actor":{"agent_id":"impl-031-loop","role":"implementer","session_id":"loop-2026-10-27"}}
  @subject:context-capability
  @case:happy
  @flow:canon-0-31-loop.F3
  @context.status.86
  Scenario: Status lists one brief per governing change with its state and reason and only drafts as pending drafts
    Given a subject adopting a tagged unapproved change, an approved change no scenario tags, an unapproved chore and a never-approved feature change no scenario tags
    When canon status --json runs
    Then the subject lists a brief for each of the first three with its brief path, its status approved or unapproved, its reason tagged, approved or chore, and a findings object
    And pendingDrafts holds only the never-approved feature change, flow holds the steps of the tagged change, and statusVersion is 4

  # canon: {"schema":1,"at":"2026-10-27T12:05:02Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:context-capability
  @case:happy
  @flow:canon-0-31-brief-format.F4
  @context.status.87
  Scenario: status, gate check, context and brief show warn about an old-format brief and lead with canon migrate
    Given a repo with a 0.30 brief
    When canon status, canon gate check, canon context and canon briefs get run
    Then each warns without a config error and puts canon migrate first among the next steps, and still reports as before

  # canon: {"schema":1,"at":"2026-12-02T17:16:12Z","actor":{"agent_id":"impl-048"}}
  @subject:context-capability
  @case:happy
  @flow:canon-0-48-batch-evidence-stale-brief.F5
  @context.status.88
  Scenario: Status says how many scenarios a brief holds
    Given a building subject whose unapproved brief two of its scenarios answer to
    When canon status --json runs
    Then the brief's entry in briefs[] has heldScenarios equal to the length of the batch's briefSkipped, and the human form names canon briefs approve and the count
    And an approved brief has no heldScenarios, an approved brief in the 0.30 format that holds scenarios has it, and statusVersion is 4

  # canon: {"schema":1,"at":"2026-12-27T02:20:01Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F4
  @context.status.89
  Scenario: The pending workflow step is the next step until the move to shipped would be made
    Given a verifying subject with nothing left but one step of its workflow
    When canon status runs, the step is recorded done, and canon status runs again
    Then the first names canon workflows done of that step and no command that ships
    And the second names the move to shipped, which is made

  # canon: {"schema":1,"at":"2026-12-27T02:20:02Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F4
  @context.status.90
  Scenario: A step that waits for its verification is named as canon workflows verify, after a write too
    Given a verifying subject whose one open step is done and not verified
    When a write of its change ends and canon status runs
    Then each names canon workflows verify of that step with the role that verifies it, and no command that ships

  # canon: {"schema":1,"at":"2026-12-27T02:20:03Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F4
  @context.status.91
  Scenario: A workflow definition that does not read withholds the move and says why
    Given a verifying subject with nothing left but steps of a workflow whose definition does not read
    When canon status runs
    Then no next step moves the subject to shipped, and the step names the file that does not read

  # canon: {"schema":1,"at":"2026-12-27T02:20:04Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F4
  @context.status.92
  Scenario: Several reasons against the move are the first one and a count, and advisory mode names a move it lets past
    Given a verifying subject with two workflow steps pending
    When canon status runs, then advisory mode is switched on and it runs again
    Then the first names the step to take now and counts the other
    And the second names the move to shipped, which is made

  # canon: {"schema":1,"at":"2026-12-27T02:20:05Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F4
  @context.status.93
  Scenario: An open blocker is shown to the role that fixes it, not to the reviewer
    Given a subject with an open blocker of a brief review and one of a code review
    When canon status runs as the planner, as the implementer and as the reviewer
    Then the planner is shown the close of the first, and the implementer the close of the second
    And the reviewer is shown neither, and the two are counted for the roles that fix them

  # canon: {"schema":1,"at":"2026-12-27T02:40:31Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F4
  @context.status.94
  Scenario: An approval of the policy that cannot be read is named with what to do about its cause
    Given a verifying subject with a workflow step left and a policy approval file this user may not read
    When canon status runs
    Then the step asks for read permission on that file, not for a new approval, and no step moves the subject to shipped
