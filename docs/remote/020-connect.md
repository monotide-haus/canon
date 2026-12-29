# Connect a repository

Moving a repository in copies its settings and records to the server. From then on the records on the server count, or those on the [git host](070-records-host.md) the server keeps them on, and the product repository keeps a pointer to the server. You can move it out again at any time.

The commands below run where the server runs. On Kubernetes put `kubectl -n canon exec deploy/canon-server --` in front, with compose `docker compose exec canon-server`.

Put only repositories that trust each other on one server.

## 1. Import the records

Merge or finish open work on `.canon/` first: the import takes one commit, by default the tip of the default branch.

Then hold the default branch still until the pointer of step 2 is merged, because the import does not see what lands after its commit. An announcement does not stop a pull request that merges by itself: a dependency bot's, for example, lands as soon as its last check passes. List those on GitHub and turn the setting off, or make them drafts:

```sh
gh pr list --limit 1000 --json number,title,autoMergeRequest --jq '.[] | select(.autoMergeRequest) | "\(.number) \(.title)"'
gh pr merge <number> --disable-auto
```

Run the import where the server runs:

```sh
canon-server import --config /etc/canon/canon-server.yaml --repository acme/widget
```

The server fetches the code, takes `canon.yaml`, `.canon/`, the spec and workflow folders and the scale file the settings name, the evidence schemas the workflows name, and `canon.project.yaml` with the vocabulary folder its `vocabDir` names, and compares the hash of every file. A `vocabDir` that is not a folder inside the repository stops the import, and so does a `canon.project.yaml` that is a folder. Read these parts of the answer:

| field | meaning |
|---|---|
| `files` | how many files were taken |
| `notTaken` | files left out, such as local databases |
| `leftInProduct` | folders that `canon.yaml` names (`plans.sources`, `learn.root`, `learn.demotion.strategies_root`) outside `.canon/`, with the number of their files that were not imported. They stay in the product and are not on the server. `evidence add --task` finds a task in the plan of the commit `--rev` names; `runs create --task` and `tasks done` look at the tip of the default branch |
| `otherBranches` | branches with records (under `.canon/`, or in a spec or workflow root outside it) that the imported commit and its history lack: how many, and the changes they belong to |
| `migrated` | what `canon migrate` did to the record files. A record kept once that stood in two places is counted, and a file removed because its name is not that of its content and a file of the right name is byte-equal to it is named |
| `warnings` | `RECORD_MISNAMED` for each record file whose name is not that of its content and that no file of the right name equals: it is imported as it is, and `canon gate check` reports it. An evidence file of that sort stops the import, which names it: restore the file in the product repository under its right name (from git history), or remove it, push, and import again. `POLICY_MIGRATION_WAITS` when the policy has keys from before `lint`: the import is complete, and [a person approves the move](110-upgrade.md) afterwards |
| `missingCommits` | commits a record names and the code host does not have; evidence for them keeps its verdict, and `canon gate check` warns that it could not be checked |

Attached files that lie in git LFS are fetched from the git host the records come from, and each must have the hash its pointer names. A file that is not there stops the import, which names it: push it with `git lfs push --all <remote>` from a checkout that has it, and import again.

An import never adds to a repository the server has. If `otherBranches` names branches you need, collect their records and import anew, before anybody writes to the server.

### Collect the records of open branches

This makes one commit on top of the default branch, with the records of every branch you name and none of its code. Ask everyone to stop writing records first. Save the answer of the import as `answer.json`, and take the list from it:

```sh
jq -r '.data.otherBranches[].branch' answer.json > branches
```

Delete the lines of branches you give up. Then run this with `bash` in the same folder:

```bash
set -eu
git clone -q https://git.example.com/acme/widget.git collect
cd collect
git config merge.renames false
git config core.editor true
git switch -q -c collect/records --no-track origin/HEAD
places=".canon" # and the spec, workflow and vocabulary folders that the settings name outside it

# the records of commit $1 as a tree; settings and policy stay those of the default branch
records() {
  rm -f .git/records
  git ls-tree -r -z "$1" -- $places | GIT_INDEX_FILE=.git/records git update-index -z --index-info
  GIT_INDEX_FILE=.git/records git update-index --force-remove .canon/policy.yaml .canon/policy.approval.json
  GIT_INDEX_FILE=.git/records git write-tree
}

# a branch that another one contains is left to that one
git merge-base --independent $(sed 's|^|refs/remotes/origin/|' ../branches) > ../tips
for tip in $(cat ../tips); do
  before=$(git commit-tree -m before "$(records "$(git merge-base origin/HEAD "$tip")")")
  git commit-tree -m "records of $(git name-rev --name-only "$tip")" -p "$before" "$(records "$tip")"
done > ../picks
git cherry-pick --allow-empty --keep-redundant-commits $(cat ../picks)
```

It stops at a file that both sides changed. New records never clash, because their names hold a digest. For the others, edit the file, `git add` it and run `git cherry-pick --continue`:

| file | keep |
|---|---|
| `authors.jsonl` | the lines of both |
| a feature file | the scenarios of both, each with its `# canon:` line |
| `brief.md` | the text that was approved; a mixed text needs a new approval |

A branch from before the last `canon migrate` holds the old layout: bring it up to date with the default branch first.

When every branch is in, make the one commit and push it, in the folder `collect`. The branches are its parents, because canon reads from the history when a brief began and which text was approved:

```bash
commit=$(git commit-tree -m "canon: the records of the open branches" -p origin/HEAD $(sed 's|^|-p |' ../tips) 'HEAD^{tree}')
git diff --stat origin/HEAD "$commit" # records only
git push -q origin "$commit:refs/heads/collect/records"
echo "$commit"
```

[Move the first import aside](060-backup.md#bring-a-repository-back) and import with `--commit <that commit>`. `otherBranches` now names only the branches you gave up, and `missingCommits` only commits that no branch or pull request holds. Both should be empty. It does not check the files you merged by hand.

Then delete `collect/records`; the server keeps the commit. Evidence and reviews of an open branch count on that branch's commits, so `canon gate check` on the default branch may call them stale until the branch lands. When you bring an open branch up to date with the pointer of step 2, let it delete its `.canon/` too: from now on its records are on the server.

It refuses a repository the server already has, and an owner that is not in the settings. It also refuses a commit whose feature files `canon inventory sync` refuses, and names each problem. A refused import leaves nothing behind.

If the repository was in the remote mode of 0.51 to 0.62, its records are not in the commit: use [Move from the old remote mode](100-migrate.md).

## 2. Leave a pointer in the product

In a pull request, delete `.canon/` and `canon.project.yaml` from the product repository and replace its `canon.yaml` with the text below. When `vocabDir` names a folder outside `.canon/`, delete its plugin files (`<vocabDir>/<plugin id>/`) too, and nothing else: the folder may hold other files.

```yaml
remote:
  url: https://canon.example.com
  repository: acme/widget
skills:
  providers: [claude]
```

Keep the `skills:` block the file had: `canon skills-install` reads it here. Then run `canon init` and `canon skills-install` in the checkout and commit what they change. In a repository with a pointer, `init` rewrites canon's block in `AGENTS.md` for work on a server.

Nothing else goes into the `remote:` block. The settings now live on the server: read them with `canon texts get canon.yaml` and change them with `canon texts put`. Commands that read or write records, and the gate, now work on the server when run in the checkout. A command the server does not run, such as `canon export` or `canon report check`, answers `REMOTE_OPERATION_UNSUPPORTED`. Outside a checkout, name both as [Clients and tokens](040-clients.md) shows.

Remove canon's own steps from the product's CI, except those that send test reports. A job that cannot reach the server cannot ask it for the gate; an agent does.

### A new workflow that names a schema

Save the definition first, then each schema it names, then lock:

```sh
canon texts put 'workflows~delivery~1.1.0.yaml' --expected none --content "$(cat delivery-1.1.0.yaml)" --actor <your id> --session <any id>
canon texts put '.canon~schemas~receipt.json' --expected none --content "$(cat receipt.json)" --actor <your id> --session <any id>
canon workflows lock
```

A schema is a text only below `.canon/schemas/`, and only once a definition names it: before that it is `TEXT_NOT_FOUND`. The definition is saved with the warning `WORKFLOW_SCHEMA_REQUIRED` while a schema is missing. The rest of `.canon/` is canon's own. A schema elsewhere is a file of the product's code: commit and push it, and `texts put` does not save it. The same holds in a folder ([workflows](../../canon/skills/reference/canon-workflows.md#an-artifact-step-can-name-a-json-schema)).

### A repository imported without its vocabulary

A canon server before 0.68 imported `.canon/vocab/` and left `canon.project.yaml` behind, so it takes any domain. Save the file from a checkout, taking it from the commit that was imported:

```sh
canon texts put canon.project.yaml --expected none --content "$(git show <imported commit>:canon.project.yaml)" --actor <your id> --session <any id>
```

The next command reads it. This keeps every record written since the import, also where the records [live on a git host](070-records-host.md).

`texts put` brings no plugin files. A repository whose `vocabDir` lies outside `.canon/` needs another import, and that works only while nobody has written to the server and its records are on no git host: [move the server's copy aside](060-backup.md#bring-a-repository-back) and import again. A second import does not hold what was written since the first. With a git host the server refuses it, because the host has the records and [the host wins](070-records-host.md#switch-it-off-or-go-back-to-an-older-version). canon has no command that adds plugin files to such a repository.

## 3. Link a change to its pull request

```sh
canon changes link add-login --url https://github.com/acme/widget/pull/57
canon gate check --pull-request 57 --rev <the pull request's head commit>
```

The gate judges the changes linked to that pull request, at that commit. With none linked it answers that nothing was judged. With `--diff <base>...<head>` it also asks for the workflows the changed files trigger, and then a pull request that raises a trigger fails until an open change is linked; the check a GitHub App posts always asks. A branch belongs to no record any more, so nothing has to be landed after a merge.

## Move a repository out

```sh
canon-server export --config /etc/canon/canon-server.yaml --repository acme/widget --out /tmp/widget
```

`--out` names a new or empty folder. It gets everything the import takes. Copy it into the product repository in place of the pointer, and canon works locally again. The server keeps its copy. A vocabulary folder outside `.canon/` comes back as it was imported: keep the product's newer versions of files in it that are no plugin's.
