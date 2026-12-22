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
`ghcr.io/monotide-haus/canon-server:0.61.2@sha256:…`. A tag can be moved; a digest names fixed bytes. To run exactly what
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
| `ci` | `[{kind: github-actions}]`: the CI whose identity tokens are exchanged |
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
git, prints six named checks and deletes the organization. It exits 0 only when all six hold:

1. `default_branch_refuses_others`: the CI account and the admin cannot push a records default branch.
2. `land_account_appends_only`: the land account appends to it and cannot force-push.
3. `progress_namespace_protected`: `progress/**` refuses a force push and a delete.
4. `token_narrowed_to_one_repository`: a token narrowed to one repository is refused by another.
5. `bootstrap_repeatable`: the bootstrap run again leaves the repository, its first commit and its rules as they were.
6. `unused_units_disabled`: issues, pull requests, wiki, projects, packages and Actions are off.

Run it after every upgrade of Forgejo.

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
again. Once that branch is merged, `canon remote archive --url <server>` makes the records repository read-only. It is
never deleted.

## Backups

`canon-server backup --config <file> --out <dir>` writes one git bundle per records repository. Forgejo's own data
(`forgejo dump`) holds the accounts, the rules and the tokens.
