---
owner: canon-maintainers
review_date: 2026-10-01
review_criteria:
  - crate boundaries match the exported library contracts
  - all five invariants have a checkable evidence path
  - canonical sources, provider projections, and empirical memory remain distinct
---

# Canon architecture

This is the current-contract map for Canon. It is intentionally separate from
change plans: canon's own changes and briefs live in `.canon/changes/` (the
pre-0.30 plans under `docs/superpowers/` and the old change tree are in git history). The
machine-readable companion is [`canon/knowledge-index.json`](canon/knowledge-index.json);
run `python3 scripts/check-knowledge.py --as-of 2026-12-25` to check its paths,
primary Markdown links, projection ownership, and review dates.

Canon is a **vendor-neutral AI-native SDLC control plane**, not a general agent
runtime. External agents and sandbox providers may change. Canon owns the
intent, canonical knowledge, run/evidence joins, policy and approval boundary,
and measured learning lineage that make those providers accountable.

## Knowledge ownership

The repository has three deliberately different knowledge classes. A consumer
MUST NOT treat one class as another:

1. **Canonical source** is the reviewed source of truth. It includes this
   architecture contract, `canon.yaml`, the typed Rust model and subsystem
   contracts, the feature corpus, and the provider-neutral skill source in
   [`canon/skills/SKILL.src.md`](canon/skills/SKILL.src.md). A source can define
   policy or behavior; its owner and review criteria are recorded in the
   [knowledge index](canon/knowledge-index.json).
2. **Provider projection** is a generated/materialized view for one agent
   provider. `.claude/`, `.agents/` (Codex), `.omp/`, and `.pi/` projections
   are not alternate authorities. `canon skills install` derives them from
   `canon/skills/`; `canon skills check` detects drift. Every provider uses a
   directory-shaped `<root>/skills/canon/SKILL.md` entrypoint. OMP and Pi's
   retrieve script is a passive sidecar, not a native hook. The website
   architecture page is a public documentation surface, not this repository's
   contract.
3. **Empirical memory** is evidence-derived experience, not product policy.
   `canon-learn` separates raw `Trajectory` evidence from distilled
   `StrategyItem` memory, retains provenance, retrieves by role/regime, and
   applies promotion/demotion gates. A strategy MAY guide a later run only as
   recorded, reviewable evidence; it MUST NOT silently rewrite canonical
   architecture or policy.

When a projection disagrees with a source, fix or regenerate the projection.
When empirical memory disagrees with a source, quarantine or demote the memory
and review the source; do not resolve the conflict by prompt text alone.

## Subsystem boundaries

The data path is adapter → model → store → gate/report/learn. The boundaries
are code contracts, not merely labels:

- [`canon-model`](crates/canon-model/src/lib.rs) owns the closed, versioned
  record families. Every record carries the shared `Envelope`; typed IDs and
  the join spine connect work, execution, evidence, and memory. JSON Schema and
  `JOIN_SPINE.md` are generated from this Rust source.
- [`canon-ingest`](crates/canon-ingest/src/lib.rs) parses external artifact
  and plan dialects into canonical rows and records. It has no
  storage dependency. `canon-cli` composes ingest with writes.
- [`canon-store`](crates/canon-store/src/lib.rs) owns the `Store`, which sends
  each record kind to its fixed place (the git-backed ledger or the sqlite
  `.canon/progress.db`) through the `Tier` trait, plus atomic writes, cursors, and the
  single embedded DuckDB view layer. The place is code (`storage::placement`),
  not configuration.
- [`canon-gate`](crates/canon-gate/src/lib.rs) composes coverage, evidence
  ledger, staleness, trust, task-completion, marker, hook, and risk checks.
  It is the verification boundary, not an agent executor.
- [`canon-policy`](crates/canon-policy/src/lib.rs) provides typed, bounded CEL
  validation/evaluation with a reviewed pure-function allowlist. It is not a
  general scripting or reward-execution surface.
- [`canon-learn`](crates/canon-learn/src/lib.rs) owns trajectory/strategy
  storage, deterministic distillation, role-scoped retrieval, reward and
  promotion/demotion. Its guidance is empirical and provenance-bearing.
- [`canon-report`](crates/canon-report/src/lib.rs) reads one pinned corpus
  through `canon-store`'s view layer and renders reports/snapshots. It is a
  reporting surface, not a second source of truth or a second mart
  implementation.
- [`atip`](https://crates.io/crates/atip) is not a crate of this
  workspace: it lives in the atip repository, and `canon-cli` takes `atip`
  `0.8.0` from crates.io (pinned in `Cargo.lock`, with the `validate`
  feature enabled). It holds the pieces of the ATIP 2.1 (`atip/2`) CLI
  contract a command-line tool shares: the error value and its redaction,
  the error-code row type, JSON-mode detection and the one-line envelope
  output, the shell quoting and splitting of next-step commands, and the
  cursor, plan digest, and self-description documents. It depends on no
  `canon-*` crate; `canon-cli` keeps its code table, the envelope `Meta`,
  and the rendering that needs them. The checker (`atip check`) is the atip
  repository's too: the CI job `atip` and `just atip-install` install its
  pre-built npm package `@monotide/atip-check` from the lockfile in
  `tools/atip-check/`.
- [`canon-server`](crates/canon-server/src/lib.rs) serves canon's operations
  over HTTP, once per repository; see [the design](docs/design/040-server.md). It owns one
  folder per repository, its lock, history and backup, the clone of the
  product's commits, and who may ask. It judges nothing itself: every
  operation runs the `canon` binary in that folder. It never depends on
  `canon-store`, `canon-gate` or `canon-cli`.
- [`canon-cli`](crates/canon-cli/src/main.rs) is composition and user-facing
  command wiring. Provider-specific skill materialization lives in
  `crates/canon-cli/src/skills/`; it does not change the canonical source.

The provider-neutral adapter boundary lives in
[`crates/canon-cli/src/adapter.rs`](crates/canon-cli/src/adapter.rs). It
accepts only protocol version 1 envelopes with strict core fields and opaque
provider data under `extensions`; `canon adapter validate` is read-only and
never executes an adapter. Declared filesystem, network, and secret
capabilities are records, not enforcement: a provider sandbox MUST enforce
them before execution. Optional `--repo` context-pack verification can confirm
the context join; file-only validation reports it as unknown.

### Safety and execution boundary

ContextPack and prompt-registry selections capture immutable input bytes.
`RunLineage` records the selected pack, provider, model, skill, and policy;
replay MUST use those recorded inputs rather than a fresh lookup. Risk tiers
require current effect/path binding and policy-pinned SSH approval. Capability
authorization is default deny, with `execution=false`; Canon records these
decisions but does not enforce provider permissions or sandbox behavior.

Adapter v1 is strict read-only validation, not execution or sandbox
enforcement. Learning remains quarantined until paired evaluation and signed
approval, with rollback support. Real quality and cost metrics are currently
unknown/null, so Canon MUST NOT claim that retrieved guidance improves
outcomes.

The knowledge map and its checks govern canonical-source and projection
ownership; they are governance evidence, not a substitute for implementation.

## Five architecture invariants

These are the public principles. Each has an existing evidence boundary and a
failure mode that must remain visible rather than being hidden in an agent
instruction.

### 1. Every work has intent.

A durable unit of work starts as a `Subject` (title, summary, domain,
accountable role, status) and connects to `Change`, `Scenario`, and `Task`
through typed join IDs. A task's declared scenario/dependency references are
intent declarations; they are not an implicit scheduler. Imported plans remain
plan state until a canonical lifecycle adopts them. A brief under
`.canon/changes/` stands for such a plan only when its `Source:` line is the
plan's path; with any other line it is a change of canon's own. Evidence:
[`canon-model/src/records/change.rs`](crates/canon-model/src/records/change.rs),
[`.canon/specs/`](.canon/specs), and the `subject`/plan commands in `canon-cli`.

**Invariant:** a new execution or completion MUST name the work it serves, or
be represented as an explicitly unscoped/root run rather than acquiring an
invented work reference.

### 2. Every run has reproducible context.

`Run` is the run-scoped join point for events and manifests. Its additive
lineage captures provider/model plus `SkillSnapshot`, `ContextSnapshot`, and
`PolicySnapshot`; `injected_guidance` records the exact strategy references
provided at dispatch. Missing optional lineage is preserved as missing data, not guessed
from a provider projection. Evidence:
[`Run` and `RunLineage`](crates/canon-model/src/records/run.rs) and
[`canon-ingest`](crates/canon-ingest/src/lib.rs).

**Invariant:** replay and evaluation MUST use the recorded run inputs and
injected guidance. A current retrieval result is not a substitute for the
run's historical context.

### 3. Every completion has evidence.

`Task` completion carries an evidence note, while `EvidenceRecord` joins the
claim to task/scenario/run where available and carries verdict, lifecycle,
flag, digest, ordering, surface references, and optional approval. `canon-gate`
checks coverage, ledger state, staleness, trust, and fabrication markers;
malformed evidence is no evidence. A green test command alone is not a
canonical completion claim.

Evidence: [`EvidenceRecord`](crates/canon-model/src/records/evidence.rs) and the
[`canon-gate` trust spine](crates/canon-gate/src/lib.rs).

**Invariant:** a completion MUST be backed by the evidence set required by its
policy and risk tier; absent, malformed, stale, or fabricated evidence MUST
remain a visible gate failure.

### 4. Every risky action has accountable approval.

Approval is a typed `EvidenceApproval` attached to evidence; it records
approver, role, and timestamp. The risk gate evaluates effect-aware risk rules
and reuses the closed gate failure vocabulary. This records an attestation,
not a claim that an external identity system has verified a person. Production
or sensitive-data deployments still require the deployment's own identity and
capability controls; a prompt prohibition is not a sandbox.

Evidence: [`EvidenceApproval` and `EvidenceRecord`](crates/canon-model/src/records/evidence.rs),
[`canon-gate/src/risk.rs`](crates/canon-gate/src/risk.rs), and the repository
policy sources.

**Invariant:** a risky effect MUST have the policy-required accountable
approval before it is treated as complete; a field declaration alone MUST NOT
be described as enforcement.

### 5. Every learned rule has measured provenance.

Raw `Trajectory` evidence and distilled `StrategyItem` memory are different
layers. Distillation is deterministic and content/time-derived; newly
distilled strategies start quarantined, while entries retain source
provenance and role/regime scope. Retrieval excludes quarantined, rejected,
rolled-back, and demoted entries (legacy `lifecycle: null` rows remain
readable only for compatibility). Promotion eligibility uses occurrence or
paired CRN gates, but activation additionally requires a paired evaluation
with finite, positive measured uplift and zero regressions plus a
policy-pinned SSH detached signature from a configured principal declared as
human (the signature authenticates the principal, not humanity or
authorization outside policy). Replay
uses the recorded guidance snapshot rather than a fresh lookup.

Evidence: [`canon-learn`](crates/canon-learn/src/lib.rs),
[`strategy`](crates/canon-learn/src/strategy.rs), and
[`trajectory`](crates/canon-learn/src/trajectory.rs).

**Invariant:** no learned rule becomes canonical guidance merely because it is
frequent or recent. It MUST retain source evidence and pass the configured
measurement/approval boundary; unknown metrics, absent uplift, contradiction,
or regression MUST remain a visible refusal or support demotion/rollback.
Canon currently publishes no measured uplift result, so retrieval MUST NOT be
described as improving agent outcomes.

## Storage and lifecycle

`canon.yaml` is the repository configuration source; its optional `storage:`
block (`mode: local`, `attachments: git | lfs`) is the whole storage
configuration. Durable authored specs, reviews, divergences, evidence, findings,
and strategies are written to the git-backed ledger; live task/run state
to `.canon/progress.db`; raw trajectories live in the learn store under
`.canon/learn/`. `canon-store`'s `placement` resolves the place of a kind, not
callers branching on a backend.

Records live in the repository, or on a canon server as
[the design](docs/design/040-server.md) describes. A repository on a server
keeps only a `remote:` pointer in `canon.yaml`. The server then holds its
settings and records, in the same layout, and a client keeps none. With a git
host for the records that host has the state that counts, and the server's
folder is a copy of it.
A branch, commit or pull request is a link on a change, never a place where
records live.

Ingest normalizes external dialects before storage. Gates judge canonical
evidence. Learn consumes retained trajectory/verdict data and returns
provenance-bearing guidance. Reports consume a pinned read of the same view
layer. None of these layers may promote a provider projection or empirical
memory into canonical source implicitly.

## Change discipline

Before changing a boundary, update the canonical source and its acceptance
surface, then regenerate provider projections with `canon skills install` as
appropriate. Update the knowledge index when a source, projection, or memory
path changes. Keep historical change documents as historical records; do not
rewrite them to make this map appear current.

The optional execution-provider and multi-agent directions from the audit are
not current Canon runtime contracts. They remain disabled unless paired
behavioral evidence demonstrates a measurable, risk-adjusted improvement and
the corresponding approval/security boundary is implemented.
