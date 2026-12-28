# Backup and restore

Without a [git host for the records](070-records-host.md) the server has the only copy of them. This page shows where the hourly backup goes, how to prove that it can be read, and how to bring a repository back.

## What is saved

With `backup.dir` set (the chart does it), the server writes a backup at its start and every hour after it. Each repository gets a folder:

```
<backup.dir>/acme/widget/
  repository.bundle   the records with their history, the product's commits, the pins
  progress.db         canon's progress database, when there is one
  backup.json         when it was made, the revision, the default branch
<backup.dir>/acme/widget@files/
                      the attached files that lie in git LFS, each once, under its hash
<backup.dir>/works.db
                      the works of all repositories: who holds one, and the drafts saved in it
<backup.dir>/works-private/
                      the events of private works
```

`works.db` and `works-private` hold what private works say. The bundles hold only their ids and states. Let nobody read these two who may not read private works.

A backup replaces the one before, and the history inside goes back to the import. If you import a repository anew, the last backup of the old history stays beside it as `widget@<commit>`.

With `storage.attachments: lfs` a backup adds the files that are new to `widget@files` and never removes one, so that every backup beside it stays whole. Copy that folder together with `widget`. `restore` checks the hash of every file it puts back, refuses when one has other bytes, and names files it did not find under `missingFiles`.

**Not saved:** the agent tokens, of which the server has only hashes, the settings and Secrets, which you keep where you deploy from, and [the lake](080-archive.md) with old evidence. The bundle has the originals too, in its history.

The server's log has a line for each run: `{"event":"backup","repositories":1}`, or an `error`. Watch for the error, and for a `madeAt` in `backup.json` that is older than two hours.

## The backup volume

Use other storage than the records', or one failure takes both. The chart makes a volume of `backup.storageClassName`, or uses the claim you name:

```yaml
backup:
  existingClaim: canon-backup
```

A network share such as NFS will do. The server creates, reads and deletes files there, renames folders and flushes to the disk with `fsync`. It makes no hard links and opens no database there. The folder must be writable by uid 1000.

## Rehearse a restore

Do this before you rely on the server, and after an upgrade. It makes a fresh backup, restores it beside the live records and compares the two. The live server keeps running; if somebody writes in between, the comparison shows that write.

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -eu <<'EOF'
live=/etc/canon/canon-server.yaml
repository=acme/widget
work=/var/lib/canon/rehearsal
rm -rf "$work"; mkdir "$work"
sed "s|^data: .*|data: $work|" "$live" > /tmp/rehearsal.yaml
canon-server backup --config "$live" --out "$work/backup"
canon-server restore --config /tmp/rehearsal.yaml --repository "$repository" --from "$work/backup"
canon-server export --config "$live" --repository "$repository" --out "$work/live"
canon-server export --config /tmp/rehearsal.yaml --repository "$repository" --out "$work/restored"
diff -r "$work/live" "$work/restored" && echo "the restored records are the same"
rm -rf "$work" /tmp/rehearsal.yaml
EOF
```

To rehearse with the hourly backup itself, leave the `backup` line out and restore `--from /var/backup/canon`.

## Bring a repository back

For a repository whose records live on a git host you need no `restore`: the server fetches them from there, and `restore` is refused while the host has them.

`restore` refuses a repository the server has, so nothing is overwritten. Move a damaged one aside first; until the restore is done its requests get 404. A repository that was [closed](030-without-code.md#bring-in-the-works-of-another-tool) comes back closed.

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -eu <<'EOF'
mv /var/lib/canon/repos/acme/widget /var/lib/canon/widget.damaged
canon-server restore --config /etc/canon/canon-server.yaml --repository acme/widget --from /var/backup/canon
EOF
```

The answer names `madeAt` and the number of files. Records written after `madeAt` are only in the damaged folder: keep it until you have looked.

If the whole volume is lost, install the server on an empty one, run the `restore` line for each repository, and [make the tokens again](040-clients.md).

## The database of the works is lost

`works.db` in the data folder is read from the records again, so no work is lost with it. Only the database knows the claims, the drafts and which openings are on their way.

**When it is missing at a start,** the server takes the last hourly copy back by itself, on an empty volume too. The log says `{"event":"works-restored","madeAt":"…"}`. You lose the claims and drafts since `madeAt`, up to an hour of them. Where the records are newer than the copy, they win: a work that was handed over, taken over or closed since is not held by the one before.

**When the copy does not open,** the log has a `problem` that says so. The copy is kept beside the backups as `works.db.unread-<time>`, and the server starts without it. Then all claims without a record and all drafts are lost.

**When canon says that `works.db` is damaged and to delete it,** do not only delete it: the running server makes an empty one at once, and the next hourly backup puts that in the place of the good copy. No backup replaces the copy while the database is damaged. Put it in the place of the damaged file, and restart the server so that it reads every repository again:

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -eu <<'EOF'
cd /var/lib/canon
cp /var/backup/canon/works.db works.db.new
rm -f works.db-wal works.db-shm
mv works.db.new works.db
EOF
kubectl -n canon rollout restart deploy/canon-server
```

## The lake is lost

This is about servers with [`archive`](080-archive.md) in the settings. The gate, `canon status` and every write go on without the lake. Only `canon query --kind evidence --history` answers `UPSTREAM_UNAVAILABLE`.

The originals are still in the history of the records. Give the server an empty database and a bucket, in the settings or behind the same addresses, and fill the lake again:

```sh
kubectl -n canon exec deploy/canon-server -- canon-server archive --config /etc/canon/canon-server.yaml --refill
```

The answer has the `records` that are in the lake again and how many are `missing` from the history. It can be run twice. The repository does not change. It stops at a summary that is not as canon wrote it, and names it.

`missing` is more than 0 when the history was cut, for example by an export and a new import after the move. Those originals were only in the lake. Back up the database and the bucket if you need them.
