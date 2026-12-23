---
name: canon
description: Checks Panel — the canon landing page and Starlight docs drawn in the native grammar of pull-request checks, coloured by the Tide theme of rhei-ui.
colors:
  background: "var(--background)"
  foreground: "var(--foreground)"
  card: "var(--card)"
  muted: "var(--muted)"
  muted-foreground: "var(--muted-foreground)"
  secondary: "var(--secondary)"
  accent: "var(--accent)"
  border: "var(--border)"
  input: "var(--input)"
  ring: "var(--ring)"
  primary: "var(--primary)"
  primary-foreground: "var(--primary-foreground)"
  sidebar: "var(--sidebar)"
  sidebar-primary: "var(--sidebar-primary)"
  success: "var(--success)"
  success-soft: "var(--success-soft)"
  success-ink: "var(--success-ink)"
  warning: "var(--warning)"
  warning-soft: "var(--warning-soft)"
  warning-ink: "var(--warning-ink)"
  destructive: "var(--destructive)"
  destructive-foreground: "var(--destructive-foreground)"
  destructive-soft: "var(--destructive-soft)"
  destructive-ink: "var(--destructive-ink)"
  stage: "var(--stage)"
typography:
  display:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, Apple SD Gothic Neo, Malgun Gothic, system-ui, sans-serif"
    fontSize: "calc(88 * var(--u))"
    fontWeight: 700
    lineHeight: "calc(92 * var(--u))"
    letterSpacing: "-0.03em"
  display-stacked:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "clamp(42px, 9.6vw, 84px)"
    fontWeight: 700
    lineHeight: 1.02
    letterSpacing: "-0.03em"
  headline:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "clamp(32px, 3.1vw, 50px)"
    fontWeight: 700
    lineHeight: 1.08
    letterSpacing: "-0.025em"
  title:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "21px"
    fontWeight: 650
    lineHeight: 1.25
    letterSpacing: "-0.01em"
  subtitle:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "20px"
    fontWeight: 650
    lineHeight: 1.3
    letterSpacing: "-0.01em"
  lead:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "18px"
    fontWeight: 400
    lineHeight: 1.6
  body:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "17px"
    fontWeight: 400
    lineHeight: 1.6
  row:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "16px"
    fontWeight: 650
    lineHeight: 1.3
  row-detail:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "15.5px"
    fontWeight: 400
    lineHeight: 1.5
  small:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.6
  label:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 600
    lineHeight: 1.3
  column-head:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "13.5px"
    fontWeight: 600
    lineHeight: 1.35
  wordmark:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "calc(43 * var(--u))"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "-0.03em"
  wordmark-stacked:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "28px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "-0.03em"
  wordmark-small:
    fontFamily: "Mona Sans Variable, Noto Sans KR Variable, system-ui, sans-serif"
    fontSize: "24px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "-0.03em"
  command:
    fontFamily: "Geist Mono Variable, ui-monospace, SFMono-Regular, Menlo, Noto Sans KR Variable, monospace"
    fontSize: "calc(26 * var(--u))"
    fontWeight: 400
    lineHeight: 1
  log:
    fontFamily: "Geist Mono Variable, ui-monospace, SFMono-Regular, Menlo, Noto Sans KR Variable, monospace"
    fontSize: "calc(18.5 * var(--u))"
    fontWeight: 400
    lineHeight: "calc(29 * var(--u))"
  log-stacked:
    fontFamily: "Geist Mono Variable, ui-monospace, SFMono-Regular, Menlo, Noto Sans KR Variable, monospace"
    fontSize: "12.5px"
    fontWeight: 400
    lineHeight: 1.65
  code:
    fontFamily: "Geist Mono Variable, ui-monospace, SFMono-Regular, Menlo, Noto Sans KR Variable, monospace"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.7
rounded:
  thread: "1px"
  xs: "4px"
  inline-code: "5px"
  sm: "6px"
  md: "10px"
  round: "50%"
  hero-log: "calc(7 * var(--u))"
  hero-field: "calc(9 * var(--u))"
  hero-panel: "calc(12 * var(--u))"
spacing:
  gutter: "calc(83 * var(--u))"
  gutter-stacked: "clamp(20px, 5vw, 40px)"
  section: "clamp(88px, 9vw, 144px)"
  footer: "clamp(96px, 10vw, 160px)"
  block: "40px"
  grid-gap: "24px"
  panel-inline: "22px"
  row-block: "16px"
  row-block-tight: "14px"
components:
  command-field:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    typography: "{typography.command}"
    rounded: "{rounded.hero-field}"
    height: "calc(97 * var(--u))"
  copy-button:
    backgroundColor: "{colors.secondary}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.hero-field}"
    padding: "0 calc(17 * var(--u))"
    height: "calc(57 * var(--u))"
  copy-button-hover:
    backgroundColor: "color-mix(in oklab, {colors.secondary}, {colors.foreground} 8%)"
  copy-button-copied:
    textColor: "{colors.success}"
  pr-panel:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.hero-panel}"
  merge-badge:
    backgroundColor: "{colors.destructive-soft}"
    textColor: "{colors.destructive-ink}"
    rounded: "{rounded.hero-field}"
    padding: "0 calc(16 * var(--u))"
    height: "calc(52 * var(--u))"
  check-row:
    textColor: "{colors.foreground}"
    padding: "0 calc(34 * var(--u)) 0 calc(32 * var(--u))"
    height: "calc(88 * var(--u))"
  check-log:
    backgroundColor: "{colors.background}"
    textColor: "{colors.foreground}"
    typography: "{typography.log}"
    rounded: "{rounded.hero-log}"
  timeline-badge:
    backgroundColor: "{colors.card}"
    textColor: "{colors.muted-foreground}"
    rounded: "{rounded.round}"
    size: "40px"
  timeline-badge-gate:
    backgroundColor: "{colors.destructive-soft}"
    textColor: "{colors.destructive}"
  matrix-panel:
    backgroundColor: "{colors.card}"
    textColor: "{colors.muted-foreground}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
  matrix-row-canon:
    backgroundColor: "color-mix(in oklab, {colors.foreground} 6%, {colors.card})"
  terminal:
    backgroundColor: "{colors.background}"
    textColor: "{colors.foreground}"
    typography: "{typography.code}"
    rounded: "{rounded.md}"
    padding: "20px 22px"
  summary-panel:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.md}"
    padding: "14px 22px"
  docs-list-row:
    textColor: "{colors.foreground}"
    padding: "16px 22px"
  docs-list-row-hover:
    backgroundColor: "color-mix(in oklab, {colors.foreground} 7%, transparent)"
  nav-link:
    textColor: "{colors.muted-foreground}"
  nav-link-hover:
    textColor: "{colors.foreground}"
  docs-aside:
    backgroundColor: "{colors.muted}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.md}"
  docs-table-head:
    backgroundColor: "{colors.muted}"
    textColor: "{colors.foreground}"
    padding: "0.6rem 0.85rem"
  docs-code-frame:
    backgroundColor: "{colors.card}"
    typography: "{typography.code}"
    rounded: "{rounded.md}"
---

# Design System: canon

## Overview

**Creative North Star: "The Checks Panel"**

canon is drawn as the screen its audience already trusts: a pull request whose checks block the merge. The landing page and the docs share one set of rhei-ui colour roles, panels with 1px edges, rows divided by horizontal rules, and state colours that always arrive with a word. Nothing is decorated; every surface is a panel, a row, a log, or a table, and the composition borrows its authority from the tooling engineers already read every day.

Density is that of a code-review screen, not a marketing page. The first viewport is a fixed composition (a three-line statement and an install command on the left, the pull-request panel on the right) scaled as one frame; everything after it is fluid sections of panels and tables at a comfortable reading measure. Emphasis comes from weight and from the single red verdict, never from a brand colour: the system has no accent hue of its own, only the colours of check states.

The docs (Starlight) are the same world in reading mode: Starlight's custom properties set to the same roles, code frames coloured by them, and light or dark as the reader's Starlight switch says. The landing page is dark only. The rejected Grid Manual world (warm paper, orange signal, twelve vertical column hairlines) does not survive anywhere.

**Key Characteristics:**
- Tide's neutrals: a cool slate page, cards and muted panels a step off it; depth by tone and 1px edges, not shadow.
- Horizontal row dividers and panel edges only; no vertical grid hairlines.
- Check-state colours (pass, fail, pending, waiting) are the only hues, and each is paired with a word or an icon.
- Mona Sans bold for statements and UI; Geist Mono for commands, logs, and code.
- One orchestrated motion: the checks resolve, the gate log arrives, the Merge blocked badge answers once.
- The first viewport scales as a single 1774px frame down to 1100px, then stacks.

## Colors

canon has no colour of its own. Every colour on the site is a role of the Tide theme of `@rhodeve/rhei-ui` (`themes/tide.css`), or a `color-mix` of roles. The theme holds the values: light on `:root`, dark on `.dark`. Only the theme's colours are imported, not `rhei.css`, so the site keeps its own fonts, radii and type.

### Where the colours are set
- `themes/tide.css`: the values. Nothing in the site restates one.
- `src/styles/starlight.css`: Starlight's `--sl-*` names, each set to a role, and nothing else. It is the one file waived from `global-component-token`, because those names are Starlight's interface (`design-waivers.json`, dated).
- `src/styles/theme.css` and `landing.css`: element rules that read roles, or `--sl-*` names in the docs.

### Scheme
- **Landing:** dark only; `<html class="dark">`, and the browser's theme colour is read from the theme's dark `background`.
- **Docs:** Starlight's switch (light, dark, auto) decides. `ThemeProvider.astro` inlines `scheme-class.js` after Starlight's own head script, which sets the `dark` class from `data-theme` before the first paint and follows every later change. Expressive Code's two themes follow the same class (github-light-default, github-dark-default).

### Primary
- **Gate Red** (destructive): the failing check's dot (`destructive`); the edge of its log (`destructive` mixed 45% with Border); the Merge blocked badge (`destructive-ink` text on `destructive-soft`); the gate event's badge (`destructive` icon on `destructive-soft`); the ring in the badge pulse; and danger asides (`destructive-soft` ground, `destructive-ink` title). It is the one verdict on the first viewport.
- **Passed Green** (success): passed check dots, "Yes" capability cells, the check marks in what canon proves, the Copy button's copied state, and tip aside titles (`success-ink`).
- **Pending Amber** (warning): "Partial" capability cells, the ring a check dot resolves from, and caution asides (`warning-soft` ground, `warning-ink` title). Its hue stands well apart from Gate Red.
- **Waiting Grey** (`muted-foreground` at 60%): the dot of a check that has not run (deploy).

### Neutral
- **Ground** (background): page background on landing and docs, the expanded check log, the terminal blocks.
- **Card** (card): every landing panel surface (command field, PR panel, comparison scroll region, proves/doesn't panels, docs file list) and the docs' code frames.
- **Muted** (muted): the docs' table header, aside, card and search ground; inline code.
- **Sidebar** (sidebar): the docs sidebar; `sidebar-accent` fills the current page.
- **Secondary** (secondary): the Copy button's fill.
- **Hover wash** (`foreground` at 7%): docs-list rows and the gate row.
- **Canon Row Tint** (foreground mixed 6% into card): the canon row in the comparison table.
- **Border** (border): panel edges, header rules and row dividers. There is one line tone.
- **Control Edge** (input): the edge of something to press or type in, the theme's control edge (Starlight's `--sl-color-gray-4`); `muted-foreground` on hover.
- **Text** (foreground): primary text, headings, emphasis, log and terminal text.
- **Secondary Text** (muted-foreground): leads, descriptions, notes, column heads, landing nav links, "No" and "Not documented" cells.
- **Focus** (ring): the focus outline, the theme's teal.
- **Primary** (primary): only Starlight's accent fill (`--sl-color-bg-accent`, its announcement banner, which the site does not show today). The theme may make it an accent hue, so nothing that is not a main action reads it.
- **Stage** (stage): the black that shadows and the modal veil are mixed from, in both schemes.

### Named Rules
**The Role Only Rule.** No colour literal and no colour name of canon's own, in any style or script. A new need is met by a role or a `color-mix` of roles; `rhei lint` (`bun run check`) fails on `color-oklch` and `global-roles-only`.

**The Word Beside the Colour Rule.** A state colour never stands alone. Every dot, ring, or tint sits beside its word ("passed", "waiting", "Merge blocked", "Yes", "Partial", "No", "Not documented") or a distinct icon shape, so the panel reads the same in greyscale.

**The No Brand Accent Rule.** canon adds no accent hue. Links and the current page use the text and grey roles; red, green, and amber appear only where they report a check state; the theme's teal marks focus.

**The Tint Not Stripe Rule.** A highlighted row (the canon row in the comparison) is a full-row background tint. Never a coloured side stripe or a thick left border.

## Typography

**Display Font:** Mona Sans Variable (with Noto Sans KR Variable, Apple SD Gothic Neo, Malgun Gothic, system-ui)
**Body Font:** Mona Sans Variable (same stack)
**Label/Mono Font:** Geist Mono Variable (with ui-monospace, SFMono-Regular, Menlo, Noto Sans KR Variable)

**Character:** Mona Sans at 700 makes the statements feel like GitHub's own interface speaking plainly; Geist Mono carries anything a terminal would print. Korean falls back to Noto Sans KR in both stacks, and Korean docs prose uses keep-all line breaking.

### Hierarchy
- **Display** (700, scaled 88 units on a 92-unit line, -0.03em): the three-line hero statement only. Stacked below 1100px it becomes the fluid `display-stacked` role.
- **Headline** (700, clamp 32px–50px, 1.08, -0.025em, balanced wrap): section headings.
- **Title** (650, 21px, 1.25): timeline event names. **Subtitle** (650, 20px, 1.3): sub-headings inside a section.
- **Lead** (400, 18px, 1.6, max 62ch, secondary text): the sentence under a section heading.
- **Body** (400, 17px, 1.6, max 62ch): landing prose; docs prose runs at Starlight's size with a 1.7 line height.
- **Row** (650, 16px, 1.3): the tool names heading comparison rows and the stacked nav. **Row Detail** (15.5px, 1.5): docs-list descriptions and stacked check rows. **Small** (15px): footer, flow path, stacked command and badge text.
- **Label** (600, 14px, 1.3): capability-cell state words and table body. **Column Head** (600, 13.5px, 1.35, secondary text): comparison column headings.
- **Wordmark** (700, -0.03em): scaled 43 units in the hero header, 28px stacked (`wordmark-stacked`), 24px (1.5rem) in the landing footer and the docs header (`wordmark-small`).
- **Command / Log / Code** (Geist Mono 400): the install command (scaled 26 units), the check log (scaled 18.5 units on 29, 12.5px stacked), and terminal and docs code (14px, 1.7).

### Named Rules
**The Weight Not Size Rule.** Hierarchy inside panels is carried by weight (600–700 for names, 400 for summaries) and by text grey, not by extra sizes. Headings use 650 or 700; nothing uses a light weight.

**The Mono Means Machine Rule.** Geist Mono is reserved for what a machine reads or prints: commands, logs, paths, code. Never for headings or decoration.

## Layout

The first viewport is one frame laid out in a single unit, `--u = min(1px, 100vw / 1774)`: a 1774px-wide composition that scales down proportionally with the viewport and never above 1:1. The header is 110 units tall; the hero is a two-column grid (771 + 824 units, 69-unit gap, minimum height 777 units) with the statement and command field on the left and the PR panel on the right. Every hero size, gap, radius, and stroke is expressed in units so the composition keeps the approved comp's proportions from 1774px down to 1100px.

At 1099px and below the frame stacks: one column, the gutter becomes `gutter-stacked`, and hero values switch to fixed pixel sizes. At 560px and below the Copy label collapses to its icon (the label stays for screen readers), check summaries wrap under the check name, and the footer becomes a single column.

After the first viewport, sections are fluid: a 1774px maximum width with the page gutter, `section` padding above each, and `block` spacing between a heading and its content. The flow section is a 5:7 two-column grid with a sticky heading; the comparison, quick start, proves/doesn't, and docs list are full-measure panels. Prose holds to about 62ch.

**The Rows Not Columns Rule.** Lines run horizontally: panel edges and the dividers between rows. There are no vertical grid hairlines or column rules anywhere, including inside tables. The only vertical strokes are the 2px thread joining timeline badges (beside the text, never through it) and the 1px divider inside the command field before Copy.

**The Real Table Rule.** The comparison is a real `<table>` at every width: inside a labelled, focusable scroll region, with a minimum width (1220px, 1100px stacked) and a sticky first column of tool names. It never reflows into cards.

## Elevation & Depth

The system is flat. Depth is tonal (ground, then card or muted) and every panel is bounded by a 1px edge. Shadows appear only where an edge needs to read over moving content or as a state answer.

### Shadow Vocabulary
- **Sticky column edge** (`box-shadow: 10px 0 14px -10px` in Stage at 90%): the comparison's sticky first column when stacked, so scrolled cells pass beneath it.
- **Badge pulse** (`box-shadow: 0 0 0 0 → 0 0 0 calc(12 * var(--u))` in Gate Red at 55% fading to none): the Merge blocked badge's single answer during the opening motion.
- **Docs overlays** (`--sl-shadow-sm/md/lg`: `0 1px 2px`, `0 8px 24px`, `0 16px 40px` in Stage, 8–16% in light and 40–60% in dark): Starlight's search dialog and menus only. Docs cards, pagination links, and code frames carry no shadow.

### Named Rules
**The Edge Before Shadow Rule.** A surface separates from the ground with a tone step and a 1px border. A shadow is never the primary separator.

## Shapes

Corners are gently rounded and consistent: the small radius (sm) for controls, inline chips, the docs search field, and sidebar links; the medium radius (md) for every panel, table, aside, card, terminal, and Expressive Code frame. In the scaled first viewport the radii scale too: the log inset (hero-log), the command field, Copy button, and Merge blocked badge (hero-field), and the PR panel (hero-panel). Status dots and timeline badges are full circles; the focus ring and docs kbd use the extra-small radius; threads are 2px wide with 1px rounding.

Panels clip their contents (`overflow: hidden`) so row hovers and the first header cell follow the corner. Tables use separated borders with zero spacing so the outer radius holds.

## Components

### Command Field and Copy Button
The primary action: the install command printed as a terminal line inside a panel field.
- **Shape:** the hero-field radius on the field and the button; the field is a two-column grid (command, then Copy) with a 1px vertical divider owned by the field.
- **Field:** Card ground, a 1px Border edge, Text in Geist Mono with a `$ ` prompt that is hidden from assistive tech. The command scrolls horizontally rather than wrapping.
- **Copy button:** Mona Sans 500 with a stroked copy icon on a Secondary fill with a Control Edge and a 1px outer ring of Ground; hover lightens the fill and edge (150ms ease-out). On copy the label cross-fades to the localized "Copied" (both words share one cell, so the width holds), the text and border turn Passed Green, and a live region announces it; it resets after 1.6s.
- **Stacked:** 60px tall field, 40px button; at 560px and below the label is visually hidden and the icon remains.

### PR Panel
The hero's signature: a pull request `agent/feat-cart → main` with four checks, merge blocked.
- **Container:** Card ground, 1px Border edge, hero-panel radius, clipped.
- **Branch line:** Mona Sans 650 with a stroked arrow icon between head and base, a 1px rule below.
- **Merge blocked badge:** `destructive-ink` 600 text on a `destructive-soft` ground, no border, hero-field radius; the word is the state. It is a status and never looks like a button.
- **Check rows:** a status dot (Passed Green, Gate Red, or Waiting Grey), the check name in 600, an em dash, and the summary in secondary text. Rows are separated by a 1px rule. Only the canon gate row is a real `<details>` that toggles; its hover is the Hover wash, and it alone has a chevron, which rotates 180° when open.
- **Expanded log:** an inset well inside the row (Ground, a 1px edge of `destructive` mixed 45% with Border, hero-log radius), Geist Mono log lines with hanging indent, ending in `exit 1`.

### Timeline Item
The loop rendered as a pull-request timeline of six events.
- **Badge:** a 40px circle on Card with a 1px border and a 16px stroked icon (1.4 stroke) in secondary text. The gate event's badge has a `destructive` icon on `destructive-soft`, with a `destructive` border at 55%.
- **Thread:** a 2px Border line joining one badge to the next, rounded 1px, beside the text.
- **Body:** Title-role name linking its doc (underline on hover), then secondary-text lines at 62ch.

### Capability-Matrix Cell
One tool × capability judgement in the comparison table.
- **Container:** the table sits in a Card scroll region with a 1px edge and the md radius; rows divide with Border.
- **Cell:** a 16px circle icon plus the state word in Label type: check and Passed Green for "Yes", half-filled circle and Pending Amber for "Partial", cross and secondary text for "No", dashed circle and secondary text for "Not documented". Under it a note linked to the primary source, with a dotted underline that turns solid on hover; the source name is also given to screen readers.
- **canon row:** tinted with the Canon Row Tint across every cell including the sticky header cell.

### Terminal Panel
The 60-second demo and the any-repo commands as run logs.
- **Style:** Ground fill, 1px Border, md radius, 20px × 22px padding, Geist Mono 14px at 1.7 in Text; lines never wrap and the panel scrolls horizontally. Shell comments are secondary text.

### Check-Summary Panel
Two panels side by side: what canon proves and what it does not.
- **Style:** Card ground, 1px Border, md radius, clipped; a lead line in 650 under a 1px rule, then rows separated by Border at 14px × 22px.
- **Icons:** a stroked check in Passed Green for proven items; a slashed circle in secondary text for what is not proven (its item text is secondary too). Stacks to one column below 1100px.

### Docs File List
The docs index as a repository file list.
- **Style:** Card ground, 1px Border, md radius; each row is a link with the title (650, 17px), the description (Row Detail, secondary text), and a chevron icon, at 16px × 22px. Rows divide with Border.
- **Hover:** the row fills with Accent (140ms ease-out) and the title underlines.
- **Stacked:** the description drops under the title; the chevron spans both lines.

### Navigation
- **Landing header:** wordmark at top left, nav (Docs, CLI, Concepts, GitHub) at top right in secondary text, no underline at rest; hover turns Text with a 1px underline. Sizes scale with the frame, then 16px stacked and 15px at 560px.
- **Docs header:** a 1px Border rule below; the wordmark site title at 700; from 50rem up the search field on Muted with a Control Edge and sm radius, hover lifting the edge and text. Below 50rem search and menu are two plain icon buttons.
- **Docs sidebar:** on Sidebar, links with the sm radius; the current page on `sidebar-accent` in Text at 600; group labels at 650. No vertical rule between the sidebar or table of contents and the content.

### Docs Aside, Table, and Code Frames
- **Aside:** a bordered panel (Muted ground, 1px Border, md radius); the state lives in the title colour and word (note in Text, tip in `success-ink`). Caution and danger add their soft ground, mixed half into the page, and a border mixed 45% toward their state colour.
- **Table:** separated borders with zero spacing, a 1px Border edge, md radius; the header row on Muted at 650; rows divide with Border only; no zebra striping; first-column inline code never wraps.
- **Headings:** h2 opens a section under a Border rule, as a README does.
- **Code frames:** Expressive Code with github-light-default and github-dark-default for syntax, the md radius, a 1px Border edge, Card ground, Geist Mono at 0.875rem on 1.7, no frame shadow, no tab indicator, no title-bar dots; untitled terminal frames drop their header entirely.

## Do's and Don'ts

### Do:
- **Do** draw every new surface from the pull-request vocabulary: panels with a 1px edge, rows divided by horizontal rules, logs in an inset well.
- **Do** pair every state colour with its word or a distinct icon shape (The Word Beside the Colour Rule).
- **Do** keep the comparison a real `<table>` in a labelled scroll region with a sticky first column at every width.
- **Do** express first-viewport sizes in `--u` units so the composition scales as one frame down to 1100px, and stack at 1099px and below.
- **Do** keep motion that plays on its own to the one orchestrated sequence (checks resolve on 300ms steps with a 520ms ease-out-expo pop, the gate log arrives, the badge pulses once) and only under `prefers-reduced-motion: no-preference`; every word is visible from the first frame.
- **Do** move what a reader opens, closes or changes by the design system's motion (`src/styles/motion.css`): it arrives in 250ms, leaves in 150ms and glides in 300ms; with reduced motion it only fades (150ms).
- **Do** colour with rhei-ui roles, and map any new Starlight name in `starlight.css`; `bun run check` fails on a colour literal.

### Don't:
- **Don't** draw vertical grid hairlines or column rules; the rejected Grid Manual world is gone (The Rows Not Columns Rule).
- **Don't** introduce a brand accent hue or use red, green, or amber for anything other than a check state.
- **Don't** mark a highlighted row with a coloured side stripe; tint the whole row.
- **Don't** reflow the comparison into cards on small screens.
- **Don't** use Geist Mono for headings or decorative labels.
- **Don't** separate surfaces with drop shadows; use a tone step and a 1px edge.
- **Don't** write a hex, `rgb()`, `hsl()` or `oklch()` value, or name a colour variable of canon's own.
