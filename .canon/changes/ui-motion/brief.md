---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "six flows on two sites, each with its failure path"
---
# Nothing on the dashboard or the website appears, leaves or moves in one frame

## Intent

Both web pages stand on the rhei-ui design system, and most of what changes on them still changes in one frame.

- **Dashboard.** The six panels replace the loading picture at once, and the page jumps by their height. After an approval the approved briefs vanish, a notice pushes the page down, and the cards below jump. An error under the form does the same. Going from Panels to Briefs shows an empty page in between.
- **Website.** The check log on the landing page opens and closes at once, and "Copy" turns into "Copied" at once. In the docs, the search window, the phone menu and the "On this page" list have no motion, and each page replaces the one before it with a plain load.

A reader loses their place, and cannot see what an approval changed.

## Desired outcome

==**Whatever appears fades in, whatever leaves fades out where it stood, and whatever changes place glides there.**==

| Motion | Time | Use |
|---|---|---|
| Arrive | 250 ms | Something new: it fades in, and may rise 8 px |
| Leave | 150 ms | Something that goes: it only fades |
| Move | 300 ms | What stays and gets another place or height |
| Fade | 150 ms | All three, for a reader who asks for reduced motion: nothing moves |

These are the design system's own times and curves. The dashboard uses the system's parts for them. The website has no React and uses the system's variables in CSS.

What is on a page when it is first drawn is there at once, without an entrance. No text changes, and no number or action waits for a motion to end.

## User flow

==**Each flow does what it does today; only the way things come, go and move is new.**==

- F1: A user opens Panels and sees loading give way to the banner and the six panels, or to the reason there are none.
- F2: A user turns a long table's pages or looks for a row, and the rows change in place.
- F3: An approver approves briefs and sees which left, what was recorded, and where the rest went.
- F4: A user goes between Panels and Briefs without an empty page between them.
- F5: A reader of the docs moves between pages and opens the menu, the search, a list or a group.
- F6: A visitor on the landing page copies the command and opens or closes the check log.

## Step detail

==**What leaves takes no press and no focus, and a screen reader does not read it.**==

### F1 Panels

Step 1: The banner's states replace one another in place, and its height glides. The banner is never hidden while it applies: the new state is in the page from the first frame of the change.

Step 2: The panels fade in where the loading picture stood. A screen reader meets them once.

Step 3 (failure): When the snapshot cannot be read, or there is none, the loading picture leaves, no panel is drawn, and the error is announced once.

### F2 Long tables

Step 1: A page turn fades the old rows out and the new rows in at the same place. A last page with fewer rows glides the table's height, and the page controls with it.

Step 2: While the reader types in "Find a row", the rows that stay glide to their places, and the others fade. When no row stays, the change is that of a page turn. The field keeps the focus and every typed letter.

Step 3 (failure): When no row matches, the table's sentence takes the rows' place by the same motion, and clearing the field brings the rows back by it.

### F3 Briefs

Step 1: "Loading briefs…" gives way to the briefs, or to the error, in place.

Step 2: After an approval, the approved cards and their lines in the list at the top fade out where they stood. Then the remaining ones glide up. The notice opens its own room at the top.

Step 3: When the last brief is approved, the form and the list leave together, and the sentence that no brief waits arrives in their place. The focus goes to the notice and stays there after the motion.

Step 4 (failure): A refused or failed request opens its message under the form. On the next try the message leaves with its words still in it. The "Refused" mark fades in beside the brief's name, and the card's red edge fades in with it.

### F4 Between the two dashboard pages

Step 1: The header stands still and the content cross-fades. The address keeps its snapshot.

Step 2 (failure): A browser without transitions between pages loads the page as it does today.

### F5 Docs

Step 1: Going to another page keeps the header and the sidebar still and cross-fades the article.

Step 2: The search window, the phone menu and the "On this page" list fade in and out, and what they dim behind them fades too. Escape, a press outside and the button close them with the same motion.

Step 3: A disclosure in an article or in the sidebar glides open and closed.

Step 4 (failure): In a browser that lacks one of these CSS features, the same thing opens at once and works as today.

### F6 Landing page

Step 1: The check log glides open and closed, and its arrow turns as today.

Step 2: "Copy" and "Copied" cross-fade in a button that keeps its width in both languages.

Step 3 (failure): When the browser refuses the clipboard, the button stays as it is.

## Acceptance

==**A recording of every step, frame by frame, shows nothing that is absent in one frame and whole in the next, and nothing that jumps.**==

- F1: opening Panels with six filled tables shows frames between loading and the panels. Failure: with an unreadable snapshot the error is announced once and no panel is drawn.
- F2: a turn to the last page and a typed search each show frames in between, and the page controls glide. Failure: a search without a match shows its sentence, and clearing it brings page 1 back.
- F3: approving one of three briefs, then the other two, shows each card leave and the rest glide, and afterwards the focus is on the notice. Failure: a refusal, then a second refusal, shows each message open with its own words.
- F4: a recording from Panels to Briefs and back has no empty frame, and Panels reads the live snapshot again. Failure: with page transitions unsupported, both links still work.
- F5: page change, search, menu, "On this page" and a disclosure each show frames in between, opening and closing. Failure: with the CSS features unsupported each still opens and closes.
- F6: the log and the copy button show frames in between. Failure: a refused clipboard leaves "Copy".
- Every flow: with reduced motion nothing glides and everything still fades. Every existing test passes.
- Speed: the panels page with 3,000 tasks is ready no more than 100 ms later than before, by the median of ten loads. The pull request lists the built sizes before and after.

## Questions and assumptions

1. Assumption: the light and dark switch stays a change in one frame. Nothing appears or leaves there, and fading every colour of a long page costs frames.
2. Assumption: a column's explanation and "Raw brief" already open and close with the design system's own motion. They are only checked.
3. Assumption: a text that is counted anew, such as the number of selected briefs, changes in place as text. The line that says what Approve still needs comes and goes, so it fades.
4. Assumption: a defect of a design system part found here is reported there. The dashboard does not carry a copy of the part.

## Out of scope

- Any new colour, word, control or layout.
- Motion that plays on its own, on the first drawing of a page or while scrolling. The landing page keeps the one it has.
- More than a cross-fade between the landing page and the docs.
