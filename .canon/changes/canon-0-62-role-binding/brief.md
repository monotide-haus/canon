---
kind: feature
touches: []
waive:
  - { rule: prose.code-citation, section: detail, reason: "refusal reasons the user reads" }
---
# A workflow version says who may write its roles

Source: `monotide-haus/canon#349`.

## Intent

A workflow step can name the roles that do and verify it. canon only checks that the given role is on the step's list. A coordinator declared as orchestrator can record a step done as implementer, and `gate check` stays clean. The records cannot show whether the workflow ran as designed.

## Desired outcome

==**A locked workflow version says who may write each of its roles, and which roles one actor or session may not both hold on one change.**==

This proves that, among the records that settle steps now, writers' claims match the declaration and no actor or session holds two separated roles. Replaced and reopened records are not judged. It does not prove identity: canon role, actor and session are claims. A writer who declares another role or actor passes. A differing `--session` is refused only while the harness's session variable is set.

A change that follows only workflows without these rules behaves as today.

## User flow

1. F1 The author sees role names anyone may claim → adds `roles` and `separate` to a new version and locks it → that version carries the rules.
2. F2 A writer sees a step to record → runs `done` or `verify` → canon writes a fitting record and refuses any other.
3. F3 A maintainer sees `gate check` report a record that breaks a rule → has a permitted writer record again → ==**that violation is gone.**==

## Step detail

### F1 Declaring

```yaml
roles:
  implementer: { as: implementer, actor: "impl-.*" }
separate:
  - [implementer, owner]
```

- `as` lists canon roles; `actor` lists regular expressions for the whole actor id. Each takes a value or a list, and a writer matches every key given.
- With `extends`, a record must satisfy `roles` of its version and of every version that one extends. Groups add up. ==**A child can narrow a rule, never loosen it.**==
- `workflows check` refuses:
  - an unknown canon role, a bad expression, an empty entry, a group under two roles, a name no step lists;
  - a role with no canon role common to all its `as` lists in the chain; disjoint `actor` patterns are not detected;
  - a child override adding a name to a parent's `role` or `verify.role` list that holds a name under `roles` or `separate`.
- `workflows show --effective` prints the rules and the version each comes from.

### F2 Recording

- Every `done` and `verify` naming a role under `roles` is checked, also under `--dry-run`. A mismatch is `WORKFLOW_ROLE_DENIED`, reason `WORKFLOW_WRITER_MISMATCH`.
- Counted records are the `done` settling a step as `workflows status` computes it, awaiting verification included, and that `done`'s current passes. Current means the latest pass, or each role's under `verify.mode: all`. Only counted records hold roles.
- A group applies from the change's first record under a version that has it, to the change's records under every version.
- Reason `WORKFLOW_ROLE_SEPARATION` refuses only a new record naming a grouped role whose actor or session holds another of its group. What the write replaces or reopens drops out first. A successful write names conflicts among older records.
- A refusal writes nothing. It names the rule, its version, the declaration, any conflicting record and a permitted writer's command.
- A suggested command keeps the call's or record's `--evidence`, `--from` and `--result`, and changes only the writer's declaration.

### F3 Checking and correcting

- `gate check` and the move to shipped report counted records that break a rule, with event ids and the replacing command. Dropped and deferred changes are not judged by these rules.
- The fix is recording again. In a conflict, prefer the verification's side, else the later step. A new `done` reopens later steps and needs verifying again; the output names what it reopens.

## Acceptance

- F1: `workflows check` refuses a misspelt role name, a one-role group, and a child renaming a ruled `implementer` to `builder`.
- F2, the #349 case: a version binds `implementer` to `as: implementer`. This write ==**is refused and writes nothing**==:

  ```
  CANON_ROLE=orchestrator canon workflows done <change> --workflow <id>@<version> --step <step> --workflow-role implementer --actor coordinator --session <own>
  ```

  The refusal names the correcting command `canon workflows done … --workflow-role implementer --as implementer`, with the implementer's `--actor` and `--session`.
- F2: a coordinator adding `--as implementer` passes that rule. With `implementer` and `owner` separated, it then cannot record an `owner` step under that actor or session, even before verification.
- F2: a child version that omits its parent's rule still refuses the #349 write.
- F3: one actor records both separated roles under a workflow without rules. Another writer's write under a version separating them succeeds and names the conflict; `gate check` reports it. Recording one side again from another actor and session removes that violation.
- A change with no record under a version with rules gets the same writes, status and gate results as on 0.61.1.

## Questions and assumptions

Assumptions:

- Trigger waivers stay as today. They name no workflow, so waiver roles remain claims and a waiver can lift a forced version.
- A version without rules has no writer rule. Only triggers and a scale level's `always` force a version with rules.
- Agents sharing a harness session are one writer, as in self-verification.
- The format stays `workflow/1`. canon 0.61.1 refuses the new keys, so readers upgrade before a repository publishes one.

## Out of scope

- `#348`: two checkouts giving one sequence number.
- Proving who a writer is. A host that knows its sessions decides from its own records.
- `workflows skip`, which names no role.
- Any outside catalog of roles or agents.

Approved: journey 2026-12-22T14:17:56Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAF1FNHPYFY0CGZ6X303GMQS)" (delegated to orchestrator abyss under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF1FNHPYFY0CGZ6X303GMQS) (code tree 2edcd2fb0ebceea09a7369f68bd5760effe2b8ad) (brief sha256:a548d7b36018d5e512747b4b535503f9cf932ca600fc34376e196491f96b6eb8)
