---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "detail"
    reason: "package names, compiler settings, lint rule ids and variable prefixes are the exact contract this change specifies"
---
# Dashboard and website on the rhei-ui design system

## Intent

The `canon dashboard` pages and the website each choose their own colours, type and controls. `@rhodeve/rhei-ui` is a public, MIT-licensed design system whose 8.2.0 linter reports:

| Today, raw bytes | Dashboard | Website |
|---|---|---|
| Findings / colour findings | 90 / 13 | 693 / 135 |
| Build | 81,386,291 | 6,383,460 |
| Without wasm, parquet | 1,852,394 | same |
| JavaScript / gzip | 1,843,606 / 438,481 | 546,074 / 138,193 |
| CSS / gzip | 4,475 / 1,404 | 340,567 / 85,103 |

The released linux-x64 binary, which carries the dashboard, is 50.1 MB.

## Desired outcome

==**The dashboard is built from rhei-ui parts, the website uses its colour roles, and neither has a colour of its own.**==

Decisions:

- The dashboard adopts React, which every rhei-ui part needs. A look-alike would copy the design system.
- The website stays Astro Starlight, without React, and maps its variables to rhei-ui roles.
- Colours and tokens come first, then parts.
- The dashboard uses system fonts, none of rhei-ui's. canon does not cut rhei-ui's stylesheet; 8.2.0 has no font-free entry, so canon asks for one and this change waits.
- The colour rules are `color-oklch` and `global-roles-only`, not `global-component-token`.
- Kept as they are:
  - the snapshot query in the address across page changes;
  - the snapshot banner, never hidden while it applies;
  - brief text as text, never markup;
  - no request after load beyond the page's own files;
  - an English-only dashboard;
  - light and dark.

## User flow

==**Every flow keeps today's behaviour in the new look, except where a step below says otherwise.**== The exceptions are tables on a phone, tables of more than 200 rows, column explanations, and what Briefs shows above its list.

- F1: A user opens Panels, reads the banner, six tables and their notes, and gets the same numbers.
- F2: The user picks Panels or Briefs and lands where that link led before.
- F3: An approver reads the waiting briefs, selects some, answers and approves; they leave the list.
- F4: A user whose data cannot load sees why, and no half-filled panel.
- F5: A reader opens the website in light or dark and reads the same content.
- F6: A contributor adds a colour of their own, and the colour rules fail.

## Step detail

### F1 Panels

Step 1: The dashboard moves from Vite 7 to 8 and gains React 19.2, Tailwind 4.3, `motion` 14 and a rhei-ui release that can omit fonts.

Step 2: ==**The type check reads rhei-ui's source and still checks every dashboard file.**== It needs the ES2023 library, the automatic JSX runtime and `allowImportingTsExtensions`.

Step 3: The rhei-ui theme Tide replaces the hand-written colours and follows the system's light or dark setting.

Step 4: Tables, banner and empty state then become rhei-ui parts. The stylesheet covers only the parts in use, and CI fails when that list is stale.

Step 5: Tables show every value whole. Order, header tooltips, their visible cue and "yes"/"no" stay. An empty value reads `-`. In 768 px of width or more, a table wider than its panel scrolls sideways under a fixed note. In a panel narrower than that, the other columns fold under the one that names the row, each value with its column's name.

Step 6: A table of more than 200 rows shows 25 rows a page, with page controls under it, so the browser's find reaches only the page shown. With all 3,000 rows drawn the page took 9.5 s to be ready; with 10,000 the tab crashed.

Step 7: Above such a table a "Find a row" field keeps the rows of every page that contain the typed text, in their order, and says how many are left. (failure) When no row matches, the table says so; clearing the field brings every row back.

Step 8: Under each table with explained columns, a closed list holds every column's explanation word for word, for readers without a mouse.

Step 9 (failure): rhei-ui's own words would follow the browser's language, so the dashboard fixes them to English.

Step 10: The dashboard uses system faces. (failure) A repository check fails when its build output holds a `woff`, `woff2`, `ttf` or `otf` file.

### F2 Links

The links keep today's addresses and load ordinary pages, so Briefs loads no database engine.

### F3 Briefs

Step 1: Rebase first on the release that changes the text of delegated approvals.

Step 2: Controls become rhei-ui parts. Blockers stay first, and Approve keeps its conditions and empty, unstored fields.

Step 3: When two or more briefs wait, a list above the form names each, says which can be approved or why not, and leads to it. While Approve is disabled, a line says what it still needs. While an approval is sent, the selection cannot change.

Step 4 (failure): Markup in any brief or server text appears as text. The page assigns no HTML and renders no Markdown.

### F4 States

Loading, load failure and missing snapshot keep their messages. The snapshot banner cannot be dismissed or collapsed. A load failure offers to reload the page.

### F5 Website

Step 1: The docs follow Starlight's light or dark switch with rhei-ui's values. The landing page stays dark.

Step 2: Every variable canon named itself (`--c-*`, `--docs-*`) goes. Only Starlight's `--sl-*` names stay, each mapped to a role, in a file that holds nothing else.

Step 3: The website's design document follows. Generated CLI reference pages are never edited by hand.

### F6 Lint

Step 1: The adopted release's `rhei lint` runs on both, and the colour rules report 0.

Step 2: Only the two colour rules, the build and the tests stop a pull request. Every other finding, rules on dashes and wording included, and a waiver past its expiry are shown as warnings.

Step 3: A waiver covers a whole file and names its rule, an open issue and an expiry at most 180 days away. `global-component-token` is waived only for the `--sl-*` file, because those names are Starlight's interface. No selector hides a declaration.

## Acceptance

==**Both packages build, the dashboard's tests pass without losing a checked behaviour, and both lint with 0 colour findings.**== The pull request lists the warnings that remain, the built size before and after, fonts apart, and the released binary's size before and after.

- F1: six panels show rows and notes in both schemes. At 390 px a row's name and values are read without a sideways scroll, one task is found among 1,200, and a column's explanation opens by touch. Failure: the table says so when no row contains the text. In a Korean browser the text is English, and no request leaves the app. A font file in the build output fails the check.
- F2: Panels, Briefs, Panels under `canon dashboard` ends on the live snapshot.
- F3: the first screen says which briefs can be approved, and two are approved with one answer. Failure: `<script>` in a brief shows as text, and Approve waits for an answer.
- F4: a missing snapshot shows reason and fix. Failure: a load error shows in the banner.
- F5: the site builds and the docs switch schemes. Failure: a generated page differing from the generator is rejected.
- F6: the colour rules report 0. Failure: a new colour literal fails the check, while a dash or an expired waiver only warns.

## Questions and assumptions

1. Assumption: both use Tide, the shipped theme nearest to the website's present cool grey; the default, Ledger, turns it brown. The website keeps its fonts.
2. Assumption: growth is accepted. A five-part trial without the font imports built 919,103 bytes of JavaScript and 125,913 of CSS, so the binary should grow about 0.3 MB.
3. Assumption: no text is reworded to satisfy the lint; the 9 dash findings in generated CLI pages stay as warnings.
4. Assumption: in CI, only the colour rules, the build and the tests block the pull request.

## Out of scope

- Enter and leave animation, a later change. A part's built-in motion comes with it.
- New data, sorting, a theme switch, or any filter besides the "Find a row" field of a table of more than 200 rows.
- A light landing page, a translated dashboard, `rhei audit`.

Approved: journey 2026-12-23T02:57:59Z (approval) — "clean plan review: round 6 approve, no open blocker (review 01MAGD0MRY3KYE9AGWDDW753JM)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAGD0MRY3KYE9AGWDDW753JM) (code tree b0c1e004c482f6ea0edd9e2275fd72de4232e3eb) (brief sha256:95466dee5df7ebc5259e1b9f9e0b6d73ceedf5ee8a45132f2f75d6b07c3c70c5)
