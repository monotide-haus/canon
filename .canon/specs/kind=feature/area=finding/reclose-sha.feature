Feature: finding reclose-sha
  # canon: {"schema":1,"at":"2026-12-18T19:13:22Z","actor":{"agent_id":"canon-scaffold"}}

  # canon: {"schema":1,"at":"2026-12-18T19:13:22Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-58-fixes.F2
  @finding.reclose-sha.01
  Scenario: Re-closing a fixed finding with squash-merge SHA preserves fixed_at and keeps gate clean
    Given an already-fixed blocker finding whose post-fix evidence passed canon gate check and a squash-merge commit with the same code tree
    When canon findings close runs with --disposition fixed --resolution-rev <merge-sha>
    Then canon writes and promotes a new version with the new resolution_sha and preserved fixed_at, archives the old version, and keeps canon gate check clean

  # canon: {"schema":1,"at":"2026-12-18T19:14:10Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-58-fixes.F2
  @finding.reclose-sha.02
  Scenario: No-op same-SHA reclose, differing code tree boundary advance, and unknown rev refusal
    Given an already-fixed blocker finding
    When canon findings close runs with the same commit or without --resolution-rev, with a commit whose code tree differs, or with an unresolvable --resolution-rev
    Then same-SHA or omitted rev stays an unchanged no-op, a differing code tree advances the re-verification boundary so canon gate check demands fresh evidence, and an unknown rev refuses with COMMIT_REQUIRED
