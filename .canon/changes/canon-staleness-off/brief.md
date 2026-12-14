---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "intent"
    reason: "policy keys, failure classes and settings are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "policy keys, failure classes and settings are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "policy keys, failure classes and settings are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "policy keys, failure classes and settings are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "policy keys, failure classes and settings are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "scope"
    reason: "policy keys, failure classes and settings are the spelling of what this change adds"
  - rule: "prose.key-sentence"
    section: "outcome"
    reason: "the items are independent; no single one is the key"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the items are independent; no single one is the key"
  - rule: "prose.length"
    section: "outcome"
    reason: "each mode, the risk check and the refusal of a wrong value are read in one place"
---
# The commit-based staleness check can be turned off

Source: journey, 2026-12-14 (「커밋에 따른 stale.. 이거.. 끌 수 있게 해줘. 빠르게 빌딩하는 과정에 이것때문에 CI, test 느려지기도 하더라고」), canon `7e8d3dcb5` `crates/canon-gate/src/staleness.rs`, `policy.rs`, `risk.rs`, `crates/canon-cli/src/gate.rs`; plan review round 1 `01M9T44NB450CZ60K3Y23A5RFE`.

## Intent

`canon gate check` degrades green evidence to `stale-evidence` once the code moves under it: a changed path that matches the record's surface, or HEAD more than `staleness.max_commits_behind` commits past the record. The check is always on. While a team builds fast, every few commits turn the suite stale, so CI and the tests run again only to re-attest unchanged behaviour, and every gate run asks git for the history of each green cell whose code tree is not the current one. The owner wants to turn the check off. Today the only way is a trick, `surface_scoped: false` with the largest `max_commits_behind`, which still asks git for each cell and says nothing of intent.

## Desired outcome

- `.canon/policy.yaml` takes `staleness: { mode: off }`. With it, `canon gate check` reports no `stale-evidence` from commits: neither the surface diff nor the `max_commits_behind` ceiling runs, and the staleness check starts no git process.
- Under `mode: off`, `canon status` also asks git nothing for staleness and prints no `STALENESS_UNRESOLVABLE` warning, because its own staleness read (`unresolvable_cells`) follows the same setting.
- `mode: warn` runs the check and reports each cell it would degrade as one item of an advisory of kind `stale_evidence` in `canon gate check` (text and `--json` `advisories[]`), the first 20 items and the total. The gate's exit is as if the cells were green.
- `mode: require` is today's behaviour. It is the default when `mode` is absent, so a repo that changes nothing behaves as before. This differs on purpose from `experimental.evidence_binding`, where an absent section means off: staleness has been on for every repo since it shipped.
- The risk-tier approval check (`risk_tiers`) keeps judging approvals against commits in every mode. It computes the staleness it needs itself, so `off` never makes an old approval count as current. The mode does not change the risk check: under `off` and `warn` an approval older than a commit that changed its paths still fails it, as under `require`. With `risk_tiers` declared, that check still reads git.
- `stale-evidence` that is not about commits stays on in every mode: a bound file whose bytes are gone, and `spec_coverage.require_ci_run`'s `other_code_tree`.
- A `mode` other than `off`, `warn` or `require`, or an unknown key under `staleness:` (such as `enabled`), is refused the way `experimental.evidence_binding` refuses one: an `uncovered-cell` violation that names the allowed values or keys, so a typo fails closed and is never silently ignored.
- `canon context` shows `mode` beside `max_commits_behind` and `surface_scoped`.
- Switching staleness off is a policy change, so `POLICY_APPROVAL_STALE` asks for `canon policy approve` as for any other edit.

## User flow

1. F1 The owner sets `staleness: { mode: off }` and approves the policy → `canon gate check` stops degrading evidence by commit.
2. F2 The owner sets `mode: warn` → the gate passes, and the cells that would be stale are listed in one advisory.
3. F3 The owner leaves `mode` out or writes `require` → nothing changes from 0.54; a wrong value fails the gate.

## Step detail

### F1 Off

The staleness check returns no violation and starts no git process. `max_commits_behind` and `surface_scoped` may stay in the file and are ignored while `mode` is `off`. Other parts of canon that read history (remote mode, `canon migrate`, the risk-tier check) are not changed by this setting, so a shallow CI checkout is enough only when none of them is in use.

### F2 Warn

Each cell the check would degrade appears once in the `stale_evidence` advisory, with the same detail text a violation has today. Other violations, including the non-commit `stale-evidence` kinds, still fail the gate.

### F3 Require and wrong values

The check runs as in 0.54. A wrong `mode` value or an unknown key under `staleness:` is an `uncovered-cell` violation whose detail names the allowed values or keys.

## Acceptance

- F1 Scenario: in a repo whose green evidence is two commits behind HEAD with `max_commits_behind: 1` and a matching surface change, `mode: off` gives no `stale-evidence` violation, and the gate passes with no `git` on the `PATH` when no other history reader is configured. Failure path: the same repo with `mode` absent reports `stale-evidence`.
- F1 Scenario: under `mode: off` a bound file whose bytes are gone still reports `stale-evidence`.
- F1 Scenario: in a depth-1 clone under `mode: off`, `canon status` prints no `STALENESS_UNRESOLVABLE`.
- F1 Scenario: with `risk_tiers` declared and `mode: off`, an approval made before a commit that changed its paths does not count. F2 failure path: the same repo under `mode: warn` fails the gate through the risk check.
- F2 Scenario: under `mode: warn` the same repo exits 0 and `advisories[]` holds one `stale_evidence` item for the cell. Failure path: under `mode: warn` a missing bound file still fails the gate.
- F3 Scenario: `mode: sometimes` and `enabled: false` each fail the gate with an `uncovered-cell` violation naming the allowed values or keys. Scenario: `canon context` prints `mode`.

## Questions and assumptions

- Assumption: `mode` with `off`, `warn`, `require` is the right spelling because `experimental.evidence_binding` already uses it; `enabled: false` would add a second convention.
- Assumption: canon's own `.canon/policy.yaml` keeps `require` with `max_commits_behind: 300`; the owner decides separately whether canon itself turns it off.

## Out of scope

- Making the staleness check faster while it stays on.
- `require_ci_run`, the bound-artifact check, chore re-verification and `code_scopes`, which compare trees and are not commit staleness.
- Changing the default from `require`.

## Materials

- Read: `crates/canon-gate/src/staleness.rs`, `policy.rs` (`StalenessPolicy`, `BindingMode`), `risk.rs` (staleness use at 71-76, `diff-tree` at 208-238), `ci_run.rs`, `crates/canon-cli/src/gate.rs` (`advisories`), `crates/canon-cli/src/context.rs` (the staleness line), `canon/skills/reference/canon-gate.md`, `canon-policy.md`.
- Docs and surfaces to change: `canon-policy.md` gets a `staleness:` section; `canon-gate.md` the `stale-evidence` row, the `fetch-depth` comment (which history readers remain) and the unresolvable paragraph; the `STALENESS_UNRESOLVABLE` entry in `cli_error.rs`; the advisory kind list and schema in `gate.rs`; the `canon context` staleness line and its JSON.
- Searched `forca memory search "canon staleness max_commits_behind"`: no entry on turning staleness off. The 0.52 "CI speed" item was the command catalog, not staleness.

Approved: journey 2026-12-14T13:24:33Z — "journey approved in guillotine #783: 이 digest로 승인" (relayed by orchestrator canon-PER via guillotine) (code tree dd05cef356723be69ec08b9c2266eb82d22cc8c5) (brief sha256:a5857c2eb049e6394576da1ddc9b74d81dcc216552e8276da046a9ef2223d8ff)
