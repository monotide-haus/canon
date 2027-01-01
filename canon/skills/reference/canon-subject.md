# canon-subject

A **Subject** is canon's first-class handle on the durable product unit a
team plans, designs, builds, verifies, and ships across MANY changes and
MANY scenarios. This skill covers the subject-write-first contract every
domain agent follows.

## Vocabulary rule (non-negotiable)

- **"feature docs" / ".feature files" = Gherkin behavior specs** — the
  `.feature` corpus `canon format`/`canon inventory sync` validate. "Read
  the feature docs" ALWAYS means the Gherkin files, never a Subject.
- **"subject" = the management record** authored by `canon subjects create`.
  A Subject is the product unit; its `.feature` files are its behavior
  specs. Never the same word.

A Subject links, but does not contain, its work. Two joins, each
authored in one place:

- **Changes**: `change_ids` on the Subject, appended by `canon subjects adopt`.
- **Scenarios**: the `@subject:<id>` tag on each Gherkin scenario,
  indexed onto `Scenario.subject_id` by the scenario index (rebuilt by
  `canon inventory sync`, and refreshed on disk by the commands that write
  records; `canon status` and `canon gate check` read it as the refresh
  would leave it, without writing).
  The Subject record carries no scenario list — the spec corpus is the
  only source, and the Subjects report panel, the `scope` of the lint rules, and
  the shipped gate all read it from there. To link a scenario, tag it;
  the next `canon status` or `canon gate check` reads the tag. There is
  no subject-side command for it.

## The 4-step loop

Every substantial piece of work starts at a subject write.

### 1. Context → author or update the Subject FIRST

Write (or update) the Subject before touching anything else, so every
downstream artifact has a `subject_id` to pin to.

```bash
# record kinds, enum domains, policy requirements
canon context --repo .
canon subjects create --id subject-domain-loop \
  --domain dev --title "Subject domain loop" \
  --summary "The durable product unit + its per-domain loop" \
  --owner-role implementer
```

- `<id>` is a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`) — the durable
  `subject_id` join key, never renumbered once assigned.
- `--domain <d>` is checked twice at write: SHAPE (a kebab-case slug),
  then MEMBERSHIP against the domain set THIS repo has activated.
  Canon ships no opinion about how a team slices its work — the set is
  resolved from the vocabulary, so a studio declaring
  `combat`/`economy`/`live-ops` authors against those and canon's base
  set (`planning`, `design`, `dev`, `data`, `test`, from `canon.core`)
  carries no authority there. Extend or replace it in your own
  `.canon/vocab/<id>/enums.yaml` under the `domain` key, activated by a
  `canon.project.yaml` profile (see `canon-vocab`) — never a canon code
  change. A non-member is refused with the legal set named
  (`expected one of: …`), so a typo cannot silently mint a category that
  then splits every `--domain`-filtered read. A repo that declares no
  `domain` enum has no constraint and accepts any slug. Run
  `canon context` to see the set in force.
- `--summary` is optional; `--owner-role` defaults to `implementer`;
  `--actor` defaults to `canon`. A freshly-authored Subject with no
  adopted changes and no tagged scenarios is a valid minimal record and
  starts at status `proposed`. `--json` prints the written record. Several
  subjects at once: `--input` takes inline JSON, a file or `-`; an array (or
  NDJSON) is a batch validated before any write, with `id` holding the
  id and the other keys the argument names in camelCase (`canon schema subjects.create --json` shows `input`, its limits and a complete `example`; `canon schema subjects.create --schemas --json`
  gives `Input`, the schema of one document). Writing an identical subject
  again is a no-op reported `unchanged` (`data.unchanged`).

### 2. Retrieve subject-scoped strategy memory BEFORE working

```bash
canon retrieve --for-role dev --domain dev --subject subject-domain-loop --top 5
```

- `--regime <key>` XOR the derived pair `--domain <d> [--subject <id>]`:
  give the full regime key directly, OR let retrieval derive it. Never both.
- With `--domain`/`--subject`, retrieval tries `<domain>-<subject_id>`
  first, then `<domain>` — a subject's own lessons win, falling back to
  the domain's shared memory when the subject is new.
- Fail-soft: an empty/missing store degrades to an empty guidance list,
  never a nonzero exit. See `canon-retrieve` for the full contract.

### 3. Work → pin every artifact to `subject_id`

- **Scenarios**: `canon scenarios create --id <tag> --subject <subject-id>` emits
  the `@subject:<subject-id>` tag; the scenario index maps the tag onto
  the scenario's `subject_id` the next time a command reads it (no sync
  step; see `canon-inventory`). A malformed/absent tag leaves it unset
  (fail-soft), never an error. See `canon-authoring`.
- **Changes**: adopt imported plan changes under the Subject (see
  [Adopt flow](#adopt-flow)).
- **Reviews / evidence / divergences**: authored as usual (`canon reviews scenario`, `canon findings create`, `canon gate check`, the `canon divergences` leaves) against
  the Subject's scenarios and adopted changes — the join spine carries
  them back through `scenario_id` and `change_id`. See `canon-review`
  for the finish-a-subject order.

### 4. Verdicts / trajectories → learn (knowledge out)

As work is reviewed, verdicts ingest under the subject-scoped regime
(`canon ingest-records`), so `canon strategies` distills strategies keyed to
this subject and domain — the exact memory step 2 retrieves next time.

**Done when:** `canon subjects get <id>` reports the status you moved it to
(`shipped` is the end of the loop) and `canon gate check` exits `0`.

## Status lifecycle + the shipped evidence gate

`canon subjects move <id> --to <state> [--override-reason <text>] [--reason <text>] [--actor <id>]`
performs a policy-gated transition.
The legal chain:

```
proposed → specced → building → verifying → shipped
```

plus **shipped → verifying** to reopen a shipped subject (with
`--reason`, below) and **any state → retired** (a subject can be retired
from anywhere). Any other transition is rejected by failure class, exits
1, and leaves the record UNCHANGED (fail closed).

Under advisory mode (0.62; see `canon-policy`) a move that only process reasons stand against is made: each reason is a warning, and
the subject's record names it. When the mode ends, `canon gate check` asks a subject shipped this way for what is missing.

```bash
canon subjects move subject-domain-loop --to specced
canon subjects move subject-domain-loop --to building
canon subjects move subject-domain-loop --to verifying
# gated — see below
canon subjects move subject-domain-loop --to shipped
```

On success the status updates in place; `--json` prints the updated
record. On a gate block it prints violations by failure class to stderr,
exits 2 (the code names the condition: `SUBJECT_APPROVAL_REQUIRED`, `EVIDENCE_STALE`, `LAYOUT_MIGRATION_REQUIRED` or `SUBJECT_INVALID`; several causes are `error.details[]`), and the record is unchanged.

**Corpus-wide, the same join:** `canon gate check` with
the lint rules of `.canon/policy.yaml` about scenarios (`evidence-missing`,
`case-missing`, …) take this gate past one transition — it left-joins the WHOLE Scenario corpus
against evidence, so an unimplemented or mismatched spec is reported
whether or not a Subject links it. The `scope` of a rule narrows
blocking to subjects in named statuses, and `@subject:<id>` tagging is
what brings a scenario into that scope. See `canon-gate`.

**The `verifying → shipped` evidence gate:** shipping additionally
requires that the Subject OWNS at least one scenario (one whose latest
synced generation carries `@subject:<id>`), and that EVERY owned
scenario carries a latest, non-`Divergent` verdict in the ledger (the
same last-wins rule `canon gate check` uses; a record keyed by both a
task and the scenario counts for the scenario). With
`cases` of `case-missing` set, every feature surface the Subject
owns must also carry a scenario of each required `@case:` (e.g. one
`@case:failure`) — attested golden-path scenarios alone do not ship. A
Subject with no tagged scenario is refused rather than shipped on an
empty set; so is one whose `scenario` records route away from the
gate's rung. A `Divergent` latest verdict is refused as `uncovered-cell`
unless a reviewer accepted it (`canon divergences accept`, see
`canon-gate`): the hint names both ways out. Newest evidence of other steps
than the scenario has now is `stale-evidence` (0.68, `EVIDENCE_STALE`;
`--override-reason` does not waive it). Re-verification: a blocker
closed `fixed` keeps blocking, and a chore's approval keeps the subject
from shipping, until every evidenced scenario has evidence recorded after
the close or the approval; the refusal names the scenarios and the
`canon evidence add-all` command. A blocker also waits for one review of the fix
by somebody who did not write it (0.68), and the refusal names that review.
`canon status` names the move only when it would be made; otherwise it names the
first reason against it and the command that takes the step (0.68). Each refusal prints by
failure class (`uncovered-cell`), carries a `hint`,
exits 2, and the status stays `verifying`. `retired` is not gated.

**The brief (0.16, 0.17, 0.19):** `verifying → shipped` also refuses where a brief
exists and is not approved, read exactly as `canon status` reads it (one
shared check, so status says `ship` only when this passes): the subject's
scope (every change the subject answers for, see below) has a canon `.canon/changes/<change>/brief.md`
with no `Approved:` line outside HTML comments and code fences, or whose
approval no longer stands because the scope a person approved was edited after they
answered (`BRIEF_APPROVAL_STALE`, naming the changed sections; see
`approve` below). It also
refuses while `canon briefs check` has blocker findings for that change,
which include a flow step with no scenario or no failure scenario (the
coverage rules gate shipping, never approval). It runs with or without
a policy. The refusal is an `unreviewed-promotion` naming the subject, and
says what to do:

```output
output: canon subjects move: SUBJECT_INVALID — unreviewed-promotion demo-subject — verifying → shipped: brief not approved — .canon/changes/c-demo/brief.md has no `Approved:` line; a human must answer the brief, and only from that answer the agent will record their words with `canon briefs approve c-demo --approver <the human> --note "<their words>"`
output: canon subjects move: refused — get the human's answer to the brief and record it with `canon briefs approve`, or pass --override-reason <text> to move anyway; the waiver is recorded on the subject
```

For a change from an external plan, the canon `brief.md` holds a
`Source: <path>` line pointing at the plan; the same reason applies to
it, and the human's answer is recorded there with `canon briefs approve
<c> --approver <the human> --note "<their words>"`.

Never record the approval without the human's answer. When there is no brief to
answer (no adopted change, or a newest change with no canon
`brief.md`), the move is not refused: it
prints ``canon subjects move: advisory: <id>'s brief is not approved —
its newest adopted change `<c>` has no brief (no
.canon/changes/<c>/brief.md), so there is no
brief to answer and shipping is not refused`` (or `— <id> adopts no
change, so …`), and status shows the brief as not approved, as an
advisory. `subjects[].brief.enforced` in `canon status --json` says
which case applies. A brief that says the human ships changes who runs
the transition, not the check.

This refusal is a backstop, and so is the evidence one: shipping is not
the first thing an unapproved brief stops. The agent writes the brief,
runs `canon briefs check` until it has no blockers, then shows it to the
human and asks, and nothing is built or attested for the subject until the human
answers. `canon evidence add` refuses (exit 2, nothing staged) a
scenario whose `@subject` owner, or a task whose change
an adopting subject, has an enforced, unapproved brief, through the same
check; see `canon-gate`.

**A subject answers for the changes it tags, approved or adopted as chores
(0.31).** Reopen, ship and `canon status` judge every adopted change that is
(1) *tagged*: a scenario the subject owns is tagged `@flow:<change>.*`;
(2) *approved*: its brief has an `Approved:` line, even if the brief's contract was
edited since, and even if the tags were removed; or (3) a *chore*, which has
no scenario to tag and so governs from the moment it is adopted. They pass
only when every one of them reads as approved now; an unapproved one and one
edited in the scope a person approved (`BRIEF_APPROVAL_STALE`) are named for
different reasons, and the answer does not depend on the order the changes
were adopted or approved. The ship guard's brief-structure check runs over
all of them. When several block, the hint is one
``canon briefs approve <id>+ --approver <the human> --note "<their words>"``
line naming every blocking change; a reopen refusal cannot be passed with
`--override-reason`, a ship brief refusal can. A change never approved, not a
chore and tagged by no scenario is a *pending draft* and blocks nothing: the
reopen and ship transitions print one line naming every pending draft
(stderr, and `meta.warnings` with `--json`): ``<change> is a pending draft
(never approved, not a chore, no scenario tagged `@flow:<change>.*`): not part
of this transition, which judges the subject's tagged, approved and chore
changes``, and `canon status` marks them "not yet part of the subject's
scope" (`pendingDrafts` in JSON) while still asking the human to answer a
draft's brief. A subject with no such change at all keeps the older rule: its
newest adopted change awaits its first approval.

**Evidence follows the scenario.** A scenario tagged `@flow:<change>.<F-id>`
answers only to the changes its tags name (counting only changes the subject
adopted); an edit of another change's brief never blocks it. An untagged
scenario (one whose tags were removed reads the same) answers to every adopted
change with an `Approved:` line, a chore included, so an approved change whose
approved scope was edited since refuses it (`BRIEF_APPROVAL_STALE`); an unapproved chore blocks
reopen and ship, never evidence. When no adopted change has an approved line,
a scenario with evidence recorded before the subject first adopted a change
(and without a brief override) needs no brief, and one without answers to the
newest adopted change. A task answers to its own change. So planning the next
change for a `building`, `verifying` or `shipped` subject does not freeze
re-verification of its existing scenarios; scenarios written for the new
change (`canon scenarios create --flow <F-id>` tags them) wait for its approval.

### The review guard (`review-missing` and `open-blocker`, opt-in)

When `.canon/policy.yaml` sets these rules at `error` (see
`canon-review`), every status write also runs the review checks and
prints on stderr which it ran or skipped:

```output
output: canon subjects move: review guard for building → verifying
  ran unreviewed-promotion — every owned scenario needs a review by an actor, and from a session, other than its evidence's
  ran open-blocker — 1 adopted change(s) checked for open blocker findings
```

A target outside the scope prints `skipped
unreviewed-promotion — `specced` is not in the scope of `review-missing`. A
transition INTO an in-scope status with gaps — an owned scenario with no
qualifying review (`unreviewed-promotion`), or an open blocker finding
on an adopted change (`open-blocker`) — prints the violations, exits 2,
leaves the record unchanged, and names `--override-reason`. `shipped`
also refuses a `false-success` (a scenario whose latest audit is
`refuted`) and, when the scope of `audit-missing` covers `shipped`, an owed
sampled audit; see `canon-gate`. With `ci-run` covering
`shipped` (the default scope) it also refuses a scenario whose newest evidence
is not a CI record (`canon evidence add-all --from-ci`) of the
code as it stands now from a run of at least `min_cases` cases: one
`uncovered-cell` or `stale-evidence` per scenario with its reason
(`no_ci_run`, `other_code_tree`, `dirty_worktree`, `short_run`,
`code_tree_unknown`). `--override-reason` does not waive it; see
`canon-policy`. `canon status` flags a shipped subject red for the same reason.
With `proof-level` at `error` covering `shipped` (the default
scope has it) it also refuses an owned `@proof:live` scenario whose newest evidence
was not recorded with `--proof live` (`live_proof_missing`) and a `@proof:stack`
scenario whose newest evidence is `package` (`stack_proof_missing`), one
`uncovered-cell` per scenario; `--override-reason` does not waive it either.

```bash
canon subjects move demo-subject --to verifying \
  --override-reason "reviewer out until Monday" --actor lead
```

`--override-reason "<one line>"` waives ONLY `unreviewed-promotion` (the
review gaps and the brief check) and `open-blocker` — never a ship-gate
verdict or case gap, never unreadable routing. A waived brief is recorded
as `{ class: unreviewed-promotion, subject: <subject id> }`. It prints
the `waived ...` lines and `override recorded by
`lead` for the N violation(s) above: <reason>`, and records on the new
Subject record exactly the violations it let through:

```yaml
status_override:
  to: verifying
  reason: reviewer out until Monday
  waived:
    - { class: unreviewed-promotion, subject: world.demo.01 }
  actor: { agent_id: lead }   # from --actor, default `canon`
```

A blank or multi-line reason exits 2. The waiver is cleared on the
subject's next status write, so it never outlives the status it was
granted for. While it stands, `canon gate check` lists the recorded gaps
as advisories instead of failing; a gap it did not record (a blocker
raised later, a scenario tagged later) still fails the gate. Without
these rules, nothing is printed and nothing changes, except that
`shipped` still runs the brief check above.

### Reopening a shipped subject (0.18)

A follow-up on a shipped subject (a fix, a review round, a scenario its
gate now misses) reopens it: reopen, add tasks to the approved change,
scenario, evidence, review, ship.

```bash
canon subjects move demo-subject --to verifying \
  --reason "follow-up: the retry path leaks a file handle" --actor impl
```

```output
output: canon subjects move: reopened `demo-subject` from shipped, recorded by `impl`: follow-up: the retry path leaks a file handle; keep the follow-up in its approved change `c-demo`, then scenario, evidence and review; shipping again runs every guard
output: canon subjects move: demo-subject → verifying — written directly; nothing to promote
```

- `--reason "<one line>"` is required for `shipped → verifying` (exit 2
  without it, as for a blank one) and optional on every other transition,
  where it is an audit note. The new record carries it with the actor as
  `status_reason: { reason: …, actor: { agent_id: impl } }`; a reopen also
  records the change the work goes into:
  `reopen: { reason: …, change: c-demo, actor: { agent_id: impl } }`. The
  next status write clears both, as it clears a waiver.
- Inside the approved scope it needs no human: every change the subject
  answers for (tagged, approved or chore) has an approved brief, or there
  is no brief to answer.
  Otherwise it refuses, exit 2, naming the brief to approve, and
  `--override-reason` does not waive it:
  ``unreviewed-promotion demo-subject — shipped → verifying: reopening needs the approved scope, and the brief is not approved — .canon/changes/c-next/brief.md has no `Approved:` line; …``.
- The review guard does not run on a reopen (it prints `skipped … — a
  reopen moves the subject back to fix its gaps; shipping again runs
  it`). `verifying → shipped` afterwards runs every guard above again.
- A policy that fails closed (`POLICY_APPROVAL_STALE`,
  `POLICY_APPROVAL_CORRUPT`, `POLICY_APPROVAL_DENIED`: see `canon-policy`) refuses the reopen and
  the ship, and `--override-reason` does not waive it.
- `canon changes create` on a shipped subject prints the reopen command
  (`canon subjects move <id> --to verifying --reason "<why it reopens>"`)
  in its output and `meta.next`.
- `canon status` flags a shipped subject whose gate went red (whatever
  `verifying → shipped` would now refuse it on) and its only step is
  this reopen.

## Adopt flow

Planning docs written outside canon become change/task records via
`canon ingest-plans` (see `canon-plan-import`), but that stops at import.
`canon subjects adopt` lifts an imported change into a managed Subject:

```bash
# import → change/task rows
canon ingest-plans --repo .
# link change → subject
canon subjects adopt subject-domain-loop \
  --change subject-domain-loop-plan
```

A change made with `canon changes create` (below) is recorded and adopted
already. A `tasks.md` in it is an optional work note nothing gates on
(`canon changes create` no longer writes one); an existing one is still read:
`canon evidence add --task` and `canon tasks done` read the file as it is,
and a flip re-imports that change itself. Run `canon ingest-plans` for a
plan written outside canon, or when `canon query --kind task` must list
rows nobody has flipped yet.

`adopt` adds the subject to the change's `subject_ids` and the change to
the Subject's `change_ids`, so `canon query --kind change --change <id>`
and `canon query --kind subject` agree on the link from both ends. It
writes only the side that lacks the link, so rerunning it on a linked
pair writes nothing and exits `0`.

A change may belong to several subjects (0.18). Adopting it under a
second subject adds that subject, never re-points the change, and says
so:

```output
output: canon subjects adopt: linked change `refactor-core` to subject `editing` as well; the change now belongs to `perception` and `editing` — written directly; nothing to promote
```

Every reader joins a subject to its changes from both sides (the
subject's `change_ids`, and every change whose `subject_ids` names it):
the open-blocker rule, the status guard, `canon status`, the brief and
the evidence refusal. An open blocker on a shared change gates each
subject it belongs to. A change written before 0.18 names one subject as
`subject_id`; it reads, and `canon query --kind change --json` shows it,
as a one-element `subject_ids`.

The two records cannot be written atomically, so the subject is written
first: a half-done adoption still has that change's open blockers
counted. If the change write then fails, `adopt` exits `2`, names the
subject that now lists the change, and prints `canon subjects adopt
<subject_id> --change <change_id>` to complete it.

`canon changes create --id <slug> --subject <S>` and `canon subjects adopt
<S> --change <change>` print a warning on stderr, and in JSON
`meta.warnings`, when `<S>` is `building`, `verifying` or `shipped` and the
change's brief is not approved. The warning says the subject's existing
scenarios keep accepting evidence and the subject can still be reopened and
shipped for its approved scope while no scenario is tagged `@flow:<change>.*`;
once one is, the subject cannot ship until the brief is approved. The draft is
pending until then: the reopen and ship guards judge only the changes the
subject answers for (tagged, approved or chore), so a shipped subject can
reopen, re-verify and ship again while the draft waits; `canon status` still
lists it.

**Done when:** `canon subjects get <id>` lists the change in the subject's
`change_ids` and `canon query --kind change --change <change>` lists the
subject in the change's `subject_ids`.

### Taking a draft change back out: `canon subjects unadopt`

```text
canon subjects unadopt <S> --change <change> --json
```

Removes the link on both records and keeps the change and its brief, so the
draft can be adopted elsewhere (a `proposed` holding subject, say) while the
live subject keeps shipping. It is refused with `SUBJECT_CONFLICT` (reason `APPROVED_BRIEF` or `FLOW_TAGGED`)
for a change whose brief carries an `Approved:` line, and while a scenario
the subject owns carries a `@flow:<change>.*` tag (it would fall back to an
older approval; remove or retag those scenarios first, the hint names them);
an unlinked pair is a no-op.
The refusal for an approved brief (`APPROVED_BRIEF`) is not a dead end: its
hint names `canon changes defer` and `canon changes drop`, the human's way to take
an approved change out of the work (next section).

### Closing a change: `canon changes defer`, `canon changes drop`, `canon changes reopen`

Three leaves are the human's, with `briefs approve`, `policy approve` and
`divergences accept`: the human-only leaves are six, and each refuses every
agent role (`ACTOR_DENIED`) unless it records the answer the human gave you
(`--relayed-via`). When the human says a change is not wanted or not in this
release, ask with the harness question tool, count only an explicit answer, then
record it:

```text
canon changes defer <change> --reason "<their words>" --ref <link or date> --approver <their name> --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>
```

`canon changes drop <change>` takes the same options (`canon skills get
role-planner` has the steps). **Defer** is for "not this release": `canon changes reopen <change>` brings it back, and the reopened change needs a new
`briefs approve` (the earlier `Approved:` line no longer counts). **Drop** is the
end: a dropped change cannot be reopened (`CHANGE_CONFLICT`, reason `DROPPED`).
A shipped change cannot be closed (reason `SHIPPED`), a closed one cannot be
closed again (`CLOSED`) and a change that is not deferred cannot be reopened
(`NOT_DEFERRED`). The change's evidence, reviews and findings stay as they are
(`CHANGE_RECORDS_KEPT`). `briefs approve` and `scenarios create --flow <F-id> --change
<change>` on a closed change are refused (reason `CLOSED`).

A closed change drops out of the requirements: the subject no longer answers
for it and the scenarios only closed changes made are not asked for.

- `canon status --json`: `data.subjects[].setAsideChanges` (each `change`,
  `state`, `reason`, `refs`, `approver`, `at`) and `setAsideScenarios` (each
  `scenario`, `project`, `changes`), both omitted when empty.
- `canon gate check`: the advisory `closed_change`, one line per closed change
  and per set-aside scenario; it never fails the gate.
- `canon query --kind change_state --change <change>` reads the current state;
  `--history` adds the records before a reopen.

### A change that another one replaced: `canon changes link --replaced-by`

When a later change replaced the plan of an earlier one and no human has decided
to close it, record the fact; this is an agent's call, not one of the human-only
leaves:

```text
canon changes link <replaced> --replaced-by <change> --reason "<why>" --actor <your actor id>
```

`canon changes get` and `list` show `replacedBy` on the replaced change and
`replaces` on the other, and `canon status --json` lists both in
`data.subjects[].replacedChanges`. No verdict moves: the approval stands, `gate
check` judges the replaced change as before, and it is closed only by the human's
`changes drop` (`status` names the command while the change is open and has not
shipped). `changes unlink <replaced> --replaced-by <change>` takes the record off.
The replacing change must exist; the change itself (`CHANGE_CONFLICT`, reason
`SELF_REPLACE`) and a circle (`CYCLE`) are refused.

### Starting a new change: `canon changes create`

For a change that does not exist yet, one command writes it and records
it adopted:

```bash
canon changes create --id add-login --subject auth --title "Add login" --actor planner-1 --session 0f3a9c
```

```output
output: canon changes create: wrote .canon/changes/add-login/brief.md
output: canon changes create: recorded change `add-login` adopted into subject `auth` — written directly; nothing to promote
```

- **Records the author.** `--actor` and `--session` (or `CANON_ACTOR` and
  `CANON_SESSION`) are required: the first record of
  `.canon/changes/<slug>/authors.jsonl` is written with the skeleton's digest.
  After every edit of the brief the planner runs `canon briefs attribute <slug>`
  with the same flags; a delegated approval (`canon-policy`) is refused to the
  actor and session of every record.
- **Writes** canon's own change dir, `.canon/changes/<slug>/`, holding
  `brief.md` and `authors.jsonl`: the PRD skeleton (`# <title>`, then the sections intent,
  desired outcome, user flow, step detail, acceptance, questions and
  assumptions, out of scope, each an empty `##` section under its English
  heading; no comment, no hint: `canon briefs get` and the brief-shape skill
  carry each section's guidance, in the repo's `language:`), so the file
  starts unapproved. The intent section's first paragraph holds the
  title, which imports as the change summary. `--change-kind chore` writes the
  short chore brief instead (intent, category, invariants, checks, out of
  scope; see brief workflow below). No `tasks.md` is written:
  `canon status` lists each flow step's scenarios instead.
  `.canon/changes/` is canon's native plan source: every plan reader
  reads it with no `plans:` entry, so `canon.yaml` needs no edit and no
  external plans source is needed (see `canon-plan-import`).
- **Reads** the files with the native `canon` plan adapter `canon ingest-plans` uses, then **records** the change already adopted, through the
  same write as `canon subjects adopt`. Its records carry the actor
  `canon-plan-import-canon` (canon-written); an external plan's carry
  its dialect's own actor.
- **What a failure leaves behind.** The files are staged under `.canon/`
  and the change dir is moved into place only once they parse. A failure
  before any record is written (staging, publishing the dir, or the
  first record write) removes the change dir, the staged files and any
  directory created for them: nothing is left behind. The two records
  cannot be written atomically. If the change record fails after the
  subject record was written, the command exits `2`, keeps the change
  dir and that one subject record, and prints the repair, `canon ingest-plans && canon subjects adopt <id> --change <slug>`, which completes
  the link and is safe to rerun.
- **Refuses** with exit `2`, writing nothing, when the subject does not
  exist, or when the slug already has a `.canon/changes/<slug>` dir
  (active or under `.canon/changes/archive/`) or a `change` record.

A `tasks.md` is an optional work note canon never writes and nothing
gates on. If one exists, rows added as `- [ ] <n> <title>` are flipped with
`canon tasks done <n> --parent <change>` once evidence exists; `canon evidence add
--task` and the flip read the file as it is, so a new row needs no
`canon ingest-plans` run.

A change from an external plan (a plan document listed under
`plans.sources`, imported by `canon ingest-plans` and adopted with
`canon subjects adopt`) gets its brief as a canon file too:
`.canon/changes/<change>/brief.md` holding a `Source: <path>` line that
points at the external document and, once the human answers, the
`Approved:` line that `canon briefs approve` writes. Canon never edits the external document. Such a
pointer `brief.md` is not a change of its own: the native reader skips
it, so the external source keeps the change, its summary and its tasks.
Only a `Source:` line that is one path of the repository points
(`canon skills get canon-plan-import`); with any other line the brief is
canon's own change.

**Done when:** `canon subjects get <id>` lists the new change in its
`change_ids`, and `canon briefs get <slug>` names the next step on its
brief (`data.next`, `meta.next`).

### The brief: `canon briefs get`, `canon briefs check`, `canon briefs approve`

```text
# state and the next one to three steps; never edits
canon briefs get [<slug>]
# findings; exit 0 clean, 2 blockers, 1 error
canon briefs check [<slug>] [--json]
canon briefs approve <slug> <slug> --approver <the human> --note "<their words>"
```

`canon briefs approve` takes one or more slugs and records the same name, the
same answer and one timestamp on every brief (0.31), and on the policy approval
when the policy was never approved. Every slug is checked before anything is written (a brief that
exists and reads, no blocker, a one-line name and answer, a body that does not
end inside an open code fence); one refused slug refuses the call, exit 2
with the first refused slug's own code (`BRIEF_INVALID`, `BRIEF_NOT_FOUND`) and an
`error.details` entry for each refused slug, and nothing is written. A repeated slug counts once. With one slug the output is as
before; with several, `--json` carries one entry per slug (`written`,
`unchanged`, `failed`, `skipped`). A disk error while writing exits 1 and
leaves the slugs already written approved. The call is human-only for every
slug; the `ACTOR_DENIED` hint gives the human one line with all the slugs.

Without the change operand, the repo's only live change is read. The brief is the
PRD `canon changes create` writes; sections are found by their English `##`
heading, never by a comment. A brief with fewer than two known headings
(written before 0.19) checks as `brief.legacy`, an advisory, and is read as
before. A brief with `<!-- canon:… -->` comments or Korean headings is in the
0.30 format: `briefs check` gives it one blocker (`brief.old-format`) and
`canon migrate` rewrites it; `status`, `gate check`, `context` and `briefs get`
warn, and a command that writes and judges it is refused
(`BRIEF_MIGRATION_REQUIRED`).

- **Blockers (structure, `brief.*`)**: a missing, duplicated or
  out-of-order section; a flow with no steps or a duplicate step id;
  step detail that does not match the flow ids in order; leftover
  placeholders (an empty section,
  `TODO`/`TBD`); a malformed waiver; for a chore, a flow/detail/acceptance
  section, a category outside `refactor|dependency|build|ci|infra`, or
  invariants/checks that say only "none". Once the subject is `building`
  or later, a flow step no scenario points at (`brief.flow-uncovered`) or
  one with no failure scenario (`brief.flow-no-failure`): these two
  **gate shipping, never approval**. `canon status` names the scenario to
  write from `proposed` on, before it is a blocker. With `briefs.require_refs` set (0.56), a
  feature brief that cites no design anchor, no module of the module map or
  no imported code (`brief.design-ref`, `brief.module-place`,
  `brief.imports`; below); these stop approval. On a brief neither approved nor
  shipped, a code citation in any section but Materials (`prose.code-citation`)
  and a `##` heading no contract section holds (`brief.stray-heading`) stop it
  too, and no waiver clears them; a name the user types or reads passes on the
  one `User names:` line.
- **Advisories (prose, `prose.*`)**: judged in the language the text is
  written in (`language:` overrides): phrase lists,
  asides, dates and decision notes, stock vocabulary, Korean and Japanese endings and
  length budgets, in the normative sections plus Intent and Questions;
  sentence, paragraph and key-sentence rules in normative sections.
  Never an authorship verdict. `canon skills get brief-polish` has each rule.
- **Waivers**: entries of the frontmatter `waive` list (`rule`, `section`,
  `reason`), one rule in one section, reason required; add `match` to waive
  only the findings whose matched text contains it. Listed in the output.
- **`approve`** records the human's answer: it writes
  `Approved: <who> <when> — "<words>" (code tree <id>) (brief sha256:<digest>)`
  into the brief (the code tree, 0.37, is the work tree's as it is now and is
  left out outside git or with no commit) and, when the policy was never approved,
  records the policy approval in the same call; an approval of the current policy is kept as it
  is, and a policy changed since its approval stays so until a human runs `canon policy approve`,
  which the call says (`policyApproved` false, and the printed line or the warning
  `POLICY_CHANGED_SINCE_APPROVAL`). It refuses (exit 2) while the check has blockers (the coverage ones apart), and when `.canon/policy.approval.json`
  does not read (`POLICY_APPROVAL_CORRUPT`, nothing written). The digest is of the brief's **contract**: its kind and
  the sections Intent, Desired outcome, User flow, Step detail, Acceptance, Questions and assumptions and Out of scope
  (a chore also Category, Invariants and Checks), every section the repository requires, and any text above the first
  section. `## Materials`, the title, the frontmatter, the `Approved:` line canon writes, the one `Source:` line above
  the first section, blank lines, wrapping and repeated spaces are outside it; a brief with fewer than two known
  sections is bound whole. **An approval holds until its change ends.** Edit the contract afterwards and every reader
  warns `BRIEF_APPROVAL_CARRIED`, naming the changed sections (`changedContract` in JSON), and goes on; an
  evidence or subject record written meanwhile names them in `approval_carried`. Two edits are refused with `BRIEF_APPROVAL_STALE`
  until the text is restored or a human answers again and `approve` runs again: of the User flow, the Out of scope or the
  kind of a brief a person approved with their own answer (a relayed one included; a delegated approval over one that holds is refused, `PERSON_APPROVED`, 0.68,
  and one of a changed scope too, `SCOPE_UNTOUCHED`; a brief bound whole counts as its scope), and a risk marked in `touches` after a delegated approval whose
  delegation keeps it for a person. `approve` runs again at any time and binds the text as it is then. A record canon 0.61
  or earlier wrote holds a whole-file digest: canon finds the approved text in the git history when the file has changed
  since, and when no commit holds it the approval holds and the warning says so. Run it only from the
  human's answer, with their words as `--note`.

The optional refinement passes that fix findings before the approval step are
listed in `role-planner.md` in this directory.

A **chore** (`canon changes create --change-kind chore`) changes how the subject is
built or kept, never what it does. Its brief is intent, category,
invariants, checks, out of scope; it adds no scenarios, and its evidence
is the subject's suite run again at the chore commit with
`canon evidence add-all --report <kind>:<path>`. That
supersedes the old evidence; the pinned reviews stay current while the
verdicts and checks are the same, so the chore itself is reviewed once with
`canon reviews change <slug>` before it ships. Work that changes
behavior is a feature or fix change, never a chore.

A **fix** (`canon changes create --change-kind fix`) repairs broken behavior
without requiring a full feature PRD or user-flow sections (`F1`/`F2`). Its
brief is `## Problem`, `## Fix`, and `## Verification`. Like a chore, its
evidence is the subject's suite (plus any regression scenario) run again at
the fix commit, and it ships after either one change-level review
(`canon reviews change <slug>`) or fresh per-scenario reviews.

#### The citation setting: `briefs.require_refs` (0.56)

```yaml
# canon.yaml
briefs:
  require_refs:
    design:                                   # optional
      paths: ["docs/design/**/*.md"]          # required, not empty; globs from the repository root
      anchor: true                            # default false
      pin: default-branch                     # optional (0.62): a citation carries a commit, see below
    modules:                                  # optional
      map: docs/design/x.md#module-structure  # required: <file>#<anchor>
    imports:                                  # optional
      required: true                          # default true
```

Absent, nothing changes. Present, `canon briefs check` and `canon briefs approve` hold every `kind: feature` brief (chores and fixes are exempt) to the parts set. The section is checked when it is read: an unknown key, an empty `paths`, a flag that is not `true` or `false`, a `pin` other than `default-branch`, or a `map` whose file, anchor or fenced `yaml` block does not exist refuses the command with `CONFIG_INVALID`, reason `BRIEFS`, naming the key, so a typo fails closed. A conditional rule's `design` takes the same keys.

| Rule | The brief must | Where |
| --- | --- | --- |
| `brief.design-ref` | link a file matching `design.paths` (with `anchor: true`, at an anchor the file has) | the `Source:` line or the optional last `## Materials` section: `[text](path#anchor)` or `path#anchor` |
| `brief.module-place` | name one or more modules the map lists | frontmatter `modules: [name]`; the map is the first fenced `yaml` block after `map`'s anchor (`modules[].name`, or the top-level keys) |
| `brief.imports` | list `<repo>@<sha>:<path>` (sha 7+ lowercase hex) or say `{ none: "<reason>" }` | frontmatter `imports:` |

An anchor is an explicit `{#id}` on a heading, an `<a id>`, or the GitHub slug of a heading (Korean letters kept). A link `../…` is read from the brief's directory, any other from the repository root. The findings are whole-brief findings (`section: brief` in `waive:`), and `modules` and `imports` are frontmatter keys beside `kind`, `waive` and `touches`. canon does not read another repository and does not check that the code is where `modules:` says; that is the repository's own architecture lint.

On an approved, unedited brief the check never blocks: a missing citation is skipped and a cited anchor, file or module that has disappeared is an advisory. An edit of the contract voids the approval and turns every configured blocker back on. `canon briefs get` names the `shape` step for them.

##### A pinned design: `design.pin: default-branch` (0.62)

Without it, design that exists only on the brief's branch or another unmerged one passes. With it, a citation of a design file is `path@commit#anchor`, as a link or bare, in `## Materials` or in the one `Source:` line above the first section (in a paragraph of its own). The commit is at least seven lowercase hex characters; a branch or tag name is refused, because it moves. A file covered by any active design block with the pin needs a commit, and the other blocks covering it accept the same citation. Every citation of such a file is judged, not just one:

- the commit is the tip of the default branch of `origin`, or an ancestor of it (a commit inside a merged branch counts). The default branch is the one the clone records, as last fetched; canon contacts no server, and a filtered clone is not made to fetch.
- the file matches `paths` and is there at that commit, and with `anchor: true` so is the anchor, in that version. The checked-out copy is not read, and a later edit or removal on the default branch changes nothing. After a rename or rewrite of the default branch the pin is judged against what the clone now records.

Each refusal is a `brief.design-ref` (or `brief.conditional-ref`) blocker that names the citation and the branch judged against, and a `waive` entry clears it. "Refresh" below is `git remote set-branches origin '*'`, `git fetch origin` (with `--unshallow` in a shallow clone), then `git remote set-head origin --auto`; the finding prints these.

| Refusal | Do |
| --- | --- |
| no commit | add one |
| the commit is not on the default branch, as after a squash merge | refresh; if it is still not there, merge the design and cite the merged commit |
| the commit is not found | refresh; merge the design first if it is unmerged |
| the file or anchor is absent at the commit | cite a commit that holds it |
| a short commit matches several | write more characters |
| a shallow clone cannot show the commit is on the default branch | refresh |
| the clone records no default branch | refresh |
| there is no `origin` remote | `git remote add origin <url>`, then refresh; or remove the pin |
| a filtered clone lacks that version of the file | `git cat-file -p <commit>:<path>`, which fetches it |

When the default branch tip holds the cited file and anchor, the first four refusals also print the citation pinned to that tip.

An approving plan review and an approval record the pinned citations they read; they are outside the contract, so editing one keeps both standing. On an approved brief nothing blocks: a citation that names no commit is checked against the checked-out files as before (a brief approved before the pin stays clean), a failing pin is an advisory, and pins that differ from the approved ones, removal included, draw the advisory `brief.pins-changed`, which no waiver hides. `canon briefs approve` checks again and records no new approval over a failing pin. With the pin on, it also lists the `brief.design-ref` and `brief.conditional-ref` waivers in force, in its answer (`referenceWaivers`) and in the approval record. CI that checks unapproved briefs needs full history and a recorded default branch. An older canon refuses the `pin` key, so upgrade every install together.

**Done when:** `canon briefs get <slug>` reports the brief approved and
unchanged since its approval; the human's `canon briefs approve` is the only
step that writes it.

## Where are we: `canon status`

```bash
# subjects by status, their gaps, next commands
canon status
# the same report, stable shape
canon status --json
canon status --repo ../other
```

A read: it always exits 0 and writes nothing (no ledger record, no
`.canon/audit` line). Every count comes from the joins the gate itself
uses, so status and the gate cannot disagree about a gap:

- **Header** — the canon version, and the policy in force:
  the lint rules it sets and its level. When `.canon/policy.yaml` is absent,
  unreadable or has an invalid `lint` section, a `warning:` line says what the
  gate does then. When the policy has the `advisory` key, a line says whether advisory mode is on, until when and why, or why it is
  off, and in its last seven days what blocks after it (`data.advisoryMode`; see `canon-policy`).
- **Subjects grouped by status** (lifecycle order). Per subject:
  scenarios it owns through `@subject:` (after `exclude_lanes`, which
  are counted separately), how many carry a ledger verdict (the
  `verifying → shipped` gate's reading; divergent ones are counted too),
  how many carry a review that satisfies `review-missing` (any current
  signed review when it is off; with `distinct_actor`, a self-review does
  not count), open blocker findings on its adopted changes, and each
  feature surface missing a case of `case-missing`. `(N due)` marks reviews
  the next transition will require; `N stale review(s)` and `N unsigned
  review(s)` (printed when non-zero) count scenarios whose review went
  stale or whose latest reviews are all `indeterminate`/`unavailable`
  (see `canon-review`), and the `canon reviews scenario` step names both. With
  `review-missing` on, a `warning:` line counts the in-effect reviews that
  predate 0.23 review pinning and do not count (`canon migrate` rewrites only
  those it can show are still current; review the others again).
- **Brief** (0.16, 0.17, 0.19) — for each `building`, `verifying` or `shipped`
  subject, and each `proposed` subject whose adopted change has a
  brief (a canon `brief.md`, or an external `proposal.md`), a `brief:`
  line per change the subject answers for (tagged, approved or chore) says
  whether that brief is approved:
  `brief: approved in <brief> — <the recorded words>`, or
  `brief: not approved (…)`. Approval is an `Approved:` line in
  `.canon/changes/<change>/brief.md` for the change (a live dir before an
  archived one), and only there: a line that starts with `Approved:` (indent allowed), says
  something after it, and sits outside HTML comments (`<!-- … -->`,
  multi-line included) and fenced code blocks (```` ``` ```` or `~~~`).
  `canon briefs approve` writes it from the human's answer, as
  `Approved: <who> <when> — "<the human's words>" (code tree <id>) (brief sha256:<digest>)`,
  the digest of the brief's contract (the tree marker is outside it; a line without one is read as before). A brief
  whose contract is edited after that stays approved with an `advisory:` that names the sections
  (`BRIEF_APPROVAL_CARRIED`). One whose scope a person approved reads `brief: not approved (<brief> changed after its
  approval (BRIEF_APPROVAL_STALE): <sections>)` and names the re-approval command. A line with no
  digest (written before 0.19) stays approved, with an `advisory:` to
  re-approve so it binds to the contract. Fixes and follow-ups
  stay in the approved change, so a newly adopted change is a
  new scope: an older change's approval does not cover it. A change from
  an external plan has its brief in the same canon file, with a
  `Source: <path>` line pointing at the external document; an `Approved:`
  line inside an external plan document is not read. A change with no
  canon brief has no brief to answer: canon does not look for one in an
  external plan. With a canon brief and no line it reads
  ``brief: not approved (<brief> has no `Approved:` line)``.
  There is no record kind for it; the file is the record. For a brief in
  the PRD format, `briefs check: <n> blocker(s), <n> advisory(ies)` follows
  (`canon status` names the next step), then, per flow step of the
  change, `flow F1` (with ` — <gaps>` when it has no scenario or no
  failure scenario) and under it each scenario that carries
  `@flow:<change>.F1` with its title, `[failure]` when it is, its
  evidence (`yes`/`none`) and its review state.
- **Red shipped subject** (0.18) — a `shipped` subject that the
  `verifying → shipped` guard would now refuse, by the guard's own checks
  (owned scenarios, verdicts, required cases, audits, and, where
  `review-missing` and `open-blocker` cover `shipped`, reviews and open
  blockers; a gap its waiver recorded is not counted), prints
  ``gate: red — <n> <class> (first: <subject>), …; reopen with `canon subjects move <id> --to verifying --reason "<why it reopens>" --actor <unit>` ``,
  carries `red: [...]` in `--json`, and that reopen is its only `next:`
  step. Open blockers count against every subject a change belongs to.
- **Unowned** — scenarios with no `@subject:` tag.
- **Audits** — how many scenarios are sampled for
  `audit-missing`, confirmed, owed (no audit or
  `indeterminate`) and refuted (`false-success`). An owed or
  refuted audit adds a `next:` step suggesting `canon evidence audit`
  (recorded from an external evaluator; canon never runs
  one).
- **Brief overrides** — a `warning:` line per evidence record attested
  with `canon evidence add --override-reason` while its subject's brief
  was not approved: what it attests, who, when, the subject and the
  reason (see `canon-gate`).
- **`next:`** — at most five steps, each with a one-line reason; the
  rest are counted. Rules, in order: no `canon.yaml` → `canon init`; an
  unreadable one → `canon init-check`; a scenario tagged with a
  subject that has no record → `canon subjects create --id <that id>`; no subject
  at all → `canon subjects create`; subjects and `.feature` scenarios but no
  scenario records → `canon inventory sync` (status reads the index as a
  refresh would leave it, so this means the refresh would be refused on a
  format violation or a duplicate id, which the sync names). Then per subject, verifying
  first, then building, specced, proposed, shipped: an unapproved brief
  (building and later, and proposed once its change has a brief)
  → the human step below, which is then the subject's
  only step; no scenario → `canon scenarios create --subject <id>` (and, when no
  `.feature` file holds a scenario yet, `canon features create` first, unless
  every subject waits on its brief); a missing case → `canon scenarios create
  <surface>.<nn> --title "<what happens on this path>" --subject <id> --case <case>`; (building and later) an
  unevidenced or divergent scenario → `canon evidence add --scenario <id>
  --project <root> --class test-run --role implementer --ref "<test command>"` (its reason adds "then `canon gate promote`" only under
  `write.promote: manual`); an open blocker → `canon findings close <change>`; a
  due, unreviewed, evidenced scenario → `canon reviews scenario <id>` from another
  session; none of these → `canon subjects move <id> --to <next status>`.
  Last, unowned scenarios → `canon status`, after tagging them in their
  `.feature` files (status re-indexes the edit; no sync step). With more
  than one `specs.roots[]` entry, every suggested `canon scenarios create`
  carries `--project`: the owning root for a missing case, `<root-id>`
  (the reason lists the roots) for a subject that owns no scenario yet.
- **The one human step.** Every step is the agent's to run except one,
  and it comes only once the brief is clean: while `canon briefs check
  <slug>` has blockers, the subject gets the planner step
  `write the brief: canon briefs check <slug> lists N blockers`
  (`role: planner`) instead. A subject whose brief is enforced (its
  newest change's canon
  `brief.md` has no `Approved:` line) and clean gets
  `human: show the brief in <brief> to the human and ask; build and attest nothing for <id> until the human answers (one answer approves brief and policy)`
  (`(one answer approves the brief)` once the policy has an approval),
  where `<brief>` is the canon `brief.md`. Its reason reads ``<id>: <why
  unanswered> (an older change's approval does not cover a new scope),
  and the approval is never assumed: `canon evidence add` refuses <id>'s
  scenarios and tasks until it is recorded; once the human answers,
  <record> (one call records the brief and the policy approval)``
  (`(one call records the brief's approval)` once the policy has an approval), where
  `<record>` is ``record their words with `canon briefs approve
  <c> --approver <the human> --note "<their words>"` ``, or, for an external
  change, ``create <brief> holding a `Source: <proposal>` line, then
  record their words with `canon briefs approve <c> --approver <the
  human> --note "<their words>"` ``; for a brief whose contract was edited after its
  approval, ``re-approve with `canon briefs approve <c>` ``.
  It is the subject's only step, whatever its status: nothing suggests
  `canon features create`, `canon scenarios create`, `canon evidence add`, a
  review or a move-on for it before the human answers, and
  `canon subjects move <id> --to shipped` refuses on the same check. The
  approval is never assumed. A subject with no brief to answer gets no human step;
  its `brief:` line says
  `not approved (no adopted change; advisory, nothing to approve yet)` or
  ``not approved (change `<id>` has no brief; advisory, nothing to
  approve yet)`` and nothing is withheld (a `proposed` subject with no
  brief, and a `specced` subject, show no `brief:` line at all). Once nothing blocks, a
  ship-ready verifying subject gets the agent's own
  `canon subjects move <id> --to shipped`; status never asks a human to ship.

Status fails closed rather than suggest progress the gate would refuse:

- When the `lint` section is unusable, `canon gate check`
  refuses. The first `next:` step is `canon gate check`, with the reason
  naming the section to fix, and no subject is suggested to move to its
  next status until it parses.

`--json` prints the `{ok, data, meta}` envelope; `data` is one object:

```json
{
  "statusVersion": 6,
  "canonVersion": "0.29.0",
  "policy": { "present": true, "lint": [{ "rule": "review-missing", "level": "error", "options": { "distinct_actor": true, "scope": ["verifying", "shipped"] }, "default": "off", "since": { "kind": "beginning" } }], "level": "strict" },
  "warnings": [],
  "subjects": [
    { "id": "cart", "title": "Cart", "status": "building", "scenarios": 2, "excluded": 0, "evidenced": 2, "divergent": 0,
      "reviewed": 1, "staleReviews": 0, "unsignedReviews": 0, "reviewDue": true, "openBlockers": 1, "missingCases": [],
      "briefs": [{ "status": "approved", "reason": "tagged", "enforced": false, "change": "c-cart", "brief": ".canon/changes/c-cart/brief.md", "briefExists": true, "approval": "Journey 2026-10-11 — \"approved\"" }] },
    { "id": "promo", "title": "Promo", "status": "verifying", "scenarios": 1, "excluded": 0, "evidenced": 1, "divergent": 0,
      "reviewed": 1, "staleReviews": 0, "unsignedReviews": 0, "reviewDue": true, "openBlockers": 0, "missingCases": [],
      "briefs": [{ "status": "unapproved", "reason": "tagged", "enforced": true, "change": "c-promo", "brief": ".canon/changes/c-promo/brief.md", "briefExists": true, "source": "docs/plans/c-promo.md" }] }
  ],
  "unowned": ["cart.promo.01"]
}
```

The steps that follow are not in `data`: they are `meta.next`, most useful
first, with `data.nextOmitted` counting what was cut and `data.waitingOn`
(with a declared role, `--as`) counting the steps each other owner holds:

```json
"next": [
  { "operation": "briefs.get", "arguments": { "id": "c-promo" }, "reason": "promo: the brief is not approved; build and attest nothing for promo until the human answers", "x-canon": { "actor": "human" } },
  { "operation": "gate.check", "reason": "cart: 1 open blocker finding(s); fix it, commit, then close it with `canon findings close`", "x-canon": { "actor": "agent", "role": "implementer" } },
  { "operation": "status", "reason": "1 scenario(s) carry no @subject tag (first: cart.promo.01); add `@subject:<id>` above each in its .feature file, then check again", "x-canon": { "actor": "agent", "role": "planner" } }
]
```

`operation` is the operation id (`briefs.get` is `canon briefs get`) and `arguments` the argument
names in camelCase with their values, operands included (`id`); an entry with none is the bare call.
The call carries `--json` when you called in JSON mode. Every next entry is
runnable as it stands: guidance that needs a value only you know (an actor id,
a session, the human's words) is not a next entry, it is in the error `hint`
or the report text. On a repository that still holds 0.27 canon state,
`canon status` warns (`data.warnings`, `meta.warnings` as `[{code, message}]`) and puts `canon
migrate --json` first in `meta.next`: run `canon migrate`, then `canon
migrate --commit --plan-digest <digest from the preview>`, then `canon skills-install`.

Each `missingCases` entry is `{ "projectId", "surface", "case" }`: the
spec root, the `<area>.<surface>`, and the required case it lacks.

`briefs` is present for `building`, `verifying` and `shipped` subjects,
and for a `proposed` subject whose adopted change has a brief (a
canon `brief.md` or an external `proposal.md`); it is a list with one entry
per change the subject answers for, in adoption order (0.31). Each entry has
`change`; `brief`, its canon `.canon/changes/<change>/brief.md`, the one file
the approval is read from (omitted when the change has no brief to answer);
`status`: `approved` (with `changedContract` when its contract was edited since and the approval holds), `unapproved` or `changed` (the edit is asked again);
`reason` why the subject answers for it: `tagged` (a scenario it owns is
tagged `@flow:<change>.*`), `approved` (its brief has an `Approved:` line) or
`chore`; `briefExists` (always present) whether that file exists (`false` for
an external change whose canon brief is still to be created); `source` the
external plan document the change comes from (the canon brief's `Source:`
line, or, before that file exists, the external `proposal.md`; omitted for a
canon-written change); `approval` the text after `Approved:`; `enforced`
whether the missing approval blocks (a brief exists to answer);
`legacyApproval` that the `Approved:` line carries no digest; and `findings`,
`{ "blockers", "advisories" }` from `canon briefs check` (PRD briefs only).
A subject with no such change has one entry, its newest adopted change, with no
`reason` (or, adopting none, an entry with no `change`). `pendingDrafts` lists
only the pending drafts, and `flow` lists each flow step of every tagged
change as `{ "id", "change", "scenarios": [{ id, title, failure, evidenced,
review }], "gaps" }`.

`setAsideChanges` and `setAsideScenarios` (0.42) are present only for a subject
that has them: the changes a human closed with `canon changes defer` or `canon changes drop` that the subject adopted (`change`, `state` `deferred` or
`dropped`, `reason`, `refs`, `approver`, `at`), and the scenarios only closed
changes made (`scenario`, `project`, `changes`). No check asks for either.
`replacedChanges` names the adopted changes recorded as replaced or replacing
(`change`, `replacedBy`, `replaces`, `dropCommand`), and is omitted when empty.

Each `meta.next` entry's `x-canon.actor` is `agent` or `human` (a step only the
human takes; its `reason` says what to get from them).

`statusVersion`
changes only when a field changes meaning or is removed. It became `2`
in 0.16, when `next[].command` stopped always being a command line
(`actor` told which), and `brief` was added alongside. It is `3` since
0.17, when `brief.proposal` was removed: the canon `brief.md` is
`brief.brief`, with `briefExists` and `source`. It is `4` since 0.31, when the
`brief` object became the `briefs` list.
The two set-aside fields are additions; `statusVersion` became `5` in 0.58a when verification and validation split (`validated` added alongside `evidenced`, `divergent`, `accepted`), and `6` in 0.73, when `policy.lint` replaced `policy.spec_coverage`: the rules the policy writes, each as `canon policy get --json` shows it.

`subjects create`, `adopt`, `unadopt` and `move` write their records directly; the
human-readable success line ends `— written directly; nothing to
promote` (`--json` prints the record and nothing else).

**Done when:** `canon status` lists no gap for the subject you worked on
and `canon gate check` exits `0`; read `data.subjects[]` for the counts and
`meta.next` for what is left.

## Reading the per-domain management view

```bash
canon query --kind subject --domain dev --status building
# renders the "Subjects" panel
canon report build --repo .
```

- `canon query --kind subject [--domain <d>] [--status <s>]` — the
  per-domain management view; `--domain`/`--status` are subject-only
  filters.
- `canon report`'s **Subjects** panel is a per-domain rollup: one row per
  subject (`domain`, `subject_id`, `title`, `status`, `scenario_count`,
  `covered_scenarios`), where `covered_scenarios` counts linked scenarios
  carrying a latest non-`Divergent` verdict — the same coverage the
  shipped gate enforces, surfaced read-only. Also exported by `canon
  report snapshot` (see `canon-report-dashboard`).