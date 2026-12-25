# The canon server

A canon server keeps the canon records of your repositories: briefs, approvals, reviews, findings and evidence. People and agents work with them from any folder, with no checkout and no git. Without a server canon works as before, on the `.canon/` folder of a repository.

| you want to | page |
|---|---|
| try it on one machine | [Try the server](try.md) |
| install it on Kubernetes | [Install the server](install.md) |
| move a repository in, or out | [Connect a repository](connect.md) |
| keep works of repositories the server does not have, or bring in those of another tool | [A repository without code](without-code.md) |
| give an agent, a CI job or a person access | [Clients and tokens](clients.md) |
| let the server read your code | [Code access](code-access.md) |
| save and bring back the records | [Backup and restore](backup.md) |
| keep the records safe on a git host | [Keep the records on a git host](records-host.md) |
| move old evidence out of the records | [Move old evidence to a DuckLake](archive.md) |
| see which records are missing after the git host was put back | [Records are missing](records-missing.md) |
| come from the remote mode of 0.51 to 0.62 | [Move from the old remote mode](migrate.md) |
| install a newer version | [Upgrade the server](upgrade.md) |
| look up a setting | [Settings](settings.md) |

Why it is built this way: [the design](../design/server.md).
