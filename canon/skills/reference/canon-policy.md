# canon-policy

Canon uses ONE expression language — CEL — for every conditional knob a
spec needs: policy-routing predicates, verdict-
mapping guards, retrieval filters, and a template's `applies_when:`
section. Wherever a `policy.yaml` predicate or an `applies_when:` string
appears, it is a CEL expression evaluated against the target record.

## Top-level keys

`.canon/policy.yaml` accepts exactly these top-level keys:
`adapter_capabilities`, `advisory`, `allowed_signers`, `approval`, `briefs`,
`code_scopes`, `delegation`, `experimental`, `query`, `reviews`, `risk_approvals`,
`risk_routing`, `risk_tiers`, `schema`, `spec_coverage`, `staleness`,
`test_targets`, `trust_required`, `trust_sample`
(`risk_approvals` and a top-level `allowed_signers` are compatibility
aliases for `approval.allowed_signers`). Any other key, usually a typo,
is a policy diagnostic, and `canon gate check` fails on it:

```
uncovered-cell spec_coverag — `spec_coverag` is not a known top-level policy.yaml key (known keys: adapter_capabilities, advisory, allowed_signers, approval, briefs, code_scopes, delegation, experimental, query, reviews, risk_approvals, risk_routing, risk_tiers, schema, spec_coverage, staleness, test_targets, trust_required, trust_sample); fix it or remove it — an unknown key is never silently ignored
```

The known keys still resolve normally, and `canon context` lists the
diagnostic and reports `clean: false`.

### `advisory:` (0.62)

**Before you switch it on:** every canon that touches the repository must be 0.62 or later first, on people's machines, in CI and in
sandboxes. An older canon fails `canon gate check` on the unknown key and cannot approve the policy.

Advisory mode turns process checks into warnings until a date, for a repository that wants canon to record and report and not to hold
back writes and merges:

```yaml
advisory:
  until: 2027-01-15                       # required: the last day, in UTC, at most 30 days after the policy's approval
  reason: "dogfooding: record and report" # required: one line
```

1. A person writes the section and approves the policy with `canon policy approve`. The approval of a brief never carries a policy that
   newly declares or changes `advisory` (`policyHeld` names it), and a delegated approval never does.
2. `canon status` and the first line of `canon gate check` say that the mode is on, until when and why.
3. From seven days before `until`, both also list what blocks from the day after it (`--json`: `data.advisoryMode.ending` with `from`,
   `count` and `items`). Add those things before the date, or every pull request meets them at once.
4. After `until` everything blocks again by itself. A later date needs a new approval; to end the mode earlier, remove the section and
   approve the policy.

**A person still approves these.** A change that deletes records, spends money or contacts people needs a person's approval in this mode
as well. canon cannot tell such a change from another, so an implementation without an approved brief only warns.

| | Under the mode |
|---|---|
| Process: a true record with a step missing (brief approval, review, open blocker, round cap, workflow order or tag, evidence, a divergent verdict, a required case, a reference) | A warning; the write is made |
| Integrity: a record that is false, corrupt or unreadable (a refuted audit, a digest that does not match, a missing bound file, a backward round) | Refused, as without the mode |
| Authority: a writer without the right (self-review, self-verification, a wrong role, an approval) | Refused, as without the mode |

- `canon gate check` exits 0 with process problems only, and lists them as warnings (`data.warnings`, shaped like
  `data.violations`, which holds only what fails). One integrity or authority problem fails it as ever.
- `canon evidence add`, `canon evidence add-all`, the commands of `canon reviews`, `canon findings` and `canon workflows`,
  `canon scenarios retire` and `canon scenarios supersede`, `canon tasks done` and `canon subjects move` write when only process reasons stand against the write. Each reason is a
  warning with the refusal's own code. The record keeps it under `advisory` (`until`, the `policy` digest and `passed`), and a
  task says it on its line. One reason of another kind refuses the write, and nothing is written.
- `--override-reason` works as before, and what it waives is recorded as an override only.
- After the end no record is rewritten. A subject still `shipped` by a move made under the mode is held to the ship guard again, and a
  step that was skipped against its definition or done without its evidence is a violation until it is recorded again.
  `canon gate check` keeps counting the marked records.
- The mode is off, and everything answers as without the key, while the policy is unapproved or changed, its approval does not read,
  the date is past, or `until` is more than 30 days after the approval. `canon gate check` says which. A malformed section
  fails the gate check, and `canon policy approve` refuses it (`CONFIG_INVALID`).

### `reviews:` (0.61)

The review round cap: a change records at most `max_rounds` review rounds in each stage, and a later round needs an
escalation to the human. The team rule is three rounds per stage, then the open P0/P1 findings go to the human.

```yaml
reviews:
  max_rounds: 3        # an integer of at least 1; required
  since: 2026-12-22    # optional (0.61.5): the cap's start time
```

- Rounds count per change and per stage. The plan stage is the change's plan reviews (`canon reviews brief --round`)
  and its plan-stage findings together; the code stage is its code-stage findings. A finding's `stage` is stored when it
  is written: `plan` when `--review` names a plan review (active or archived), `code` otherwise. A code review starts at
  its own round 1 after three plan rounds.
- `canon reviews brief` and `canon findings create` refuse a round past the cap with `REVIEW_ROUND_CONFLICT` reason
  `OVER_CAP`, and a round lower than the highest one recorded in the stage (staged findings included) with reason
  `BACKWARD`. A plan review may repeat the highest plan round only for a brief digest already reviewed at it; a finding
  may always repeat it. Nothing is written.
- `--escalation <ref>` lets an over-cap round through and is stored with the actor (`plan.escalation` on the plan
  review, `escalation` on the finding; `canon findings close` keeps it). `ref` is one line: the decision ticket
  `GT-<number>` (`gt-` is recorded as `GT-`), `MEM-<id>` or an `https://` URL (the `guillotine#<digits>` of an older
  record is still read); canon stores the claim and does not judge what it points at. Any other shape is
  `ESCALATION_SHAPE`; an escalation for a round within the cap, or without a cap, is `ESCALATION_UNNEEDED`. A backward
  round is never lifted.
- `canon gate check` reports `review-round-cap` for each over-cap round of an open change (not deferred, dropped or
  shipped) that no escalated record at that round or later covers, subject `<change>#plan.<round>` or
  `<change>#code.<round>`. `canon subjects move --to shipped` refuses it (`SUBJECT_INVALID`, reason `REVIEW_ROUND_CAP`),
  and a status override does not waive it.
- `since` gives the cap a start time, for a repository that sets a cap after it has recorded rounds. It takes a date (00:00
  UTC of that day) or an RFC 3339 time with `Z` or an offset. Only a round recorded at or after it can break the cap.
  The limit of a stage is then the larger of `max_rounds` and one past the highest round recorded before the start: with a
  cap of 3, a stage at round 2 ends at 3, one at 3 ends at 4 and one at 5 ends at 6. The write commands, the gate and the
  delegation hints all use that limit, and each refusal says how it was reached. A round's time is when its record was
  first written, as its writer recorded it; closing a finding does not move it. Moving `since` later gives every stage a
  new last round, and like every policy edit it needs the human's approval again. `canon init` does not write it. A canon
  before 0.61.5 reads the key as a malformed section.
- A malformed section (`reviews: null`, `reviews: {}`, `max_rounds` that is not a whole number of at least 1, a `since`
  that names no time or a time later than now, an unknown key) is one `review-round-cap` violation, and the two write commands refuse with `CONFIG_INVALID` reason `POLICY`, as
  they do for a `policy.yaml` that does not parse.
- Without the section nothing is capped and no round is checked. The write commands read the working-tree policy
  whatever its approval state.

### `delegation:` (0.46)

The owner delegates the approval of briefs to an agent role while they sleep or are busy. The entry is written by the owner,
never by an agent, and stands only while the policy is the one a human approved:

```yaml
delegation:
  - approver: Alex Rivera       # who delegates: the <who> of the delegated Approved: line
    to: orchestrator            # one canon role (planner, implementer, reviewer, orchestrator)
    acts: [brief-approve]       # one act per entry: brief-approve, finding-settle or workflow-retire (0.62)
    requires: clean-plan-review # or approver-reading (0.61.3); the key is required
    untouched: [deletion, contact, hands, money]  # optional (0.53): the brief's `touches` holds none of these
    kinds: [feature, chore]     # optional (0.53): the brief's kind
    when: {cel: '"payments" in record.subject_ids'}  # optional (0.53): over the brief's `Change` record
    review_holds: this-text     # optional (0.68): or later-edits, a plan review then counts for later edits of the brief too
```

The four keys `approver`, `to`, `acts` and `requires` are required; `kinds`, `untouched` and `when` (0.53) and `review_holds` (0.68) are optional; any other
key is refused. With the entry and an approved policy the role may run
`canon briefs approve <slug> --as <role> --actor <id> --session <id> --delegated`, which canon grants when the brief is inside the entry's scope
(below), no person's own approval of the brief stands, an author record carries the brief as it is now, the latest plan review of the brief as it is now (`canon reviews brief`) is an
`approve` by another actor, the approving actor and session wrote no version of the brief (below), and no `blocker` finding of any plan review of the change is open, whatever its round and whatever text it read. An entry that is invalid
(a key missing or unknown, an act this release does not know, more than one act, a `to` that is no canon role, a blank `approver`, two entries
for one role and act, a key that is not a list, or a scope key with a wrong value) gives no authority and `canon status` and `canon init-check` say
`DELEGATION_INVALID`, with the entry's position in the list (from 0) as the `field`. Editing the policy undoes its approval,
so the delegation stops until a human runs `canon policy approve`; `canon briefs approve` never approves a changed `delegation:`
along with a brief (`policyHeld` names it). `canon init` writes no entry, only a commented example. To withdraw a
delegation, delete the entry and run `canon policy approve`; an `Approved:` line already written stays.

A delegated approval never takes the place of a person's own that still holds, a relayed one included (0.68): it is refused
with `PERSON_APPROVED`, which names who approved and when. The brief is approved, so nothing is left to do, except for a
`workflow` tag changed since: the message names it, and it counts once a person approves again. While an approval record of the change does
not read, a delegated approval is refused (`RECORD_CORRUPT`), since it may be a person's. A person replaces
their own answer, or a delegated one, with `--approver` at any time.

### `review_holds: later-edits` (0.68)

A plan review counts for the text it read. With this line in the entry a review that approved also counts for every later edit
of the brief, until its change ends, as an approval does:

```yaml
delegation:
  - approver: Alex Rivera
    to: orchestrator
    acts: [brief-approve]
    requires: clean-plan-review
    review_holds: later-edits   # without the line: this-text
```

- The review counted is the newest that read the brief as it is now, else the one of the change recorded last, whatever its
  round. When that one says `revise`, the reason is `REVIEW_REVISE`: an older `approve` is not taken instead. Every other
  condition stays.
- **A `blocker` closed as `fixed` after that review needs a new one** (`OPEN_BLOCKER`) once the brief changed since: the edit may
  be the fix, which no reviewer has read. Close the finding first, then have the next round recorded.
- **The approver is told what changed first.** `canon briefs approve <slug> --delegated` without `--digest` is refused with
  `EDITS_UNSHOWN` and names the review, the text it read, the sections changed since and the `--digest` to pass; nothing is
  written. `canon briefs get <slug>` lists the same sections (`data.delegation[].editsSinceReview`), and
  `canon briefs get <slug> --body` warns with `BRIEF_EDITED_SINCE_REVIEW`. Several slugs in one call need one `--digest` each.
- The approval record keeps `edits_since_review`: the digest of the text reviewed and the sections changed, beside
  `brief_digest`, the text approved. The `Approved:` line names the sections.
- **An edit that adds a risk needs a new review** (`EDITS_NEED_REVIEW`): `touches` lists a value the review did not read, the
  brief has or had no `touches`, or a changed section has a passage about deleting or contacting that it did not have when
  reviewed. A passage is a whole paragraph or list item, read with the headings and the items it stands under: an edit of any
  of them, and a move to another section or step, makes it a new one, and an edit of another item of the section does not.
  Passages are found by the words of `briefs.risk_words` (below), whether or not the entry has `untouched`, also in an HTML
  comment, over a line break and however the letters are encoded. Dropping a value the review read, where `untouched` holds it, stays `SCOPE_UNTOUCHED`.
- **canon does not search the text for spending or for a step only a person can do.** There is no word list for them: only
  `touches` says so. Read the sections named before you approve.
- A `blocker` of a brief review that a later approving review settled stays settled through such edits of a brief the entry
  takes (`kinds`, `untouched`, `when`), so `canon gate check` does not ask for another round. An edit that adds a risk, a value of `touches` alone included, brings it back.
- A review recorded before the line was in the policy does not say which passages about deleting or contacting it read, so a changed
  section that has one needs a new review. A review of canon before 0.62 counts for its own text alone.
- `requires: approver-reading` takes no `review_holds`: `canon policy approve` refuses the policy (`CONFIG_INVALID`, reason
  `POLICY`). Another value is `POLICY_INVALID`.
- canon before 0.68 reads an entry with this key as invalid: it gives no authority (`NO_GRANT`), `canon status` warns
  `DELEGATION_INVALID`, and `canon policy approve` refuses the policy. Upgrade every host that works in the repository first, then
  change the policy and approve it.

### The acts `finding-settle` and `workflow-retire` (0.62)

An entry holds one act, so a role holds one entry per act; a `brief-approve` entry gives neither of the two below.

```yaml
delegation:
  - approver: Alex Rivera
    to: orchestrator
    acts: [finding-settle]      # `canon findings settle --delegated`
    requires: approver-reading  # the one value this act takes
  - approver: Alex Rivera
    to: orchestrator
    acts: [workflow-retire]     # `canon workflows retire --delegated`
    requires: approver-reading
```

The role reads the preview and commits it with `--delegated` and `--actor <id>` in place of `--approver`; each record names
the owner, the role, the actor and the policy digest. Neither act deletes a record. A refusal is `DELEGATION_REQUIRED` with:

- `NO_GRANT`: no entry for the act, an entry for another act only, or the wrong role;
- `POLICY_UNAPPROVED`: the policy is not approved as it stands;
- `SELF_APPROVAL`: for `finding-settle`, the actor or the session wrote a version of a listed finding; for
  `workflow-retire`, it recorded a step or a tagged record of the old version in a listed change;
- a scope reason (`SCOPE_KINDS`, ...), for `workflow-retire` alone: `kinds`, `untouched` and `when` apply to every listed
  change as they do for `brief-approve`, and a change with no brief is outside an entry that has `kinds` or `untouched`.

`finding-settle` takes none of `kinds`, `untouched` and `when` (they limit briefs, and a lost change has none), and neither
act takes `requires: clean-plan-review` (no review of a settlement or a retirement exists). Such an entry gives no
authority, `canon status` warns `DELEGATION_INVALID`, and `canon policy approve` refuses the policy (`CONFIG_INVALID`,
reason `POLICY`). A canon before 0.62 reads the two acts as an invalid entry; a separate `brief-approve` entry keeps working.

### `requires: approver-reading` (0.61.3)

Under this value the approver's own reading of the brief is enough: no plan review is needed, and one call approves.

```bash
canon briefs get add-login --body
canon briefs approve add-login --as orchestrator --actor lead-1 --session lead-session --delegated --note "Read it. It matches the design." --digest add-login=sha256:0123456789abcdef
```

- `--note` holds the approver's own words and is required (`APPROVAL_INVALID` without it). Under `clean-plan-review` the words are
  canon's, and `--note` is refused.
- A plan review is still taken when a team wants one. When the latest one of the brief as it is now says `revise`, or a blocker finding
  of one is open, the approval goes through and warns with `BRIEF_APPROVED_OVER_REVIEW`; the finding stays open.
- The scope, the approved policy and the author records are judged as under `clean-plan-review`: the actor and the session that wrote
  any version of the brief are refused (`SELF_APPROVAL`).
- The `Approved:` line says `after own reading` where it otherwise names the review. In JSON, `requires` says which condition the
  approval rests on, and `reviewId` is present only with a review.
- canon before 0.61.3 reads the value as an invalid entry, which gives no authority. Upgrade every host that works in the repository
  first, then change the policy and approve it.

### The scope of a `delegation:` entry (0.53)

The scope keys limit which briefs an entry takes. An entry with none takes every brief, as in 0.52.1, and writes the same `Approved:`
line; a scope is not written in the line, the policy digest in it binds the scope. The keys are AND: the brief must be inside every
key the entry has.

- `kinds`: a non-empty list of `feature` and `chore`; the brief's kind (`kind:` in its frontmatter, `feature` without it) must be one
  of them. Outside it the reason is `SCOPE_KINDS`.
- `untouched`: a non-empty list of `deletion`, `contact`, `hands` and `money`; the brief's frontmatter `touches` (a list of the same four
  values, written by the planner and checked against the brief by the independent plan reviewer; `touches: []` says none of them)
  must hold none of them. A brief with no `touches` key is outside the entry (`SCOPE_UNDECLARED`): add the key. It is outside the
  brief's contract, so a plan review stands, but one that read no `touches` does not accept the declaration: an independent
  reviewer records a new plan review, or, once the brief has been approved, a human approves it. A `touches` that holds a listed
  value is `SCOPE_UNTOUCHED`: a human approves that brief. So is a brief whose User flow, Out of scope or kind changed after a
  person approved it, under any entry: a delegated approval never replaces a person's answer. Approving reviews and approvals record the `touches` they read, and
  dropping a value later does not release it (nor a workflow trigger that reads a path): once a person or delegate approved,
  only a new approval accepts a changed list; before that, a new approving plan review does.
- `when`: a mapping with the one key `cel`, an expression of canon's one CEL dialect over the brief's latest `Change` record. Read
  `record.change_id` and `record.subject_ids` only: `title`, `summary` and `status` are the text of the day the change was imported and
  go stale when the brief is edited. The entry is invalid when the expression does not compile. At approval, an expression that is false,
  is not a bool, errors or runs out of time, and a brief with no `Change` record, are `SCOPE_WHEN`.

A brief outside the scope is refused with `DELEGATION_REQUIRED` and the reason of the first key it is outside of, in the order
`SCOPE_KINDS`, `SCOPE_UNDECLARED`, `SCOPE_UNTOUCHED`, `SCOPE_WHEN`; nothing is written. These are read after `NO_GRANT` and `PERSON_APPROVED` and before
`POLICY_UNAPPROVED`, because no review or policy approval moves a brief into the scope. `canon briefs get` (`data.delegation[].unmet`)
and `canon status` judge each entry on its own scope: a brief outside an entry gets no delegated step from it and the human's approval
stays; the human approves it with `canon briefs approve --approver <name> --note <words>`. The scope is part of `delegation:`: editing it
changes the policy's digest, so the owner runs `canon policy approve` again before the new scope stands.

### The words of a brief (0.63.1)

`untouched` reads `touches`, which says what the planner declared. Under an entry whose `untouched` holds `deletion` or
`contact`, `canon briefs approve --delegated` also reads the brief: every line of its body (all sections and code fences,
not the frontmatter or HTML comments) that holds a word of that kind, ignoring letter case, needs a `waive` entry
(`brief.deletion-word` or `brief.contact-word`, `section`, `match`, `reason`) that the latest plan review read, an approve by
another with no open blocker. Under any `untouched`, so does a `touches` that names paths and no kind (`brief.no-kind`,
`section: brief`). Without one the refusal is `UNANSWERED_WORDS` and quotes up to twenty lines. An entry that requires only
`approver-reading` needs such a review where a line is asked about. A person's `--approver` approval is asked about nothing.

`briefs check` reports those lines, `brief.no-kind` and `brief.touches-missing` as advisories only where some delegation
entry has `untouched`: a repository without one meets none of them.

The built-in words are English and Korean. Where a bare stem finds other talk they are verb forms (`제거한` and `removes`,
not `제거` or `removed`), and a few English ones are found only as words of their own (`wipe`, `sms`, `sign out`), so
`swipe` or `design output` asks nothing. A word of the policy is found wherever its letters stand. A repository replaces
the list of a kind in the policy, and an empty list turns the kind off; like every change of the policy it needs `canon policy approve`:

```yaml
briefs:
  risk_words:
    deletion: [delete, drop table]
    contact: []
```

A `briefs` section that does not read is `POLICY_INVALID`. canon before 0.63.1 refuses the unknown key `briefs`, so
upgrade every host before you set it.

### The authors of a brief (0.56)

A delegation lets an agent approve a brief that another session reviewed, so two parties stand behind the approval. Since 0.56 the
author is a third party to it too. canon keeps who wrote each brief in `.canon/changes/<slug>/authors.jsonl`, one line per author
record `{actor, session, digest, at}`: the brief's approval digest (the digest of its contract, what an approval binds) and the
time. The file sits beside `brief.md`, so the brief's digest does not move when a record is added.

- `canon changes create --actor <id> --session <id>` writes the first record, and `canon briefs attribute <slug> --actor <id> --session <id>`
  appends one when the last record no longer stands for the brief's contract (nothing otherwise). Both take `--actor` (or `CANON_ACTOR`),
  required, and `--session` (or `CANON_SESSION`). The session defaults to the variable the harness sets (`PI_SESSION_ID`, else
  `CLAUDE_SESSION_ID`, else `ANTIGRAVITY_CONVERSATION_ID`; the first one set wins), and an explicit `--session` or `CANON_SESSION` that
  differs from it is `INPUT_INVALID`, so a session cannot record under another session's id by mistake. Without an actor, or without a
  session from any of these, the call is `INPUT_INVALID` and writes nothing. The planner runs `briefs attribute` after each edit of
  the brief; `canon briefs check` stays read-only and never writes it.
- Records only accumulate. A later author removes no earlier one, so every session that wrote any version of the brief is excluded.
- `canon briefs approve --delegated` takes `--session` the same way (`INPUT_INVALID` without one). It is refused with
  `DELEGATION_REQUIRED` and the reason `SELF_APPROVAL` when its actor **or** its session matches any author record of the change; the message
  names the record. Renaming the actor inside one session does not pass.
- `SELF_REVIEW`: the same refusal when the latest plan review the approval rests on is by an author, that is, its reviewer actor or its
  session matches an author record; the message names the review and the record. Otherwise an author could review their own brief and let
  any third session approve it. It does not depend on the caller, so `canon briefs get` and `canon status` show it, with the next step
  that an independent reviewer records a new plan review.
- `SAME_SESSION` (0.63.1): the latest plan review was recorded in the approving session, whatever the two actor names are,
  or names no session, so the two cannot be compared. Another session approves, or an independent reviewer records a new
  plan review, which records its session (every `reviews brief` since 0.57.0 does). A review with no session shows in
  `canon briefs get` and `canon status`; approvals already recorded are not judged again.
- The order is: `NO_GRANT`, `PERSON_APPROVED` (0.68), the scope reasons, `POLICY_UNAPPROVED`, `UNATTRIBUTED`, `SELF_APPROVAL` (it
  needs no review, so an author is told at once), `NO_REVIEW`, `REVIEW_REVISE`, `SAME_ACTOR`, `SAME_SESSION`, `SELF_REVIEW`,
  `OPEN_BLOCKER`, `EDITS_NEED_REVIEW` (0.68), `UNANSWERED_WORDS`, and last `EDITS_UNSHOWN` (0.68), which the same call with the
  `--digest` it names clears.
- A brief whose contract no record carries is refused with `UNATTRIBUTED`, read right after the policy conditions. It was edited
  without `canon briefs attribute`, or the change was created before 0.56 and has no record. A line of `authors.jsonl` that does not
  parse (a merge conflict, a truncated write) is `UNATTRIBUTED` too, naming the line: a lost author cannot approve, and `canon briefs
  attribute` cannot repair it, so the line is fixed or removed in the file. `canon briefs get` and `canon status` show `UNATTRIBUTED`
  with the planner's next step. `SELF_APPROVAL` depends on the caller, so, like `SAME_ACTOR`, it shows only at approval time.
- A human approval (no `--delegated`) is not affected, and a brief approved before 0.56 keeps its approval: the check runs only when a
  delegated approval is made. canon does not prove an actor or a session; the independent review does.

## The starter policy `canon init` writes

A fresh `canon init` writes `.canon/policy.yaml` (skip it with
`--no-policy`; an existing file is never overwritten). `--policy
light|standard|strict` picks how much it asks for; the default is
`strict`:

The canonical list of these level names is `docs/cli/canon.cli.json`.

| Level | `spec_coverage` |
|---|---|
| `light` | `require_evidence: true` — every scenario needs evidence |
| `standard` | light, plus `require_cases: [failure]` — every feature surface needs a `@case:failure` scenario |
| `strict` | standard, plus `require_review: {}` — verifying/shipped subjects need an independent review |

```yaml
# canon policy level: strict
spec_coverage:
  require_evidence: true    # every scenario needs evidence
  require_cases: [failure]  # every feature surface needs a @case:failure scenario
  require_review: {}        # verifying/shipped subjects need an independent review

reviews:
  max_rounds: 3             # at most three review rounds per stage without an escalation
```

Every level writes `reviews: { max_rounds: 3 }` (0.61). `canon migrate` never adds it to an existing policy.

The first line names the level. The file carries comments explaining
each field, and a `light` or `standard` starter carries the next levels'
keys as commented lines: to raise the level, uncomment them and change
the level line, and a human approves the edit (next section). An
unknown `--policy` value exits 2, and so does `--policy` with `--no-policy`.

`canon status` prints the level under the policy settings
(`level: strict`, or `level: light — raise it by …` with how to raise
it) and in `--json` as `policy.level`. It reads the level line when the
file's leading comment block has one naming a known level; otherwise it
infers the level from the `spec_coverage` section, which must match a
level exactly (no `scope`, `exclude_lanes`, `require_audit`, `require_ci_run`, `require_proof`, or
non-default `require_review` settings); anything else is `custom`.
`policy.level` is `null` when there is no policy.

Every level loads with zero diagnostics. The policy is what `canon gate
check` grades the work against, so a human should review and approve
it, and every later change to it (next section). The agent doing the
work should not write its own grading policy. Narrow it with `scope:
[building, verifying]` to check evidence only for subjects in those
statuses (see `canon-gate`).

## Approving the policy

```bash
canon policy approve --approver <who> [--note <text>] [--repo <dir>]
```

A human approves the policy after reviewing `.canon/policy.yaml`, the first
time in the same answer that approves a subject's brief (0.16; see the skill's
working loop): while the policy was never approved, `canon briefs approve`
records both in one call. A policy changed since its approval is approved by
`canon policy approve` alone, never along with a brief. `canon policy
approve` is a human's decision: with a role declared (`--as` or `CANON_ROLE`)
it is refused with `ACTOR_DENIED` (exit 2, not retryable) unless it records the
answer the human gave in the conversation: show them `.canon/policy.yaml`, ask,
and on an explicit approval run it (the steps are in `canon skills get role-planner`) with `--relayed-via <tool>`, `--relay-ref <source>` (`GT-<number>` when the answer was given on a decision ticket), `--actor`,
`--approver` and `--note` (their name and words); the file then carries `on_behalf_of` and `quoted_from` (plus `relay`
with role, actor, tool). The human may run it themselves, for a policy-only change
or after the brief answer, supplying `--approver` and `--note`. It
writes `.canon/policy.approval.json` directly (nothing to promote):

```json
{
  "policy_digest": "sha256:<sha256 of the policy.yaml bytes>",
  "approved_by": "<who>",
  "approved_at": "2026-10-11T09:00:00Z",
  "note": "<text, or null>"
}
```

Commit it with the policy: the file is tracked, and neither canon's
`.gitignore` nor the one `canon init` writes ignores it. Running the
command again replaces the one approval file (replay-safe). With no
`.canon/policy.yaml` it is
refused (exit `2`), and so is an empty `--approver`.

**Done when:** `canon policy get` reports `approval: approved` and
`canon gate check` no longer prints `policy not approved`.

While a policy exists with no approval, `canon gate check` prints after
its result:

```
advisory: policy not approved: .canon/policy.yaml has no approval record (.canon/policy.approval.json); a human reviews it and runs `canon policy approve --approver <who>`
```

Once the policy's bytes no longer match the approved digest, or the
approval file cannot be read, the gate fails closed instead:

```
unreviewed-promotion policy — policy changed since approval: .canon/policy.yaml is sha256:<now>, but `<who>` approved sha256:<then> at <time>; … (--override-reason does not waive it); the human re-approves the policy in force with `canon policy approve --approver <human> --note "<words>"`, or restore the approved .canon/policy.yaml (and .canon/policy.approval.json) from git
```

`canon gate check` exits `1`; `canon subjects move` (the ship guard and
the reopen) refuses with `POLICY_APPROVAL_STALE`, or
`POLICY_APPROVAL_CORRUPT`, `POLICY_APPROVAL_DENIED` or `POLICY_APPROVAL_UNAVAILABLE` for an approval file that does
not read, and `--override-reason` does not waive any. For those, `gate check`, `policy get`, `status`, `subjects move`
and `briefs approve` give the same next step: restore read permission (denied), run again (unavailable), or restore the
file from git or approve again (corrupt). An unreadable file is no reason to approve the policy again. A policy never approved stays
an advisory. `canon status` prints the same text as a `warning:` line (and
in `--json` `warnings`). The record names who approved which bytes and
the gate fails when that no longer holds, whoever ran `policy approve`.
An agent never edits the policy
to pass the gate: it stops and asks the human, who re-approves or restores
it.

## `canon policy get [--json]`

Prints the policy path and current digest, and the approval state
(`approved`, `changed`, `unreadable` or `unapproved`) with the approver,
time and approved digest:

```
policy: .canon/policy.yaml
digest: sha256:37ea…
approval: approved
approved by: Ann
approved at: 2026-10-17T04:57:45Z
approved digest: sha256:37ea…
note: ok
```

For `changed` and `unreadable` it adds `gate: fails closed (…)` with the
human's way out. Read-only; it writes nothing.

## The closed CEL profile

Every expression is evaluated against exactly one variable, `record` (the
target kind's own fields — always `record.<field>`, never the raw
envelope), plus one registered function:

- `record.<field>` — any field the target kind declares. Nested objects
  (e.g. `record.actor.agent_id`) resolve to a bounded depth; deeply-open
  fields (an unconstrained `detail` blob) are readable but not field-
  checked at write time.
- `age_days(ts) -> int` — whole days between a timestamp field and a
  caller-supplied "now" (never the wall clock read inside the function, so
  the same expression against the same facts and the same `now` always
  evaluates identically).
- `has(record.<field>)` — CEL's built-in field-presence macro. Validates
  like a normal field read.
- CEL's operator grammar (`==`, `!=`, `&&`, `||`, `>`, `<`, `in`, the
  ternary `? :`) and macros (`map`, `filter`, `all`, `exists`,
  `exists_one`) are always available.

Nothing else is. There is NO `size()`, `matches()`, `contains()`,
`string()`, or any other CEL standard-library method — the profile is a
closed allowlist of exactly the one function above. A
`record.title.contains('x')`-shaped expression is rejected at WRITE time
with an `UnknownFunction` diagnostic, not deferred to a runtime failure.
Express the same check with `record.<field> == <literal>` / `in` / `has`
instead.

## Discovering what's bindable for a kind

Run `canon context --json` and read its `cel` section: for each record
kind it lists the bindable `record.<field>` names + types and the
callable function allowlist a `policy.yaml` predicate may reference. This
is the source of truth for "what can a CEL predicate for this kind
reference?" — it's derived from the same schema `canon format` validates
against, so there is no second, hand-maintained list to drift. See the
`canon-context` skill.

## Writing and validating an expression

An expression is compiled BEFORE storage: both parsing AND a full walk
(checking every `record.<field>` chain and every function call) run up
front. There is no "accepted but fails on first evaluation" path — a
type-invalid expression is rejected at author time with every diagnostic,
not just the first.

Evaluation is bounded by a wall-clock deadline (default 200ms): a
pathological expression is reported as budget-exceeded rather than
blocking. `now` is always caller-supplied — one `canon gate` run scoring
many records uses the same `now` across the batch for mutually consistent
results.

## Reading a write-time "expected …" diagnostic

Every rejection names what was expected, never a bare "invalid
expression":

- **Undeclared field** — `` `record.severty` is not a declared field of
  `task` (expected one of: actor, at, evidence_note, kind, schema,
  status, task_id, title) `` — check the name against `canon context`'s
  field list; a typo is the usual cause.
- **Undeclared variable** — `` `foo` is not a declared variable (expected
  one of: record) `` — only `record` (plus a `map`/`filter` loop
  variable) is ever in scope.
- **Unknown function** — `` `contains` is not an allowlisted function
  (expected one of: age_days) `` — a typo, or a CEL standard-library
  method the closed profile doesn't register.
- **Arity mismatch** — `` `age_days` expects 1 argument(s), got 0 ``.
- **Type mismatch** — `` `age_days` expects argument 0 of type
  `timestamp`, got `string` `` — the field passed isn't the type the
  function's signature declares.

## What never gets a CEL hook

Some knobs deliberately stay code, not configurable CEL: reward-scoring
functions, ingest/verdict-mapping transforms, and the content of an
evidence record itself. If a task looks like "let this record configure
its own evaluation logic," it is out of scope — raise it as a design
question rather than adding an expression field. Conditional logic about
what a record *means* lives in `policy.yaml`/`applies_when:`, evaluated
against the record's fields, never inside the record.

## Sampled audits: `spec_coverage.require_audit`

Optional; absent means no audit is ever owed (a recorded `refuted` audit
is still `false-success` regardless — see `canon-gate`).

```yaml
spec_coverage:
  require_audit:
    rate: 0.1                  # required: a number in [0, 1]
    seed: "2026-q4"            # optional string; default ""
    scope: [verifying, shipped] # optional subject statuses; this is the default; [] = every scenario
```

`spec_coverage.exclude_lanes` applies. A malformed `require_audit` —
unknown key, missing `rate`, `rate` out of range or a string, bad
`scope`, `null` or a non-mapping — poisons the whole `spec_coverage`
section: the gate reports `uncovered-cell spec_coverage — ... unusable`
rather than checking anything under it.

Sampling is deterministic. A scenario is in the sample iff the first 8
bytes of

```
sha256(seed || 0x00 || project_id || 0x00 || scenario_id)
```

read as a big-endian u64, are less than `rate · 2^64` — computed exactly,
as a comparison against `ceil(rate · 2^64)`, so `rate: 0` samples nothing
and `rate: 1` samples everything. A sampled in-scope scenario whose
latest audit is missing or `indeterminate` is `uncovered-cell`; with
`shipped` in `scope`, `canon subjects move <id> --to shipped` also refuses
it. `canon context` and the `canon status` policy line show
`require_audit=(rate=… seed=`…` scope=…)`.

## CI evidence: `spec_coverage.require_ci_run` (0.40)

Optional; absent means nothing is asked of where evidence came from.

```yaml
spec_coverage:
  require_ci_run: {}           # every default
  # require_ci_run:
  #   scope: [shipped]         # subject statuses the gate and the ship guard watch; this is the default; [] = every scenario
  #   min_cases: 120           # optional: the fewest cases (passed + failed over the record's reports) a run may have run
```

For every in-scope scenario (`spec_coverage.exclude_lanes` applies) that has
declared evidence, its newest record (the latest `at`; an audit is not one)
must be a CI record (`canon evidence add-all --from-ci`, see
`canon-gate`) of the code as it stands now, from a run that ran enough
cases. The first thing that is wrong is the scenario's one violation, and
its reason is in the detail:

| reason | the newest record | class |
|---|---|---|
| `no_ci_run` | has no `ci` block (a person or an agent wrote it; a newer one than the CI's counts) | `uncovered-cell` |
| `code_tree_unknown` | cannot be compared: git did not give the code tree now | `uncovered-cell` |
| `other_code_tree` | is of another code tree than the one now (none recorded is another) | `stale-evidence` |
| `dirty_worktree` | says its work tree differed from `HEAD` | `uncovered-cell` |
| `short_run` | ran fewer than `min_cases` cases | `uncovered-cell` |

A scenario with no evidence at all is the evidence requirement's
(`require_evidence`), not this one's. The code tree compared is the one
`canon gate check` already uses for stale evidence; commit shas are not
compared (a record commit changes `.canon/` only). `canon gate check`, the
`verifying → shipped` guard and `canon status`' red flag on a shipped subject
are one decision. `--override-reason` does not waive it: a repo that wants out
changes the policy, and a human approves that. The default scope `[shipped]`
means a shipped subject goes red again when its code changes, until CI records
the suite at the new code: it assumes CI records on every push to the main
branch.

`min_cases` is an integer of 1 or more. An unknown key, `null`, `0`, a
negative or non-integer `min_cases`, a bad `scope` or a non-mapping poisons
the whole `spec_coverage` section, like the other sub-sections. A policy with
`require_ci_run` is level `custom`. `canon context` and the `canon status`
policy line show `require_ci_run=(scope=… min_cases=…)`; there is no line
without the key.

## Where it ran: `spec_coverage.require_proof` (0.56)

Optional; absent means nothing is asked of where the code under test ran, and a
repo answers as it did in 0.55.

```yaml
spec_coverage:
  require_proof: {}            # every default
  # require_proof:
  #   scope: [verifying, shipped]   # subject statuses the gate and the ship guard watch; this is the default; [] = every scenario
  #   mode: require                 # `require` (the default) or `warn`
```

A scenario carries a proof level from its `@proof:package`, `@proof:stack` or
`@proof:live` tag (`canon scenarios create --proof <level>`; the tag is read at
`canon inventory sync`); with no tag it is `package`. The set is closed and
ordered `package < stack < live`: it is not a vocabulary enum, because the order,
the default and the `live`-only rules depend on it. A record carries the level it
was recorded at (`canon evidence add --proof`, see `canon-gate`).

For every in-scope scenario (`spec_coverage.exclude_lanes` applies) that has
declared evidence, its newest record (the latest `at`; an audit is not one)
must prove at least the scenario's level. The scenario's one violation, and the
reason in its detail:

| reason | the scenario | the newest record | class |
|---|---|---|---|
| `live_proof_missing` | `@proof:live` | is not `live`, or names no environment | `uncovered-cell` |
| `stack_proof_missing` | `@proof:stack` | is `package` | `uncovered-cell` |
| `proof_tag_invalid` | has a `@proof:` tag outside `package\|stack\|live` | not read | `uncovered-cell` |

`live` evidence also satisfies `stack`. A scenario with no evidence at all is the
evidence requirement's (`require_evidence`), not this one's. A newer `package`
record after a `live` one reopens a `@proof:live` scenario, as a newer person's
record reopens `require_ci_run`. canon does not check that `--environment` is
true: the reviewer of the scenario does.

| `mode` | `canon gate check` | the ship guard |
|---|---|---|
| `require` (the default) | each cell is an `uncovered-cell` violation | with `shipped` in `scope`, `canon subjects move <id> --to shipped` refuses it; `--override-reason` does not waive it |
| `warn` | one `proof_missing` advisory per scenario (`advisories[]` of `--json`, shaped like `stale_evidence`); exit 0 | does not ask |

`canon status` reads the same decision as a subject's red under `require`. `off`
is not a `mode`: omit the section to turn the check off. An unknown key, `null`, a
`mode` other than `require` or `warn`, a bad `scope` or a non-mapping poisons the
whole `spec_coverage` section (`uncovered-cell spec_coverage`, naming the allowed
keys or values), like the other sub-sections, so a typo fails closed. When
`require_ci_run` and `require_proof` both cover a scenario, its newest record must
satisfy both (a CI job on the live host records `--from-ci --proof live
--environment …`), or the repo separates them by `scope` or `exclude_lanes`. A
policy with `require_proof` is level `custom`, and changing the policy needs
`canon policy approve`, as today. `canon context` and the `canon status` policy
line show `require_proof=(scope=… mode=…)`; there is no line without the key.

## Effect-aware risk tiers

The optional `risk_tiers` section is not CEL. Absent means no risk-approval
check. A present section must be a mapping of tier names to:

```yaml
risk_tiers:
  high:
    rank: 3
    paths: ["src/auth/**"]
    effects: ["secret-access"]
    min_human_approvals: 1
```

Malformed sections or entries are retained as a policy diagnostic and make
`canon gate check` fail closed with `uncovered-cell risk_tiers — risk_tiers
policy-invalid: ...`; they are never treated as an empty map. The gate
selects the highest-ranked tier against the current, faithful
`EvidenceRecord` generation. A current `evidence_sha` and an explicit
`surface_ref`/`effect:<kebab-slug>` binding are required for a tier that
requires approval. Surface refs are validated syntax and attestation input,
not proof that the caller's path is authoritative; configured rules cannot
be bypassed by declaring a safe ref.

Approval text is also only an attestation unless identity is verified.
An approval counts only with a detached SSH signature that verifies
against the signers pinned by `approval.allowed_signers`, and
`--approval-role human`. `CANON_ACTOR`, arbitrary caller strings, and
agent roles do not count.

## `staleness:` (commit-based staleness)

```yaml
staleness:
  mode: require             # off | warn | require; absent means require
  max_commits_behind: 300   # a number or {cel: ...}
  surface_scoped: true      # a boolean or {cel: ...}
```

`canon gate check` degrades green evidence to `stale-evidence` once the code moves under it: a changed path that
matches the record's surface, or HEAD more than `max_commits_behind` commits past the record. `mode` says what
the gate does with that check:

| `mode` | The check | `canon gate check` |
|---|---|---|
| `require` (the default) | runs | each stale cell is a `stale-evidence` violation |
| `warn` | runs | the stale cells are one `stale_evidence` advisory (the first 20 items and the total, in `advisories[]` of `--json`); the exit status is as if they were green |
| `off` | does not run: no violation, no advisory, no git process | no `stale-evidence` from commits |

Under `off`, `canon status` asks git nothing for staleness either and prints no `STALENESS_UNRESOLVABLE`;
`max_commits_behind` and `surface_scoped` may stay in the file and are ignored. The mode does not change the
`stale-evidence` that is not about commits (a bound file whose bytes are gone, evidence of other steps than its
scenario has now, `spec_coverage.require_ci_run`'s `other_code_tree`), and it does not change the risk-tier check: with `risk_tiers` declared, an approval older than
a commit that changed its paths does not count in any mode, and that check still reads git.

A `mode` other than `off`, `warn` or `require`, or an unknown key under `staleness:` (`enabled`, say), is an
`uncovered-cell staleness — ...` violation naming the allowed values or keys, and the check keeps running as
under `require`: a typo never reads as off. Setting the mode is a policy change, so run `canon policy approve`
as for any other edit. `canon context` shows `mode` beside `max_commits_behind` and `surface_scoped`.

## `test_targets:` (the test behind a record, 0.68)

```yaml
test_targets:
  mode: require             # warn | require; absent means warn
```

A record of a `cargo nextest` report names no file, so `canon gate check` looks the test up by name among the `.rs`
files of the package the report names (`canon skills get canon-gate`, "The test behind a record"). `mode` says what a
test that is gone does:

| `mode` | `canon gate check` |
|---|---|
| `warn` (the default) | the `missing_tests` advisory; the exit status is as if the test were there |
| `require` | `stale-evidence` for each such scenario |

To turn it on: read the advisory (`canon gate check --json` lists every item), record fresh evidence where the test
exists under another name, retire or supersede the scenario where the behavior is gone, then set `mode: require` and run
`canon policy approve`. An older canon does not know the key and fails on it, so upgrade every checkout and CI first. A
value other than `warn` or `require` is an `uncovered-cell test_targets — ...` violation.

## Experimental: `experimental.evidence_binding`

Off by default. Holds scenario evidence to a minimum strength —
`artifact` (a file bound by `canon evidence add --artifact`) or `report`
(a JUnit/Cucumber report whose matched case passed, `--report`) — in
`mode: warn` (advisories only) or `mode: require` (gate violations),
optionally narrowed by `case`, `lane`, and subject-status `scope`. See
`canon-gate` for the full contract.