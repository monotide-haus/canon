---
kind: feature
touches: []
---

# A decision ticket is written `GT-<number>`

Source: the owner's instruction of 2026-12-22. A ticket number written with `#` turns into a link to an unrelated issue or pull request on GitHub, so tools and records write `GT-1263`.

## Intent

Two options take the reference of a human's decision. `--escalation` takes a ticket only as `guillotine#1263`, the spelling that GitHub links to the wrong page. `--relay-ref` takes neither `guillotine#1263` nor `GT-1263`, so a person who copies the ticket number as the team writes it is refused.

## Desired outcome

==**Both options take `GT-1263`, and every record written with an older spelling reads as before.**==

## User flow

- F1: A reviewer records a review round past the cap and names the ticket of the decision.
- F2: An agent records a human's answer that was given on a ticket.
- F3: Someone reads or checks records written before this release.

## Step detail

### F1 The escalation

Step 1: ==**`--escalation GT-1263` is accepted by `canon reviews brief` and `canon findings create`.**== The number has no leading zero.

Step 2: `gt-1263` is accepted too, and the record holds `GT-1263`.

Step 3: `guillotine#1263`, a memory id and an `https://` address are accepted as today.

Step 4 (failure): Any other value is refused as today, and nothing is written. The message, the help and the guides name `GT-<number>` as the ticket's spelling.

### F2 The relayed answer

Step 1: ==**`--relay-ref GT-1263` is accepted by every command that has the option.**== A small `gt-` is taken in the same way as in F1.

Step 2: The shapes of today stay: a session and its turn, `<scheme>:<id>`, and an `https://` address.

Step 3 (failure): `GT-`, `GT-0`, `GT-012` and `GT-12x` are refused, and nothing is written. The message names `GT-<number>` beside the shapes of today.

### F3 Older records

Step 1: `canon gate check`, `canon status` and the reading of briefs give the same answer as before for a repository that holds only older spellings. No record is rewritten.

Step 2: Closing a finding that was escalated with `guillotine#1263` keeps that reference as it was written.

Step 3 (failure): A record that holds a malformed ticket, such as `GT-0`, as the source of a relayed answer is reported as a record with an invalid source, as today.

## Acceptance

- F1: ==**a round past the cap is written with `GT-1263`, and the record holds that reference**==; `gt-1263` gives the same record; the three shapes of today still pass.
- Failure for F1: `GT-`, `GT-0`, `GT-012`, `GT-12x` and `GT 1263` are refused by both commands and nothing is written.
- F2: a brief approved with `--relay-ref GT-1263` reads back with that source, and the gate check accepts the record.
- Failure for F2: the malformed spellings above are refused, and the message names `GT-<number>`.
- F3: the gate check of canon's own repository gives the same answer before and after, and an escalated finding keeps `guillotine#1263` when it is closed.
- Failure for F3: a stored `GT-0` source is reported as invalid.
- No help text, message or guide recommends the spelling with `#` any more.

## Questions and assumptions

Assumed:

- an older canon refuses to read a record whose relayed source is `GT-1263`, so the release note says to upgrade a repository's pinned canon before anyone writes the new spelling in it;
- canon checks the spelling only and does not ask whether the ticket exists, as today;
- `--relay-ref` does not start to take `guillotine#1263`, because it never did.

## Out of scope

- Rewriting older records.
- The numbers of issues and pull requests, which keep their `#`.
- The spelling on the ticket service's pages and in its messages.

Approved: journey 2026-12-22T20:25:20Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAFNSSD5WQ27XQNC3ZRGYDZF)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAFNSSD5WQ27XQNC3ZRGYDZF) (code tree 037a7bdfad0621742e2f1f662909fb0350d3ba30) (brief sha256:22746db4c99f0b7ced839d2032c7ced6d63560f476a7ff49a5d410446af553fa)
