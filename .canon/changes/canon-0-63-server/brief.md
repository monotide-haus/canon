---
kind: feature
touches: [deletion]
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "The server, its GitHub App, the web approval and the removal of the old remote mode are one decision, and each step needs its failure path"
---
# Canon records live on a server, and a client needs nothing local

Source: the operator's direction for remote mode; issue 412 of this repository.

## Materials

| sentence of the design (place) | this brief | difference and why |
|---|---|---|
| "A canon server holds the records of the product repositories it serves" ([In one paragraph](docs/design/server.md#in-one-paragraph)) | Desired outcome, F1 | none |
| "with none of them canon refuses and says what to set" ([The client](docs/design/server.md#the-client)) | F1 | none |
| "a direct approval in the listed name, bound to the digest the page showed" ([Identity](docs/design/server.md#identity)) | F2 | none |
| "If the text has moved, the answer is 409" ([Texts and files](docs/design/server.md#texts-and-files)) | F3 | none |
| "It judges the linked changes and the policy only" ([Links and the gate](docs/design/server.md#links-and-the-gate)) | F4 | none |
| "The server posts the verdict on the head commit" ([The GitHub App](docs/design/server.md#the-github-app)) | F4, F6 | comes after the first release candidate, which reads code from a mirror; the app needs a public address |
| "`changes.get` returns a whole change" ([Reading a change](docs/design/server.md#reading-a-change)) | F5 | none |
| "Where the code comes from is a setting of each owner" ([Code facts](docs/design/server.md#code-facts)) | F6 | none |
| "The code is read from git at the commit the request names" ([Storage](docs/design/server.md#storage)) | F4 | the first release candidate may move one checkout instead, which is enough for one small repository |
| "They get a second installation" ([Public repositories](docs/design/server.md#public-repositories)) | Out of scope | later, because the first repository is private |

**Decisions this replaces** ([list](docs/design/server.md#what-this-replaces)): the copy of the records in each checkout, records branches and landing, and the separate git host, from the changes canon-0-51-remote-mode and canon-0-62-remote-any-worktree. The two guides under `docs/remote/` are rewritten. The present shape is in [storage and lifecycle](ARCHITECTURE.md#storage-and-lifecycle).

## Intent

Remote mode today keeps a copy of the records in each checkout, sends git commits and lands them after a merge. A person or agent without a checkout can do nothing, and a missed landing loses records. Remote mode must work as a plain server, like an issue tracker.

## Desired outcome

==**A review written in an empty folder on one machine is read at once in an empty folder on another.**==

- The client holds no copy and needs no git.
- The server is the only place for a repository's briefs, approvals, reviews, findings and evidence.
- A branch, commit or pull request is a link on a change.
- People read and approve the same records on the web.
- The old remote mode is removed. Local mode answers as before.

## User flow

1. F1 An agent in an empty folder names the server and the repository → runs a canon command → ==**any other machine reads the record.**==
2. F2 A person opens a waiting brief on the web → reads it and clicks approve → the approval stands in that person's name.
3. F3 Two writers change the same text → the second one saves → the save is refused and names what changed.
4. F4 A pull request gets a commit, or one of its changes gets a record → the server judges it → the verdict stands on the pull request, or in the answer to whoever asked.
5. F5 Another service asks for a change or for a pull request's changes → gets everything about them in one answer.
6. F6 An operator installs the server, connects the code and moves a repository in → the records are the same bytes → they can be moved out again.
7. F7 Someone runs a command of the old remote mode → it is refused and names what replaces it.

## Step detail

### F1 Working without a checkout

- The server and repository come from the command line, else the environment, else the pointer in the nearest `canon.yaml`. With none, canon refuses and says what to set. It never guesses from git.
- Commands and answers are those of local mode. Files go with the command. A review, finding or evidence must name its commit.
- Each write is saved before the answer. One that was cut off leaves nothing, and running it again adds nothing twice.
- An agent signs in with a token of its host. Reviewing one's own work is refused as today, and each record keeps its token's name.
- With the server out of reach, a command fails.
- An older or newer server of the same interface version works, and the client prints both versions in one line. Another interface version is refused.

### F2 Approving on the web

- The page shows the brief and its open problems. The name comes from the sign-in and cannot be typed.
- Only people on the server's list can approve, from the server's own page. An agent can only pass on a person's answer, as today.
- If the brief changed after the page was opened, the approval is refused and the page asks to reload.

### F3 Changing a text

- Briefs, feature files, workflow definitions, the policy and the settings are saved whole, together with the hash of the text that was read.
- When the text has moved, nothing is saved, and the answer gives the current hash, writer and time.
- A text that does not read is refused.
- A change also holds files, such as design receipts and images.

### F4 The gate for a pull request

- Where the GitHub App is installed, the server posts the verdict itself, and a product needs no canon job for the gate. For code from a mirror nothing is posted: a client asks and gets the verdict.
- ==**The gate judges the named commit and the changes linked to that pull request, and never passes on a commit it does not have.**==
- The verdict is pass, fail or unverifiable. With no linked change it says that nothing was judged and stays green.
- News from GitHub is signed, checked and handled once. When it is lost, the check is absent, never green, and the next request repairs it.
- The server fetches a missing commit. When the code host does not answer, the gate is unverifiable. When GitHub says there is no such commit, `canon gate check` warns, as it does without a server.

### F5 Reading a change

- One answer holds all of the change's records, files and links, with a revision number, sizes and hashes.
- Each part says present, missing or unreadable. An unreadable part marks the whole answer incomplete.
- Data carries full ids. Text and web show eight characters, which commands accept unless two match.

### F6 Running the server

- Each owner's code comes from a GitHub App or from a mirror, and both can be used at once. The operator creates the app in their own organisation from a form canon fills in. It reads code and pull requests and writes checks.
- The server acts only for the owners in its settings and ignores news about any other. No secret is in a log, an error or an address.
- Moving in takes the settings and records of one commit and compares every file.
- Moving out gives a folder for local mode. The settings live on the server, and the product repository keeps only a pointer.
- The server is backed up every hour, and a restore is rehearsed before the first use.

### F7 Removing the old remote mode

- The commands for copies, records branches and landing are gone. Records on the git host are archived, not deleted.

## Acceptance

- ==**With two empty folders on two machines, a review written in one is read in the other, and no git is run on either.**==
- F1: Daily commands give the same data as local mode. Failure: with the server stopped a write fails, and after a restart nothing of it is there.
- F2: A click records an approval in the signed-in name. Failure: a person not on the list, an agent without a person's answer and a brief changed since are each refused.
- F3: Of two saves from the same text one succeeds. Failure: the refused save leaves the first untouched.
- F4: A review changes the verdict on its pull request, and other changes do not. Failure: with the code host stopped, a new commit is unverifiable, never a pass. News with a wrong signature is refused.
- F5: One call reads a change. Failure: a damaged record is unreadable, not missing.
- F6: A repository of about 70 record files goes in and comes out as the same bytes. Failure: a second move in is refused, and so is an owner not in the settings.
- F7: Failure: a script that still lands records stops with an error naming the replacement.
- Local mode: the comparison used for 0.62.1 (1,128 answers, 21 generated repositories) finds no changed byte except the version and the listed command changes.

## Questions and assumptions

- Assumption: a scenario text is shared, so an edit is visible to all at once, before its code merges.
- Assumption: with one token per host, a false session name is traceable, not prevented.
- Assumption: the first release candidate serves one small repository, reads code from a mirror and is installed by exact version only. The GitHub App and its checks follow in the next one.

## Out of scope

- The public server for outside readers, which is a second installation in a later version.
- Web charts, live co-editing, work without the server.
- The largest repositories, a token per session.

Approved: journey 2026-12-23T16:14:31Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHTTMF7CDF93Y64Y8VVW7NZ)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHTTMF7CDF93Y64Y8VVW7NZ) (code tree b0dfb93de75d448a29d86327eeb592ff38c35d60) (brief sha256:db35c2830740005904497c6ffe599f37d6b84937473f8e551594392e489b21fc)
