# Try the server

In this tutorial you start a canon server on your own machine, bring one of your repositories in, write a review in an empty folder and read it in another. It takes about 20 minutes, most of it the first build.

You need Docker with Compose, canon 0.63, `jq`, a checkout of this repository, and a GitHub repository of yours to try with. Your repository is `acme/widget` below: put your own names in its place.

## 1. Prepare the repository

The server takes over records that exist, so the repository needs a `canon.yaml` and a `.canon/` folder on its default branch. If it has none, set canon up in a checkout of it:

```sh
canon init
git add canon.yaml .canon && git commit -m "Set up canon" && git push
```

## 2. Start the server

In `deploy/compose`, set `owners` in `canon-server.yaml` to your account. Then give the server a GitHub token that may read the repository's contents:

```sh
cd deploy/compose
chmod 700 secrets
echo your-github-name > secrets/code-username
gh auth token > secrets/code-token      # or a fine-grained token you made
docker compose up --detach --build --wait
curl http://localhost:8080/healthz
```

The last line answers with `"ok":true` and the version. The container's user reads the two files, so they stay readable for others; the folder's mode keeps other people of your machine out.

## 3. Bring the repository in

```sh
docker compose exec canon-server canon-server import --config /etc/canon/canon-server.yaml --repository acme/widget
```

The answer says how many files were taken.

## 4. Sign in

```sh
docker compose exec canon-server canon-server tokens create \
  --config /etc/canon/canon-server.yaml --name laptop --repositories acme/widget \
  | jq -r .data.token | canon login --server http://localhost:8080 --token-stdin
export CANON_SERVER=http://localhost:8080 CANON_REPOSITORY=acme/widget
```

From here on nothing needs a checkout.

## 5. Write in one empty folder

A planner starts a change. A reviewer, in another session, reads its brief and asks for a revision:

```sh
cd "$(mktemp -d)"
export CANON_ROLE=planner CANON_ACTOR=planner-1 CANON_SESSION=plan-1
canon subjects create --id tryout --domain demo --title "Try the server"
canon changes create --id try-server --subject tryout --title "Try the server"

export CANON_ROLE=reviewer CANON_ACTOR=reviewer-1 CANON_SESSION=review-1
canon briefs get try-server --body
canon reviews brief try-server --round 1 --verdict revise
ls -A
```

`ls` prints nothing: the folder is still empty. If canon says that the session differs from your harness's, you are inside an agent; run the tutorial in a plain terminal.

## 6. Read in another empty folder

```sh
cd "$(mktemp -d)"
canon changes get try-server
```

The answer shows the change with its brief and the review of `reviewer-1`. Any machine with a token for this server gets the same.

## Clean up

```sh
canon logout --server http://localhost:8080
docker compose down --volumes     # in deploy/compose; deletes the server's records
rm secrets/code-username secrets/code-token
```

Next: [Install the server](install.md) for real use.
