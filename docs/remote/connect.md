# Connect a repository

Moving a repository in copies its settings and records to the server. From then on the server has the only copy that counts, and the product repository keeps a pointer to it. You can move it out again at any time.

The commands below run where the server runs. On Kubernetes put `kubectl -n canon exec deploy/canon-server --` in front, with compose `docker compose exec canon-server`.

## 1. Import the records

Merge or finish open work on `.canon/` first: the import takes one commit, by default the tip of the default branch.

```sh
canon-server import --config /etc/canon/canon-server.yaml --repository acme/widget
```

The server fetches the code, takes `canon.yaml`, `.canon/`, the spec and workflow folders and the scale file the settings name, and the evidence schemas the workflows name, and compares the hash of every file. Read these parts of the answer:

| field | meaning |
|---|---|
| `files` | how many files were taken |
| `notTaken` | files left out, such as local databases |
| `otherBranches` | branches with files under `.canon/` that the imported commit and its history lack: how many, and the changes they belong to |
| `missingCommits` | commits a record names and the code host no longer has; evidence for them does not count |

An import never adds to a repository the server has. If `otherBranches` names a branch you need, merge it into the default branch, [move the imported repository aside](backup.md#bring-a-repository-back) and import again, before anybody writes to the server.

It refuses a repository the server already has, and an owner that is not in the settings. It also refuses a commit whose feature files `canon inventory sync` refuses, and names each problem. A refused import leaves nothing behind.

If the repository was in the remote mode of 0.51 to 0.62, its records are not in the commit: use [Move from the old remote mode](migrate.md).

## 2. Leave a pointer in the product

In a pull request, delete `.canon/` from the product repository and replace its `canon.yaml` with:

```yaml
remote:
  url: https://canon.example.com
  repository: acme/widget
```

Nothing else goes into the `remote:` block. The settings now live on the server: read them with `canon texts get canon.yaml` and change them with `canon texts put`. Every canon command run in the checkout now works on the server. Outside a checkout, name both as [Clients and tokens](clients.md) shows.

Remove canon's own steps from the product's CI, except those that send test reports. A job that cannot reach the server cannot ask it for the gate; an agent does.

## 3. Link a change to its pull request

```sh
canon changes link add-login --url https://github.com/acme/widget/pull/57
canon gate check --pull-request 57 --rev <the pull request's head commit>
```

The gate judges the changes linked to that pull request, at that commit. With none linked it answers that nothing was judged. A branch belongs to no record any more, so nothing has to be landed after a merge.

## Move a repository out

```sh
canon-server export --config /etc/canon/canon-server.yaml --repository acme/widget --out /tmp/widget
```

`--out` names a new or empty folder. It gets everything the import takes. Copy it into the product repository in place of the pointer, and canon works locally again. The server keeps its copy.
