---
kind: feature
touches: []
---
# canon carries the digest from one command to the next

Source: digests copied by hand between two canon commands.

## Intent

A relayed approval and a plan review name the digest of the brief that was read. A command with `--commit` names the digest of its preview. canon printed each of them a moment earlier in the same work tree, and the caller copies it by hand. A copy can be cut short or taken from the wrong brief, and the call is made again.

## Desired outcome

==**No person or agent has to copy a digest from one canon command into the next.**== What is recorded does not change, and nothing that passes today is refused.

## User flow

1. F1 An agent shows a brief (`briefs get <change> --body`) → canon notes in the work tree which text it showed to which session → the brief is read as before.
2. F2 The agent records the answer or a review without `--digest` → canon takes the noted text → ==**the approval or the review records its digest, as today.**==
3. F3 The brief changed after it was shown → canon refuses and says to show it again → nothing is recorded.
4. F4 An agent previews a command, then runs it with `--commit` alone → canon takes the preview's digest → it acts only on the previewed plan.
5. F5 A caller gives `--digest` for a text shown elsewhere, in full or by its first eight or more hex → canon compares it with the brief.

## Step detail

### F1 The note

- It lives in the git directory: never tracked, one per work tree.
- A note that cannot be written is dropped and the read succeeds. Outside git there is none.

### F2 Which text

- `briefs approve --relayed-via` and `reviews brief` take the text last shown to this session.
- `reviews brief` takes no other text: a reviewer that never opened the brief is asked for the digest, as today.
- A relayed approval from a session that was shown none takes what the work tree was shown, ==**only when every showing of this change there was the same text.**== Otherwise canon cannot tell which one the person read.
- With neither, canon asks for the digest as today.
- The answer prints the brief's title beside the digest it recorded.
- A delegated approval without `--digest` stays as today, and a person's own approval takes none.
- The next steps canon prints and the guides show the calls without a digest.

### F3 A changed brief

- The refusal is today's `RELAY_DIGEST_STALE`. Showing the brief again notes the new text.

### F4 Which preview

- Every command with `--commit`. The same preview has the same arguments, those the plan's digest covers.
- A session takes only its own preview, so it never carries out a plan it was not shown.
- A caller without a session id takes the last preview made without one in this work tree.
- A plan that changed since is `PLAN_STALE`. Without a preview the refusal is today's.
- A document given with `--input` still names `planDigest`.

### F5 A digest given

- A given digest wins over the note. It is compared with the brief as it is now.

## Acceptance

- F1: ==**a shown brief is noted and no tracked file changes.**== Failure: where the note cannot be written, the brief is still shown.
- F2: shown, then approved or reviewed without a digest, the record holds the shown digest. Failure: a brief never shown is refused, and so is a review by a session that never opened it.
- F3: shown, edited, then approved is refused. Failure: shown again after the edit, it is approved.
- F4: previewed, then committed alone, it acts. Failure: after a change between the two, or from another session, it is refused.
- F5: a prefix of the brief's digest is accepted. Failure: a prefix of another digest, or one under eight hex, is refused.

## Questions and assumptions

- Decision: a session that was shown two texts is taken at the last one. canon cannot know what the person read, and it prints the digest it records.
- Decision: the note is no record. Losing it costs one more `briefs get`.

## Out of scope

- `evidence audit --evaluator-digest`: no canon command prints that digest.

## Materials

- [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval): an approval still binds to the text that was read.

Approved: journey 2026-12-23T15:15:58Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAHQD7C4MTXGZC3S6NX1DEYZ)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHQD7C4MTXGZC3S6NX1DEYZ) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:509afea2e4ad785b0c1a6312dae0d26f929b60eb2a20c0ecfe895384517e655d)
