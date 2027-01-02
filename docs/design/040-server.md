# The canon server {#server}

- **Status:** the design for release 0.63, in force once the change below is approved.
- **Scope:** where a repository's records live when they are not in its git, how clients, people and GitHub reach them, and what the server answers.
- **Change:** `canon-0-63-server` (`.canon/changes/`), release 0.63.
- **Measured with:** the released 0.62.1 binary on a repository of 68 files under `.canon/`, unless a line says otherwise.

## In one paragraph

A canon server holds the records of the product repositories it serves. Clients send canon operations over HTTP and need no checkout and no git. The server runs the same `canon` binary that local mode runs, in a folder of its own, and returns the binary's answer. A branch, a commit or a pull request is a link on a change, never a place where records live. Local mode does not change.

## What this replaces

This design changes what was there before, as [Before and now](server.gen.md#replaces-checkout-copy) (`server.json`) lists with the reasons.

It replaces the design behind the changes `canon-0-51-remote-mode` and `canon-0-62-remote-any-worktree`. Three earlier decisions stand: the server is something anyone can host, a product repository keeps only `canon.yaml`, and public repositories get an installation of their own. One is narrowed: the `canon.yaml` a product keeps is now only a pointer to the server, because two copies of the settings would disagree.

## Prior art

What was taken from each system, what was left out and why, is in [What was taken and left out](server.gen.md#prior-art-attachments) (`server.json`).

## Operations over HTTP {#server-http}

The server serves canon's own operations, once per repository, under `/repos/{owner}/{name}/v2/`: for example `POST /repos/acme/widget/v2/reviews/scenario`. The `atip` crate derives routes, methods, errors and the OpenAPI document from canon's operation list. A second, hand-written API was rejected, because it would drift from the CLI.

- The arguments `repo`, `as` and `branch` are not offered. File arguments take the name of an upload.
- The surface is `v2`. A client of another surface is refused with `REMOTE_SERVER_UNSUPPORTED`. Within one surface, a client of another version goes on and prints one line on stderr: `canon 0.63.1, server 0.63.0`.
- A client that sends `Accept: application/vnd.canon.run+json` gets `{exit, stdout, stderr}` of the run, so that it prints what local mode would print. Any other caller gets the plain answer.
- JSON holds full ids. Text and web pages show 8 hex characters. Inputs accept them and refuse an ambiguous one with the candidates.

## Reading a change {#change-page}

`changes.get` returns a whole change. `changes.list` with a pull request and a commit returns the same for that pull request's changes and reads no others.

```
{ change, complete, links,
  brief:    {state, bytes, sha256, approvalDigest, body},
  approval: {state, approver, at, digest, relay, current},
  reviews, findings, evidence: {state, items: [{id, bytes, sha256, commit, freshness, …}]},
  files:    {state, items: [{name, bytes, sha256, state}]} }
meta.x-canon: {revision, commit}
```

- `state` is `present`, `missing` (the server looked and there is none) or `unreadable` (it is there and cannot be read). Any unreadable part makes `complete` false. A caller that judges must ask again, not judge.
- An unknown change is 404. A folder the server cannot read is 503, never an empty answer.
- `freshness` is `current`, `stale` or `unknown` for the commit asked about. A record on a commit the clone does not have is `unknown`. No remote is asked for the commit, so a partial clone answers as a full one does.
- `revision` counts the repository's writes. `approvalDigest` is what an approval binds; it differs from the `sha256` of the bytes.

## Links and the gate {#change-links}

`changes.link` puts the URL of a pull request, branch or commit on a change. A pull request number on every record was rejected: it is wrong once a change moves to another pull request.

A link can also name another change, the one that replaced this one, with the reason. It is the same kind of fact as a pull request on a change, so it lies with the other links of the change and needs no record kind of its own, and every reader of a change shows it from both sides. It moves no verdict: the gate judges the replaced change as before, and closing it stays a person's decision. The replacing change must exist, and a change that replaces itself or a circle is refused. Closing the replaced change from this fact alone was rejected, because nobody took that decision.

The gate takes a pull request and its head commit, not the temporary merge commit GitHub makes. It judges the linked changes and the policy only, so an unfinished change elsewhere cannot turn it red. The answer repeats the commit it judged.

When the gate gives each verdict is in [Gate verdicts](server.gen.md#verdict-pass-fail) (`server.json`).

Old evidence whose commit is not there is judged as in local mode: it stays green and the gate warns that it could not be checked (`base_missing`), naming the record and the commit, so a repository that squashes and deletes branches does not turn red on the day it moves. A server records nothing on a commit it does not have, so such evidence comes from an import, and one that never existed passes too. When git gives no answer about the commit, the evidence is stale and the verdict `unverifiable`, under `evidence-stale: warn` too. A commit that is present but was squashed away is judged as in local mode. Scenario texts are shared by the whole repository, so an edit shows everywhere before its code merges.

## Code facts {#code-facts}

The server keeps a clone of each product. When a request names a commit it does not have, it fetches it, pull request refs included, and pins it, so a force-push cannot remove it. This is the only path by which code arrives; a webhook only starts it early. A review of code, a finding of one or evidence must name its commit, because a default would record code its writer never saw. A review of a brief, and a finding that names such a review, judge a text the server holds: without `--rev` they are recorded on the tip of the default branch, and the answer names that commit. The record keeps `commit_defaulted`, so a commit the server filled in stays apart from one the caller named, in an export too.

Where the code comes from is a setting of each owner, and both kinds can be used at the same time:

```yaml
owners:
  - {name: acme, code: github-app}
  - {name: widgets, code: mirror}
githubApp:
  appIdFile: /etc/canon/github/app-id
  privateKeyFile: /etc/canon/github/private-key.pem
  webhookSecretFile: /etc/canon/github/webhook-secret
  webhookPath: /webhooks/github
mirror:
  url: https://git.example.com
  usernameFile: /etc/canon/mirror/username
  tokenFile: /etc/canon/mirror/token
```

An owner on a mirror gets no webhook and no check. The code is fetched when a request needs it, and whoever asks for the gate gets the verdict in the answer.

What the server answers for a commit is in [What a commit gets as an answer](server.gen.md#commit-answer-present) (`server.json`).

These are the answers to a write or a read. The gate says `unverifiable` when it has no commit to judge.

Facts sent by CI were rejected: the server could not check them, or answer a later question about the same commit.

## The GitHub App {#github-app}

canon ships a manifest. Whoever runs a server creates the app from it in their own account, so no key is shared between installations.

- **Permissions:** read metadata, contents and pull requests, write checks. More is asked only with the feature that needs it.
- **Events:** `push`, `pull_request` and `check_suite`.
- **Tokens:** the server signs in with the app's key and gets installation tokens, which last one hour.
- **Owners:** an app installed on several accounts must be public on GitHub, so a stranger can install it. The server ignores every installation and webhook of an account that is not in its settings.
- **Checks:** the server posts the verdict on the head commit after a push and after every record that touches a linked change. Where `canon.yaml` has workflow triggers, it judges the files of the pull request too, from the commit where its branch left the base branch: a pull request that raises a trigger and has no open change linked fails, and one whose base commit or branches cannot be fetched at that moment is `unverifiable`. A trigger asks the linked changes whose `touches` names a file that raised it, and every linked change while one of those files is named by none that may leave others out: one that still owes the workflow, or answered after the files were first changed. The summary of the check names who was asked, who was not and whose answer was older than the files. The branches are fetched for each such judgement: what a merge of the default branch brought in is left out by its tip, and the pull request may have merged what was pushed a moment ago. A product needs no canon job for the gate. Sending test reports stays with an agent or a CI job.
- **Merge queue:** GitHub's queue waits for the required checks on a commit of its own, on a branch `gh-readonly-queue/<base>/pr-<number>-<sha>`. On the `push` of it the server judges the linked changes of that pull request at that commit, over the same base as for its head, and posts the same check there, and again with later news of the pull request. Only a push whose sender is `github-merge-queue[bot]` counts: whoever may write can push a branch of that name with any commit on it. The `merge_group` event was rejected: it needs a permission the app does not have. The rule `Only merge non-failing pull requests` has to be on, since a group is merged by the commit named after its last pull request only.
- **Webhook:** one public path that takes `POST` only. The signature is checked against the raw body. A delivery is handled once, by its delivery id. The server answers first and works afterwards. GitHub does not resend a lost delivery: the check is then absent, never green. The next request for that pull request repairs it, and so does the server's own reading of the open pull requests, at its start and after half an hour of silence.

Secrets are files. Git gets them from a credential helper. They are never in an argument, a URL, a log or an error.

## Texts and files {#server-texts}

`texts.put` saves a brief, a feature file, a workflow definition, an evidence schema that a definition names below `.canon/schemas/`, or a settings file (`canon.yaml`, the policy, the scale, `canon.project.yaml`) whole, with the `sha256` of the text that was read, or `none` for a new one. A schema outside `.canon/` is a file of the code, and nothing else below `.canon/` becomes a text by being named.

- If the text has moved, the answer is 409 with the current hash, writer and time, and nothing is saved. An `If-Match` header was rejected: atip does not carry it, and its weak entity tags do not qualify for it.
- A text that does not pass canon's own check is taken back. A published workflow version and the schemas it names cannot change. A definition is saved while a schema it names is not there yet. A brief with blockers is saved and says so: it is a draft, and its approval refuses them.
- Saving a brief records its author.

A change also holds files: receipts, images, and what a workflow step names. They lie beside its brief, and `files.list`, `files.get` and `files.put` are the one way to them. Bytes are sent first with `PUT /repos/{owner}/{name}/uploads/{sha256}`, at most `uploads.maxMib` of the server's settings, by default 25 MiB; `OPTIONS` on the same path says how much, so that a client refuses a larger file before it sends it. An upload that nothing uses is deleted after a day. A file sent for a call about works may be of a private one, so it is deleted when that call ends, whatever its outcome; a repeat sends it again.

## Identity {#identity}

Who calls, with which proof, and what each may do is in [Callers and their proof](server.gen.md#caller-agent) (`server.json`).

- A pod sends its platform's token at each call and the server keeps no session: the token ends with its own `exp`. Exchanging it for a token of canon's own was rejected: the server would hold a secret with a life of its own. A `purge` of run records is refused to a pod, because `progress.db` is outside the records' history.
- A click on the approval page is a direct approval in the listed name, bound to the digest the page showed.
- An approval needs an `Origin` equal to the server's own address. Reads change nothing. An expired token is answered 401, and the page reloads.
- The header that carries the ID token, the issuer and the audience are settings. The approvers come only from a file, `name=sub`, that the settings name. An e-mail header is only shown, never trusted.
- Pages and their calls live under `/web/`, behind the sign-on. `/repos/` has no login page in front.
- An author does not review their own work: canon refuses the same actor or the same session. Each write also stores the name of its token. With a token shared by a host, a false session can be traced, not prevented.
- **A record says how its session was known.** `harness`: a harness's variable named it. `declared`: only the caller did. A record without the word, one of an earlier canon among them, is unknown. The client says it beside the session (`Canon-Session-Origin`) and the server hands it to the canon it runs, which it cannot check, as it cannot check the session. Refusing a declared session was rejected: a harness canon does not know would be refused every write, and whoever sets one variable would pass.

## Storage {#server-storage}

The folder of a repository is a git folder that has the product's commits, with the server's `canon.yaml` and `.canon/` in it. The history of the records is a git ref of its own, one commit per write. The product's own `.canon/` and `canon.yaml` are never checked out, because they would overwrite the server's.

- **The code is read from git at the commit the request names.** No product file is checked out, so reads of different commits run together. A checkout per commit was rejected: with the records linked in, the gate reported false stale results, and with the records copied, a repository of 28,000 record files needs 4.3 seconds and 240 MB each time. The first release candidate may instead move one checkout to the commit under the lock, which makes requests for different commits wait for each other.
- **Writes run alone, reads share.** Without a lock on reads, 7 of 60 failed while a write ran.
- **Runs wait in one line.** As many run at once as the container has CPUs, fewer when its memory limit does not hold them at 256 MiB each, or more in a repository of more than 24,000 records; the others start in the order they came. Each has 60 seconds from its start, and the wait for the writes before it counts against neither time. A call that waited 60 seconds for its turn is told to come again, and nothing was run. Without the line, ten calls at once on one CPU all ran out of time in a repository of 26,000 records.
- **A write is committed before it is answered.** After a failed or killed write the folder goes back to the last commit; leftovers would keep the gate red.
- **SQLite was rejected for the records.** canon's checks read these files, so its judge would have to be rewritten. Waits over 2 seconds at the 95th percentile, a second server instance, or questions across repositories would reopen this.
- **The records can live on a git host.** Then the host holds the truth and the server's folder is its copy. A write is answered only after the host has taken its commit. Answering first and pushing after was rejected: a volume lost in between takes answered records with it.
  - **One repository for each product, apart from the product's own.** A ref beside the code was rejected: a mirror of the code would drop it, and the server would need write access to the code.
  - **The code commits the records name go along on one branch.** A ref for each was rejected: a mirror carries only branches and tags, and the first push of 3,000 refs took 200 seconds. They keep their history, because canon asks about ancestry.
  - **Waiting writes share a push**, at most ten, and none waits more than two seconds for others. Each has a commit of its own, and all have one outcome. With 26,000 record files ten writers with a push each waited 4.4 seconds for the last one, and 1.3 seconds with a shared push.
  - **"Nothing was written" is said only when it is proven.** The server asks the host right before each push; if that fails, nothing was sent. Once a push has begun, the host must say that it does not have the commit. In every other case the answer is `WRITE_CONFIRMATION_TIMEOUT`.
  - **A push without an answer is settled first.** The server asks for the host's branch. If the commit is not there, it puts an empty commit in its place, so the late push is refused. If the host cannot be asked, the callers get `WRITE_CONFIRMATION_TIMEOUT` and nothing more is written until it can.
  - **Reads do not wait for the push.** They answer from the last state the host confirmed.
  - **An empty volume says that it is filling.** Until a repository is fetched, every call to it is answered 503 with a reason of its own, `RECORDS_FETCHING` or `RECORDS_FETCH_FAILED`. `REPOSITORY_NOT_FOUND` was rejected: it tells the operator to import over records the host has, and a client gives up on it.
  - **The host wins, also when it was put back to an older state.** The server never pushes over it. It keeps the commits that are missing there, and every answer says so until the server's operator ends it.
  - **A branch that is gone is neither taken nor filled**, because nobody knows what became of the host.
- **Backup:** every hour, to other storage, a copy of the database of the works, then for each repository a git bundle and a copy of the progress database, and last the events of private works when they lie elsewhere. The records are never older than the copy, and every record of a private work finds its event. The serving process writes it, because one process owns the folder and its volume can be mounted by one machine only.

The server calls `canon <operation> --repo <folder> --input - --json` with an environment that holds only `PATH`, `HOME`, `TMPDIR`, `CANON_ACTOR`, `CANON_SESSION`, `CANON_SESSION_ORIGIN`, `CANON_ROLE`, `CANON_TOKEN_NAME`, `CANON_SERVED`, `CANON_REQUEST_FILES`, `CANON_CODE_COMMIT` and `CANON_RECORDS_REF`; a query of old evidence also has `CANON_MOVED_EVIDENCE`, and a call about works or the list of items `CANON_WORKS`. The token name is the configured name, never the token. `CANON_SERVED` is set on every call, a person's on the web pages too, and makes hints and next steps name the calls of a server where local canon names a file. `CANON_REQUEST_FILES` names the files a call uploaded and where each lies; a path in a report opens one of those or a file of the code commit. The code commit stands for the working tree and `HEAD` everywhere, and the server's `canon.yaml` never counts as code. The records ref is where canon reads the history of `.canon/`.

### Large files and old evidence {#large-files}

The records' repository holds the records in force. Two things that grow without end live elsewhere.

- **One command that records evidence writes one file**, with a line for each record. With a file for each scenario one test run made up to 1,453 files, and canon's own repository held 67,859 superseded ones from about 350 runs. A record itself does not change. Splitting that folder by area was rejected: the folders get smaller, the number of files does not.
- **Attached files go to git LFS** with `storage.attachments: lfs`, as in a local repository. The record names the file by its hash. The file is on the host before the record is, so no record names a file the host does not have. git and `git-lfs` do it: the server speaks no protocol of git LFS. A write whose files do not arrive is taken out alone, and the writes that share its push go on. The server uses the git host's own file store and never an address the product names in `.lfsconfig`: there the credential would go to whoever the product names. Uploading while the repository is locked was rejected, since every read would wait for a video.
- **Superseded evidence goes to a DuckLake**, thirty days after its last line was superseded. It is written, read back and compared by hash before one commit takes it out of the folder. The upload holds no lock. The history of git is not changed. DuckDB runs as a child process with a memory limit, once a day. A run that failed is no run of the day: it is tried again after 10 seconds, then after twice as long, up to an hour. Linking it into the server was rejected: its memory and its crashes would be the server's.
- **A summary of each record sent stays in git**: the record without `evidence` and `evidence_note`, and with the hash of the original. The gate reads it. A shorter one, with only scenario, actor, time, commit and result, was rejected: rules that read attachments, tasks or activities would answer differently after a move. A gate that asks the lake was rejected too: with the lake down, every repository's gate would stop.
- **`canon query --history` on a server reads both** and shows the originals. The server fetches them before it takes the repository's lock, so no write waits for the lake. Without the lake it answers `UPSTREAM_UNAVAILABLE`, never a part.

### The works of all repositories {#server-works}

Works are compared over every repository of the server ([the design](020-plan-graph.md)). Their events are records like others. What is read from them for the comparison, who holds a work and the drafts are in one SQLite file, `works.db` in the data folder. The records win: the file can be deleted, and only holds, drafts and openings on their way are lost with it. A server that runs meanwhile is then started again, because it remembers which repositories it has read.

- **The server never opens the file.** The `canon` it runs does, so the comparison exists once. `CANON_WORKS` says as JSON where the file is, which repository the run is in, and of every repository whether the caller's token reads it, writes in it, and why it could not be read again. It also says whether the records hold what an earlier call with the same key wrote, and which sessions called.
- **Before a search or an opening the server reads again what moved** in the other repositories: `canon works-index` runs in each whose works, items, settings or default branch differ from what was last read. This happens before the lock of the call's own repository is taken, so no run holds one lock and waits for another. It ends after 20 seconds in all, and no caller waits for a run that has lasted as long already. What is not done then counts as not read. A review or evidence moves nothing.
- **Claiming, saving a draft and letting go make no commit**, and need a token that may write.
- **A write about works leaves only a hash in its receipt**, and its commit names the token but no actor and no session. A repeat runs canon again, which gives the answer from what is there and records nothing. This holds for public works too, so the server need not know which work is private.
- **Private works** need a backup folder in the settings. canon writes each event of one to `works-private/` there before it answers. No bundle and no log holds their content; the hourly copy of `works.db` does.
- **Every call of a session counts as a sign of life**, whatever it asks for. The server remembers it and tells the next run about works, or once a minute a run of its own, so no other call touches the database.
- **A server that starts without `works.db` puts the last hourly copy back** before it reads the records into it, and one line of the log says so. A copy that does not open is kept under another name, and the server starts without it. `restore` puts the copy back too, and only where there is no database. A command of its own was rejected: an empty volume fills itself from the git host without one.
- **The records win over a copy that came back.** They may be newer. A hold whose work was handed over or taken over since is void, whatever its number says, and a closed work has no holder. An opening that was on its way counts for five minutes from its own time.

### Answers that are kept {#server-kept}

A server that many sessions follow is asked the same of the same works again and again. So it keeps the answers of `works get` in its memory and gives one again, byte for byte, until something the answer stands on moves. No canon runs for it.

- **canon says what an answer stands on**, since it alone knows. A run for the server ends its stderr with a note, which the server takes off: the work and the items whose works it looked at, the roadmaps of other repositories it asked, whether it looked at works and evidence no item names, and whether it looked for the merge of a branch. Each run also notes which works it changed and what they are about, a refused run too. A run that ends without a note may have changed anything, and every kept answer goes.
- **What moves an answer:** a change of its own work, of a work about one of those items, or of one of those roadmaps; other records only when it looked at them; in its own repository a change of an item, a scenario, the settings or the default branch; the branches, when the work names one. The records are compared by the names of the files that differ since the last look, so a review or a finding moves nothing. When records arrive that no run of this server wrote, nobody said what they are about, and every answer goes: the store knows which commits of the records it made itself. Records of another repository count from the moment the database of the works has them, for a kept answer as for a new one.
- **An answer lasts for its day in UTC.** The advisory mode and a deferred item end with a day, and nothing moves then. `age_days` in a policy counts from the second of a record, so canon names no ground for an answer that was judged by it, and that one is not kept.
- **The last call of the holder is filled in.** It changes with every call, and the server is who tells canon of it. canon names the first and the last byte of the time in its answer; the text is never searched for it. An answer goes in the second at which the holder falls silent or is not silent any more.
- **An answer goes only to a caller with the same rights in every repository**, the same role, the same question and the same form. What a token may not read, no kept answer tells it.
- **What a session is told once comes from canon.** A session that holds or held a work gets its first answer from canon after anything that may concern it: a take-over, or an item that means something else. An answer that says such a thing is not kept.
- **Nothing of it reaches a disk or a log**, and a restarted server begins with none. The request line only says with `kept` whether the answer was one of these. All answers together have at most 64 MiB; the one that was not used for longest goes first. Of the sessions and the works it remembers 50,000 each; beyond that it forgets them, and canon answers until they are known again.

`works list` is not kept: it shows every holder, so it would hardly ever be the same. Instead each of its rows has a `version`, which is another one once `works get` shows the caller something else of that work, so a client that follows many works reads the list and then the works whose value moved. canon computes it from what the answer stands on and keeps it nowhere. The last call of the holder is not in it. The merge of a branch is not looked for, so the value of a work that names a branch moves with each commit of the default branch. Kubernetes has a `resourceVersion` for this; an `ETag` was rejected, because each work would still take a request of its own.

## The client {#client}

The server and the repository come from `--server` and `--repository`, else from `CANON_SERVER` and `CANON_REPOSITORY`, else from the `remote:` block of the nearest `canon.yaml`. With none of them canon refuses and says what to set. It never guesses from git. The client sends the actor and the session of its environment, with how it knew the session, and uploads files. Each write carries a key, so a repeat after a lost answer adds nothing. The name of a file that only brings bytes is not part of the key, so a repeat with a new temporary file is the same write. Without the server a command fails, and no record can be read. Two calls about works are kept and sent later:

- **`works open` and `works save` are written on the machine before they are sent,** in `canon/works/` of the user's state directory, for its owner alone. What the server took is forgotten there. An opening without an answer stays, and the answer says that the work is not open yet. A draft stays with the number of its hold, so that a late one is refused when somebody took over.
- **The next `works` command that reaches the server sends what is kept,** the oldest first, with the key and in the name of its first attempt, also for another session of the same machine. The id of a work comes from the key, so a call that arrived twice opens one work. A draft waits for the opening of its work. One that is older than a draft the same caller has saved since is not sent, and the caller is told.
- **A kept call that is refused stays, and is not sent again by itself.** Its session is told once, and `works list --mine` shows it with the refusal and the command that says it again. An opening that needs an answer keeps its id that way. `works withdraw` gives a kept call up.
- **Nothing is dropped for its age.** A key alone may go after a day, since the command can be given again; a draft cannot.
- An opening that is refused while its caller waits is not kept: the caller has the answer. Claiming and handing over are not kept, since only the server can say who holds a work.

## Moving in and out {#server-moving}

`canon-server import` takes the settings and records of one commit and the commits those records name, and compares the hash of every file. `canon.project.yaml` and the vocabulary folder it names are settings like `canon.yaml`: without them a server would take values the repository refuses. The team's plan folders are its own documents, which a copy would only freeze, so the import names them and leaves them. It refuses a repository the server already has. From the old remote mode it takes the records of the git host (`--records`), and refuses while a branch there holds records that never landed, unless each such branch is given up by name (`--leave`). `canon-server export` gives the folder back for local mode. Records in the layout of an earlier canon are moved before the first commit. For a repository the server has, `canon-server migrate` does that in one commit, and until then its calls are refused; moving them at the server's start was rejected, since a start would then write to every repository. The old keys of a policy are another matter: a person has to approve the policy they become. Both commands leave them, finish the rest and warn with `POLICY_MIGRATION_WAITS`; `canon-server migrate --approver <name> --note <text>` moves the policy and writes its approval in the same commit. The one who runs the server types that call, and the approval stands in the name they give.

The named commits that no branch brought are asked for in one fetch, up to 256 at a time. A code host refuses such a fetch when it lacks one of them, and names it; that one is left out and the rest is asked for together again. When it does not name it, half of them are asked for, and so on down to the one. The import takes a new credential for each call of a host, since the token of a GitHub App ends after an hour. The repository gets its place in the store when everything is there, so an import that breaks leaves none.

**A repository without code** (`code: none` in the settings) holds records alone, such as the works of repositories the server does not have. `canon-server create` makes it. One commit of the server's, with a `canon.yaml` and nothing else, stands where other repositories have their code, so nothing that asks for the code needs a second way. A command that names a commit is told that there is no code.

**The works of another tool** come in by `canon-server import-works`: one run of canon and one commit, so a server that is killed has all of the file or nothing. An import over HTTP was rejected, since a call has a minute. The repository is closed until `canon-server open`: every call on it, a read too, is refused with `MOVING_IN`, and the works of other repositories say that they were not compared with it. Otherwise somebody would be told that a work is not there which is on its way. `--dry-run` reads a closed repository and compares each line of the file with its record, which is the proof before the opening. A repository made under a name that was there before starts without the holds and drafts of that one: `canon works-index --afresh` forgets them, so the server still never opens the database.

## Public repositories {#public-repositories}

They get a second installation, where reads and pages need no login and writes do. A public switch per repository was rejected: one wrong switch would publish private records.

## Not in 0.63

A token per session, charts on the web, and scenario edits that wait for their code to merge. Git access for clients, an offline copy of the records and live co-editing are not planned.
