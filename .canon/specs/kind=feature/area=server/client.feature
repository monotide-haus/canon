Feature: server client
  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.01
  Scenario: A review written in one empty folder is read in another, with no git on either side

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.02
  Scenario: A command prints on a server what it prints in local mode

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.03
  Scenario: A write whose answer was lost adds nothing when it is repeated

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.04
  Scenario: Each thing that keeps a command from its server has a code of its own

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.05
  Scenario: The server comes from the options, else the environment, else the pointer in canon.yaml

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.06
  Scenario: The files a command names go with it

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.07
  Scenario: A batch is recorded element by element

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.08
  Scenario: A token is kept per server, for its owner alone, until logout

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F7
  @server.client.09
  Scenario: A folder that still holds the old copy is refused and left as it is

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F7
  @server.client.10
  Scenario: A command of the old remote mode is refused and names what replaces it

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F7
  @server.client.11
  Scenario: A folder works by its pointer once the old copy is out of it

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.12
  Scenario: A credentials file canon did not write is refused and kept
