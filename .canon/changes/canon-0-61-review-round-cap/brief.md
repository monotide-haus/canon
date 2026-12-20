---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "command names, flags, policy keys, record fields, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "command names, flags, policy keys, record fields, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "command names, flags, policy keys, record fields, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the record fields and policy keys they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the flows are independent; no single scenario is the key"
---
# Review round cap: `reviews.max_rounds` refuses rounds past the cap unless an escalation is recorded

Source: `monotide-haus/canon#321` and the design comment on it (canon-owner, 2026-12-20). Directive 238 relayed by the secretariat (buzz `b121da8c`) asks for a mechanical three-round cap. Team review rule: at most 3 rounds per stage, and P0/P1 left after round 3 goes to the human. Base `68699d505`. Files read: `crates/canon-cli/src/review.rs` (`run_brief`), `crates/canon-cli/src/cli/review.rs` (`ReviewBriefArgs`), `crates/canon-cli/src/finding.rs` (`check_add`, `run_add`), `crates/canon-cli/src/delegation.rs` (`plan_reviews`, `next_round`, `open_blockers`), `crates/canon-model/src/files/policy_yaml.rs`, `crates/canon-gate/src/policy.rs` (`PolicyResolution`), `crates/canon-gate/src/dispatch.rs`, `crates/canon-gate/src/failure_class.rs`, `crates/canon-cli/src/cli_error.rs`, `crates/canon-cli/src/schema_codes.rs`.

## Intent

Review rounds have no limit in canon today. `canon reviews brief --round N` and `canon findings create --round N` accept any N of at least 1. Nothing checks that N follows the rounds already recorded or stays under a cap. In `rhodeve/pelago`, the brief `d03-vault-transit-unification` reached plan round 5, and canon gave no sign. The team rule is three rounds per stage, then the open blockers go to the human. A repository that wants that rule enforced has no way to say so in its policy.

## Desired outcome

==**A repository that sets `reviews.max_rounds` in `.canon/policy.yaml` cannot record a plan review or a finding in a round past the cap, or in a round lower than one already recorded for the change, unless the write names the escalation that allowed it. `canon gate check` reports any such record that has no escalation.**==

- A repository without the key behaves exactly as today.
- New repositories get `reviews: { max_rounds: 3 }` in the policy `canon init` writes.
- The escalation is a reference to the human decision (a guillotine ticket or a memory id). canon stores it on the record and does not judge it.

## User flow

- F1: An owner sets the cap in `.canon/policy.yaml`, and canon reads it.
- F2: A reviewer records a plan review, and canon checks the round against the cap and the rounds already recorded.
- F3: A reviewer records a finding, and canon checks its round the same way.
- F4: `canon gate check` reports over-cap records that carry no escalation.
- F5: `canon init` writes the cap into a new repository's policy.

## Step detail

### F1 The policy key

Step 1: `.canon/policy.yaml` takes a new top-level section `reviews:` with one key, `max_rounds`, an integer of at least 1. `reviews` is added to `KNOWN_TOP_LEVEL_KEYS` in sorted order. `crates/canon-model/schemas/policy-yaml.schema.json` is generated again. `canon/skills/reference/canon-policy.md` lists the key.

Step 2: `PolicyResolution` resolves the section in the same pattern as `spec_coverage`. An absent section means no cap. A valid section yields the cap. A malformed section (`max_rounds: 0`, a string, an unknown key under `reviews`) yields an invalid-section diagnostic. The gate then reports it once as a `review-round-cap` violation and never drops it silently.

Step 3 (failure): With a malformed section, `canon reviews brief` and `canon findings create` are refused with `CONFIG_INVALID` reason `POLICY` and field `/reviews`. A round check never runs against a cap it could not read.

### F2 Plan review rounds

Step 1: With a cap of M, `canon reviews brief <change> --round N` is refused when N > M, with code `REVIEW_ROUND_CAP`, reason `OVER_CAP`, exit 2, field `/round`. The hint names the cap and `--escalation`. Nothing is written.

Step 2: With a cap set, the command is also refused when N is lower than the highest plan round already recorded for the change, across all digests of its brief (the count `next_round` already uses). The code is `REVIEW_ROUND_CAP` with reason `BACKWARD`, and the hint names the highest round. The same N as the highest is allowed, because two reviewers may record the same round. A brief edited after approval does not restart the count at round 1.

Step 3: `--escalation <REF>` (one line of text: `guillotine#<N>`, a `MEM-…` id, or a URL) lets either write through. The plan review stores it as `plan.escalation: { ref, actor }`. canon does not check what the reference points to.

Step 4 (failure): `--escalation` given while the round is within the cap and not backward is refused with `INPUT_INVALID` reason `CONSTRAINT`, field `/escalation`. An escalation is recorded only when it lifted something.

Step 5 (failure): A blank or multi-line `--escalation` is refused with `INPUT_INVALID`, field `/escalation`.

### F3 Finding rounds

Step 1: `canon findings create --change <C> --round N` applies the same checks as F2 with the same codes. Reason `OVER_CAP` applies when N > M. Reason `BACKWARD` applies when N is lower than the highest finding round already recorded for the change.

Step 2: `--escalation <REF>` behaves as in F2 and is stored as `escalation: { ref, actor }` on the finding.

Step 3: `canon reviews scenario` and `canon reviews change` take no round today. They stay as they are, and the cap reaches code review through the round of its findings.

Step 4 (failure): The existing refusals (`FINDING_EXISTS` for an occupied seq, `FINDING_ARGUMENT_INVALID` for round 0) come first and are unchanged.

### F4 Gate check

Step 1: A new gate check `review-round-cap` (a new `FailureClass`) runs only when the policy sets `reviews.max_rounds`. Without the key it reports nothing.

Step 2: It reports one violation per change and stage whose records include a plan review or finding with round > M and no escalation. The subject is `<change>#plan.<round>` or `<change>#findings.<round>`. The message names the records and the cap.

Step 3: Changes whose subject is `shipped` or whose change state is closed (`dropped`, `deferred`) are not judged. A repository that turns the cap on is graded on open work, not on its history.

Step 4 (failure): Records written by a canon older than this change carry no `escalation` field. They are judged by their round alone, under the same Step 3 scope.

### F5 New repositories

Step 1: The starter policy that `canon init` writes (`policy_level.rs`) includes `reviews:` with `max_rounds: 3` at every level. Existing repositories and their policy files are not changed. `canon migrate` does not add the key.

## Acceptance

- F1 Scenario: a policy with `reviews: { max_rounds: 3 }` passes `canon gate check` `policy-keys`, and the resolved cap is 3. A policy without `reviews:` resolves to no cap.
- F1 Scenario (failure path): `max_rounds: 0`, `max_rounds: "3"` and an unknown key under `reviews:` each give one `review-round-cap` violation. `reviews brief` and `findings create` are refused with `CONFIG_INVALID` reason `POLICY`.
- F2 Scenario: with cap 3, `reviews brief --round 3` is written, and a second reviewer's `--round 3` is written too. `--round 4 --escalation guillotine#1` is written, and the record carries `plan.escalation.ref = "guillotine#1"`.
- F2 Scenario (failure path): with cap 3, `--round 4` is refused with `REVIEW_ROUND_CAP`/`OVER_CAP`, exit 2, and nothing is written. After round 2 is recorded, the brief is edited and a new `--round 1` is refused with `BACKWARD`. `--round 2 --escalation x` (within cap) is refused with `INPUT_INVALID`/`CONSTRAINT`. Without the key, `--round 7` is written as today.
- F3 Scenario: with cap 3, `findings create --round 3 --seq 1` is written. `--round 4 --seq 1 --escalation MEM-VIV-2612-0000-0` is written with the escalation stored.
- F3 Scenario (failure path): `--round 4` without escalation is refused with `OVER_CAP`. After a round-2 finding, `--round 1` is refused with `BACKWARD`. An occupied seq is still refused with `FINDING_EXISTS` first.
- F4 Scenario: with cap 3, a change holding round-4 records that carry an escalation passes `review-round-cap`. A shipped subject's change holding round-5 records without escalation also passes.
- F4 Scenario (failure path): with cap 3, an open change holding a round-4 finding without escalation (written before the key was set) fails `review-round-cap`, and the violation names the change and round. Without the key, the same ledger passes.
- F5 Scenario: `canon init` in an empty repository writes `.canon/policy.yaml` with `reviews.max_rounds: 3`.
- F5 Scenario (failure path): `canon migrate` on an existing repository whose policy has no `reviews:` adds nothing, and its policy digest is unchanged.
- The CLI spec, the error code registry (`cli_error.rs`, `schema_codes.rs`), conformance expectations and the policy schema are regenerated. `cargo clippy --workspace --all-targets -D warnings`, the touched test files and `canon gate check` on this repository pass.

## Questions and assumptions

1. Assumption: an over-cap round still needs an escalation when the earlier round left only P2/P3 open. The team rule stops review once a round has no P0/P1, so a round past the cap is itself the decision the escalation records.
2. Assumption: plan rounds count across every digest of a change's brief, as `next_round` counts them. An edit after approval is the same stage, not a new one.
3. Assumption: the cap is opt-in for existing repositories. A default of 3 for all would turn every ledger holding round-4+ history red on upgrade. New repositories get it from `canon init` (F5). A later release may make 3 the default once the repositories have been swept.
4. Assumption: `reviews.max_rounds` is part of the policy file like any other key, so changing it goes through `canon policy approve` like any other policy edit. It is not a separate approval-held key.
5. Assumption: the canon repository itself turns the cap on in its own policy in a follow-up chore, after this release ships.

## Out of scope

- A round notion for `canon reviews scenario` and `canon reviews change`.
- Checking what an escalation reference points to (guillotine, memory).
- The design-review exception (rubric 4.0.0 improvement rounds); design reviews do not go through canon findings rounds.
- Turning the cap on in existing repositories, including this one.
