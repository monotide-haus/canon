# canon-context

`canon context` is a capability QUERY over the same schema/policy/
vocabulary registry `canon format`/`canon gate` validate against — never
validation itself. It answers "what CAN I author in this repo, and how?":
record kinds + their envelope fields, enum domains, join-key grammars,
partition layout, policy-derived evidence requirements, the typed
authoring vocabulary, the review vocabulary (`review`: finding severities
and dispositions, Review fields, the active `require_review`; see
`canon-review`), and the CEL binding surface — folded into one
deterministic authoring surface.

## `canon context [--repo <dir>] [--json]`

```bash
# compact human outline (prompt-injectable)
canon context
# the full machine-readable surface
canon context --json
# resolve a specific repo's surface
canon context --repo ../other
```

The outline opens with a short header, then a blank line, then the
schema outline starting at `capabilityVersion:`:

```text
status: run `canon status` for this repo's subjects, gaps and next commands
warning: no policy: .canon/policy.yaml not found, so `canon gate check` requires no evidence, failure cases or review here
```

The `warning:` line appears when the policy file is absent or unreadable
or has no `spec_coverage` section (the gate then requires no evidence,
cases or review), or when that section is invalid (the gate refuses until
it is fixed); it is omitted when coverage is in force. `context` describes what CAN be
authored; `canon status` (see `canon-subject`) says where the repo stands
and what to run next. `--json` prints the `{ok, data, meta}` envelope: the
header adds no field, and `policy.spec_coverage`/`policy.diagnostics`
already carry the same fact. `--fields <list>` keeps only the named
top-level fields (`kinds`, `enums`, `policy`, `review`, …), spelled as the report spells them; an unknown name is
`INPUT_INVALID` (exit 2; `reason` `INVALID_VALUE`, `field` `/fields`, `expected` lists the selectable fields), and `meta.fields` lists the kept ones.

On a repository that still holds 0.27 canon state, `canon context` warns
and puts `canon migrate --json` first in `meta.next`: run `canon migrate`
(a preview), then `canon migrate --commit --plan-digest <digest from the
preview>`, then `canon skills-install`.

## Reproducible context packs and prompt bundles

Use an explicit, repository-relative JSON manifest when a run needs a
replayable snapshot. The manifest selects files; Canon copies their bytes into
an immutable content-addressed registry and records only metadata and digests
in the pack manifest.

```bash
canon context-packs create --manifest .canon/context-manifest.json
canon context-packs create --manifest .canon/context-manifest.json --repo ../my-repo --json
canon context-packs get sha256:<pack-digest> --repo . --json
canon context-packs verify sha256:<pack-digest>
```

`add` prints only the pack id by default, so captured content is never
written to concise terminal output. `--json` prints the pack manifest,
including selected-path metadata and content digests. `show` verifies the
manifest and immutable content objects before returning it; `verify` exits
nonzero when the pack is missing, stale, or tampered. Manifest paths must be
relative to the resolved repo, remain inside it, and contain no symlink;
missing or unsafe paths are rejected by the context-pack module.

**Done when:** `canon context-packs verify sha256:<pack-digest>` exits `0`;
`canon context-packs get` returns the manifest you recorded.

## Provider-neutral adapter responses

An execution provider may return a versioned response envelope for Canon to
validate. Validation is read-only: `canon` never starts a provider, interprets
provider-specific extension payloads, or enforces declared capabilities.

```bash
canon adapter-validate --response response.json
canon adapter-validate --response response.json --repo . --json
```

The envelope has `protocol_version: 1`, required `run_id`, `provider`,
`model`, and `context_pack_id`, a closed status vocabulary
(`succeeded`/`failed`/`aborted`), and strict filesystem/network/secrets
capability vocabularies. Evidence references are safe, relative references
with `sha256:<64-hex>` digests. Telemetry timestamps must be RFC3339 with
`ended_at >= started_at`, and counts/cost are nonnegative.

Core fields are closed and unknown fields are rejected. Provider-specific JSON
belongs only under opaque `extensions`; successful JSON output contains the
normalized core summary and extension key names, never extension payloads.
`--repo` can verify the referenced context pack; file-only validation reports
`context_join_verified: null`. A valid declaration is not a sandbox:
providers MUST enforce filesystem, network, and secret capabilities before
execution.

Version prompt inputs separately when several runs should share the same
prompt files:

```bash
canon prompts create --id reviewer@v1 \
  --manifest .canon/reviewer-prompt.json
canon prompts get reviewer@v1 --json
```

Prompt registration uses the same immutable content registry. `prompts get`
verifies the selected bundle and returns its metadata/digests; neither concise
output form includes captured prompt bytes.

- **A capability query, never validation:** `canon context` ALWAYS exits
  `0` with the full surface — even when `canon format` or
  `canon gate` would report diagnostics against the same repo. It reads
  only the schema/policy/vocabulary registry, never the corpus or the
  evidence ledger.
- `--repo` resolves through the same nearest-`canon.yaml`-ancestor walk
  `canon format`/`canon gate`/`canon retrieve` use: omitted or `.` walks up
  from cwd to the project root; any other explicit dir is used as-is.
- `--json` renders the full surface; the default renders a compact per-
  section outline. Both project from the identical resolution (byte-stable
  across runs).

## The surface sections

- **`kinds`** — each record kind's `{schema_version, envelope_fields,
  partition}`.
- **`enums`** — each enum domain's members (verdicts, statuses, lanes,
  roles, polarity, …).
- **`joinKeys`** — the join-spine grammar string per key (`regime_key`,
  `session_id`, `task_id`, …).
- **`policy`** — the resolved `policy.yaml`-derived evidence/trust
  requirements per kind, plus `clean` and the policy `diagnostics`
  (an unknown top-level key is one). In `--json`, `spec_coverage` and
  `evidence_binding` are objects keyed like `policy.yaml`, with booleans
  as booleans and lists as arrays (an empty `scope`/`case`/`lane` means
  unfiltered):

  ```json
  "spec_coverage": {"require_evidence": true, "scope": ["building", "verifying"],
    "exclude_lanes": ["process"], "require_cases": ["failure"],
    "require_review": {"scope": ["verifying", "shipped"], "distinct_actor": true, "block_on_findings": true}},
  "evidence_binding": {"mode": "warn", "strength": "report", "case": ["failure"], "lane": [], "scope": []}
  ```

  `spec_coverage` is `null` when absent, `require_review` is `null` when
  its sub-section is absent, and `evidence_binding` is omitted when absent.
  A present but unusable section is `{"invalid": "<detail>"}`. The text
  outline keeps its one-line summaries (`spec_coverage: INVALID — …`).
- **`review`** — finding severities and dispositions, the Review fields,
  and `requireReview`: `{"scope": [...], "distinctActor": true,
  "blockOnFindings": true}`, or `null` when review is not required
  (absent, or `spec_coverage` is absent or invalid).
- **`vocab`** — the typed authoring vocabulary (directive/enum/evidence-
  kind index) + its content-hash version.
- **`cel`** — the per-kind CEL binding surface: the bindable
  `record.<field>` names + types and the callable function allowlist a
  `policy.yaml` `applies_when:`/predicate may reference. The agent-facing
  answer to "what can a CEL predicate for this kind reference?"

## Single source of truth

`canon context` never re-derives a schema/policy/enum list of its own — it
resolves through the same shared schema, policy, and vocabulary loaders
the validators use. A schema edit propagates to `canon context`'s output
AND `canon format`'s diagnostics from one edit site, never two.

## Reading an "expected one of: …" validator error

When `canon format` rejects an out-of-domain enum value it emits:

```
`not-a-real-kind` is not a valid value for `kind` of `run` (expected one of: run, review, divergence, …)
```

The `expected one of:` member list is the SAME enum domain `canon context
--json`'s `enums.<field>` reports for that kind — so to fix the artifact,
pick a member `canon context` lists. Both read the member list off the
same schema, no hand-maintained second copy.

## What this skill does NOT cover

- `canon format`'s full violation taxonomy — see `canon-fmt`;
  this skill only covers reading its enum diagnostic against the surface.
- Authoring a typed task atom — see `canon-vocab`; `canon context`'s `vocab`/`cel` sections
  tell you what's declarable, not how to declare it.
- `policy.yaml` CEL authoring semantics — see `canon-policy`; this skill
  only surfaces the bindable identifier/function set per kind.