---
kind: feature
touches: []
---
# canon remembers the plan it showed

Source: after a preview, the commit still asks for a digest somebody has to copy.

## Intent

A caller previews a destructive command, reads the plan, and then copies its digest into the commit. canon already made that digest and already knows which session read the answer, so the copy adds nothing but a place to go wrong. Contract 2.1 lets a tool remember the plan it last showed a session.

## Desired outcome

==**A session that previewed a plan commits it with `--commit` alone, and no session commits a plan it was not shown.**==

## User flow

1. F1 A session previews a destructive command → canon notes the plan's digest for that session → the next step it prints commits without a digest.
2. F2 The session runs the same command with `--commit` → canon carries out the plan that session was last shown → the answer says it was committed.
3. F3 What the plan was made from changed since the preview → canon changes nothing and refuses the plan as stale → the caller previews again.
4. F4 A session commits what it was not shown → canon refuses and leads to the preview → ==**nothing changes.**==

## Step detail

### F1 The preview

User names: `CANON_SESSION`, `/planDigest`, `/commit`.

- This holds for every command that previews a plan and commits it under a digest.
- The session is the one `CANON_SESSION` names, else the harness's own. An argument such as `--session` never names it.
- A successful preview replaces what this session was shown before for the same request. A further page of a plan, a refused preview and a failed one change nothing.
- The note lies in the git directory and is never tracked. It holds the digest alone.
- On a canon server one folder serves every caller, so a note belongs to the caller's token and session together.
- Where the note is held, the printed next step leaves the digest out. The answer still carries the digest.
- Every answer of every command declares contract 2.1 instead of 2.0.
- The schema marks the commands that remember, and no longer asks a digest of their `--commit`.
- The changelog lists these, the shorter next step and the stale refusal at `/commit`.

### F2 The commit

- The commit gives the same request as its preview: the same command, repository and arguments. The paging and field controls do not count.
- ==**A commit whose digest matches uses the note up as its work begins, whatever it then does.**== Two commits cannot use one preview, and the next commit needs a new one. No time limit applies.
- A digest given with `--plan-digest` wins and works as today.

### F3 A stale plan

- A remembered digest that no longer fits is refused as `PLAN_STALE` at `/commit`, with a fresh preview as the next step.

### F4 Nothing remembered

- No session, no preview by this session, a note already used, or no git directory: the commit without a digest is refused as today, `INPUT_INVALID` `CONSTRAINT` at `/planDigest`.
- The refusal's hint names the preview to run. Where no session is named, it says so.
- Where nothing can be remembered, the printed next step keeps the digest, and a commit with it runs.
- `workflows retire`, `findings settle` and a relayed `migrate` take the decider's words. Where only words added at the commit differ from the session's preview, the refusal gives the finished call, with `--plan-digest`.
- That digest is the one the preview showed this session, never a later one. The hint says that a preview given the same words needs no digest.

## Acceptance

- F1: a preview in a session prints a commit step without a digest. Failure: without a session the step keeps it.
- F2: preview, then `--commit` alone, carries out the plan. Failure: a second `--commit` alone is refused and changes nothing.
- F3: ==**A previews, the content changes, B previews, A commits: A is refused as stale and nothing changes.**==
- F4: a session that previewed nothing is refused while another session's note stands. Failure: a commit with its `--plan-digest` still runs.
- F4: a retire previewed without a reason and committed with one is refused with the finished call, which then runs. Failure: a session shown no preview gets no digest.
- F4: `atip check --level L2 --deep` passes with the commands declared as remembering.

## Questions and assumptions

- Decision: the session owns the note, not the account: a host's agents share one account.
- Decision: the note's key is the contract's, every argument of the request but its controls, and no change to the contract is asked for. So ==**words added only at the commit make another request**==, which F4 answers.
- Assumption: two agents that share one session id are one caller.
- Assumption: the checker's known fault with a note kept in the git directory, outside a repository, is fixed or avoided in its fixture.

## Out of scope

- Commands that ask for a digest of something other than a plan.
- A command that lists or clears the notes.

## Materials

- [Subsystem boundaries](ARCHITECTURE.md#subsystem-boundaries): the command line is the surface agents read.
