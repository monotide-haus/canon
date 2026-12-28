# Upgrade the server

An upgrade replaces one pod. The server is away for a moment. Clients that ask meanwhile fail and can run the command again; those that claim, hand over or close a work [wait up to 5 minutes](040-clients.md).

1. Read the version's section in the [changelog](../../CHANGELOG.md).
2. Make a backup and [rehearse the restore](060-backup.md#rehearse-a-restore).
3. Upgrade the chart, naming the version:

   ```sh
   helm upgrade canon-server oci://ghcr.io/monotide-haus/charts/canon-remote --version <version> -n canon -f values.yaml
   kubectl -n canon rollout status deploy/canon-server
   ```

4. Check the version and one repository:

   ```sh
   kubectl -n canon exec deploy/canon-server -- canon-server --version
   canon status --server https://canon.example.com --repository acme/widget
   ```

5. When a call answers `MIGRATION_REQUIRED`, the version keeps the records in another layout. Move each repository once:

   ```sh
   kubectl -n canon exec deploy/canon-server -- \
     canon-server migrate --config /etc/canon/canon-server.yaml --repository acme/widget
   ```

   It is one commit, made like any write, and the answer lists what moved. Until then the server refuses every call of that repository and changes nothing.

Clients can be upgraded before or after the server, as long as both have the same surface ([Versions](040-clients.md#versions)).

**Going back.** Run step 3 with the version you had. An older canon may misread records a newer one wrote, so go back soon, or [restore](060-backup.md#bring-a-repository-back) the backup of step 2.

An older canon also refuses every call of a repository whose `canon.yaml` has a key it does not know, such as `items:` before 0.64, and the call that would take the key out as well. So add new keys only when you are sure that you stay on the new version. To go back with such a key in place, take it out while the new version still runs.

A stop during a write loses only that write: the server takes it back at the next start, and the client that sent it got no answer. Sending it again saves it once.
