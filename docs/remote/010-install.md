# Install the server

This page installs the canon server on Kubernetes with its Helm chart and brings the first repository in. To try it on one machine first, see [Try the server](000-try.md).

You need Helm, a namespace (`canon` below), a host name with TLS, and a git host the server may read your code from ([Code access](050-code-access.md)). For the web pages you also need a single sign-on proxy that passes an ID token.

If the old remote mode runs in your cluster, install this beside it under another release name, and read [Move from the old remote mode](100-migrate.md) first.

## 1. Make the Secrets

`secrets.*.name` in the values names each Secret, and other keys there rename its fields.

```sh
kubectl -n canon create secret generic canon-code-reader --from-file=username=./username --from-file=token=./token
kubectl -n canon create secret generic canon-approvers --from-file=approvers=./approvers
```

`approvers` lists who may approve on the web, as `name=sub`. `sub` is the person's id in your sign-on; canon records the name.

## 2. Write the values

```yaml
settings:
  url: https://canon.example.com
  owners:
    - {name: acme, code: mirror}
  mirror:
    url: https://git.example.com
  signOn:
    header: X-Id-Token
    emailHeader: X-Auth-Email
    issuer: https://id.example.com
    audience: canon
secrets:
  mirror: {name: canon-code-reader}
  approvers: {name: canon-approvers}
backup:
  storageClassName: other-storage
```

Every key of `settings` is in [Settings](120-settings.md); the chart's own values are in its `values.yaml`. Leave `signOn` out to run without web pages.

The records live on one volume (`storage`, 20Gi; attached files take [twice their size](070-records-host.md#attached-files) on it), and with [`settings.records`](070-records-host.md) on a git host too, which then has the state that counts. The hourly backup goes to a second one: put it on other storage, or name a claim you have with `backup.existingClaim` ([what it must support](060-backup.md#the-backup-volume)).

## 3. Install the chart

```sh
helm install canon-server oci://ghcr.io/monotide-haus/charts/canon-remote --version <version> -n canon -f values.yaml
```

Always name the version. A release candidate, such as `0.63.0-rc.1`, is never taken by default. The release page's run also names the image's digest: `image.digest` pins it.

The release named `canon-server` has the Service `canon-server`, port 8080. The pod runs as uid 1000 with a read-only root and a memory limit of 2Gi. There is one pod, because one process owns the records, so an upgrade stops the server for a moment.

Give the pod CPUs for the largest repository. A call reads the records anew, on one CPU, and calls that find no free CPU wait in line. Measured with ten calls at once, before evidence files held many records (0.63.1); a call is shorter since:

| records | limits | the last of ten reads | the last of ten writes |
|---|---|---|---|
| 10,000 | 1 CPU, 2Gi | 26 s | 22 s |
| 26,000 | 1 CPU, 2Gi | 67 s, and one of ten refused as busy | 85 s |
| 26,000 | 4 CPUs, 4Gi | 23 s | 56 s |

With a memory limit and no CPU limit the server runs as many calls at once as the memory holds, at 256 MiB for each, or 64 MiB and 8 KiB for each record where that is more.

To keep the records on a git host as well, see [Keep the records on a git host](070-records-host.md). That page also says what the operator does when [a held commit carries a secret](070-records-host.md#a-held-commit-carries-a-secret).

## 4. Route the paths

Send `/repos/` to the Service without a login page, and `/web/` through your single sign-on. [Settings](120-settings.md#paths) lists every path and what the proxy must do.

## 5. Bring a repository in

```sh
kubectl -n canon exec deploy/canon-server -- \
  canon-server import --config /etc/canon/canon-server.yaml --repository acme/widget
(umask 077; kubectl -n canon exec deploy/canon-server -- \
  canon-server tokens create --config /etc/canon/canon-server.yaml --name build-host --repositories acme/widget \
  | jq -r .data.token > token)
```

The import takes the default branch only: when `otherBranches` in its answer names branches whose records you need, [collect them into one commit](020-connect.md#collect-the-records-of-open-branches) and import that before anybody writes to the server.

The second command makes a token, which the server shows only this once, and keeps it in the file `token`. On the machine that will use it:

```sh
canon login --server https://canon.example.com --token-stdin < token
canon status --server https://canon.example.com --repository acme/widget
```

Next: [connect the product repository](020-connect.md) so that its commands find the server by themselves.
