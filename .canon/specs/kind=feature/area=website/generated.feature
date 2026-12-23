Feature: Website generated reference pages
  # canon: {"schema":1,"at":"2026-12-22T20:35:27Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}

  # canon: {"schema":1,"at":"2026-12-22T20:49:07Z","actor":{"agent_id":"impl-website","role":"implementer","session_id":"canon-site"}}
  @case:failure
  @flow:ui-on-rhei-ui.F5
  @website.generated.01
  Scenario: A generated reference page that differs from the generator is rejected
    Given a generated CLI reference page of the website
    When the usage, an operand, an option, the effect word or an example of a command row differs from what the command spec renders
    Then the documentation test fails and names the page
