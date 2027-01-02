---
touches: []
---

# See where the design and what is built do not go together

## Materials

- [The state of an item](docs/design/020-plan-graph.md#items)

## Intent

A product is designed in documents first and built later. Today a section of the design reads as built once a work delivered its text, and a section nobody built looks the same as one nobody checked. Whoever runs the product cannot see which sections are only written, and which were built and then moved on without their text. A work that only changed the design also stays open, because closing it asks for a workflow that belongs to building.

## Desired outcome

==**Each section of the design says how far it is built beside what is written of it.**== One command and the board page list the sections that do not go together with what is built. Nobody writes anything down for it, and it stops no work. A work that only wrote the design closes on its text.

## User flow

- F1: ==**See how far each section of the design is built, and which sections do not go together with what is built.**==
- F2: Close a work that only wrote the design.
- F3: Close a finished work of a repository of records alone that names no repository.

## Step detail

### F1: Design beside build

An agent lists the items. Each section of the source `design` that is to be built says one of five: built, partly built, in work, written and not built, or not checked. ==**It is computed from the works, the surveys, the lines about items, the scenarios and the commits that are there already.**==

A filter lists only the sections that do not go together with what is built:

- written and not built
- built in part
- built, and its text changed since
- built, and its code changed since while its text did not

The last compares the files a survey named as proof with the commit of that survey, and leaves out a section whose text changed too.

The board counts the same and lists those sections. The repository's board page shows the counts and the list.

When the commit of a survey cannot be read, nothing is said of its sections, and the answer names the commit.

### F2: Closing a work that wrote the design

Whoever holds a documentation work on a section of the design closes it with its text, also where the repository requires workflows. The section stays not built and reads as written and not built. A work that builds still needs a started workflow.

### F3: Closing a work that names no repository

In a repository of records alone that requires workflows, a work that names no repository and delivers no code closes, and the answer says that no workflow applied. Code of which nobody can tell the repository is still refused.

## Acceptance

- A section on which only text was delivered is not built, and is listed as written and not built.
- ==**A section a survey found built is listed when a file of its proof changed since and its text did not, and is not listed when both changed.**==
- A commit that cannot be read is named in the answer and lists no section.
- A documentation work on a section of the design closes without a workflow, and a build is refused as before.
- A work of a repository of records alone that names no repository and delivers no code closes, and one whose code is nowhere is refused.

## Questions and assumptions

- Assumption: the text alone is no sign, because most changes of a text leave what is to be built as it was.
- Assumption: a section nobody has checked is shown as not checked, and is not counted as written only.

## Out of scope

- Refusing a merge or a close because the design and the build do not go together.
- A new record, or a field somebody has to fill in.
- Comparing what the text means with what the code does.

Approved: journey 2027-01-02T06:05:18Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MBAFSD5RE5RQ4DQWS78NF7CY)" (delegated to orchestrator brief-approver-0859 under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MBAFSD5RE5RQ4DQWS78NF7CY) (code tree 85901b95e25b5d806a9ffa77a003be1c7aed50fc) (brief sha256:147f6061a90c49a10169333933f8f46f3c0d5b8e4e913cffbe8a1a5c227ab583)
