# Installing canon remote mode

Remote mode keeps a product repository's records (`.canon/`) in a records repository on a Forgejo instance instead of in the
product repository. The canon server sits next to Forgejo. It hands out Forgejo tokens narrowed to one records repository, sets
a records repository up on its first `canon remote enable`, archives it after `canon remote disable`, and deletes the tokens
that have expired. The canon CLI talks to the canon server for tokens, and to Forgejo with git for the records.

```
developer / CI ──atip/2 over HTTPS──▶ canon server ──admin token──▶ Forgejo API
       └────────────── git over HTTPS (narrowed token) ───────────▶ Forgejo git
```

The canon server, its image `ghcr.io/monotide-haus/canon-server` and the chart `oci://ghcr.io/monotide-haus/charts/canon-remote`
(the source is `deploy/chart/canon-remote`) are released with the canon CLI of the same version, from the same tag.

## The release and its digests

Each release pushes the image `ghcr.io/monotide-haus/canon-server:<version>` for linux/amd64 and linux/arm64. A stable
release also tags it `latest`, with the same digest. The image runs as the non-root user `canon` (uid 1000) and holds git,
which `check` and `backup` run. The release also pushes the chart `oci://ghcr.io/monotide-haus/charts/canon-remote:<version>`.
The release run's summary (the GitHub Actions run of `publish.yml` for the tag) names the image's digest, for example
`ghcr.io/monotide-haus/canon-server:0.62.0@sha256:…`. A tag can be moved; a digest names fixed bytes. To run exactly what
the release pushed, pin that digest as shown below.

## What you need

- Forgejo **17.0.2** (the chart and the compose file pin it), on SQLite or on an outside Postgres.
- A host name for the canon server and one for Forgejo, behind a TLS reverse proxy. The canon server's `url` is the audience
  of GitHub Actions identity tokens, so it must be the address CI uses.
- The organizations whose product repositories move to remote mode. Each is a Forgejo organization with the same name as the
  GitHub owner (`acme` for `github.com/acme/widget`).

## The settings file

The same file serves the chart (`canonServer.config`), the compose setup (`deploy/compose/canon-server.yaml`) and every
subcommand (`--config <file>`):

| key | meaning |
|---|---|
| `url` | where CI and developers reach the canon server |
| `forgejo.url` | where the canon server reaches Forgejo |
| `forgejo.adminTokenFile` | the file `prepare` writes the server's admin token to; every other subcommand reads it |
| `forgejo.ciAccount` | the account a pull request's CI writes its records branch as |
| `forgejo.landAccount` | the one account that appends to a records default branch (`canon remote land`) |
| `owners` | the organizations served |
| `ci` | the list of whose identity tokens are exchanged: `{kind: github-actions}`, and [`jwt` issuers](#a-jwt-issuer-of-your-own) of your own |
| `tokenTtl` | how long an exchanged token lives (default `1h`) |
| `enableTokenTtl` | how long the token of `remote enable` lives (default `10m`) |

Sign-in sources and quotas are Forgejo's own settings.

## Kubernetes (Helm)

1. Make the Secret Forgejo's admin user comes from, with the keys `username` and `password`:
   `kubectl create secret generic canon-remote-forgejo-admin --from-literal=username=forgejo-admin --from-literal=password=…`
2. Set `canonServer.config.url`, `canonServer.config.owners` and Forgejo's own settings (`forgejo.gitea.config.server.ROOT_URL`,
   the ingress, `forgejo.gitea.config.database` for Postgres) in your values file.
3. `helm install canon-remote oci://ghcr.io/monotide-haus/charts/canon-remote --version <version> -f values.yaml`. From a
   checkout of the tag, the same chart is `helm dependency build deploy/chart/canon-remote && helm install canon-remote deploy/chart/canon-remote -f values.yaml`.
   The chart runs the image tag of its own version (`canonServer.image.tag`). To pin the bytes, add the digest from the
   release summary: `--set canonServer.image.digest=sha256:<digest>`, which makes the image `…:<version>@sha256:<digest>`.
   The `prepare` hook Job runs after every install and upgrade. It signs in as the admin user once and keeps the server's admin token in
   the Secret `canonServer.tokenSecret`. It makes the CI and land accounts, and each organization with its `writers` team.
   Running it again adds nothing. The pod's readiness probe is `GET /v1/openapi.json`, which needs neither Forgejo nor that Secret, so the pod is ready before the hook runs and `--wait`, Flux and Argo CD finish.
   Until the hook has run, every call that needs Forgejo, `server.get` (`GET /v1/server`) included, answers `UPSTREAM_UNAVAILABLE` naming the missing token file;
   Forgejo's `REQUIRE_SIGNIN_VIEW` refuses anonymous calls, so the server reads Forgejo only with a credential: its admin token, or the caller's `Forgejo-Token`.
   The probe does not follow Forgejo or the token, so an upgrade's new pod becomes ready (and replaces the old one) even if it cannot reach Forgejo
   or holds a token Forgejo refuses. After every install and upgrade, check that `GET /v1/server` answers 200 (`canon remote check` reads it); monitor that URL too.
4. `kubectl exec deploy/canon-remote-canon-server -- canon-server check --config /etc/canon/canon-server.yaml` runs the
   conformance check (below).

The `sweep` CronJob runs every five minutes. Set `canonServer.backup.enabled` and a volume to add the nightly `backup` CronJob.

## One host (compose)

`deploy/compose/compose.yaml` runs Forgejo and the canon server with one volume and one secret file. Its header lists the
commands in order: the admin user, `prepare`, `serve`, `check`, and `sweep` from cron. Forgejo is pinned by digest.

As checked in, the file builds the canon server from the checkout (`build:`, the `source` target of
`deploy/image/Dockerfile`). Check out the release tag first; `docker compose build` then compiles that version. A commit
cannot name the digest of an image built from itself, so the file cannot pull the released image by digest. To run the
released image instead, replace the `build:` block under `x-canon-server` with the digest from the release summary:

```yaml
x-canon-server: &canon-server
  image: ghcr.io/monotide-haus/canon-server:<version>@sha256:<digest>
```

## The conformance check

`canon-server check` makes a scratch organization with two records repositories through the real bootstrap, pushes with real
git, prints seven named checks and deletes the organization. It exits 0 only when all seven hold:

1. `default_branch_refuses_others`: the CI account and the admin cannot push a records default branch.
2. `land_account_appends_only`: the land account appends to it and cannot force-push.
3. `progress_namespace_protected`: `progress/**` refuses a force push and a delete, the administrator's too.
4. `records_branches_append_only`: any other records branch can be made and appended to, and refuses a force push and a
   delete, the administrator's too.
5. `token_narrowed_to_one_repository`: a token narrowed to one repository is refused by another.
6. `bootstrap_repeatable`: the bootstrap run again leaves the repository, its first commit and its rules as they were.
7. `unused_units_disabled`: issues, pull requests, wiki, projects, packages and Actions are off.

Run it after every upgrade of Forgejo.

## The protection rules

The bootstrap sets three branch protection rules on every records repository. Forgejo takes a rule with the branch's exact
name before a pattern.

| rule | who pushes | force push, delete |
| --- | --- | --- |
| the default branch's name | the land account | refused to everyone |
| `progress/**` | every writer | refused to everyone |
| `**` (every other records branch) | every writer, who also makes new branches | refused to everyone |

"Everyone" includes administrators: each rule applies to them (`apply_to_admins`).

`canon remote check` fails with the check `protections` when a rule is missing or changed. A records repository made
before canon 0.62 has no `**` rule. An administrator adds it by hand, in the repository's branch settings or with the API:

```sh
curl -X POST -H "Authorization: token $ADMIN_TOKEN" -H 'Content-Type: application/json' \
  https://git.example.com/api/v1/repos/acme/widget/branch_protections \
  -d '{"rule_name": "**", "enable_push": true, "enable_push_whitelist": false, "apply_to_admins": true, "enable_force_push": false}'
```

To delete a leftover records branch, as `canon remote disable` may ask, an administrator deletes the `**` rule, deletes
the branch, and adds the rule again with the call above. While the rule is away every records branch can be overwritten,
so do it when nobody writes, and run `canon remote check` afterwards.

## People and their tokens

Registration is closed. The operator makes each person's Forgejo account and puts it in the organization's `writers` team.
Organization administrators are members of the organization's `Owners` team.

- **A writer** makes a personal Forgejo token with the scope `write:repository` and gives it to
  `canon remote login --url <server> --token-stdin`.
- **An organization administrator** runs `canon remote enable` and `canon remote archive`. Their token needs `read:user` as well as
  `write:repository`, because the canon server reads whose token it is to check the `Owners` team. A token without `read:user` is
  refused with `AUTHENTICATION_REQUIRED`.

CI needs no stored token. A GitHub Actions job with `permissions: id-token: write` runs `canon remote exchange --from-ci` first.
The canon server gives a pull request's job the CI account's token, and a push to the default branch the land account's token.

## A JWT issuer of your own

A caller outside GitHub Actions, such as the jobs of your own runner, can exchange a JWT it already holds for a short-lived
token of one records repository, so it needs no stored secret. Name the issuer once, in the `ci` list:

```yaml
ci:
  - {kind: github-actions}
  - kind: jwt
    issuer: runner.example                  # the token's `iss`
    audience: canon-server                  # the token's `aud`, or one of them
    jwksUrl: http://id.internal/jwks.json   # where the public keys are
    algorithms: [ES256]                     # from RS256, ES256
    organizationClaim: org                  # the claim naming the organization
    land: {claim: purpose, value: merge}    # who may land
```

| key | meaning |
|---|---|
| `issuer` | the token's `iss`, compared exactly; any non-empty string other than GitHub Actions' issuer |
| `audience` | the token's `aud` must be it, or a list that holds it |
| `jwksUrl` | the `http` or `https` address of the public keys (a JWKS), without user information |
| `algorithms` | the signature algorithms accepted, one or more of `RS256` (keys of 2048 bits or more) and `ES256` |
| `organizationClaim` | the claim that names the organization |
| `land` | optional: a token whose claim `claim` is the string `value` gets the land account; without `land`, none does |

Every key except `land` is required. The server does not start on a missing, empty, unknown or invalid value, on two entries
of one issuer, or on GitHub Actions' issuer; the message names the entry and key (`ci[1].audience`).

**Whom you trust.** Every listed issuer is trusted for every organization in `owners`, and decides who gets a token: a JWT
reaches every records repository of the organization it names, and one with the land value appends to the default branch of
any of them. If you serve organizations that do not trust one issuer, run a second canon server.

**The key address.** The server reads the keys from `jwksUrl` at each exchange, without issuer discovery, and waits at most
10 seconds; it follows no redirect. A key you add is accepted and a key you remove is refused at the next exchange, with no
restart. A plain `http` address is allowed inside your installation, but whoever controls the network path to it can supply
keys of their own, and with them get tokens: secure that path, or use `https`.

`canon-server check` adds one result, `jwt_issuer_keys`, per `jwt` entry after its seven: it passes when the address serves a
signing key with a key id that fits an allowed algorithm. A wrong `issuer` or `audience` shows only at the first exchange.

### The token

The JWT's header names its key (`kid`). Its claims hold `iss`, `aud`, `exp` in whole seconds, the organization claim, and
optionally `nbf` (no clock skew is allowed for it) and `sub` (written to the log). A header with `crit` is refused.

### The exchange

The caller asks for `<organization>:<name>`, a records repository `canon remote enable` made:

```sh
curl -sS https://canon.example.com/v1/tokens \
  -H "Authorization: Bearer $JWT" -H 'Content-Type: application/json' \
  -d '{"repository": "acme:widget"}'
```

The answer is the one a GitHub Actions job gets: `data.token` belongs to the land account or the CI account (`data.account`)
and lasts `tokenTtl`, even past the JWT's `exp`. The CI account writes records branches only; the land account also appends
to the records default branch. A JWT can be exchanged again until it expires, each time for a new token. Removing a key stops
new exchanges and does not revoke tokens already issued.

Store the token and use canon as usual:

```sh
printf '%s' "$TOKEN" | canon remote login --url https://canon.example.com --token-stdin
canon remote land --branch <the merged branch>   # with a land token
```

The caller must reach Forgejo, and the organization must be the product repository's owner. `remote login` keeps no expiry,
so exchange again after `tokenTtl`. `--from-ci` stays for GitHub Actions only.

### Refusals

A refusal makes nothing. A JWT never makes, archives or changes a repository.

| code (reason) | when |
|---|---|
| `AUTHENTICATION_REQUIRED` (`EXPIRED`) | `exp` has passed |
| `AUTHENTICATION_REQUIRED` (`INVALID`) | wrong audience, unknown issuer, algorithm not allowed, no `kid` or an unknown one, bad signature, not yet valid, no `exp`, organization claim missing or not a name |
| `OWNER_DENIED` (`NOT_ALLOWED`) | the organization is not in `owners`, or is not the one asked for |
| `REPOSITORY_NOT_FOUND` | no records repository of that name in the organization |
| `UPSTREAM_UNAVAILABLE` | the `jwksUrl` cannot be read (the server's log names the address and cause), or 32 requests of the issuer already wait |

With `github-actions` also listed, a token of an issuer you did not name is judged as a GitHub Actions token and gets that
answer. The log line of each exchange holds the issuer, subject, organization, repository, account and result, never a token.

## Moving a repository

```sh
canon remote login --url https://canon.example.com --token-stdin < token   # an organization administrator's token
canon remote enable --url https://canon.example.com                       # the preview: files, bytes, what changes
canon remote enable --url https://canon.example.com --commit --plan-digest <planDigest>
```

`enable` pushes the records and leaves the branch `canon/enable-remote` in the product repository. Its pull request rewrites
`.gitignore` and canon.yaml and takes `.canon/` out of the index; merge it after adding the CI steps below. Every workflow
that runs canon needs `canon remote exchange --from-ci` and `permissions: id-token: write` first; `enable` names the ones that
lack them.

The default branch's workflow lands every merged commit:

```yaml
permissions:
  contents: read
  id-token: write
  pull-requests: read
steps:
  - uses: actions/checkout@v5
    with: {fetch-depth: 0}
  - run: canon remote exchange --from-ci
  - run: canon remote land --from-ci
  - run: canon gate check --from-ci
```

Moving back is `canon remote disable` on the default branch, after `canon remote sync` has put the copy at the records
default branch's tip (a copy behind the server is `REMOTE_COPY_STALE`): it leaves the branch `canon/disable-remote`, which tracks `.canon/`
again. A records branch with records nobody merged stops it; an administrator deletes one that is left over
([The protection rules](#the-protection-rules)). Once `canon/disable-remote` is merged,
`canon remote archive --url <server>` makes the records repository read-only. It is never deleted.

Working in a repository in remote mode is in [Recording from any worktree](worktrees.md).

## Backups

`canon-server backup --config <file> --out <dir>` writes one git bundle per records repository. Forgejo's own data
(`forgejo dump`) holds the accounts, the rules and the tokens.
