# Code access

The gate judges code, so the server keeps a clone of each product and fetches a commit when a request names it. For each owner you choose where it reads from: a mirror or a GitHub App. Both can be used at once.

| | mirror | GitHub App |
|---|---|---|
| you need | any git host with the code, and a read-only user | admin rights on a GitHub account, and one public address |
| a new commit arrives | when a request names it, or within a minute for a branch | at once, by webhook |
| the verdict | goes to whoever asks for the gate | is also posted on the pull request as a check |
| a commit that cannot be found | the server asks again later | the server knows it does not exist |

## Use a mirror

The mirror must serve each repository at `<url>/<owner>/<name>.git` over HTTPS. GitHub itself will do, with a fine-grained personal access token that may read the contents.

```yaml
owners:
  - {name: acme, code: mirror}
mirror:
  url: https://git.example.com
```

Give the server the user name and token as files ([Settings](120-settings.md)); with the chart, as the Secret `secrets.mirror.name`. A new token needs no restart.

If the mirror does not have a commit yet, the server answers 503 and records nothing: a mirror may lag behind, so it proves no absence. Try again when the mirror has caught up.

## Create the GitHub App

The app belongs to you. Only your server has its key.

1. **Make the manifest.** It says what the app may do and where GitHub sends its news. Put the address of your server and the owners in a small settings file, and let the server fill the manifest in. The three key files need not exist yet:

   ```sh
   cat > app-settings.yaml <<'EOF'
   url: https://canon.example.com
   data: /var/lib/canon
   owners: [{name: acme, code: github-app}]
   githubApp: {appIdFile: app-id, privateKeyFile: private-key.pem, webhookSecretFile: webhook-secret}
   EOF
   docker run --rm -v "$PWD/app-settings.yaml:/app-settings.yaml:ro" ghcr.io/monotide-haus/canon-server:0.63.0 \
     github-app --config /app-settings.yaml --name "canon of acme" | jq .data > manifest.json
   ```

   - `--name` needs a name no other GitHub App has, of at most 34 characters.
   - Add `webhookPath` to `githubApp` when yours is not `/webhooks/github`.
   - `hook_attributes.active` in the manifest: set it to `false` when the webhook address is not open yet, and switch it on later in the app's settings. Until then the server finds a pull request by itself within about half an hour.
   - `public` in the manifest: `true` lets you install the app on several accounts. Strangers can then install it too, and the server ignores every account that is not in `owners`. Set it to `false` when the app serves only the account that owns it.
2. **Send it to GitHub.** Save this as a local HTML file, open it, paste the manifest and press the button. For a personal account the address is `https://github.com/settings/apps/new`.

   ```html
   <form action="https://github.com/organizations/YOUR_ORG/settings/apps/new" method="post">
     <textarea name="manifest" rows="30" cols="80"></textarea>
     <button>Create the app</button>
   </form>
   ```

3. **Fetch the secrets within one hour.** GitHub sends your browser to `/web/` of your server, which does not have to answer yet, with `?code=…` in the address. Run this where you keep secrets, with that code in `CODE`:

   ```sh
   umask 077
   curl -sS --fail-with-body -X POST -H 'Accept: application/vnd.github+json' \
     "https://api.github.com/app-manifests/$CODE/conversions" -o app.json
   jq -r .id app.json > app-id
   jq -r .pem app.json > private-key.pem
   jq -r .webhook_secret app.json > webhook-secret
   rm app.json
   ```

4. **Give them to the server.** With the chart:

   ```sh
   kubectl -n canon create secret generic canon-github-app \
     --from-file=app-id --from-file=private-key.pem --from-file=webhook-secret
   ```

   Set `secrets.githubApp.name: canon-github-app`, `settings.githubApp.webhookPath` when it is not the default, and `code: github-app` on each owner the app serves.
5. **Install the app** on each of those accounts, from the app's page, for the repositories the server holds.

The app may read metadata, contents and pull requests, and write checks. It cannot change code.

## Read the check

The server posts one check, `canon`, on the head commit of each open pull request.

| check | meaning |
|---|---|
| success | the linked changes pass the gate at this commit |
| success, titled "Nothing judged" | no change of this repository is linked. Link one with `canon changes link` |
| failure | the gate fails; the summary names the changes and scenarios |
| action required | the commit or the records could not be read, so nobody has judged it |

If you make the check required on GitHub, a pull request without a link can still be merged: canon does not decide which pull requests need a change.

GitHub does not send a lost delivery again. The server reads the open pull requests of a repository at its start and when it has heard nothing of it for half an hour, so a missing check comes late, and until then it is absent, never green.

### Merge queue

With GitHub's [merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue) you can require the check too. When the queue pushes its branch `gh-readonly-queue/<base>/pr-<number>-<sha>`, the server posts `canon` on that commit: the verdict of the linked changes of pull request `<number>` there. It is judged again when something changes for the pull request, as its own check is.

Only commits GitHub's queue made are judged, which the server knows by the sender of the push, `github-merge-queue[bot]`. Such a branch pushed by anyone else gets no check, and the server's log says so.

- **Turn on `Only merge non-failing pull requests`** in the repository's merge queue rule. A group of pull requests is merged by the commit named after the last one, and with the rule off the queue merges the group although one before it failed.
- The server learns of the queue from the `push` event alone. With the webhook off, or when the server restarted before it posted, nothing is posted on the queue's commit, and the queue removes the pull request when its time for the check is over. Add it to the queue again.
- Where `canon.yaml` has workflow triggers, the files of the pull requests ahead in the queue count too, because the queue's commit holds them. A pull request behind one that raises a trigger can fail in the queue: add it again when the one ahead is merged.

