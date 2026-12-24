# Settings

The settings file is YAML. Every subcommand of `canon-server` reads it with `--config <file>`. The server does not start on a missing, unknown or wrong key, and says which one. It reads the file and the approvers once, at the start: restart it after a change. It reads the mirror's credential at each use.

The chart takes the same keys under `settings`. It writes the ones marked "chart" itself.

| key | meaning |
|---|---|
| `url` | the address clients and browsers use. An approval must come from it, and it is the audience of a CI job's identity token |
| `data` (chart) | the folder of the records, uploads and hashed tokens. One server process owns it |
| `owners` | the GitHub accounts served, each `{name, code}` with `code: mirror` or `code: github-app` |
| `mirror.url` | a git host that serves `<url>/<owner>/<name>.git`; needed by an owner on the mirror |
| `mirror.usernameFile`, `mirror.tokenFile` (chart) | files with its user name and token |
| `records.url` | optional: the git host that keeps the records, an address with `{owner}` and `{name}`. See [Keep the records on a git host](records-host.md) |
| `records.repositories` | the repositories whose records it keeps, each `<owner>/<name>`; the others keep theirs in `data` alone |
| `records.usernameFile`, `records.tokenFile` (chart) | files with a user name and token that may write there. The server reads them at each use |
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
| `backup.dir` (chart) | where the server writes a backup at its start and every hour after it; without it there is none |
| `canon`, `web` | the canon binary and the folder of the web pages. The image has both in the default places |

## Paths

| path | who | in front of it |
|---|---|---|
| `/repos/` | agents and CI, with a token | no login page |
| `/web/` | people | your single sign-on |
| the `webhookPath` | GitHub, `POST` only | nothing; the one path that must be public |
| `/healthz` | probes | nothing; do not route it from outside |

The proxy in front must remove the sign-on headers from requests that come from outside, allow bodies of 25 MiB, and wait two minutes for an answer. It must also provide TLS: the server speaks plain HTTP. The server keeps at most 256 connections at a time.

## Subcommands

| command | does |
|---|---|
| `serve [--listen <host:port>]` | runs the server, on `0.0.0.0:8080` by default |
| `import --repository <owner/name> [--commit <sha>]` | [moves a repository in](connect.md); `--records` and `--leave` are for [the old remote mode](migrate.md) |
| `export --repository <owner/name> --out <dir>` | writes the records as a folder for local mode |
| `backup --out <dir>`, `restore --repository <owner/name> --from <dir>` | [backup and restore](backup.md) |
| `publish --repository <owner/name>` | [puts the records on a git host](records-host.md#the-branch-is-gone) that lost its branch |
| `replaced --repository <owner/name> [--confirmed <commit> --by <name>]` | lists the writes that are missing after [the git host was put back](records-host.md#the-host-was-put-back), and ends the notice |
| `tokens create`, `tokens list`, `tokens revoke` | [agent tokens](clients.md) |
| `github-app --name <name>` | prints the manifest to [create the GitHub App](code-access.md#create-the-github-app) from |
| `check` | compares the server's operations with those of the canon binary beside it; needs no settings. `serve` does the same before it starts, and does not start when they differ |
| `--version` | prints the version; needs no settings |

Each prints one line of JSON. It exits with 2 when it could not do its work, and the line says why. They can run beside the live server.
