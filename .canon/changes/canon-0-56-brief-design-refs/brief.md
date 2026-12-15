---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "config keys, frontmatter keys and finding ids are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "config keys, frontmatter keys and finding ids are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "config keys, frontmatter keys and finding ids are the spelling of what this change adds"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the items are independent; no single one is the key"
---
# A brief can be required to cite its design anchor, module and imported code

Source: journey via secretariat, 2026-12-15 (thread 002c7b3d, message 4e072e1a item 3: 「설계대로 하라고 했잖아」, 「내가 아키텍처 기획 린트도 하라고 했지」; pelago packages merged outside the design's module structure). canon `7e38a2252` `crates/canon-cli/src/brief_check.rs`, `crates/canon-ingest/src/brief.rs`.

## Intent

A team that keeps a design document wants every brief to say which part of the design it builds, where in the module map the code goes, and which existing code it brings over. Today `canon briefs check` checks a brief's structure and prose but not whether it is tied to the design, so work starts in a place the design never gave it and nobody sees until the code review. A repo needs to make those three citations a blocker, configured once, with the anchors checked against the files.

## Desired outcome

==**With `briefs.require_refs` in `canon.yaml`, `canon briefs check` reports a blocker for a brief that does not cite an existing design anchor, a module from the map, and its imported code or `none`.**==
- `canon.yaml` takes `briefs.require_refs` with three optional parts: `design` (`paths` globs, `anchor` default `false`), `modules` (`map`: a file and anchor whose fenced `yaml` block lists the modules), and `imports` (`required` default `true`). Absent, nothing changes. The check applies to `kind: feature` briefs; `kind: chore` briefs are exempt.
- `design`: the brief's `Source:` line or its `## Materials` section must link at least one file matching `paths`, as a markdown link `[text](path#anchor)` or a bare `path#anchor` token. With `anchor: true` the link carries `#anchor` and that anchor exists in the file (an explicit `{#id}`, an `<a id>`, or a GitHub-style heading slug). Missing or broken: blocker `brief.design-ref`, naming the link. `## Materials` becomes a recognised optional trailing section.
- `modules`: the brief's frontmatter `modules:` lists one or more names, each a module in the map's YAML block. Missing or unknown: blocker `brief.module-place`, naming the unknown name and the map.
- `imports`: the frontmatter `imports:` is a non-empty list of `<repo>@<sha>:<path>` strings (`<sha>` at least 7 lowercase hex characters), or the mapping `{ none: "<one-line reason>" }`. Missing, empty, a bare `none`, or an empty reason: blocker `brief.imports`. canon does not read the other repository.
- The three findings are whole-brief findings, waived with `section: brief` in `waive:`, and `modules` and `imports` join the allowed frontmatter keys. Like the other `brief.*` blockers, they also stop `canon briefs approve`.
- On an approved, unedited brief the check never blocks: missing citations are skipped, so briefs approved before the setting stay clean, and a cited anchor or module that later disappears is an advisory. Editing the brief voids its approval and turns every configured blocker back on.

## User flow

1. F1 A team adds `briefs.require_refs` to `canon.yaml` → a new brief without the three citations has blockers.
2. F2 The planner adds the design link, `modules:` and `imports:` → `canon briefs check` is clean.
3. F3 A design anchor is renamed later → the next `canon briefs check` of an unapproved or edited brief reports the broken link.

## Step detail

### F1 Setting
The section is validated when read: an unknown key, an empty `paths` list, or a `map` whose file or anchor does not exist fails with `CONFIG_INVALID` naming the key, so a typo fails closed.

### F2 Citations

The module map is read from the first fenced `yaml` block after the anchor. Module names are its `modules[].name` (or the map's top-level keys when it is a mapping of names); the brief's `modules:` matches by name.

### F3 Drift
Anchors are checked at every `canon briefs check`, so renaming an anchor shows on the briefs that cite it: a blocker on an unapproved or edited brief, an advisory on an approved, unedited one.

## Acceptance
- F1 Scenario: with all three parts set, a brief with none of the citations reports `brief.design-ref`, `brief.module-place` and `brief.imports` as blockers, and `canon briefs approve` refuses it. Failure path: `briefs.require_refs.modules.map` naming a missing anchor fails with `CONFIG_INVALID` naming the key.
- F1 Scenario: with no `briefs.require_refs`, or on a `kind: chore` brief, none of the three is reported.
- F2 Scenario: a brief linking `docs/design/x.md#layer` (anchor present), `modules: [records]` (in the map) and `imports: { none: "greenfield; no donor code" }` is clean. Failure path: `modules: [recrods]` reports `brief.module-place` naming `recrods`.
- F2 Scenario: `imports: [forca@abc1234:packages/launcher]` passes. Failure path: `imports: none` and `imports: { none: "" }` report `brief.imports`.
- F3 Scenario: after the cited anchor is removed from the design file, an unapproved brief reports `brief.design-ref` as a blocker and an approved, unedited one reports it as an advisory. Failure path: an approved brief with no `modules:` stays clean until it is edited, then reports `brief.module-place`.

## Questions and assumptions

- Assumption: the citations live where briefs already put sources (`Source:`, `## Materials`) and in frontmatter, so no new required section is needed.
- Assumption: pelago's map is `docs/design/pelago/spec/architecture.md#module-structure`, whose yaml block already exists.

## Out of scope

- Checking that the code is placed where `modules:` says; that is the repository's architecture lint (pelago's effect-ts layers and effectrum tracer).
- Reading other repositories to check `imports:`.

## Materials

- Read: `crates/canon-cli/src/brief_check.rs` (rules, waive list, frontmatter), `crates/canon-ingest/src/brief.rs` (sections, `Source:` line), `crates/canon-cli/src/language.rs` (`declared_from_yaml`, how canon.yaml keys are read), `canon/skills/reference/brief-polish.md`.

Approved: journey 2026-12-15T06:53:41Z — "clean plan review: round 2 approve, no open blocker (review 01M9W7FQE4YK3JK6NE5W4AF915)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9W7FQE4YK3JK6NE5W4AF915) (code tree a887fde3c5c0f76c7297a67fe0ed817d3cf707e7) (brief sha256:df2737edd7e48393402f888f27502d3bac7f83110cbae640a90e12ada6c1a778)
