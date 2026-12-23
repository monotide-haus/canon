# Recording from any worktree

In remote mode each product branch has a records branch of the same name in the records repository. `.canon/` in a worktree is
that worktree's copy of one records branch. A review, an approval or evidence can be recorded from any worktree of the clone,
with a branch checked out or with a detached HEAD, and counts for the branch it is about. No product commit is made and no
product file changes.

## Which branch a record goes to

Name it with `--branch <product branch>`, or let canon pick. A branch fits when all of these hold:

- it is neither the default branch nor a reserved name (`progress`, `canon/enable-remote`, `canon/disable-remote`);
- it has the unmerged records of the change the command names, if any branch has them;
- for a scenario review, a chore review or evidence: it has the judged commit, and the default branch does not. The
  checked-out branch need not meet this.

canon uses the checked-out branch if it fits, else the only branch that fits. It picks among the branches the clone knows, so
run `git fetch origin` first for a colleague's new branch. The answer names the branch and the records commit:

```sh
git switch --detach origin/feat/cart
canon reviews scenario cart.add.01 --actor reviewer-2 --session "$SESSION" --role reviewer \
  --original-spec-ref docs/cart.md --json     # meta.x-canon.remote: {"branch": "feat/cart", "commit": "...", "pushed": true}
```

When canon does not settle on a branch, nothing is recorded:

| refusal | what to do |
| --- | --- |
| `REMOTE_BRANCH_REQUIRED`, `SEVERAL_BRANCHES_FIT` | name one of the listed branches with `--branch` |
| `REMOTE_BRANCH_REQUIRED`, `NO_BRANCH_FITS` | the message lists the nearest branches and what each lacks |
| `REMOTE_BRANCH_DENIED`, `CODE_MISSING` | check out the commit the message names, judge that code, record again |

A new subject, change or scenario belongs to no branch yet, so it needs a checked-out or a named branch. An approval recorded
in a worktree without the branch's code binds the branch's newest commit.

A command for another branch leaves the worktree's own records and hand edits in `.canon/` as they were. In CI,
`--from-ci` names the branch as before.

## Seeing it

`canon status` and `canon gate check` in the branch's worktree show the record as soon as the command that made it answers.
Elsewhere `canon status` lists the branches that have unmerged records and the changes they are about;
`canon status --branch <branch>` reads them.

On a detached HEAD the gate reads the records of the one branch that has the commit, and the default branch's records for
merged code. If it cannot settle on a branch it refuses. The commit hook canon installs then only warns while a rebase is going
on, in blocking mode too.

## Two writes at the same moment

The server takes one push at a time. When another write lands first, canon looks at what arrived:

- nothing about the same change or subject: the same records are sent again;
- something about the same work, or something canon cannot place (the policy, a spec file, a workflow): canon runs the whole
  command, or the whole batch, again on the new records. It may get another step number, or be refused with a reason, for
  example an approval after the change was dropped.

After eight rejected pushes the command ends with `REMOTE_PUSH_INCOMPLETE`, reason `RETRIES_EXHAUSTED`, and has recorded
nothing. If the connection drops before the server answers, the reason is `UNCONFIRMED`: the record may be there. Run the same
command again in either case; it adds nothing twice.

The same holds for a command that is stopped (Ctrl-C, a timeout, a power cut) before it answers. The next canon command in that
worktree first takes back the files the stopped one left in `.canon/`, with the warning `REMOTE_WRITE_UNDONE`, so a record
that is not on the server never looks recorded. Files you changed by hand stay as they are. If the command was stopped while
it was writing, canon cannot attribute every file it left; it moves those to `.canon/.git/canon-set-aside/`, and the
warning names the folder.

`canon remote publish` sends files you edited by hand. It refuses to send a file over a newer change of the same file
(`REMOTE_DRAFT_CONFLICT` names it), because nobody has judged the two together.

## Without the server

| command | server out of reach |
| --- | --- |
| every write and its preview (`--dry-run`), `canon gate check`, `canon briefs get` | refuses with `REMOTE_UNAVAILABLE` |
| any other read | waits two seconds, then answers from the copy with the warning `REMOTE_STALE` |

`canon ingest-records --watch` is refused in remote mode (`REMOTE_OPERATION_UNSUPPORTED`): it records until it is stopped, and a
write in remote mode is one commit that is on the server before the command answers. Run it without `--watch`.
