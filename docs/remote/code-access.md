# Code access

The gate judges code, so the server keeps a clone of each product and fetches a commit when a request names it. For each owner you choose where it reads from: a mirror or a GitHub App. Both can be used at once.

| | mirror | GitHub App |
|---|---|---|
| you need | any git host with the code, and a read-only user | admin rights on a GitHub account, and one public address |
| a new commit arrives | when a request names it, or within a minute for a branch | at once, by webhook |
| the verdict | goes to whoever asks for the gate | is also posted on the pull request as a check |
| a commit that cannot be found | the server asks again later | the server knows it does not exist |

The GitHub App is not in 0.63.0-rc.1.

## Use a mirror

The mirror must serve each repository at `<url>/<owner>/<name>.git` over HTTPS. GitHub itself will do, with a fine-grained personal access token that may read the contents.

```yaml
owners:
  - {name: acme, code: mirror}
mirror:
  url: https://git.example.com
```

Give the server the user name and token as files ([Settings](settings.md)); with the chart, as the Secret `secrets.mirror.name`. A new token needs no restart.

If the mirror does not have a commit yet, the server answers 503 and records nothing: a mirror may lag behind, so it proves no absence. Try again when the mirror has caught up.

## Create the GitHub App

The app belongs to you. Only your server has its key.

1. **Fill in the manifest**, `crates/canon-server/github-app.json`:
   - `name`: a name no other GitHub App has.
   - `url` and `redirect_url`: any `https` address of yours. GitHub sends you there once, in step 3; the page does not have to exist.
   - `hook_attributes.url`: the public webhook address. Its path must be `githubApp.webhookPath`. If the address is not open yet, set `active` to `false` and switch it on later in the app's settings.
   - `public`: leave `false` when the app serves only the account that owns it. Set `true` when it serves several. Strangers can then install it, and the server ignores every account that is not in `owners`.
2. **Send it to GitHub.** Save this as a local HTML file, open it, paste the manifest and press the button. For a personal account the address is `https://github.com/settings/apps/new`.

   ```html
   <form action="https://github.com/organizations/YOUR_ORG/settings/apps/new" method="post">
     <textarea name="manifest" rows="30" cols="80"></textarea>
     <button>Create the app</button>
   </form>
   ```

3. **Fetch the secrets within one hour.** GitHub sends your browser to `redirect_url` with `?code=…` in the address. Run this where you keep secrets, with that code in `CODE`:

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

   Set `secrets.githubApp.name: canon-github-app`, `settings.githubApp.webhookPath`, and `code: github-app` on each owner the app serves.
5. **Install the app** on each of those accounts, from the app's page, for the repositories the server holds.

The app may read metadata, contents and pull requests, and write checks. It cannot change code. GitHub does not send a lost delivery again: redeliver it in the app's settings under *Advanced*. Until then the check is absent, never green.
