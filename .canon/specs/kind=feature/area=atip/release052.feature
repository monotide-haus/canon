Feature: atip release052
  # canon: {"schema":1,"at":"2026-12-07T08:48:58Z","actor":{"agent_id":"Impl052","role":"implementer","session_id":"s-0-52-impl"}}

  # canon: {"schema":1,"at":"2026-12-07T08:48:58Z","actor":{"agent_id":"Impl052","role":"implementer","session_id":"s-0-52-impl"}}
  @subject:release-052
  @case:happy
  @flow:canon-0-52.F2
  @atip.release052.06
  Scenario: atip-check 0.9.0 at L2 --deep passes against the 0.52.0 binary
    Given the 0.52.0 binary and the fixtures tools/atip-check pins with checker 0.9.0
    When atip check runs at L2 with --deep
    Then it exits 0 and L0.no-echo reports no finding

  # canon: {"schema":1,"at":"2026-12-07T08:49:23Z","actor":{"agent_id":"Impl052","role":"implementer","session_id":"s-0-52-impl"}}
  @subject:release-052
  @case:happy
  @flow:canon-0-52.F2
  @atip.release052.07
  Scenario: No framework refusal of any operation repeats a marker the caller sent, and an unknown name stands only in error.field
    Given every operation of the catalog and a marker string
    When the marker is sent as a value of the wrong type, a value outside a set, a value against a form, a spare operand, a word that is no command, a cursor and a guide id, and as the name of an unknown option and an unknown document key
    Then no refusal of the framework holds the marker anywhere, and an unknown name stands only in error.field

  # canon: {"schema":1,"at":"2026-12-07T08:50:10Z","actor":{"agent_id":"Impl052","role":"implementer","session_id":"s-0-52-impl"}}
  @subject:release-052
  @case:failure
  @flow:canon-0-52.F2
  @atip.release052.08
  Scenario: SKILL_NOT_FOUND carries no received and lists every guide id, and CURSOR_INVALID's hint carries no step
    Given a repository with canon's guides and a listing that pages
    When skills get asks for an id no guide has and a listing is resumed with a cursor canon did not issue
    Then SKILL_NOT_FOUND carries no received and expected lists every guide id, and CURSOR_INVALID's hint has no operation and no arguments

  # canon: {"schema":1,"at":"2026-12-07T08:51:29Z","actor":{"agent_id":"Impl052","role":"implementer","session_id":"s-0-52-impl"}}
  @subject:release-052
  @case:failure
  @flow:canon-0-52.F2
  @atip.release052.09
  Scenario: No 401 of the canon server carries Accept-Query, in any of the ways a caller is refused
    Given a canon server holding a repository
    When a route that takes QUERY is called with no credential, with a token the server does not know and with a CI identity token it refuses, and a web page route with no sign-on token or one it refuses
    Then each answer is 401 with no Accept-Query header
    And the same route answers a valid token with 200 and Accept-Query
