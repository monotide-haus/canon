---
touches: []
---

# Single-answer product board reading and default roadmap file

## Materials

- [Plan Graph Stage 5](docs/design/020-plan-graph.md#stages)

## Intent

Product dashboards and operators currently make several separate calls to assemble one repository's live work state, milestone progress, subject status, directive progress, and optional status-file layers, and then recompute cross-links and blockers themselves. Meanwhile, records-only repositories created on a server without an edited configuration file cannot store or read a roadmap unless the default roadmap path works out of the box.

## Desired outcome

One read operation answers everything a product board needs for a single repository from a single consistent snapshot, exposed through both the command line and the server HTTP endpoints. In addition, repositories that omit a roadmap section in their configuration can store and validate a roadmap at the default roadmap path and read it automatically across board, milestone, roadmap check, and status reads without affecting repositories that have no roadmap file.

## User flow

- F1: Read a repository's product board in one answer from the command line or the server.
- F2: Read a repository's product board when optional files are absent, sources are unreadable, or private works are hidden from the caller.
- F3: Save a roadmap document at the default roadmap path in a repository that has no explicit roadmap configuration.
- F4: Read milestones, roadmap checks, status, and the board from the default roadmap path when present, and stay unaffected when absent.

## Step detail

### F1: Single-answer product board reading

A caller invokes the board read operation for a repository. The answer returns a single snapshot timestamp, repository identifier, overall health, summary counts, blocked items, unlinked work identifiers, recent activity timeline, unread source notices, and uncounted private work count.

Each work row includes its identity, state, kind, title, requester, target repositories, code references, close time, holder details, claim and checkpoint times, open questions, milestone memberships, quiet bucket, active waits, overdue waits, referenced directives, branches, unknown-milestone flag, already-done status, stale-meaning notices, and integrity flags for unverified links, missing activity timestamps, empty-evidence closes, and missing directive back-references.

Each milestone row includes its identity, title, order, state, target, owner, priority, late and partial flags, dependencies, directives, remaining count, counted progress, linked work identifiers, typed links, adopted changes, blockers, and unread notices.

Each subject row includes its identity, title, status, coverage counts, open blocker count, and blocking reasons. Directives include summary counts and individual directive rows for directives referenced in the repository or requested by the caller. When a configured status file is present, its layers, rows, and waiting questions are passed through verbatim.

The server exposes the board read over its v2 operation API and its web API using the caller's read permissions and full works context.

### F2: Honest degradation on missing data, unreadable sources, and private works

When a repository has no roadmap file or no status file, the board still succeeds and omits optional status-file fields while reporting an empty milestone list. When a work belongs to a private repository or private work the caller may not read, the board omits its protected details, reports the uncounted private work total, and marks affected milestones accordingly. When an external item source cannot be read, the board lists the unread source and preserves partial results rather than failing the request. Non-read methods on the web board endpoint are refused.

### F3: Saving a roadmap at the default path without explicit configuration

In a repository whose configuration omits a roadmap section, a caller saves a valid roadmap document at the default roadmap text path through the text write operation. The server and command line accept the write, validate the roadmap structure, and make it visible in text listings and reads. When the caller submits malformed JSON, an unsupported schema version, a dependency cycle, or manual status fields, the write is refused with a validation error and any prior file remains unchanged.

### F4: Automatic reading of the default roadmap path

When the default roadmap file exists in a repository with no explicit roadmap section, roadmap checks, milestone reads, status summaries, and board reads automatically load and evaluate it. When that file does not exist and no roadmap section is configured, all of those reads succeed cleanly with no missing-file violations or advisories. Repositories that explicitly configure a roadmap section keep their configured path and requirements unchanged.

## Acceptance

- A single board read returns consistent works, milestones, subjects, directives, blockers, timeline, health, and optional status-file layers from one repository snapshot.
- The server serves the board read over both the v2 operation endpoint and the web API read endpoint, refusing non-read methods on the web endpoint.
- Repositories with no roadmap file, unreadable item sources, or private works hidden from the caller receive an honest partial board answer without leaking protected details.
- Writing a valid roadmap document to the default roadmap path succeeds when no roadmap section is configured, while invalid roadmap documents are rejected and rolled back.
- Reading milestones, roadmap checks, status, and the board uses the default roadmap file automatically when present and produces no violations when absent.

## Questions and assumptions

- Assumption: In this release, the board operation answers for a single repository per call; multi-repository aggregation remains the caller's responsibility until a later release.
- Assumption: Explicit roadmap configurations continue to default their path to the existing configured convention when the roadmap section is present, while the new default path applies only when the roadmap section is omitted.

## Out of scope

- Server-wide multi-repository rollup in a single board call.
- Historical trend calculation across past commits.
- Editing configuration or policy files through the text write endpoint by non-admin callers.

Approved: journey 2026-12-29T13:43:32Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB10KCQCWRFWXTBW7PNNAYKK)" (delegated to orchestrator board-brief-approver under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MB10KCQCWRFWXTBW7PNNAYKK) (code tree 5612c9738fe2d5651b101efb38c54f6a90df5375) (brief sha256:ff18f0fae6e00bdcd9e5e530c8d2e17f951906d34f599066c737f578b2760a4f)
