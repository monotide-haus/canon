---
kind: feature
touches: []
---
# A delegated approval waits until the brief answers its lines about deleting and contacting

Source: issue 389 of this repository; [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval).

## Intent

A policy can keep deletion and contact out of a delegation with `untouched`, but only as far as `touches` says so. A brief with `touches: []`, or with a list of paths alone, whose text describes deleting data or writing to a person is delegated today, and only a careful reader notices. A new brief also starts with no `touches` key at all, so such a delegation refuses it until someone adds one.

## Desired outcome

==**Where the policy keeps deletion or contact out of a delegation, no delegated approval passes while a line speaking of it lacks an answer another session's review has read.**==

- `canon briefs approve --delegated` judges it, so a folder and a server answer alike.
- A person's approval is never blocked.
- The answer stands in the brief, not on the approving command line.
- A repository can set the words in its policy.
- A new brief asks its planner what it touches.

User names: `brief.touches-missing`, `brief.deletion-word`, `brief.contact-word`, `brief.no-kind`, `briefs.risk_words`, `UNANSWERED_WORDS`.

## User flow

1. F1 The planner runs `canon changes create` → the new brief holds an empty `touches` line → the planner fills it, or `canon briefs check` names it.
2. F2 The author runs `canon briefs check` → each line of the body that holds a listed word is quoted as an advisory → the author answers it in the brief.
3. F3 Another session reviews the brief → the review records the answers it read → the reviewer has seen each answered line.
4. F4 A delegate under such an entry runs `canon briefs approve --delegated` → canon finds every line answered and read → the approval is recorded.
5. F5 A line has no answer the review read → canon refuses, quotes the lines and says how to answer → nothing is recorded.
6. F6 A person approves the brief → canon records it as before → no line is asked about.

## Step detail

### F1 The empty `touches` line

- The brief that `canon changes create` writes, a feature's and a chore's alike, holds `touches:` with no value in its frontmatter.
- canon never writes `[]` or any other value itself: that would declare what nobody read.
- `briefs check` reports the line with no value as the blocker `brief.placeholder`, like any other part of the skeleton left unwritten. `touches: []` fills it.
- A brief with no `touches` key, as older briefs have, gets the advisory `brief.touches-missing`.
- The planner guide's sentence that `changes create` never writes `touches` is mended.

### F2 Which lines are asked about

**The words**

- Every line of the body is read: the title, all sections and fenced code. The frontmatter, where the answers stand, and HTML comments are not read.
- A line is asked about when it holds a word of a kind's list, ignoring letter case. The kinds are `deletion` and `contact`.
- Built-in words for `deletion`: `delet`, `destroy`, `erase`, `purge`, `revok`, `wipe`, `drop table`, `drop column`, `sign out`, `sign-out`, `signout`, `end every`, `end all`, `삭제`, `파기`, `폐기`, `지우`, `지운`, `지워`, `지웁`, `없애`, `끝내`, `끊`, `로그아웃`.
- Built-in words for `contact`: `email`, `e-mail`, `notif`, `send a message`, `sends a message`, `연락`, `메일`, `발송`, `알림`.
- A negated sentence and a word in backticks or quotes are asked about too.
- `briefs check` reports them under the rules `brief.deletion-word` and `brief.contact-word`. Both are advisories and refuse no draft.
- A `touches` that names paths and no kind is reported as the advisory `brief.no-kind`.

**The answer**

- `touches` holding the kind answers every line of that kind: the brief declares it. An entry whose `untouched` holds the kind then leaves the brief to a person, as today.
- Otherwise a `waive` entry answers, with `rule`, `section`, `match` and `reason`. It answers the lines of that section that hold `match`. `match` is required for these two rules, so no entry answers a whole section unseen. A line above the first section stands in `section: brief`.
- `brief.no-kind` is answered by a `waive` entry of `section: brief` with a `reason`; it is asked only under an entry that has `untouched`.

```yaml
waive:
  - rule: brief.deletion-word
    section: detail
    match: "the draft is deleted"
    reason: "Removes the person's own unsent draft, as the editor already does"
```

**The policy key**

- `briefs.risk_words` has the optional keys `deletion` and `contact`, each a list of words.
- A key that is there replaces the built-in list of its kind; an empty list turns that kind off.
- A change of it needs a person's policy approval, like every change of the policy.

### F3 What a review reads

- An approving plan review records the answers it read beside the `touches` it read. The record field is optional; an older canon reads past it.
- The review command prints each asked line with the answer that covers it.
- An answer added or changed after the review is not read by it. A new review reads it.

### F4 A delegated approval

- Only an entry whose `untouched` holds the kind asks, and only about that kind. An entry without it approves as before, so a repository that never asked for this meets nothing new.
- Where an answer is needed, a clean plan review by another session is needed too, also under an entry that requires only `approver-reading`.
- A line is answered when the answer in the brief now is one the newest clean review read.

### F5 The refusal

- Code `DELEGATION_REQUIRED`, reason `UNANSWERED_WORDS`.
- The message gives each line without a read answer: section, line number and its text, up to twenty lines, then the count of the rest.
- The hint says to answer each line in the brief, with `touches` or a `waive` entry. Then another session records a new plan review and the command runs again.
- The hint also names the other way: a person approves with `--approver`.
- A brief, frontmatter or policy word list that cannot be read is refused with its own code. Nothing passes by default.

### F6 A person's approval

- `canon briefs approve --approver` and the web page's approval ask about no line and need no answer.

## Acceptance

- F1: a new change's brief holds the empty line and `briefs check` reports it; with `touches: []` it does not. Failure: a brief with no key gets an advisory and no blocker, and no canon command writes a value.
- F2: a line with a listed word is quoted by `briefs check` in User flow, in Out of scope and in a fenced block; the same word in the frontmatter or a comment is not. Failure: `briefs check` on a draft with such lines still ends without a blocker for them.
- F2 words: a policy that replaces a list asks about the new words only. Failure: an unapproved change of the list does not pass a delegated approval.
- F3: a review of a brief with a waiver records it. Failure: a waiver written after the review is not counted, and the delegated approval is refused until a new review.
- F4: a brief whose every asked line has a read answer is approved by delegation, in a folder and on a server alike. Failure: a review recorded by a canon without the field counts no `waive` answer.
- F4 without `untouched`: the same brief is approved by delegation as before. Failure: an entry whose `untouched` holds only `contact` does not ask about a deleting line.
- F5: `touches: []` with one deleting line and no waiver is refused with that line and nothing written. A `match` that no asked line holds answers nothing. A list of paths alone is refused under an `untouched` entry. Failure path: a brief that cannot be read is refused.
- F6: a person approves the same brief with no waiver. Failure: a delegated retry after it changes nothing of the person's approval.

## Questions and assumptions

- Should the check run under every delegation, also one without `untouched`? Assumption: no. The owner of a repository turns it on with one line of the policy.
- Should a `waive` entry without `match` answer a section? Assumption: no.
- Assumption: approvals given before this release stay; the gate judges none of them again.

## Out of scope

- Telling from the text whether a line really deletes or contacts.
- The kinds `hands` and `money`.
- Approvals of anything but a brief.

Approved: journey 2026-12-24T01:54:12Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAJVQ3VZYD2BD78YP0FAZBYM)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJVQ3VZYD2BD78YP0FAZBYM) (code tree 3e1e026ecd00df940baa38a75ae630ae0b03529e) (brief sha256:5109e8ca1d57fe42d0e88276f6fc0ce98ce9db7d8f15934d10fd6569f0cfba78)
