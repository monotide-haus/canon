---
kind: feature
touches: []
---
# A design path that matches no file is said

Source: monotide-haus/canon#402.

## Intent

A repository can require every feature brief to link a design file, and lists the files by path patterns. canon does not expand `{a,b}`. A pattern with braces is accepted, matches nothing, and every brief with a correct link is then refused as having no link. The message points at the brief, so the author looks in the wrong place.

## Desired outcome

==**canon says which configured pattern matches no file.**== Nothing that passes today is refused.

## User flow

1. F1 An author checks or approves a feature brief → canon warns about each design path that matches no tracked file → ==**the owner sees which line of the configuration to fix.**==
2. F2 A brief with a link is refused as having none, and a configured path holds braces → the message says braces are not expanded → the owner writes each alternative as its own path.

## Step detail

### F1 The warning

- It reads the design paths that apply to the brief: the common block and each conditional block that matches.
- A path that matches no tracked file is named in an advisory finding. It blocks nothing and can be waived like any advisory.
- An approved brief that is not edited draws it too.
- Without git, or outside a work tree, nothing is said.

### F2 The refusal

- The missing-link finding adds one sentence when a design path holds `{`: canon does not expand braces.
- ==**What is refused does not change.**==

## Acceptance

- F1: ==**a pattern that matches no tracked file is named.**== Failure: a pattern that matches a tracked file is not.
- F2: the refusal of a brace pattern says braces are not expanded. Failure: without braces the sentence is absent.

## Questions and assumptions

- Decision: a warning. Rejected: refusing the configuration, since no incident asks for a new refusal and a path may name a folder that is still empty.
- Decision: no brace syntax.

## Out of scope

- Other path patterns of `canon.yaml`.

## Materials

- [Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence): a missing link stays visible, with its cause.

Approved: journey 2026-12-23T15:06:27Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHP6BYV4PSASWZ5G6VR8NP0)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHP6BYV4PSASWZ5G6VR8NP0) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:bfde68fb151b9ca8e01b889accda8ab172dae9b17f8a37dc758769a14c71e6c9)
