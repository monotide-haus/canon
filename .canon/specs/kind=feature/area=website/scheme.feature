Feature: Website light and dark
  # canon: {"schema":1,"at":"2026-12-22T20:35:08Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}

  # canon: {"schema":1,"at":"2026-12-22T20:36:02Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}
  @case:happy
  @flow:ui-on-rhei-ui.F5
  @website.scheme.01
  Scenario: The docs take the theme scheme from the Starlight light or dark switch
    Given a docs page whose Starlight scheme is set before its first paint
    When the page loads, and later the reader switches the scheme or the system changes
    Then the theme's dark class is set for Starlight's dark scheme and removed for its light scheme
    And no frame shows the other scheme
