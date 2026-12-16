---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "flags, reason codes and record names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "flags, reason codes and record names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "flags, reason codes and record names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "the assumptions name the error codes they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the items are independent; no single one is the key"
---
# 0.57 fixes: delegated digest pin, reviewer session, finding id collisions

Source: monotide-haus/canon#247 (secretariat SEN, canon 0.55.0, 2026-12-15), monotide-haus/canon#249 (round-2 review 6353601319 of #246), monotide-haus/canon#252 (rhodeve/pelago#263, `shelf-records-deletion`, 2026-12-16). canon `71e786eed`: `crates/canon-cli/src/brief_approve.rs` (`check_approve`, `verify_shown`), `crates/canon-cli/src/arg_rules/authoring.rs`, `crates/canon-cli/src/review.rs` (`run_brief`), `crates/canon-cli/src/authors.rs` (`resolve_session`, `session_of`), `crates/canon-cli/src/finding.rs` (`run_add`, `run_close_as`, `find_finding`).

## Intent

Three holes in the records that a delegated approval and a review round rest on. A delegated approver cannot bind its approval to the brief it read, as a relayed human approval can, so a brief edited between the read and the approval is approved unseen. A plan review recorded without `--session` carries no session, so the self-review check compares actors only and an author reviewing under another actor id passes. Two reviewers who record findings of one round in separate checkouts both get `<change>_<round>_<seq>`: neither checkout can see the other's finding, so canon cannot refuse the second one, and the merge puts two findings under one id. Every reader then keeps only the latest record of that id, so one reviewer's open blocker disappears from the gate, the delegated approval and `canon findings list` even before anyone closes anything, `canon ledger compact` moves the older finding of the id to the archive where the gate does not read it, and `canon findings close` of that id moves whichever finding is latest. The delegated approval also reads the findings of the latest plan review only, so a second reviewer's later approve hides the first reviewer's open blocker even under two different ids.

## Desired outcome

==**A delegated approval can pin the digest it read, every plan review carries its reviewer's session, and two findings under one id both stay visible, both block while open, and cannot be closed by that id.**==

- `canon briefs approve --delegated` takes `--digest <change>=sha256:<digest>`, without `--relayed-via`. When it is given it names every change the call approves, and a brief whose digest now differs is refused with `RELAY_DIGEST_STALE`: nothing is written for any change of the call. Without `--digest` a delegated approval behaves as in 0.56.
- `canon reviews brief` resolves its session as `canon changes create` and `canon briefs approve --delegated` do: `--session`, else `CANON_SESSION`, else the harness's own variable; one that differs from the harness's is refused, and none at all is refused with `INPUT_INVALID`. The review records the resolved session, so `SELF_REVIEW` compares sessions for every plan review recorded from 0.57 on.
- `canon findings create` at a change, round and seq that a staged or committed finding already holds stays refused with `FINDING_EXISTS`, and its hint now names the next free seq of that change and round (one past the highest seq recorded there).
- Two records under one id are versions of one finding only when they agree on every field a close carries over unchanged (reviewer, severity, summary and the rest); otherwise they are two findings. Every reader that decides something counts each of them: the gate's finding fold (the open-blocker check, and the fixed-blocker re-verification that the ship guard and `canon status` read), the delegated approval's `OPEN_BLOCKER`, `canon findings list` and the ledger compaction, which archives only the older version of one finding. A merged ledger blocks on either reviewer's open blocker, and a compaction does not hide it.
- The delegated approval's `OPEN_BLOCKER` reads the findings of every plan review of the change that is bound to the brief as it is now, not the latest review's alone, so a later reviewer's approve does not hide an earlier reviewer's open blocker. The verdict check stays the latest review's, as in 0.56.
- `canon findings close <change>_<round>_<seq>` is refused with `FINDING_CONFLICT` and reason `AMBIGUOUS` when the id names two or more findings; the message names each by reviewer, severity, summary and record file, and nothing is written. The staged refusal it already makes gets the reason `STAGED`. The id format does not change and no migration runs.

## User flow

1. F1 A delegated approver reads the brief and its digest, then approves with `--delegated --digest <change>=<the digest it read>` → approved when the brief is unchanged, refused with nothing written when it changed.
2. F2 A reviewer records `canon reviews brief` → the review carries the reviewer's session, from `--session` or the harness, so `SELF_REVIEW` catches an author reviewing under another actor id.
3. F3 A second reviewer records a finding at a seq that is already taken → refused, and the hint names the next free seq.
4. F4 Two reviewers' findings under one id meet in a merged ledger, or a second reviewer approves after a first one raised a blocker → the gate, the delegated approval, `canon findings list` and `canon ledger compact` keep and count every one.
5. F5 Someone closes a finding id that names two findings → refused, naming both findings.

## Step detail

### F1 Delegated digest

The rule is the relayed approval's: `--digest` names each change the call approves once, names no change the call does not approve, and is compared with the brief's approval digest (`canon briefs get <change> --body` prints it) before any other delegation condition is read. A call with no change operand approves the repo's only live change, and its `--digest` must name that change. A stale digest refuses the whole call, so a multi-change call writes no change. The refusal's message says the approver read another text, not that a human was shown it, and its hint says to read the brief again and approve with the digest it prints, not to ask a human again. The orchestrator guide and `--help` show the delegated call with `--digest`; the next step canon prints for a delegated approval stays without it, since the digest is what the approver read, not what canon computed.

### F2 Reviewer session

The session check runs with the other argument checks, before the brief is read, so a refused review writes nothing. An explicit `--session` that equals the harness's own variable is accepted, as on the other three commands. The refusal's hint speaks of the command it refuses, and the examples of `canon reviews brief` (the catalog, `--help`, the role guides) carry `--session`. `authors::session_of` maps a refusal to an empty string only for calls whose arguments were checked already; a debug assertion states that, so a new caller that skips the check fails in tests instead of recording an empty session. A reviewer started as a child process of the author's harness inherits the parent's harness variable, which the review would record as the reviewer's session: the `SELF_REVIEW` hint and the reviewer guide tell the spawner to clear it (`env -u PI_SESSION_ID`) and the reviewer to pass its own `--session`.

### F3 Taken seq

What is taken is read from the staged and the committed findings, as today. The next free seq is the highest seq of any finding of that change and round, staged or committed, plus one, so two reviewers who take the hint in turn do not collide again. Reviewers in two checkouts that cannot see each other still collide; F4 and F5 make that visible and safe after the merge. The id keeps its form (no review in it), because every finding, guide, trace and closing command names findings by it and a new form would need a ledger migration.

### F4 Two findings under one id

A finding's identity is its id and every field a close carries over unchanged: one definition, `Finding::identity_key`, which `is_disposition_transition_of` is stated by too. An open record and its own close have one identity, so they stay one finding, also in a ledger not compacted yet; two reviewers' findings under one id have two. Every reader that decides something folds by that identity and keeps the latest record of each: the gate's `finding_fold` (so `open_blockers` and `fixed_blockers` both, and with them the open-blocker rule, the ship guard's re-verification and `canon status`), the delegated approval's `open_blockers`, `canon findings list`, the lookup of `canon findings close`, and the supersession rule of the archive (`canon_store::archive::superseded`, run by `canon ledger compact`, `canon migrate` and every write), which keeps the latest record of each identity in the ledger and archives the older versions of that one finding only. `canon findings list` shows both rows under the same id with their reviewers. The report's panels and `canon query --kind finding` keep their fold by id.

The delegated approval's `OPEN_BLOCKER` collects the open (or deferred) blockers of every plan review of the change whose digest is the brief's now, so reviewer A's open blocker holds until someone closes it, whatever reviewer B recorded later. `REVIEW_REVISE` and the other conditions stay as they are: the latest plan review decides the verdict, and a later approve supersedes an earlier revise by design.

### F5 Ambiguous close

The refusal names the record file of each finding (`<change>_<round>_<seq>_<hash>.json`) and the hint says to record one of them again under the next free seq and remove its old record, then close the other.

## Acceptance

- F1 Scenario: `--delegated --digest <change>=<the digest now>` approves the brief as a plain `--delegated` call does. Failure path: after an edit and `canon briefs attribute`, `--delegated --digest <change>=<the old digest>` is refused with `RELAY_DIGEST_STALE` and the brief, `authors.jsonl` and the ledger are byte-identical afterwards.
- F1 Scenario: failure path: `--delegated --digest other=sha256:…` naming a change the call does not approve is refused with `INPUT_INVALID` and writes nothing.
- F1 Scenario: failure path: `--delegated --digest` naming only one of the two changes the call approves is refused with `INPUT_INVALID` and writes nothing, and a call with no change operand whose `--digest` names the only live change at a stale digest is refused with `RELAY_DIGEST_STALE`.
- F2 Scenario: with `PI_SESSION_ID=s1` set, `canon reviews brief` without `--session` records session `s1`. Failure path: an author `a1` in session `s1` records a plan review as actor `r9` with the harness session `s1` and no `--session`; `--delegated` by a third party is refused with `SELF_REVIEW` naming the session match.
- F2 Scenario: failure path: `canon reviews brief` with no `--session`, no `CANON_SESSION` and no harness variable is refused with `INPUT_INVALID` and writes no review; with `PI_SESSION_ID=s1`, `--session s9` is refused the same way.
- F3 Scenario: failure path: with findings at round 2 seq 1 to 4 committed, `canon findings create --round 2 --seq 2` with other content is refused with `FINDING_EXISTS`, its hint names `--seq 5`, and no record is written.
- F4 Scenario: failure path: a ledger holding two different blocker findings at `<change>_2_2` from two reviewers, one open and the other recorded later and closed, still fails the gate's open-blocker check on the open one, the gate's fixed-blocker list names the closed one, and `canon findings list` shows both rows.
- F4 Scenario: failure path: the same merged ledger under a delegated approval whose latest plan review raised the open blocker refuses `--delegated` with `OPEN_BLOCKER` naming the id.
- F4 Scenario: failure path: reviewer A's plan review of the brief as it is now raised an open blocker, reviewer B's later plan review of the same digest approves, and `--delegated` is refused with `OPEN_BLOCKER` naming A's finding; after A's finding is closed it approves.
- F4 Scenario: failure path: `canon ledger compact` on a ledger holding two different findings at `<change>_2_2` moves neither to the archive, and still moves the older `open` record of a finding whose own `fixed` close is in the ledger.
- F5 Scenario: failure path: a ledger holding two different findings at `<change>_2_2` refuses `canon findings close <change>_2_2 --disposition rejected --reason …` with `FINDING_CONFLICT`, reason `AMBIGUOUS`, naming both reviewers and both record files, and the ledger is byte-identical afterwards.
- F5 Scenario: an uncompacted ledger holding an open finding and its own `fixed` close under one id closes the finding as one, as before.

## Questions and assumptions

- Assumption: the taken seq keeps `FINDING_EXISTS` rather than #252's suggested `INPUT_CONFLICT`. In canon `INPUT_CONFLICT` means that a flag and the same key of `--input` disagree, and `FINDING_EXISTS` already is this refusal in the error catalog and the reviewer guide; the hint is what was missing.
- Assumption: the ambiguous close is `FINDING_CONFLICT`, the code `findings close` already uses for a finding it cannot move; the two cases get the reasons `STAGED` and `AMBIGUOUS`, since their repairs differ, and the catalog entry of the code names both.
- Assumption: a verdict is a reviewer's snapshot that a later review supersedes by design, so only the open blockers, which are facts until someone closes them, are read across plan reviews; the latest review still decides `REVIEW_REVISE`.
- Assumption: a plan review needs a session from 0.57 on. Every plan review exists only to stand behind a delegated approval, and the author and the approver of that approval already need one; plan reviews recorded before 0.57 keep counting.
- Assumption: under `--delegated`, `--digest` stays optional; a call that gives it binds every change it approves.
- Assumption: a ledger that already holds two findings under one id is repaired by hand (record one again under a free seq, remove its old record); canon does not rewrite it.

## Out of scope

- Changing the finding id format or adding the review to it (#252's alternative), and any ledger migration.
- A `canon gate check` violation that names two findings under one id, and the report's panels and `canon query` counting them apart.
- Reading the verdicts of earlier plan reviews: only their open blockers count.
- Comparing sessions in `SAME_ACTOR` (reviewer against approver): none of the three issues asks for it, and a new delegation condition changes who may approve, which is its own brief.

## Materials

- Read: `crates/canon-cli/src/brief_approve.rs`, `crates/canon-cli/src/run/brief.rs`, `crates/canon-cli/src/arg_rules/authoring.rs`, `crates/canon-cli/src/delegation.rs` (`check`, `SELF_REVIEW`, `open_blockers`, `plan_reviews`), `crates/canon-gate/src/derived.rs` (`finding_fold`), `crates/canon-gate/src/review_gate.rs` (`open_blockers`, `fixed_blockers`), `crates/canon-store/src/archive.rs` (`classify`, `superseded`), `crates/canon-cli/src/review.rs` (`run_brief`), `crates/canon-cli/src/authors.rs`, `crates/canon-cli/src/finding.rs`, `crates/canon-model/src/records.rs` (`Finding::is_disposition_transition_of`), `crates/canon-cli/src/cli_error.rs` (`FINDING_EXISTS`, `FINDING_CONFLICT`), `canon/skills/reference/role-reviewer.md`.
- Team memory: MEM-VIV-2612-1665-5 (a delegated approval is never by the session that wrote the brief), MEM-VIV-2612-0769-7 (a reviewer subagent passes its own session), MEM-VIV-2612-0211-6 (an approval digest comes from canon at approval time).

Approved: journey 2026-12-16T09:10:12Z — "clean plan review: round 3 approve, no open blocker (review 01M9Z1M06BZY2Q0KD3FGY2TPPM)" (delegated to orchestrator canon-orchestrator-057 under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9Z1M06BZY2Q0KD3FGY2TPPM) (code tree 5c1c6ce221d2ed59b62cc2e6b6421e7e03ad2f30) (brief sha256:a54851968c8541cc8caf45830333a548808c5e892c6bb741dde2bb792a4343f7)
