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
| an unknown option and no command | `INPUT_INVALID` `UNKNOWN_ARGUMENT` | `OPERATION_REQUIRED` |

- All stay refusals with exit 2. Message texts may change with the reason.
- What canon accepts stays accepted: a switch given again, `canon help <command>`, `--json` before the command.
- The conformance expectations show any further answer that changes; the changelog lists each as old → new.

### F2 Keys

- canon writes a key's receipt only after the call succeeded, under the write lock, so a refused call leaves its key free. A dry run takes no key. No destructive command takes one.
- Nothing changes for a caller here. The checker's fixture gains the keyed batches it sends twice.

### F3 Nothing to check

- `gate check` and `format` over nothing already fail as `UNVERIFIABLE`; the checker's fixture now asks them.
- `workflows check` in a repository with no workflow keeps answering ok, and so does `roadmap check` without a roadmap.
- ==**Both are optional to configure: their absence is what the answer reports.**==

### F4 No silent exemption

- No next step or hint carries a credential: no canon argument holds one.
- The rules for HTTP, MCP and streams do not apply: canon offers none of them.

## Acceptance

- F1: ==**each case of the table is refused as the last column says.**== Failure: a switch given twice is not refused.
- F2: a commit refused for a stale digest leaves its key usable. Failure: the key of a call that succeeded answers that call again and writes nothing.
- F3: `gate check` over an empty repository is `UNVERIFIABLE`. Failure: a repository with records and no violation is clean.
- F4: `atip check --level L2 --deep` with 0.18.0 passes. Failure: a rule it could not judge for want of a fixture entry fails the run.

## Questions and assumptions

- Decision: the refusals follow the contract even where canon's own reason said more; `field` is `""` because the fault is the command line's.
- Assumption: no caller branches on `CONSTRAINT` for a repeated option.

## Out of scope

- Remembering a plan (contract 2.1); it follows as its own change.
- canon's `jsonschema`, which stays at its version beside the one `atip` links.

## Materials

- [Subsystem boundaries](ARCHITECTURE.md#subsystem-boundaries): the command line is the surface agents read.
