# Clients and tokens

Any machine with canon and a token can work on a repository of the server, from any folder. This page gives access to an agent, a CI job and a person.

## Name the server and the repository

canon looks for each of the two in this order:

1. `--server <url>` and `--repository <owner>/<name>` on the command
2. `CANON_SERVER` and `CANON_REPOSITORY`
3. the `remote:` block of the nearest `canon.yaml`

With only one of them it refuses and says which is missing. With neither it works on the folder it is in, as without a server. It never guesses from git.

## Agents

Make one token for each host. These commands run where the server runs:

```sh
canon-server tokens create --config /etc/canon/canon-server.yaml --name build-host --repositories acme/widget
canon-server tokens list --config /etc/canon/canon-server.yaml
canon-server tokens revoke --config /etc/canon/canon-server.yaml --name build-host
```

- `--repositories` is required: a comma-separated list of `acme/widget`, `acme/*` for a whole owner, or `*` alone for every repository.
- `--read-only` makes a token that cannot write.
- `create` prints the token once, as `data.token` of its JSON answer: `| jq -r .data.token > token` keeps it alone in a file. The server keeps only its hash, so a lost token is revoked and made again.
- The running server sees a new or revoked token at the next request.

On the host, keep the token and say who is working:

```sh
canon login --server https://canon.example.com --token-stdin < token
export CANON_ROLE=implementer CANON_ACTOR=impl-1 CANON_SESSION=<one per session>
```

A write needs the role and the actor. A read needs neither: without a role, `canon status` shows the next steps of every role.

`login` writes `~/.config/canon/credentials.json`, readable by you only. Each record stores the actor, the session and the token's name. An actor or a session cannot review its own work, and an agent cannot approve in its own right: it passes on a person's answer.

A command needs the server. When it cannot be reached the command fails, and there is no local copy of the records, except of the works you hold. A server that takes the call and does not answer is given up after 150 seconds; the message says how long canon waited. Run it again later: a write that was already saved is not saved twice.

Two commands lose nothing meanwhile: `canon works open` and `canon works save`. They fail as well, and what you wrote stays on your machine, readable by you only. The next `canon works` command that reaches the server sends it. A work you opened that way is not open before that, and may then need an answer.

```sh
canon works list --mine                      # also what this machine keeps, and why it was refused
canon works withdraw <id> --reason <why>     # gives up what is kept under that id
```

Five commands wait instead of failing: `canon works claim`, `take-over`, `hand`, `ask` and `close`. While the server starts anew, moves the repository in or migrates its records, or while its git host is away, they try again for 5 minutes and say so once. The write is recorded once. After that they fail, and the same command can be run again. `--no-wait` fails at once.

`canon works get` answers for a work you hold with the copy your machine made when you last claimed or saved it. The warning `WORK_COPY` says from when it is.

While the server is away `list --mine` fails too, and its warnings name what is kept. A draft is refused when somebody else took over the work. It stays on your machine, and the answer names the file.

## CI

A GitHub Actions job that can reach the server needs no stored token. Set `githubActions: true` in the [settings](120-settings.md) and let the job sign in with its identity token, which GitHub makes for a few minutes:

```yaml
permissions:
  contents: read
  id-token: write
steps:
  - name: Sign in to the canon server
    run: |
      curl -sS --fail-with-body -H "Authorization: bearer $ACTIONS_ID_TOKEN_REQUEST_TOKEN" \
        "$ACTIONS_ID_TOKEN_REQUEST_URL&audience=https://canon.example.com" \
        | jq -r .value | canon login --server https://canon.example.com --token-stdin
```

The job may read, add evidence and ask for the gate, for its own repository only. canon does not renew the token: when a later step answers `AUTHENTICATION_REQUIRED`, sign in again.

## Pods {#pods}

A pod that can reach the server needs no stored token. Its platform gives it a short-lived identity token, and the server takes it for the pods of the namespaces that `workloadIssuers` in the [settings](120-settings.md) lists. On Kubernetes:

```yaml
workloadIssuers:
  - issuer: https://kubernetes.default.svc.cluster.local
    jwksUrl: https://kubernetes.default.svc/openid/v1/jwks
    tokenFile: /etc/canon/platform/token
    caFile: /etc/canon/platform/ca.crt
    allow:
      - {namespace: sandboxes, repositories: [acme/widget]}
```

The issuer is your cluster's own: `kubectl get --raw /.well-known/openid-configuration` names it. The chart mounts the server's token and the cluster's CA under `/etc/canon/platform/` when the settings name a file there.

Give the pod a token whose audience is the server's `url`, and name the file to canon:

```yaml
spec:
  containers:
    - name: agent
      env:
        - {name: CANON_SERVER, value: https://canon.example.com}
        - {name: CANON_TOKEN_FILE, value: /var/run/canon/token}
      volumeMounts:
        - {name: canon-token, mountPath: /var/run/canon, readOnly: true}
  volumes:
    - name: canon-token
      projected:
        sources:
          - serviceAccountToken: {path: token, audience: https://canon.example.com, expirationSeconds: 3600}
```

- `CANON_TOKEN_FILE` is an absolute path. canon reads the file for each request, so a renewed token is used at once. It sends the token only over `https` (or to its own machine), and only when the token's audience is that server. With the variable set, no kept token is used.
- A pod may do what an agent token of those repositories may, except `canon purge --kind run`, which is refused with `ACTOR_DENIED`: run records do not come back. It approves nothing in its own right.
- The records name it `pod:<namespace>/<pod>`.
- The token is of the pod, not of the session: the sessions of one pod share the name, so a false session is traced to the pod and no further. An actor or a session still cannot review its own work.
- Whoever can create a pod in a listed namespace, run a command in one, or ask for a token bound to one, gets in with these rights.
- One token cannot be revoked; it ends by itself. To shut a namespace out, take it from `allow` and restart the server.

## People

People open `https://canon.example.com/web/` behind your single sign-on. Everyone who gets through it can read. Only the people in the approvers file can approve, and the approval stands in the name listed there. A click on the web approves the brief alone: a policy that is new or changed stays unapproved until someone runs `canon policy approve --approver <name>`. After you change the file, restart the server.

To find a person's `sub`, look them up in your sign-on's user list.

## Versions

A client and a server of the same surface work together even when their versions differ; canon then prints one line, such as `canon 0.63.1, server 0.63.0`. A client before 0.63 and a server before 0.63 speak another surface, and canon refuses with `REMOTE_SERVER_UNSUPPORTED`.

## A relay in front of the server

A relay that lets some calls through and refuses others answers a refusal like the server does: an HTTP status of 400 or more, the header `Canon-Surface` of the server, and `{"error": {"code": "…", "message": "…", "hint": "…"}}`. canon ends with `REMOTE_CALL_DENIED`, prints the code and the message, and shows the hint as it is. A code that the server uses itself keeps its meaning.
