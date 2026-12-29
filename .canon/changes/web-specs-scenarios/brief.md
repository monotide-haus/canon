---
kind: feature
touches: []
---
# Read-only web views for specs and scenarios

Source: docs/design/040-server.md#server-texts

## Intent

Today the server web pages show repositories, briefs and individual change pages. A signed-in reader without a local git clone can read and approve briefs, but cannot browse a repository's feature specifications or inspect its subjects and scenarios from the browser. Adding read-only Specs and Scenarios views lets any reader with repository access inspect the specification corpus and scenario ledger alongside Briefs.

## Desired outcome

==**A signed-in reader opens any served repository on the web, switches between Briefs, Specs and Scenarios, reads any specification file in full, and filters subjects and scenarios without a local clone.**==

Decisions:

- Every new web endpoint is read-only and uses the existing sign-on and repository access checks.
- The specification reader serves feature files only; requesting any settings, workflow, schema or brief text by identifier returns not found.
- Existing brief and change web addresses keep their exact paths and behaviour.
- Navigation and controls use the design system components with zero colour lint errors.
- Specification and scenario text renders strictly as plain text, stays readable at 375 px with zero sideways scroll, and hides internal state names.

## User flow

==**Every existing brief and change flow stays unchanged, while each repository gains Specs and Scenarios tabs beside Briefs.**==

- F1: A signed-in reader opens a repository and switches between Briefs, Specs and Scenarios from the top navigation.
- F2: The reader opens Specs, filters the list of specification files, and opens one to read its full source, short digest and size.
- F3: The reader opens Scenarios, scans subject status and coverage counts, filters scenarios by subject, case or text, and expands a scenario's steps.
- F4: Unauthorized, non-feature, unknown or write requests are refused cleanly without leaking other repositories or running untrusted markup.

## Step detail

### F1 Navigation

==**The repository header shows a segmented navigation bar with Briefs, Specs and Scenarios.**==

Step 1: On every repository page, the header displays the repository breadcrumb and marks the active section as the current page.

Step 2: Picking Briefs, Specs or Scenarios navigates to that section's address while keeping the signed-in name in the header.

### F2 Specs browser and reader

Step 1: The specs endpoint lists feature files only and reports whether all entries were readable.

Step 2: The Specs page provides a search field, groups files by folder, shows each file's path, short digest and size, paginates long lists, and opens the file reader on click. When no specification files exist, an empty state explains so clearly.

Step 3: The single-spec endpoint returns the full body, path, byte size and digest for a feature file. (failure) Requesting an unknown identifier or a non-feature text returns 404.

Step 4: The spec reader shows the file path, short digest, byte size, a copy button, a link back to Specs, and the full specification text with line numbers that wraps cleanly at 375 px. (failure) Markup inside a specification file renders literally as text.

### F3 Scenarios and subjects ledger

Step 1: The scenarios endpoint returns the repository's subjects and all scenario records in one read.

Step 2: The Scenarios page shows subject summary cards with status badges and coverage counts, followed by a list of active scenarios filterable by subject, case and search text.

Step 3: Expanding a scenario reveals its steps in order, including inherited background and rule steps. (failure) When filters match nothing, an empty message offers a reset button.

### F4 Access control and failure paths

Step 1 (failure): Non-read methods on the new endpoints return 405, repositories outside the caller's scope return 404, and unauthenticated requests return 401 with the signed-out page for browser loads.

Step 2 (failure): A missing spec or server error shows an error state with a link back to the repository and a Reload action.

## Acceptance

==**Server tests, browser tests, design lint and the web bundle build all pass with zero colour findings.**==

- F1: Opening a repository shows Briefs, Specs and Scenarios links, and each reaches its page with the active item marked.
- F2: The specs endpoint lists feature files only, the single-spec endpoint rejects non-feature identifiers with 404, and the reader renders markup literally without horizontal overflow at 375 px.
- F3: The scenarios endpoint returns subjects and scenarios, and the page filters by subject, case or text and expands steps.
- F4: Unauthenticated, out-of-scope, wrong-method and unknown-id requests fail with 401, 404 or 405 and display clean recovery states in the browser.

## Questions and assumptions

- Assumption: Specification files and scenario records are read-only on the web; editing stays on the CLI and repository API.
- Assumption: Active scenarios are shown by default while removed scenarios are omitted from the main list.

## Out of scope

- Editing or creating specification files, subjects or scenarios from the browser.
- Cross-repository search or product-board aggregation.
- Changing the local dashboard panels.

Approved: journey 2026-12-29T13:19:45Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB0Z6NDXVNV1WBFYNWRYDNV1)" (delegated to orchestrator web-specs-approver under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MB0Z6NDXVNV1WBFYNWRYDNV1) (code tree f6f787808d97c19f0579ab5f46b7199cc316fe77) (brief sha256:7a81a1c5175c30af1547ddcd08f28bfb85f0eb61ef4a9af79a4fcdb2db8366a7)
