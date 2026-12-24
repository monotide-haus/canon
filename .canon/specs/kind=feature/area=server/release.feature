Feature: server release
  # canon: {"schema":1,"at":"2026-12-23T16:38:33Z","actor":{"agent_id":"srvship","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T16:38:33Z","actor":{"agent_id":"srvship","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.release.01
  Scenario: The chart runs one server with its volumes and secrets
    Given values that name two owners, a mirror, a GitHub App, a sign-on and their three Secrets
    When the chart is rendered
    Then one server owns a records volume of 20Gi and a backup volume on other storage, reads each secret from its Secret, and is probed on /healthz

  # canon: {"schema":1,"at":"2026-12-23T16:38:37Z","actor":{"agent_id":"srvship","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.release.02
  Scenario: The chart names the Secret that is missing
    Given values where an owner's code source or the sign-on has no Secret
    When the chart is rendered
    Then it is refused, and the message names the value to set

  # canon: {"schema":1,"at":"2026-12-23T16:38:40Z","actor":{"agent_id":"srvship","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.release.03
  Scenario: The image answers on an empty volume with a read-only root
    Given the image, an empty volume and the settings the chart renders, naming a code host that does not answer
    When the server is started as a user that is not root
    Then /healthz answers with the version, both binaries say that version, and a stop signal ends the server within ten seconds

  # canon: {"schema":1,"at":"2026-12-23T16:38:43Z","actor":{"agent_id":"srvship","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.release.04
  Scenario: A release candidate is published as latest nowhere
    Given a version with a hyphen
    When the release's own publish steps run
    Then the image gets the version's tag alone and every npm package goes out under next

  # canon: {"schema":1,"at":"2026-12-23T16:38:46Z","actor":{"agent_id":"srvship","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F7
  @server.release.05
  Scenario: A new release stands beside the old remote mode
    Given a cluster that runs the old remote mode
    When the chart is installed under a new release name
    Then every object has a name of the new release, and nothing of the old git host is made or changed

  # canon: {"schema":1,"at":"2026-12-23T16:38:49Z","actor":{"agent_id":"srvship","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F7
  @server.release.06
  Scenario: The values of the old remote mode are refused with the page to read
    Given values written for the chart before 0.63
    When the chart is rendered
    Then it is refused, and the message names the guide for moving

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F3
  @server.release.07
  Scenario: The chart passes on how large a file may be, and the image has git LFS
    Given values with `settings.uploads.maxMib`
    When the chart is rendered and the image is started
    Then the settings file has the limit
    And git-lfs runs in the image as the server's user

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F4
  @server.release.08
  Scenario: The chart passes on the lake, and the image has DuckDB
    Given values with settings.archive and the Secret of the lake
    When the chart is rendered and the image is started
    Then the settings name the files of the Secret, which are mounted read-only
    And DuckDB loads its three extensions in the image as the server's user, without a network
