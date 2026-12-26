Feature: remote any-worktree
  # canon: {"schema":1,"at":"2026-12-23T05:50:15Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T05:50:15Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-remote-any-worktree.F1
  @flow:canon-0-62-remote-any-worktree.F2
  @remote.any-worktree.01
  Scenario: Implement in one worktree, review in another, approve in a third, and the gate passes
    Given a remote-mode repository with worktree A on feature, B detached at its commit and C on a branch without it
    When a feature and then a chore are recorded in A, reviewed in B and approved in C, and the subject is shipped from A
    Then each review and approval names the records branch feature and the gate in A passes
    And no worktree has a new product commit or a changed product file

  # canon: {"schema":1,"at":"2026-12-23T05:50:16Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F1
  @remote.any-worktree.02
  Scenario: With two fitting branches both are listed and nothing is recorded
    Given two branches at the same code and a worktree detached there
    When evidence is added without a branch name
    Then it is refused with REMOTE_BRANCH_REQUIRED listing both, with a next step for each, and nothing is recorded
    And an unknown --branch is refused, and naming one of the two records there

  # canon: {"schema":1,"at":"2026-12-23T05:50:16Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F1
  @remote.any-worktree.03
  Scenario: A review of code the named branch does not have is refused
    Given a worktree on other code than the branch feature
    When it records a scenario review with --branch feature
    Then it is refused with REMOTE_BRANCH_DENIED naming the commit to check out, and nothing is recorded
    And with --rev naming that commit the review is recorded on feature

  # canon: {"schema":1,"at":"2026-12-23T05:50:16Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F1
  @remote.any-worktree.04
  Scenario: A new change needs a checked-out or a named branch
    Given a detached worktree
    When canon changes create runs without and then with --branch feature
    Then it is first refused with REMOTE_BRANCH_REQUIRED, then recorded on feature
    And in a local-mode repository --branch is refused with REMOTE_MODE_REQUIRED

  # canon: {"schema":1,"at":"2026-12-23T05:50:17Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F1
  @remote.any-worktree.05
  Scenario: Recording for another branch keeps the worktree's own records and hand edits
    Given a worktree with records of its own branch and a hand-edited spec
    When it approves a brief of the branch feature
    Then the approval lands on feature
    And the worktree's records and its edit are as before, and the edit was not sent

  # canon: {"schema":1,"at":"2026-12-23T05:50:17Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-remote-any-worktree.F2
  @remote.any-worktree.06
  Scenario: A review is seen at once, and other worktrees are told which branches hold unmerged records
    Given a change with evidence on feature
    When a detached worktree records a review and canon status runs in other worktrees
    Then the worktree on feature shows the review at once
    And a worktree on another branch names feature and its change, and shows the records with --branch feature

  # canon: {"schema":1,"at":"2026-12-23T05:50:18Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F2
  @flow:canon-0-62-remote-any-worktree.F4
  @remote.any-worktree.07
  Scenario: With the server down, deciding commands refuse and status warns
    Given the server stopped
    When a review is recorded, and the gate check, a ship, an approval, a step preview and canon briefs get run
    Then each is refused with REMOTE_UNAVAILABLE, the last five pointing to canon remote check
    And canon status answers with a REMOTE_STALE warning
    And once the server is back it holds no review

  # canon: {"schema":1,"at":"2026-12-23T05:50:18Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F2
  @remote.any-worktree.08
  Scenario: A step repeated after a lost answer adds no second event
    Given a step whose push reaches the server while the connection drops before the answer
    When the command reports, and is run again
    Then it is first REMOTE_PUSH_INCOMPLETE with reason UNCONFIRMED, never ok
    And the rerun succeeds and the server holds the step once

  # canon: {"schema":1,"at":"2026-12-23T05:50:18Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.09
  Scenario: Two steps of one change at the same moment are both kept under their own numbers
    Given two callers of one server completing different steps of one change
    When both writes reach the server at the same moment
    Then both succeed, numbered 1 and 2
    And the repository holds one record of each step under its number

  # canon: {"schema":1,"at":"2026-12-23T05:50:19Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.10
  Scenario: Writes on two changes are sent again without being judged again
    Given two sessions writing steps of two different changes at the same moment
    When one push is rejected
    Then the same files are sent again
    And both steps are on the server

  # canon: {"schema":1,"at":"2026-12-23T05:50:19Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.11
  Scenario: An approval that arrives after its change was dropped is refused
    Given an edited brief due for a new approval
    When the change is dropped by another session while the approval is on its way
    Then the approval is refused
    And the drop is the last record on the server and the worktree's records hold nothing of the approval

  # canon: {"schema":1,"at":"2026-12-23T05:50:20Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.12
  Scenario: After eight rejected pushes nothing is recorded
    Given a branch that moves before every push
    When a step is completed
    Then it is tried eight times and refused with REMOTE_PUSH_INCOMPLETE reason RETRIES_EXHAUSTED
    And neither the server nor the worktree's records hold the step

  # canon: {"schema":1,"at":"2026-12-23T05:50:20Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.13
  Scenario: A batch is judged again as a whole
    Given a batch of two steps and another session's step of the same change arriving first
    When the batch is written, after a preview of one step
    Then the preview wrote nothing
    And the batch is one commit after the step that arrived, its steps numbered 2 and 3

  # canon: {"schema":1,"at":"2026-12-23T05:50:20Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.14
  Scenario: Two approvals at the same moment leave one line of history
    Given two callers passing on two approvals of one brief
    When both writes reach the server at the same moment
    Then both approvals are recorded, one naming the other as the one it replaces

  # canon: {"schema":1,"at":"2026-12-23T05:50:21Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.15
  Scenario: Publish never overwrites someone else's newer change
    Given a hand-edited brief and another writer's newer change to it on the server
    When canon remote publish runs, with the change arriving before its push or already there
    Then it is refused with REMOTE_DRAFT_CONFLICT naming the file
    And the server keeps their change and the worktree keeps the edit

  # canon: {"schema":1,"at":"2026-12-23T05:50:21Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F4
  @remote.any-worktree.16
  Scenario: The gate refuses a detached commit no branch carries
    Given a detached worktree
    When the gate runs at a commit only feature carries, then at a new commit no branch carries, then at main
    Then it is first judged by feature's records, then refused with REMOTE_BRANCH_REQUIRED
    And at main it is judged by main's records

  # canon: {"schema":1,"at":"2026-12-23T05:50:22Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F4
  @remote.any-worktree.17
  Scenario: The commit hook only warns when it finds no branch during a rebase
    Given the commit hook in blocking mode on a detached commit no branch carries
    When it runs outside and then during a rebase
    Then outside it stops the commit
    And during the rebase it passes and shows REMOTE_BRANCH_REQUIRED

  # canon: {"schema":1,"at":"2026-12-23T05:50:22Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F1
  @remote.any-worktree.18
  Scenario: An approval from a worktree without the code binds the branch's newest commit
    Given a chore on feature and a worktree without feature's commit
    When the chore is approved there
    Then the approval names feature's code, not the worktree's

  # canon: {"schema":1,"at":"2026-12-23T05:50:23Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F5
  @remote.any-worktree.19
  Scenario: A records branch takes appends and refuses a forced push and a deletion
    Given a repository whose records branches are protected
    When a writer makes and extends new records branches, then a writer, an owner and the site administrator force-push and delete them
    Then the appends succeed and every forced push and deletion is refused
    And an administrator who lifts the rule can delete a branch, and the next token request restores the rule

  # canon: {"schema":1,"at":"2026-12-23T05:50:23Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F5
  @remote.any-worktree.20
  Scenario: canon remote check fails without the protection rule
    Given the protection rule for records branches removed
    When canon remote check runs, and runs again with the rule back
    Then it first fails on protections, then passes

  # canon: {"schema":1,"at":"2026-12-23T05:50:24Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F4
  @remote.any-worktree.21
  Scenario: Only an HTTP status or git's own words count as a refused login
    Given git errors from an unreachable or failing server whose addresses or text happen to hold 401 or 403, and errors saying 401, 403 or authentication failed
    When canon reads them
    Then only the second kind is taken for a refused login

  # canon: {"schema":1,"at":"2026-12-23T05:50:24Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.22
  Scenario: Each record counts as being about its change, its subject or all work
    Given records, spec files and policy of a repository with subjects and changes
    When canon decides what a lost race must be judged again for
    Then a record of a change is about that change, one of a scenario about the changes its flow tags name or else all of its subject's, and a subject about all its changes
    And policy, spec files, workflow locks and whatever canon cannot place are about all work

  # canon: {"schema":1,"at":"2026-12-23T05:50:24Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F4
  @remote.any-worktree.23
  Scenario: A closed port whose number holds 401 or 403 is not a refused login
    Given an origin on a closed port whose number holds 401 or 403
    When canon fetches from it and pushes to it
    Then the fetch is reported as an unavailable server and the push as unconfirmed, not as a refused login

  # canon: {"schema":1,"at":"2026-12-23T05:50:25Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.24
  Scenario: A write killed before its push is recorded once when it runs again
    Given a worktree with hand edits
    When an approval, a review and a step are each killed before their push, and each run again
    Then the kill pushed nothing, and each rerun is pushed and recorded once
    And the hand edits stay as they were
    And a read after the killed review shows no review and warns REMOTE_WRITE_UNDONE

  # canon: {"schema":1,"at":"2026-12-23T05:50:25Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F2
  @remote.any-worktree.25
  Scenario: A step killed after its push landed is not recorded twice
    Given a step killed after its push reached the server and before it answered
    When the step is run again
    Then it answers with the step already held, and the server holds it once
    And the worktree's records have nothing left to send

  # canon: {"schema":1,"at":"2026-12-23T05:50:26Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.26
  Scenario: A write stopped halfway leaves nothing behind and loses nothing
    Given a command stopped while it was writing over hand-edited records
    When canon restores them, first while the write is still running and then after it ended
    Then it first refuses with REPO_LOCK_UNAVAILABLE and changes nothing
    And then the hand edits are back, the half-written files are gone and their contents are kept aside
    And a restore that was itself stopped can be repeated

  # canon: {"schema":1,"at":"2026-12-23T05:50:26Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.27
  Scenario: A hand edit made after the stop stays
    Given a command stopped while working on another branch than the worktree's
    When files are edited by hand afterwards and canon restores the worktree's records
    Then they are back on their own branch with the earlier hand edits, and what the command wrote is gone
    And the files edited after the stop stay as edited

  # canon: {"schema":1,"at":"2026-12-23T05:50:26Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.28
  Scenario: Arrivals git cannot list count as all work
    Given records that arrived during a write and cannot be listed by git
    When canon decides whether the write must be judged again
    Then they count as all work, so it is judged again

  # canon: {"schema":1,"at":"2026-12-23T05:50:27Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-62-remote-any-worktree.F5
  @remote.any-worktree.29
  Scenario: A repository without the new protection rule still exchanges tokens
    Given a records repository that lacks the rule for its other branches
    When an identity token is exchanged for it and the repository is read
    Then the exchange succeeds and the token pushes a records branch
    And the repository reports that the records protection is missing

  # canon: {"schema":1,"at":"2026-12-23T06:07:15Z","actor":{"agent_id":"canon-owner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.any-worktree.30
  Scenario: A write killed before it is kept leaves nothing, and its key runs it once when sent again
    Given an approval sent under an idempotency key, whose command is killed after it wrote and before the server kept it
    When the server answers
    Then the answer is a server failure and the repository holds nothing of the approval
    When the same request is sent again under the same key
    Then the approval is recorded once
    And sent a third time it answers the same and records nothing
