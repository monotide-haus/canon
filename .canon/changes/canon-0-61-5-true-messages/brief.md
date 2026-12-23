# Three messages say what is true

Source: `monotide-haus/canon#384` and `#373`, and a note of the 0.61.2 review.

## Intent

- A key sent again with another request is refused, and the refusal prints the key. Logs and transcripts then keep it. The contract canon follows says the message names no key.
- The help of the brief approval says a delegated approval takes no digest. It does, and the digest is what ties the approval to the text that was read. A reader of the help leaves it out.
- The gate tells a scenario with no review that a review of the whole change is enough for a chore. A chore's review does not count for a scenario, so the reader records it and the gate says the same again.

## Desired outcome

==**The refusal names no key, the help says that a delegated approval takes a digest, and the gate names only the review that clears the line.**==

No code, exit code or field changes.

## User flow

- F1: ==**A caller sends a used key with another request → is refused → finds the key in no line canon printed.**==
- F2: An approver reads the help → adds the digest to a delegated approval.
- F3: A reader of `canon gate check` sees a scenario without a review → records the review it names → the line is gone.

## Step detail

### F1 The key

Step 1: A request repeated with its key is answered as before. The text answer says the request was repeated and prints no key.

Step 2 (failure): ==**Another request with a used key is refused with the code and field of today, nothing is written, and neither the message nor the hint holds the key.**==

### F2 The help

Step 1: `canon briefs approve --help` says that `--delegated` takes `--digest <change>=<digest>`, once per change, and refuses a brief whose text has changed since.

### F3 The gate

Step 1 (failure): For a scenario with no review, or with one that is no longer current, `canon gate check` names `canon reviews scenario`. For a chore without its review it names `canon reviews change`, as today.

## Acceptance

- F1: ==**a conflicting request with the key `secret-key-1` is refused as before, and `secret-key-1` is in neither output stream, as text and as JSON.**== The repeated request answers as before without the key in its text answer.
- F2: the help of the approval names the digest under `--delegated` and nowhere says it is not taken.
- F3: the line for a scenario without a review names `canon reviews scenario` and not `canon reviews change`; recording that review clears it. The line for a chore is unchanged.

## Questions and assumptions

- Assumption: no reader depends on the wording of the three texts, because their codes and fields stay.

## Out of scope

- Other messages that print a value the caller sent.
