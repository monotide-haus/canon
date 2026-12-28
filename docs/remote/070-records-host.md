# Keep the records on a git host

By default the server's volume has the only copy of the records, and an hourly backup. With this setting the records of the repositories you name live on a git host. A write to the records is answered only after the host has it, so a lost volume loses none of them. Who holds a work by a claim, and the drafts saved in it, are no records: they are in `works.db` alone and come back from the [hourly backup](060-backup.md). This helps only when the host's storage is not the server's.

## Set it up

1. Make an empty repository on the git host for each product repository. Do not use the product's own repository.
2. Make a user that may push to these repositories, and a Secret with its `username` and `token`. **Whoever may push there can add any record, an approval too.** Give nobody else write access.
3. Name them in the chart's values, then upgrade the release:

```yaml
settings:
  records:
    url: https://git.example.com/canon/{owner}-{name}.git
    repositories: [acme/widget]
secrets:
  records: {name: canon-records-writer}
```

The server pushes the whole history to an empty repository when it starts. That happens once and can take minutes. Reads go on meanwhile, and writes are refused. The log has `{"event":"records-host",...}` with an `error` when the server and the host do not agree. **No such line since the start means that they agree**: the server looks at the host at its start and once a minute, writes a line when something keeps the two apart, and one with `"ok":true` when that is over. A repository you did not name has the line `{"event":"records-here-only",...}` instead: its records are on no host.

The host must take several refs in one push as a whole (`git push --atomic`). A host that cannot is refused.

## What lies there

| ref | holds |
|---|---|
| branch `main` | the records, one commit for each write, on top of the product commit they were imported from |
| branch `pins` | the code commits the records name, also those of branches that are gone |
| tags `replaced/…`, `confirmed/…` | writes that were missing after [the host was put back](#the-host-was-put-back), and who confirmed it |

**Protect `main` and `pins` against forced pushes and deletion.** The server only ever adds to them. A mirror that copies branches and tags has everything, but it copies after the fact: writes younger than its last copy are not in it.

**Size:** the repository holds the product's history too, because canon asks whether a commit is an ancestor of another and what changed since. Look at the size before the first push when the product is large. Some hosts refuse a push over a limit; GitHub's is 2 GB.

## Attached files

With `storage.attachments: lfs` in a repository's `canon.yaml`, the files attached to its evidence and reviews go to the git host's file store (git LFS), and the commit holds a pointer with the file's hash. A test report is such a file, so evidence with a report needs the host's file store too; a finding, for example, does not. The host must have git LFS switched on for the repositories of the records. The server uses the same address, user and token as for the records.

- **The file goes first.** A record is pushed after the host has its files. When they do not arrive within 45 seconds, or the host refuses one, the answer is `UPSTREAM_UNAVAILABLE` and nothing is written.
- **Room on the volume:** each file takes twice its size, once where canon reads it and once for git LFS, and in its first day once more as an upload. A backup holds each file once.
- A mirror that copies branches and tags does not copy these files. Set the mirror up for git LFS too, or back up the host's file store.

What becomes of a file when something breaks:

| what happened | the files |
|---|---|
| the server was killed in a write | a file may be on the host without a record. It does no harm, and the same command run again uses it |
| the volume is lost | the server fetches them with the records |
| the host was put back to an older state | the server sends the files of the missing writes there again, beside the `replaced/…` tags |
| the host lost a file and still has the records | the server that has the file goes on as before. Run `canon-server publish` on it, and the host has the file again |
| the host lost a file and the server starts on an empty volume | the records are served without it. The log has `{"event":"files-missing","files":[…]}`, and `canon gate check` reports evidence whose file is not there |

`canon-server publish` sends what the host lacks and fetches what the server lacks. `missingFiles` in its answer names what neither has. If you can bring such a file back on the host, run it again.

```sh
canon-server publish --config /etc/canon/canon-server.yaml --repository acme/widget
```

### Switching it on and off in a repository that has files

**On:** save `canon.yaml` with `storage.attachments: lfs`, for example with `canon texts put canon.yaml`. The server need not start again. From the next evidence or review on, attached files go to the file store. The files from before stay in git as they are, and both read as before.

**Off:** taking the line out of `canon.yaml` is not enough. The first file in git LFS brought `.canon/artifacts/.gitattributes`, and while that file is there git goes on making pointers. Taking only that file away is not enough either: a server that starts on an empty volume would then have pointers in place of the files. So put the files back into git in one commit:

1. Save `canon.yaml` with `storage.attachments: git`.
2. Clone the records' repository, as a user that may push there and with `git-lfs` installed, and fetch all its files:

```sh
git clone https://git.example.com/canon/acme-widget.git records
cd records
git lfs install --local --skip-repo
git lfs pull
```

3. Take the attribute away and put the files themselves into a commit:

```sh
git rm .canon/artifacts/.gitattributes
git add --renormalize .canon/artifacts/sha256
git commit -m "Attached files lie in git again"
```

4. Push it with `git push origin HEAD:main`. When the host refuses it because a write came in between, start again with a new clone. The server takes the commit within a minute. A write that arrives before that is refused with `UPSTREAM_UNAVAILABLE` and goes through when it is run again.

The repository then holds these files for good, so look at their size and at the host's limit for one push first. Leave the files in the file store: the older commits still name them.

## What clients see

| answer | what happened | what to do |
|---|---|---|
| success | the host has the record | nothing |
| `UPSTREAM_UNAVAILABLE` | the host did not take it; nothing was written | run the command again |
| `WRITE_CONFIRMATION_TIMEOUT` | the host did not answer; the record may be there | run the same command again: it is not written twice |

Reads answer while the host is down, from the last state it confirmed, and say since when it has not answered. A program that calls the server over HTTP must send an `Idempotency-Key` with each write to such a repository.

## The volume is lost

Start the server on an empty volume with the same settings. It fetches the records by itself. [Make the tokens again](040-clients.md): only the server had them.

Until a repository is there, every call to it answers a retryable `UPSTREAM_UNAVAILABLE` (503) with the reason `RECORDS_FETCHING`. After a fetch that failed the reason is `RECORDS_FETCH_FAILED`: the server's log has the cause and the fetch is tried again every minute. A client treats both as it treats a repository that is moving in: a command about a hold waits, and an opening or a draft is kept on its machine. Do not import: the newest records are on the git host, and `canon-server import` refuses the repository while the host has records.

## The host was put back

When the host comes back from an older backup, its records are the ones that count. The server takes them, keeps the commits that are missing there, and says so in every answer. The log has this line when it notices, at each start and every hour:

```json
{"event":"records-replaced","repository":"acme/widget","writes":2,"kept":"<commit>"}
```

1. `canon records missing` lists the missing records and marks those that could have stopped a change. Everybody who may read the repository can run it: [Records are missing](090-records-missing.md) explains the list and what the gate stops.
2. Have the marked ones written again, and look at the edits of the policy and the settings yourself.
3. End the notice as the server's operator. The server refuses while a marked record of an open change has no newer one of its kind:

```sh
canon-server replaced --config /etc/canon/canon-server.yaml --repository acme/widget --confirmed <commit> --by <your name>
```

The kept commits stay on the server and on the host.

## A commit that no code host has

A record may name a commit that is left only in a git bundle. Put the bundle where the server can read it, for example with `kubectl cp` into `/var/lib/canon`, and hand the commit over:

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -eu <<'EOF'
cd /var/lib/canon/repos/acme/widget
git fetch /var/lib/canon/old.bundle '+refs/*:refs/canon/bundle/*'
git update-ref refs/canon/code/<commit> <commit>
git for-each-ref --format='delete %(refname)' refs/canon/bundle/ | git update-ref --stdin
rm /var/lib/canon/old.bundle
EOF
```

Repeat the second `git` line for each commit the records name. The server need not stop. From then on it judges the commit like any other, and within a minute the commit is on `pins`. Without a git host for the records the same steps keep it in the server's folder and in the backup.

## A held commit carries a secret

A commit on `pins` cannot be taken out without rewriting the branch.

1. Stop the mirror of the records' repository, if there is one. Have the owner of the secret make it worthless: revoke or replace it. Nothing below undoes that somebody has read it.
2. Remove the commit from the product's code host, or the server fetches it again when a record names it.
3. Take it out of the server's folder. Held commits keep their history, so every one that has the commit in its history goes too:

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -eu <<'EOF'
cd /var/lib/canon/repos/acme/widget
git for-each-ref --contains <commit> --format='delete %(refname)' refs/canon/code/ | git update-ref --stdin
EOF
```

4. On the git host, lift the protection of `pins`, delete the branch, and protect it again once it is back. The server builds it anew within a minute, without the commit.
5. Have the host remove what no branch holds any more, and clean the mirror and the backups. Then start the mirror again.

Evidence and reviews that name one of these commits can then no longer be checked: have them recorded anew. If the secret is in the history the records were imported on, it is under `main` as well. Then export the records, clean the product's history, and import them anew.

## The branch is gone

If the host's repository is empty although it had records, the server refuses writes and does not fill it by itself. The log has `{"event":"records-gone","repository":"acme/widget"}`. Find out what happened to the host first. Then put the records there again:

```sh
canon-server publish --config /etc/canon/canon-server.yaml --repository acme/widget
```

To use another host instead, change `records.url` and restart the server, then run the same command.

## Switch it off, or go back to an older version

Without `records` in the settings the server goes on with its own folder, which has every confirmed record. The release candidate 0.63.0-rc.1 does not start with that key, so take it out before you go back to it.

The host then falls behind. **To switch it on again, name an empty repository**, not the old one: the host always wins, and the server would set aside everything that was written meanwhile.
