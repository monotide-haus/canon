# Upgrade the server

An upgrade replaces one pod. The server is away for a moment, and clients that ask meanwhile fail and can run the command again.

1. Read the version's section in the [changelog](../../CHANGELOG.md).
2. Make a backup and [rehearse the restore](backup.md#rehearse-a-restore).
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

Clients can be upgraded before or after the server, as long as both have the same surface ([Versions](clients.md#versions)).

**Going back.** Run step 3 with the version you had. An older canon may misread records a newer one wrote, so go back soon, or [restore](backup.md#bring-a-repository-back) the backup of step 2.

A stop during a write loses only that write: the server takes it back at the next start, and the client that sent it got no answer. Sending it again saves it once.
