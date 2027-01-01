# canon-storage

canon keeps every record in one place per record kind, on the disk of the working tree. The place follows from the kind and is not a setting. The only storage setting in `canon.yaml` is the optional `storage:` block.

## Where each record lives

The canonical list of these record kinds is `docs/cli/canon.cli.json`.

| record | place | in git |
| --- | --- | --- |
| `task`, `run` | `.canon/progress.db` (sqlite, one per working tree) | no |
| the other kinds (`change`, `evidence`, `strategy_item`, …) | `.canon/ledger/` (latest version) and `.canon/archive/` (superseded versions) | yes |
| evidence attachment bytes | `.canon/artifacts/sha256/<digest>` | yes; through git LFS with `attachments: lfs` |
| learn parquet | `.canon/learn/` | no |

`.canon/progress.db` is a sqlite file in WAL mode with a busy timeout: one writer at a time. canon creates it with mode `0600`, and the `-wal` and `-shm` files beside it too. No command needs an environment variable or a service.

## The `storage:` block

```yaml
storage:
  mode: local        # local, the only value
  attachments: git   # git (default) or lfs
```

`canon init` writes the block. Both fields take a closed set of values: `mode` is `local`, `attachments` is `git` or `lfs`. Any other value and any other key under `storage:` are refused with `CONFIG_INVALID`, reason `STORAGE`, and the field names the key.

## On a canon server

With a `remote:` block in `canon.yaml`, the records, the briefs and the settings of the repository are on a canon server and every command works on them there: same text, same JSON, same exit status, with no checkout and no git. Nothing is written to `.canon/` here. If that folder is still in the checkout, it is an old copy: do not read or edit it.

- **Who calls**: every write needs `CANON_ROLE` (planner, implementer, reviewer or orchestrator) and `CANON_ACTOR` (who works, one word); a read needs neither. The session is the one your harness sets (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`): leave `CANON_SESSION` unset there, because another value is refused as `INPUT_INVALID`. Where the harness sets none, set `CANON_SESSION`, one for each session, before you show a brief: an approval you relay takes the text that session was shown. `ROLE_INVALID` means that a write names no role, or that the role does not exist.
- **A path such as `.canon/changes/<slug>/brief.md` names a text on the server, not a file here.** Its id is the path with `/` written `~` and `=` written `:`; `canon texts list` prints them all. Read one with `canon texts get <ID>`, or many at once with several ids (one request: `data.texts` has each in the order asked, with its `error` when it cannot be read), and save one whole with `canon texts put <ID> --content <TEXT> --expected <SHA256>` and the sha256 you read (`none` for a new text). `TEXT_CONFLICT` means somebody saved it since: read it again and make your change on the new text.
- **The commit you judged**: push it first, then name its full id (`--rev <REV>`) with every evidence, review and finding, because the server does not see your working tree. `COMMIT_REQUIRED` means that you named none, `COMMIT_NOT_FOUND` that it is not pushed.
- **A pull request**: `canon changes link <change> --url <URL>`, then `canon gate check --pull-request <n> --rev <commit>` with its head commit. `unverifiable` is not a pass; `none` means that no change is linked. When `workflows.triggers` is configured and `--diff` is omitted, canon resolves `<merge-base>..<head>` from git refs automatically and returns `unverifiable` (exit `1`) if the range cannot be determined. With a diff range (explicit or resolved), a pull request that raises a workflow trigger and has no open change linked is `fail` (canon-workflows).
- **`AUTHENTICATION_REQUIRED`**: this host keeps no valid token for the server. Get one from whoever runs the server and keep it with `canon login --server <URL> --token-stdin < token.txt`.
- **`REMOTE_UNAVAILABLE`**: the server did not answer, and there is no copy to work on. Run the same command again later: a write the server already recorded is answered, not repeated.

## Reaching a canon server

- **Naming it**: `--server <URL>` and `--repository <owner>/<name>` on any command, else `CANON_SERVER` and `CANON_REPOSITORY`, else the `remote:` block of the nearest `canon.yaml`, which holds `url` and `repository` and nothing else. canon never guesses them from git. One without the other is `REMOTE_SETTINGS_REQUIRED`.
- **Tokens**: `canon login` keeps one per server, readable by you alone; `canon logout` forgets it.
- **Files you name** are sent with the command.
- **A folder with the copy of the old remote mode** (`storage.mode: remote`, `.canon/.git`) is `REMOTE_COPY_CONFLICT`, and nothing in it is touched, because it may hold records that never reached a server. The hint says how to bring them in.
- `init`, `login`, `logout`, `schema`, `completion` and the `skills` commands always work on this machine. `REMOTE_OPERATION_UNSUPPORTED` names a command the server does not run.

## An old canon.yaml is refused, and `canon migrate` fixes it

The keys `tiers:`, `routing:`, `aging:` and `artifact_store:` are gone. A command that opens the record store and finds one of them exits `2` with `CONFIG_INVALID`, reason `STORAGE`, the field naming the key, and writes nothing. `canon migrate`, `canon format`, `canon briefs check` and `canon schema` do not open the store and do not refuse. Run the preview, then commit it:

```bash
canon migrate
canon migrate --commit --plan-digest "$PLAN_DIGEST"
```

The commit removes the four blocks and the comment right above each, writes `storage:` where `tiers:` was (at the end of the file when there was none) and keeps every other byte of `canon.yaml`. `canon migrate-revert` restores the file from `.canon/migrate-backup/`. A second run finds nothing to do. Migrate moves no file: `.canon/progress.db` and `.canon/ledger` stay where they are.

Migrate reads the old values and does this with them:

| old setting | migrate |
| --- | --- |
| `tiers.hot` on postgres, `tiers.cold` on s3, or a `routing` or `aging` entry that points at either | applies, and the preview warns `STORAGE_ROWS_NOT_CARRIED` naming the schema, the bucket or the entry. canon reads no Postgres rows and no S3 objects: they stay where they are, and `.canon/progress.db` starts empty |
| `tiers.local.root` other than `.canon/ledger`, or `tiers.hot.path` other than `.canon/hot.db` | refuses (exit `2`, `CONFIG_INVALID`/`STORAGE`, the field is the key). Move the directory to the default place and run again |
| a `routing` or `aging` entry that sends a ledger kind to a local place other than its own (`evidence: hot` on sqlite, `task: local`) | refuses, the field is the entry. The rows are local, and removing the entry would hide them |
| `routing.trajectory`, `aging.trajectory` | removed without a warning |
| `artifact_store` on an object store | refuses: the bytes the gate reads are not on disk. Download them into `.canon/artifacts/sha256/` first (the CHANGELOG has the steps) |
| `artifact_store: { backend: local }`, or no `artifact_store` | applies |

## A format this canon does not know

`.canon/format` names the format of the records. A command that reads or writes records refuses one that is newer than this canon reads (or does not say one: empty, unreadable, or no version), with `MIGRATION_REQUIRED`, `canon migrate` included: nothing is read or written, and no option gets past it. Upgrade canon. `canon schema`, `canon skills`, `canon context`, `--help` and `--version` still run. An older format or a missing file is handled as before.

## Reading records

`canon query --kind <kind>` opens only the store of that kind. A damaged `.canon/progress.db` stops `--kind task` and `--kind run` and leaves every ledger kind readable. A `.canon/progress.db` that does not exist yet reads as empty, and a read does not create it.

```bash
# Read a kind. --kind is the kind wire string (`change`, `task`, …):
# the stable snake_case name the record's own `kind` field holds.
canon query --kind task --since 2026-06-01T00:00:00Z

# Machine-readable output instead of the human table.
canon query --kind trajectory --json

# Page a long result and keep only the fields you need; `meta` carries
# `page` = {returned, total, nextCursor} and `fields` = the paths kept; a present `nextCursor` means more, and
# `meta.next` repeats the call's explicit arguments with `--cursor=<nextCursor>` (`--all` returns everything). A cursor is bound to the
# call that issued it, `CANON_ROLE` included: change only `--limit`, `--all`, `--fields` or `--json`; any other change is `CURSOR_INVALID`
# (`error.reason` `ARGUMENTS_CHANGED`; `FOREIGN` for a cursor an older canon issued: start from the first page). A field path is the record's own key, written as it is.
canon query --kind trajectory --json --limit 50 --fields at,kind
canon query --kind trajectory --json --limit 50 --fields at,kind --cursor <nextCursor>
```

## The ledger is latest-only; the archive holds history

The directory `.canon/ledger` holds the current record of
each key. Appending a newer version (evidence for a scenario and role, a
closed finding, a rewritten scenario, a subject's next status) moves the
versions it supersedes to `.canon/archive`: same `kind=<kind>/…` layout and
file names, tracked in git. `status`, the gate, the guards and `canon query`
read the ledger only; a rule that judges history opens the archived records it
judges. A damaged archived record, or a damaged migration record
(`preservation_event`), is named by `canon gate check`, not by `status`.

Two divergence records of a scenario with the same `run_seq` and `round` are
ordered by time: the newer is current. A newer record that canon before 0.61.6
already archived is not moved back; moving its file from the archive into the
ledger makes it current, and it stays.

```bash
# every version, archive included
canon query --kind evidence --history
# preview; writes nothing
canon ledger compact
# pre-0.23 ledger or interrupted move; idempotent; `canon migrate` runs it
canon ledger compact --commit --plan-digest "$PLAN_DIGEST"
```

A crash between the write and the move leaves a readable ledger that the next
append or `canon ledger compact` finishes.

**Done when:** after `canon ledger compact --commit --plan-digest <digest
from the preview>`, a bare `canon ledger compact` previews no effect.

## How a record is named

Every store names a record the same way: `kind=<kind>/<key>_…_<digest8>.json`.
One directory level (no `area=`), the kind's key components joined by `_`
(a record with a `project_id` starts with it, `-` when absent; alternative
keys carry a tag: `scenario`, `change`, `task`, `run`), and the first 8 hex
digits of the content's SHA-256 last. Example:
`kind=review/canon_scenario_gate.check.104_e7f52dd1.json`. A review's pin is
in its body, not its name, so two reviews of one scenario share a key prefix
and differ by digest. Free-text ids escape bytes outside `[a-z0-9.-]` as `+`
and two hex digits. The same key with different content is refused in every
store. Readers take the digest from the record body, never the name. Evidence
is `evidence` everywhere (the 0.29 spelling `evidence_record` is gone). A
0.29 repo warns on read and refuses writes until `canon migrate` (preview),
then `canon migrate --commit --plan-digest <digest>`, moves it. Full rule:
`docs/design/010-ledger-layout.md`.

## Where artifact bytes live (`attachments:`)

Evidence attachment bytes are plain files at `.canon/artifacts/sha256/<digest>`, tracked by git. The digest is the sha256 of the bytes. A `--report junit:` file is stored without the `hostname` attribute of its test suites, which names the machine the tests ran on (0.63); its digest is of that copy. A `<digest>.zst` in that directory is no blob: the store reads the digest as missing, `canon artifacts verify` skips it and `canon artifacts prune` does not delete it. The gate and `canon artifacts verify` read these files; `artifacts verify` hashes the bytes again.

`attachments: git` (the default) leaves the files to git. `attachments: lfs` stores them with git LFS. canon does not speak the LFS protocol: it writes the real bytes to the same path, and git's LFS filter turns them into a pointer on `git add`. canon adds four things:

- **The filter file comes first.** Before it writes bytes, canon writes `.canon/artifacts/.gitattributes` with the line `sha256/* filter=lfs diff=lfs merge=lfs -text` when that line is missing. `canon migrate` adds the line too. `canon init-check` fails when it is missing and names `canon migrate` as the fix.
- **No git-lfs, no write.** `evidence add`, `reviews scenario --artifact` and `artifacts store` write bytes only when `git lfs version` succeeds and `git config filter.lfs.clean` has a value. Otherwise they exit `2` with `ARTIFACTS_STORE_REQUIRED` and write nothing, so no bytes reach git as plain text. Install git-lfs and run `git lfs install`.
- **A pointer is bytes not received.** A blob file of 1 KiB or less that starts with `version https://git-lfs.github.com/spec/v1` and whose `oid sha256:` is the blob's own digest is an LFS pointer. `canon artifacts verify` reports it with the state `lfs_pointer` (exit `1`) and `canon gate check` counts the attachment as a violation. Run `git lfs pull`.
- **Reads need no git-lfs.** `gate check`, `artifacts verify` and `query` run without it.

A blob already committed as plain bytes stays plain. `git add --renormalize` and `git lfs migrate` are your git commands, not canon's.

The store only grows: a report written anew on every run adds a blob per run.
`canon artifacts prune [--keep-days N]` (a preview; `--commit --plan-digest
<digest>` acts) deletes the blobs no record binds. It keeps a blob for every
reason that holds, and the preview names them: `latest-evidence` (the latest
evidence per task and per `(project_id, scenario_id)` binds it, what the gate and
`artifacts verify` read), `current-review` (a review still in effect binds it),
`staged` (a record not promoted yet binds it) and `within-keep-days` (with
`--keep-days N`, evidence or a review of the last `N` days, in the ledger or its
archive, binds it). Everything else in `.canon/artifacts/sha256/` goes. The
preview counts the blobs and bytes that go and stay, lists the blobs to delete
a page at a time (`--limit`, `--cursor`, `--all`) and offers no `--commit` when
there is nothing to delete. The plan digest covers the blobs to delete, the
blobs to keep with their reasons and every record read, so evidence added since
the preview is `PLAN_STALE` and nothing is deleted. A repo whose records,
staging area or archive cannot be read in full is refused: a blob is never
deleted on a guess. After a prune, `artifacts verify` and `gate check` answer as
they did. A deleted blob leaves the working tree: commit the removal. It
stays in git history, and shrinking that history is the repo owner's call, not
the command's. A delete that fails stops the run: with nothing deleted yet it is
`WRITE_FAILED`; after some, `ARTIFACTS_PRUNE_INCOMPLETE` names what was deleted,
and a new preview lists what remains.

A blob write stages `.canon/artifacts/sha256/.tmp-<sha256>-<pid>-<nanos>` and
renames it when it is complete; a write killed in between (SIGKILL, a power
cut) leaves the file, and nothing else removes it. `canon artifacts prune`
counts the **stale** ones (a regular file of exactly that name shape, modified
more than five minutes ago; a younger file may be a live write, and a link, a
directory, a file stamped in the future or a name of another shape such as
`.tmp-notes` is never touched) in `data.staleTemps` (`files`, `bytes` and the
first names), apart from the blobs, and the commit deletes exactly the ones the
plan lists. They are part of the plan digest, so a temp file added or removed
since the preview is `PLAN_STALE`; the commit checks each again under the
store lock and skips one that changed; a repo with only temp files and no blob
to delete still gets the `--commit` command. `canon artifacts verify` takes no
lock and deletes nothing: it prints one line with the count and bytes and
`canon artifacts prune` when there are any, `data.staleTemps` always carries
`files` and `bytes` (`unreadable` instead, never a zero, when the store
directory cannot be read), and the exit follows the bound files alone. A temp
file is no finished blob, so deleting it changes no record. One that was
already committed is a tracked file: take it out of the commit (`git rm`, then
commit); the preview's `staleTemps.gitNote` says so.

## What `canon report build` reads

canon exposes layered `stg_`/`int_`/`mart_` query views; `canon report build`
builds its numbers from the `mart_` views. They read every record directly: the
ledger (`source_tier` `git`), `.canon/progress.db` (`source_tier` `progress`) and the
learn parquet under `.canon/learn/`. A record held by both the ledger and
`.canon/progress.db` is counted once. A `.canon/progress.db` that does not exist reads as
no rows and is not created; one that is no database fails the report, exit `1`,
naming the path. `canon report build` opens no network connection.

## Retention, export, and access audit

`canon purge --kind <kind> --before <RFC3339 date or date-time> [--commit --plan-digest <planDigest>] [--repo <dir>] [--json]`
is the canonical data-lifecycle boundary: the bare run previews: it prints the removal set and
its `planDigest` and deletes nothing; `--commit --plan-digest <planDigest>` deletes only if
the plan recomputed now has the same digest (`PLAN_STALE`, exit 2, when the
data moved). The only purgeable kinds are
`run` and `trajectory`, plus the retired `session` and `event` (kept for this
release only so stored rows can be deleted — delete them now, after the next
release only direct database access remains). The cutoff applies to the ledger,
`.canon/progress.db` and the retained historical versions in the archive; a retired
kind reads no setting, so it finds its rows in both stores. For `trajectory`,
the command also purges the operator-local Parquet learn store under
`learn.root` in `canon.yaml`; an unavailable configured learn root is an
explicit error, never a successful zero-row purge, and a learn file that is no
Parquet file is `RETENTION_STORE_CORRUPT` (exit `2`, not retryable), which
stops `export --kind trajectory` too. The operation is idempotent. Apply mode
preflights both stores before the first delete, but the ledger and
`.canon/progress.db` are not one transaction: a failure after a prior delete returns
an explicit `partial` result with matched/deleted counts and a nonzero status.
`data.stores` lists one entry per store (`store` is `ledger` or `progress`,
`matched`, `deleted`). Purge never rewrites Git history or deletes source
transcript files.

**Done when:** after `canon purge --kind <kind> --before <time> --commit
--plan-digest <digest from the preview>`, a bare `canon purge` with the same
arguments previews an empty removal set.

With `--json`, `purge` and `export` answer `{ "data", "meta" }` like every other
command: `data` is the plan or manifest, `meta.next` the step after (a plan's is the
human's review and `--commit --plan-digest`), and an export's page state (`total`, `returned`,
`nextCursor`) sits in `meta.page`. `export --json --output <file>` writes the manifest to the
file and answers with `data: { output, kind, recordCount }`; `--dry-run`
answers with what it would write and writes nothing.

`canon export --kind <kind> [--before <RFC3339 date or date-time>] [--after <RFC3339 date or date-time>]
[--output <file>] [--json] [--limit <n> | --all] [--cursor <c>]` emits a versioned manifest containing source scope,
counts, digests, and redacted metadata. New output files are mode
`0600`. Raw event detail text is excluded unless `--include-sensitive` is
passed and `.canon/policy.yaml` explicitly contains:

```yaml
query:
  allow_sensitive: true
```

Every query, export, and purge appends an actor-stamped record to
`.canon/audit/access.jsonl` (mode `0600` on creation) in the repository
whose `canon.yaml` it read (through `--repo`), never in
the current directory; with no `canon.yaml` there is no audit and nothing
is written. The log is local operator state: `canon init` keeps
`.canon/audit/` out of git (below). `CANON_ACTOR` takes
precedence over the OS username. Audit rows contain operation, kind, scope,
sensitive flag, counts, and timestamp only—never query text, secrets, or
record bodies.

## Staged writes and promotion

Four writes stage their record instead of committing it: `canon evidence
add`, `canon findings create`, `canon findings close` and `canon divergences add`
(under `.canon/ledger/_staging/`, one staging shape for every kind,
committed by `canon gate promote`; `canon gate promote --kind divergence` commits only
the staged divergences). `canon divergences resolve|defer|accept` stage and
promote their own record in the same run. `canon.yaml`'s
`write:` section decides whether they promote in the same run:

```yaml
write:
  promote: auto   # or manual
```

- `auto` — the command stages, then promotes that one record through the
  same validation and assignment `canon gate promote` applies. Records
  other runs staged stay staged; only `canon gate promote` commits
  everything staged. The one success line names the committed record
  (`wrote kind=…/….json`; promotion renames it, so the staged file is not
  named) and ends `— staged and promoted in this run; nothing to
  promote`. `canon init` writes `auto`.
- `manual` — the record stays staged and the line ends ``— run `canon
  gate promote` to commit it``. An absent `write:` key (or `promote:`
  field) is `manual`, so a repo that never set it is unchanged.

`--promote` / `--no-promote` decide for one write and win over the config
without reading it; both at once is a usage error (exit `2`). If the
promotion refuses the command's own record, the record stays staged, the
line ends ``— run `canon gate promote` to commit it`` (`canon gate promote
--kind divergence` for a divergence), and the command exits `1`. With neither flag,
a malformed `write:` section (anything but `promote: auto | manual`)
refuses the write, exit `2`, before anything is staged. `canon init-check` reports `[PASS] write (promote: auto)`, `[not configured]
write (promote: manual)`, or `[FAIL] write: …`. `canon gate promote` still
works under `auto` and is idempotent: with nothing staged it prints
`nothing staged` and exits `0`.

## Harnesses: the `skills:` section

`canon.yaml`'s `skills:` section names the harnesses the canon skill is
installed for (0.17):

```yaml
skills:
  providers: [claude, codex]   # any of claude, codex, omp, pi; [] for none
```

`canon init` writes it and never asks: `--harness a --harness b` (or `--no-harness`) is the
answer; without it init takes the harnesses whose
`.claude`, `.codex`, `.omp` or `.pi` directory exists, and with none detected
it writes only a commented example
and installs nothing. `.agents` alone never selects Codex. `canon skills-install`, `canon skills-check` and `canon skills-doctor` follow the section; `install` prunes projected files the bundle no longer ships when their bytes match the lock (a modified one stays, reported as `kept:`), `check` exits 1 (`SKILLS_CHECK_FAILED`) naming each orphan and `doctor` prints `orphan:` lines; `canon skills-install
--harness <name>` (once for each name) or `--no-harness` rewrites it in place. Without the section they use the
install lock's providers, then the detected ones; nothing undetected is ever
added. A present section that is not this shape, or names another harness,
fails those commands (exit `1`), and `canon init-check` reports
`[PASS] skills (providers: …)`, `[not configured] skills (…)`, or
`[FAIL] skills: …`.

## The scenario index

`canon inventory sync` materializes one `Scenario` record per
`(project_id, scenario_id)` under `.canon/ledger/kind=scenario/`. The
index is derived — a pure function of the `.feature` files. The index is
stale when a `.feature` file holds a scenario with no live index record,
or one whose recorded source digest differs from the file's current bytes,
or when the index holds a scenario of a spec root that no `.feature` file
of it declares any more.

The commands that write records (`canon subjects move`, `canon reviews scenario`, `canon evidence add` and `canon artifacts store`) rebuild a stale index on disk, once nothing
refuses the call (a refused call writes nothing, whatever the index; until then they read the index as the
refresh would leave it, in memory): they
run `canon inventory sync`'s code on the changed files (validation still
covers the whole root) and print one stderr line (in JSON mode the line is a `meta.warnings` entry,
never a line on stderr):

```stderr
stderr: canon artifacts store: refreshed the scenario index from 1 changed feature file(s) (.canon/specs/kind=feature/area=cart/add.feature): 1 record(s) written
```

The commands that only read (`canon gate check`, `canon status`) write
nothing: they grade a stale index as the refresh would leave it, built in
memory, and print no refresh line. `canon subjects get` is the one read
command that declares the refresh, as a cache effect (its `effectNote`), after the subject is found.
`canon query --kind scenario` and the
report panels read the index on disk as it is.

A deleted scenario is not erased: `canon inventory sync` — and a writer's
refresh, identically — appends a tombstone, a new generation of its
record with `removed: true`. The gate, `canon status`, `canon query` and
the report panels then treat it as absent; re-adding the scenario writes
a live generation that supersedes the tombstone. A root that fails to
sync writes no tombstone either.

```stderr
stderr: canon artifacts store: refreshed the scenario index from 1 scenario(s) no longer in any feature file (cart.pay.01): 1 record(s) written
```

`canon inventory sync` and every refresh hold an OS file lock on
`.canon/scenario-index.lock` while they write, so concurrent runs never
index one change twice; a refresh that waited checks staleness again and
is silent if another run already did the work. The lock is released when
its holder exits, however it exits, so it never goes stale; a writer
gives up after 30 s with a message naming the file (`canon inventory
sync` exits `2`; a writer's refresh is skipped and the command still runs).

A fresh index prints nothing. A root that fails to sync (format
violations, a duplicate id) is named and left as it was, and the command
still runs; `canon gate check` then fails with `uncovered-cell <root>`,
the `verifying → shipped` guard refuses, and `canon status` lists only
`canon inventory sync`:

```stderr
stderr: canon artifacts store: found the scenario index stale for 1 changed feature file(s) (…): 0 record(s) written; NOT refreshed: root `root` (2 format violation(s), 0 sync error(s)) — `canon inventory sync` lists them
```

Nothing is written in a directory without `canon.yaml`. `canon inventory
sync` stays the explicit command, and the one that lists violations and
tag diagnostics.

## The artifact store lock

Every write to the evidence artifact store (`.canon/artifacts/sha256/`:
`canon evidence add`, `canon reviews scenario`, `canon artifacts store`) holds an
OS file lock on `.canon/artifact-store.lock` from its "already stored?"
check through its last rename, so a write that fails and rolls back never
removes a blob another writer published or counted as stored. A rollback
removes only the blobs its own write renamed into place; a blob already
stored intact counts as stored and is not written again. The lock is
released when its holder exits, however it exits, so it never goes stale;
a writer gives up after 30 s with a message naming the file and saying to
retry (the command exits `2` and writes no record).

## The repository write lock

A committed destructive command (`canon purge`, `canon ledger compact`,
`canon artifacts prune`, `canon migrate`) recomputes its plan, checks
its digest and then makes the effects, and nothing may change the plan in
between. It holds an OS file lock on `.canon/repo-write.lock` for the whole
span, from before it recomputes the plan to after its last effect; a preview
holds nothing. Every other command that writes what a plan reads (ledger
appends, the artifact store, briefs, specs, hooks, skill files, `canon.yaml`)
holds the same lock while it writes, so it waits for a commit and a commit
waits for it; reads, `--dry-run` runs and previews hold nothing. The lock is
the outermost one: it is taken before the scenario-index lock and the
artifact-store lock. It is released when its holder exits, however it exits,
so a killed commit never leaves it held, and the file is removed only by a
call that made it to take the lock and then ended refused (a refusal leaves
no file and no `.git/info/exclude` line behind). A
command that waited 30 s for it starts nothing: it exits `2` with
`REPO_LOCK_UNAVAILABLE` (retryable; run it again in a moment). The first
call that needs the lock makes the file, in any repository.

## What `canon init` keeps out of git

A fresh `canon init` writes these lines to `.gitignore` (each under a
comment, only the missing ones):

- `.canon/progress.db*` — the sqlite progress database and its WAL/SHM sidecars.
- `.canon/audit/` — the query/export/purge access log.
- `.canon/ledger/kind=scenario/` — the scenario index; every reader
  rebuilds it.
- `.canon/archive/kind=scenario/` — superseded scenario index rows;
  derived like the index.
- `.canon/scenario-index.lock` — the lock serializing index rebuilds.
- `.canon/artifact-store.lock` — the lock serializing artifact store
  writes.
- `.canon/repo-write.lock` — the lock a committed destructive command and
  every writer of what its plan reads hold.
- `.canon/dashboard-snapshot/` — the snapshot `canon dashboard`
  regenerates on every run.
- `.canon/learn/` — local learn scratch.

A rerun on a repo that already has `canon.yaml` only refreshes
`AGENTS.md`; `canon migrate` adds the lines an existing `.gitignore`
lacks, and `canon skills-doctor` and `canon init-check` name a
missing one.

## Upgrading a 0.27 repository

`canon status`, `canon gate check` and `canon context` warn on a repo that
still holds 0.27 canon state and put `canon migrate --json` first in
`meta.next`. `canon migrate` is destructive-class: the bare run is a
preview (a report with `planDigest` and `effects[]`, exit 0, nothing
written); `canon migrate --commit --plan-digest <digest from the preview>`
acts, and only when the plan recomputed now has the same digest. Afterwards
run `canon skills-install`, which writes the stub guide; the guide itself is
read with `canon skills get canon`.

**Done when:** `canon status` no longer warns about 0.27 state and
`canon migrate --json` is no longer the first step in `meta.next`.
