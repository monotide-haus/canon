# canon-gate

`canon gate` is canon's trust spine: a two-layer evidence gate over a
repo's artifact corpus. It answers two DIFFERENT questions per artifact —
"does required evidence exist" (coverage) and "did the evidence pass, by
whom, how stale" (verdict-ledger) — never collapsing them into one
"done" boolean.

## The trust ladder

Each artifact climbs a trust ladder as evidence accrues: an unreviewed
record is weaker than a reviewed one, which is weaker than a ratified
one. `policy.yaml` sets a `trust_required` level per artifact class; the
release-scoped check (below) enforces it. A human-only `flagged` overlay
overrides the ladder — a flagged artifact is never green regardless of
evidence. (Author `policy.yaml`'s trust/staleness fields via `canon-policy`.)

## The eleven failure classes

Every violation carries one of these stable, grep-able strings:

| Class | Meaning |
|---|---|
| `uncovered-cell` | Either a policy-required evidence cell (role × artifact) with no matching record, or — with `spec_coverage` enabled — a spec scenario that is unimplemented or mismatched, or a feature surface missing a `require_cases` case. The detail string distinguishes them. Coverage means "a test exists", not "a test passed": even a `Divergent` verdict satisfies the role-cell form. At `verifying → shipped`, a `Divergent` latest verdict is `uncovered-cell` unless a reviewer accepted it (see Accepted divergence below), and a chore's approval, like a blocker closed `fixed`, needs every evidenced scenario evidenced again afterwards (see Re-verification below). |
| `unreviewed-promotion` | An artifact tagged `reviewed` has no matching ledger review record — or, with `spec_coverage.require_review` set, an in-scope scenario has no qualifying `Review`: none at all, only self-reviews, only stale reviews (the spec or evidence it pinned changed since), or only `indeterminate`/`unavailable` ones. Also, subject `policy`: the policy changed since its approval or its approval is unreadable (fails closed; see `canon-policy`). See `canon-review`. |
| `trust-below-required` | Achieved trust level is below `policy.yaml`'s `trust_required` for its class — RELEASE-scoped only (`canon gate check --release`); never fires on an ordinary run. |
| `stale-evidence` | A passing record degraded to stale: a path that changed since its `evidence_sha` matches its declared surface (`--surface-ref`, a path pattern read from the repository root; the detail names the declarations and paths that matched), or HEAD moved past `staleness.max_commits_behind` (both only while `staleness.mode` is `require`, the default; under `warn` they are the `stale_evidence` advisory, under `off` they are not checked: see `canon-policy`). Only degrades an already-green record. Also, in every mode: a file bound to a latest evidence record whose bytes are gone — no intact blob in `.canon/artifacts/sha256/` and no working-tree copy with the recorded digest — or a file bound to an in-effect review with no intact blob (see Bound evidence stays provable below). Also, in every mode (0.68, `reason` `steps_changed`): the newest verification evidence of a scenario is of other steps than the scenario has now (see "Evidence of other steps"). |
| `malformed-evidence` | A candidate record doesn't parse, is misfiled, or carries an unparseable interim tag. Malformed evidence is no evidence. |
| `flagged` | The human-only `flagged` overlay is set — never green regardless of passing evidence. |
| `unevidenced-flip` | `canon tasks done <n> --parent <change>` was asked to flip a checkbox with no matching, non-`Divergent` evidence record. |
| `fabricated-evidence` | An evidence note contains a blocklisted marker (`"would pass"`, `"TBD"`, `"n/a"`) standing as a whole word — never inside a path, a file name, a URL or a longer word, so `pack.json/atlas` is not `n/a` — or a bare `verified` claim with no attached command result. `canon evidence add` refuses such a note before writing (refused with `fabricated-evidence`, `EVIDENCE_NOTE_INVALID`, exit 2). |
| `open-blocker` | With `spec_coverage.require_review` set (and `block_on_findings`, the default), a Finding whose latest version is severity `blocker`, disposition `open`, on a change an in-scope subject adopted — or closed `fixed` while an evidenced scenario of the subject has no evidence recorded after the close (re-verification) or, closed by 0.68 or later, while nobody but the author of the fix has reviewed it since (`canon-review`, "One look at a fix"). A `fixed` blocker that a brief review raised and that names no scenario is also settled by a later approving brief review. Subject string `<change_id>#<round>.<seq>`. See `canon-review`. |
| `false-success` | The latest audit record (`canon evidence audit`) of a scenario says `refuted`: an external evaluator found a counterexample to the claimed success. Always on, regardless of policy or sampling, and takes precedence over any declared faithful verdict; only a newer audit (`confirmed` or `indeterminate`) clears it. The detail names the evaluator, its version, its sha256 and the counterexample paths. |
| `review-round-cap` | With `reviews.max_rounds` set (0.61), an open change (not deferred, dropped or shipped) holds a review round past the limit of a stage (the cap, or with `reviews.since` at least one past its rounds before that time), plan (plan reviews and plan-stage findings) or code (code-stage findings), that no escalated record (`--escalation`) at that round or later covers. One violation per change, stage and round, subject `<change>#plan.<round>` or `<change>#code.<round>`; a malformed `reviews:` section or a `policy.yaml` that does not parse is one violation, subject `reviews`; a review or finding record that cannot be read (an archived one always, a ledger one no other check names) is one violation, subject the record. The ship guard refuses it, counting every unreadable, tampered or misnamed review or finding record, and a status override does not waive it. See `canon-policy`. |

## `canon gate check [--repo <dir>] [--release]`

Assembles coverage + ledger + staleness + the always-on trust-ladder
check + the bound-artifact check, plus the opt-in spec-coverage check, over the resolved repo's
corpus and runs them, printing every violation grouped by failure class.
`--release` additionally engages the release-scoped
`trust-below-required` check; the trust-ladder check is never dropped
when `--release` is passed.

```bash
# ordinary evaluation
canon gate check --repo .
# + trust-below-required
canon gate check --repo . --release
```

Exit `0` clean, `1` gate-red (any violation), `2` usage/load failure
(unreadable ledger, corrupt `canon.yaml`). `--repo` (or its omission)
resolves through the nearest-ancestor `canon.yaml` walk, so it reads the
repo ROOT's `.canon/policy.yaml` and `.canon/ledger` from any subdirectory.

`--pull-request <n>` judges the changes linked to it and counts what it judged: read the numbers of the whole repository from a
plain `canon gate check`. With no change linked nothing is judged (`none`, exit `0`), but with `--diff <range>` each workflow trigger the range raises is a violation until an open change is linked (canon-workflows). An archived record of another change that does not read is told only when `--diff <range>` brings it in, or by the plain check.

When `.canon/policy.yaml` exists but has no approval, the gate prints
`advisory: policy not approved: …` after its result, naming
`canon policy approve --approver <who>`; the exit code is unchanged. When its
bytes no longer match the approved digest, or the approval cannot be read,
the gate fails closed: the violation is reported and the exit is `1` (see
`canon-policy`).

Under advisory mode (0.62, `advisory:` in the approved policy; see `canon-policy`) a process problem is a warning until the mode's
date: the first line says so, `data.warnings` lists them and `data.advisoryMode` holds the date, the reason and the count. Integrity and
authority problems fail the check as ever.

On a repository that still holds 0.27 canon state, `canon gate check` (like
`canon status` and `canon context`) warns and puts `canon migrate --json`
first in `meta.next`: run `canon migrate` (a preview), then `canon migrate
--commit --plan-digest <digest from the preview>`, then `canon skills-install`. Read the whole result with `--json`: `data.violations` lists the
failures by class and `meta.next` the steps.

**Done when:** `canon gate check` exits `0` with no violation; `canon status`
repeats the result and names what is still open.

The gate is a read command: it writes nothing. A scenario index that is
stale (a `.feature` file added, edited or deleted since the last sync) is
graded as the refresh would leave it, built in memory from the changed
files with the code `canon inventory sync` runs; the index on disk is
brought up to date by the next command that writes (`canon evidence add`,
`canon reviews scenario`, `canon subjects move`) or by `canon inventory sync`.
It prints no refresh line.

A root that fails to sync (format violations, a duplicate id) cannot be
graded in memory either, and the gate fails closed: it adds
`uncovered-cell <root> — the scenario index for spec root `<root>` is
stale and could not be refreshed (…); `canon inventory sync` lists the
problems to fix` and exits 1, since the index it would grade
does not hold the edits. The `verifying → shipped` guard refuses with
the same violation, and `canon status` lists the sync as its only step.
Fix what the sync lists and run the gate again. See `canon-storage`
(The scenario index).

A spec root still on the pre-0.17 layout (a `.feature` file under
`<root>/features/`) fails closed the same way, whether or not the index
already holds its scenarios: the gate adds `uncovered-cell <root> — spec
root `<root>` (`<path>`) is on the pre-0.17 layout (…)…; until then its
scenarios are not graded` and exits 1, the ship guard refuses with the
same violation, and `canon status` names `canon migrate` as its only
step. `canon migrate` moves `features/kind=feature/` to
`<root>/kind=feature/`; run it, then the gate again.

### The spec-derived worklist (`spec_coverage`, opt-in)

Coverage groups the EVIDENCE corpus, so it can only ever enumerate
artifacts that already have evidence. A `.feature` scenario nobody has
attested to appears in no group and is invisible to it. `spec_coverage`
adds the other direction: it starts from the Scenario corpus
`canon inventory sync` materializes and left-joins evidence onto it, so
an unimplemented or mismatched spec becomes a reported violation.

```yaml
# .canon/policy.yaml — absent means zero violations; `canon init` writes a starter
spec_coverage:
  require_evidence: true
  scope: [building, verifying]   # optional; omit for the whole corpus
  exclude_lanes: [process]       # optional
  require_cases: [failure]       # optional; see Golden-path only below
  require_review: {}             # optional; see Independent review below
```

`canon init` writes a starter `.canon/policy.yaml` with this section on
(`require_evidence: true`, `require_cases: [failure]`,
`require_review: {}`; see `canon-policy`). When the section is absent and
the indexed corpus has scenarios, the gate says so after its result, on
stdout like its other advisories, and the exit code is unchanged:

```
advisory: spec_coverage is off — 12 scenario(s) are not checked for evidence; see .canon/policy.yaml
```

A present section, even `require_evidence: false` or a malformed one
(already a violation), and an empty corpus print no advisory.

- **Unimplemented** — no `EvidenceRecord` carries the scenario's
  `(project_id, scenario_id)`. Author one with
  `canon evidence add --scenario <id> --project <root-id>`; the
  root id is needed once more than one spec root is configured, because
  two roots may carry the same scenario id. `--summary` is allowed here too (scanned for fabrication
  markers like a task's); it is a row suffix only when the record also
  names a `--task`. A record carrying both `--task` and `--scenario`
  is one attestation answering both joins: it counts for the task cell
  and for the scenario cell (verdicts, the shipped gate, the review gate).
- **Mismatched** — the folded divergence state is `open`,
  `still-divergent`, or `resolved-invalid` (a resolution whose app sha
  has moved), or the latest ledger verdict is `divergent`.
- **`scope`** narrows blocking to scenarios whose `@subject:<id>` tag
  links them to a Subject in one of the named statuses. With a `scope`
  set, an untagged scenario is out of scope; with `scope` omitted, every
  scenario is in scope. A tag naming no Subject record is reported as a
  dangling link, never silently skipped.
- **Golden-path only** (`require_cases`) — every feature surface
  (`<area>.<surface>`) among the in-scope scenarios must carry at least
  one scenario tagged `@case:<v>` for each listed value, or the SURFACE
  is reported (subject `<area>.<surface>`, detail naming the missing
  case). This is the gap evidence presence cannot see: every scenario
  attested, none of them specifying a refusal. Untagged scenarios satisfy
  no case, so an unclassified corpus is reported, not passed. Works with
  `require_evidence: false` too. `canon subjects move <id> --to shipped`
  applies the same rule to the scenarios the subject owns.
- **Independent review** (`require_review`) — scenarios whose subject is
  in `require_review.scope` (default `[verifying, shipped]`; `[]` = every
  scenario; independent of `scope` above) need a `Review` record
  (`canon reviews scenario`) whose latest version per reviewer is `signed`,
  still matches the scenario digest and latest evidence it pinned
  (a review written before 0.15 has no pins and skips this check), and,
  when `distinct_actor` (default `true`), is by a reviewer and actor
  other than the scenario's evidence actor and from a session other than
  any evidence session when both carry one (`--session`);
  gaps are `unreviewed-promotion`, and the detail says whether the
  review is missing, a self-review, stale (naming whether the spec, the
  evidence or both changed), or not signed. With `block_on_findings`
  (default `true`), an open `blocker` Finding on a change an in-scope
  subject adopted is `open-blocker`. `exclude_lanes` also exempts
  scenarios from review. Full contract: `canon-review`.

  ```yaml
  spec_coverage:
    require_evidence: true
    require_review:                 # absent = nothing changes
      scope: [verifying, shipped]   # default
      distinct_actor: true          # default
      block_on_findings: true       # default
  ```

- **Sampled audits** (`require_audit`) — a deterministic sample of
  in-scope scenarios (`require_audit.scope`, default `[verifying,
  shipped]`; `exclude_lanes` applies) must carry an external audit
  (`canon evidence audit`, see Audit records below). A sampled
  scenario whose latest audit is missing or `indeterminate` is
  `uncovered-cell`:

  ```
  uncovered-cell cart.add.01 — sampled for audit by spec_coverage.require_audit (rate 0.1, seed `s1`) and has no audit record — …
  uncovered-cell cart.add.01 — sampled for audit by spec_coverage.require_audit (rate 0.1, seed `s1`), but its latest audit is indeterminate (evaluator `judge` 1.2) — …
  ```

  Keys, defaults and the exact sampling formula: `canon-policy`.

- **CI evidence** (`require_ci_run`, 0.40) — in-scope scenarios (default
  `[shipped]`; `exclude_lanes` applies) whose newest declared evidence is not
  a CI record (`--from-ci`, below) of the code as it stands now, from a run of
  at least `min_cases` cases, are `uncovered-cell` (`stale-evidence` for
  `other_code_tree`), with the reason in the detail: `no_ci_run`,
  `other_code_tree`, `dirty_worktree`, `short_run`, `code_tree_unknown`:

  ```
  uncovered-cell cart.add.01 — spec_coverage.require_ci_run: no_ci_run — the newest evidence (recorded by `impl-1` at …) was not recorded from CI; run the whole suite in CI and record it there: `canon evidence add … --from-ci …`
  ```

  A newer record by a person or an agent than the CI's is `no_ci_run`.
  The ship guard and `canon status` read the same decision, and
  `--override-reason` does not waive it. Keys: `canon-policy`.

- **Where it ran** (`require_proof`, 0.56) — a scenario tagged `@proof:live`
  (or `@proof:stack`) whose newest declared evidence was recorded at a lower
  level (`--proof`, below) is `uncovered-cell`, with the reason in the detail:
  `live_proof_missing` (a `@proof:live` scenario whose newest evidence is not
  `live`, or names no environment) or `stack_proof_missing` (a `@proof:stack`
  scenario whose newest evidence is `package`), or `proof_tag_invalid` (the scenario's
  `@proof:` tag is outside `package|stack|live`, so a typo fails closed; no evidence needed). `live` evidence also satisfies
  `stack`; a scenario with no `@proof` tag is `package` and never judged. Like
  `require_ci_run` it judges in-scope scenarios (default `[verifying, shipped]`;
  `exclude_lanes` applies) that already have declared evidence: an audit record
  is ignored, and a scenario with no evidence is `require_evidence`'s:

  ```
  uncovered-cell cart.add.01 — spec_coverage.require_proof: live_proof_missing — the scenario is tagged `@proof:live` and its newest evidence (recorded by `impl-1` at …) is `package`; run the scenario on the real server or device a person uses, then record it: `canon evidence add --project root --scenario cart.add.01 --proof live --environment "<host or device, and the build>" …`
  ```

  The newest declared record is what counts, as for `require_ci_run`: a newer
  `package` record after a `live` one reopens the scenario, so keep
  `@proof:live` scenario ids out of package-only `add-all` reports or record
  live proof again after the batch. Under `mode: require` (the default) the
  ship guard applies the same decision when `shipped` is in `scope`, and
  `canon status` reads it as the subject's red; `--override-reason` does not
  waive it. Under `mode: warn` nothing fails: `canon gate check` prints one
  `proof_missing` advisory per scenario (`advisories[]` of `--json`, kind
  `proof_missing`, the detail above in `items`) and exits 0. When
  `require_ci_run` and `require_proof` both cover a scenario its newest record
  must satisfy both (a CI job on the live host records
  `--from-ci --proof live --environment …`), or the repo separates them with
  `scope` or `exclude_lanes`. Keys: `canon-policy`.

A **malformed section** refuses rather than silently passes, and surfaces as
`uncovered-cell` on the subject `spec_coverage`: an unknown key, an unknown `scope` status, or a
malformed `require_cases`/`require_review`/`require_audit`/`require_ci_run`/`require_proof` — unknown
key, bad status, `null`, non-mapping, a missing or out-of-range
`rate`, a `min_cases` that is not an integer of 1 or more, a `require_proof.mode` other than `require` or `warn` — refuses at check time (`uncovered-cell spec_coverage — ...
unusable`). It is never treated as
absent — a typo must not be silently equivalent to not opting in.

Unparseable rows in those three kinds do NOT surface as
`malformed-evidence`; they are kept off the evidence violation set on
purpose, so enabling nothing changes no existing verdict. A row whose file
name is not the one its body computes (a layout violation) is the
exception once `spec_coverage` judges the corpus: the gate names it as
`malformed-evidence`, because every read skips it and the corpus being
judged would otherwise be missing it silently. Without the section the
gate stays as it was; `canon query --kind <kind>` and `canon status`
report such files.

### Accepted divergence and re-verification

```bash
canon divergences accept cart.add.01 --project root --reason "known gap" --tracking "issue#12" --expiry 2026-12-31 --actor reviewer-2 --role reviewer --session review-session-1
```

Accepting a scenario whose latest evidence is `divergent` as a known gap
limited by something outside the change is a human-only act: with a role
declared (`--as`, `CANON_ROLE`) the leaf is refused with `ACTOR_DENIED`. It is
never a way to skip a fix.
Refused (`DIVERGENCE_CONFLICT` when the evidence is not divergent, `DIVERGENCE_DENIED` when the actor or session attested it) unless the latest verdict is
divergent and the session and actor differ from the evidence's. The record
pins that evidence: new evidence for the scenario, or `--expiry` passing,
ends it. While it holds, the ship guard counts the cell covered and
`status` and `gate check` keep listing it, never silently:

```
accepted divergences: 1 known gap(s) — not failing the gate:
  accepted-divergence demo.page.02 — https://example.test/issues/1 (no expiry)
```

Re-verification is one rule with two triggers: a blocker whose latest
disposition is `fixed`, and a chore change once approved, keep the subject
from shipping until every one of its evidenced scenarios has evidence
recorded after the close or the approval. A blocker that names its
scenarios (`findings create --scenario`) asks only those, and the refusal
names them with the per-scenario command (`canon evidence add --project
<root-id> --scenario <id> --report <format>:<path>` plus `--class`, `--role` and `--ref`). Otherwise the
refusal names the scenarios and the batch command: `canon evidence add-all --project <root-id>
--report <format>:<path> --class test-run --role
implementer --ref "<test command>"`. A blocker of a brief review (`--review` names a
`canon reviews brief` record of the same change) that names no scenario is about the brief's text, so a later
approving brief review settles it too, and the refusal names that review instead of scenarios
(`canon-review`). Reviews pin what the evidence says
(its verdict and the identity of its checks), not which record it is, so
recording the suite again with the same verdicts from the same cases leaves
every scenario review current. A blocker closed `fixed` therefore also waits for
one signed review of the fix by somebody who did not write it (0.68,
`canon-review`). A chore instead needs one change-level
review of the chore itself (`canon reviews change <slug>`) before
`--to shipped`; a changed verdict or case set stales that scenario's
review as before (and a new `divergences accept`, where the gap remains).

A chore's approval records the code tree of the work tree at that moment, as
`(code tree <id>)` in its `Approved:` line (outside the brief digest; none
outside git or with no commit). While that tree is the current code tree the
chore changed no code since it was approved, so it asks for no evidence at
all, whatever tree each scenario's latest evidence is on, and `status` says so
on its line; its change-level review is still asked, and it must be a review of
this code (the review records the code tree it saw): a brief whose contract was edited after the
approval needs a new review, and so does a review of other code, as when the
same brief is approved again over code that came after the review. An approval
with no recorded tree (written before 0.37) follows the rule above.

A policy may narrow what a chore asks for with `code_scopes` (0.38): a key is
a scenario id's area (`core`) or surface (`app.bulkread`), the value a list of
path patterns written like `code.exclude`; the surface key wins over the area
key, and a scenario with neither has no scope. For a scenario with a scope the
chore compares the code tree of its latest evidence with the tree now, and asks
for new evidence only when a changed path (added, modified, deleted, a rename
by its old and its new path) matches the scope; the refusal names the first
three such paths and how many there are. No scope, no recorded tree, or an old
tree that cannot be computed (the commit is gone, the evidence was recorded over
uncommitted code) keep the rule above. The scopes stand only while the policy
is the one a human approved: an agent cannot widen them (an edit after the
approval fails closed, and so does a change that a brief approval would have
approved implicitly), and `status` and
`gate check` warn, never refuse, about a pattern that matches no file or a key
that matches no scenario. A shared file (lock file, build setting, fixture)
belongs in the scope of every scenario that depends on it.
A key none of whose patterns matches a file of the current code tree declares no
scope (a misspelt `Core/**` never exempts; matching is byte-exact), and an empty
list is malformed, so that scenario follows the rule above; both are warned.
`canon briefs approve` records the policy approval in its own call only when the
policy was never approved. A policy changed since its approval is never approved
with a brief: the brief is approved, the policy approval stays as it was, the call
says that the policy needs its own approval, and the gate fails closed until a
human runs `canon policy approve`. An approval of
the policy's current bytes is kept byte for byte, whoever approves the brief,
and an approval file that does not read refuses the brief approval, delegated or
not, with nothing written: `POLICY_APPROVAL_DENIED` (restore read permission and
run it again; the approval on file may still stand),
`POLICY_APPROVAL_UNAVAILABLE` (run it again) or `POLICY_APPROVAL_CORRUPT`
(restore it from git or have the human run `canon policy approve`). Where the
policy's `code_scopes` differs from the last approved policy's, the call names
the changed keys (`policyHeld`), and a never-approved policy with scopes is not
approved with a brief either, so an agent cannot widen the scopes by asking for a
brief's approval.

### Audit records (`canon evidence audit`)

canon never generates or runs an audit. An external evaluator does, and
canon records its result:

```bash
canon evidence audit cart.add.01 --project root \
  --ref "judge run 42" --role reviewer \
  --evaluator judge --evaluator-version 1.2 \
  --evaluator-digest 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08 \
  --audit-result refuted --report junit:audit/counterexample.xml
```

- `evidence audit` requires the scenario operand, `--ref`, `--evaluator`,
  `--evaluator-version`, `--evaluator-digest` (sha256, 64 lowercase hex)
  and `--audit-result confirmed|refuted|indeterminate`, with `--project`
  where several spec roots exist. It takes no `--task`, `--verification`, `--validation`,
  `--surface-ref` or `--approval-*`; the evaluator flags exist on no other
  command. All refusals exit `2`.
- The record carries `audit: {evaluator_id, evaluator_version,
  evaluator_digest, result}`; its verdict is derived (`confirmed` →
  faithful, `refuted` → divergent, `indeterminate` → not-applicable).
- Optional `--report`/`--artifact` counterexamples are bound and stored
  like any report; the latest audit's bindings are re-hashed by the
  artifact check.
- Audits fold apart: per `(project_id, scenario_id)` there is a latest
  declared record and a latest audit. An audit never becomes the
  scenario's latest declared verdict.
- `canon subjects move <id> --to shipped` refuses `false-success`, and an
  owed sampled audit when `require_audit.scope` covers `shipped`.
- `canon status` shows an `audits` section (sampled / confirmed / owed /
  refuted) and suggests `canon evidence audit` in `next:`.

### Where the code ran (`--proof`, `--environment`, 0.56)

A record says where the code under test ran, besides which class of evidence it
is and which report cases it binds. `canon evidence add` and
`canon evidence add-all` take `--proof <package|stack|live>`, default
`package`:

- `package`: a test inside one package, against fakes or memory stores.
- `stack`: a real database or service started for the test (Docker, `initdb`).
- `live`: the real server or device a person uses.

The set is closed and ordered `package < stack < live`; a repo cannot replace
it. `--proof live` needs `--environment <text>`: one non-blank line naming the
host or device and the build it ran, for example
`--environment "gift-amd64b, serve image sha256:…"`. The record stores `proof`
and `environment` (the environment as one trimmed line). canon does not check
that it is true; the reviewer of the scenario does, and an independent review is
still required.

| Call | Refusal (exit 2) |
|---|---|
| `--proof live` with no `--environment` | `EVIDENCE_ARGUMENT_REQUIRED`, field `/environment` |
| `--environment` blank, or on more than one line | `EVIDENCE_ARGUMENT_INVALID`, field `/environment` |
| `--environment` on a `package` or `stack` record | `EVIDENCE_ARGUMENT_CONFLICT`, field `/environment` |
| `--proof sometimes` (outside the set) | `INPUT_INVALID`, the possible values named |
| `--proof` or `--environment` on `canon evidence audit` | `EVIDENCE_ARGUMENT_CONFLICT` |

`canon evidence add-all --from-ci` records `package` unless `--proof` is given,
so a CI run cannot claim live proof by default; a CI job on the live host says
`--from-ci --proof live --environment …`. A record written before 0.56 has no
`proof` and reads as `package`. What asks for the level, and what an unmet
`@proof:live` scenario costs, is `spec_coverage.require_proof` (see
`canon-policy`); `canon status` and `canon subjects get` show how many of a
subject's `@proof:live` scenarios still wait for live evidence, whatever the
policy says.

### A record binds what its own write names

`canon evidence add` binds exactly the files the write names
(`--artifact`, `--report`, `--report-case`). Nothing is carried forward
from an earlier record, in a single add or in a suite batch
(`canon evidence add-all`), and no drop is recorded: history keeps the earlier
records, and a new record is reviewed on its own files. An audit
(`canon evidence audit`) replaces a refutation the same way, so a counterexample
never rides along into a confirming audit. `--drop-attachment` and
`--drop-reason` no longer exist.

### Nothing is attested before the brief is approved (`--override-reason`)

The approval is never assumed: the agent writes the brief, shows it to the
human and asks, and builds nothing for that scope until the human answers.
`canon evidence add` is the backstop for that rule (0.16 M7). It
refuses (exit `2`, nothing staged or stored) while a subject the record
attests for has an enforced, unapproved brief: a change the record
answers to (below) has a canon `.canon/changes/<change>/brief.md` with no `Approved:`
line, had the scope a person approved edited since (`BRIEF_APPROVAL_STALE`; any other edit is the warning
`BRIEF_APPROVAL_CARRIED`, and the record's `approval_carried` names the change and its sections), or
there is a canon `brief.md` (a pointer brief whose `Source:` line is the plan's path, for a change from an external plan) that holds no approval (the
check `canon status` and the ship guard use; see
`canon-subject`; which changes a scenario answers to is scoped by its `@flow:<change>.<F-id>` tags, described there). The subjects are the scenario's `@subject` owner for
`--scenario`, and every subject adopting the task's change for
`--task`:

```stderr
stderr: canon evidence add: unreviewed-promotion demo-subject — evidence for world.demo.01: brief not approved — .canon/changes/c-demo/brief.md has no `Approved:` line, so the human has not answered it; once they do, record their words with `canon briefs approve c-demo --approver <the human> --note "<their words>"`
stderr: canon evidence add: refused — stop and get the human's answer to the brief: nothing is built or attested for a subject before its brief is approved. Show it (`canon briefs get <change> --body`), ask with the harness question tool, and on their explicit approval record it with `canon briefs approve --approver <their name> --note "<their words>" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id> --digest <change>=<the digest shown>` (or they approve on `canon dashboard`); never unset your role to run it; to attest anyway, pass --override-reason <text>, which is recorded on the evidence record
```

For a change from an external plan, the canon brief holds a `Source:
<path>` line that points at the external document, and the human's
`Approved:` line is recorded there; an `Approved:` line inside the
external document itself is never read.

A subject with no brief to answer (no adopted change, or a newest change
with no canon `brief.md`) and a
scenario no subject owns are unaffected.
`canon reviews scenario` and `canon findings create` are never refused.
`--override-reason "<one line>"` attests anyway, prints the `waived …`
lines and `override recorded by `<actor>` for the N brief refusal(s)
above: <reason>`, and records on the evidence record:

```yaml
brief_override:
  reason: the human approved in chat; the line follows
  waived:
    - { class: unreviewed-promotion, subject: demo-subject }
  actor: { agent_id: lead }   # from --actor
```

Under `--json` the same waiver is `data.overrides[]` (`code` of the waived
refusal, `reason` verbatim), so a caller sees what its `--override-reason`
let through; a repeat of an identical record is `unchanged`
(`data.unchanged`) and records no second override. `--override-reason`
exists on `subjects move` too (see `canon-subject`).

A blank or multi-line reason exits 2; an override when nothing refused is
not recorded. `canon status` lists each such record as a `warning:`, and
`canon gate check` prints them after the result without failing:

```
brief overrides: 1 evidence record(s) attested before their brief was approved — not failing the gate:
  evidence for world.demo.01 was attested by `lead` at 2026-10-12T07:00:00Z while the brief of demo-subject was not approved (override: the human approved in chat; the line follows)
```

### Review-waiver advisories

A subject moved into a review-scoped status with `canon subjects move <id> --to <state>
--override-reason` (see `canon-subject`) keeps the `unreviewed-promotion`
and `open-blocker` gaps its waiver recorded visible without failing the
gate. Only those exact `(class, subject)` pairs are waived; a gap that
appears later is a violation. The waived ones print after the
violations:

```
review waivers: 1 advisory(ies) — not failing the gate:
  waived unreviewed-promotion world.demo.01 — no review record ... [waiver: subject `demo-subject` moved to verifying by `lead`: reviewer out until Monday]
```

The waiver lasts only until the subject's next status write.

`canon subjects move <id> --to shipped` also refuses where a brief exists and
is not approved (a change the subject answers for, that is one a scenario of
the subject is tagged `@flow:<change>.*` for, one with an `Approved:` line,
or a chore, has a canon
`brief.md` with no `Approved:` line or one the brief's contract no longer
matches, or an external `proposal.md` and no canon `brief.md` yet;
see `canon-subject`), as an `unreviewed-promotion` naming
the subject, and while `canon briefs check` has blockers or a
flow step has no scenario or no failure scenario (the coverage rules gate
shipping, never approval). With no brief to answer it prints an advisory
and does not refuse. Like the evidence refusal above, it is a backstop:
the stop is at the brief. `canon gate check` does not grade briefs, so a
waived ship brief prints no advisory here; `canon status` keeps showing
the brief as not approved.

### Reviews that predate 0.23 pinning (`canon migrate`)

A review pins what its scenario's evidence says: the scenario's spec
digest and, per role, the verdict and the identity of the checks the latest
evidence bound (`ReviewPins.checks`). Reviews written before 0.23 pin
something the gate no longer compares: 0.15–0.22 reviews pin evidence
record files, and reviews written before 0.15 pin only `pin`, the commit
they reviewed. Such a review does not count. `canon migrate` rewrites it
only if it can show the review is still current; otherwise the scenario needs
a new review (`canon reviews scenario`). The gate says so:

```
unreviewed-promotion gate.check.15 — review by `canon-reviewer-g1` predates 0.23 review pinning (it pins evidence records, or nothing) and does not count: `canon migrate` rewrites it only if it can show the review is still current; a review counts only while what it saw is current — review it again (`canon reviews scenario`)
```

One advisory line counts the scenarios whose review is not migrated.
`canon migrate` converts each review (and accepted divergence) that is
current under the rule it was written under, in place, keeping its
reviewer, actor, session and artifacts.

- **0.15–0.22 reviews** are current when the spec pin matches and the
  latest evidence record per role is the one the review pinned.
- **pre-0.15 reviews** are current when no declared evidence is newer than
  the review and the scenario's digest at the pinned commit (read with
  `git`, normalized as `canon inventory sync` computes `scenario_digest`)
  equals its current digest. When the scenario lived in another `.feature`
  file at that commit, the spec root's files at that commit are searched
  for its id, then the files under each of the root's `former_roots`
  (where `canon migrate` moved it from). Only the root's own directories
  are searched, never another root's.

Every other old review stays as it is and does not count. The preview and
the commit list each one with its scenario, reviewer, time and reason
(`data.leftReviews` with `--json`), and a later `canon migrate` judges it
again:

| Reason | When |
| --- | --- |
| scenario changed (`scenario-changed`) | the spec it saw is not the spec now |
| newer evidence (`newer-evidence`) | evidence was recorded after it (for a 0.15–0.22 review: the latest record is not the one it pinned) |
| cannot check (`cannot-check`) | a complete clone does not have the commit; the review names no commit id; no feature file at that commit holds the scenario; the folder is not a git checkout |

A missing commit is named. If it exists somewhere else, run
`git fetch <remote> <commit>` and preview again.

**A clone that lacks the history** an old review is judged against is refused,
preview and commit alike, before anything is written
(`MIGRATION_CONFLICT`, reason `HISTORY_MISSING`). The refusal names the
scenarios and every command that applies, and a fresh full clone works too:

| The clone | Command |
| --- | --- |
| is shallow and lacks a review's commit | `git fetch --unshallow` |
| fetches only some branches and lacks the commit | `git remote set-branches <remote> '*'`, then `git fetch <remote>` |
| has the commit but not all its files (blob or tree filter) | `git fetch --refetch --no-filter <remote>` |

With no remote, or a remote that is itself shallow or partial, nothing
completes the history. Move the checkout's `.git` out of the checkout, run
`canon migrate`, apply its plan with `--commit --plan-digest`, and move
`.git` back: canon cannot check those reviews then, so they stay as they are,
do not count, and each scenario needs a new review.

History is needed only where it decides something: newer evidence settles a
review without git, and an old review of a scenario that another review
already covers is left as it is. In CI, check out full history
(`actions/checkout` with `fetch-depth: 0`) for the job that runs
`canon migrate`.

A review of a scenario no feature file declares any more is left alone.

## Experimental: evidence binding (`experimental.evidence_binding`, off by default)

An evidence record is an attestation: canon never runs `--ref`, and it
never will — it cannot run every language and every agent-driven QA
tool a team uses. Binding lets a record point at files the team's own
runner or agent ALREADY produced, so a reviewer (and the gate) can check
what backed the claim:

```bash
# any file: a Playwright trace, screenshots, an agent QA log — by sha256
canon evidence add --scenario cart.add.04 --project root \
  --class agent-qa --ref "stagehand run 7" --role implementer \
  --artifact test-results/cart-trace.zip
# a JUnit XML or Cucumber JSON report: also records the matched case + outcome
canon evidence add --scenario cart.add.04 --project root --class test-run --ref "cargo nextest run" --role implementer --report junit:target/nextest/default/junit.xml
canon evidence add --scenario cart.add.04 --project root --class test-run --ref "cucumber-js" --role implementer --report cucumber:reports/cucumber.json
# a Swift Testing event stream (swift test --experimental-event-stream-output <path>)
canon evidence add --scenario cart.add.04 --project root --class test-run --ref "swift test" --role implementer --report swift-testing:.build/events.jsonl
```

A case is bound when the scenario id is its OWN: the first
scenario-id-shaped token (`<area>.<surface>.<nn>`) in its full name —
classname (a describe path) first, then name — dotted (`cart.add.04`) or
underscored (`cart_add_04`, the form a test function carries), equals
the scenario id; a Cucumber tag equal to it binds too. Start each test
name with its scenario id: `game.session.04: restarting as in
game.session.01` binds to `game.session.04` only, never to the id it
mentions. A test that proves several scenarios starts with all their dotted
ids, with only spaces and commas between them: `cart.add.04, cart.add.05: a
blank title is refused` binds to both, so a failure counts against both. Each bound case is its own attachment with its name and
outcome. `--report-case <name>` (repeatable; a Rust test by its
function name) ADDS cases; it never hides the scenario's own. No match,
or a `--report-case` naming no case, refuses (exit 2); a `faithful`
verdict when ANY bound case failed or was skipped refuses (exit 2). Files
must be inside the repository, are recorded by relative path, and are
stored (see Bound evidence stays provable).

A Swift Testing case is named by its display name (`@Test("cart.add.04
refuses an out-of-stock item")`), else its function name
(`cart_add_04_refuses()`). A test with a failing issue failed, a skipped
test was skipped, a test that started and ended without one passed, and
a test that started and never ended failed.

Strength, weakest first: `attested` (no attachment) < `artifact` (any
bound file) < `report` (a parsed report whose case passed). The policy
decides whether the gate cares:

```yaml
experimental:
  evidence_binding:
    mode: warn          # off (default) | warn | require
    strength: artifact  # artifact (default) | report
    case: [failure]     # optional filters — only these scenarios are held
    lane: [behavior]
    scope: [verifying]  # subject statuses
```

`off` checks nothing. `warn` prints the distribution and lists each
scenario below `strength` as `warn <id>` after the gate result, never
failing it. `require` reports each as `uncovered-cell`. The latest
evidence record per scenario decides; scenarios with no evidence are
`spec_coverage`'s finding, not this one's. A malformed section is a
violation in every mode. Canon still cannot know whether the bound test
actually exercises the scenario — binding narrows the trust gap, it does
not close it.

### One report, many scenarios (0.18)

One test run proves many scenarios. Bind it once:

```bash
canon evidence add-all --project root \
  --report junit:target/nextest/default/junit.xml \
  --class test-run --ref "cargo nextest run" --role implementer
```

Each indexed scenario of `--project` that owns a case (the rule above)
gets its own record, with only its own cases. Its verdict comes from
them: `faithful` when every case passed, `divergent` when one failed,
`not-applicable` when one was skipped and none failed. `--verification <v>`
claims the same verdict for every record instead. A case whose id is not
indexed is named and skipped (`skipped <id> — not an indexed scenario`);
a report no indexed scenario owns is refused (exit 2). The records share
the stored report, and the output lists each scenario with its verdict on
its own line. Each record binds the attachments its own cases name in the
report (a JUnit test case's `[[ATTACHMENT|path]]` lines, which Playwright's
JUnit reporter writes; a Cucumber JSON embedding), so a test's screenshot
stays with its scenario. A file the report does not name goes with
`--artifact <scenario-id>=<path>`; a bare `--artifact <path>` in a batch is
refused (`EVIDENCE_ARGUMENT_CONFLICT`). A report attachment that is missing,
outside the repo or oversized is refused (`EVIDENCE_BINDING_NOT_FOUND`,
`EVIDENCE_BINDING_DENIED`, `EVIDENCE_BINDING_INVALID`).

A claimed `faithful` verdict over a failed case or a fabrication marker in
`--summary` refuses the whole batch, and nothing is written. A brief is
judged per scenario, as a single add judges it: a scenario whose own brief
is not approved (`BRIEF_APPROVAL_REQUIRED`), had the scope a person approved changed since
(`BRIEF_APPROVAL_STALE`) or in the 0.30 format (`BRIEF_MIGRATION_REQUIRED`,
which `--override-reason` does not waive) is skipped, and the others are
recorded. The batch exits 0, `data.briefSkipped[]` lists each skipped
scenario with its briefs (`change`, `subject`, `code`) and each one has a
`BRIEF_SCENARIO_SKIPPED` warning; `canon gate check` still counts it as
without evidence. When every scenario is skipped the batch is refused with
the code of the most urgent reason and writes nothing; run the same batch
again once the human has answered the brief. `canon status` shows how many
scenarios a brief holds (`heldScenarios`). A scenario with a blocker whose fix
the recorder looked at, and which waits for this evidence, is skipped the same
way (0.68, `data.lookSkipped[]`, `EVIDENCE_SCENARIO_SKIPPED`): somebody else, or
CI, records it. Each record binds only what the
batch names (nothing is carried forward).
`--scenario`, `--task`,
`--report-case`, `canon evidence audit` and the approval flags name one subject
and are refused with `canon evidence add-all`.

A task's evidence with `--report` and no `--scenario` binds EVERY case
in the report, so a `faithful` verdict needs all of them to pass.

Many records at once without a report: `--input` takes inline JSON, a file
or `-`; an array (or NDJSON) is a batch, validated element by element before
the first write (a refusal writes nothing, exit 2). Keys are the argument
names in camelCase: one object per scenario, with
`scenario`, `class`, `ref` and `role`. `canon schema evidence.add --json`
shows `input` (its limits and a complete `example`) and `canon schema evidence.add --schemas --json`
gives `Input`, the schema of one document. Each element reports `written`,
`unchanged` or `failed` in `data.items[]`.

`--rev <rev>` names the commit the evidence ran against (default `HEAD`).
Evidence for uncommitted code is recorded with its `codeTree` and
`worktreeDirty`; outside git, or with no commit, the add is refused with
`COMMIT_REQUIRED`.

**Done when:** `canon gate check` shows no violation for the scenarios you
recorded evidence for; each record's own output line says whether it was
written or `unchanged`.

### Recording the suite from CI (`--from-ci`, 0.40)

A batch says how many cases each report held: one line per `--report`
(`canon evidence add: <path>: 118 passed, 0 failed, 3 skipped`) and
`data.reports[]` (`path`, `sha256`, `format`, `passed`, `failed`, `skipped`),
counting every case, one no scenario owns too. A re-run of one test file is a
small number you can see. Nothing of this is recorded unless the batch is a
CI run:

```bash
canon evidence add-all --project root --from-ci \
  --ref "cargo nextest run --workspace --profile ci" \
  --report junit:target/nextest/ci/junit.xml --role implementer --promote
```

`--from-ci` reads the GitHub Actions environment (`GITHUB_ACTIONS` must be
`true`; `GITHUB_RUN_ID`, `GITHUB_RUN_ATTEMPT`, `GITHUB_SERVER_URL`,
`GITHUB_REPOSITORY`, `GITHUB_SHA`; `GITHUB_WORKFLOW` and `GITHUB_JOB` when
set) and gives every record of the batch the same `ci` block: `provider`
(`github-actions`), `run`, `attempt`, `url`
(`<server>/<repository>/actions/runs/<run>/attempts/<attempt>`),
`repository`, `sha` (what the CI says it ran on; `evidence_sha` stays the commit
canon bound), `workflow` and `job`, and `reports`: one entry per report file
with its digest and counts, a report that matched no scenario included. It is
never implied: without `--from-ci` a record names no run, in CI or not. It
needs `canon evidence add-all` and an explicit `--ref` (the command line that ran the
suite: the default, the report path, names no suite) and refuses `--rev` and
`--verification` (`EVIDENCE_ARGUMENT_CONFLICT`). Outside GitHub Actions it is
`CI_ENV_REQUIRED`, naming the variable (exit 2). On a work tree whose code
differs from `HEAD`'s it is `CI_WORKTREE_CONFLICT` (exit 2): an untracked report
changes the code tree, so write the report to a gitignored directory or under
`.canon/`, or list it in `code.exclude`. Nothing is written in either case. The
same batch of the same attempt is `unchanged`; a re-run of the workflow
(attempt 2) writes new records. A review does not look at `ci`: recording the
same suite from CI leaves a review current.

`ci` is what the environment says. It stops a collected report standing in for
the suite's run, and it proves nothing about who set the variables; the `url`
is what a person checks. The policy that asks for it, and what a partial run
is, is `spec_coverage.require_ci_run` (see `canon-policy`).

A GitHub Actions job, in the order that matters. Run it on `push` to the
branch that ships (and, for a record you only upload, on `pull_request`); a
`pull_request` run checks out a detached merge ref, so only a `push` run can
commit and push the records. The JUnit file comes from a nextest profile
(`.config/nextest.toml`: `[profile.ci.junit]` with `path = "junit.xml"` writes
`target/nextest/ci/junit.xml`, under gitignored `target/`):

```yaml
on:
  push:
    branches: [main]
  pull_request:

jobs:
  test:
    runs-on: ubuntu-latest
    permissions:
      contents: write              # only for way 2 below
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0           # history readers: staleness (none under `staleness.mode: off`), the risk-tier check, `canon migrate`, and the code tree
      # Records where a pull request began, so `canon gate check --diff` asks a triggered workflow once of the whole request (canon-workflows).
      - run: git remote set-head origin --auto
      # 0. canon on the runner: the npm package carries the binary (`bunx @monotide/canon` works the same).
      - run: npm install --global @monotide/canon
      # 1. The tests write JUnit to a gitignored path (`target/` here), never beside the sources.
      - run: cargo nextest run --workspace --profile ci
      # 2. Record the run. `if: always()`: a failed run is recorded too, so the divergent verdicts are on the ledger.
      - if: always()
        run: |
          canon inventory sync
          canon evidence add-all --project root --from-ci \
            --ref "cargo nextest run --workspace --profile ci" \
            --report junit:target/nextest/ci/junit.xml \
            --role implementer --promote
      # 3. Get the records out of the job, by one of two ways.
      #    Way 1: upload them.
      - if: always()
        uses: actions/upload-artifact@v4
        with:
          name: canon-records
          path: |
            .canon/ledger
            .canon/artifacts
      #    Way 2: commit and push them (needs `permissions: contents: write`), on a push event only:
      #    a pull_request run has no branch to push to.
      #    A push made with GITHUB_TOKEN does not start a new workflow run.
      - if: always() && github.event_name == 'push'
        run: |
          git add .canon/ledger .canon/artifacts
          git -c user.name=canon-ci -c user.email=canon-ci@users.noreply.github.com commit -m "ci: record run $GITHUB_RUN_ID" || true
          git push
```

A pull request from a fork has no write token: it can only upload. A squash
merge can leave a merged tree that is not the pull request head's: the CI of
the target branch records again.

### A write that makes a review stale says so (0.18)

When new evidence (one record or a batch) supersedes the evidence a
current pinned review saw, `canon evidence add` prints one line per
review it makes stale (its verdict or checks differ from what the review saw), with the command that re-pins it:

```stderr
stderr: canon evidence add: review by `reviewer-2` of cart.add.01 is now stale (this record's verdict or checks differ from what it saw); re-pin it: canon reviews scenario cart.add.01 --project root --actor reviewer-2 --role reviewer --original-spec-ref specs/kind=feature/area=cart/add.feature
```

The decision is the gate's own (the same stale-review rule `canon gate
check` reports). The command repeats the review's reviewer, actor, role,
session, provenance ref, runtime labels and artifacts, at the default
`--rev` (`HEAD`). A record that is only staged says
the review "goes stale once this evidence is promoted": promote first,
then re-review. The reviewer re-reviews before re-pinning; several
scenarios re-review in one `canon reviews scenario` (see `canon-review`).

**Done when:** `canon gate check` reports no stale review for the scenarios
you recorded evidence for; the re-review's own output says `pinned`.

## Bound evidence stays provable (the artifact store)

`canon evidence add --artifact/--report` copies each bound file into
`.canon/artifacts/sha256/<hex>`, named by its sha256. Writes go through a
temp file and a rename, and a digest already stored intact is not written
again. The directory is tracked in git (`canon init` never ignores it):
commit it with the ledger. A file larger than 25 MiB is refused (exit 2);
raise the limit with `--max-artifact-mib <N>`.

Where those bytes live is `canon.yaml`'s `storage.attachments`: `git` (the
default) keeps the directory above git-tracked, `lfs` has git LFS store the
blobs. With `lfs`, `evidence add`, `reviews scenario --artifact` and `artifacts
store` write bytes only when git-lfs is installed and exit 2 with
`ARTIFACTS_STORE_REQUIRED` otherwise. `canon gate check` and `canon artifacts
verify` read the directory (`artifacts verify` re-hashes every blob). A blob file
that is an LFS pointer is bytes not received: `artifacts verify` reports it as
`lfs_pointer` and the gate counts the attachment as a violation; run `git lfs
pull`. `canon artifacts prune` (a preview;
`--commit --plan-digest` acts) deletes the blobs no record binds any more and
leaves what `gate check` and `artifacts verify` read, so their answers do not
change (it also deletes the stale `.tmp-` files a killed blob write left, which
`artifacts verify` counts without deleting); it is the repo owner's decision. See `canon-storage`.

`canon gate check` re-checks every file bound to a LATEST evidence record
(the latest per task and per `(project_id, scenario_id)`):

- the stored blob exists and hashes to the recorded digest → clean, even
  after the working-tree file is rewritten (a smoke script that rewrites
  `reports/smoke.json` on every run no longer orphans the record);
- no blob, but the working-tree path still hashes to the recorded digest
  → clean, with an advisory naming `canon artifacts store` (records from
  before the store existed):

  ```
  evidence artifacts: 1 bound file(s) not in the artifact store — not failing the gate; run `canon artifacts store` to store them before the working tree changes:
    unstored cart.add.01 reports/junit.xml (sha256 b7cb…) is verified against the working tree only
  ```
- anything else → `stale-evidence` naming the path, the recorded digest,
  and what the store and the working tree hold now (`missing` or a
  digest), ending with why: a stored blob that no longer hashes to its
  name "does not match its name, so its bytes were altered"; a missing
  one means "the bound bytes are gone". Re-run the test and re-attest
  with `canon evidence add`.

The check applies to every latest record, not only subjects in
`spec_coverage.scope`: a binding is a claim about bytes whatever the
subject's status, and a repo with no `spec_coverage` would otherwise never
have its bindings checked. A superseded record is not checked —
re-attesting is the fix.

Files bound to a review (`canon reviews scenario --artifact`, see
`canon-review`) are checked by the same rule for every CURRENT in-effect
review: the latest per `(project_id, scenario_id, reviewer)`, less any
that went stale against its scenario (its spec or evidence pin moved). A stale review is
superseded — the gate reads the newer review, or reports the missing
one as `unreviewed-promotion` — so its files are not re-checked, as a
superseded evidence record's are not. A missing blob whose working-tree
file still matches is an advisory, listed with the reviewer:

```
  unstored cart.add.01 reports/cart-badge.png (sha256 9848…, review by `reviewer-2`) is verified against the working tree only
```

Anything else is `stale-evidence` on the review's scenario, and the
detail names the review: ``review by `<reviewer>` (actor `<id>`,
<time>)``.

`canon artifacts store [--max-artifact-mib <N>]` stores the bytes for
existing evidence records and current reviews (a superseded review's files are not vaulted): every attachment whose
working-tree file still matches its digest is copied in, and everything
else is listed as not stored, with both digests. It exits `0` whenever it
ran (the gate decides whether an unstored file matters), `2` when the
ledger cannot be read or a write fails.

## Evidence of other steps (0.68)

An evidence record holds a digest of the steps its scenario had: the inherited
`Background`, the scenario's `Given`/`When`/`Then` lines, their tables and doc
strings, and `Examples` rows. The title, the description, the tags, comments and
layout are no part of it. With `--rev <commit>` it is of the text in that commit, or
of the text as it stands when that commit has none that reads. A canon server
always takes the text it holds.

When the newest verification evidence of a scenario holds another digest than
the text has now, the evidence is `stale-evidence` with `reason`
`steps_changed`: `canon gate check` fails on it where evidence is required
(`spec_coverage.scope`, `exclude_lanes`), the ship guard refuses, and
`canon status` names the `evidence add` to run. `staleness.mode` does not switch
it off (this is not about commits), and `--override-reason` does not waive it.
Test the steps as they are now and record that; a review stays current when the
verdict and the checks are the same. Setting the text back also makes the old
evidence hold. A record without the digest (written before 0.68, or by an older
canon) is not judged.

## The test behind a record (0.68)

A passing record stands for a test, and `canon gate check` asks whether it is still in the tree it judges.

- **A record that names a file** (the report named one, or `--test-file` did): the file and the recorded symbol must be
  there, else `stale-evidence`. In a `.rs` file a function name that is now only part of a longer word (`adds_items`
  renamed to `adds_items_twice`) is reported under `test_targets.mode`.
- **A record by name only** (`cargo nextest`): the test is looked up as a function under a test attribute (`#[test]`,
  `#[tokio::test]`, `#[rstest]`, `#[test_case]`, `#[quickcheck]`) in the package the report names. Cases of `rstest` and
  `test_case` are found by their function. A move to another file of the package changes nothing, and a test of the same
  name anywhere else in the package counts as found. A test that is gone is the `missing_tests` advisory, or
  `stale-evidence` under `test_targets.mode: require`. Evidence that names no case is not counted.

What canon cannot tell is the `untold_tests` advisory, which counts the scenarios and never fails: the name is written
in the package but not as a test function (a macro argument, a string), the package composes names (`paste!`, `seq!`,
`concat_idents!`) or has a `[[test]]` target with `harness = false`, the test would lie in a module that includes from
`OUT_DIR`, the case's name starts with a function under an attribute canon does not know (`#[apply]`, `#[test_casing]`)
or with a name that is both a module and a generating function, the package holds a submodule, a linked `.rs` file
(links are not followed) or a file a sparse checkout leaves out, the function is in another package now, or the report
is not one of a cargo package. A name that a macro of another package composes from parts is reported as gone;
`--test-file` on a new record judges it by file instead.

## Effect-aware risk approvals (`risk_tiers`)

`risk_tiers` is absent by default and remains a no-op when absent. When it
is present, `canon gate check` selects the highest-ranked configured tier
whose current evidence binding matches a path or exact `effect:<kebab-slug>`.
The current generation is selected deterministically; approvals from an
older `evidence_sha`, a non-`faithful` verdict, or an unverified attestation
never count. A required tier also fails closed when the current record has
no usable `surface_ref`/effect binding, so a caller cannot suppress a
configured rule by declaring a safe path.

`canon evidence add --surface-ref src/auth/login.rs` (repeatable) or
`--surface-ref effect:secret-access` persists an explicitly validated
binding. This is still attestation input, not proof of the changed paths;
run/diff metadata is authoritative when available, and an unavailable
binding is a gate violation rather than a clean result.

A `--surface-ref` that is not `effect:...` is a path pattern read from the
repository root with the glob of `code.exclude`: `*` and `?` do not cross
`/`, `**` does, a directory matches everything below it, and a trailing `/`
is dropped. `src/`, `src`, `src/**` and `src/*.rs` all go `stale-evidence`
when `src/a.rs` changes; for `src/x/b.rs` the first three do and `src/*.rs`
does not. A name with no `/` is the file at the root: `Cargo.toml` is
the root manifest, not every crate's. A value identical to a changed path
matches it, and `effect:` is never compared with paths. A value that
matches no file of the work tree is recorded all the same, with a
`SURFACE_REF_UNMATCHED` warning. The `paths` of a risk tier keep their
older reading (`*` crosses `/`) until the next release that breaks
compatibility.

When git cannot read the base commit of a passing cell, `canon gate check`
prints one `staleness_unresolvable` advisory and `canon status` one
`STALENESS_UNRESOLVABLE` warning, with the same sentence: how many
(subject, role) cells, how many for each reason (`base_missing`: the commit
is not in this repository, as in a shallow clone or after `git gc
--prune=now`; `base_not_ancestor`: it is not an ancestor of HEAD, as after
a squash merge; `git_unavailable`: git did not answer), the first three
subjects, and `git fetch --unshallow` in a shallow clone. Verdicts and the
exit status do not change: a `base_missing` or `git_unavailable` cell adds
nothing, a `base_not_ancestor` cell is judged from `<base>..HEAD`.

Under `staleness.mode: off` neither is said: the staleness check starts no git process, so no cell is unread. Under
`warn` the check runs, and `canon gate check` adds one `stale_evidence` advisory listing the cells a `require` run
would fail on (the first 20 items; the message has the total) while the exit status stays that of green cells.

Approval identity is separate from attestation text. An approval counts
only when it carries an Ed25519 DSSE 1.0.2 signature (over the DSSE PAE bytes
printed by `canon evidence approval-payload`, signed for example with
`openssl pkeyutl -sign -rawin -inkey <key> -in <file>`) that verifies in
process against the JSON signer list pinned by policy `approval.allowed_signers`
(`allowed-signers.schema.json`), with `--approval-role human`. `CANON_ACTOR`,
caller-supplied strings, SSH signatures, and `agent` roles never satisfy a risk
tier, and canon never signs on a user's behalf.

Malformed `risk_tiers` sections produce a stable `uncovered-cell` policy
violation (`risk_tiers policy-invalid: ...`) instead of degrading to an
empty clean map.

## `canon tasks done <n> --parent <change> [--repo <dir>]`

For imported external plans, and for a `tasks.md` that already exists in
a canon change. `canon changes create` writes no `tasks.md` (0.19), and
nothing gates on one: a canon-owned change is covered by its flow steps'
scenarios (`canon status`).

The evidence-gated task checkbox flip. Resolves `<task_id>`
(`<change_id>#<n>`) through `.canon/changes/` (canon's own changes, read
first whenever the directory exists, with no `plans:` entry) and then
`canon.yaml`'s `plans.sources` — the first dialect whose `PlanWriteBack`
locates the task's document wins, so the flip is plan-dialect agnostic
(canon's own `tasks.md`, `superpowers` plan docs, which locate a task
but cannot flip it). External plans are read only from the sources
`plans.sources` names: a repo with no `plans:` key has none. An entry
that names a removed plan dialect is refused (`CONFIG_INVALID`, reason
`PLANS`). No source locating the
task at all is a loud failure naming every source consulted. A repo with
no `.canon/changes/` and `sources: []` is refused: "this repo configures
no plan sources (no `.canon/changes` and no `plans.sources` entries in
canon.yaml) … write the change with `canon changes create`, or list your
external plans under `plans.sources`" (`canon runs create --task` says the
same).
It requires
a matching non-`Divergent` evidence record, and flips `- [ ]` → `- [x]`
with an appended evidence note ONLY on a clean check. The note
aggregates every record bound to the task, on one line:
`— ✅ 3 evidence records (2 faithful, 1 not-applicable); latest: <summary>`
(the latest `--summary`, or a default naming the latest passing record).
Every other path — missing evidence, a `Divergent` verdict, a fabricated
note on any of the task's records — leaves the row byte-unchanged and
exits `2` with the blocking violation on stderr. After a flip, the plan
source is re-ingested so the record store's task status agrees with the
checkbox (`canon query --kind task` reads `done`); a failed re-ingest is
a stderr warning naming `canon ingest-plans`, never a failed flip.
Under advisory mode (see `canon-policy`) a task with no passing evidence is checked with a warning, and its line says
`advisory mode until <date>: no passing evidence`; a fabricated note is refused as ever.
The success line is `canon tasks done: <task_id> flipped — written
directly; nothing to promote`. An already-`[x]` row is an idempotent no-op (exit `0`). An unknown
`task_id` is reported (exit `1`).

A flip on evidence that cannot prove the task still succeeds, but warns
on stderr: when none of the task's evidence records binds a file and one
of them cites a canon command as its `--ref` (`canon gate check`,
`canon status`), the warning says to bind the artifact or report that
proves the task (`canon evidence add --task <id> --artifact <path>` or
`--report <format>:<path>`). A canon command reports on canon's own
records, so it is never the proof of a task.

```bash
canon tasks done 5.2 --parent my-change --repo .
```

This is canon's own authority for the checkbox grammar — always flip
through `canon tasks done`, never by hand.

Canon only reads external plans, with this one exception: for a task
from an external plan source, `canon tasks done` flips the checkbox in
that plan's own `tasks.md` (or plan document). It is the one place canon
writes into an external plan; their briefs and approvals still live in
`.canon/changes/<change>/brief.md`. (Open for the maintainer: record
external flips only in the ledger instead.)

## `canon gate promote [--repo <dir>] [--dry-run]`

Staging → committed: every well-formed record under
`.canon/ledger/_staging/` is re-validated with the SAME checks the gate
applies, assigned a monotonic per-(role, surface) `run_seq` (gap-free
within one invocation, continuing from the committed max), and moved into
the committed ledger. A malformed or unpartitionable candidate is refused
— exit `2` (`PROMOTION_INVALID`; several are `error.details[]`), no `run_seq` consumed, the file left in place. A refusal carries no `data`. `--dry-run`
prints the plan (target path + assigned `run_seq` per candidate) without
writing or deleting.

```bash
# land every staged candidate
canon gate promote --repo .
# preview only
canon gate promote --repo . --dry-run
```

Which writes need this step: `evidence add`, `findings create` and `finding
close` stage, and under `write: { promote: manual }` (or an absent
`write:` key) their success line ends ``— run `canon gate promote` to
commit it``. Under `write: { promote: auto }` (what `canon init` writes)
or with `--promote`, they promote the one record they just staged —
same validation and `run_seq` assignment as this command — and print
one success line naming the committed record (`wrote kind=…/….json`), not
the staged file, ending `— staged and promoted in this run; nothing to
promote`, so no separate
`canon gate promote` is needed for it; `--no-promote` keeps one write
staged. A record another run staged is not touched: only `gate promote`
commits everything staged. It stays safe to run anyway: with nothing
staged it prints
`nothing staged` and exits `0`. `divergences add` stages for `canon
gate promote` and names it, under the same `write:` rule. Every
other write — `reviews scenario`, `subjects create|adopt|move`, `changes create`, `scenarios create`, `features create`,
`tasks done` (it edits the plan document and re-ingests it)
— is final when it returns, and its success line ends `— written
directly; nothing to promote`. Full promote-on-write contract:
`canon-storage` (Staged writes and promotion). `divergences resolve|defer|accept` stage and promote their own record in the same run and end `— staged and promoted in this run; nothing to promote`.

## `canon gate install-hooks [--repo] [--event] [--matcher] [--command] [--hook-timeout]`

Idempotent, diff-only hook-seam installation: merges one
`{matcher?, hooks: [{type: "command", command, timeout}]}` entry into
BOTH `<repo>/.claude/settings.json` and `<repo>/.codex/hooks.json` —
additive only, never touching an existing entry in the same matcher
group. Running it twice with no manual edits between reports "no diff"
and writes nothing. When neither file already carries a `canon
gate`-invoking command, it ALSO emits
`<repo>/.canon/scripts/canon-gate-pre-commit.sh` (advisory by default — set
`CANON_GATE_ADVISORY=0` to make it block the commit on a failing gate).

```bash
canon gate install-hooks --repo .
# non-default wiring:
canon gate install-hooks --repo . --event PreToolUse --matcher Edit --command "canon gate check" --hook-timeout 30
```

It installs no git hook: copy the script into git's `pre-commit` hook
(`.git/hooks/pre-commit`) or call it from a hook runner. The output names the two
agent hook files and the script, also under `--dry-run`. In `--json`,
`installed` is true when an agent hook file changed and
`preCommitScriptWritten` when the script was written. A `--repo` that is not an
existing directory exits 2 with `HOOKS_REPO_INVALID` (also under `--dry-run`)
and creates nothing. When the install writes the first hook file and then cannot
write the second, it exits 1 with `HOOKS_INSTALL_INCOMPLETE`: the first file
stays, `meta.next` leads with `canon status`, then run the install again.

Prefer this over hand-editing `settings.json`/`hooks.json`.

## `canon selftest --suite trust-spine-gate`

Runs the shipped fixture corpus — one fixture per failure class (ten,
including `false-success`), each a
deliberately broken corpus proving that class fires and ONLY that class
(both under-detection and over-triggering fail the run). Takes no
`--repo`; self-contained. Run it before trusting any other `canon gate
check` run's green.

```bash
canon selftest --suite trust-spine-gate
```

## Reading a violation

Every printed line is `<failure-class> <subject> — <detail>`. `<subject>`
is the artifact's own join identity (`task_id` preferred, then
`scenario_id`, then `run_id`) — grep the ledger or `tasks.md` for it
directly, never guess.