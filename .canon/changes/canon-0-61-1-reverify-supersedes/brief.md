---
kind: feature
touches: []
---
# A later passing verify supersedes the earlier one at gate check, as workflow progress counts it

Source: `monotide-haus/canon#328` (2026-12-21, two cases in a consumer repository on canon 0.60.0).

## Intent

A workflow step can be verified more than once. In both reported cases a role verified a step against an artifact receipt, the receipt was committed later with different bytes, and the role verified the step again against the current file. `canon workflows status` then shows the step verified by the latest pass. `canon gate check` still reports `stale-evidence` on the first verify, because it re-checks every passing verify since the step was last marked done. The ledger is append-only, so the change can never become clean: the only exits are rewriting the receipt back, which makes the second verify stale, or deleting the first event file by hand. The gate must re-check the same verifications that `canon workflows status` counts.

## Desired outcome

==**After a step is verified again with a pass, `canon gate check` re-checks only the verifications that settle the step now. A superseded pass no longer yields `stale-evidence` or `malformed-evidence`, and a stale or malformed pass that still counts does.**==

- Under `verify.mode: all`, each workflow role's latest pass counts, as `canon workflows status` shows it. Another role's latest pass is kept and re-checked, as today.
- Under any other mode, the latest pass of the step counts, whatever `--workflow-role` each pass carries and whether or not the step lists verifier roles.
- A new `done`, a `skip` or a failing verify of the step clears the counted passes, as today.
- No new command and no change to the record format: superseding is a reading of the existing events.
- A later pass that records no evidence, where the step's verify evidence is optional, supersedes an earlier pass that recorded an artifact. That artifact is then no longer re-checked. This is accepted, because the later pass is the one that settles the step.
- The 0.61.1 changelog says that a ledger whose only violation was a superseded stale verify becomes clean on upgrade.

## User flow

- F1: A role verifies a step again after its artifact changed, and `canon gate check` counts only the verification that settles the step now.

## Step detail

### F1 The gate re-checks the passes that settle the step

Step 1: The user records `canon workflows verify` with a pass for a step that already has a passing verify since its last `done`. Under `verify.mode: all` the new pass replaces the earlier pass of the same workflow role; a pass without a role and a pass with an empty role are the same role. Under any other mode the new pass replaces the earlier pass of the step. Passes are ordered by their event sequence.

Step 2: `canon gate check` re-checks the artifact evidence of the counted passes only. A step contributes at most one re-checked pass per role under `verify.mode: all`, and one under any other mode.

Step 3 (failure): When a counted pass recorded an artifact whose bytes changed since, gate check reports `stale-evidence` on that event, as today. When the artifact no longer has the keys the step requires, it reports `malformed-evidence`, as today. A superseded pass is reported for neither.

Step 4 (failure): The checks that a verification came from another session and actor than the step's `done` (`WORKFLOW_SELF_VERIFY`), and that roles under `verify.mode: all` used distinct sessions (`WORKFLOW_VERIFY_SESSION_COLLISION`), still apply to every verify event, superseded ones included. Superseding changes only which artifacts are re-checked.

## Acceptance

- Default mode, artifact verify evidence: role A passes with artifact bytes D1, the artifact changes to D2, role A passes again with D2. `canon gate check` reports no `stale-evidence` for the step.
- Same, then the artifact changes to D3 without a new verify: gate check reports `stale-evidence` on the second verify event only.
- Same as the first case, but after the second pass the artifact loses a key the step requires: gate check reports `malformed-evidence` on the second event only.
- Default mode with roles A and B in the verifier list: A passes with D1, the artifact changes, B passes from another session with D2. Gate check reports nothing for A's event.
- `verify.mode: all` with roles A and B, each verifying from its own session: A passes on artifact a1, B passes on artifact b1, a1 changes, A passes again from a third session. Gate check reports nothing for A's first event, A's second event or B's event. When b1 then changes, it reports `stale-evidence` on B's event only.
- A step without a verifier role list: a pass with `--workflow-role x` and a later pass with no role, the first one stale: gate check reports no `stale-evidence`.
- A superseded pass recorded by the session that marked the step done still yields `WORKFLOW_SELF_VERIFY`.
- `canon gate check --diff <range> --change <slug>` gives the same answers on the same ledgers.
- A failing verify or a new `done` after the passes clears them, as today.

## Questions and assumptions

- Assumption: superseding follows what `canon workflows status` counts, not the actor or the session. Under `verify.mode: all` the seat is the role, so another person of the same role verifying again takes the seat. Under any other mode one pass settles the step, so the latest pass counts.

## Out of scope

- `#327` (retiring a verify without a new verify), `#348` (two clones give the same event sequence number) and `#349` (binding a workflow role to the writer).

Approved: journey 2026-12-22T05:58:35Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAE41RQFGN86WYHPYJX270N9)" (delegated to orchestrator journey/pit-wall-SEN.mac under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAE41RQFGN86WYHPYJX270N9) (code tree 35f74a64e3e26d3f2251dffd34a472aa4ebf0756) (brief sha256:900cae1f7ae63f4aa0d1d918a43c4ff3fbaf46864ce85d72d21b5d0d77e70cdc)
