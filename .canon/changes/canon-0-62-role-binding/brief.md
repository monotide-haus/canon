---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: detail, reason: "refusal reasons the user reads" }
---
# A workflow version says who may write its roles

Source: `monotide-haus/canon#349`.

## Intent

A workflow step can name the roles that do and verify it. canon only checks that the given role is on the step's list. A coordinator declared as orchestrator can record a step done as implementer, and `gate check` stays clean. Teams cannot tell from the records whether their workflow ran as designed.

## Desired outcome

==**A locked workflow version says who may write each of its roles, and which roles one actor or session may not both hold on one change.**== `workflows done`, `workflows verify` and `gate check` enforce it.

This proves that each counted record's claims match the declaration, and that no claimed actor or session took two separated roles. It does not prove identity: canon role, actor and session are claims. A writer who declares another role or actor passes. canon refuses a `--session` that differs from the harness's session variable; clearing that variable lifts the refusal.

A change that follows only workflows without these rules behaves as today.

## User flow

1. F1 The author sees role names anyone may claim → adds `roles` and `separate` to a new version and locks it → that version carries the rules.
2. F2 A writer sees a step to record → runs `done` or `verify` → canon writes a fitting record and refuses any other.
3. F3 A maintainer sees `gate check` report a counted record that breaks a rule → has a permitted writer record the step again → ==**the check passes.**==

## Step detail

### F1 Declaring

```yaml
roles:
  implementer: { as: implementer, actor: "impl-.*" }
separate:
  - [implementer, owner]
```

- `as` lists canon roles the writer declares. `actor` lists regular expressions that must match the whole actor id. Each takes one value or a list. A writer needs one match in every key given.
- A role not listed under `roles` has no writer rule.
- `workflows check` refuses an unknown canon role, a bad expression, an empty entry, a group under two roles and a name no step lists.
- With `extends`, a record must satisfy `roles` of its own version and of every version that one extends. Groups add up. ==**A child can narrow a rule, never loosen it.**== `workflows check` refuses a child's `as` that shares no value with the parent's.
- `workflows show --effective` prints the rules and the version each comes from.

### F2 Recording

- Every `done` and `verify` naming a bound role is checked, also under `--dry-run`. A mismatch is `WORKFLOW_ROLE_DENIED`, reason `WORKFLOW_WRITER_MISMATCH`. A record naming no role holds none.
- A record counts while it settles its step, as `gate check` reads it today. Counted `done` and passing `verify` records hold roles.
- A group applies from the change's first record under a version that has it. It then covers the change's records under every version.
- A write is refused, reason `WORKFLOW_ROLE_SEPARATION`, when its own actor or session would then hold two roles of one group.
- A refusal writes nothing. It names the rule and its version, what the writer declared, any conflicting record, and the command for a permitted writer.

### F3 Checking and correcting

- `gate check` and the move to shipped report each counted record that breaks a rule, with its event id and the command that replaces it. A replaced record is not reported.
- The fix is recording again; in a separation conflict, either side. A new `done` reopens later steps, as today.
- `workflows status` counts records as today.

## Acceptance

- F1: `workflows check` refuses a misspelt role name and a one-role group. Editing a locked rule is refused like any edit of a locked version.
- F2, the #349 case: a version binds `implementer` to `as: implementer`. This write ==**is refused and writes nothing**==:

  ```
  CANON_ROLE=orchestrator canon workflows done <change> --workflow <id>@<version> --step <step> --workflow-role implementer --actor coordinator --session <own>
  ```

  The refusal gives this command for the implementer's own session to run:

  ```
  canon workflows done <change> --workflow <id>@<version> --step <step> --workflow-role implementer --as implementer --actor <its id>
  ```
- F2: a coordinator adding `--as implementer` passes that rule. With `implementer` and `owner` separated, it then cannot record an `owner` step under the same actor or session.
- F2: a child version that omits its parent's rule still refuses the #349 write.
- F3: one actor records both separated roles under an unbound workflow. The change then records another step under the bound one. `gate check` fails. Recording one side again from another actor and session clears it.
- A change with no record under a version with rules gets the same writes, status and gate results as on 0.61.1.

## Questions and assumptions

- Assumption: trigger waivers stay as today. A waiver names no workflow, so the trigger's waiver roles remain claims, and a waiver can still lift a forced version.
- Assumption: an unbound version's records have no writer rule. Only triggers and a scale level's `always` force the bound version.
- Assumption: agents sharing a harness session count as one, as in self-verification. Separated roles need separate sessions.
- Assumption: the format stays `workflow/1`. canon 0.61.1 refuses the new keys, so every reader upgrades before a repository publishes one.

## Out of scope

- `#348`: two checkouts giving one sequence number.
- Proving who a writer is. A host that knows its sessions decides from its own records.
- `workflows skip`, which names no role.
- Any outside catalog of roles or agents.
