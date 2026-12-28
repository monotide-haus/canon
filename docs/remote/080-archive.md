# Move old evidence to a DuckLake

Every new test run supersedes the evidence of the one before. canon keeps the superseded records in `.canon/archive`, and nothing ever removes them. With `archive` in the settings the server moves them to a [DuckLake](https://ducklake.select): one table in an S3 bucket, with its catalogue in a Postgres database. Without the setting nothing changes and no DuckDB runs.

## What it saves, and what it does not

Once a day the server takes each evidence file whose records were all superseded and that has been in the archive for 30 days (`archive.keepDays`). It sends the records to the lake, reads them back, and compares each with what it sent. Only when all of them are there does one commit put a **summary** in the place of each file.

- A summary has everything `canon gate check` and `canon status` read, so both answer as before, also while the lake is down. It leaves out what a person wrote or linked as evidence: `evidence` and `evidence_note`. A record of a task, and one with a `class`, stay whole.
- **The number of files stays the same**: one summary for each file.
- **The history of git keeps the originals.** The repository on the git host does not shrink; it grows by the summaries once. What gets smaller is the folder canon reads.
- Evidence in force, reviews, findings and attached files stay where they are.

Expect little room back. In canon's own repository 317 files with 55,285 records go from 54.0 MB to 45.9 MB. What the lake gives you is a table of all test runs you can ask with DuckDB, and an archive that has the full text of each record outside git.

The days count from the commit that brought the file into the archive. After an import they start with the import.

## Set it up

You need three things of your own. The server makes the table, never the database or the bucket.

1. An empty **Postgres database** and a user who owns it. Two servers may share a lake; each record carries its repository.
2. An **S3 bucket**, and a key that may list, read, write and delete in it.
3. A Secret with three files:

```sh
printf '%s' 'host=db.example.com port=5432 dbname=canon_lake user=canon_lake password=... sslmode=require' > catalog
kubectl -n canon create secret generic canon-lake --from-file=catalog=./catalog \
  --from-file=access-key-id=./access-key-id --from-file=secret-access-key=./secret-access-key
rm catalog
```

Then the values of the chart:

```yaml
settings:
  archive:
    dataPath: s3://records-archive/
    endpoint: https://s3.example.com   # leave it out for AWS
    region: us-east-1
secrets:
  archive: {name: canon-lake}
```

The first run starts with the server. To see it work, or to run it by hand:

```sh
kubectl -n canon exec deploy/canon-server -- canon-server archive --config /etc/canon/canon-server.yaml
```

The answer has for each repository how many `files` and `records` went, and their `bytes` before and `summaryBytes` after. The log has the same line for the daily run: `{"event":"archive",...}`. Watch for `error` in it. A run that failed is tried again after 10 seconds, then after 20, and so on up to an hour, until one succeeds.

**Keep `archive` in the settings once a run has sent something.** The records hold only summaries from then on, and without the setting the server cannot read the originals: `--history` for evidence answers `UPSTREAM_UNAVAILABLE` until you put it back. To send nothing more, set a large `archive.keepDays` instead.

The image is larger for it whether you use it or not: 103 MB instead of 34 MB to download, 294 MB instead of 81 MB on the disk (amd64).

DuckDB is a child process with a memory limit of 256 MB, one thread and the lowest priority. At most one runs at a time. The server reads the three files at each use and gives them to DuckDB on its standard input. They are in no argument, environment or log: an error names the step and the cause in the server's own words.

## Read the originals

`canon query --kind evidence --history` on the server shows every record as it was written, from git and the lake together. `--since` is passed to the lake, so a short time asks for little. The records are on the volume while the query runs, and are removed after it.

The answer is all or nothing. When the lake does not answer within 45 seconds, or lacks a record, the query answers `UPSTREAM_UNAVAILABLE`. So it does while four other such queries run, and says so. The wait for the lake is part of the 60 seconds a call waits for its turn. The same query without `--history` does not need the lake.

`canon-server export` writes the summaries, not the originals. A folder with summaries and no server answers `--history` for evidence with `UPSTREAM_UNAVAILABLE`; every other command works.

## When something goes wrong

| the log says | do |
|---|---|
| `the catalogue does not answer`, `the bucket does not answer` | nothing is lost. The records stay in git, and the server soon tries again until a run sends them |
| `the catalogue refuses the user or the password`, `the bucket refuses the key` | change the file in the Secret. The server reads it at the next use |
| `the DuckLake has the format of another version than this server's DuckDB` | the lake was written by another DuckDB. The server never changes a lake's format: use the server version that wrote it, or migrate the lake yourself |
| `"unsound":[...]` | these files hold a record canon refuses, or do not have the bytes their name says. They stay in git, and `canon gate check` names them |
| `another run sends old evidence` | wait until it is done |

A server that is killed in the middle loses nothing: git has every record until the lake has shown them all, and the next run sends none twice.

If the lake is lost, see [Backup and restore](060-backup.md#the-lake-is-lost).
