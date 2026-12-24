# Backup and restore

Without a [git host for the records](records-host.md) the server has the only copy of them. This page shows where the hourly backup goes, how to prove that it can be read, and how to bring a repository back.

## What is saved

With `backup.dir` set (the chart does it), the server writes a backup at its start and every hour after it. Each repository gets a folder:

```
<backup.dir>/acme/widget/
  repository.bundle   the records with their history, the product's commits, the pins
  progress.db         canon's progress database, when there is one
  backup.json         when it was made, the revision, the default branch
```

A backup replaces the one before, and the history inside goes back to the import. If you import a repository anew, the last backup of the old history stays beside it as `widget@<commit>`.

**Not saved:** the agent tokens, of which the server has only hashes, and the settings and Secrets, which you keep where you deploy from.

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

`restore` refuses a repository the server has, so nothing is overwritten. Move a damaged one aside first; until the restore is done its requests get 404.

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -eu <<'EOF'
mv /var/lib/canon/repos/acme/widget /var/lib/canon/widget.damaged
canon-server restore --config /etc/canon/canon-server.yaml --repository acme/widget --from /var/backup/canon
EOF
```

The answer names `madeAt` and the number of files. Records written after `madeAt` are only in the damaged folder: keep it until you have looked.

If the whole volume is lost, install the server on an empty one, run the `restore` line for each repository, and [make the tokens again](clients.md).
