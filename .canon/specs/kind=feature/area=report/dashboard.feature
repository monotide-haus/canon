Feature: report dashboard
  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:happy
  @report.dashboard.01
  Scenario: The dashboard serves from any repo, from the app embedded in the binary
    Given a repository that is not canon's own checkout, and a canon binary built with the dashboard app
    When canon dashboard is run in it
    Then it serves the app embedded in the binary, gzip-compressed to a browser that accepts gzip and decompressed to one that does not
    And a checkout whose packages/dashboard/package.json names @canon-dev/dashboard and holds a build is served from that build instead, and no other project's packages/dashboard ever is

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @report.dashboard.02
  Scenario: With no app to serve the dashboard refuses and names how to get one
    Given a repository with no canon dashboard build and a canon binary that embeds none
    When canon dashboard is run
    Then it exits nonzero with DASHBOARD_UNSUPPORTED
    And the hint names the release install and the development build, and a packages/dashboard that belongs to another project is not served

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @report.dashboard.03
  Scenario: A port already in use is its own refusal and names the flag that fixes it
    Given another process holds the port
    When canon dashboard is run with that port
    Then it exits nonzero with DASHBOARD_PORT_UNAVAILABLE, not the catch-all DASHBOARD_FAILED
    And the hint names --port <n> and --port 0

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @report.dashboard.04
  Scenario: A repo whose snapshot cannot be generated is still served and never shows demo data
    Given a repository whose snapshot cannot be generated, for example because duckdb is not on PATH
    When canon dashboard is run in it
    Then the server starts and warns in the JSON meta.warnings, and stderr stays empty in JSON mode
    And GET /api/status reports the snapshot unavailable, and the panels page shows the reason and the fix it is given instead of panels
    And the demo fixture is never served at /snapshot/ and the live snapshot route answers 404

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:happy
  @flow:canon-0-62-brief-contract-digest.F1
  @report.dashboard.05
  Scenario: The briefs page lists the live briefs that await approval, read by the checker's own parser
    Given a repository with live changes whose briefs are approved, unapproved, and archived
    When GET /api/briefs is requested
    Then it lists only the live unapproved briefs, each with its subjects, raw text, the sha256 digest of its contract, its sections and flow steps read by canon briefs check's own parser (found by their English headings, so a Korean-prose brief reads the same, and a shipped Korean heading is flagged old-format), and its findings with an approvable flag

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:happy
  @report.dashboard.06
  Scenario: Approving from the page records exactly what canon briefs approve records
    Given two identical copies of a repository with an unapproved brief and a policy file
    When one is approved through POST /api/briefs/approve and the other through canon briefs approve
    Then the brief bytes agree except for the timestamp, the policy approval records agree, and the response is the brief approve --json document with meta.next
    And the approved brief leaves the list

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @report.dashboard.07
  Scenario: A brief whose contract changed since the page loaded is refused and left as it is
    Given a briefs page that loaded a brief and a brief file edited in a contract section afterwards
    When the page posts the approval with the sha256 it loaded
    Then the server answers 409 BRIEF_PAGE_STALE
    And the brief file and the policy approval are untouched

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @report.dashboard.08
  Scenario: A brief with blockers is not approved from the page
    Given a brief with blocker findings, coverage rules excluded
    When the page posts its approval
    Then the server answers 409 BRIEF_INVALID
    And the brief file and the policy approval are untouched

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @report.dashboard.09
  Scenario: A request that is not the page's own is refused before the brief is read
    Given a request to the approve endpoint with a foreign or missing Origin, a foreign Host, a content type other than application/json, no Content-Length, or a body over 64 KiB
    When the server receives it
    Then it answers 403 or 400 before the body is read or the brief is opened, and a Host that is not the bound address is refused on every route, the app and the live snapshot included
    And the brief file is untouched, while a well-formed request from localhost on the same port is accepted

  # canon: {"schema":1,"at":"2026-10-21T11:57:34Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:report-generation
  @case:failure
  @report.dashboard.10
  Scenario: An empty or multi-line answer, an unknown change and a malformed body write nothing
    Given an approval request with an empty or multi-line name or note, an unknown or archived change, a change id that is not an id, or a body that is not the request
    When the server receives it
    Then it answers 400 or 404 with the CLI error envelope
    And the brief file and the policy approval are untouched

  # canon: {"schema":1,"at":"2026-10-21T16:25:09Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:report-generation
  @case:happy
  @report.dashboard.11
  Scenario: The briefs page shows an advisory count badge per brief and its findings grouped by rule
    Given an unapproved brief with no blockers and advisories left
    When GET /api/briefs is requested
    Then the brief lists each advisory finding with its rule id, line and section, its counts and its language source, and stays approvable
    And the briefs page, from that list, shows the advisory count as a badge next to the blocker count and groups the advisories by rule id with each group's count, line and matched text, rendered as text nodes

  # canon: {"schema":1,"at":"2026-10-21T16:25:21Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:report-generation
  @case:edge
  @report.dashboard.12
  Scenario: The briefs page totals the advisories of all listed briefs and shows none when there are none
    Given two unapproved briefs as the list returns them, one with advisory counts and one with none
    When the briefs page renders them (the total and the grouping are the page's own; the API returns only per-brief findings and counts)
    Then the page shows a total line counting the advisories of all listed briefs and the briefs holding them
    And the brief with none shows no advisory badge, and a page with no advisories says so

  # canon: {"schema":1,"at":"2026-10-27T10:24:12Z","actor":{"agent_id":"impl-031-loop","role":"implementer","session_id":"loop-2026-10-27"}}
  @subject:report-generation
  @case:happy
  @flow:canon-0-31-loop.F2
  @report.dashboard.13
  Scenario: The briefs page approves several selected briefs in one request, recorded as the CLI records them
    Given a repository with three unapproved briefs without blockers, a policy file, and a copy of it
    When the briefs page selects all three, one name and answer are given, and one POST /api/briefs/approve carries the three change ids with the sha256 the page read
    Then the three briefs and the policy approval carry that name and answer, and equal what canon briefs approve with the three ids writes in the copy, up to the timestamp
    And the three leave GET /api/briefs, and a request naming one brief the old way is still accepted

  # canon: {"schema":1,"at":"2026-10-27T10:24:13Z","actor":{"agent_id":"impl-031-loop","role":"implementer","session_id":"loop-2026-10-27"}}
  @subject:report-generation
  @case:failure
  @flow:canon-0-31-loop.F2
  @flow:canon-0-62-brief-contract-digest.F2
  @report.dashboard.14
  Scenario: A selected brief whose contract changed after the page read it refuses the whole request and names it
    Given a briefs page that read three briefs and one of them edited in a contract section afterwards
    When the page's request approves all three
    Then the server answers 409 BRIEF_PAGE_STALE, the refused brief's own code, with no error.details (one stale brief is the refusal itself; details is for several causes) and no data
    And none of the three briefs and no policy approval changed, and the refusal names the refused brief

  # canon: {"schema":1,"at":"2026-10-27T10:24:14Z","actor":{"agent_id":"impl-031-loop","role":"implementer","session_id":"loop-2026-10-27"}}
  @subject:report-generation
  @case:failure
  @flow:canon-0-31-loop.F2
  @report.dashboard.15
  Scenario: A brief with blockers cannot be selected and a request that includes one refuses them all
    Given a brief with a blocker finding and a brief without one
    When the page lists them and then a request approves both
    Then the page offers no selection for the brief with the blocker, and shows how many briefs are selected
    And the request answers 409 BRIEF_INVALID with the reason BLOCKERS naming the blocked brief, and neither brief nor the policy approval changed

  # canon: {"schema":1,"at":"2026-10-27T12:04:57Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:report-generation
  @case:happy
  @flow:canon-0-31-brief-format.F1
  @report.dashboard.16
  Scenario: The dashboard brief page reads each section's key and role from its English heading and flags an old-format brief
    Given pending briefs with English headings, one with Korean prose and one with a shipped Korean heading
    When the dashboard briefs page is read
    Then each section has the key and role its English heading names and the flow steps are read, a Korean-prose brief reads the same
    And the old-format brief carries brief.old-format and cannot be approved from the page

  # canon: {"schema":1,"at":"2026-12-22T23:30:22Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F1
  @report.dashboard.17
  Scenario: The panels page shows six tables with their notes from the snapshot
    Given a dashboard build and a snapshot with its provenance
    When the panels page is opened in a light and in a dark browser
    Then the banner states the snapshot's time, commit and digest, and cannot be dismissed
    And the six panels show every row of their marts in the queried order, an empty value as -, a true or false as yes or no
    And each annotated column keeps its explanation on the header, and each note stands under its table word for word

  # canon: {"schema":1,"at":"2026-12-22T23:30:40Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:failure
  @flow:ui-on-rhei-ui.F1
  @report.dashboard.18
  Scenario: A Korean browser changes no word, nothing leaves the app, and a font file fails the build check
    Given a browser set to Korean whose every host but the dashboard's is unreachable
    When the panels page has loaded
    Then every word of the page is English and no request was made to another host
    And a woff, woff2, ttf or otf file in the build output fails the check

  # canon: {"schema":1,"at":"2026-12-22T23:30:59Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F2
  @report.dashboard.19
  Scenario: Panels, Briefs and Panels again ends on the live snapshot
    Given canon dashboard serving a repository with a live snapshot
    When the reader follows Briefs and then Panels
    Then each link loads an ordinary page at today's address, and the panels page reads /live-snapshot/
    And the briefs page requests no DuckDB file

  # canon: {"schema":1,"at":"2026-12-22T23:31:20Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F3
  @report.dashboard.20
  Scenario: Two briefs are approved from the page with one name and one answer
    Given a briefs page with three waiting briefs, two of them approvable
    When the approver selects the two, writes a name and an answer once and presses Approve
    Then one request carries the name, the answer and each selected brief's change id and sha256
    And the two briefs leave the list, a notice names them, and the total counts what is left

  # canon: {"schema":1,"at":"2026-12-22T23:31:44Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:failure
  @flow:ui-on-rhei-ui.F3
  @report.dashboard.21
  Scenario: Markup in a brief is text, and Approve waits for a selection, a name and an answer
    Given a waiting brief whose text, headings and findings hold a script element
    When the briefs page draws it
    Then the markup is shown as text and no element or script comes of it
    And Approve stays off until a brief is selected and the name and the answer both hold something
    And a refused approval names each refused brief and leaves the list as it was

  # canon: {"schema":1,"at":"2026-12-22T23:32:33Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:edge
  @flow:ui-on-rhei-ui.F4
  @report.dashboard.22
  Scenario: A repository without a snapshot sees the reason and the fix, and no panel
    Given a dashboard whose status says there is no snapshot, with a reason and a fix
    When the panels page is opened
    Then the banner shows the reason and the fix, and no panel is drawn and no snapshot is loaded

  # canon: {"schema":1,"at":"2026-12-22T23:32:54Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:failure
  @flow:ui-on-rhei-ui.F4
  @report.dashboard.23
  Scenario: A snapshot that cannot load says why and leaves no half-filled panel
    Given a snapshot whose manifest, file or query fails
    When the panels page loads it
    Then the banner says that the snapshot failed to load and why
    And no panel is drawn, not even the ones that had been read

  # canon: {"schema":1,"at":"2026-12-22T23:33:17Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F6
  @report.dashboard.24
  Scenario: The dashboard has no colour of its own, and a new one fails the check
    Given the dashboard's sources on rhei-ui's colour roles
    When the dashboard's check runs
    Then the colour rules report 0 findings and the check exits 0
    And a planted colour literal fails it with the file, the line and the rule, while a planted dash only warns

  # canon: {"schema":1,"at":"2026-12-22T23:35:43Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:failure
  @flow:ui-on-rhei-ui.F2
  @report.dashboard.25
  Scenario: From Briefs, Panels in a repository without a snapshot shows why, never the demo data
    Given canon dashboard serving a repository whose snapshot is not available
    When the reader opens Briefs and follows Panels
    Then the panels page shows the reason and the fix
    And neither the live snapshot nor the demo fixture is requested

  # canon: {"schema":1,"at":"2026-12-23T01:57:07Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F1
  @report.dashboard.26
  Scenario: A table of more than 200 rows is read a page at a time, and a row on any page is found by its text
    Given a snapshot with 300 tasks and a panels page on a phone
    When the reader turns the pages, and then types part of a task's id from the third page
    Then each page shows 25 rows in the queried order, and the last one is reached by keyboard
    And the matches show from their first page with their number, each row's name together with its values

  # canon: {"schema":1,"at":"2026-12-23T01:58:47Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:failure
  @flow:ui-on-rhei-ui.F1
  @report.dashboard.27
  Scenario: A text no row of a long table contains is answered in the table, and clearing it brings every row back
    Given a snapshot with 300 tasks and a panels page
    When the reader types a text no row contains, and then clears the field
    Then the table says that no row contains the text and the count says 0 of 300 rows
    And the first page of all rows is back after the clearing

  # canon: {"schema":1,"at":"2026-12-23T02:58:47Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F3
  @report.dashboard.28
  Scenario: The first screen of Briefs says which briefs can be approved and leads to each
    Given four waiting briefs, one of them with a blocker
    When the approver opens Briefs and follows a link of the list above the form
    Then the list names each brief in the page's order, three as approvable and one with its reason
    And the link brings the brief's card into view with the focus on its title
    And an approved brief leaves the list

  # canon: {"schema":1,"at":"2026-12-23T03:00:47Z","actor":{"agent_id":"impl-dashboard","role":"implementer","session_id":"canon-dashboard"}}
  @subject:report-generation
  @case:happy
  @flow:ui-on-rhei-ui.F1
  @report.dashboard.29
  Scenario: What a column counts opens under its table by touch and by keyboard
    Given a panels page on a phone
    When the reader opens what the columns count, by a tap or by the keyboard
    Then every explained column of the table is listed with its explanation word for word
    And the page does not scroll sideways, at 200% text either

  # canon: {"schema":1,"at":"2026-12-23T08:08:15Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:happy
  @flow:ui-motion.F1
  @report.dashboard.30
  Scenario: The panels fade in where the loading picture stood, under a banner that is never absent
    Given a panels page whose snapshot is still loading
    When the snapshot is there
    Then frames between the loading picture and the panels show both at part strength, in one place
    And a banner is on the page in every frame
    And while they cross, assistive technology is offered one of the two

  # canon: {"schema":1,"at":"2026-12-23T08:08:23Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:failure
  @flow:ui-motion.F1
  @report.dashboard.31
  Scenario: With a snapshot that cannot be read the loading picture leaves and no panel is drawn
    Given a panels page whose snapshot files are missing
    When the loading ends
    Then the error is one alert, and frames show it at part strength
    And no panel is drawn in any frame

  # canon: {"schema":1,"at":"2026-12-23T08:08:30Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:happy
  @flow:ui-motion.F2
  @report.dashboard.32
  Scenario: A page turn and a search cross the rows of a long table in one place
    Given a long table that is scrolled sideways
    When the reader turns to its last page, and then types a text that some rows contain
    Then frames show the old and the new rows at part strength in the same place
    And the page controls pass through places between the two
    And the table keeps its sideways place, and the field keeps the focus and every letter

  # canon: {"schema":1,"at":"2026-12-23T08:08:37Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:failure
  @flow:ui-motion.F2
  @report.dashboard.33
  Scenario: A search without a match crosses to the table's sentence, and clearing it crosses back
    Given a long table
    When the reader types a text no row contains, and then clears the field
    Then frames show the rows and the sentence at part strength both times
    And page 1 is back after the clearing

  # canon: {"schema":1,"at":"2026-12-23T08:08:45Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:happy
  @flow:ui-motion.F3
  @report.dashboard.34
  Scenario: Approved briefs leave where they stood, the rest glides, and the focus stays on the notice
    Given three waiting briefs
    When the approver approves one, and then the other two
    Then each approved card passes through part strength and takes no press or focus while it leaves
    And the cards below pass through places between the old and the new one
    And with the last brief the form, the list and the cards cross to the sentence that no brief waits
    And the focus is on the newest notice after the motion

  # canon: {"schema":1,"at":"2026-12-23T08:08:55Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:failure
  @flow:ui-motion.F3
  @report.dashboard.35
  Scenario: A refusal opens its message, and on the next try it leaves with its own words
    Given an approval the server refuses, and refuses again with other words
    When the approver sends it twice
    Then each message passes through part strength and opens its own room
    And no frame shows a leaving message with the words of the other
    And the Refused mark fades in and the tick of the list fades out

  # canon: {"schema":1,"at":"2026-12-23T08:09:03Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:happy
  @flow:ui-motion.F4
  @report.dashboard.36
  Scenario: Between Panels and Briefs no frame is empty and the header stands still
    Given the panels page of a live snapshot
    When the user goes to Briefs and back
    Then the page that arrives is shown only once its header is drawn
    And the browser crosses the two pages with the header as a part of its own
    And a link pressed while they still cross is followed
    And Panels reads the same snapshot again

  # canon: {"schema":1,"at":"2026-12-23T08:09:11Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:failure
  @flow:ui-motion.F4
  @report.dashboard.37
  Scenario: In a browser without transitions between pages both links work as before
    Given a browser that does not support transitions between documents
    When the user goes from Panels to Briefs and back
    Then each page opens and settles
    And the address of Panels keeps its snapshot

  # canon: {"schema":1,"at":"2026-12-23T08:09:20Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:edge
  @flow:ui-motion.F3
  @report.dashboard.38
  Scenario: With reduced motion nothing on the dashboard glides and everything still fades
    Given a reader who asks for reduced motion
    When the snapshot loads, a long table turns its page and a brief is approved
    Then what arrives and what leaves passes through part strength
    And what stays is in its old or its new place in every frame, never between them

  # canon: {"schema":1,"at":"2026-12-23T12:19:48Z","actor":{"agent_id":"implementer-1","role":"implementer","session_id":"canon-motion"}}
  @subject:report-generation
  @case:edge
  @flow:ui-motion.F4
  @report.dashboard.39
  Scenario: A press made while two pages cross reaches its control, with the key held
    Given a page of the dashboard that still crosses with the one before it
    When the reader presses a button, a checkbox, a link with Ctrl held, or a link with the middle button
    Then the button and the checkbox do what they do and the link opens in a new tab

  # canon: {"schema":1,"at":"2026-12-28T02:15:12Z","actor":{"agent_id":"implementer-short-ids"}}
  @subject:report-generation
  @case:happy
  @flow:canon-0-70-short-ids.F1
  @report.dashboard.40
  Scenario: A delegated approval names its plan review by the short number canon trace takes
    Given a brief approved under a delegation that rests on a clean plan review
    When a person reads the approval on the briefs page
    Then the description shows eight digits after "plan review" and the 26 characters of the id nowhere
    And canon trace given those eight digits finds that review
    And the reviewId in the page's data is the whole id

  # canon: {"schema":1,"at":"2026-12-28T02:15:12Z","actor":{"agent_id":"implementer-short-ids"}}
  @subject:report-generation
  @case:failure
  @flow:canon-0-70-short-ids.F1
  @report.dashboard.41
  Scenario: Two plan reviews on the briefs page whose numbers begin alike are both shown longer
    Given two delegated approvals whose plan review numbers share their first eight digits
    When a person reads the approvals on the briefs page
    Then both numbers are shown longer, until they differ

  # canon: {"schema":1,"at":"2026-12-28T02:15:12Z","actor":{"agent_id":"implementer-short-ids"}}
  @subject:report-generation
  @case:happy
  @flow:canon-0-70-short-ids.F2
  @report.dashboard.42
  Scenario: The Review Rounds table shows a commit in eight digits and its search finds the long one
    Given a Review Rounds table long enough to have a search field
    When a person reads it
    Then the Reviewed commit column shows eight digits
    And searching for the whole 40-digit sha of a row, or for its eight digits, keeps that row

  # canon: {"schema":1,"at":"2026-12-28T02:15:12Z","actor":{"agent_id":"implementer-short-ids"}}
  @subject:report-generation
  @case:failure
  @flow:canon-0-70-short-ids.F2
  @report.dashboard.43
  Scenario: A round with no commit is as before, and two commits that begin alike are shown longer
    Given rounds where one recorded no commit and two recorded commits that share their first eight digits
    When a person reads the Review Rounds table
    Then the cell with no commit reads as it did before
    And the two commits are shown longer, until they differ

  # canon: {"schema":1,"at":"2026-12-28T02:15:12Z","actor":{"agent_id":"implementer-short-ids"}}
  @subject:report-generation
  @case:happy
  @flow:canon-0-70-short-ids.F5
  @report.dashboard.44
  Scenario: The snapshot banner shows the commit and the digest in eight digits
    Given a snapshot whose manifest holds a 40-digit commit and a 12-digit digest
    When a person reads the banner of the panels page
    Then the commit and the digest are shown in eight digits and the time as it stands
    And the manifest keeps both values whole

  # canon: {"schema":1,"at":"2026-12-28T02:15:12Z","actor":{"agent_id":"implementer-short-ids"}}
  @subject:report-generation
  @case:failure
  @flow:canon-0-70-short-ids.F5
  @report.dashboard.45
  Scenario: An unknown commit stands as it is on the banner, and two values alike are shown longer
    Given a snapshot of a tree whose commit is unknown, and one whose commit and digest share their first eight digits
    When a person reads each banner
    Then the first shows unknown as it stands
    And the second shows both values longer, until they differ
