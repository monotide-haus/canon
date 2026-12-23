# Two messages say what is true

Source: `monotide-haus/canon#384`, and a note of the 0.61.2 review.

## Intent

- A key sent again with another request is refused, and the refusal prints the key. Logs and transcripts then keep it. The contract canon follows says the message names no key.
- The gate tells a scenario with no review that a review of the whole change is enough for a chore. A chore's review does not count for a scenario, so the reader records it and the gate says the same again.

## Desired outcome

==**The refusal names no key, and the gate names only the review that clears the line.**==

No code, exit code or field changes.

## User flow

- F1: ==**A caller sends a used key with another request → is refused → finds the key in no line canon printed.**==
- F2: A reader of `canon gate check` sees a scenario without a review → records the review it names → the line is gone.

## Step detail

### F1 The key

Step 1: A request repeated with its key is answered as before. The text answer says the request was repeated and prints no key.

Step 2 (failure): ==**Another request with a used key is refused with the code and field of today, and nothing is written.**== Neither the message nor the hint holds the key.

### F2 The gate

Step 1 (failure): For a scenario with no review, or with one that is no longer current, `canon gate check` names `canon reviews scenario`. For a chore without its review it names `canon reviews change`, as today.

## Acceptance

- F1: ==**a conflicting request with the key `secret-key-1` is refused as before, and `secret-key-1` is in neither output stream, as text and as JSON.**== The repeated request answers as before without the key in its text answer.
- F2: the line for a scenario without a review names `canon reviews scenario` and not `canon reviews change`; recording that review clears it. The line for a chore is unchanged.

## Questions and assumptions

- Assumption: no reader depends on the wording of the two texts, because their codes and fields stay.

## Out of scope

- Other messages that print a value the caller sent.

Approved: journey 2026-12-23T00:37:56Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAG4TH7EG89D14AGQM029HRX)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAG4TH7EG89D14AGQM029HRX) (code tree 3ef71eb23ff40bccaeb730ee5843546ff367bc3e) (brief sha256:134a84ae4383381a5148a53d17d9f3520de545b2f1d43fc7cc62115d93e6cc03)
