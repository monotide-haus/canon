---
kind: feature
touches: []
---
# canon holds atip-check 0.18.0

Source: canon's command line is judged in CI by an older checker.

## Intent

canon's CI judges its command line with atip-check 0.10.1. Contract 2.1, which canon needs in order to remember the plan it showed, is judged only from 0.18.0. Since 0.10.1 the checker also holds rules canon was never asked about: one refusal for each malformed command line, what a refused or repeated idempotency key leaves behind, a check over nothing, and credentials in a next step.

## Desired outcome

==**atip-check 0.18.0 judges canon at L2 with no rule left out in silence, and every answer that changes for a caller is listed in the changelog.**==

## User flow

1. F1 A caller sends a malformed command line → canon refuses it with the reason and field the contract gives that case → the caller reads the same refusal from any tool of the contract.
2. F2 A caller retries a call under its idempotency key → the key holds what was done and nothing of a refused call → the retry runs or is answered as before.
3. F3 A check is asked about nothing → canon does not answer that all is well → the caller sees there was nothing to judge.
4. F4 CI runs the checker → every rule that applies to canon judges it → ==**a rule that does not apply is named with its reason.**==

## Step detail

### F1 The refusals

| Command line | canon 0.62 | Now |
|---|---|---|
| an option that takes a value is given none | `INPUT_INVALID` `INVALID_VALUE` at the option | `INPUT_INVALID` `SYNTAX` at `""` |
| an option that takes one value is given twice | `INPUT_INVALID` `CONSTRAINT` at the option | `INPUT_INVALID` `SYNTAX` at `""` |
| a value is joined to a switch | `INPUT_INVALID` `SYNTAX` at the switch | `INPUT_INVALID` `SYNTAX` at `""` |
| a value given apart starts with `-` (`--summary -x`) | refused, at `""` or at the option | `INPUT_INVALID` `SYNTAX` at `""`; write it `--summary=-x` |
| an unknown option and no command | `INPUT_INVALID` `UNKNOWN_ARGUMENT` | `OPERATION_REQUIRED` |

- `-abc`, `-f=v` and an operand too many stay `INPUT_INVALID` `SYNTAX` at `""`.
- With `field` `""`, the message and the hint name the option as canon declares it, and never the value given. Where the element is no option or is an operand too many, the hint names the operation's schema.
- All stay refusals with exit 2. Message texts may change with the reason.
- What canon accepts stays accepted: a switch given again, `canon help <command>`, `--json` before the command.
- The conformance expectations show any further answer that changes; the changelog lists each as old → new, and says that a value starting with `-` is written `--option=value`.

### F2 Keys

- canon writes a key's receipt only after the call succeeded, under the write lock, so a refused call leaves its key free. A dry run takes no key. No destructive command takes one.
- A call that failed halfway or was killed leaves no receipt, and running it again is safe. `briefs approve`, `policy approve` and a signed `strategies promote` or `rollback` note their writes before the first one. So does `evidence add` with a signed risk approval. The next call of the same operation finishes or drops what was noted, and answers `unchanged` where it is done.
- An unsigned `evidence add` writes its record in one rename and does not write the same record twice; the files it binds are stored by their content.
- An `evidence add` or `add-all` asked to commit and killed after staging is finished by running it again. The record moves to the ledger, once. This alone changes for a caller.
- The checker's fixture gains the keyed batches it sends twice.

### F3 Nothing to check

- `gate check` and `format` over nothing already fail as `UNVERIFIABLE`; the checker's fixture now asks them.
- `workflows check` with no workflow keeps answering ok, and so does `roadmap check` without a `roadmap:`: both are optional. The checker's fixture notes name the two, with this reason.
- ==**A roadmap that `canon.yaml` configures and whose file is missing no longer answers ok to `roadmap check`.**== Today it still does, unless `roadmap.require_present` or `--strict`. Now it fails, exit 1.
- `gate check` gets no new way to fail. It passes as before and names the missing roadmap as an advisory; with `roadmap.require_present` it still fails.

### F4 No silent exemption

- No next step or hint carries a credential: no canon argument holds one.
- The rules for HTTP, MCP and streams do not apply: canon offers none of them.

## Acceptance

- F1: ==**each case of the table, and `-abc`, `-f=v` and an operand too many, is refused as written, without the value in the answer.**== Failure: a switch given twice is not refused.
- F2: a commit refused for a stale digest leaves its key usable. A keyed `briefs approve` stopped after its first write is finished by the same call. So is an `evidence add --promote` stopped after staging. Failure: without promotion asked for, the record stays staged.
- F3: `gate check` over an empty repository is `UNVERIFIABLE`. A configured roadmap with no file fails `roadmap check`; `gate check` passes and names it. Failure: without `roadmap:`, `roadmap check` answers ok.
- F4: `atip check --level L2 --deep` with 0.18.0 passes. Failure: a rule it could not judge for want of a fixture entry fails the run.

## Questions and assumptions

- Decision: the refusals follow the contract even where canon's own reason said more; `field` is `""` because the fault is the command line's.
- Decision: `roadmap check` asks about the roadmap, so a configured one with no file fails it. The gate turns no repository red for it unless `require_present` asks for that.
- Assumption: no caller branches on `CONSTRAINT` for a repeated option.

## Out of scope

- Remembering a plan (contract 2.1); it follows as its own change.
- canon's `jsonschema`, which stays at its version beside the one `atip` links.

## Materials

- [Subsystem boundaries](ARCHITECTURE.md#subsystem-boundaries): the command line is the surface agents read.

Approved: journey 2026-12-23T17:40:28Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAHZ8T8N1B9EQWPBH8MBM668)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHZ8T8N1B9EQWPBH8MBM668) (code tree 9c81e4e56367e2c777c8c43aa1ab1afde0a6029f) (brief sha256:23462a8364137f43fdbe0d30bc67c47250187bfcfab4352c0ec10948e437ff4d)
