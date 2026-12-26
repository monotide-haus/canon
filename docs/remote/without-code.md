# A repository without code

A canon server can keep records that belong to no code it has: the works of repositories that are not on the server yet, and works that are about no repository. This page makes such a repository, and brings in the works of another tool.

## Make it

Name it in the [settings](settings.md), under an owner the server serves, and restart the server:

```yaml
repositories:
  - {name: acme/work, code: none}
```

Then make it:

```sh
canon-server create --config /etc/canon/canon-server.yaml --repository acme/work
```

It begins with a `canon.yaml` and no record. Backups, `restore` and tokens are those of every repository. If you name it under `records.repositories`, its records go to the [git host](records-host.md), into a repository there that must be empty.

Agents work in it like in any other, with `CANON_REPOSITORY=acme/work`. `canon works open` then needs `--for-repository <owner/name>`, or `--for-repository none`. A command that has to name a commit is refused with `COMMIT_NOT_FOUND`, because there is no code.

## Bring in the works of another tool

Do it while the repository is closed. Nobody can then be told that a work does not exist which is still on its way.

1. **Make it closed.** Every call on it is answered with `UPSTREAM_UNAVAILABLE` and the reason `MOVING_IN`. The other repositories go on. An opening or a draft that is sent meanwhile is kept on the machine it came from and sent again with the next `canon works` command there after the opening.

   ```sh
   canon-server create --config <file> --repository acme/work --closed
   ```

   With the records on a git host, run it within a minute of a start of the server. The server fetches the host's repositories once a minute. When that happens while `create` runs, `create` ends with `the repository is there already` and leaves the repository open. `import-works` refuses an open one, so nothing goes in: start over then, as below.

2. **Try the file.** Nothing is written. The answer counts what the file holds, and `problems` names each line and field that is wrong.

   ```sh
   canon-server import-works --config <file> --repository acme/work --input works.ndjson --dry-run
   ```

3. **Stop the writes in the other tool,** write the file once more, and bring it in. All of it comes in or nothing. Further files can follow while it is closed, for example the finished works first and the open ones later; do steps 2 to 4 with each. The counts are those of the given file alone, and a work that is in two files must say the same in both.

   ```sh
   canon-server import-works --config <file> --repository acme/work --input works.ndjson
   ```

4. **Compare.** Run step 2 again with the same file. It compares every line with its record, field by field: `added` must be 0 and `same` the number of works. A line that differs is a problem that names the field, such as `holder.number`. Compare the counts with those of the other tool too: `works`, `open`, `held`, `drafts`, `asks`, `waits`, and `sha256` of the file.

5. **Open it.** From now on it takes calls, and no more files.

   ```sh
   canon-server open --config <file> --repository acme/work
   ```

A holder goes on with its next `canon works save`: the actor, the session and the number are those of the file. The commands run beside the live server, for example with `kubectl exec`; the file has to lie where they run.

**To start over,** also after the opening, move the folder aside and begin at step 1. Do not delete it. What was saved in the meantime is in that folder alone.

```sh
mv /var/lib/canon/repos/acme/work /var/lib/canon/work.first
```

With the records on a git host, first rename the repository there and make an empty one: the server fetches again what the host has. A volume that is lost while the repository is closed comes back open from a git host. To have it closed, restore it from a [backup](backup.md) before the server starts, with settings that do not name it under `records.repositories`, since `restore` refuses a repository the host has.

**To go back to canon 0.64,** which has no such repositories, stop the server first. Take `repositories` out of the settings, because 0.64 does not start with it. Take the repository out of `records.repositories` as well, or 0.64 fetches it from the git host again. Move the folder out of `repos`, as above; do that for a closed one too, because 0.64 does not know the mark. The names of the folders are in lower case, also when the repository's name is not. Then start 0.64. When you return, put the folder and both settings back before you start the newer canon: the works, their holders and their drafts are as they were.

## The file

One JSON object a line, in UTF-8. A field that canon does not know, one that is missing, or a private work keeps the whole file out.

| field | | meaning |
|---|---|---|
| `id` | required | the id the work keeps |
| `formerIds` | list | other ids that find it |
| `title` | required | one line |
| `openedAt` | required | the time, as in `2026-11-01T10:00:00Z` |
| `forRepositories` | required, may be empty | the repositories it is for, each `owner/name` |
| `receiver` | | who it is meant for, by the name that agent sends as `CANON_ACTOR` |
| `holder` | | `{actor, session, number, seenAt}`; only for an open work |
| `lastNumber` | required without `holder` | the highest number a hold had |
| `released` | | `{at, note}` of the last hold, when nobody has the work |
| `shifts` | | how often another session took it |
| `draft` | | `{by, at, text}` |
| `brief` | | `{from, to, at, text}` of the last hand-over; without `to` when it was for nobody in particular |
| `asks` | list | `{whom, reference, note, at}`, those without an answer |
| `waits` | list | `{what, reference, note, until}` |
| `directives` | list | numbers, never what somebody said |
| `branches` | list | `owner/name:branch` |
| `ended` | | `{at, how, reason, results}`: `how` is `closed` or `withdrawn`, a result is `owner/name#number`, a commit or an address |

`text` is taken as it is, to the letter. A line without a holder:

```json
{"id":"w-17","title":"Sign in","openedAt":"2026-11-01T10:00:00Z","forRepositories":["acme/widget"],"lastNumber":4,"receiver":"ada"}
```
