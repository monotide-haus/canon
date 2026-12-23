# A status file is judged only where canon.yaml names it

Source: the owner's instruction of 2026-12-22. A generated status file belongs in `.gitignore`, and a tool must not make a repository track one.

## Intent

canon judges `spec/status.json` in every repository that has the file, even when nobody asked for it. The file is generated from the ledger, so every new record makes it stale and the gate fails. Repositories therefore commit the file again and again, and two pull requests that both do so conflict.

## Desired outcome

==**A repository that does not name a status file is never judged on one, so the generated file can leave git.**==

The roadmap itself is judged as today. A repository that names a status file keeps the whole check.

## User flow

- F1: ==**Someone runs the roadmap check or the gate in a repository that names no status file, and no status file is judged.**==
- F2: A repository that wants its status file judged names it, and the check works as before.

## Step detail

### F1 No status file is named

Step 1: `canon.yaml` has no `roadmap:` section, or has one without `status_path`. `canon roadmap check` and `canon gate check` judge the roadmap and report the status file as disabled.

Step 2: ==**This holds whatever `spec/status.json` contains, and also when it is missing.**==

Step 3 (failure): A broken roadmap still fails both commands. Leaving the status file out hides nothing about the roadmap.

### F2 A status file is named

Step 1: `canon.yaml` holds `roadmap: { status_path: spec/status.json }`. The file is judged as today.

Step 2 (failure): A stale, broken or missing file fails as today, with the same codes.

Step 3: A repository that wrote `status_path: null` to turn the check off changes nothing.

## Acceptance

- F1: ==**with an unreadable `spec/status.json` and no `status_path`, the roadmap check passes and reports the status as disabled.**== The same with no `roadmap:` section.
- Failure for F1: with no `status_path`, a roadmap that links an unknown subject fails.
- F2: with `status_path` named, the existing tests of the fresh file pass unchanged.
- Failure for F2: with `status_path` named, the existing tests of the stale, broken and drifted file pass unchanged.
- canon's own repository no longer tracks `spec/status.json`, and its gate passes without the file.

## Questions and assumptions

Assumed:

- a repository that relied on the default loses the check when it upgrades, and gets it back with one line; the release notes say so;
- the option and the check stay, because a repository may still want them.

## Out of scope

- Removing the status check or its format.
- Changing other repositories.

Approved: journey 2026-12-22T19:07:47Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAFJC3X7WZVZR6MFAQYQNR9W)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAFJC3X7WZVZR6MFAQYQNR9W) (code tree efb4bc8e00c06cad74271c230151a3525358d873) (brief sha256:9c1a4d4b0d6a0d4a2297ce1358e3223c9c93e50833b2b7f8a03ebf2623031964)
