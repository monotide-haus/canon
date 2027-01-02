# Settings

The settings file is YAML. Every subcommand of `canon-server` reads it with `--config <file>`. The server does not start on a missing, unknown or wrong key, and says which one. It reads the file and the approvers once, at the start: restart it after a change. It reads the mirror's credential at each use.

The chart takes the same keys under `settings`. It writes the ones marked "chart" itself.

| key | meaning |
|---|---|
| `url` | the address clients and browsers use. An approval must come from it, and it is the audience of a CI job's and of a pod's identity token |
| `data` (chart) | the folder of the records, uploads and hashed tokens. One server process owns it |
| `uploads.maxMib` | optional: how large one file a client sends may be, in MiB, a whole number from 1 on. Default 25. A file put beside a brief (`canon files put`) lies in git as it is, also with `attachments: lfs`, and is at most 25 MiB whatever this says: attach videos and large pictures to evidence. A file must arrive within 150 seconds, and each write waits at most 45 seconds for its files to reach the [git host](070-records-host.md#attached-files). How much room they take: [Attached files](070-records-host.md#attached-files) |
| `owners` | the GitHub accounts served, each `{name, code}` with `code: mirror` or `code: github-app` |
| `repositories` | optional: repositories that hold records and no code, each `{name, code: none}`. See [A repository without code](030-without-code.md) |
| `mirror.url` | a git host that serves `<url>/<owner>/<name>.git`; needed by an owner on the mirror |
| `mirror.usernameFile`, `mirror.tokenFile` (chart) | files with its user name and token |
| `records.url` | optional: the git host that keeps the records, an address with `{owner}` and `{name}`. See [Keep the records on a git host](070-records-host.md) |
| `records.repositories` | the repositories whose records it keeps, each `<owner>/<name>`; the others keep theirs in `data` alone |
| `records.usernameFile`, `records.tokenFile` (chart) | files with a user name and token that may write there. The server reads them at each use |
| `archive.dataPath` | optional: the S3 bucket that takes superseded evidence, `s3://<bucket>/` or a folder in it. Without `archive` the evidence stays in the records. See [Move old evidence to a DuckLake](080-archive.md) |
| `archive.endpoint`, `archive.region` | optional: the address of the S3 store, by default AWS, and its region, by default `us-east-1` |
| `archive.keepDays` | optional: how many days superseded evidence stays before it is moved. Default 30 |
| `archive.catalogFile` (chart) | a file with the address of the DuckLake's Postgres database, `host=... dbname=... user=... password=...`. The server reads it at each use |
| `archive.accessKeyIdFile`, `archive.secretAccessKeyFile` (chart) | files with the key of the bucket, one value in each. The server reads them at each use |
| `archive.duckdb` | optional: the folder with `duckdb` and its extensions `ducklake`, `postgres_scanner` and `httpfs`. The image has it in the default place |
| `githubApp.webhookPath` | optional: the path GitHub sends its news to, by default `/webhooks/github`. It cannot be `/web`, `/healthz` or under `/repos/` |
| `githubApp.appIdFile`, `.privateKeyFile`, `.webhookSecretFile` (chart) | files with the app's id, key and webhook secret; needed by an owner on the app |
| `githubApp.apiUrl`, `githubApp.gitUrl` | optional: the addresses of GitHub's API and of its repositories, by default `https://api.github.com` and `https://github.com`. Set them for GitHub Enterprise Server |
| `signOn.header` | the request header in which your single sign-on passes the ID token. Without `signOn` there are no web pages |
| `signOn.emailHeader` | optional: the header with the person's e-mail address. It is shown, never trusted |
| `signOn.issuer`, `signOn.audience` | the ID token's `iss` and `aud` |
| `signOn.jwksUrl` | optional: where the issuer's public keys are; by default the issuer's discovery document says |
| `approversFile` (chart) | who may approve on the web: `name=sub` entries, separated by commas or line breaks. Needed with `signOn` |
| `githubActions` | `true` accepts the identity token of a GitHub Actions job, for the job's own repository. Default `false` |
| `githubActionsIssuer` | optional: who signs that identity token, by default `https://token.actions.githubusercontent.com`. Set it for GitHub Enterprise |
| `workloadIssuers` | optional: the issuers whose [pods](040-clients.md#pods) sign in with the identity token of their platform, without a stored token. Each entry has the keys below |
| `workloadIssuers[].issuer` | the tokens' `iss`, exactly. It is neither `signOn.issuer` nor `githubActionsIssuer`, and stands once |
| `workloadIssuers[].jwksUrl` | where the issuer's public keys are: `https`, or `http` on the server's own machine. A redirect is not followed and no discovery document is read. Read keys are used for 5 minutes; a read that failed is tried again after 10 s, and until then a token that needs it is answered `UPSTREAM_UNAVAILABLE` |
| `workloadIssuers[].tokenFile`, `.caFile` | optional: a file with the bearer token the keys are read with, and a PEM file with the only certificate authorities trusted for that address. Both are read at each reading of the keys, and with either no proxy is used |
| `workloadIssuers[].allow` | which pods reach what: a list of `{namespace, repositories}`, the repositories as `<owner>/<name>` of owners the server serves. No wildcard; a namespace that is not listed is refused |
| `backup.dir` (chart) | where the server writes a backup at its start and every hour after it; without it there is none |
| `canon`, `web` | the canon binary and the folder of the web pages. The image has both in the default places |

## Paths

| path | who | in front of it |
|---|---|---|
| `/repos/` | agents and CI, with a token | no login page |
| `/web/` | people | your single sign-on |
| the `webhookPath` | GitHub, `POST` only | nothing; the one path that must be public |
| `/healthz` | probes | nothing; do not route it from outside |

The proxy in front must remove the sign-on headers from requests that come from outside, allow bodies of `uploads.maxMib`, 25 MiB by default, and wait two minutes for an answer. It must also provide TLS: the server speaks plain HTTP. The server keeps at most 256 connections at a time, and sends at most 128 attached files at once: a paused video counts, and never stops a write.

## The request log

The server writes one line of JSON to its log for each request:

| member | what it says |
|---|---|
| `event` | `request` |
| `method`, `path` | of the request; the query is not written |
| `status` | of the answer |
| `ms` | how long the request took |
| `caller` | the configured name of the token, or the account; `null` when nobody was identified |
| `repository`, `operation` | what was asked for; `null` where there is none |
| `kept` | only on an answered `works.get` that names no `rev`: `true` when the server gave an answer it had kept, `false` when canon computed it. Other requests do not have it, `works.list` among them |

What GitHub sends to the `webhookPath`, and what the server posts there, have further lines, of `event` `webhook` and `checks`.

## Subcommands

| command | does |
|---|---|
| `serve [--listen <host:port>]` | runs the server, on `0.0.0.0:8080` by default |
| `import --repository <owner/name> [--commit <sha>]` | [moves a repository in](020-connect.md); `--records` and `--leave` are for [the old remote mode](100-migrate.md) |
| `create --repository <owner/name> [--closed]`, `open --repository <owner/name>` | makes [a repository without code](030-without-code.md), and opens a closed one |
| `import-works --repository <owner/name> --input <file> [--dry-run]` | [brings in the works](030-without-code.md#bring-in-the-works-of-another-tool) of another tool |
| `export --repository <owner/name> --out <dir>` | writes the records as a folder for local mode |
| `migrate --repository <owner/name> [--approver <name> --note <text> --relayed-via <tool> --relay-ref <source>]` | moves the records to [the layout of this version](110-upgrade.md); with these four options, which pass on the answer of a person, also the old keys of the policy into `lint` |
| `backup --out <dir>`, `restore --repository <owner/name> --from <dir>` | [backup and restore](060-backup.md) |
| `publish --repository <owner/name>` | [puts the records on a git host](070-records-host.md#the-branch-is-gone) that lost its branch, and makes the [attached files](070-records-host.md#attached-files) whole on both sides |
| `archive [--repository <owner/name>] [--refill]` | [moves old evidence to the lake](080-archive.md) now, for one repository or all; `--refill` gives [a lake that was lost](060-backup.md#the-lake-is-lost) its records again |
| `replaced --repository <owner/name> [--confirmed <commit> --by <name>]` | lists the writes that are missing after [the git host was put back](070-records-host.md#the-host-was-put-back), and ends the notice |
| `tokens create`, `tokens list`, `tokens revoke` | [agent tokens](040-clients.md) |
| `github-app --name <name>` | prints the manifest to [create the GitHub App](050-code-access.md#create-the-github-app) from |
| `check` | compares the server's operations with those of the canon binary beside it; needs no settings. `serve` does the same before it starts, and does not start when they differ |
| `--version` | prints the version; needs no settings |

Each prints one line of JSON. It exits with 2 when it could not do its work, and the line says why. They can run beside the live server.
