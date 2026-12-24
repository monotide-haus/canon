---
touches: []
---

# A delegated approval is refused to the session that reviewed the brief

Source: issue 419 of this repository; [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval).

## Intent

A delegated approval rests on a plan review by another party. canon compares the two actor names only. One session that reviews under one name and approves under another passes, and nobody else stands behind the approval.

## Desired outcome

==**A delegated approval that rests on a plan review is refused when it is made in the review's session, or when the two sessions cannot be compared.**==

- A folder and a server answer alike.
- A person's approval is never blocked.
- Approvals already recorded are not judged again.

User names: `SAME_SESSION`.

## User flow

1. F1 A delegate runs `canon briefs approve --delegated` in the session that reviewed the brief, under another actor name → canon refuses and says that another session approves → nothing is recorded. ==**Another session approves.**==
2. F2 The review the approval would rest on names no session → canon refuses and says that a new plan review clears it → nothing is recorded.
3. F3 A delegate in a session other than the review's runs the command → canon records the approval as before.
4. F4 Someone reads a brief approved before this release → `canon status` and the gate show the approval as before → nothing changes.

## Step detail

### F1 The same session

==**The session decides, whatever the two actor names are.**==

- The refusal is `DELEGATION_REQUIRED` with the reason `SAME_SESSION`, on the session argument, as `SELF_APPROVAL` is.
- It holds wherever the approval rests on a plan review: under `clean-plan-review`, and under `approver-reading` where a review is asked for.
- The same actor name is still refused as `SAME_ACTOR`, which is read first.

### F2 A session that is missing

A review that names no session does not carry a delegated approval.

- canon records the reviewer's session on every plan review since 0.57.0. A plan review recorded by an earlier canon may name none.
- The refusal is `SAME_SESSION` and says that the review names no session. The hint: an independent reviewer records a new plan review, which records its session.
- It does not depend on who approves, so `canon briefs get` and `canon status` show it before the approval is tried.
- A delegated approval that names no session is refused as before: the command asks for one.

### F3 Another session

Nothing else changes for a delegate in its own session.

- The same call records the same approval.

### F4 Recorded approvals

The rule judges a new delegated approval only.

- Neither `canon status` nor the gate compares the sessions of an approval already recorded.

## Acceptance

- F1: a session reviews as one actor and approves as another; ==**the call is refused with `SAME_SESSION` and writes nothing**==, in a folder and on a server. Failure: with the same actor name the reason is `SAME_ACTOR`.
- F2: a review recorded without a session is refused; after a new review by another session the call passes. Failure: repeating the call without a new review stays refused.
- F3: another session under another actor name approves. Failure: a review of an older text is still `NO_REVIEW`.
- F4: an approval recorded from the reviewer's session before this release stays approved. Failure: a delegated approval of the brief after an edit, in that session, is refused.

## Questions and assumptions

- Assumption: the session a caller states is the one it is in. canon records it and does not prove it.

## Out of scope

- Proving that a stated session is true.
- Approvals of anything but a brief.

Approved: journey 2026-12-24T02:00:24Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAJWCQ8X5F1ZX9ABY1T2WX1P)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJWCQ8X5F1ZX9ABY1T2WX1P) (code tree e78f1115c37cd57f9ae903f01c3ab5cb802c75fb) (brief sha256:768df9005c7f0a6191165740c9ec45ece033c88557abd9a7f42e8341f79def47)
