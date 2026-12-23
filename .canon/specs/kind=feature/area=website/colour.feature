Feature: Website colour rules
  # canon: {"schema":1,"at":"2026-12-22T20:35:17Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}

  # canon: {"schema":1,"at":"2026-12-22T20:50:24Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}
  @case:happy
  @flow:ui-on-rhei-ui.F6
  @website.colour.01
  Scenario: The website has no colour of its own
    Given the website's sources with rhei-ui's colour roles
    When the website's check runs
    Then the colour rules report 0 findings and the check exits 0
    And every other finding is printed as a warning

  # canon: {"schema":1,"at":"2026-12-22T20:51:11Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}
  @case:failure
  @flow:ui-on-rhei-ui.F6
  @website.colour.02
  Scenario: A new colour literal fails the check while a dash or an expired waiver only warns
    Given a copy of the website's sources
    When a colour literal is added and the website's check runs
    Then the check exits nonzero and names the file, the line and the colour rule
    And a dash, or a waiver past its expiry, is printed as a warning and the check exits 0
