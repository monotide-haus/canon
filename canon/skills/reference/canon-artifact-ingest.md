# canon-artifact-ingest

`canon ingest-records` turns a repo's canon-native ARTIFACTS — the
outputs of review and divergence work — into the regime-keyed
verdict trajectories that strategy memory and the reward gate consume
(see `canon-learn`). One pass runs the adapters, normalizes, derives
verdicts, and writes idempotently.

## `canon ingest-records [--repo <dir>] [--watch]`

```bash
# one pass over the repo's artifacts
canon ingest-records
# a specific repo
canon ingest-records --repo ../svc
# poll loop
canon ingest-records --watch
```

Source roots resolve from `canon.yaml`'s `artifacts.sources` config
(ledger/divergence roots and `native_records`) — generic, never a
hardcoded path; ordinarily the consumer repo's own roots. Unconfigured =
no scan for that family.

**Done when:** the pass exits `0` and reports no malformed artifact;
`canon query --kind trajectory` lists the new trajectories. A rerun over an
unchanged corpus writes nothing (`trajectories_skipped_duplicate`).

## The adapters

Each reads one artifact family and emits a normalized event keyed by that
family's join key:

- **`divergence`** — parity/divergence reports → verdict keyed by the
  lane derived from the report's on-disk path.
- **`ledger`** — review ledger records → verdict; the record's
  trust-level tag (`@reviewed`/`@ratified`) rides through as a
  passthrough `trust_level` field, not collapsed into one "success"
  bucket. (The other adapters carry no trust-level concept.)

## Verdict derivation

Verdict derivation is a pure function from a normalized event to an
optional verdict `{role, polarity, becomes}`:

- A matched mapping row → a verdict for that role.
- No mapped row → NO verdict. A ledger `run` record, for one, produces
  none — deliberate, not a gap.

## Idempotence — a re-ingest is a no-op

Write-identity is content-digest based: the digest derives both the
`regime_key` `<hash>` segment and the trajectory write-identity. Before
writing, the driver does a regime-key existence check — a second ingest
over an unchanged corpus re-derives the identical id and persists zero
new trajectories (reported as `trajectories_skipped_duplicate`).

## Reading a role's own verdict stream

Verdicts persist regime-keyed (`<role>/<repo>/<area>/<hash>`), so a
role-scoped agent reads only its own lane — the same regime namespacing
`canon retrieve --for-role <r> --regime <k>` and `canon strategies` query. This
verdict stream is the evidence the reward gate scores when deciding
promotion/demotion.

## What this skill does NOT cover

- Strategy promotion/demotion mechanics — see the `canon-learn` skill;
  this skill only produces the verdict evidence promotion reads.
- The `regime_key` grammar itself — see `canon-retrieve`, which derives
  the same key via the `canon regime-show` serializer.