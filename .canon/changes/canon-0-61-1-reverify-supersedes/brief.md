---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "intent"
    reason: "function names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "function names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "function names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "function names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "function names, record fields and command names are the exact contract surface this change specifies"
---
# A later passing verify supersedes the earlier one at gate check, as progress counts it

Source: `monotide-haus/canon#328` (2026-12-21, two cases in a consumer repository on canon 0.60.0). A step of a workflow was verified twice by the same workflow role: the first `workflows verify` recorded the digest of an artifact receipt, the receipt was committed later with different bytes, and the role verified again against the current file. `canon gate check` still reports `stale-evidence` on the first verify event, so the change can never become clean: the ledger is append-only and the only exits are rewriting the receipt back (which makes the second verify stale) or deleting the first event file. Base `0bfbf8708`. Files read: `crates/canon-cli/src/workflow/commands.rs` (`event_integrity_violations`, the `active_verify_events` map and the artifact re-check loop), `crates/canon-cli/src/workflow/progress.rs` (`replay_tracks`, `Track.verified_roles`), `crates/canon-cli/src/workflow/write.rs` (`write_event`, `EventCall::Verify`).

## Intent

Progress already counts only the verifications that settle a step now: `replay_tracks` keeps the latest passing verify of the step (`verified`), and under `verify.mode: all` the latest pass of each workflow role (`verified_roles`). The gate's artifact re-check does not: it keeps every passing verify since the step's last `done` in a list and re-hashes each one. An earlier verify whose artifact was legitimately revised and verified again therefore stays a violation forever. The gate must re-check the same set progress counts.

## Desired outcome

==**After a step is verified again with a pass, `canon gate check` re-checks only the verifications progress counts: under `verify.mode: all` the latest pass of each workflow role, otherwise the latest pass of the step. A superseded pass no longer yields `stale-evidence` or `malformed-evidence`, and a stale or malformed counted pass still does.**==

- Under `verify.mode: all`, the latest pass of each other role of the step is kept and re-checked, as today.
- Under any other mode, with or without a verifier role list and whatever `--workflow-role` each pass carries, the latest pass of the step supersedes every earlier one.
- A `done`, `skip` or failing verify of the step clears the set, as today.
- No new command and no change to the record format: superseding is a reading of the existing events.
- A later pass that records no evidence (where the step's verify evidence is optional) supersedes an earlier pass that recorded an artifact digest, so that artifact is no longer re-hashed. This is accepted: it is the pass progress counts.
- The 0.61.1 CHANGELOG entry says that a ledger whose only violation was a superseded stale verify becomes clean.

## User flow

- F1: A role re-verifies a step after its artifact changed, and gate check counts only the new verification.

## Step detail

### F1 The gate re-checks the passes progress counts

Step 1: In `event_integrity_violations`, a passing verify of a step replaces the earlier passing verify that has the same key in the set the artifact re-check reads, instead of being added beside it. The key is the event's workflow role under `verify.mode: all` (an absent and an empty role are the same key) and one key for the whole step under any other mode. The order is the events' `seq` order the function already walks.

Step 2: The artifact re-check of verify evidence runs over that set, so the step contributes at most one re-checked verify per key: the latest pass since the step's last `done`.

Step 3 (failure): When a counted pass records a digest that no longer matches its artifact on disk, gate check reports `stale-evidence` on that event, as today; a malformed artifact reports `malformed-evidence`, as today. A superseded pass is reported for neither.

Step 4 (failure): The independence checks that run on every verify event (`WORKFLOW_SELF_VERIFY`, `WORKFLOW_VERIFY_SESSION_COLLISION`) still run on superseded events; superseding affects only the artifact re-check.

## Acceptance

- Default mode, artifact verify evidence: role A passes with digest D1, the artifact changes to D2, role A passes again with D2. `canon gate check` reports no `stale-evidence` for the step.
- Same, then the artifact changes to D3 without a new verify: gate check reports `stale-evidence` on the second verify event only.
- Same as the first, but the second pass writes an artifact that breaks the step's `requiredKeys` after it is recorded: gate check reports `malformed-evidence` on the second event only.
- Default mode with roles A and B in the verifier list: A passes (D1), the artifact changes, B passes from another session (D2). Gate check reports nothing for A's event, as progress counts only B's pass.
- `verify.mode: all` with roles A and B, each verifying from its own session: A passes (artifact a1), B passes (artifact b1), a1 changes, A passes again from a third session. Gate check reports nothing for either of A's events or B's event; when b1 then changes, it reports `stale-evidence` on B's event only.
- A step without a verifier role list: a pass with `--workflow-role x` and a later pass with no role, the first stale: no `stale-evidence`.
- A superseded pass recorded by the session that marked the step done still yields `WORKFLOW_SELF_VERIFY`.
- The same ledgers through `canon gate check --diff <range> --change <slug>` give the same answers.
- A failing verify or a new `done` after the passes clears them, as today (existing tests keep passing).

## Questions and assumptions

- Assumption: under `verify.mode: all` an absent `workflow_role` and an empty one are the same role, as `replay_tracks` treats them.
- Assumption: superseding follows progress, not the actor or the session: under `verify.mode: all` the seat is the role, so a different person of the same role verifying again takes the seat; under any other mode one pass settles the step, so the latest pass is the one that counts.

## Out of scope

- `#327` (supersede a verify without a new verify), `#348` (two clones assign the same `seq`), and `#349` (binding a workflow role to the writer).
