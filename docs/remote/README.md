# The canon server

A canon server keeps the canon records of your repositories: briefs, approvals, reviews, findings and evidence. People and agents work with them from any folder, with no checkout and no git. Without a server canon works as before, on the `.canon/` folder of a repository.

| you want to | page |
|---|---|
| try it on one machine | [Try the server](000-try.md) |
| install it on Kubernetes | [Install the server](010-install.md) |
| move a repository in, or out | [Connect a repository](020-connect.md) |
| keep works of repositories the server does not have, or bring in those of another tool | [A repository without code](030-without-code.md) |
| give an agent, a CI job or a person access | [Clients and tokens](040-clients.md) |
| let the server read your code | [Code access](050-code-access.md) |
| save and bring back the records | [Backup and restore](060-backup.md) |
| keep the records safe on a git host | [Keep the records on a git host](070-records-host.md) |
| move old evidence out of the records | [Move old evidence to a DuckLake](080-archive.md) |
| see which records are missing after the git host was put back | [Records are missing](090-records-missing.md) |
| come from the remote mode of 0.51 to 0.62 | [Move from the old remote mode](100-migrate.md) |
| install a newer version | [Upgrade the server](110-upgrade.md) |
| look up a setting | [Settings](120-settings.md) |

Why it is built this way: [the design](../design/040-server.md).
