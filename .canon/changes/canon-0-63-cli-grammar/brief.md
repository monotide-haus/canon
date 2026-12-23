---
kind: feature
touches: []
---
# `workflows get` replaces `workflows show`, and `export` loses `-o`

Source: monotide-haus/canon#385.

## Intent

Every command of canon that reads one item by its id is called `get`, except one: `workflows show <ID>`. A user or an agent who knows the other groups types `workflows get` and is refused. `export` also has the only one-letter option of the whole command line, `-o` for `--output`. The CLI design check reports these two and nothing else, and they pass today only by an exemption that expires.

## Desired outcome

==**canon reads one item with `get` in every group, and every option has one spelling.**== The exemption file of the design check is empty.

## User flow

1. F1 A user runs `canon workflows get <ID>` → the workflow version is printed as `show` printed it → scripts read the same answer.
2. F2 A user runs `canon workflows show <ID>` → the call is refused as removed → ==**the refusal names `workflows get` with the same id.**==
3. F3 A user runs `canon export -o <file>` → the call is refused as removed → the refusal names `--output` → nothing is exported.

## Step detail

### F1 The new name

- `get` takes what `show` took, `--effective` included, and answers with the same fields and the same report name.
- Help, the role guides, the reference pages and the next steps canon prints say `get`.

### F2 The old name

- It is refused the way the other removed spellings are: exit 2, with the version that removed it.
- ==**It is not an alias.**==
- `canon migrate` rewrites the old words in the scripts it already rewrites for other removed commands.

### F3 The short option

- `--output` does what it did.
- The refusal of `--out`, an older spelling, no longer mentions `-o`.

## Acceptance

- F1: `workflows get` prints a version as written and, with `--effective`, its composed steps. Failure: an unknown id is refused as before.
- F2: ==**`workflows show` exits 2 and names `workflows get`.**== Failure: it prints no workflow.
- F3: `export -o` exits 2 and names `--output`, and writes no file. Failure: with `--output` the file is written.

## Questions and assumptions

- Decision: drop `-o`. It is the one short option, the design rules advise against one, `--output` exists, and no script or guide of this repository calls it. Rejected: keeping it, as the atip-2 work did; that needs a permanent exemption for one letter.
- Both removals break scripts, so they ship in a minor release, 0.63.0, with their rows in the CHANGELOG.

## Out of scope

- Other command names, options and answers.

## Materials

- [Change discipline](ARCHITECTURE.md#change-discipline): the sources, the guides and the generated tables change together, and historical records stay.

Approved: journey 2026-12-23T15:52:26Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHR8QWPSQ9KCAKHYH9ASD32)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHR8QWPSQ9KCAKHYH9ASD32) (code tree 7461f529ce7f450a8995ff58777aed37a96e3f0f) (brief sha256:937c42082e2441f79f81147f96423c5db825525b74d88906babe74d601f43d4f)
