# Move from the old remote mode

canon 0.51 to 0.62 kept the records in a second git repository on a Forgejo host, with a copy in each checkout. canon 0.63 replaces that with one server. This page moves the records without losing any, and leaves the old host as it was.

The commands `canon remote …` are gone in 0.63. Each stops with an error that names what to use now. Keep a canon 0.62 at hand until step 2 is done.

## 1. Install the new server beside the old one

Follow [Install the server](010-install.md) with a **new release name**. The chart has the same name, `canon-remote`, and refuses to upgrade a release that runs Forgejo, because the upgrade would remove the old host.

Give the new server a host name of its own. Until step 3 is done, checkouts and CI still work with the old one, under its old address. If the new server is to take over that address, move it after step 3; from then on a client before 0.63 that asks it is refused.

## 2. Finish what has not landed

Records of a branch that was never landed are not on the old host's default branch. Ask everyone to stop writing. In each checkout with work of its own, with canon 0.62:

```sh
canon remote publish    # hand edits that were never sent
canon status            # names branches with unmerged records
```

Merge the branches you want to keep. Only the land account may write to the default branch of the records, so a checkout with a person's token cannot land. The CI job with `canon remote land --from-ci` lands a branch when its pull request is merged: leave that job in place until this step is done. For a branch it missed, land by hand with a token of the land account:

```sh
printf '%s' "$LAND_TOKEN" | canon remote login --url <the old server> --token-stdin
canon remote land --branch <the merged branch>
```

Before you go on, check each checkout with the two `git` commands of step 4.

## 3. Import from the old host

The settings come from the product repository, the records from the old host. Put a user name and a token that may read the records repository where the server runs, then import:

```sh
kubectl -n canon exec -i deploy/canon-server -- sh -c 'umask 077; cat > /tmp/old-username' < old-username
kubectl -n canon exec -i deploy/canon-server -- sh -c 'umask 077; cat > /tmp/old-token' < old-token
kubectl -n canon exec deploy/canon-server -- \
  canon-server import --config /etc/canon/canon-server.yaml --repository acme/widget \
  --records https://old-git.example.com/acme/widget.git \
  --records-username-file /tmp/old-username --records-token-file /tmp/old-token
kubectl -n canon exec deploy/canon-server -- rm /tmp/old-username /tmp/old-token
```

While a branch holds records the default branch does not, the import is refused, takes nothing, and lists each such branch with its number of records. Land it, or give it up by name with `--leave <branch>`; the option can be repeated. The branch stays on the old host either way.

The answer lists `files`, `leftBranches` and `missingCommits`. Compare `files` with the old repository before you go on. It counts the files as they came: the import then moves records of a layout before 0.63.1 into the new one, and lists that under `migrated`. `otherBranches` names the branches of the product repository that still hold records from before the old remote mode; the import does not take those either.

## 4. Point the product at the server

In the product repository, in one pull request:

- Replace `canon.yaml` with the pointer from [Connect a repository](020-connect.md#2-leave-a-pointer-in-the-product). `storage.mode: remote` is refused.
- Remove the CI steps `canon remote exchange`, `canon remote land` and `canon gate check --from-ci`.

In each old checkout, `.canon/` is a copy that may hold records nobody else has. canon 0.63 refuses to work beside it (`REMOTE_COPY_CONFLICT`). Look for records that never left it:

```sh
git -C .canon status
git -C .canon log --branches --not --remotes
```

If either shows something, the import does not have it: go back to step 2 for this checkout before anyone uses the new server. The new server refuses a second import of a repository it has, so [move the first import aside](060-backup.md#bring-a-repository-back) before you repeat step 3. When both are empty, move `.canon/` out of the checkout. Then [make the tokens](040-clients.md); the old ones do not work.

## 5. Archive the old host

Make the old records repositories read-only on the old host (in Forgejo: *Settings*, *Archive this repository*). Do not delete them: they hold the branches you left and the history before the import. Uninstall the old release only when you no longer want that history, and only after a copy of its volume.
