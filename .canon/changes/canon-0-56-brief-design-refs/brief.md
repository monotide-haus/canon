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

- `canon.yaml` takes `briefs.require_refs` with three optional parts: `design` (`paths` globs, `anchor: true`), `modules` (`map`: a file and anchor whose fenced `yaml` block lists the modules), and `imports` (`required: true`). Absent, nothing changes.
- `design`: the brief's `Source:` line or Materials section must link at least one file matching `paths`; with `anchor: true` the link carries `#anchor` and that anchor exists in the file (an explicit `{#id}`, an `<a id>`, or a heading slug). Missing or broken: blocker `brief.design-ref`, naming the link.
- `modules`: the brief's frontmatter `modules:` lists one or more names, each a module in the map's YAML block. Missing or unknown: blocker `brief.module-place`, naming the unknown name and the map.
- `imports`: the frontmatter `imports:` lists `<repo>@<sha>:<path>` entries, or is `none` with a `reason`. Missing or empty: blocker `brief.imports`. canon does not read the other repository.
- The rule ids join the waive list like the others, so a brief can waive one with a reason a reviewer reads.
- A brief approved before the setting existed is not re-judged; a brief edited after its approval is.

## User flow

1. F1 A team adds `briefs.require_refs` to `canon.yaml` → a new brief without the three citations has blockers.
2. F2 The planner adds the design link, `modules:` and `imports:` → `canon briefs check` is clean.
3. F3 A design anchor is renamed later → the next `canon briefs check` of an unapproved or edited brief reports the broken link.

## Step detail

### F1 Setting

The section is validated when read: an unknown key or a `map` whose file or anchor does not exist is a config error naming the key, so a typo fails closed.

### F2 Citations

The module map is read from the first fenced `yaml` block after the anchor. Module names are its `modules[].name` (or the map's top-level keys when it is a mapping of names); the brief's `modules:` matches by name.

### F3 Drift

Anchors are checked at every `canon briefs check`, so renaming an anchor shows on the briefs that cite it. An approved, unedited brief reports it as an advisory, not a blocker.

## Acceptance

- F1 Scenario: with all three parts set, a brief with none of the citations reports `brief.design-ref`, `brief.module-place` and `brief.imports` as blockers. Failure path: with no `briefs.require_refs`, the same brief has none of them.
- F2 Scenario: a brief linking `docs/design/x.md#layer` (anchor present), `modules: [records]` (in the map) and `imports: none` with a reason is clean. Failure path: `modules: [recrods]` reports `brief.module-place` naming `recrods`.
- F2 Scenario: `imports: [forca@abc1234:packages/launcher]` passes; `imports: none` with no reason reports `brief.imports`.
- F3 Scenario: after the cited anchor is removed from the design file, an unapproved brief reports `brief.design-ref` as a blocker and an approved one reports it as an advisory.
- F1 Scenario: `briefs.require_refs.modules.map` naming a missing anchor is a config error naming the key.

## Questions and assumptions

- Assumption: the citations live where briefs already put sources (`Source:`, Materials) and in frontmatter, so no new section heading is needed.
- Assumption: pelago's map is `docs/design/pelago/spec/architecture.md#module-structure`, whose yaml block already exists.

## Out of scope

- Checking that the code is placed where `modules:` says; that is the repository's architecture lint (pelago's effect-ts layers and effectrum tracer).
- Reading other repositories to check `imports:`.

## Materials

- Read: `crates/canon-cli/src/brief_check.rs` (rules, waive list, frontmatter), `crates/canon-ingest/src/brief.rs` (sections, `Source:` line), `crates/canon-cli/src/language.rs` (`declared_from_yaml`, how canon.yaml keys are read), `canon/skills/reference/brief-polish.md`.
