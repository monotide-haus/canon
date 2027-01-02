# canon-workflows

A **workflow** is a repository's own definition of how it works: ordered steps, what each needs and produces, what
proves it done, who does it and who verifies it. canon owns the format (`workflow/1`, and `scale/1` for scale
levels), checks it, and records where each change stands in it. canon reads definitions only from the repository's
own tree; it knows no external catalog.

## Set it up

`canon.yaml`:

```yaml
workflows:
  root: workflows            # <root>/<workflow-id>/<version>.yaml
  required: false            # true: every tagged command needs --workflow and --step
  patterns:                  # one regular expression per evidence kind the repository declares
    ticket: "^[A-Z]+-[0-9]+$"
  scale: scale/1.0.0.yaml    # optional scale/1 file, outside root
```

A workflow version is one file, `workflows/<id>/<version>.yaml`, whose `id` and `version` equal its directory and file
name. A published version never changes: `canon workflows lock` appends the digest of every version not yet locked to
`.canon/workflows.lock` (commit it with the definitions). A version with no lock line is `WORKFLOW_UNLOCKED`, one whose
bytes changed is `WORKFLOW_CHANGED`; to change a workflow, add a new version file.

```yaml
schema: workflow/1
id: delivery
version: 1.0.0
title: Delivery
steps:
  - id: plan
    title: Plan
    evidence: { required: true, kind: review, description: the plan review }
    role: planner
    verify: { role: reviewer, independent: true }
    next: [build]
  - id: build
    title: Build
    evidence: { required: true, kind: command }
    next: [ship]
  - id: ship
    title: Ship
    skippable: true
    next: []
```

`requires` defaults to the previous step; `next` is written on every step but a terminal one (an empty `next`). In a
workflow that `extends` another, every added step states both, and every edge into it is added by overriding the step
that leads to it.

### Who may write a role

`role` and `verify.role` say which workflow role does a step; any writer may claim one. `roles` and `separate` bind the
claim to who writes:

```yaml
roles:
  implementer: { as: implementer, actor: "impl-.*" }
separate:
  - [implementer, owner]
```

- `roles.<name>`: a `done` or `verify` naming that role comes from a writer that declares one of the canon roles of `as`
  (`--as`, `CANON_ROLE`) and whose whole actor id matches one of the regular expressions of `actor`. Each takes a value
  or a list; at least one is given, and a writer fits every key given.
- `separate`: no actor and no session holds two roles of a group in one change. A group applies from the change's first
  event under a version that has it, to the change's events under every version.
- With `extends`, the rules and groups of every version of the chain hold together: a child narrows a rule, never
  loosens it. A child that overrides a step, or drops it and adds it again, may take names off a `role` or `verify.role`
  list that holds a name under `roles` or `separate`, never add one.
- `canon workflows check` refuses a name no step lists, an unknown canon role, a bad expression, an empty entry, a group
  of fewer than two roles, and a role whose `as` lists in the chain have no canon role in common. It does not detect
  `actor` patterns that exclude each other.

The canon role, the actor and the session are what the writer declares: the rules make the records agree with the
definition, they do not prove who wrote. A waiver (`canon workflows waive`) and a skip are not judged by them. canon
before 0.62 refuses a definition with these keys, so every reader upgrades before a repository publishes one.

### An artifact step can name a JSON Schema

```yaml
evidence:
  required: true
  kind: artifact
  schema: schemas/review-receipt-1.schema.json
```

`evidence.schema`, on a step and on its `verify.evidence`, is the path of a JSON Schema (draft 2020-12) file written in
JSON, relative to the repository root.

- `canon workflows check` reports a problem at the field, and the version cannot be locked, when the kind is not
  `artifact`; the path is absolute, leaves the repository or names no readable file; the file is not a valid draft
  2020-12 schema in JSON or declares another dialect; or a `$ref` or `$dynamicRef` names anything outside the file.
  canon fetches nothing.
- `canon workflows lock` locks the version together with the bytes of its schemas. A schema edited or removed after
  the lock is a changed version (`WORKFLOW_CHANGED`), in commands and in the gate. A new rule needs a new version that
  names a new schema file.
- `canon workflows done` and `verify` (with `pass` and with `fail`) read the artifact as JSON or YAML and refuse one
  that does not parse or match with `WORKFLOW_EVIDENCE_SCHEMA`: the message names the place in the artifact as a JSON
  Pointer and the broken rule, and nothing is written, also under `--dry-run`. `requiredKeys` must hold too.
- `canon gate check` and the move to `shipped` check the artifact of every record that settles a step now against the
  schema of that record's own version: a mismatch is `malformed-evidence`; a file that changed and still matches is
  `stale-evidence`.
- `format` is an annotation, not a rule: state what must hold with `pattern`, `enum` or `const`. canon does not
  compare versions; write "1.4.0 or later" as a `pattern`.
- canon before 0.62 refuses a definition with `schema`, so every reader upgrades before a repository publishes one.
- `canon texts get`, `list` and `put` take a schema that a definition names when it lies below `.canon/schemas/`, such as
  `.canon/schemas/review-receipt-1.schema.json`. The rest of `.canon/` is canon's own. Save the definition first: a path no definition names is `TEXT_NOT_FOUND`. The definition is saved with
  `WORKFLOW_SCHEMA_REQUIRED` while a schema is missing, and until it is there `canon workflows lock` and
  `canon workflows check` fail, `canon gate check` reports the problem and nothing can be recorded against that
  version. Saving the schema, or saving the definition again without the name, ends it. `put` does not change the
  bytes of a schema that a locked version names (`TEXT_INVALID`).
- A schema outside `.canon/` is a file of the code, which `texts put` does not save: commit it with the code.

## Commands

- `canon workflows check`: every problem with its file and JSON Pointer (`WORKFLOW_CHECK_FAILED`, exit 1), then each
  version's lock state. A warning (`data.warnings`, `meta.warnings`) refuses nothing and leaves the exit status as it
  is. It warns (`WORKFLOW_SKIP_UNCHECKED`) of a step with an independent `verify` that is `skippable: true`, because
  `workflows skip` settles it with any rationale and nobody verifies it: write `skippable: false`, or `notNeededWhen`
  with the step that replaces it. Reads only.
- `canon workflows lock`: lock the versions not yet locked, each with the schemas it names.
- `canon workflows get <id>@<version> [--effective]`: one version as written, or its steps after `extends` with every
  rule of `roles` and `separate` and the version it comes from.
- `canon workflows status <change>`: the scale judgement, each step (done, skipped, not selected, pending, awaiting
  verification, reopened) with the event that settled it, and the change's tagged records. A step settled by a workflow
  that extends this one ends with `via <id>@<version>` (`coveredBy` in `--json`).
- `canon workflows done <change> --workflow <id>@<version> --step <id> [--evidence <value>] [--workflow-role <name>]
  [--from <event-id>]` records a step done; `canon workflows skip <change> --workflow <id>@<version> --step <id>
  --rationale <text>` a skip; `canon workflows judge <change> --level <id> --answer <criterion>=<value>` (one `--answer`
  per criterion) the scale level; `canon workflows verify <change> --workflow <id>@<version> --step <id> --result
  pass` (or `fail`) a verification. Each writes a `workflow_event`.
- `canon workflows retire <change> --workflow <id>@<old> --successor <id>@<new>`: preview, then retire, a version the
  changes moved off (below).
- `canon evidence add` (and `add-all`, and a batch), `canon reviews brief|scenario|change`, `canon findings
  create|close` take `--workflow` and `--step` as a tag; a brief carries `workflow:` and `step:` in its frontmatter. A
  tag is checked like an event and stored, but it never settles a step.
- `canon schema workflow --json`, `canon schema scale --json`: the formats below as JSON Schema (`data.schemas.Workflow`,
  `data.schemas.Scale`).

## Rules a write is refused by

Each name below is the refusal's `error.reason`; its `error.code` is the registry's `<SUBJECT>_<CONDITION>` spelling
(`WORKFLOW_UNKNOWN` is reason of `WORKFLOW_NOT_FOUND`, `WORKFLOW_STEP_OUT_OF_ORDER` of `WORKFLOW_STEP_CONFLICT`; `canon
schema --errors` lists them). All are refusals (exit 2, not retryable); `WORKFLOW_CHECK_FAILED` is a verdict (exit 1).

- An unknown version or step: `WORKFLOW_UNKNOWN`, `WORKFLOW_STEP_UNKNOWN`.
- A step whose `requires` holds a pending step: `WORKFLOW_STEP_OUT_OF_ORDER`. Done, skipped, not-selected and
  not-needed steps satisfy `requires`. A `done` of an earlier step (a revise loop) reopens the steps after it.
- A skip of a selected, needed step that is not `skippable`: `WORKFLOW_STEP_NOT_SKIPPABLE`; for a step with
  `notNeededWhen` the message says why it is needed, with the event whose receipt says so. An empty rationale:
  `INPUT_INVALID`.
- Evidence that is missing or does not fit the step's kind (`path`, `command`, `review`, `record`, or a kind from
  `workflows.patterns`): `WORKFLOW_EVIDENCE_PATTERN`.
- Under `workflows.required: true`, a record without a tag: `WORKFLOW_REQUIRED`, but for a batch of `canon evidence
  add-all --from-ci` that a CI job sends to a canon server; with a scale file, a change's first
  event or tag before its judgement: `WORKFLOW_SCALE_REQUIRED`. `canon subjects move <id> --to shipped` refuses for the
  same reason while a change the subject answers for has no judgement.
- A judgement below the level its answers force: `WORKFLOW_SCALE_TOO_LOW`.
- A `--workflow-role` outside the step's list: `WORKFLOW_ROLE_MISMATCH`; a verification from the session or actor that
  recorded the step done: `WORKFLOW_SELF_VERIFY`.
- A writer that does not fit the version's rule for the role it names: `WORKFLOW_WRITER_MISMATCH`; one whose actor or
  session already holds a role `separate` keeps apart from it: `WORKFLOW_ROLE_SEPARATION`. Both are reasons of
  `WORKFLOW_ROLE_DENIED`, also under `--dry-run`, and the hint is the command a permitted writer runs.
- A verification of a round that another verification already failed: `WORKFLOW_STEP_CONFLICT` /
  `WORKFLOW_STEP_OUT_OF_ORDER`. The message says so; nothing more is needed and the verdict is not recorded.
- An artifact that does not parse, lacks a `requiredKeys` value or does not match the step's `schema`:
  `WORKFLOW_EVIDENCE_SCHEMA`.
- A receiving step's first `done` without `--from` in a change that follows a handing workflow (its scale level or brief
  asks for it, or it has a record of it), from another step, or from a handing event that was reopened, superseded or
  failed: `WORKFLOW_HANDOFF_MISSING`, `WORKFLOW_HANDOFF_WRONG_SOURCE`, `WORKFLOW_HANDOFF_STALE`. A step that a waived
  workflow hands to asks for no `--from`.
- A `done`, `skip` or `verify`, or a tag of evidence, a review or a finding, for a version the change retired:
  `WORKFLOW_RETIRED`, a reason of `WORKFLOW_RETIRE_CONFLICT`.

`canon gate check` fails when a record names a version missing from the lock or from the tree, and when a change it
judges has a step of a followed workflow that is not done, skipped, not selected or not needed. When no event of that workflow
touches the step and a followed workflow inherits it unchanged, the message ends with
`; or record it under <id>@<version>` (the nearest such workflow).

Its rules on a step's events (evidence, independence, sessions, `roles` and `separate`) read only the events that count
now: an event that was reopened or replaced since is not judged. A rule about one record, such as a waiver or a
retirement, applies to every such record.

It also fails, like the move to `shipped`, when an event that settles a step now breaks a rule of `roles` or `separate`;
a dropped or deferred change is not judged by them. The message names the events and the command that replaces one:
recording again, from a writer that fits, is the fix. Of two events in conflict the verification is recorded again, else
the later step. A new `done` needs its verification again and reopens the steps after it, which the write lists in
`data.reopened`.

The changes whose steps `canon gate check` judges are:

- the change given with `--change`;
- the governing changes of shipped subjects;
- the changes in the `--diff` range (their brief or workflow events), when a workflow trigger matches that range and
  they still owe something (below).

A closed change (deferred or dropped) is not judged. A plain `canon gate check` (no `--change`, no `--diff`) says in one
advisory line (`unjudged_workflows`) how many changes it did not judge have a workflow event and an unsettled step, and
names up to five of them. The line changes neither the exit status nor the violations.

## Triggers and pull requests

`canon gate check --diff <range>` asks each requirement a trigger raises once of the pull request, not once of each
change. Whom it asks, the `touches` of the briefs says (0.73):

- A change whose `touches` names one of the files that raised the trigger is asked. An entry is matched from the root of
  the repository: a path, a directory (everything below it) or a glob. A folder at the root is written `apps/`, with the
  slash, and `*.ts` names only the `.ts` files at the root (`**/*.ts` names them at any depth).
- Where every one of those files is named by a change that may leave others out, a change that names none of them is not
  asked, whether its `touches` lists paths elsewhere or none. Its waivers and steps do not answer the trigger either.
- A change may leave others out while it still owes the trigger's workflow, or when it answered after **each** of the
  files it names among them was first changed in the range. A file was first changed at the earliest author date of the
  range's commits that changed it. The answer is as old as the required workflow completed longest ago, each completed
  at its last record; a waiver and steps done after it count as the newer of the two. An answer in the same second as
  the commit counts. An older answer cannot have seen the file.
- It may not where git cannot tell that date (a shallow clone, git failing, a file no commit of the range changed),
  where every subject of it is shipped, or when it is dropped or deferred.
- A file that no such change names is asked of every change, as before 0.73.
- A change whose brief's frontmatter or `touches` does not read is always asked.
- A path taken out of `touches` after an approval or an approving plan review still counts, and so does one added.
- A wide path such as `**` names every file: that change is asked, a change that names one of the files too, and a change
  that lists no path is left out.
- A trigger whose `paths` match canon's own briefs or records asks every change while no `touches` names those files.
- The answer lists, in `data.triggerClaims`, each trigger that left a change out, with who was asked and who was not,
  each change whose answer was older than its files (`answeredBefore`) and each whose dates could not be read
  (`undated`); the text form says the same. It is no violation.
  An unmet trigger names `touches:` as the way to say whose files they are.

Among the changes a trigger asks:

- A change answers it with a permitted waiver, or with every step of the required workflows done, or skipped where the
  definition allows. Two changes cannot share one answer. One change's answer serves all when the pull request records
  the waiver or a step of it. An older answer serves only its own change, unless no change still owing lacks one.
- After an answer, or where it is not asked, another change is still asked for what it started (a recorded step or scale
  judgement, a workflow its brief or records name) and for the files its own brief's `touches` lists. A waiver is not a
  start.
- `--pull-request <n>` (with `--diff <range>`, or without `--diff` when `workflows.triggers` is configured and git can resolve `<merge-base>..<head>` against the default branch) asks a pull request that has no open change linked too: each trigger the range raises
  is a violation that names the trigger, a few of the files and `canon changes link <change> --url <address>`. Leaving the
  link out, or linking a dropped or deferred change, goes around no workflow. Where the linked changes are all closed and
  the range edits the brief or the workflow records of an open change, that change is asked. A range that raises no trigger
  leaves an unlinked pull request at `none`, exit `0`. When `workflows.triggers` is configured, `--diff` is omitted, and git
  cannot determine a non-empty PR diff range, the check fails closed with `verdict: unverifiable` (exit `1`) rather than
  passing unchecked triggers; pass `--diff <base>..<head>` explicitly.
- On a canon server the records are not in the pull request's files, so nobody can tell which it recorded. There each linked
  change answers for itself, one change's answer serves no other, and a `--one-pr` waiver answers nothing the files raise:
  record one without `--one-pr`. The check the server posts on GitHub is judged so.
- A check names each waiver among the answers it accepted, with its reason and rationale (`data.waivedRequirements`).
- A pull request begins where its branch left `refs/remotes/origin/HEAD`, so a later merge of the default branch adds
  nothing. In a clone with an `origin` that records no default branch, every change answers for itself:
  `git remote set-head origin --auto` records it, and `git remote set-head origin <default-branch>` does so without
  asking the remote (a CI checkout that keeps no credentials). `actions/checkout` records none: in GitHub Actions, run
  `git remote set-head origin --auto` as the step after it (with `fetch-depth: 0`). A pull request into another branch
  starts its range at the merge base.
- A change finished before the pull request, which records nothing on it, is not asked again.
- A change of a shipped subject counts only in the pull request that adds it. Record on a new change under the subject,
  or reopen it (`canon subjects move <id> --to verifying --reason <why>`). `waive` and `judge` warn there
  (`WORKFLOW_SUBJECT_SHIPPED`).
- A waiver releases no recorded step: a workflow the change has records of stays asked in full
  (`WORKFLOW_WAIVER_KEEPS_STEPS`).
- `waive --one-pr` waives for one pull request. A check of a pull request counts it only when the pull request adds it,
  and it then answers the whole pull request like any waiver; an older one answers nothing that the pull request's
  files raise, and the report names it. It still stands for the files the change's brief lists, and without `--diff` and
  at the move to `shipped` it counts like any waiver. A waiver without the option still covers its change for good
  (`WORKFLOW_WAIVER_LASTING_APPLIES` warns when both are there). The record names the trigger in `waived_once`, so a
  canon older than 0.63.1 counts no waiver and asks again, after the merge too.
- `--change <slug>` judges that change alone, and the move to `shipped` asks for everything.

### Naming why a trigger is waived, and withdrawing a waiver (0.70)

```yaml
workflows:
  triggers:
    - id: ui
      paths: ["apps/**"]
      require_workflows: ["design@1.0.0"]
      waive_roles: ["secretary"]
      waive_reasons: ["copy-only", "revert"]   # optional; say what each means in a comment here
```

- `canon workflows waive <change> --trigger <id> --workflow-role <name> [--waive-reason <id>] --rationale <text>
  [--one-pr]` waives a trigger on one change. Where the trigger declares `waive_reasons`, a new waiver names one of them
  with `--waive-reason` (`waiveReason` in `--input`); without it, with another name, or with one on a trigger that
  declares none, the call is `INPUT_INVALID` (`MISSING_ARGUMENT`, `INVALID_VALUE`) and writes nothing.
- A waiver recorded before the reasons were declared counts as before, and is said to have `reason not named`. The
  gate's verdict never reads the reason, so a name taken off the list releases nothing.
- `canon workflows unwaive <change> --trigger <id> --rationale <text>` withdraws every standing waiver of that trigger
  on the change, `--one-pr` ones included. It asks for no workflow role. It adds one event and changes no record; no
  check counts a withdrawn waiver, so the requirement is raised again, also on the other changes of a pull request that
  relied on it, and a shipped subject turns red. A waiver recorded afterwards counts like any other. A waiver written in
  another clone that the writer did not see still stands after the merge.
- It also withdraws a waiver `gate check` fails on, of a trigger since renamed (name it as the record does) or by a role
  no longer permitted. Where no waiver stands it writes nothing and `data.withdrawn` is empty.
- `canon workflows status <change>` lists each waiver under `waivers:` (`data.waivers`) with its reason and, when
  withdrawn, who withdrew it, when and why.
- Upgrade every checkout and CI before the first `waive_reasons`: an older canon cannot read a `canon.yaml` with the
  key. One older than 0.70 also goes on counting a withdrawn waiver.

## Steps that are not needed

A step may say when it is not needed. Such a step is settled with nothing to record: `workflows status` shows it as
`not needed` (`not-needed` in JSON), with the `done` that decided it (`decidedBy`). It is never counted as done.

```yaml
steps:
  - id: intake
    next: [screen-review, no-screen-change]
  - id: screen-review
    notNeededWhen: { step: no-screen-change }           # another path: once that step is done
    next: [build]
  - id: ui-check
    notNeededWhen: { step: review, key: ui.verdict, equals: none }   # once every receipt of `review` says so
```

- `{ step }` alone: the named step replaces this one once it is done and verified, unless a step that names it was
  ever recorded `done`. Once one of them was, the named step is not needed itself. So the two paths never both close:
  a late replacement closes nothing, a late step brings the whole path back (`WORKFLOW_BOTH_PATHS` says either), and
  records merged from two clones that hold both ask for the whole path.
- `{ step, key, equals }`: the step is not needed while the named step is done and every artifact of its `done` and of
  the verifications that count holds the string `equals` under `key`. It is needed while the named step is open,
  reopened or unverified, when one artifact holds another value or no `key`, and when one changed since it was recorded.
- `skippable` then speaks only for a skip by hand while the step is needed. A skip of a step that is not skippable,
  recorded while it was not needed, settles nothing once it is needed again.
- `canon workflows check` requires: the named step exists, has no `notNeededWhen` of its own and does not wait for this
  step along `requires`; with `key`, it comes first along `requires` and one of its artifacts lists `key` in
  `requiredKeys`. It warns (`WORKFLOW_CONDITION_UNCHECKED`) when the step left out has a `verify` or a `role`.
- Published versions never change, so a condition needs a new version file. A canon older than 0.63.1 refuses a
  definition that has the field: upgrade every checkout and CI first.

## Retiring a version (0.62)

A change that moved to a newer version of a workflow is otherwise asked for both: every version its events and tags name.
`canon workflows retire` records that it follows the newer one instead. It deletes nothing.

```bash
# 1. Preview: each change with the open steps of the old version it would stop being asked for, and a digest.
canon workflows retire add-login add-cart --workflow delivery@1.3.0 --successor delivery@1.4.0
# 2. Commit the list you read.
canon workflows retire add-login add-cart --workflow delivery@1.3.0 --successor delivery@1.4.0 \
  --commit --plan-digest <digest> --rationale "1.4.0 replaces the review step" --approver "Alex Rivera"
```

- A preview given `--rationale` and the decider (`--approver` or `--delegated`) as the commit will give them is committed by
  adding `--commit` alone. Words added only at the commit make another request: it is refused with the finished call.
- A person decides. An agent role records the person's relayed answer (`--approver <name> --relayed-via <tool>
  --relay-ref <source> --actor <id>`; how to show and ask is in `role-planner.md`), or retires under a delegation
  (`--delegated`, see `canon-policy.md`).
- It is all or nothing: one change that cannot retire is named and no event is written for any. The refusals are reasons of
  `WORKFLOW_RETIRE_CONFLICT`: `WORKFLOW_RETIRE_NOT_NEWER` (the successor is not a higher version of the same id),
  `WORKFLOW_RETIRE_NOT_FOLLOWED` (the change does not follow the version, or has retired it: a retirement is final),
  and `WORKFLOW_RETIRE_STILL_REQUIRED`. A list that changed since the preview is `PLAN_STALE`. An unknown, unlocked or changed
  successor is refused as anywhere else.
- Retiring releases only what the change's events and tagged records ask for. The version is still asked for
  (`WORKFLOW_RETIRE_STILL_REQUIRED`) when the change's scale level always follows it, when an unwaived trigger matches a
  path the brief touches, or when the brief's own `workflow:` names it, as it is now or as its approval read it. The brief's tag changes only with a new brief
  approval: edit the tag, approve the brief again, then retire.
- After it, the gate and the move to `shipped` ask for no step of the retired version and no longer re-read its artifacts,
  and ask for every selected step of the newer one. Steps done under the old version do not count for the newer one.
  `canon workflows status` shows the retirement (`data.retired`) beside the old events.
- A retirement never releases what a scale level or a trigger asks for: a later judgement, or a changed file a `--diff`
  check reads, asks for the old steps again. `status` reads no range, so its `askedAgain` tells of a scale level, the
  brief and a path of its `touches`. A file that `touches` does not list takes no record of the old version: add it
  there, or waive the trigger.
- An older canon cannot read the `retire` event. Upgrade every checkout and CI to 0.62 before the first retirement.

## How the rules read

- Progress is computed from a change's `workflow_event` records in `seq` order. A `done` or `skip` of a step that was
  settled before reopens every step reachable from it along `next` that was settled after the step's previous
  settlement; a `fail` verification reopens the step and the steps settled after its `done` the same way.
- `seq` is one past the highest the writer saw, so writers in two clones may take the same one, and every clone reads the
  events in one order. Inside one `seq`: verifications and first settlements come before what settles a step anew, and a
  `skip` before a `done`; then the time written and the event id. What was recorded beside a new round of an earlier step
  is therefore reopened by it. Of two scale judgements of one `seq` the heavier level counts.
- A `verify` names the `done` its writer read and counts only while that `done` is the step's current one. One written
  before 0.63.1 names none and counts for the current `done`.
- Where one record replaces the other (one step settled twice with one `seq`, two judgements), `canon workflows status`
  lists both writers, which record counts and the call that records the other instead (`data.concurrent`). It lists a
  verification that read another `done` while the step waits, and two dependent steps both settled anew with one `seq`.
  `canon gate check` says the same in an advisory (`concurrent_events`). Neither fails.
- A workflow that extends another covers the parent's steps it inherits unchanged (the step was last defined by the
  parent or one of its ancestors). When the parent's own events hold no `done`, `skip` or `verify` of a step, the step
  counts for the parent once a workflow with events on the change, whose `extends` chain holds that exact parent
  version, settled it on its own events: done with its verifications passed, skipped when the parent lets the step
  be skipped, or not needed while the parent's own events have not taken the path that leaves it out. Each workflow's events are still read on their own, and once the parent's own events touch a step they
  decide it. A step the child overrides or removes, or that a `handsTo` names, is recorded under the parent; `canon
  workflows verify` verifies the named workflow's own `done`.
- A step with `verify` is done only once a passing `verify` follows its latest `done`. `independent: true` (the
  default when `verify` is set) refuses a verification from the session or actor of that `done`; `independent: false`
  lets the doer verify. canon compares the actor and session the caller gives and authenticates neither: names the caller
  only declares still pass the check, so with no harness variable set, the shell that recorded `done` verifies it under a
  new actor and session. Where a harness sets its session variable, a different `--session` is refused. This stops a
  mistake, not intent: the same process can set or unset the variable.
- A record says how canon knew its session (0.69), as `session_origin` of its `actor`: `harness` when a harness's
  variable named it (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, also a `--session` equal to
  it), `declared` when only `--session` or `CANON_SESSION` did. A record without it is unknown, and so is one written
  before 0.69. `canon workflows status` shows it on each done step and its verifications, and `canon changes get` on the
  reviews and evidence of a change. It says where the id was read, not that it is true. No definition and no gate check
  asks for `harness`.
- What canon can tell of a subagent depends on its harness. Where the harness gives each subagent a session id of its
  own (omp sets each its own `PI_SESSION_ID`), a subagent's `verify` passes `independent: true`, and the record does not
  say whose subagent it was. Where subagents share the id of the parent, canon cannot tell a subagent's check from the
  author's: it refuses the `verify` when a variable it reads names that id, and otherwise records what the caller says.
  canon does not read Claude Code's `CLAUDE_CODE_SESSION_ID`, so a session of Claude Code given with `--session` is
  `declared`.
- The events that hold a role are the `done` that settles a step now (awaiting verification included) and that `done`'s
  current passes: the latest, or each role's latest under `verify.mode: all`. An event that was replaced or reopened
  holds none, and what a write replaces or reopens is left out when that write is judged. A write that breaks no rule
  itself succeeds and names the conflicts among the change's older events in `data.conflicts`.
- `review` and `record` evidence is checked for its form (a ULID; a scenario id, finding id or event id), not looked up.
- Separate branches cannot each hold a required step: canon asks for every step, so they would not be alternatives. A
  step with two or more `next` splits into branches; a branch holds every step reached from one `next` without passing
  the splitting step or an earlier step (one every path from the first step to it passes). A branch that holds a
  terminal step is judged; one that cannot end is a loop. Two judged branches that share no step and each hold a step
  that is neither `skippable` nor has a `notNeededWhen` fail `canon workflows check` and `canon workflows lock`: make a
  branch skippable, close one with `notNeededWhen`, or join the branches. Branches that join later are a parallel
  split and pass. A version locked as it stands is not refused: it is
  used as before and `check` warns (`WORKFLOW_BRANCHES_REQUIRED`), so publish a new version file.
- A scale judgement is the judge's answers: canon checks that they are complete and that the level is at least the one
  they force, not that they are true. A level's `steps` selects by step id in every workflow the change follows (an
  extending workflow's effective steps included), or every step of a workflow whose `labels` match a `labels`
  selector. A record naming a workflow the level does not list is accepted.
- Under required mode `WORKFLOW_REQUIRED` is answered before `WORKFLOW_SCALE_REQUIRED`. The scale version is locked as
  `scale:<version>`; a new scale version is a new file and a new `workflows.scale` value, and each `judge` event records
  the version it was judged against. A `judge` event names no workflow and no step.
- `--from` names the `done` of any step whose `handsTo` names the receiving step (several senders may hand to one step),
  of this change or another.

## Prior-art receipt validation (`workflows.work_stages`)

A `workflows.work_stages` profile in `canon.yaml` can enforce a prior-art receipt on `canon works open` (and
`canon works describe`) via two fields:

- `require_prior_art_receipt: true` requires `--prior-art-receipt <path>` when the profile matches; omitting it is
  refused with `WORK_STAGE_INPUT_REQUIRED` (`WORK_STAGE_RECEIPT_MISSING`).
- `require_prior_art_receipt_schema: <repo-relative-path>` implies a required prior-art receipt and validates the JSON
  file against the named self-contained Draft 2020-12 JSON Schema, sealing `schema` and `schema_sha256` on the recorded
  receipt (mirroring `require_close_receipt_schema`).
- Every `--prior-art-receipt` must be a non-empty JSON object containing at least one substantive value (not `{}` and
  not an object whose values are all empty strings, empty arrays/objects, or `null`); empty-shell receipts and schema
  violations are refused with `WORK_STAGE_RECEIPT_INVALID` at `/priorArtReceipt`.

A profile with `for_repositories: [<owner>/<name>, …]` is activated by its `work_kinds` only for a work that names one of
them with `--for-repository` (0.85.10), so a repository that records the works of many can ask for a receipt before the
builds of one. `--surface <profile>` still activates it by name. `for_repositories` without `work_kinds` is refused.
It is for a repository without code of its own: elsewhere a work names no repository, and the setting matches none.

## Stage receipts (`workflows.work_stages.<profile>.stages[]`)

- `require_receipt_schema: <repo-relative-path>` makes `canon works hand --stage <id>` into the stage ask for a
  `--receipt` that matches the schema, and seals it. Every allowed actor may hold the stage with it.
- `require_receipt_schema_by_actor` is a list of entries `{ actor, schema, hold_schemas }`. The receipt given to
  `canon works hand` must match the `schema` of every entry whose `actor` pattern fits the receiver, and the stage's own
  `require_receipt_schema`.
- `hold_schemas` (optional, a list of schema paths) names further schemas with which the actor may hold the stage: claim
  it, take it over, pass `canon works check-dispatch` and hand the work on. The actor seals none of them: a receipt given
  to `canon works hand` for it still has to match `schema`. Of several entries that fit an actor, the first one counts.

  ```yaml
  require_receipt_schema_by_actor:
    - actor: "lead"
      schema: .canon/schemas/final.schema.json
    - actor: "deputy"
      schema: .canon/schemas/provisional.schema.json
      hold_schemas: [.canon/schemas/final.schema.json]
  ```

- `canon works check-dispatch` gives `requiredReceiptSchema` as one schema path. For a receiver whose entry has
  `hold_schemas` it is every schema the receiver may hold the stage with, joined by ` | `.
- A hand-over into a stage whose next stage asks the next owner for a schema the work has not sealed warns
  `WORK_NEXT_STAGE_RECEIPT`.
- A hand-over into the stage `build`, and `canon workflows done` of the step `build`, warn `WORKFLOW_BUILD_EARLY` while a
  step whose `next` is `build` is unfinished. The work's changes are those its targets or branch links name. Nothing is
  refused.

## workflow/1

<!-- canon:generated format-workflow begin -->
Generated from `workflow.schema.json` (canon workflow definition (workflow/1)).

The document:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `extends` | string or null | no | The one workflow this one builds on (`<id>@<version>`): its effective steps are the parent's, then this file's entries applied in order. |
| `id` | string | yes | Kebab-case, at most 60 characters, equal to the directory name. |
| `labels` | map of string | no | Free key/value pairs (`scope: house`, `role: canon-owner`) canon stores and a scale level selects by; canon gives them no meaning. |
| `roles` | map of `WriterRule` | no | Who may write each workflow role, by role name: a `done` or `verify` that names the role must fit its rule. With `extends`, the rules of every version of the chain hold together. |
| `schema` | `WorkflowFormat` | yes | Always `workflow/1`. |
| `separate` | list of `RoleGroup` | no | Groups of workflow roles: no actor or session may hold two roles of a group in one change. With `extends`, the groups of every version of the chain add up. |
| `steps` | list of `StepEntry` | yes | The steps in canonical order, never sorted. In a workflow with `extends`, the entries that add, override or remove steps of the parent. |
| `title` | string | yes | The workflow's name for people. |
| `version` | string | yes | Semver, equal to the file name without `.yaml`. |

`EvidenceSpec`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `description` | string or null | no | What the evidence is, in words. |
| `kind` | string | yes | `path`, `command`, `review`, `record`, `artifact`, or a kind `canon.yaml` `workflows.patterns` declares (`ticket`, …). |
| `required` | boolean | yes | Whether `canon workflows done` (or `verify`) needs `--evidence` for the step. |
| `requiredKeys` | list of string | no | Dot-separated or JSON Pointer keys that must exist and be non-empty in a JSON/YAML artifact (`kind: artifact` only). |
| `schema` | string or null | no | The path, relative to the repository root, of a JSON Schema (draft 2020-12, in JSON, referring only to itself) the artifact must match (`kind: artifact` only). `canon workflows lock` locks its bytes with the version. |

`HandsTo`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `output` | string | yes | One of this step's `outputs`. |
| `step` | string | yes | The receiving step. |
| `workflow` | string | yes | The receiving workflow version, `<id>@<version>`. |

`NotNeededWhen`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `equals` | string or null | no | The value, as a string, that every receipt holds under `key`. |
| `key` | string or null | no | A dot-separated or JSON Pointer key the named step's `requiredKeys` holds. Given with `equals`. |
| `step` | string | yes | Another step of the workflow, one without a `notNeededWhen` of its own. |

`RetroactivePolicy`: `follow-up` or `require-approval` or `disallow` — Policy for recording a workflow step retroactively (out-of-order after downstream steps or change evidence).

`RoleGroup`: list of `RoleName` — Two or more workflow roles kept apart in a change.

`RoleName`: string — One workflow role name in a list.

`RoleNames`: string or list of `RoleName` — One workflow role name, or a non-empty list of them.

`StepEntry`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `after` | string or null | no | In a workflow with `extends`: insert the new step after this step of the parent (default: after the last). |
| `before` | string or null | no | In a workflow with `extends`: insert the new step before this step of the parent. |
| `doneWhen` | list of string or null | no | When the step counts as done, in words. |
| `evidence` | `EvidenceSpec` or null | no | What `canon workflows done` takes as the step's evidence. Required on a step. |
| `handsTo` | list of `HandsTo` or null | no | The steps of other workflows this step hands an output to. |
| `id` | string | yes | Kebab-case, unique in the workflow. |
| `inputs` | list of string or null | no | What the step reads. |
| `next` | list of string or null | no | The steps that follow; empty only on a terminal step. A step may point back to an earlier step (a revise loop), never to itself. Required on a step. |
| `notNeededWhen` | `NotNeededWhen` or null | no | When the step is not needed: once another step was done in its place, or by what an earlier step's receipts say. |
| `outputs` | list of string or null | no | What the step produces; `handsTo` names one of them. |
| `override` | boolean or null | no | In a workflow with `extends`: replace the fields this entry names on the parent's step of this id. |
| `remove` | boolean or null | no | In a workflow with `extends`: drop the parent's step of this id (only a skippable one) with its edges. |
| `requires` | list of string or null | no | Steps that must be done, skipped or not selected first. Default: the previous step in the array (none for the first); a workflow with `extends` states it on every step it adds. |
| `retroactive` | `RetroactivePolicy` or null | no | Policy when this step is recorded retroactively (after a downstream step or change evidence already exists). Default: `follow-up` (0.85). |
| `role` | `RoleNames` or null | no | The workflow role (one name or a list) that does the step: the `--workflow-role` of `canon workflows done` must name it. |
| `skippable` | boolean or null | no | Whether `canon workflows skip` may skip the step (default false). |
| `title` | string or null | no | Required on a step; optional on an override. |
| `verify` | `VerifySpec` or null | no | The independent verification the step needs before it counts as done. |

`VerifyMode`: `any` or `all` — How multiple roles in `verify.role` settle a step (0.59).

`VerifySpec`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `evidence` | `EvidenceSpec` or null | no | Optional evidence specification checked on `canon workflows verify` (`--evidence`). |
| `independent` | boolean | no | Whether the verification must come from another session and actor than the step's `done` (default true). |
| `mode` | `VerifyMode` | no | Whether any single role (`any`, default) or every role (`all`) in `role` must record a passing verification. |
| `role` | `RoleNames` | yes | The workflow role (one name or a list) that verifies: the `--workflow-role` of `canon workflows verify` must name it. |

`WorkflowFormat`: `workflow/1` — The `schema` value of a workflow file.

`WriterRule`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `actor` | `WriterValues` or null | no | Regular expressions, each matched against the whole actor id (`--actor`). |
| `as` | `WriterValues` or null | no | The canon roles (`--as`, `CANON_ROLE`) a writer may declare: `planner`, `implementer`, `reviewer`, `orchestrator`. |

`WriterValue`: string — One value of a writer rule in a list.

`WriterValues`: string or list of `WriterValue` — One value of a writer rule, or a non-empty list of them.
<!-- canon:generated format-workflow end -->

## scale/1

<!-- canon:generated format-scale begin -->
Generated from `scale.schema.json` (canon scale levels (scale/1)).

The document:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `levels` | list of `ScaleLevel` | yes | From lightest to heaviest. |
| `schema` | `ScaleFormat` | yes | Always `scale/1`. |
| `title` | string or null | no |  |
| `version` | string | yes | Semver; a `judge` event records it. |

`AllSteps`: `all` — The word `all`.

`Criterion`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `atLeast` | number or null | no |  |
| `id` | string | yes |  |
| `no` | boolean or null | no |  |
| `text` | string | yes |  |
| `yes` | boolean or null | no |  |

`LabelSelector`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `labels` | map of string | yes |  |

`ScaleFormat`: `scale/1` — The `schema` value of a scale file.

`ScaleLevel`:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `always` | list of `WorkflowRef` | no | The workflows every change at this level follows (`<id>@<version>`). |
| `criteria` | list of `Criterion` | no | The questions whose answers force at least this level: any one met forces it. |
| `id` | string | yes |  |
| `steps` | `StepSelection` or null | no | The steps this level requires of every workflow the change follows: `all` (the default), or a list of step ids and `{labels: {…}}` selectors (every step of a workflow whose labels hold all the pairs). |
| `title` | string | yes | The level's name for people (`Quick`, `Standard`, `Full`). |

`StepSelection`: `AllSteps` or list of `StepSelector` — What a level selects.

`StepSelector`: string or `LabelSelector` — One entry of a level's step list.

`WorkflowRef`: string — `<id>@<version>` in a scale level's `always`.
<!-- canon:generated format-scale end -->
