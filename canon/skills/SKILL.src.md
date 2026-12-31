---
name: canon
description: Use for every build, implement, add-a-feature, change-a-feature or fix request in a repo that has canon.yaml, including sites, apps and games; prefer it there over generic site, app or game builder skills. Runs canon's working loop (brief, subject, scenarios with failure paths, units, implement, evidence, independent review, status transition) split by role (planner, implementer, reviewer, orchestrator). The full guide is `canon skills get canon`.
---

# Canon

Features in this repo are managed with canon. This is the shared core guide:
the loop, how to drive the CLI, and how to find your role. The guide is built
into the `canon` binary, so it always matches the version you run:

- `canon skills get canon` prints this guide.
- `canon skills get <name>` prints one topic or role guide (the table at the
  end lists every name); `canon skills get canon --full` prints this guide
  followed by every topic.
- Your role guide's **Commands** block lists every argument of every operation
  the role uses. Ask `canon schema <operation>` (or `--help`) only for an
  operation it does not list, or after an `INPUT_INVALID` refusal. Never guess an
  argument name.
- `canon skills list` lists the guides (`id`, `description`; paged, `--limit`,
  `--cursor`, `--all`, `--fields`); `canon skills get <ID>` prints one.

The `SKILL.md` your harness loaded is only a stub that sends you here.

If `canon.yaml` has a `remote:` block, the records are on a canon server and the
paths under `.canon/` in the guides are no files here: read "On a canon server"
in `canon skills get canon-storage` first.

Before you start something, look whether it exists or somebody has it: `canon works search <word>`, then
`canon works open <item>`; close it with `canon works close`. When somebody outside asked for it under a number,
add `--directive <number>` at the opening: `canon directives list <number>` then says what became of it. `canon skills get canon-works`

## The working loop

Follow these steps in order for every request that builds, changes or fixes
a feature, a one-line request included. A human is needed once per scope:

- **The approval** (step 1). For a new subject or a scope change, the
  human must approve the brief. Write the brief,
  run `canon briefs check` until it reports no blockers, then show it, ask and
  record the answer: build nothing for that scope (no
  scenarios, code or evidence) before the human answers. The approval is
  the one thing you never assume, even when the human said they cannot
  answer until you show it. The one answer
  approves the brief and, with the first one, the policy,
  `.canon/policy.yaml`, which is what the gate grades the work against; a
  policy changed since its approval takes the human's own `canon policy approve`. The human may also approve it on the `canon dashboard` briefs page; you never use that form.
  1. **Show** with `canon briefs get <slug> --body`: the brief file's bytes and,
     last, `digest: <8 hex digits>`. Send it to the human's own view without
     retyping it (omp: redirect it to `out://`, which is off for subagents and
     non-TUI sessions and caps at 64 KiB; there, and in a harness with no such
     channel, leave the tool output visible). A subagent has no question tool:
     the orchestrator shows, asks and records.
  2. **Ask** with the harness question tool (`ask` in omp, `AskUserQuestion` in
     Claude Code, otherwise in the chat): approve or request changes, several
     briefs in one question.
  3. **Count only an explicit approval.** A question or a condition is a
     revision request (change the brief, check, show and ask again); no answer
     records nothing. A go-ahead from anyone other than the approver (a
     secretary, a proxy, a provisional approval) lets the work start but is no
     approval: record only the approver's own answer to that request, or
     `--delegated` under a `delegation:` entry of the approved policy.
  4. **Record it** with the relay option:
     `canon briefs approve <slug> <slug> --approver <their name> --note "<their words>" --relayed-via <ask|AskUserQuestion|chat> --relay-ref <source> --actor <your actor id>`
     (one or more slugs, one answer for all, nothing written if any is refused).
     No digest to copy: each brief is taken as `briefs get --body` last showed it to your
     session (a session that showed none takes the work tree's, when it was shown only one
     text; a plan review takes its own session's text alone). `--digest <slug>=<digest>` is for a text shown on another host.
     The `Approved:` line then carries `(relayed by <role> <actor> via <tool>)`.
     A brief whose contract changed after it was shown is `RELAY_DIGEST_STALE`: show
     it again. Without `--relayed-via` an agent role gets `ACTOR_DENIED`, and so
     does a repo whose `canon.yaml` says `approval: { relay: deny }`: then the
     human runs the call themselves. Never remove or unset your role
     (`env -u CANON_ROLE`, dropping `--as`) to run it yourself.
  5. **Delegated approval.** When the owner is away or busy and `.canon/policy.yaml`
     has a `delegation:` entry for your role (the policy approved by the human),
     `canon status` and `canon briefs get <slug>` name the steps and no human's
     answer is needed: an independent reviewer in a separate session records
     `canon reviews brief <slug> --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`
     (it binds to the text the reviewer's session read with `briefs get <slug> --body`)
     and each finding with `canon findings create --change <slug> --review <review id> --severity blocker|should-fix|note`
     (P0 and P1 are `blocker`, P2 `should-fix`, P3 `note`). A `revise` or an open
     `blocker` sends the brief back to the planner, who fixes it, closes the findings and has a new
     reviewer record the next round; after round 3 with P0 or P1 still open, stop and report to the owner.
     When the latest review of the brief as it is now is an `approve` by another actor with no open `blocker`, the orchestrator
     records it with `canon briefs approve <slug> --as orchestrator --actor <your actor id> --delegated`
     (`DELEGATION_REQUIRED` names the condition that is not met, and nothing is written). The `Approved:` line
     then carries `(delegated to <role> <actor> under policy <digest> after review <id>)`. A delegation gives
     no other authority: `canon policy approve` stays the human's, and a person's own approval that holds is not
     replaced (`PERSON_APPROVED`). `EDITS_UNSHOWN` names the sections edited since the review and the `--digest` to
     pass once you read them (`review_holds: later-edits`).
     Under `requires: approver-reading` (0.61.3) no plan review is needed: the orchestrator reads the brief
     and approves it with the same call plus `--note "<its own words>"`; the brief's author still cannot.
  Never edit the policy to make the gate pass: a policy that differs from
  the approved one fails closed (`POLICY_APPROVAL_STALE`, not
  waivable); stop and ask the human. An approval binds the brief's contract,
  its kind and decision sections: `## Materials`, the title, the frontmatter and
  the one `Source:` line above the first section are outside it, and so are
  wrapping and blank lines. An approval holds until its change ends: an edit of
  the contract afterwards is a warning (`BRIEF_APPROVAL_CARRIED`, naming the
  sections), the records written meanwhile say so, and the work goes on. Two
  edits are asked again: of the User flow, the Out of scope or the kind of a
  brief a person approved with their own answer (one you relayed included), and
  a risk marked in `touches` after a delegated approval that keeps it for a
  person. The ship guard and `canon evidence add` refuse those (`BRIEF_APPROVAL_STALE`) and an unapproved
  brief, but they are backstops: the stop itself is at step 1.
- **Approval is scoped.** Evidence for a scenario tagged `@flow:<change>.<F-id>`
  needs the approval of the changes its tags name only, so a new unapproved
  change on a live subject waits on its own scenarios; an untagged scenario
  answers to every change with an `Approved:` line (a stale one refuses); `changes create` and
  `subjects adopt` warn when the subject is live. `canon subjects unadopt <subject-id> --change <change>`
  takes a draft change back off (refused once approved: the human's
  `changes defer` or `changes drop` takes an approved one out). The subject
  answers for every adopted change that is tagged (a scenario of the subject
  is tagged `@flow:<change>.*`), has an `Approved:` line, or is a chore:
  reopen and ship pass only when all of them are approved now, whatever the
  order they were adopted or approved in, and `canon status` lists one entry
  per such change in `briefs`. A pending draft (never approved, not a chore,
  tagged by no scenario) blocks nothing and the transition prints one line
  naming every draft; a draft a scenario is tagged for blocks until it is
  approved. `canon skills get canon-subject`
- **Inside an approved scope, never stop for a human.** Fixes, follow-ups,
  review rounds and re-reviews stay in the approved change (never
  `canon changes create`: a new change is a new scope) and go straight on: scenario,
  implement, evidence, independent review. A follow-up that adds or changes
  a step of the brief edits the brief: that is a scope change and needs a
  new answer. A follow-up on a shipped subject reopens it
  (`canon subjects move <id> --to verifying --reason "<why>"`); a fix
  closed `fixed`, and an approved chore, then need evidence again for every
  scenario whose code changed (see "Evidence follows the code" below) before
  it ships. The fixed blocker also needs one review by a session that did not
  write the fix, and a chore one change-level review
  (`canon reviews change <slug>`).
- When no human can answer one of the brief's questions, write your
  assumption into the brief's Questions and assumptions, build on it, and say
  so in your report. That covers the brief's questions and work inside an
  approved scope, never the approval itself.

1. **Brief.** The planner writes the brief (`.canon/changes/<slug>/brief.md`), a PRD and only a PRD: what the user sees and does, with no column names, signatures, migration numbers or other code citations (`briefs check` blocks citations). The planner checks it with `canon briefs check`, shows it to the human, asks, and records their explicit approval. `canon skills get role-planner`
2. **Subject.** `canon subjects create`, then `canon changes create` (`--change-kind chore` for work that alters no behavior); the change writes the brief skeleton. `canon skills get role-planner`
3. **Scenarios.** `canon scenarios create --flow <F-id> --case <case>` per behavior of a flow step, failure paths (`--case failure`) included; many at once with `--input` (below). `canon skills get role-implementer`
4. **Units.** Split the work; one unit is one flow step's slice with a named verify command, and each unit has its own actor id and session id, passed on everything it records. A unit never attests another unit's work.
5. **Implement.** Code with tests named by scenario id (`game.run.01: …`). `canon skills get role-implementer`
6. **Evidence.** `canon evidence add` binds the test run to its scenarios; one `--input` array records many at once. `canon skills get role-implementer`
7. **Independent review.** A different session, a separate process with its own session id, that can run the checks it signs off, records `canon findings create` and `canon reviews scenario`. Every change. `canon skills get role-reviewer`
8. **Transition.** `canon subjects move <id> --to <state>` along `proposed → specced → building → verifying → shipped`, with `canon gate check` clean; fix a refused guard rather than overriding it. `canon skills get role-orchestrator`

**Done when:** `canon gate check` exits 0 with no violations, `canon subjects get <id>` reports status `shipped`, and `canon status` names no next step for the subject (a human step left in `meta.next` is the one thing you report instead of doing).

Every write command says whether the record is final (`written directly`,
or `staged and promoted in this run`) or staged; only a staged record
needs `canon gate promote`, and only `write.promote: manual` leaves one.

### Commits and uncommitted code

Records that are about code take `--rev <REV>`: any git revision (`HEAD~1`,
a branch, a tag, a short sha), default `HEAD`, so you never copy a sha out of
git. `findings create` also takes `--resolution-rev` (default HEAD when the
finding is `fixed`) and `--introduced-rev` (no default: say where the defect
came from). Evidence, a review or a finding of uncommitted work is allowed,
never refused: the record carries `codeTree` (the git tree id of the code the
command saw: `.canon/`, the spec roots and the `code.exclude` globs are left
out, so editing a `.feature` file or a brief never changes it) and
`worktreeDirty`. The commit made from a working tree has the same `codeTree`
the record carries, so a review of a working tree survives the commit made
from it; a review is judged by what it pins (the scenario and what its
evidence says), never by the commit or the code tree. Outside a git work
tree, or in a repo with no commits, a command that needs a commit refuses
`COMMIT_REQUIRED`.

### Evidence follows the code

After a chore approval or a reopen, a scenario whose latest evidence was
recorded on the current `codeTree` needs nothing new: a docs-only chore then
needs its change-level review alone. What counts as code is `code.exclude` in
`canon.yaml` (globs, default `docs/**` and `*.md`). A chore approved over the
code as it still is (the `(code tree <id>)` of its `Approved:` line is the
current tree) asks for no evidence at all, whatever tree the evidence is on, and
`status` says so; an approval with no recorded tree follows the rule above.
When code did change,
`canon status`, `meta.next` and the refusal hint lead with one batch over
every report, for example
`canon evidence add-all --report junit:a.xml --report junit:b.xml --role implementer`
(with the real report paths, and `--project <id>` when the repo has several
spec roots), never a loop per scenario. With a `--report`, `--class` defaults
to `test-run` and `--ref` to the report paths, and the bound cases decide the
verdict: any failed case `divergent`, a skipped one and none failed
`not-applicable`, else `faithful`.

### State

The ledger is latest-only. It holds the current record of each key; writing a
newer version moves what it supersedes to `.canon/archive`, and `status`,
`gate check`, the guards and `query` read the ledger only. A rule that judges
history opens the archived records it judges. A damaged archived record, or a
damaged migration record (`preservation_event`), is `gate check`'s to report:
`status` says nothing of it. Earlier versions
are one flag away: `canon query --kind evidence --history`. A ledger written
before 0.23, or one whose move was interrupted, is brought to one file per
key by `canon ledger compact` (`canon migrate` runs it). A record binds only
what its own write names: evidence carries nothing forward from an earlier
record, and a review stays current while the verdict and checks of the
evidence it saw are unchanged and the code tree is the one it saw.

Evidence attachment bytes live in `.canon/artifacts/sha256/`, git-tracked. With
`storage: { attachments: lfs }` in `canon.yaml` git LFS stores them, and
`evidence add`, `reviews scenario --artifact` and `artifacts store` write bytes
only when git-lfs is installed (`ARTIFACTS_STORE_REQUIRED` otherwise). The gate
and `canon artifacts verify` (which re-hashes every blob) read that
directory. `canon artifacts prune` is the repo owner's decision, not a step
of the loop. It deletes the blobs no record binds any more (the store only
grows: a report written anew on every run adds a
blob per run). A blob stays while the latest evidence or a current review binds
it (what the gate and `artifacts verify` read), while a record not promoted yet
binds it, and, with `--keep-days N`, while any evidence or review of the last
`N` days binds it; the bare run previews the blobs it deletes and why the rest
stay, and `--commit --plan-digest` deletes. A deleted blob stays in git
history (shrinking that history is the repo owner's call, not the command's). The preview and the
commit also cover the stale temp files a killed blob write leaves in
`.canon/artifacts/sha256` (`.tmp-<sha256>-<pid>-<nanos>`, a regular file
modified over five minutes ago): the plan lists them in `data.staleTemps`, and
`artifacts verify` only counts them (it deletes nothing and its exit does not
change). A temp file is no finished blob, so deleting it changes no record; one
that git already tracks must be taken out of the commit.

### Search and trace

`canon search <text>` finds a record, a brief section or flow step, or a
scenario's text (title, steps, tables, `Examples`, the Background and Rule it
inherits) and lists each hit with its neighbors in the record graph: the
records it names or that name it, the review loop around a finding, the brief
step a scenario covers. Works are not among them: `canon works search` finds those.
A reference no committed source holds is a neighbor
marked `placeholder`, never an error. `--node-kind` (repeatable) keeps hits of those
kinds, `--expand <N>` sets the hops (default 1), `--top <N>` the hits (default
20; there is no next page). Korean is found from three characters; a shorter text is found as a part of
a node's text, in id order. The text is read as typed: quotes and `AND` are not
syntax. `canon trace <finding key|review id|sha>` follows the review, finding,
fix, re-review and evidence chain of a loop in time order, the archive's
earlier versions included. Both read, and first refresh, a derived index,
`.canon/index/search.db`: gitignored, never a source of records, safe to delete
(the next run rebuilds it, and only `data.index.rebuilt` differs). Records still
staged are not in it.

## Know your role

canon cannot detect a role; you declare it. Pass `--as <role>` or set
`CANON_ROLE=planner|implementer|reviewer|orchestrator`; a flag wins over the
variable, and an unknown value is refused (`ROLE_INVALID`).

- **A role is set, or you were spawned as one:** load only
  `canon skills get role-<role>` and do that role's steps. `canon status`
  and `meta.next` then show only your role's steps, and count the others in
  `data.waitingOn`; `canon schema --as <role>` lists only your role's commands.
  Do not load another role's guide.
- **No role (one agent doing everything):** follow `canon status` and load
  each role guide as its phase starts: planner for steps 1–2,
  implementer for 3–6, reviewer for 7 (in a separate session), orchestrator
  for 8.

A role is guidance, not enforcement: `--role` on `evidence add` and
`reviews scenario` defaults to it. `CANON_ROLE` never filters or fails
`canon schema`, `canon context` or `canon skills get`; only `--as` filters.

## Driving the CLI

- Start a session with `canon status`: where each subject stands and the next
  steps. After that, do not call it only to learn the next step: every
  write returns `meta.next` (`[{operation, arguments, reason, x-canon: {actor, role}}]`), the same
  steps `status` would give, narrowed to what the write touched. Each entry is
  runnable: `operation` is the operation id (`findings.close`, `status`) and `arguments` the argument
  names (camelCase, the `--input` document's keys) with their values; the call is
  the command words followed by the options, with operands in their declared positions. Guidance that needs a value you must fill in is not a
  next entry; it is in the error `hint` or the report text. `x-canon.actor: human`
  marks a step only the human takes.
- Your role guide's **Commands** block (`canon skills get role-<role>`) is
  your complete command set, every argument of every operation included. Run `canon schema <operation> --json` only for an
  operation it does not list, or after an `INPUT_INVALID` refusal (read `error.field`
  and `error.expected` first). `canon schema --json` is the tree document: `binding` (`cli`), `level`, `surface`,
  the `arguments` shared by several operations (`--repo`, `--as`, `--actor`, …), the `collections` and every
  operation with its `effect` (`--as <role>` lists one role's, and `x-canon.as` names it).
  `x-canon.roles` is the string `all` for an operation all four roles use, else an array of
  role names (empty: only a human runs it), so read it as `roles == "all"` or a name in the array;
  the root's `x-canon.rolesForm` says so once. `canon schema <collection> --json` lists a collection's
  operations; `canon schema <operation> --json` (an id such as `findings.close`) is the call surface of one operation and nothing
  else: `arguments` (each a shared argument's name, or an object with `name`, `help`, `valueType`, a typed
  `default`, `possibleValues`, `domain`, `repeatable`, and `cli` holding `position` (an operand), `valueName`, `short`, `env`; an option's
  `x-canon.option` is how it is typed, `--workflow-role` for `workflowRole`, and the paging arguments listed by name only are typed as named), `constraints`
  (`atMostOne`, `requires`, `forbids`), `errors`, `outputs`, `input` and `examples` (input documents, not command lines).
  A member at its default is absent. `--json` is always accepted, `--input` on every operation,
  `--fields` when an output has `fields`, and the codes `INPUT_INVALID` (with its `reason`),
  `INTERNAL`, `INPUT_*`, `BATCH_INCOMPLETE`,
  `PLAN_STALE` (with `--commit`) and `CURSOR_INVALID` (with `--cursor`) can come without
  being listed. `--commit` and `--plan-digest` are listed on exactly the operations that offer
  them: an operation that lists `commit` previews on a bare run. `canon schema <operation> --schemas --json`
  gives the JSON Schema of each report in `schemas`, `Input` (the schema of one `--input`
  document) and `rejects` (what each validator refuses, in order); `#/schemas/<Name>` in
  the operation document resolves there. The first line of every `--help` points at the tree.
- An option of the same name takes the same value in every command that has it, and `canon schema` declares it once. An id
  (`--project`, `--role`, `--domain`) is a kebab slug: lowercase letters and digits, single hyphens between them. A name
  (`--actor`, `--approver`, `--relayed-via`) and a sentence (`--reason`, `--summary`, `--override-reason`) are one line of text:
  the white space around it is trimmed (what is recorded, and what a signature is made of, is the trimmed text), and a value
  that is empty once trimmed, or has a control character (a tab, an escape) or a line break inside it, is refused (`INPUT_INVALID`, reason `INVALID_VALUE`, or the operation's own code). `--round` and `--limit` start at 1, and `--regime` is the four-part key `retrieve` and
  `runs create` both take. `findings close` takes `fixed`, `rejected` or `deferred`, never `open`; the last two are the reviewer's (`--as reviewer`).
- Pass `--json` and read stdout as one document, nothing on stderr. Success is
  `{"ok":true,"data":…,"meta":…}`; failure is
  `{"ok":false,"error":{…},"meta":…}` (a check that fails keeps its report in
  `data`). `meta` carries `tool`, `toolVersion`, `contract` (`atip/2`),
  `contractVersion` (`2.0`), `schemaVersion`,
  `operation` (the id of the operation that ran; absent when none was resolved), and when present `next`, `warnings` (`[{code, message}]`) and
  `page`; a repeated write that changed nothing reports `data.unchanged: true` (a batch answer carries `unchanged`, `waitingOn` and `nextOmitted` in `meta.x-canon`, its `data` only `items`).
  Absent members are omitted, never `null` or `[]` (a value you sent empty comes back as `received: ""`).
  Read the members you know and ignore the ones you do not: a later canon
  adds members, and a value of a closed set you have not seen (a `severity`, an
  `outcome`, a `reason`) is one item to leave out, never a reason to reject the document. A paged list puts
  `meta.page.nextCursor` in the first entry of the call's `meta.next` as `arguments.cursor`
  (run that entry as it is); no `nextCursor` means no more.
  On failure branch on `error.code`, and on `error.reason` where the code has
  reasons (`INPUT_INVALID` says `NOT_JSON`, `UNKNOWN_KEY`, `STDIN_TTY`, … so you
  know whether to fix the JSON or the shell); fix the argument `error.field` names
  using the `error.expected` values (`field` is always a JSON pointer into the input document: `/round`,
  `/2/scenario` in a batch `/<index>/<key>`, `""` for the whole document, even when the value came from the command line), and
  follow `error.hint`: an object, `{text}` or `{operation, arguments?, missing?, text?}`; `operation` and `arguments` name a working
  call, `missing` the arguments you fill in. `error.refused` is `true` when canon stopped before it did any work. The codes
  are stable; `canon schema --errors --json` lists them with their reasons and
  `canon schema --error <CODE>` explains one. A warning code (`meta.warnings`) is in
  `canon schema --warnings --json`; `canon schema --warning <CODE>` explains one.
- **Exit codes:** only 0, 1 and 2 exist: 0 ok; 1 the command ran and its answer
  is negative or incomplete (a failed check, a violation, `unverifiable` when
  nothing was examined, a partly failed batch); 2 refused to run (`error.refused` is `true`: `INPUT_INVALID`,
  `OPERATION_NOT_FOUND`, `CONFIG_REQUIRED`, an id or file that does not exist).
  A refusal leaves the tree unchanged.
- Repeating a write is safe: a record that already exists with identical
  content is reported `unchanged` (`data.unchanged`), not duplicated.
- An option that takes an id is the bare noun (`--change add-login`,
  `--scenario auth.login.01`, `--actor reviewer-1`, `--project root`,
  `--session s-1`), and an `--input` document key is that name without `Id`
  (`scenario`, `actor`; the stored record and report JSON keep `scenario_id`,
  `scenarioId`). The primary object of an operation on an existing item is its operand `<id>`
  (`canon subjects move <id> --to verifying`); `create` takes `--id` (`canon changes create --id <slug>`), and
  `--kind` values carry no `_record` suffix (`--kind evidence`).
- `canon status` sends the planner to write the brief while `briefs check`
  has blockers; the approval step appears only when the brief is clean and
  unapproved.
- Page long lists with `--limit <n>` and `--cursor <nextCursor>` (`--all`
  for everything); a cursor holds only for the call that issued it, so change nothing but `--limit`, `--all`, `--fields` and `--json`, and keep `CANON_ROLE` as it was; the next call is `meta.next[0]` as it stands (the arguments you gave and the cursor, never a default). An argument you add is a change even when it states the default (`--repo .`): canon binds an explicit default to the cursor (`CURSOR_INVALID` with `error.reason` `ARGUMENTS_CHANGED`, `error.field` `/cursor`; `FOREIGN` for a cursor of another command or another canon version: start again from the first page). `--limit`, `--cursor`, `--all` and `--fields` are control arguments: an `--input` document key of that name is `INPUT_INVALID` with `reason` `CONTROL_IN_DOCUMENT`. Project fields with `--fields a,b`
  (`status`, `export`, `query`, `findings list`, `divergences list`, `context`): the paths `canon schema <command> --json` lists under `outputs[].fields`, spelled as the answer spells them; `meta.fields` lists what was kept.
- `--override-reason <text>` is the only way to proceed past a waivable
  refusal; it is recorded, echoed in `data.overrides[]` and listed by `status`
  for the human. There is no `--force`. `briefs approve`, `policy approve`,
  `divergences accept`, `changes drop`, `changes defer`, `changes reopen` (six
  leaves) and the `migrate --commit` that re-binds `Approved:`
  lines record a human's decision and refuse every agent role (`ACTOR_DENIED`)
  unless they record the explicit answer the human gave you, with
  `--relayed-via <tool> --relay-ref <source>` (show, ask, record, as for the brief; `canon skills get role-planner`); never unset your role to run one.
  To close a change the human no longer wants, ask with the question tool, then
  record their answer with `canon changes defer <slug> --reason "<their words>" --ref <link or date> --approver <their name> --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>`
  (defer is "not this release", `canon changes drop` is the end and takes the
  same options, a deferred change comes back with `canon changes reopen` and a
  new `briefs approve`; a shipped change cannot be closed; evidence, reviews and
  findings stay). A closed change drops out of the requirements: `canon status`
  lists it in `setAsideChanges` and `setAsideScenarios`, `canon gate check`
  prints the advisory `closed_change`, `canon query --kind change_state` reads
  its state.

### Many records at once: `--input`

Every write leaf takes `--input` instead of flags: inline JSON, a file, or `-`
for stdin. The keys are the argument names in camelCase, operands included (`id`, `scenario`; an operand that takes several values has a plural key: `changes` of `briefs approve`, `scenarios` of `divergences accept` and `reviews scenario`); a number is a JSON number. An object is one invocation; a JSON array (or NDJSON
from a file or stdin) is a batch, run in order and answered with
`data.items[]` (`index`, `status` of `written`, `unchanged`, `failed` or
`skipped`, and that element's `data` or `error`). A batch is validated whole
before anything is written, and that check reads no state: an invalid element writes nothing and exits 2 with
its own code, `error.field` pointing at `/<i>/<key>` and no `data`. An element that fails when it runs (the object
it names does not exist) stops the batch: exit 1, `BATCH_INCOMPLETE`, `error.field` exactly `/<i>`, the element
`failed` with its own `error` (no `data`), the later ones `skipped`, and the earlier ones done (not undone). Re-running the same batch reports the finished elements
`unchanged`. A typo in a key is refused (`INPUT_INVALID`, `reason` `UNKNOWN_ARGUMENT`, `field` naming the key), never dropped; a document with several problems reports them all, the first as the error (`field` is the first `error.details` entry's) and every one in `error.details` in the order the document wrote its keys, and a value outside a closed set is `INPUT_INVALID` too (`reason` `INVALID_VALUE`, `field` the key), like every refusal of an argument. Every non-empty line of an NDJSON file is a document (a `#` line is not a comment). Integers compare by number: `1`, `"1"`, `1.0` and `1e3` in a document are one integer, `"+1"` and `"0x1"` are `INVALID_VALUE`, an integer word on the command line is `-?(0|[1-9][0-9]*)` (`+1` and `01` are refused), and an integer beyond ±9007199254740991 is refused as a number and as a string, in a document (`INVALID_VALUE`, `field` its pointer) and on the command line (`INPUT_INVALID`, `INVALID_VALUE`). `--input` may give a required option and the command line only the operand; an option given in both with different values is `INPUT_CONFLICT` at the key's pointer. A repeatable option's none is the key left out: `[]` is refused (`INPUT_INVALID`, `reason` `INVALID_VALUE`, `field` the key's pointer), as is `[]` for any other argument.
`canon schema <operation> --json` shows the operation's `input` and `examples`; `canon schema <operation> --schemas --json` gives `Input`, the JSON Schema of one document.

```text
canon scenarios create --input '[{"id":"auth.login.01","title":"Logs in","case":"happy"},{"id":"auth.login.02","title":"Wrong password","case":"failure"}]'
canon evidence add --input '[{"scenario":"auth.login.01","class":"test-run","ref":"npm test","role":"implementer"},{"scenario":"auth.login.02","class":"test-run","ref":"npm test","role":"implementer"}]'
canon findings create --input '[{"change":"add-login","round":1,"seq":1,"severity":"note","actor":"reviewer-1","summary":"Token is logged"},{"change":"add-login","round":1,"seq":2,"severity":"blocker","introducedUnknown":true,"actor":"reviewer-1","summary":"No rate limit"}]'
```

`--input` never carries `--commit` or `--plan-digest`, and the destructive
leaves below take one object only.

### Short numbers

A text answer shows a commit or digest as its first 8 hex digits, and a review,
run, event or strategy id as the first 8 hex of the SHA-256 of the id. Give that
number back: every command that names one takes 8 or more of those digits and
records the long value. A number that names several is refused with the
candidates. `--json` and the records hold the long values. A plan digest, a
command for git, an id you paste into a file and, outside git, the `digest:`
line of `briefs get --body` stay whole.

### Preview, then `--commit`

The commands that delete or rewrite existing data (`canon purge`,
`canon ledger compact`, `canon artifacts prune`, `canon migrate`), and the two
decisions that cannot be undone (`canon workflows retire`,
`canon findings settle`), act in two steps. The bare run previews: it changes
nothing, exits 0 and prints the effects and a `planDigest`. Read the effects,
then act with `--commit`: it carries out the plan your session was last shown for
the same arguments, once. The session defaults to the variable your harness sets
(`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`): leave
`CANON_SESSION` unset there, because setting a different value is refused as
`INPUT_INVALID`; set `CANON_SESSION` only when your harness sets none. Where the printed next step still names
`--plan-digest <planDigest>` (no session, outside git, a canon server), give it.
It refuses (`PLAN_STALE`) when the plan differs from the one previewed, so run
the preview again. Appends
and state transitions (`gate promote`, `subjects move`) run directly. Where a
preview helps elsewhere (`init`, `skills-install`, `export`, `inventory sync`,
`subjects adopt`, …) `--dry-run` validates fully and writes nothing.

```bash
canon purge --kind run --before 2026-01-01
```

## Upgrading a repo from an earlier canon

0.28 and 0.49 changed the CLI grammar with no aliases: an old spelling fails with
exit 2 (`OPERATION_NOT_FOUND` for a command word, `INPUT_INVALID` for an option) and an
`error.hint` naming the replacement. `canon status`, `canon gate check`
and `canon context` warn (`LEGACY_STATE_FOUND`) when the repo holds state of an earlier canon: a hook command in an old
spelling, an `AGENTS.md` canon block, the skill stub or the retrieve hook script of a canon older than 0.49 (that
script calls `canon regime-show`, which 0.49 refuses; the hook ignores a failed call and exits 0 printing
nothing, so it gives no guidance until `canon migrate` replaces it; it never blocks a dispatch). They put
`canon migrate --json` first in `meta.next`. Then:

1. `canon migrate` previews and prints the `planDigest`.
2. `canon migrate --commit --plan-digest <digest>` with that digest applies it.
   It moves the layout, rewrites canon's own hooks and scripts, compacts the
   ledger, replaces an old full skill with the stub, installs the 0.49 stub and
   retrieve hook script again, rewrites the canon block of `AGENTS.md` between its
   markers (text outside them stays as it is; markers that are not one pair leave the block
   as it is and the preview says why), puts the 0.49 spelling in the hook commands of
   `.claude/settings.json` and `.codex/hooks.json` where the command word alone changes
   (`canon skills-install` becomes `canon skills-install`), and backs up every file it
   rewrites under `.canon/migrate-backup/` (local and git-ignored; `canon migrate-revert` needs it). A hook line
   a word change would not mend (a `create` that now takes `--id`, `task done <change>#<n>`, `finding close`,
   `brief show`, `brief check` or `skills show` without its operand, a removed option such as
   `init --check`, `search --limit`) is listed in the preview and left as written: edit it by hand. It refuses uncommitted changes
   under a path it moves; a file that changed after the preview makes the commit `PLAN_STALE`.
3. `canon skills-install` refreshes the stub and the scripts; `canon skills-check`
   confirms them.

**Done when:** `canon migrate` reports nothing left to move, `canon skills-check` exits 0, and `canon status` and `canon gate check` no longer warn about old state.

## Setup and provider projection

```bash
# canon.yaml, starter policy (--policy light|standard|strict, default strict; see canon-policy), AGENTS.md block, commented plans examples
canon init
# harnesses for the canon skill, one --harness each (--no-harness for none); without them init takes the detected .claude/.codex/.omp/.pi (it never asks)
canon init --harness claude --harness codex
# follows canon.yaml skills.providers (else the install lock's, else the detected ones; none detected installs nothing); prunes projected files the bundle no longer ships when their bytes match the lock, keeps a modified one and reports `kept:`
canon skills-install
# any subset; rewrites skills.providers (--no-harness records none)
canon skills-install --harness claude --harness codex --harness omp --harness pi
# read-only drift check; exit 1 (SKILLS_CHECK_FAILED) names each orphan, a projected file the bundle no longer ships
canon skills-check
# diagnostics, incl. a stray canon projection for an unselected harness and a projection a formatter rewrote, and `orphan:` lines for projected files the bundle no longer ships; never deletes user files
canon skills-doctor
```

`install` writes, per selected harness, a short `SKILL.md` stub (this file's
frontmatter plus a pointer to `canon skills get canon`) and the `scripts/**`
sidecars; the guides themselves are not copied, they come from the binary.
Claude gets `.claude/skills/canon/`, Codex `.agents/skills/canon/`, OMP
`.omp/skills/canon/`, Pi `.pi/skills/canon/` (the retrieve script is a sidecar,
not an installed hook). `check` reports a stub written by another canon
version; `install` rewrites it. The harness list lives in `canon.yaml` as
`skills: { providers: [...] }`; change it with `canon skills-install --harness <name>` once for each name (or `--no-harness`),
never by assuming a default.

`install` and `doctor` end with `owned-paths:`, the globs of every path
canon writes. Add them to the repo's formatter and linter ignore lists; a
formatter that rewrites a projection or a ledger record makes canon read
drift (`doctor` reports it as `formatter-rewritten` and names the entry to
add). Specs, `policy.yaml` and the changes are written by hand and are not
on the list.

**Done when:** `canon skills-check` exits 0 and `canon skills-doctor` lists no `orphan:`, `stray:` or `outdated:` line.

## Route by task

- **Fix a bug:** the approved change if there is one, else the planner (`canon changes create`); first a failing run of the scenario (`canon scenarios create --case failure`, then `canon evidence add`), then the fix. `canon skills get role-implementer`.
- **Add or change a feature:** `canon subjects create`, `canon changes create`, then the brief. `canon skills get role-planner`.
- **Pure refactor, dependency, build, CI or infra:** `canon changes create --id <slug> --subject <id> --change-kind chore`; data or interface changes are not chores. `canon skills get role-planner`.
- **Review someone's change:** `CANON_ROLE=reviewer`, `canon briefs check <slug>`. `canon skills get role-reviewer`.
- **Resume:** `canon status --json`, then follow `meta.next`. `canon skills get role-orchestrator`.
- **Plan more work on a live subject:** `canon changes create --id <slug> --subject <id>` (it warns until the brief is approved; `canon subjects unadopt` parks a draft). `canon skills get canon-subject`, `canon skills get role-planner`.
- **Upgrade canon in a repo:** `canon migrate` (previews), then `canon migrate --commit --plan-digest <digest>`, then `canon skills-install`. See "Upgrading a repo from 0.27" above and `canon skills get role-orchestrator`.

**Done when:** you have named your role and loaded its guide, and `canon status --json` lists your next step in `meta.next`.

## Safety contract

`canon status`, `canon format`, `canon skills-check`, `canon skills get` and
`canon gate check` do not change the repo's records. Do not hand-edit generated
reports, provenance lines, locks, or task evidence. Inspect `canon context`
before authoring typed artifacts, and treat every failure class as actionable
evidence rather than bypassing the gate.

## Guides: `canon skills get <name>`

Every name below is a guide built into the binary. Load only the one the
current step needs.

The canonical list of these names is `docs/cli/canon.cli.json`.

| Name | What it is for |
| --- | --- |
| `canon` | This core guide: the loop, driving the CLI, routing. |
| `role-planner` | Planner steps 1–2: subject, change, PRD brief, the approval. |
| `role-implementer` | Implementer steps 3–6: scenarios, units, code, evidence. |
| `role-reviewer` | Reviewer step 7: findings and signed reviews in a separate session. |
| `role-orchestrator` | Orchestrator step 8: dispatch, transitions, resuming, upgrading. |
| `brief-shape` | Brief pass: the structure `canon briefs check` expects. |
| `brief-clarify` | Brief pass: turn open points into questions a human answers in one reply. |
| `brief-harden` | Brief pass: make flow and step detail agree, with failure paths. |
| `brief-align` | Brief pass: scenarios cover the brief's flow and the brief still says what they prove. |
| `brief-polish` | Brief pass: make the brief readable once (clears `prose.*` advisories). |
| `canon-subject` | Status, subjects and changes: `canon subjects create|adopt|show|move`, `canon changes create`. |
| `canon-works` | Find what exists, open, hold, hand over and close a work. |
| `canon-authoring` | Write or reorganize `.feature` specs; the scaffold. |
| `canon-context` | `canon context`: fields, enums, policy bindings, context packs and prompts. |
| `canon-vocab` | Typed authoring vocabulary for task atoms. |
| `canon-fmt` | `canon format`: validate a spec or artifact corpus. |
| `canon-inventory` | `canon inventory sync`: index specs into scenario records. |
| `canon-gate` | Evidence, gates, task checkboxes, hooks. |
| `canon-review` | Findings and reviews. |
| `canon-workflows` | Workflow definitions (`workflow/1`, `scale/1`), `canon workflows` and the `--workflow`/`--step` tags. |
| `canon-artifact-ingest` | `canon ingest-records`: artifacts into verdict trajectories. |
| `canon-plan-import` | `canon ingest-plans`: plan state into change and task records. |
| `canon-storage` | Where records live, the `storage:` block, retention, export, purge. |
| `canon-policy` | The policy and the CEL expressions behind it. |
| `canon-plugins` | Plugin overlays on core records. |
| `canon-learn` | Strategy memory: promote, approve, roll back. |
| `canon-retrieve` | Dispatch-time guidance (`canon retrieve`); `scripts/canon-retrieve-pre-dispatch.sh` is the hook sidecar. |
| `canon-report-dashboard` | `canon report build|check|snapshot` and `canon dashboard`. |

**Done when:** `canon skills get <name>` prints the guide you needed; a name that is not in the table is a usage error (exit 2) whose `error.expected` lists the valid ones.
