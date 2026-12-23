Feature: authoring brief-refs
  # canon: {"schema":1,"at":"2026-12-15T08:23:54Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}

  # canon: {"schema":1,"at":"2026-12-15T08:23:54Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-56-brief-design-refs.F1
  @authoring.brief-refs.01
  Scenario: A brief with none of the three citations has three blockers and cannot be approved
    Given a repo whose canon.yaml sets briefs.require_refs with design paths and anchor true, a module map and imports, and a feature brief with no Source link, no modules and no imports
    When canon briefs check runs
    Then it reports brief.design-ref, brief.module-place and brief.imports as blockers and exits 1
    And each finding is a whole-brief finding that a waive entry with section brief clears
    And canon briefs approve refuses the brief with BRIEF_INVALID and writes no Approved line

  # canon: {"schema":1,"at":"2026-12-15T08:24:15Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-56-brief-design-refs.F1
  @authoring.brief-refs.02
  Scenario: A require_refs section that does not read is refused naming the key
    Given a repo whose canon.yaml sets briefs.require_refs
    When modules.map names an anchor that is not in its file, or the section holds an unknown key, an empty design.paths or a map file that does not exist
    Then canon briefs check refuses with CONFIG_INVALID, reason BRIEFS, and the message names the key
    And canon briefs approve refuses the same way and writes nothing

  # canon: {"schema":1,"at":"2026-12-15T08:24:34Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-56-brief-design-refs.F1
  @authoring.brief-refs.03
  Scenario: Without the setting, and on a chore brief, none of the three is reported
    Given a feature brief with no citations, once in a repo whose canon.yaml has no briefs.require_refs and once in a repo that sets it
    When canon briefs check runs on the feature brief without the setting, and on a kind chore brief with it
    Then none of brief.design-ref, brief.module-place and brief.imports is reported

  # canon: {"schema":1,"at":"2026-12-15T08:24:53Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-56-brief-design-refs.F2
  @authoring.brief-refs.04
  Scenario: A brief that cites a design anchor, a module and its imports is clean
    Given a repo that sets all three parts, a design file with the heading Layer and a module map listing records
    When a brief links docs/design/x.md#layer in its Source line, sets modules to records and imports to a none with a reason
    Then canon briefs check reports none of the three rules
    And a link in the Materials section, a bare path#anchor token, an explicit id on a heading and an a id tag are anchors as well

  # canon: {"schema":1,"at":"2026-12-15T08:25:14Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-56-brief-design-refs.F2
  @authoring.brief-refs.05
  Scenario: A module the map does not list is a blocker naming it
    Given a brief that cites a design anchor and imports, with modules naming recrods while the map lists records
    When canon briefs check runs
    Then it reports brief.module-place as a blocker naming recrods and the map
    And a brief with modules left out reports brief.module-place as well

  # canon: {"schema":1,"at":"2026-12-15T08:25:33Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-56-brief-design-refs.F2
  @authoring.brief-refs.06
  Scenario: A list of imports of the form repo at sha colon path passes
    Given a brief that cites a design anchor and a module, with imports listing forca@abc1234:packages/launcher
    When canon briefs check runs
    Then it reports no brief.imports finding

  # canon: {"schema":1,"at":"2026-12-15T08:25:55Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-56-brief-design-refs.F2
  @authoring.brief-refs.07
  Scenario: An imports that is a bare none or has no reason is a blocker
    Given a brief that cites a design anchor and a module
    When its imports is a bare none, a none with an empty reason, an empty list, or an entry with a short sha
    Then canon briefs check reports brief.imports as a blocker for each
    And a brief with no imports key reports it as well

  # canon: {"schema":1,"at":"2026-12-15T08:26:15Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-56-brief-design-refs.F3
  @authoring.brief-refs.08
  Scenario: A renamed design anchor is a blocker on an unapproved brief and an advisory on an approved one
    Given a repo that sets design with anchor true, and two briefs that cite a heading of the design file, one approved and unedited
    When the heading is renamed so the cited anchor is gone and canon briefs check runs on both
    Then the unapproved brief reports brief.design-ref as a blocker naming the link
    And the approved, unedited brief reports it as an advisory and has no blocker

  # canon: {"schema":1,"at":"2026-12-15T08:26:33Z","actor":{"agent_id":"canon-implementer-designrefs","role":"implementer","session_id":"01a278c1-8c2e-753a-8698-992e4ef240d0"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-56-brief-design-refs.F3
  @authoring.brief-refs.09
  Scenario: An approved brief with no citations stays clean until it is edited
    Given a brief approved before briefs.require_refs was set, with no modules
    When canon briefs check runs on it unedited
    Then it has no blocker and no brief.module-place finding
    And once the brief is edited the approval is void and brief.module-place, brief.design-ref and brief.imports are blockers

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-2-design-glob.F1
  @authoring.brief-refs.10
  Scenario: A design path that matches no tracked file is named and blocks nothing
    Given briefs.require_refs with a design path that matches no tracked file
    When canon briefs check and canon briefs approve run on a brief
    Then check lists the advisory brief.design-path naming the path, approve warns BRIEF_DESIGN_PATH_UNMATCHED
    And the brief has no blocker and a waiver clears the advisory

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-2-design-glob.F1
  @authoring.brief-refs.11
  Scenario: A path that matches a tracked file is not named, and each other path is said once a call
    Given two design paths of which one matches a tracked file, and three briefs
    When one canon briefs approve call names the three briefs
    Then only the unmatched path is named, once
    And the tracked files are listed once

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-62-2-design-glob.F2
  @authoring.brief-refs.12
  Scenario: The refusal of a braced design path says braces are not expanded
    Given a design path with braces and a brief that links a file the author meant by it
    When canon briefs check runs
    Then the blocker brief.design-ref says canon does not expand braces

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-62-2-design-glob.F2
  @authoring.brief-refs.13
  Scenario: Without braces the refusal does not speak of them
    Given a design path without braces that matches no file the brief links
    When canon briefs check runs
    Then the blocker brief.design-ref does not mention braces
