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

==**A repository that sets `reviews.max_rounds` in `.canon/policy.yaml` cannot record a plan review or a finding in a round past the cap, or in a round lower than one already recorded for the same change and stage, unless an over-cap write names the escalation that allowed it. `canon gate check` reports each over-cap round that carries no escalation.**==

- A repository whose `.canon/policy.yaml` parses and has no `reviews:` key behaves exactly as today. A policy file that does not parse is refused by the two write commands (F1 Step 3), because canon cannot tell whether it sets a cap.
- New repositories get `reviews: { max_rounds: 3 }` in the policy `canon init` writes.
- The escalation is a reference that the writing actor claims for the human decision, such as a guillotine ticket or a memory id. canon stores it with the actor and does not judge it. It is a recorded claim, not a human act.
- A backward round is refused at write time only. The gate judges rounds over the cap, not backward ones.

## User flow

- F1: An owner sets the cap in `.canon/policy.yaml`, and canon reads it.
- F2: A reviewer records a plan review, and canon checks the round against the cap and the plan rounds already recorded.
- F3: A reviewer records a finding, and canon checks its round against the cap and the rounds already recorded in the finding's stage.
- F4: `canon gate check` reports over-cap rounds that carry no escalation.
- F5: `canon init` writes the cap into a new repository's policy.

## Step detail

### F1 The policy key

Step 1: `.canon/policy.yaml` takes a new top-level section `reviews:` with one key, `max_rounds`, an integer of at least 1. `reviews` is added to `KNOWN_TOP_LEVEL_KEYS` in sorted order. The policy schema is generated again. `canon/skills/reference/canon-policy.md` lists the key and its starter text.

Step 2: `PolicyResolution` resolves the section in the same pattern as `spec_coverage`. An absent section means no cap. A valid section yields the cap. A malformed section yields an invalid-section diagnostic, which the gate reports once as a `review-round-cap` violation. Malformed means `reviews: null`, `reviews: {}`, `max_rounds` of 0, negative, fractional or a string, or an unknown key under `reviews`.

Step 3 (failure): `canon reviews brief` and `canon findings create` are refused with `CONFIG_INVALID` reason `POLICY` when the `reviews:` section is malformed (the refusal carries no `error.field`: `.canon/policy.yaml` is not part of the call's input, so the message names the `reviews` section) or when `.canon/policy.yaml` does not parse at all. A cap check never runs against a cap it could not read, and an unparsable file never silently turns the cap off.

Step 4: Commands read the cap only when the policy holds `reviews:`. They load no extra ledger state when the key is absent.

### F2 Plan review rounds

Step 1: The checks run in this order: argument checks, policy read (F1 Step 3), the existing identical-repeat path (`unchanged`), then the cap, then backward, then the escalation check.

Step 2: With a cap of M, `canon reviews brief <change> --round N` is refused when N > M, with code `REVIEW_ROUND_CONFLICT`, reason `OVER_CAP`, exit 2, field `/round`. The hint names the cap, `--escalation`, and the human escalation the team rule asks for. Nothing is written.

Step 3: With a cap set, the command is also refused when N is lower than the highest plan round already recorded for the change, across all digests of its brief, with reason `BACKWARD`. `next_round` already counts rounds this way. N equal to the highest recorded round is allowed only for a digest already reviewed at that round, so a second reviewer can record the same round, but an edited brief cannot be reviewed again under the old round number. When N is both over the cap and backward, `OVER_CAP` is reported.

Step 4: `--escalation <REF>` lets an over-cap write through. `REF` is one line of text in one of three shapes: `guillotine#<digits>`, a memory id (`MEM-` followed by the id), or an `https://` URL. The plan review stores it as `plan.escalation: { ref, actor }`. A backward round is not lifted by an escalation.

Step 5 (failure): `--escalation` is refused when the round is within the cap, or when the policy sets no cap. The refusal is `REVIEW_ARGUMENT_INVALID` with reason `ESCALATION_UNNEEDED`, field `/escalation`. An escalation is recorded only when it lifted something.

Step 6 (failure): An `--escalation` that is blank, multi-line, or not one of the three shapes is refused with `REVIEW_ARGUMENT_INVALID` reason `ESCALATION_SHAPE`, field `/escalation`.

Step 6a: `REVIEW_ARGUMENT_INVALID` today has no reasons table, and its meaning in `cli_error.rs` names only `reviews scenario` and `reviews change`. Its meaning is widened to `reviews brief`, and a reasons table with `ESCALATION_UNNEEDED` and `ESCALATION_SHAPE` is added. `FINDING_ARGUMENT_INVALID` gains the same two reasons.

Step 7: The delegation hints that print `canon reviews brief … --round <next>` (the next-round hints in `delegation.rs`) say, when the next round exceeds the cap, that the round needs an escalation to the human and show `--escalation`.

### F3 Finding rounds and stages

Step 1: Each finding stores its stage, `stage: plan` or `stage: code`, decided once at write time. If `--review` names a plan review, active or archived (a plan review is archived when the same reviewer records the next one), the finding is in the plan stage. Otherwise, and also when `--review` is absent, it is in the code stage. The gate reads the stored stage. A finding written by an older canon has no `stage`; the gate derives it the same way, reading archived reviews as well as active ones. The cap and the backward rule count rounds per change and per stage, so a code review starts at its own round 1 after three plan rounds. The plan stage's rounds are the rounds of its plan reviews and of its plan-stage findings together.

Step 1a: Finding ids and the `(change, round, seq)` key are unchanged. Both stages share the seq space of a round number, so a code-stage finding at round 1 takes a seq that no plan-stage finding at round 1 holds; `FINDING_EXISTS` still refuses an occupied seq.

Step 2: `canon findings create --change <C> --round N` applies the F2 order and checks with the same code. `OVER_CAP` applies when N > M. `BACKWARD` applies when N is lower than the highest round already recorded in the finding's stage. Staged findings count as well as committed ones (the same set `highest_seq` reads). The rule also holds within one `--input` batch, in batch order. The existing refusals `FINDING_ARGUMENT_INVALID` (round 0) and `FINDING_EXISTS` (occupied seq) come first.

Step 3: An equal round is always allowed for findings, because one round raises many findings.

Step 4: `--escalation <REF>` behaves as in F2 Steps 4–6 and is stored as `escalation: { ref, actor }` on the finding. The argument errors use `FINDING_ARGUMENT_INVALID`.

Step 5: `canon findings close` carries `escalation` unchanged into the closed version. Closing an escalated round-4 finding does not make it read as unescalated.

Step 6: `canon reviews scenario` and `canon reviews change` take no round today and stay as they are. The cap reaches code review through the round of its findings.

### F4 Gate check

Step 1: A new gate check `review-round-cap` (a new `FailureClass`) runs only when the policy sets `reviews:`. Without the key it reports nothing and reads no ledger state.

Step 2: It reports one violation per change, stage and round over the cap when that round is not covered. An escalated record at round R covers every over-cap round of the same change and stage up to and including R. The subject is `<change>#plan.<round>` or `<change>#code.<round>`. The message names the records and the cap. Because a backward round can never be written, old unescalated rounds 4 and 5 are cleared by one escalated record at round 5 or above, never by a new round-4 record.

Step 3: Only open changes are judged. A change is open when its latest `change_state` decision is neither `dropped` nor `deferred`, and `change_state::shipped` (`crates/canon-cli/src/change_state.rs`, derived from subject versions and the first approval) does not report it shipped. A new change on a subject that already shipped is judged as usual. A repository that turns the cap on is graded on open work, not on its history.

Step 4: The ship guard does not run the full gate, so the check is wired into it. `shipped_gate_gaps` (`crates/canon-cli/src/subject.rs`, which `run_move` and `canon status` share) adds the `review-round-cap` violations of the subject's changes. `gate_refusal.rs` maps the class. The violation is not waivable by a status override; the escalation is the way through.

Step 5 (failure): Records written by an older canon carry no `escalation` and no `stage`. They are judged by their round and their derived stage (F3 Step 1), within the Step 3 scope.

### F5 New repositories

Step 1: The starter policy that `canon init` writes (`policy_level.rs`) includes `reviews:` with `max_rounds: 3` at every level. Existing repositories and their policy files are not changed, and `canon migrate` does not add the key.

## Acceptance

- F1 Scenario: with `reviews: { max_rounds: 3 }`, `canon gate check` reports no `policy-keys` violation, `reviews brief --round 4` is refused, and `--round 3` is written. Without `reviews:`, `--round 7` is written as today.
- F1 Scenario (failure path): `reviews: null`, `reviews: {}`, `max_rounds: 0`, `-1`, `2.5`, `"3"` and an unknown key under `reviews:` each give one `review-round-cap` violation. Each one also makes `reviews brief` and `findings create` refuse with `CONFIG_INVALID` reason `POLICY`. A `policy.yaml` that does not parse makes both commands refuse the same way.
- F2 Scenario: with cap 3, two reviewers each record `--round 3` on the same digest. `--round 4 --escalation guillotine#1` is written, and the record carries `plan.escalation.ref = "guillotine#1"` and its actor. A delegation hint whose next round is 4 names `--escalation`. A plan-stage finding naming the round-1 plan review after that review was archived is stored with `stage: plan`.
- F2 Scenario (failure path): with cap 3, `--round 4` is refused with `REVIEW_ROUND_CONFLICT`/`OVER_CAP`, exit 2, and nothing is written. After round 2, the brief is edited. A new `--round 1` and a new `--round 2` on the new digest are both refused with `BACKWARD`. `--round 3 --escalation guillotine#1` (within the cap) and `--escalation` without a cap are refused with `REVIEW_ARGUMENT_INVALID`/`ESCALATION_UNNEEDED`. `--escalation "x"` is refused with `ESCALATION_SHAPE`.
- F3 Scenario: with cap 3, a plan stage at round 3 is followed by a code-stage finding with `--round 1`, a free seq and no `--review`, which is written with `stage: code`. `--round 4 --escalation MEM-VIV-2612-0000-0` in the code stage is written with the escalation stored. Closing that finding keeps its escalation, and `review-round-cap` still passes.
- F3 Scenario (failure path): with cap 3 and `write.promote: manual`, a staged code-stage finding at round 2 makes a later `--round 1` refused with `BACKWARD`. An `--input` batch of round 2 then round 1 is refused at its second element. `--round 4` without escalation is refused with `OVER_CAP`. An occupied seq is still refused with `FINDING_EXISTS` first.
- F4 Scenario: with cap 3, an open change holding round-4 findings, one of which carries an escalation, passes `review-round-cap`. A change that `change_state::shipped` reports shipped, holding round-5 records without escalation, also passes, and so does a dropped one.
- F4 Scenario (failure path): with cap 3, an open change holding unescalated code-stage findings at rounds 4 and 5, written before the key was set, fails `review-round-cap` with subjects `<change>#code.4` and `<change>#code.5`. `canon subjects move --to shipped` is then refused, and a status override does not lift it. A new round-4 finding is refused with `BACKWARD`. One escalated round-5 finding clears both violations. Without the key, the same ledger passes.
- F5 Scenario: `canon init` in an empty repository writes `.canon/policy.yaml` with `reviews.max_rounds: 3`.
- F5 Scenario (failure path): `canon migrate` on an existing repository whose policy has no `reviews:` adds nothing, and its policy digest is unchanged.
- Regenerated and updated together:
  - the CLI spec, the error code registry (`cli_error.rs`, including the widened `REVIEW_ARGUMENT_INVALID` meaning and its new reasons table, and `schema_codes.rs`) and `atip_reasons.rs`;
  - the `arg_rules` row for `--escalation`;
  - the policy, review and finding schemas (`escalation` and `stage`);
  - both 17-entry `FailureClass` lists, the gate selftest fixture, `gate_refusal.rs`, `shipped_gate_gaps`, and the dispatch length assertions;
  - the starter text in `canon-policy.md` and the starter pin in `tests/init.rs`;
  - the conformance expectations.
- `just lint`, the touched test files and `canon gate check` on this repository pass.

## Questions and assumptions

1. Assumption: an over-cap round still needs an escalation when the earlier round left only P2/P3 open. The team rule stops review once a round has no P0/P1, so a round past the cap is itself the decision the escalation records.
2. Assumption: plan rounds count across every digest of a change's brief, as `next_round` counts them. An edit after an approval is the same stage, not a new one, so it can cost an escalation at round 4.
3. Assumption: code-stage findings may repeat the highest round without limit; only the round number is capped. Findings record `reviewed_sha` and `code_tree`, so a later release could allow an equal round only for a code tree already reviewed at that round, as F2 Step 3 does for plan digests. This release leaves that out to keep the change to the round number.
4. Assumption: the cap is opt-in for existing repositories. A default of 3 for all would turn every open change holding round-4+ history red on upgrade. New repositories get it from `canon init` (F5). A later release may make 3 the default once the repositories have been swept.
5. Assumption: write commands read the working-tree `policy.yaml` whatever its approval state, as they do for every other key; only the gate fails closed on a changed approved policy. `reviews.max_rounds` is therefore not a separate approval-held key.
6. Assumption: a repository that sets the key pins canon 0.61 or later, because an older canon reports `reviews:` as an unknown top-level key.
7. Assumption: the canon repository itself turns the cap on in its own policy in a follow-up chore, after this release ships.

## Out of scope

- A round notion for `canon reviews scenario` and `canon reviews change`.
- Checking what an escalation reference points to (guillotine, memory).
- The design-review exception (rubric 4.0.0 improvement rounds); design reviews do not go through canon findings rounds.
- Turning the cap on in existing repositories, including this one.

Approved: journey 2026-12-20T12:33:54Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MA9PT0293Q8F9PTF9KENXA2H)" (delegated to orchestrator architecture-owner under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA9PT0293Q8F9PTF9KENXA2H) (code tree ebd3fdab464338934cae319672b73a44b36bcccf) (brief sha256:3722ee69029d019ad73ea1607b57c7ef4b5f768b60918d4541f44a1a61f3b015)
