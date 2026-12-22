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
# A later passing verify by the same workflow role supersedes the earlier one at gate check

Source: `monotide-haus/canon#328` (2026-12-21, two cases in a consumer repository on canon 0.60.0). A step of a workflow was verified twice by the same workflow role: the first `workflows verify` recorded the digest of an artifact receipt, the receipt was committed later with different bytes, and the role verified again against the current file. `canon gate check` still reports `stale-evidence` on the first verify event, so the change can never become clean: the ledger is append-only and the only exits are rewriting the receipt back (which makes the second verify stale) or deleting the first event file. Base `0bfbf8708`. Files read: `crates/canon-cli/src/workflow/commands.rs` (`event_integrity_violations`, the `active_verify_events` map and the artifact re-check loop), `crates/canon-cli/src/workflow/progress.rs` (`replay_tracks`, `Track.verified_roles`), `crates/canon-cli/src/workflow/write.rs` (`write_event`, `EventCall::Verify`).

## Intent

Progress already treats the latest passing verify of a role as the one that counts: `replay_tracks` keeps one entry per workflow role and a later pass replaces it. The gate's artifact re-check does not: it keeps every passing verify since the step's last `done` in a list and re-hashes each one. An earlier verify whose artifact was legitimately revised and re-verified by the same role therefore stays a violation forever. The gate must re-check the verifications that settle the step now, the same set progress counts.

## Desired outcome

==**After a role verifies a step again with a pass, `canon gate check` re-checks only that role's latest passing verify of the step; the earlier verify of the same role no longer yields `stale-evidence` or `malformed-evidence`, and a stale latest verify still does.**==

- Verifies of other roles of the same step are each kept and re-checked, as today.
- A step with no verifier role list: every passing verify carries no workflow role, so the latest pass supersedes the earlier ones.
- A `done`, `skip` or failing verify of the step clears the set, as today.
- No new command and no change to the record format: superseding is a reading of the existing events.

## User flow

- F1: A role re-verifies a step after its artifact changed, and gate check counts only the new verification.

## Step detail

### F1 The latest verify of a role is the one the gate re-checks

Step 1: In `event_integrity_violations`, a passing verify of a step replaces any earlier passing verify of the same step with the same workflow role (an absent role counts as one role, the empty one) in the set the artifact re-check reads, instead of being added beside it. The order is the events' `seq` order the function already walks.

Step 2: The artifact re-check of verify evidence runs over that set, so each role of the step contributes at most one re-checked verify: its latest pass since the step's last `done`.

Step 3 (failure): When the latest passing verify of a role records a digest that no longer matches its artifact on disk, gate check reports `stale-evidence` on that event, as today; a malformed artifact reports `malformed-evidence`, as today. An earlier pass of the same role that was superseded is reported for neither.

Step 4 (failure): The independence checks that run on every verify event (`WORKFLOW_SELF_VERIFY`, `WORKFLOW_VERIFY_SESSION_COLLISION`) still run on superseded events too; superseding affects only the artifact re-check.

## Acceptance

- A workflow whose step requires artifact verify evidence: role A verifies with digest D1, the artifact changes to D2, role A verifies again with D2. `canon gate check` reports no `stale-evidence` for the step.
- Same, but the artifact then changes to D3 without a new verify: gate check reports `stale-evidence` on the second verify event only.
- Under `verify.mode: all` with roles A and B: A verifies (D1), the artifact of B's evidence is unchanged, A re-verifies after a change (D2). Gate check reports nothing for B's verify and nothing for A's first verify.
- A step without a verifier role list: two passes by different sessions, the first stale: no `stale-evidence`.
- A failing verify or a new `done` after the passes clears them, as today (existing tests keep passing).

## Questions and assumptions

- Assumption: an absent `workflow_role` and an empty one are the same role, as `replay_tracks` treats them (it ignores both for `verified_roles` and keeps the latest pass in `verified`).
- Assumption: superseding is per workflow role, not per actor or session, because the step's verifier contract names roles; a different person of the same role re-verifying is the same seat.

## Out of scope

- `#327` (supersede a verify without a new verify), `#348` (two clones assign the same `seq`), and `#349` (binding a workflow role to the writer).
