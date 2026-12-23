---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: intent, reason: "setting names and refusal codes the user types or reads, listed on the User names line" }
  - { rule: prose.code-citation, section: detail, reason: "setting names and refusal codes the user types or reads, listed on the User names line" }
  - { rule: prose.code-citation, section: acceptance, reason: "setting names and refusal codes the user types or reads, listed on the User names line" }
  - { rule: prose.code-citation, section: questions, reason: "setting names and refusal codes the user types or reads, listed on the User names line" }
---
# An artifact step can name a JSON Schema

Source: `monotide-haus/canon#332`.

## Intent

- For `artifact` evidence, canon accepts a file inside the repository and records its digest. A step can list `requiredKeys`; each must then hold a non-empty value.
- A workflow cannot say which values are acceptable. A review receipt that names an outdated rubric passes.

## Desired outcome

==**A step can name a JSON Schema, an artifact that does not match it is refused, and the schema of a locked version cannot change.**==

A step that names no schema behaves as before.

## User flow

- F1: ==**A workflow author names a schema in a new version → checks and locks it → the schema belongs to that version.**==
- F2: An agent records a step or a verification with an artifact → the artifact is accepted, or refused with the place that fails.
- F3: A reader runs `canon gate check` → sees a recorded artifact that does not match its step.

## Step detail

User names: `evidence.schema`, `requiredKeys`, `rubric.version`, `WORKFLOW_LOCK_CONFLICT`, `WORKFLOW_CHANGED`, `WORKFLOW_EVIDENCE_INVALID`, `WORKFLOW_EVIDENCE_SCHEMA`.

### F1 Define

Step 1: `evidence.schema` is the path of a JSON Schema (draft 2020-12) file, relative to the repository root. It is allowed where the kind is `artifact`, on a step and on its verification.

Step 2 (failure): `canon workflows check` reports a problem at that field, and the version cannot be locked, when:

- the kind is not `artifact`;
- the path is absolute, leaves the repository, or names no readable file;
- the file is not a valid draft 2020-12 schema in JSON, or declares another dialect;
- the schema refers to anything outside its own file.

Step 3: `canon workflows lock` locks the version together with the bytes of its schemas.

Step 4 (failure): A schema edited or removed after the lock counts as a changed version (`WORKFLOW_LOCK_CONFLICT`, reason `WORKFLOW_CHANGED`), in commands and in the gate. The message names the schema file. A new rule needs a new version with a new schema file.

### F2 Record

Step 1: `canon workflows done` and `canon workflows verify` read the artifact as JSON or YAML and check it against the schema. `requiredKeys`, when listed, must hold too.

Step 2 (failure): ==**An artifact that cannot be parsed or does not match is refused with `WORKFLOW_EVIDENCE_INVALID`, reason `WORKFLOW_EVIDENCE_SCHEMA`, and nothing is written.**== The message names the failing place in the artifact as a JSON Pointer, and the broken rule. `--dry-run` refuses the same way.

A verification with result `fail` that carries an artifact is checked too, as with `requiredKeys`.

### F3 Gate

Step 1: `canon gate check` and the move to `shipped` check the artifact of every record that settles a step now, against the schema of that record's own version.

Step 2 (failure): A mismatch is `malformed-evidence` and names the change, step and place. A file that only changed since it was recorded stays `stale-evidence`.

## Acceptance

With a schema that requires `rubric.version` to be 1.4.0 or later:

- F1: the version checks and locks. After one byte of the schema changes, `canon workflows check` reports `WORKFLOW_CHANGED` and the gate is not clean.
  - Failure: each case of F1 step 2 is reported, and `lock` writes no line for that version.
- F2: ==**a receipt with 1.4.0 is recorded; one with 1.3.0 is refused, names `/rubric/version`, and leaves no record.**== The same holds for a YAML receipt and for `verify`.
  - Failure: an artifact that is not JSON or YAML is refused with the same reason.
- F3: a record written by hand, with the right digest of a 1.3.0 receipt, makes the gate report `malformed-evidence` with `/rubric/version`.
  - Failure: a repository whose workflows name no schema gets the same output as before.

## Questions and assumptions

All are assumptions.

1. The schema is a file of the repository. The issue also names a pinned package path; canon has no pinned packages, and a copy in the repository is locked like the version.
2. A schema refers only to itself, so the lock covers every rule and canon fetches nothing.
3. `format` is an annotation, the draft's default. A rule that must hold uses `pattern`, `enum` or `const`.
4. `schema` and `requiredKeys` may stand together; neither weakens the other.
5. A repository that names a schema needs canon 0.62 everywhere. An older canon reports the field as unknown and refuses that version.
6. A workflow that extends another and replaces a step's evidence replaces the schema with it, as for `requiredKeys`.

## Out of scope

- Schemas for other evidence kinds.
- Comparing versions inside canon; the schema author writes the rule.
- Checking artifacts recorded under versions without a schema.
- Waivers and handoffs (`#326`) and a waiver for one pull request (`#371`).

Approved: journey 2026-12-23T02:02:02Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAG9SDA5P4CTBCSP22BTFDB0)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAG9SDA5P4CTBCSP22BTFDB0) (code tree ca75fd8227056dec97d990e1a7a17bff29fa0070) (brief sha256:8d36b9a4255018dd2956eaa17b5dcc365358495cef8d251e4e69d155cff6d3a8)
