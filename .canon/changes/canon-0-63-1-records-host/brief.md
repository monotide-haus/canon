---
kind: feature
touches: []
---
# The records of a canon server live on a git host

Source: a decision of the server's operator, taken back from the design's line "a git host adds nothing". Design: [Storage](docs/design/server.md#storage).

## Intent

A canon server keeps the only copy of the records on its own volume. The backup is an hour old at worst, so a lost volume loses up to an hour of answered writes, and bringing the server back takes one command for each repository. A git host already has backups, access rules and people who watch it. The records should live there.

## Desired outcome

==**A write is answered as done only when the git host holds its commit. The host holds the truth, and the server's folder is a copy that the server can fill again by itself.**==

- When the server's volume is lost and the host's is not, no record that was answered as done is lost. Both on one disk are lost together: keeping them apart is the operator's to arrange.
- A caller always learns which of three things happened: it is recorded, nothing was recorded, or nobody knows yet.
- The same command given again never records twice, whichever answer was lost.
- Reads go on while the host is down, and say so.
- A server without the new setting works as before.

## User flow

1. F1 An operator names the git host and the repositories in the settings and restarts the server → the server pushes the records of each repository it already serves → they live on the host from then on, without a new import.
2. F2 An agent writes a record → the server commits it, the host takes the commit → ==**the agent gets its answer.**==
3. F3 The host refuses, or gives no answer → the server finds out what the host holds → the agent is told what happened and runs the same command again when it has to.
4. F4 Somebody restores the host from a backup or pushes to it by hand → the server notices, checks the host's state and takes it → the log says what changed.
5. F5 The host is down → reads answer from the last state the host confirmed and say so → writes are refused until it is back.
6. F6 The server starts with an empty volume → it fills each named repository from the host → reads and writes go on as before.

## Step detail

User names: `acme/widget`, `usernameFile`, `tokenFile`, `WRITE_CONFIRMATION_TIMEOUT`, `/idempotencyKey`, `meta.x-canon.note`

### F1 The settings

```yaml
records:
  url: https://git.example.com/records/{owner}.{name}.git
  usernameFile: <a file>
  tokenFile: <a file>
  repositories: [acme/widget]
```

- Each repository's records go to **a git repository of their own**, on its branch `main`. They do not go to a ref beside the code. The code may come from a read-only mirror, which would drop the ref at its next update. The server would also need write access to the product. A branch is what every git host shows, backs up and protects.
- `{owner}` and `{name}` must both be in `url`, so two repositories never share one address.
- The operator makes each repository on the host, empty and private. It gets the history of the product up to the import too, because canon reads there when a brief began.
- The user name and the token are files, read at each use, like those of a mirror. They are never in an argument, a URL, a log or an error.
- A repository that is served and not named stays on the server alone, as today. The log names each one at the start.
- Until the first push of a newly named repository has succeeded, reads answer from the server's folder and say that the host does not have these records yet, and writes are refused.
- A named repository whose place on the host is empty is pushed at the start. If the host holds records there that share no history with the server's, the server takes neither side. It refuses writes of that repository and says why: this is a wrong address, not a move.
- `import` pushes before the repository appears on the server. If the push fails, the import is refused and the server has nothing of it. It is also refused when the host already has records there.
- `export` and `backup` do not change. `restore` works as before for a repository that is not named; for a named one it is refused while the host has records, because the host's are newer.

### F2 A write

- The order: canon runs, the server makes the commit, the host takes it, the server's own ref moves, the answer goes out. The server's ref therefore never names a commit the host has not confirmed, also after a crash at any point.
- The push names the commit it expects to find on the host. The host refuses when it holds another one. The server never overwrites anything there.
- Writes to one repository still run one at a time. Reads of it wait while canon runs a write, as today, and do not wait for the push: until the host has confirmed, they answer from the state before.
- **Writes that wait go out as one push.** Each keeps its own commit, on top of the one before, and each is answered after the shared push. A push holds at most ten writes, and none waits longer than two seconds for others to join.
- The code commits that a record names go to the host in the same push; the host takes all of it or nothing. Without them, evidence on a branch that is gone would lose its commit with the volume.
- **They lie on one branch, `pins`:** a chain of empty commits that has the held commits as further parents. A mirror of the host carries branches and tags alone, a branch that only grows can be protected against forced pushes, and 3,000 refs made the first push take minutes. A held commit keeps its history, because canon asks whether it is an ancestor of the head and what changed since.
- **canon never deletes a held commit by itself.** The operator's procedure for one that carries a secret is on the install page. The approval of this brief does not permit that act.
- A write of a repository on a host must carry an idempotency key. canon's client sends one with each write. An approval on the web page needs none: given twice, it records nothing new. A caller that speaks HTTP itself and sends none is refused with `INPUT_INVALID`, field `/idempotencyKey`.

### F3 What the caller is told

| what happened | what the server does | code | written |
|---|---|---|---|
| the host took the commit | answers | none | yes |
| the host refused, or could not be reached before anything was sent | goes back to the commit before | `UPSTREAM_UNAVAILABLE` | no |
| the push was cut off or timed out | reads the host's branch again | | |
| ... and it holds the commit | answers as done | none | yes |
| ... and it does not | shuts the late push out, then goes back | `UPSTREAM_UNAVAILABLE` | no |
| ... and it cannot be read, or the late push cannot be shut out | keeps the commit aside | `WRITE_CONFIRMATION_TIMEOUT` | nobody knows |

- **Shutting a late push out:** a push that was cut off may still arrive after the server has looked. So the server first puts an empty commit on the host's branch. The late push expects the commit before it, and the host refuses it. Only then does the server say that nothing was written. If the late push was faster, the record is there and the answer is done.
- **A shared push has one outcome.** The host refuses it or it is shut out: every write of it goes back, and each caller is told that nothing was written. Nobody knows: all of them are unconfirmed. A later write was judged on top of the earlier ones, so none is put back alone; each caller runs his command again, and it is judged again. An answer without a new record, such as a refusal by canon, waits for the push as well when it was judged on top of an unconfirmed write.
- `UPSTREAM_UNAVAILABLE` is HTTP 503 and `WRITE_CONFIRMATION_TIMEOUT` 504. Both are retryable, with `Retry-After` and the hint `run the same command again`.
- The message of `WRITE_CONFIRMATION_TIMEOUT`: `the git host did not say whether it took this record`. It never says that nothing was written.
- After `WRITE_CONFIRMATION_TIMEOUT` the repository takes no further write until the host's branch has been read. Another write is refused with `UPSTREAM_UNAVAILABLE`, because nothing of it was written. The same write, sent again, gets `WRITE_CONFIRMATION_TIMEOUT` again. So does a write without a key, such as an approval on the web page: the server cannot tell whether it is the same one.
- The server asks again before each write and once a minute. If the branch holds the commit, the server takes it and goes on from there. If not, it shuts the late push out and drops the commit. A restart changes nothing of this: what was kept aside is on the volume.
- A push has 20 seconds, reading the branch has 10. With the 60 seconds of a run, a caller waits no longer than the 150 seconds a client gives a call.

**The same command again**

- canon's client keeps the key of each write until an answer below 500 comes, and sends it again with the same command. This holds for every operation that writes, and for 24 hours.
- The server stores its answer under that key **in the same commit as the record**. So the host's history itself says whether a call was done, also after a restart or on an empty volume.
- Where a file only brings its bytes, as in `canon files put --file` and with a signature, its name and path do not count for the key. A script that writes its text to a new temporary file each time then repeats the same call. The name under which the bytes are kept does count, and so do the names of reports and artifacts, which the record holds. Today every name counts, on the client and on the server; both change.
- A repeat first settles what the host holds. If the first attempt arrived, the caller gets the stored answer and nothing is written. If not, the call runs.

### F4 The host moved without the server

- The server asks for the commit of the branch at its start, once a minute, and before a write when the last contact failed. Each push checks it as well, so no write is made on an old state. A read can be a minute behind a push made by hand.
- **The host wins.** The server fetches its state, checks it and puts its folder on it. One log line names both commits, and how many of the server's commits the host does not have.
- Those commits are kept under a tag of their own, on the server and on the host, so they and the message below outlive the server's volume. The records' branch never gets them back by itself.
- **Everyone who works there is told**, until the server's operator has confirmed it. Every answer of that repository ends with a line, to a read and to a write, `canon status` and `canon gate check` included. In JSON `meta.x-canon.note` says the same: `2 writes answered as done are not in the current records: the git host was put back at 2026-12-25 10:41 UTC. The server keeps them as 1a2b3c4d; "canon records missing" lists them, and the server's operator ends this`. When the host is down too, both lines are there.
- **The gate stops the changes the missing writes touched**, and no other. For them `canon gate check` answers `unverifiable`: what cannot be judged is not green. It says in one line that records are missing since the git host was put back, that the server's operator ends this and not the author, and which command shows them. Where a missing record names neither a change nor a scenario of one, such as a policy, every change is stopped. `canon status` and every other read go on.
- **`canon records missing`** lists the missing records for everybody who may read the repository. It marks the ones that could have stopped a change: a review that refused, a blocking finding, an approval that was withdrawn.
- For a monitor, the server logs `{"event":"records-replaced","repository":"acme/widget","writes":2,"kept":"<commit>"}` when it happens, at each start and every hour until it is confirmed. The name of the event is stable.
- **Only the server's operator ends it**, with `canon-server replaced --repository acme/widget --confirmed <commit> --by <name>`. The author of a refused change could otherwise clear his own gate. The operator looks at the marked records first, and they are written again before he confirms: the command refuses, and names them, while a marked record of a change that is still open has no newer one of its kind.
- After that the line, the event and the stop end, and the name and the time are kept with the commits. Nothing else ends them: no time, no later write, no start with an empty volume. The command runs where the server runs, and no token gives it. The commits stay on the server also then.
- The check: every object is whole, `canon.yaml` and `.canon/` are there and no pointer to a server, and each file has the hash its commit names. If it fails, the server keeps its last state, reads say so, and writes are refused until the host is put right.
- A write that meets a moved host is refused with `UPSTREAM_UNAVAILABLE`: it ran on records that are no longer the current ones.
- The same refusal as in F1 holds here: a state that shares no commit of the records with the server's is not taken.
- **An empty branch is not taken and not filled** once the server had its records there: somebody may have removed them on purpose. Reads go on and say so, and writes are refused. The operator fills it with `canon-server publish --repository acme/widget`, or names another place. For a monitor the log has `{"event":"records-gone","repository":"acme/widget"}` when it is noticed, at each start and every hour until then; this name is stable too.
- Whoever may push to the records' repository can add any record by hand, an approval in a person's name included; the server's checks of who writes are not asked there. That right belongs to the server's account and its operators alone. The install page says so.
- A commit made by hand has no revision number. It counts as one more than the commit before.

### F5 The host is down

- Reads answer from the last state the host confirmed. JSON has `meta.x-canon.note`; text has the same line at its end: `the git host has not answered since 10:41 UTC; these are the records it last confirmed`.
- A write first asks the host. While it does not answer, the write is refused before canon runs, and callers that wait together share that one question.
- `/healthz` stays good, because a restart would mend nothing.

### F6 An empty volume

- The server listens at once and fills the named repositories beside it: the records and the code commits from the records' host, the branches from the code host. Until one is there its requests get `UPSTREAM_UNAVAILABLE`.
- Each is made aside, checked as in F4, and moved into place whole. A cut-off fill begins anew.
- What only the volume holds:

| left out of the history | when only the host survives |
|---|---|
| lock files, the search index, the dashboard snapshot | canon makes them again |
| the log of who read or exported records (`.canon/audit/`) | lost; no backup holds it today either |
| `progress.db`: tasks, handoffs and runs | no operation of the server writes it; only one that a restore brought along is lost, and the backup has it |
| the agents' tokens, which the server has only as hashes | lost: the operator makes them again, as after a restore today |
| uploads that no record used yet | lost; the client uploads again |

## Acceptance

==**Whatever fails between the server and the host, one call given again and again ends as one record, and no answer claims more than the server knows.**==

- F1: a repository served before the setting is on the host after the start, with the same commits, and no import ran. Failure: an address that holds another history is refused, both sides stay as they are, and reads go on.
- F1: a repository that is not named is not pushed. Failure: settings whose `url` lacks `{name}` do not start the server.
- F1: an import whose push fails leaves nothing on the server.
- F2: when the answer to a write is out, the host's branch holds its commit. Failure: a server killed between commit and push has the state before the write when it starts again.
- F3: a host that refuses the push leaves the folder, its files and its ref as they were, and the caller gets a retryable refusal.
- F3: a script puts a file of reasons with `canon files put`, then approves with `canon briefs approve --delegated`. The reasons come from a temporary file with another name on each run. It is run again from its start after `UPSTREAM_UNAVAILABLE` and after `WRITE_CONFIRMATION_TIMEOUT`, each at the first write, between the two and at the second. Every time there is one approval and one file in the end. Failure: the same script with other reasons is a new call.
- F3: a push that arrives and whose answer is cut off is answered as done when the branch can be read. Failure: a push that is held back and let through only after the caller was told that nothing was written is refused by the host, and the record is not there.
- F3: **the whole chain.** The push arrives, its answer is lost and the branch cannot be read. The server restarts, and the caller sends the same call again. The first answer is `WRITE_CONFIRMATION_TIMEOUT`, the second is the answer of the write, and there is one record. Failure: the same chain with a push that did not arrive also ends with one record.
- F2: ten writes at once are ten commits in order, and each is answered after the host has its commit. Failure: canon refuses the middle one of three; the other two are recorded, and it gets its refusal.
- F3: the host refuses a push of three writes. All three callers are told that nothing was written, the records are as before, and after all three run again there are three records. Failure: with the answer cut off and the branch unreadable all three are `WRITE_CONFIRMATION_TIMEOUT`, and after a restart and three repeats there are three records, not six.
- F2: a read during a push that hangs is answered at once, without the record that is being pushed.
- F3: while a write is unconfirmed, another write is refused and a read answers without the unconfirmed record.
- F4: a commit pushed by hand is read within a minute, and the next write follows it. Failure: a host put back two commits is taken, the server's two commits stay under their ref, and nothing is pushed over the host. A host state without `canon.yaml` is not taken.
- F4: after the host was put back two commits, `status` says that two writes are missing and where they are kept. The log has the event, and `canon records missing` lists both. A read of one change says it too. After the operator's confirmation none of them speaks of it, and the commits are still there. A restart and further writes in between end nothing. Failure: a host that only moved forward makes no such line. A server that starts with an empty volume still says it.
- F4: a review that refused a change is among the missing writes. The gate of that change is `unverifiable` and names the list and the operator, and the gate of another change passes. The confirmation is refused until a new review of that change is there. Failure: a missing change of the policy stops the gate of every change.
- F4: an emptied branch is neither taken nor filled, writes are refused, and the log has its own event. After `canon-server publish` they go through.
- F5: with the host stopped, a read answers with the note and a write is refused without a canon run. Failure: with the host back, the same write goes through, and the note is gone.
- F6: a server with an empty volume and the same settings answers a read with the records written before, byte for byte in an export, evidence on a deleted branch included. Failure: with the host down at that moment the server starts, refuses that repository, and fills it when the host is back.
- A server without `records` passes the tests it has today unchanged.

## Questions and assumptions

- Should several waiting writes go out as one push? Yes, by measurement with a git host beside the server: ten writers with a push each waited 4.4 seconds for the last push at 26,000 record files, and 1.3 seconds with one push for all. canon's own time comes on top. The first push of a repository with 3,000 code commits took 200 seconds, once; writes are refused for that time.
- Should the server fill repositories nobody named, when a caller asks for them? Assumption: no. The operator's list says what lives on the host, and a repository that was moved out on purpose does not come back.
- Should the host win when it was put back to an older state? Assumption: yes, always. The alternative, filling it up again from the server, would undo a deliberate step back. The commits stay on the server either way.
- Assumption: one server writes to a repository's records. The push would refuse a second one, but it is not made for two.
- Assumption: a key is kept 24 hours by the client. The same command after a longer outage is a new write.
- Assumption: a caller that repeats a call as another actor, in another session or on another machine makes another call. Reviews, findings and evidence with the same content are still recorded once; a workflow step is not.

## Out of scope

- Answering a write first and pushing it afterwards.
- Reading or writing the records with git instead of canon.
- Creating the repositories on the host, their access rules and their backup.
- Keeping the agents' tokens anywhere but on the server's volume.

Approved: journey 2026-12-24T02:37:17Z (approval) — "clean plan review: round 5 approve, no open blocker (review 01MAJYFJGQF6D0Y3R3MTY0PQWQ)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJYFJGQF6D0Y3R3MTY0PQWQ) (code tree c3ee1e5a8623ae662064d81ffe3c1ca90348733a) (brief sha256:43f8cf1fe56a5d2fa74a1009d7ac90a17d575e0c3070f3f4c36487a53d58daa3)
