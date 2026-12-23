Feature: website motion
  # canon: {"schema":1,"at":"2026-12-23T11:39:38Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}

  # canon: {"schema":1,"at":"2026-12-23T11:39:38Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.01
  Scenario: The website's motion writes the design system's times and curves
    Given the website's motion stylesheet and script
    When their times and curves are compared with the design system's
    Then every one is the design system's, and none of its four is missing

  # canon: {"schema":1,"at":"2026-12-23T11:39:42Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:failure
  @flow:ui-motion.F5
  @website.motion.02
  Scenario: A browser without the CSS features is given no rule that needs one of them
    Given the motion stylesheet with every block for a supported feature set aside
    When the rules that are left are read
    Then none of them uses discrete transitions, `interactivity`, `::details-content` or `interpolate-size`

  # canon: {"schema":1,"at":"2026-12-23T11:39:46Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.03
  Scenario: Every docs and landing page asks for a cross-fade to the next one, and is not drawn half read
    Given the built docs and landing pages in both languages
    When the head of each is read
    Then it asks for a transition between pages
    And it holds the first frame until an element that the page has is read

  # canon: {"schema":1,"at":"2026-12-23T11:39:49Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.04
  Scenario: The docs' header, sidebar and menu button stand still while the article crosses
    Given the built docs pages
    When the parts named for the transition are counted
    Then the header, the sidebar and the menu button are one element each, with one name each
    And a landing page has none of them

  # canon: {"schema":1,"at":"2026-12-23T11:39:53Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F6
  @website.motion.05
  Scenario: The copy button holds both words from the start, and keeps its name
    Given the landing page in English and in Korean
    When the copy button is read
    Then both words are in it, so its width does not change
    And its accessible name is what it was

  # canon: {"schema":1,"at":"2026-12-23T11:39:56Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F6
  @website.motion.06
  Scenario: A copy that works shows Copied and says so
    Given a browser that accepts the clipboard
    When the visitor presses Copy
    Then the button shows its second word and the status announces it

  # canon: {"schema":1,"at":"2026-12-23T11:39:59Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:failure
  @flow:ui-motion.F6
  @website.motion.07
  Scenario: A refused clipboard leaves Copy as it is
    Given a browser that refuses the clipboard
    When the visitor presses Copy
    Then the button keeps its word and nothing is announced

  # canon: {"schema":1,"at":"2026-12-23T11:40:03Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:edge
  @flow:ui-motion.F5
  @website.motion.08
  Scenario: A press made while two pages cross reaches its control
    Given a page that is still crossing with the one before it
    When the reader presses a control
    Then the crossing ends and the control gets the press

  # canon: {"schema":1,"at":"2026-12-23T11:40:06Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:failure
  @flow:ui-motion.F5
  @website.motion.09
  Scenario: A press that reached the page itself is not made a second time
    Given a page that is still crossing with the one before it
    When a press reaches the page and not the browser's picture of it
    Then the control is not pressed again

  # canon: {"schema":1,"at":"2026-12-23T12:19:52Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.10
  Scenario: The search window, its results and its height come and go in motion
    Given a docs page
    When the reader opens the search, looks for a word, and presses outside the window
    Then the window and the results pass through part strength, and the window glides to its height
    And the window that leaves keeps that height until it is gone

  # canon: {"schema":1,"at":"2026-12-23T12:19:55Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:failure
  @flow:ui-motion.F5
  @website.motion.11
  Scenario: A result that takes over a second arrives once, and one that is shown stays
    Given a connection on which results take from nothing to over two seconds
    When the reader looks for a word
    Then each result fades in once when it is there
    And none that is shown grows fainter

  # canon: {"schema":1,"at":"2026-12-23T12:19:58Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.12
  Scenario: The phone menu and the list of the page's headings fade in and out
    Given a docs page on a phone
    When the reader opens and closes the menu and the "On this page" list
    Then each passes through part strength on both ways

  # canon: {"schema":1,"at":"2026-12-23T12:20:02Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F6
  @website.motion.13
  Scenario: The check log glides open and closed, and the copy button's two words cross in its one width
    Given the landing page in English and in Korean
    When the visitor closes and opens the check log and copies the command
    Then the log passes through heights in between on both ways
    And both words pass through part strength in a button that keeps its width

  # canon: {"schema":1,"at":"2026-12-23T14:48:13Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:failure
  @flow:ui-motion.F5
  @website.motion.17
  Scenario: In a browser without the CSS features everything opens and closes as before
    Given a browser that lacks the CSS features the motion uses
    When the reader opens and closes a disclosure, the search window and the phone menu
    Then each opens and closes, and a search shows its results

  # canon: {"schema":1,"at":"2026-12-23T14:49:11Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.14
  Scenario: From one docs page to another the header and the sidebar stand still on the screen
    Given a docs page in English and in Korean
    When the reader goes to another docs page from the sidebar
    Then the header and the sidebar look the same on the screen all through the crossing

  # canon: {"schema":1,"at":"2026-12-23T14:49:16Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.15
  Scenario: A disclosure in an article and a group in the sidebar glide open and closed
    Given a docs page with a disclosure in its article
    When the reader opens and closes it, and a group in the sidebar
    Then its height passes through heights in between on both ways, and what follows moves with it
    And neither turns back on its way

  # canon: {"schema":1,"at":"2026-12-23T14:49:21Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @case:happy
  @flow:ui-motion.F5
  @website.motion.16
  Scenario: With reduced motion nothing on the website glides and everything still fades
    Given a reader who asks for reduced motion
    When the reader opens the search, looks for a word, and opens and closes a disclosure
    Then the window, the results and the disclosure pass through part strength
    And each change of height is one step
