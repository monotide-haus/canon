Feature: authoring design-pin
  # canon: {"schema":1,"at":"2026-12-23T04:45:19Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:45:19Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-design-ref-pin.F1
  @authoring.design-pin.01
  Scenario: Without the pin setting, citations read as before
    Given required design references without pin, and no origin remote
    When a brief cites a design file whose name holds an @ sign, or puts its Source line inside a section, and is checked and approved
    Then both read as before, and a citation of the form file.md@commit cites no design
    And the approval records no pins and no reference waivers

  # canon: {"schema":1,"at":"2026-12-23T04:45:20Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F1
  @authoring.design-pin.02
  Scenario: Another pin value, or a branch, tag, short or uppercase commit, is refused
    Given a pin value other than default-branch, in the top or a conditional design block
    When canon briefs check and canon briefs approve run
    Then both are refused with CONFIG_INVALID reason BRIEFS naming the pin key
    And with the pin valid, a citation whose commit is a branch, a tag, six characters or uppercase blocks, asking for lowercase hex on origin/main

  # canon: {"schema":1,"at":"2026-12-23T04:45:20Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-design-ref-pin.F1
  @authoring.design-pin.03
  Scenario: One pinned citation satisfies a pinned and an unpinned block
    Given a top and a conditional design block over the same file, one of them pinned
    When the brief cites that file once with a default-branch commit, though the checked-out file has since lost the anchor
    Then canon briefs check passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:21Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F1
  @authoring.design-pin.04
  Scenario: The same citation without its commit blocks
    Given a top and a conditional design block over the same file, one of them pinned
    When the brief cites it with no commit
    Then the check blocks under the pinned block, saying the citation names no commit and offering it pinned to the default branch tip
    And the offered citation passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:22Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-design-ref-pin.F2
  @authoring.design-pin.05
  Scenario: A commit inside a merged branch passes after its section is removed
    Given a design section committed on a branch that was merged, and later removed from the default branch
    When a brief cites the commit inside the branch, on the Source line or as a link in Materials
    Then canon briefs check passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:23Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F2
  @authoring.design-pin.06
  Scenario: A rewritten commit, a local-only anchor or a second unpinned citation blocks
    Given a pinned design
    When the cited commit is rewritten off the default branch, the anchor exists only in the checked-out file, or a second citation in Materials names no commit
    Then canon briefs check blocks each, saying why
    And a Source line inside a section cites nothing, the hint saying to put it above the first section

  # canon: {"schema":1,"at":"2026-12-23T04:45:23Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.07
  Scenario: Squash-merged design passes at the merged commit
    Given design built on a branch and squash-merged into the default branch
    When the brief cites the merged commit and is approved
    Then the check passes and the approval records the pinned citation

  # canon: {"schema":1,"at":"2026-12-23T04:45:24Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.08
  Scenario: The branch commit of squashed design blocks and cannot be approved
    Given design built on a branch and squash-merged into the default branch
    When the brief cites the branch commit
    Then the check blocks, saying the commit is not on origin/main, to cite the merged commit, and offering the citation pinned to the tip
    And canon briefs approve is refused with BRIEF_INVALID reason BLOCKERS and records nothing
    And the offered citation passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:24Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.09
  Scenario: Approving a waived citation lists the waiver
    Given a brief whose failing citation a brief.design-ref waive entry clears
    When canon briefs approve runs, and runs again
    Then the answer and the approval record list the waiver, and the record lists the pinned citation
    And the repeat says already approved, unchanged, still names the waiver and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:25Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.10
  Scenario: A waiver added after the plan review is listed at approval too
    Given an approving plan review of a brief with a failing citation, which records the pinned citation
    When a waive entry is added and the brief is approved
    Then the answer and the approval record list the waiver

  # canon: {"schema":1,"at":"2026-12-23T04:45:25Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.11
  Scenario: A citation with no commit is told to add one
    Given a pinned design
    When the brief cites a file and anchor with no commit
    Then the check blocks, saying it names no commit on origin/main and offering the citation pinned to the tip, which passes
    And for an anchor the tip does not hold, nothing is offered

  # canon: {"schema":1,"at":"2026-12-23T04:45:26Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.12
  Scenario: A commit the clone does not yet see merged passes after the printed refresh
    Given a cited commit merged on the server after the author's last fetch
    When the brief is checked, then the commands of the hint are run as printed
    Then the check first blocks, saying the commit is not on origin/main, and then passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:27Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.13
  Scenario: A commit not found is told to refresh, and to merge unmerged design first
    Given a cited commit on an unmerged branch the clone has not fetched
    When the brief is checked, refreshed by the printed commands, and the branch is then merged and refreshed again
    Then the check says the commit is not found and to merge it first, then that it is not on origin/main, and then passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:28Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.14
  Scenario: A file or anchor absent at the commit is told to cite a commit that holds it
    Given a commit that lacks the cited file, and one that lacks the cited anchor
    When the brief cites each
    Then the check blocks, naming what is absent and offering the citation pinned to the tip
    And the offered citation passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:29Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F3
  @authoring.design-pin.15
  Scenario: A short commit matching several is told to write more characters
    Given two commits whose ids share their first seven characters
    When the brief cites those seven characters
    Then the check blocks, saying it matches several commits and to write more characters
    And a longer id passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:30Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F4
  @authoring.design-pin.16
  Scenario: A shallow clone is told to refresh and the check contacts no server
    Given a shallow clone of depth one
    When it checks a brief citing the tip, and one citing an older commit
    Then the tip passes, and the older commit blocks, naming git fetch origin --unshallow without contacting origin
    And after the printed commands the check passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:31Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F4
  @authoring.design-pin.17
  Scenario: A clone with no recorded default branch is told to refresh
    Given a single-branch clone of a branch that is not the default
    When a brief citing a default-branch commit is checked
    Then the check blocks, saying the clone records no default branch, without contacting origin
    And after the printed commands it passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:31Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F4
  @authoring.design-pin.18
  Scenario: A clone with no origin remote is told to add it or remove the pin
    Given a repository with no origin remote
    When a brief with a pinned citation is checked
    Then the check blocks, naming the missing origin remote and saying to add it or remove pin
    And after the printed commands it passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:32Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F4
  @authoring.design-pin.19
  Scenario: A filtered clone is told how to fetch the version and the check does not fetch it
    Given a blob-filtered clone that lacks the cited version of the design file
    When the brief is checked twice
    Then each check blocks, printing the git cat-file command for that commit and file, and contacts no server
    And after that command the check passes

  # canon: {"schema":1,"at":"2026-12-23T04:45:32Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-design-ref-pin.F5
  @authoring.design-pin.20
  Scenario: A brief approved before the pin stays clean
    Given a brief citing design without a commit, approved with the pin off and no origin remote
    When the pin is turned on and the brief is checked
    Then there is no design finding and the brief stays approved

  # canon: {"schema":1,"at":"2026-12-23T04:45:33Z","actor":{"agent_id":"canon-owner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-design-ref-pin.F5
  @authoring.design-pin.21
  Scenario: A swapped or removed pin keeps the approval and draws an advisory
    Given an approved brief with a pinned citation
    When the citation is swapped, stripped of its commit or removed
    Then the brief stays approved with no blocker, and brief.pins-changed is an advisory that canon status counts and no waiver hides
    And a failing new pin draws its own brief.design-ref advisory and cannot be approved, nor can a citation with no commit of design the default branch lacks
    And approving a passing new pin records it, and after a contract edit a failing pin blocks

  # canon: {"schema":1,"at":"2026-12-23T15:37:21Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-review-leftovers.F3
  @authoring.design-pin.22
  Scenario: A design merged since the last fetch passes after the fetch the refusal names first
    Given a brief citing a commit that the default branch of origin took since the last fetch
    When canon briefs check runs and then the commands of its refusal
    Then the first command named is git fetch origin
    And the citation passes

  # canon: {"schema":1,"at":"2026-12-23T15:37:21Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-review-leftovers.F3
  @authoring.design-pin.23
  Scenario: Unmerged design stays refused after a fetch
    Given a brief citing a commit of a branch that is not merged
    When canon briefs check runs, then the fetch it names, then check again
    Then the citation is still refused and the refusal says to merge the design first
