# canon

Harness knowledge substrate: systematic spec planning, machine-enforced task
completion, and accumulation-driven harness
improvement — one Rust core, distributed as `bunx @monotide/canon` (installed bin:
`canon`), usable from any repo.

Named for the musical **canon**: one subject, taken up by many voices, each
developing it in its own register — the same shared backbone on which every
specialist agent role (planning / design / dev / test / review) evolves its own
strategy memory.

## Quick start

```bash
bunx @monotide/canon --help    # or: cargo install --path crates/canon-cli
canon init                       # write a starter canon.yaml in your repo
canon demo-init --repo /tmp/canon-demo   # or try the evidence loop in a sandbox
canon format spec                # validate a spec corpus
canon gate check                 # run the evidence gate
```

Run `canon <command> --help` for any explicit CLI command. `canon init` never
asks: it installs the provider-neutral companion skill for the detected
harnesses (or the `--harness` names, or `--no-harness`), records the choice in `canon.yaml`, and
installs it. Afterwards:

```bash
canon skills-install                         # follows canon.yaml skills.providers
canon skills-install --harness claude --harness codex --harness omp --harness pi   # any subset; rewrites skills.providers
canon skills-check                           # read-only drift check
canon skills-doctor                          # diagnostics, never deletes
```

The canonical projection is one directory-shaped `canon` skill per selected
harness: Claude uses `.claude/skills/canon/SKILL.md`, Codex uses
`.agents/skills/canon/SKILL.md` (the directory Codex scans for skills), and
OMP/Pi use `.omp/skills/canon/SKILL.md` and `.pi/skills/canon/SKILL.md`. Every
selected harness receives lazy `reference/**` and `scripts/**` sidecars.
Without `--harness` or `--no-harness`, the commands serve `canon.yaml`'s
`skills: { providers: [...] }`; a repo without that key (set up before 0.17)
uses the harnesses its install lock records; with neither, the harnesses
whose `.claude`, `.codex`, `.omp` or `.pi` directory exists. Nothing
undetected is ever added: with nothing detected, nothing is installed and
the command says how to choose. OMP/Pi are project-local passive bundles; the
retrieve pre-dispatch script is a sidecar, not a native hook.

Canon 0.13.0 and earlier wrote Codex to `.codex/skills/canon.md` and
`.codex/skills/canon/**`, which Codex never reads. `canon skills-install`
removes the legacy files whose bytes still match the hash in
`.canon/skills/.install-lock.json`, keeps everything else (including your own
files under `.codex/skills`), and drops `.codex/skills` only if it ends up
empty. `skills-check` and `skills-doctor` report any leftover legacy Codex
projection as a remnant with the command that migrates it.

`canon/skills-dev/` is contributor-only legacy tooling. It is not part of the
user-facing install; maintainers may materialize it explicitly when developing
Canon with `canon skills-install --source canon/skills-dev`.

Contributors: run `just` to list the recipes for the build, the tests, the lint,
canon's own gate and the other CI checks (`just ci` runs every check). Canon
declares ATIP 2.1 CLI L2 and links the crates.io `atip` crate at 0.13.0, pinned
by `Cargo.lock`. `just atip-install` installs `@monotide/atip-check` 0.18.0
from the lockfile in `tools/atip-check/`. `just atip-static` runs the L2 static
check against `docs/cli/canon.cli.json` (what PR CI runs); `just atip-deep` runs
the full L2 check against the built canon binary, as `main` CI does; `just atip`
omits `--deep` and checks only the interface.

## Safety boundaries

Canon records and verifies intent, evidence, policy, approvals, and run
lineage; it does not execute agent actions or enforce provider capabilities.
Adapter v1 validation is strict and read-only. Filesystem, network, and secret
capabilities require enforcement by the external provider sandbox. ContextPack
and prompt-registry inputs are captured as immutable selected bytes, while Run
lineage records the pack, provider, model, skill, and policy used.

Risk tiers require current effect/path binding and policy-pinned SSH approval.
Learning is quarantined until paired evaluation and signed approval, and can be
rolled back. Capability authorization defaults to deny (`execution=false`).
Quality and cost outcomes are currently unknown/null; Canon does not claim that
retrieved guidance improves outcomes.

Approvals are a human's answer, an agent's record of that answer (`--relayed-via`), or, since 0.46, a delegation:
the owner writes a `delegation:` entry in `.canon/policy.yaml` (valid only while a human has approved the policy), an
independent reviewer records a plan review of the brief (`canon reviews brief <ID>`), and the agent role the entry names approves
with `canon briefs approve --delegated` once the latest review is an `approve` with no open blocker finding. The `Approved:`
line says it was delegated, to which role and actor, under which policy and after which review. Since 0.61.3 an entry may say
`requires: approver-reading` instead: the agent role reads the brief itself and approves it with its own `--note`, with no plan
review. With a review, canon cannot tell that the
reviewer was a separate session, only that the actor ids differ. Since 0.53 an entry may be scoped with `kinds`, `untouched` (against the
brief's frontmatter `touches`) and `when` (a CEL expression over the brief's `Change` record: `record.change_id` and `record.subject_ids`);
a brief outside the scope is refused with `DELEGATION_REQUIRED` and a `SCOPE_*` reason, and a human approves it. Since 0.68 an entry
may say `review_holds: later-edits`: a review that approved then counts for later edits of the brief too, the approver is told which
sections changed before the approval is written, and an edit that adds a risk needs a new review. A delegated approval never
replaces a person's own that still holds.

Knowledge-map and check scripts govern canonical-source/projection ownership;
they are not substitutes for implementation or runtime enforcement.

## Status

Public pre-alpha. Core workflows are implemented and dogfooded; interfaces
and storage formats may change. See [`ARCHITECTURE.md`](ARCHITECTURE.md) for
the current architecture contract and [`canon/knowledge-index.json`](canon/knowledge-index.json)
for the machine-readable source/projection/memory map.

Since 0.30 canon plans its own work as canon changes in
[`.canon/changes/`](.canon/changes/).

## Changelog

What changed in each release, and what to do when upgrading, is in
[`CHANGELOG.md`](CHANGELOG.md).

## Layout

```
crates/            Rust workspace (12 crates: canon-model, canon-store, canon-ingest,
                   canon-gate, canon-learn, canon-report, canon-cli, canon-fmt,
                   canon-policy, canon-vocab, canon-plugin, canon-server)
packages/          Bun workspace (cli launcher, prebuilt native binaries, dashboard, website)
docs/              Design docs, CLI spec, remote guides, and research notes
```

## Storage

Without a server, canon keeps every record on the disk of the working tree, in one place per record
kind: `task` and `run` in `.canon/progress.db` (sqlite, not in git), the other
kinds in `.canon/ledger/` and `.canon/archive/`, and evidence bytes in
`.canon/artifacts/sha256/` (git, or git LFS with `attachments: lfs`). The only
storage setting is the optional `canon.yaml` block
`storage: { mode: local, attachments: git }`. This mode starts no service.

With a canon server no checkout holds records. The server keeps them, on its volume or
on a [git host](docs/remote/070-records-host.md). A command works there when
`--server` and `--repository`, `CANON_SERVER` and `CANON_REPOSITORY`, or the `remote:`
block of `canon.yaml` name both: see [Install the server](docs/remote/010-install.md).

A `canon.yaml` of canon 0.45 or older that holds `tiers:`, `routing:`, `aging:` or
`artifact_store:` is refused until `canon migrate` rewrites it. The CHANGELOG lists
what 0.47 removed. `canon skills get canon-storage` has the details.
